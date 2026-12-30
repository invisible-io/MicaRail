use crate::config::{Config, Labels};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Palette {
    Amber,
    Lavender,
    Sky,
    Mint,
    Rose,
    Coral,
    Lime,
    Slate,
    Arctic,
    Obsidian,
    Aurora,
    Swiss,
    #[serde(rename = "night-owl", alias = "nightowl")]
    NightOwl,
    Nord,
    #[serde(rename = "tokyo-night", alias = "tokyonight")]
    TokyoNight,
    #[serde(rename = "rose-pine", alias = "rosepine")]
    RosePine,
    #[serde(rename = "tomorrow-night-blue", alias = "tomorrownightblue")]
    TomorrowNightBlue,
    Abyss,
    Catppuccin,
    Gruvbox,
    Dracula,
    Solarized,
    Everforest,
}

struct Foreground {
    ink: u32,
    muted: u32,
    mint: u32,
    peach: u32,
    danger: u32,
}

impl Palette {
    pub const ALL: [Self; 23] = [
        Self::Amber,
        Self::Lavender,
        Self::Sky,
        Self::Mint,
        Self::Rose,
        Self::Coral,
        Self::Lime,
        Self::Slate,
        Self::Arctic,
        Self::Obsidian,
        Self::Aurora,
        Self::Swiss,
        Self::NightOwl,
        Self::Nord,
        Self::TokyoNight,
        Self::RosePine,
        Self::TomorrowNightBlue,
        Self::Abyss,
        Self::Catppuccin,
        Self::Gruvbox,
        Self::Dracula,
        Self::Solarized,
        Self::Everforest,
    ];

    pub fn title(self) -> String {
        match self {
            Self::NightOwl => "Night Owl",
            Self::TokyoNight => "Tokyo Night",
            Self::RosePine => "Rosé Pine",
            Self::TomorrowNightBlue => "Tomorrow Night Blue",
            _ => return format!("{self:?}"),
        }
        .to_owned()
    }

    fn foreground(self, light: bool) -> Foreground {
        let (ink, muted, mint, peach, danger) = match (light, self) {
            (true, _) => (0x18212b, 0x45505e, 0x006954, 0xa34525, 0xab233a),
            (_, Self::Abyss) => (0xb9d1ff, 0x91afe0, 0x65ce86, 0xffeebb, 0xff93a8),
            (_, Self::Catppuccin) => (0xcdd6f4, 0xbac2de, 0xa6e3a1, 0xfab387, 0xf38ba8),
            (_, Self::Gruvbox) => (0xebdbb2, 0xd5c4a1, 0xb8d36a, 0xfead57, 0xff9990),
            (_, Self::Dracula) => (0xf8f8f2, 0xc2c6e4, 0x50fa7b, 0xffb86c, 0xff9292),
            (_, Self::Solarized) => (0xeee8d5, 0xafc5c6, 0xb0c454, 0xf0b858, 0xff9890),
            (_, Self::Everforest) => (0xd3c6aa, 0xbcc6ba, 0xa7c080, 0xe6bd79, 0xffa6a1),
            (_, Self::NightOwl) => (0xd6deeb, 0xabc1d5, 0xaddb67, 0xffcb8b, 0xff9a96),
            (_, Self::Nord) => (0xd8dee9, 0xc3cfdf, 0xa3be8c, 0xebcb8b, 0xffa4ac),
            (_, Self::TokyoNight) => (0xc0caf5, 0xa9b8e3, 0x9ece6a, 0xe0af68, 0xf78ca4),
            (_, Self::RosePine) => (0xe0def4, 0xb9b5d2, 0x9ccfd8, 0xf6c177, 0xeb8098),
            (_, Self::TomorrowNightBlue) => (0xffffff, 0xc0d6ed, 0xd1f1a9, 0xffeead, 0xff9da4),
            _ => (0xf3f6fa, 0xb6c3d1, 0x8ee8c5, 0xffbb91, 0xffa398),
        };
        Foreground {
            ink,
            muted,
            mint,
            peach,
            danger,
        }
    }

    // Background and accent in sRGB. Light variants need a darker accent for text.
    pub fn colors(self, light: bool) -> (u32, u32) {
        let (dark, day) = match self {
            Self::Abyss => ((0x000c18, 0xddbb88), (0xeff5ff, 0x225588)),
            Self::Catppuccin => ((0x1e1e2e, 0xcba6f7), (0xeff1f5, 0x653298)),
            Self::Gruvbox => ((0x282828, 0xfabd2f), (0xfbf1c7, 0x88430b)),
            Self::Dracula => ((0x282a36, 0xbd93f9), (0xf8f8f2, 0x653d94)),
            Self::Solarized => ((0x002b36, 0x6bbcff), (0xfdf6e3, 0x145b89)),
            Self::Everforest => ((0x2d353b, 0xa7c080), (0xfdf6e3, 0x405f2e)),
            Self::NightOwl => ((0x011627, 0x82aaff), (0xf0f6fc, 0x244d92)),
            Self::Nord => ((0x2e3440, 0x88c0d0), (0xeceff4, 0x265563)),
            Self::TokyoNight => ((0x1a1b26, 0x7aa2f7), (0xeceffe, 0x28488f)),
            Self::RosePine => ((0x191724, 0xc4a7e7), (0xfaf4ed, 0x654382)),
            Self::TomorrowNightBlue => ((0x002451, 0xbbdaff), (0xf0f6ff, 0x174887)),
            Self::Amber => ((0x222120, 0xffbf69), (0xf9f8f5, 0x904800)),
            Self::Lavender => ((0x212126, 0xc5bcf2), (0xf6f5f8, 0x6142a8)),
            Self::Sky => ((0x1e2025, 0x9ed8e2), (0xf5f7f8, 0x135b96)),
            Self::Mint => ((0x1d2221, 0x91d9bd), (0xf4f8f6, 0x006854)),
            Self::Rose => ((0x242124, 0xf0afcb), (0xf9f6f7, 0xa13465)),
            Self::Coral => ((0x242121, 0xf2b197), (0xf9f6f5, 0x9d3e2d)),
            Self::Lime => ((0x21231e, 0xbfde91), (0xf7f8f4, 0x456518)),
            Self::Arctic => ((0x122432, 0x93d9ff), (0xeaf4fa, 0x15597e)),
            Self::Obsidian => ((0x171820, 0xd4c7ff), (0xf2f1f8, 0x57458a)),
            Self::Aurora => ((0x102827, 0x7ae2bb), (0xe8f7f1, 0x096048)),
            Self::Swiss => ((0x242222, 0xffaa98), (0xfaf9f6, 0xb32c18)),
            Self::Slate => ((0x141518, 0xe2e6ef), (0xf4f5f7, 0x384359)),
        };
        if light { day } else { dark }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Treatment {
    #[default]
    Soft,
    Plain,
    Tiles,
    Capsules,
    Islands,
    Glass,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Marker {
    #[default]
    Fill,
    Ring,
    Line,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Fjord,
    Ink,
    Boreal,
    Paper,
    Vista,
    Cove,
    Drift,
    Pearl,
    Ember,
    Moonrise,
    Glacier,
    Candy,
    Linen,
    Terminal,
    Beacon,
}

impl Look {
    pub const ALL: [Self; 15] = [
        Self::Vista,
        Self::Fjord,
        Self::Ink,
        Self::Boreal,
        Self::Paper,
        Self::Cove,
        Self::Drift,
        Self::Pearl,
        Self::Ember,
        Self::Moonrise,
        Self::Glacier,
        Self::Candy,
        Self::Linen,
        Self::Terminal,
        Self::Beacon,
    ];

    pub fn apply(self, c: &mut Config) {
        use self::{Marker::*, Palette::*, Treatment::*};
        // A look changes only visual choices. Keep widget placement and accessibility preferences.
        (
            c.palette,
            c.light,
            c.treatment,
            c.marker,
            c.labels,
            c.compact,
            c.height,
            c.radius,
            c.margin,
            c.opacity,
            c.border,
        ) = match self {
            Self::Fjord => (
                Arctic,
                false,
                Glass,
                Line,
                Labels::Track,
                true,
                44,
                16,
                10,
                94,
                true,
            ),
            Self::Ink => (
                Obsidian,
                false,
                Plain,
                Line,
                Labels::Names,
                false,
                38,
                10,
                8,
                100,
                false,
            ),
            Self::Boreal => (
                Aurora,
                false,
                Islands,
                Ring,
                Labels::Apps,
                false,
                42,
                16,
                8,
                98,
                true,
            ),
            Self::Paper => (
                Swiss,
                true,
                Plain,
                Fill,
                Labels::Numbers,
                false,
                38,
                8,
                8,
                100,
                true,
            ),
            Self::Vista => (
                Sky,
                false,
                Islands,
                Fill,
                Labels::Track,
                false,
                40,
                16,
                8,
                96,
                true,
            ),
            Self::Cove => (
                Sky,
                false,
                Glass,
                Line,
                Labels::Apps,
                true,
                44,
                22,
                10,
                90,
                true,
            ),
            Self::Drift => (
                Sky,
                false,
                Soft,
                Fill,
                Labels::Focus,
                false,
                40,
                16,
                8,
                100,
                true,
            ),
            Self::Pearl => (
                Slate,
                true,
                Capsules,
                Fill,
                Labels::Apps,
                false,
                36,
                18,
                8,
                98,
                true,
            ),
            Self::Ember => (
                Amber,
                false,
                Soft,
                Fill,
                Labels::Numbers,
                false,
                40,
                16,
                10,
                100,
                true,
            ),
            Self::Moonrise => (
                Lavender,
                false,
                Soft,
                Fill,
                Labels::Dots,
                true,
                44,
                22,
                12,
                90,
                true,
            ),
            Self::Glacier => (
                Sky,
                true,
                Plain,
                Line,
                Labels::Numbers,
                false,
                36,
                8,
                6,
                100,
                false,
            ),
            Self::Candy => (
                Rose,
                false,
                Tiles,
                Fill,
                Labels::Numbers,
                true,
                44,
                12,
                10,
                100,
                false,
            ),
            Self::Linen => (
                Mint,
                true,
                Soft,
                Ring,
                Labels::Names,
                true,
                42,
                18,
                12,
                100,
                true,
            ),
            Self::Beacon => (
                Abyss,
                false,
                Islands,
                Fill,
                Labels::Track,
                true,
                46,
                23,
                8,
                97,
                true,
            ),
            Self::Terminal => (
                Lime,
                false,
                Plain,
                Ring,
                Labels::Numbers,
                false,
                34,
                2,
                4,
                95,
                true,
            ),
        };
        c.scenic = matches!(self, Self::Vista | Self::Beacon);
        c.calendar_landscape = matches!(
            self,
            Self::Vista | Self::Cove | Self::Fjord | Self::Boreal | Self::Beacon
        );
        c.gauges = matches!(self, Self::Vista | Self::Beacon);
        c.height = c.height.max(c.font_size + 18);
    }

    pub fn current(c: &Config) -> Option<usize> {
        // Each look overwrites the same visual fields. Reuse the rest of the
        // profile, including potentially large proxy and application lists.
        let mut candidate = c.clone();
        Self::ALL.iter().position(|look| {
            look.apply(&mut candidate);
            candidate == *c
        })
    }
}

impl Config {
    pub fn apply_colors(&self, theme: crate::Theme<'_>) {
        crate::i18n::bind(&theme, self.clock().locale);
        let (base, accent) = self.palette.colors(self.light);
        crate::surface::bind(&theme);
        theme.set_simulated(crate::SIMULATION.get().copied().unwrap_or(false));
        theme.set_sheet_alpha(self.menu_alpha() as f32 / 100.);
        theme.set_light(self.light);
        theme.set_panel_bottom(self.edge == crate::config::Edge::Bottom);
        theme.set_body(self.font.as_str().into());
        theme.set_heading(self.heading_font.as_deref().unwrap_or(&self.font).into());
        theme.set_glass(self.treatment == Treatment::Glass);
        theme.set_scenic(self.scenic);
        theme.set_gauges(self.gauges);
        theme.set_motion(self.motion);
        theme.set_icon_size(self.icon_size as f32);
        theme.set_bold_icons(self.bold_icons);
        theme.set_icon_tint(self.icon_tint as i32);
        let fg = self.palette.foreground(self.light);
        let color = |rgb| slint::Color::from_argb_encoded(0xff000000 | rgb);
        theme.set_surface(color(base));
        theme.set_accent(color(accent));
        theme.set_ink(color(fg.ink));
        theme.set_secondary(color(fg.muted));
        theme.set_mint(color(fg.mint));
        theme.set_peach(color(fg.peach));
        theme.set_danger(color(fg.danger));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT;

    #[test]
    fn fjord_profile_opens_the_dock_without_location_requests() {
        let c = Config::parse(include_str!("../tests/fixtures/fjord.toml")).unwrap();
        assert_eq!(Look::current(&c).map(|i| Look::ALL[i]), Some(Look::Fjord));
        assert!(c.dock && c.dock_zoom && c.dock_edge.is_none());
        assert!(c.weather_city.is_empty());
    }

    #[test]
    fn cove_preserves_weather_and_grid_without_setting_a_city() {
        let mut c = Config::parse(crate::config::MINIMAL).unwrap();
        c.right.push(crate::config::Widget::Weather);
        c.launcher_grid = true;
        Look::Cove.apply(&mut c);
        assert!(c.compact && c.calendar_landscape);
        assert_eq!(c.height, 44);
        assert_eq!(Look::current(&c).map(|i| Look::ALL[i]), Some(Look::Cove));
        assert!(c.enabled(crate::config::Widget::Weather) && c.launcher_grid);
        assert!(c.weather_city.is_empty());
    }

    #[test]
    fn looks_preserve_layout_and_round_trip() {
        let mut base = Config::parse(DEFAULT).unwrap();
        base.right.reverse();
        base.motion = false;
        base.output = Some("DP-2".into());
        base.font_size = 22;
        for look in Look::ALL {
            let mut c = base.clone();
            look.apply(&mut c);
            assert_eq!(Look::current(&c).map(|i| Look::ALL[i]), Some(look));
            assert_eq!(c.right, base.right);
            assert_eq!(c.output, base.output);
            assert_eq!(c.font_size, 22);
            assert!(!c.motion);
            assert_eq!(Config::parse(&toml::to_string(&c).unwrap()).unwrap(), c);
        }
    }

    #[test]
    fn every_palette_round_trips_in_a_fjord_profile() {
        let mut c = Config::parse(include_str!("../tests/fixtures/fjord.toml")).unwrap();
        for palette in Palette::ALL {
            c.palette = palette;
            assert_eq!(Config::parse(&toml::to_string(&c).unwrap()).unwrap(), c);
        }
    }

    #[test]
    fn foregrounds_have_contrast_on_opaque_surfaces() {
        fn luminance(rgb: u32) -> f64 {
            [(16, 0.2126), (8, 0.7152), (0, 0.0722)]
                .into_iter()
                .map(|(shift, weight)| {
                    let x = ((rgb >> shift) & 255u32) as f64 / 255.;
                    weight
                        * if x <= 0.04045 {
                            x / 12.92
                        } else {
                            ((x + 0.055) / 1.055).powf(2.4)
                        }
                })
                .sum()
        }
        for palette in Palette::ALL {
            for light in [false, true] {
                let (bg, accent) = palette.colors(light);
                let fg = palette.foreground(light);
                for text in [fg.ink, fg.muted, fg.mint, fg.peach, fg.danger] {
                    let a = luminance(bg) + 0.05;
                    let b = luminance(text) + 0.05;
                    assert!(
                        a.max(b) / a.min(b) >= 4.5,
                        "{palette:?} {text:x}, light={light}"
                    );
                }
                let a = luminance(bg) + 0.05;
                let b = luminance(accent) + 0.05;
                let label = luminance(if light { 0xffffff } else { 0x191921 }) + 0.05;
                assert!(
                    label.max(b) / label.min(b) >= 4.5,
                    "{palette:?} button, light={light}"
                );
                assert!(a.max(b) / a.min(b) >= 4.5, "{palette:?}, light={light}");
            }
        }
    }
}

#[test]
fn controls_render_in_every_palette() -> crate::Result<()> {
    use crate::{Controls, Inbox, Notice, TrayView};
    use slint::{ComponentHandle, LogicalSize, ModelRc, Rgb8Pixel, VecModel};
    let window = crate::popup::test_window();
    let ui = Controls::new()?;
    let mut c = if std::env::var_os("MICARAIL_TEST_FJORD").is_some() {
        Config::parse(&std::fs::read_to_string("fjord.toml")?)?
    } else {
        Config::parse(include_str!("../tests/fixtures/fjord.toml"))?
    };
    c.motion = false;
    ui.set_family(c.font.clone().into());
    ui.set_has_clock(true);
    ui.set_time("22:08".into());
    ui.set_date("Wed 23 Dec".into());
    ui.global::<TrayView>()
        .set_status("No tray applications".into());
    let inbox = ui.global::<Inbox>();
    inbox.set_unread(123);
    inbox.set_rows(ModelRc::new(VecModel::from(vec![
        Notice {
            app: "Calendar".into(),
            count: 2,
            summary: "Review the weekly schedule with the design team".into(),
            body: "A reminder with a long description. ".repeat(10).into(),
            age: "12 min ago".into(),
            header: true,
            action: "View event".into(),
            ..Default::default()
        },
        Notice {
            app: "Calendar".into(),
            summary: "Travel".into(),
            age: "1 h ago".into(),
            ..Default::default()
        },
    ])));
    ui.show()?;
    let mut pixels = Vec::new();
    for palette in Palette::ALL {
        c.palette = palette;
        for light in [false, true] {
            c.light = light;
            c.apply_colors(ui.global::<crate::Theme>());
            for (history, shown, full) in [
                (false, true, false),
                (false, false, true),
                (true, true, false),
                (false, true, true),
            ] {
                ui.global::<TrayView>()
                    .set_rows(ModelRc::new(VecModel::from(if full {
                        (0..9)
                            .map(|id| crate::TrayRow {
                                key: id.to_string().into(),
                                initial: ["B", "M", "S", "D", "C", "P", "T", "F", "E"][id].into(),
                                title: format!("Application {id}").into(),
                                urgent: id == 3,
                                ..Default::default()
                            })
                            .collect::<Vec<_>>()
                    } else {
                        Vec::new()
                    })));
                ui.global::<TrayView>().set_shown(shown);
                inbox.set_open(history);
                let height = if shown && full { 592 } else { 536 };
                window.set_size(LogicalSize::new(400., height as f32));
                pixels.resize(400 * height, Rgb8Pixel::default());
                slint::platform::update_timers_and_animations();
                ui.window().request_redraw();
                window.draw_if_needed(|r| {
                    r.render(&mut pixels, 400);
                });
                assert!(pixels.windows(2).any(|p| p[0] != p[1]));
                if std::env::var_os("MICARAIL_TEST_SNAPSHOTS").is_some() {
                    let bytes = pixels
                        .iter()
                        .flat_map(|p| [p.r, p.g, p.b])
                        .collect::<Vec<_>>();
                    image::save_buffer(
                        format!(
                            "target/{palette:?}-{light}-{history}-{shown}{}.png",
                            if full && shown { "-overflow" } else { "" }
                        ),
                        &bytes,
                        400,
                        height as u32,
                        image::ColorType::Rgb8,
                    )?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn render_variants(
    name: &str,
    window: &slint::platform::software_renderer::MinimalSoftwareWindow,
    size: (usize, usize),
    mut configure: impl FnMut(&Config),
) -> crate::Result<()> {
    use slint::Rgb8Pixel;
    let mut c = if std::env::var_os("MICARAIL_TEST_FJORD").is_some() {
        Config::parse(&std::fs::read_to_string("fjord.toml")?)?
    } else {
        Config::parse(include_str!("../tests/fixtures/fjord.toml"))?
    };
    c.motion = false;
    let (width, height) = size;
    let mut pixels = vec![Rgb8Pixel::default(); width * height];
    let mut palettes = vec![
        Palette::Abyss,
        Palette::Catppuccin,
        Palette::Gruvbox,
        Palette::Dracula,
        Palette::Solarized,
        Palette::Everforest,
    ];
    if std::env::var_os("MICARAIL_TEST_ALL_PALETTES").is_some() {
        palettes = Palette::ALL.to_vec();
    } else if !palettes.contains(&c.palette) {
        palettes.push(c.palette);
    }
    for palette in palettes {
        c.palette = palette;
        for light in [false, true] {
            c.light = light;
            configure(&c);
            slint::platform::update_timers_and_animations();
            pixels.fill(Rgb8Pixel::default());
            window.draw_if_needed(|r| {
                r.render(&mut pixels, width);
            });
            assert!(
                pixels.windows(2).any(|p| p[0] != p[1]),
                "{name} {palette:?} {light}"
            );
            if std::env::var_os("MICARAIL_TEST_SNAPSHOTS").is_some() {
                let bytes = pixels
                    .iter()
                    .flat_map(|p| [p.r, p.g, p.b])
                    .collect::<Vec<_>>();
                image::save_buffer(
                    format!("target/{name}-{palette:?}-{light}.png"),
                    &bytes,
                    width as u32,
                    height as u32,
                    image::ColorType::Rgb8,
                )?;
            }
        }
    }
    Ok(())
}

#[test]
fn toast_wallpaper_contrast() -> crate::Result<()> {
    notice_wallpapers(false)
}

#[test]
fn history_wallpaper_contrast() -> crate::Result<()> {
    notice_wallpapers(true)
}

#[cfg(test)]
fn notice_wallpapers(history: bool) -> crate::Result<()> {
    use crate::{Controls, Inbox, Notice, Notices, Theme};
    use slint::{
        ComponentHandle, LogicalSize, ModelRc, VecModel,
        platform::software_renderer::PremultipliedRgbaColor,
    };
    fn luminance(channels: [u8; 3]) -> f64 {
        channels
            .into_iter()
            .zip([0.2126, 0.7152, 0.0722])
            .map(|(byte, w)| {
                let x = f64::from(byte) / 255.;
                w * if x <= 0.04045 {
                    x / 12.92
                } else {
                    ((x + 0.055) / 1.055).powf(2.4)
                }
            })
            .sum::<f64>()
            + 0.05
    }
    let window = crate::popup::test_window();
    let rows = ModelRc::new(VecModel::from(vec![Notice {
        app: "Calendar".into(),
        summary: "Review".into(),
        body: "Meeting".into(),
        header: true,
        count: 1,
        age: "1 min".into(),
        ..Default::default()
    }]));
    let controls;
    let toast;
    type Apply<'a> = Box<dyn Fn(&Config) + 'a>;
    let (ui, theme, width, height, apply): (_, _, _, _, Apply<'_>) = if history {
        controls = Controls::new()?;
        controls.global::<Inbox>().set_open(true);
        controls.global::<Inbox>().set_rows(rows);
        controls.show()?;
        (
            controls.window(),
            controls.global::<Theme>(),
            400,
            536,
            Box::new(|c| c.apply_colors(controls.global::<Theme>())),
        )
    } else {
        toast = Notices::new()?;
        toast.set_rows(rows);
        toast.show()?;
        (
            toast.window(),
            toast.global::<Theme>(),
            368,
            108,
            Box::new(|c| c.apply_colors(toast.global::<Theme>())),
        )
    };
    window.set_size(LogicalSize::new(width as f32, height as f32));
    let mut c = Config::parse(include_str!("../tests/fixtures/fjord.toml"))?;
    c.motion = false;
    let mut pixels = vec![PremultipliedRgbaColor::default(); width * height];
    let mut worst = [100_f64; 2];
    for palette in Palette::ALL {
        c.palette = palette;
        for light in [false, true] {
            c.light = light;
            for opacity in [50, 85, 98, 100] {
                c.menu_override = Some(opacity);
                apply(&c);
                ui.request_redraw();
                slint::platform::update_timers_and_animations();
                pixels.fill(Default::default());
                window.draw_if_needed(|r| {
                    r.render(&mut pixels, width);
                });
                // Sample clear areas of the actual sheet, quiet switch and message backgrounds.
                let samples = if history {
                    [(270, 90), (260, 155), (320, 215)]
                } else {
                    [(280, 18), (280, 48), (280, 72)]
                };
                for (x, y) in samples {
                    let p = pixels[y * width + x];
                    assert!(p.alpha > 0);
                    for (i, min) in worst.iter_mut().enumerate() {
                        let base = if i == 0 { 0 } else { 255 - p.alpha };
                        let bg =
                            luminance([p.red, p.green, p.blue].map(|v| v.saturating_add(base)));
                        for fg in [
                            theme.get_ink(),
                            theme.get_notice_muted(),
                            theme.get_notice_accent(),
                            theme.get_notice_danger(),
                        ] {
                            let text = luminance([fg.red(), fg.green(), fg.blue()]);
                            let ratio = bg.max(text) / bg.min(text);
                            *min = min.min(ratio);
                            assert!(
                                ratio >= 4.5,
                                "{palette:?} {light} {opacity} {x} {y} {ratio}"
                            );
                        }
                    }
                }
            }
        }
    }
    println!("history={history}, black/white {worst:?}");
    Ok(())
}
