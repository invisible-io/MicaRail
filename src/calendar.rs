use crate::{
    Calendar, DayCell, Result, Theme,
    config::{Config, Widget},
};
use chrono::{Datelike, Duration, Local, Months, NaiveDate};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy)]
struct Month {
    first: NaiveDate,
    today: NaiveDate,
}

impl Month {
    fn new(today: NaiveDate) -> Self {
        Self {
            first: today.with_day(1).unwrap(),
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
        let offset = self.first.weekday().num_days_from_monday() as i64;
        (0..42).map(move |i| self.first + Duration::days(i - offset))
    }

    fn render(self, window: &Calendar) {
        window.set_heading(self.first.format("%B %Y").to_string().to_uppercase().into());
        window.set_day(self.today.day() as i32);
        window.set_month(self.today.format("%B").to_string().to_uppercase().into());
        window.set_year(self.today.year());
        window.set_week(format!("Week {:02}", self.today.iso_week().week()).into());
        let days = self
            .dates()
            .map(|date| DayCell {
                number: date.day() as i32,
                today: date == self.today,
                outside: date.month() != self.first.month(),
            })
            .collect::<Vec<_>>();
        window.set_days(ModelRc::new(VecModel::from(days)));
    }
}

pub struct Popup {
    window: Calendar,
    month: Rc<Cell<Month>>,
}

impl Popup {
    pub fn open(c: &Config) -> Result<Self> {
        let window = Calendar::new()?;
        crate::popup::place(window.window(), c, Widget::Clock, "micarail-calendar")?;
        c.apply_colors(window.global::<Theme>());
        window.set_motion(c.motion);
        window.set_family(c.font.clone().into());
        let month = Rc::new(Cell::new(Month::new(Local::now().date_naive())));
        month.get().render(&window);
        let state = month.clone();
        let weak = window.as_weak();
        window.on_navigate(move |direction| {
            if let Some(window) = weak.upgrade() {
                let mut m = state.get();
                m.step(direction);
                state.set(m);
                m.render(&window);
            }
        });
        window.on_dismiss(crate::toggle_calendar);
        window.show()?;
        Ok(Self { window, month })
    }

    pub fn refresh(&self, today: NaiveDate) {
        let mut m = self.month.get();
        if m.today != today {
            if m.first == m.today.with_day(1).unwrap() {
                m = Month::new(today);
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leap_day_and_week_boundaries() {
        let m = Month::new(NaiveDate::from_ymd_opt(2024, 2, 29).unwrap());
        let dates = m.dates().collect::<Vec<_>>();
        assert_eq!(dates.len(), 42);
        assert_eq!(dates[0].to_string(), "2024-01-29");
        assert_eq!(dates[31], m.today);
        assert_eq!(dates[41].to_string(), "2024-03-10");
    }
    #[test]
    fn navigation_across_year_and_return() {
        let mut m = Month::new(NaiveDate::from_ymd_opt(2023, 12, 31).unwrap());
        m.step(1);
        assert_eq!(m.dates().next().unwrap().to_string(), "2024-01-01");
        m.step(-1);
        assert_eq!(m.first.to_string(), "2023-12-01");
        m.step(-1);
        m.step(0);
        assert_eq!(m.first.to_string(), "2023-12-01");
    }
}
