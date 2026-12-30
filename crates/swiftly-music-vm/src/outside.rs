//! **What is not in the library yet** ("Nicht in deiner Bibliothek"): the types and the seams the
//! pages share. A page asks a source ([`OutsideSearch`], [`OutsideNewReleases`],
//! [`crate::MissingReleases`]); the source is [`crate::RequestsVm`], which answers only for an account
//! on a Swiftly Engine that may ask for music. Without one none of these parts exists.
//!
//! Every item has a `key` (`artist:<mbid>`, `album:<mbid>`, `track:<mbid>`). Where the request for a key
//! stands is not part of a page: the screen reads it from [`crate::RequestsPart::state_of`], so a
//! progress tick never rebuilds a page.

use std::future::Future;
use std::pin::Pin;

/// A boxed future, as the seams return them.
pub type BoxFuture<R> = Pin<Box<dyn Future<Output = R> + Send>>;

/// What kind of thing an outside item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutsideKind {
    /// An artist.
    Artist,
    /// An album.
    Album,
    /// A single or an EP.
    Single,
    /// One song.
    Song,
}

/// One thing the library lacks.
#[derive(Debug, Clone, PartialEq)]
pub struct OutsideItem {
    /// `artist:<mbid>`, `album:<mbid>` or `track:<mbid>`: what the request and open intents take.
    pub key: String,
    /// What it is.
    pub kind: OutsideKind,
    /// The title.
    pub title: String,
    /// The second line (artist, year; for an artist what tells it apart from others of the name).
    pub line: Option<String>,
    /// The year, if known.
    pub year: Option<i32>,
    /// The picture; loading it needs the header of [`crate::RequestsPart::image_auth`].
    pub image_url: Option<String>,
    /// The library holds it already.
    pub in_library: bool,
}

/// Searches the catalogue outside the library.
pub trait OutsideSearch: Send + Sync {
    /// The hits for `term` that the library does not hold; empty when nothing is set up.
    fn search(&self, term: &str) -> BoxFuture<Vec<OutsideItem>>;
}

/// New releases of the artists the library holds, for the Start page ("Neu erschienen").
pub trait OutsideNewReleases: Send + Sync {
    /// The releases of the given artists (id and name) from `since_year` on that the library does
    /// not hold, newest first (up to 12); empty when nothing is set up.
    fn new_releases(
        &self,
        artists: Vec<(String, String)>,
        since_year: i32,
    ) -> BoxFuture<Vec<OutsideItem>>;
}

/// One song on the page of an album that is not in the library.
#[derive(Debug, Clone, PartialEq)]
pub struct OutsideTrack {
    /// `track:<recording mbid>`; `None` where the catalogue names no recording (it cannot be asked for).
    pub key: Option<String>,
    /// The disc, from 1.
    pub disc: u32,
    /// Place on the disc.
    pub index: u32,
    /// The title.
    pub title: String,
    /// "4:07".
    pub duration: Option<String>,
    /// The library holds it already.
    pub in_library: bool,
}

/// The page model of an album or single that is not in the library: head, songs and the keys to ask for.
#[derive(Debug, Clone, PartialEq)]
pub struct OutsideAlbum {
    /// `album:<mbid>`.
    pub key: String,
    /// The title.
    pub title: String,
    /// The artist.
    pub artist: String,
    /// `artist:<mbid>`: opens the artist's page.
    pub artist_key: Option<String>,
    /// "Album", "Single", "EP".
    pub kind_label: Option<String>,
    /// The year.
    pub year: Option<i32>,
    /// The cover.
    pub image_url: Option<String>,
    /// The songs, each with its own key.
    pub tracks: Vec<OutsideTrack>,
    /// The library holds it already.
    pub in_library: bool,
    /// The library's id of the album: the host opens the normal page instead of this one.
    pub library_id: Option<String>,
}

/// One section of an artist's releases.
#[derive(Debug, Clone, PartialEq)]
pub struct OutsideSection {
    /// "Alben", "Singles und EPs", "Weiteres", "Erscheint auf".
    pub title: String,
    /// The releases, newest first; never empty.
    pub items: Vec<OutsideItem>,
}

/// The page model of an artist of the catalogue.
#[derive(Debug, Clone, PartialEq)]
pub struct OutsideArtist {
    /// `artist:<mbid>`: asking for it asks for everything of the artist.
    pub key: String,
    /// The name.
    pub name: String,
    /// What tells the artist apart, and the country.
    pub line: Option<String>,
    /// The picture (the server may have none).
    pub image_url: Option<String>,
    /// Albums, singles and EPs, the rest, appearances; empty sections are left out.
    pub sections: Vec<OutsideSection>,
    /// The library's id of the artist: the host can open the normal page.
    pub library_id: Option<String>,
}
