//! The states the screens show: one enum per collection, one per song, plus the small enums of
//! the machine's vocabulary.

/// Where one song is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongState {
    /// No collection wants it and it is not on the device.
    NotLoaded,
    /// Wanted, waits for its turn (one song loads at a time).
    Queued,
    /// Loading now; bytes done and, when the server says, the total.
    Loading {
        /// Bytes received.
        done: u64,
        /// Bytes expected.
        total: Option<u64>,
    },
    /// On the device; it plays from its file.
    Loaded,
    /// It could not be loaded; "continue" tries again.
    Failed,
    /// Wanted, but the network does not allow loading now: none, or mobile data with "only over
    /// Wi-Fi", or not reported yet. It starts by itself when the network allows.
    WaitingForWifi,
}

impl SongState {
    /// 0..=1 for a loading song, 1 for a loaded one, else 0.
    pub fn fraction(self) -> f64 {
        match self {
            Self::Loaded => 1.0,
            Self::Loading {
                done,
                total: Some(total),
            } if total > 0 => (done as f64 / total as f64).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }
}

/// Where one collection (album, playlist, audiobook) is. Derived, never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectionState {
    /// Not in the directory.
    NotLoaded,
    /// Some track is missing and none of them loads now; the queue is running and will come to it.
    Queued,
    /// One of its tracks loads now: tracks on the device out of all tracks.
    Loading {
        /// Tracks on the device.
        done: usize,
        /// Tracks in the collection.
        total: usize,
    },
    /// Every track is on the device.
    Loaded,
    /// Every missing track failed.
    Failed,
    /// Tracks are missing and the network does not allow loading now (see
    /// [`SongState::WaitingForWifi`]).
    WaitingForWifi,
}

/// How a transfer failed, as the host tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailKind {
    /// This song will not load: the server refused it (4xx) or there is no address. It is skipped,
    /// so one song does not hold up the queue, until the next start.
    Permanent,
    /// The server has a problem, the line broke (5xx, I/O) or the sign-in is refused (401, 403:
    /// every song would be). Loading stops, so it does not circle; the next trigger (a new
    /// collection, a network change, "continue", the app in front, a new sign-in) tries again.
    Transient,
}

/// Why a collection waits for the network, for the hint text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// No connection, or none reported yet: "loads as soon as the network is back".
    NoNetwork,
    /// Mobile data with "only over Wi-Fi": "loads as soon as Wi-Fi is there".
    WifiOnly,
}

/// A hint for the user. The texts live in the UI layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// "Not enough space for this album."
    NotEnoughSpace,
    /// Added, but it waits for the network.
    WaitsForNetwork,
    /// Added, but it waits for Wi-Fi.
    WaitsForWifi,
    /// "A song could not be loaded."
    SongFailed,
    /// One song was to go, but a downloaded album or playlist needs its file.
    StillNeeded,
    /// One song was to go, but the smart downloads keep it.
    KeptBySmart,
}

/// **What a download button shows**, the one enum for a song, an album and a playlist alike
/// (Apple Music: the arrow, the ring, the tick). Derived from [`SongState`] or
/// [`CollectionState`], never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadState {
    /// Not on the device and nobody asked for it: the button says "Laden".
    NotLoaded,
    /// Asked for, nothing moves yet: in the queue, or the network does not allow loading.
    Waiting,
    /// Loading now: for a song steps done of [`SONG_STEPS`] (a total of 0 when the server did not
    /// say how big it is), for a collection tracks on the device of all its tracks.
    Loading {
        /// Done so far.
        done: u64,
        /// The whole.
        total: u64,
    },
    /// On the device.
    Loaded,
    /// It could not be loaded; the button offers to try again.
    Failed,
}

impl From<SongState> for DownloadState {
    fn from(s: SongState) -> Self {
        match s {
            SongState::NotLoaded => Self::NotLoaded,
            SongState::Queued | SongState::WaitingForWifi => Self::Waiting,
            SongState::Loading { done, total } => Self::Loading {
                done,
                total: total.unwrap_or(0),
            },
            SongState::Loaded => Self::Loaded,
            SongState::Failed => Self::Failed,
        }
    }
}

impl From<CollectionState> for DownloadState {
    fn from(s: CollectionState) -> Self {
        let n = |v: usize| u64::try_from(v).unwrap_or(u64::MAX);
        match s {
            CollectionState::NotLoaded => Self::NotLoaded,
            CollectionState::Queued | CollectionState::WaitingForWifi => Self::Waiting,
            CollectionState::Loading { done, total } => Self::Loading {
                done: n(done),
                total: n(total),
            },
            CollectionState::Loaded => Self::Loaded,
            CollectionState::Failed => Self::Failed,
        }
    }
}

/// How many steps the bar of a song has in a [`DownloadSnapshot`].
pub const SONG_STEPS: u64 = 20;

impl SongState {
    /// The state as the screens see it: the bytes of a song as steps of [`SONG_STEPS`]. Lists of
    /// thousands of rows and the player are not built anew for every packet.
    pub(crate) fn in_steps(self) -> Self {
        match self {
            Self::Loading {
                done,
                total: Some(total),
            } if total > 0 => Self::Loading {
                done: done.min(total).saturating_mul(SONG_STEPS) / total,
                total: Some(SONG_STEPS),
            },
            Self::Loading { .. } => Self::Loading {
                done: 0,
                total: None,
            },
            state => state,
        }
    }
}

/// **Where every download stands, in one picture** for the screens: the state of every song a
/// collection wants or that lies on the device, the state of every collection, and the bytes in
/// use. The manager makes it ([`super::Offline::snapshot`]) after every change; a screen asks it
/// for a song or a collection and gets [`DownloadState::NotLoaded`] for what it does not know.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DownloadSnapshot {
    /// Track id to state.
    pub songs: std::collections::BTreeMap<String, SongState>,
    /// [`crate::model::CollectionRef::key`] to state.
    pub collections: std::collections::BTreeMap<String, CollectionState>,
    /// Bytes the files take, the user's own and the smart ones together.
    pub used_bytes: u64,
}

impl DownloadSnapshot {
    /// The button state of one song.
    pub fn song(&self, track_id: &str) -> DownloadState {
        self.songs
            .get(track_id)
            .copied()
            .map_or(DownloadState::NotLoaded, DownloadState::from)
    }

    /// The button state of one collection, by its key.
    pub fn collection(&self, key: &str) -> DownloadState {
        self.collections
            .get(key)
            .copied()
            .map_or(DownloadState::NotLoaded, DownloadState::from)
    }
}
