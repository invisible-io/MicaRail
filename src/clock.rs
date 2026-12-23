//! Date names and clock conventions shared by the panel, calendar and forecast.
use chrono::{Datelike, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    #[default]
    Auto,
    En,
    #[serde(rename = "en-US", alias = "en_US")]
    Us,
    #[serde(alias = "de_DE", alias = "de-DE")]
    De,
    #[serde(alias = "it_IT", alias = "it-IT")]
    It,
    #[serde(alias = "fr_FR", alias = "fr-FR")]
    Fr,
    #[serde(alias = "es_ES", alias = "es-ES")]
    Es,
    #[serde(alias = "ru_RU", alias = "ru-RU")]
    Ru,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub locale: Locale,
    pub twelve: bool,
    pub seconds: bool,
}

impl crate::Config {
    pub fn clock(&self) -> Clock {
        let locale = if self.locale == Locale::Auto {
            ["LC_TIME", "LANG"]
                .into_iter()
                .filter_map(|key| std::env::var(key).ok())
                .find(|s| !s.is_empty())
                .map_or(Locale::En, |s| Locale::detect(&s))
        } else {
            self.locale
        };
        Clock {
            locale,
            twelve: self.twelve_hour.unwrap_or(locale == Locale::Us),
            seconds: self.show_seconds,
        }
    }
}

impl Clock {
    pub fn time(self, t: NaiveTime) -> String {
        t.format(match (self.twelve, self.seconds) {
            (false, false) => "%H:%M",
            (false, true) => "%H:%M:%S",
            (true, false) => "%-I:%M %p",
            (true, true) => "%-I:%M:%S %p",
        })
        .to_string()
    }
}

impl Locale {
    fn detect(code: &str) -> Self {
        let name = code
            .split(['.', '@'])
            .next()
            .unwrap_or_default()
            .replace('-', "_")
            .to_ascii_lowercase();
        if name == "en_us" {
            return Self::Us;
        }
        match name.split('_').next().unwrap_or_default() {
            "de" => Self::De,
            "it" => Self::It,
            "fr" => Self::Fr,
            "es" => Self::Es,
            "ru" => Self::Ru,
            _ => Self::En,
        }
    }

    pub fn week(self) -> &'static str {
        match self {
            Self::De => "Woche",
            Self::It => "Settimana",
            Self::Fr => "Semaine",
            Self::Es => "Semana",
            Self::Ru => "Неделя",
            _ => "Week",
        }
    }

    pub fn grid(self) -> [&'static str; 7] {
        match self {
            Self::De => ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
            Self::It => ["Lu", "Ma", "Me", "Gi", "Ve", "Sa", "Do"],
            Self::Fr => ["Lu", "Ma", "Me", "Je", "Ve", "Sa", "Di"],
            Self::Es => ["Lu", "Ma", "Mi", "Ju", "Vi", "Sá", "Do"],
            Self::Ru => ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"],
            _ => ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
        }
    }

    pub fn weekday(self, d: NaiveDate, short: bool) -> String {
        if matches!(self, Self::En | Self::Us | Self::Auto) {
            return d.format(if short { "%a" } else { "%A" }).to_string();
        }
        let i = d.weekday().num_days_from_monday() as usize;
        if short {
            return self.grid()[i].into();
        }
        let weekdays = match self {
            Self::De => [
                "Montag",
                "Dienstag",
                "Mittwoch",
                "Donnerstag",
                "Freitag",
                "Samstag",
                "Sonntag",
            ],
            Self::It => [
                "lunedì",
                "martedì",
                "mercoledì",
                "giovedì",
                "venerdì",
                "sabato",
                "domenica",
            ],
            Self::Fr => [
                "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
            ],
            Self::Es => [
                "lunes",
                "martes",
                "miércoles",
                "jueves",
                "viernes",
                "sábado",
                "domingo",
            ],
            Self::Ru => [
                "понедельник",
                "вторник",
                "среда",
                "четверг",
                "пятница",
                "суббота",
                "воскресенье",
            ],
            _ => return d.format("%A").to_string(),
        };
        weekdays[i].into()
    }

    fn month_name(self, d: NaiveDate, short: bool) -> String {
        let names = if short {
            match self {
                Self::De => [
                    "Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov",
                    "Dez",
                ],
                Self::It => [
                    "gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov",
                    "dic",
                ],
                Self::Fr => [
                    "jan", "fév", "mar", "avr", "mai", "jun", "jul", "aoû", "sep", "oct", "nov",
                    "déc",
                ],
                Self::Es => [
                    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov",
                    "dic",
                ],
                Self::Ru => [
                    "янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя",
                    "дек",
                ],
                _ => return d.format("%b").to_string(),
            }
        } else {
            match self {
                Self::De => [
                    "Januar",
                    "Februar",
                    "März",
                    "April",
                    "Mai",
                    "Juni",
                    "Juli",
                    "August",
                    "September",
                    "Oktober",
                    "November",
                    "Dezember",
                ],
                Self::It => [
                    "gennaio",
                    "febbraio",
                    "marzo",
                    "aprile",
                    "maggio",
                    "giugno",
                    "luglio",
                    "agosto",
                    "settembre",
                    "ottobre",
                    "novembre",
                    "dicembre",
                ],
                Self::Fr => [
                    "janvier",
                    "février",
                    "mars",
                    "avril",
                    "mai",
                    "juin",
                    "juillet",
                    "août",
                    "septembre",
                    "octobre",
                    "novembre",
                    "décembre",
                ],
                Self::Es => [
                    "enero",
                    "febrero",
                    "marzo",
                    "abril",
                    "mayo",
                    "junio",
                    "julio",
                    "agosto",
                    "septiembre",
                    "octubre",
                    "noviembre",
                    "diciembre",
                ],
                Self::Ru => [
                    "Январь",
                    "Февраль",
                    "Март",
                    "Апрель",
                    "Май",
                    "Июнь",
                    "Июль",
                    "Август",
                    "Сентябрь",
                    "Октябрь",
                    "Ноябрь",
                    "Декабрь",
                ],
                _ => return d.format("%B").to_string(),
            }
        };
        names[d.month0() as usize].into()
    }

    pub fn month(self, d: NaiveDate) -> String {
        format!("{} {}", self.month_name(d, false), d.year())
    }

    pub fn stamp(self, d: NaiveDate, short: bool) -> String {
        let month = self.month_name(d, short);
        let day = d.day();
        match self {
            Self::Ru if !short => {
                let names = [
                    "января",
                    "февраля",
                    "марта",
                    "апреля",
                    "мая",
                    "июня",
                    "июля",
                    "августа",
                    "сентября",
                    "октября",
                    "ноября",
                    "декабря",
                ];
                format!("{day} {}", names[d.month0() as usize])
            }
            Self::Us => format!("{month} {day}"),
            Self::De => format!("{day}. {month}"),
            Self::Es if !short => format!("{day} de {month}"),
            Self::Fr if !short && day == 1 => format!("1er {month}"),
            _ => format!("{day} {month}"),
        }
    }

    pub fn date(self, d: NaiveDate, short: bool) -> String {
        format!("{}, {}", self.weekday(d, short), self.stamp(d, short))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regional_dates_and_midnight() {
        let sunday = NaiveDate::from_ymd_opt(2026, 9, 27).unwrap();
        assert_eq!(
            Locale::detect("de_DE.UTF-8").date(sunday, false),
            "Sonntag, 27. September"
        );
        assert_eq!(Locale::It.date(sunday, false), "domenica, 27 settembre");
        assert_eq!(Locale::Fr.date(sunday, false), "dimanche, 27 septembre");
        assert_eq!(Locale::Es.date(sunday, false), "domingo, 27 de septiembre");
        assert_eq!(
            Locale::detect("ru_RU.UTF-8").date(sunday, false),
            "воскресенье, 27 сентября"
        );
        assert_eq!(Locale::Ru.month(sunday), "Сентябрь 2026");
        assert_eq!(Locale::detect("en-US").date(sunday, true), "Sun, Sep 27");
        assert_eq!(Locale::detect("unknown"), Locale::En);
        let mut c = crate::Config::parse(crate::config::MINIMAL).unwrap();
        c.locale = Locale::Us;
        c.twelve_hour = None;
        c.show_seconds = true;
        assert_eq!(c.clock().time(NaiveTime::MIN), "12:00:00 AM");
        c.twelve_hour = Some(false);
        assert_eq!(c.clock().time(NaiveTime::MIN), "00:00:00");
    }
}
