//! Resolve application icons from desktop entries and XDG data directories.
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Default)]
pub struct Cache {
    generation: std::cell::Cell<u64>,
    entries: std::cell::RefCell<HashMap<String, Option<PathBuf>>>,
}

impl Cache {
    pub fn visible(
        &self,
        desktop: &crate::desktop::Desktop,
        aliases: &std::collections::BTreeMap<String, String>,
    ) -> HashMap<u64, PathBuf> {
        let catalog = crate::launcher::Catalog::installed_apps();
        let mut entries = self.entries.borrow_mut();
        if self.generation.replace(catalog.generation) != catalog.generation {
            entries.clear();
        }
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
                    entries.insert(id.to_owned(), resolve(id, &catalog.metadata));
                }
                Some((space.id, entries.get(id)?.clone()?))
            })
            .collect()
    }
}

#[derive(Default)]
struct Entry {
    icon: Option<String>,
    name: Option<String>,
}

#[derive(Default)]
pub(crate) struct Entries {
    exact: HashMap<String, Entry>,
    aliases: HashMap<String, Option<String>>,
    theme: OnceLock<slintlu::icons::IconLookup>,
}

impl Entries {
    pub(crate) fn add(&mut self, desktop_id: &str, text: &str) {
        let mut in_entry = false;
        let mut entry = Entry::default();
        let mut alias = None;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                in_entry = line == "[Desktop Entry]";
            } else if in_entry && let Some((key, value)) = line.split_once('=') {
                let value = value.trim();
                match key.trim() {
                    "Name" if !value.is_empty() => entry.name = Some(value.to_owned()),
                    "Icon" if !value.is_empty() => entry.icon = Some(value.to_owned()),
                    "StartupWMClass" if !value.is_empty() => alias = Some(value),
                    "Hidden" if value == "true" => return,
                    _ => {}
                }
            }
        }
        let id = desktop_id.strip_suffix(".desktop").unwrap_or(desktop_id);
        for key in [Some(id), alias].into_iter().flatten() {
            self.aliases
                .entry(key.to_ascii_lowercase())
                .and_modify(|previous| {
                    if previous.as_deref() != Some(id) {
                        *previous = None;
                    }
                })
                .or_insert_with(|| Some(id.to_owned()));
        }
        self.exact.insert(id.to_owned(), entry);
    }

    fn get(&self, id: &str) -> Option<&Entry> {
        let id = id.strip_suffix(".desktop").unwrap_or(id);
        self.exact.get(id).or_else(|| {
            self.exact
                .get(self.aliases.get(&id.to_ascii_lowercase())?.as_deref()?)
        })
    }

    pub(crate) fn application_icon(&self, icon: &str, id: &str) -> Option<PathBuf> {
        self.installed_icon(icon).or_else(|| resolve(id, self))
    }

    fn installed_icon(&self, name: &str) -> Option<PathBuf> {
        if !valid_name(name) && !Path::new(name).is_absolute() {
            return None;
        }
        // Keep SlintLu's own positive and negative lookups tied to this catalog, too.
        self.theme
            .get_or_init(|| slintlu::icons::IconLookup::new(None))
            .lookup(name, 96)
            .filter(|path| path.is_file() && is_image(path))
            .or_else(|| find_file(name, roots()))
    }
}

pub fn display_name(id: &str) -> String {
    let catalog = crate::launcher::Catalog::installed_apps();
    if let Some(app) = catalog.for_window(id) {
        return app.name.clone();
    }
    if let Some(name) = catalog
        .metadata
        .get(id)
        .and_then(|entry| entry.name.as_ref())
    {
        return name.clone();
    }
    let id = id.strip_suffix(".desktop").unwrap_or(id);
    match id {
        "java-lang-Thread" => "Java".into(),
        _ => id.rsplit('.').next().unwrap_or(id).into(),
    }
}

fn roots() -> &'static [PathBuf] {
    static ROOTS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    ROOTS.get_or_init(|| {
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
        roots
    })
}

fn resolve(id: &str, entries: &Entries) -> Option<PathBuf> {
    resolve_using(id, entries, |name| entries.installed_icon(name))
}

fn resolve_using(
    id: &str,
    entries: &Entries,
    lookup: impl Fn(&str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    let short = id.strip_suffix(".desktop").unwrap_or(id);
    if !valid_name(short) {
        return None;
    }
    let name = entries
        .get(id)
        .and_then(|entry| entry.icon.as_deref())
        .unwrap_or(short);
    lookup(name).or_else(|| (name != short).then(|| lookup(short)).flatten())
}

pub(crate) fn application_icon(icon: &str, id: &str) -> Option<PathBuf> {
    crate::launcher::Catalog::installed_apps()
        .metadata
        .application_icon(icon, id)
}

pub fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 255
        && !name.contains(['/', '\\', '\0'])
        && name != "."
        && name != ".."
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

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png") || e.eq_ignore_ascii_case("svg"))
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
    fn exact_desktop_ids_and_unambiguous_aliases_do_not_require_icons() {
        let mut entries = Entries::default();
        entries.add(
            "foo-bar.desktop",
            "[Desktop Entry]\nName=First\nStartupWMClass=MyApp\n",
        );
        entries.add(
            "foobar.desktop",
            "[Desktop Entry]\nName=Second\nIcon=second-icon\n",
        );
        entries.add("tools-editor.desktop", "[Desktop Entry]\nName=Editor\n");
        assert_eq!(
            entries.get("foo-bar").unwrap().name.as_deref(),
            Some("First")
        );
        assert_eq!(
            entries.get("foobar").unwrap().icon.as_deref(),
            Some("second-icon")
        );
        assert_eq!(entries.get("myapp").unwrap().name.as_deref(), Some("First"));
        assert_eq!(
            entries.get("tools-editor.desktop").unwrap().name.as_deref(),
            Some("Editor")
        );
        entries.add(
            "other.desktop",
            "[Desktop Entry]\nName=Other\nStartupWMClass=MyApp\n",
        );
        assert!(entries.get("myapp").is_none());
        entries.add(
            "masked.desktop",
            "[Desktop Entry]\nHidden=true\nName=Hidden\nIcon=hidden\n",
        );
        assert!(entries.get("masked").is_none());
    }
    #[test]
    fn resolves_named_and_absolute_icons_without_executing_entries() -> std::io::Result<()> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("launcher-icon-{}", std::process::id()));
        let folder = root.join("icons/hicolor/48x48/apps");
        fs::create_dir_all(&folder)?;
        let image = folder.join("example-icon.png");
        fs::write(&image, [])?;
        let mut entries = Entries::default();
        entries.add(
            "example.desktop",
            "[Desktop Entry]\nName=Example Editor\nIcon=example-icon\nStartupWMClass=ExampleJava\nExec=never-execute\n",
        );
        entries.add(
            "absolute.desktop",
            &format!("[Desktop Entry]\nIcon={}\n", image.display()),
        );
        let resolve = |id| {
            resolve_using(id, &entries, |name| {
                find_file(name, std::slice::from_ref(&root))
            })
        };
        assert_eq!(resolve("example"), Some(image.clone()));
        assert_eq!(resolve("examplejava"), Some(image.clone()));
        assert_eq!(resolve("absolute"), Some(image));
        assert_eq!(resolve("../example"), None);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
