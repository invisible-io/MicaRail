use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Widget {
    Workspaces,
    Clock,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Palette {
    Amber,
    Lavender,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub left: Vec<Widget>,
    pub center: Vec<Widget>,
    pub right: Vec<Widget>,
    pub height: i32,
    pub radius: i32,
    pub margin: i32,
    pub padding: i32,
    pub gap: i32,
    pub font: String,
    pub font_size: i32,
    pub palette: Palette,
    pub motion: bool,
}

impl Config {
    pub fn parse(source: &str) -> Result<Self, String> {
        let c: Self = toml::from_str(source).map_err(|e| e.to_string())?;
        if !(30..=96).contains(&c.height)
            || !(0..=c.height / 2).contains(&c.radius)
            || [c.padding, c.margin, c.gap]
                .iter()
                .any(|n| !(0..=64).contains(n))
            || c.font.trim().is_empty()
            || !(10..=24.min(c.height - 18)).contains(&c.font_size)
        {
            return Err("Invalid panel dimensions or font (see README)".into());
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
        Ok(c)
    }

    pub fn enabled(&self, widget: Widget) -> bool {
        [&self.left, &self.center, &self.right]
            .iter()
            .any(|zone| zone.contains(&widget))
    }
}

pub const DEFAULT: &str = include_str!("../config.toml");

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_and_disabled_widgets() {
        let c = Config::parse(&DEFAULT.replace("[\"clock\"]", "[]")).unwrap();
        assert!(!c.enabled(Widget::Clock));
        assert!(c.enabled(Widget::Workspaces));
        let c = Config::parse(&DEFAULT.replace("[\"workspaces\"]", "[]")).unwrap();
        assert!(!c.enabled(Widget::Workspaces));
        assert!(c.enabled(Widget::Clock));
        let c = Config::parse(
            &DEFAULT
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
            DEFAULT.replace("amber", "blue"),
            DEFAULT.replace("40", "0"),
            DEFAULT.replace("clock", "workspaces"),
            DEFAULT.replace("clock", "unknown"),
            format!("{DEFAULT}\nextra = true"),
        ] {
            assert!(Config::parse(&bad).is_err());
        }
    }
}
