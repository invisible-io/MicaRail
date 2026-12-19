//! One catalog for the application picker and the separate favorites grid.
use crate::{
    AppGroup, AppRow, Launcher, PlacementGuide, Result, Theme,
    config::{Config, Widget},
    icons,
};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use slintlu::launcher::{self, AppEntry, LaunchHistory};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{OnceLock, mpsc},
};

static CATALOG: OnceLock<Catalog> = OnceLock::new();

struct Catalog {
    entries: Vec<AppEntry>,
    artwork: HashMap<String, PathBuf>,
    by_id: HashMap<String, usize>,
    groups: std::collections::BTreeMap<&'static str, i32>,
}

fn group(entry: &AppEntry) -> &'static str {
    for tag in &entry.categories {
        match tag.as_str() {
            "Network" => return "Internet",
            "Audio" | "Video" | "AudioVideo" => return "Media",
            "Development" => return "Development",
            "Graphics" => return "Graphics",
            "Office" | "Education" | "Science" => return "Office",
            "Game" => return "Games",
            "System" | "Settings" => return "System",
            "Utility" => return "Utilities",
            _ => {}
        }
    }
    "Other"
}

fn scan(dirs: &[PathBuf]) -> Vec<AppEntry> {
    let mut ids = HashSet::new();
    let mut entries = Vec::new();
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .find(|s| !s.is_empty());
    let language = locale.as_deref().and_then(|s| s.split('.').next());
    for dir in dirs.iter().filter(|dir| dir.is_absolute()) {
        let mut files = Vec::new();
        icons::files_under(dir, 4, &mut files);
        for path in files {
            let Ok(relative) = path.strip_prefix(dir) else {
                continue;
            };
            let Some(name) = relative.to_str() else {
                continue;
            };
            let id = name.replace('/', "-");
            // A user override, even Hidden=true, shadows a lower-priority system entry.
            if !id.ends_with(".desktop") || !ids.insert(id.clone()) {
                continue;
            }
            let Ok(source) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Some(entry) = AppEntry::parse(&id, &path, &source, language)
                && !entry.name.trim().is_empty()
            {
                entries.push(entry);
            }
        }
    }
    entries.sort_by_cached_key(|e| e.name.to_lowercase());
    entries
}

impl Catalog {
    fn installed() -> Self {
        let entries = scan(&launcher::application_dirs());
        let artwork = entries
            .iter()
            .filter_map(|entry| {
                let path = icons::application_icon(&entry.icon, &entry.id)?;
                Some((entry.id.clone(), path))
            })
            .collect();
        Self::index(entries, artwork)
    }

    fn index(entries: Vec<AppEntry>, artwork: HashMap<String, PathBuf>) -> Self {
        let mut groups = std::collections::BTreeMap::new();
        let mut by_id = HashMap::new();
        for (i, app) in entries.iter().enumerate() {
            *groups.entry(group(app)).or_default() += 1;
            by_id.insert(app.id.clone(), i);
        }
        Self {
            entries,
            artwork,
            by_id,
            groups,
        }
    }

    fn resolve(&self, id: &str) -> Option<&AppEntry> {
        self.by_id.get(id).map(|&i| &self.entries[i])
    }

    fn matches<'a>(&'a self, pins: &'a [String], favorites: bool, query: &str) -> Vec<&'a str> {
        if favorites {
            return pins.iter().map(String::as_str).collect();
        }
        if query.trim().is_empty() {
            return self.entries.iter().map(|app| app.id.as_str()).collect();
        }
        launcher::search(
            &self.entries,
            query,
            &LaunchHistory::default(),
            self.entries.len(),
        )
        .into_iter()
        .map(|app| app.id.as_str())
        .collect()
    }

    fn row(&self, id: &str, pins: &[String], entry: Option<&AppEntry>) -> AppRow {
        let short = id.trim_end_matches(".desktop");
        AppRow {
            id: id.into(),
            name: entry.map_or(short, |e| e.name.as_str()).into(),
            icon: Default::default(),
            symbol: crate::panel::app_symbol(short),
            pinned: pins.iter().any(|pin| pin == id),
            available: entry.is_some(),
        }
    }
}

pub struct Popup {
    window: Launcher,
}

impl Drop for Popup {
    fn drop(&mut self) {
        let _ = self.window.hide();
    }
}

fn update(action: impl FnOnce(&mut Popup, &[String])) {
    crate::with_app(|app| {
        if let Some(popup) = &mut app.launcher {
            action(popup, &app.prefs.config.pinned_apps);
        }
        Ok(())
    });
}

fn close() {
    crate::with_app(|app| {
        app.launcher = None;
        Ok(())
    });
}

fn pin(id: slint::SharedString) {
    crate::with_app(|app| {
        let Some(popup) = &mut app.launcher else {
            return Ok(());
        };
        let mut pins = app.prefs.config.pinned_apps.clone();
        if let Some(pos) = pins.iter().position(|pin| pin == id.as_str()) {
            pins.remove(pos);
        } else if CATALOG.get().and_then(|c| c.resolve(&id)).is_some() {
            pins.push(id.to_string());
        } else {
            return Ok(());
        }
        if let Err(e) = app.prefs.save_pins(app.options.file.as_deref(), pins) {
            popup
                .window
                .set_message("Could not save favorites. Check the profile and reload.".into());
            return Err(e);
        }
        popup.window.set_message("".into());
        popup.refresh(&app.prefs.config.pinned_apps);
        Ok(())
    });
}

fn run(id: slint::SharedString) {
    crate::with_app(|app| {
        let Some(popup) = &app.launcher else {
            return Ok(());
        };
        let Some(entry) = CATALOG.get().and_then(|c| c.resolve(&id)) else {
            popup
                .window
                .set_message("Application unavailable. Remove it from favorites.".into());
            return Ok(());
        };
        if app.options.demo {
            popup
                .window
                .set_message("Demo mode keeps applications closed".into());
        } else if let Err(e) = launcher::launch(entry, None) {
            popup
                .window
                .set_message("Could not start this application".into());
            return Err(e.into());
        } else {
            app.launcher = None;
        }
        Ok(())
    });
}

impl Popup {
    pub fn open(c: &Config, origin: Widget, persistent: bool) -> Result<Self> {
        let window = Launcher::new()?;
        crate::popup::flyout(
            window.window(),
            window.global::<PlacementGuide>(),
            c,
            origin,
            "micarail-launcher",
        )?;
        c.apply_colors(window.global::<Theme>());
        window.set_family(c.font.clone().into());
        window.set_grid(c.launcher_grid);
        artwork_worker(&window)?;
        window.set_persistent(persistent);
        window.set_favorites(origin == Widget::Favorites);
        window.on_dismiss(close);
        window.on_run(run);
        window.on_pin(pin);
        window.on_filter(|| {
            update(|popup, pins| {
                popup.window.invoke_reset();
                popup.window.set_message("".into());
                popup.refresh(pins);
            })
        });
        let mut popup = Self { window };
        if CATALOG.get().is_some() {
            popup.refresh(&c.pinned_apps);
        } else {
            let weak = popup.window.as_weak();
            std::thread::Builder::new()
                .name("application-catalog".into())
                .spawn(move || {
                    CATALOG.get_or_init(Catalog::installed);
                    let _ =
                        weak.upgrade_in_event_loop(|_| update(|popup, pins| popup.refresh(pins)));
                })?;
        }
        popup.window.show()?;
        popup.window.invoke_begin();
        Ok(popup)
    }

    fn refresh(&mut self, pins: &[String]) {
        let Some(catalog) = CATALOG.get() else { return };
        let win = &self.window;
        if !win.get_ready() {
            let groups = catalog
                .groups
                .iter()
                .map(|(&title, &count)| AppGroup {
                    title: title.into(),
                    count,
                })
                .collect::<Vec<_>>();
            win.set_groups(ModelRc::new(VecModel::from(groups)));
        }
        let category = win.get_category();
        let artwork: HashMap<_, _> = win
            .get_rows()
            .iter()
            .filter(|row| row.icon.size().width > 0)
            .map(|row| (row.id.to_string(), row.icon))
            .collect();
        let rows = catalog
            .matches(pins, win.get_favorites(), &win.get_query())
            .into_iter()
            .filter_map(|id| {
                let app = catalog.resolve(id);
                (category.is_empty() || app.is_some_and(|app| group(app) == category.as_str()))
                    .then(|| {
                        let mut row = catalog.row(id, pins, app);
                        if let Some(icon) = artwork.get(id) {
                            row.icon = icon.clone();
                        }
                        row
                    })
            })
            .collect::<Vec<_>>();
        win.set_rows(ModelRc::new(VecModel::from(rows)));
        win.set_ready(true);
        win.invoke_sync_view();
    }
}

type Batch = Vec<(usize, String, u32)>;

fn size(window: &Launcher) -> u32 {
    let logical = if window.get_favorites() || window.get_grid() {
        40.
    } else {
        32.
    };
    (logical * window.window().scale_factor())
        .round()
        .clamp(16., 192.) as u32
}

// Only the newest viewport matters. Never decode desktop artwork on the UI thread.
fn artwork_worker(window: &Launcher) -> Result<()> {
    let (tx, rx) = mpsc::channel::<Batch>();
    let weak = window.as_weak();
    window.on_artwork(move |first, count| {
        let Some(win) = weak.upgrade() else { return };
        let rows = win.get_rows();
        let side = size(&win);
        let batch: Batch = (first..first + count)
            .filter_map(|index| {
                let row = rows.row_data(index as usize)?;
                (row.icon.size().width != side).then(|| (index as usize, row.id.to_string(), side))
            })
            .collect();
        if !batch.is_empty() {
            let _ = tx.send(batch);
        }
    });
    let weak = window.as_weak();
    std::thread::Builder::new()
        .name("launcher-icons".into())
        .spawn(move || {
            let mut cache = HashMap::new();
            while let Ok(mut batch) = rx.recv() {
                let Some(catalog) = CATALOG.get() else {
                    continue;
                };
                loop {
                    while let Ok(latest) = rx.try_recv() {
                        batch = latest;
                    }
                    if batch.is_empty() {
                        break;
                    }
                    // Present one group at a time so a costly SVG cannot delay the entire view.
                    let mut ready = Vec::new();
                    for (index, id, side) in batch.drain(..batch.len().min(4)) {
                        let Some(path) = catalog.artwork.get(&id) else {
                            continue;
                        };
                        if cache.len() >= 192 {
                            cache.clear();
                        }
                        if let Some(pixels) = cache
                            .entry((path, side))
                            .or_insert_with(|| icons::render(path, side))
                        {
                            ready.push((index, id, pixels.clone()));
                        }
                    }
                    if ready.is_empty() {
                        continue;
                    }
                    if weak
                        .upgrade_in_event_loop(move |win| {
                            let rows = win.get_rows();
                            for (index, id, pixels) in ready {
                                if let Some(mut row) = rows.row_data(index)
                                    && row.id == id
                                    && pixels.width() == size(&win)
                                    && row.icon.size().width != pixels.width()
                                {
                                    row.icon = slint::Image::from_rgba8_premultiplied(pixels);
                                    rows.set_row_data(index, row);
                                }
                            }
                        })
                        .is_err()
                    {
                        return;
                    }
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launcher_handles_search_scrolling_and_favorites_on_a_full_output() {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{Key, PointerEventButton, WindowEvent},
        };
        use std::{cell::RefCell, rc::Rc};
        let window = crate::popup::test_window();
        let launcher = Launcher::new().unwrap();
        let actions = Rc::new(RefCell::new(Vec::new()));
        let pins = actions.clone();
        launcher.on_pin(move |id| {
            assert_eq!(id, "editor.desktop");
            pins.borrow_mut().push("pin");
        });
        let runs = actions.clone();
        launcher.on_run(move |id| {
            assert_eq!(id, "editor.desktop");
            runs.borrow_mut().push("run");
        });
        let dismiss = actions.clone();
        launcher.on_dismiss(move || dismiss.borrow_mut().push("dismiss"));
        launcher.set_ready(true);
        launcher.set_favorites(true);
        launcher.show().unwrap();
        window.set_size(LogicalSize::new(800., 600.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        launcher.invoke_begin();
        let click = |x: f32, y| {
            let position = LogicalPosition::new(192. + x, y);
            let button = PointerEventButton::Left;
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
        };
        let key = |text| window.dispatch_event(WindowEvent::KeyPressed { text });
        click(208., 170.);
        assert!(!launcher.get_favorites());
        key("E".into());
        assert_eq!(launcher.get_query(), "E");
        launcher.set_rows(ModelRc::new(VecModel::from(vec![
            AppRow {
                id: "editor.desktop".into(),
                available: true,
                ..Default::default()
            };
            40
        ])));
        click(374., 134.);
        assert_eq!(*actions.borrow(), ["pin"]);
        window.dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(300., 134.),
            delta_x: 0.,
            delta_y: -20.,
        });
        assert!(launcher.get_offset() > 0.);
        assert!(launcher.get_offset() < 300.);
        key(Key::PageDown.into());
        assert!(launcher.get_selected() >= 6);
        launcher.invoke_reset();
        click(332., 32.);
        assert!(launcher.get_grid());
        window.dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(300., 134.),
            delta_x: 0.,
            delta_y: -60.,
        });
        assert!((launcher.get_offset() - 100.).abs() < 0.1);
        assert_eq!(launcher.get_selected(), 4);
        key(Key::Return.into());
        assert_eq!(*actions.borrow(), ["pin", "run"]);
        key(Key::Tab.into());
        assert!(launcher.get_favorites());
        assert_eq!(launcher.get_query(), "");
        key(Key::Control.into());
        key("d".into());
        window.dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
        key(Key::Escape.into());
        assert_eq!(*actions.borrow(), ["pin", "run", "pin", "dismiss"]);
    }

    #[test]
    fn applications_appear_in_one_main_group() {
        let mut entry = AppEntry::default();
        for (tags, expected) in [
            ("AudioVideo;Video", "Media"),
            ("WebBrowser;Network", "Internet"),
            ("Settings;Utility", "System"),
            ("X-Example", "Other"),
        ] {
            entry.categories = tags.split(';').map(str::to_owned).collect();
            assert_eq!(group(&entry), expected);
        }
    }

    #[test]
    fn search_and_pins_only_resolve_visible_catalog_entries() -> Result<()> {
        let root = std::env::current_dir()?.join(format!("target/apps-{}", std::process::id()));
        let user = root.join("user");
        let system = root.join("system");
        std::fs::create_dir_all(&user)?;
        std::fs::create_dir_all(system.join("tools"))?;
        let source = "[Desktop Entry]\nType=Application\nName=Text Editor\nExec=never-start %U\n";
        std::fs::write(system.join("tools/editor.desktop"), source)?;
        std::fs::write(system.join("masked.desktop"), source)?;
        std::fs::write(
            user.join("masked.desktop"),
            "[Desktop Entry]\nHidden=true\n",
        )?;
        std::fs::write(
            user.join("service.desktop"),
            format!("{source}NoDisplay=true\n"),
        )?;
        let catalog = Catalog::index(scan(&[user, system]), HashMap::new());
        assert_eq!(catalog.groups["Other"], 1);
        let pins = ["missing.desktop".into(), "tools-editor.desktop".into()];
        assert_eq!(catalog.matches(&pins, false, ""), ["tools-editor.desktop"]);
        assert_eq!(
            catalog.matches(&pins, false, "EDit"),
            ["tools-editor.desktop"]
        );
        assert_eq!(
            catalog.matches(&pins, true, ""),
            ["missing.desktop", "tools-editor.desktop"]
        );
        assert!(catalog.resolve("missing.desktop").is_none());
        assert!(catalog.resolve("Exec=never-start").is_none());
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
