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
    sync::{Arc, Mutex, OnceLock, RwLock, mpsc},
    time::Duration,
};

static CATALOG: RwLock<Option<Arc<Catalog>>> = RwLock::new(None);
static REFRESH: OnceLock<mpsc::SyncSender<()>> = OnceLock::new();

pub fn start_catalog() -> Result<()> {
    let (wake, requests) = mpsc::sync_channel(1);
    let mut previous = None;
    let mut generation = 0u64;
    std::thread::Builder::new()
        .name("application-catalog".into())
        .spawn(move || {
            loop {
                let files = desktop_files(&launcher::application_dirs());
                if previous.as_ref() != Some(&files) {
                    generation = generation.wrapping_add(1);
                    let catalog = Arc::new(Catalog::from_files(&files, generation));
                    previous = Some(files);
                    if slint::invoke_from_event_loop(move || {
                        *CATALOG
                            .write()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(catalog);
                        crate::with_app(|app| {
                            if let Some(popup) = &mut app.launcher {
                                popup.refresh(&app.prefs.config.pinned_apps);
                            }
                            crate::panel::refresh_application_names(app.preview.panel());
                            Ok(())
                        });
                    })
                    .is_err()
                    {
                        return;
                    }
                }
                if requests.recv_timeout(Duration::from_secs(30))
                    == Err(mpsc::RecvTimeoutError::Disconnected)
                {
                    return;
                }
            }
        })?;
    let _ = REFRESH.set(wake);
    Ok(())
}

fn request_refresh() {
    if let Some(wake) = REFRESH.get() {
        let _ = wake.try_send(());
    }
}

#[derive(Default)]
pub(crate) struct Catalog {
    pub(crate) generation: u64,
    pub(crate) metadata: icons::Entries,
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

#[derive(PartialEq, Eq)]
struct DesktopFile {
    id: String,
    path: PathBuf,
    source: String,
}

fn desktop_files(dirs: &[PathBuf]) -> Vec<DesktopFile> {
    let mut ids = HashSet::new();
    let mut entries = Vec::new();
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
            entries.push(DesktopFile { id, path, source });
        }
    }
    entries
}

impl Catalog {
    fn from_files(files: &[DesktopFile], generation: u64) -> Self {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|key| std::env::var(key).ok())
            .find(|s| !s.is_empty());
        let language = locale.as_deref().and_then(|s| s.split('.').next());
        let mut metadata = icons::Entries::default();
        let mut entries = Vec::new();
        for file in files {
            metadata.add(&file.id, &file.source);
            if let Some(entry) = AppEntry::parse(&file.id, &file.path, &file.source, language)
                && !entry.name.trim().is_empty()
            {
                entries.push(entry);
            }
        }
        entries.sort_by_cached_key(|e| e.name.to_lowercase());
        Self {
            generation,
            metadata,
            ..Self::index(entries)
        }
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
            ..Default::default()
        }
    }

    pub(crate) fn current() -> Option<Arc<Self>> {
        CATALOG
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn installed_apps() -> Arc<Self> {
        Self::current().unwrap_or_default()
    }

    pub(crate) fn for_window(&self, id: &str) -> Option<&AppEntry> {
        fn unique<'a>(mut matches: impl Iterator<Item = &'a AppEntry>) -> Option<&'a AppEntry> {
            let first = matches.next()?;
            matches.next().is_none().then_some(first)
        }

        let short = id.strip_suffix(".desktop").unwrap_or(id);
        if let Some(exact) = self.resolve(&format!("{short}.desktop")) {
            return Some(exact);
        }
        let mut folded = self.entries.iter().filter(|e| {
            e.id.strip_suffix(".desktop")
                .unwrap_or(&e.id)
                .eq_ignore_ascii_case(short)
        });
        if let Some(first) = folded.next() {
            return folded.next().is_none().then_some(first);
        }
        unique(self.entries.iter().filter(|e| {
            !e.startup_wm_class.is_empty() && e.startup_wm_class.eq_ignore_ascii_case(short)
        }))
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
    catalog: Option<Arc<Catalog>>,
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
                        && Catalog::current().is_some_and(|c| c.resolve(&key).is_some())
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
                if let Some(&index) = popup
                    .catalog
                    .as_ref()
                    .and_then(|c| c.by_id.get(id.as_str()))
                {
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
        let catalog = popup.catalog.clone().unwrap_or_default();
        if catalog.resolve(&id).is_none() {
            popup
                .window
                .set_message("Application unavailable. Remove it from favorites.".into());
            return Ok(());
        }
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
                    let result = catalog
                        .resolve(&id)
                        .ok_or("Application unavailable")
                        .and_then(|entry| {
                            proxies.launch(entry, choice.as_deref(), file.as_deref())
                        });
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
                popup.refresh_rows(pins, false);
            })
        });
        let mut popup = Self {
            window,
            dismiss,
            results: Rc::default(),
            catalog: None,
            proxies: c.proxies.clone(),
        };
        request_refresh();
        popup.refresh(&c.pinned_apps);
        popup.dismiss.show()?;
        popup.window.show()?;
        popup.window.invoke_begin();
        Ok(popup)
    }

    fn refresh(&mut self, pins: &[String]) {
        self.refresh_rows(pins, true);
    }

    fn refresh_rows(&mut self, pins: &[String], preserve_selection: bool) {
        let Some(catalog) = Catalog::current() else {
            return;
        };
        project(
            &self.window,
            &self.results,
            &mut self.catalog,
            &self.proxies,
            catalog,
            pins,
            preserve_selection,
        );
    }
}

fn project(
    win: &Launcher,
    results: &Rc<Results>,
    previous: &mut Option<Arc<Catalog>>,
    proxies: &crate::proxy::Proxies,
    catalog: Arc<Catalog>,
    pins: &[String],
    preserve_selection: bool,
) {
    let old_selection = preserve_selection
        .then(|| win.get_rows().row_data(win.get_selected() as usize))
        .flatten()
        .map(|row| row.id);
    if previous
        .as_ref()
        .is_none_or(|old| old.generation != catalog.generation)
    {
        *previous = Some(catalog.clone());
        results.apps.replace(
            catalog
                .entries
                .iter()
                .map(|app| catalog.row(&app.id, pins, Some(app), proxies))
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
        let category = win.get_category();
        let group = groups
            .iter()
            .position(|group| group.title == category)
            .map_or(0, |index| index as i32 + 1);
        win.set_groups(ModelRc::new(VecModel::from(groups)));
        win.invoke_reconcile_category(group);
    }
    let category = win.get_category();
    if win.get_favorites() {
        let rows = catalog
            .matches(pins, true, "")
            .into_iter()
            .map(|id| catalog.row(id, pins, catalog.resolve(id), proxies))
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
        results.indices.replace(indices);
        results.notify.reset();
        win.set_rows(ModelRc::from(results.clone()));
    }
    win.set_ready(true);
    if let Some(id) = old_selection
        && let Some(index) = win.get_rows().iter().position(|row| row.id == id)
    {
        win.invoke_restore_selection(index as i32);
    } else {
        win.invoke_restore_selection(-1);
    }
}

type Batch = Vec<(u64, usize, String, u32)>;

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

type IconKey = (u64, String, u32);
type Images = HashMap<IconKey, Option<slint::Image>>;
thread_local! {
    static IMAGES: RefCell<Images> = RefCell::default();
}

fn cached(generation: u64, id: &str, side: u32) -> Option<Option<slint::Image>> {
    IMAGES.with_borrow(|icons| icons.get(&(generation, id.to_owned(), side)).cloned())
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
        let generation = Catalog::installed_apps().generation;
        let mut batch = Batch::new();
        for index in first..first + count {
            let index = index as usize;
            let Some(row) = rows.row_data(index) else {
                continue;
            };
            if !row.available || row.icon.size().width == side {
                continue;
            }
            match cached(generation, &row.id, side) {
                Some(Some(image)) => install(&win, index, &row.id, image),
                Some(None) => (),
                None => batch.push((generation, index, row.id.to_string(), side)),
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
            let mut previous = 0;
            while rx.recv().is_ok() {
                while !matches!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected)) {
                    let Some((generation, index, id, side)) =
                        pending.lock().ok().and_then(|mut slot| slot.pop())
                    else {
                        break;
                    };
                    let catalog = Catalog::installed_apps();
                    if catalog.generation != generation {
                        continue;
                    }
                    if previous != generation {
                        paths.clear();
                        recent.clear();
                        previous = generation;
                    }
                    let Some(app) = catalog.resolve(&id) else {
                        continue;
                    };
                    let path = paths
                        .entry(app.id.clone())
                        .or_insert_with(|| catalog.metadata.application_icon(&app.icon, &app.id));
                    if recent.len() >= 32 {
                        recent.clear();
                    }
                    let pixels = recent
                        .entry((app.id.clone(), side))
                        .or_insert_with(|| path.as_ref().and_then(|p| icons::render(p, side)))
                        .clone();
                    if weak
                        .upgrade_in_event_loop(move |win| {
                            if Catalog::installed_apps().generation != generation {
                                return;
                            }
                            let image = pixels.map(slint::Image::from_rgba8_premultiplied);
                            if let Some(icon) = &image {
                                install(&win, index, &id, icon.clone());
                            }
                            IMAGES.with_borrow_mut(|icons| {
                                icons.retain(|(version, _, _), _| *version == generation);
                                if icons.len() >= 384
                                    && let Some(old) = icons.keys().next().cloned()
                                {
                                    icons.remove(&old);
                                }
                                icons.insert((generation, id, side), image);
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
        let catalog = Catalog::from_files(&desktop_files(&[user, system]), 1);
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
fn application_catalog_updates_installs_renames_and_hidden_overrides() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("launcher-refresh-{}", std::process::id()));
    let user = root.join("user");
    let system = root.join("system");
    std::fs::create_dir_all(&user)?;
    std::fs::create_dir_all(system.join("tools"))?;
    let dirs = [user.clone(), system.clone()];
    let file = system.join("tools/editor.desktop");
    let mut previous = desktop_files(&dirs);
    let load = |generation| Catalog::from_files(&desktop_files(&dirs), generation);
    assert!(load(0).resolve("tools-editor.desktop").is_none());
    std::fs::write(
        &file,
        "[Desktop Entry]\nType=Application\nName=First editor\nExec=never-start\n",
    )?;
    let installed = load(1);
    assert_eq!(
        installed.resolve("tools-editor.desktop").unwrap().name,
        "First editor"
    );
    assert!(previous != desktop_files(&dirs));
    previous = desktop_files(&dirs);
    std::fs::write(
        &file,
        "[Desktop Entry]\nType=Application\nName=Second editor\nExec=never-start\nIcon=second-icon\n",
    )?;
    assert!(previous != desktop_files(&dirs));
    let updated = load(2);
    assert_eq!(
        updated.resolve("tools-editor.desktop").unwrap().name,
        "Second editor"
    );
    assert_eq!(
        updated.resolve("tools-editor.desktop").unwrap().icon,
        "second-icon"
    );
    let mask = user.join("tools-editor.desktop");
    std::fs::write(&mask, "[Desktop Entry]\nHidden=true\n")?;
    assert!(load(3).resolve("tools-editor.desktop").is_none());
    std::fs::remove_file(mask)?;
    assert!(load(4).resolve("tools-editor.desktop").is_some());
    std::fs::remove_file(file)?;
    assert!(load(5).resolve("tools-editor.desktop").is_none());
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn desktop_id_has_priority_and_conflicting_aliases_are_not_guessed() {
    let entry = |id: &str, alias: &str| AppEntry {
        id: format!("{id}.desktop"),
        startup_wm_class: alias.into(),
        ..Default::default()
    };
    let catalog = Catalog::index(vec![
        entry("foo-bar", "shared-class"),
        entry("foobar", "shared-class"),
        entry("actual-id", "foo-bar"),
    ]);
    assert_eq!(catalog.for_window("foo-bar").unwrap().id, "foo-bar.desktop");
    assert_eq!(catalog.for_window("foobar").unwrap().id, "foobar.desktop");
    assert!(catalog.for_window("shared-class").is_none());
}

#[test]
fn favorites_keep_selected_application_after_reorder() -> Result<()> {
    use slint::{
        LogicalSize,
        platform::{Key, WindowEvent},
    };
    let window = crate::popup::test_window();
    let ui = Launcher::new()?;
    ui.set_favorites(true);
    let context_opens = Rc::new(std::cell::Cell::new(0));
    let opens = context_opens.clone();
    ui.on_is_docked(move |_| {
        opens.set(opens.get() + 1);
        false
    });
    let actions = Rc::new(RefCell::new(Vec::new()));
    let sent = actions.clone();
    ui.on_run(move |id| sent.borrow_mut().push(id));
    ui.show()?;
    window.set_size(LogicalSize::new(416., 460.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui.invoke_begin();
    let results = Rc::new(Results::default());
    let mut previous = None;
    let proxies = Default::default();
    let entries = ["first", "second", "third"]
        .into_iter()
        .map(|name| AppEntry {
            id: format!("{name}.desktop"),
            name: name.into(),
            ..Default::default()
        })
        .collect();
    let catalog = Arc::new(Catalog::index(entries));
    let mut pins = vec![
        "first.desktop".into(),
        "second.desktop".into(),
        "third.desktop".into(),
    ];
    project(
        &ui,
        &results,
        &mut previous,
        &proxies,
        catalog.clone(),
        &pins,
        true,
    );
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::RightArrow.into(),
    });
    assert_eq!(ui.get_selected(), 1);
    pins.swap(0, 1);
    project(
        &ui,
        &results,
        &mut previous,
        &proxies,
        catalog.clone(),
        &pins,
        true,
    );
    assert_eq!(ui.get_selected(), 0);
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Return.into(),
    });
    assert_eq!(
        actions.borrow().as_slice(),
        [slint::SharedString::from("second.desktop")]
    );
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::F10.into(),
    });
    window.dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    assert_eq!(context_opens.get(), 1);
    // Duplicate refresh keeps the context target without a reentrant Rust callback.
    project(
        &ui,
        &results,
        &mut previous,
        &proxies,
        catalog.clone(),
        &pins,
        true,
    );
    assert_eq!(context_opens.get(), 1);
    pins.remove(0);
    project(&ui, &results, &mut previous, &proxies, catalog, &pins, true);
    window.dispatch_event(WindowEvent::KeyReleased {
        text: Key::Return.into(),
    });
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Return.into(),
    });
    assert_eq!(
        actions.borrow().last().map(|id| id.as_str()),
        Some("first.desktop")
    );

    Ok(())
}

#[test]
fn category_keyboard_navigation_tracks_catalog_changes() -> Result<()> {
    use slint::{
        LogicalSize,
        platform::{Key, WindowEvent},
    };
    let window = crate::popup::test_window();
    let ui = Launcher::new()?;
    ui.set_wide(true);
    ui.show()?;
    window.set_size(LogicalSize::new(590., 460.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui.invoke_begin();
    let results = Rc::new(Results::default());
    let mut previous = None;
    let proxies = Default::default();
    let utility = AppEntry {
        id: "reader.desktop".into(),
        name: "Reader".into(),
        categories: vec!["Utility".into()],
        ..Default::default()
    };
    let other = AppEntry {
        id: "web.desktop".into(),
        name: "Web".into(),
        categories: vec!["Network".into()],
        ..Default::default()
    };
    let show = |previous: &mut Option<Arc<Catalog>>, generation, entries| {
        let catalog = Arc::new(Catalog {
            generation,
            ..Catalog::index(entries)
        });
        project(&ui, &results, previous, &proxies, catalog, &[], true);
    };
    let next_group = || {
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Tab.into(),
        });
        window.dispatch_event(WindowEvent::KeyReleased {
            text: Key::Tab.into(),
        });
        window.dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
    };
    let show_updated = |previous: &mut Option<Arc<Catalog>>, generation| {
        show(previous, generation, vec![other.clone(), utility.clone()]);
    };
    show(&mut previous, 1, vec![utility.clone()]);
    next_group();
    assert_eq!(ui.get_category(), "Utilities");
    show_updated(&mut previous, 2);
    assert_eq!(ui.get_category(), "Utilities");
    assert_eq!(ui.get_rows().row_count(), 1);
    next_group();
    assert_eq!(ui.get_category(), "");
    next_group();
    assert_eq!(ui.get_category(), "Internet");
    show(&mut previous, 3, vec![utility.clone()]);
    assert_eq!(ui.get_category(), "");
    assert_eq!(ui.get_rows().row_count(), 1);
    Ok(())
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
