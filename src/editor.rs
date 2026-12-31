use crate::{
    Appearance, ColorChoice, DesignCard, Editor, Placement, Preference, Result, Settings,
    config::{Card, Config, Edge, IconTint, Labels, VolumeLabel, WeekStart, Widget},
    design::{Look, Marker, Palette, Treatment},
};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use slintlu::{Anchors, ExclusiveZone, KeyboardMode, LayerConfig, Margins, SurfaceRole};

const WIDGETS: &[(Widget, &str)] = &[
    (Widget::Workspaces, "Workspaces"),
    (Widget::Application, "Current app"),
    (Widget::Clock, "Clock"),
    (Widget::Overview, "Overview"),
    (Widget::Layout, "Keyboard"),
    (Widget::Settings, "Settings"),
    (Widget::Volume, "Volume"),
    (Widget::Cpu, "CPU"),
    (Widget::Memory, "Memory"),
    (Widget::Battery, "Battery"),
    (Widget::Mode, "Day / night"),
    (Widget::Launcher, "Applications"),
    (Widget::Favorites, "Favorites"),
    (Widget::Weather, "Weather"),
];
const SECTIONS: &[(Card, &str)] = &[
    (Card::Shortcuts, "Quick shortcuts"),
    (Card::Workspaces, "Workspaces"),
    (Card::Audio, "Audio output"),
    (Card::System, "System readings"),
    (Card::Colors, "Color palette"),
];

fn widget_layout(c: &mut Config, minimal: bool) {
    let source = if minimal {
        crate::config::MINIMAL
    } else {
        crate::config::DEFAULT
    };
    let layout = Config::parse(source).expect("Embedded widget profile must be valid");
    (c.left, c.center, c.right) = (layout.left, layout.center, layout.right);
}

fn arrange(c: &mut Config, card: Card, direction: i32) {
    match (c.cards.iter().position(|item| *item == card), direction) {
        (None, 0) => c.cards.push(card),
        (Some(i), 0) => {
            c.cards.remove(i);
        }
        (Some(i), delta) => {
            if let Some(next) = i
                .checked_add_signed(delta as isize)
                .filter(|i| *i < c.cards.len())
            {
                c.cards.swap(i, next);
            }
        }
        _ => {}
    }
}

static FAMILIES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

fn load_fonts() {
    FAMILIES.get_or_init(|| {
        let preferred = [
            "Inter",
            "Adwaita Sans",
            "Noto Sans",
            "JetBrains Mono",
            "DejaVu Sans",
            "IBM Plex Sans",
            "Ubuntu",
            "Noto Serif",
            "DejaVu Serif",
            "Liberation Sans",
        ];
        let installed = std::process::Command::new("fc-list")
            .args([":lang=ru", "family"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .unwrap_or_default();
        let mut choices = preferred
            .into_iter()
            .filter(|f| {
                installed
                    .lines()
                    .flat_map(|l| l.split(','))
                    .any(|n| n.trim() == *f)
            })
            .map(String::from)
            .collect::<Vec<_>>();
        if choices.is_empty() {
            choices.push("sans-serif".into());
        }
        choices
    });
}
fn cycle(name: &str, delta: i32) -> String {
    let Some(choices) = FAMILIES.get() else {
        return name.to_owned();
    };
    let next = choices.iter().position(|f| f == name).map_or(0, |i| {
        (i as i32 + delta).rem_euclid(choices.len() as i32) as usize
    });
    choices[next].clone()
}

fn change(c: &mut Config, key: Preference, v: i32) {
    match key {
        Preference::NotificationSeconds => {
            c.notification_seconds = (c.notification_seconds + v).clamp(2, 30)
        }
        Preference::NotificationsLeft => c.notifications_left = v != 0,
        Preference::NotificationBody => c.notification_body = v != 0,
        Preference::ReserveSpace => c.reserve_space = v != 0,
        Preference::ShowTray => c.show_tray = v != 0,
        Preference::SyncDock => {
            if v == 0 && c.dock_favorites.is_none() {
                c.dock_favorites = Some(c.pinned_apps.clone());
            }
            c.sync_dock = v != 0;
        }
        Preference::DockPreviews => c.dock_previews = v != 0,
        Preference::PreviewSingle => c.preview_single = v != 0,
        Preference::Dock => c.dock = v != 0,
        Preference::DockEdge => {
            c.dock_edge = match v {
                1 => Some(Edge::Top),
                2 => Some(Edge::Bottom),
                _ => None,
            }
        }
        Preference::DockAutoHide => c.dock_auto_hide = v != 0,
        Preference::DockZoom => c.dock_zoom = v != 0,
        Preference::MetricLabels => c.metric_labels = v != 0,
        Preference::IconSize => c.icon_size += v,
        Preference::BoldIcons => c.bold_icons = v != 0,
        Preference::IconTint => {
            c.icon_tint = [IconTint::Neutral, IconTint::Accent, IconTint::Color][v as usize]
        }
        Preference::VolumeLabel => {
            c.volume_label =
                [VolumeLabel::Auto, VolumeLabel::Icon, VolumeLabel::Percent][v as usize]
        }
        Preference::Palette => c.palette = Palette::ALL[v as usize],
        Preference::Design => Look::ALL[v as usize].apply(c),
        Preference::Light => c.light = v != 0,
        Preference::Treatment => {
            c.treatment = [
                Treatment::Soft,
                Treatment::Plain,
                Treatment::Tiles,
                Treatment::Capsules,
                Treatment::Islands,
                Treatment::Glass,
            ][v as usize]
        }
        Preference::Marker => c.marker = [Marker::Fill, Marker::Ring, Marker::Line][v as usize],
        Preference::Alpha => c.shell_opacity = Some(v.clamp(0, 100)),
        Preference::PanelBlur => c.panel_backdrop_opacity = if v == 0 { 0 } else { 100 },
        Preference::BlurExtension => {
            c.panel_blur_extension = (c.panel_blur_extension + v).clamp(0, 64)
        }
        Preference::PanelAlpha => c.panel_override = (v >= 0).then_some(v.clamp(0, 100)),
        Preference::SheetAlpha => c.menu_override = (v >= 0).then_some(v.clamp(0, 100)),
        Preference::Border => c.border = v != 0,
        Preference::Edge => c.edge = if v == 0 { Edge::Top } else { Edge::Bottom },
        Preference::Height => {
            c.height += v;
            c.radius = c.radius.min(c.height / 2);
            c.font_size = c.font_size.min(c.height - 18);
        }
        Preference::Radius => c.radius += v,
        Preference::Margin => c.margin += v,
        Preference::Padding => c.padding += v,
        Preference::WindowGap => c.window_gap += v,
        Preference::Gap => c.gap += v,
        Preference::Size => c.font_size += v,
        Preference::Family => c.font = cycle(&c.font, v),
        Preference::Heading => {
            c.heading_font = Some(cycle(c.heading_font.as_deref().unwrap_or(&c.font), v))
        }
        Preference::ResetFonts => {
            c.font = "Adwaita Sans".into();
            c.heading_font = None;
            c.font_size = 14.min(c.height - 18);
        }
        Preference::Labels => {
            c.labels = match v {
                0 => Labels::Numbers,
                1 => Labels::Names,
                2 => Labels::Dots,
                3 => Labels::Focus,
                4 => Labels::Apps,
                _ => Labels::Track,
            }
        }
        Preference::HideEmpty => c.hide_empty = v != 0,
        Preference::ShowDate => c.show_date = v != 0,
        Preference::Twelve => {
            c.twelve_hour = match v {
                1 => Some(false),
                2 => Some(true),
                _ => None,
            }
        }
        Preference::Seconds => c.show_seconds = v != 0,
        Preference::TemperatureUnit => {
            c.temperature_unit = if v == 1 {
                crate::config::TemperatureUnit::Fahrenheit
            } else {
                crate::config::TemperatureUnit::Celsius
            }
        }
        Preference::Locale => {
            use crate::clock::Locale;
            c.locale = match v {
                1 => Locale::En,
                2 => Locale::Us,
                3 => Locale::De,
                4 => Locale::It,
                5 => Locale::Fr,
                6 => Locale::Es,
                7 => Locale::Ru,
                _ => Locale::Auto,
            };
        }
        Preference::Stacked => c.stacked_clock = v != 0,
        Preference::LauncherGrid => c.launcher_grid = v != 0,
        Preference::CalendarLandscape => c.calendar_landscape = v != 0,
        Preference::Scenic => c.scenic = v != 0,
        Preference::Gauges => c.gauges = v != 0,
        Preference::Sunday => {
            c.week_start = if v == 0 {
                WeekStart::Monday
            } else {
                WeekStart::Sunday
            }
        }
        Preference::Motion => c.motion = v != 0,
        Preference::Compact => c.compact = v != 0,
    }
}

fn placement(c: &Config, widget: Widget, title: &str) -> Placement {
    let mut row = Placement {
        title: title.into(),
        zone: 3,
        ..Default::default()
    };
    for (i, items) in [&c.left, &c.center, &c.right].iter().enumerate() {
        if let Some(position) = items.iter().position(|w| *w == widget) {
            row.zone = i as i32;
            row.position = position as i32;
            row.count = items.len() as i32;
        }
    }
    row
}

fn widget_order(c: &Config) -> [Vec<i32>; 4] {
    let mut order: [Vec<i32>; 4] = Default::default();
    for (zone, items) in [&c.left, &c.center, &c.right].iter().enumerate() {
        for widget in *items {
            if let Some(i) = WIDGETS.iter().position(|(w, _)| w == widget) {
                order[zone].push(i as i32);
            }
        }
    }
    for (i, (widget, _)) in WIDGETS.iter().enumerate() {
        if !c.enabled(*widget) {
            order[3].push(i as i32);
        }
    }
    order
}

fn place(c: &mut Config, widget: Widget, zone: i32) {
    let mut zones = [&mut c.left, &mut c.center, &mut c.right];
    if zones
        .get(zone as usize)
        .is_some_and(|items| items.contains(&widget))
    {
        return;
    }
    for items in &mut zones {
        items.retain(|w| *w != widget);
    }
    if let Some(items) = zones.get_mut(zone as usize) {
        items.push(widget);
    }
}

fn shift(c: &mut Config, widget: Widget, direction: i32) {
    for items in [&mut c.left, &mut c.center, &mut c.right] {
        if let Some(i) = items.iter().position(|w| *w == widget) {
            let next = (i as i32 + direction) as usize;
            if next < items.len() {
                items.swap(i, next);
            }
        }
    }
}

fn design_choices(editor: &Editor<'_>, base: &Config) {
    let color = |rgb| slint::Color::from_argb_encoded(0xff000000 | rgb);
    let colors = Palette::ALL.map(|palette| ColorChoice {
        title: palette.title().into(),
        dark: color(palette.colors(false).1),
        day: color(palette.colors(true).1),
    });
    let mut c = base.clone();
    let cards = Look::ALL.map(|look| {
        look.apply(&mut c);
        DesignCard {
            title: format!("{look:?}").into(),
            palette: c.palette.title().into(),
            accent: color(c.palette.colors(c.light).1),
            base: color(c.palette.colors(c.light).0),
            islands: c.treatment == Treatment::Islands,
            compact: c.compact,
            radius: c.radius,
            line: c.marker == Marker::Line,
            ring: c.marker == Marker::Ring,
        }
    });
    editor.set_cards(ModelRc::new(VecModel::from(Vec::from(cards))));
    editor.set_colors(ModelRc::new(VecModel::from(Vec::from(colors))));
}

pub struct Dialog {
    window: Settings,
    pub draft: Config,
    pub passwords: std::collections::BTreeMap<String, String>,
}

impl Drop for Dialog {
    fn drop(&mut self) {
        let _ = self.window.hide();
    }
}

fn settings_position(c: &Config, spare: i32) -> (Anchors, Margins) {
    let gap = crate::popup::panel_gap(c).min(spare.max(0));
    if gap <= spare / 2 || gap == 0 {
        return (Anchors::NONE, Margins::default());
    }
    // On short outputs the centered editor would cover the unreserved bar.
    let top = c.edge == Edge::Top;
    (
        Anchors {
            top,
            bottom: !top,
            ..Anchors::NONE
        },
        Margins {
            top: if top { gap } else { 0 },
            bottom: if top { 0 } else { gap },
            ..Default::default()
        },
    )
}

impl Dialog {
    pub fn saving(&self) -> bool {
        self.window.global::<Editor>().get_saving()
    }

    pub fn set_saving(&self, saving: bool) {
        self.window.global::<Editor>().set_saving(saving);
    }

    pub fn set_delivery(&self, status: &str) {
        self.window.global::<Editor>().set_delivery(status.into());
    }

    pub fn open(c: &Config, persistent: bool, status: &str) -> Result<Self> {
        if FAMILIES.get().is_none() {
            std::thread::Builder::new()
                .name("font-list".into())
                .spawn(load_fonts)?;
        }
        let window = Settings::new()?;
        let output = slintlu::outputs()
            .into_iter()
            .find(|o| c.output.as_ref().is_none_or(|name| name == &o.name))
            .ok_or("Output unavailable")?;
        let height = (output.height - 96).clamp(560, 600);
        let (anchors, margins) = settings_position(c, output.height - height);
        slintlu::window_for(window.window())
            .ok_or("Settings require SlintLu")?
            .set_role(SurfaceRole::Layer(LayerConfig {
                namespace: "micarail-settings".into(),
                // SlintLu blurs the full rectangle, including the transparent corners.
                background_blur: false,
                anchors,
                margins,
                output: Some(output.id),
                exclusive_zone: ExclusiveZone::Normal,
                keyboard: KeyboardMode::OnDemand,
                ..Default::default()
            }));
        let editor = window.global::<Editor>();
        design_choices(&editor, c);
        crate::proxy::bind(&window, &c.proxies);
        editor.set_persistent(persistent);
        editor.set_delivery(status.into());
        window.set_editor_width((output.width - 64).clamp(680, 780) as f32);
        window.set_editor_height(height as f32);
        crate::updates::bind(&window);
        crate::about::bind(
            &window,
            format!("{} · {} × {}", output.name, output.width, output.height),
        );
        editor.on_change(|key, value| crate::edit(|c| change(c, key, value)));
        editor.on_place(|index, zone| crate::edit(|c| place(c, WIDGETS[index as usize].0, zone)));
        editor.on_shift(|index, direction| {
            crate::edit(|c| shift(c, WIDGETS[index as usize].0, direction))
        });
        editor.on_widget_layout(|minimal| crate::edit(|c| widget_layout(c, minimal)));
        editor.on_arrange(|index, direction| {
            crate::edit(|c| arrange(c, SECTIONS[index as usize].0, direction))
        });
        editor.on_finish(crate::finish);
        let dialog = Self {
            window,
            draft: c.clone(),
            passwords: Default::default(),
        };
        dialog.refresh();
        dialog.window.show()?;
        Ok(dialog)
    }

    pub(crate) fn settings(&self) -> &Settings {
        &self.window
    }

    pub fn message(&self, text: &str) {
        self.window.global::<Editor>().set_message(text.into());
    }

    pub fn refresh(&self) {
        let c = &self.draft;
        let editor = self.window.global::<Editor>();
        c.apply_colors(self.window.global::<crate::Theme>());
        editor.set_version(crate::VERSION.into());
        editor.set_draft(Appearance {
            palette: Palette::ALL.iter().position(|p| *p == c.palette).unwrap() as i32,
            design: Look::current(c).map_or(-1, |i| i as i32),
            treatment: c.treatment as i32,
            marker: c.marker as i32,
            alpha: c.shell_opacity.unwrap_or(c.opacity),
            unified: c.shell_opacity.is_some(),
            panel_alpha: c.panel_alpha(),
            panel_blur: c.panel_backdrop_opacity > 0,
            blur_extension: c.panel_blur_extension,
            sheet_alpha: c.menu_alpha(),
            panel_custom: c.panel_override.is_some(),
            sheet_custom: c.menu_override.is_some(),
            border: c.border,
            bottom: c.edge == Edge::Bottom,
            compact: c.compact,
            reserve_space: c.reserve_space,
            window_gap: c.window_gap,
            height: c.height,
            radius: c.radius,
            margin: c.margin,
            padding: c.padding,
            gap: c.gap,
            size: c.font_size,
            labels: match c.labels {
                Labels::Numbers => 0,
                Labels::Names => 1,
                Labels::Dots => 2,
                Labels::Focus => 3,
                Labels::Apps => 4,
                Labels::Track => 5,
            },
            hide_empty: c.hide_empty,
            show_date: c.show_date,
            twelve: c.twelve_hour.map_or(0, |v| 1 + i32::from(v)),
            locale: c.locale as i32,
            temperature_unit: c.temperature_unit as i32,
            seconds: c.show_seconds,
            stacked: c.stacked_clock,
            launcher_grid: c.launcher_grid,
            dock: c.dock,
            dock_zoom: c.dock_zoom,
            sync_dock: c.sync_dock,
            dock_previews: c.dock_previews,
            preview_single: c.preview_single,
            show_tray: c.show_tray,
            notification_seconds: c.notification_seconds,
            notifications_left: c.notifications_left,
            notification_body: c.notification_body,
            dock_auto_hide: c.dock_auto_hide,
            dock_edge: match c.dock_edge {
                None => 0,
                Some(Edge::Top) => 1,
                Some(Edge::Bottom) => 2,
            },
            calendar_landscape: c.calendar_landscape,
            sunday: c.week_start == WeekStart::Sunday,
            motion: c.motion,
            icon_size: c.icon_size,
            bold_icons: c.bold_icons,
            icon_tint: c.icon_tint as i32,
            volume_label: c.volume_label as i32,
            metric_labels: c.metric_labels,
        });
        // Keep enabled cards in display order, followed by the available extras.
        let mut sections: Vec<_> = SECTIONS
            .iter()
            .enumerate()
            .map(|(index, (card, title))| {
                let position = c.cards.iter().position(|item| item == card);
                crate::SectionChoice {
                    title: (*title).into(),
                    index: index as i32,
                    position: position.map_or(-1, |i| i as i32),
                    count: c.cards.len() as i32,
                    available: crate::controls::section(c, *card).is_some(),
                }
            })
            .collect();
        sections.sort_by_key(|s| (s.position < 0, s.position));
        if !editor.get_sections().iter().eq(sections.iter().cloned()) {
            editor.set_sections(ModelRc::new(VecModel::from(sections)));
        }
        let rows = editor.get_widgets();
        let mut reorder = rows.row_count() == 0;
        if rows.row_count() == 0 {
            editor.set_widgets(ModelRc::new(VecModel::from(
                WIDGETS
                    .iter()
                    .map(|(w, t)| placement(c, *w, t))
                    .collect::<Vec<_>>(),
            )));
        } else {
            for (index, (widget, title)) in WIDGETS.iter().enumerate() {
                let next = placement(c, *widget, title);
                if rows.row_data(index).as_ref() != Some(&next) {
                    reorder = true;
                    rows.set_row_data(index, next);
                }
            }
        }
        if reorder {
            let order = widget_order(c).map(|indices| ModelRc::new(VecModel::from(indices)));
            editor.set_order(ModelRc::new(VecModel::from(Vec::from(order))));
        }
        self.message("");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_editor_avoids_the_panel_without_shifting_large_displays() {
        let mut c = Config::parse(crate::config::DEFAULT).unwrap();
        c.reserve_space = false;
        c.height = 45;
        c.margin = 6;
        c.edge = Edge::Top;
        let (anchors, margins) = settings_position(&c, 80);
        assert!(anchors.top && !anchors.bottom);
        assert_eq!(margins.top, 59);
        c.edge = Edge::Bottom;
        let (anchors, margins) = settings_position(&c, 80);
        assert!(!anchors.top && anchors.bottom);
        assert_eq!(margins.bottom, 59);
        assert_eq!(settings_position(&c, 200).0, Anchors::NONE);
    }
    #[test]
    fn panel_backdrop_is_independent_of_widgets_and_menus() {
        let mut c = Config::parse(crate::config::DEFAULT).unwrap();
        assert_eq!(c.panel_backdrop_opacity, 100);
        let levels = (c.panel_alpha(), c.menu_alpha());
        change(&mut c, Preference::BlurExtension, -8);
        for enabled in [0, 1] {
            change(&mut c, Preference::PanelBlur, enabled);
            assert_eq!(c.panel_backdrop_opacity, enabled * 100);
            assert_eq!(c.panel_blur_extension, 8);
            assert_eq!((c.panel_alpha(), c.menu_alpha()), levels);
            assert_eq!(Config::parse(&toml::to_string(&c).unwrap()).unwrap(), c);
        }
        for invalid in [-1, 101] {
            c.panel_backdrop_opacity = invalid;
            assert!(c.validate().is_err());
        }
    }

    #[test]
    fn legacy_defaults_yield_to_shared_opacity_and_resettable_overrides() {
        let mut c = Config::parse(&format!(
            "{}\nopacity = 90\nsheet_opacity = 98\ntreatment = 'glass'",
            crate::config::MINIMAL
        ))
        .unwrap();
        assert_eq!((c.panel_alpha(), c.menu_alpha()), (90, 98));
        change(&mut c, Preference::Alpha, 66);
        for look in Look::ALL {
            look.apply(&mut c);
            assert_eq!((c.panel_alpha(), c.menu_alpha()), (66, 66));
            change(&mut c, Preference::PanelAlpha, 0);
            change(&mut c, Preference::SheetAlpha, 95);
            assert_eq!((c.panel_alpha(), c.menu_alpha()), (0, 95));
            assert_eq!(Config::parse(&toml::to_string(&c).unwrap()).unwrap(), c);
            change(&mut c, Preference::PanelAlpha, -1);
            change(&mut c, Preference::SheetAlpha, -1);
            assert_eq!((c.panel_alpha(), c.menu_alpha()), (66, 66));
        }
        c.shell_opacity = Some(101);
        assert!(c.validate().is_err());
    }

    #[test]
    fn vista_options_can_be_mixed_without_changing_the_week_start_or_motion() {
        let mut c = Config::parse(crate::config::MINIMAL).unwrap();
        change(&mut c, Preference::Sunday, 1);
        change(&mut c, Preference::Motion, 0);
        change(&mut c, Preference::Design, 0);
        assert_eq!(c.treatment, Treatment::Islands);
        assert_eq!(c.labels, Labels::Track);
        assert!(c.scenic && c.gauges && c.calendar_landscape);
        change(&mut c, Preference::CalendarLandscape, 0);
        change(&mut c, Preference::Gauges, 0);
        assert!(!c.calendar_landscape && !c.gauges && c.scenic);
        assert!(!c.motion);
        assert_eq!(c.week_start, WeekStart::Sunday);
        assert_eq!(Config::parse(&toml::to_string(&c).unwrap()).unwrap(), c);
    }

    #[test]
    fn widget_layouts_only_replace_the_three_zones() {
        let mut c = Config::parse(crate::config::DEFAULT).unwrap();
        c.motion = false;
        c.edge = Edge::Bottom;
        c.cards.reverse();
        c.output = Some("DP-2".into());
        let before = c.clone();
        widget_layout(&mut c, true);
        assert!(c.left.is_empty());
        assert_eq!(c.center, [Widget::Workspaces]);
        assert_eq!(c.right, [Widget::Clock]);
        assert!(!c.has_metrics());
        widget_layout(&mut c, false);
        assert_eq!(c, before);
    }

    #[test]
    fn widget_columns_keep_identity_through_moves() {
        let mut c = Config::parse(crate::config::DEFAULT).unwrap();
        let index = WIDGETS
            .iter()
            .position(|(w, _)| *w == Widget::Launcher)
            .unwrap() as i32;
        place(&mut c, Widget::Launcher, 3);
        assert!(widget_order(&c)[3].contains(&index));
        place(&mut c, Widget::Launcher, 1);
        shift(&mut c, Widget::Launcher, -1);
        assert_eq!(widget_order(&c)[1][0], index);
        let mut all: Vec<_> = widget_order(&c).into_iter().flatten().collect();
        all.sort();
        assert_eq!(all, (0..WIDGETS.len() as i32).collect::<Vec<_>>());
    }
    #[test]
    fn move_reorder_disable() {
        let mut c = Config::parse(crate::config::MINIMAL).unwrap();
        place(&mut c, Widget::Clock, 1);
        shift(&mut c, Widget::Clock, -1);
        assert_eq!(c.center, [Widget::Clock, Widget::Workspaces]);
        assert!(c.right.is_empty());
        place(&mut c, Widget::Clock, 3);
        assert!(!c.enabled(Widget::Clock));
        place(&mut c, Widget::Workspaces, 3);
        assert!(c.validate().is_err());
    }
    #[test]
    fn reorder_hide_and_restore_control_cards() {
        let mut c = Config::parse(crate::config::DEFAULT).unwrap();
        let initial = c.cards.clone();
        let first = initial[0];
        arrange(&mut c, first, -1);
        assert_eq!(c.cards, initial);
        arrange(&mut c, first, 1);
        assert_eq!(c.cards[1], first);
        arrange(&mut c, first, 0);
        assert!(!c.cards.contains(&first));
        arrange(&mut c, first, 0);
        assert_eq!(c.cards.last(), Some(&first));
        assert_eq!(Config::parse(&toml::to_string(&c).unwrap()).unwrap(), c);
    }
    #[test]
    fn dock_and_independent_headings_round_trip_and_reset() {
        let mut c = Config::parse(crate::config::MINIMAL).unwrap();
        assert!(!c.dock && c.dock_zoom && c.dock_edge.is_none() && c.heading_font.is_none());
        c.heading_font = Some("Golos Text".into());
        assert!(c.dock_auto_hide);
        change(&mut c, Preference::DockAutoHide, 0);
        assert!(!c.dock_auto_hide);
        change(&mut c, Preference::Dock, 1);
        change(&mut c, Preference::DockEdge, 2);
        change(&mut c, Preference::DockZoom, 0);
        assert!(c.dock && !c.dock_zoom && c.dock_edge == Some(Edge::Bottom));
        assert_eq!(Config::parse(&toml::to_string(&c).unwrap()).unwrap(), c);
        change(&mut c, Preference::ResetFonts, 0);
        assert_eq!(c.font, "Adwaita Sans");
        assert_eq!(c.heading_font, None);
        assert!(c.dock);
    }
    #[test]
    fn notification_preferences_and_panel_reservation_round_trip() -> Result<()> {
        let mut c = Config::parse(crate::config::DEFAULT)?;
        assert!(c.notification_body && !c.notifications_left && !c.reserve_space);
        assert_eq!(c.notification_seconds, 6);
        change(&mut c, Preference::ReserveSpace, 1);
        change(&mut c, Preference::NotificationsLeft, 1);
        change(&mut c, Preference::NotificationBody, 0);
        change(&mut c, Preference::NotificationSeconds, 1);
        let mut saved = Config::parse(&toml::to_string(&c)?)?;
        assert!(saved.reserve_space && saved.notifications_left && !saved.notification_body);
        assert_eq!(saved.notification_seconds, 7);
        for invalid in [1, 31] {
            saved.notification_seconds = invalid;
            assert!(Config::parse(&toml::to_string(&saved)?).is_err());
        }
        Ok(())
    }

    #[test]
    fn shrink_keeps_geometry_valid() {
        let mut c = Config::parse(crate::config::MINIMAL).unwrap();
        for _ in 0..10 {
            change(&mut c, Preference::Height, -1);
        }
        assert_eq!((c.height, c.radius, c.font_size), (30, 15, 12));
        c.validate().unwrap();
    }
}

#[test]
fn settings_render_with_multiple_routes() -> Result<()> {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{PointerEventButton, WindowEvent},
    };
    let window = crate::popup::test_window();
    let mut dialog = Dialog {
        window: Settings::new()?,
        draft: Config::parse(include_str!("../tests/fixtures/fjord.toml"))?,
        passwords: Default::default(),
    };
    dialog.draft.motion = false;
    design_choices(&dialog.window.global::<Editor>(), &dialog.draft);
    dialog.refresh();
    dialog
        .window
        .global::<crate::ProxyView>()
        .set_profiles(ModelRc::new(VecModel::from(vec![
            crate::ProxyData {
                name: "Office".into(),
                host: "gateway.example".into(),
                port: "8080".into(),
                ..Default::default()
            },
            crate::ProxyData {
                name: "Remote".into(),
                host: "localhost".into(),
                port: "1080".into(),
                kind: 2,
                ..Default::default()
            },
        ])));
    let editor = dialog.window.global::<Editor>();
    editor.set_persistent(true);
    editor.set_delivery("Another service handles desktop notifications".into());
    editor.set_loaded(true);
    editor.set_system(crate::SystemInfo {
        os: "Example Linux 1.0".into(),
        kernel: "6.12.0".into(),
        architecture: "x86_64".into(),
        compositor: "26.04".into(),
        model: "Notebook 14".into(),
        cpu: "A processor with a particularly long model name and several additional suffixes"
            .into(),
        threads: "12".into(),
        cores: "6".into(),
        board: "Example Board".into(),
        available: "9.2 GiB".into(),
        graphics: ModelRc::new(VecModel::from(vec![
            crate::GraphicsCard {
                model: "Example Graphics 780M".into(),
                driver: "amdgpu".into(),
                pci: "1002:0001".into(),
                ..Default::default()
            },
            crate::GraphicsCard {
                model: "Example Discrete GPU with a particularly long name".into(),
                driver: "nouveau".into(),
                pci: "10de:0002".into(),
                vram: "8.0 GiB".into(),
            },
        ])),
        memory: "16.0 GiB".into(),
        swap: "4.0 GiB".into(),
        output: "eDP-1 · 1920 × 1200".into(),
    });
    dialog.window.show()?;
    window.set_size(LogicalSize::new(680., 560.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    for page in 0..=13 {
        if page == 12 {
            let view = dialog.window.global::<crate::ProxyView>();
            assert!(view.get_editing());
            click(535., 120.);
            let checks = [
                ("HTTP", "Connected"),
                ("HTTPS", "Proxy test failed. Check credentials and protocol"),
                ("SOCKS5", "Connection refused or unreachable"),
            ];
            view.set_checks(ModelRc::new(VecModel::from(
                checks
                    .map(|(protocol, result)| crate::ProxyCheck {
                        protocol: protocol.into(),
                        result: result.into(),
                    })
                    .to_vec(),
            )));
        } else if page == 13 {
            click(320., 164.);
            window.dispatch_event(WindowEvent::KeyPressed {
                text: "Draft".into(),
            });
            click(94., 520.);
            assert_eq!(dialog.window.get_page(), 11);
        } else if page == 11 {
            click(598., 122.);
        } else {
            click(
                94.,
                78. + (422. / 11.) * page as f32 + 10. * (page / 4) as f32,
            );
            assert_eq!(dialog.window.get_page(), page);
        }
        crate::design::render_variants(&format!("settings-{page}"), &window, (680, 560), |c| {
            c.apply_colors(dialog.window.global::<crate::Theme>());
            crate::i18n::bind(
                &dialog.window.global::<crate::Theme>(),
                crate::clock::Locale::Ru,
            );
            dialog.window.window().request_redraw();
        })?;
    }
    // The primary footer action returns to an unfinished form without saving it.
    let proxy = dialog.window.global::<crate::ProxyView>();
    let name = std::rc::Rc::new(std::cell::RefCell::new(slint::SharedString::default()));
    let filled = name.clone();
    proxy.on_submit(move |_, profile, _, _, _| *filled.borrow_mut() = profile.name);
    click(585., 520.);
    assert_eq!(dialog.window.get_page(), 10);
    assert!(proxy.get_editing());
    click(560., 383.);
    assert_eq!(name.borrow().as_str(), "Draft");
    click(212., 72.);
    assert!(!proxy.get_editing());
    window.set_size(LogicalSize::new(780., 600.));
    for page in 0..=12 {
        if page == 12 {
            window.dispatch_event(WindowEvent::KeyPressed {
                text: slint::platform::Key::PageDown.into(),
            });
        } else {
            click(
                96.,
                if page == 11 {
                    564.
                } else {
                    78. + 42. * page as f32 + 10. * (page / 4) as f32
                },
            );
            assert_eq!(dialog.window.get_page(), page);
        }
        crate::design::render_variants(&format!("editor-{page}"), &window, (780, 600), |c| {
            c.apply_colors(dialog.window.global::<crate::Theme>());
            crate::i18n::bind(
                &dialog.window.global::<crate::Theme>(),
                crate::clock::Locale::Ru,
            );
            dialog.window.window().request_redraw();
        })?;
    }
    Ok(())
}

#[test]
fn settings_route_notification_clicks_and_leave_about_with_the_keyboard() -> Result<()> {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{Key, PointerEventButton, WindowEvent},
    };
    use std::{cell::RefCell, rc::Rc};

    let window = crate::popup::test_window();
    let dialog = Dialog {
        window: Settings::new()?,
        draft: Config::parse(crate::config::DEFAULT)?,
        passwords: Default::default(),
    };
    let editor = dialog.window.global::<Editor>();
    design_choices(&editor, &dialog.draft);
    dialog.refresh();
    dialog.window.global::<crate::Theme>().set_motion(false);
    assert_eq!(editor.get_version(), crate::VERSION);
    let draft = Rc::new(RefCell::new(dialog.draft.clone()));
    let edits = draft.clone();
    let owner = dialog.window.as_weak();
    editor.on_change(move |key, value| {
        let mut config = edits.borrow_mut();
        change(&mut config, key, value);
        let handle = owner.unwrap();
        let editor = handle.global::<Editor>();
        let mut draft = editor.get_draft();
        draft.height = config.height;
        editor.set_draft(draft);
    });
    editor.on_load_system({
        let target = dialog.window.as_weak();
        move || target.unwrap().global::<Editor>().set_loaded(true)
    });
    dialog.window.show()?;
    window.set_size(LogicalSize::new(780., 600.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    click(514., 321.);
    assert_eq!(draft.borrow().height, 63);
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::RightArrow.into(),
    });
    assert_eq!(draft.borrow().height, 64);
    click(728., 321.);
    assert_eq!(draft.borrow().height, 65);
    click(716., 194.);
    click(96., 438.);
    assert_eq!(dialog.window.get_page(), 8);
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::DownArrow.into(),
    });
    assert_eq!(dialog.window.get_page(), 9);
    click(680., 192.);
    click(742., 236.);
    click(732., 278.);
    assert!(draft.borrow().reserve_space && draft.borrow().notifications_left);
    assert_eq!(draft.borrow().notification_seconds, 7);
    assert!(!draft.borrow().notification_body);
    assert!(!editor.get_loaded());
    click(96., 564.);
    assert_eq!(dialog.window.get_page(), 11);
    assert!(editor.get_loaded());
    for key in [Key::Control, Key::Tab] {
        window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    }
    assert_eq!(dialog.window.get_page(), 0);
    for key in [Key::Tab, Key::Control] {
        window.dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    }
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Return.into(),
    });
    assert_eq!(dialog.window.get_page(), 0);

    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.25 });
    window.set_size(LogicalSize::new(680., 560.));
    crate::design::render_variants("settings-scaled", &window, (850, 700), |c| {
        c.apply_colors(dialog.window.global::<crate::Theme>());
        crate::i18n::bind(
            &dialog.window.global::<crate::Theme>(),
            crate::clock::Locale::De,
        );
        dialog.window.window().request_redraw();
    })?;
    Ok(())
}

#[test]
fn custom_style_has_no_selection_and_hover_does_not_apply() -> Result<()> {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{Key, PointerEventButton, WindowEvent},
    };
    use std::{cell::RefCell, rc::Rc};

    let window = crate::popup::test_window();
    let mut draft = Config::parse(crate::config::DEFAULT)?;
    draft.motion = false;
    draft.radius = 3;
    draft.compact = true;
    draft.labels = Labels::Apps;
    let dialog = Dialog {
        window: Settings::new()?,
        draft,
        passwords: Default::default(),
    };
    let editor = dialog.window.global::<Editor>();
    design_choices(&editor, &dialog.draft);
    dialog.refresh();
    assert_eq!(editor.get_draft().design, -1);
    assert_eq!(editor.get_cards().row_count(), Look::ALL.len());

    let changes = Rc::new(RefCell::new(Vec::new()));
    let recorded = changes.clone();
    editor.on_change(move |key, index| recorded.borrow_mut().push((key, index)));
    dialog.window.show()?;
    window.set_size(LogicalSize::new(680., 560.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let button = PointerEventButton::Left;
    let position = LogicalPosition::new(84., 246.);
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(dialog.window.get_page(), 4);
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::PageDown.into(),
    });
    let position = LogicalPosition::new(590., 435.);
    window.dispatch_event(WindowEvent::PointerMoved { position });
    assert!(changes.borrow().is_empty());
    let button = PointerEventButton::Left;
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Return.into(),
    });
    let last = (Preference::Design, Look::ALL.len() as i32 - 1);
    assert_eq!(*changes.borrow(), [last, last]);
    Ok(())
}

#[test]
fn keyboard_moves_between_sections_and_applies_only_explicit_choices() -> Result<()> {
    use slint::{
        LogicalSize,
        platform::{Key, WindowEvent},
    };
    use std::{cell::RefCell, rc::Rc};

    let window = crate::popup::test_window();
    let mut dialog = Dialog {
        window: Settings::new()?,
        draft: Config::parse(crate::config::DEFAULT)?,
        passwords: Default::default(),
    };
    dialog.draft.motion = false;
    let editor = dialog.window.global::<Editor>();
    design_choices(&editor, &dialog.draft);
    dialog.refresh();
    let actions = Rc::new(RefCell::new(Vec::new()));
    let changes = actions.clone();
    editor.on_change(move |key, value| changes.borrow_mut().push((key, value)));
    let saves = Rc::new(RefCell::new(Vec::new()));
    let finished = saves.clone();
    editor.on_finish(move |save| finished.borrow_mut().push(save));
    dialog.window.show()?;
    window.set_size(LogicalSize::new(680., 560.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let press = |text| window.dispatch_event(WindowEvent::KeyPressed { text });
    let key = |k: Key| {
        press(k.into());
        window.dispatch_event(WindowEvent::KeyReleased { text: k.into() });
    };
    key(Key::F6);
    key(Key::End);
    assert_eq!(dialog.window.get_page(), 11);
    key(Key::DownArrow);
    assert_eq!(dialog.window.get_page(), 0);
    for _ in 0..4 {
        key(Key::DownArrow);
    }
    assert_eq!(dialog.window.get_page(), 4);
    key(Key::Tab);
    key(Key::Home);
    key(Key::DownArrow);
    key(Key::RightArrow);
    assert!(actions.borrow().is_empty());
    key(Key::Return);
    assert_eq!(*actions.borrow(), [(Preference::Design, 4)]);
    key(Key::F6);
    key(Key::DownArrow);
    key(Key::Tab);
    key(Key::Tab);
    key(Key::RightArrow);
    assert_eq!(
        actions.borrow().last(),
        Some(&(Preference::Palette, editor.get_draft().palette + 1))
    );
    key(Key::F6);
    key(Key::End);
    key(Key::UpArrow);
    assert_eq!(dialog.window.get_page(), 10);
    let proxy = dialog.window.global::<crate::ProxyView>();
    proxy.set_editing(true);
    press(Key::Control.into());
    key(Key::Tab);
    assert_eq!(dialog.window.get_page(), 11);
    assert!(proxy.get_editing());
    press("s".into());
    assert_eq!(dialog.window.get_page(), 10);
    key(Key::Return);
    assert!(saves.borrow().is_empty());
    proxy.set_editing(false);
    editor.set_saving(true);
    press("s".into());
    editor.set_saving(false);
    press("ы".into());
    window.dispatch_event(WindowEvent::KeyPressRepeated { text: "ы".into() });
    assert_eq!(*saves.borrow(), [true]);
    Ok(())
}

#[test]
fn opacity_slider_ignores_horizontal_scrolling() -> Result<()> {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{PointerEventButton, WindowEvent},
    };
    use std::{cell::Cell, rc::Rc};

    let window = crate::popup::test_window();
    let mut dialog = Dialog {
        window: Settings::new()?,
        draft: Config::parse(include_str!("../tests/fixtures/fjord.toml"))?,
        passwords: Default::default(),
    };
    dialog.draft.motion = false;
    let editor = dialog.window.global::<Editor>();
    design_choices(&editor, &dialog.draft);
    dialog.refresh();
    let change = Rc::new(Cell::new(None));
    let received = change.clone();
    editor.on_change(move |key, value| received.set(Some((key, value))));
    dialog.window.show()?;
    window.set_size(LogicalSize::new(780., 600.));
    let position = LogicalPosition::new(94., 298.);
    let button = PointerEventButton::Left;
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(dialog.window.get_page(), 5);
    let scroll = |delta_x, delta_y| {
        window.dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(450., 511.),
            delta_x,
            delta_y,
        });
    };
    scroll(-20., 0.);
    assert_eq!(change.get(), None);
    scroll(0., -20.);
    assert_eq!(
        change.get(),
        Some((Preference::Alpha, editor.get_draft().alpha - 5))
    );
    Ok(())
}

#[test]
fn settings_release_check_routes_actions_and_renders_states() -> Result<()> {
    use crate::{Theme, UpdateState};
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{PointerEventButton, WindowEvent},
    };
    let window = crate::popup::test_window();
    let dialog = Dialog {
        window: Settings::new()?,
        draft: Config::parse(include_str!("../tests/fixtures/fjord.toml"))?,
        passwords: Default::default(),
    };
    let editor = dialog.window.global::<Editor>();
    let theme = dialog.window.global::<Theme>();
    design_choices(&editor, &dialog.draft);
    dialog.refresh();
    theme.set_motion(false);
    editor.set_loaded(true);
    let checks = std::rc::Rc::new(std::cell::Cell::new(0));
    let calls = checks.clone();
    editor.on_check_updates(move || calls.set(calls.get() + 1));
    let installs = std::rc::Rc::new(std::cell::Cell::new(0));
    let calls = installs.clone();
    editor.on_install_update(move || calls.set(calls.get() + 1));
    let opens = std::rc::Rc::new(std::cell::Cell::new(0));
    let calls = opens.clone();
    editor.on_open_releases(move || calls.set(calls.get() + 1));
    dialog.window.show()?;
    window.set_size(LogicalSize::new(680., 560.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    click(94., 520.);
    assert_eq!(dialog.window.get_page(), 11);
    assert_eq!(checks.get(), 0);
    let activate = || click(590., 250.);
    theme.set_simulated(true);
    activate();
    assert_eq!(checks.get(), 0);
    theme.set_simulated(false);
    activate();
    assert_eq!(checks.get(), 1);
    editor.set_update_state(UpdateState::Checking);
    activate();
    assert_eq!(checks.get(), 1);
    editor.set_update_state(UpdateState::Failed);
    activate();
    assert_eq!(checks.get(), 2);
    editor.set_release_version("1.2.3-beta.1".into());
    editor.set_update_state(UpdateState::Available);
    activate();
    assert_eq!(opens.get(), 1);
    window.dispatch_event(WindowEvent::KeyPressed {
        text: slint::platform::Key::Return.into(),
    });
    assert_eq!(opens.get(), 2);
    assert_eq!(checks.get(), 2);
    editor.set_can_install_update(true);
    activate();
    assert_eq!(installs.get(), 1);
    editor.set_update_state(UpdateState::Downloading);
    activate();
    assert_eq!(installs.get(), 1);
    editor.set_update_state(UpdateState::Installed);
    activate();
    assert_eq!(installs.get(), 1);
    editor.set_update_state(UpdateState::InstallFailed);
    activate();
    assert_eq!(installs.get(), 2);
    theme.set_simulated(true);
    activate();
    assert_eq!(installs.get(), 2);
    theme.set_simulated(false);
    if std::env::var_os("MICARAIL_TEST_SNAPSHOTS").is_some() {
        editor.set_release_version(Default::default());
        editor.set_update_state(UpdateState::Checking);
        theme.set_motion(true);
        crate::i18n::bind(&theme, crate::clock::Locale::De);
        window.set_size(LogicalSize::new(780., 600.));
        let mut pixels = vec![slint::Rgb8Pixel::default(); 780 * 600];
        // Let the settings entrance settle before sampling the release indicator.
        for frame in 0..6 {
            slint::platform::update_timers_and_animations();
            dialog.window.window().request_redraw();
            window.draw_if_needed(|r| {
                r.render(&mut pixels, 780);
            });
            if frame < 3 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                continue;
            }
            let bytes = pixels
                .iter()
                .flat_map(|p| [p.r, p.g, p.b])
                .collect::<Vec<_>>();
            image::save_buffer(
                format!("target/release-frame-{}.png", frame - 3),
                &bytes,
                780,
                600,
                image::ColorType::Rgb8,
            )?;
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        window.set_size(LogicalSize::new(680., 560.));
        theme.set_motion(false);
        for state in [
            UpdateState::Idle,
            UpdateState::Checking,
            UpdateState::Available,
            UpdateState::Current,
            UpdateState::Failed,
        ] {
            editor.set_update_state(state);
            editor.set_release_version(
                if state == UpdateState::Available {
                    "1.2.3-beta.1"
                } else {
                    ""
                }
                .into(),
            );
            crate::design::render_variants(
                &format!("release-{state:?}"),
                &window,
                (680, 560),
                |c| {
                    c.apply_colors(dialog.window.global::<Theme>());
                    crate::i18n::bind(&theme, crate::clock::Locale::Ru);
                    dialog.window.window().request_redraw();
                },
            )?;
        }
    }
    Ok(())
}
