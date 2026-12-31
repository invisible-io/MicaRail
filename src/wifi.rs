//! NetworkManager owns credentials and profile storage. Never put secrets in argv.
use crate::{
    RadioAction,
    wireless::{Request, Result, Row, State},
};
use std::{
    io::Write,
    net::Ipv4Addr,
    process::{Command, Stdio},
};

fn nm(args: &[&str], password: Option<&str>) -> Result<String> {
    let mut cmd = Command::new("timeout");
    cmd.env("LC_ALL", "C.UTF-8").args([
        "--kill-after=1",
        "24",
        "nmcli",
        "-w",
        "20",
        "-t",
        "-c",
        "no",
    ]);
    if password.is_some() {
        cmd.arg("--ask").stdin(Stdio::piped()).stdout(Stdio::null());
    } else {
        cmd.stdin(Stdio::null()).stdout(Stdio::piped());
    }
    if password.is_some_and(|p| p.len() > 256 || p.chars().any(char::is_control)) {
        return Err("Check the Wi-Fi password length and characters");
    }
    let mut child = cmd
        .args(args)
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "Install NetworkManager and coreutils")?;
    if let Some(password) = password
        && let Some(mut pipe) = child.stdin.take()
    {
        // A saved profile may complete before asking for a secret.
        let _ = writeln!(pipe, "{password}");
    }
    let output = child
        .wait_with_output()
        .map_err(|_| "NetworkManager did not respond")?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let error = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
    Err(match output.status.code() {
        Some(3 | 124 | 137) => "Request timed out. Check the network and retry",
        Some(126 | 127) => "nmcli is unavailable. Install NetworkManager",
        Some(8) => "NetworkManager is not running",
        _ if error.contains("permission")
            || error.contains("authorized")
            || error.contains("denied") =>
        {
            "Permission denied. Check NetworkManager access"
        }
        _ if error.contains("secrets") || error.contains("password") || password.is_some() => {
            "Connection failed. Check the password and signal"
        }
        _ if error.contains("not found") => "Network unavailable. Scan again",
        _ => "NetworkManager rejected the request. Refresh and retry",
    })
}

fn fields(line: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut field = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ':' => pieces.push(std::mem::take(&mut field)),
            '\\' => {
                if let Some(c) = chars.next() {
                    field.push(c);
                }
            }
            _ => field.push(c),
        }
    }
    pieces.push(field);
    pieces
}

fn band(mhz: u32) -> &'static str {
    match mhz {
        2400..=2500 => "2.4 GHz",
        4900..=5924 => "5 GHz",
        5925..=7125 => "6 GHz",
        _ => "Unknown band",
    }
}

fn networks(text: &str, uuid: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let f = fields(line);
        let [used, bssid, ssid, strength, freq, channel, security] = f.as_slice() else {
            continue;
        };
        if ssid.is_empty()
            || bssid.len() != 17
            || !bssid
                .split(':')
                .all(|part| part.len() == 2 && u8::from_str_radix(part, 16).is_ok())
        {
            continue;
        }
        let signal = strength.parse::<i32>().unwrap_or_default().clamp(0, 100);
        let mhz = freq
            .split_whitespace()
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or_default();
        let connected = used == "*";
        let secured = !security.is_empty() && security != "--" && security != "OWE";
        let security = if security.is_empty() || security == "--" {
            "Open"
        } else {
            security
        };
        let band = band(mhz);
        let prefix = if connected { "Connected   ·   " } else { "" };
        rows.push(Row {
            id: bssid.clone(),
            title: ssid.clone(),
            signal,
            connected,
            secured,
            profile: if connected {
                uuid.into()
            } else {
                String::new()
            },
            subtitle: format!("{prefix}{signal}%   ·   {band}   ·   {security}"),
            details: vec![
                ("BSSID", bssid.clone()),
                ("Channel", format!("{channel}   ·   {freq}")),
                ("Security", security.to_owned()),
            ],
            ..Default::default()
        });
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.signal));
    rows
}

fn standard(link: &str, six: bool) -> &'static str {
    let rate = link
        .lines()
        .find(|l| l.contains("tx bitrate:"))
        .unwrap_or("");
    if rate.contains("EHT-MCS") {
        "Wi-Fi 7"
    } else if rate.contains("HE-MCS") {
        if six { "Wi-Fi 6E" } else { "Wi-Fi 6" }
    } else if rate.contains("VHT-MCS") {
        "Wi-Fi 5"
    } else if rate.contains(" MCS ") {
        "Wi-Fi 4"
    } else {
        "Not reported"
    }
}

fn details(adapter: &str, row: &mut Row) -> Result<()> {
    let data = nm(
        &[
            "-f",
            "GENERAL.HWADDR,CAPABILITIES.SPEED,IP4.ADDRESS,IP4.GATEWAY,IP4.DNS",
            "device",
            "show",
            adapter,
        ],
        None,
    )?;
    let link = Command::new("timeout")
        .args(["2", "iw", "dev", adapter, "link"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    row.details.push((
        "Standard",
        standard(&link, row.subtitle.contains("6 GHz")).into(),
    ));
    for line in data.lines() {
        let f = fields(line);
        let [key, value] = f.as_slice() else { continue };
        if value.is_empty() {
            continue;
        }
        let name = match key.split('[').next() {
            Some("IP4.ADDRESS") => "IPv4",
            Some("IP4.GATEWAY") => "Gateway",
            Some("IP4.DNS") => "DNS",
            Some("GENERAL.HWADDR") => "MAC",
            Some("CAPABILITIES.SPEED") => "Link speed",
            _ => continue,
        };
        row.details.push((name, value.clone()));
    }
    Ok(())
}

pub fn read() -> Result<State> {
    let devices = nm(
        &["-f", "DEVICE,TYPE,STATE,CON-UUID", "device", "status"],
        None,
    )?;
    let wifi = devices
        .lines()
        .map(fields)
        .filter(|f| f.len() == 4 && f[1] == "wifi")
        .min_by_key(|f| f[2] != "connected")
        .ok_or("No Wi-Fi adapter detected")?;
    let adapter = &wifi[0];
    let radio = nm(&["-f", "WIFI,WIFI-HW", "general"], None)?;
    if radio.trim().ends_with(":disabled") {
        return Err("Wi-Fi blocked by hardware. Check airplane mode");
    }
    let mut state = State {
        adapter: adapter.clone(),
        enabled: radio.starts_with("enabled:"),
        ..Default::default()
    };
    if !state.enabled {
        state.status = "Wi-Fi is off".into();
        return Ok(state);
    }
    if wifi[2] == "unmanaged" {
        return Err("Wi-Fi adapter is not managed by NetworkManager");
    }
    let access = nm(
        &[
            "-f",
            "IN-USE,BSSID,SSID,SIGNAL,FREQ,CHAN,SECURITY",
            "device",
            "wifi",
            "list",
            "ifname",
            adapter,
            "--rescan",
            "no",
        ],
        None,
    )?;
    state.rows = networks(&access, &wifi[3]);
    state.status = if let Some(row) = state.rows.iter_mut().find(|r| r.connected) {
        details(adapter, row)?;
        format!("Connected to {}", row.title)
    } else if state.rows.is_empty() {
        "No networks found. Try scanning".into()
    } else {
        "Choose a network".into()
    };
    Ok(state)
}

fn settings(action: RadioAction, input: &str) -> Result<Vec<String>> {
    let mut args = Vec::new();
    let mut add = |k: &str, v: &str| {
        args.push(k.into());
        args.push(v.into());
    };
    match action {
        RadioAction::Dns => {
            let servers = input
                .split([',', ' '])
                .filter(|s| !s.is_empty())
                .map(str::parse::<Ipv4Addr>)
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|_| "Enter IPv4 DNS servers separated by commas")?;
            if !input.is_empty() && servers.is_empty() {
                return Err("Enter a DNS address or clear the field");
            }
            add(
                "ipv4.ignore-auto-dns",
                if servers.is_empty() { "no" } else { "yes" },
            );
            add(
                "ipv4.dns",
                &servers
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
            );
        }
        RadioAction::Address => {
            if input.is_empty() {
                add("ipv4.method", "auto");
                add("ipv4.addresses", "");
                add("ipv4.gateway", "");
            } else {
                let invalid = "Enter an IPv4 address/prefix and gateway";
                let (cidr, gateway) = input.split_once(' ').ok_or(invalid)?;
                let (address, prefix) = cidr.split_once('/').ok_or(invalid)?;
                if address.parse::<Ipv4Addr>().is_err()
                    || !prefix.parse::<u8>().is_ok_and(|p| (1..=32).contains(&p))
                    || gateway.parse::<Ipv4Addr>().is_err()
                {
                    return Err(invalid);
                }
                add("ipv4.method", "manual");
                add("ipv4.addresses", cidr);
                add("ipv4.gateway", gateway);
            }
        }
        RadioAction::Privacy if matches!(input, "random" | "permanent" | "stable") => {
            add("802-11-wireless.cloned-mac-address", input)
        }
        _ => return Err("Unsupported network setting"),
    }
    Ok(args)
}

pub fn act(state: &State, request: &Request) -> Result<()> {
    use RadioAction::*;
    let adapter = state.adapter.as_str();
    match request.action {
        Refresh => return Ok(()),
        Toggle => {
            nm(
                &["radio", "wifi", if request.turn_on { "on" } else { "off" }],
                None,
            )?;
        }
        Scan => {
            nm(&["device", "wifi", "rescan", "ifname", adapter], None)?;
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
        Connect => {
            let row = state.selected(request)?;
            let password =
                (!request.input.is_empty() && row.secured).then_some(request.input.as_str());
            nm(
                &["device", "wifi", "connect", &row.id, "ifname", adapter],
                password,
            )?;
        }
        action => {
            let row = state.selected(request)?;
            if !row.connected || row.profile.is_empty() {
                return Err("Connection unavailable. Refresh and retry");
            }
            let uuid = row.profile.as_str();
            match action {
                Disconnect => {
                    nm(&["connection", "down", "uuid", uuid], None)?;
                }
                Forget => {
                    nm(&["connection", "delete", "uuid", uuid], None)?;
                }
                _ => {
                    let options = settings(action, &request.input)?;
                    let mut args = vec!["connection", "modify", "uuid", uuid];
                    args.extend(options.iter().map(String::as_str));
                    nm(&args, None)?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escaped_names_and_sorted_signal() {
        let rows = networks(
            r"*:00\:00\:00\:00\:00\:01:lab\:a:22:2412 MHz:1:WPA2
 :00\:00\:00\:00\:00\:02:next:95:6115 MHz:33:
malformed",
            "uuid",
        );
        assert_eq!(rows.len(), 2);
        assert!(rows[0].subtitle.contains("6 GHz") && !rows[0].secured);
        assert_eq!(rows[1].title, "lab:a");
        assert_eq!(rows[1].profile, "uuid");
        assert_eq!(standard("tx bitrate: 300 HE-MCS 9", true), "Wi-Fi 6E");
        assert_eq!(standard("tx bitrate: 300", true), "Not reported");
    }
    #[test]
    fn validate_network_settings() {
        assert!(settings(RadioAction::Dns, "1.1.1.1, 8.8.8.8").is_ok());
        assert!(settings(RadioAction::Dns, "invalid").is_err());
        assert!(settings(RadioAction::Address, "10.0.0.1/33 10.0.0.2").is_err());
        assert!(settings(RadioAction::Address, "").is_ok());
        assert!(settings(RadioAction::Privacy, "arbitrary").is_err());
    }
    #[test]
    #[ignore = "reads the local NetworkManager adapter"]
    fn real_adapter() -> Result<()> {
        let state = read()?;
        assert!(!state.adapter.is_empty());
        assert!(state.rows.windows(2).all(|p| p[0].signal >= p[1].signal));
        println!(
            "{} access points, connected: {}",
            state.rows.len(),
            state.rows.iter().any(|r| r.connected)
        );
        Ok(())
    }
}
