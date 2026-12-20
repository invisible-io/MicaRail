//! Session-local, opt-in gallery. Keep only one page of previews in memory.
use crate::{Controls, Gallery, Result, Wallpaper, photo, portal, with_app};
use slint::{ComponentHandle, Image, ModelRc, VecModel};
use slintlu::{Anchors, ExclusiveZone, KeyboardMode, Layer, LayerConfig, SurfaceRole};
use std::path::{Path, PathBuf};

const PAGE: usize = 4;

#[derive(Default)]
pub struct Collection {
    files: Vec<PathBuf>,
    first: usize,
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

impl Collection {
    fn sync(&self, view: &Gallery<'_>) {
        view.set_more(self.first + PAGE < self.files.len());
        view.set_earlier(self.first > 0);
        view.set_total(self.files.len() as i32);
        view.set_first(self.first as i32);
        view.set_active(
            self.active
                .as_ref()
                .map(|(p, _)| filename(p))
                .unwrap_or_default(),
        );
        view.set_applied(
            self.active
                .as_ref()
                .and_then(|(p, _)| {
                    self.files[self.first..]
                        .iter()
                        .take(PAGE)
                        .position(|f| f == p)
                })
                .map_or(-1, |i| i as i32),
        );
    }

    fn show(&mut self, ui: &Controls, page: i32) {
        let view = ui.global::<Gallery>();
        if view.get_busy() {
            return;
        }
        if page > 0 && self.first + PAGE < self.files.len() {
            self.first += PAGE;
        }
        if page < 0 {
            self.first = self.first.saturating_sub(PAGE);
        }
        self.sync(&view);
        if self.files.is_empty() {
            return;
        }
        let files = self.files[self.first..]
            .iter()
            .take(PAGE)
            .cloned()
            .collect::<Vec<_>>();
        let target = ui.as_weak();
        view.set_busy(true);
        view.set_status("Loading previews…".into());
        let load = std::thread::Builder::new()
            .name("wallpaper-previews".into())
            .spawn(move || {
                let images = files
                    .iter()
                    .map(|p| photo::decode(p, 720, 450).ok())
                    .collect::<Vec<_>>();
                let _ = target.upgrade_in_event_loop(move |ui| {
                    let view = ui.global::<Gallery>();
                    let names = files.iter().map(|p| filename(p)).collect::<Vec<_>>();
                    let previews = images
                        .into_iter()
                        .map(|img| img.map(Image::from_rgba8).unwrap_or_default())
                        .collect::<Vec<_>>();
                    view.set_names(ModelRc::new(VecModel::from(names)));
                    view.set_previews(ModelRc::new(VecModel::from(previews)));
                    view.set_selected(view.get_applied().max(0));
                    view.set_busy(false);
                    view.set_status("".into());
                });
            });
        if load.is_err() {
            view.set_busy(false);
            view.set_previews(ModelRc::default());
            view.set_names(ModelRc::default());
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
                app.gallery.show(&ui, page);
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
                            app.gallery.first = 0;
                            app.gallery.show(&ui, 0);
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
            let Some(path) = app.gallery.files[app.gallery.first..]
                .get(index as usize)
                .cloned()
            else {
                return Ok(());
            };
            let Some(output) = slintlu::outputs().into_iter().find(|o| {
                app.prefs
                    .config
                    .output
                    .as_ref()
                    .is_none_or(|name| name == &o.name)
            }) else {
                view.set_status("Display unavailable".into());
                return Ok(());
            };
            let (w, h) = (output.width.max(1) as u32, output.height.max(1) as u32);
            if w.saturating_mul(h) > 16_777_216 {
                view.set_status("Display too large".into());
                return Ok(());
            }
            let scale = output.scale_factor.max(1) as u32;
            let (w, h) = if (w * h).saturating_mul(scale).saturating_mul(scale) <= 16_777_216 {
                (w * scale, h * scale)
            } else {
                (w, h)
            };
            let weak = ui.as_weak();
            view.set_busy(true);
            view.set_status("Preparing wallpaper…".into());
            let job = std::thread::Builder::new()
                .name("wallpaper".into())
                .spawn(move || {
                    let decoded = photo::decode(&path, w, h).ok();
                    let _ = weak.upgrade_in_event_loop(move |ui| {
                        let view = ui.global::<Gallery>();
                        view.set_busy(false);
                        if !ui.get_gallery_open() {
                            return;
                        }
                        with_app(|app| {
                            let applied = decoded.is_some_and(|pixels| {
                                app.gallery
                                    .apply(
                                        path,
                                        Image::from_rgba8(pixels),
                                        output.id,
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
                    });
                });
            if job.is_err() {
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
