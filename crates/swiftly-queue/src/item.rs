//! The minimal track description the queue rules need. The music model maps its own track type
//! to this one (Swift: the fields of `Lied` that `Warteschlange`, `Radioregel` and `Lautheit` read).

use crate::loudness::Loudness;

/// One playable thing in the queue.
#[derive(Debug, Clone, PartialEq)]
pub struct QueueItem {
    /// The server's id of the track (Jellyfin item id, Subsonic song id).
    pub id: String,
    /// Account/source key. Ids of different accounts may collide, so two items are the same
    /// track only when source and id match. With one account this is the Swift behaviour.
    pub source: String,
    /// Seconds; `None` when the server does not say.
    pub duration: Option<f64>,
    /// Whether the player can start it right now (for example downloaded while offline).
    /// The rules that skip unplayable items take a predicate too; this flag is the default one.
    pub playable: bool,
    pub album_id: Option<String>,
    /// A part of an audiobook: it remembers its position and does not count as a song.
    pub audiobook: bool,
    /// ReplayGain / `NormalizationGain`, see [`crate::loudness`].
    pub gain: Option<Loudness>,
}

impl QueueItem {
    pub fn new(source: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            source: source.into(),
            duration: None,
            playable: true,
            album_id: None,
            audiobook: false,
            gain: None,
        }
    }

    pub fn with_duration(mut self, seconds: f64) -> Self {
        self.duration = Some(seconds);
        self
    }

    /// Same track: same source and same id.
    pub fn same_track(&self, other: &QueueItem) -> bool {
        self.id == other.id && self.source == other.source
    }
}
