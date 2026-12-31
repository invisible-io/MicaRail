//! MPRIS snapshots and addressed playback commands. Never infer a new state
//! from a successful method call: players may acknowledge before updating it.
use futures_util::{StreamExt, stream};
use std::{
    cell::Cell,
    collections::HashMap,
    time::{Duration, Instant},
};
use zbus::{Connection, ObjectPath, OwnedVariant, Proxy, Variant};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
const CALL_TIMEOUT: Duration = Duration::from_secs(2);
const SNAPSHOT_BUDGET: Duration = Duration::from_secs(2);
const CONFIRM_BUDGET: Duration = Duration::from_millis(1200);
const MICROS: f64 = 1_000_000.0;

type Properties = HashMap<String, OwnedVariant>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    name: String,
    owner: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    #[default]
    Unknown,
    Stopped,
    Paused,
    Playing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Player {
    pub target: Target,
    pub identity: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: String,
    pub status: Status,
    pub position: Option<i64>,
    pub length: Option<i64>,
    track_id: Option<String>,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_go_next: bool,
    pub can_go_previous: bool,
    can_seek: bool,
}

impl Player {
    pub fn playing(&self) -> bool {
        self.status == Status::Playing
    }

    pub fn can_toggle(&self) -> bool {
        match self.status {
            Status::Playing => self.can_pause,
            Status::Paused | Status::Stopped => self.can_play,
            Status::Unknown => false,
        }
    }

    pub fn timeline(&self) -> Option<(i64, i64)> {
        let length = self.length.filter(|&n| n > 0)?;
        let position = self.position.filter(|&n| n >= 0)?.min(length);
        Some((position, length))
    }

    pub fn seekable(&self) -> bool {
        self.can_seek && self.track_id.is_some() && self.timeline().is_some()
    }

    // Some providers reuse track IDs; also compare the public track metadata
    // and duration before acting on the user's captured track.
    pub fn same_track(&self, other: &Self) -> bool {
        self.target == other.target
            && self.track_id == other.track_id
            && self.length == other.length
            && self.title == other.title
            && self.artist == other.artist
            && self.album == other.album
    }
}

pub fn seconds(micros: i64) -> f64 {
    micros as f64 / MICROS
}

fn label(properties: &Properties, key: &str) -> String {
    match properties.get(key).map(|v| &**v) {
        Some(Variant::Str(s)) => s.to_string(),
        Some(Variant::ObjectPath(p)) => p.to_string(),
        Some(Variant::Array(items)) => items
            .iter()
            .filter_map(|v| String::try_from(v).ok())
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

fn number(properties: &Properties, key: &str) -> Option<i64> {
    match properties.get(key).map(|v| &**v) {
        Some(Variant::I64(v)) => Some(*v),
        Some(Variant::U64(v)) => i64::try_from(*v).ok(),
        Some(Variant::I32(v)) => Some(i64::from(*v)),
        _ => None,
    }
}

fn flag(properties: &Properties, key: &str) -> bool {
    properties
        .get(key)
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(false)
}

fn parse(target: Target, identity: String, mut properties: Properties) -> Player {
    let status = match label(&properties, "PlaybackStatus").as_str() {
        "Playing" => Status::Playing,
        "Paused" => Status::Paused,
        "Stopped" => Status::Stopped,
        _ => Status::Unknown,
    };
    let metadata: Properties = properties
        .remove("Metadata")
        .and_then(|v| Properties::try_from(v).ok())
        .unwrap_or_default();
    let track = label(&metadata, "mpris:trackid");
    let track_id =
        (track != NO_TRACK && track != "/" && ObjectPath::try_from(track.as_str()).is_ok())
            .then_some(track);
    let control = flag(&properties, "CanControl");
    Player {
        target,
        identity,
        title: label(&metadata, "xesam:title"),
        artist: label(&metadata, "xesam:artist"),
        album: label(&metadata, "xesam:album"),
        art_url: label(&metadata, "mpris:artUrl"),
        status,
        position: number(&properties, "Position").filter(|&n| n >= 0),
        length: number(&metadata, "mpris:length").filter(|&n| n > 0),
        track_id,
        can_play: control && flag(&properties, "CanPlay"),
        can_pause: control && flag(&properties, "CanPause"),
        can_go_next: control && flag(&properties, "CanGoNext"),
        can_go_previous: control && flag(&properties, "CanGoPrevious"),
        can_seek: control && flag(&properties, "CanSeek"),
    }
}

// Keep a displayed player among equally active sessions. This prevents
// pausing one of several browser sessions from arbitrarily switching to
// another paused player with an alphabetically earlier bus name.
pub fn active(players: Vec<Player>, preferred: Option<&Target>) -> Option<Player> {
    let mut best: Option<Player> = None;
    for player in players {
        if best.as_ref().is_none_or(|old| {
            player.status > old.status
                || (player.status == old.status && Some(&player.target) == preferred)
        }) {
            best = Some(player);
        }
    }
    best
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Play,
    Pause,
    Next,
    Previous,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intent {
    Transport(Transport),
    Seek(f32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Method {
    Transport(Transport),
    SetPosition(String, i64),
}

const CHANGED: &str = "Player or track changed. Try again.";
const REJECTED: &str = "Player rejected the command";
const SEEK_UNAVAILABLE: &str = "Seeking is unavailable for this track";
const UNCONFIRMED: &str = "Player did not confirm the change";

trait Backend {
    fn read(&self, target: &Target) -> std::result::Result<Player, ()>;
    fn send(&self, target: &Target, method: &Method) -> std::result::Result<(), ()>;
}

pub struct Outcome {
    pub player: Option<Player>,
    pub error: Option<&'static str>,
}

impl Outcome {
    fn new(player: Option<Player>, error: Option<&'static str>) -> Self {
        Self { player, error }
    }
}

fn execute(
    bus: &impl Backend,
    expected: &Player,
    intent: Intent,
    stop: &dyn Fn() -> bool,
    wait: impl Fn(),
) -> Outcome {
    if stop() {
        return Outcome::new(None, None);
    }
    let Ok(mut actual) = bus.read(&expected.target) else {
        return Outcome::new(None, Some(CHANGED));
    };
    if actual.target != expected.target {
        return Outcome::new(Some(actual), Some(CHANGED));
    }
    actual.identity = expected.identity.clone();
    let method = match intent {
        Intent::Transport(action) => match action {
            Transport::Play if actual.playing() => return Outcome::new(Some(actual), None),
            Transport::Pause if matches!(actual.status, Status::Paused | Status::Stopped) => {
                return Outcome::new(Some(actual), None);
            }
            Transport::Play if actual.can_play => Method::Transport(action),
            Transport::Pause if actual.can_pause => Method::Transport(action),
            Transport::Next if actual.can_go_next => Method::Transport(action),
            Transport::Previous if actual.can_go_previous => Method::Transport(action),
            _ => return Outcome::new(Some(actual), Some(REJECTED)),
        },
        Intent::Seek(fraction) => {
            if !expected.same_track(&actual) {
                return Outcome::new(Some(actual), Some(CHANGED));
            }
            let Some((_, length)) = actual.timeline().filter(|_| actual.seekable()) else {
                return Outcome::new(Some(actual), Some(SEEK_UNAVAILABLE));
            };
            if !fraction.is_finite() {
                return Outcome::new(Some(actual), Some(SEEK_UNAVAILABLE));
            }
            let position = ((f64::from(fraction.clamp(0., 1.)) * length as f64).round() as i64)
                .clamp(0, length);
            let Some(track) = actual.track_id.clone() else {
                return Outcome::new(Some(actual), Some(SEEK_UNAVAILABLE));
            };
            Method::SetPosition(track, position)
        }
    };
    if stop() {
        return Outcome::new(None, None);
    }
    if bus.send(&expected.target, &method).is_err() {
        return Outcome::new(Some(actual), Some(REJECTED));
    }
    // The reply to Play/Pause/SetPosition need not mean the provider has
    // finished the transition. Read the actual properties with a short,
    // bounded retry; do not change the icon or position optimistically.
    let started = Instant::now();
    for attempt in 0..=4 {
        if stop() {
            return Outcome::new(None, None);
        }
        let Ok(next) = bus.read(&expected.target) else {
            return Outcome::new(None, Some(CHANGED));
        };
        actual = next;
        if actual.target != expected.target {
            return Outcome::new(Some(actual), Some(CHANGED));
        }
        actual.identity = expected.identity.clone();
        let confirmed = match &method {
            Method::Transport(Transport::Play) => actual.playing(),
            Method::Transport(Transport::Pause) => {
                matches!(actual.status, Status::Paused | Status::Stopped)
            }
            Method::Transport(Transport::Next | Transport::Previous) => true,
            Method::SetPosition(_, position) => {
                if !expected.same_track(&actual) {
                    return Outcome::new(Some(actual), Some(CHANGED));
                }
                actual
                    .position
                    .is_some_and(|p| p.abs_diff(*position) <= 1_500_000)
            }
        };
        if confirmed {
            return Outcome::new(Some(actual), None);
        }
        if attempt == 4 || started.elapsed() >= CONFIRM_BUDGET {
            break;
        }
        wait();
    }
    Outcome::new(Some(actual), Some(UNCONFIRMED))
}

fn ordered_names(
    mut names: Vec<String>,
    preferred: Option<&Target>,
    rotation: usize,
) -> Vec<String> {
    names.sort();
    let first = preferred
        .and_then(|target| names.iter().position(|name| *name == target.name))
        .map(|index| names.remove(index));
    if !names.is_empty() {
        let length = names.len();
        names.rotate_left(rotation % length);
    }
    if let Some(first) = first {
        names.insert(0, first);
    }
    names
}

pub struct Client {
    connection: Connection,
    rotation: Cell<usize>,
}

impl Client {
    pub fn connect() -> zbus::Result<Self> {
        zbus::block_on(async {
            Ok(Self {
                connection: zbus::connection::Builder::session()
                    .method_timeout(CALL_TIMEOUT)
                    .build()
                    .await?,
                rotation: Cell::new(0),
            })
        })
    }

    async fn owner(&self, name: &str) -> zbus::Result<String> {
        let dbus = zbus::fdo::DBusProxy::new(&self.connection).await?;
        let name = zbus::names::BusName::try_from(name)?;
        Ok(dbus.get_name_owner(name).await?.to_string())
    }

    async fn read_player(
        &self,
        target: Target,
        identity: Option<String>,
        deadline: Instant,
    ) -> zbus::Result<Player> {
        // Address the unique D-Bus owner, not a name that could be reused by
        // a replacement provider while this request is running.
        let proxy = Proxy::new(&self.connection, target.owner.as_str(), PATH, PROPERTIES).await?;
        let mut properties: Properties = proxy.call("GetAll", &(PLAYER,)).await?;
        if !properties.contains_key("Position")
            && Instant::now() < deadline
            && let Ok(position) = proxy
                .call::<_, _, OwnedVariant>("Get", &(PLAYER, "Position"))
                .await
        {
            properties.insert("Position".into(), position);
        }
        let identity = match identity {
            Some(identity) => identity,
            None if Instant::now() < deadline => proxy
                .call::<_, _, OwnedVariant>("Get", &(ROOT, "Identity"))
                .await
                .ok()
                .and_then(|v| String::try_from(v).ok())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| target.name.trim_start_matches(PREFIX).to_owned()),
            None => target.name.trim_start_matches(PREFIX).to_owned(),
        };
        Ok(parse(target, identity, properties))
    }

    pub fn state(&self, preferred: Option<&Player>) -> zbus::Result<Option<Player>> {
        zbus::block_on(async {
            let dbus = zbus::fdo::DBusProxy::new(&self.connection).await?;
            let names: Vec<_> = dbus
                .list_names()
                .await?
                .into_iter()
                .map(|name| name.to_string())
                .filter(|name| name.starts_with(PREFIX))
                .collect();
            // Probe at most three providers concurrently, with the displayed
            // one first and a rotating tail so slow providers cannot
            // permanently hide a healthy one. Only reads run concurrently.
            let rotation = self.rotation.get();
            self.rotation.set(rotation.wrapping_add(1));
            let names = ordered_names(names, preferred.map(|p| &p.target), rotation);
            let deadline = Instant::now() + SNAPSHOT_BUDGET;
            let reads = stream::iter(names)
                .map(|name| async move {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    let owner = self.owner(&name).await.ok()?;
                    if Instant::now() >= deadline {
                        return None;
                    }
                    let target = Target { name, owner };
                    let identity = preferred
                        .filter(|p| p.target == target)
                        .map(|p| p.identity.clone());
                    self.read_player(target, identity, deadline).await.ok()
                })
                .buffer_unordered(3);
            futures_util::pin_mut!(reads);
            let mut players = Vec::new();
            while let Some(player) = reads.next().await {
                if let Some(player) = player {
                    if player.playing() && preferred.is_some_and(|p| p.target == player.target) {
                        return Ok(Some(player));
                    }
                    players.push(player);
                }
                if Instant::now() >= deadline {
                    break;
                }
            }
            players.sort_by(|a, b| a.target.name.cmp(&b.target.name));
            Ok(active(players, preferred.map(|p| &p.target)))
        })
    }

    pub fn execute(&self, expected: &Player, intent: Intent, stop: &dyn Fn() -> bool) -> Outcome {
        execute(self, expected, intent, stop, || {
            std::thread::sleep(Duration::from_millis(100));
        })
    }
}

impl Backend for Client {
    fn read(&self, target: &Target) -> std::result::Result<Player, ()> {
        zbus::block_on(async {
            if self.owner(&target.name).await.map_err(|_| ())? != target.owner {
                return Err(());
            }
            let identity = target.name.trim_start_matches(PREFIX).to_owned();
            self.read_player(
                target.clone(),
                Some(identity),
                Instant::now() + SNAPSHOT_BUDGET,
            )
            .await
            .map_err(|_| ())
        })
    }

    fn send(&self, target: &Target, method: &Method) -> std::result::Result<(), ()> {
        zbus::block_on(async {
            if self.owner(&target.name).await.map_err(|_| ())? != target.owner {
                return Err(());
            }
            let proxy = Proxy::new(&self.connection, target.owner.as_str(), PATH, PLAYER)
                .await
                .map_err(|_| ())?;
            match method {
                Method::Transport(action) => {
                    let name = match action {
                        Transport::Play => "Play",
                        Transport::Pause => "Pause",
                        Transport::Next => "Next",
                        Transport::Previous => "Previous",
                    };
                    proxy.call::<_, _, ()>(name, &()).await.map_err(|_| ())
                }
                Method::SetPosition(track, position) => {
                    let path = ObjectPath::try_from(track.as_str()).map_err(|_| ())?;
                    proxy
                        .call::<_, _, ()>("SetPosition", &(path, *position))
                        .await
                        .map_err(|_| ())
                }
            }
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{cell::RefCell, collections::VecDeque};

    pub(crate) fn fixture() -> Player {
        Player {
            target: Target {
                name: "org.mpris.MediaPlayer2.fixture".into(),
                owner: ":1.10".into(),
            },
            identity: "Fixture".into(),
            title: "Example video".into(),
            status: Status::Playing,
            position: Some(116_000_000),
            length: Some(4_000_000_000),
            track_id: Some("/fixture/track".into()),
            can_play: true,
            can_pause: true,
            can_go_next: true,
            can_go_previous: true,
            can_seek: true,
            ..Default::default()
        }
    }

    struct Fake {
        reads: RefCell<VecDeque<Player>>,
        sent: RefCell<Vec<(Target, Method)>>,
    }
    impl Fake {
        fn new(reads: impl IntoIterator<Item = Player>) -> Self {
            Self {
                reads: RefCell::new(reads.into_iter().collect()),
                sent: RefCell::new(Vec::new()),
            }
        }
    }
    impl Backend for Fake {
        fn read(&self, _: &Target) -> std::result::Result<Player, ()> {
            self.reads.borrow_mut().pop_front().ok_or(())
        }
        fn send(&self, target: &Target, method: &Method) -> std::result::Result<(), ()> {
            self.sent
                .borrow_mut()
                .push((target.clone(), method.clone()));
            Ok(())
        }
    }

    #[test]
    fn provider_rotation_discovers_other_sessions_even_with_a_slow_preferred_player() {
        let preferred = Target {
            name: "a".into(),
            owner: ":1.2".into(),
        };
        let names = || ["a", "b", "c", "d", "e"].map(str::to_owned).to_vec();
        let first = (0..4)
            .map(|rotation| {
                let order = ordered_names(names(), Some(&preferred), rotation);
                assert_eq!(order[0], "a");
                order[1].clone()
            })
            .collect::<Vec<_>>();
        assert_eq!(first, ["b", "c", "d", "e"]);
        let first = (0..5)
            .map(|rotation| ordered_names(names(), None, rotation)[0].clone())
            .collect::<Vec<_>>();
        assert_eq!(first, ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn reads_actual_mpris_status_position_and_capabilities() {
        let track = ObjectPath::try_from("/fixture/video").unwrap();
        let metadata = Properties::from([
            ("mpris:trackid".into(), OwnedVariant::from(track)),
            ("mpris:length".into(), OwnedVariant::from(4_000_000_000i64)),
            (
                "xesam:title".into(),
                OwnedVariant::from(zbus::Str::from("Video")),
            ),
        ]);
        let properties = Properties::from([
            ("Metadata".into(), OwnedVariant::from(metadata)),
            (
                "PlaybackStatus".into(),
                OwnedVariant::from(zbus::Str::from("Paused")),
            ),
            ("Position".into(), OwnedVariant::from(116_000_000i64)),
            ("CanControl".into(), OwnedVariant::from(true)),
            ("CanPlay".into(), OwnedVariant::from(true)),
            ("CanSeek".into(), OwnedVariant::from(true)),
        ]);
        let player = parse(fixture().target, "Browser".into(), properties);
        assert_eq!(player.status, Status::Paused);
        assert_eq!(player.timeline(), Some((116_000_000, 4_000_000_000)));
        assert!(player.can_toggle() && player.seekable() && !player.playing());
        assert_eq!(player.track_id.as_deref(), Some("/fixture/video"));
    }

    #[test]
    fn actual_play_pause_status_and_delayed_provider_acknowledgement() {
        let playing = fixture();
        let mut paused = playing.clone();
        paused.status = Status::Paused;
        let bus = Fake::new([playing.clone(), playing.clone(), paused.clone()]);
        let outcome = execute(
            &bus,
            &playing,
            Intent::Transport(Transport::Pause),
            &|| false,
            || {},
        );
        assert_eq!(outcome.error, None);
        assert_eq!(outcome.player.as_ref().unwrap().status, Status::Paused);
        assert_eq!(
            bus.sent.borrow().as_slice(),
            &[(playing.target.clone(), Method::Transport(Transport::Pause))]
        );
        // Repeating a queued Pause after the video paused itself must not
        // toggle playback back on.
        let bus = Fake::new([paused.clone()]);
        let outcome = execute(
            &bus,
            &playing,
            Intent::Transport(Transport::Pause),
            &|| false,
            || {},
        );
        assert_eq!(outcome.player, Some(paused.clone()));
        assert!(bus.sent.borrow().is_empty());
        let bus = Fake::new([paused.clone(), playing.clone()]);
        let outcome = execute(
            &bus,
            &paused,
            Intent::Transport(Transport::Play),
            &|| false,
            || {},
        );
        assert_eq!(outcome.player, Some(playing));
    }

    #[test]
    fn unconfirmed_pause_keeps_actual_playing_state() {
        let playing = fixture();
        let bus = Fake::new(std::iter::repeat_n(playing.clone(), 6));
        let outcome = execute(
            &bus,
            &playing,
            Intent::Transport(Transport::Pause),
            &|| false,
            || {},
        );
        assert_eq!(outcome.error, Some(UNCONFIRMED));
        assert_eq!(outcome.player, Some(playing));
        assert_eq!(bus.sent.borrow().len(), 1);
    }

    #[test]
    fn seek_is_track_scoped_clamped_and_uses_i64_microseconds() {
        let player = fixture();
        let mut end = player.clone();
        end.position = end.length;
        let bus = Fake::new([player.clone(), end.clone()]);
        let outcome = execute(&bus, &player, Intent::Seek(1.5), &|| false, || {});
        assert_eq!(outcome.player, Some(end));
        assert_eq!(
            bus.sent.borrow().as_slice(),
            &[(
                player.target.clone(),
                Method::SetPosition("/fixture/track".into(), 4_000_000_000)
            )]
        );
        let mut other = player.clone();
        other.title = "Different video".into();
        let bus = Fake::new([other]);
        let outcome = execute(&bus, &player, Intent::Seek(0.5), &|| false, || {});
        assert_eq!(outcome.error, Some(CHANGED));
        assert!(bus.sent.borrow().is_empty());
        let mut replaced = player.clone();
        replaced.target.owner = ":1.11".into();
        let bus = Fake::new([replaced]);
        let outcome = execute(
            &bus,
            &player,
            Intent::Transport(Transport::Pause),
            &|| false,
            || {},
        );
        assert_eq!(outcome.error, Some(CHANGED));
        assert!(bus.sent.borrow().is_empty());
    }

    #[test]
    fn live_unknown_and_unseekable_tracks_are_not_seek_targets() {
        let player = fixture();
        for invalid in [
            Player {
                length: None,
                ..player.clone()
            },
            Player {
                position: None,
                ..player.clone()
            },
            Player {
                track_id: None,
                ..player.clone()
            },
            Player {
                can_seek: false,
                ..player.clone()
            },
        ] {
            assert!(!invalid.seekable());
            let bus = Fake::new([invalid.clone()]);
            assert_eq!(
                execute(&bus, &invalid, Intent::Seek(0.5), &|| false, || {}).error,
                Some(SEEK_UNAVAILABLE)
            );
            assert!(bus.sent.borrow().is_empty());
        }
        let bus = Fake::new([player.clone()]);
        assert_eq!(
            execute(&bus, &player, Intent::Seek(f32::NAN), &|| false, || {}).error,
            Some(SEEK_UNAVAILABLE)
        );
        assert!(bus.sent.borrow().is_empty());
    }

    #[test]
    fn a_mid_seek_track_change_cannot_acknowledge_the_old_position() {
        let player = fixture();
        let mut other = player.clone();
        other.track_id = Some("/fixture/new_track".into());
        let bus = Fake::new([player.clone(), other.clone()]);
        let result = execute(&bus, &player, Intent::Seek(0.5), &|| false, || {});
        assert_eq!(result.error, Some(CHANGED));
        assert_eq!(result.player, Some(other));
    }
}
