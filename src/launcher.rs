//! One catalog for the application picker and the separate favorites grid.
use crate::{
    AppGroup, AppRow, Launcher, PlacementGuide, Result, Theme,
    config::{Config, Widget},
    icons,
};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use slintlu::launcher::{self, AppEntry, LaunchHistory};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex, OnceLock, mpsc},
};

static CATALOG: OnceLock<Catalog> = OnceLock::new();

pub(crate) struct Catalog {
    pub(crate) entries: Vec<AppEntry>,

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
        Self::index(entries)
    }

    pub(crate) fn index(entries: Vec<AppEntry>) -> Self {
        let mut groups = std::collections::BTreeMap::new();
        let mut by_id = HashMap::new();
        for (i, app) in entries.iter().enumerate() {
            *groups.entry(group(app)).or_default() += 1;
            by_id.insert(app.id.clone(), i);
        }
        Self {
            entries,
            by_id,
            groups,
        }
    }

    pub(crate) fn installed_apps() -> &'static Self {
        CATALOG.get_or_init(Self::installed)
    }

    pub(crate) fn for_window(&self, id: &str) -> Option<&AppEntry> {
        let short = id.strip_suffix(".desktop").unwrap_or(id);
        self.resolve(&format!("{short}.desktop")).or_else(|| {
            self.entries
                .iter()
                .find(|e| {
                    e.id.trim_end_matches(".desktop")
                        .eq_ignore_ascii_case(short)
                })
                .or_else(|| {
                    self.entries.iter().find(|e| {
                        !e.startup_wm_class.is_empty()
                            && e.startup_wm_class.eq_ignore_ascii_case(short)
                    })
                })
        })
    }
    pub(crate) fn resolve(&self, id: &str) -> Option<&AppEntry> {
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

    fn row(
        &self,
        id: &str,
        pins: &[String],
        entry: Option<&AppEntry>,
        proxies: &crate::proxy::Proxies,
    ) -> AppRow {
        let short = id.trim_end_matches(".desktop");
        AppRow {
            id: id.into(),
            name: entry.map_or(short, |e| e.name.as_str()).into(),
            icon: Default::default(),
            symbol: crate::panel::app_symbol(short),
            pinned: pins.iter().any(|pin| pin == id),
            available: entry.is_some(),
            proxy: proxies.assigned(id).into(),
        }
    }
}

// Keep the expensive strings in one place. A filter only projects catalog indices.
#[derive(Default)]
struct Results {
    apps: RefCell<Vec<AppRow>>,
    indices: RefCell<Vec<usize>>,
    notify: slint::ModelNotify,
}

impl Results {
    fn pin(&self, app: usize, pinned: bool) {
        if let Some(row) = self.apps.borrow_mut().get_mut(app) {
            row.pinned = pinned;
        }
        if let Some(index) = self.indices.borrow().iter().position(|&i| i == app) {
            self.notify.row_changed(index);
        }
    }
}

impl Model for Results {
    type Data = AppRow;
    fn row_count(&self) -> usize {
        self.indices.borrow().len()
    }
    fn row_data(&self, index: usize) -> Option<AppRow> {
        self.apps
            .borrow()
            .get(*self.indices.borrow().get(index)?)
            .cloned()
    }
    fn set_row_data(&self, index: usize, row: AppRow) {
        let Some(&app) = self.indices.borrow().get(index) else {
            return;
        };
        self.apps.borrow_mut()[app] = row;
        self.notify.row_changed(index);
    }
    fn model_tracker(&self) -> &dyn slint::ModelTracker {
        &self.notify
    }
}

pub struct Popup {
    window: Launcher,
    dismiss: crate::DismissLayer,
    results: Rc<Results>,
    proxies: crate::proxy::Proxies,
}

impl Drop for Popup {
    fn drop(&mut self) {
        let _ = self.window.hide();
        let _ = self.dismiss.hide();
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

#[derive(Clone, Copy)]
enum PinEdit {
    Toggle,
    Place(i32),
    Shift(i32),
}

pub(crate) fn reorder(id: slint::SharedString, destination: i32) {
    edit_pin(id, PinEdit::Place(destination), true);
}

pub(crate) fn shift_dock_pin(id: slint::SharedString, step: i32) {
    edit_pin(id, PinEdit::Shift(step), true);
}

pub(crate) fn pin(id: slint::SharedString) {
    edit_pin(id, PinEdit::Toggle, false);
}

pub(crate) fn dock_pin(id: slint::SharedString) {
    edit_pin(id, PinEdit::Toggle, true);
}

fn reorder_pin(pins: &mut Vec<String>, key: &str, edit: PinEdit) -> bool {
    let Some(pos) = pins.iter().position(|pin| pin == key) else {
        return false;
    };
    let item = pins.remove(pos);
    let to = match edit {
        PinEdit::Toggle => return true,
        PinEdit::Place(to) => (to.max(0) as usize).min(pins.len()),
        PinEdit::Shift(step) => pos.saturating_add_signed(step as isize).min(pins.len()),
    };
    pins.insert(to, item);
    true
}

fn edit_pin(id: slint::SharedString, edit: PinEdit, dock: bool) {
    crate::with_app(|app| {
        if app.dialog.is_some() {
            return Ok(());
        }
        let key = id.to_string();
        app.writes.submit(
            &app.prefs,
            move |prefs, path| {
                let separate = dock && !prefs.config.sync_dock;
                let mut pins = if separate {
                    prefs.config.dock_pins().to_vec()
                } else {
                    prefs.config.pinned_apps.clone()
                };
                if !reorder_pin(&mut pins, &key, edit) {
                    if matches!(edit, PinEdit::Toggle)
                        && CATALOG.get().and_then(|c| c.resolve(&key)).is_some()
                    {
                        pins.push(key);
                    } else {
                        return Ok(());
                    }
                }
                if separate {
                    prefs.save_field(path, |c| c.dock_favorites = Some(pins.clone()))
                } else {
                    prefs.save_pins(path, pins)
                }
            },
            move |app, saved| {
                if !saved {
                    if let Some(popup) = &app.launcher {
                        popup.window.set_message(
                            "Could not save favorites. Check the profile and reload.".into(),
                        );
                    }
                    if dock || app.launcher.is_none() {
                        return app
                            .notices
                            .message("Could not save favorites", "Check the profile and reload.");
                    }
                    return Ok(());
                }
                let pins = &app.prefs.config.pinned_apps;
                app.preview.pins(app.prefs.config.dock_pins());
                let Some(popup) = &mut app.launcher else {
                    return Ok(());
                };
                popup.window.set_message("".into());
                if let Some(&index) = CATALOG.get().and_then(|c| c.by_id.get(id.as_str())) {
                    popup
                        .results
                        .pin(index, pins.iter().any(|pin| pin == id.as_str()));
                }
                if popup.window.get_favorites() {
                    popup.refresh(pins);
                }
                Ok(())
            },
        )
    });
}

fn run(id: slint::SharedString, choice: Option<String>) {
    crate::with_app(|app| {
        let Some(popup) = &app.launcher else {
            return Ok(());
        };
        let win = &popup.window;
        let rows = win.get_rows();
        if !(win.get_visible_start()..win.get_visible_end())
            .any(|i| rows.row_data(i as usize).is_some_and(|row| row.id == id))
        {
            return Ok(());
        }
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
        } else if !win.get_launching() {
            let weak = win.as_weak();
            let file = app.options.file.clone();
            let proxies = popup.proxies.clone();
            win.set_launching(true);
            win.set_message("Launching…".into());
            if let Err(e) = std::thread::Builder::new()
                .name("application-launch".into())
                .spawn(move || {
                    let result = proxies.launch(entry, choice.as_deref(), file.as_deref());
                    let _ = weak.upgrade_in_event_loop(move |window| match result {
                        Ok(()) => window.invoke_request_close(),
                        Err(reason) => {
                            window.set_launching(false);
                            window.set_message(reason.into());
                        }
                    });
                })
            {
                win.set_launching(false);
                win.set_message("Cannot start launch worker".into());
                return Err(e.into());
            }
        }
        Ok(())
    });
}

impl Popup {
    pub fn open(c: &Config, origin: Widget, persistent: bool) -> Result<Self> {
        let window = Launcher::new()?;
        let dismiss = crate::DismissLayer::new()?;
        crate::popup::flyout(
            dismiss.window(),
            dismiss.global::<PlacementGuide>(),
            c,
            origin,
            "micarail-dismiss",
        )?;
        let picker = window.as_weak();
        dismiss.on_dismiss(move || {
            if let Some(window) = picker.upgrade() {
                window.invoke_request_close();
            }
        });
        let wide = crate::popup::picker(window.window(), c, origin, "micarail-launcher")?;
        window.set_wide(wide);
        c.apply_colors(window.global::<Theme>());
        window.set_family(c.font.clone().into());
        window.set_grid(c.launcher_grid);
        artwork_worker(&window)?;
        window.set_persistent(persistent);
        window.set_favorites(origin == Widget::Favorites);
        window.on_dismiss(close);
        window.on_run(|id| run(id, None));
        window.on_run_via(|id, route| run(id, Some(route.to_string())));
        window.set_proxy_names(ModelRc::new(VecModel::from(
            c.proxies
                .names()
                .map(slint::SharedString::from)
                .collect::<Vec<_>>(),
        )));
        window.on_pin(pin);
        window.on_dock_pin(dock_pin);
        window.on_move_favorite(|id, to| edit_pin(id, PinEdit::Place(to), false));
        window.on_is_docked(|id| {
            crate::CURRENT.with_borrow(|a| {
                a.as_ref().is_some_and(|app| {
                    app.prefs
                        .config
                        .dock_pins()
                        .iter()
                        .any(|key| key == id.as_str())
                })
            })
        });
        window.on_filter(|| {
            update(|popup, pins| {
                popup.window.invoke_reset();
                popup.window.set_message("".into());
                popup.refresh(pins);
            })
        });
        let mut popup = Self {
            window,
            dismiss,
            results: Rc::default(),
            proxies: c.proxies.clone(),
        };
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
        popup.dismiss.show()?;
        popup.window.show()?;
        popup.window.invoke_begin();
        Ok(popup)
    }

    fn refresh(&mut self, pins: &[String]) {
        let Some(catalog) = CATALOG.get() else { return };
        let win = &self.window;
        if !win.get_ready() {
            self.results.apps.replace(
                catalog
                    .entries
                    .iter()
                    .map(|app| catalog.row(&app.id, pins, Some(app), &self.proxies))
                    .collect(),
            );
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
        if win.get_favorites() {
            let rows = catalog
                .matches(pins, true, "")
                .into_iter()
                .map(|id| catalog.row(id, pins, catalog.resolve(id), &self.proxies))
                .collect::<Vec<_>>();
            win.set_rows(ModelRc::new(VecModel::from(rows)));
        } else {
            let query = win.get_query();
            let matches =
                |&i: &usize| category.is_empty() || group(&catalog.entries[i]) == category.as_str();
            let indices = if query.trim().is_empty() {
                (0..catalog.entries.len()).filter(matches).collect()
            } else {
                catalog
                    .matches(pins, false, &query)
                    .into_iter()
                    .filter_map(|id| catalog.by_id.get(id).copied())
                    .filter(matches)
                    .collect()
            };
            self.results.indices.replace(indices);
            self.results.notify.reset();
            win.set_rows(ModelRc::from(self.results.clone()));
        }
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

type IconKey = (String, u32);
type Images = HashMap<IconKey, Option<slint::Image>>;
thread_local! {
    static IMAGES: RefCell<Images> = RefCell::default();
}

fn cached(id: &str, side: u32) -> Option<Option<slint::Image>> {
    IMAGES.with_borrow(|icons| icons.get(&(id.to_owned(), side)).cloned())
}

fn install(win: &Launcher, index: usize, id: &str, image: slint::Image) {
    let rows = win.get_rows();
    if let Some(mut row) = rows.row_data(index)
        && row.id == id
        && image.size().width == size(win)
        && row.icon != image
    {
        row.icon = image;
        rows.set_row_data(index, row);
    }
}

// One replaceable viewport, including an empty one. Stop after the current decode on close.
fn artwork_worker(window: &Launcher) -> Result<()> {
    let (tx, rx) = mpsc::sync_channel::<()>(1);
    let pending = Arc::new(Mutex::new(Batch::new()));
    let next = pending.clone();
    let weak = window.as_weak();
    window.on_artwork(move |first, count| {
        let Some(win) = weak.upgrade() else { return };
        let rows = win.get_rows();
        let side = size(&win);
        let mut batch = Batch::new();
        for index in first..first + count {
            let index = index as usize;
            let Some(row) = rows.row_data(index) else {
                continue;
            };
            if !row.available || row.icon.size().width == side {
                continue;
            }
            match cached(&row.id, side) {
                Some(Some(image)) => install(&win, index, &row.id, image),
                Some(None) => (),
                None => batch.push((index, row.id.to_string(), side)),
            }
        }
        batch.reverse();
        if let Ok(mut slot) = next.lock() {
            *slot = batch;
        }
        let _ = tx.try_send(());
    });
    let weak = window.as_weak();
    std::thread::Builder::new()
        .name("launcher-icons".into())
        .spawn(move || {
            let mut paths = HashMap::new();
            let mut recent = HashMap::new();
            while rx.recv().is_ok() {
                while !matches!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected)) {
                    let Some((index, id, side)) =
                        pending.lock().ok().and_then(|mut slot| slot.pop())
                    else {
                        break;
                    };
                    let Some(app) = CATALOG.get().and_then(|c| c.resolve(&id)) else {
                        continue;
                    };
                    let path = paths
                        .entry(&app.id)
                        .or_insert_with(|| icons::application_icon(&app.icon, &app.id));
                    if recent.len() >= 32 {
                        recent.clear();
                    }
                    let pixels = recent
                        .entry((&app.id, side))
                        .or_insert_with(|| path.as_ref().and_then(|p| icons::render(p, side)))
                        .clone();
                    if weak
                        .upgrade_in_event_loop(move |win| {
                            let image = pixels.map(slint::Image::from_rgba8_premultiplied);
                            if let Some(icon) = &image {
                                install(&win, index, &id, icon.clone());
                            }
                            IMAGES.with_borrow_mut(|icons| {
                                if icons.len() >= 384
                                    && let Some(old) = icons.keys().next().cloned()
                                {
                                    icons.remove(&old);
                                }
                                icons.insert((id, side), image);
                            });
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
    fn small_deltas_drag_and_keyboard_keep_a_visible_target() {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{Key, PointerEventButton, WindowEvent},
        };
        let window = crate::popup::test_window();
        let picker = Launcher::new().unwrap();
        picker.set_grid(true);
        picker.set_ready(true);
        picker.set_rows(ModelRc::new(VecModel::from(
            (0..53)
                .map(|id| AppRow {
                    id: id.to_string().into(),
                    available: true,
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        )));
        picker.show().unwrap();
        window.set_size(LogicalSize::new(416., 460.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        picker.invoke_begin();
        let actions = Rc::new(RefCell::new(Vec::new()));
        let sent = actions.clone();
        picker.on_run(move |id| sent.borrow_mut().push(id));
        let position = LogicalPosition::new(45., 250.);
        for delta_y in [-0.5, -1., -2., 1.] {
            window.dispatch_event(WindowEvent::PointerScrolled {
                position,
                delta_x: 0.,
                delta_y,
            });
        }
        assert_eq!(picker.get_offset(), 2.5);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        let end = LogicalPosition::new(45., 145.);
        window.dispatch_event(WindowEvent::PointerMoved { position: end });
        window.dispatch_event(WindowEvent::PointerReleased {
            position: end,
            button,
        });
        assert!(picker.get_offset() > 100.);
        assert!(actions.borrow().is_empty());
        for key in [
            Key::PageDown,
            Key::PageUp,
            Key::DownArrow,
            Key::RightArrow,
            Key::LeftArrow,
            Key::UpArrow,
        ] {
            window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
            assert!(
                (picker.get_visible_start()..picker.get_visible_end())
                    .contains(&picker.get_selected())
            );
        }
        for delta_y in [-2000., 60., -60., 2000.] {
            window.dispatch_event(WindowEvent::PointerScrolled {
                position,
                delta_x: 0.,
                delta_y,
            });
            let selected = picker.get_selected();
            assert!((picker.get_visible_start()..picker.get_visible_end()).contains(&selected));
            window.dispatch_event(WindowEvent::KeyPressed {
                text: Key::Return.into(),
            });
            assert_eq!(
                actions.borrow().last().unwrap().as_str(),
                selected.to_string()
            );
        }
        let pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(40, 40);
        let image = slint::Image::from_rgba8_premultiplied(pixels);
        install(&picker, 0, "previous", image.clone());
        assert_eq!(picker.get_rows().row_data(0).unwrap().icon.size().width, 0);
        install(&picker, 0, "0", image);
        assert_eq!(picker.get_rows().row_data(0).unwrap().icon.size().width, 40);
    }

    #[test]
    fn projection_keeps_pins_and_icons_with_application_ids() {
        let model = Results::default();
        model.apps.replace(
            ["first", "second"]
                .map(|id| AppRow {
                    id: id.into(),
                    ..Default::default()
                })
                .to_vec(),
        );
        model.indices.replace(vec![1, 0]);
        model.pin(1, true);
        let mut row = model.row_data(0).unwrap();
        row.icon = slint::Image::from_rgba8_premultiplied(slint::SharedPixelBuffer::new(32, 32));
        model.set_row_data(0, row);
        model.indices.replace(vec![0, 1]);
        let first = model.row_data(0).unwrap();
        assert_eq!(first.id, "first");
        assert!(!first.pinned);
        assert_eq!(first.icon.size().width, 0);
        let second = model.row_data(1).unwrap();
        assert_eq!(second.id, "second");
        assert!(second.pinned);
        assert_eq!(second.icon.size().width, 32);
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
        let catalog = Catalog::index(scan(&[user, system]));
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

#[test]
fn context_launch_uses_a_one_time_profile() -> Result<()> {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{PointerEventButton, WindowEvent},
    };
    let window = crate::popup::test_window();
    let ui = Launcher::new()?;
    ui.set_ready(true);
    ui.set_persistent(true);
    ui.set_rows(ModelRc::new(VecModel::from(vec![AppRow {
        name: "Editor".into(),
        id: "editor.desktop".into(),
        symbol: "editor".into(),
        available: true,
        proxy: "Office".into(),
        ..Default::default()
    }])));
    ui.set_proxy_names(ModelRc::new(VecModel::from(vec![
        "Remote".into(),
        "Office".into(),
    ])));
    let actions = Rc::new(RefCell::new(Vec::new()));
    let log = actions.clone();
    ui.on_run_via(move |id, name| log.borrow_mut().push((id.to_string(), name.to_string())));
    ui.show()?;
    window.set_size(LogicalSize::new(416., 460.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui.invoke_begin();
    let click = |x, y, button| {
        let position = LogicalPosition::new(x, y);
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    click(120., 130., PointerEventButton::Right);
    crate::design::render_variants("launcher", &window, (416, 460), |c| {
        c.apply_colors(ui.global::<Theme>());
        ui.window().request_redraw();
    })?;
    click(190., 310., PointerEventButton::Left);
    assert_eq!(
        *actions.borrow(),
        [("editor.desktop".to_owned(), "Remote".to_owned())]
    );
    assert!(
        ui.get_rows()
            .row_data(0)
            .is_some_and(|app| app.proxy == "Office")
    );
    Ok(())
}

#[test]
fn wheel_retargets_visible_rows_and_reset_cancels_the_glide() -> Result<()> {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{WindowEvent, update_timers_and_animations},
    };
    let elapsed = Rc::new(std::cell::Cell::new(std::time::Duration::ZERO));
    let clock = elapsed.clone();
    let window = crate::popup::test_window_with_clock(move || clock.get());
    let ui = Launcher::new()?;
    ui.set_ready(true);
    ui.set_rows(ModelRc::new(VecModel::from(vec![AppRow::default(); 40])));
    ui.show()?;
    window.set_size(LogicalSize::new(416., 460.));
    ui.global::<Theme>().set_motion(true);
    let wheel = || {
        window.dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(100., 230.),
            delta_x: 0.,
            delta_y: -60.,
        });
        update_timers_and_animations();
    };
    assert_eq!(ui.get_visible_start(), 0);
    wheel();
    wheel();
    assert_eq!(ui.get_offset(), 200.);
    assert_eq!(ui.get_visible_start(), 0);
    elapsed.set(std::time::Duration::from_millis(210));
    update_timers_and_animations();
    assert_eq!(ui.get_visible_start(), 4);
    assert_eq!(ui.get_visible_end(), 10);
    wheel();
    ui.invoke_reset();
    assert_eq!(ui.get_visible_start(), 0);
    ui.global::<Theme>().set_motion(false);
    wheel();
    assert_eq!(ui.get_visible_start(), 2);
    Ok(())
}

#[test]
fn filtered_grid_keeps_text_editing_and_launches_only_visible_shortcuts() -> Result<()> {
    use slint::{
        LogicalSize,
        platform::{Key, WindowEvent},
    };
    let window = crate::popup::test_window();
    let ui = Launcher::new()?;
    ui.set_ready(true);
    ui.set_grid(true);
    ui.set_rows(ModelRc::new(VecModel::from(
        (0..17)
            .map(|id| AppRow {
                id: id.to_string().into(),
                name: format!("App {id}").into(),
                symbol: ["editor", "files", "browser", "terminal"][id % 4].into(),
                proxy: if id == 9 {
                    "Office".into()
                } else {
                    Default::default()
                },
                available: true,
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    let runs = Rc::new(RefCell::new(Vec::new()));
    let sent = runs.clone();
    ui.on_run(move |id| sent.borrow_mut().push(id.to_string()));
    ui.show()?;
    window.set_size(LogicalSize::new(416., 460.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui.invoke_begin();
    let press = |text| window.dispatch_event(WindowEvent::KeyPressed { text });
    let release = |key: Key| window.dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    press("ab".into());
    press(Key::LeftArrow.into());
    assert_eq!(ui.get_selected(), 0);
    press(Key::Alt.into());
    press(Key::RightArrow.into());
    release(Key::Alt);
    assert_eq!(ui.get_selected(), 1);
    press(Key::Return.into());
    window.dispatch_event(WindowEvent::KeyPressRepeated {
        text: Key::Return.into(),
    });
    press(Key::Control.into());
    press(Key::End.into());
    assert_eq!(ui.get_selected(), 16);
    assert_eq!(ui.get_visible_start(), 8);
    crate::design::render_variants("launcher-keys", &window, (416, 460), |c| {
        c.apply_colors(ui.global::<Theme>());
        ui.window().request_redraw();
    })?;
    press("2".into());
    window.dispatch_event(WindowEvent::KeyPressRepeated { text: "2".into() });
    press("0".into());
    assert_eq!(*runs.borrow(), ["1", "9"]);
    ui.set_grid(false);
    ui.invoke_reset();
    press(Key::End.into());
    crate::design::render_variants("launcher-list-keys", &window, (416, 460), |c| {
        c.apply_colors(ui.global::<Theme>());
        ui.window().request_redraw();
    })?;
    press("7".into());
    assert_eq!(runs.borrow().len(), 2);
    press("l".into());
    release(Key::Control);
    press("z".into());
    assert_eq!(ui.get_query(), "z");
    ui.set_rows(ModelRc::default());
    ui.invoke_reset();
    press(Key::Control.into());
    press("1".into());
    assert_eq!(runs.borrow().len(), 2);
    Ok(())
}

#[test]
fn queued_relative_reorders_keep_the_selected_pin() {
    let mut pins = ["a", "b", "c"].map(str::to_owned).to_vec();
    assert!(reorder_pin(&mut pins, "a", PinEdit::Shift(1)));
    assert!(reorder_pin(&mut pins, "a", PinEdit::Shift(1)));
    assert_eq!(pins, ["b", "c", "a"]);
    assert!(reorder_pin(&mut pins, "a", PinEdit::Shift(1)));
    assert_eq!(pins, ["b", "c", "a"]);
}
