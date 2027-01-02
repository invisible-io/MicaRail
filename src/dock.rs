use crate::{
    Dock, DockItem, DockPreview, Panel, Rail, Result, Theme,
    config::{Config, Edge},
    launcher::Catalog,
};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use slintlu::{Anchors, ExclusiveZone, KeyboardMode, LayerConfig, Margins, SurfaceRole};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, mpsc},
};

pub struct Shelf {
    window: Dock,
    preview: DockPreview,
    panel: slint::Weak<Panel>,
    pins: Rc<RefCell<Vec<String>>>,
}

#[derive(Default, PartialEq)]
struct Snapshot {
    catalog_generation: u64,
    pins: Vec<String>,
    windows: Vec<(String, String, bool, bool)>,
    titles: std::collections::HashMap<String, String>,
    size: (u32, u32),
}

#[derive(Default)]
struct AppGroup<'a> {
    id: &'a str,
    key: &'a str,
    pinned: bool,
    active: bool,
    urgent: bool,
    windows: Vec<(&'a str, bool)>,
}

fn app_id<'a>(catalog: &'a Catalog, app: &'a str) -> &'a str {
    catalog
        .for_window(app)
        .map_or(app, |entry| entry.id.as_str())
}

impl Snapshot {
    fn entries<'a>(&'a self, catalog: &'a Catalog) -> Vec<AppGroup<'a>> {
        // Keep pin and compositor order, resolving each window's desktop ID only once.
        let mut rows = Vec::new();
        let mut indices = std::collections::HashMap::new();
        for id in &self.pins {
            indices.insert(id.as_str(), rows.len());
            rows.push(AppGroup {
                id,
                pinned: true,
                ..Default::default()
            });
        }
        for (app, key, active, urgent) in &self.windows {
            let id = app_id(catalog, app);
            let index = *indices.entry(id).or_insert_with(|| {
                rows.push(AppGroup {
                    id,
                    ..Default::default()
                });
                rows.len() - 1
            });
            let row = &mut rows[index];
            row.urgent |= *urgent;
            if row.key.is_empty() || *active {
                row.key = key;
                row.active = *active;
            }
            row.windows.push((key, *active));
        }
        rows
    }
}

#[derive(Debug, PartialEq)]
enum Activation {
    Previous,
    Focus(slint::SharedString),
    Launch,
}

fn activation(
    catalog: &Catalog,
    spaces: &ModelRc<crate::SpaceItem>,
    focused: &str,
    id: &str,
) -> Activation {
    let mut candidate = None;
    for space in spaces.iter() {
        for window in space.windows.iter() {
            if app_id(catalog, &window.application) != id {
                continue;
            }
            if window.key == focused {
                return Activation::Previous;
            }
            let rank = (space.active, window.current);
            if candidate.as_ref().is_none_or(|(_, best)| rank > *best) {
                candidate = Some((window.key, rank));
            }
        }
    }
    candidate.map_or(Activation::Launch, |(key, _)| Activation::Focus(key))
}

fn launch(id: slint::SharedString) {
    let Some((routes, file)) = crate::CURRENT.with_borrow(|current| {
        current
            .as_ref()
            .map(|app| (app.prefs.config.proxies.clone(), app.options.file.clone()))
    }) else {
        return;
    };
    if let Err(e) = std::thread::Builder::new()
        .name("dock-launch".into())
        .spawn(move || {
            if let Some(app) = Catalog::installed_apps().resolve(&id)
                && let Err(reason) = routes.launch(app, None, file.as_deref())
            {
                let _ = slint::invoke_from_event_loop(move || {
                    crate::with_app(|app| {
                        app.notices.message("Could not launch application", reason)
                    });
                });
            }
        })
    {
        eprintln!("Cannot start Dock launcher: {e}");
    }
}

fn icon_sizes(scale: f32) -> (u32, u32) {
    let pixels = |logical: f32| (logical * scale).round().clamp(1., 256.) as u32;
    (pixels(44.), pixels(56.))
}

fn retain_artwork<T>(
    cache: &mut std::collections::HashMap<(String, (u32, u32)), T>,
    groups: &[AppGroup<'_>],
    size: (u32, u32),
) {
    let visible: std::collections::HashSet<&str> = groups.iter().map(|group| group.id).collect();
    // Keep only current artwork density and app groups, including a crowded shelf.
    cache.retain(|(id, cached_size), _| *cached_size == size && visible.contains(id.as_str()));
}

fn worker(window: &Dock) -> Result<mpsc::Sender<Arc<Snapshot>>> {
    let (tx, rx) = mpsc::channel::<Arc<Snapshot>>();
    let weak = window.as_weak();
    std::thread::Builder::new()
        .name("dock-artwork".into())
        .spawn(move || {
            let mut generation = 0;
            let mut cache = std::collections::HashMap::new();
            while let Ok(first) = rx.recv() {
                let state = rx.try_iter().last().unwrap_or(first);
                let catalog = Catalog::installed_apps();
                if catalog.generation != state.catalog_generation {
                    continue;
                }
                if generation != catalog.generation {
                    cache.clear();
                    generation = catalog.generation;
                }
                let groups = state.entries(&catalog);
                retain_artwork(&mut cache, &groups, state.size);
                let mut rows = Vec::new();
                for group in groups {
                    let id = group.id.to_owned();
                    let app = catalog.resolve(&id);
                    let image = cache
                        .entry((id.clone(), state.size))
                        .or_insert_with(|| {
                            let path = catalog
                                .metadata
                                .application_icon(app.map_or("", |a| &a.icon), &id)?;
                            crate::icons::dock_pair(&path, state.size)
                        })
                        .clone();
                    let title = app.map_or(id.as_str(), |a| a.name.as_str()).to_owned();
                    let targets = group
                        .windows
                        .into_iter()
                        .map(|(key, current)| {
                            let label = state
                                .titles
                                .get(key)
                                .filter(|s| !s.is_empty())
                                .unwrap_or(&title);
                            (key.to_owned(), label.clone(), current)
                        })
                        .collect::<Vec<_>>();
                    rows.push((
                        id,
                        group.key.to_owned(),
                        title,
                        image,
                        group.active,
                        group.urgent,
                        group.pinned,
                        app.is_some(),
                        targets,
                    ));
                }
                if weak
                    .upgrade_in_event_loop(move |dock| {
                        if Catalog::installed_apps().generation != generation {
                            return;
                        }
                        let items = rows
                            .into_iter()
                            .map(
                                |(
                                    id,
                                    key,
                                    title,
                                    image,
                                    active,
                                    urgent,
                                    pinned,
                                    available,
                                    targets,
                                )| {
                                    DockItem {
                                        windows: ModelRc::new(VecModel::from(
                                            targets
                                                .into_iter()
                                                .map(|(key, title, current)| crate::DockWindow {
                                                    key: key.into(),
                                                    title: title.into(),
                                                    current,
                                                })
                                                .collect::<Vec<_>>(),
                                        )),
                                        symbol: crate::panel::app_symbol(
                                            id.trim_end_matches(".desktop"),
                                        ),
                                        id: id.into(),
                                        key: key.into(),
                                        title: title.into(),
                                        active,
                                        urgent,
                                        pinned,
                                        available,
                                        icon: image
                                            .as_ref()
                                            .map(|(rest, _)| {
                                                slint::Image::from_rgba8_premultiplied(rest.clone())
                                            })
                                            .unwrap_or_default(),
                                        enlarged: image
                                            .map(|(_, zoom)| {
                                                slint::Image::from_rgba8_premultiplied(zoom)
                                            })
                                            .unwrap_or_default(),
                                    }
                                },
                            )
                            .collect::<Vec<_>>();
                        // Replace as one atomic model update, so selection follows IDs even
                        // when several rows move without changing the total count.
                        if !dock.get_items().iter().eq(items.iter().cloned()) {
                            dock.set_items(ModelRc::new(VecModel::from(items)));
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })?;
    Ok(tx)
}

// Only an explicit keyboard command maps the shelf with on-demand focus.
fn keyboard(dock: &Dock, enabled: bool) -> Result<()> {
    let adapter = slintlu::window_for(dock.window()).ok_or("Missing Dock layer")?;
    let mut role = adapter.role();
    if let SurfaceRole::Layer(layer) = &mut role {
        layer.keyboard = if enabled {
            KeyboardMode::OnDemand
        } else {
            KeyboardMode::None
        };
        if enabled {
            dock.hide()?;
        }
        adapter.set_role(role);
        if enabled {
            dock.show()?;
        }
    } else {
        return Err("Expected Dock layer".into());
    }
    Ok(())
}

fn preview_layer(mut role: LayerConfig, left: f32, strip_height: i32) -> LayerConfig {
    role.namespace = "micarail-dock-preview".into();
    role.keyboard = KeyboardMode::None;
    role.anchors.left = true;
    role.margins.left = left.round() as i32;
    if role.anchors.bottom {
        role.margins.bottom += strip_height;
    } else {
        role.margins.top += strip_height;
    }
    role
}

fn sync_preview(dock: &Dock, preview: &DockPreview) -> Result<()> {
    let state = dock.get_popup_state();
    if state.height <= 0. || !dock.window().is_visible() {
        if preview.window().is_visible() {
            preview.hide()?;
        }
        preview.set_state(Default::default());
        return Ok(());
    }
    let adapter = slintlu::window_for(preview.window()).ok_or("Missing Dock preview layer")?;
    let SurfaceRole::Layer(mut layer) = adapter.role() else {
        return Err("Expected Dock preview layer".into());
    };
    let left = state.left.round() as i32;
    if layer.margins.left != left {
        layer.margins.left = left;
        adapter.set_role(SurfaceRole::Layer(layer));
    }
    preview.set_state(state);
    if !preview.window().is_visible() {
        preview.show()?;
    }
    Ok(())
}

fn bind_preview(dock: &Dock, preview: &DockPreview) {
    let owner = dock.as_weak();
    let popup = preview.as_weak();
    dock.on_popup_changed(move || {
        if let (Some(dock), Some(preview)) = (owner.upgrade(), popup.upgrade())
            && let Err(e) = sync_preview(&dock, &preview)
        {
            eprintln!("Cannot update Dock preview: {e}");
        }
    });
    let owner = dock.as_weak();
    preview.on_hover(move |hover| {
        if let Some(dock) = owner.upgrade() {
            dock.set_popup_hover(hover);
        }
    });
    let owner = dock.as_weak();
    preview.on_hold(move |pressed| {
        if let Some(dock) = owner.upgrade() {
            dock.set_popup_pressed(pressed);
        }
    });
    let owner = dock.as_weak();
    preview.on_move_choice(move |step| {
        if let Some(dock) = owner.upgrade() {
            dock.invoke_popup_select(step);
        }
    });
    let owner = dock.as_weak();
    preview.on_pin(move |id| {
        if let Some(dock) = owner.upgrade() {
            dock.invoke_popup_pin(id);
        }
    });
    let owner = dock.as_weak();
    preview.on_favorite(move |id| {
        if let Some(dock) = owner.upgrade() {
            dock.invoke_popup_favorite(id);
        }
    });
    let owner = dock.as_weak();
    preview.on_target(move |key, close| {
        if let Some(dock) = owner.upgrade() {
            dock.invoke_popup_target(key, close);
        }
    });
    dock.set_external_popup(true);
}

fn new_dock() -> Result<Dock> {
    let dock = Dock::new()?;
    dock.on_index_of(|items, id| {
        items
            .iter()
            .position(|row| row.id == id)
            .map_or(-1, |index| index as i32)
    });
    Ok(dock)
}

impl Shelf {
    pub fn open(panel: &Panel, c: &Config, demo: bool) -> Result<Self> {
        let window = new_dock()?;
        let preview = DockPreview::new()?;
        bind_preview(&window, &preview);
        let owner = panel.as_weak();
        window.on_density_changed(move || {
            if let Some(panel) = owner.upgrade() {
                panel.global::<Rail>().invoke_refresh_dock();
            }
        });
        let tx = worker(&window)?;
        let pins = Rc::new(RefCell::new(c.dock_pins().to_vec()));
        let current = pins.clone();
        let weak = panel.as_weak();
        let dock = window.as_weak();
        let previous = RefCell::new(None);
        let visibility = window.as_weak();
        let popup = preview.as_weak();
        panel.global::<Rail>().on_hide_dock(move |hide| {
            if let Some(window) = visibility.upgrade() {
                if hide {
                    window.invoke_dismiss();
                    if let Some(popup) = popup.upgrade() {
                        crate::record::exclude(&popup, true);
                    }
                }
                crate::record::exclude(&window, hide);
            }
        });
        let sensor = window.as_weak();
        panel
            .global::<Rail>()
            .on_clearance(move |top, bottom, covered| {
                if let Some(dock) = sensor.upgrade() {
                    dock.set_top_space(top);
                    dock.set_bottom_space(bottom);
                    dock.set_covered(covered);
                }
            });
        panel.global::<Rail>().on_refresh_dock(move || {
            let (Some(panel), Some(dock)) = (weak.upgrade(), dock.upgrade()) else {
                return;
            };
            let rail = panel.global::<Rail>();
            dock.set_online(rail.get_online());
            let mut windows = Vec::new();
            let mut titles = std::collections::HashMap::new();
            for space in rail.get_spaces().iter() {
                for target in space.windows.iter() {
                    titles.insert(target.key.to_string(), target.title.to_string());
                    windows.push((
                        target.application.to_string(),
                        target.key.to_string(),
                        target.key == rail.get_focused_window(),
                        target.urgent,
                    ));
                }
            }
            if !rail.get_online() {
                dock.set_covered(false);
            }
            let size = icon_sizes(dock.window().scale_factor());
            let catalog_generation = Catalog::installed_apps().generation;
            let mut previous = previous.borrow_mut();
            if previous.as_ref().is_some_and(|s: &Arc<Snapshot>| {
                s.size == size
                    && s.catalog_generation == catalog_generation
                    && s.titles == titles
                    && s.windows == windows
                    && s.pins == *current.borrow()
            }) {
                return;
            }
            let snapshot = Arc::new(Snapshot {
                catalog_generation,
                windows,
                titles,
                size,
                pins: current.borrow().clone(),
            });
            *previous = Some(snapshot.clone());
            let _ = tx.send(snapshot);
        });
        let weak = panel.as_weak();
        window.on_activate(move |id, _| {
            if demo {
                return;
            }
            let Some(panel) = weak.upgrade() else { return };
            let rail = panel.global::<Rail>();
            // Resolve from the live window model, not the artwork worker's old key.
            match activation(
                &Catalog::installed_apps(),
                &rail.get_spaces(),
                &rail.get_focused_window(),
                &id,
            ) {
                Activation::Previous => rail.invoke_previous_window(),
                Activation::Focus(key) => rail.invoke_dock_focus(key),
                Activation::Launch => launch(id),
            }
        });
        window.on_new_instance(move |id| {
            if !demo {
                launch(id);
            }
        });
        let weak = window.as_weak();
        panel
            .global::<Rail>()
            .on_keyboard_dock_ready(move || weak.upgrade().is_some_and(|dock| !dock.get_covered()));
        let weak = window.as_weak();
        panel.global::<Rail>().on_keyboard_dock(move || {
            let Some(dock) = weak.upgrade() else {
                return false;
            };
            if dock.get_covered() {
                return false;
            }
            if let Err(e) = keyboard(&dock, true) {
                eprintln!("Cannot focus Dock: {e}");
                return false;
            }
            dock.invoke_navigate();
            true
        });
        let weak = window.as_weak();
        window.on_release_keys(move || {
            if let Some(dock) = weak.upgrade()
                && let Err(e) = keyboard(&dock, false)
            {
                eprintln!("Cannot release Dock keyboard: {e}");
            }
        });
        window.on_reorder(crate::launcher::reorder);
        window.on_shift_pin(crate::launcher::shift_dock_pin);
        window.on_library(|| crate::toggle_launcher(false));
        window.on_pin(crate::launcher::dock_pin);
        window.on_favorite(crate::launcher::pin);
        window.on_is_favorite(|id| {
            crate::CURRENT.with_borrow(|a| {
                a.as_ref().is_some_and(|app| {
                    app.prefs
                        .config
                        .pinned_apps
                        .iter()
                        .any(|key| key == id.as_str())
                })
            })
        });
        let owner = panel.as_weak();
        window.on_target(move |key, close| {
            if demo {
                return;
            }
            let Some(panel) = owner.upgrade() else { return };
            let rail = panel.global::<Rail>();
            if rail
                .get_spaces()
                .iter()
                .any(|s| s.windows.iter().any(|w| w.key == key))
            {
                if close {
                    rail.invoke_dock_close(key);
                } else {
                    rail.invoke_dock_focus(key);
                }
            }
        });
        let shelf = Self {
            window,
            preview,
            panel: panel.as_weak(),
            pins,
        };
        shelf.style(c)?;
        shelf.window.show()?;
        panel.global::<Rail>().invoke_refresh_dock();
        Ok(shelf)
    }

    pub fn close(&self) {
        self.window.set_closing(true);
        let _ = self.preview.hide();
    }

    pub fn pins(&self, pins: &[String]) {
        *self.pins.borrow_mut() = pins.to_vec();
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Rail>().invoke_refresh_dock();
        }
    }

    pub fn style(&self, c: &Config) -> Result<()> {
        c.apply_colors(self.window.global::<Theme>());
        c.apply_colors(self.preview.global::<Theme>());
        self.window.set_zoom(c.dock_zoom);
        self.window.set_previews(c.dock_previews);
        self.window.set_single(c.preview_single);
        if *self.pins.borrow() != c.dock_pins() {
            self.pins(c.dock_pins());
        }
        self.window.set_auto_hide(c.dock_auto_hide);
        let output = slintlu::outputs()
            .into_iter()
            .find(|o| c.output.as_ref().is_none_or(|name| name == &o.name))
            .ok_or("Dock output unavailable")?;
        self.window.set_output_width(output.width as f32);
        self.window.set_limit((output.width as f32 - 32.).max(1.));
        let bottom = c
            .dock_edge
            .map_or(c.edge == Edge::Top, |edge| edge == Edge::Bottom);
        self.window.set_bottom(bottom);
        let gap = if c.dock_auto_hide {
            0
        } else if bottom == (c.edge == Edge::Bottom) {
            crate::popup::panel_gap(c)
        } else {
            12
        };
        let role = LayerConfig {
            namespace: "micarail-dock".into(),
            background_blur: false,
            click_through: false,
            output: Some(output.id),
            anchors: Anchors {
                top: !bottom,
                bottom,
                left: false,
                right: false,
            },
            margins: Margins {
                top: if bottom { 0 } else { gap },
                bottom: if bottom { gap } else { 0 },
                ..Default::default()
            },
            // Let Niri place fullscreen windows above the edge sensor.
            layer: slintlu::Layer::Top,
            keyboard: KeyboardMode::None,
            exclusive_zone: if c.dock_auto_hide {
                ExclusiveZone::Ignore
            } else {
                ExclusiveZone::Normal
            },
        };
        let adapter = slintlu::window_for(self.window.window()).ok_or("Missing Dock layer")?;
        // Preserve the keyboard mode during restyling of an already navigated Dock.
        let mut dock_role = role.clone();
        if let SurfaceRole::Layer(old) = adapter.role() {
            dock_role.keyboard = old.keyboard;
        }
        adapter.set_role(SurfaceRole::Layer(dock_role));
        let preview_role = preview_layer(
            role,
            self.window.get_popup_state().left,
            if c.dock_auto_hide { 90 } else { 80 },
        );
        slintlu::window_for(self.preview.window())
            .ok_or("Missing Dock preview layer")?
            .set_role(SurfaceRole::Layer(preview_role));
        sync_preview(&self.window, &self.preview)
    }
}
impl Drop for Shelf {
    fn drop(&mut self) {
        let _ = self.preview.hide();
        let _ = self.window.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parked_edge_sleeps_until_exit_and_icon_hover_survives() {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{WindowEvent, update_timers_and_animations},
        };
        let window = crate::popup::test_window();
        let dock = new_dock().unwrap();
        dock.set_auto_hide(true);
        dock.set_bottom(true);
        dock.show().unwrap();
        let tick = |millis| {
            update_timers_and_animations();
            std::thread::sleep(std::time::Duration::from_millis(millis));
            update_timers_and_animations();
        };
        let hover = |height, y| {
            window.set_size(LogicalSize::new(80., height));
            window.dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(34., y),
            });
        };
        hover(2., 1.);
        tick(210);
        assert!(dock.get_raised());
        hover(90., 89.);
        tick(1150);
        assert!(!dock.get_raised());
        hover(2., 1.);
        tick(210);
        assert!(!dock.get_raised());
        window.dispatch_event(WindowEvent::PointerExited);
        update_timers_and_animations();
        hover(2., 1.);
        tick(210);
        hover(90., 36.);
        tick(1150);
        assert!(dock.get_raised());
        window.dispatch_event(WindowEvent::PointerExited);
        tick(210);
        assert!(!dock.get_raised());
    }

    #[test]
    fn drag_and_keyboard_operate_on_fixed_slots_without_an_accidental_launch() {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{Key, PointerEventButton, WindowEvent, update_timers_and_animations},
        };
        use std::cell::Cell;
        let window = crate::popup::test_window();
        let dock = new_dock().unwrap();
        dock.set_bottom(true);
        dock.set_items(ModelRc::new(VecModel::from(
            ["one", "two"]
                .map(|id| DockItem {
                    id: id.into(),
                    pinned: true,
                    available: true,
                    ..Default::default()
                })
                .to_vec(),
        )));
        let position = Rc::new(Cell::new(-1));
        let result = position.clone();
        dock.on_reorder(move |id, to| {
            assert_eq!(id, "one");
            result.set(to);
        });
        let launched = Rc::new(RefCell::new(String::new()));
        let result = launched.clone();
        dock.on_activate(move |id, _| *result.borrow_mut() = id.to_string());
        dock.show().unwrap();
        window.set_size(LogicalSize::new(208., 80.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        update_timers_and_animations();
        let button = PointerEventButton::Left;
        let point = |x| LogicalPosition::new(x, 40.);
        window.dispatch_event(WindowEvent::PointerPressed {
            position: point(104.),
            button,
        });
        window.dispatch_event(WindowEvent::PointerMoved {
            position: point(168.),
        });
        window.dispatch_event(WindowEvent::PointerReleased {
            position: point(168.),
            button,
        });
        assert_eq!(position.get(), 1);
        assert!(launched.borrow().is_empty());
        position.set(-1);
        window.dispatch_event(WindowEvent::PointerPressed {
            position: point(104.),
            button,
        });
        window.dispatch_event(WindowEvent::PointerMoved {
            position: point(168.),
        });
        window.dispatch_event(WindowEvent::PointerMoved {
            position: point(104.),
        });
        window.dispatch_event(WindowEvent::PointerReleased {
            position: point(104.),
            button,
        });
        assert_eq!(
            position.get(),
            -1,
            "returning to the origin must cancel the reorder"
        );
        assert!(launched.borrow().is_empty());
        dock.invoke_navigate();
        for key in [Key::LeftArrow, Key::Return] {
            window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        }
        assert_eq!(launched.borrow().as_str(), "two");
    }

    #[test]
    fn artwork_cache_retains_all_visible_hits_at_capacity() {
        let ids = (0..72).map(|n| format!("app{n}")).collect::<Vec<_>>();
        let groups = ids
            .iter()
            .map(|id| AppGroup {
                id,
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let mut cache = ids.iter().map(|id| ((id.clone(), (44, 56)), ())).collect();
        retain_artwork(&mut cache, &groups, (44, 56));
        assert_eq!(cache.len(), 72);
        retain_artwork(&mut cache, &groups[..64], (44, 56));
        assert_eq!(cache.len(), 64);
        retain_artwork(&mut cache, &groups[..64], (44, 56));
        assert_eq!(cache.len(), 64);
        retain_artwork(&mut cache, &groups, (88, 112));
        assert!(cache.is_empty());
    }

    fn test_items(ids: &[&str]) -> ModelRc<DockItem> {
        ModelRc::new(VecModel::from(
            ids.iter()
                .map(|id| DockItem {
                    id: (*id).into(),
                    title: (*id).into(),
                    available: true,
                    pinned: true,
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        ))
    }

    #[test]
    fn keyboard_selection_follows_application_identity_or_becomes_invalid() -> Result<()> {
        use slint::{
            LogicalSize,
            platform::{Key, WindowEvent, update_timers_and_animations},
        };
        let window = crate::popup::test_window();
        let dock = new_dock()?;
        dock.set_online(true);
        dock.set_external_popup(true);
        dock.set_items(test_items(&["a", "b", "c"]));
        dock.show()?;
        window.set_size(LogicalSize::new(272., 80.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        let actions = Rc::new(RefCell::new(Vec::new()));
        let log = actions.clone();
        dock.on_activate(move |id, _| log.borrow_mut().push(id.to_string()));
        let key = |key: Key| {
            window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
            update_timers_and_animations();
        };
        dock.invoke_navigate();
        key(Key::RightArrow);
        dock.set_items(test_items(&["b", "c", "a"]));
        update_timers_and_animations();
        key(Key::Return);
        assert_eq!(*actions.borrow(), ["a"]);
        dock.invoke_navigate();
        key(Key::RightArrow);
        dock.set_items(test_items(&["c", "a", "d"]));
        update_timers_and_animations();
        key(Key::Return);
        assert_eq!(
            *actions.borrow(),
            ["a"],
            "removed selection must not activate a neighbour"
        );
        Ok(())
    }

    #[test]
    fn context_menu_targets_pointer_app_after_keyboard_navigation() -> Result<()> {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{Key, PointerEventButton, WindowEvent, update_timers_and_animations},
        };
        let window = crate::popup::test_window();
        let dock = new_dock()?;
        dock.set_external_popup(true);
        dock.set_online(true);
        dock.set_items(test_items(&["a", "b", "c"]));
        let released = Rc::new(std::cell::Cell::new(false));
        let flag = released.clone();
        dock.on_release_keys(move || flag.set(true));
        dock.on_is_favorite(|id| id == "b");
        dock.show()?;
        window.set_size(LogicalSize::new(272., 80.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        dock.invoke_navigate();
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::RightArrow.into(),
        });
        update_timers_and_animations();
        let position = LogicalPosition::new(168., 40.);
        let button = PointerEventButton::Right;
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        update_timers_and_animations();
        let state = dock.get_popup_state();
        assert!(released.get());
        assert!(state.options);
        assert_eq!(state.app.id, "b");
        assert!(state.favorite_set);
        assert_eq!(state.width, 332.);
        Ok(())
    }

    #[test]
    fn external_preview_has_independent_width_and_keeps_autohide_engaged() -> Result<()> {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{WindowEvent, update_timers_and_animations},
        };
        use std::{cell::Cell, time::Duration};
        let now = Rc::new(Cell::new(Duration::ZERO));
        let clock = now.clone();
        let window = crate::popup::test_window_with_clock(move || clock.get());
        let dock = new_dock()?;
        let mut config = Config::parse(crate::config::MINIMAL)?;
        config.motion = false;
        config.apply_colors(dock.global::<Theme>());
        dock.set_external_popup(true);
        dock.set_auto_hide(true);
        dock.set_bottom(true);
        dock.set_online(true);
        dock.set_previews(true);
        dock.set_output_width(800.);
        dock.set_limit(768.);
        dock.set_items(ModelRc::new(VecModel::from(vec![DockItem {
            id: "editor".into(),
            available: true,
            windows: ModelRc::new(VecModel::from(vec![
                crate::DockWindow {
                    key: "11".into(),
                    title: "First long title".into(),
                    ..Default::default()
                },
                crate::DockWindow {
                    key: "22".into(),
                    title: "Second long title".into(),
                    ..Default::default()
                },
            ])),
            ..Default::default()
        }])));
        dock.show()?;
        let tick = |ms| {
            update_timers_and_animations();
            now.set(now.get() + Duration::from_millis(ms));
            update_timers_and_animations();
        };
        window.set_size(LogicalSize::new(144., 4.));
        window.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(104., 1.),
        });
        tick(210);
        assert!(dock.get_raised());
        window.set_size(LogicalSize::new(144., 90.));
        window.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(104., 40.),
        });
        tick(400);
        let state = dock.get_popup_state();
        assert!(state.listing);
        assert_eq!(state.width, 332.);
        assert_eq!(state.height, 136.);
        assert!(state.left >= 0. && state.left + state.width <= 800.);
        window.dispatch_event(WindowEvent::PointerExited);
        dock.set_popup_hover(true);
        tick(1600);
        assert!(dock.get_raised());
        dock.set_popup_pressed(true);
        dock.set_popup_hover(false);
        tick(1600);
        assert!(dock.get_raised());
        dock.set_popup_pressed(false);
        tick(300);
        assert!(!dock.get_raised());
        Ok(())
    }

    #[test]
    fn scrolling_keeps_preview_anchored_to_the_same_app() -> Result<()> {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{WindowEvent, update_timers_and_animations},
        };
        use std::{cell::Cell, time::Duration};
        let now = Rc::new(Cell::new(Duration::ZERO));
        let clock = now.clone();
        let window = crate::popup::test_window_with_clock(move || clock.get());
        let dock = new_dock()?;
        dock.set_external_popup(true);
        dock.set_online(true);
        dock.set_output_width(900.);
        dock.set_limit(336.);
        dock.set_items(test_items(&["a", "b", "c", "d", "e", "f"]));
        dock.show()?;
        window.set_size(LogicalSize::new(336., 80.));
        let position = LogicalPosition::new(168., 40.);
        window.dispatch_event(WindowEvent::PointerMoved { position });
        update_timers_and_animations();
        now.set(Duration::from_millis(410));
        update_timers_and_animations();
        let before = dock.get_popup_state();
        assert_eq!(before.app.id, "b");
        window.dispatch_event(WindowEvent::PointerScrolled {
            position,
            delta_x: -12.,
            delta_y: 0.,
        });
        update_timers_and_animations();
        let after = dock.get_popup_state();
        assert_eq!(after.app.id, before.app.id);
        assert!((before.left - after.left - 12.).abs() < 1.);
        let mut config = Config::parse(crate::config::MINIMAL)?;
        config.motion = false;
        config.apply_colors(dock.global::<Theme>());
        window.dispatch_event(WindowEvent::PointerExited);
        dock.set_auto_hide(true);
        update_timers_and_animations();
        window.set_size(LogicalSize::new(336., 4.));
        window.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(168., 1.),
        });
        update_timers_and_animations();
        now.set(now.get() + Duration::from_millis(210));
        update_timers_and_animations();
        assert!(dock.get_raised());
        window.set_size(LogicalSize::new(336., 90.));
        window.dispatch_event(WindowEvent::PointerMoved { position });
        update_timers_and_animations();
        now.set(now.get() + Duration::from_millis(410));
        update_timers_and_animations();
        let reopened = dock.get_popup_state();
        assert_eq!(reopened.app.id, before.app.id);
        assert!((before.left - reopened.left).abs() < 1.);
        Ok(())
    }

    #[test]
    fn preview_layer_keeps_the_strip_edge_and_only_anchors_its_own_width() {
        for bottom in [true, false] {
            for zone in [ExclusiveZone::Normal, ExclusiveZone::Ignore] {
                let base = LayerConfig {
                    anchors: Anchors {
                        top: !bottom,
                        bottom,
                        ..Default::default()
                    },
                    margins: Margins {
                        top: if bottom { 0 } else { 12 },
                        bottom: if bottom { 12 } else { 0 },
                        ..Default::default()
                    },
                    exclusive_zone: zone,
                    keyboard: KeyboardMode::OnDemand,
                    output: Some(3),
                    ..Default::default()
                };
                let popup = preview_layer(base, 42., 80);
                assert_eq!(popup.output, Some(3));
                assert_eq!(popup.exclusive_zone, zone);
                assert_eq!(popup.keyboard, KeyboardMode::None);
                assert!(popup.anchors.left && !popup.anchors.right);
                assert!(!popup.anchors.stretches_vertically());
                assert_eq!(popup.margins.left, 42);
                assert_eq!(popup.margins.top, if bottom { 0 } else { 92 });
                assert_eq!(popup.margins.bottom, if bottom { 92 } else { 0 });
            }
        }
    }

    #[test]
    fn dock_activation_resolves_the_current_group_and_global_focus() {
        let catalog = Catalog::index(Vec::new());
        let space = |active, keys: &[&str]| crate::SpaceItem {
            active,
            windows: ModelRc::new(VecModel::from(
                keys.iter()
                    .map(|key| crate::WindowTarget {
                        key: (*key).into(),
                        application: "editor".into(),
                        current: *key == "22",
                        ..Default::default()
                    })
                    .collect::<Vec<_>>(),
            )),
            ..Default::default()
        };
        let mut spaces = ModelRc::new(VecModel::from(vec![
            space(false, &["11"]),
            space(true, &["20", "22"]),
        ]));
        assert_eq!(
            activation(&catalog, &spaces, "elsewhere", "editor"),
            Activation::Focus("22".into())
        );
        assert_eq!(
            activation(&catalog, &spaces, "22", "editor"),
            Activation::Previous
        );
        spaces = ModelRc::new(VecModel::from(vec![space(true, &[])]));
        assert_eq!(
            activation(&catalog, &spaces, "", "editor"),
            Activation::Launch
        );
        spaces = ModelRc::new(VecModel::from(vec![space(true, &["33"])]));
        assert_eq!(
            activation(&catalog, &spaces, "", "editor"),
            Activation::Focus("33".into())
        );
    }

    #[test]
    fn raster_sizes_match_both_zoom_endpoints() {
        assert_eq!(icon_sizes(1.), (44, 56));
        assert_eq!(icon_sizes(1.25), (55, 70));
        assert_eq!(icon_sizes(2.), (88, 112));
    }
    #[test]
    fn pins_merge_with_matching_windows_and_follow_active_window() {
        let app = slintlu::launcher::AppEntry::parse(
            "org.example.Test.desktop",
            std::path::Path::new("test.desktop"),
            "[Desktop Entry]\nType=Application\nName=Test\nExec=test\nStartupWMClass=demo-test\n",
            None,
        )
        .unwrap();
        let catalog = Catalog::index(vec![app]);
        let state = Snapshot {
            catalog_generation: 0,
            pins: vec!["missing.desktop".into(), "org.example.Test.desktop".into()],
            windows: vec![
                ("org.example.Test".into(), "10".into(), false, true),
                ("Demo-Test".into(), "11".into(), true, false),
                ("other".into(), "13".into(), false, false),
            ],
            titles: Default::default(),
            size: (44, 56),
        };
        let rows = state.entries(&catalog);
        assert_eq!(rows.len(), 3);
        assert!(rows[0].key.is_empty() && rows[0].pinned);
        assert_eq!(rows[1].id, "org.example.Test.desktop");
        assert_eq!(rows[1].key, "11");
        assert!(rows[1].active && rows[1].urgent && rows[1].pinned);
        assert_eq!(rows[1].windows, [("10", false), ("11", true)]);
        assert_eq!(rows[2].key, "13");
        assert!(!rows[2].pinned);
    }
}

#[test]
fn preview_navigation_targets_the_selected_window() -> Result<()> {
    use slint::{
        LogicalSize,
        platform::{Key, WindowEvent, update_timers_and_animations},
    };
    let window = crate::popup::test_window();
    let dock = new_dock()?;
    dock.set_bottom(true);
    dock.set_online(true);
    dock.set_previews(true);
    dock.set_items(ModelRc::new(VecModel::from(vec![DockItem {
        id: "editor".into(),
        title: "Editor".into(),
        available: true,
        symbol: "editor".into(),
        windows: ModelRc::new(VecModel::from(vec![
            crate::DockWindow {
                key: "21".into(),
                title: "One".into(),
                current: true,
            },
            crate::DockWindow {
                key: "27".into(),
                title: "Two · a particularly long document title for a narrow screen".into(),
                current: false,
            },
        ])),
        ..Default::default()
    }])));
    let actions = Rc::new(RefCell::new(Vec::new()));
    let log = actions.clone();
    dock.on_target(move |key, close| log.borrow_mut().push((key.to_string(), close)));
    dock.show()?;
    window.set_size(LogicalSize::new(336., 216.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let key = |key: Key| {
        window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        update_timers_and_animations();
    };
    // A disconnect can arrive while the artwork worker still has the old window rows.
    dock.invoke_navigate();
    key(Key::RightArrow);
    key(Key::UpArrow);
    dock.set_online(false);
    update_timers_and_animations();
    key(Key::Delete);
    key(Key::Escape);
    assert!(actions.borrow().is_empty());
    dock.set_online(true);
    for action in [Key::Escape, Key::Delete, Key::Return] {
        dock.invoke_navigate();
        key(Key::RightArrow);
        key(Key::UpArrow);
        if action == Key::Escape {
            crate::design::render_variants("dock", &window, (336, 216), |c| {
                c.apply_colors(dock.global::<Theme>());
                dock.window().request_redraw();
            })?;
        }
        key(action);
    }
    assert_eq!(
        *actions.borrow(),
        [("27".to_owned(), true), ("27".to_owned(), false)]
    );
    Ok(())
}

#[test]
fn disappearing_selection_never_retargets_delete() -> Result<()> {
    use slint::{
        LogicalSize,
        platform::{Key, WindowEvent, update_timers_and_animations},
    };
    let window = crate::popup::test_window();
    let dock = new_dock()?;
    dock.set_online(true);
    dock.set_previews(true);
    dock.set_single(true);
    let rows = Rc::new(VecModel::from(
        ["11", "22"]
            .map(|key| crate::DockWindow {
                key: key.into(),
                ..Default::default()
            })
            .to_vec(),
    ));
    dock.set_items(ModelRc::new(VecModel::from(vec![DockItem {
        id: "editor".into(),
        available: true,
        windows: rows.clone().into(),
        ..Default::default()
    }])));
    let actions = Rc::new(RefCell::new(Vec::new()));
    let log = actions.clone();
    dock.on_target(move |key, _| log.borrow_mut().push(key));
    let log = actions.clone();
    dock.on_activate(move |id, _| log.borrow_mut().push(id));
    dock.show()?;
    window.set_size(LogicalSize::new(144., 216.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let key = |k: Key| {
        window.dispatch_event(WindowEvent::KeyPressed { text: k.into() });
        update_timers_and_animations();
    };
    dock.invoke_navigate();
    key(Key::RightArrow);
    key(Key::DownArrow);
    rows.remove(0);
    update_timers_and_animations();
    key(Key::Delete);
    key(Key::Return);
    assert!(
        actions.borrow().is_empty(),
        "another window was targeted: {:?}",
        actions.borrow()
    );
    Ok(())
}

#[test]
fn rapid_hover_keeps_the_last_preview_and_scales_a_crowded_dock() -> Result<()> {
    use slint::{
        LogicalPosition, LogicalSize, Rgb8Pixel,
        platform::{Key, PointerEventButton, WindowEvent, update_timers_and_animations},
    };
    let window = crate::popup::test_window();
    let dock = new_dock()?;
    dock.set_bottom(true);
    dock.set_online(true);
    dock.set_previews(true);
    dock.set_limit(336.);
    dock.set_zoom(true);
    let mut config = Config::parse(crate::config::MINIMAL)?;
    config.motion = true;
    config.apply_colors(dock.global::<Theme>());
    let items = (0..40)
        .map(|id| DockItem {
            id: format!("app{id}").into(),
            title: format!("Application {id}").into(),
            available: true,
            windows: ModelRc::new(VecModel::from(
                (0..7)
                    .map(|row| crate::DockWindow {
                        key: format!("{id}/{row}").into(),
                        title: "A document with a long title in a narrow window "
                            .repeat(3)
                            .into(),
                        current: false,
                    })
                    .collect::<Vec<_>>(),
            )),
            ..Default::default()
        })
        .collect::<Vec<_>>();
    dock.set_items(ModelRc::new(VecModel::from(items)));
    let selected = Rc::new(RefCell::new(Vec::new()));
    let log = selected.clone();
    dock.on_target(move |id, close| log.borrow_mut().push((id.to_string(), close)));
    let activated = Rc::new(RefCell::new(Vec::new()));
    let log = activated.clone();
    dock.on_activate(move |id, _| log.borrow_mut().push(id.to_string()));
    dock.show()?;
    window.set_size(LogicalSize::new(336., 80.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let hover = |x, y| {
        window.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        });
        update_timers_and_animations();
    };
    let wait = |ms| {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        update_timers_and_animations();
    };
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    update_timers_and_animations();
    for x in [106., 170., 234., 298., 106., 170., 298.] {
        hover(x, 40.);
    }
    wait(410);
    // Five visible rows, header and the 80 px icon strip. Cross the gap twice.
    window.set_size(LogicalSize::new(336., 348.));
    hover(298., 308.);
    // The old 245 ms close timer used to leave a blank before the 360 ms reveal.
    hover(234., 308.);
    wait(285);
    click(160., 56.);
    assert_eq!(*selected.borrow(), [("2/0".to_owned(), false)]);
    selected.borrow_mut().clear();
    window.set_size(LogicalSize::new(336., 80.));
    hover(298., 40.);
    wait(410);
    window.set_size(LogicalSize::new(336., 348.));
    hover(298., 308.);
    hover(296., 265.);
    hover(160., 56.);
    wait(300);
    hover(298., 308.);
    hover(160., 56.);
    click(160., 56.);
    assert_eq!(*selected.borrow(), [("3/0".to_owned(), false)]);
    window.set_size(LogicalSize::new(336., 80.));
    hover(106., 40.);
    click(106., 40.);
    assert_eq!(*activated.borrow(), ["app0"]);
    dock.invoke_navigate();
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::LeftArrow.into(),
    });
    for scale_factor in [1., 1.25, 1.5, 2.] {
        config.light = !config.light;
        config.motion = false;
        config.apply_colors(dock.global::<Theme>());
        window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
        window.set_size(LogicalSize::new(336., 348.));
        let width = (336. * scale_factor) as usize;
        let mut pixels = vec![Rgb8Pixel::default(); width * (348. * scale_factor) as usize];
        update_timers_and_animations();
        window.request_redraw();
        window.draw_if_needed(|r| {
            r.render(&mut pixels, width);
        });
        assert!(pixels.windows(2).any(|p| p[0] != p[1]));
    }
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Return.into(),
    });
    assert_eq!(*activated.borrow(), ["app0", "app39"]);
    Ok(())
}
