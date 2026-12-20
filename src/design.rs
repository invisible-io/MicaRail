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
}

impl Palette {
    pub const ALL: [Self; 12] = [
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
    ];

    // Background and accent in sRGB. Light variants need a darker accent for text.
    pub fn colors(self, light: bool) -> (u32, u32) {
        let (dark, day) = match self {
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
}

impl Look {
    pub const ALL: [Self; 14] = [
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
        c.scenic = self == Self::Vista;
        c.calendar_landscape =
            matches!(self, Self::Vista | Self::Cove | Self::Fjord | Self::Boreal);
        c.gauges = self == Self::Vista;
        c.height = c.height.max(c.font_size + 18);
    }

    pub fn matches(self, c: &Config) -> bool {
        let mut candidate = c.clone();
        self.apply(&mut candidate);
        candidate == *c
    }
}

impl Config {
    pub fn apply_colors(&self, theme: crate::Theme<'_>) {
        let (base, accent) = self.palette.colors(self.light);
        crate::surface::bind(&theme);
        theme.set_simulated(crate::SIMULATION.get().copied().unwrap_or(false));
        theme.set_sheet_alpha(self.menu_alpha() as f32 / 100.);
        theme.set_light(self.light);
        theme.set_body(self.font.as_str().into());
        theme.set_heading(self.heading_font.as_deref().unwrap_or(&self.font).into());
        theme.set_glass(self.treatment == Treatment::Glass);
        theme.set_scenic(self.scenic);
        theme.set_gauges(self.gauges);
        theme.set_motion(self.motion);
        theme.set_icon_size(self.icon_size as f32);
        theme.set_bold_icons(self.bold_icons);
        theme.set_icon_tint(self.icon_tint as i32);
        theme.set_surface(slint::Color::from_argb_encoded(0xff000000 | base));
        theme.set_accent(slint::Color::from_argb_encoded(0xff000000 | accent));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT;

    #[test]
    fn fjord_profile_opens_the_dock_without_location_requests() {
        let c = Config::parse(include_str!("../tests/fixtures/fjord.toml")).unwrap();
        assert!(Look::Fjord.matches(&c));
        assert!(c.dock && c.dock_zoom && c.dock_edge.is_none());
        assert!(c.weather_city.is_empty());
    }

    #[test]
    fn cove_profile_matches_the_gallery_and_enables_weather() {
        let c = Config::parse(include_str!("../tests/fixtures/cove.toml")).unwrap();
        assert!(Look::Cove.matches(&c));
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
            assert!(look.matches(&c));
            assert_eq!(c.right, base.right);
            assert_eq!(c.output, base.output);
            assert_eq!(c.font_size, 22);
            assert!(!c.motion);
            assert_eq!(Config::parse(&toml::to_string(&c).unwrap()).unwrap(), c);
        }
    }

    #[test]
    fn accent_text_has_contrast_on_opaque_surfaces() {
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
                let a = luminance(bg) + 0.05;
                let b = luminance(accent) + 0.05;
                assert!(a.max(b) / a.min(b) >= 4.5, "{palette:?}, light={light}");
            }
        }
    }
}
