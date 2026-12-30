//! **Music for offline listening**: albums, playlists and audiobooks downloaded to the device
//! (`Ablageverzeichnis` and `Ablage`), as pure state and rules, without any platform I/O.
//!
//! * [`answer`]: tells a song from an error text that a server sent in its place.
//! * [`directory`]: what is on disk per collection; a shared file goes only when no collection
//!   needs it; used space is the sum of the sizes.
//! * [`machine`]: [`Offline`], the manager. [`Intent`]s and [`Event`]s go in, [`Command`]s
//!   (`Download`, `Delete`, `Cancel`, `Save`, ...) come out; one song loads at a time; "only over
//!   Wi-Fi" with the 5 s network debounce; one cover per album ([`Command::DownloadCover`]),
//!   kept while a song of the album is on the device; a loaded song plays from its file
//!   ([`Offline::playback_route`]).
//! * [`reconcile`]: the directory is set right by the files that are really in the folder (after a
//!   killed run): what belongs to a wanted song is taken over, half-loaded and unwanted files go.
//! * [`smart`]: smart downloads: a planner that keeps music on the device up to a chosen size, and
//!   its state machine; the chosen songs are one reserved collection of the directory.
//! * [`state`]: one enum per collection ([`CollectionState`]) and one per song ([`SongState`]).
//! * [`store`]: the persisted directory (versioned document, see [`crate::persist::AccountStore`])
//!   and the reader for the Swift app's `verzeichnis.json`.
//!
//! The downloads crate of the player (`swiftly-downloads`) is not reused: its machine is built for
//! video (pause and resume with resume data, quality choice, space per item); audio loads whole
//! files one at a time and a cancelled song starts over. Its pieces that fit are the idea of a
//! generation (here [`TransferId`]: the report of an old transfer is ignored) and the network rule,
//! which both take from `swiftly-queue` (`NetDebounce`, `may_download`).

pub mod answer;
pub mod directory;
pub mod machine;
pub mod reconcile;
pub mod smart;
pub mod state;
pub mod store;

#[cfg(test)]
mod smart_tests;
#[cfg(test)]
mod tests;

pub use answer::{HEAD_BYTES, refusal};
pub use directory::{
    Collection, Directory, FAVOURITES_ID, FAVOURITES_KEY, Progress, SMART_KEY, SONGS_KEY, SmartUse,
    StoredFile, is_reserved, smart_reference, songs_reference,
};
pub use machine::{
    BACKGROUND_BATCH, COVER_EDGE, Command, DownloadRoutes, Event, FAILURES_IN_A_ROW, Intent,
    Offline, SPACE_PADDING, TransferId, account_folder, cover_name, file_stem, file_url,
};
pub use reconcile::{DiskFile, is_ours, is_partial};
pub use smart::{
    GB, LOW_DISK_BYTES, SmartBudget, SmartCandidates, SmartCommand, SmartEvent, SmartKind,
    SmartKinds, SmartMachine, SmartPlan, SmartSettings, SmartState, apply_intent, plan,
    track_bytes,
};
pub use state::{
    CollectionState, DownloadSnapshot, DownloadState, FailKind, Notice, SongState, Wait,
};
