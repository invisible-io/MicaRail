//! XDG desktop requests. Each cast owns its bus connection until the stream ends.
use crate::Result;
use futures_util::StreamExt;
use std::path::PathBuf;
use std::{collections::HashMap, os::fd::OwnedFd};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant};

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const CAST: &str = "org.freedesktop.portal.ScreenCast";
type Reply = HashMap<String, OwnedVariant>;
type Options<'a> = HashMap<&'a str, Variant<'a>>;

async fn request(
    proxy: &Proxy<'_>,
    name: &str,
    body: &(impl serde::Serialize + zbus::DynamicType),
) -> Result<Reply> {
    let bus = proxy.connection();
    let sender = bus
        .unique_name()
        .ok_or("Missing bus name")?
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");
    let path = format!("{PATH}/request/{sender}/{name}");
    let listener = Proxy::new(
        bus,
        SERVICE,
        path.as_str(),
        "org.freedesktop.portal.Request",
    )
    .await?;
    // Subscribe before the call. A portal can reply before the method returns.
    let mut replies = listener.receive_signal("Response").await?;
    let handle: OwnedObjectPath = proxy.call(name, body).await?;
    if handle.as_str() != path {
        return Err("Unexpected portal request handle".into());
    }
    let message = replies.next().await.ok_or("Portal disconnected")?;
    let (code, results): (u32, Reply) = message.body().deserialize()?;
    match code {
        0 => Ok(results),
        1 => Err("Selection cancelled".into()),
        _ => Err("Desktop portal declined the request".into()),
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct Support {
    pub screen: bool,
    pub window: bool,
    pub cursor: bool,
}

pub fn support() -> Result<Support> {
    zbus::block_on(async {
        let bus = Connection::session().await?;
        let proxy = Proxy::new(&bus, SERVICE, PATH, CAST).await?;
        let types: u32 = proxy.get_property("AvailableSourceTypes").await?;
        let modes: u32 = proxy
            .get_property("AvailableCursorModes")
            .await
            .unwrap_or_default();
        Ok(Support {
            screen: types & 1 != 0,
            window: types & 2 != 0,
            cursor: modes & 3 == 3,
        })
    })
}

pub struct Stream {
    pub bus: Connection,
    pub node: u32,
    pub fd: OwnedFd,
}

pub fn select(window: bool, cursor: bool) -> Result<Stream> {
    zbus::block_on(async {
        let bus = Connection::session().await?;
        let proxy = Proxy::new(&bus, SERVICE, PATH, CAST).await?;
        let create = Options::from([
            ("handle_token", "CreateSession".into()),
            ("session_handle_token", "micarail".into()),
        ]);
        let mut reply = request(&proxy, "CreateSession", &(create,)).await?;
        let handle = String::try_from(reply.remove("session_handle").ok_or("Missing session")?)?;
        let session = OwnedObjectPath::try_from(handle)?;
        let select = Options::from([
            ("handle_token", "SelectSources".into()),
            ("types", Variant::from(if window { 2u32 } else { 1u32 })),
            (
                "cursor_mode",
                Variant::from(if cursor { 2u32 } else { 1u32 }),
            ),
        ]);
        request(&proxy, "SelectSources", &(&session, select)).await?;
        let start = Options::from([("handle_token", "Start".into())]);
        let mut reply = request(&proxy, "Start", &(&session, "", start)).await?;
        let streams =
            Vec::<(u32, Reply)>::try_from(reply.remove("streams").ok_or("Missing streams")?)?;
        let (node, _) = streams.first().ok_or("Empty stream selection")?;
        let fd: zbus::OwnedFd = proxy
            .call("OpenPipeWireRemote", &(&session, Options::new()))
            .await?;
        Ok(Stream {
            bus,
            node: *node,
            fd: fd.into(),
        })
    })
}

#[test]
#[ignore = "queries the desktop portal without opening a stream"]
fn live_capabilities() {
    let capabilities = support().unwrap();
    assert!(capabilities.screen || capabilities.window);
    println!("{capabilities:?}");
}

pub fn local_file(url: &str) -> Option<PathBuf> {
    let path = url.strip_prefix("file://")?;
    if !path.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::new();
    let mut chars = path.bytes();
    while let Some(b) = chars.next() {
        bytes.push(if b == b'%' {
            let hi = (chars.next()? as char).to_digit(16)?;
            let lo = (chars.next()? as char).to_digit(16)?;
            (hi * 16 + lo) as u8
        } else {
            b
        });
    }
    Some(String::from_utf8(bytes).ok()?.into())
}

pub fn choose_folder() -> Result<PathBuf> {
    zbus::block_on(async {
        let bus = Connection::session().await?;
        let proxy = Proxy::new(&bus, SERVICE, PATH, "org.freedesktop.portal.FileChooser").await?;
        let options = Options::from([
            ("handle_token", "OpenFile".into()),
            ("directory", true.into()),
            ("multiple", false.into()),
        ]);
        let mut reply = request(
            &proxy,
            "OpenFile",
            &("", "Choose a wallpaper folder", options),
        )
        .await?;
        let uris = Vec::<String>::try_from(reply.remove("uris").ok_or("Missing folder")?)?;
        uris.first()
            .and_then(|s| local_file(s))
            .filter(|p| p.is_dir())
            .ok_or_else(|| "Choose a local folder".into())
    })
}
