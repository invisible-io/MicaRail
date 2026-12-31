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
const TIMELINE_GRACE: Duration = Duration::from_secs(8);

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
struct Evidence {
    track_invalid: bool,
    duration_invalid: bool,
    position_invalid: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TrackKey {
    id: String,
    length: Option<i64>,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Relation {
    Same,
    Incomplete,
    Changed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayTimeline {
    pub length: Option<i64>,
    pub position: Option<i64>,
    pub stale: bool,
}

impl DisplayTimeline {
    fn waiting() -> Self {
        Self {
            length: None,
            position: None,
            stale: true,
        }
    }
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
    can_seek: Option<bool>,
    evidence: Evidence,
    // Presentation only. Never use cached position or track data as a command
    // target or to grant a missing capability.
    presentation: Option<DisplayTimeline>,
    trusted_track: Option<TrackKey>,
    // Issued only for the verified same unique owner and track. A fresh
    // identity and CanSeek are required again at command execution.
    duration_lease: Option<(i64, Instant)>,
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
        // SetPosition is absolute: a current Position is not required. A
        // briefly omitted duration may use only a recent same-track lease.
        self.can_seek == Some(true)
            && self.track_id.is_some()
            && !self.evidence.duration_invalid
            && (self.length.is_some_and(|n| n > 0) || self.leased_length(Instant::now()).is_some())
            && self
                .trusted_track
                .as_ref()
                .is_none_or(|key| key.fresh_title(self))
    }

    fn leased_length(&self, now: Instant) -> Option<i64> {
        let key = self.trusted_track.as_ref()?;
        let (length, at) = self.duration_lease?;
        (self.track_id.as_ref() == Some(&key.id)
            && key.length == Some(length)
            && !self.evidence.duration_invalid
            && length > 0
            && now.saturating_duration_since(at) <= TIMELINE_GRACE)
            .then_some(length)
    }

    pub fn display_timeline(&self) -> Option<DisplayTimeline> {
        if self.evidence.track_invalid {
            return None;
        }
        self.presentation.or_else(|| {
            let length = self.length.filter(|&n| n > 0)?;
            let position = self.timeline().map(|(position, _)| position);
            Some(DisplayTimeline {
                length: Some(length),
                position,
                stale: position.is_none(),
            })
        })
    }

    fn observed_text(value: &str) -> Option<String> {
        // Some players send empty metadata during transitions; it is
        // incomplete evidence, not proof that a different track appeared.
        (!value.is_empty()).then(|| value.to_owned())
    }

    fn key(&self) -> Option<TrackKey> {
        Some(TrackKey {
            id: self.track_id.clone()?,
            length: self.length,
            title: Self::observed_text(&self.title),
            artist: Self::observed_text(&self.artist),
            album: Self::observed_text(&self.album),
        })
    }

    fn relation(&self, actual: &Self) -> Relation {
        if self.target != actual.target {
            return Relation::Changed;
        }
        self.trusted_track
            .as_ref()
            .cloned()
            .or_else(|| self.key())
            .map_or(Relation::Incomplete, |key| key.relation(actual))
    }

    // Stable UI identity during a partial response with an exact track ID.
    // Commands still validate the freshly read snapshot independently.
    pub fn same_track(&self, other: &Self) -> bool {
        if self.target != other.target {
            return false;
        }
        let old = self.trusted_track.clone().or_else(|| self.key());
        let new = other.trusted_track.clone().or_else(|| other.key());
        old == new
    }
}

impl TrackKey {
    fn fresh_title(&self, player: &Player) -> bool {
        self.title
            .as_ref()
            .filter(|title| !title.is_empty())
            .is_none_or(|title| *title == player.title)
    }

    fn relation(&self, observed: &Player) -> Relation {
        if observed.evidence.track_invalid
            || observed.track_id.as_ref().is_some_and(|id| id != &self.id)
            || self
                .length
                .zip(observed.length)
                .is_some_and(|(a, b)| a != b)
        {
            return Relation::Changed;
        }
        let conflicts = |known: &Option<String>, value: &str| {
            known
                .as_ref()
                .is_some_and(|old| !value.is_empty() && old != value)
        };
        if conflicts(&self.title, &observed.title)
            || conflicts(&self.artist, &observed.artist)
            || conflicts(&self.album, &observed.album)
        {
            return Relation::Changed;
        }
        if observed.track_id.is_some() {
            Relation::Same
        } else {
            Relation::Incomplete
        }
    }

    fn supplement(&mut self, other: TrackKey) {
        if self.length.is_none() {
            self.length = other.length;
        }
        if self.title.is_none() {
            self.title = other.title;
        }
        if self.artist.is_none() {
            self.artist = other.artist;
        }
        if self.album.is_none() {
            self.album = other.album;
        }
    }
}

#[derive(Clone, Debug)]
pub enum Snapshot {
    Player(Box<Player>),
    // No current track evidence. A short-lived disabled placeholder is safe,
    // but carrying the old track's position across this gap is not.
    Gap,
    Missing,
}

impl Snapshot {
    pub fn player(player: Player) -> Self {
        Self::Player(Box::new(player))
    }
}

struct KnownTimeline {
    target: Target,
    key: TrackKey,
    identity: String,
    last_verified: Instant,
    length: Option<(i64, Instant)>,
    position: Option<(i64, Instant)>,
}

#[derive(Default)]
pub struct Continuity {
    known: Option<KnownTimeline>,
}

impl Continuity {
    pub fn present(&mut self, snapshot: Snapshot, now: Instant) -> Option<Player> {
        let mut player = match snapshot {
            Snapshot::Missing => {
                self.known = None;
                return None;
            }
            Snapshot::Gap => {
                let known = self.known.as_ref()?;
                if now.saturating_duration_since(known.last_verified) > TIMELINE_GRACE {
                    self.known = None;
                    return None;
                }
                // Preserve geometry, not claims about a possibly changed
                // track/owner. This placeholder has no playback permissions.
                return Some(Player {
                    target: known.target.clone(),
                    identity: known.identity.clone(),
                    presentation: Some(DisplayTimeline::waiting()),
                    ..Default::default()
                });
            }
            Snapshot::Player(player) => *player,
        };
        player.presentation = None;
        player.trusted_track = None;
        player.duration_lease = None;
        if player.evidence.track_invalid {
            self.known = None;
            return Some(player);
        }
        let relation = self.known.as_ref().map_or(Relation::Changed, |known| {
            if known.target == player.target {
                known.key.relation(&player)
            } else {
                Relation::Changed
            }
        });
        if relation == Relation::Changed {
            self.known = None;
        }
        if self.known.is_none()
            && let Some(key) = player.key()
            && let Some(length) = player.length
        {
            self.known = Some(KnownTimeline {
                target: player.target.clone(),
                key,
                identity: player.identity.clone(),
                last_verified: now,
                length: Some((length, now)),
                position: player.position.map(|position| (position, now)),
            });
        }
        if let Some(known) = self.known.as_mut() {
            if let Some(key) = player.key() {
                // The exact same unique provider and track path remain
                // confirmed. Present-but-invalid readings revoke cached values;
                // only genuinely omitted fields may use bounded last readings.
                known.key.supplement(key);
                known.last_verified = now;
                if player.evidence.duration_invalid {
                    known.length = None;
                    known.position = None;
                } else if let Some(length) = player.length {
                    known.length = Some((length, now));
                }
                if player.evidence.position_invalid {
                    known.position = None;
                } else if let Some(position) = player.position
                    && !player.evidence.duration_invalid
                {
                    known.position = Some((position, now));
                }
                let current_or_recent = |current: Option<i64>, saved: Option<(i64, Instant)>| {
                    current.or_else(|| {
                        saved
                            .filter(|(_, at)| now.saturating_duration_since(*at) <= TIMELINE_GRACE)
                            .map(|(n, _)| n)
                    })
                };
                let length = current_or_recent(player.length, known.length);
                let position = length.and_then(|length| {
                    current_or_recent(player.position, known.position).map(|n| n.min(length))
                });
                player.presentation = Some(DisplayTimeline {
                    length,
                    position,
                    stale: player.length.is_none() || player.position.is_none(),
                });
                player.trusted_track = Some(known.key.clone());
                player.duration_lease = known
                    .length
                    .filter(|(_, at)| now.saturating_duration_since(*at) <= TIMELINE_GRACE);
            } else if now.saturating_duration_since(known.last_verified) <= TIMELINE_GRACE {
                // Same owner but no verified track ID: keep the row while
                // waiting, but no cached duration/elapsed or seek permission.
                if player.display_timeline().is_none() {
                    player.presentation = Some(DisplayTimeline::waiting());
                }
            } else {
                self.known = None;
            }
        }
        Some(player)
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

fn observed_flag(properties: &Properties, key: &str) -> Option<bool> {
    properties.get(key).and_then(|v| bool::try_from(v).ok())
}

fn flag(properties: &Properties, key: &str) -> bool {
    observed_flag(properties, key).unwrap_or(false)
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
    let control = observed_flag(&properties, "CanControl");
    let can_seek = match (control, observed_flag(&properties, "CanSeek")) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    };
    let position = number(&properties, "Position").filter(|&n| n >= 0);
    let length = number(&metadata, "mpris:length").filter(|&n| n > 0);
    let evidence = Evidence {
        track_invalid: metadata.contains_key("mpris:trackid") && track_id.is_none(),
        duration_invalid: metadata.contains_key("mpris:length") && length.is_none(),
        position_invalid: properties.contains_key("Position") && position.is_none(),
    };
    let control = control.unwrap_or(false);
    Player {
        target,
        identity,
        title: label(&metadata, "xesam:title"),
        artist: label(&metadata, "xesam:artist"),
        album: label(&metadata, "xesam:album"),
        art_url: label(&metadata, "mpris:artUrl"),
        status,
        position,
        length,
        track_id,
        can_play: control && flag(&properties, "CanPlay"),
        can_pause: control && flag(&properties, "CanPause"),
        can_go_next: control && flag(&properties, "CanGoNext"),
        can_go_previous: control && flag(&properties, "CanGoPrevious"),
        can_seek,
        evidence,
        ..Default::default()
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadError {
    Gone,
    Temporary,
}

fn read_error(error: zbus::Error) -> ReadError {
    if matches!(&error, zbus::Error::FDO(e) if matches!(e.as_ref(), zbus::fdo::Error::NameHasNoOwner(_) | zbus::fdo::Error::ServiceUnknown(_)))
    {
        ReadError::Gone
    } else {
        ReadError::Temporary
    }
}

trait Backend {
    fn read(&self, target: &Target) -> std::result::Result<Player, ReadError>;
    fn send(&self, target: &Target, method: &Method) -> std::result::Result<(), ReadError>;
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
    let mut actual = match bus.read(&expected.target) {
        Ok(player) => player,
        Err(ReadError::Gone) => return Outcome::new(None, Some(CHANGED)),
        Err(ReadError::Temporary) => return Outcome::new(None, Some("Media service unavailable")),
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
            match expected.relation(&actual) {
                Relation::Changed => return Outcome::new(Some(actual), Some(CHANGED)),
                Relation::Incomplete => return Outcome::new(Some(actual), Some(SEEK_UNAVAILABLE)),
                Relation::Same => (),
            }
            if expected
                .trusted_track
                .as_ref()
                .cloned()
                .or_else(|| expected.key())
                .is_some_and(|key| !key.fresh_title(&actual))
            {
                return Outcome::new(Some(actual), Some(SEEK_UNAVAILABLE));
            }
            if actual.can_seek != Some(true) || actual.evidence.duration_invalid {
                return Outcome::new(Some(actual), Some(SEEK_UNAVAILABLE));
            }
            // The actual track and capability were checked above. A missing
            // duration may use the captured same-track lease, but expiry is
            // checked here, not just when the UI request was queued.
            let Some(length) = actual
                .length
                .or_else(|| expected.leased_length(Instant::now()))
                .filter(|&n| n > 0)
            else {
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
    if let Err(error) = bus.send(&expected.target, &method) {
        return Outcome::new(
            None,
            Some(if error == ReadError::Gone {
                CHANGED
            } else {
                REJECTED
            }),
        );
    }
    // The reply to Play/Pause/SetPosition need not mean the provider has
    // finished the transition. Read the actual properties with a short,
    // bounded retry; do not change the icon or position optimistically.
    let started = Instant::now();
    let mut observed = None;
    for attempt in 0..=4 {
        if stop() {
            return Outcome::new(None, None);
        }
        actual = match bus.read(&expected.target) {
            Ok(next) => next,
            Err(ReadError::Gone) => return Outcome::new(None, Some(CHANGED)),
            Err(ReadError::Temporary) => {
                if attempt == 4 || started.elapsed() >= CONFIRM_BUDGET {
                    break;
                }
                wait();
                continue;
            }
        };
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
            Method::SetPosition(_, position) => match expected.relation(&actual) {
                Relation::Changed => return Outcome::new(Some(actual), Some(CHANGED)),
                Relation::Incomplete => false,
                Relation::Same => {
                    expected
                        .trusted_track
                        .as_ref()
                        .cloned()
                        .or_else(|| expected.key())
                        .is_none_or(|key| key.fresh_title(&actual))
                        && actual
                            .position
                            .is_some_and(|p| p.abs_diff(*position) <= 1_500_000)
                }
            },
        };
        if confirmed {
            return Outcome::new(Some(actual), None);
        }
        observed = Some(actual);
        if attempt == 4 || started.elapsed() >= CONFIRM_BUDGET {
            break;
        }
        wait();
    }
    Outcome::new(observed, Some(UNCONFIRMED))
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

    pub fn state(&self, preferred: Option<&Player>) -> zbus::Result<Snapshot> {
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
            let listed = preferred.is_some_and(|p| names.contains(&p.target.name));
            let departed = Cell::new(false);
            let departure = &departed;
            let deadline = Instant::now() + SNAPSHOT_BUDGET;
            let reads = stream::iter(names)
                .map(|name| async move {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    let expected = preferred.filter(|p| p.target.name == name);
                    let owner = match self.owner(&name).await {
                        Ok(owner) => owner,
                        Err(e) => {
                            if expected.is_some() && read_error(e) == ReadError::Gone {
                                departure.set(true);
                            }
                            return None;
                        }
                    };
                    if expected.is_some_and(|p| p.target.owner != owner) {
                        departure.set(true);
                    }
                    if Instant::now() >= deadline {
                        return None;
                    }
                    let target = Target { name, owner };
                    let identity = preferred
                        .filter(|p| p.target == target)
                        .map(|p| p.identity.clone());
                    match self.read_player(target, identity, deadline).await {
                        Ok(player) => Some(player),
                        Err(e) => {
                            if expected.is_some() && read_error(e) == ReadError::Gone {
                                departure.set(true);
                            }
                            None
                        }
                    }
                })
                .buffer_unordered(3);
            futures_util::pin_mut!(reads);
            let mut players = Vec::new();
            while let Some(player) = reads.next().await {
                if let Some(player) = player {
                    if player.playing() && preferred.is_some_and(|p| p.target == player.target) {
                        return Ok(Snapshot::player(player));
                    }
                    players.push(player);
                }
                if Instant::now() >= deadline {
                    break;
                }
            }
            players.sort_by(|a, b| a.target.name.cmp(&b.target.name));
            let preferred_player = players
                .iter()
                .find(|p| preferred.is_some_and(|old| old.target == p.target));
            let gap = listed && !departed.get() && preferred_player.is_none();
            let partial = preferred_player
                .filter(|p| p.status == Status::Unknown)
                .cloned();
            let selected = active(players, preferred.map(|p| &p.target));
            // A temporary gap or unknown PlaybackStatus must not arbitrarily
            // swap to another paused player. A confirmed playing session wins.
            match (selected, partial) {
                (Some(player), _) if player.playing() => Ok(Snapshot::player(player)),
                _ if gap => Ok(Snapshot::Gap),
                (_, Some(player)) | (Some(player), None) => Ok(Snapshot::player(player)),
                (None, None) => Ok(Snapshot::Missing),
            }
        })
    }

    pub fn execute(&self, expected: &Player, intent: Intent, stop: &dyn Fn() -> bool) -> Outcome {
        execute(self, expected, intent, stop, || {
            std::thread::sleep(Duration::from_millis(100));
        })
    }
}

impl Backend for Client {
    fn read(&self, target: &Target) -> std::result::Result<Player, ReadError> {
        zbus::block_on(async {
            if self.owner(&target.name).await.map_err(read_error)? != target.owner {
                return Err(ReadError::Gone);
            }
            let identity = target.name.trim_start_matches(PREFIX).to_owned();
            self.read_player(
                target.clone(),
                Some(identity),
                Instant::now() + SNAPSHOT_BUDGET,
            )
            .await
            .map_err(read_error)
        })
    }

    fn send(&self, target: &Target, method: &Method) -> std::result::Result<(), ReadError> {
        zbus::block_on(async {
            if self.owner(&target.name).await.map_err(read_error)? != target.owner {
                return Err(ReadError::Gone);
            }
            let proxy = Proxy::new(&self.connection, target.owner.as_str(), PATH, PLAYER)
                .await
                .map_err(read_error)?;
            match method {
                Method::Transport(action) => {
                    let name = match action {
                        Transport::Play => "Play",
                        Transport::Pause => "Pause",
                        Transport::Next => "Next",
                        Transport::Previous => "Previous",
                    };
                    proxy.call::<_, _, ()>(name, &()).await.map_err(read_error)
                }
                Method::SetPosition(track, position) => {
                    let path = ObjectPath::try_from(track.as_str()).map_err(|_| ReadError::Gone)?;
                    proxy
                        .call::<_, _, ()>("SetPosition", &(path, *position))
                        .await
                        .map_err(read_error)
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
            can_seek: Some(true),
            ..Default::default()
        }
    }

    pub(crate) fn without_seek_capability(mut player: Player) -> Player {
        player.can_seek = None;
        player
    }

    struct Fake {
        reads: RefCell<VecDeque<std::result::Result<Player, ReadError>>>,
        sent: RefCell<Vec<(Target, Method)>>,
    }
    impl Fake {
        fn new(reads: impl IntoIterator<Item = Player>) -> Self {
            Self {
                reads: RefCell::new(reads.into_iter().map(Ok).collect()),
                sent: RefCell::new(Vec::new()),
            }
        }
        fn with_results(
            reads: impl IntoIterator<Item = std::result::Result<Player, ReadError>>,
        ) -> Self {
            Self {
                reads: RefCell::new(reads.into_iter().collect()),
                sent: RefCell::new(Vec::new()),
            }
        }
    }
    impl Backend for Fake {
        fn read(&self, _: &Target) -> std::result::Result<Player, ReadError> {
            self.reads
                .borrow_mut()
                .pop_front()
                .unwrap_or(Err(ReadError::Temporary))
        }
        fn send(&self, target: &Target, method: &Method) -> std::result::Result<(), ReadError> {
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
                track_id: None,
                ..player.clone()
            },
            Player {
                can_seek: Some(false),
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
    fn transient_duration_and_position_gaps_keep_bounded_same_track_display() {
        let now = Instant::now();
        let mut continuity = Continuity::default();
        let fresh = fixture();
        let tracked = continuity
            .present(Snapshot::player(fresh.clone()), now)
            .unwrap();
        assert_eq!(
            tracked.display_timeline().unwrap(),
            DisplayTimeline {
                length: fresh.length,
                position: fresh.position,
                stale: false
            }
        );
        let mut partial = fresh.clone();
        partial.status = Status::Paused;
        partial.position = None;
        partial.length = None;
        partial.can_seek = None;
        for seconds in 1..=7 {
            let paused = continuity
                .present(
                    Snapshot::player(partial.clone()),
                    now + Duration::from_secs(seconds),
                )
                .unwrap();
            assert_eq!(
                paused.display_timeline().unwrap(),
                DisplayTimeline {
                    length: fresh.length,
                    position: fresh.position,
                    stale: true
                }
            );
            assert!(tracked.same_track(&paused));
            assert!(!paused.seekable());
            assert!(paused.position.is_none() && paused.length.is_none());
        }
        let expired = continuity
            .present(Snapshot::player(partial), now + Duration::from_secs(9))
            .unwrap();
        assert_eq!(
            expired.display_timeline().unwrap(),
            DisplayTimeline::waiting()
        );
        assert!(!expired.seekable());
        let mut recovered = fresh;
        recovered.position = Some(347_000_000);
        recovered.status = Status::Paused;
        let recovered = continuity
            .present(Snapshot::player(recovered), now + Duration::from_secs(10))
            .unwrap();
        assert_eq!(
            recovered.display_timeline().unwrap(),
            DisplayTimeline {
                length: Some(4_000_000_000),
                position: Some(347_000_000),
                stale: false
            }
        );
        assert!(recovered.seekable());
    }

    #[test]
    fn unknown_position_allows_absolute_seek_with_fresh_identity_duration_and_capability() {
        let now = Instant::now();
        let mut continuity = Continuity::default();
        let player = fixture();
        let _ = continuity
            .present(Snapshot::player(player.clone()), now)
            .unwrap();
        let mut partial = player.clone();
        partial.position = None;
        let stale = continuity
            .present(
                Snapshot::player(partial.clone()),
                now + Duration::from_secs(1),
            )
            .unwrap();
        assert!(stale.seekable());
        assert_eq!(stale.display_timeline().unwrap().position, player.position);
        assert!(stale.display_timeline().unwrap().stale);
        let expired = continuity
            .present(
                Snapshot::player(partial.clone()),
                now + Duration::from_secs(9),
            )
            .unwrap();
        assert!(expired.seekable());
        assert_eq!(expired.display_timeline().unwrap().position, None);
        assert_eq!(expired.display_timeline().unwrap().length, player.length);
        let mut confirmed = player.clone();
        confirmed.position = Some(2_000_000_000);
        confirmed.length = None;
        let bus = Fake::with_results([
            Ok(partial),
            Err(ReadError::Temporary),
            Ok(confirmed.clone()),
        ]);
        let outcome = execute(&bus, &expired, Intent::Seek(0.5), &|| false, || {});
        assert_eq!(outcome.error, None);
        assert_eq!(
            bus.sent.borrow().as_slice(),
            &[(
                player.target.clone(),
                Method::SetPosition("/fixture/track".into(), 2_000_000_000)
            )]
        );
        let present = continuity
            .present(
                Snapshot::player(outcome.player.unwrap()),
                now + Duration::from_secs(10),
            )
            .unwrap();
        assert_eq!(
            present.display_timeline().unwrap().position,
            Some(2_000_000_000)
        );
        assert_eq!(present.display_timeline().unwrap().length, player.length);
        assert!(present.seekable()); // recent exact-track duration lease
    }

    #[test]
    fn recent_duration_lease_requires_fresh_track_and_capability_and_expires_while_queued() {
        let now = Instant::now();
        let mut continuity = Continuity::default();
        let player = fixture();
        let _ = continuity.present(Snapshot::player(player.clone()), now);
        let partial = Player {
            length: None,
            position: None,
            ..player.clone()
        };
        let leased = continuity
            .present(
                Snapshot::player(partial.clone()),
                now + Duration::from_secs(1),
            )
            .unwrap();
        assert!(leased.seekable() && leased.display_timeline().unwrap().stale);
        let confirmed = Player {
            position: Some(2_000_000_000),
            ..partial.clone()
        };
        let bus = Fake::new([partial.clone(), confirmed]);
        let result = execute(&bus, &leased, Intent::Seek(0.5), &|| false, || {});
        assert_eq!(result.error, None);
        assert_eq!(
            bus.sent.borrow().as_slice(),
            &[(
                player.target.clone(),
                Method::SetPosition("/fixture/track".into(), 2_000_000_000)
            )]
        );
        let expired = Player {
            duration_lease: Some((4_000_000_000, now - TIMELINE_GRACE - Duration::from_secs(1))),
            ..leased.clone()
        };
        assert!(!expired.seekable());
        let bus = Fake::new([partial.clone()]);
        assert_eq!(
            execute(&bus, &expired, Intent::Seek(0.5), &|| false, || {}).error,
            Some(SEEK_UNAVAILABLE)
        );
        assert!(bus.sent.borrow().is_empty());
        for invalid in [
            Player {
                can_seek: None,
                ..partial.clone()
            },
            Player {
                can_seek: Some(false),
                ..partial.clone()
            },
            Player {
                track_id: None,
                ..partial.clone()
            },
            Player {
                title: String::new(),
                ..partial.clone()
            },
            Player {
                evidence: Evidence {
                    duration_invalid: true,
                    ..Default::default()
                },
                ..partial.clone()
            },
        ] {
            let bus = Fake::new([invalid]);
            assert!(
                execute(&bus, &leased, Intent::Seek(0.5), &|| false, || {})
                    .error
                    .is_some()
            );
            assert!(bus.sent.borrow().is_empty());
        }
        let expired = continuity
            .present(Snapshot::player(partial), now + Duration::from_secs(9))
            .unwrap();
        assert!(!expired.seekable());
        assert_eq!(expired.display_timeline(), Some(DisplayTimeline::waiting()));
    }

    #[test]
    fn failed_or_unknown_identity_never_reuses_track_times_or_capabilities() {
        let now = Instant::now();
        let mut continuity = Continuity::default();
        let player = fixture();
        let _ = continuity.present(Snapshot::player(player.clone()), now);
        let gap = continuity
            .present(Snapshot::Gap, now + Duration::from_secs(1))
            .unwrap();
        assert_eq!(gap.display_timeline(), Some(DisplayTimeline::waiting()));
        assert!(!gap.seekable() && !gap.can_toggle() && gap.track_id.is_none());
        let missing_track = Player {
            track_id: None,
            position: None,
            length: None,
            ..player.clone()
        };
        let gap = continuity
            .present(
                Snapshot::player(missing_track),
                now + Duration::from_secs(2),
            )
            .unwrap();
        assert_eq!(gap.display_timeline(), Some(DisplayTimeline::waiting()));
        assert!(!gap.seekable());
        let no_track = Player {
            track_id: None,
            evidence: Evidence {
                track_invalid: true,
                ..Default::default()
            },
            ..player.clone()
        };
        let no_track = continuity
            .present(Snapshot::player(no_track), now + Duration::from_secs(3))
            .unwrap();
        assert!(no_track.display_timeline().is_none() && !no_track.seekable());
        assert!(
            continuity
                .present(Snapshot::Gap, now + Duration::from_secs(4))
                .is_none()
        );
        let _ = continuity.present(Snapshot::player(player.clone()), now);
        let mut new_track = player.clone();
        new_track.title = "Other video".into();
        new_track.position = None;
        new_track.length = None;
        let changed = continuity
            .present(Snapshot::player(new_track), now + Duration::from_secs(1))
            .unwrap();
        assert!(changed.display_timeline().is_none());
        let _ = continuity.present(Snapshot::player(player.clone()), now);
        assert!(
            continuity
                .present(Snapshot::Missing, now + Duration::from_secs(1))
                .is_none()
        );
        assert!(
            continuity
                .present(Snapshot::Gap, now + Duration::from_secs(2))
                .is_none()
        );
        let _ = continuity.present(Snapshot::player(player.clone()), now);
        let mut replacement = player.clone();
        replacement.target.owner = ":1.11".into();
        replacement.position = None;
        replacement.length = None;
        let replacement = continuity
            .present(Snapshot::player(replacement), now + Duration::from_secs(1))
            .unwrap();
        assert!(replacement.display_timeline().is_none());
        let _ = continuity.present(Snapshot::player(player), now);
        assert!(
            continuity
                .present(Snapshot::Gap, now + Duration::from_secs(9))
                .is_none()
        );
    }

    #[test]
    fn explicit_invalid_readings_and_capability_loss_do_not_grant_cached_seek_authority() {
        let now = Instant::now();
        let mut continuity = Continuity::default();
        let player = fixture();
        let _ = continuity.present(Snapshot::player(player.clone()), now);
        let read_only = Player {
            can_seek: Some(false),
            ..player.clone()
        };
        let read_only = continuity
            .present(Snapshot::player(read_only), now + Duration::from_secs(1))
            .unwrap();
        assert!(read_only.display_timeline().is_some() && !read_only.seekable());
        let missing_capability = Player {
            can_seek: None,
            ..player.clone()
        };
        assert!(
            !continuity
                .present(
                    Snapshot::player(missing_capability),
                    now + Duration::from_secs(2)
                )
                .unwrap()
                .seekable()
        );
        let invalid_duration = Player {
            length: None,
            evidence: Evidence {
                duration_invalid: true,
                ..Default::default()
            },
            ..player.clone()
        };
        let invalid = continuity
            .present(
                Snapshot::player(invalid_duration),
                now + Duration::from_secs(3),
            )
            .unwrap();
        assert_eq!(invalid.display_timeline(), Some(DisplayTimeline::waiting()));
        assert!(!invalid.seekable());
        let omitted = Player {
            length: None,
            position: None,
            ..player.clone()
        };
        let omitted = continuity
            .present(Snapshot::player(omitted), now + Duration::from_secs(4))
            .unwrap();
        assert_eq!(omitted.display_timeline(), Some(DisplayTimeline::waiting()));
        let mut no_title = player.clone();
        no_title.title.clear();
        let no_title = continuity
            .present(Snapshot::player(no_title), now + Duration::from_secs(5))
            .unwrap();
        assert!(!no_title.seekable());
        assert_eq!(no_title.display_timeline().unwrap().length, player.length);
        let mut invalid_position = player.clone();
        invalid_position.position = None;
        invalid_position.evidence.position_invalid = true;
        let invalid = continuity
            .present(
                Snapshot::player(invalid_position),
                now + Duration::from_secs(6),
            )
            .unwrap();
        assert!(invalid.seekable()); // absolute seek requires no current position
        assert_eq!(invalid.display_timeline().unwrap().position, None);
    }

    #[test]
    fn pause_acknowledgement_may_arrive_before_timeline_metadata() {
        let now = Instant::now();
        let player = fixture();
        let mut cache = Continuity::default();
        let _ = cache.present(Snapshot::player(player.clone()), now);
        let mut paused = player.clone();
        paused.status = Status::Paused;
        paused.position = None;
        paused.length = None;
        paused.can_seek = None;
        let bus = Fake::with_results([Ok(player.clone()), Err(ReadError::Temporary), Ok(paused)]);
        let result = execute(
            &bus,
            &player,
            Intent::Transport(Transport::Pause),
            &|| false,
            || {},
        );
        assert_eq!(result.error, None);
        let presented = cache
            .present(
                Snapshot::player(result.player.unwrap()),
                now + Duration::from_secs(1),
            )
            .unwrap();
        assert_eq!(presented.status, Status::Paused);
        assert_eq!(
            presented.display_timeline().unwrap().position,
            player.position
        );
        assert!(!presented.seekable());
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
