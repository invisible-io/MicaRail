//! On-demand city lookup and forecasts. No IP location or automatic city selection.
use crate::config::{Config, TemperatureUnit};
use crate::{App, Calendar, Forecast, ForecastDay, Rail, Result, with_app};
use serde::Deserialize;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{process::Command, time::Duration};

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    results: Vec<Place>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, serde::Serialize)]
pub struct Place {
    #[serde(default)]
    admin1: String,
    #[serde(default)]
    timezone: String,
    name: String,
    #[serde(default)]
    country_code: String,
    latitude: f64,
    longitude: f64,
}

#[derive(Deserialize)]
struct Report {
    timezone: String,
    current: Current,
    daily: Daily,
    hourly: Option<Hourly>,
}

#[derive(Deserialize)]
struct Current {
    time: String,
    temperature_2m: f32,
    apparent_temperature: Option<f32>,
    relative_humidity_2m: Option<u8>,
    wind_speed_10m: Option<f32>,
    weather_code: u8,
}

#[derive(Deserialize)]
struct Hourly {
    time: Vec<String>,
    temperature_2m: Vec<Option<f32>>,
}

impl Report {
    fn next_hours(&self, twelve: bool, unit: TemperatureUnit) -> Vec<slint::SharedString> {
        let Some(hours) = &self.hourly else {
            return Vec::new();
        };
        hours
            .time
            .iter()
            .zip(&hours.temperature_2m)
            .filter(|(time, _)| **time > self.current.time)
            .take(6)
            .filter_map(|(time, temp)| {
                let stamp = chrono::NaiveDateTime::parse_from_str(time, "%Y-%m-%dT%H:%M").ok()?;
                Some(
                    format!(
                        "{}\n{}°",
                        stamp.format(if twelve { "%-I %p" } else { "%H:%M" }),
                        unit.degrees((*temp)?)
                    )
                    .into(),
                )
            })
            .collect()
    }
    fn details(&self, language: i32, unit: TemperatureUnit) -> String {
        let c = &self.current;
        [
            c.apparent_temperature.map(|v| {
                crate::i18n::format(
                    language,
                    "Feels like {0}°",
                    &unit.degrees(v).to_string(),
                    "",
                )
            }),
            c.relative_humidity_2m
                .filter(|v| *v <= 100)
                .map(|v| crate::i18n::format(language, "Humidity {0}%", &v.to_string(), "")),
            c.wind_speed_10m
                .map(|v| crate::i18n::format(language, "Wind {0} km/h", &format!("{v:.0}"), "")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("   ·   ")
    }
}

#[derive(Deserialize)]
struct Daily {
    time: [chrono::NaiveDate; 3],
    weather_code: [u8; 3],
    temperature_2m_max: [f32; 3],
    temperature_2m_min: [f32; 3],
}

fn request<T: serde::de::DeserializeOwned>(url: &str, city: Option<&str>) -> Result<T> {
    let mut curl = Command::new("curl");
    curl.args(["-q", "-fsS", "--max-time", "10", "--max-filesize", "262144"]);
    if let Some(city) = city {
        curl.args(["--get", "--data-urlencode", &format!("name={city}")]);
    }
    let output = curl.arg(url).output()?;
    if !output.status.success() {
        if output.status.code() == Some(28) {
            return Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into());
        }
        return Err("Weather service unavailable".into());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

impl Place {
    pub fn name_matches(&self, name: &str) -> bool {
        self.name == name.trim()
    }
    pub fn valid(&self) -> bool {
        (-90.0..=90.0).contains(&self.latitude)
            && (-180.0..=180.0).contains(&self.longitude)
            && !self.name.trim().is_empty()
            && self.name.chars().count() <= 80
    }
    fn label(&self) -> String {
        format!("{}  {}", self.name, self.country_code)
    }
    fn choice(&self) -> String {
        format!(
            "{}  {}   {:.3}°, {:.3}°",
            self.label(),
            self.admin1,
            self.latitude,
            self.longitude
        )
    }
}

fn search(city: &str) -> Result<Vec<Place>> {
    if city.trim().is_empty() {
        return Ok(vec![]);
    }
    let language = if city.chars().any(|c| matches!(c, '\u{3040}'..='\u{30ff}')) {
        "ja"
    } else if city.chars().any(|c| matches!(c, '\u{ac00}'..='\u{d7af}')) {
        "ko"
    } else if city.chars().any(|c| matches!(c, '\u{4e00}'..='\u{9fff}')) {
        "zh"
    } else if city.chars().any(|c| matches!(c, '\u{0600}'..='\u{06ff}')) {
        "ar"
    } else if city.chars().any(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё')) {
        "ru"
    } else {
        "en"
    };
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count=5&language={language}");
    let search: Search = request(&url, Some(city))?;
    Ok(search
        .results
        .into_iter()
        .filter(Place::valid)
        .take(5)
        .collect())
}

fn forecast(place: Place) -> Result<(String, Report)> {
    let report: Report = request(
        &format!(
            "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,weather_code,apparent_temperature,relative_humidity_2m,wind_speed_10m&hourly=temperature_2m&wind_speed_unit=kmh&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=3",
            place.latitude, place.longitude
        ),
        None,
    )?;
    Ok((place.label(), report))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Offline,
    Timeout,
}
impl Failure {
    fn from_error(error: Box<dyn std::error::Error>) -> Self {
        if error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::TimedOut)
        {
            Self::Timeout
        } else {
            Self::Offline
        }
    }
}
enum Reply {
    Candidates(Vec<Place>),
    Weather(String, Report),
}

fn lookup(city: &str, place: Option<Place>, choosing: bool) -> Result<Reply> {
    let place = if let Some(place) = place.filter(|p| p.name == city) {
        place
    } else {
        let places = search(city)?;
        if choosing || places.is_empty() {
            return Ok(Reply::Candidates(places));
        }
        places.into_iter().next().ok_or("City not found")?
    };
    let (label, report) = forecast(place)?;
    Ok(Reply::Weather(label, report))
}

fn condition(code: u8) -> (i32, &'static str) {
    match code {
        0 => (1, "Clear"),
        1 => (1, "Mostly clear"),
        2 => (0, "Partly cloudy"),
        3 => (0, "Overcast"),
        45 | 48 => (0, "Fog"),
        51..=57 => (2, "Drizzle"),
        61..=67 | 80..=82 => (2, "Rain"),
        71..=77 | 85..=86 => (3, "Snow"),
        95..=99 => (2, "Thunderstorms"),
        _ => (0, "Unknown"),
    }
}

#[derive(Default)]
pub struct State {
    generation: u64,
    retry: slint::Timer,
    failures: u32,
    candidates: Vec<Place>,
    choosing: bool,
    stale: bool,
    data: Option<(String, Report)>,
    message: &'static str,
    busy: bool,
    pub pending_unit: Option<TemperatureUnit>,
}

impl State {
    pub fn clear(&mut self) {
        self.generation += 1;
        self.retry.stop();
        self.failures = 0;
        self.candidates.clear();
        self.stale = false;
        self.busy = false;
        self.choosing = false;
        self.data = None;
    }
    pub fn panel(&self, panel: &crate::Panel, unit: TemperatureUnit) {
        let rail = panel.global::<Rail>();
        rail.set_fahrenheit(unit == TemperatureUnit::Fahrenheit);
        rail.set_stale(self.stale);
        if let Some((_, report)) = &self.data {
            rail.set_condition(condition(report.current.weather_code).0);
            rail.set_temperature(
                format!("{}°", unit.degrees(report.current.temperature_2m)).into(),
            );
        } else {
            rail.set_temperature("".into());
            rail.set_condition(0);
        }
    }

    pub fn render(&self, window: &Calendar, config: &Config) {
        let view = window.global::<Forecast>();
        view.set_busy(self.busy);
        view.set_stale(self.stale);
        view.set_candidate(0);
        view.set_places(ModelRc::new(VecModel::from(
            self.candidates
                .iter()
                .map(|p| slint::SharedString::from(p.choice()))
                .collect::<Vec<_>>(),
        )));
        view.set_status(self.message.into());
        view.set_ready(self.data.is_some());
        view.set_saving_unit(self.pending_unit.is_some());
        self.render_report(window, config);
    }

    fn render_report(&self, window: &Calendar, config: &Config) {
        let view = window.global::<Forecast>();
        let clock = config.clock();
        let unit = config.temperature_unit;
        view.set_fahrenheit(unit == TemperatureUnit::Fahrenheit);
        if let Some((name, report)) = &self.data {
            let (icon, summary) = condition(report.current.weather_code);
            let updated =
                chrono::NaiveDateTime::parse_from_str(&report.current.time, "%Y-%m-%dT%H:%M")
                    .map(|stamp| {
                        format!(
                            "{}  {}  {}",
                            clock.locale.stamp(stamp.date(), true),
                            stamp.format(if clock.twelve { "%-I:%M %p" } else { "%H:%M" }),
                            report.timezone
                        )
                    })
                    .unwrap_or_else(|_| report.current.time.clone());
            view.set_updated(updated.into());
            view.set_details(report.details(clock.locale as i32, unit).into());
            view.set_hours(ModelRc::new(VecModel::from(
                report.next_hours(clock.twelve, unit),
            )));
            view.set_location(name.as_str().into());
            view.set_condition(icon);
            view.set_summary(summary.into());
            view.set_degrees(format!("{}°", unit.degrees(report.current.temperature_2m)).into());
            let days = &report.daily;
            let low = days
                .temperature_2m_min
                .iter()
                .copied()
                .fold(f32::INFINITY, f32::min);
            let high = days
                .temperature_2m_max
                .iter()
                .copied()
                .fold(f32::NEG_INFINITY, f32::max);
            let position = |value: f32| ((value - low) / (high - low).max(1.)).clamp(0., 1.);
            let model = (0..3)
                .map(|i| {
                    let (icon, text) = condition(days.weather_code[i]);
                    ForecastDay {
                        start: position(days.temperature_2m_min[i]),
                        end: position(days.temperature_2m_max[i]),
                        label: clock.locale.weekday(days.time[i], true).into(),
                        icon,
                        description: text.into(),
                        high: format!("{}°", unit.degrees(days.temperature_2m_max[i])).into(),
                        low: format!("{}°", unit.degrees(days.temperature_2m_min[i])).into(),
                    }
                })
                .collect::<Vec<_>>();
            view.set_days(ModelRc::new(VecModel::from(model)));
        }
    }
}

fn publish(app: &App) {
    let config = app
        .dialog
        .as_ref()
        .map_or(&app.prefs.config, |dialog| &dialog.draft);
    app.weather
        .panel(app.preview.panel(), config.temperature_unit);
    if let Some(popup) = &app.calendar {
        popup
            .window
            .global::<Forecast>()
            .set_city(app.prefs.config.weather_city.as_str().into());
        popup
            .window
            .global::<Forecast>()
            .set_saved_count(app.prefs.config.saved_cities.len() as i32);
        app.weather.render(&popup.window, &app.prefs.config);
    }
}

pub fn change_unit(fahrenheit: bool) {
    with_app(|app| {
        let unit = if fahrenheit {
            TemperatureUnit::Fahrenheit
        } else {
            TemperatureUnit::Celsius
        };
        if app.weather.pending_unit.is_some() || app.prefs.config.temperature_unit == unit {
            return Ok(());
        }
        app.writes.submit(
            &app.prefs,
            move |prefs, file| prefs.save_field(file, |config| config.temperature_unit = unit),
            move |app, saved| {
                app.weather.pending_unit = None;
                if saved {
                    app.prefs.config.temperature_unit = unit;
                    if app.dialog.is_none() {
                        app.weather.panel(app.preview.panel(), unit);
                    }
                }
                if let Some(popup) = &app.calendar {
                    let view = popup.window.global::<Forecast>();
                    view.set_saving_unit(false);
                    if saved {
                        view.set_status(app.weather.message.into());
                        app.weather.render_report(&popup.window, &app.prefs.config);
                    } else {
                        view.set_status(
                            "Could not save temperature unit. Check the profile.".into(),
                        );
                    }
                }
                Ok(())
            },
        )?;
        app.weather.pending_unit = Some(unit);
        if let Some(popup) = &app.calendar {
            popup.window.global::<Forecast>().set_saving_unit(true);
        }
        Ok(())
    });
}

fn select(app: &mut App, city: String, place: Option<Place>) -> Result<()> {
    app.weather.generation += 1;
    let generation = app.weather.generation;
    app.writes.submit(
        &app.prefs,
        move |prefs, path| prefs.save_city(path, city, place),
        move |app, saved| {
            if generation != app.weather.generation {
                return Ok(());
            }
            if !saved {
                app.weather.busy = false;
                app.weather.message = "Could not save city. Check the profile.";
                publish(app);
                return Ok(());
            }
            app.weather.clear();
            refresh(app)
        },
    )?;
    app.weather.busy = true;
    app.weather.choosing = false;
    app.weather.message = "Saving city…";
    publish(app);
    Ok(())
}

pub fn saved() {
    with_app(|app| {
        let state = &mut app.weather;
        state.generation += 1;
        state.choosing = true;
        state.busy = false;
        state.candidates.clone_from(&app.prefs.config.saved_cities);
        state.message = "Choose a saved city";
        publish(app);
        Ok(())
    });
}

pub fn choose(index: i32) {
    with_app(|app| {
        if let Some(place) = app.weather.candidates.get(index as usize).cloned() {
            return select(app, place.name.clone(), Some(place));
        }
        Ok(())
    });
}

pub fn cancel_search() {
    with_app(|app| {
        if app.weather.choosing {
            let state = &mut app.weather;
            state.generation += 1;
            state.choosing = false;
            state.busy = false;
            state.candidates.clear();
            // The search superseded any in-flight refresh or pending retry.
            if (state.stale || state.data.is_none())
                && !app.prefs.config.weather_city.trim().is_empty()
            {
                return refresh(app);
            }
            state.message = "";
            publish(app);
        }
        Ok(())
    });
}

pub fn set_city(input: slint::SharedString) {
    with_app(|app| {
        let city = input.trim().to_owned();
        if city.chars().count() > 80 || city.chars().any(char::is_control) {
            app.weather.message = "Enter a city name up to 80 characters.";
            publish(app);
            return Ok(());
        }
        if city.is_empty() || app.options.demo {
            return select(app, city, None);
        }
        start(app, city, true)
    });
}

impl State {
    // At login the compositor can start before DNS or a network route is ready.
    fn retry_delay(&self) -> Option<Duration> {
        if self.choosing || self.busy {
            return None;
        }
        Some(Duration::from_secs(match self.failures {
            0 => return None,
            1 => 3,
            2 => 10,
            3 => 30,
            4 => 60,
            5 => 120,
            _ => 300,
        }))
    }

    fn schedule_retry(&self) {
        if let Some(delay) = self.retry_delay() {
            let generation = self.generation;
            self.retry
                .start(slint::TimerMode::SingleShot, delay, move || {
                    with_app(|app| {
                        if app.weather.generation == generation {
                            return periodic(app);
                        }
                        Ok(())
                    });
                });
        }
    }

    fn complete(
        &mut self,
        generation: u64,
        result: std::result::Result<Reply, Failure>,
        choosing: bool,
    ) {
        if self.generation != generation {
            return;
        }
        self.busy = false;
        if !choosing {
            if result.is_err() {
                self.failures = self.failures.saturating_add(1);
            } else {
                self.failures = 0;
            }
        }
        self.message = match result {
            Ok(Reply::Candidates(places)) if places.is_empty() => {
                "City not found. Try a nearby town."
            }
            Ok(Reply::Candidates(places)) => {
                self.candidates = places;
                "Choose a location to save it."
            }
            Ok(Reply::Weather(label, report)) => {
                self.data = Some((label, report));
                self.stale = false;
                ""
            }
            Err(_) if !choosing && self.data.is_some() => {
                self.stale = true;
                "Offline · showing previous forecast"
            }
            Err(Failure::Timeout) => "Timed out. Try again.",
            Err(Failure::Offline) => "Unavailable. Check your connection and curl.",
        };
    }
}

pub fn periodic(app: &mut App) -> Result<()> {
    if app.weather.busy
        || (app
            .calendar
            .as_ref()
            .is_some_and(|p| p.window.get_weather())
            && !app.weather.candidates.is_empty())
    {
        return Ok(());
    }
    refresh(app)
}

pub fn refresh(app: &mut App) -> Result<()> {
    start(app, app.prefs.config.weather_city.trim().to_owned(), false)
}

fn start(app: &mut App, city: String, choosing: bool) -> Result<()> {
    let state = &mut app.weather;
    state.retry.stop();
    state.generation += 1;
    state.choosing = choosing;
    let generation = state.generation;
    state.candidates.clear();
    state.busy = false;
    state.message = "";
    if city.is_empty() {
        state.clear();
    } else if app.options.demo {
        state.message = "Demo forecast";
        state.data = Some((
            city,
            Report {
                timezone: "".into(),
                current: Current {
                    time: "Simulation".into(),
                    temperature_2m: 18.,
                    apparent_temperature: None,
                    wind_speed_10m: None,
                    relative_humidity_2m: None,
                    weather_code: 2,
                },
                hourly: None,
                daily: Daily {
                    time: std::array::from_fn(|i| {
                        chrono::Local::now().date_naive() + chrono::Duration::days(i as i64)
                    }),
                    weather_code: [2, 0, 61],
                    temperature_2m_max: [20., 23., 16.],
                    temperature_2m_min: [12., 14., 9.],
                },
            },
        ));
    } else {
        let place = if choosing {
            None
        } else {
            app.prefs.config.weather_place.clone()
        };
        state.message = if choosing {
            "Searching cities…"
        } else {
            "Updating forecast…"
        };
        state.busy = true;
        let worker = std::thread::Builder::new()
            .name("weather".into())
            .spawn(move || {
                let result = lookup(&city, place, choosing).map_err(Failure::from_error);
                let _ = slint::invoke_from_event_loop(move || {
                    with_app(|app| {
                        if app.weather.generation != generation {
                            return Ok(());
                        }
                        app.weather.complete(generation, result, choosing);
                        app.weather.schedule_retry();
                        publish(app);
                        Ok(())
                    })
                });
            });
        if worker.is_err() {
            state.complete(generation, Err(Failure::Offline), choosing);
            state.message = "Could not start weather updates.";
            state.schedule_retry();
        }
    }
    publish(app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = r#"{"timezone":"UTC","current":{"time":"2026-03-01T10:00","temperature_2m":-1.6,"weather_code":71},"daily":{"time":["2026-03-01","2026-03-02","2026-03-03"],"weather_code":[71,0,61],"temperature_2m_max":[2,4,7],"temperature_2m_min":[-2,-1,1]}}"#;
    #[test]
    fn switching_units_converts_cached_forecasts_without_rounding_first() {
        use slint::Model;
        let _window = crate::popup::test_window();
        let calendar = Calendar::new().unwrap();
        let mut config = Config::parse(crate::config::DEFAULT).unwrap();
        config.locale = crate::clock::Locale::En;
        let mut report: Report = serde_json::from_str(SAMPLE).unwrap();
        report.current.apparent_temperature = Some(-40.);
        report.hourly = Some(Hourly {
            time: vec!["2026-03-01T11:00".into()],
            temperature_2m: vec![Some(20.)],
        });
        let state = State {
            data: Some(("Test".into(), report)),
            stale: true,
            ..Default::default()
        };
        let view = calendar.global::<Forecast>();
        assert_eq!(config.temperature_unit, TemperatureUnit::Celsius);
        state.render(&calendar, &config);
        assert_eq!(view.get_degrees(), "-2°");
        config.temperature_unit = TemperatureUnit::Fahrenheit;
        state.render_report(&calendar, &config);
        assert!(view.get_stale() && view.get_fahrenheit());
        assert_eq!(view.get_degrees(), "29°");
        assert_eq!(view.get_details(), "Feels like -40°");
        assert_eq!(view.get_hours().row_data(0).unwrap(), "11:00\n68°");
        let day = view.get_days().row_data(0).unwrap();
        assert_eq!(day.low, "28°");
        assert_eq!(day.high, "36°");
        config.temperature_unit = TemperatureUnit::Celsius;
        state.render_report(&calendar, &config);
        assert_eq!(view.get_degrees(), "-2°");
    }

    #[test]
    fn startup_retries_back_off_and_stop_after_recovery_or_a_city_change() {
        let mut state = State::default();
        for seconds in [3, 10, 30, 60, 120, 300, 300] {
            state.complete(0, Err(Failure::Offline), false);
            assert_eq!(state.retry_delay(), Some(Duration::from_secs(seconds)));
        }
        state.complete(
            0,
            Ok(Reply::Weather(
                "Test".into(),
                serde_json::from_str(SAMPLE).unwrap(),
            )),
            false,
        );
        assert!(state.retry_delay().is_none());
        assert!(state.data.is_some() && !state.stale);
        state.complete(0, Err(Failure::Timeout), false);
        assert_eq!(state.retry_delay(), Some(Duration::from_secs(3)));
        assert!(state.stale);
        state.clear();
        state.complete(0, Err(Failure::Offline), false);
        assert!(state.retry_delay().is_none());
        state.choosing = true;
        state.complete(state.generation, Err(Failure::Timeout), true);
        assert!(state.retry_delay().is_none());
    }

    #[test]
    fn old_replies_do_not_replace_a_new_selection_or_a_removed_city() {
        let mut state = State::default();
        let data = |label: &str| {
            Ok(Reply::Weather(
                label.into(),
                serde_json::from_str(SAMPLE).unwrap(),
            ))
        };
        state.clear();
        let a = state.generation;
        state.clear();
        let b = state.generation;
        state.clear();
        state.complete(state.generation, data("A"), false);
        state.complete(b, data("B"), false);
        state.complete(a, data("old A"), false);
        assert_eq!(state.data.as_ref().unwrap().0, "A");
        state.complete(state.generation, Err(Failure::Offline), false);
        assert!(state.stale && state.data.is_some());
        state.clear();
        state.complete(b, data("B"), false);
        assert!(!state.stale && state.data.is_none());
        state.complete(state.generation, Err(Failure::Timeout), true);
        assert!(state.message.contains("Timed out"));
        state.complete(state.generation, Ok(Reply::Candidates(vec![])), true);
        assert!(state.message.contains("not found"));
        assert!(search("  ").unwrap().is_empty());
    }
    #[test]
    fn keyboard_chooses_the_highlighted_location() {
        use slint::{
            LogicalSize,
            platform::{Key, WindowEvent},
        };
        use std::{cell::Cell, rc::Rc};
        let window = crate::popup::test_window();
        let calendar = Calendar::new().unwrap();
        calendar.set_weather(true);
        let view = calendar.global::<Forecast>();
        let chosen = Rc::new(Cell::new(-1));
        let reply = chosen.clone();
        view.on_choose(move |i| reply.set(i));
        view.set_places(ModelRc::new(VecModel::from(vec![
            "Berlin DE".into(),
            "Berlin US".into(),
        ])));
        calendar.show().unwrap();
        window.set_size(LogicalSize::new(480., 400.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        for key in [Key::DownArrow, Key::Return] {
            window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        }
        assert_eq!(chosen.get(), 1);
    }

    #[test]
    fn same_name_places_round_trip_and_clear() {
        let mut prefs = crate::preferences::Preferences::load(None).unwrap();
        let choices:Search=serde_json::from_str(r#"{"results":[{"name":"Москва","latitude":55.75,"longitude":37.61,"country_code":"RU"},{"name":"Москва","latitude":46.73,"longitude":-117.0,"country_code":"US"}]}"#).unwrap();
        assert_ne!(choices.results[0].choice(), choices.results[1].choice());
        for place in choices.results {
            prefs
                .save_city(None, place.name.clone(), Some(place.clone()))
                .unwrap();
            let text = toml::to_string(&prefs.config).unwrap();
            assert_eq!(
                crate::Config::parse(&text).unwrap().weather_place,
                Some(place)
            );
        }
        let first = prefs.config.saved_cities[0].clone();
        prefs
            .save_city(None, first.name.clone(), Some(first))
            .unwrap();
        assert_eq!(prefs.config.saved_cities.len(), 1);
        assert_eq!(prefs.config.saved_cities[0].country_code, "US");
        let second = prefs.config.saved_cities[0].clone();
        prefs
            .save_city(None, second.name.clone(), Some(second))
            .unwrap();
        prefs.save_city(None, String::new(), None).unwrap();
        assert!(prefs.config.weather_place.is_none());
        let first = prefs.config.saved_cities[0].clone();
        assert_eq!(first.country_code, "RU");
        prefs
            .save_city(None, first.name.clone(), Some(first))
            .unwrap();
        assert!(prefs.config.saved_cities.is_empty());
    }
    #[test]
    fn skips_missing_readings_and_aligns_hours_to_the_city() {
        let mut report: Report = serde_json::from_str(SAMPLE).unwrap();
        assert!(report.details(1, TemperatureUnit::Celsius).is_empty());
        assert!(
            report
                .next_hours(false, TemperatureUnit::Celsius)
                .is_empty()
        );
        report.hourly = Some(Hourly {
            time: ["10:00", "11:00", "12:00", "13:00"]
                .map(|h| format!("2026-03-01T{h}"))
                .to_vec(),
            temperature_2m: vec![Some(-2.), None, Some(3.)],
        });
        assert_eq!(
            report.next_hours(false, TemperatureUnit::Celsius),
            ["12:00\n3°"]
        );
        report.current.relative_humidity_2m = Some(0);
        assert_eq!(report.details(1, TemperatureUnit::Celsius), "Humidity 0%");
    }

    #[test]
    fn forecast_requires_three_complete_days() {
        let sample = SAMPLE;
        let report: Report = serde_json::from_str(sample).unwrap();
        assert_eq!(condition(report.current.weather_code), (3, "Snow"));
        assert!(serde_json::from_str::<Report>(&sample.replace("[2,4,7]", "[2]")).is_err());
        assert!(
            serde_json::from_str::<Search>("{}")
                .unwrap()
                .results
                .is_empty()
        );
    }
    #[test]
    #[ignore = "real Open-Meteo network request"]
    fn public_forecast() -> Result<()> {
        for name in ["Berlin", "Tokyo", "Москва"] {
            let places = search(name).map_err(|e| format!("City lookup failed for {name}: {e}"))?;
            let p = places
                .first()
                .ok_or_else(|| format!("No match for {name}"))?;
            let (label, r) =
                forecast(p.clone()).map_err(|e| format!("Forecast failed for {name}: {e}"))?;
            assert!(label.contains(&p.country_code));
            assert_eq!(r.timezone, p.timezone);
            println!(
                "{label} {}, {} {} {} {}° {:?} {:?} {:?}",
                p.latitude,
                p.longitude,
                r.timezone,
                r.current.time,
                r.current.temperature_2m,
                r.daily.time,
                r.daily.temperature_2m_min,
                r.daily.temperature_2m_max
            );
        }
        Ok(())
    }
}
