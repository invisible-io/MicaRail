//! Each radio gets a lazy, serial worker for the lifetime of the popup. No system handles cross into Slint.
use crate::{Controls, RadioAction, RadioRow, Wireless};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::sync::mpsc;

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

fn worker(ui: &Controls, bluetooth: bool) -> std::io::Result<mpsc::Sender<Request>> {
    let (tx, rx) = mpsc::channel::<Request>();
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
                let sequence = request.sequence;
                let poll = request.action == RadioAction::Poll;
                let error = if poll {
                    None
                } else if bluetooth {
                    crate::bluetooth::act(&state, &request).err()
                } else {
                    crate::wifi::act(&state, &request).err()
                };
                drop(request);
                let result = if bluetooth {
                    crate::bluetooth::read()
                } else {
                    crate::wifi::read()
                };
                let error = error.or(result.as_ref().err().copied());
                let snapshot = result.unwrap_or_default();
                if weak
                    .upgrade_in_event_loop({
                        let next = snapshot.clone();
                        move |ui| {
                            let view = ui.global::<Wireless>();
                            if view.get_sequence() == sequence
                                && ui.get_radio_open()
                                && view.get_bluetooth() == bluetooth
                                && (!poll || view.get_selected().id.is_empty())
                            {
                                next.render(&ui, error);
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
                state = snapshot;
            }
        })?;
    Ok(tx)
}

pub fn bind(ui: &Controls, demo: bool) {
    let workers = std::cell::RefCell::new([None, None]);
    let weak = ui.as_weak();
    ui.global::<Wireless>()
        .on_request(move |action, id, input| {
            let Some(ui) = weak.upgrade() else { return };
            let view = ui.global::<Wireless>();
            if view.get_busy() && action != RadioAction::Refresh {
                return;
            }
            let poll = action == RadioAction::Poll;
            view.set_failed(false);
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
            let sequence = view.get_sequence().wrapping_add(1);
            view.set_sequence(sequence);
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
            if slot.as_ref().is_none_or(|tx| tx.send(request).is_err()) {
                *slot = None;
                view.set_busy(false);
                view.set_failed(true);
                view.set_status("Device service stopped. Reopen controls".into());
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
