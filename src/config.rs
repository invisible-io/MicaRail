use crate::design::{Marker, Palette, Treatment};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Widget {
    Workspaces,
    Application,
    Clock,
    Layout,
    Overview,
    Settings,
    Volume,
    Cpu,
    Memory,
    Battery,
    Mode,
    Launcher,
    Favorites,
    Weather,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    #[default]
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Labels {
    #[default]
    Numbers,
    Names,
    Dots,
    Focus,
    Apps,
    Track,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WeekStart {
    #[default]
    Monday,
    Sunday,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Card {
    Shortcuts,
    Workspaces,
    Audio,
    System,
    Colors,
}

fn default_cards() -> Vec<Card> {
    vec![
        Card::Shortcuts,
        Card::Workspaces,
        Card::Audio,
        Card::System,
        Card::Colors,
    ]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconTint {
    #[default]
    Neutral,
    Accent,
    Color,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VolumeLabel {
    #[default]
    Auto,
    Icon,
    Percent,
}

fn icon_size() -> i32 {
    18
}

fn notification_seconds() -> i32 {
    6
}

fn blur_extension() -> i32 {
    16
}

fn opaque() -> i32 {
    100
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TemperatureUnit {
    #[default]
    Celsius,
    Fahrenheit,
}

impl TemperatureUnit {
    pub fn degrees(self, celsius: f32) -> i32 {
        match self {
            Self::Celsius => celsius,
            Self::Fahrenheit => celsius * 1.8 + 32.,
        }
        .round() as i32
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Celsius => "°C",
            Self::Fahrenheit => "°F",
        }
    }
}

fn sheet_opacity() -> i32 {
    98
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(
        default,
        alias = "proxy",
        skip_serializing_if = "crate::proxy::Proxies::empty"
    )]
    pub proxies: crate::proxy::Proxies,
    #[serde(default = "default_cards")]
    pub cards: Vec<Card>,
    #[serde(default)]
    pub weather_city: String,
    #[serde(default)]
    pub temperature_unit: TemperatureUnit,
    pub wallpaper_folder: Option<std::path::PathBuf>,
    pub wallpaper_file: Option<std::path::PathBuf>,
    pub weather_place: Option<crate::weather::Place>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved_cities: Vec<crate::weather::Place>,
    #[serde(default)]
    pub launcher_grid: bool,
    #[serde(default = "yes")]
    pub show_tray: bool,
    #[serde(default = "notification_seconds")]
    pub notification_seconds: i32,
    #[serde(default)]
    pub notifications_left: bool,
    #[serde(default = "yes")]
    pub notification_body: bool,
    #[serde(default)]
    pub dock: bool,
    pub dock_edge: Option<Edge>,
    #[serde(default = "yes")]
    pub dock_zoom: bool,
    #[serde(default = "yes")]
    pub dock_auto_hide: bool,
    #[serde(default)]
    pub pinned_apps: Vec<String>,
    #[serde(default = "yes")]
    pub sync_dock: bool,
    #[serde(default)]
    pub dock_favorites: Option<Vec<String>>,
    #[serde(default = "yes")]
    pub dock_previews: bool,
    #[serde(default)]
    pub preview_single: bool,
    #[serde(default)]
    pub app_icons: std::collections::BTreeMap<String, String>,
    pub left: Vec<Widget>,
    pub center: Vec<Widget>,
    pub right: Vec<Widget>,
    pub height: i32,
    pub radius: i32,
    pub margin: i32,
    pub padding: i32,
    pub gap: i32,
    pub font: String,
    pub heading_font: Option<String>,
    pub font_size: i32,
    pub palette: Palette,
    pub motion: bool,
    #[serde(default = "icon_size")]
    pub icon_size: i32,
    #[serde(default)]
    pub bold_icons: bool,
    #[serde(default)]
    pub icon_tint: IconTint,
    #[serde(default)]
    pub volume_label: VolumeLabel,
    #[serde(default = "yes")]
    pub metric_labels: bool,
    #[serde(default)]
    pub light: bool,
    #[serde(default)]
    pub treatment: Treatment,
    #[serde(default)]
    pub marker: Marker,
    #[serde(default = "opaque")]
    pub opacity: i32,
    #[serde(default = "sheet_opacity")]
    pub sheet_opacity: i32,
    pub shell_opacity: Option<i32>,
    pub panel_override: Option<i32>,
    #[serde(default = "opaque")]
    pub panel_backdrop_opacity: i32,
    #[serde(default = "blur_extension")]
    pub panel_blur_extension: i32,
    pub menu_override: Option<i32>,
    #[serde(default = "yes")]
    pub border: bool,
    #[serde(default)]
    pub edge: Edge,
    #[serde(default)]
    pub compact: bool,
    #[serde(default)]
    pub reserve_space: bool,
    #[serde(default)]
    pub window_gap: i32,
    #[serde(default)]
    pub labels: Labels,
    #[serde(default)]
    pub hide_empty: bool,
    #[serde(default = "yes")]
    pub show_date: bool,
    #[serde(default)]
    pub twelve_hour: Option<bool>,
    #[serde(default)]
    pub locale: crate::clock::Locale,
    #[serde(default)]
    pub show_seconds: bool,
    #[serde(default)]
    pub stacked_clock: bool,
    #[serde(default)]
    pub week_start: WeekStart,
    #[serde(default)]
    pub scenic: bool,
    #[serde(default)]
    pub calendar_landscape: bool,
    #[serde(default)]
    pub gauges: bool,
    #[serde(default)]
    pub output: Option<String>,
}

impl Config {
    pub fn dock_pins(&self) -> &[String] {
        if self.sync_dock {
            &self.pinned_apps
        } else {
            self.dock_favorites.as_deref().unwrap_or(&self.pinned_apps)
        }
    }

    pub fn parse(source: &str) -> Result<Self, String> {
        let mut c: Self = toml::from_str(source).map_err(|e| {
            // Parser diagnostics quote the input, including malformed credentials.
            let line = e.span().map_or(1, |span| {
                1 + source.as_bytes()[..span.start.min(source.len())]
                    .iter()
                    .filter(|&&b| b == b'\n')
                    .count()
            });
            format!("Invalid configuration at line {line}. Check field names and types. Enter passwords in Settings")
        })?;
        c.proxies.migrate_direct_name();
        c.proxies
            .validate()
            .map_err(|why| format!("Invalid [proxies] section: {why}"))?;
        c.validate()?;
        Ok(c)
    }

    pub fn panel_alpha(&self) -> i32 {
        self.panel_override
            .or(self.shell_opacity)
            .unwrap_or(self.opacity)
    }
    pub fn menu_alpha(&self) -> i32 {
        self.menu_override
            .or(self.shell_opacity)
            .unwrap_or(if self.treatment == Treatment::Glass {
                self.sheet_opacity
            } else {
                100
            })
    }

    pub fn validate(&self) -> Result<(), String> {
        let c = self;
        c.proxies.validate()?;
        if c.weather_city.chars().count() > 80 || c.weather_city.chars().any(char::is_control) {
            return Err("Use a city name of at most 80 characters".into());
        }
        if c.weather_place.as_ref().is_some_and(|p| !p.valid())
            || c.saved_cities.iter().any(|p| !p.valid())
        {
            return Err("Invalid weather coordinates".into());
        }
        for pins in [
            &c.pinned_apps,
            c.dock_favorites.as_ref().unwrap_or(&c.pinned_apps),
        ] {
            let mut ids = std::collections::HashSet::new();
            if pins.iter().any(|id| {
                !id.strip_suffix(".desktop")
                    .is_some_and(crate::icons::valid_name)
                    || id.chars().any(char::is_control)
                    || !ids.insert(id)
            }) {
                return Err("Choose unique application IDs ending in .desktop".into());
            }
        }
        if c.app_icons
            .iter()
            .any(|(app, icon)| app.trim().is_empty() || !crate::icons::valid_name(icon))
        {
            return Err("Choose an application ID and an installed icon name".into());
        }
        if c.output.as_ref().is_some_and(|s| s.trim().is_empty()) {
            return Err("Choose a non-empty output connector".into());
        }
        if !(2..=30).contains(&c.notification_seconds) {
            return Err("Notification duration must be between 2 and 30 seconds".into());
        }
        if !(14..=24).contains(&c.icon_size) {
            return Err("Icon size must be between 14 and 24".into());
        }
        if [
            c.shell_opacity,
            c.panel_override,
            c.menu_override,
            Some(c.panel_backdrop_opacity),
        ]
        .into_iter()
        .flatten()
        .any(|a| !(0..=100).contains(&a))
        {
            return Err("Background opacity must be between 0 and 100".into());
        }
        if !(80..=100).contains(&c.sheet_opacity) {
            return Err("Glass sheet opacity must be between 80 and 100".into());
        }
        if !(50..=100).contains(&c.opacity) {
            return Err("Opacity must be between 50 and 100".into());
        }
        if !(30..=96).contains(&c.height)
            || !(0..=c.height / 2).contains(&c.radius)
            || !(-8..=64).contains(&c.window_gap)
            || [c.padding, c.margin, c.gap, c.panel_blur_extension]
                .iter()
                .any(|n| !(0..=64).contains(n))
            || std::iter::once(&c.font)
                .chain(&c.heading_font)
                .any(|f| f.trim().is_empty() || f.len() > 256 || f.chars().any(char::is_control))
            || !(10..=24.min(c.height - 18)).contains(&c.font_size)
        {
            return Err("Invalid panel dimensions or font (see README)".into());
        }
        if c.cards
            .iter()
            .enumerate()
            .any(|(i, card)| c.cards[..i].contains(card))
        {
            return Err("Use each control center card at most once".into());
        }
        let items: Vec<_> = [&c.left, &c.center, &c.right]
            .into_iter()
            .flatten()
            .collect();
        if items.is_empty()
            || items
                .iter()
                .enumerate()
                .any(|(i, w)| items[..i].contains(w))
        {
            return Err("Choose at least one widget and use each at most once".into());
        }
        Ok(())
    }

    pub fn has_metrics(&self) -> bool {
        [Widget::Cpu, Widget::Memory, Widget::Battery]
            .into_iter()
            .any(|w| self.enabled(w))
    }

    pub fn enabled(&self, widget: Widget) -> bool {
        [&self.left, &self.center, &self.right]
            .iter()
            .any(|zone| zone.contains(&widget))
    }
}

pub const DEFAULT: &str = include_str!("../niri.toml");

pub const MINIMAL: &str = include_str!("../config.toml");

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pinned_ids_are_ordered_unique_desktop_names() {
        let c =
            Config::parse(&format!("{MINIMAL}\npinned_apps=['z.desktop','a.desktop']")).unwrap();
        assert_eq!(c.pinned_apps, ["z.desktop", "a.desktop"]);
        for pins in [
            "'app'",
            "'../app.desktop'",
            "'a.desktop','a.desktop'",
            "'.desktop'",
        ] {
            assert!(Config::parse(&format!("{MINIMAL}\npinned_apps=[{pins}]")).is_err());
        }
    }

    #[test]
    fn profiles_and_system_widgets_round_trip() {
        for source in [
            DEFAULT,
            MINIMAL,
            include_str!("../mist.toml"),
            &format!("{MINIMAL}\ncards = ['shortcuts', 'workspaces', 'audio', 'colors']"),
            include_str!("../twilight.toml"),
        ] {
            let config = Config::parse(source).unwrap();
            assert_eq!(
                Config::parse(&toml::to_string(&config).unwrap()).unwrap(),
                config
            );
        }
        let source = MINIMAL.replace("left = []", "left = ['mode','cpu','battery','memory']");
        let c = Config::parse(&format!("{source}\nmetric_labels=false")).unwrap();
        assert!(c.has_metrics() && c.enabled(Widget::Mode));
        assert!(!c.metric_labels);
        assert!(Config::parse(&source.replace("'battery'", "'cpu'")).is_err());
        assert!(!Config::parse(MINIMAL).unwrap().has_metrics());
    }

    #[test]
    fn icon_overrides_preserve_exact_ids() {
        let c = Config::parse(&format!(
            "{MINIMAL}\n[app_icons]\n'org.example.Editor' = 'text-editor'"
        ))
        .unwrap();
        assert_eq!(c.app_icons["org.example.Editor"], "text-editor");
        assert_eq!(Config::parse(&toml::to_string(&c).unwrap()).unwrap(), c);
    }

    #[test]
    fn accepts_expanding_labels_and_two_lines() {
        let c = Config::parse(&format!(
            "{MINIMAL}\nlabels = 'focus'\nstacked_clock = true"
        ))
        .unwrap();
        assert_eq!(c.labels, Labels::Focus);
        assert!(c.stacked_clock && c.show_date);
    }

    #[test]
    fn legacy_defaults_and_panel_preferences() {
        let c = Config::parse(MINIMAL).unwrap();
        assert_eq!(c.edge, Edge::Top);
        assert_eq!(c.week_start, WeekStart::Monday);
        assert!(!c.scenic && !c.gauges && !c.calendar_landscape);
        assert!(c.show_date);
        let source =
            format!("{MINIMAL}\nedge='bottom'\nlabels='names'\noutput='DP-1'\nhide_empty=true");
        let custom = Config::parse(&source).unwrap();
        assert_eq!(custom.labels, Labels::Names);
        assert_eq!(custom.edge, Edge::Bottom);
        assert!(custom.hide_empty);
        assert_eq!(
            Config::parse(&toml::to_string(&custom).unwrap()).unwrap(),
            custom
        );
        assert!(Config::parse(&source.replace("DP-1", "")).is_err());
    }
    #[test]
    fn layout_and_disabled_widgets() {
        let c = Config::parse(&MINIMAL.replace("[\"clock\"]", "[]")).unwrap();
        assert!(!c.enabled(Widget::Clock));
        assert!(c.enabled(Widget::Workspaces));
        let c = Config::parse(&MINIMAL.replace("[\"workspaces\"]", "[]")).unwrap();
        assert!(!c.enabled(Widget::Workspaces));
        assert!(c.enabled(Widget::Clock));
        let c = Config::parse(
            &MINIMAL
                .replace("[\"workspaces\"]", "[]")
                .replace("left = []", "left = [\"workspaces\"]"),
        )
        .unwrap();
        assert_eq!(c.left, [Widget::Workspaces]);
    }
    #[test]
    fn rejects_broken_layouts() {
        for bad in [
            "[".into(),
            MINIMAL.replace("amber", "blue"),
            format!("{MINIMAL}\ncards = ['audio','audio']"),
            format!("{MINIMAL}\ncards = ['unknown']"),
            format!("{MINIMAL}\napp_icons = {{ example = '../unsafe' }}"),
            format!("{MINIMAL}\nicon_size = 25"),
            format!("{MINIMAL}\nicon_size = 13"),
            format!("{MINIMAL}\nicon_tint = 'missing'"),
            format!("{MINIMAL}\nsheet_opacity = 79"),
            format!("{MINIMAL}\nopacity = 101"),
            format!("{MINIMAL}\nopacity = 49"),
            format!("{MINIMAL}\nweek_start='friday'"),
            format!("{MINIMAL}\nmarker = 'unknown'"),
            MINIMAL.replace("40", "0"),
            MINIMAL.replace("clock", "workspaces"),
            MINIMAL.replace("clock", "unknown"),
            format!("{MINIMAL}\nextra = true"),
        ] {
            assert!(Config::parse(&bad).is_err());
        }
    }
}
