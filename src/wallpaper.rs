//! Session-local, opt-in gallery. Preview work stays on the carousel worker.
use crate::{Controls, Gallery, Result, Wallpaper, carousel::Frame, portal, with_app};
use slint::{ComponentHandle, Image};
use slintlu::{Anchors, ExclusiveZone, KeyboardMode, Layer, LayerConfig, SurfaceRole};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Collection {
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

pub fn finish(
    ui: &Controls,
    target: Frame,
    pixels: Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>,
) {
    let view = ui.global::<Gallery>();
    view.set_busy(false);
    if !ui.get_gallery_open() {
        return;
    }
    with_app(|app| {
        if app.gallery.files.get(app.gallery.focus) != Some(&target.path)
            || frame(&app.prefs.config, &target.path).as_ref() != Some(&target)
        {
            view.set_status("Display or selection changed".into());
            return Ok(());
        }
        let applied = pixels.is_some_and(|pixels| {
            app.gallery
                .apply(
                    target.path,
                    Image::from_rgba8(pixels),
                    target.output,
                    app.prefs.config.motion,
                )
                .is_ok()
        });
        app.gallery.sync(&view);
        view.set_status(
            if applied {
                ""
            } else {
                "Cannot apply this image"
            }
            .into(),
        );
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
        if view.get_busy() || self.files.is_empty() {
            return;
        }
        self.focus = (self.focus as i64 + step as i64).rem_euclid(self.files.len() as i64) as usize;
        self.sync(&view);
        view.set_status("".into());
        let prepare = if !view.get_applied() && !ui.global::<crate::Theme>().get_simulated() {
            frame(config, &self.files[self.focus])
        } else {
            None
        };
        if self
            .strip
            .show(ui, &self.files, self.focus, prepare, false)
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
        let weak = ui.as_weak();
        if std::thread::Builder::new()
            .name("wallpaper-folder".into())
            .spawn(move || {
                let files = portal::choose_folder()
                    .and_then(|path| scan(&path))
                    .map_err(|e| e.to_string());
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    let view = ui.global::<Gallery>();
                    view.set_busy(false);
                    match files {
                        Ok(files) if !files.is_empty() => with_app(|app| {
                            app.gallery.files = files;
                            app.gallery.strip.reset();
                            app.gallery.focus = app
                                .gallery
                                .active
                                .as_ref()
                                .and_then(|(p, _)| app.gallery.files.iter().position(|f| f == p))
                                .unwrap_or(0);
                            app.gallery.show(&ui, 0, &app.prefs.config);
                            Ok(())
                        }),
                        Ok(_) => view.set_status("No PNG or JPEG images in that folder".into()),
                        Err(e) => view.set_status(e.into()),
                    }
                });
            })
            .is_err()
        {
            view.set_busy(false);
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
                return Ok(());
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
                .show(&ui, &gallery.files, gallery.focus, Some(frame), true)
                .is_err()
            {
                view.set_busy(false);
                view.set_status("Could not load wallpaper".into());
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
