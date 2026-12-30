//! One device the account is signed in on, as the music app sees it (`Musiksitzung`), plus what
//! kind of device it is.

use swiftly_jellyfin::MusicSession;
use swiftly_model::Item;
use swiftly_queue::queue::Repeat;

use super::device_name;
use crate::jellyfin_source::song_image;
use crate::model::ImageRef;

/// A song as another device reports it: to show, not to play (no audio streams, no files).
#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    /// The track id.
    pub id: String,
    /// Title.
    pub title: String,
    /// The artist line, if the device reports one.
    pub artist: Option<String>,
    /// Album title.
    pub album: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
    /// The cover, if the device reports one.
    pub image: Option<ImageRef>,
}

impl Song {
    /// A song with an id and a title only.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            artist: None,
            album: None,
            duration: None,
            image: None,
        }
    }

    /// The same with a length.
    #[must_use]
    pub fn with_duration(mut self, seconds: f64) -> Self {
        self.duration = Some(seconds);
        self
    }

    /// From an item of `NowPlayingItem` or `NowPlayingQueueFullItems`.
    pub fn from_item(item: &Item) -> Self {
        let artists = item.artists.clone().unwrap_or_default();
        Self {
            id: item.id.clone(),
            title: item.name.clone(),
            artist: (!artists.is_empty()).then(|| artists.join(", ")),
            album: item.album.clone(),
            duration: item
                .run_time_ticks
                .filter(|t| *t > 0)
                .map(|t| t as f64 / 10_000_000.0),
            image: song_image(item),
        }
    }
}

/// Which device: guessed from program and name. One shared decision with the video player's
/// takeover (`DevicesKind` in `swiftly-playback`), kept in `swiftly-jellyfin`.
pub use swiftly_jellyfin::DeviceKind;

/// A session of the account with what Connect needs to show and to control it.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    /// Session id.
    pub id: String,
    /// The user it belongs to.
    pub user_id: Option<String>,
    /// The device id.
    pub device_id: Option<String>,
    /// The device name, repaired ([`device_name::readable`]).
    pub device_name: String,
    /// "Jellyfin Web", "Swiftly Music", "Finamp".
    pub program: Option<String>,
    /// `SupportsRemoteControl`: without it our commands do not arrive.
    pub takes_commands: bool,
    /// `PlayableMediaTypes` has `Audio`.
    pub plays_music: bool,
    /// `SupportedCommands`.
    pub commands: Vec<String>,
    /// What plays there, if it is a song.
    pub song: Option<Song>,
    /// Something plays there, but not a song (a film).
    pub plays_other: bool,
    /// Paused.
    pub paused: bool,
    /// Seconds, as of the device's last report.
    pub position: f64,
    /// Volume 0 to 100.
    pub volume: Option<i64>,
    /// Repeat mode.
    pub repeat: Repeat,
    /// Shuffled.
    pub shuffled: bool,
    /// The queue there, as track ids.
    pub queue: Vec<String>,
    /// Per queue entry the `PlaylistItemId` (empty when unknown); the same track may stand twice.
    pub entries: Vec<String>,
    /// `NowPlayingQueueFullItems`, if the server sends them.
    pub queue_full: Vec<Song>,
    /// `PlaylistItemId` of the running entry.
    pub entry_id: Option<String>,
    /// Last activity, unix seconds.
    pub last_activity: Option<f64>,
    /// `LastPlaybackCheckIn`: when the device last reported its position. Not the time at which
    /// [`position`](Self::position) is valid: the server counts on between two reports.
    pub last_check_in: Option<f64>,
    /// `LastPausedDate`: since when it is paused there.
    pub paused_since: Option<f64>,
    /// When the answer holding this session arrived; the position is valid at this time.
    pub polled_at: Option<f64>,
    /// The server carries the position on to the millisecond (Swiftly Engine) instead of counting full
    /// seconds (Jellyfin); nothing is added to it then.
    pub exact_position: bool,
}

impl Session {
    /// A bare session: no song, not paused, nothing queued.
    pub fn new(id: &str, device_name: &str) -> Self {
        Self {
            id: id.to_owned(),
            user_id: None,
            device_id: None,
            device_name: device_name.to_owned(),
            program: None,
            takes_commands: true,
            plays_music: true,
            commands: Vec::new(),
            song: None,
            plays_other: false,
            paused: false,
            position: 0.0,
            volume: None,
            repeat: Repeat::Off,
            shuffled: false,
            queue: Vec::new(),
            entries: Vec::new(),
            queue_full: Vec::new(),
            entry_id: None,
            last_activity: None,
            last_check_in: None,
            paused_since: None,
            polled_at: None,
            exact_position: false,
        }
    }

    /// From the wire (`JSitzung.musiksitzung`); `polled_at` is the time the answer arrived.
    pub fn from_jellyfin(s: &MusicSession, polled_at: f64) -> Self {
        let is_song = s.running.as_ref().is_some_and(|i| {
            // l10n:keep (Jellyfin item type)
            i.type_.as_deref().unwrap_or("Audio") == "Audio"
                // l10n:keep (Jellyfin media type)
                || i.media_type.as_deref() == Some("Audio")
        });
        let raw_name = s
            .device_name
            .as_deref()
            .or(s.program.as_deref())
            .unwrap_or("");
        Self {
            id: s.id.clone(),
            user_id: s.user_id.clone(),
            device_id: s.device_id.clone(),
            device_name: device_name::readable(raw_name),
            program: s.program.clone(),
            takes_commands: s.takes_commands,
            plays_music: s.plays_audio,
            commands: s.commands.clone(),
            song: s.running.as_ref().filter(|_| is_song).map(Song::from_item),
            plays_other: s.running.is_some() && !is_song,
            paused: s.paused,
            position: s.position_ticks.unwrap_or(0).max(0) as f64 / 10_000_000.0,
            volume: s.volume,
            repeat: match s.repeat_mode.as_deref() {
                Some("RepeatAll") => Repeat::All,
                Some("RepeatOne") => Repeat::One,
                _ => Repeat::Off,
            },
            shuffled: s.order.as_deref() == Some("Shuffle"),
            queue: s.queue.iter().map(|e| e.id.clone()).collect(),
            entries: s
                .queue
                .iter()
                .map(|e| e.entry_id.clone().unwrap_or_default())
                .collect(),
            queue_full: s.queue_full.iter().map(Song::from_item).collect(),
            entry_id: s.entry_id.clone(),
            last_activity: s.last_activity,
            last_check_in: s.last_check_in,
            paused_since: s.last_paused,
            polled_at: Some(polled_at),
            exact_position: false,
        }
    }

    /// Plays a song there right now.
    pub fn playing(&self) -> bool {
        self.song.is_some() && !self.paused
    }

    /// Phone, TV, computer.
    pub fn kind(&self) -> DeviceKind {
        DeviceKind::guess(self.program.as_deref(), &self.device_name)
    }

    /// **Where in [`queue`](Self::queue) the running song stands**, `None` if the queue does not
    /// fit it.
    ///
    /// The queue in `GET Sessions` is often an old one: Jellyfin sets `NowPlayingQueue` only from
    /// reports that bring one and never deletes it, while `PlaylistItemId` comes with every report.
    /// If somebody started something else over there, the queue we sent earlier still stands, and
    /// Jellyfin Web counts its entries from `playlistItem0` again after every reload, so the new
    /// entry can hit another song in the old queue. An entry therefore counts only if the running
    /// song stands at it, and a missing entry means "old queue".
    pub fn index(&self) -> Option<usize> {
        let with_entries = self.entries.iter().any(|e| !e.is_empty());
        if let Some(entry) = self.entry_id.as_deref().filter(|e| !e.is_empty())
            && with_entries
        {
            let i = self.entries.iter().position(|e| e == entry)?;
            if i >= self.queue.len() {
                return None;
            }
            if let Some(song) = &self.song
                && self.queue[i] != song.id
            {
                return None;
            }
            return Some(i);
        }
        let song = self.song.as_ref()?;
        self.queue.iter().position(|q| *q == song.id)
    }
}
