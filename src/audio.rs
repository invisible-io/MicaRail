use slintlu::audio::{AudioState, DeviceKind, Pactl};
use std::{
    io::{self, BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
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
    child: Child,
    stopped: Arc<AtomicBool>,
    workers: Vec<thread::JoinHandle<()>>,
}

impl Audio {
    // Own the subscriber so removing the widget can interrupt a blocked read.
    pub fn start(
        publish: impl Fn(Option<AudioState>) + Send + 'static,
    ) -> io::Result<(Self, impl Fn(Adjustment) + 'static)> {
        let mut child = Command::new("pactl")
            .arg("subscribe")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child.stdout.take().expect("piped pactl output");
        let (tx, rx) = mpsc::channel();
        let commands = tx.clone();
        let stopped = Arc::new(AtomicBool::new(false));
        let done = stopped.clone();
        let reader = thread::spawn(move || {
            for event in BufReader::new(stdout).lines().map_while(Result::ok) {
                if relevant(&event) && tx.send(Message::Refresh).is_err() {
                    return;
                }
            }
            let _ = tx.send(Message::Offline);
        });
        let worker = thread::spawn(move || {
            publish(crate::routes::state().ok());
            while let Ok(message) = rx.recv() {
                if done.load(Ordering::Acquire) {
                    break;
                }
                match message {
                    Message::Offline => {
                        publish(None);
                        break;
                    }
                    Message::Refresh => publish(crate::routes::state().ok()),
                    Message::Adjust(step) => {
                        if let Err(e) = change(step) {
                            eprintln!("Audio control failed: {e}");
                            publish(crate::routes::state().ok());
                        }
                    }
                }
            }
        });
        Ok((
            Self {
                child,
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
        let _ = self.child.kill();
        let _ = self.child.wait();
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
    fn ignores_stream_and_client_churn() {
        assert!(!relevant("Event 'new' on client #3"));
        assert!(!relevant("Event 'change' on sink-input #3"));
        assert!(relevant("Event 'change' on sink #2"));
        assert!(relevant("Event 'change' on server #4294967295"));
    }
}
