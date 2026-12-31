//! Poll only the open media page. SlintLu's permanent watch cannot be unsubscribed.
use crate::{Controls, Playback, Result};
use crate::{
    lighting::Light,
    media::{self, Client, Intent, Player, Transport},
};
use slint::ComponentHandle;
use slintlu::audio::DeviceKind;
use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, Condvar, Mutex, Weak, mpsc::RecvTimeoutError},
    time::{Duration, Instant},
};

enum Request {
    Refresh,
    Transport(Transport, i32, Option<i32>),
    Seek(f32, i32, i32, i32),
    Switch(DeviceKind, String),
    Level(DeviceKind, i32),
    Brightness(Light, i32, i32),
}

const CAPACITY: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Output,
    Input,
    Display,
    Keyboard,
    Seek(i32, i32),
}

impl Request {
    // Absolute setters are replaceable only within the trailing run of
    // setters. A switch, mute toggle or transport action is a FIFO barrier.
    fn key(&self) -> Option<Key> {
        match self {
            Self::Level(DeviceKind::Output, n) if *n >= 0 => Some(Key::Output),
            Self::Level(DeviceKind::Input, n) if *n >= 0 => Some(Key::Input),
            Self::Brightness(Light::Display, _, _) => Some(Key::Display),
            Self::Brightness(Light::Keyboard, _, _) => Some(Key::Keyboard),
            Self::Seek(_, player, track, _) => Some(Key::Seek(*player, *track)),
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

fn render(view: &Playback<'_>, player: Option<&Player>) {
    let Some(p) = player else {
        view.set_track("No active player".into());
        view.set_artist("Open an MPRIS player".into());
        view.set_available(false);
        view.set_next(false);
        view.set_previous(false);
        view.set_position("".into());
        view.set_playing(false);
        view.set_can_toggle(false);
        view.set_seekable(false);
        view.set_timeline_stale(false);
        view.set_position_known(false);
        view.set_duration(0.);
        view.set_progress(0.);
        view.set_requested_progress(-1.);
        view.set_transport_pending(false);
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
    view.set_playing(p.playing());
    view.set_can_toggle(p.can_toggle());
    view.set_next(p.can_go_next);
    view.set_previous(p.can_go_previous);
    view.set_seekable(p.seekable());
    if let Some(timeline) = p.display_timeline() {
        let text = |value: Option<i64>| {
            value
                .map(|n| display_time(media::seconds(n)))
                .unwrap_or_else(|| "—".into())
        };
        view.set_position(
            format!("{} / {}", text(timeline.position), text(timeline.length)).into(),
        );
        view.set_timeline_stale(timeline.stale);
        view.set_position_known(timeline.position.is_some());
        view.set_duration(
            timeline
                .length
                .map_or(0., |length| media::seconds(length) as f32),
        );
        view.set_progress(
            timeline
                .position
                .zip(timeline.length)
                .map_or(0., |(p, l)| (p as f64 / l as f64) as f32),
        );
        if !p.seekable() {
            view.set_requested_progress(-1.);
        }
    } else {
        view.set_position("".into());
        view.set_timeline_stale(false);
        view.set_position_known(false);
        view.set_duration(0.);
        view.set_progress(0.);
        view.set_requested_progress(-1.);
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Revisions {
    player: i32,
    track: i32,
}

impl Revisions {
    fn update(&mut self, old: Option<&Player>, new: Option<&Player>) {
        if old.map(|p| &p.target) != new.map(|p| &p.target) {
            self.player = self.player.wrapping_add(1);
            self.track = self.track.wrapping_add(1);
        } else if let (Some(old), Some(new)) = (old, new)
            && !old.same_track(new)
        {
            self.track = self.track.wrapping_add(1);
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Acknowledgement {
    transport: Option<i32>,
    seek: Option<i32>,
}

impl Acknowledgement {
    fn pending(self) -> bool {
        self.transport.is_some() || self.seek.is_some()
    }
}

fn render_media(
    view: &Playback<'_>,
    player: Option<&Player>,
    revisions: Revisions,
    ack: Acknowledgement,
) {
    if view.get_player_token() != revisions.player {
        view.set_transport_pending(false);
    }
    if view.get_track_token() != revisions.track {
        view.set_requested_progress(-1.);
    }
    view.set_player_token(revisions.player);
    view.set_track_token(revisions.track);
    if ack.transport == Some(view.get_transport_generation()) {
        view.set_transport_pending(false);
    }
    if ack.seek == Some(view.get_seek_generation()) {
        view.set_requested_progress(-1.);
    }
    render(view, player);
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
        let Some(window) = weak.upgrade() else { return };
        let view = window.global::<Playback>();
        let action = match n {
            -1 if view.get_previous() => Transport::Previous,
            1 if view.get_next() => Transport::Next,
            0 if view.get_can_toggle() && !view.get_transport_pending() => {
                if view.get_playing() {
                    Transport::Pause
                } else {
                    Transport::Play
                }
            }
            _ => return,
        };
        let generation = (n == 0).then(|| view.get_transport_generation().wrapping_add(1));
        if submit(
            &tx,
            &view,
            Request::Transport(action, view.get_player_token(), generation),
        ) && let Some(generation) = generation
        {
            view.set_transport_generation(generation);
            view.set_transport_pending(true);
        }
    });
    let tx = channel.clone();
    let weak = window.as_weak();
    view.on_seek(move |player, track, fraction| {
        let Some(window) = weak.upgrade() else {
            return false;
        };
        let view = window.global::<Playback>();
        if !view.get_seekable()
            || player != view.get_player_token()
            || track != view.get_track_token()
            || !fraction.is_finite()
        {
            return false;
        }
        let generation = view.get_seek_generation().wrapping_add(1);
        let fraction = fraction.clamp(0., 1.);
        if submit(
            &tx,
            &view,
            Request::Seek(fraction, player, track, generation),
        ) {
            view.set_seek_generation(generation);
            view.set_requested_progress(fraction);
            true
        } else {
            false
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
            let mut previous: Option<Player> = None;
            let mut continuity = media::Continuity::default();
            let mut revisions = Revisions::default();
            let mut initial_media = true;
            let mut last_audio_poll: Option<Instant> = None;
            let mut last_light = None;
            let mut message = "";
            let cancelled = || page.upgrade().is_none();
            while !cancelled() {
                let wait = { Duration::from_secs(if previous.is_some() { 1 } else { 3 }) };
                let mut refresh_audio = false;
                let mut keyboard_reply = None;
                let mut ack = Acknowledgement::default();
                let mut commanded = None;
                let mut media_command = false;
                match queue.recv_timeout(wait) {
                    Ok(Request::Transport(action, player, generation)) => {
                        media_command = true;
                        ack.transport = generation;
                        if let (Some(m), Some(p)) = (&media, &previous)
                            && player == revisions.player
                        {
                            let outcome =
                                Client::execute(m, p, Intent::Transport(action), &cancelled);
                            message = outcome.error.unwrap_or("");
                            commanded = outcome.player;
                        } else {
                            message = "Player or track changed. Try again.";
                        }
                    }
                    Ok(Request::Seek(fraction, player, track, generation)) => {
                        media_command = true;
                        ack.seek = Some(generation);
                        if let (Some(m), Some(p)) = (&media, &previous)
                            && player == revisions.player
                            && track == revisions.track
                        {
                            let outcome = Client::execute(m, p, Intent::Seek(fraction), &cancelled);
                            message = outcome.error.unwrap_or("");
                            commanded = outcome.player;
                        } else {
                            message = "Player or track changed. Try again.";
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
                    Ok(Request::Refresh) => refresh_audio = !subscribed,
                    Err(RecvTimeoutError::Timeout) => {
                        refresh_audio = !subscribed
                            && last_audio_poll
                                .is_none_or(|t| t.elapsed() >= Duration::from_secs(3));
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }

                if cancelled() {
                    break;
                }
                // Publish actual media acknowledgements before querying
                // unrelated audio devices or brightness.
                if media.is_none() {
                    media = Client::connect().ok();
                }
                let state = if let Some(player) = commanded {
                    Some(media::Snapshot::player(player))
                } else {
                    media.as_ref().and_then(|m| m.state(previous.as_ref()).ok())
                };
                if state.is_none() {
                    media = None;
                    if message.is_empty() {
                        message = "Media service unavailable";
                    }
                } else if message == "Media service unavailable" {
                    message = "";
                }
                let player =
                    continuity.present(state.unwrap_or(media::Snapshot::Gap), Instant::now());
                let art = player.as_ref().map(|p| &p.art_url);
                let cover = (art != previous.as_ref().map(|p| &p.art_url)).then(|| {
                    art.and_then(|url| crate::portal::local_file(url))
                        .and_then(|file| crate::photo::decode(&file, 216, 216).ok())
                });
                revisions.update(previous.as_ref(), player.as_ref());
                if initial_media || previous != player || ack.pending() || media_command {
                    initial_media = false;
                    let current = page.clone();
                    let next = player.clone();
                    let revision = revisions;
                    if weak
                        .upgrade_in_event_loop(move |window| {
                            if current.upgrade().is_none() || !window.get_devices_open() {
                                return;
                            }
                            let view = window.global::<Playback>();
                            render_media(&view, next.as_ref(), revision, ack);
                            if let Some(pixels) = cover {
                                view.set_cover(
                                    pixels.map(slint::Image::from_rgba8).unwrap_or_default(),
                                );
                            }
                            view.set_status(message.into());
                        })
                        .is_err()
                    {
                        break;
                    }
                    previous = player;
                }
                if cancelled() {
                    break;
                }
                if refresh_audio {
                    let state = crate::routes::state(&cancelled).ok();
                    last_audio_poll = Some(Instant::now());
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
                let light = Light::display_level();
                let (keys, limit, unconfirmed) = crate::lighting::keyboard_level();
                let readings = (light, keys, limit, unconfirmed, message);
                if keyboard_reply.is_none() && last_light == Some(readings) {
                    continue;
                }
                last_light = Some(readings);
                let current = page.clone();
                if weak
                    .upgrade_in_event_loop(move |window| {
                        if current.upgrade().is_none() || !window.get_devices_open() {
                            return;
                        }
                        let view = window.global::<Playback>();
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
        assert!(queue.push(Request::Transport(Transport::Next, 1, None)));
        let pop = || queue.recv_timeout(Duration::ZERO).unwrap();
        assert!(matches!(pop(), Request::Level(DeviceKind::Output, 99)));
        assert!(matches!(pop(), Request::Level(DeviceKind::Input, 15)));
        assert!(matches!(pop(), Request::Switch(DeviceKind::Output, name) if name == "speaker-b"));
        assert!(matches!(pop(), Request::Level(DeviceKind::Output, 29)));
        assert!(matches!(pop(), Request::Level(DeviceKind::Output, -1)));
        assert!(matches!(pop(), Request::Level(DeviceKind::Output, 50)));
        assert!(matches!(pop(), Request::Brightness(Light::Keyboard, 2, 2)));
        assert!(matches!(
            pop(),
            Request::Transport(Transport::Next, 1, None)
        ));
        assert!(matches!(
            queue.recv_timeout(Duration::ZERO),
            Err(RecvTimeoutError::Timeout)
        ));
    }

    #[test]
    fn full_queue_still_accepts_the_latest_pending_absolute_setter() {
        let queue = Requests::default();
        for _ in 0..CAPACITY - 1 {
            assert!(queue.push(Request::Transport(Transport::Pause, 1, Some(1))));
        }
        assert!(queue.push(Request::Brightness(Light::Display, 20, 0)));
        assert!(queue.push(Request::Brightness(Light::Display, 30, 0)));
        assert!(!queue.push(Request::Level(DeviceKind::Input, 40)));
        for _ in 0..CAPACITY - 1 {
            assert!(matches!(
                queue.recv_timeout(Duration::ZERO),
                Ok(Request::Transport(Transport::Pause, 1, Some(1)))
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
            assert!(submit(
                &channel,
                &view,
                Request::Transport(Transport::Next, 1, None)
            ));
        }
        assert!(!submit(
            &channel,
            &view,
            Request::Transport(Transport::Previous, 1, None)
        ));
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
                Ok(Request::Transport(Transport::Next, 1, None))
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
    fn seek_requests_coalesce_by_track_without_crossing_transport_barriers() {
        let queue = Requests::default();
        assert!(queue.push(Request::Seek(0.1, 1, 2, 1)));
        assert!(queue.push(Request::Seek(0.2, 1, 2, 2)));
        assert!(queue.push(Request::Transport(Transport::Next, 1, None)));
        assert!(queue.push(Request::Seek(0.3, 1, 2, 3)));
        assert!(queue.push(Request::Seek(0.4, 1, 3, 4)));
        assert!(queue.push(Request::Seek(0.5, 1, 2, 5)));
        let pop = || queue.recv_timeout(Duration::ZERO).unwrap();
        assert!(matches!(pop(), Request::Seek(0.2, 1, 2, 2)));
        assert!(matches!(
            pop(),
            Request::Transport(Transport::Next, 1, None)
        ));
        assert!(matches!(pop(), Request::Seek(0.4, 1, 3, 4)));
        assert!(matches!(pop(), Request::Seek(0.5, 1, 2, 5)));
        assert!(matches!(
            queue.recv_timeout(Duration::ZERO),
            Err(RecvTimeoutError::Timeout)
        ));
    }

    #[test]
    fn actual_state_owns_icons_and_only_matching_acknowledgements_clear_pending() -> Result<()> {
        let _window = crate::popup::test_window();
        let ui = Controls::new()?;
        let view = ui.global::<Playback>();
        let playing = media::tests::fixture();
        let mut paused = playing.clone();
        paused.status = media::Status::Paused;
        let mut revisions = Revisions::default();
        revisions.update(None, Some(&playing));
        render_media(&view, Some(&playing), revisions, Acknowledgement::default());
        assert_eq!(view.get_play_icon(), crate::GlyphKind::Pause);
        assert_eq!(view.get_play_title(), "Pause");
        view.set_transport_generation(2);
        view.set_transport_pending(true);
        view.set_seek_generation(3);
        view.set_requested_progress(0.8);
        render_media(
            &view,
            Some(&playing),
            revisions,
            Acknowledgement {
                transport: Some(1),
                seek: Some(2),
            },
        );
        assert!(view.get_transport_pending());
        assert_eq!(view.get_requested_progress(), 0.8);
        revisions.update(Some(&playing), Some(&paused));
        render_media(
            &view,
            Some(&paused),
            revisions,
            Acknowledgement {
                transport: Some(2),
                seek: Some(3),
            },
        );
        assert!(!view.get_transport_pending());
        assert!(view.get_requested_progress() < 0.);
        assert_eq!(view.get_play_icon(), crate::GlyphKind::Play);
        assert_eq!(view.get_play_title(), "Play");
        let mut new_track = paused.clone();
        new_track.title = "New video".into();
        view.set_requested_progress(0.9);
        let old_track = revisions.track;
        revisions.update(Some(&paused), Some(&new_track));
        render_media(
            &view,
            Some(&new_track),
            revisions,
            Acknowledgement::default(),
        );
        assert_ne!(old_track, revisions.track);
        assert!(view.get_requested_progress() < 0.);
        Ok(())
    }

    #[test]
    fn media_buttons_do_not_retarget_mid_press() -> Result<()> {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{PointerEventButton, WindowEvent},
        };
        let window = crate::popup::test_window();
        let ui = Controls::new()?;
        ui.global::<crate::Theme>().set_motion(false);
        let view = ui.global::<Playback>();
        let player = media::tests::fixture();
        let mut revisions = Revisions::default();
        revisions.update(None, Some(&player));
        render_media(&view, Some(&player), revisions, Acknowledgement::default());
        let log = Rc::new(RefCell::new(Vec::new()));
        let seen = log.clone();
        view.on_transport(move |n| seen.borrow_mut().push(n));
        ui.set_devices_open(true);
        ui.show()?;
        window.set_size(LogicalSize::new(400., 288.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        let button = PointerEventButton::Left;
        let down = |x| {
            window.dispatch_event(WindowEvent::PointerPressed {
                position: LogicalPosition::new(x, 146.),
                button,
            })
        };
        let up = |x| {
            window.dispatch_event(WindowEvent::PointerReleased {
                position: LogicalPosition::new(x, 146.),
                button,
            })
        };
        down(242.);
        let mut paused = player.clone();
        paused.status = media::Status::Paused;
        render_media(&view, Some(&paused), revisions, Acknowledgement::default());
        slint::platform::update_timers_and_animations();
        up(242.);
        assert!(log.borrow().is_empty());
        down(242.);
        up(242.);
        assert_eq!(log.borrow().as_slice(), [0]);
        down(316.);
        revisions.player = revisions.player.wrapping_add(1);
        revisions.track = revisions.track.wrapping_add(1);
        render_media(&view, Some(&paused), revisions, Acknowledgement::default());
        slint::platform::update_timers_and_animations();
        up(316.);
        assert_eq!(log.borrow().as_slice(), [0]);
        Ok(())
    }

    #[test]
    fn timeline_keeps_its_row_and_disarms_held_seek_across_transient_gaps() -> Result<()> {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{Key, PointerEventButton, WindowEvent},
        };
        let window = crate::popup::test_window();
        let ui = Controls::new()?;
        ui.global::<crate::Theme>().set_motion(false);
        let view = ui.global::<Playback>();
        let now = Instant::now();
        let mut cache = media::Continuity::default();
        let original = media::tests::fixture();
        let first = cache
            .present(media::Snapshot::player(original.clone()), now)
            .unwrap();
        let mut revisions = Revisions::default();
        revisions.update(None, Some(&first));
        render_media(&view, Some(&first), revisions, Acknowledgement::default());
        assert!(!view.get_position().is_empty() && view.get_seekable());
        let log = Rc::new(RefCell::new(Vec::new()));
        let seen = log.clone();
        view.on_seek(move |provider, track, fraction| {
            seen.borrow_mut().push((provider, track, fraction));
            true
        });
        ui.set_devices_open(true);
        ui.show()?;
        window.set_size(LogicalSize::new(400., 288.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        slint::platform::update_timers_and_animations();
        let button = PointerEventButton::Left;
        let down = |x| {
            window.dispatch_event(WindowEvent::PointerPressed {
                position: LogicalPosition::new(x, 198.),
                button,
            })
        };
        let up = |x| {
            window.dispatch_event(WindowEvent::PointerReleased {
                position: LogicalPosition::new(x, 198.),
                button,
            })
        };
        let token = revisions.track;
        down(100.);
        let mut partial = original.clone();
        partial.length = None;
        partial.position = None;
        let partial = media::tests::without_seek_capability(partial);
        let partial = cache
            .present(
                media::Snapshot::player(partial),
                now + Duration::from_secs(1),
            )
            .unwrap();
        revisions.update(Some(&first), Some(&partial));
        render_media(&view, Some(&partial), revisions, Acknowledgement::default());
        slint::platform::update_timers_and_animations();
        assert_eq!(revisions.track, token);
        assert!(
            !view.get_position().is_empty() && view.get_timeline_stale() && !view.get_seekable()
        );
        let recovered = cache
            .present(
                media::Snapshot::player(original.clone()),
                now + Duration::from_secs(2),
            )
            .unwrap();
        revisions.update(Some(&partial), Some(&recovered));
        render_media(
            &view,
            Some(&recovered),
            revisions,
            Acknowledgement::default(),
        );
        slint::platform::update_timers_and_animations();
        assert!(view.get_seekable());
        up(150.);
        assert!(log.borrow().is_empty(), "a drag survived capability loss");
        let mut title_gap = original.clone();
        title_gap.title.clear();
        let title_gap = cache
            .present(
                media::Snapshot::player(title_gap),
                now + Duration::from_secs(3),
            )
            .unwrap();
        revisions.update(Some(&recovered), Some(&title_gap));
        render_media(
            &view,
            Some(&title_gap),
            revisions,
            Acknowledgement::default(),
        );
        slint::platform::update_timers_and_animations();
        assert_eq!(revisions.track, token);
        assert!(!view.get_seekable() && !view.get_position().is_empty());
        down(120.);
        up(120.);
        assert!(log.borrow().is_empty());
        let mut unknown = original.clone();
        unknown.position = None;
        let unknown = cache
            .present(
                media::Snapshot::player(unknown),
                now + Duration::from_secs(12),
            )
            .unwrap();
        revisions.update(Some(&title_gap), Some(&unknown));
        render_media(&view, Some(&unknown), revisions, Acknowledgement::default());
        slint::platform::update_timers_and_animations();
        assert!(!view.get_position_known() && view.get_seekable());
        assert!(view.get_position().starts_with("— /"));
        down(120.);
        up(120.);
        assert_eq!(log.borrow().len(), 1);
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::RightArrow.into(),
        });
        assert_eq!(
            log.borrow().len(),
            1,
            "relative seek requires a current position"
        );
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Home.into(),
        });
        assert_eq!(log.borrow().len(), 2);
        assert_eq!(log.borrow()[1].2, 0.);
        Ok(())
    }

    #[test]
    fn timeline_seek_uses_pointer_keyboard_and_cancels_on_track_change() -> Result<()> {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{Key, PointerEventButton, WindowEvent},
        };
        let window = crate::popup::test_window();
        let ui = Controls::new()?;
        ui.global::<crate::Theme>().set_motion(false);
        let view = ui.global::<Playback>();
        let mut player = media::tests::fixture();
        player.length = Some(600_000_000);
        let mut revisions = Revisions::default();
        revisions.update(None, Some(&player));
        render_media(&view, Some(&player), revisions, Acknowledgement::default());
        assert!(view.get_seekable());
        let log = Rc::new(RefCell::new(Vec::new()));
        let seen = log.clone();
        view.on_seek(move |provider, track, fraction| {
            seen.borrow_mut().push((provider, track, fraction));
            true
        });
        ui.set_devices_open(true);
        ui.show()?;
        window.set_size(LogicalSize::new(400., 288.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        slint::platform::update_timers_and_animations();
        let button = PointerEventButton::Left;
        let down = |x| {
            window.dispatch_event(WindowEvent::PointerPressed {
                position: LogicalPosition::new(x, 198.),
                button,
            })
        };
        let up = |x| {
            window.dispatch_event(WindowEvent::PointerReleased {
                position: LogicalPosition::new(x, 198.),
                button,
            })
        };
        down(80.);
        window.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(153., 198.),
        });
        assert!(log.borrow().is_empty());
        up(153.);
        assert_eq!(log.borrow().len(), 1);
        let (provider, track, fraction) = log.borrow()[0];
        assert_eq!((provider, track), (revisions.player, revisions.track));
        assert!(
            (fraction - (126. / 218.)).abs() < 0.02,
            "fraction={fraction}"
        );
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::RightArrow.into(),
        });
        assert_eq!(log.borrow().len(), 2);
        assert!((log.borrow()[1].2 - 121. / 600.).abs() < 0.01);
        down(90.);
        let mut next = player.clone();
        next.title = "Different video".into();
        revisions.update(Some(&player), Some(&next));
        render_media(&view, Some(&next), revisions, Acknowledgement::default());
        slint::platform::update_timers_and_animations();
        up(160.);
        assert_eq!(log.borrow().len(), 2);
        view.set_seekable(false);
        slint::platform::update_timers_and_animations();
        down(90.);
        up(180.);
        assert_eq!(log.borrow().len(), 2);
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
    use crate::media::Status;
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{Key, PointerEventButton, WindowEvent},
    };
    let window = crate::popup::test_window();
    let ui = Controls::new()?;
    let view = ui.global::<Playback>();
    let mut paused = media::tests::fixture();
    paused.status = Status::Paused;
    paused.title = "Paused album".into();
    let mut playing = media::tests::fixture();
    playing.identity = "Browser".into();
    playing.position = Some(65_000_000);
    playing.length = Some(130_000_000);
    playing.can_go_previous = false;
    let chosen = media::active(vec![paused, playing], None);
    render(&view, chosen.as_ref());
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
