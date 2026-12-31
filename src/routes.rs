//! Read port availability as well as device names. PipeWire exposes disconnected
//! HDMI sinks and monitor sources alongside usable speakers and microphones.
use crate::Result;
use serde_json::Value;
use slintlu::audio::{AudioState, Device, DeviceKind};
use std::{
    io::{self, Read},
    os::fd::AsRawFd,
    process::{Child, ChildStdout, Command, Stdio},
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const OUTPUT_LIMIT: usize = 8 * 1024 * 1024;
pub const RETRY: Duration = Duration::from_millis(25);

// All pactl processes are owned by background workers. At final application
// shutdown (after the event loop has stopped), wait for their kill/reap guards.
static CLOSING: AtomicBool = AtomicBool::new(false);
static ACTIVE: Mutex<usize> = Mutex::new(0);
static IDLE: Condvar = Condvar::new();

struct Permit;
impl Permit {
    fn acquire() -> io::Result<Self> {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if CLOSING.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        *active += 1;
        Ok(Self)
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        *active -= 1;
        IDLE.notify_all();
    }
}

pub fn shutdown() {
    let active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    CLOSING.store(true, Ordering::Release);
    let (active, _) = IDLE
        .wait_timeout_while(active, Duration::from_secs(2), |active| *active != 0)
        .unwrap_or_else(|e| e.into_inner());
    if *active != 0 {
        // SIGKILL cannot interrupt a task stuck in an uninterruptible kernel
        // operation. Do not hold application shutdown forever in that case.
        eprintln!("Audio subprocess cleanup did not finish before shutdown");
    }
}

pub fn cancelled(stop: &dyn Fn() -> bool) -> bool {
    CLOSING.load(Ordering::Acquire) || stop()
}

pub struct Process {
    child: Child,
    stdout: Option<ChildStdout>,
    _permit: Permit,
}

impl Process {
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        let permit = Permit::acquire()?;
        let child = command
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut process = Self {
            child,
            stdout: None,
            _permit: permit,
        };
        let pipe = process
            .child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Missing pactl stdout"))?;
        let fd = pipe.as_raw_fd();
        // SAFETY: the owned ChildStdout keeps fd valid for both fcntl calls.
        // Nonblocking reads let this worker observe cancellation even when
        // pactl is alive but produces no output.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }
        process.stdout = Some(pipe);
        Ok(process)
    }

    pub fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.stdout
            .as_mut()
            .ok_or_else(|| io::Error::other("Missing pactl stdout"))?
            .read(bytes)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // This guard never belongs to the Slint/UI thread.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn output(
    command: &mut Command,
    timeout: Duration,
    stop: &dyn Fn() -> bool,
) -> io::Result<Vec<u8>> {
    if cancelled(stop) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let mut process = Process::spawn(command)?;
    let start = Instant::now();
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        if cancelled(stop) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if start.elapsed() >= timeout {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match process.read(&mut buffer) {
            Ok(0) => {
                if let Some(status) = process.child.try_wait()? {
                    return if status.success() {
                        Ok(bytes)
                    } else {
                        Err(io::Error::other("Audio server unavailable"))
                    };
                }
            }
            Ok(n) => {
                if bytes.len() + n > OUTPUT_LIMIT {
                    return Err(io::Error::other("Audio response exceeds 8 MiB"));
                }
                bytes.extend_from_slice(&buffer[..n]);
                continue;
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => (),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
        std::thread::sleep(RETRY);
    }
}

fn query(args: &[&str], stop: &dyn Fn() -> bool) -> io::Result<Vec<u8>> {
    output(Command::new("pactl").args(args), COMMAND_TIMEOUT, stop)
}

fn devices(bytes: &[u8]) -> Result<Vec<Device>> {
    let rows: Vec<Value> = serde_json::from_slice(bytes)?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let name = row["name"].as_str()?;
            if name.ends_with(".monitor")
                || (!row["monitor_of_sink"].is_null() && row["monitor_of_sink"] != "n/a")
            {
                return None;
            }
            if let Some(ports) = row["ports"].as_array()
                && !ports.is_empty()
                && ports
                    .iter()
                    .all(|p| matches!(p["availability"].as_str(), Some("not available" | "no")))
            {
                return None;
            }
            let channels = row["volume"].as_object()?;
            let mut values = channels
                .values()
                .filter_map(|v| v["value"].as_f64())
                .peekable();
            values.peek()?;
            let (sum, n) = values.fold((0., 0.), |(sum, n), v| (sum + v, n + 1.));
            Some(Device {
                name: name.into(),
                description: row["description"].as_str().unwrap_or_default().into(),
                muted: row["mute"].as_bool().unwrap_or(false),
                volume: (sum / n / 65536.) as f32,
            })
        })
        .collect())
}

fn default_name(kind: DeviceKind, stop: &dyn Fn() -> bool) -> Option<String> {
    let key = match kind {
        DeviceKind::Input => "get-default-source",
        DeviceKind::Output => "get-default-sink",
    };
    Some(
        String::from_utf8(query(&[key], stop).ok()?)
            .ok()?
            .trim()
            .to_owned(),
    )
}

pub fn state(stop: &dyn Fn() -> bool) -> Result<AudioState> {
    let state = AudioState {
        outputs: devices(&query(&["-f", "json", "list", "sinks"], stop)?)?,
        inputs: devices(&query(&["-f", "json", "list", "sources"], stop)?)?,
        default_output: default_name(DeviceKind::Output, stop),
        default_input: default_name(DeviceKind::Input, stop),
    };
    if cancelled(stop) {
        return Err(io::Error::from(io::ErrorKind::Interrupted).into());
    }
    Ok(state)
}

pub fn switch(kind: DeviceKind, name: &str, stop: &dyn Fn() -> bool) -> Result<()> {
    let state = state(stop)?;
    let (devices, key) = match kind {
        DeviceKind::Input => (state.inputs, "set-default-source"),
        DeviceKind::Output => (state.outputs, "set-default-sink"),
    };
    if !devices.iter().any(|d| d.name == name) {
        return Err("Device disconnected".into());
    }
    query(&[key, name], stop)?;
    if default_name(kind, stop).as_deref() != Some(name) {
        return Err("Default device did not change".into());
    }
    Ok(())
}

pub fn change(kind: DeviceKind, percent: i32, stop: &dyn Fn() -> bool) -> io::Result<()> {
    let (target, volume, mute) = match kind {
        DeviceKind::Input => ("@DEFAULT_SOURCE@", "set-source-volume", "set-source-mute"),
        DeviceKind::Output => ("@DEFAULT_SINK@", "set-sink-volume", "set-sink-mute"),
    };
    if percent < 0 {
        query(&[mute, target, "toggle"], stop)?;
    } else {
        query(
            &[volume, target, &format!("{}%", percent.clamp(0, 100))],
            stop,
        )?;
    }
    Ok(())
}

#[test]
fn audio_command_times_out_and_returns_cancellation_promptly() {
    let start = Instant::now();
    let result = output(
        Command::new("sleep").arg("30"),
        Duration::from_millis(50),
        &|| false,
    );
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() < Duration::from_secs(2));
    let start = Instant::now();
    let result = output(
        Command::new("sleep").arg("30"),
        Duration::from_secs(20),
        &|| start.elapsed() >= Duration::from_millis(50),
    );
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(
        output(
            Command::new("printf").arg("fixture"),
            Duration::from_secs(2),
            &|| false
        )
        .unwrap(),
        b"fixture"
    );
}

#[test]
fn process_drop_kills_and_reaps_the_owned_child() {
    let child = Process::spawn(Command::new("sleep").arg("30")).unwrap();
    let pid = child.child.id() as libc::pid_t;
    drop(child);
    // SAFETY: waitpid with WNOHANG queries only the specific child we owned;
    // its status must already have been reaped by the guard.
    assert_eq!(
        unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) },
        -1
    );
    assert_eq!(
        io::Error::last_os_error().raw_os_error(),
        Some(libc::ECHILD)
    );
}

#[test]
fn filters_unplugged_ports_and_monitors() {
    let rows=br#"[
        {"name":"loop.monitor","volume":{"left":{"value":65536}}},
        {"name":"hdmi","ports":[{"availability":"not available"}],"volume":{"left":{"value":65536}}},
        {"name":"mic","ports":[{"availability":"availability unknown"}],"volume":{"left":{"value":32768}},"mute":true}
    ]"#;
    let list = devices(rows).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "mic");
    assert_eq!(list[0].volume, 0.5);
    assert!(list[0].muted);
}

#[test]
#[ignore = "queries local audio hardware"]
fn live_routes() {
    let s = state(&|| false).unwrap();
    println!(
        "Available outputs {}, inputs {}",
        s.outputs.len(),
        s.inputs.len()
    );
    assert!(s.output().is_some() || s.input().is_some());
}
