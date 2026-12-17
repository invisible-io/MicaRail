//! One catalog for the application picker and the separate favorites grid.
use crate::{
    AppRow, Launcher, PlacementGuide, Result, Theme,
    config::{Config, Widget},
    icons,
};
use slint::{ComponentHandle, ModelRc, VecModel};
use slintlu::launcher::{self, AppEntry, LaunchHistory};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::OnceLock,
};

static CATALOG: OnceLock<Catalog> = OnceLock::new();
const LIST: usize = 7;
const GRID: usize = 12;

struct Catalog {
    entries: Vec<AppEntry>,
    artwork: HashMap<String, PathBuf>,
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
        Self { entries, artwork }
    }

    fn resolve(&self, id: &str) -> Option<&AppEntry> {
        self.entries.iter().find(|e| e.id == id)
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

    fn row(&self, id: &str, pins: &[String], icon_size: f32) -> AppRow {
        let entry = self.resolve(id);
        let short = id.trim_end_matches(".desktop");
        AppRow {
            id: id.into(),
            name: entry.map_or(short, |e| e.name.as_str()).into(),
            icon: self
                .artwork
                .get(id)
                .and_then(|p| icons::load(p, icon_size))
                .unwrap_or_default(),
            symbol: crate::panel::app_symbol(short),
            pinned: pins.iter().any(|pin| pin == id),
            available: entry.is_some(),
        }
    }
}

pub struct Popup {
    window: Launcher,
    cursor: usize,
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
        popup.refresh(&app.prefs.config.pinned_apps, 0);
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
        window.set_motion(c.motion);
        window.set_persistent(persistent);
        window.set_favorites(origin == Widget::Favorites);
        window.on_dismiss(close);
        window.on_run(run);
        window.on_pin(pin);
        window.on_filter(|| {
            update(|popup, pins| {
                popup.cursor = 0;
                popup.window.set_message("".into());
                popup.refresh(pins, 0);
            })
        });
        window.on_step(|delta| update(|popup, pins| popup.refresh(pins, delta)));
        let mut popup = Self { window, cursor: 0 };
        if CATALOG.get().is_some() {
            popup.refresh(&c.pinned_apps, 0);
        } else {
            let weak = popup.window.as_weak();
            std::thread::Builder::new()
                .name("application-catalog".into())
                .spawn(move || {
                    CATALOG.get_or_init(Catalog::installed);
                    let _ = weak
                        .upgrade_in_event_loop(|_| update(|popup, pins| popup.refresh(pins, 0)));
                })?;
        }
        popup.window.show()?;
        popup.window.invoke_begin();
        Ok(popup)
    }

    fn refresh(&mut self, pins: &[String], delta: i32) {
        let Some(catalog) = CATALOG.get() else { return };
        let win = &self.window;
        let favorites = win.get_favorites();
        let page_size = if favorites { GRID } else { LIST };
        let ids = catalog.matches(pins, favorites, &win.get_query());
        let last = ids.len().saturating_sub(1);
        self.cursor = self.cursor.saturating_add_signed(delta as isize).min(last);
        let start = self.cursor / page_size * page_size;
        let icon_size = if favorites { 40. } else { 28. } * win.window().scale_factor();
        let page = ids
            .iter()
            .skip(start)
            .take(page_size)
            .map(|id| catalog.row(id, pins, icon_size))
            .collect::<Vec<_>>();
        win.set_rows(ModelRc::new(VecModel::from(page)));
        win.set_selected((self.cursor - start) as i32);
        win.set_page((start / page_size) as i32);
        win.set_pages(ids.len().div_ceil(page_size) as i32);
        win.set_ready(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launcher_handles_search_paging_and_favorites_on_a_full_output() {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{Key, PointerEventButton, WindowEvent},
        };
        use std::{
            cell::{Cell, RefCell},
            rc::Rc,
        };
        let window = crate::popup::test_window();
        let launcher = Launcher::new().unwrap();
        let steps = Rc::new(Cell::new(0));
        let state = steps.clone();
        launcher.on_step(move |delta| state.set(state.get() + delta));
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
        launcher.set_rows(ModelRc::new(VecModel::from(vec![AppRow {
            id: "editor.desktop".into(),
            available: true,
            ..Default::default()
        }])));
        launcher.set_pages(2);
        click(380., 434.);
        assert_eq!(steps.get(), LIST as i32);
        window.dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(300., 134.),
            delta_x: 0.,
            delta_y: -20.,
        });
        assert_eq!(steps.get(), 2 * LIST as i32);
        click(380., 134.);
        assert_eq!(*actions.borrow(), ["pin"]);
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
        let catalog = Catalog {
            entries: scan(&[user, system]),
            artwork: HashMap::new(),
        };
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
