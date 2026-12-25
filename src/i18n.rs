//! Shared message catalogue for Slint bindings and worker results.
//! Columns: message id, English, US English, German, Italian, French, Spanish, Russian.
use crate::clock::Locale;
use std::{collections::HashMap, sync::LazyLock};

const MESSAGES: &str = include_str!("messages.txt");
static CATALOG: LazyLock<HashMap<&str, Vec<&str>>> = LazyLock::new(|| {
    MESSAGES
        .lines()
        .filter_map(|line| {
            let (key, values) = line.split_once('|')?;
            Some((key, values.split('|').collect()))
        })
        .collect()
});

fn lookup(language: i32, key: &str) -> &str {
    CATALOG
        .get(key)
        .and_then(|row| row.get(language.saturating_sub(1) as usize))
        .copied()
        .unwrap_or(key)
}

fn events(language: i32, n: u32) -> &'static str {
    if language == Locale::Ru as i32 {
        match (n % 10, n % 100) {
            (1, 11) | (2..=4, 12..=14) => "{0} events",
            (1, _) => "{0} event",
            (2..=4, _) => "{0} events (few)",
            _ => "{0} events",
        }
    } else if n == 1 || (language == Locale::Fr as i32 && n == 0) {
        "{0} event"
    } else {
        "{0} events"
    }
}

pub fn format(language: i32, key: &str, a: &str, b: &str) -> String {
    let key = if key == "{0} events" {
        events(language, a.parse().unwrap_or_default())
    } else {
        key
    };
    let template = lookup(language, key);
    // Never interpret braces inside a window title, SSID or other user value.
    let mut result = String::new();
    let mut tail = template;
    while let Some((head, rest)) = tail.split_once('{') {
        result.push_str(head);
        if let Some(after) = rest.strip_prefix("0}") {
            result.push_str(a);
            tail = after;
        } else if let Some(after) = rest.strip_prefix("1}") {
            result.push_str(b);
            tail = after;
        } else {
            result.push('{');
            tail = rest;
        }
    }
    result.push_str(tail);
    result
}

pub fn status(language: i32, key: &str) -> String {
    if let Some(why) = key.strip_prefix("Invalid [proxies] section: ") {
        return format(
            language,
            "Invalid [proxies] section: {0}",
            lookup(language, why),
            "",
        );
    }
    if let Some(line) = key
        .strip_prefix("Invalid configuration at line ")
        .and_then(|s| s.split_once('.'))
        .map(|(line, _)| line)
        && line.parse::<usize>().is_ok()
    {
        return format(
            language,
            "Invalid configuration at line {0}. Check field names and types. Enter passwords in Settings",
            line,
            "",
        );
    }
    for (prefix, template) in [
        ("Saved ", "Saved {0}"),
        (
            "Stream ended early. Saved ",
            "Stream ended early. Saved {0}",
        ),
    ] {
        if let Some(name) = key.strip_prefix(prefix)
            && name.starts_with("MicaRail-")
        {
            return format(language, template, name, "");
        }
    }
    if let Some(name) = key.strip_prefix("Connected to ") {
        return format(language, "Connected to {0}", name, "");
    }
    if let Some((count, total)) = key.split_once(" connected   ·   ") {
        return format(
            language,
            "Connected: {0} / {1}",
            count,
            total.trim_end_matches(" devices"),
        );
    }
    if let Some((state, level)) = key.split_once("   ·   Battery ") {
        return format(
            language,
            "{0} · Battery {1}",
            lookup(language, state),
            level,
        );
    }
    if key.contains("   ·   ") {
        return key
            .split("   ·   ")
            .map(|part| lookup(language, part))
            .collect::<Vec<_>>()
            .join("   ·   ");
    }
    lookup(language, key).to_owned()
}

pub fn bind(theme: &crate::Theme<'_>, locale: Locale) {
    if theme.get_language() == 0 {
        theme.on_longest_word(|label| {
            label
                .split_whitespace()
                .max_by_key(|word| word.chars().count())
                .unwrap_or_default()
                .into()
        });
        theme.on_translate(|language, key, a, b| {
            if a.is_empty() && b.is_empty() {
                status(language, &key).into()
            } else {
                format(language, &key, &a, &b).into()
            }
        });
    }
    theme.set_language(locale as i32);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_translation_preserves_parameters() {
        assert_eq!(CATALOG.len(), MESSAGES.lines().count());
        for (key, row) in CATALOG.iter() {
            assert_eq!(row.len(), 7, "{key}");
            for text in row {
                assert!(!text.trim().is_empty(), "{key}");
                for slot in ["{0}", "{1}"] {
                    assert_eq!(
                        key.matches(slot).count(),
                        text.matches(slot).count(),
                        "{key} / {text}"
                    );
                }
            }
        }
    }
    #[test]
    fn changing_language_keeps_the_same_view() -> crate::Result<()> {
        use slint::ComponentHandle;
        let _window = crate::popup::test_window();
        let ui = crate::Controls::new()?;
        let theme = ui.global::<crate::Theme>();
        for (locale, title) in [
            (Locale::En, "Settings"),
            (Locale::Us, "Settings"),
            (Locale::De, "Einstellungen"),
            (Locale::It, "Impostazioni"),
            (Locale::Fr, "Réglages"),
            (Locale::Es, "Ajustes"),
            (Locale::Ru, "Настройки"),
        ] {
            bind(&theme, locale);
            assert_eq!(theme.invoke_t("Settings".into()), title);
        }
        Ok(())
    }

    #[test]
    fn slint_message_ids_are_registered() -> crate::Result<()> {
        for entry in std::fs::read_dir("ui")? {
            let path = entry?.path();
            if path.extension().is_none_or(|x| x != "slint") {
                continue;
            }
            let source = std::fs::read_to_string(path)?;
            for call in ["Theme.t(\"", "Theme.f(\"", "Theme.pair(\""] {
                for tail in source.split(call).skip(1) {
                    let key = tail.split('"').next().unwrap_or_default();
                    assert!(CATALOG.contains_key(key), "Missing {key}");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn regional_variants_and_russian_numbers() {
        assert_eq!(lookup(1, "Favorites"), "Favourites");
        assert_eq!(lookup(2, "Favorites"), "Favorites");
        for (n, result) in [
            (1, "1 событие"),
            (2, "2 события"),
            (11, "11 событий"),
            (14, "14 событий"),
            (21, "21 событие"),
            (102, "102 события"),
        ] {
            assert_eq!(format(7, "{0} events", &n.to_string(), ""), result);
        }
        assert_eq!(format(7, "Close {0}", "{1}", "X"), "Закрыть {1}");
    }
}
