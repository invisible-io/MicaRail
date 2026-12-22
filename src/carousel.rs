//! Only the visible strip is decoded. One worker follows the latest selection.
use crate::{Controls, Gallery, Slide, photo, with_app};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::{collections::VecDeque, path::PathBuf, sync::mpsc};

type Pixels = SharedPixelBuffer<Rgba8Pixel>;
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub path: PathBuf,
    pub output: u32,
    pub size: (u32, u32),
}

struct Batch {
    target: slint::Weak<Controls>,
    folder: u64,
    jobs: VecDeque<(usize, PathBuf)>,
    frame: Option<Frame>,
    apply: Option<std::sync::Weak<()>>,
}

// Hold just one display-sized buffer, and reuse the focused preview's decode.
#[derive(Default)]
struct Staging {
    original: Option<(PathBuf, image::DynamicImage)>,
    ready: Option<(Frame, Pixels)>,
}

impl Staging {
    fn prepare(&mut self, frame: &Frame) -> Option<Pixels> {
        if let Some((key, pixels)) = &self.ready
            && key == frame
        {
            return Some(pixels.clone());
        }
        self.ready = None;
        let source = match self.original.take() {
            Some((path, image)) if path == frame.path => image,
            _ => photo::load(&frame.path).ok()?,
        };
        let pixels = photo::resize(&source, frame.size.0, frame.size.1, false);
        self.ready = Some((frame.clone(), pixels.clone()));
        Some(pixels)
    }
}

#[derive(Default)]
pub struct Strip {
    cache: VecDeque<(usize, Slide)>,
    worker: Option<mpsc::Sender<Batch>>,
    folder: u64,
    visible: Vec<usize>,
}

// Clip an upright image to a slanted silhouette, without shearing its contents.
fn mask(source: &Pixels, width: usize) -> Pixels {
    let h = source.height() as usize;
    let stride = source.width() as usize;
    let mut tile = Pixels::new(width as u32, h as u32);
    for (y, row) in tile.make_mut_slice().chunks_exact_mut(width).enumerate() {
        let start = y * stride + (stride - width) / 2;
        let edge = 48. * (1. - y as f32 / (h - 1) as f32);
        let dy = (10. - y.min(h - 1 - y) as f32).max(0.);
        let inset = 10. - (100. - dy * dy).sqrt();
        let left = edge + inset;
        let right = edge + width as f32 - 48. - inset;
        for (x, p) in row.iter_mut().enumerate() {
            let alpha = ((x as f32 + 1. - left).min(right - x as f32)).clamp(0., 1.);
            *p = source.as_slice()[start + x];
            p.a = (p.a as f32 * alpha) as u8;
        }
    }
    tile
}

fn preview(source: &image::DynamicImage) -> (Pixels, Pixels) {
    let pixels = photo::resize(source, 512, 320, true);
    (mask(&pixels, 512), mask(&pixels, 152))
}

fn loader(rx: mpsc::Receiver<Batch>) {
    let mut previous_folder = None;
    let mut staging = Staging::default();
    loop {
        // Release large staging buffers when browsing stops.
        let mut batch = if staging.ready.is_some() || staging.original.is_some() {
            match rx.recv_timeout(std::time::Duration::from_secs(30)) {
                Ok(batch) => batch,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    staging = Staging::default();
                    continue;
                }
            }
        } else if let Ok(batch) = rx.recv() {
            batch
        } else {
            return;
        };
        loop {
            while batch.apply.is_none()
                && let Ok(latest) = rx.try_recv()
            {
                batch = latest;
            }
            if staging.original.as_ref().is_some_and(|(path, _)| {
                batch.frame.as_ref().is_none_or(|frame| frame.path != *path)
            }) {
                staging.original = None;
            }
            if previous_folder != Some(batch.folder) {
                staging = Staging::default();
                previous_folder = Some(batch.folder);
            }
            if let Some(lifetime) = batch.apply.take()
                && let Some(frame) = batch.frame.take()
            {
                // A confirmed change belongs to the collection even after the popup closes.
                let pixels = staging.prepare(&frame);
                let _ = slint::invoke_from_event_loop(move || {
                    if lifetime.upgrade().is_some() {
                        crate::wallpaper::finish(frame, pixels);
                    }
                });
            }
            let Some((index, path)) = batch.jobs.pop_front() else {
                // Debounce browsing. A confirmation skips the idle wait entirely.
                if let Some(frame) = &batch.frame {
                    match rx.recv_timeout(std::time::Duration::from_millis(100)) {
                        Ok(next) => {
                            batch = next;
                            continue;
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            staging.prepare(frame);
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                break;
            };
            let target = &batch.target;
            let generation = batch.folder;
            let images = photo::load(&path).ok().map(|source| {
                let pair = preview(&source);
                if batch.frame.as_ref().is_some_and(|f| f.path == path) {
                    staging.original = Some((path, source));
                }
                pair
            });
            if target
                .upgrade_in_event_loop(move |ui| {
                    with_app(|app| {
                        let strip = &mut app.gallery.strip;
                        if generation != strip.folder {
                            return Ok(());
                        }
                        let slide = match images {
                            Some((center, side)) => Slide {
                                center: Image::from_rgba8(center),
                                side: Image::from_rgba8(side),
                                failed: false,
                            },
                            None => Slide {
                                failed: true,
                                ..Default::default()
                            },
                        };
                        strip.cache.retain(|(id, _)| *id != index);
                        strip.cache.push_front((index, slide.clone()));
                        strip.cache.truncate(12);
                        let model = ui.global::<Gallery>().get_previews();
                        for (slot, id) in strip.visible.iter().enumerate() {
                            if *id == index && slot < model.row_count() {
                                model.set_row_data(slot, slide.clone());
                            }
                        }
                        Ok(())
                    });
                })
                .is_err()
            {
                break;
            }
        }
    }
}

fn indices(count: usize, focus: usize) -> Vec<usize> {
    let n = count.min(5);
    (0..n)
        .map(|i| (focus + count + i - n / 2) % count)
        .collect()
}

impl Strip {
    pub fn reset(&mut self) {
        self.cache.clear();
        self.folder = self.folder.wrapping_add(1);
    }
    pub fn show(
        &mut self,
        ui: &Controls,
        files: &[PathBuf],
        focus: usize,
        frame: Option<Frame>,
        apply: Option<std::sync::Weak<()>>,
    ) -> crate::Result<()> {
        self.visible = indices(files.len(), focus);
        let mut jobs = VecDeque::new();
        let slots = self
            .visible
            .iter()
            .map(|&id| {
                if let Some(pos) = self.cache.iter().position(|(i, _)| *i == id)
                    && let Some(entry) = self.cache.remove(pos)
                {
                    let slide = entry.1.clone();
                    self.cache.push_front(entry);
                    return slide;
                }
                jobs.push_back((id, files[id].clone()));
                Slide::default()
            })
            .collect::<Vec<_>>();
        let view = ui.global::<Gallery>();
        view.set_previews(ModelRc::new(VecModel::from(slots)));
        let center = self.visible.len() / 2;
        view.set_selected(center as i32);
        jobs.make_contiguous().sort_by_key(|(id, _)| {
            self.visible
                .iter()
                .position(|v| v == id)
                .unwrap_or_default()
                .abs_diff(center)
        });
        if self.worker.is_none() {
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("wallpaper-strip".into())
                .spawn(move || loader(rx))?;
            self.worker = Some(tx);
        }
        if let Some(tx) = &self.worker {
            tx.send(Batch {
                target: ui.as_weak(),
                folder: self.folder,
                jobs,
                frame,
                apply,
            })
            .map_err(|_| "Preview worker stopped")?;
        }
        Ok(())
    }
}

#[test]
fn strip_wraps_without_duplicates_and_keeps_the_center_upright() {
    assert!(indices(0, 0).is_empty());
    assert_eq!(indices(2, 0), [1, 0]);
    assert_eq!(indices(6, 5), [3, 4, 5, 0, 1]);
    let mut src = Pixels::new(512, 320);
    src.make_mut_slice().fill(Rgba8Pixel::new(10, 20, 30, 255));
    let tile = mask(&src, 152);
    assert_eq!(tile.as_slice()[0].a, 0);
    assert_eq!(tile.as_slice()[76].a, 255);
    assert_eq!(tile.as_slice()[319 * 152 + 151].a, 0);
}

#[test]
fn prepared_frame_is_reused_only_for_the_matching_target() {
    let frame = Frame {
        path: PathBuf::from("fixture.jpg"),
        output: 1,
        size: (96, 60),
    };
    let mut staging = Staging {
        original: Some((frame.path.clone(), image::DynamicImage::new_rgb8(160, 100))),
        ready: None,
    };
    let first = staging.prepare(&frame).unwrap();
    assert!(staging.original.is_none());
    let second = staging.prepare(&frame).unwrap();
    assert_eq!(first.as_slice().as_ptr(), second.as_slice().as_ptr());
    let other = Frame { output: 2, ..frame };
    assert!(staging.prepare(&other).is_none());
}
