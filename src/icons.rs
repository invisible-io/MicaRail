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

/// Resolve an application ID to an installed PNG or SVG icon.
fn resolve(id: &str) -> Option<PathBuf> {
    if !valid_name(id) {
        return None;
    }
    let (roots, entries) = INDEX.get_or_init(|| {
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
    });
    find_icon(id, roots, entries)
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

fn files_under(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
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
    find_icon(id, roots, &desktop_index(roots))
}

fn find_icon(id: &str, roots: &[PathBuf], entries: &HashMap<String, Entry>) -> Option<PathBuf> {
    let name = entries
        .get(&normalized(id))
        .map(|entry| entry.icon.as_str())
        .unwrap_or(id);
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
        "48x48", "scalable", "32x32", "64x64", "128x128", "256x256", "24x24", "16x16", "512x512",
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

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
