//! Profile-local events in wall-clock time. One worker owns the file and reminder schedule.
use crate::{Agenda, AgendaItem, Calendar, Result};
use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Event {
    title: String,
    date: NaiveDate,
    times: Option<(NaiveTime, NaiveTime)>,
    description: String,
    reminder: Option<u32>,
}

impl Event {
    fn validate(&self) -> std::result::Result<(), &'static str> {
        if self.title.trim().is_empty() {
            return Err("Enter a title");
        }
        if self.title.chars().count() > 120 || self.description.chars().count() > 2048 {
            return Err("Limit title to 120 and notes to 2048 characters");
        }
        if !(1..=9999).contains(&self.date.year()) {
            return Err("Use a date from year 1 to 9999");
        }
        if let Some((start, end)) = self.times
            && end <= start
        {
            return Err("End must be after start");
        }
        if self.reminder.is_some_and(|m| m > 10080) {
            return Err("Use 0–10080 minutes for the reminder");
        }
        Ok(())
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.date == other.date
            && match (self.times, other.times) {
                (Some((a, b)), Some((c, d))) => a < d && c < b,
                _ => true,
            }
    }

    fn due(&self) -> Option<NaiveDateTime> {
        let minutes = self.reminder?;
        let time = self.times.map_or(NaiveTime::MIN, |t| t.0);
        self.date
            .and_time(time)
            .checked_sub_signed(chrono::Duration::minutes(minutes.into()))
    }

    fn item(&self, i: usize) -> AgendaItem {
        let (start, end) = self
            .times
            .map(|(a, b)| (a.format("%H:%M").to_string(), b.format("%H:%M").to_string()))
            .unwrap_or_default();
        AgendaItem {
            index: i as i32,
            title: self.title.as_str().into(),
            date: self.date.to_string().into(),
            start: start.into(),
            end: end.into(),
            all_day: self.times.is_none(),
            notes: self.description.as_str().into(),
            minutes: self
                .reminder
                .map(|m| m.to_string())
                .unwrap_or_default()
                .into(),
        }
    }
}
fn parse(input: AgendaItem) -> std::result::Result<Event, &'static str> {
    let time = |s: &str| {
        NaiveTime::parse_from_str(s.trim(), "%H:%M").map_err(|_| "Use 24-hour times such as 09:30")
    };
    let e = Event {
        title: input.title.trim().to_owned(),
        description: input.notes.trim().to_owned(),
        date: input
            .date
            .trim()
            .parse()
            .map_err(|_| "Use a valid YYYY-MM-DD date")?,
        times: if input.all_day {
            None
        } else {
            Some((time(&input.start)?, time(&input.end)?))
        },
        reminder: if input.minutes.trim().is_empty() {
            None
        } else {
            Some(
                input
                    .minutes
                    .trim()
                    .parse()
                    .map_err(|_| "Enter reminder minutes or leave blank")?,
            )
        },
    };
    e.validate()?;
    Ok(e)
}
const MAX_BYTES: u64 = 4 * 1024 * 1024;
fn load(path: &Path) -> Result<(Vec<Event>, String)> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && !meta.is_file()
    {
        return Err("Expected a regular events file".into());
    }
    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
        Err(e) => return Err(e.into()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Events file exceeds 4 MiB".into());
    }
    if let Ok(rows) = serde_json::from_slice::<Vec<Event>>(&bytes)
        && rows.iter().all(|e| e.validate().is_ok())
    {
        return Ok((rows, String::new()));
    }
    let backup = path.with_extension(format!("broken-{}.json", Local::now().timestamp_micros()));
    fs::hard_link(path, &backup)?;
    fs::remove_file(path)?;
    Ok((
        Vec::new(),
        "Damaged events file backed up beside the profile".into(),
    ))
}

fn save(path: &Path, rows: &[Event]) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(rows)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Events file exceeds 4 MiB".into());
    }
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .mode(0o600)
        .write(true)
        .open(&temp)?;
    let result = (|| -> Result<()> {
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn edited(rows: &[Event], index: i32, next: Option<Event>) -> Result<Vec<Event>> {
    let mut rows = rows.to_vec();
    if index < 0 && next.is_none() {
        return Err("Select an event first".into());
    }
    if let Ok(i) = usize::try_from(index) {
        if i >= rows.len() {
            return Err("Reopen the event before editing".into());
        }
        rows.remove(i);
    }
    if let Some(e) = next {
        e.validate()?;
        if rows.iter().any(|other| e.overlaps(other)) {
            return Err("Another event already occupies this time".into());
        }
        rows.push(e);
        rows.sort_by_key(|e| (e.date, e.times));
    }
    Ok(rows)
}

struct Edit {
    index: i32,
    next: Option<Event>,
}

pub struct Store {
    sender: mpsc::SyncSender<Edit>,
    rows: Vec<Event>,
    status: String,
    pending: bool,
    failed: bool,
}

fn publish(rows: std::result::Result<Vec<Event>, String>, status: String, failed: bool) {
    let _ = slint::invoke_from_event_loop(move || {
        crate::with_app(|app| {
            let store = &mut app.events;
            store.pending = false;
            store.failed = failed;
            let saved = rows.is_ok();
            match rows {
                Ok(rows) => {
                    store.rows = rows;
                    store.status = status;
                }
                Err(error) => store.status = error,
            }
            if let Some(popup) = &app.calendar {
                let view = popup.window.global::<Agenda>();
                if saved && view.get_busy() {
                    view.set_editing(false);
                    view.set_deleting(false);
                }
                store.render(&popup.window);
            }
            Ok(())
        })
    });
}

fn run(profile: Option<PathBuf>, rx: mpsc::Receiver<Edit>) {
    let path = profile.map(|p| {
        let mut name = p.into_os_string();
        name.push(".events.json");
        PathBuf::from(name)
    });
    let (mut rows, message) = match path.as_deref().map(load).transpose() {
        Ok(data) => data.unwrap_or_default(),
        Err(e) => {
            publish(Err(format!("Cannot load events: {e}")), String::new(), true);
            return;
        }
    };
    publish(Ok(rows.clone()), message, false);
    let now = Local::now().naive_local();
    let mut previous = now
        .with_second(0)
        .and_then(|d| d.with_nanosecond(0))
        .unwrap_or(now);
    loop {
        let now = Local::now().naive_local();
        for event in &rows {
            if event.due().is_some_and(|t| t >= previous && t < now) {
                let title = event.title.clone();
                let when = event
                    .times
                    .map(|t| t.0.format("%H:%M").to_string())
                    .unwrap_or_else(|| "All day".to_owned());
                let body = format!("{} · {when}", event.date);
                let _ = slint::invoke_from_event_loop(move || {
                    crate::with_app(|app| app.notices.local(&title, &body))
                });
            }
        }
        previous = previous.max(now);
        let until_next = rows
            .iter()
            .filter_map(Event::due)
            .filter(|t| *t >= previous)
            .min()
            .and_then(|t| (t - now).to_std().ok())
            .unwrap_or(Duration::from_secs(3600));
        match rx.recv_timeout(until_next.clamp(Duration::from_millis(100), Duration::from_secs(60)))
        {
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Ok(edit) => {
                let update = edited(&rows, edit.index, edit.next).and_then(|next| {
                    if let Some(path) = &path {
                        save(path, &next)?;
                    }
                    Ok(next)
                });
                match update {
                    Ok(next) => {
                        rows = next;
                        publish(Ok(rows.clone()), String::new(), false);
                    }
                    Err(e) => publish(Err(e.to_string()), String::new(), false),
                }
            }
        }
    }
}

impl Store {
    pub fn start(profile: Option<PathBuf>) -> Result<Self> {
        let (sender, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("calendar-events".into())
            .spawn(move || run(profile, rx))?;
        Ok(Self {
            sender,
            rows: Vec::new(),
            status: String::new(),
            pending: true,
            failed: false,
        })
    }

    pub fn render(&self, window: &Calendar) {
        let view = window.global::<Agenda>();
        view.set_busy(self.pending || self.failed);
        view.set_error(self.status.as_str().into());
        view.set_catalog(ModelRc::new(VecModel::from(
            self.rows
                .iter()
                .map(|e| slint::SharedString::from(e.date.to_string()))
                .collect::<Vec<_>>(),
        )));
        let days = window.get_days();
        let mut counts = std::collections::BTreeMap::new();
        for e in &self.rows {
            *counts.entry(e.date.to_string()).or_insert(0i32) += 1;
        }
        for (i, mut day) in days.iter().enumerate() {
            day.count = counts.get(day.date.as_str()).copied().unwrap_or_default();
            days.set_row_data(i, day);
        }
        self.list(window);
    }

    fn list(&self, window: &Calendar) {
        let view = window.global::<Agenda>();
        let day = view.get_selected();
        let items = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, e)| e.date.to_string() == day.as_str())
            .map(|(i, e)| e.item(i))
            .collect::<Vec<_>>();
        view.set_items(ModelRc::new(VecModel::from(items)));
    }

    pub fn bind(&self, window: &Calendar) {
        self.render(window);
        let view = window.global::<Agenda>();
        view.on_select(|date| {
            crate::with_app(|app| {
                if let Some(calendar) = &app.calendar {
                    calendar.window.global::<Agenda>().set_selected(date);
                    app.events.list(&calendar.window);
                }
                Ok(())
            })
        });
        view.on_change(|item, delete| {
            crate::with_app(|app| {
                let Some(calendar) = &app.calendar else {
                    return Ok(());
                };
                let view = calendar.window.global::<Agenda>();
                let store = &mut app.events;
                if store.pending || store.failed {
                    return Ok(());
                }
                let index = item.index;
                let next = if delete {
                    None
                } else {
                    match parse(item) {
                        Ok(event) => Some(event),
                        Err(message) => {
                            view.set_error(message.into());
                            return Ok(());
                        }
                    }
                };
                match store.sender.try_send(Edit { index, next }) {
                    Ok(()) => {
                        store.pending = true;
                        view.set_busy(true);
                        view.set_error(Default::default());
                    }
                    Err(_) => view.set_error("Event worker unavailable".into()),
                }
                Ok(())
            })
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn input() -> AgendaItem {
        AgendaItem {
            index: -1,
            title: "Meet".into(),
            date: "2028-02-29".into(),
            start: "09:00".into(),
            end: "10:00".into(),
            minutes: "15".into(),
            ..Default::default()
        }
    }

    #[test]
    fn rejects_invalid_and_overlapping_events() {
        let mut row = input();
        let event = parse(row.clone()).unwrap();
        assert_eq!(event.due().unwrap().to_string(), "2028-02-29 08:45:00");
        let rows = edited(&[], -1, Some(event.clone())).unwrap();
        assert!(edited(&rows, -1, Some(event)).is_err());
        row.start = "10:00".into();
        assert!(parse(row.clone()).is_err());
        row.end = "11:00".into();
        assert_eq!(
            edited(&rows, -1, Some(parse(row.clone()).unwrap()))
                .unwrap()
                .len(),
            2
        );
        row.title = "   ".into();
        assert!(parse(row).is_err());
    }

    #[test]
    fn persists_edits_deletes_and_preserves_a_corrupt_file() -> Result<()> {
        let directory = PathBuf::from("target").join(format!(
            "events-test-{}-{}",
            std::process::id(),
            Local::now().timestamp_micros()
        ));
        fs::create_dir(&directory)?;
        let path = directory.join("calendar.events.json");
        let mut row = input();
        let rows = edited(&[], -1, Some(parse(row.clone())?))?;
        save(&path, &rows)?;
        assert_eq!(load(&path)?.0, rows);
        row.all_day = true;
        let rows = edited(&rows, 0, Some(parse(row)?))?;
        save(&path, &rows)?;
        assert_eq!(load(&path)?.0[0].times, None);
        save(&path, &edited(&rows, 0, None)?)?;
        assert!(load(&path)?.0.is_empty());
        fs::write(&path, b"[")?;
        assert!(!load(&path)?.1.is_empty());
        let backup = fs::read_dir(&directory)?
            .next()
            .ok_or("Missing backup")??
            .path();
        assert_eq!(fs::read(&backup)?, b"[");
        fs::remove_file(backup)?;
        fs::remove_dir(directory)?;
        Ok(())
    }
}
