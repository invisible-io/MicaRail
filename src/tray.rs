//! One SNI host for the session. All icon decoding and bus calls run off the UI thread.
use crate::{Controls, TrayCommand, TrayRow, TrayView, icons};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use slintlu::dbus::tray::{Tray, TrayIcon, TrayItem, TrayStatus};
use std::rc::Rc;

struct Item {
    data: TrayItem,
    pixels: Option<icons::Pixels>,
    symbolic: bool,
    straight_alpha: bool,
}

fn pixmap(icon: &TrayIcon) -> Option<icons::Pixels> {
    if !(1..=1024).contains(&icon.width)
        || !(1..=1024).contains(&icon.height)
        || icon.rgba.len() != (icon.width * icon.height * 4) as usize
    {
        return None;
    }
    Some(icons::Pixels::clone_from_slice(
        &icon.rgba,
        icon.width,
        icon.height,
    ))
}

fn artwork(item: &TrayItem) -> Option<icons::Pixels> {
    let name = if icons::valid_name(&item.icon_name) {
        item.icon_name.as_str()
    } else {
        ""
    };
    icons::application_icon(name, &item.id).and_then(|path| icons::render(&path, 48))
}

#[derive(Default)]
pub struct Host {
    bus: Option<Tray>,
    items: Vec<TrayItem>,
    rows: Rc<VecModel<TrayRow>>,
    window: Option<slint::Weak<Controls>>,
    status: &'static str,
}

impl Host {
    pub fn start(live: bool) -> Self {
        let mut host = Self {
            status: "Tray disabled in simulation",
            ..Default::default()
        };
        if live {
            host.status = "Connecting to the system tray…";
            if std::thread::Builder::new()
                .name("tray-host".into())
                .spawn(watch)
                .is_err()
            {
                host.status = "Could not start the tray worker";
            }
        }
        host
    }
    fn update(&mut self, bus: Option<Tray>, items: Vec<Item>) {
        self.status = if bus.is_some() {
            "No tray applications"
        } else {
            "Tray unavailable · check the session bus or host"
        };
        self.bus = bus;
        self.items.clear();
        let mut rows = Vec::new();
        for Item {
            data,
            pixels,
            symbolic,
            straight_alpha,
        } in items
        {
            let icon = if straight_alpha {
                pixels.map(slint::Image::from_rgba8)
            } else {
                pixels.map(slint::Image::from_rgba8_premultiplied)
            };
            let title = [&data.tooltip, &data.title, &data.id, &data.service]
                .into_iter()
                .find(|t| !t.trim().is_empty())
                .map(|s| {
                    s.chars()
                        .take(180)
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect::<String>()
                })
                .unwrap_or_default();
            rows.push(TrayRow {
                key: data.service.as_str().into(),
                title: title.into(),
                icon: icon.unwrap_or_default(),
                urgent: data.status == TrayStatus::NeedsAttention,
                leaving: false,
                symbolic,
            });
            self.items.push(data);
        }
        let animate = self
            .window
            .as_ref()
            .and_then(slint::Weak::upgrade)
            .is_some_and(|w| w.global::<crate::Theme>().get_motion());
        for i in (0..self.rows.row_count()).rev() {
            if let Some(mut old) = self.rows.row_data(i)
                && !rows.iter().any(|r| r.key == old.key)
            {
                if !animate {
                    self.rows.remove(i);
                    continue;
                }
                old.leaving = true;
                self.rows.set_row_data(i, old);
            }
        }
        for row in rows {
            if let Some(i) = self.rows.iter().position(|old| old.key == row.key) {
                self.rows.set_row_data(i, row);
            } else {
                self.rows.push(row);
            }
        }
        if let Some(window) = self.window.as_ref().and_then(slint::Weak::upgrade) {
            let view = window.global::<TrayView>();
            view.set_status(self.status.into());
            if !self
                .items
                .iter()
                .any(|i| i.service == view.get_target().as_str())
            {
                view.set_target(Default::default());
            }
        }
    }

    pub fn bind(&mut self, window: &Controls) {
        for i in (0..self.rows.row_count()).rev() {
            if self.rows.row_data(i).is_some_and(|r| r.leaving) {
                self.rows.remove(i);
            }
        }
        self.window = Some(window.as_weak());
        let view = window.global::<TrayView>();
        view.set_status(self.status.into());
        view.set_rows(ModelRc::from(self.rows.clone()));
        view.on_toggle(|| {
            crate::with_app(|app| {
                app.writes.submit(
                    &app.prefs,
                    |prefs, path| prefs.save_field(path, |c| c.show_tray = !c.show_tray),
                    |app, saved| {
                        if let Some(controls) = &app.controls {
                            let tray = controls.window.global::<TrayView>();
                            tray.set_shown(app.prefs.config.show_tray);
                            tray.set_save_error(!saved);
                        }
                        Ok(())
                    },
                )
            });
        });
        view.on_gone(|key| {
            crate::with_app(|app| {
                let rows = &app.tray.rows;
                if let Some(i) = rows.iter().position(|r| r.key == key && r.leaving) {
                    rows.remove(i);
                }
                Ok(())
            })
        });
        let owner = window.as_weak();
        view.on_request(move |key, kind, id| {
            let owner = owner.clone();
            crate::with_app(|app| {
                let host = &app.tray;
                let Some(bus) = host.bus.clone() else {
                    return Ok(());
                };
                let Some(item) = host
                    .items
                    .iter()
                    .find(|i| i.service == key.as_str())
                    .cloned()
                else {
                    return Ok(());
                };
                let Some(window) = owner.upgrade() else {
                    return Ok(());
                };
                let view = window.global::<TrayView>();
                if view.get_busy() {
                    return Ok(());
                }
                let menu = kind == 1 || kind == 0 && item.item_is_menu;
                view.set_busy(true);
                view.set_error(Default::default());
                if menu {
                    view.set_target(key);
                    view.set_commands(Default::default());
                }
                let task = std::thread::Builder::new()
                    .name("tray-action".into())
                    .spawn(move || {
                        let result = if menu && !item.menu_path.is_empty() {
                            bus.menu(&item).map(Some)
                        } else if menu {
                            bus.context_menu(&item.service, 0, 0).map(|_| None)
                        } else if kind == 2 {
                            bus.menu_clicked(&item, id).map(|_| None)
                        } else {
                            match bus.activate(&item.service, 0, 0) {
                                Ok(()) => Ok(None),
                                Err(_) if !item.menu_path.is_empty() => bus.menu(&item).map(Some),
                                Err(e) => Err(e),
                            }
                        };
                        let _ = owner.upgrade_in_event_loop(move |window| {
                            let view = window.global::<TrayView>();
                            view.set_busy(false);
                            if menu && view.get_target().as_str() != item.service {
                                return;
                            }
                            match result {
                                Ok(Some(menu)) if !menu.is_empty() => {
                                    view.set_target(item.service.into());
                                    let rows = menu
                                        .into_iter()
                                        .map(|m| TrayCommand {
                                            id: m.id,
                                            title: m.label.into(),
                                            available: m.enabled && !m.has_children,
                                            inset: m.depth.min(6) as i32,
                                            separator: m.separator,
                                            checked: m.toggle_state == 1,
                                        })
                                        .collect::<Vec<_>>();
                                    view.set_commands(ModelRc::new(VecModel::from(rows)));
                                }
                                Ok(None) => view.set_target(Default::default()),
                                _ => view.set_error("Tray action unavailable".into()),
                            }
                        });
                    });
                if let Err(e) = task {
                    view.set_busy(false);
                    view.set_error("Could not start tray action".into());
                    return Err(e.into());
                }
                Ok(())
            });
        });
    }
}
// A monochrome logo can have a filled background and contrasting artwork.
// Only recolor single-tone strokes on a transparent canvas.
fn is_stencil(image: &icons::Pixels) -> bool {
    let mut low = u8::MAX;
    let mut high = 0;
    let mut opaque = 0;
    for p in image.as_slice().iter().filter(|p| p.a > 160) {
        low = low.min(p.r).min(p.g).min(p.b);
        high = high.max(p.r).max(p.g).max(p.b);
        opaque += 1;
    }
    opaque > 0 && opaque * 4 < image.as_slice().len() * 3 && high.saturating_sub(low) < 70
}

#[test]
fn recolors_strokes_without_flattening_two_tone_logos() {
    let pixels = |last| {
        icons::Pixels::clone_from_slice(
            &[0u8, 0, 0, 0, 20, 20, 20, 255, last, last, last, 255],
            3,
            1,
        )
    };
    assert!(is_stencil(&pixels(24)));
    assert!(!is_stencil(&pixels(255)));
}

fn watch() {
    if let Ok(bus) = Tray::connect() {
        let _ = bus.watch(|snapshot| {
            let items = snapshot
                .iter()
                .filter(|item| item.status != TrayStatus::Passive)
                .map(|item| {
                    let raw = item.icon.as_ref().and_then(pixmap);
                    let straight_alpha = raw.is_some();
                    let pixels = raw.or_else(|| artwork(item));
                    let symbolic = pixels.as_ref().is_some_and(is_stencil);
                    let mut data = item.clone();
                    data.icon = None;
                    Item {
                        data,
                        pixels,
                        symbolic,
                        straight_alpha,
                    }
                })
                .collect();
            let sender = bus.clone();
            let _ = slint::invoke_from_event_loop(move || {
                crate::with_app(|app| {
                    app.tray.update(Some(sender), items);
                    Ok(())
                })
            });
        });
    }
    let _ = slint::invoke_from_event_loop(|| {
        crate::with_app(|app| {
            app.tray.update(None, Vec::new());
            Ok(())
        })
    });
}

#[test]
fn eighth_item_opens_overflow_and_back_restores_the_strip() -> crate::Result<()> {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{PointerEventButton, WindowEvent},
    };
    let window = crate::popup::test_window();
    let controls = Controls::new()?;
    let tray = controls.global::<TrayView>();
    let rows = Rc::new(VecModel::from(vec![TrayRow::default(); 7]));
    tray.set_rows(ModelRc::from(rows.clone()));
    controls.show()?;
    window.set_size(LogicalSize::new(400., 536.));
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    click(310., 108.);
    assert!(!tray.get_overflow());
    rows.push(TrayRow::default());
    click(310., 108.);
    assert!(tray.get_overflow());
    click(28., 28.);
    tray.set_shown(false);
    click(310., 108.);
    assert!(!tray.get_overflow());
    tray.set_shown(true);
    click(310., 108.);
    assert!(tray.get_overflow());
    click(28., 28.);
    assert!(!tray.get_overflow());
    Ok(())
}

#[test]
fn rejects_malformed_icon_dimensions() {
    let mut icon = TrayIcon {
        width: 1,
        height: 1,
        rgba: vec![0, 10, 20, 255],
    };
    assert_eq!(pixmap(&icon).unwrap().as_bytes(), icon.rgba);
    icon.width = u32::MAX;
    assert!(pixmap(&icon).is_none());
    icon.width = 2;
    assert!(pixmap(&icon).is_none());
}
