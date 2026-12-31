//! Poll only the open media page. SlintLu's permanent watch cannot be unsubscribed.
use crate::lighting::Light;
use crate::{Controls, Playback, Result};
use slint::ComponentHandle;
use slintlu::audio::DeviceKind;
use slintlu::dbus::mpris::{MediaCommand, MediaPlayer, Mpris};
use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, Condvar, Mutex, Weak, mpsc::RecvTimeoutError},
    time::Duration,
};

enum Request {
    Refresh,
    Transport(i32),
    Switch(DeviceKind, String),
    Level(DeviceKind, i32),
    Brightness(Light, i32, i32),
}

const CAPACITY: usize = 8;

impl Request {
    // Absolute setters are replaceable only within the trailing run of
    // setters. A switch, mute toggle or transport action is a FIFO barrier.
    fn key(&self) -> Option<u8> {
        match self {
            Self::Level(DeviceKind::Output, n) if *n >= 0 => Some(0),
            Self::Level(DeviceKind::Input, n) if *n >= 0 => Some(1),
            Self::Brightness(Light::Display, _, _) => Some(2),
            Self::Brightness(Light::Keyboard, _, _) => Some(3),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Pending {
    queue: VecDeque<Request>,
    closed: bool,
}

#[derive(Default)]
struct Requests {
    pending: Mutex<Pending>,
    ready: Condvar,
}

impl Requests {
    fn push(&self, request: Request) -> bool {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if pending.closed {
            return false;
        }
        if let Some(key) = request.key()
            && let Some(index) = pending
                .queue
                .iter()
                .enumerate()
                .rev()
                .take_while(|(_, item)| item.key().is_some())
                .find_map(|(i, item)| (item.key() == Some(key)).then_some(i))
        {
            pending.queue.remove(index);
        }
        if pending.queue.len() == CAPACITY {
            return false;
        }
        pending.queue.push_back(request);
        self.ready.notify_one();
        true
    }

    fn recv_timeout(&self, wait: Duration) -> std::result::Result<Request, RecvTimeoutError> {
        let pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let (mut pending, _) = self
            .ready
            .wait_timeout_while(pending, wait, |p| !p.closed && p.queue.is_empty())
            .unwrap_or_else(|e| e.into_inner());
        if pending.closed {
            return Err(RecvTimeoutError::Disconnected);
        }
        pending.queue.pop_front().ok_or(RecvTimeoutError::Timeout)
    }

    fn close(&self) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        pending.closed = true;
        // Never run delayed commands against a newly opened device page.
        pending.queue.clear();
        self.ready.notify_all();
    }
}

struct Page {
    queue: Arc<Requests>,
    _token: Arc<()>,
}

impl Drop for Page {
    fn drop(&mut self) {
        self.queue.close();
    }
}

fn submit(channel: &RefCell<Option<Page>>, view: &Playback<'_>, request: Request) -> bool {
    let accepted = channel
        .borrow()
        .as_ref()
        .is_some_and(|page| page.queue.push(request));
    view.set_request_error(
        if accepted {
            ""
        } else {
            "Device requests are busy. Try again."
        }
        .into(),
    );
    accepted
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
        if !p.artist.is_empty() {
            &p.artist
        } else if p.album.is_empty() && !p.title.is_empty() {
            &p.identity
        } else {
            &p.album
        }
        .as_str()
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
    let channel = Rc::new(RefCell::new(None::<Page>));
    let tx = channel.clone();
    let weak = window.as_weak();
    view.on_select_device(move |input, name| {
        if let Some(window) = weak.upgrade() {
            submit(
                &tx,
                &window.global::<Playback>(),
                Request::Switch(kind(input), name.to_string()),
            );
        }
    });
    let tx = channel.clone();
    let weak = window.as_weak();
    view.on_set_volume(move |input, n| {
        weak.upgrade().is_some_and(|window| {
            submit(
                &tx,
                &window.global::<Playback>(),
                Request::Level(kind(input), n),
            )
        })
    });
    let tx = channel.clone();
    let weak = window.as_weak();
    view.on_transport(move |n| {
        if let Some(window) = weak.upgrade() {
            submit(&tx, &window.global::<Playback>(), Request::Transport(n));
        }
    });
    let tx = channel.clone();
    let weak = window.as_weak();
    view.on_adjust(move |n| {
        weak.upgrade().is_some_and(|window| {
            submit(
                &tx,
                &window.global::<Playback>(),
                Request::Brightness(Light::Display, n, 0),
            )
        })
    });
    let tx = channel.clone();
    let weak = window.as_weak();
    view.on_keyboard_changed(move |n| {
        let Some(window) = weak.upgrade() else {
            return false;
        };
        let view = window.global::<Playback>();
        let generation = view.get_keyboard_generation().wrapping_add(1);
        if submit(
            &tx,
            &view,
            Request::Brightness(Light::Keyboard, n, generation),
        ) {
            view.set_keyboard_generation(generation);
            view.set_requested_keys(n);
            true
        } else {
            false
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
            view.set_requested_keys(-1);
            view.set_keys_unconfirmed(false);
            view.set_key_limit(0);
            view.set_status("".into());
            view.set_request_error("".into());
            return;
        }
        let queue = Arc::new(Requests::default());
        queue.push(Request::Refresh);
        // Old replies must not populate a newly opened page.
        let token = Arc::new(());
        if run(&window, queue.clone(), Arc::downgrade(&token)).is_ok() {
            *channel.borrow_mut() = Some(Page {
                queue,
                _token: token,
            });
        } else {
            view.set_status("Could not start device service".into());
        }
    });
}

fn run(window: &Controls, queue: Arc<Requests>, page: Weak<()>) -> Result<()> {
    let weak = window.as_weak();
    let subscribed = window.get_has_audio();
    std::thread::Builder::new()
        .name("control-devices".into())
        .spawn(move || {
            let mut media = None;
            let mut previous: Option<MediaPlayer> = None;
            let mut last_light = None;
            let mut message = "";
            let cancelled = || page.upgrade().is_none();
            while !cancelled() {
                let wait = {
                    Duration::from_secs(if previous.as_ref().is_some_and(|p| p.playing) {
                        1
                    } else {
                        3
                    })
                };
                let mut refresh_audio = !subscribed;
                let mut keyboard_reply = None;
                match queue.recv_timeout(wait) {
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
                        } else {
                            message = "Player rejected the command";
                        }
                    }
                    Ok(Request::Switch(kind, name)) => {
                        refresh_audio = true;
                        message = if crate::routes::switch(kind, &name, &cancelled).is_ok() {
                            ""
                        } else {
                            "Could not switch device. Check audio settings."
                        };
                    }
                    Ok(Request::Level(kind, n)) => {
                        refresh_audio = true;
                        let result = crate::routes::change(kind, n, &cancelled);
                        message = if result.is_ok() {
                            ""
                        } else {
                            "Could not change audio level"
                        };
                    }
                    Ok(Request::Brightness(kind, n, generation)) => {
                        let changed = kind.set(n);
                        if matches!(kind, Light::Keyboard) {
                            keyboard_reply = Some(generation);
                        }
                        message = if changed {
                            ""
                        } else {
                            "Brightness request failed. Check logind access."
                        };
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                    _ => {}
                }

                if cancelled() {
                    break;
                }
                if refresh_audio {
                    let state = crate::routes::state(&cancelled).ok();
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
                if cancelled() {
                    break;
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
                let light = Light::display_level();
                let (keys, limit, unconfirmed) = crate::lighting::keyboard_level();
                let art = player.map(|p| &p.art_url);
                let cover = (art != previous.as_ref().map(|p| &p.art_url)).then(|| {
                    art.and_then(|url| crate::portal::local_file(url))
                        .and_then(|file| crate::photo::decode(&file, 216, 216).ok())
                });
                let readings = (light, keys, limit, unconfirmed, message);
                if keyboard_reply.is_none()
                    && previous.as_ref() == player
                    && last_light == Some(readings)
                {
                    continue;
                }
                last_light = Some(readings);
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
                        view.set_keys_unconfirmed(unconfirmed);
                        if keyboard_reply == Some(view.get_keyboard_generation()) || keys < 0 {
                            view.set_requested_keys(-1);
                        }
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
    fn last_absolute_value_coalesces_without_reordering_actions() {
        let queue = Requests::default();
        for n in 0..100 {
            assert!(queue.push(Request::Level(DeviceKind::Output, n)));
        }
        assert!(queue.push(Request::Level(DeviceKind::Input, 15)));
        assert!(queue.push(Request::Switch(DeviceKind::Output, "speaker-b".into())));
        for n in 0..30 {
            assert!(queue.push(Request::Level(DeviceKind::Output, n)));
        }
        assert!(queue.push(Request::Level(DeviceKind::Output, -1)));
        assert!(queue.push(Request::Level(DeviceKind::Output, 50)));
        assert!(queue.push(Request::Brightness(Light::Keyboard, 1, 1)));
        assert!(queue.push(Request::Brightness(Light::Keyboard, 2, 2)));
        assert!(queue.push(Request::Transport(1)));
        let pop = || queue.recv_timeout(Duration::ZERO).unwrap();
        assert!(matches!(pop(), Request::Level(DeviceKind::Output, 99)));
        assert!(matches!(pop(), Request::Level(DeviceKind::Input, 15)));
        assert!(matches!(pop(), Request::Switch(DeviceKind::Output, name) if name == "speaker-b"));
        assert!(matches!(pop(), Request::Level(DeviceKind::Output, 29)));
        assert!(matches!(pop(), Request::Level(DeviceKind::Output, -1)));
        assert!(matches!(pop(), Request::Level(DeviceKind::Output, 50)));
        assert!(matches!(pop(), Request::Brightness(Light::Keyboard, 2, 2)));
        assert!(matches!(pop(), Request::Transport(1)));
        assert!(matches!(
            queue.recv_timeout(Duration::ZERO),
            Err(RecvTimeoutError::Timeout)
        ));
    }

    #[test]
    fn full_queue_still_accepts_the_latest_pending_absolute_setter() {
        let queue = Requests::default();
        for _ in 0..CAPACITY - 1 {
            assert!(queue.push(Request::Transport(0)));
        }
        assert!(queue.push(Request::Brightness(Light::Display, 20, 0)));
        assert!(queue.push(Request::Brightness(Light::Display, 30, 0)));
        assert!(!queue.push(Request::Level(DeviceKind::Input, 40)));
        for _ in 0..CAPACITY - 1 {
            assert!(matches!(
                queue.recv_timeout(Duration::ZERO),
                Ok(Request::Transport(0))
            ));
        }
        assert!(matches!(
            queue.recv_timeout(Duration::ZERO),
            Ok(Request::Brightness(Light::Display, 30, 0))
        ));
    }

    #[test]
    fn saturation_rejects_discrete_actions_and_reports_backpressure() -> Result<()> {
        let _window = crate::popup::test_window();
        let ui = Controls::new()?;
        let view = ui.global::<Playback>();
        let queue = Arc::new(Requests::default());
        let channel = RefCell::new(Some(Page {
            queue: queue.clone(),
            _token: Arc::new(()),
        }));
        for _ in 0..CAPACITY {
            assert!(submit(&channel, &view, Request::Transport(1)));
        }
        assert!(!submit(&channel, &view, Request::Transport(-1)));
        assert_eq!(
            view.get_request_error(),
            "Device requests are busy. Try again."
        );
        // A worker's ordinary read/status update must not hide rejection.
        view.set_status("Media service unavailable".into());
        assert_eq!(
            view.get_request_error(),
            "Device requests are busy. Try again."
        );
        for _ in 0..CAPACITY {
            assert!(matches!(
                queue.recv_timeout(Duration::ZERO),
                Ok(Request::Transport(1))
            ));
        }
        assert!(submit(
            &channel,
            &view,
            Request::Level(DeviceKind::Input, 35)
        ));
        assert!(view.get_request_error().is_empty());
        channel.borrow_mut().take();
        assert!(matches!(
            queue.recv_timeout(Duration::ZERO),
            Err(RecvTimeoutError::Disconnected)
        ));
        Ok(())
    }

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
    view.on_set_volume(move |input, value| {
        log.borrow_mut().push((input, value));
        true
    });
    let switched = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = switched.clone();
    view.on_select_device(move |input, name| seen.set(input && name == "second"));
    ui.set_devices_open(true);
    ui.show().unwrap();
    window.set_size(LogicalSize::new(400., 428.));
    let button = PointerEventButton::Left;
    let position = LogicalPosition::new(364., 207.);
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    assert!(switched.get());
    let position = LogicalPosition::new(42., 259.);
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    let position = LogicalPosition::new(286., 259.);
    window.dispatch_event(WindowEvent::PointerMoved { position });
    assert!(changes.borrow().is_empty());
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(&*changes.borrow(), &[(true, 75)]);
}

#[test]
fn active_player_and_keyboard_steps_stay_in_sync() -> Result<()> {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{Key, PointerEventButton, WindowEvent},
    };
    use slintlu::dbus::mpris::MediaState;
    let window = crate::popup::test_window();
    let ui = Controls::new()?;
    let view = ui.global::<Playback>();
    let state = MediaState {
        players: vec![
            MediaPlayer {
                paused: true,
                title: "Paused album".into(),
                ..Default::default()
            },
            MediaPlayer {
                playing: true,
                title: "Example video".into(),
                identity: "Browser".into(),
                position: 65.,
                length: 130.,
                can_go_next: true,
                ..Default::default()
            },
        ],
    };
    render(&view, state.active());
    assert_eq!(view.get_track(), "Example video");
    assert_eq!(view.get_artist(), "Browser");
    assert_eq!(view.get_position(), "1:05 / 2:10");
    assert!(view.get_playing() && view.get_next() && !view.get_previous());
    view.set_keys(0);
    view.set_key_limit(3);
    view.set_brightness(65);
    let weak = ui.as_weak();
    view.on_keyboard_changed(move |n| {
        weak.unwrap().global::<Playback>().set_requested_keys(n);
        true
    });
    let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let log = changes.clone();
    view.on_transport(move |n| log.borrow_mut().push(n));
    ui.set_devices_open(true);
    ui.show()?;
    window.set_size(LogicalSize::new(400., 392.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    click(180., 146.);
    click(242., 146.);
    window.dispatch_event(WindowEvent::KeyPressed { text: " ".into() });
    click(316., 146.);
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Return.into(),
    });
    assert_eq!(changes.borrow().as_slice(), [0, 0, 1, 1]);
    for n in [1, 2, 3, 0, 2] {
        click(28. + n as f32 * 344. / 3., 329.);
        assert_eq!(view.get_requested_keys(), n);
        view.set_keys(n);
        view.set_requested_keys(-1);
    }
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::RightArrow.into(),
    });
    assert_eq!(view.get_requested_keys(), 3);
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::LeftArrow.into(),
    });
    assert_eq!(view.get_requested_keys(), 2);
    view.set_requested_keys(-1);
    crate::design::render_variants("media-keys", &window, (400, 392), |c| {
        c.apply_colors(ui.global::<crate::Theme>());
        ui.set_family(c.font.clone().into());
        ui.window().request_redraw();
    })?;
    view.set_keys(-1);
    slint::platform::update_timers_and_animations();
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    assert!(!ui.get_devices_open());
    window.dispatch_event(WindowEvent::KeyReleased {
        text: Key::Escape.into(),
    });
    ui.set_devices_open(true);
    view.set_keys(2);
    let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let log = changes.clone();
    view.on_set_volume(move |input, value| {
        log.borrow_mut().push((input, value));
        true
    });
    view.set_output_route(crate::AudioRoute {
        title: "Studio headphones over USB with a long name".into(),
        level: 78,
        previous: "speaker".into(),
        next: "speaker".into(),
        ..Default::default()
    });
    view.set_input_route(crate::AudioRoute {
        title: "USB microphone".into(),
        level: 43,
        muted: true,
        ..Default::default()
    });
    window.set_size(LogicalSize::new(400., 532.));
    crate::design::render_variants("media-audio", &window, (400, 532), |c| {
        c.apply_colors(ui.global::<crate::Theme>());
        ui.set_family(c.font.clone().into());
        ui.window().request_redraw();
    })?;
    click(40., 240.);
    click(200., 283.);
    click(40., 328.);
    assert_eq!(
        changes.borrow().as_slice(),
        [(false, -1), (false, 50), (true, -1)]
    );
    view.set_input_route(Default::default());
    slint::platform::update_timers_and_animations();
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    assert!(!ui.get_devices_open());
    render(&view, None);
    assert!(!view.get_available() && !view.get_next() && view.get_position().is_empty());
    Ok(())
}
