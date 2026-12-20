//! Resolve application icons from desktop entries and XDG data directories.
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

// Only accessed on the IPC thread. Cache misses as well as successful lookups.
#[derive(Default)]
pub struct Cache {
    entries: std::cell::RefCell<HashMap<String, Option<PathBuf>>>,
}

impl Cache {
    pub fn visible(
        &self,
        desktop: &crate::desktop::Desktop,
        aliases: &std::collections::BTreeMap<String, String>,
    ) -> HashMap<u64, PathBuf> {
        let mut entries = self.entries.borrow_mut();
        desktop
            .spaces
            .iter()
            .filter_map(|space| {
                let app = desktop.app_id(space.id)?;
                let id = aliases.get(app).map_or(app, String::as_str);
                if entries.len() >= 128 && !entries.contains_key(id) {
                    entries.clear();
                }
                if !entries.contains_key(id) {
                    entries.insert(id.to_owned(), resolve(id));
                }
                Some((space.id, entries.get(id)?.clone()?))
            })
            .collect()
    }
}

#[derive(Clone)]
struct Entry {
    icon: String,
    name: Option<String>,
}

type Index = (Vec<PathBuf>, HashMap<String, Entry>);
static INDEX: OnceLock<Index> = OnceLock::new();

pub fn display_name(id: &str) -> &str {
    if let Some((_, entries)) = INDEX.get()
        && let Some(name) = entries.get(&normalized(id)).and_then(|e| e.name.as_deref())
    {
        return name;
    }
    match id {
        "java-lang-Thread" => "Java",
        _ => id.rsplit('.').next().unwrap_or(id),
    }
}

fn index() -> &'static Index {
    INDEX.get_or_init(|| {
        let mut roots = Vec::new();
        if let Some(home) = env::var_os("XDG_DATA_HOME").filter(|p| Path::new(p).is_absolute()) {
            roots.push(PathBuf::from(home));
        } else if let Some(home) = env::var_os("HOME") {
            roots.push(PathBuf::from(home).join(".local/share"));
        }
        match env::var_os("XDG_DATA_DIRS") {
            Some(value) => roots.extend(env::split_paths(&value).filter(|p| p.is_absolute())),
            None => roots.extend([
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share"),
            ]),
        }
        let entries = desktop_index(&roots);
        (roots, entries)
    })
}

fn resolve(id: &str) -> Option<PathBuf> {
    let id = id.strip_suffix(".desktop").unwrap_or(id);
    if !valid_name(id) {
        return None;
    }
    let (roots, entries) = index();
    let name = entries
        .get(&normalized(id))
        .map_or(id, |entry| entry.icon.as_str());
    installed_icon(name, roots)
        .or_else(|| (name != id).then(|| installed_icon(id, roots)).flatten())
}

pub(crate) fn application_icon(icon: &str, id: &str) -> Option<PathBuf> {
    let (roots, _) = index();
    installed_icon(icon, roots).or_else(|| resolve(id))
}

fn installed_icon(name: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    static LOOKUP: OnceLock<slintlu::icons::IconLookup> = OnceLock::new();
    if !valid_name(name) && !Path::new(name).is_absolute() {
        return None;
    }
    LOOKUP
        .get_or_init(|| slintlu::icons::IconLookup::new(None))
        .lookup(name, 96)
        .filter(|path| is_image(path))
        .or_else(|| find_file(name, roots))
}

pub fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 255
        && !name.contains(['/', '\\', '\0'])
        && name != "."
        && name != ".."
}

fn normalized(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(crate) fn files_under(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_file() {
            out.push(path);
        } else if depth > 0 && fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_dir()) {
            files_under(&path, depth - 1, out);
        }
    }
}

fn desktop_entry(path: &Path) -> Option<(Vec<String>, Entry)> {
    let text = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut icon = None;
    let mut name = None;
    let mut keys = vec![normalized(path.file_stem()?.to_str()?)];
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry {
            if let Some(value) = line.strip_prefix("Name=") {
                name = Some(value.trim().to_owned());
            } else if let Some(value) = line.strip_prefix("Icon=") {
                icon = Some(value.trim().to_owned());
            } else if let Some(value) = line.strip_prefix("StartupWMClass=") {
                keys.push(normalized(value.trim()));
            }
        }
    }
    icon.filter(|value| !value.is_empty())
        .map(|icon| (keys, Entry { icon, name }))
}

fn desktop_index(roots: &[PathBuf]) -> HashMap<String, Entry> {
    let mut index = HashMap::new();
    for root in roots {
        let mut files = Vec::new();
        files_under(&root.join("applications"), 4, &mut files);
        for entry in files
            .into_iter()
            .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
        {
            if let Some((keys, icon)) = desktop_entry(&entry) {
                for key in keys.into_iter().filter(|key| !key.is_empty()) {
                    index.entry(key).or_insert_with(|| icon.clone());
                }
            }
        }
    }
    index
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png") || e.eq_ignore_ascii_case("svg"))
}

#[cfg(test)]
fn resolve_in(id: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    if !valid_name(id) {
        return None;
    }
    let entries = desktop_index(roots);
    let name = entries
        .get(&normalized(id))
        .map(|entry| entry.icon.as_str())
        .unwrap_or(id);
    find_file(name, roots)
}

fn find_file(name: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    let path = Path::new(name);
    if path.is_absolute() {
        return (path.is_file() && is_image(path)).then(|| path.to_path_buf());
    }
    if !valid_name(name) {
        return None;
    }
    let name = name
        .strip_suffix(".png")
        .or_else(|| name.strip_suffix(".svg"))
        .unwrap_or(name);
    let sizes = [
        "scalable", "128x128", "256x256", "512x512", "64x64", "48x48", "32x32", "24x24", "16x16",
    ];
    for root in roots {
        let icon_root = root.join("icons");
        let mut themes: Vec<_> = fs::read_dir(&icon_root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        themes.sort_by_key(|path| {
            (
                path.file_name().is_none_or(|name| name != "hicolor"),
                path.clone(),
            )
        });
        for theme in themes {
            for size in sizes {
                for directory in [
                    theme.join(size).join("apps"),
                    theme
                        .join("apps")
                        .join(size.split_once('x').map_or(size, |(n, _)| n)),
                ] {
                    for extension in ["png", "svg"] {
                        let candidate = directory.join(format!("{name}.{extension}"));
                        if candidate.is_file() {
                            return Some(candidate);
                        }
                    }
                }
            }
        }
        for extension in ["png", "svg"] {
            let candidate = root.join("pixmaps").join(format!("{name}.{extension}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

// Normalize the visible artwork once, not on every workspace notification. Keep
// the aspect ratio even for wide marks and icons with asymmetric transparent padding.
fn square(
    source: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    let (w, h) = (source.width() as usize, source.height() as usize);
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0usize, 0usize);
    for (i, p) in source.as_slice().iter().enumerate() {
        if p.a > 0 {
            let (x, y) = (i % w, i / w);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
    }
    if right == 0 {
        return None;
    }
    let (width, height) = (right - left, bottom - top);
    let side = width.max(height);
    if w == side && h == side {
        return Some(source.clone());
    }
    let mut buffer = slint::SharedPixelBuffer::new(side as u32, side as u32);
    let offset = (side - height) / 2 * side + (side - width) / 2;
    for y in 0..height {
        let start = (top + y) * w + left;
        let dest = offset + y * side;
        buffer.make_mut_slice()[dest..dest + width]
            .copy_from_slice(&source.as_slice()[start..start + width]);
    }
    Some(buffer)
}

pub(crate) type Pixels = slint::SharedPixelBuffer<slint::Rgba8Pixel>;

fn fit(source: Pixels, side: u32) -> Option<Pixels> {
    if source.width() == side {
        return Some(source);
    }
    // Interpolate premultiplied channels to keep transparent edges free of halos.
    let input = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(
        source.width(),
        source.height(),
        source.as_bytes(),
    )?;
    let mut pixels =
        image::imageops::resize(&input, side, side, image::imageops::FilterType::Lanczos3);
    // Negative filter lobes can push a color channel above the filtered alpha.
    for p in pixels.pixels_mut() {
        let alpha = p[3];
        for channel in &mut p.0[..3] {
            *channel = (*channel).min(alpha);
        }
    }
    Some(Pixels::clone_from_slice(pixels.as_raw(), side, side))
}

fn vector(bytes: &[u8], side: u32) -> Option<Pixels> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).ok()?;
    let size = tree.size();
    let scale = side as f32 * 2. / size.width().max(size.height());
    let width = (size.width() * scale).ceil() as u32;
    let height = (size.height() * scale).ceil() as u32;
    let mut canvas = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut canvas.as_mut(),
    );
    Some(Pixels::clone_from_slice(canvas.data(), width, height))
}

fn artwork(path: &Path, side: u32) -> Option<Pixels> {
    let source = if path.extension()?.eq_ignore_ascii_case("svg") {
        vector(&fs::read(path).ok()?, side)?
    } else {
        let mut reader = image::ImageReader::open(path)
            .ok()?
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(2048);
        limits.max_image_height = Some(2048);
        reader.limits(limits);
        let mut rgba = reader.decode().ok()?.into_rgba8();
        for p in rgba.pixels_mut() {
            let a = u16::from(p[3]);
            for channel in &mut p.0[..3] {
                *channel = ((u16::from(*channel) * a + 127) / 255) as u8;
            }
        }
        Pixels::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height())
    };
    square(&source)
}

pub(crate) fn render(path: &Path, side: u32) -> Option<Pixels> {
    fit(artwork(path, side)?, side)
}

// Resample both resting sizes directly from the same decoded artwork.
pub(crate) fn dock_pair(path: &Path, sizes: (u32, u32)) -> Option<(Pixels, Pixels)> {
    let source = artwork(path, sizes.1)?;
    Some((fit(source.clone(), sizes.0)?, fit(source, sizes.1)?))
}

pub fn load(path: &Path, physical_size: f32) -> Option<slint::Image> {
    let side = (physical_size.round() as u32).clamp(1, 256);
    type IconCache = HashMap<(PathBuf, u32), Option<slint::Image>>;
    thread_local! {
        static IMAGES: std::cell::RefCell<IconCache> = std::cell::RefCell::default();
    }
    IMAGES.with_borrow_mut(|images| {
        let key = (path.to_owned(), side);
        if let Some(hit) = images.get(&key) {
            return hit.clone();
        }
        let icon = render(path, side).map(slint::Image::from_rgba8_premultiplied);
        if images.len() >= 96 {
            images.clear();
        }
        images.insert(key, icon.clone());
        icon
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn tiny_svg_is_rasterized_at_the_requested_density() {
        let bytes = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"><rect width="8" height="4"/></svg>"#;
        let pixels = vector(bytes, 48).unwrap();
        assert_eq!((pixels.width(), pixels.height()), (96, 48));
        let result = fit(square(&pixels).unwrap(), 48).unwrap();
        assert_eq!((result.width(), result.height()), (48, 48));
        assert_eq!(result.as_slice()[24 * 48 + 24].a, 255);
        assert_eq!(result.as_slice()[24].a, 0);
    }

    #[test]
    fn small_icons_keep_smooth_transparent_edges() {
        let mut pixels = Pixels::new(4, 4);
        for p in pixels.make_mut_slice().iter_mut().step_by(2) {
            p.r = 255;
            p.a = 255;
        }
        let icon = fit(pixels, 2).unwrap();
        assert_eq!((icon.width(), icon.height()), (2, 2));
        for p in icon.as_slice() {
            assert!(p.a > 0 && p.a < 255);
            assert_eq!(p.r, p.a);
        }
    }

    #[test]
    fn square_removes_padding_without_stretching_wide_or_tall_artwork() {
        for (w, h) in [(6, 2), (2, 6), (6, 6)] {
            let mut raw = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(12, 10);
            assert!(square(&raw).is_none());
            for y in 1..1 + h {
                for x in 3..3 + w {
                    raw.make_mut_slice()[y * 12 + x].a = 255;
                }
            }
            let icon = square(&raw).unwrap();
            assert_eq!((icon.width(), icon.height()), (6, 6));
            for (i, p) in icon.as_slice().iter().enumerate() {
                let inside = ((6 - w) / 2..(6 + w) / 2).contains(&(i % 6))
                    && ((6 - h) / 2..(6 + h) / 2).contains(&(i / 6));
                assert_eq!(p.a != 0, inside);
            }
        }
    }

    #[test]
    fn resolves_desktop_id_and_startup_class_without_executing_entries() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "icon-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        let apps = root.join("applications");
        let icons = root.join("icons/hicolor/48x48/apps");
        fs::create_dir_all(&apps).unwrap();
        fs::create_dir_all(&icons).unwrap();
        fs::write(
            apps.join("example.desktop"),
            "[Desktop Entry]\nName=Example Editor\nIcon=example-icon\nStartupWMClass=ExampleJava\nExec=never-execute\n",
        )
        .unwrap();
        assert_eq!(
            desktop_index(std::slice::from_ref(&root))["examplejava"]
                .name
                .as_deref(),
            Some("Example Editor")
        );
        let image = icons.join("example-icon.png");
        fs::write(&image, []).unwrap();
        assert_eq!(
            resolve_in("example", std::slice::from_ref(&root)),
            Some(image.clone())
        );
        assert_eq!(
            resolve_in("examplejava", std::slice::from_ref(&root)),
            Some(image)
        );
        fs::write(
            apps.join("absolute.desktop"),
            format!(
                "[Desktop Entry]\nIcon={}\n",
                icons.join("example-icon.png").display()
            ),
        )
        .unwrap();
        assert_eq!(
            resolve_in("absolute", std::slice::from_ref(&root)),
            Some(icons.join("example-icon.png"))
        );
        assert_eq!(resolve_in("../example", std::slice::from_ref(&root)), None);
        fs::remove_dir_all(root).unwrap();
    }
}
