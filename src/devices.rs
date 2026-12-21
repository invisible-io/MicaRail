//! Poll only the open media page. SlintLu's permanent watch cannot be unsubscribed.
use crate::lighting::Light;
use crate::{Controls, Playback, Result};
use slint::ComponentHandle;
use slintlu::audio::{DeviceKind, Pactl};
use slintlu::dbus::mpris::{MediaCommand, MediaPlayer, Mpris};
use std::{
    sync::{
        Arc, Weak,
        mpsc::{self, RecvTimeoutError},
    },
    time::Duration,
};

enum Request {
    Refresh,
    Transport(i32),
    Switch(DeviceKind, String),
    Level(DeviceKind, i32),
    Brightness(Light, i32),
}

fn display_time(seconds: f64) -> String {
    let seconds = seconds as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn render(view: &Playback<'_>, player: Option<&MediaPlayer>) {
    let Some(p) = player else {
        view.set_track("No active player".into());
        view.set_artist("Open an MPRIS player".into());
        view.set_available(false);
        view.set_next(false);
        view.set_previous(false);
        view.set_position("".into());
        view.set_playing(false);
        return;
    };
    view.set_available(true);
    view.set_track(
        if p.title.is_empty() {
            p.identity.as_str()
        } else {
            &p.title
        }
        .into(),
    );
    view.set_artist(
        if p.artist.is_empty() {
            p.album.as_str()
        } else {
            &p.artist
        }
        .into(),
    );
    view.set_playing(p.playing);
    view.set_next(p.can_go_next);
    view.set_previous(p.can_go_previous);
    if p.length > 0. {
        view.set_position(
            format!("{} / {}", display_time(p.position), display_time(p.length)).into(),
        );
        view.set_progress((p.position / p.length).clamp(0., 1.) as f32);
    } else {
        view.set_position("".into());
    }
}

fn kind(input: bool) -> DeviceKind {
    if input {
        DeviceKind::Input
    } else {
        DeviceKind::Output
    }
}

pub fn bind(window: &Controls, demo: bool) {
    let view = window.global::<Playback>();
    view.set_track(
        if demo {
            "Demo mode"
        } else {
            "Looking for players…"
        }
        .into(),
    );
    if demo {
        view.set_status("Playback and display changes are disabled".into());
        return;
    }
    let channel = std::rc::Rc::new(std::cell::RefCell::new(
        None::<(mpsc::SyncSender<Request>, Arc<()>)>,
    ));
    let tx = channel.clone();
    view.on_select_device(move |input, name| {
        if let Some((commands, _)) = tx.borrow().as_ref() {
            let _ = commands.try_send(Request::Switch(kind(input), name.to_string()));
        }
    });
    let tx = channel.clone();
    view.on_set_volume(move |input, n| {
        if let Some((commands, _)) = tx.borrow().as_ref() {
            let _ = commands.try_send(Request::Level(kind(input), n));
        }
    });
    let tx = channel.clone();
    view.on_transport(move |n| {
        if let Some((commands, _)) = tx.borrow().as_ref() {
            let _ = commands.try_send(Request::Transport(n));
        }
    });
    let tx = channel.clone();
    view.on_adjust(move |n| {
        if let Some((commands, _)) = tx.borrow().as_ref() {
            let _ = commands.try_send(Request::Brightness(Light::Display, n));
        }
    });
    let tx = channel.clone();
    view.on_keyboard_changed(move |n| {
        if let Some((commands, _)) = tx.borrow().as_ref() {
            let _ = commands.try_send(Request::Brightness(Light::Keyboard, n));
        }
    });
    let weak = window.as_weak();
    window.on_devices_changed(move |open| {
        let Some(window) = weak.upgrade() else { return };
        let view = window.global::<Playback>();
        if !open {
            channel.borrow_mut().take();
            render(&view, None);
            view.set_cover(slint::Image::default());
            view.set_brightness(-1);
            view.set_keys(-1);
            view.set_key_limit(0);
            view.set_status("".into());
            return;
        }
        let (tx, rx) = mpsc::sync_channel(8);
        let _ = tx.try_send(Request::Refresh);
        // Old replies must not populate a newly opened page.
        let page = Arc::new(());
        if run(&window, rx, Arc::downgrade(&page)).is_ok() {
            *channel.borrow_mut() = Some((tx, page));
        } else {
            view.set_status("Could not start device service".into());
        }
    });
}

fn run(window: &Controls, rx: mpsc::Receiver<Request>, page: Weak<()>) -> Result<()> {
    let weak = window.as_weak();
    let subscribed = window.get_has_audio();
    std::thread::Builder::new()
        .name("control-devices".into())
        .spawn(move || {
            let mut media = None;
            let mut previous: Option<MediaPlayer> = None;
            let mut last_light = None;
            let mut message = "";
            loop {
                let wait = {
                    Duration::from_secs(if previous.as_ref().is_some_and(|p| p.playing) {
                        1
                    } else {
                        3
                    })
                };
                let mut refresh_audio = !subscribed;
                match rx.recv_timeout(wait) {
                    Ok(Request::Transport(n)) => {
                        if let (Some(m), Some(p)) = (&media, &previous) {
                            let cmd = match n {
                                -1 => MediaCommand::Previous,
                                1 => MediaCommand::Next,
                                _ => MediaCommand::PlayPause,
                            };
                            message = if Mpris::command(m, &p.bus_name, cmd).is_ok() {
                                ""
                            } else {
                                "Player rejected the command"
                            };
                        }
                    }
                    Ok(Request::Switch(kind, name)) => {
                        refresh_audio = true;
                        message = if crate::routes::switch(kind, &name).is_ok() {
                            ""
                        } else {
                            "Could not switch device. Check audio settings."
                        };
                    }
                    Ok(Request::Level(kind, n)) => {
                        refresh_audio = true;
                        let result = if n < 0 {
                            Pactl.toggle_muted(kind)
                        } else {
                            Pactl.set_volume(kind, n.clamp(0, 100) as f32 / 100.)
                        };
                        message = if result.is_ok() {
                            ""
                        } else {
                            "Could not change audio level"
                        };
                    }
                    Ok(Request::Brightness(kind, n)) => {
                        let changed = kind.set(n);
                        message = if changed {
                            ""
                        } else {
                            "Brightness request failed. Check logind access."
                        };
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                    _ => {}
                }

                if refresh_audio {
                    let state = crate::routes::state().ok();
                    let current = page.clone();
                    let _ = weak.upgrade_in_event_loop(move |window| {
                        if current.upgrade().is_some() && window.get_devices_open() {
                            let view = window.global::<Playback>();
                            let (output, input) = crate::audio::routes(state.as_ref());
                            view.set_output_route(output);
                            view.set_input_route(input);
                        }
                    });
                }
                if media.is_none() {
                    media = Mpris::connect().ok();
                }
                let state = media.as_ref().and_then(|m| m.state().ok());
                if state.is_none() {
                    media = None;
                    if message.is_empty() {
                        message = "Media service unavailable";
                    }
                } else if message == "Media service unavailable" {
                    message = "";
                }
                let player = state.as_ref().and_then(|s| s.active());
                let (light, _) = Light::Display.level();
                let (keys, limit) = Light::Keyboard.level();
                let art = player.map(|p| &p.art_url);
                let cover = (art != previous.as_ref().map(|p| &p.art_url)).then(|| {
                    art.and_then(|url| crate::portal::local_file(url))
                        .and_then(|file| crate::photo::decode(&file, 216, 216).ok())
                });
                if previous.as_ref() == player && last_light == Some((light, keys, limit, message))
                {
                    continue;
                }
                last_light = Some((light, keys, limit, message));
                previous = player.cloned();
                let current = page.clone();
                if weak
                    .upgrade_in_event_loop(move |window| {
                        if current.upgrade().is_none() || !window.get_devices_open() {
                            return;
                        }
                        let view = window.global::<Playback>();
                        render(&view, state.as_ref().and_then(|s| s.active()));
                        if let Some(pixels) = cover {
                            view.set_cover(
                                pixels.map(slint::Image::from_rgba8).unwrap_or_default(),
                            );
                        }
                        view.set_brightness(light);
                        view.set_key_limit(limit);
                        view.set_keys(keys);
                        view.set_status(message.into());
                    })
                    .is_err()
                {
                    break;
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_local_covers_are_decoded() {
        assert_eq!(
            crate::portal::local_file("file:///Album%20art.png"),
            Some("/Album art.png".into())
        );
        for url in [
            "file://other/cover",
            "file:///%xx",
            "https://example.com/art",
        ] {
            assert!(crate::portal::local_file(url).is_none());
        }
        assert_eq!(display_time(125.9), "2:05");
    }
}

#[test]
fn microphone_drag_and_switch_target_the_input() {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{PointerEventButton, WindowEvent},
    };
    let window = crate::popup::test_window();
    let ui = Controls::new().unwrap();
    let view = ui.global::<Playback>();
    view.set_input_route(crate::AudioRoute {
        title: "Mic".into(),
        next: "second".into(),
        level: 20,
        ..Default::default()
    });
    let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let log = changes.clone();
    view.on_set_volume(move |input, value| log.borrow_mut().push((input, value)));
    let switched = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = switched.clone();
    view.on_select_device(move |input, name| seen.set(input && name == "second"));
    ui.set_devices_open(true);
    ui.show().unwrap();
    window.set_size(LogicalSize::new(400., 428.));
    let button = PointerEventButton::Left;
    let position = LogicalPosition::new(322., 234.);
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    assert!(switched.get());
    let position = LogicalPosition::new(42., 297.);
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    let position = LogicalPosition::new(286., 297.);
    window.dispatch_event(WindowEvent::PointerMoved { position });
    assert!(changes.borrow().is_empty());
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(&*changes.borrow(), &[(true, 75)]);
}
