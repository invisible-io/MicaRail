use crate::{
    Controls, Panel, Rail, Result, Section, Theme,
    config::{Card, Config, Widget},
    design::Palette,
};
use slint::{ComponentHandle, ModelRc, VecModel};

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
    window.set_cpu(rail.get_cpu());
    window.set_memory(rail.get_memory());
    window.set_battery(rail.get_battery());
    window.set_charging(rail.get_charging());
}

pub struct Popup {
    window: Controls,
    panel: slint::Weak<Panel>,
}

impl Popup {
    pub fn open(c: &Config, panel: &Panel, origin: Widget) -> Result<Self> {
        let window = Controls::new()?;
        crate::popup::place(window.window(), c, origin, "micarail-controls")?;
        window.set_sections(ModelRc::new(VecModel::from(sections(c))));
        window.set_spaces(panel.global::<Rail>().get_spaces());
        window.set_motion(c.motion);
        window.set_family(c.font.clone().into());
        window.set_has_layout(c.enabled(Widget::Layout));
        window.set_has_overview(c.enabled(Widget::Overview));
        window.set_has_cpu(c.enabled(Widget::Cpu));
        window.set_has_memory(c.enabled(Widget::Memory));
        window.set_has_battery(c.enabled(Widget::Battery));
        window.set_has_clock(c.enabled(Widget::Clock));
        window.on_dismiss(|| crate::toggle_controls(Widget::Settings));
        window.on_launcher(crate::toggle_launcher);
        window.on_configure(crate::open_settings);
        window.on_calendar(crate::toggle_calendar);
        window.on_choose(crate::quick_theme);
        let parent = panel.as_weak();
        window.on_activate(move |action, key| {
            if let Some(panel) = parent.upgrade() {
                panel.global::<Rail>().invoke_activate(action, key);
            }
        });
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
            panel.global::<Rail>().on_refresh_controls(|| {});
        }
        let _ = self.window.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
