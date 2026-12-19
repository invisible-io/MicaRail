//! On-demand city lookup and forecasts. No IP location or automatic city selection.
use crate::{App, Calendar, Forecast, ForecastDay, Rail, Result, with_app};
use serde::Deserialize;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::process::Command;

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    results: Vec<Place>,
}

#[derive(Deserialize)]
struct Place {
    name: String,
    #[serde(default)]
    country_code: String,
    latitude: f64,
    longitude: f64,
}

#[derive(Deserialize)]
struct Report {
    current: Current,
    daily: Daily,
}

#[derive(Deserialize)]
struct Current {
    temperature_2m: f32,
    weather_code: u8,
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
        return Err("Weather service unavailable".into());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn lookup(city: &str) -> Result<Option<(String, Report)>> {
    let search: Search = request(
        "https://geocoding-api.open-meteo.com/v1/search?count=1",
        Some(city),
    )?;
    let Some(place) = search.results.first() else {
        return Ok(None);
    };
    let report = request(
        &format!(
            "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=3",
            place.latitude, place.longitude
        ),
        None,
    )?;
    Ok(Some((
        format!("{}  {}", place.name, place.country_code),
        report,
    )))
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
    data: Option<(String, Report)>,
    message: &'static str,
    busy: bool,
}

impl State {
    pub fn clear(&mut self) {
        self.data = None;
    }
    pub fn panel(&self, panel: &crate::Panel) {
        let rail = panel.global::<Rail>();
        if let Some((_, report)) = &self.data {
            rail.set_condition(condition(report.current.weather_code).0);
            rail.set_temperature(
                format!("{}°", report.current.temperature_2m.round() as i32).into(),
            );
        } else {
            rail.set_temperature("".into());
            rail.set_condition(0);
        }
    }

    pub fn render(&self, window: &Calendar) {
        let view = window.global::<Forecast>();
        view.set_busy(self.busy);
        view.set_status(self.message.into());
        view.set_ready(self.data.is_some());
        if let Some((name, report)) = &self.data {
            let (icon, summary) = condition(report.current.weather_code);
            view.set_location(name.as_str().into());
            view.set_condition(icon);
            view.set_summary(summary.into());
            view.set_degrees(format!("{}°", report.current.temperature_2m.round() as i32).into());
            let days = &report.daily;
            let model = (0..3)
                .map(|i| {
                    let (icon, text) = condition(days.weather_code[i]);
                    ForecastDay {
                        label: days.time[i].format("%a").to_string().into(),
                        icon,
                        description: text.into(),
                        high: format!("{}°", days.temperature_2m_max[i].round() as i32).into(),
                        low: format!("{}°", days.temperature_2m_min[i].round() as i32).into(),
                    }
                })
                .collect::<Vec<_>>();
            view.set_days(ModelRc::new(VecModel::from(model)));
        }
    }
}

fn publish(app: &App) {
    app.weather.panel(app.preview.panel());
    if let Some(popup) = &app.calendar {
        popup
            .window
            .global::<Forecast>()
            .set_city(app.prefs.config.weather_city.as_str().into());
        app.weather.render(&popup.window);
    }
}

pub fn set_city(input: slint::SharedString) {
    with_app(|app| {
        let city = input.trim().to_owned();
        if city.chars().count() > 80 || city.chars().any(char::is_control) {
            app.weather.message = "Enter a city name up to 80 characters.";
            publish(app);
            return Ok(());
        }
        if city != app.prefs.config.weather_city {
            if let Err(e) = app.prefs.save_city(app.options.file.as_deref(), city) {
                app.weather.message = "Could not save city. Check the profile.";
                publish(app);
                return Err(e);
            }
            app.weather.data = None;
        }
        refresh(app)
    });
}

pub fn refresh(app: &mut App) -> Result<()> {
    let city = app.prefs.config.weather_city.trim().to_owned();
    let state = &mut app.weather;
    state.generation += 1;
    let generation = state.generation;
    state.busy = false;
    state.message = "";
    if city.is_empty() {
        state.data = None;
    } else if app.options.demo {
        state.message = "Demo forecast";
        state.data = Some((
            city,
            Report {
                current: Current {
                    temperature_2m: 18.,
                    weather_code: 2,
                },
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
        state.message = "Updating forecast…";
        state.busy = true;
        let worker = std::thread::Builder::new()
            .name("weather".into())
            .spawn(move || {
                let result = lookup(&city).map_err(|_| ());
                let _ = slint::invoke_from_event_loop(move || {
                    with_app(|app| {
                        let state = &mut app.weather;
                        if state.generation != generation {
                            return Ok(());
                        }
                        state.busy = false;
                        state.message = match result {
                            Ok(Some(data)) => {
                                state.data = Some(data);
                                ""
                            }
                            Ok(None) => "City not found. Try a nearby town.",
                            Err(()) if state.data.is_some() => {
                                "Offline · showing previous forecast"
                            }
                            Err(()) => "Unavailable. Check your connection and curl.",
                        };
                        publish(app);
                        Ok(())
                    })
                });
            });
        if worker.is_err() {
            state.message = "Could not start weather updates.";
            state.busy = false;
        }
    }
    publish(app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forecast_requires_three_complete_days() {
        let sample = r#"{"current":{"temperature_2m":-1.6,"weather_code":71},"daily":{"time":["2026-03-01","2026-03-02","2026-03-03"],"weather_code":[71,0,61],"temperature_2m_max":[2,4,7],"temperature_2m_min":[-2,-1,1]}}"#;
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
    fn public_forecast() {
        let (place, _) = lookup("Berlin").unwrap().unwrap();
        assert!(place.contains("Berlin"));
    }
}
