use crate::{
    Calendar, DayCell, Result, Theme,
    config::{Config, WeekStart, Widget},
};
use chrono::{Datelike, Duration, Local, Months, NaiveDate};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy)]
struct Month {
    first: NaiveDate,
    today: NaiveDate,
    week_start: WeekStart,
    locale: crate::clock::Locale,
}

impl Month {
    fn new(today: NaiveDate, week_start: WeekStart) -> Self {
        Self {
            first: today - Duration::days(i64::from(today.day0())),
            week_start,
            locale: crate::clock::Locale::En,
            today,
        }
    }

    fn step(&mut self, direction: i32) {
        let next = match direction {
            -1 => self.first.checked_sub_months(Months::new(1)),
            1 => self.first.checked_add_months(Months::new(1)),
            _ => self.today.with_day(1),
        };
        if let Some(first) = next.filter(|d| (1..=9999).contains(&d.year())) {
            self.first = first;
        }
    }

    fn dates(self) -> impl Iterator<Item = NaiveDate> {
        let day = self.first.weekday();
        let offset = i64::from(match self.week_start {
            WeekStart::Monday => day.num_days_from_monday(),
            WeekStart::Sunday => day.num_days_from_sunday(),
        });
        (0..42).map(move |i| self.first + Duration::days(i - offset))
    }

    fn render(self, window: &Calendar) {
        self.render_with_focus(window, false);
    }

    fn render_with_focus(self, window: &Calendar, reset: bool) {
        window.set_sunday(self.week_start == WeekStart::Sunday);
        let days = (28..=31)
            .rev()
            .find(|&d| self.today.with_day(d).is_some())
            .unwrap_or(28);
        window.set_month_days(days as i32);
        window.set_day_number(self.today.day() as i32);
        let locale = self.locale;
        window.set_day_names(ModelRc::new(VecModel::from(Vec::from(
            locale.grid().map(slint::SharedString::from),
        ))));
        window.set_month(locale.month(self.today).into());
        window.set_weekday(locale.weekday(self.today, false).into());
        window.set_stamp(locale.stamp(self.today, false).into());
        window.set_heading(locale.month(self.first).into());
        window.set_current_date(locale.date(self.today, true).into());
        let week = locale.week();
        window.set_week(format!("{week} {:02}", self.today.iso_week().week()).into());
        let mut counts = std::collections::BTreeMap::new();
        for date in window.global::<crate::Agenda>().get_catalog().iter() {
            *counts.entry(date.to_string()).or_insert(0i32) += 1;
        }
        let previous = window
            .get_days()
            .row_data(window.get_focused_day().max(0) as usize)
            .and_then(|day| day.date.as_str().parse::<NaiveDate>().ok());
        let days = self
            .dates()
            .map(|date| DayCell {
                date: date.to_string().into(),
                count: counts.get(&date.to_string()).copied().unwrap_or_default(),
                number: date.day() as i32,
                today: date == self.today,
                weekend: date.weekday().number_from_monday() > 5,
                outside: date.month() != self.first.month(),
            })
            .collect::<Vec<_>>();
        let preferred = previous
            .filter(|date| {
                !reset && date.year() == self.first.year() && date.month() == self.first.month()
            })
            .or_else(|| {
                (self.today.year() == self.first.year() && self.today.month() == self.first.month())
                    .then_some(self.today)
            })
            .unwrap_or(self.first)
            .to_string();
        let index = days
            .iter()
            .position(|day| day.date == preferred)
            .unwrap_or(0);
        window.set_days(ModelRc::new(VecModel::from(days)));
        window.set_focused_day(index as i32);
    }
}

pub struct Popup {
    pub(crate) window: Calendar,
    month: Rc<Cell<Month>>,
    outside: crate::DismissLayer,
}

impl Popup {
    pub fn open(
        c: &Config,
        weather: bool,
        state: &crate::weather::State,
        profile: Option<std::path::PathBuf>,
        session: Option<slint::Image>,
    ) -> Result<Self> {
        let window = Calendar::new()?;
        let outside = crate::DismissLayer::new()?;
        crate::popup::flyout(
            outside.window(),
            outside.global::<crate::PlacementGuide>(),
            c,
            if weather {
                Widget::Weather
            } else {
                Widget::Clock
            },
            "micarail-dismiss",
        )?;
        let weak = window.as_weak();
        outside.on_dismiss(move || {
            if let Some(window) = weak.upgrade() {
                window.invoke_request_close();
            }
        });
        let wide = crate::popup::picker(
            window.window(),
            c,
            if weather {
                Widget::Weather
            } else {
                Widget::Clock
            },
            "micarail-calendar",
        )?;
        crate::photo::bind(&window, profile, session);
        c.apply_colors(window.global::<Theme>());
        window.set_started_in_weather(weather);
        window.set_weather(weather);
        window
            .global::<crate::Forecast>()
            .set_city(c.weather_city.as_str().into());
        window
            .global::<crate::Forecast>()
            .on_save(crate::weather::set_city);
        window
            .global::<crate::Forecast>()
            .on_choose(crate::weather::choose);
        window
            .global::<crate::Forecast>()
            .on_cancel_search(crate::weather::cancel_search);
        let forecast = window.global::<crate::Forecast>();
        forecast.set_saved_count(c.saved_cities.len() as i32);
        forecast.on_saved(crate::weather::saved);
        forecast.on_change_unit(crate::weather::change_unit);
        state.render(&window, c);
        window.set_landscape(c.calendar_landscape && wide);
        window.set_roomy(wide);
        if let Some(output) = slintlu::outputs()
            .into_iter()
            .find(|o| c.output.as_ref().is_none_or(|name| name == &o.name))
        {
            window
                .set_weather_limit((output.height - c.height - 2 * c.margin - 24).max(240) as f32);
        }
        window.set_family(c.font.clone().into());
        let month = Rc::new(Cell::new(Month::new(
            Local::now().date_naive(),
            c.week_start,
        )));
        month.set(Month {
            locale: c.clock().locale,
            ..month.get()
        });
        month.get().render(&window);
        let state = month.clone();
        let weak = window.as_weak();
        window.on_navigate(move |direction| {
            if let Some(window) = weak.upgrade() {
                let mut m = state.get();
                m.step(direction);
                state.set(m);
                m.render_with_focus(&window, direction == 0);
            }
        });
        window.on_dismiss(crate::toggle_calendar);
        outside.show()?;
        window.show()?;
        Ok(Self {
            window,
            month,
            outside,
        })
    }

    pub fn refresh(&self, today: NaiveDate) {
        let mut m = self.month.get();
        if m.today != today {
            if m.first.year() == m.today.year() && m.first.month() == m.today.month() {
                m = Month {
                    locale: m.locale,
                    ..Month::new(today, m.week_start)
                };
            } else {
                m.today = today;
            }
            self.month.set(m);
            m.render(&self.window);
        }
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        let _ = self.window.hide();
        let _ = self.outside.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn add_event_submits_the_typed_title_and_selected_day() -> Result<()> {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{PointerEventButton, WindowEvent},
        };
        let window = crate::popup::test_window();
        let calendar = Calendar::new()?;
        let agenda = calendar.global::<crate::Agenda>();
        agenda.set_selected("2028-02-29".into());
        let saved = Rc::new(Cell::new(None));
        let result = saved.clone();
        agenda.on_change(move |item, deleting| {
            assert!(!deleting);
            result.set(Some(item));
        });
        calendar.show()?;
        window.set_size(LogicalSize::new(368., 496.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        let click = |x, y| {
            let position = LogicalPosition::new(x, y);
            let button = PointerEventButton::Left;
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
        };
        click(302., 28.);
        assert!(agenda.get_editing());
        click(50., 96.);
        window.dispatch_event(WindowEvent::KeyPressed {
            text: "Meeting".into(),
        });
        click(180., 460.);
        let item = saved.take().ok_or("Missing event submission")?;
        assert_eq!(item.title, "Meeting");
        assert_eq!(item.date, "2028-02-29");
        assert_eq!(item.start, "09:00");
        assert_eq!(item.end, "10:00");
        assert_eq!(item.index, -1);
        assert!(!item.all_day);
        click(217., 164.);
        click(180., 392.);
        assert!(saved.take().ok_or("Missing all-day event")?.all_day);
        Ok(())
    }

    #[test]
    fn escape_and_outside_click_dismiss_but_the_grid_does_not() {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{Key, PointerEventButton, WindowEvent},
        };
        let window = crate::popup::test_window();
        let calendar = Calendar::new().unwrap();
        let count = Rc::new(Cell::new(0));
        let hits = count.clone();
        calendar.on_dismiss(move || hits.set(hits.get() + 1));
        calendar.show().unwrap();
        window.set_size(LogicalSize::new(800., 600.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        let click = |x, y| {
            let position = LogicalPosition::new(x, y);
            let button = PointerEventButton::Left;
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
        };
        click(400., 160.);
        assert_eq!(count.get(), 0);
        let saved = Rc::new(Cell::new(false));
        let result = saved.clone();
        calendar
            .global::<crate::Forecast>()
            .on_save(move |city| result.set(city == "London"));
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Escape.into(),
        });
        assert_eq!(count.replace(0), 1);
        click(412., 312.);
        assert!(calendar.get_weather());
        click(278., 74.);
        window.dispatch_event(WindowEvent::KeyPressed {
            text: "London".into(),
        });
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Return.into(),
        });
        assert!(saved.get());
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Escape.into(),
        });
        assert!(!calendar.get_weather());
        assert_eq!(count.get(), 0);
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Escape.into(),
        });
        assert_eq!(count.get(), 1);
        click(700., 500.);
        assert_eq!(count.get(), 2);
    }

    #[test]
    fn landscape_keeps_navigation_aligned_when_the_window_shrinks() {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{PointerEventButton, WindowEvent},
        };
        let window = crate::popup::test_window();
        let calendar = Calendar::new().unwrap();
        calendar.set_landscape(true);
        let shifts = Rc::new(Cell::new(0));
        let total = shifts.clone();
        calendar.on_navigate(move |delta| total.set(total.get() + delta));
        calendar.show().unwrap();
        for (width, x, expected) in [(800., 582., -1), (480., 348., 0)] {
            window.set_size(LogicalSize::new(width, 600.));
            let position = LogicalPosition::new(x, 32.);
            let button = PointerEventButton::Left;
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
            assert_eq!(shifts.get(), expected);
        }
    }

    #[test]
    fn leap_day_and_week_boundaries() {
        let m = Month::new(
            NaiveDate::from_ymd_opt(2024, 2, 29).unwrap(),
            WeekStart::Monday,
        );
        let dates = m.dates().collect::<Vec<_>>();
        assert_eq!(dates.len(), 42);
        assert_eq!(dates[0].to_string(), "2024-01-29");
        assert_eq!(dates[31], m.today);
        assert_eq!(dates[41].to_string(), "2024-03-10");
    }
    #[test]
    fn sunday_grid_covers_the_year_boundary_and_follows_navigation() {
        let today = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let mut month = Month::new(today, WeekStart::Sunday);
        assert_eq!(month.dates().next(), today.pred_opt());
        month.step(1);
        assert_eq!(month.dates().nth(32).unwrap().to_string(), "2024-02-29");
        month.step(0);
        assert_eq!(month.dates().nth(1), Some(today));
    }

    #[test]
    fn navigation_across_year_and_return() {
        let mut m = Month::new(
            NaiveDate::from_ymd_opt(2023, 12, 31).unwrap(),
            WeekStart::Monday,
        );
        m.step(1);
        assert_eq!(m.dates().next().unwrap().to_string(), "2024-01-01");
        m.step(-1);
        assert_eq!(m.first.to_string(), "2023-12-01");
        m.step(-1);
        m.step(0);
        assert_eq!(m.first.to_string(), "2023-12-01");
    }
}

#[test]
fn long_date_labels_render_in_the_calendar() -> Result<()> {
    use slint::LogicalSize;
    let window = crate::popup::test_window();
    let calendar = Calendar::new()?;
    calendar.set_landscape(true);
    calendar.show()?;
    window.set_size(LogicalSize::new(588., 340.));
    let sunday = NaiveDate::from_ymd_opt(2026, 9, 27).ok_or("Invalid fixture")?;
    let mut month = Month::new(sunday, WeekStart::Monday);
    use crate::clock::Locale;
    for locale in [Locale::De, Locale::It, Locale::Fr, Locale::Es, Locale::Ru] {
        month.locale = locale;
        month.render(&calendar);
        crate::design::render_variants(
            &format!("calendar-{locale:?}"),
            &window,
            (588, 340),
            |c| {
                c.apply_colors(calendar.global::<Theme>());
                calendar.set_family(c.font.clone().into());
                calendar.window().request_redraw();
            },
        )?;
    }
    Ok(())
}

#[test]
fn trackpad_turns_accumulate_and_reverse_without_skipping_months() -> Result<()> {
    use slint::{LogicalPosition, LogicalSize, platform::WindowEvent};
    let window = crate::popup::test_window();
    let calendar = Calendar::new()?;
    let turns = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let log = turns.clone();
    calendar.on_navigate(move |step| log.borrow_mut().push(step));
    calendar.show()?;
    window.set_size(LogicalSize::new(368., 340.));
    let scroll = |delta_x, delta_y| {
        window.dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(180., 72.),
            delta_x,
            delta_y,
        });
    };
    scroll(0., -23.);
    scroll(0., 18.);
    scroll(0., 21.);
    assert!(turns.borrow().is_empty());
    scroll(0., 1.);
    scroll(-60., 2.);
    scroll(0., -120.);
    assert_eq!(*turns.borrow(), [-1, 1, 1]);
    Ok(())
}

#[test]
fn photo_editor_returns_to_the_same_calendar_with_and_without_motion() -> Result<()> {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{Key, PointerEventButton, WindowEvent},
    };
    let window = crate::popup::test_window();
    let ui = Calendar::new()?;
    let mut c = Config::parse(include_str!("../tests/fixtures/fjord.toml"))?;
    c.motion = false;
    c.apply_colors(ui.global::<Theme>());
    ui.set_roomy(true);
    ui.set_landscape(true);
    ui.show()?;
    window.set_size(LogicalSize::new(588., 340.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    let key = |key: Key| window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    let imports = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = imports.clone();
    ui.on_import_photo(move |path| seen.borrow_mut().push(path));
    // Wide glass calendars already have a weather tile, so only the photo button remains.
    click(340., 312.);
    assert!(ui.get_editing_photo());
    crate::design::render_variants("calendar-photo", &window, (588, 340), |c| {
        c.apply_colors(ui.global::<Theme>());
        ui.set_family(c.font.clone().into());
        ui.window().request_redraw();
    })?;
    window.dispatch_event(WindowEvent::KeyPressed {
        text: "/example.png".into(),
    });
    key(Key::Return);
    assert_eq!(
        imports.borrow().first().map(|s| s.as_str()),
        Some("/example.png")
    );
    key(Key::Escape);
    assert!(!ui.get_editing_photo());
    ui.global::<Theme>().set_glass(false);
    click(340., 312.);
    assert!(ui.get_weather());
    key(Key::Escape);
    assert!(!ui.get_weather());
    ui.global::<Theme>().set_motion(true);
    let draw = || {
        slint::platform::update_timers_and_animations();
        ui.window().request_redraw();
        let mut pixels = vec![slint::Rgb8Pixel::default(); 588 * 340];
        window.draw_if_needed(|r| {
            r.render(&mut pixels, 588);
        });
        pixels
    };
    let _ = draw();
    std::thread::sleep(std::time::Duration::from_millis(30));
    let _ = draw();
    std::thread::sleep(std::time::Duration::from_millis(250));
    let _ = draw();
    click(376., 312.);
    assert!(ui.get_editing_photo());
    let first = draw();
    std::thread::sleep(std::time::Duration::from_millis(32));
    let _ = draw();
    std::thread::sleep(std::time::Duration::from_millis(64));
    let middle = draw();
    std::thread::sleep(std::time::Duration::from_millis(200));
    let last = draw();
    assert!(first != middle && middle != last);
    key(Key::Escape);
    assert!(!ui.get_editing_photo());
    click(376., 312.);
    assert!(ui.get_editing_photo());
    key(Key::Escape);
    assert!(!ui.get_editing_photo());
    Ok(())
}

#[test]
fn calendar_keyboard_reaches_dates_and_events_and_returns_to_today() -> Result<()> {
    use slint::{
        LogicalSize,
        platform::{Key, WindowEvent, update_timers_and_animations},
    };
    let window = crate::popup::test_window();
    let calendar = Calendar::new()?;
    let today = NaiveDate::from_ymd_opt(2028, 2, 12).ok_or("Invalid fixture")?;
    let month = Month::new(today, WeekStart::Monday);
    month.render(&calendar);
    let initial = calendar.get_focused_day();
    let state = Rc::new(Cell::new(month));
    let weak = calendar.as_weak();
    calendar.on_navigate(move |direction| {
        if let Some(calendar) = weak.upgrade() {
            let mut m = state.get();
            m.step(direction);
            state.set(m);
            m.render_with_focus(&calendar, direction == 0);
        }
    });
    let agenda = calendar.global::<crate::Agenda>();
    let owner = calendar.as_weak();
    agenda.on_select(move |date| {
        if let Some(calendar) = owner.upgrade() {
            calendar.global::<crate::Agenda>().set_selected(date);
        }
    });
    agenda.set_items(ModelRc::new(VecModel::from(vec![crate::AgendaItem {
        index: 8,
        title: "Meeting".into(),
        ..Default::default()
    }])));
    calendar.show()?;
    window.set_size(LogicalSize::new(368., 340.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let key = |key: Key| {
        window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        window.dispatch_event(WindowEvent::KeyReleased { text: key.into() });
        update_timers_and_animations();
    };
    for _ in 0..12 {
        if calendar.get_grid_active() {
            break;
        }
        key(Key::Tab);
    }
    assert!(
        calendar.get_grid_active(),
        "date grid is not keyboard reachable"
    );
    key(Key::RightArrow);
    key(Key::DownArrow);
    assert_eq!(calendar.get_focused_day(), initial + 8);
    key(Key::Return);
    assert_eq!(
        agenda.get_selected(),
        (today + Duration::days(8)).to_string()
    );
    window.set_size(LogicalSize::new(368., 496.));
    for _ in 0..12 {
        if agenda.get_focused_event() == 8 {
            break;
        }
        key(Key::Tab);
    }
    assert_eq!(agenda.get_focused_event(), 8);
    key(Key::Return);
    assert!(agenda.get_editing());
    assert_eq!(agenda.get_draft().title, "Meeting");
    key(Key::Escape);
    key(Key::Escape);
    window.set_size(LogicalSize::new(368., 340.));
    assert!(!agenda.get_open());
    assert!(calendar.get_grid_active());
    key(Key::Return);
    assert_eq!(
        agenda.get_selected(),
        (today + Duration::days(8)).to_string()
    );
    key(Key::Escape);
    key(Key::Home);
    assert_eq!(calendar.get_focused_day(), initial);
    key(Key::Return);
    assert_eq!(agenda.get_selected(), today.to_string());
    Ok(())
}

#[test]
fn wide_glass_forecast_is_keyboard_reachable() -> Result<()> {
    use slint::{
        LogicalSize,
        platform::{Key, WindowEvent, update_timers_and_animations},
    };
    let window = crate::popup::test_window();
    let calendar = Calendar::new()?;
    let mut c = Config::parse(include_str!("../tests/fixtures/fjord.toml"))?;
    c.motion = false;
    c.apply_colors(calendar.global::<Theme>());
    calendar.global::<Theme>().set_glass(true);
    calendar.set_roomy(true);
    calendar.set_landscape(true);
    calendar.show()?;
    window.set_size(LogicalSize::new(588., 340.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let key = |key: Key| {
        window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        window.dispatch_event(WindowEvent::KeyReleased { text: key.into() });
        update_timers_and_animations();
    };
    for _ in 0..12 {
        if calendar.get_weather_card_focused() {
            break;
        }
        key(Key::Tab);
    }
    assert!(calendar.get_weather_card_focused());
    key(Key::Return);
    assert!(calendar.get_weather());
    Ok(())
}
