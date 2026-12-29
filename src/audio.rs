use slintlu::audio::{AudioState, DeviceKind, Pactl};
use std::{
    io::{self, BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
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

fn change(adjustment: Adjustment) -> io::Result<()> {
    let percent = match adjustment {
        Adjustment::Step(0) => return Pactl.toggle_muted(DeviceKind::Output),
        Adjustment::Set(percent) => percent.clamp(0, 100),
        Adjustment::Step(_) => {
            let mut level =
                level(&Pactl.state()?).ok_or_else(|| io::Error::other("No output device"))?;
            level.adjust(adjustment);
            level.percent
        }
    };
    Pactl.set_volume(DeviceKind::Output, percent as f32 / 100.0)
}

fn relevant(event: &str) -> bool {
    [" on source #", " on sink #", " on server #", " on card #"]
        .iter()
        .any(|kind| event.contains(kind))
}

enum Message {
    Refresh,
    Adjust(Adjustment),
    Offline,
}

pub struct Audio {
    child: Arc<Mutex<Option<Child>>>,
    wake: mpsc::Sender<()>,
    stopped: Arc<AtomicBool>,
    workers: Vec<thread::JoinHandle<()>>,
}

impl Audio {
    // Own the subscriber so removing the widget can interrupt a blocked read.
    pub fn start(
        publish: impl Fn(Option<AudioState>) + Send + 'static,
    ) -> io::Result<(Self, impl Fn(Adjustment) + 'static)> {
        Self::subscribe(
            publish,
            || {
                Command::new("pactl")
                    .arg("subscribe")
                    .env("LC_ALL", "C")
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
            },
            || crate::routes::state().ok(),
        )
    }

    fn subscribe(
        publish: impl Fn(Option<AudioState>) + Send + 'static,
        mut spawn: impl FnMut() -> io::Result<Child> + Send + 'static,
        query: impl Fn() -> Option<AudioState> + Send + 'static,
    ) -> io::Result<(Self, impl Fn(Adjustment) + 'static)> {
        let first = spawn()?;
        let (tx, rx) = mpsc::channel();
        let commands = tx.clone();
        let stopped = Arc::new(AtomicBool::new(false));
        let done = stopped.clone();
        let (wake, stop) = mpsc::channel();
        let child = Arc::new(Mutex::new(None));
        let current = child.clone();
        let closing = stopped.clone();
        let reader = thread::spawn(move || {
            let mut next = Some(first);
            let mut delay = 1;
            loop {
                if let Some(mut process) = next.take() {
                    let stdout = process.stdout.take();
                    {
                        let mut slot = current.lock().unwrap_or_else(|e| e.into_inner());
                        if closing.load(Ordering::Acquire) {
                            let _ = process.kill();
                            let _ = process.wait();
                            break;
                        }
                        *slot = Some(process);
                    }
                    let _ = tx.send(Message::Refresh);
                    if let Some(stdout) = stdout {
                        for event in BufReader::new(stdout).lines().map_while(Result::ok) {
                            delay = 1;
                            if relevant(&event) && tx.send(Message::Refresh).is_err() {
                                break;
                            }
                        }
                    }
                    let ended = current.lock().unwrap_or_else(|e| e.into_inner()).take();
                    if let Some(mut process) = ended {
                        let _ = process.kill();
                        let _ = process.wait();
                    }
                }
                if tx.send(Message::Offline).is_err()
                    || stop.recv_timeout(Duration::from_secs(delay)).is_ok()
                {
                    break;
                }
                delay = (delay * 2).min(30);
                next = spawn().ok();
            }
            // Wake the receiver even if shutdown raced startup or backoff.
            let _ = tx.send(Message::Offline);
        });
        let worker = thread::spawn(move || {
            while let Ok(message) = rx.recv() {
                if done.load(Ordering::Acquire) {
                    break;
                }
                match message {
                    Message::Offline => {
                        publish(None);
                    }
                    Message::Refresh => publish(query()),
                    Message::Adjust(step) => {
                        if let Err(e) = change(step) {
                            eprintln!("Audio control failed: {e}");
                            publish(query());
                        }
                    }
                }
            }
        });
        Ok((
            Self {
                child,
                wake,
                stopped,
                workers: vec![reader, worker],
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
        if let Some(process) = self
            .child
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            let _ = process.kill();
        }
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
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
            move |state| send.send(state.is_some()).unwrap(),
            || Command::new("true").stdout(Stdio::piped()).spawn(),
            || Some(AudioState::default()),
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
    fn ignores_stream_and_client_churn() {
        assert!(!relevant("Event 'new' on client #3"));
        assert!(!relevant("Event 'change' on sink-input #3"));
        assert!(relevant("Event 'change' on sink #2"));
        assert!(relevant("Event 'change' on server #4294967295"));
    }
}
