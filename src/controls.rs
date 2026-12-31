use crate::{
    Controls, Panel, Rail, Result, Section, Theme,
    config::{Card, Config, Widget},
    design::Palette,
};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

pub fn section(c: &Config, card: Card) -> Option<Section> {
    match card {
        Card::Shortcuts if c.enabled(Widget::Overview) || c.enabled(Widget::Layout) => {
            Some(Section::Shortcuts)
        }
        Card::Audio if c.enabled(Widget::Volume) => Some(Section::Audio),
        Card::Workspaces if c.enabled(Widget::Workspaces) => Some(Section::Workspaces),
        Card::System if c.has_metrics() => Some(Section::System),
        Card::Colors => Some(Section::Colors),
        _ => None,
    }
}

fn sections(c: &Config) -> Vec<Section> {
    c.cards
        .iter()
        .filter_map(|card| section(c, *card))
        .collect()
}

fn refresh(window: &Controls, panel: &Panel) {
    let rail = panel.global::<Rail>();
    window.set_online(rail.get_online());
    window.set_status(rail.get_status());
    window.set_minutes(rail.get_minutes());
    window.set_time(rail.get_time());
    window.set_date(rail.get_date());
    window.set_layout_name(rail.get_layout_name());
    window.set_overview(rail.get_in_overview());
    window.set_volume(rail.get_volume());
    window.set_muted(rail.get_muted());
    let playback = window.global::<crate::Playback>();
    if window.get_has_audio() {
        playback.set_output_route(rail.get_output_route());
        playback.set_input_route(rail.get_input_route());
    }
    window.set_cpu(rail.get_cpu());
    window.set_memory(rail.get_memory());
    window.set_battery(rail.get_battery());
    window.set_charging(rail.get_charging());
}

fn bind_navigation(window: &Controls, panel: &Panel) {
    window.set_spaces(panel.global::<Rail>().get_spaces());
    let parent = panel.as_weak();
    window.on_workspace_cursor(move || {
        parent
            .upgrade()
            .map_or(-1, |panel| panel.global::<Rail>().get_selected())
    });
    let parent = panel.as_weak();
    window.on_focus_window(move |key| {
        if let Some(panel) = parent.upgrade() {
            panel.global::<Rail>().invoke_focus_window(key);
        }
    });
    let parent = panel.as_weak();
    window.on_cycle(move |delta| {
        if let Some(panel) = parent.upgrade() {
            panel.global::<Rail>().invoke_cycle(delta);
        }
    });
    let parent = panel.as_weak();
    window.on_activate(move |action, key| {
        if let Some(panel) = parent.upgrade() {
            let rail = panel.global::<Rail>();
            if action == crate::Module::Workspaces {
                if let Some(index) = rail.get_spaces().iter().position(|space| space.key == key) {
                    rail.invoke_pick(index as i32);
                }
            } else {
                rail.invoke_activate(action, key);
            }
        }
    });
}

pub struct Popup {
    pub(crate) window: Controls,
    panel: slint::Weak<Panel>,
}

impl Popup {
    pub fn open(c: &Config, panel: &Panel, origin: Widget, demo: bool) -> Result<Self> {
        let window = Controls::new()?;
        crate::popup::place(window.window(), c, origin, "micarail-controls")?;
        let adapter = slintlu::window_for(window.window()).ok_or("Missing controls layer")?;
        let original = adapter.role();
        let mut centered = original.clone();
        if let slintlu::SurfaceRole::Layer(layer) = &mut centered {
            if let Some(output) = slintlu::outputs()
                .into_iter()
                .find(|o| Some(o.id) == layer.output)
            {
                let available = output.height - c.height - 2 * c.margin - 8;
                if available > 0 {
                    window.set_home_limit(available as f32);
                }
                window.set_gallery_width((output.width - 48).clamp(400, 1000) as f32);
            }
            layer.anchors = slintlu::Anchors::NONE;
            layer.margins = Default::default();
            layer.exclusive_zone = slintlu::ExclusiveZone::Ignore;
            layer.layer = slintlu::Layer::Overlay;
        }
        let target = window.as_weak();
        window.on_center_sheet(move |active| {
            if let Some(window) = target.upgrade()
                && let Some(adapter) = slintlu::window_for(window.window())
            {
                adapter.set_role(if active {
                    centered.clone()
                } else {
                    original.clone()
                });
            }
        });
        window.set_sections(ModelRc::new(VecModel::from(sections(c))));
        window.set_motion(c.motion);
        window.set_family(c.font.clone().into());
        window.set_has_layout(c.enabled(Widget::Layout));
        window.set_has_overview(c.enabled(Widget::Overview));
        window.set_has_cpu(c.enabled(Widget::Cpu));
        window.set_has_memory(c.enabled(Widget::Memory));
        window.set_has_battery(c.enabled(Widget::Battery));
        window.set_has_audio(c.enabled(Widget::Volume));
        window.set_has_clock(c.enabled(Widget::Clock));
        window.on_dismiss(|| crate::toggle_controls(Widget::Settings));
        window.on_launcher(crate::toggle_launcher);
        window.set_has_dock(c.dock);
        window.global::<crate::TrayView>().set_shown(c.show_tray);
        let owner = panel.as_weak();
        window.on_keyboard_dock(move || {
            let Some(panel) = owner.upgrade() else { return };
            let rail = panel.global::<Rail>();
            if rail.invoke_keyboard_dock_ready() {
                crate::toggle_controls(Widget::Settings);
                if !rail.invoke_keyboard_dock() {
                    crate::toggle_controls(Widget::Settings);
                }
            } else {
                crate::with_app(|app| {
                    app.notices.message(
                        "Dock unavailable",
                        "Leave full-screen mode before opening the Dock.",
                    )
                });
            }
        });
        window.on_configure(crate::open_settings);
        crate::session::bind(&window, demo);
        crate::wireless::bind(&window, demo);
        crate::devices::bind(&window, demo);
        crate::wallpaper::bind(&window, demo);
        crate::capture::bind(&window, demo)?;
        crate::record::bind(&window, panel, c.dock, demo)?;
        window.on_calendar(crate::toggle_calendar);
        window.on_choose(crate::quick_theme);
        bind_navigation(&window, panel);
        let parent = panel.as_weak();
        window.on_audio(move |level| {
            if let Some(panel) = parent.upgrade() {
                let rail = panel.global::<Rail>();
                if rail.get_volume() >= 0 {
                    if level < 0 {
                        rail.invoke_adjust(0)
                    } else {
                        rail.invoke_set_level(level)
                    }
                }
            }
        });
        let weak = window.as_weak();
        let parent = panel.as_weak();
        panel.global::<Rail>().on_refresh_controls(move || {
            if let (Some(window), Some(panel)) = (weak.upgrade(), parent.upgrade()) {
                refresh(&window, &panel);
            }
        });
        refresh(&window, panel);
        let popup = Self {
            window,
            panel: panel.as_weak(),
        };
        popup.style(c);
        popup.window.show()?;
        Ok(popup)
    }

    pub fn recording(&self) -> bool {
        let view = self.window.global::<crate::Recording>();
        view.get_selecting() || view.get_ready() || view.get_active()
    }

    pub fn style(&self, c: &Config) {
        c.apply_colors(self.window.global::<Theme>());
        let colors =
            Palette::ALL.map(|p| slint::Color::from_argb_encoded(0xff000000 | p.colors(c.light).1));
        self.window
            .set_colors(ModelRc::new(VecModel::from(Vec::from(colors))));
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        if let Some(panel) = self.panel.upgrade() {
            self.window.global::<crate::Recording>().invoke_stop();
            if self.recording() {
                crate::record::exclude(&panel, false);
                panel.global::<Rail>().invoke_hide_dock(false);
            }
            panel.global::<Rail>().on_refresh_controls(|| {});
        }
        let _ = self.window.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn popup_and_bar_share_one_pending_workspace_and_reject_vanished_ids() {
        use crate::{Module, SpaceItem};
        use slint::platform::{
            Platform, PointerEventButton, WindowAdapter, WindowEvent,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        };
        use std::{cell::RefCell, rc::Rc};

        struct Offscreen;
        impl Platform for Offscreen {
            fn create_window_adapter(
                &self,
            ) -> std::result::Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
        }
        slint::platform::set_platform(Box::new(Offscreen)).unwrap();
        let panel = Panel::new().unwrap();
        let rail = panel.global::<Rail>();
        let rows = Rc::new(VecModel::from(
            ["11", "22", "33"]
                .map(|key| SpaceItem {
                    key: key.into(),
                    ..Default::default()
                })
                .to_vec(),
        ));
        rail.set_spaces(ModelRc::from(rows.clone()));
        rail.set_current(0);
        let sent = Rc::new(RefCell::new(Vec::new()));
        rail.on_activate({
            let sent = sent.clone();
            move |action, key| sent.borrow_mut().push((action, key.to_string()))
        });
        let popup = Controls::new().unwrap();
        bind_navigation(&popup, &panel);
        popup.set_sections(ModelRc::new(VecModel::from(vec![Section::Workspaces])));
        popup.window().set_size(slint::LogicalSize::new(400., 208.));
        assert_eq!(popup.get_selected_workspace(), 0);

        let position = slint::LogicalPosition::new(200., 164.);
        let button = PointerEventButton::Left;
        popup
            .window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        assert_eq!(rail.get_current(), 0); // Nothing has been confirmed yet.
        assert_eq!(popup.get_selected_workspace(), 1);
        popup
            .window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        rail.invoke_cycle(1);
        assert_eq!(popup.get_selected_workspace(), 2);
        rail.set_current(1); // The earlier reply must not clobber the later selection.
        assert_eq!(popup.get_selected_workspace(), 2);
        rail.set_pending(-1); // Same fallback the confirmation timer uses.
        assert_eq!(popup.get_selected_workspace(), 1);
        rows.remove(2);
        popup.invoke_activate(Module::Workspaces, "33".into());
        assert_eq!(
            &*sent.borrow(),
            &[
                (Module::Workspaces, String::from("22")),
                (Module::Workspaces, String::from("33"))
            ]
        );
        assert_eq!(popup.get_selected_workspace(), 1);

        for id in 40..49 {
            rows.push(SpaceItem {
                key: id.to_string().into(),
                ..Default::default()
            });
        }
        let drag_end = slint::LogicalPosition::new(95., 164.);
        popup
            .window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        popup
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position: drag_end });
        popup.window().dispatch_event(WindowEvent::PointerReleased {
            position: drag_end,
            button,
        });
        assert_eq!(
            sent.borrow().len(),
            2,
            "panning a crowded strip must not switch workspace"
        );
    }

    #[test]
    fn system_card_respects_order_and_enabled_widgets() {
        let mut c = Config::parse(crate::config::MINIMAL).unwrap();
        c.cards = vec![Card::System, Card::Colors];
        assert_eq!(sections(&c), [Section::Colors]);
        for metric in [Widget::Cpu, Widget::Memory, Widget::Battery] {
            c.left = vec![metric];
            assert_eq!(sections(&c), [Section::System, Section::Colors]);
        }
        c.cards.clear();
        assert!(sections(&c).is_empty());
    }
    #[test]
    fn cards_follow_preferences_and_enabled_services() {
        let c = Config::parse(&format!(
            "{}\ncards=['colors','audio','shortcuts','workspaces']",
            crate::config::MINIMAL
        ))
        .unwrap();
        assert_eq!(sections(&c), [Section::Colors, Section::Workspaces]);
    }
}

#[test]
fn short_control_center_keeps_bottom_actions_reachable_after_return() -> Result<()> {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{Key, PointerEventButton, WindowEvent},
    };
    let window = crate::popup::test_window();
    let ui = Controls::new()?;
    let mut c = Config::parse(crate::config::DEFAULT)?;
    c.motion = false;
    c.apply_colors(ui.global::<Theme>());
    ui.set_has_clock(true);
    ui.set_time("09:41".into());
    ui.set_sections(ModelRc::new(VecModel::from(sections(&c))));
    ui.set_home_limit(440.);
    ui.show()?;
    window.set_size(LogicalSize::new(400., 440.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let key = |k: Key| window.dispatch_event(WindowEvent::KeyPressed { text: k.into() });
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    key(Key::PageDown);
    key(Key::PageDown);
    click(56., 360.);
    assert!(ui.get_capture_open());
    key(Key::Escape);
    assert!(!ui.get_capture_open());
    click(175., 302.);
    assert!(ui.get_devices_open());
    key(Key::Escape);
    key(Key::PageUp);
    key(Key::PageUp);
    click(220., 39.);
    assert!(ui.get_power_open());
    Ok(())
}

#[test]
fn home_shortcuts_stay_out_of_detail_sheets() -> Result<()> {
    use slint::platform::{Key, WindowEvent};
    use std::{cell::RefCell, rc::Rc};
    let window = crate::popup::test_window();
    let ui = Controls::new()?;
    let events = Rc::new(RefCell::new(Vec::new()));
    let open = events.clone();
    ui.on_launcher(move |favorites| {
        open.borrow_mut()
            .push(if favorites { "pins" } else { "apps" })
    });
    let edit = events.clone();
    ui.on_configure(move || edit.borrow_mut().push("settings"));
    ui.show()?;
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let press = |text| window.dispatch_event(WindowEvent::KeyPressed { text });
    press(Key::Control.into());
    press(",".into());
    press(" ".into());
    window.dispatch_event(WindowEvent::KeyPressRepeated { text: " ".into() });
    press(Key::Shift.into());
    press(" ".into());
    ui.set_capture_open(true);
    press(",".into());
    press(" ".into());
    assert_eq!(*events.borrow(), ["settings", "apps", "pins"]);
    Ok(())
}
