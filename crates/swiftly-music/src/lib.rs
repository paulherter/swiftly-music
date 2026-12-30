//! The music domain of the new Swiftly Music core, ported from the old Swift app (`MusikKit`).
//!
//! * [`model`]: artists, albums, tracks, playlists, genres, audiobooks, collection references.
//! * [`lyrics`]: synced or plain lyrics and the LRC parser.
//! * [`source`]: the [`MusicSource`] trait every server adapter implements, its request and answer
//!   types, [`MusicError`] and [`LoginStatus`]; [`mock`] has a [`MockSource`] for tests.
//! * [`accounts`]: several accounts, persisted over the `SecretStore` seam of `swiftly-accounts`.
//! * [`queue_glue`]: maps the model onto the types of `swiftly-queue` (queue item); [`Loudness`] and
//!   [`Repeat`] are that crate's own types, re-exported.
//! * [`subsonic_source`]: [`SubsonicMusic`], the Navidrome / OpenSubsonic implementation of the trait.
//! * The loading logic the screens stand on, headless: [`home`] (start page rails), [`library`] (library
//!   lists, pinned rows, paging, search), each list one [`list_state::ListState`] enum with one
//!   reducer, cached through [`listcache`] (`swiftly-cache`, stale-while-revalidate); [`persist`] keeps the
//!   saved queue, pending listens, the recent list and the library choice over a restart.
//! * [`connect`]: Jellyfin Connect as pure state machines: other devices, play on them, take the music back,
//!   be controlled by them, and the socket's keep-alive and reconnect.
//! * [`offline`]: albums, playlists and audiobooks downloaded for offline listening, the directory
//!   of what lies on the device and the one-song-at-a-time download state machine.
//! * [`sonos`]: playing on Sonos speakers: SOAP over port 1400, groups and the coordinator, the queue
//!   over there, hand-back, volume, as one state machine with commands out and events in.
//! * The pure rules, one module each: [`start_rules`], [`library_order`], [`playlist_order`],
//!   [`favourite_pick`], [`artist_names`], [`release_kind`], [`frequency`], [`time_format`] and
//!   [`recent_cache`].
//!
//! The crate has no network and no storage of its own: adapters (Jellyfin, Subsonic) implement
//! [`MusicSource`], hosts implement `SecretStore`. Ids in the model are the server's own ids and
//! are only unique per account; [`ScopedId`] adds the account where several accounts mix.

pub mod accounts;
pub mod artist_mix;
pub mod artist_names;
pub mod connect;
pub mod connection;
pub mod favourite_pick;
pub mod frequency;
pub mod genre_merge;
pub mod genre_mix;
pub mod genre_split;
pub mod home;
pub mod ids;
pub mod jellyfin_source;
pub mod library;
mod library_feed;
pub mod library_order;
pub mod list_state;
pub mod listcache;
pub mod lrclib;
pub mod lyrics;
pub mod lyrics_lookup;
pub mod mock;
pub mod model;
pub mod offline;
pub mod persist;
pub mod playlist_order;
pub mod queue_glue;
pub mod recent_cache;
pub mod release_kind;
pub mod sonos;
pub mod source;
pub mod start_rules;
pub mod subsonic_source;
pub mod time_format;

pub use accounts::{ACCOUNTS_KEY, AccountEntry, AccountList, LEGACY_ACCOUNT_KEY};
pub use ids::{AccountKey, ScopedId};
pub use list_state::{Failure, ListEvent, ListState, Origin, Paging, PagingEvent};
pub use lyrics::{LyricLine, Lyrics};
pub use mock::MockSource;
pub use model::{
    Album, AlbumKind, Artist, ArtistRef, AudioFormat, Audiobook, CollectionKind, CollectionRef,
    Genre, ImageRef, Page, Playlist, PlaylistEntryId, SourceKind, Track, UnixMillis,
};
pub use source::{
    AlbumDetail, AlbumSort, ArtistDetail, ArtistSort, AudiobookDetail, Capabilities,
    FavouriteTarget, ListQuery, LoginStatus, MixTarget, MusicError, MusicLibrary, MusicSource,
    NowPlaying, PlayKind, PlayReport, PlayRoute, PlaybackState, PlaylistDetail, PlaylistSort,
    SearchResults, ServerFilter, ServerQueue, TrackSort, Transcode,
};
pub use subsonic_source::SubsonicMusic;
pub use swiftly_queue::loudness::Loudness;
pub use swiftly_queue::queue::Repeat;
