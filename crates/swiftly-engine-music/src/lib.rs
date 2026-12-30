//! **Music requests of a Swiftly Engine.** Typed calls to `<server>/swiftly/v1`: what the account may
//! do, the catalogue outside the library (search, artist, album, new releases) and the requests
//! themselves. Everything runs with the token of the signed-in account; there is no second sign-in.
//!
//! The answers are read loosely: unknown fields are ignored, a list entry that does not decode costs
//! only itself, and an unknown request state is `None` instead of an error, so a newer Engine never
//! breaks an older app. The errors a page has to tell apart each have a kind of their own
//! ([`EngineMusicError`]).

mod client;
mod error;
mod models;
mod releases;

pub use client::{CoverSize, EngineMusic, NewRequest, RequestFilter};
pub use error::EngineMusicError;
pub use models::{
    AlbumHit, AlbumPage, AlbumTrack, ArtistDiscography, ArtistHit, CatalogSearch, EngineSystem,
    ErrorCode, LibraryArtist, MusicRequest, NewRelease, NewReleases, OverviewSource, PictureCredit,
    RequestKind, RequestRef, RequestState, Rights, TrackHit,
};
pub use releases::{ReleaseGroups, names_match, split_releases};
