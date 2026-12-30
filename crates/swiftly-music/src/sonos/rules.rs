//! The rules of playing on Sonos (`Sonosregel`, `SonosDIDL`, `SonosLage`, `Sonosfolge`,
//! `Sonosschlange`): what Sonos plays directly, the metadata, what the speaker reports and how
//! that compares with what we sent, and the queue we keep over there.

use swiftly_queue::play_rule::{Conversion, ServerKind, conversion_for};
use swiftly_queue::queue::{EntryId, Queue, QueueEntry, Repeat};

use crate::connect::devices::{MAX_QUEUE as WINDOW, window};
use crate::model::AudioFormat;

use super::soap::{Reply, format_time, parse_time};
use super::xml::{Node, escape};

/// At most this many songs go into the Sonos queue, around the running one: what comes has
/// priority over what played. Moving on refills at the back.
pub const MAX_QUEUE: usize = WINDOW;

/// This many go in one `AddMultipleURIsToQueue`, the same limit as SoCo (`add_multiple_to_queue`).
pub const BATCH: usize = 16;

const CONTAINERS: [&str; 9] = [
    "mp3", "mpeg", "mpga", "m4a", "mp4", "aac", "adts", "flac", "alac",
];
const CODECS: [&str; 4] = ["mp3", "aac", "flac", "alac"];
const MIMES: [&str; 7] = [
    "audio/mpeg",
    "audio/mp3",
    "audio/mp4",
    "audio/x-m4a",
    "audio/aac",
    "audio/flac",
    "audio/x-flac",
];

/// **Directly if the speaker can play the file as it is**: MP3, AAC, and FLAC and ALAC up to 24 bit
/// and 48 kHz (Sonos S2). Everything else is converted. Without information: directly, as on the
/// phone converting on suspicion is the worse mistake.
pub fn can_play_direct(format: Option<&AudioFormat>) -> bool {
    let Some(f) = format else { return true };
    let container = f.container.as_deref().map(str::to_lowercase);
    let codec = f.codec.as_deref().map(str::to_lowercase);
    if let Some(b) = &container
        && !b.is_empty()
        && !CONTAINERS.contains(&b.as_str())
    {
        return false;
    }
    if let Some(c) = &codec
        && !c.is_empty()
        && !CODECS.contains(&c.as_str())
    {
        return false;
    }
    let kind = codec.as_deref().or(container.as_deref()).unwrap_or("");
    if (kind == "flac" || kind == "alac")
        && (f.bit_depth.is_some_and(|d| d > 24) || f.sample_rate_hz.is_some_and(|r| r > 48_000))
    {
        return false;
    }
    if container.is_none()
        && codec.is_none()
        && let Some(mime) = f.mime.as_deref().map(str::to_lowercase)
    {
        return MIMES.contains(&mime.as_str());
    }
    true
}

/// The conversion for a song: `None` is direct, else MP3 at 320 kbit/s, the same as on the phone.
pub fn conversion(format: Option<&AudioFormat>) -> Option<Conversion> {
    if can_play_direct(format) {
        None
    } else {
        Some(conversion_for(ServerKind::Jellyfin))
    }
}

/// What the Sonos app and the speaker show of a song.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SongInfo {
    /// Title.
    pub title: String,
    /// The artist line.
    pub artist: Option<String>,
    /// Album title.
    pub album: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
    /// The cover address.
    pub cover: Option<String>,
}

/// **DIDL-Lite for a song**, so that the speaker and the Sonos app show title, artist, album and
/// cover. Not escaped for transport: the SOAP envelope escapes it once more as a value.
pub fn didl(song: &SongInfo, url: &str, mime: Option<&str>) -> String {
    let duration = song
        .duration
        .map(|d| format!(" duration=\"{}.000\"", format_time(d)))
        .unwrap_or_default();
    let mut item = String::from("<item id=\"-1\" parentID=\"-1\" restricted=\"true\">");
    item.push_str(&format!(
        "<res protocolInfo=\"http-get:*:{}:*\"{duration}>{}</res>",
        escape(mime.unwrap_or("*")),
        escape(url)
    ));
    item.push_str(&format!("<dc:title>{}</dc:title>", escape(&song.title)));
    item.push_str("<upnp:class>object.item.audioItem.musicTrack</upnp:class>");
    if let Some(a) = song.artist.as_deref().filter(|a| !a.is_empty()) {
        item.push_str(&format!(
            "<dc:creator>{0}</dc:creator><upnp:artist>{0}</upnp:artist>",
            escape(a)
        ));
    }
    if let Some(a) = song.album.as_deref().filter(|a| !a.is_empty()) {
        item.push_str(&format!("<upnp:album>{}</upnp:album>", escape(a)));
    }
    if let Some(c) = &song.cover {
        item.push_str(&format!(
            "<upnp:albumArtURI>{}</upnp:albumArtURI>",
            escape(c)
        ));
    }
    item.push_str("</item>");
    format!(
        "<DIDL-Lite xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" \
         xmlns:r=\"urn:schemas-rinconnetworks-com:metadata-1-0/\" \
         xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\">{item}</DIDL-Lite>"
    )
}

/// The title from `TrackMetaData`, for a message when something else plays there.
pub fn didl_title(didl: Option<&str>) -> Option<String> {
    let d = didl?;
    if d.is_empty() || d == "NOT_IMPLEMENTED" {
        return None;
    }
    Node::parse(d)?.value("title")
}

/// What the transport does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    /// Plays.
    Playing,
    /// Paused.
    Paused,
    /// Stopped (also anything unknown).
    Stopped,
    /// Loads or changes: counts as playing.
    Transitioning,
}

impl Transport {
    /// From `CurrentTransportState`.
    pub fn parse(raw: Option<&str>) -> Self {
        match raw {
            Some("PLAYING") => Self::Playing,
            Some("PAUSED_PLAYBACK") => Self::Paused,
            Some("TRANSITIONING") => Self::Transitioning,
            _ => Self::Stopped,
        }
    }
}

/// **What the speaker does right now**: `GetTransportInfo`, `GetPositionInfo` and `GetMediaInfo`
/// together.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    /// The transport.
    pub state: Transport,
    /// `TrackURI`: what is playing.
    pub track: Option<String>,
    /// `CurrentURI` of `GetMediaInfo`.
    pub loaded: Option<String>,
    /// `NextURI`.
    pub next_loaded: Option<String>,
    /// Seconds into the song.
    pub position: f64,
    /// Seconds, when known and above zero.
    pub duration: Option<f64>,
    /// `Track`: the number in the Sonos queue, from 1.
    pub number: Option<i64>,
}

fn filled(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.is_empty())
}

impl Status {
    /// A status; empty addresses count as none.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        state: Transport,
        track: Option<&str>,
        loaded: Option<&str>,
        next_loaded: Option<&str>,
        position: f64,
        duration: Option<f64>,
        number: Option<i64>,
    ) -> Self {
        Self {
            state,
            track: filled(track.map(str::to_owned)),
            loaded: filled(loaded.map(str::to_owned)),
            next_loaded: filled(next_loaded.map(str::to_owned)),
            position,
            duration,
            number,
        }
    }

    /// From the three answers.
    pub fn from_replies(transport: &Reply, position: &Reply, media: &Reply) -> Self {
        fn get<'a>(r: &'a Reply, k: &str) -> Option<&'a str> {
            r.get(k).map(String::as_str)
        }
        Self::new(
            Transport::parse(get(transport, "CurrentTransportState")),
            get(position, "TrackURI"),
            get(media, "CurrentURI"),
            get(media, "NextURI"),
            parse_time(get(position, "RelTime")).unwrap_or(0.0),
            parse_time(get(position, "TrackDuration")).filter(|d| *d > 0.0),
            get(position, "Track").and_then(|n| n.trim().parse().ok()),
        )
    }

    /// Plays or is about to.
    pub fn running(&self) -> bool {
        matches!(self.state, Transport::Playing | Transport::Transitioning)
    }
}

/// **How what runs there fits what we sent.**
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It plays what we sent.
    Same,
    /// It went on to the next song by itself.
    Advanced,
    /// It plays something else: someone took over in the Sonos app or with another service.
    Foreign,
    /// It has nothing loaded.
    Empty,
}

/// Makes addresses comparable: without percent encoding and without edge. A firmware that gives
/// `%2C` back as `,` means the same.
pub fn normalize(s: &str) -> String {
    let t = s.trim();
    percent_decode(t).unwrap_or_else(|| t.to_owned())
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// What we last gave a speaker without a queue: the running song and the next one, each with its
/// address and its entry in our queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    /// The address of the running song.
    pub url: String,
    /// Its entry.
    pub entry: EntryId,
    /// The address of the next one.
    pub next_url: Option<String>,
    /// Its entry.
    pub next_entry: Option<EntryId>,
}

impl Sent {
    /// A running song without a next one.
    pub fn new(url: impl Into<String>, entry: EntryId) -> Self {
        Self {
            url: url.into(),
            entry,
            next_url: None,
            next_entry: None,
        }
    }
}

/// The verdict without a queue, comparing with what we sent.
///
/// After a transition the former next song stands as the running one and the next is empty. If
/// both addresses are the same (one song repeated), only that tells: `NextURI` is used up then.
pub fn verdict_single(status: &Status, sent: &Sent) -> Verdict {
    let Some(running) = status
        .track
        .as_ref()
        .or(status.loaded.as_ref())
        .map(|s| normalize(s))
    else {
        return Verdict::Empty;
    };
    let current = normalize(&sent.url);
    if let Some(next) = sent.next_url.as_deref().map(normalize)
        && running == next
    {
        if next != current {
            return Verdict::Advanced;
        }
        return if status.next_loaded.is_none() {
            Verdict::Advanced
        } else {
            Verdict::Same
        };
    }
    if running == current {
        Verdict::Same
    } else {
        Verdict::Foreign
    }
}

/// **What lies in the Sonos queue**: our entries in the order they stand there, their addresses,
/// and which one runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SonosQueue {
    /// The entries in the order of the Sonos queue.
    pub order: Vec<EntryId>,
    /// Their addresses.
    pub urls: Vec<String>,
    /// The running one, as an index.
    pub current: usize,
    /// The repeat mode set over there.
    pub repeat: Repeat,
}

/// How the part after the running song is matched to our queue. The running song stays untouched
/// in every case: it plays on without a break.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reconcile {
    /// Already the same.
    Nothing,
    /// The start of what should come already lies there: only append at the back (`from` = how
    /// many are there).
    Append {
        /// How many of the wanted are there.
        from: usize,
    },
    /// Remove `count` songs from number `from` (1-based), then append everything.
    Replace {
        /// First number to remove, 1-based.
        from: usize,
        /// How many.
        count: usize,
    },
}

impl SonosQueue {
    /// The entry that runs.
    pub fn entry(&self) -> Option<EntryId> {
        self.order.get(self.current).copied()
    }

    /// What lies after the running song.
    pub fn upcoming(&self) -> &[EntryId] {
        self.order.get(self.current + 1..).unwrap_or(&[])
    }

    /// How the upcoming songs are matched to `wanted`.
    pub fn reconcile(&self, wanted: &[EntryId]) -> Reconcile {
        let there = self.upcoming();
        if there == wanted {
            return Reconcile::Nothing;
        }
        if wanted.len() > there.len() && wanted.starts_with(there) {
            return Reconcile::Append { from: there.len() };
        }
        Reconcile::Replace {
            from: self.current + 2,
            count: there.len(),
        }
    }
}

/// **Where the Sonos queue stands, in our queue.** The number (`Track`) points at the entry we put
/// there as long as our address runs there. Otherwise someone changed the queue over there or
/// started something else.
///
/// **Without a running address the number does not count.** An emptied queue still reports
/// `Track` 1: that meant "on to the first song" and set a wrong song (test 25.09., when
/// grouping).
pub fn verdict_queue(
    status: &Status,
    queue: &SonosQueue,
    coordinator: &str,
) -> (Verdict, Option<usize>) {
    let Some(loaded) = &status.loaded else {
        return (Verdict::Empty, None);
    };
    if !loaded.starts_with(&format!("x-rincon-queue:{coordinator}")) {
        return (Verdict::Foreign, None);
    }
    let Some(track) = &status.track else {
        return (Verdict::Empty, None);
    };
    let Some(n) = status.number else {
        return (Verdict::Foreign, None);
    };
    if n < 1 || n as usize > queue.order.len() {
        return (Verdict::Foreign, None);
    }
    let i = n as usize - 1;
    if normalize(track) != normalize(&queue.urls[i]) {
        return (Verdict::Foreign, None);
    }
    (
        if i == queue.current {
            Verdict::Same
        } else {
            Verdict::Advanced
        },
        Some(i),
    )
}

/// `SetPlayMode`: Sonos repeats by itself, so it goes on without the phone. Shuffle it does not:
/// the order is already ours.
pub fn play_mode(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Off => "NORMAL",
        Repeat::All => "REPEAT_ALL",
        Repeat::One => "REPEAT_ONE",
    }
}

/// What goes to the speaker as the next song: with "repeat one" the running one again, else the
/// next of the queue.
pub fn next_for_sonos(queue: &Queue) -> Option<&QueueEntry> {
    if queue.repeats_current() {
        queue.current()
    } else {
        queue.next_entry()
    }
}

/// **The part of our queue that goes to Sonos**: at most [`MAX_QUEUE`] entries around the running
/// one, and where it stands in them.
pub fn queue_window(queue: &Queue) -> (&[QueueEntry], usize) {
    let Some(at) = queue.position() else {
        return (&[], 0);
    };
    window_range(queue.entries().len(), at)
        .map_or((&[], 0), |(range, at)| (&queue.entries()[range], at))
}

/// The index range of the window around `at` in a list of `len`, and where `at` stands in it.
pub fn window_range(len: usize, at: usize) -> Option<(std::ops::Range<usize>, usize)> {
    if len == 0 {
        return None;
    }
    let ids: Vec<String> = (0..len).map(|i| i.to_string()).collect();
    let (part, at) = window(&ids, at, MAX_QUEUE);
    let start: usize = part.first()?.parse().ok()?;
    Some((start..start + part.len(), at))
}
