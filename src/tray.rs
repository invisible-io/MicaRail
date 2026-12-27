//! One SNI host for the session. All icon decoding and bus calls run off the UI thread.
use crate::{Controls, TrayCommand, TrayRow, TrayView, icons};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use slintlu::dbus::tray::{Tray, TrayIcon, TrayItem, TrayMenuItem, TrayStatus};
use std::{cell::RefCell, path::Path, rc::Rc};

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
    theme_artwork(&item.icon_theme_path, name).or_else(|| {
        icons::application_icon(name, &item.id).and_then(|path| icons::render(&path, 48))
    })
}

// Some SNI applications install their status artwork in a private directory.
// Only look for the requested image, with a fixed set of theme subdirectories.
fn theme_artwork(directory: &str, name: &str) -> Option<icons::Pixels> {
    let path = Path::new(directory);
    if !path.is_absolute() || !icons::valid_name(name) {
        return None;
    }
    let base = path.canonicalize().ok()?;
    let stem = name
        .strip_suffix(".png")
        .or_else(|| name.strip_suffix(".svg"))
        .unwrap_or(name);
    for subdir in [
        "",
        "hicolor/scalable/status",
        "hicolor/48x48/status",
        "hicolor/32x32/status",
        "hicolor/24x24/status",
        "hicolor/22x22/status",
        "hicolor/16x16/status",
    ] {
        for ext in ["svg", "png"] {
            let candidate = base.join(subdir).join(format!("{stem}.{ext}"));
            if let Ok(file) = candidate.canonicalize()
                && file.starts_with(&base)
                && file
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.len() <= 2 * 1024 * 1024)
                && let Some(pixels) = icons::render(&file, 48)
            {
                return Some(pixels);
            }
        }
    }
    None
}

fn commands(menu: &[TrayMenuItem], parent: Option<i32>) -> Vec<TrayCommand> {
    let (slice, depth) = if let Some(id) = parent {
        let Some((index, item)) = menu.iter().enumerate().find(|(_, m)| m.id == id) else {
            return Vec::new();
        };
        (&menu[index + 1..], item.depth + 1)
    } else {
        (menu, 0)
    };
    slice
        .iter()
        .take_while(|m| m.depth >= depth)
        .filter(|m| m.depth == depth)
        .map(|m| TrayCommand {
            id: m.id,
            title: m.label.as_str().into(),
            available: m.enabled,
            submenu: m.has_children,
            separator: m.separator,
            checked: m.toggle_state == 1,
        })
        .collect()
}

// SlintLu prepares the root before reading its depth-first layout. Ask the
// application to populate the selected branch before refreshing that layout.
fn prepare_submenu(item: &TrayItem, id: i32) -> zbus::Result<()> {
    zbus::block_on(async {
        let connection = zbus::connection::Builder::session()
            .method_timeout(std::time::Duration::from_secs(3))
            .build()
            .await?;
        let menu = zbus::Proxy::new(
            &connection,
            item.bus_name.as_str(),
            item.menu_path.as_str(),
            "com.canonical.dbusmenu",
        )
        .await?;
        let _: bool = menu.call("AboutToShow", &(id,)).await?;
        Ok(())
    })
}

#[derive(Default)]
pub struct Host {
    bus: Option<Tray>,
    items: Vec<TrayItem>,
    rows: Rc<VecModel<TrayRow>>,
    window: Option<slint::Weak<Controls>>,
    status: &'static str,
    saving: bool,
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
            let title = [&data.title, &data.tooltip, &data.id, &data.service]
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
                initial: title
                    .chars()
                    .find(|c| c.is_alphanumeric())
                    .unwrap_or('?')
                    .to_uppercase()
                    .collect::<String>()
                    .into(),
                title: title.into(),
                icon: icon.unwrap_or_default(),
                urgent: data.status == TrayStatus::NeedsAttention,
                leaving: false,
                symbolic,
            });
            self.items.push(data);
        }
        let exit_time = self
            .window
            .as_ref()
            .and_then(slint::Weak::upgrade)
            .map_or(0, |w| w.global::<crate::Theme>().get_exit_time());
        let mut retiring = Vec::new();
        for i in (0..self.rows.row_count()).rev() {
            if let Some(mut old) = self.rows.row_data(i)
                && !rows.iter().any(|r| r.key == old.key)
            {
                if exit_time == 0 {
                    self.rows.remove(i);
                    continue;
                }
                if old.leaving {
                    continue;
                }
                retiring.push(old.key.clone());
                old.leaving = true;
                self.rows.set_row_data(i, old);
            }
        }
        // Overflow rows and a collapsed strip have no live Slint component
        // to report a completed exit. Retire from the shared model instead.
        if !retiring.is_empty() {
            let weak = Rc::downgrade(&self.rows);
            slint::Timer::single_shot(
                std::time::Duration::from_millis(exit_time as u64),
                move || {
                    if let Some(rows) = weak.upgrade() {
                        for key in retiring {
                            if let Some(i) = rows.iter().position(|r| r.key == key && r.leaving) {
                                rows.remove(i);
                            }
                        }
                    }
                },
            );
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
            let present =
                |key: slint::SharedString| self.items.iter().any(|i| i.service == key.as_str());
            if !view.get_requested().is_empty() && !present(view.get_requested()) {
                view.invoke_cancel_request();
            }
            if !view.get_target().is_empty() && !present(view.get_target()) {
                view.invoke_cancel_request();
                view.set_target(Default::default());
                view.set_commands(Default::default());
            }
            if self.items.is_empty() {
                view.set_overflow(false);
                view.set_error(Default::default());
            }
            if !self
                .rows
                .iter()
                .any(|r| !r.leaving && r.title == view.get_tip())
            {
                view.set_tip(Default::default());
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
        view.set_saving(self.saving);
        view.on_toggle(|| {
            crate::with_app(|app| {
                if app.tray.saving {
                    return Ok(());
                }
                let visible = !app.prefs.config.show_tray;
                let result = app.writes.submit(
                    &app.prefs,
                    move |prefs, path| prefs.save_field(path, |c| c.show_tray = visible),
                    |app, saved| {
                        app.tray.saving = false;
                        if let Some(controls) = &app.controls {
                            let tray = controls.window.global::<TrayView>();
                            tray.set_saving(false);
                            tray.set_shown(app.prefs.config.show_tray);
                            tray.set_save_error(!saved);
                        }
                        Ok(())
                    },
                );
                app.tray.saving = result.is_ok();
                if let Some(controls) = &app.controls {
                    let tray = controls.window.global::<TrayView>();
                    tray.set_saving(result.is_ok());
                    tray.set_save_error(result.is_err());
                }
                result
            });
        });
        let parents = Rc::new(RefCell::new(Vec::new()));
        let owner = window.as_weak();
        let stack = parents.clone();
        view.on_descend(move || {
            if let Some(window) = owner.upgrade() {
                let view = window.global::<TrayView>();
                stack
                    .borrow_mut()
                    .push((view.get_menu_title(), view.get_commands()));
                view.set_level(stack.borrow().len() as i32);
            }
        });
        let owner = window.as_weak();
        let stack = parents.clone();
        view.on_ascend(move || {
            let Some(window) = owner.upgrade() else {
                return false;
            };
            let Some((title, model)) = stack.borrow_mut().pop() else {
                return false;
            };
            let view = window.global::<TrayView>();
            view.set_level(stack.borrow().len() as i32);
            view.set_menu_title(title);
            view.set_commands(model);
            true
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
                let revision = view.get_revision();
                let submenu = if kind == 3 {
                    let Some(row) = view
                        .get_commands()
                        .iter()
                        .find(|m| m.id == id && m.submenu && m.available)
                    else {
                        return Ok(());
                    };
                    view.set_loading_submenu(true);
                    Some(row.title.to_string())
                } else {
                    if kind != 2 {
                        parents.borrow_mut().clear();
                        view.set_level(0);
                        let title = host
                            .rows
                            .iter()
                            .find(|r| r.key == key)
                            .map(|r| r.title)
                            .unwrap_or_default();
                        view.set_menu_title(title);
                    }
                    None
                };
                view.set_requested(key.clone());
                view.set_busy(true);
                view.set_error(Default::default());
                if menu {
                    view.set_target(key);
                    view.set_commands(Default::default());
                }
                let task = std::thread::Builder::new()
                    .name("tray-action".into())
                    .spawn(move || {
                        let result = if submenu.is_some() {
                            // Static menus need not implement AboutToShow.
                            let _ = prepare_submenu(&item, id);
                            bus.menu(&item).map(Some)
                        } else if menu && !item.menu_path.is_empty() {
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
                            // Activation can fall back to a menu. Discard every late reply,
                            // including this fallback, once the user has left the page.
                            if view.get_revision() != revision {
                                return;
                            }
                            view.set_busy(false);
                            view.set_loading_submenu(false);
                            view.set_requested(Default::default());
                            match result {
                                Ok(Some(menu)) if !menu.is_empty() => {
                                    let rows = commands(&menu, submenu.as_ref().map(|_| id));
                                    if rows.is_empty() {
                                        view.set_error("Tray action unavailable".into());
                                        return;
                                    }
                                    if let Some(title) = submenu {
                                        view.invoke_descend();
                                        view.set_menu_title(title.into());
                                    }
                                    view.set_target(item.service.into());
                                    view.set_commands(ModelRc::new(VecModel::from(rows)));
                                }
                                Ok(None) => view.set_target(Default::default()),
                                _ => view.set_error("Tray action unavailable".into()),
                            }
                        });
                    });
                if let Err(e) = task {
                    view.set_busy(false);
                    view.set_loading_submenu(false);
                    view.set_requested(Default::default());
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
    click(334., 108.);
    assert!(!tray.get_overflow());
    rows.push(TrayRow::default());
    click(334., 108.);
    assert!(tray.get_overflow());
    click(28., 28.);
    tray.set_shown(false);
    click(334., 108.);
    assert!(!tray.get_overflow());
    tray.set_shown(true);
    click(334., 108.);
    assert!(tray.get_overflow());
    click(28., 28.);
    assert!(!tray.get_overflow());
    Ok(())
}

#[test]
fn private_theme_lookup_stays_in_the_advertised_directory() -> crate::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("tray-theme-{}", std::process::id()));
    let path = root.join("hicolor/24x24/status");
    std::fs::create_dir_all(&path)?;
    std::fs::write(
        path.join("available.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><circle cx="10" cy="10" r="8"/></svg>"#,
    )?;
    let dir = root.to_str().unwrap();
    assert_eq!(theme_artwork(dir, "available").unwrap().width(), 48);
    assert!(theme_artwork(dir, "../available").is_none());
    assert!(theme_artwork("relative", "available").is_none());
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn submenu_shows_only_direct_children_and_escape_restores_the_parent() -> crate::Result<()> {
    let menu = [
        (1, 0, "Status", true),
        (2, 1, "Available", false),
        (3, 1, "Custom", true),
        (4, 2, "Working", false),
        (5, 0, "Quit", false),
    ]
    .map(|(id, depth, label, has_children)| TrayMenuItem {
        id,
        depth,
        label: label.into(),
        has_children,
        enabled: true,
        ..Default::default()
    });
    let rows = commands(&menu, None);
    assert!(rows[0].submenu && rows[0].available);
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), [1, 5]);
    let children = commands(&menu, Some(1));
    assert_eq!(children.iter().map(|r| r.id).collect::<Vec<_>>(), [2, 3]);
    assert_eq!(commands(&menu, Some(3))[0].id, 4);
    assert!(commands(&menu, Some(9)).is_empty());
    let window = crate::popup::test_window();
    let controls = Controls::new()?;
    let tray = controls.global::<TrayView>();
    let mut host = Host::default();
    host.bind(&controls);
    controls.show()?;
    window.set_size(slint::LogicalSize::new(400., 536.));
    tray.set_target("chat".into());
    tray.set_menu_title("Chat".into());
    tray.set_commands(ModelRc::new(VecModel::from(rows)));
    let escape = || {
        slint::platform::update_timers_and_animations();
        window.dispatch_event(slint::platform::WindowEvent::KeyPressed {
            text: slint::platform::Key::Escape.into(),
        });
        window.dispatch_event(slint::platform::WindowEvent::KeyReleased {
            text: slint::platform::Key::Escape.into(),
        });
    };
    tray.set_loading_submenu(true);
    tray.set_busy(true);
    escape();
    assert!(!tray.get_busy() && !tray.get_loading_submenu());
    assert_eq!(tray.get_target(), "chat");
    tray.invoke_descend();
    tray.set_menu_title("Status".into());
    tray.set_commands(ModelRc::new(VecModel::from(children)));
    assert_eq!(tray.get_level(), 1);
    escape();
    assert_eq!(tray.get_menu_title(), "Chat");
    assert_eq!(tray.get_commands().row_data(1).unwrap().title, "Quit");
    assert_eq!(tray.get_level(), 0);
    escape();
    assert!(tray.get_target().is_empty());
    Ok(())
}

#[test]
fn hidden_items_retire_and_leaving_the_menu_invalidates_pending_replies() -> crate::Result<()> {
    use slint::platform::{Key, WindowEvent, update_timers_and_animations};
    let window = crate::popup::test_window();
    let controls = Controls::new()?;
    let tray = controls.global::<TrayView>();
    let mut host = Host::default();
    host.bind(&controls);
    controls.global::<crate::Theme>().set_motion(true);
    controls.show()?;
    let items = |n| {
        (0..n)
            .map(|i| Item {
                data: TrayItem {
                    service: format!("service-{i}"),
                    title: format!("App {i}"),
                    ..Default::default()
                },
                pixels: None,
                symbolic: false,
                straight_alpha: false,
            })
            .collect()
    };
    tray.set_shown(false);
    host.update(None, items(9));
    host.update(None, items(7));
    assert_eq!(host.rows.row_count(), 9);
    // One of the hidden items comes back before the close deadline.
    host.update(None, items(8));
    std::thread::sleep(std::time::Duration::from_millis(160));
    update_timers_and_animations();
    assert_eq!(host.rows.row_count(), 8);
    assert!(host.rows.iter().all(|r| !r.leaving && r.initial == "A"));
    tray.set_shown(true);
    tray.set_overflow(true);
    tray.set_target("service-7".into());
    tray.set_requested("service-7".into());
    tray.set_busy(true);
    let revision = tray.get_revision();
    let escape = || {
        update_timers_and_animations();
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Escape.into(),
        });
        window.dispatch_event(WindowEvent::KeyReleased {
            text: Key::Escape.into(),
        });
    };
    escape();
    assert!(tray.get_overflow() && tray.get_target().is_empty());
    assert!(!tray.get_busy() && tray.get_requested().is_empty());
    assert_ne!(tray.get_revision(), revision);
    escape();
    assert!(!tray.get_overflow());
    tray.set_target("service-7".into());
    controls.global::<crate::Theme>().set_motion(false);
    host.update(None, items(7));
    assert!(tray.get_target().is_empty());
    assert_eq!(host.rows.row_count(), 7);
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
