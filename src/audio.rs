use crate::routes;
use slintlu::audio::{AudioState, DeviceKind};
use std::{
    io,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub percent: i32,
    pub muted: bool,
}

#[derive(Clone, Copy)]
pub enum Adjustment {
    Step(i32),
    Set(i32),
}

impl Level {
    pub fn adjust(&mut self, adjustment: Adjustment) {
        match adjustment {
            Adjustment::Set(percent) => self.percent = percent.clamp(0, 100),
            Adjustment::Step(0) => self.muted = !self.muted,
            Adjustment::Step(step) => {
                self.percent = (self.percent + step.signum() * 5).clamp(0, 100)
            }
        }
    }
}

pub fn level(state: &AudioState) -> Option<Level> {
    let sink = state
        .outputs
        .iter()
        .find(|d| Some(&d.name) == state.default_output.as_ref())?;
    Some(Level {
        percent: (sink.volume * 100.0).round() as i32,
        muted: sink.muted,
    })
}

fn change(adjustment: Adjustment, stop: &dyn Fn() -> bool) -> crate::Result<()> {
    let percent = match adjustment {
        Adjustment::Step(0) => -1,
        Adjustment::Set(percent) => percent.clamp(0, 100),
        Adjustment::Step(_) => {
            let mut level = level(&routes::state(stop)?).ok_or("No output device")?;
            level.adjust(adjustment);
            level.percent
        }
    };
    routes::change(DeviceKind::Output, percent, stop)?;
    Ok(())
}

fn relevant(event: &str) -> bool {
    [" on source #", " on sink #", " on server #", " on card #"]
        .iter()
        .any(|kind| event.contains(kind))
}

enum Message {
    Refresh(Arc<AtomicBool>),
    Adjust(Adjustment),
    Offline,
}

pub struct Audio {
    wake: mpsc::Sender<()>,
    commands: mpsc::Sender<Message>,
    stopped: Arc<AtomicBool>,
}

fn request_refresh(tx: &mpsc::Sender<Message>, pending: &Arc<AtomicBool>) -> bool {
    if pending.swap(true, Ordering::AcqRel) {
        return true;
    }
    if tx.send(Message::Refresh(pending.clone())).is_err() {
        pending.store(false, Ordering::Release);
        false
    } else {
        true
    }
}

// The reader owns the subscriber and observes stop during idle reads. Limit
// line storage even if an unexpected server produces a very long event.
fn events(
    process: &mut routes::Process,
    stop: &dyn Fn() -> bool,
    mut event: impl FnMut(&str) -> bool,
) -> bool {
    let mut buffer = [0; 4096];
    let mut line = Vec::new();
    let mut overflow = false;
    let mut seen = false;
    while !routes::cancelled(stop) {
        match process.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                for byte in &buffer[..n] {
                    if *byte == b'\n' {
                        if !overflow {
                            seen = true;
                            if !event(&String::from_utf8_lossy(&line)) {
                                return seen;
                            }
                        }
                        line.clear();
                        overflow = false;
                    } else if line.len() < 4096 {
                        line.push(*byte);
                    } else {
                        overflow = true;
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => thread::sleep(routes::RETRY),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    seen
}

impl Audio {
    // Own the subscriber so removing the widget can interrupt a blocked read.
    pub fn start(
        publish: impl Fn(Option<AudioState>, Arc<AtomicBool>) + Send + 'static,
    ) -> io::Result<(Self, impl Fn(Adjustment) + 'static)> {
        Self::subscribe(
            publish,
            || routes::Process::spawn(Command::new("pactl").arg("subscribe")),
            |stop| routes::state(stop).ok(),
        )
    }

    fn subscribe(
        publish: impl Fn(Option<AudioState>, Arc<AtomicBool>) + Send + 'static,
        mut spawn: impl FnMut() -> io::Result<routes::Process> + Send + 'static,
        query: impl Fn(&dyn Fn() -> bool) -> Option<AudioState> + Send + 'static,
    ) -> io::Result<(Self, impl Fn(Adjustment) + 'static)> {
        let (tx, rx) = mpsc::channel();
        let commands = tx.clone();
        let reader_tx = tx.clone();
        let stopped = Arc::new(AtomicBool::new(false));
        let done = stopped.clone();
        let closing = stopped.clone();
        let (wake, stop) = mpsc::channel();
        thread::Builder::new()
            .name("audio-state".into())
            .spawn(move || {
                let cancelled = || done.load(Ordering::Acquire);
                while let Ok(message) = rx.recv() {
                    if routes::cancelled(&cancelled) {
                        break;
                    }
                    let state = match message {
                        Message::Offline => Some(None),
                        Message::Refresh(pending) => {
                            pending.store(false, Ordering::Release);
                            Some(query(&cancelled))
                        }
                        Message::Adjust(step) => {
                            if let Err(e) = change(step, &cancelled) {
                                if !routes::cancelled(&cancelled) {
                                    eprintln!("Audio control failed: {e}");
                                }
                                Some(query(&cancelled))
                            } else {
                                None
                            }
                        }
                    };
                    if let Some(state) = state
                        && !routes::cancelled(&cancelled)
                    {
                        publish(state, done.clone());
                    }
                }
            })?;
        let reader = thread::Builder::new()
            .name("audio-events".into())
            .spawn(move || {
                let cancelled = || closing.load(Ordering::Acquire);
                let mut delay = 1;
                while !routes::cancelled(&cancelled) {
                    if let Ok(mut process) = spawn() {
                        // A reconnect must enqueue its initial state after the
                        // previous subscriber's Offline message, even if an
                        // older refresh is still waiting in the queue.
                        let pending = Arc::new(AtomicBool::new(false));
                        if !request_refresh(&reader_tx, &pending) {
                            break;
                        }
                        if events(&mut process, &cancelled, |event| {
                            !relevant(event) || request_refresh(&reader_tx, &pending)
                        }) {
                            delay = 1;
                        }
                    }
                    if routes::cancelled(&cancelled)
                        || reader_tx.send(Message::Offline).is_err()
                        || stop.recv_timeout(Duration::from_secs(delay)).is_ok()
                    {
                        break;
                    }
                    delay = (delay * 2).min(30);
                }
            });
        if let Err(e) = reader {
            stopped.store(true, Ordering::Release);
            let _ = tx.send(Message::Offline);
            return Err(e);
        }
        Ok((
            Self {
                wake,
                commands: tx,
                stopped,
            },
            move |step| {
                let _ = commands.send(Message::Adjust(step));
            },
        ))
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self.wake.send(());
        // Both workers observe the cancellation flag. They own and reap their
        // subprocesses; a widget reload never waits for a server response.
        let _ = self.commands.send(Message::Offline);
    }
}

pub fn route(devices: &[slintlu::audio::Device], default: Option<&str>) -> crate::AudioRoute {
    let count = devices.len();
    let Some(index) = devices
        .iter()
        .position(|d| Some(d.name.as_str()) == default)
    else {
        return crate::AudioRoute {
            title: if count > 0 {
                "Choose device".into()
            } else {
                Default::default()
            },
            level: -1,
            next: devices
                .first()
                .map(|d| d.name.as_str().into())
                .unwrap_or_default(),
            ..Default::default()
        };
    };
    let active = &devices[index];
    let mut title = if active.description.is_empty() {
        active.name.clone()
    } else {
        active.description.clone()
    };
    if devices
        .iter()
        .any(|d| d.name != active.name && d.description == title)
    {
        title = format!("{} · {title}", index + 1);
    }
    let choice = |i: usize| {
        if count > 1 {
            devices[i % count].name.as_str().into()
        } else {
            Default::default()
        }
    };
    crate::AudioRoute {
        title: title.into(),
        previous: choice(index + count - 1),
        next: choice(index + 1),
        muted: active.muted,
        level: (active.volume * 100.).round() as i32,
    }
}

pub fn routes(state: Option<&AudioState>) -> (crate::AudioRoute, crate::AudioRoute) {
    match state {
        Some(s) => (
            route(&s.outputs, s.default_output.as_deref()),
            route(&s.inputs, s.default_input.as_deref()),
        ),
        None => Default::default(),
    }
}

#[test]
fn choices_wrap_by_server_name() {
    use slintlu::audio::Device;
    let devices = ["a", "b", "c"].map(|name| Device {
        name: name.into(),
        description: "Speaker".into(),
        ..Default::default()
    });
    let row = route(&devices, Some("c"));
    assert_eq!(row.previous, "b");
    assert_eq!(row.next, "a");
    assert_eq!(row.title, "3 · Speaker");
    assert!(route(&devices[..1], Some("a")).next.is_empty());
    assert_eq!(route(&devices, None).level, -1);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn step_is_bounded_and_mute_keeps_volume() {
        let mut level = Level {
            percent: 98,
            muted: false,
        };
        level.adjust(Adjustment::Step(1));
        level.adjust(Adjustment::Step(0));
        assert_eq!(
            level,
            Level {
                percent: 100,
                muted: true
            }
        );
        level.percent = 2;
        level.adjust(Adjustment::Step(-1));
        assert_eq!(level.percent, 0);
        level.adjust(Adjustment::Set(160));
        assert_eq!(level.percent, 100);
        level.adjust(Adjustment::Set(0));
        assert_eq!(level.percent, 0);
        assert!(level.muted);
    }
    #[test]
    fn subscription_recovers_after_server_exit_and_stops_during_backoff() {
        let (send, receive) = mpsc::channel();
        let (audio, _adjust) = Audio::subscribe(
            move |state, _| send.send(state.is_some()).unwrap(),
            || routes::Process::spawn(&mut Command::new("true")),
            |_| Some(AudioState::default()),
        )
        .unwrap();
        for expected in [true, false, true, false] {
            assert_eq!(
                receive.recv_timeout(Duration::from_secs(4)).unwrap(),
                expected
            );
        }
        drop(audio);
    }
    #[test]
    fn dropping_audio_does_not_wait_for_an_in_flight_query() {
        let (started, running) = mpsc::channel();
        let (finished, stopped) = mpsc::channel();
        let (audio, _adjust) = Audio::subscribe(
            |_, _| panic!("Cancelled query was published"),
            || routes::Process::spawn(Command::new("sleep").arg("30")),
            move |stop| {
                started.send(()).unwrap();
                while !stop() {
                    thread::sleep(Duration::from_millis(15));
                }
                finished.send(()).unwrap();
                Some(AudioState::default())
            },
        )
        .unwrap();
        running.recv_timeout(Duration::from_secs(2)).unwrap();
        let start = std::time::Instant::now();
        drop(audio);
        assert!(start.elapsed() < Duration::from_secs(1));
        stopped.recv_timeout(Duration::from_secs(2)).unwrap();
    }
    #[test]
    fn coalesces_refresh_events_until_the_worker_receives_them() {
        let (tx, rx) = mpsc::channel();
        let pending = Arc::new(AtomicBool::new(false));
        for _ in 0..100 {
            assert!(request_refresh(&tx, &pending));
        }
        assert!(matches!(rx.try_recv(), Ok(Message::Refresh(_))));
        assert!(rx.try_recv().is_err());
        pending.store(false, Ordering::Release);
        assert!(request_refresh(&tx, &pending));
        assert!(matches!(rx.try_recv(), Ok(Message::Refresh(_))));
    }
    #[test]
    fn reconnect_refresh_is_not_suppressed_by_an_older_pending_query() {
        let (tx, rx) = mpsc::channel();
        let previous = Arc::new(AtomicBool::new(false));
        let next = Arc::new(AtomicBool::new(false));
        assert!(request_refresh(&tx, &previous));
        tx.send(Message::Offline).unwrap();
        assert!(request_refresh(&tx, &next));
        assert!(matches!(rx.try_recv(), Ok(Message::Refresh(p)) if Arc::ptr_eq(&p, &previous)));
        assert!(matches!(rx.try_recv(), Ok(Message::Offline)));
        assert!(matches!(rx.try_recv(), Ok(Message::Refresh(p)) if Arc::ptr_eq(&p, &next)));
    }
    #[test]
    fn ignores_stream_and_client_churn() {
        assert!(!relevant("Event 'new' on client #3"));
        assert!(!relevant("Event 'change' on sink-input #3"));
        assert!(relevant("Event 'change' on sink #2"));
        assert!(relevant("Event 'change' on server #4294967295"));
    }
}
