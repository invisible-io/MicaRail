//! Session-only history and a four-slot toast queue. D-Bus remains on SlintLu's worker.
use crate::{
    Controls, Inbox, Notice, Notices, Result, Theme,
    config::{Config, Edge},
};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use slintlu::{
    Anchors, ExclusiveZone, KeyboardMode, LayerConfig, Margins, SurfaceRole,
    dbus::notifications::{
        self, CloseReason, Notification, NotificationEvent, NotificationHandle, Urgency,
    },
};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

const LIMIT: usize = 100;
const SLOTS: usize = 4;
struct Entry {
    key: u64,
    remote: Option<u32>,
    row: Notice,
    action: Option<String>,
    created: Instant,
    unread: bool,
    transient: bool,
    toast: bool,
    remaining: Option<Duration>,
    started: Option<Instant>,
    timer: Timer,
}

impl Entry {
    fn pause(&mut self) {
        self.timer.stop();
        if let (Some(t), Some(left)) = (self.started.take(), self.remaining.as_mut()) {
            *left = left.saturating_sub(t.elapsed());
        }
    }

    fn resume(&mut self) {
        if self.started.is_some() || self.row.closing {
            return;
        }
        if let Some(left) = self.remaining {
            let key = self.key;
            self.started = Some(Instant::now());
            self.timer.start(TimerMode::SingleShot, left, move || {
                with_center(|c| c.close(key, CloseReason::Expired))
            });
        }
    }
}

pub struct Center {
    window: Notices,
    handle: Option<NotificationHandle>,
    status: &'static str,
    rows: Rc<VecModel<Notice>>,
    entries: Vec<Entry>,
    next: u64,
    quiet: bool,
    collapsed: std::collections::HashSet<slint::SharedString>,
    controls: Option<slint::Weak<Controls>>,
    history: Rc<VecModel<Notice>>,
}

fn with_center(f: impl FnOnce(&mut Center) -> Result<()>) {
    crate::with_app(|app| f(&mut app.notices));
}

fn timeout(n: &Notification) -> u32 {
    n.timeout.unwrap_or(match n.urgency {
        Urgency::Low => 3500,
        Urgency::Normal => 6000,
        Urgency::Critical => 0,
    })
}

fn short(text: &str, limit: usize) -> slint::SharedString {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(limit)
        .collect::<String>()
        .into()
}

fn relative(elapsed: Duration, language: i32) -> String {
    match elapsed.as_secs() {
        0..60 => crate::i18n::status(language, "Just now"),
        s @ 60..3600 => crate::i18n::format(language, "{0} min ago", &(s / 60).to_string(), ""),
        s @ 3600..86400 => crate::i18n::format(language, "{0} h ago", &(s / 3600).to_string(), ""),
        s => crate::i18n::format(language, "{0} d ago", &(s / 86400).to_string(), ""),
    }
}

fn connect() -> zbus::Result<NotificationHandle> {
    notifications::serve(false, |event| {
        let _ = slint::invoke_from_event_loop(move || {
            with_center(|center| match event {
                NotificationEvent::Notify(n) => center.post(n, true),
                NotificationEvent::Closed(id) => {
                    if let Some(key) = center.remote_key(id) {
                        center.close(key, CloseReason::Closed)?;
                    }
                    Ok(())
                }
            })
        });
    })
}

fn dismiss(key: slint::SharedString) {
    if let Ok(key) = key.parse() {
        with_center(|c| c.close(key, CloseReason::Dismissed));
    }
}
fn invoke(key: slint::SharedString, primary: bool) {
    if let Ok(key) = key.parse::<u64>() {
        with_center(|c| {
            if let Some(e) = c.entries.iter().find(|e| e.key == key && !e.row.closing)
                && let (Some(id), Some(handle)) = (e.remote, &c.handle)
                && let Some(action) = if primary && e.row.primary {
                    Some("default")
                } else {
                    e.action.as_deref()
                }
            {
                handle.invoke_action(id, action);
                c.close(key, CloseReason::Dismissed)?;
            }
            Ok(())
        })
    }
}

impl Center {
    pub fn start(c: &Config, live: bool, required: bool) -> Result<Self> {
        let window = Notices::new()?;
        let rows = Rc::new(VecModel::default());
        window.set_rows(ModelRc::from(rows.clone()));
        let mut handle = None;
        let mut status = "Local messages only";
        if live {
            if required {
                // Explicit strict startup must fail before entering the event loop.
                handle = Some(
                    std::thread::Builder::new()
                        .spawn(connect)?
                        .join()
                        .map_err(|_| "Notification worker stopped")??,
                );
                status = "Receiving desktop notifications";
            } else {
                status = "Connecting to the desktop…";
                std::thread::Builder::new()
                    .name("notice-connect".into())
                    .spawn(|| {
                        let result = connect();
                        let _ = slint::invoke_from_event_loop(move || {
                            crate::with_app(|app| {
                                let center = &mut app.notices;
                                center.status = match result {
                                    Ok(handle) => {
                                        center.handle = Some(handle);
                                        "Receiving desktop notifications"
                                    }
                                    Err(zbus::Error::NameTaken) => {
                                        "Another service handles desktop notifications"
                                    }
                                    Err(_) => "Desktop notifications unavailable · local only",
                                };
                                if let Some(dialog) = &app.dialog {
                                    dialog.set_receiving(center.receiving());
                                }
                                center.sync();
                                Ok(())
                            })
                        });
                    })?;
            }
        }
        window.on_dismiss(dismiss);
        window.on_invoke(invoke);
        window.on_hover(|key, over| {
            if let Ok(key) = key.parse::<u64>() {
                with_center(|c| {
                    if let Some(e) = c
                        .entries
                        .iter_mut()
                        .find(|e| e.key == key && e.toast && !e.row.closing)
                    {
                        if over {
                            e.pause();
                        } else {
                            e.resume();
                        }
                    }
                    Ok(())
                });
            }
        });
        let center = Self {
            window,
            rows,
            handle,
            status,
            entries: Vec::new(),
            next: 0,
            quiet: false,
            collapsed: Default::default(),
            controls: None,
            history: Rc::new(VecModel::default()),
        };
        center.style(c)?;
        Ok(center)
    }

    pub fn receiving(&self) -> bool {
        self.handle.is_some()
    }
    pub fn preview() {
        with_center(|c| {
            c.message(
                "Notification preview",
                "This local example closes in six seconds.",
            )
        })
    }

    pub fn message(&mut self, summary: &str, body: &str) -> Result<()> {
        let language = self.window.global::<Theme>().get_language();
        self.local(
            &crate::i18n::status(language, summary),
            &crate::i18n::status(language, body),
        )
    }

    pub fn local(&mut self, summary: &str, body: &str) -> Result<()> {
        self.post(
            Notification {
                app_name: "MicaRail".into(),
                summary: summary.into(),
                body: body.into(),
                ..Default::default()
            },
            false,
        )
    }

    pub fn bind(&mut self, window: &Controls) {
        self.controls = Some(window.as_weak());
        let view = window.global::<Inbox>();
        view.set_rows(ModelRc::from(self.history.clone()));
        view.on_fold(|app| {
            with_center(|c| {
                if !c.collapsed.remove(&app) {
                    c.collapsed.insert(app);
                }
                c.sync();
                Ok(())
            })
        });
        view.on_invoke(invoke);
        view.on_dismiss(dismiss);
        view.on_refresh(|| {
            with_center(|c| {
                c.sync();
                Ok(())
            })
        });
        view.on_clear(|| {
            with_center(|c| {
                let keys = c.entries.iter().map(|e| e.key).collect::<Vec<_>>();
                for key in keys {
                    c.close(key, CloseReason::Dismissed)?;
                }
                Ok(())
            })
        });
        view.on_toggle(|| {
            with_center(|c| {
                c.quiet = !c.quiet;
                if c.quiet {
                    let keys = c
                        .entries
                        .iter()
                        .filter(|e| e.toast)
                        .map(|e| e.key)
                        .collect::<Vec<_>>();
                    for key in keys {
                        c.close(key, CloseReason::Expired)?;
                    }
                }
                c.sync();
                Ok(())
            })
        });
        self.sync();
    }
    pub fn style(&self, c: &Config) -> Result<()> {
        c.apply_colors(self.window.global::<Theme>());
        let output = slintlu::outputs()
            .into_iter()
            .find(|o| c.output.as_ref().is_none_or(|name| name == &o.name))
            .ok_or("Notification output unavailable")?;
        slintlu::window_for(self.window.window())
            .ok_or("Missing notification layer")?
            .set_role(SurfaceRole::Layer(LayerConfig {
                namespace: "micarail-notifications".into(),
                output: Some(output.id),
                anchors: Anchors {
                    top: true,
                    right: true,
                    left: false,
                    bottom: false,
                },
                margins: Margins {
                    top: if c.edge == Edge::Top {
                        c.margin + c.height + 8
                    } else {
                        12
                    },
                    right: 12,
                    ..Default::default()
                },
                keyboard: KeyboardMode::None,
                exclusive_zone: ExclusiveZone::Normal,
                layer: slintlu::Layer::Overlay,
            }));
        Ok(())
    }
    fn remote_key(&self, id: u32) -> Option<u64> {
        self.entries
            .iter()
            .find(|e| e.remote == Some(id))
            .map(|e| e.key)
    }

    fn sync(&mut self) {
        let Some(window) = self.controls.as_ref().and_then(slint::Weak::upgrade) else {
            return;
        };
        let view = window.global::<Inbox>();
        view.set_status(self.status.into());
        view.set_quiet(self.quiet);
        if view.get_open() {
            let mut rows = Vec::new();
            for entry in &mut self.entries {
                entry.unread = false;
                if entry.transient {
                    continue;
                }
                let mut row = entry.row.clone();
                row.age = relative(
                    entry.created.elapsed(),
                    window.global::<Theme>().get_language(),
                )
                .into();
                rows.push(row);
            }
            rows.reverse();
            let mut groups = Vec::new();
            for row in &rows {
                if !groups.contains(&row.app) {
                    groups.push(row.app.clone());
                }
            }
            rows.sort_by_key(|r| groups.iter().position(|a| *a == r.app));
            self.collapsed.retain(|app| groups.contains(app));
            let mut previous = None;
            let mut count = 0;
            for row in rows.iter_mut().rev() {
                if previous.as_ref() != Some(&row.app) {
                    count = 0;
                }
                count += 1;
                row.count = count;
                row.folded = self.collapsed.contains(&row.app);
                previous = Some(row.app.clone());
            }
            previous = None;
            for row in &mut rows {
                row.header = previous.as_ref() != Some(&row.app);
                previous = Some(row.app.clone());
            }
            // Preserve row instances and their transitions during clock ticks and dismissals.
            for (i, row) in rows.into_iter().enumerate() {
                if self.history.row_data(i).is_some_and(|r| r.id == row.id) {
                    self.history.set_row_data(i, row);
                } else {
                    if let Some(old) = self.history.iter().position(|r| r.id == row.id) {
                        self.history.remove(old);
                    }
                    self.history.insert(i, row);
                }
            }
            let count = self.entries.iter().filter(|e| !e.transient).count();
            while self.history.row_count() > count {
                self.history.remove(count);
            }
        } else {
            self.history.set_vec(Vec::new());
        }
        view.set_unread(
            self.entries
                .iter()
                .filter(|e| e.unread && !e.transient)
                .count() as i32,
        );
    }

    fn post(&mut self, n: Notification, remote: bool) -> Result<()> {
        self.next = self.next.wrapping_add(1);
        let key = self.next;
        let action = n.actions.iter().find(|a| a.0 != "default");
        let row = Notice {
            id: key.to_string().into(),
            app: short(
                if n.app_name.is_empty() {
                    "Application"
                } else {
                    &n.app_name
                },
                100,
            ),
            summary: short(&n.summary, 200),
            body: short(&n.body, 2048),
            severity: match n.urgency {
                Urgency::Low => 0,
                Urgency::Normal => 1,
                Urgency::Critical => 2,
            },
            primary: n.actions.iter().any(|a| a.0 == "default"),
            action: action.map(|a| short(&a.1, 100)).unwrap_or_default(),
            ..Default::default()
        };
        let delay = timeout(&n);
        let mut entry = Entry {
            key,
            remote: remote.then_some(n.id),
            row,
            action: action.map(|a| a.0.clone()),
            created: Instant::now(),
            unread: true,
            transient: n.transient,
            toast: !self.quiet,
            remaining: (delay > 0).then(|| Duration::from_millis(delay.into())),
            started: None,
            timer: Timer::default(),
        };
        if remote && let Some(i) = self.entries.iter().position(|e| e.remote == Some(n.id)) {
            let old = self.entries.remove(i);
            if let Some(slot) = self.slot(old.key) {
                if entry.toast {
                    self.rows.set_row_data(slot, entry.row.clone());
                    entry.resume();
                } else {
                    self.rows.remove(slot);
                }
            }
        }
        if self.entries.len() >= LIMIT {
            let old = self.entries.remove(0);
            if let Some(slot) = self.slot(old.key) {
                self.rows.remove(slot);
            }
            if let (Some(id), Some(handle)) = (old.remote, &self.handle) {
                handle.close(id, CloseReason::Undefined);
            }
        }
        self.entries.push(entry);
        if self.quiet {
            self.finish(key, CloseReason::Expired)?;
        } else {
            self.fill()?;
        }
        Ok(())
    }

    fn slot(&self, key: u64) -> Option<usize> {
        let id = key.to_string();
        self.rows.iter().position(|r| r.id.as_str() == id)
    }

    fn fill(&mut self) -> Result<()> {
        for i in 0..self.entries.len() {
            if self.rows.row_count() >= SLOTS || self.quiet {
                break;
            }
            let e = &self.entries[i];
            if e.toast && !e.row.closing && self.slot(e.key).is_none() {
                self.rows.push(e.row.clone());
                self.entries[i].resume();
            }
        }
        if self.rows.row_count() == 0 {
            if self.window.window().is_visible() {
                self.window.hide()?;
            }
        } else if !self.window.window().is_visible() {
            self.window.show()?;
        }
        self.sync();
        Ok(())
    }

    fn close(&mut self, key: u64, reason: CloseReason) -> Result<()> {
        let slot = self.slot(key);
        let Some(e) = self.entries.iter_mut().find(|e| e.key == key) else {
            return Ok(());
        };
        if e.row.closing && reason == CloseReason::Expired {
            return Ok(());
        }
        e.pause();
        let animated = self.window.global::<Theme>().get_motion() && (slot.is_some() || !e.toast);
        if !animated || e.row.closing {
            return self.finish(key, reason);
        }
        e.row.closing = true;
        if let Some(slot) = slot {
            self.rows.set_row_data(slot, e.row.clone());
        }
        e.timer.start(
            TimerMode::SingleShot,
            Duration::from_millis(self.window.global::<Theme>().get_exit_time() as u64),
            move || with_center(|c| c.finish(key, reason)),
        );
        if reason != CloseReason::Expired {
            self.sync();
        }
        Ok(())
    }

    fn finish(&mut self, key: u64, reason: CloseReason) -> Result<()> {
        if let Some(slot) = self.slot(key) {
            self.rows.remove(slot);
        }
        if let Some(i) = self.entries.iter().position(|e| e.key == key) {
            let e = &mut self.entries[i];
            if let (Some(id), Some(handle)) = (e.remote.take(), &self.handle) {
                handle.close(id, reason);
            }
            if reason == CloseReason::Expired && !e.transient {
                e.toast = false;
                e.row.closing = false;
                e.row.primary = false;
                e.row.action = Default::default();
                e.action = None;
            } else {
                self.entries.remove(i);
            }
        }
        self.fill()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sticky_and_critical_notices_do_not_get_default_expiry() {
        let mut n = Notification::default();
        assert_eq!(timeout(&n), 6000);
        n.urgency = Urgency::Critical;
        assert_eq!(timeout(&n), 0);
        n.timeout = Some(1200);
        assert_eq!(timeout(&n), 1200);
        n.urgency = Urgency::Normal;
        n.timeout = Some(0);
        assert_eq!(timeout(&n), 0);
    }
}

#[test]
fn history_and_toasts_are_bounded_and_transients_do_not_survive_expiry() {
    let _window = crate::popup::test_window();
    let window = Notices::new().unwrap();
    let rows = Rc::new(VecModel::default());
    window.set_rows(ModelRc::from(rows.clone()));
    let mut c = Center {
        window,
        rows,
        handle: None,
        status: "",
        entries: Vec::new(),
        next: 0,
        quiet: false,
        collapsed: Default::default(),
        controls: None,
        history: Rc::new(VecModel::default()),
    };
    for id in 1..=5 {
        c.post(
            Notification {
                id,
                ..Default::default()
            },
            true,
        )
        .unwrap();
    }
    assert_eq!(c.rows.row_count(), SLOTS);
    assert!(c.entries[4].started.is_none());
    c.entries[0].pause();
    assert!(c.entries[0].started.is_none());
    c.entries[0].resume();
    c.close(1, CloseReason::Expired).unwrap();
    assert_eq!(c.entries.len(), 5);
    assert!(c.entries[4].started.is_some());
    assert_eq!(c.remote_key(1), None);
    c.post(
        Notification {
            id: 2,
            transient: true,
            ..Default::default()
        },
        true,
    )
    .unwrap();
    assert_eq!(c.entries.len(), 5);
    c.close(c.next, CloseReason::Expired).unwrap();
    assert_eq!(c.entries.len(), 4);
    c.quiet = true;
    for _ in 0..=LIMIT {
        c.local("Reminder", "").unwrap();
    }
    assert_eq!(c.entries.len(), LIMIT);
    assert_eq!(c.rows.row_count(), 0);
    assert_eq!(relative(Duration::from_secs(125), 1), "2 min ago");
}
