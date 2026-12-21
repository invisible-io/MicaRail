use crate::{
    Dock, DockItem, Panel, Rail, Result, Theme,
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
    panel: slint::Weak<Panel>,
    pins: Rc<RefCell<Vec<String>>>,
}

#[derive(Default, PartialEq)]
struct Snapshot {
    pins: Vec<String>,
    windows: Vec<(String, String, bool)>,
    size: (u32, u32),
}

impl Snapshot {
    fn entries(&self, catalog: &Catalog) -> Vec<(String, String, bool)> {
        let mut rows: Vec<_> = self
            .pins
            .iter()
            .map(|id| (id.clone(), String::new(), false))
            .collect();
        for (app, key, active) in &self.windows {
            let id = catalog.for_window(app).map_or(app, |e| &e.id);
            if let Some(row) = rows.iter_mut().find(|r| &r.0 == id) {
                if row.1.is_empty() || *active {
                    row.1.clone_from(key);
                    row.2 = *active;
                }
            } else {
                rows.push((id.clone(), key.clone(), *active));
            }
        }
        rows
    }
}

fn icon_sizes(scale: f32) -> (u32, u32) {
    let pixels = |logical: f32| (logical * scale).round().clamp(1., 256.) as u32;
    (pixels(44.), pixels(56.))
}

fn worker(window: &Dock) -> Result<mpsc::Sender<Arc<Snapshot>>> {
    let (tx, rx) = mpsc::channel::<Arc<Snapshot>>();
    let weak = window.as_weak();
    std::thread::Builder::new()
        .name("dock-artwork".into())
        .spawn(move || {
            let catalog = Catalog::installed_apps();
            let mut cache = std::collections::HashMap::new();
            while let Ok(first) = rx.recv() {
                let state = rx.try_iter().last().unwrap_or(first);
                let mut rows = Vec::new();
                for (id, key, active) in state.entries(catalog) {
                    let app = catalog.resolve(&id);
                    if cache.len() >= 64 {
                        cache.clear();
                    }
                    let image = cache
                        .entry((id.clone(), state.size))
                        .or_insert_with(|| {
                            let path =
                                crate::icons::application_icon(app.map_or("", |a| &a.icon), &id)?;
                            crate::icons::dock_pair(&path, state.size)
                        })
                        .clone();
                    let title = app.map_or(id.as_str(), |a| a.name.as_str()).to_owned();
                    let pinned = state.pins.contains(&id);
                    rows.push((id, key, title, image, active, pinned, app.is_some()));
                }
                if weak
                    .upgrade_in_event_loop(move |dock| {
                        let items = rows
                            .into_iter()
                            .map(
                                |(id, key, title, image, active, pinned, available)| DockItem {
                                    symbol: crate::panel::app_symbol(
                                        id.trim_end_matches(".desktop"),
                                    ),
                                    id: id.into(),
                                    key: key.into(),
                                    title: title.into(),
                                    active,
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
                                },
                            )
                            .collect::<Vec<_>>();
                        let model = dock.get_items();
                        if model.row_count() != items.len() {
                            dock.set_items(ModelRc::new(VecModel::from(items)));
                        } else {
                            for (i, item) in items.into_iter().enumerate() {
                                if model.row_data(i).as_ref() != Some(&item) {
                                    model.set_row_data(i, item);
                                }
                            }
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

impl Shelf {
    pub fn open(panel: &Panel, c: &Config, demo: bool) -> Result<Self> {
        let window = Dock::new()?;
        let owner = panel.as_weak();
        window.on_density_changed(move || {
            if let Some(panel) = owner.upgrade() {
                panel.global::<Rail>().invoke_refresh_dock();
            }
        });
        let tx = worker(&window)?;
        let pins = Rc::new(RefCell::new(c.pinned_apps.clone()));
        let current = pins.clone();
        let weak = panel.as_weak();
        let dock = window.as_weak();
        let previous = RefCell::new(None);
        let visibility = window.as_weak();
        panel.global::<Rail>().on_hide_dock(move |hide| {
            if let Some(window) = visibility.upgrade() {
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
            let mut windows = Vec::new();
            for space in rail.get_spaces().iter() {
                for target in space.windows.iter() {
                    windows.push((
                        target.application.to_string(),
                        target.key.to_string(),
                        target.current && space.active,
                    ));
                }
            }
            if !rail.get_online() {
                dock.set_covered(false);
            }
            let size = icon_sizes(dock.window().scale_factor());
            let mut previous = previous.borrow_mut();
            if previous.as_ref().is_some_and(|s: &Arc<Snapshot>| {
                s.size == size && s.windows == windows && s.pins == *current.borrow()
            }) {
                return;
            }
            let snapshot = Arc::new(Snapshot {
                windows,
                size,
                pins: current.borrow().clone(),
            });
            *previous = Some(snapshot.clone());
            let _ = tx.send(snapshot);
        });
        let weak = panel.as_weak();
        window.on_activate(move |id, key| {
            if demo {
                return;
            }
            let Some(panel) = weak.upgrade() else { return };
            let rail = panel.global::<Rail>();
            if !key.is_empty() {
                if rail
                    .get_spaces()
                    .iter()
                    .any(|s| s.windows.iter().any(|w| w.key == key))
                {
                    rail.invoke_dock_focus(key);
                }
            } else if let Some(app) = Catalog::installed_apps().resolve(&id)
                && slintlu::launcher::launch(app, None).is_err()
            {
                eprintln!("Could not launch Dock application");
            }
        });
        window.on_library(|| crate::toggle_launcher(false));
        window.on_pin(crate::launcher::pin);
        let shelf = Self {
            window,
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
    }

    pub fn pins(&self, pins: &[String]) {
        *self.pins.borrow_mut() = pins.to_vec();
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Rail>().invoke_refresh_dock();
        }
    }

    pub fn style(&self, c: &Config) -> Result<()> {
        c.apply_colors(self.window.global::<Theme>());
        self.window.set_zoom(c.dock_zoom);
        self.window.set_auto_hide(c.dock_auto_hide);
        let output = slintlu::outputs()
            .into_iter()
            .find(|o| c.output.as_ref().is_none_or(|name| name == &o.name))
            .ok_or("Dock output unavailable")?;
        self.window.set_limit((output.width as f32 - 32.).max(96.));
        let bottom = c
            .dock_edge
            .map_or(c.edge == Edge::Top, |edge| edge == Edge::Bottom);
        self.window.set_bottom(bottom);
        let gap = if c.dock_auto_hide {
            0
        } else if bottom == (c.edge == Edge::Bottom) {
            c.margin + c.height + 8
        } else {
            12
        };
        slintlu::window_for(self.window.window())
            .ok_or("Missing Dock layer")?
            .set_role(SurfaceRole::Layer(LayerConfig {
                namespace: "micarail-dock".into(),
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
            }));
        Ok(())
    }
}
impl Drop for Shelf {
    fn drop(&mut self) {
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
        let dock = Dock::new().unwrap();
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
            pins: vec!["missing.desktop".into(), "org.example.Test.desktop".into()],
            windows: vec![
                ("org.example.Test".into(), "10".into(), false),
                ("Demo-Test".into(), "11".into(), true),
                ("other".into(), "13".into(), false),
            ],
            size: (44, 56),
        };
        let rows = state.entries(&catalog);
        assert_eq!(rows.len(), 3);
        assert!(rows[0].1.is_empty());
        assert_eq!(
            rows[1],
            ("org.example.Test.desktop".into(), "11".into(), true)
        );
        assert_eq!(rows[2].1, "13");
    }
}
