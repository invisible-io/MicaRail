//! Draw fill and hairline with the same coverage. The software renderer can
//! otherwise leave rectangular gradient pixels outside rounded borders.
use slint::{Color, Image, Rgba8Pixel, SharedPixelBuffer};

fn mix(a: Color, b: Color, t: f32) -> Color {
    let channel = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color::from_argb_u8(
        channel(a.alpha(), b.alpha()),
        channel(a.red(), b.red()),
        channel(a.green(), b.green()),
        channel(a.blue(), b.blue()),
    )
}

fn pixel(color: Color, coverage: f32) -> Rgba8Pixel {
    let a = (color.alpha() as f32 * coverage).round() as u8;
    let channel = |x: u8| ((u16::from(x) * u16::from(a) + 127) / 255) as u8;
    Rgba8Pixel::new(
        channel(color.red()),
        channel(color.green()),
        channel(color.blue()),
        a,
    )
}

fn raster(key: &Key) -> SharedPixelBuffer<Rgba8Pixel> {
    let Key {
        width,
        height,
        radius,
        top,
        bottom,
        rim,
        split,
        polished,
        ..
    } = *key;
    let radius = radius.clamp(0., width.min(height) as f32 / 2.);
    let corner = (radius.ceil() as usize).max(1).min(width as usize);
    let mut buffer = SharedPixelBuffer::new(width, height);
    for (y, row) in buffer
        .make_mut_slice()
        .chunks_exact_mut(width as usize)
        .enumerate()
    {
        let t = y as f32 / height.saturating_sub(1).max(1) as f32;
        // The editor's reflected light is strongest at the lip. Fade it
        // quickly into the reading area. No sampling of the desktop.
        let fill = mix(
            top,
            bottom,
            if polished { 1. - (1. - t).powi(4) } else { t },
        );
        let light = if polished {
            0.26 + 0.74 * (1. - t).powi(3)
        } else {
            1.
        };
        let shade = |x: usize| {
            if x < split as usize {
                let tint = if fill.green() > 128 { 0.06 } else { 0.17 };
                mix(fill, Color::from_argb_u8(fill.alpha(), 0, 0, 0), tint)
            } else {
                fill
            }
        };
        let edge = |base: Color, amount: f32| {
            let tint = Color::from_argb_u8(base.alpha(), rim.red(), rim.green(), rim.blue());
            mix(base, tint, amount * rim.alpha() as f32 / 255.)
        };
        let dy = y.min(height as usize - 1 - y) as f32 + 0.5;
        let (left, right) = row.split_at_mut((split as usize).min(width as usize));
        let highlight = |depth: f32, strength: f32| {
            let hairline = (1.5 - depth).clamp(0., 1.);
            if polished {
                let bevel = (1. - depth / 6.).clamp(0., 1.).powi(2);
                strength * (hairline + 0.24 * bevel).min(1.)
            } else {
                hairline
            }
        };
        let line = highlight(dy, light);
        left.fill(pixel(edge(shade(0), line), 1.));
        right.fill(pixel(edge(fill, line), 1.));
        let bevel = if polished { 6.min(corner) } else { 1 };
        for x in 0..if dy > radius { bevel } else { corner } {
            let dx = x as f32 + 0.5;
            // A cubic superellipse meets each straight side with zero curvature.
            // Normalize the implicit distance by its gradient for a one-pixel rim.
            let (u, v) = ((radius - dx).max(0.), (radius - dy).max(0.));
            let depth = if u == 0. || v == 0. {
                dx.min(dy)
            } else {
                let (u2, v2) = (u * u, v * v);
                (radius * radius * radius - u2 * u - v2 * v) / (3. * (u2 * u2 + v2 * v2).sqrt())
            };
            let coverage = (depth + 0.5).clamp(0., 1.);

            for column in [x, row.len() - x - 1] {
                row[column] = pixel(edge(shade(column), highlight(depth, light)), coverage);
            }
        }
    }
    buffer
}

#[derive(PartialEq)]
struct Key {
    width: u32,
    height: u32,
    radius: f32,
    top: Color,
    bottom: Color,
    rim: Color,
    split: u32,
    polished: bool,
    slices: [u16; 4],
}

impl Key {
    // Stretch only identical rows/columns. Slint scales nine-slice edges in logical
    // pixels, so retain the original physical-pixel raster on scaled outputs.
    fn compact(&mut self, scale: f32) {
        if scale != 1. {
            return;
        }
        let edge = self.radius.ceil().max(1.) as u16;
        let span = 2 * u32::from(edge) + 2;
        // Preserve the sidebar and the two bevels. Only the flat columns
        // between the split and the right edge are interchangeable.
        if let Ok(left) = u16::try_from(self.split.max(u32::from(edge))) {
            let width = u32::from(left) + u32::from(edge) + 2;
            if self.width > width {
                self.width = width;
                self.slices[1] = edge;
                self.slices[3] = left;
            }
        }
        if !self.polished && self.top == self.bottom && self.height > span {
            self.height = span;
            self.slices[0] = edge;
            self.slices[2] = edge;
        }
    }
}

// A short LRU also serves recreated popups. Bound total pixels on high-DPI displays.
#[derive(Default)]
struct Surfaces(std::collections::VecDeque<(Key, Image)>);
impl Surfaces {
    fn get(&mut self, key: Key) -> Image {
        if let Some(i) = self.0.iter().position(|(k, _)| *k == key)
            && let Some(entry) = self.0.remove(i)
        {
            let image = entry.1.clone();
            self.0.push_front(entry);
            return image;
        }
        let mut image = Image::from_rgba8_premultiplied(raster(&key));
        let [top, right, bottom, left] = key.slices;
        image.set_nine_slice_edges(top, right, bottom, left);
        // A single editor can visit dozens of colors before it closes.
        // Its previous tint is obsolete even at fractional scale.
        if key.polished && key.split != 0 {
            self.0.retain(|(old, _)| !old.polished || old.split == 0);
        }
        self.0.push_front((key, image.clone()));
        while self.0.len() > 12
            || self.0.iter().map(|(k, _)| k.width * k.height).sum::<u32>() > 4_194_304
        {
            self.0.pop_back();
        }
        image
    }
}

pub fn bind(theme: &crate::Theme<'_>) {
    theme.on_backdrop(|w, h, r, top, bottom, rim, split, scale, polished| {
        let (width, height) = (w.round() as u32, h.round() as u32);
        if width == 0 || height == 0 || width.saturating_mul(height) > 16_777_216 {
            return Image::default();
        }
        thread_local! { static CACHE: std::cell::RefCell<Surfaces> = std::cell::RefCell::default(); }
        let mut key = Key {
            width,
            height,
            radius: r,
            top,
            bottom,
            rim,
            split: split.round() as u32,
            polished,
            slices:[0;4],
        };
        key.compact(scale);
        CACHE.with_borrow_mut(|cache| cache.get(key))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stretch_preserves_splits_gradients_and_scaled_corners() {
        let mut key = Key {
            width: 680,
            height: 560,
            radius: 20.,
            top: Color::default(),
            bottom: Color::default(),
            rim: Color::default(),
            split: 182,
            polished: false,
            slices: [0; 4],
        };
        key.compact(1.25);
        assert_eq!((key.width, key.height), (680, 560));
        key.compact(1.);
        assert_eq!((key.width, key.height), (204, 42));
        key.height = 560;
        key.slices = [0; 4];
        key.split = 0;
        key.top = Color::from_rgb_u8(12, 13, 14);
        key.compact(1.);
        assert_eq!((key.width, key.height), (42, 560));
    }

    #[test]
    fn editor_stretches_only_identical_columns_and_releases_old_tints() {
        let mut key = Key {
            width: 780,
            height: 600,
            radius: 24.,
            top: Color::from_rgb_u8(40, 56, 76),
            bottom: Color::from_rgb_u8(20, 25, 30),
            rim: Color::from_argb_u8(96, 220, 230, 240),
            split: 191,
            polished: true,
            slices: [0; 4],
        };
        let full = raster(&key);
        key.compact(1.);
        assert_eq!(key.slices, [0, 24, 0, 191]);
        assert_eq!((key.width, key.height), (217, 600));
        let compact = raster(&key);
        let (rows, []) = full.as_slice().as_chunks::<780>() else {
            panic!("Incomplete full-width row");
        };
        let (compact_rows, []) = compact.as_slice().as_chunks::<217>() else {
            panic!("Incomplete compact row");
        };
        assert_eq!(rows.len(), compact_rows.len());
        for (row, short) in rows.iter().zip(compact_rows) {
            assert_eq!(row[..191], short[..191]);
            assert_eq!(row[756..], short[193..]);
            assert!(
                row[191..756]
                    .iter()
                    .all(|p| *p == short[191] && *p == short[192])
            );
        }
        let mut cache = Surfaces::default();
        for tint in 0..15 {
            cache.get(Key {
                top: Color::from_rgb_u8(tint, 20, 30),
                ..key
            });
        }
        assert_eq!(cache.0.len(), 1);
    }

    #[test]
    fn cache_tracks_appearance_and_geometry() {
        let mut cache = Surfaces::default();
        let key = |alpha, split| Key {
            width: 128,
            height: 44,
            radius: 20.,
            top: Color::from_argb_u8(alpha, 5, 8, 7),
            bottom: Color::default(),
            rim: Color::default(),
            split,
            polished: false,
            slices: [0; 4],
        };
        let first = cache.get(key(245, 0));
        assert_eq!(first, cache.get(key(245, 0)));
        assert_ne!(first, cache.get(key(244, 0)));
        assert_ne!(first, cache.get(key(245, 1)));
        assert_eq!(cache.0.len(), 3);
        for alpha in 0..50 {
            cache.get(key(alpha, 0));
        }
        assert_eq!(cache.0.len(), 12);
    }

    #[test]
    fn rounded_surfaces_keep_corners_clear_and_edges_symmetric() {
        for (width, height, r) in [
            (795, 44, 22.),
            (590, 460, 18.),
            (738, 575, 30.),
            (885, 690, 36.),
            (1180, 920, 48.),
            (994, 55, 27.5),
            (1193, 66, 33.),
            (800, 88, 44.),
        ] {
            let top = Color::from_argb_u8(231, 28, 44, 53);
            let bottom = Color::from_argb_u8(231, 20, 19, 18);
            let img = raster(&Key {
                width,
                height,
                radius: r,
                top,
                bottom,
                rim: Color::from_argb_u8(20, 255, 255, 255),
                split: 0,
                polished: false,
                slices: [0; 4],
            });
            let data = img.as_slice();
            assert_eq!(data[0].a, 0);
            assert_eq!(data[width as usize / 2].a, 231);
            assert!(data[..width as usize].iter().any(|p| p.a > 0 && p.a < 231));
            for row in data.chunks_exact(width as usize) {
                assert!(row.iter().eq(row.iter().rev()));
                assert!(row.iter().all(|p| p.a <= 231 && p.g <= 62));
            }
        }
    }
}
