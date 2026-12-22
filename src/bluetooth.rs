//! BlueZ keeps discovery scoped to the requesting D-Bus connection.
use crate::{
    RadioAction,
    wireless::{Request, Result, Row, State},
};
use std::{collections::HashMap, time::Duration};
use zbus::{Connection, ObjectPath, OwnedVariant, Proxy, fdo::ManagedObjects};

const SERVICE: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
type Props = HashMap<String, OwnedVariant>;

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

fn parse(objects: &ManagedObjects) -> Result<State> {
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
        enabled: flag(props, "Powered"),
        ..Default::default()
    };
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
        "No devices yet. Make a device discoverable and scan".into()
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
    parse(&objects)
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
            Toggle => adapter
                .set_property("Powered", !state.enabled)
                .await
                .map_err(explain),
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
    fn unavailable_and_denied_are_distinct() {
        assert_eq!(
            parse(&ManagedObjects::default()).err(),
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
