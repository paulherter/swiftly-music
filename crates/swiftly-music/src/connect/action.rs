//! One command to another device (`Fernaktion`) and its wire form (`Fernbedienung.anfrage`).

use swiftly_jellyfin::RemoteRequest;
use swiftly_queue::queue::Repeat;

use super::devices::{MAX_QUEUE, window};

/// What the buttons in the sheet and the mini player trigger while the playback runs over there.
#[derive(Debug, Clone, PartialEq)]
pub enum RemoteAction {
    /// Pause.
    Pause,
    /// Continue.
    Proceed,
    /// Toggle; resolved to pause or proceed by the shown state before it goes out.
    Toggle,
    /// Stop.
    Stop,
    /// Next track.
    Next,
    /// Previous track.
    Previous,
    /// Absolute position in seconds.
    Seek(f64),
    /// Repeat mode.
    Repeat(Repeat),
    /// Shuffle on or off.
    Shuffle(bool),
    /// Volume 0 to 100 (clamped).
    Volume(i64),
    /// Play a queue there: from `at`, `position` seconds into that song.
    Play {
        /// The queue as ids.
        ids: Vec<String>,
        /// The song to start with.
        at: usize,
        /// Seconds into it.
        position: f64,
    },
    /// Directly after the running song.
    PlayNext(Vec<String>),
    /// At the end.
    PlayLast(Vec<String>),
}

impl RemoteAction {
    /// Path, query and body for `session`.
    ///
    /// - playback commands: `POST Sessions/{id}/Playing/{command}`;
    /// - repeat and shuffle: `POST Sessions/{id}/Command` with a `GeneralCommand` (the same names
    ///   we accept ourselves);
    /// - a queue: `POST Sessions/{id}/Playing` with `itemIds` as a comma list in the address,
    ///   hence [`window`].
    pub fn request(&self, session: &str) -> RemoteRequest {
        match self {
            // l10n:keep (Jellyfin playstate command)
            Self::Pause => RemoteRequest::playstate(session, "Pause"),
            Self::Proceed => RemoteRequest::playstate(session, "Unpause"),
            Self::Toggle => RemoteRequest::playstate(session, "PlayPause"),
            Self::Stop => RemoteRequest::playstate(session, "Stop"),
            Self::Next => RemoteRequest::playstate(session, "NextTrack"),
            Self::Previous => RemoteRequest::playstate(session, "PreviousTrack"),
            Self::Seek(s) => RemoteRequest::seek(session, *s),
            Self::Repeat(r) => {
                let value = match r {
                    Repeat::Off => "RepeatNone",
                    Repeat::All => "RepeatAll",
                    Repeat::One => "RepeatOne",
                };
                RemoteRequest::general(session, "SetRepeatMode", &[("RepeatMode", value)])
            }
            Self::Shuffle(on) => RemoteRequest::general(
                session,
                "SetShuffleQueue",
                &[("ShuffleMode", if *on { "Shuffle" } else { "Sorted" })],
            ),
            Self::Volume(v) => RemoteRequest::general(
                session,
                "SetVolume",
                &[("Volume", &(*v).clamp(0, 100).to_string())],
            ),
            Self::Play { ids, at, position } => {
                let (part, start) = window(ids, *at, MAX_QUEUE);
                RemoteRequest::play(session, "PlayNow", &part, Some(start), Some(*position))
            }
            Self::PlayNext(ids) => capped(session, "PlayNext", ids),
            Self::PlayLast(ids) => capped(session, "PlayLast", ids),
        }
    }
}

fn capped(session: &str, command: &str, ids: &[String]) -> RemoteRequest {
    let part: Vec<String> = ids.iter().take(MAX_QUEUE).cloned().collect();
    RemoteRequest::play(session, command, &part, None, None)
}
