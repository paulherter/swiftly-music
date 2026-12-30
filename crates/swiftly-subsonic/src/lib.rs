//! OpenSubsonic and Navidrome client of the Swiftly music core, ported from
//! `Packages/SubsonicKit`.
//!
//! [`SubsonicClient`] is generic over [`swiftly_net::HttpTransport`], so tests run against the mock
//! and the app against reqwest. What the Swift package encodes is kept:
//!
//! * **Lenient reading** (`lenient`): ids as text or numbers, numbers in quotes, missing lists,
//!   one entry written as an object; a broken field is missing, only a missing id drops an entry.
//! * **Sign-in**: `u`, `t = md5(password + salt)`, `s`, `v = 1.16.1`, `c = Swiftly Music`,
//!   `f = json`; one salt per client session so cover and stream addresses stay identical; on
//!   error 41 or 42 one retry with `p=enc:<hex>`; error 40 is a wrong login and no retry. With an
//!   OpenSubsonic API key (`apiKeyAuthentication`) the key replaces user and token.
//! * **Detecting a server**: `ping` without sign-in; an error envelope is the answer of a
//!   Subsonic server.
//! * `+` in a query is sent as `%2B`; `musicFolderId` goes only on lists and the search.
//!
//! Passwords and tokens stay out of `Debug` output; addresses carry the sign-in, print them
//! through [`redact_url`].
#![deny(missing_docs)]

mod address;
mod auth;
mod client;
mod endpoints;
mod envelope;
mod error;
mod lenient;
mod md5;
mod models;
mod redact;
mod time;

pub use auth::{API_VERSION, AuthMode, CLIENT_NAME, Credentials, new_salt};
pub use client::SubsonicClient;
pub use endpoints::{
    AlbumList, MAX_PAGE, RandomSongsQuery, SearchQuery, StarTarget, StreamOptions,
};
pub use error::SubsonicError;
pub use models::{
    Album, Artist, ArtistIndex, ArtistWithAlbums, ArtistsResponse, Extension, Genre, LyricLine,
    MusicFolder, NamedRef, NowPlayingEntry, PlainLyrics, PlayQueue, Playlist, ReplayGain,
    SearchResult, ServerInfo, Song, StructuredLyrics, has_extension,
};
pub use redact::{media_cache_key, redact_url};
pub use time::Timestamp;
