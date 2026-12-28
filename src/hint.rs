//! Pointer-only detail layer for the panel's system readings.
use crate::{
    MetricDetails, MetricHint, Module, Panel, Rail, Result, Theme,
    config::{Config, Edge, TemperatureUnit},
    metrics::{Readings, Status},
};
use slint::ComponentHandle;
use slintlu::{Anchors, ExclusiveZone, KeyboardMode, LayerConfig, Margins, SurfaceRole};

pub struct Hint {
    pub metric: Module,
    window: MetricHint,
}

impl Drop for Hint {
    fn drop(&mut self) {
        let _ = self.window.hide();
    }
}

fn left(output: i32, panel: f32, center: f32, width: f32) -> i32 {
    let desired = ((output as f32 - panel - width) / 2. + center).round() as i32;
    desired.clamp(8, (output - width.ceil() as i32 - 8).max(8))
}

impl Hint {
    pub fn open(panel: &Panel, c: &Config, metric: Module, center: f32) -> Result<Self> {
        let output = slintlu::outputs()
            .into_iter()
            .find(|o| c.output.as_ref().is_none_or(|name| name == &o.name))
            .ok_or("Output unavailable")?;
        let window = MetricHint::new()?;
        c.apply_colors(window.global::<Theme>());
        let top = c.edge == Edge::Top;
        let space = crate::popup::panel_gap(c);
        let width = panel.window().size().width as f32 / panel.window().scale_factor();
        slintlu::window_for(window.window())
            .ok_or("Metric hint requires SlintLu")?
            .set_role(SurfaceRole::Layer(LayerConfig {
                namespace: "micarail-metric".into(),
                output: Some(output.id),
                anchors: Anchors {
                    top,
                    bottom: !top,
                    left: true,
                    right: false,
                },
                margins: Margins {
                    top: if top { space } else { 0 },
                    bottom: if top { 0 } else { space },
                    left: left(output.width, width, center, window.get_span()),
                    right: 0,
                },
                exclusive_zone: ExclusiveZone::Normal,
                keyboard: KeyboardMode::None,
                click_through: true,
                ..Default::default()
            }));
        let hint = Self { metric, window };
        hint.update(panel);
        hint.window.show()?;
        Ok(hint)
    }

    pub fn update(&self, panel: &Panel) {
        let rail = panel.global::<Rail>();
        self.window.set_details(rail.invoke_details(
            self.metric,
            self.window.global::<Theme>().get_language(),
            rail.get_fahrenheit(),
            rail.get_sample(),
        ));
    }
}

// Format only on hover or an accessibility query, using the same sample as the bar.
pub fn details(readings: Readings, metric: Module, lang: i32, fahrenheit: bool) -> MetricDetails {
    let unit = if fahrenheit {
        TemperatureUnit::Fahrenheit
    } else {
        TemperatureUnit::Celsius
    };
    let text = |key| crate::i18n::status(lang, key);
    let quantity = |key, mut value: String| {
        if lang >= crate::clock::Locale::De as i32 {
            value = value.replace('.', ",");
        }
        crate::i18n::format(lang, key, &value, "")
    };
    let gb = |kib: u64| quantity("{0} GB", format!("{:.1}", kib as f64 * 1024. / 1e9));
    let (title, level, first, a, second, b) = match metric {
        Module::Cpu => (
            "Processor",
            readings.cpu,
            "Average frequency",
            readings
                .frequency_khz
                .map(|v| quantity("{0} GHz", format!("{:.2}", v as f64 / 1e6))),
            "Temperature",
            readings
                .temperature_mc
                .map(|v| format!("{} {}", unit.degrees(v as f32 / 1000.), unit.symbol())),
        ),
        Module::Memory => (
            "Memory",
            readings.memory.map(|m| m.usage),
            "Used",
            readings.memory.map(|m| gb(m.used_kib)),
            "Available",
            readings.memory.map(|m| gb(m.available_kib)),
        ),
        Module::Battery => {
            let Some(battery) = readings.battery else {
                return MetricDetails::default();
            };
            let (state, time) = match battery.status {
                Status::Charging => ("Charging", "Until full"),
                Status::Discharging => ("Discharging", "Time left"),
                Status::Full => ("Fully charged", ""),
                Status::Idle => ("Not charging", ""),
                Status::Unknown => ("Unknown", ""),
            };
            let watts = battery
                .microwatts
                .map(|v| quantity("{0} W", format!("{:.1}", v as f64 / 1e6)));
            let duration = battery.seconds.map(|s| {
                let minutes = s.div_ceil(60);
                if minutes < 60 {
                    return quantity("{0} min", minutes.to_string());
                }
                crate::i18n::format(
                    lang,
                    "{0} h {1} min",
                    &(minutes / 60).to_string(),
                    &format!("{:02}", minutes % 60),
                )
            });
            if time.is_empty() {
                (
                    "Battery",
                    Some(battery.level),
                    "Battery status",
                    Some(text(state)),
                    "Battery power",
                    watts,
                )
            } else {
                (
                    state,
                    Some(battery.level),
                    "Battery power",
                    watts,
                    time,
                    duration,
                )
            }
        }
        _ => return MetricDetails::default(),
    };
    let value = |s: Option<String>| slint::SharedString::from(s.as_deref().unwrap_or("—"));
    MetricDetails {
        health: if metric == Module::Battery {
            value(
                readings
                    .battery
                    .and_then(|b| b.health)
                    .map(|v| format!("{v}%")),
            )
        } else {
            Default::default()
        },
        heading: text(title).into(),
        level: value(level.map(|v| format!("{v}%"))),
        first_label: text(first).into(),
        first_value: value(a),
        second_label: text(second).into(),
        second_value: value(b),
    }
}

#[test]
fn hints_follow_compact_panels_and_stay_inside_both_edges() {
    assert_eq!(left(1280, 600., 300., 276.), 502);
    assert_eq!(left(1280, 1260., 10., 276.), 8);
    assert_eq!(left(1280, 1260., 1250., 276.), 996);
}

#[test]
fn metric_details_follow_units_and_clear_absent_samples() {
    let readings = Readings {
        frequency_khz: Some(3_420_000),
        temperature_mc: Some(54_000),
        ..Default::default()
    };
    let c = details(readings, Module::Cpu, 7, false);
    assert_eq!(c.first_value, "3,42 ГГц");
    assert_eq!(c.second_value, "54 °C");
    let f = details(readings, Module::Cpu, 1, true);
    assert_eq!(f.second_value, "129 °F");
    let missing = details(Readings::default(), Module::Cpu, 1, true);
    assert_eq!(missing.first_value, "—");
    assert_eq!(missing.second_value, "—");
}
