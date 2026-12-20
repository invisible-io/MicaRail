//! Desktop notifications and local previews. The existing notification daemon always has priority.
use crate::{
    Notice, Notices, Result, Theme,
    config::{Config, Edge},
};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use slintlu::{
    Anchors, ExclusiveZone, KeyboardMode, LayerConfig, Margins, SurfaceRole,
    dbus::notifications::{
        self, CloseReason, Notification, NotificationEvent, NotificationHandle, Urgency,
    },
};
use std::{rc::Rc, time::Duration};

struct Entry {
    id: u32,
    action: Option<String>,
    reason: Option<CloseReason>,
    expiry: Timer,
}

pub struct Center {
    window: Notices,
    handle: Option<NotificationHandle>,
    rows: Rc<VecModel<Notice>>,
    entries: Vec<Entry>,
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

impl Center {
    pub fn start(c: &Config, live: bool, required: bool) -> Result<Self> {
        let window = Notices::new()?;
        let rows = Rc::new(VecModel::default());
        window.set_rows(ModelRc::from(rows.clone()));
        let connect = || {
            notifications::serve(false, |event| {
                let _ = slint::invoke_from_event_loop(move || {
                    with_center(|center| match event {
                        NotificationEvent::Notify(n) => center.post(n),
                        NotificationEvent::Closed(id) => center.close(id, CloseReason::Closed),
                    })
                });
            })
        };
        let handle = if !live {
            None
        } else if required {
            Some(connect()?)
        } else {
            connect().ok()
        };
        window.on_dismiss(|key| {
            if let Ok(id) = key.parse() {
                with_center(|center| center.close(id, CloseReason::Dismissed))
            }
        });
        window.on_invoke(|key, primary| {
            if let Ok(id) = key.parse() {
                with_center(|center| {
                    if let Some(entry) = center
                        .entries
                        .iter()
                        .find(|e| e.id == id && e.reason.is_none())
                    {
                        if let Some(key) = if primary {
                            Some("default")
                        } else {
                            entry.action.as_deref()
                        } && let Some(handle) = &center.handle
                        {
                            handle.invoke_action(id, key);
                        }
                        center.close(id, CloseReason::Dismissed)?;
                    }
                    Ok(())
                })
            }
        });
        let center = Self {
            window,
            rows,
            handle,
            entries: Vec::new(),
        };
        center.style(c)?;
        Ok(center)
    }

    pub fn receiving(&self) -> bool {
        self.handle.is_some()
    }

    pub fn preview() {
        with_center(|center| {
            if center.entries.len() == 4 {
                return Ok(());
            }
            center.post(Notification {
                id: 0,
                app_name: "MicaRail".into(),
                summary: "Notification preview".into(),
                body: "This local example closes in six seconds.".into(),
                ..Default::default()
            })
        })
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

    fn post(&mut self, n: Notification) -> Result<()> {
        let id = n.id;
        let action = n.actions.iter().find(|a| a.0 != "default");
        let row = Notice {
            id: id.to_string().into(),
            app: short(&n.app_name, 100),
            summary: short(&n.summary, 200),
            body: short(&n.body, 512),
            severity: match n.urgency {
                Urgency::Low => 0,
                Urgency::Normal => 1,
                Urgency::Critical => 2,
            },
            closing: false,
            primary: n.actions.iter().any(|a| a.0 == "default"),
            action: action.map(|a| short(&a.1, 100)).unwrap_or_default(),
        };
        let entry = Entry {
            id,
            action: action.map(|a| a.0.clone()),
            expiry: Timer::default(),
            reason: None,
        };
        let delay = timeout(&n);
        if delay > 0 {
            entry.expiry.start(
                TimerMode::SingleShot,
                Duration::from_millis(delay.into()),
                move || with_center(|center| center.close(id, CloseReason::Expired)),
            );
        }
        if let Some(i) = self.entries.iter().position(|e| e.id == id) {
            self.entries[i] = entry;
            self.rows.set_row_data(i, row);
        } else {
            if self.entries.len() == 4 {
                self.entries[0].reason.get_or_insert(CloseReason::Undefined);
                self.remove(self.entries[0].id)?;
            }
            self.entries.push(entry);
            self.rows.push(row);
        }
        if !self.window.window().is_visible() {
            self.window.show()?;
        }
        Ok(())
    }

    fn close(&mut self, id: u32, reason: CloseReason) -> Result<()> {
        if let Some(i) = self
            .entries
            .iter()
            .position(|e| e.id == id && e.reason.is_none())
        {
            self.entries[i].reason = Some(reason);
            self.entries[i].expiry.stop();
            if !self.window.global::<Theme>().get_motion() {
                return self.remove(id);
            }
            // Keep the deadline with the entry. Replacement drops both old timers.
            self.entries[i].expiry.start(
                TimerMode::SingleShot,
                Duration::from_millis(130),
                move || with_center(|center| center.remove(id)),
            );
            if let Some(mut row) = self.rows.row_data(i) {
                row.closing = true;
                self.rows.set_row_data(i, row);
            }
        }
        Ok(())
    }

    fn remove(&mut self, id: u32) -> Result<()> {
        if let Some(i) = self.entries.iter().position(|e| e.id == id)
            && let Some(reason) = self.entries[i].reason
        {
            self.entries.remove(i);
            self.rows.remove(i);
            if id != 0
                && let Some(handle) = &self.handle
            {
                handle.close(id, reason);
            }
            if self.entries.is_empty() {
                self.window.hide()?;
            }
        }
        Ok(())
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
