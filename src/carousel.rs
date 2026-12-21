//! Only the visible strip is decoded. One worker follows the latest selection.
use crate::{Controls, Gallery, Slide, photo, with_app};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::mpsc,
};

type Pixels = SharedPixelBuffer<Rgba8Pixel>;
type Batch = (slint::Weak<Controls>, u64, VecDeque<(usize, PathBuf)>);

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

fn decode(path: &Path) -> Option<(Pixels, Pixels)> {
    let pixels = photo::thumbnail(path, 512, 320).ok()?;
    Some((mask(&pixels, 512), mask(&pixels, 152)))
}

fn loader(rx: mpsc::Receiver<Batch>) {
    while let Ok(mut batch) = rx.recv() {
        loop {
            while let Ok(latest) = rx.try_recv() {
                batch = latest;
            }
            let (target, folder, jobs) = &mut batch;
            let Some((index, path)) = jobs.pop_front() else {
                break;
            };
            let generation = *folder;
            let images = decode(&path);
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
    pub fn show(&mut self, ui: &Controls, files: &[PathBuf], focus: usize) -> crate::Result<()> {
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
            tx.send((ui.as_weak(), self.folder, jobs))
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
