//! Profile-backed, opt-in gallery. Preview work stays on the carousel worker.
use crate::{Controls, Gallery, Result, Wallpaper, carousel::Frame, portal, with_app};
use slint::{ComponentHandle, Image};
use slintlu::{Anchors, ExclusiveZone, KeyboardMode, Layer, LayerConfig, SurfaceRole};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Collection {
    folder: Option<PathBuf>,
    message: &'static str,
    loading: bool,
    saving: bool,
    applying: bool,
    lifetime: std::sync::Arc<()>,
    files: Vec<PathBuf>,
    focus: usize,
    pub strip: crate::carousel::Strip,
    active: Option<(PathBuf, Wallpaper)>,
}

fn scan(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder)?.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file())
            || entry.file_name().as_encoded_bytes().starts_with(b".")
        {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            ["jpg", "jpeg", "png"]
                .iter()
                .any(|ext| e.eq_ignore_ascii_case(ext))
        }) {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn filename(path: &Path) -> slint::SharedString {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .as_ref()
        .into()
}

fn frame(config: &crate::Config, path: &Path) -> Option<Frame> {
    let output = slintlu::outputs()
        .into_iter()
        .find(|o| config.output.as_ref().is_none_or(|name| name == &o.name))?;
    let (w, h) = (output.width.max(1) as u32, output.height.max(1) as u32);
    if w.saturating_mul(h) > 16_777_216 {
        return None;
    }
    let scale = output.scale_factor.max(1) as u32;
    let (w, h) = if (w * h).saturating_mul(scale).saturating_mul(scale) <= 16_777_216 {
        (w * scale, h * scale)
    } else {
        (w, h)
    };
    Some(Frame {
        path: path.to_owned(),
        output: output.id,
        size: (w, h),
    })
}

type Pixels = slint::SharedPixelBuffer<slint::Rgba8Pixel>;

fn refresh(app: &mut crate::App) {
    if let Some(popup) = &app.controls
        && popup.window.get_gallery_open()
    {
        app.gallery.show(&popup.window, 0, &app.prefs.config);
    }
}

fn remembered(
    folder: &Path,
    file: Option<&Path>,
    size: (u32, u32),
) -> (Vec<PathBuf>, usize, Option<Pixels>, &'static str) {
    let Ok(files) = scan(folder) else {
        return (vec![], 0, None, "Folder unavailable. Choose another folder");
    };
    if files.is_empty() {
        return (files, 0, None, "No PNG or JPEG images in that folder");
    }
    let Some(file) = file else {
        return (files, 0, None, "");
    };
    let preferred = files.iter().position(|p| p == file);
    for i in preferred
        .into_iter()
        .chain((0..files.len()).filter(|i| Some(*i) != preferred))
    {
        if let Ok(pixels) = crate::photo::decode(&files[i], size.0, size.1) {
            let note = if preferred == Some(i) {
                ""
            } else {
                "Saved image unavailable. Showing the first readable image"
            };
            return (files, i, Some(pixels), note);
        }
    }
    (files, 0, None, "No readable images. Choose another folder")
}

pub fn restore(app: &mut crate::App) -> Result<()> {
    app.gallery.clear();
    app.gallery = Collection::default();
    let config = &app.prefs.config;
    let Some(folder) = config.wallpaper_folder.clone() else {
        return Ok(());
    };
    let file = config.wallpaper_file.clone().filter(|_| !app.options.demo);
    let Some(target) = frame(config, &folder) else {
        app.gallery.message = "Display unavailable or too large";
        return Ok(());
    };
    let lifetime = std::sync::Arc::downgrade(&app.gallery.lifetime);
    std::thread::Builder::new()
        .name("wallpaper-restore".into())
        .spawn(move || {
            let (files, focus, pixels, message) = remembered(&folder, file.as_deref(), target.size);
            let _ = slint::invoke_from_event_loop(move || {
                if lifetime.upgrade().is_none() {
                    return;
                }
                with_app(|app| {
                    let gallery = &mut app.gallery;
                    if !gallery.loading {
                        return Ok(());
                    }
                    gallery.loading = false;
                    gallery.folder = Some(folder);
                    gallery.files = files;
                    gallery.focus = focus;
                    gallery.message = message;
                    if let Some(pixels) = pixels {
                        let path = gallery.files[focus].clone();
                        if frame(&app.prefs.config, &target.path).as_ref() != Some(&target)
                            || gallery
                                .apply(
                                    path,
                                    Image::from_rgba8(pixels),
                                    target.output,
                                    app.prefs.config.motion,
                                )
                                .is_err()
                        {
                            gallery.message = "Cannot restore wallpaper on this display";
                        }
                    }
                    refresh(app);
                    Ok(())
                })
            });
        })?;
    app.gallery.loading = true;
    Ok(())
}

// Keep the existing atomic profile writer and conflict checks off the event loop.
fn persist(app: &mut crate::App) -> Result<()> {
    if app.options.demo {
        return Ok(());
    }
    let folder = app.gallery.folder.clone();
    let file = app
        .gallery
        .active
        .as_ref()
        .map(|(p, _)| p.clone())
        .filter(|p| p.parent() == folder.as_deref());
    app.writes.submit(
        &app.prefs,
        move |prefs, path| prefs.save_wallpaper(path, folder, file),
        |app, saved| {
            app.gallery.saving = false;
            if !saved {
                app.gallery.message = "Could not save wallpaper. Check the profile and reload";
            }
            if let Some(popup) = &app.controls {
                let view = popup.window.global::<Gallery>();
                view.set_busy(false);
                view.set_status(app.gallery.message.into());
            }
            Ok(())
        },
    )?;
    app.gallery.saving = true;
    if let Some(popup) = &app.controls {
        popup.window.global::<Gallery>().set_busy(true);
    }
    Ok(())
}

pub fn finish(target: Frame, pixels: Option<Pixels>) {
    with_app(|app| {
        app.gallery.applying = false;
        app.gallery.message = if frame(&app.prefs.config, &target.path).as_ref() != Some(&target) {
            "Display changed"
        } else if let Some(pixels) = pixels
            && app
                .gallery
                .apply(
                    target.path,
                    Image::from_rgba8(pixels),
                    target.output,
                    app.prefs.config.motion,
                )
                .is_ok()
        {
            ""
        } else {
            "Cannot apply this image"
        };
        if let Some(popup) = &app.controls {
            let ui = &popup.window;
            let view = ui.global::<Gallery>();
            view.set_busy(false);
            if ui.get_gallery_open() {
                ui.invoke_focus_menu();
                app.gallery.sync(&view);
                view.set_status(app.gallery.message.into());
            }
        }
        if app.gallery.message.is_empty() {
            persist(app)?;
        }
        Ok(())
    });
}

impl Collection {
    fn sync(&self, view: &Gallery<'_>) {
        view.set_total(self.files.len() as i32);
        view.set_position(self.focus as i32);
        view.set_title(
            self.files
                .get(self.focus)
                .map(|p| filename(p))
                .unwrap_or_default(),
        );
        view.set_active(
            self.active
                .as_ref()
                .map(|(p, _)| filename(p))
                .unwrap_or_default(),
        );
        view.set_applied(
            self.active
                .as_ref()
                .is_some_and(|(p, _)| self.files.get(self.focus) == Some(p)),
        );
    }

    fn show(&mut self, ui: &Controls, step: i32, config: &crate::Config) {
        let view = ui.global::<Gallery>();
        if step == 0 {
            view.set_busy(self.loading || self.saving || self.applying);
            view.set_status(
                if self.loading {
                    "Loading wallpapers…"
                } else {
                    self.message
                }
                .into(),
            );
            self.sync(&view);
        } else {
            self.message = "";
            view.set_status("".into());
        }
        if self.files.is_empty() {
            return;
        }
        self.focus = (self.focus as i64 + step as i64).rem_euclid(self.files.len() as i64) as usize;
        self.sync(&view);
        let prepare = if !view.get_applied() && !ui.global::<crate::Theme>().get_simulated() {
            frame(config, &self.files[self.focus])
        } else {
            None
        };
        if self
            .strip
            .show(ui, &self.files, self.focus, prepare, None)
            .is_err()
        {
            view.set_status("Could not load previews".into());
        }
    }

    fn apply(&mut self, path: PathBuf, image: Image, output: u32, motion: bool) -> Result<()> {
        if self.active.is_none() {
            let surface = Wallpaper::new()?;
            slintlu::window_for(surface.window())
                .ok_or("Missing background layer")?
                .set_role(SurfaceRole::Layer(LayerConfig {
                    namespace: "micarail-wallpaper".into(),
                    output: Some(output),
                    layer: Layer::Background,
                    anchors: Anchors::ALL,
                    exclusive_zone: ExclusiveZone::Ignore,
                    keyboard: KeyboardMode::None,
                    ..Default::default()
                }));
            surface.show()?;
            self.active = Some((path.clone(), surface));
        }
        if let Some((active, wall)) = &mut self.active {
            wall.set_motion(motion);
            wall.invoke_replace(image);
            *active = path;
        }
        Ok(())
    }

    pub fn clear(&mut self) {
        if let Some((_, wall)) = self.active.take() {
            let _ = wall.hide();
        }
    }
}

impl Drop for Collection {
    fn drop(&mut self) {
        self.clear();
    }
}

pub fn bind(ui: &Controls, demo: bool) {
    let target = ui.as_weak();
    ui.global::<Gallery>().on_browse(move |page| {
        if let Some(ui) = target.upgrade() {
            with_app(|app| {
                app.gallery.show(&ui, page, &app.prefs.config);
                Ok(())
            });
        }
    });
    let target = ui.as_weak();
    ui.global::<Gallery>().on_choose(move || {
        let Some(ui) = target.upgrade() else { return };
        let view = ui.global::<Gallery>();
        if view.get_busy() {
            return;
        }
        view.set_busy(true);
        view.set_status("Choose a folder…".into());
        // Remap the on-demand sheet after the portal releases keyboard focus.
        if let Err(e) = ui.hide() {
            view.set_busy(false);
            view.set_status(e.to_string().into());
            return;
        }
        let weak = ui.as_weak();
        if std::thread::Builder::new()
            .name("wallpaper-folder".into())
            .spawn(move || {
                let files = portal::choose_folder()
                    .and_then(|path| scan(&path).map(|files| (path, files)))
                    .map_err(|e| e.to_string());
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    let view = ui.global::<Gallery>();
                    view.set_busy(false);
                    if let Err(e) = ui.show() {
                        eprintln!("Cannot reopen wallpaper gallery: {e}");
                        return;
                    }
                    if !ui.get_gallery_open() {
                        return;
                    }
                    ui.invoke_focus_menu();
                    match files {
                        Ok((folder, files)) if !files.is_empty() => with_app(|app| {
                            app.gallery.folder = Some(folder);
                            app.gallery.message = "";
                            app.gallery.files = files;
                            app.gallery.strip.reset();
                            app.gallery.focus = app
                                .gallery
                                .active
                                .as_ref()
                                .and_then(|(p, _)| app.gallery.files.iter().position(|f| f == p))
                                .unwrap_or(0);
                            app.gallery.show(&ui, 0, &app.prefs.config);
                            persist(app)
                        }),
                        Ok(_) => view.set_status("No PNG or JPEG images in that folder".into()),
                        Err(e) => view.set_status(e.into()),
                    }
                });
            })
            .is_err()
        {
            view.set_busy(false);
            if let Err(e) = ui.show() {
                eprintln!("Cannot reopen wallpaper gallery: {e}");
            }
            view.set_status("Could not open folder picker".into());
        }
    });
    let target = ui.as_weak();
    ui.global::<Gallery>().on_apply(move |index| {
        let Some(ui) = target.upgrade() else { return };
        let view = ui.global::<Gallery>();
        if demo || view.get_busy() {
            return;
        }
        with_app(|app| {
            if index < 0 {
                app.gallery.clear();
                app.gallery.sync(&view);
                view.set_status("".into());
                app.gallery.message = "";
                return persist(app);
            }
            let Some(path) = app.gallery.files.get(app.gallery.focus).cloned() else {
                return Ok(());
            };
            let Some(frame) = frame(&app.prefs.config, &path) else {
                view.set_status("Display unavailable or too large".into());
                return Ok(());
            };
            view.set_busy(true);
            view.set_status("Preparing wallpaper…".into());
            let gallery = &mut app.gallery;
            if gallery
                .strip
                .show(
                    &ui,
                    &gallery.files,
                    gallery.focus,
                    Some(frame),
                    Some(std::sync::Arc::downgrade(&gallery.lifetime)),
                )
                .is_err()
            {
                view.set_busy(false);
                view.set_status("Could not load wallpaper".into());
            } else {
                gallery.applying = true;
            }
            Ok(())
        });
    });
}

#[test]
fn gallery_only_lists_visible_local_images() {
    let root = std::env::current_dir()
        .unwrap()
        .join(format!("target/gallery-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    for name in ["B.png", "A.JPEG", ".hidden.jpg", "list.txt"] {
        std::fs::write(root.join(name), []).unwrap();
    }
    std::os::unix::fs::symlink(root.join("B.png"), root.join("link.png")).unwrap();
    assert_eq!(
        scan(&root).unwrap(),
        [root.join("A.JPEG"), root.join("B.png")]
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn enter_applies_only_a_ready_selection_once() {
    use slint::{
        ModelRc, VecModel,
        platform::{Key, WindowEvent},
    };
    let window = crate::popup::test_window();
    let ui = Controls::new().unwrap();
    let gallery = ui.global::<Gallery>();
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let calls = count.clone();
    gallery.on_apply(move |index| {
        assert_eq!(index, 0);
        calls.set(calls.get() + 1);
    });
    ui.show().unwrap();
    ui.set_gallery_open(true);
    let enter = || {
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Return.into(),
        })
    };
    enter();
    gallery.set_total(1);
    gallery.set_previews(ModelRc::new(VecModel::from(vec![crate::Slide {
        center: Image::from_rgba8(slint::SharedPixelBuffer::new(12, 8)),
        ..Default::default()
    }])));
    gallery.set_busy(true);
    enter();
    gallery.set_busy(false);
    enter();
    window.dispatch_event(WindowEvent::KeyPressRepeated {
        text: Key::Return.into(),
    });
    gallery.set_applied(true);
    enter();
    gallery.set_applied(false);
    ui.set_gallery_open(false);
    enter();
    assert_eq!(count.get(), 1);
}

#[test]
fn restored_profile_tracks_paths_and_skips_unreadable_fallbacks() -> Result<()> {
    let dir = std::env::current_dir()?.join(format!("target/restore-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let path = dir.join("profile.toml");
    std::fs::write(&path, crate::config::DEFAULT)?;
    let mut prefs = crate::Preferences::load(Some(&path))?;
    prefs.config.light = true;
    std::fs::write(dir.join("a.png"), [])?;
    let picture = image::RgbImage::new(8, 8);
    picture.save(dir.join("b.png"))?;
    let chosen = dir.join("c.png");
    picture.save(&chosen)?;
    prefs.save_wallpaper(Some(&path), Some(dir.clone()), Some(chosen.clone()))?;
    let loaded = crate::Preferences::load(Some(&path))?.config;
    assert!(!loaded.light);
    assert_eq!(loaded.wallpaper_folder.as_ref(), Some(&dir));
    let restore = || remembered(&dir, loaded.wallpaper_file.as_deref(), (8, 8));
    let (files, i, image, note) = restore();
    assert_eq!(files[i], chosen);
    assert!(image.is_some() && note.is_empty());
    std::fs::remove_file(chosen)?;
    let (files, i, image, note) = restore();
    assert_eq!(files[i], dir.join("b.png"));
    assert!(image.is_some() && !note.is_empty());
    prefs.save_wallpaper(Some(&path), Some(dir.clone()), None)?;
    assert!(
        crate::Preferences::load(Some(&path))?
            .config
            .wallpaper_file
            .is_none()
    );
    std::fs::remove_dir_all(&dir)?;
    assert!(!restore().3.is_empty());
    Ok(())
}

#[test]
fn navigation_survives_focus_return_and_pending_apply() {
    use slint::platform::{Key, WindowEvent};
    let window = crate::popup::test_window();
    let ui = Controls::new().unwrap();
    ui.show().unwrap();
    ui.set_gallery_open(true);
    let view = ui.global::<Gallery>();
    view.set_total(4);
    view.set_busy(true);
    let steps = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let recorded = steps.clone();
    view.on_browse(move |step| recorded.borrow_mut().push(step));
    window.dispatch_event(WindowEvent::WindowActiveChanged(false));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui.invoke_focus_menu();
    for key in [
        Key::RightArrow,
        Key::UpArrow,
        Key::LeftArrow,
        Key::DownArrow,
        Key::Escape,
    ] {
        window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    }
    assert_eq!(*steps.borrow(), [0, 1, -1, -1, 1]);
    assert!(!ui.get_gallery_open());
}
