use slintlu::audio::{DeviceKind, Pactl};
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

impl Level {
    pub fn adjust(&mut self, step: i32) {
        if step == 0 {
            self.muted = !self.muted;
        } else {
            self.percent = (self.percent + step.signum() * 5).clamp(0, 100);
        }
    }
}

fn read() -> Option<Level> {
    let state = Pactl.state().ok()?;
    let sink = state.output()?;
    Some(Level {
        percent: (sink.volume * 100.0).round() as i32,
        muted: sink.muted,
    })
}

fn change(step: i32) -> io::Result<()> {
    if step == 0 {
        return Pactl.toggle_muted(DeviceKind::Output);
    }
    let mut level = read().ok_or_else(|| io::Error::other("No output device"))?;
    level.adjust(step);
    Pactl.set_volume(DeviceKind::Output, level.percent as f32 / 100.0)
}

fn relevant(event: &str) -> bool {
    [" on sink #", " on server #", " on card #"]
        .iter()
        .any(|kind| event.contains(kind))
}

enum Message {
    Refresh,
    Adjust(i32),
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
        publish: impl Fn(Option<Level>) + Send + 'static,
    ) -> io::Result<(Self, impl Fn(i32) + 'static)> {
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
            publish(read());
            while let Ok(message) = rx.recv() {
                if done.load(Ordering::Acquire) {
                    break;
                }
                match message {
                    Message::Offline => {
                        publish(None);
                        break;
                    }
                    Message::Refresh => publish(read()),
                    Message::Adjust(step) => {
                        if let Err(e) = change(step) {
                            eprintln!("Audio control failed: {e}");
                            publish(read());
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn step_is_bounded_and_mute_keeps_volume() {
        let mut level = Level {
            percent: 98,
            muted: false,
        };
        level.adjust(1);
        level.adjust(0);
        assert_eq!(
            level,
            Level {
                percent: 100,
                muted: true
            }
        );
        level.percent = 2;
        level.adjust(-1);
        assert_eq!(level.percent, 0);
    }
    #[test]
    fn ignores_stream_and_client_churn() {
        assert!(!relevant("Event 'new' on client #3"));
        assert!(!relevant("Event 'change' on sink-input #3"));
        assert!(relevant("Event 'change' on sink #2"));
        assert!(relevant("Event 'change' on server #4294967295"));
    }
}
