use crate::{
    Module, Panel, Rail, Result, SpaceItem,
    config::{Config, Palette, Widget},
    desktop::{Desktop, Space},
    ipc,
};
use chrono::Local;
use slint::{Color, ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use slintlu::{Anchors, ExclusiveZone, KeyboardMode, LayerConfig, Margins, SurfaceRole};
use std::{rc::Rc, time::Duration};

fn modules(widgets: &[Widget]) -> ModelRc<Module> {
    ModelRc::new(VecModel::from(
        widgets
            .iter()
            .map(|w| match w {
                Widget::Clock => Module::Clock,
                Widget::Workspaces => Module::Workspaces,
            })
            .collect::<Vec<_>>(),
    ))
}

fn update(panel: &Panel, spaces: Option<Vec<Space>>, demo: bool) {
    let rail = panel.global::<Rail>();
    let status = match &spaces {
        None => "Niri offline",
        Some(s) if s.is_empty() => "No workspaces",
        _ if demo => "Demo",
        _ => "",
    };
    rail.set_status(status.into());
    let model = rail.get_spaces();
    let rows = model
        .as_any()
        .downcast_ref::<VecModel<SpaceItem>>()
        .unwrap();
    let spaces = spaces.unwrap_or_default();
    while rows.row_count() > spaces.len() {
        rows.remove(rows.row_count() - 1);
    }
    for (i, s) in spaces.into_iter().enumerate() {
        let row = SpaceItem {
            key: s.id.to_string().into(),
            label: s.index.to_string().into(),
            active: s.active,
        };
        match rows.row_data(i) {
            Some(old) if old != row => rows.set_row_data(i, row),
            None => rows.push(row),
            _ => {}
        }
    }
}

fn tick(panel: &Panel, timer: &Rc<Timer>) {
    let now = Local::now();
    let rail = panel.global::<Rail>();
    rail.set_time(now.format("%H:%M").to_string().into());
    rail.set_date(now.format("%a %d %b").to_string().into());
    let weak = panel.as_weak();
    let next = Rc::downgrade(timer);
    timer.start(
        TimerMode::SingleShot,
        Duration::from_millis(60_000 - (now.timestamp_millis().rem_euclid(60_000) as u64)),
        move || {
            if let (Some(panel), Some(timer)) = (weak.upgrade(), next.upgrade()) {
                tick(&panel, &timer);
            }
        },
    );
}

pub struct Preview {
    panel: Panel,
    _clock: Option<Rc<Timer>>,
    _events: Option<ipc::Subscription>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        let _ = self.panel.hide();
    }
}

impl Preview {
    pub fn show(c: Config, demo: bool) -> Result<Self> {
        let output = slintlu::outputs()
            .into_iter()
            .next()
            .ok_or("No Wayland output available")?;
        let panel = Panel::new()?;
        let window = slintlu::window_for(panel.window()).ok_or("Expected a SlintLu surface")?;
        window.set_role(SurfaceRole::Layer(LayerConfig {
            namespace: "micarail-preview".into(),
            output: Some(output.id),
            anchors: Anchors::TOP_EDGE,
            exclusive_zone: ExclusiveZone::Normal,
            keyboard: KeyboardMode::None,
            margins: Margins {
                top: c.margin,
                left: c.margin,
                right: c.margin,
                bottom: 0,
            },
            ..Default::default()
        }));
        Self::configure(panel, c, demo, output.name)
    }

    fn configure(panel: Panel, c: Config, demo: bool, output: String) -> Result<Self> {
        let rail = panel.global::<Rail>();
        let (surface, accent) = match c.palette {
            Palette::Amber => (0xff202126, 0xffffbf69),
            Palette::Lavender => (0xff23222c, 0xffc7b7ff),
        };
        rail.set_surface(Color::from_argb_encoded(surface));
        rail.set_accent(Color::from_argb_encoded(accent));
        rail.set_size(c.font_size as f32);
        rail.set_family(c.font.clone().into());
        rail.set_bar_height(c.height as f32);
        rail.set_gap(c.gap as f32);
        rail.set_inset(c.padding as f32);
        rail.set_radius(c.radius as f32);
        rail.set_motion(c.motion);
        panel.set_left_items(modules(&c.left));
        panel.set_center_items(modules(&c.center));
        panel.set_right_items(modules(&c.right));
        let clock = c.enabled(Widget::Clock).then(|| {
            let timer = Rc::new(Timer::default());
            tick(&panel, &timer);
            timer
        });
        let mut events = None;
        if c.enabled(Widget::Workspaces) {
            rail.set_spaces(ModelRc::new(VecModel::default()));
            let weak = panel.as_weak();
            if demo {
                update(&panel, Some(Desktop::demo().spaces), true);
                rail.on_select(move |key| {
                    if let Some(panel) = weak.upgrade() {
                        let mut spaces = Desktop::demo().spaces;
                        for space in &mut spaces {
                            space.active = space.id.to_string() == key.as_str();
                        }
                        update(&panel, Some(spaces), true);
                    }
                });
            } else {
                rail.set_status("Connecting…".into());
                rail.on_select(|key| {
                    if let Ok(id) = key.parse() {
                        ipc::focus(id)
                    }
                });
                events = Some(ipc::subscribe(output, move |spaces| {
                    let _ = weak.upgrade_in_event_loop(move |p| update(&p, spaces, false));
                }));
            }
        }
        panel.show()?;
        Ok(Self {
            panel,
            _clock: clock,
            _events: events,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT;
    use slint::{
        LogicalSize, PlatformError, Rgb8Pixel,
        platform::{
            Platform, WindowAdapter, WindowEvent,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        },
    };

    struct Offscreen(Rc<MinimalSoftwareWindow>);
    impl Platform for Offscreen {
        fn create_window_adapter(
            &self,
        ) -> std::result::Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn disabled_services_and_scaled_workspace_render() {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Offscreen(window.clone()))).unwrap();
        let mut c = Config::parse(DEFAULT).unwrap();
        c.center.clear();
        let clock = Preview::configure(Panel::new().unwrap(), c, false, "A".into()).unwrap();
        assert!(clock._events.is_none());
        assert!(clock._clock.as_ref().unwrap().running());
        drop(clock);

        let mut c = Config::parse(DEFAULT).unwrap();
        c.motion = false;
        c.right.clear();
        let rail = Preview::configure(Panel::new().unwrap(), c, true, "A".into()).unwrap();
        assert!(rail._clock.is_none() && rail._events.is_none());
        for scale_factor in [1.0, 1.25, 1.5, 2.0] {
            window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
            window.set_size(LogicalSize::new(800.0, 40.0));
            let width = (800.0 * scale_factor) as usize;
            let height = (40.0 * scale_factor) as usize;
            let mut pixels = vec![Rgb8Pixel::default(); width * height];
            window.request_redraw();
            window.draw_if_needed(|r| {
                r.render(&mut pixels, width);
            });
            let active = pixels
                .iter()
                .filter(|p| p.r > 240 && p.g > 165 && p.b < 140)
                .count();
            assert!(
                active as f32 > 250.0 * scale_factor * scale_factor,
                "Missing accent at {scale_factor}x"
            );
        }
    }
}
