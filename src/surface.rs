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

fn raster(
    width: u32,
    height: u32,
    radius: f32,
    top: Color,
    bottom: Color,
    rim: Color,
    split: u32,
) -> SharedPixelBuffer<Rgba8Pixel> {
    let radius = radius.clamp(0., width.min(height) as f32 / 2.);
    let corner = (radius.ceil() as usize).max(1).min(width as usize);
    let mut buffer = SharedPixelBuffer::new(width, height);
    for (y, row) in buffer
        .make_mut_slice()
        .chunks_exact_mut(width as usize)
        .enumerate()
    {
        let t = y as f32 / height.saturating_sub(1).max(1) as f32;
        let fill = mix(top, bottom, t);
        let shade = |x: usize| {
            if x < split as usize {
                mix(fill, Color::from_argb_u8(fill.alpha(), 0, 0, 0), 0.17)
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
        let line = (1.5 - dy).clamp(0., 1.);
        left.fill(pixel(edge(shade(0), line), 1.));
        right.fill(pixel(edge(fill, line), 1.));
        for x in 0..if dy > radius { 1 } else { corner } {
            let dx = x as f32 + 0.5;
            let depth = if dx >= radius || dy >= radius {
                dx.min(dy)
            } else {
                radius - ((radius - dx).powi(2) + (radius - dy).powi(2)).sqrt()
            };
            let coverage = (depth + 0.5).clamp(0., 1.);
            let stroke = (1.5 - depth).clamp(0., 1.);
            for column in [x, row.len() - x - 1] {
                row[column] = pixel(edge(shade(column), stroke), coverage);
            }
        }
    }
    buffer
}

pub fn bind(theme: &crate::Theme<'_>) {
    theme.on_backdrop(|w, h, r, top, bottom, rim, split| {
        let (width, height) = (w.round() as u32, h.round() as u32);
        if width == 0 || height == 0 || width.saturating_mul(height) > 16_777_216 {
            return Image::default();
        }
        Image::from_rgba8_premultiplied(raster(
            width,
            height,
            r,
            top,
            bottom,
            rim,
            split.round() as u32,
        ))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounded_surfaces_keep_corners_clear_and_edges_symmetric() {
        for (width, height, r) in [
            (795, 44, 22.),
            (590, 460, 18.),
            (735, 425, 22.5),
            (800, 88, 44.),
        ] {
            let top = Color::from_argb_u8(231, 28, 44, 53);
            let bottom = Color::from_argb_u8(231, 20, 19, 18);
            let img = raster(
                width,
                height,
                r,
                top,
                bottom,
                Color::from_argb_u8(20, 255, 255, 255),
                0,
            );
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
