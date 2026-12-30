use crate::{
    Result,
    config::{Config, Edge, Widget},
};
use slintlu::{Anchors, ExclusiveZone, KeyboardMode, LayerConfig, Margins, SurfaceRole};

// Neutral layer surfaces already avoid the bar's exclusive zone. An
// unreserved bar instead needs its thickness added to each popup margin.
pub(crate) fn panel_zone(c: &Config) -> ExclusiveZone {
    zone(c, crate::SIMULATION.get().copied().unwrap_or(false))
}

fn zone(c: &Config, demo: bool) -> ExclusiveZone {
    if c.reserve_space && !demo {
        // The compositor adds the anchored margin separately.
        ExclusiveZone::Fixed((c.height + c.window_gap) as u32)
    } else {
        ExclusiveZone::Normal
    }
}

pub(crate) fn panel_gap(c: &Config) -> i32 {
    if panel_zone(c) == ExclusiveZone::Normal {
        c.margin + c.height + 8
    } else {
        // Menu placement stays relative to the panel, not the application inset.
        8 - c.window_gap
    }
}

pub fn place(window: &slint::Window, c: &Config, origin: Widget, namespace: &str) -> Result<()> {
    let output = slintlu::outputs()
        .into_iter()
        .find(|o| c.output.as_ref().is_none_or(|name| name == &o.name))
        .ok_or("Output unavailable")?;
    let top = c.edge == Edge::Top;
    let space = panel_gap(c);
    slintlu::window_for(window)
        .ok_or("Popup requires SlintLu")?
        .set_role(SurfaceRole::Layer(LayerConfig {
            namespace: namespace.into(),
            output: Some(output.id),
            anchors: Anchors {
                top,
                bottom: !top,
                left: !c.compact && c.left.contains(&origin),
                right: !c.compact && c.right.contains(&origin),
            },
            margins: Margins {
                left: c.margin,
                right: c.margin,
                top: if top { space } else { 0 },
                bottom: if top { 0 } else { space },
            },
            exclusive_zone: ExclusiveZone::Normal,
            keyboard: KeyboardMode::OnDemand,
            ..Default::default()
        }));
    Ok(())
}

/// Only user-opened, dismissible sheets need keyboard input. The bar remains non-interactive.
pub fn flyout(
    window: &slint::Window,
    guide: crate::PlacementGuide<'_>,
    c: &Config,
    origin: Widget,
    namespace: &str,
) -> Result<()> {
    let output = slintlu::outputs()
        .into_iter()
        .find(|o| c.output.as_ref().is_none_or(|name| name == &o.name))
        .ok_or("Output unavailable")?;
    guide.set_bottom(c.edge == Edge::Bottom);
    guide.set_margin(c.margin as f32);
    guide.set_offset(panel_gap(c) as f32);
    guide.set_side(if !c.compact && c.left.contains(&origin) {
        -1
    } else if !c.compact && c.right.contains(&origin) {
        1
    } else {
        0
    });
    slintlu::window_for(window)
        .ok_or("Flyout requires SlintLu")?
        .set_role(SurfaceRole::Layer(LayerConfig {
            namespace: namespace.into(),
            output: Some(output.id),
            anchors: Anchors::ALL,
            exclusive_zone: ExclusiveZone::Normal,
            keyboard: if namespace == "micarail-dismiss" {
                KeyboardMode::None
            } else {
                KeyboardMode::OnDemand
            },
            layer: slintlu::Layer::Overlay,
            ..Default::default()
        }));
    Ok(())
}

#[cfg(test)]
pub(crate) fn test_window() -> std::rc::Rc<slint::platform::software_renderer::MinimalSoftwareWindow>
{
    let start = std::time::Instant::now();
    test_window_with_clock(move || start.elapsed())
}

#[cfg(test)]
pub(crate) fn test_window_with_clock(
    now: impl Fn() -> std::time::Duration + 'static,
) -> std::rc::Rc<slint::platform::software_renderer::MinimalSoftwareWindow> {
    use slint::{
        PlatformError,
        platform::{
            Platform, WindowAdapter,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        },
    };
    use std::rc::Rc;
    struct Offscreen(
        Rc<MinimalSoftwareWindow>,
        Box<dyn Fn() -> std::time::Duration>,
    );
    impl Platform for Offscreen {
        fn duration_since_start(&self) -> std::time::Duration {
            (self.1)()
        }

        fn create_window_adapter(
            &self,
        ) -> std::result::Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(self.0.clone())
        }
    }
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(window.clone(), Box::new(now)))).unwrap();
    window
}

pub fn picker(window: &slint::Window, c: &Config, origin: Widget, namespace: &str) -> Result<bool> {
    place(window, c, origin, namespace)?;
    let adapter = slintlu::window_for(window).ok_or("Picker requires SlintLu")?;
    let SurfaceRole::Layer(mut layer) = adapter.role() else {
        return Err("Missing picker layer".into());
    };
    let wide = slintlu::outputs()
        .iter()
        .any(|o| Some(o.id) == layer.output && o.width >= 590 + 2 * c.margin);
    layer.layer = slintlu::Layer::Overlay;
    layer.keyboard = KeyboardMode::OnDemand;
    adapter.set_role(SurfaceRole::Layer(layer));
    Ok(wide)
}

#[test]
fn escape_pops_one_level_and_ignores_repeat() {
    use slint::{
        ComponentHandle,
        platform::{Key, WindowEvent},
    };
    let window = test_window();
    let controls = crate::Controls::new().unwrap();
    controls.show().unwrap();
    let dismissed = std::rc::Rc::new(std::cell::Cell::new(false));
    controls.on_dismiss({
        let closed = dismissed.clone();
        move || closed.set(true)
    });
    let escape = || {
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Escape.into(),
        })
    };
    controls.set_power_open(true);
    controls.set_pending_power(2);
    escape();
    assert_eq!(controls.get_pending_power(), -1);
    window.dispatch_event(WindowEvent::KeyPressRepeated {
        text: Key::Escape.into(),
    });
    assert!(controls.get_power_open());
    escape();
    assert!(!controls.get_power_open());
    controls.set_devices_open(true);
    escape();
    assert!(!controls.get_devices_open());
    controls.set_capture_open(true);
    escape();
    assert!(!controls.get_capture_open());
    controls.set_video_open(true);
    escape();
    assert!(!controls.get_video_open());
    controls.set_gallery_open(true);
    escape();
    assert!(!controls.get_gallery_open());
    assert!(!dismissed.get());
    escape();
    assert!(dismissed.get());
}

#[test]
fn settings_escape_uses_cancel() {
    use slint::{
        ComponentHandle,
        platform::{Key, WindowEvent},
    };
    let window = test_window();
    let settings = crate::Settings::new().unwrap();
    let result = std::rc::Rc::new(std::cell::Cell::new(None));
    settings.global::<crate::Editor>().on_finish({
        let value = result.clone();
        move |save| value.set(Some(save))
    });
    settings.show().unwrap();
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    assert_eq!(result.get(), Some(false));
}

#[test]
fn disabling_motion_during_dismissal_still_retires_the_menu() {
    use slint::{
        ComponentHandle,
        platform::{Key, WindowEvent, update_timers_and_animations},
    };
    let window = test_window();
    let controls = crate::Controls::new().unwrap();
    let theme = controls.global::<crate::Theme>();
    theme.set_motion(true);
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    controls.on_dismiss({
        let count = count.clone();
        move || count.set(count.get() + 1)
    });
    controls.show().unwrap();
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    update_timers_and_animations();
    theme.set_motion(false);
    update_timers_and_animations();
    assert_eq!(count.get(), 1);
    theme.set_motion(true);
    update_timers_and_animations();
    std::thread::sleep(std::time::Duration::from_millis(150));
    update_timers_and_animations();
    assert_eq!(count.get(), 1);
}

#[test]
fn animated_dismissal_fires_once() {
    use slint::{
        ComponentHandle,
        platform::{Key, WindowEvent, update_timers_and_animations},
    };
    let window = test_window();
    let controls = crate::Controls::new().unwrap();
    controls.global::<crate::Theme>().set_motion(true);
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    controls.on_dismiss({
        let count = count.clone();
        move || count.set(count.get() + 1)
    });
    controls.show().unwrap();
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    update_timers_and_animations();
    assert_eq!(count.get(), 0);
    for _ in 0..2 {
        std::thread::sleep(std::time::Duration::from_millis(150));
        update_timers_and_animations();
        assert_eq!(count.get(), 1);
    }
}

#[test]
fn panel_reservation_is_opt_in_and_does_not_double_the_popup_offset() -> Result<()> {
    let mut c = Config::parse(include_str!("../tests/fixtures/fjord.toml"))?;
    assert_eq!(panel_zone(&c), ExclusiveZone::Normal);
    assert_eq!(panel_gap(&c), c.margin + c.height + 8);
    c.reserve_space = true;
    for edge in [Edge::Top, Edge::Bottom] {
        c.edge = edge;
        for compact in [true, false] {
            c.compact = compact;
            for gap in [-8, 0, 12, 64] {
                c.window_gap = gap;
                assert_eq!(
                    panel_zone(&c),
                    ExclusiveZone::Fixed((c.height + gap) as u32)
                );
                assert_eq!(panel_gap(&c) + gap, 8);
            }
            assert_eq!(zone(&c, true), ExclusiveZone::Normal);
        }
    }
    assert_eq!(Config::parse(&toml::to_string(&c)?)?.window_gap, 64);
    for gap in [-9, 65] {
        c.window_gap = gap;
        assert!(c.validate().is_err());
    }
    Ok(())
}
