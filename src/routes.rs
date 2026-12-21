//! Read port availability as well as device names. PipeWire exposes disconnected
//! HDMI sinks and monitor sources alongside usable speakers and microphones.
use crate::Result;
use serde_json::Value;
use slintlu::audio::{AudioState, Device, DeviceKind, Pactl};
use std::process::Command;

fn query(args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("pactl")
        .env("LC_ALL", "C")
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err("Audio server unavailable".into());
    }
    Ok(output.stdout)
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

fn default_name(kind: DeviceKind) -> Option<String> {
    let key = match kind {
        DeviceKind::Input => "get-default-source",
        DeviceKind::Output => "get-default-sink",
    };
    Some(
        String::from_utf8(query(&[key]).ok()?)
            .ok()?
            .trim()
            .to_owned(),
    )
}

pub fn state() -> Result<AudioState> {
    Ok(AudioState {
        outputs: devices(&query(&["-f", "json", "list", "sinks"])?)?,
        inputs: devices(&query(&["-f", "json", "list", "sources"])?)?,
        default_output: default_name(DeviceKind::Output),
        default_input: default_name(DeviceKind::Input),
    })
}

pub fn switch(kind: DeviceKind, name: &str) -> Result<()> {
    let state = state()?;
    let devices = match kind {
        DeviceKind::Input => state.inputs,
        DeviceKind::Output => state.outputs,
    };
    if !devices.iter().any(|d| d.name == name) {
        return Err("Device disconnected".into());
    }
    Pactl.set_default(kind, name)?;
    if default_name(kind).as_deref() != Some(name) {
        return Err("Default device did not change".into());
    }
    Ok(())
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
    let s = state().unwrap();
    println!(
        "Available outputs {}, inputs {}",
        s.outputs.len(),
        s.inputs.len()
    );
    assert!(s.output().is_some() || s.input().is_some());
}
