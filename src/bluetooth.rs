//! BlueZ keeps discovery scoped to the requesting D-Bus connection.
use crate::{
    RadioAction,
    wireless::{Request, Result, Row, State},
};
use std::{collections::HashMap, fs, io::Write, path::Path, time::Duration};
use zbus::{Connection, ObjectPath, OwnedVariant, Proxy, fdo::ManagedObjects};

const SERVICE: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
type Props = HashMap<String, OwnedVariant>;

const HARD: &str = "Hardware block. Use the physical radio switch";
const SOFT: &str = "Software block. Turn on to unblock Bluetooth";
const ACCESS: &str = "Access denied. Check rfkill permissions";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Block {
    Hard,
    Soft(u32),
    Clear,
}

fn block(root: &Path, adapter: &str) -> Result<Block> {
    let name = adapter
        .rsplit('/')
        .next()
        .ok_or("Missing Bluetooth adapter")?;
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Block::Clear),
        Err(_) => return Err(ACCESS),
    };
    for entry in entries {
        let path = entry.map_err(|_| ACCESS)?.path();
        let read = |key| fs::read_to_string(path.join(key)).map_err(|_| ACCESS);
        if read("type")?.trim() != "bluetooth" || read("name")?.trim() != name {
            continue;
        }
        return match (read("hard")?.trim(), read("soft")?.trim()) {
            ("1", _) => Ok(Block::Hard),
            ("0", "1") => Ok(Block::Soft(
                read("index")?
                    .trim()
                    .parse()
                    .map_err(|_| "Invalid rfkill index")?,
            )),
            ("0", "0") => Ok(Block::Clear),
            _ => Err("Invalid rfkill state"),
        };
    }
    Ok(Block::Clear)
}

fn radio_block(adapter: &str) -> Result<Block> {
    block(Path::new("/sys/class/rfkill"), adapter)
}

fn unblock(index: u32) -> Result<()> {
    // Linux rfkill_event v1: native index, Bluetooth, CHANGE, soft, hard.
    // Never use CHANGE_ALL, which would affect other adapters.
    let mut event = [0, 0, 0, 0, 2, 2, 0, 0];
    event[..4].copy_from_slice(&index.to_ne_bytes());
    fs::OpenOptions::new()
        .write(true)
        .open("/dev/rfkill")
        .and_then(|mut file| file.write_all(&event))
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                ACCESS
            } else {
                "Cannot unblock Bluetooth. Check /dev/rfkill"
            }
        })
}

fn explain(error: impl ToString) -> &'static str {
    let message = error.to_string().to_ascii_lowercase();
    if message.contains("denied")
        || message.contains("notauthorized")
        || message.contains("notpermitted")
    {
        "Permission denied. Check BlueZ access"
    } else if message.contains("timeout")
        || message.contains("timed out")
        || message.contains("noreply")
    {
        "Bluetooth timed out. Check the device and retry"
    } else if message.contains("auth") || message.contains("agent") {
        "Pairing failed. Check the code and desktop pairing agent"
    } else if message.contains("notready") {
        "Adapter not ready. Check power and airplane mode"
    } else if message.contains("serviceunknown") || message.contains("namehasnoowner") {
        "BlueZ is unavailable. Check the Bluetooth service"
    } else {
        "Bluetooth request failed. Check range and scan again"
    }
}

fn flag(properties: &Props, key: &str) -> bool {
    properties
        .get(key)
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or_default()
}

fn label<'a>(properties: &'a Props, key: &str) -> Option<&'a str> {
    properties
        .get(key)
        .and_then(|v| <&str>::try_from(v).ok())
        .filter(|s| !s.is_empty())
}

fn parse(objects: &ManagedObjects, inspect: impl FnOnce(&str) -> Result<Block>) -> Result<State> {
    let (path, props) = objects
        .iter()
        .filter_map(|(path, ifaces)| {
            ifaces
                .iter()
                .find(|(name, _)| name.as_str() == ADAPTER)
                .map(|(_, props)| (path.as_str(), props))
        })
        .min_by_key(|(path, props)| (!flag(props, "Powered"), *path))
        .ok_or("No Bluetooth adapter detected")?;
    let mut state = State {
        adapter: path.into(),
        enabled: props
            .get("Powered")
            .and_then(|v| bool::try_from(v).ok())
            .ok_or("Cannot read Bluetooth power state")?,
        ..Default::default()
    };
    match inspect(path)? {
        Block::Hard => {
            state.hard_blocked = true;
            state.enabled = false;
            state.status = HARD.into();
        }
        Block::Soft(_) => {
            state.enabled = false;
            state.status = SOFT.into();
        }
        Block::Clear => {}
    }
    if !state.status.is_empty() {
        return Ok(state);
    }
    if !state.enabled {
        state.status = "Bluetooth is off".into();
        return Ok(state);
    }
    let prefix = format!("{path}/dev_");
    for (object, interfaces) in objects {
        if !object.as_str().starts_with(&prefix) {
            continue;
        }
        let get = |iface: &str| {
            interfaces
                .iter()
                .find(|(name, _)| name.as_str() == iface)
                .map(|(_, props)| props)
        };
        let Some(device) = get(DEVICE) else { continue };
        let address = label(device, "Address").unwrap_or("");
        let title = label(device, "Alias")
            .or_else(|| label(device, "Name"))
            .unwrap_or(address);
        let kind = label(device, "Icon").unwrap_or("bluetooth");
        let connected = flag(device, "Connected");
        let paired = flag(device, "Paired");
        let battery = get("org.bluez.Battery1")
            .and_then(|p| p.get("Percentage"))
            .and_then(|v| u8::try_from(v).ok())
            .filter(|n| *n <= 100);
        let status = if connected {
            "Connected"
        } else if paired {
            "Paired"
        } else {
            "Discovered"
        };
        let charge = battery
            .map(|n| format!("   ·   Battery {n}%"))
            .unwrap_or_default();
        state.rows.push(Row {
            id: object.as_str().into(),
            title: title.into(),
            subtitle: format!("{status}{charge}"),
            details: vec![
                ("Type", kind.replace('-', " ")),
                ("Address", address.into()),
            ],
            icon: kind.into(),
            connected,
            profile: if paired {
                object.as_str().into()
            } else {
                String::new()
            },
            ..Default::default()
        });
    }
    state.rows.sort_by(|a, b| {
        (!a.connected, a.profile.is_empty(), &a.title).cmp(&(
            !b.connected,
            b.profile.is_empty(),
            &b.title,
        ))
    });
    let count = state.rows.iter().filter(|r| r.connected).count();
    state.status = if state.rows.is_empty() {
        "Bluetooth is on. Scan to find devices".into()
    } else {
        format!("{count} connected   ·   {} devices", state.rows.len())
    };
    Ok(state)
}

async fn system() -> Result<Connection> {
    zbus::connection::Builder::system()
        .method_timeout(Duration::from_secs(30))
        .build()
        .await
        .map_err(explain)
}

async fn proxy<'a>(bus: &'a Connection, path: &'a str, iface: &'static str) -> Result<Proxy<'a>> {
    Proxy::new(bus, SERVICE, path, iface).await.map_err(explain)
}

async fn objects(bus: &Connection) -> Result<State> {
    let manager = proxy(bus, "/", "org.freedesktop.DBus.ObjectManager").await?;
    let objects: ManagedObjects = manager
        .call("GetManagedObjects", &())
        .await
        .map_err(explain)?;
    parse(&objects, radio_block)
}

pub fn read() -> Result<State> {
    zbus::block_on(async { objects(&system().await?).await })
}

pub fn act(state: &State, request: &Request) -> Result<()> {
    use RadioAction::*;
    if request.action == Refresh {
        return Ok(());
    }
    zbus::block_on(async {
        let bus = system().await?;
        let adapter = proxy(&bus, &state.adapter, ADAPTER).await?;
        match request.action {
            Toggle => {
                if request.turn_on {
                    match radio_block(&state.adapter)? {
                        Block::Hard => return Err(HARD),
                        Block::Soft(index) => unblock(index)?,
                        Block::Clear => {}
                    }
                }
                // A fresh Get avoids relying on the proxy cache or an old poll.
                let powered = || async {
                    let props =
                        proxy(&bus, &state.adapter, "org.freedesktop.DBus.Properties").await?;
                    let value: OwnedVariant = props
                        .call("Get", &(ADAPTER, "Powered"))
                        .await
                        .map_err(explain)?;
                    bool::try_from(&value).map_err(|_| "Cannot read Bluetooth power state")
                };
                if powered().await? != request.turn_on {
                    adapter
                        .set_property("Powered", request.turn_on)
                        .await
                        .map_err(explain)?;
                }
                for _ in 0..10 {
                    if powered().await? == request.turn_on {
                        return Ok(());
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err("BlueZ did not confirm the requested power state")
            }
            Scan => {
                adapter
                    .call::<_, _, ()>("StartDiscovery", &())
                    .await
                    .map_err(explain)?;
                std::thread::sleep(Duration::from_secs(6));
                adapter.call("StopDiscovery", &()).await.map_err(explain)
            }
            action => {
                let device = state.selected(request)?;
                if action == Forget {
                    let path = ObjectPath::try_from(device.id.as_str()).map_err(explain)?;
                    return adapter
                        .call("RemoveDevice", &(path,))
                        .await
                        .map_err(explain);
                }
                let device = proxy(&bus, &device.id, DEVICE).await?;
                let method = match action {
                    Pair => "Pair",
                    Connect => "Connect",
                    Disconnect => "Disconnect",
                    _ => return Err("Unsupported Bluetooth operation"),
                };
                device.call(method, &()).await.map_err(explain)
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn powered_off_adapter_without_devices_can_be_enabled() {
        let mut objects = ManagedObjects::default();
        objects.insert(
            "/org/bluez/hci0".try_into().unwrap(),
            HashMap::from([(
                ADAPTER.try_into().unwrap(),
                HashMap::from([("Powered".into(), OwnedVariant::from(false))]),
            )]),
        );
        for (blocked, status) in [
            (Block::Hard, HARD),
            (Block::Soft(3), SOFT),
            (Block::Clear, "Bluetooth is off"),
        ] {
            let state = parse(&objects, |_| Ok(blocked)).unwrap();
            assert_eq!(state.status, status);
            assert!(!state.enabled && !state.adapter.is_empty() && state.rows.is_empty());
            assert_eq!(state.hard_blocked, blocked == Block::Hard);
        }
        assert_eq!(parse(&objects, |_| Err(ACCESS)).err(), Some(ACCESS));
    }

    #[test]
    fn unavailable_and_denied_are_distinct() {
        assert_eq!(
            parse(&ManagedObjects::default(), |_| Ok(Block::Clear)).err(),
            Some("No Bluetooth adapter detected")
        );
        assert!(explain("org.bluez.Error.NotAuthorized").contains("Permission"));
        assert!(explain("org.bluez.Error.AuthenticationFailed").contains("Pairing"));
    }
    #[test]
    #[ignore = "reads the local BlueZ adapter"]
    fn real_adapter() -> Result<()> {
        let state = read()?;
        println!(
            "Bluetooth enabled: {}, devices: {}",
            state.enabled,
            state.rows.len()
        );
        assert!(!state.adapter.is_empty());
        Ok(())
    }
}
