//! Each radio gets a lazy, serial worker for the lifetime of the popup. No system handles cross into Slint.
use crate::{Controls, RadioAction, RadioRow, Wireless};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

pub type Result<T> = std::result::Result<T, &'static str>;

#[derive(Default, Clone)]
pub struct State {
    pub adapter: String,
    pub enabled: bool,
    pub hard_blocked: bool,
    pub rows: Vec<Row>,
    pub status: String,
}

#[derive(Default, Clone)]
pub struct Row {
    pub id: String,
    pub icon: String,
    pub title: String,
    pub subtitle: String,
    pub details: Vec<(&'static str, String)>,
    pub profile: String,
    pub signal: i32,
    pub secured: bool,
    pub connected: bool,
}

pub struct Request {
    sequence: i32,
    pub action: RadioAction,
    pub turn_on: bool,
    pub id: String,
    pub input: String,
}

impl State {
    pub fn selected(&self, request: &Request) -> Result<&Row> {
        self.rows
            .iter()
            .find(|r| r.id == request.id)
            .ok_or("Selection unavailable. Scan again")
    }

    fn render(self, ui: &Controls, error: Option<&str>) {
        let view = ui.global::<Wireless>();
        view.set_enabled(self.enabled);
        view.set_present(!self.adapter.is_empty());
        view.set_hard_blocked(self.hard_blocked);
        view.set_status(error.unwrap_or(&self.status).into());
        view.set_failed(error.is_some());
        view.set_busy(false);
        let rows = self
            .rows
            .into_iter()
            .map(|r| RadioRow {
                id: r.id.into(),
                title: r.title.into(),
                subtitle: r.subtitle.into(),
                details: ModelRc::new(VecModel::from(
                    r.details
                        .into_iter()
                        .map(|(label, value)| crate::RadioDetail {
                            label: label.into(),
                            value: value.into(),
                        })
                        .collect::<Vec<_>>(),
                )),
                icon: match r.icon.as_str() {
                    "input-keyboard" => crate::GlyphKind::Keyboard,
                    "input-mouse" | "input-touchpad" => crate::GlyphKind::Mouse,
                    "audio-headset" | "audio-headphones" => crate::GlyphKind::Headphones,
                    "audio-card" | "audio-speakers" => crate::GlyphKind::Volume,
                    "phone" => crate::GlyphKind::Phone,
                    "computer" => crate::GlyphKind::Monitor,
                    _ => crate::GlyphKind::Bluetooth,
                },
                signal: r.signal,
                secured: r.secured,
                connected: r.connected,
                saved: !r.profile.is_empty(),
            })
            .collect::<Vec<_>>();
        // Keep the visible detail on the same identity, never on an index
        // that might move as signal strength changes. An editing form owns
        // its own draft and is not replaced by a background snapshot.
        if !view.get_editing() && !view.get_confirming() {
            let selected = view.get_selected().id;
            if !selected.is_empty() {
                if let Some(row) = rows.iter().find(|row| row.id == selected) {
                    view.set_selected(row.clone());
                } else {
                    view.set_selected(Default::default());
                }
            }
        }
        let current = view.get_rows();
        if current.row_count() == rows.len()
            && current.iter().zip(&rows).all(|(old, new)| old.id == new.id)
        {
            for (i, row) in rows.into_iter().enumerate() {
                current.set_row_data(i, row);
            }
        } else {
            view.set_rows(ModelRc::new(VecModel::from(rows)));
        }
    }
}

fn settings_action(action: RadioAction) -> bool {
    matches!(
        action,
        RadioAction::Dns | RadioAction::Address | RadioAction::Privacy
    )
}

struct Reply {
    sequence: i32,
    action: RadioAction,
    id: String,
    snapshot: State,
    action_error: Option<&'static str>,
    read_error: Option<&'static str>,
}

impl Reply {
    fn render(self, ui: &Controls, bluetooth: bool) {
        let view = ui.global::<Wireless>();
        if view.get_sequence() != self.sequence
            || !ui.get_radio_open()
            || view.get_bluetooth() != bluetooth
            || (self.action == RadioAction::Poll && view.get_busy())
        {
            return;
        }
        if settings_action(self.action) && view.get_editing() {
            if view.get_setting() != self.action || view.get_selected().id.as_str() != self.id {
                return;
            }
            if let Some(error) = self.action_error {
                view.set_form_error(error.into());
            } else {
                view.set_editing(false);
                view.set_draft("".into());
                view.set_form_error("".into());
                view.set_selected(Default::default());
            }
        }
        // An action may succeed even if refreshing the resulting state fails.
        // The form is driven only by the correlated action's own result.
        self.snapshot
            .render(ui, self.action_error.or(self.read_error));
    }
}

enum Submission {
    Accepted,
    SkippedPoll,
    Full,
    Closed,
}

struct Worker {
    tx: mpsc::SyncSender<Request>,
    poll_pending: Arc<AtomicBool>,
}

impl Worker {
    fn send(&self, request: Request) -> Submission {
        let poll = request.action == RadioAction::Poll;
        if poll && self.poll_pending.swap(true, Ordering::AcqRel) {
            return Submission::SkippedPoll;
        }
        match self.tx.try_send(request) {
            Ok(()) => Submission::Accepted,
            Err(error) => {
                if poll {
                    self.poll_pending.store(false, Ordering::Release);
                }
                match error {
                    mpsc::TrySendError::Full(_) => Submission::Full,
                    mpsc::TrySendError::Disconnected(_) => Submission::Closed,
                }
            }
        }
    }
}

fn worker(ui: &Controls, bluetooth: bool) -> std::io::Result<Worker> {
    // A poll may occupy the worker while an explicit action is queued.
    // Rapid close/reopen cannot grow the command queue without bound.
    let (tx, rx) = mpsc::sync_channel::<Request>(2);
    let poll_pending = Arc::new(AtomicBool::new(false));
    let pending = poll_pending.clone();
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name(if bluetooth {
            "bluez".into()
        } else {
            "network-manager".into()
        })
        .spawn(move || {
            let mut state = State::default();
            while let Ok(request) = rx.recv() {
                let poll = request.action == RadioAction::Poll;
                let action_error = if poll {
                    None
                } else if bluetooth {
                    crate::bluetooth::act(&state, &request).err()
                } else {
                    crate::wifi::act(&state, &request).err()
                };
                let Request {
                    sequence,
                    action,
                    id,
                    input,
                    ..
                } = request;
                // Drop the request input (which can be a password) here.
                drop(input);
                let result = if bluetooth {
                    crate::bluetooth::read()
                } else {
                    crate::wifi::read()
                };
                let read_error = result.as_ref().err().copied();
                // Keep the last known snapshot for a failed operation. If the
                // read failed after a successful mutation, invalidate it.
                let snapshot = match result {
                    Ok(snapshot) => {
                        state = snapshot.clone();
                        snapshot
                    }
                    Err(_) if action_error.is_some() => state.clone(),
                    Err(_) => {
                        state = State::default();
                        state.clone()
                    }
                };
                let reply = Reply {
                    sequence,
                    action,
                    id,
                    snapshot,
                    action_error,
                    read_error,
                };
                let completed = pending.clone();
                if weak
                    .upgrade_in_event_loop(move |ui| {
                        if poll {
                            // Release even a superseded poll's slot. Do not
                            // change the newer explicit command's busy state.
                            completed.store(false, Ordering::Release);
                        }
                        reply.render(&ui, bluetooth);
                    })
                    .is_err()
                {
                    if poll {
                        pending.store(false, Ordering::Release);
                    }
                    break;
                }
            }
        })?;
    Ok(Worker { tx, poll_pending })
}

pub fn bind(ui: &Controls, demo: bool) {
    let workers = std::cell::RefCell::new([None, None]);
    let weak = ui.as_weak();
    ui.global::<Wireless>()
        .on_request(move |action, id, input| {
            let Some(ui) = weak.upgrade() else { return };
            let view = ui.global::<Wireless>();
            if !ui.get_radio_open() || (view.get_busy() && action != RadioAction::Refresh) {
                return;
            }
            let poll = action == RadioAction::Poll;
            if poll && (view.get_failed() || !view.get_selected().id.is_empty()) {
                return;
            }
            if demo {
                view.set_status("Radio controls are disabled in demo mode".into());
                return;
            }
            let bluetooth = view.get_bluetooth();
            if action == RadioAction::Refresh {
                view.set_rows(ModelRc::default());
                view.set_present(false);
                view.set_enabled(false);
            }
            // Periodic reads share the current explicit action generation.
            // They can never supersede each other or an explicit command.
            let sequence = if poll {
                view.get_sequence()
            } else {
                let sequence = view.get_sequence().wrapping_add(1);
                view.set_sequence(sequence);
                view.set_failed(false);
                view.set_form_error("".into());
                sequence
            };
            let request = Request {
                sequence,
                action,
                turn_on: !view.get_enabled(),
                id: id.to_string(),
                input: input.to_string(),
            };
            let mut workers = workers.borrow_mut();
            let slot = &mut workers[usize::from(bluetooth)];
            if slot.is_none() {
                *slot = worker(&ui, bluetooth).ok();
            }
            let outcome = slot
                .as_ref()
                .map_or(Submission::Closed, |worker| worker.send(request));
            let error = match outcome {
                Submission::Accepted => None,
                Submission::SkippedPoll => return,
                Submission::Full if poll => return,
                Submission::Full => Some("Radio service is busy. Try again."),
                Submission::Closed => {
                    *slot = None;
                    Some("Device service stopped. Reopen controls")
                }
            };
            if let Some(error) = error {
                view.set_busy(false);
                view.set_failed(true);
                view.set_status(error.into());
                if settings_action(action) && view.get_editing() {
                    view.set_form_error(error.into());
                }
                return;
            }
            if poll {
                return;
            }
            view.set_busy(true);
            view.set_status(
                match action {
                    RadioAction::Toggle if bluetooth && !view.get_enabled() => {
                        "Turning Bluetooth on…"
                    }
                    RadioAction::Toggle if bluetooth => "Turning Bluetooth off…",
                    RadioAction::Connect => "Connecting…",
                    RadioAction::Pair => "Pairing… Check for a desktop confirmation",
                    RadioAction::Scan => "Scanning…",
                    RadioAction::Refresh => "Checking adapter…",
                    _ => "Updating…",
                }
                .into(),
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::{
        LogicalSize, Model,
        platform::{Key, WindowEvent},
    };
    fn request(sequence: i32, action: RadioAction) -> Request {
        Request {
            sequence,
            action,
            turn_on: true,
            id: String::new(),
            input: String::new(),
        }
    }

    #[test]
    fn slow_poll_occupies_one_slot_and_never_supersedes_a_command() {
        let (tx, rx) = mpsc::sync_channel(2);
        let pending = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            tx,
            poll_pending: pending.clone(),
        };
        assert!(matches!(
            worker.send(request(10, RadioAction::Poll)),
            Submission::Accepted
        ));
        let in_flight = rx.try_recv().unwrap();
        assert_eq!(in_flight.sequence, 10);
        // Simulate arbitrary numbers of timer ticks while a read exceeds 12s.
        for _ in 0..100 {
            assert!(matches!(
                worker.send(request(10, RadioAction::Poll)),
                Submission::SkippedPoll
            ));
        }
        assert!(rx.try_recv().is_err());
        assert!(matches!(
            worker.send(request(11, RadioAction::Scan)),
            Submission::Accepted
        ));
        assert!(matches!(
            worker.send(request(11, RadioAction::Poll)),
            Submission::SkippedPoll
        ));
        pending.store(false, Ordering::Release);
        let command = rx.try_recv().unwrap();
        assert_eq!(command.action, RadioAction::Scan);
        assert_eq!(command.sequence, 11);
        assert!(rx.try_recv().is_err());
        assert!(matches!(
            worker.send(request(11, RadioAction::Poll)),
            Submission::Accepted
        ));
    }

    fn fixture() -> State {
        State {
            adapter: "demo-adapter".into(),
            enabled: true,
            rows: vec![Row {
                id: "fixture-network".into(),
                title: "Fixture".into(),
                connected: true,
                profile: "demo-profile".into(),
                ..Default::default()
            }],
            status: "Fixture snapshot".into(),
            ..Default::default()
        }
    }

    #[test]
    fn delayed_poll_updates_current_generation_but_not_an_explicit_command() -> crate::Result<()> {
        let _window = crate::popup::test_window();
        let ui = Controls::new()?;
        ui.set_radio_open(true);
        let view = ui.global::<Wireless>();
        view.set_sequence(5);
        let reply = |sequence| Reply {
            sequence,
            action: RadioAction::Poll,
            id: String::new(),
            snapshot: fixture(),
            action_error: None,
            read_error: None,
        };
        reply(5).render(&ui, false);
        assert_eq!(view.get_rows().row_count(), 1);
        view.set_sequence(6);
        view.set_busy(true);
        view.set_status("Scanning…".into());
        reply(5).render(&ui, false);
        assert!(view.get_busy());
        assert_eq!(view.get_status(), "Scanning…");
        Ok(())
    }

    #[test]
    fn manual_network_drafts_survive_failure_and_only_matching_success_clears_them()
    -> crate::Result<()> {
        use slint::{LogicalPosition, platform::PointerEventButton};
        use std::{cell::RefCell, rc::Rc};
        let window = crate::popup::test_window();
        let ui = Controls::new()?;
        ui.global::<crate::Theme>().set_motion(false);
        ui.show()?;
        window.set_size(LogicalSize::new(400., 536.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        ui.set_radio_open(true);
        slint::platform::update_timers_and_animations();
        let view = ui.global::<Wireless>();
        fixture().render(&ui, None);
        view.set_selected(view.get_rows().row_data(0).unwrap());
        view.set_setting(RadioAction::Dns);
        view.set_editing(true);
        let submitted = Rc::new(RefCell::new(Vec::new()));
        let log = submitted.clone();
        let weak = ui.as_weak();
        view.on_request(move |action, id, input| {
            let ui = weak.unwrap();
            let view = ui.global::<Wireless>();
            view.set_sequence(view.get_sequence().wrapping_add(1));
            view.set_busy(true);
            log.borrow_mut().push((action, id, input));
        });
        slint::platform::update_timers_and_animations();
        let button = PointerEventButton::Left;
        let pos = LogicalPosition::new(100., 238.);
        window.dispatch_event(WindowEvent::PointerPressed {
            position: pos,
            button,
        });
        window.dispatch_event(WindowEvent::PointerReleased {
            position: pos,
            button,
        });
        let key = |text: slint::SharedString| {
            window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text });
        };
        for c in ["b", "a", "d"] {
            key(c.into());
        }
        assert_eq!(view.get_draft(), "bad");
        key(Key::Return.into());
        assert_eq!(submitted.borrow().len(), 1);
        assert_eq!(submitted.borrow()[0].2, "bad");
        assert!(view.get_editing() && view.get_busy());
        assert_eq!(view.get_draft(), "bad");
        let reply = |sequence, action_error, read_error| Reply {
            sequence,
            action: RadioAction::Dns,
            id: "fixture-network".into(),
            snapshot: fixture(),
            action_error,
            read_error,
        };
        reply(1, Some("Enter IPv4 DNS servers separated by commas"), None).render(&ui, false);
        assert!(!view.get_busy() && view.get_editing());
        assert_eq!(view.get_selected().id, "fixture-network");
        assert_eq!(view.get_draft(), "bad");
        assert_eq!(
            view.get_form_error(),
            "Enter IPv4 DNS servers separated by commas"
        );
        view.set_sequence(2);
        view.set_busy(true);
        view.set_draft("192.0.2.53".into());
        reply(1, None, None).render(&ui, false);
        assert!(view.get_busy() && view.get_editing());
        assert_eq!(view.get_draft(), "192.0.2.53");
        Reply {
            sequence: 2,
            action: RadioAction::Dns,
            id: "a-different-network".into(),
            snapshot: fixture(),
            action_error: None,
            read_error: None,
        }
        .render(&ui, false);
        assert!(view.get_editing() && view.get_busy());
        assert_eq!(view.get_draft(), "192.0.2.53");
        reply(2, None, Some("NetworkManager did not respond")).render(&ui, false);
        assert!(!view.get_editing() && !view.get_busy());
        assert!(view.get_draft().is_empty() && view.get_selected().id.is_empty());
        assert_eq!(view.get_status(), "NetworkManager did not respond");
        // The IPv4 form follows identical failure semantics.
        view.set_selected(view.get_rows().row_data(0).unwrap());
        view.set_setting(RadioAction::Address);
        view.set_editing(true);
        view.set_draft("invalid-address".into());
        view.set_sequence(3);
        Reply {
            sequence: 3,
            action: RadioAction::Address,
            id: "fixture-network".into(),
            snapshot: fixture(),
            action_error: Some("Enter an IPv4 address/prefix and gateway"),
            read_error: None,
        }
        .render(&ui, false);
        assert_eq!(view.get_draft(), "invalid-address");
        assert!(view.get_editing());
        key(Key::Escape.into());
        assert!(!view.get_editing());
        assert!(view.get_draft().is_empty());
        Ok(())
    }

    #[test]
    fn escape_unwinds_network_settings_and_confirmation_before_the_list() -> crate::Result<()> {
        let window = crate::popup::test_window();
        let ui = Controls::new()?;
        ui.show()?;
        window.set_size(LogicalSize::new(400., 536.));
        ui.set_radio_open(true);
        slint::platform::update_timers_and_animations();
        let view = ui.global::<Wireless>();
        let esc = || {
            window.dispatch_event(WindowEvent::KeyPressed {
                text: Key::Escape.into(),
            })
        };
        let mut config = crate::Config::parse(crate::config::DEFAULT).unwrap();
        config.motion = false;
        for bluetooth in [false, true] {
            config.light = bluetooth;
            config.apply_colors(ui.global::<crate::Theme>());
            view.set_bluetooth(bluetooth);
            let mut rows = Vec::new();
            for i in 0..3 {
                let (title, subtitle, details) = if bluetooth {
                    let name = ["Studio headphones", "Keyboard", "Travel speaker"][i];
                    let status = ["Connected   ·   Battery 78%", "Paired", "Discovered"][i];
                    (
                        name,
                        status,
                        vec![
                            ("Type", ["Headphones", "Keyboard", "Speaker"][i].into()),
                            ("Address", "00:00:00:00:00:01".into()),
                        ],
                    )
                } else {
                    let name = ["Garden", "Atrium", "Guest"][i];
                    let status = [
                        "Connected   ·   94%   ·   5 GHz   ·   WPA2",
                        "70%   ·   6 GHz   ·   WPA3",
                        "30%   ·   2.4 GHz   ·   Open",
                    ][i];
                    let mut details = vec![
                        ("BSSID", "00:00:00:00:00:01".into()),
                        ("Channel", ["36", "33", "1"][i].into()),
                        ("Security", ["WPA2", "WPA3", "Open"][i].into()),
                    ];
                    if i == 0 {
                        details.extend([
                            ("Standard", "Wi-Fi 6".into()),
                            ("MAC", "00:00:00:00:10:01".into()),
                            ("Link speed", "560 Mb/s".into()),
                            ("IPv4", "192.0.2.1/24".into()),
                            ("Gateway", "192.0.2.2".into()),
                            ("DNS", "192.0.2.2".into()),
                        ]);
                    }
                    (name, status, details)
                };
                rows.push(Row {
                    id: format!("demo{i}"),
                    title: title.into(),
                    icon: ["audio-headphones", "input-keyboard", "audio-card"][i].into(),
                    signal: [94, 70, 30][i],
                    subtitle: subtitle.into(),
                    details,
                    profile: if i == 0 || (bluetooth && i == 1) {
                        "test".into()
                    } else {
                        String::new()
                    },
                    connected: i == 0,
                    secured: !bluetooth && i != 2,
                });
            }
            State {
                adapter: "test".into(),
                hard_blocked: false,
                enabled: true,
                rows,
                status: if bluetooth {
                    "1 connected   ·   3 devices"
                } else {
                    "Connected to Garden"
                }
                .into(),
            }
            .render(&ui, None);
            let render = |screen: &str| -> image::ImageResult<()> {
                window.request_redraw();
                let mut pixels = vec![slint::Rgb8Pixel::default(); 400 * 536];
                window.draw_if_needed(|r| {
                    r.render(&mut pixels, 400);
                });
                assert!(pixels.iter().any(|p| p.r > 80 && p.g > 80));
                if std::env::var_os("MICARAIL_TEST_SNAPSHOTS").is_some() {
                    let bytes = pixels
                        .iter()
                        .flat_map(|p| [p.r, p.g, p.b])
                        .collect::<Vec<_>>();
                    image::save_buffer(
                        format!("target/radio-{bluetooth}-{screen}.png"),
                        &bytes,
                        400,
                        536,
                        image::ColorType::Rgb8,
                    )?;
                }
                Ok(())
            };
            render("list")?;
            view.set_selected(view.get_rows().row_data(0).unwrap());
            render("detail")?;
            if !bluetooth {
                view.set_setting(RadioAction::Dns);
                view.set_editing(true);
                render("dns")?;
                esc();
                assert!(!view.get_editing());
            }
            view.set_confirming(true);
            esc();
            assert!(!view.get_confirming() && !view.get_selected().id.is_empty());
            esc();
            assert!(view.get_selected().id.is_empty());
            view.set_selected(view.get_rows().row_data(1).unwrap());
            render("join")?;
            esc();
            assert!(ui.get_radio_open());
        }
        esc();
        assert!(!ui.get_radio_open());
        Ok(())
    }
}
