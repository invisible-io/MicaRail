//! A single private, fixed-size calendar print per profile. Never modify the source.
use crate::{Calendar, Result};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

const PRINT: &[u8] = b"MicaRail calendar RGBA 416x632 v1\n";
type Pixels = SharedPixelBuffer<Rgba8Pixel>;

pub fn decode(path: &Path, width: u32, height: u32) -> Result<Pixels> {
    Ok(resize(&load(path)?, width, height, false))
}

pub fn load(path: &Path) -> Result<image::DynamicImage> {
    if !path.is_absolute() {
        return Err("Use an absolute image path".into());
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > 24 * 1024 * 1024 {
        return Err("Invalid image file".into());
    }
    let mut reader =
        image::ImageReader::new(std::io::BufReader::new(file)).with_guessed_format()?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
    ) {
        return Err("Choose PNG or JPEG".into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    use image::ImageDecoder;
    let orientation = decoder.orientation()?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > 20_000_000 {
        return Err("Image too large".into());
    }
    let mut source = image::DynamicImage::from_decoder(decoder)?;
    source.apply_orientation(orientation);
    Ok(source)
}

pub fn resize(source: &image::DynamicImage, width: u32, height: u32, preview: bool) -> Pixels {
    // Crop before resizing to bound intermediate allocations on panoramas.
    let cw = crop_span(source.width(), source.height(), width, height);
    let ch = crop_span(source.height(), source.width(), height, width);
    let cropped;
    let crop = if cw == source.width() && ch == source.height() {
        source
    } else {
        cropped = source.crop_imm(
            (source.width() - cw) / 2,
            (source.height() - ch) / 2,
            cw,
            ch,
        );
        &cropped
    };
    let pixels = if preview {
        crop.thumbnail_exact(width, height)
    } else {
        crop.resize_exact(width, height, image::imageops::FilterType::Triangle)
    }
    .into_rgba8();
    Pixels::clone_from_slice(pixels.as_raw(), width, height)
}
fn crop_span(span: u32, other: u32, width: u32, height: u32) -> u32 {
    span.min((other * width / height).max(1))
}

fn read(path: &Path) -> Result<Pixels> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let mut pixels = Pixels::new(416, 632);
    if !file.metadata()?.is_file()
        || file.metadata()?.len() != (PRINT.len() + pixels.as_bytes().len()) as u64
    {
        return Err("Invalid calendar print".into());
    }
    let mut reader = std::io::BufReader::new(file);
    let mut header = [0; PRINT.len()];
    reader.read_exact(&mut header)?;
    if header != PRINT {
        return Err("Unrecognized calendar print".into());
    }
    reader.read_exact(pixels.make_mut_bytes())?;
    Ok(pixels)
}

fn photo_lock(path: &Path) -> Result<fs::File> {
    let mut name = path.as_os_str().to_os_string();
    name.push(".lock");
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(name)?;
    if !lock.metadata()?.is_file() {
        return Err("Expected a regular calendar print lock file".into());
    }
    lock.lock()?;
    Ok(lock)
}

fn has_copy(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => Err("Expected a regular calendar print".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn store(path: &Path, pixels: &Pixels) -> Result<()> {
    let _lock = photo_lock(path)?;
    let existed = has_copy(path)?;
    let temp = path.with_extension(format!(
        "photo-{}-{}.tmp",
        std::process::id(),
        chrono::Local::now().timestamp_micros()
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| -> Result<()> {
        file.write_all(PRINT)?;
        file.write_all(pixels.as_bytes())?;
        file.sync_all()?;
        // Validate the destination again before atomically publishing the new print.
        if has_copy(path)? != existed {
            return Err("Calendar print changed while saving".into());
        }
        if existed {
            fs::rename(&temp, path)?;
        } else {
            fs::hard_link(&temp, path)?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(temp);
    result
}

fn remove_copy(path: &Path) -> Result<()> {
    let _lock = photo_lock(path)?;
    if has_copy(path)? {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub fn bind(window: &Calendar, profile: Option<PathBuf>, session: Option<Image>) {
    let path = profile.map(|p| {
        let mut name = p.into_os_string();
        name.push(".micarail-photo");
        PathBuf::from(name)
    });
    window.set_persistent_photo(path.is_some());
    if let Some(file) = path.clone() {
        let target = window.as_weak();
        window.set_photo_busy(true);
        if let Err(e) = std::thread::Builder::new()
            .name("calendar-print-read".into())
            .spawn(move || {
                let present = has_copy(&file).unwrap_or(false);
                let result = read(&file).map(Some).or_else(|e| {
                    if e.downcast_ref::<std::io::Error>()
                        .is_some_and(|err| err.kind() == std::io::ErrorKind::NotFound)
                    {
                        Ok(None)
                    } else {
                        Err(e.to_string())
                    }
                });
                let _ = target.upgrade_in_event_loop(move |win| {
                    win.set_photo_busy(false);
                    win.set_photo_copy_present(present);
                    match result {
                        Ok(Some(p)) => {
                            win.set_photo(Image::from_rgba8(p));
                            win.set_photo_copy_present(true);
                        }
                        Ok(None) => (),
                        Err(e) => {
                            eprintln!("Cannot open the calendar print: {e}");
                            win.set_photo_message("Cannot open the calendar print".into());
                        }
                    }
                });
            })
        {
            window.set_photo_busy(false);
            window.set_photo_message("Cannot load the calendar print".into());
            eprintln!("Cannot start calendar print reader: {e}");
        }
    } else if let Some(image) = session {
        window.set_photo(image);
        window.set_photo_copy_present(true);
    }
    let weak = window.as_weak();
    window.on_import_photo(move |input| {
        let Some(win) = weak.upgrade() else { return };
        if win.get_photo_busy() {
            return;
        }
        let file = path.clone();
        let target = win.as_weak();
        let input = input.to_string();
        win.set_photo_busy(true);
        win.set_photo_message("".into());
        if std::thread::Builder::new()
            .name("calendar-print".into())
            .spawn(move || {
                let result = (|| -> Result<Option<Pixels>> {
                    if input.is_empty() {
                        if let Some(file) = file {
                            remove_copy(&file)?;
                        }
                        Ok(None)
                    } else {
                        if let Some(copy) = file.as_ref()
                            && let (Ok(source), Ok(copy)) =
                                (Path::new(&input).canonicalize(), copy.canonicalize())
                            && source == copy
                        {
                            return Err("Choose an image other than the calendar copy".into());
                        }
                        let pixels = decode(Path::new(&input), 416, 632)?;
                        if let Some(file) = file {
                            store(&file, &pixels)?;
                        }
                        Ok(Some(pixels))
                    }
                })()
                .ok();
                let _ = target.upgrade_in_event_loop(move |win| {
                    win.set_photo_busy(false);
                    if let Some(print) = result {
                        let image = print.map(Image::from_rgba8);
                        win.set_photo_copy_present(image.is_some());
                        if !win.get_persistent_photo() {
                            crate::with_app(|app| {
                                app.session_photo = image.clone();
                                Ok(())
                            });
                        }
                        win.set_photo(image.unwrap_or_default());
                        win.set_editing_photo(false);
                    } else {
                        win.set_photo_message(
                            "Check the PNG or JPEG path and profile permissions".into(),
                        );
                    }
                });
            })
            .is_err()
        {
            win.set_photo_busy(false);
            win.set_photo_message("Cannot start image loader".into());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_crop_supports_both_image_formats() {
        for extension in ["png", "jpg"] {
            let path =
                std::env::temp_dir().join(format!("mica-crop-{}.{extension}", std::process::id()));
            let original = image::RgbImage::from_pixel(120, 12, image::Rgb([82u8, 120, 200]));
            let mut file = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)
                .unwrap();
            original
                .write_to(&mut file, image::ImageFormat::from_path(&path).unwrap())
                .unwrap();
            let p = decode(&path, 64, 96).unwrap();
            assert_eq!((p.width(), p.height()), (64, 96));
            assert_eq!(p.as_slice()[0].a, 255);
            fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn corrupt_print_can_be_repaired_and_removed_without_touching_original() -> Result<()> {
        let dir = PathBuf::from("target").join(format!(
            "calendar-print-test-{}-{}",
            std::process::id(),
            chrono::Local::now().timestamp_micros()
        ));
        fs::create_dir(&dir)?;
        let path = dir.join("calendar.micarail-photo");
        let original = dir.join("original.png");
        fs::write(&original, b"original bytes")?;
        let pixels = Pixels::new(416, 632);
        fs::write(&path, b"interrupted write")?;
        assert!(has_copy(&path)? && read(&path).is_err());
        store(&path, &pixels)?;
        assert_eq!(read(&path)?.as_bytes(), pixels.as_bytes());
        let mut other = Pixels::new(416, 632);
        other.make_mut_slice()[0] = Rgba8Pixel {
            r: 17,
            g: 31,
            b: 42,
            a: 255,
        };
        store(&path, &other)?;
        assert_eq!(read(&path)?.as_bytes(), other.as_bytes());
        fs::write(&path, b"damaged again")?;
        remove_copy(&path)?;
        assert!(!has_copy(&path)?);
        std::os::unix::fs::symlink(&original, &path)?;
        assert!(store(&path, &pixels).is_err());
        assert!(remove_copy(&path).is_err());
        assert_eq!(fs::read(&original)?, b"original bytes");
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
