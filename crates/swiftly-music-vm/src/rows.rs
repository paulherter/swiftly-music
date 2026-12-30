//! Rows and cards the page view models share: a song row, an album card, and the small helpers
//! behind their lines.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use swiftly_l10n::{Arg, Translator};
use swiftly_music::MusicSource;
use swiftly_music::artist_names;
use swiftly_music::library_order::LibraryEntry;
use swiftly_music::model::{Album, AlbumKind, ArtistRef, ImageRef, Track};
use swiftly_music::offline::{CollectionState, DownloadSnapshot, DownloadState, SongState};
use swiftly_music::time_format;
use swiftly_net::HttpTransport;
use swiftly_rules::row_keys::unique_keys;

use crate::core::MusicCore;
use crate::view::{ImageUrls, tint_key};

/// One song in a list (a playlist, a mix, the top songs of an artist, a search or the library).
#[derive(Debug, Clone, PartialEq)]
pub struct SongRow {
    /// The track's id. A playlist can hold the same song twice: a list on screen is keyed on `row_key`.
    pub id: String,
    /// Unique within its list: the id, for a repeat `id#2`.
    pub row_key: String,
    /// The position in its list (what `PlayFrom` and the heart intents take).
    pub index: u32,
    /// The title.
    pub title: String,
    /// The artists, "A, B und C"; `None` when the server names none.
    pub line: Option<String>,
    /// "4:07"; `None` when the server does not know.
    pub duration: Option<String>,
    /// The cover; `None` without one (the host draws a placeholder).
    pub images: Option<ImageUrls>,
    /// The key of the cover tint (see [`crate::TINT_EDGE`]).
    pub tint_key: Option<String>,
    /// This is the track playing now.
    pub playing: bool,
    /// The track has a heart.
    pub favourite: bool,
    /// The title of the album the track is on; `None` when nobody says one.
    pub album: Option<String>,
    /// The album the track is on, if the server says (the host's "Zum Album").
    pub album_id: Option<String>,
    /// The (first) artist, if the server says (the host's "Zum Künstler").
    pub artist_id: Option<String>,
    /// Where its download stands ("Laden" / "Geladen" in the row's menu).
    pub download: DownloadState,
    /// Every artist of `line`, in its order; one with an id opens its page.
    pub artists: Vec<ArtistRef>,
}

/// One album or single on an artist page, a genre page or a search.
#[derive(Debug, Clone, PartialEq)]
pub struct AlbumCard {
    /// The album's id.
    pub id: String,
    /// Unique within its list: the id, for a repeat (an album that moved onto the next page) `id#2`.
    pub row_key: String,
    /// The title.
    pub title: String,
    /// The second line: "2023" or the artist, as the page needs it.
    pub line: Option<String>,
    /// The cover; `None` without one.
    pub images: Option<ImageUrls>,
    /// The key of the cover tint.
    pub tint_key: Option<String>,
    /// How it was released, if the server says.
    pub kind: Option<AlbumKind>,
    /// How many tracks it has, if the server says (one track: a single the host plays on a tap).
    pub track_count: Option<u32>,
    /// The `Authorization` value the cover's address wants, if it does (a cover lent by the Engine).
    pub image_auth: Option<String>,
    /// The (first) artist, if the server says (the host's "Zum Künstler").
    pub artist_id: Option<String>,
    /// The album has a heart; `None` on a page that shows the copy on the device, which does not
    /// know it.
    pub favourite: Option<bool>,
}

/// The title of the album `track` is on; an empty one is none.
fn album_title(track: &Track) -> Option<String> {
    let title = track.album.as_deref()?.trim();
    (!title.is_empty()).then(|| title.to_owned())
}

/// The rows of `tracks`; `playing` marks the track that plays now; `downloads` says where each
/// song's download stands.
pub(crate) fn song_rows(
    source: &dyn MusicSource,
    locale: &str,
    tracks: &[Track],
    playing: Option<&str>,
    downloads: &DownloadSnapshot,
) -> Vec<SongRow> {
    let keys = unique_keys(tracks.iter().map(|t| t.id.clone()).collect());
    tracks
        .iter()
        .zip(keys)
        .enumerate()
        .map(|(index, (track, row_key))| SongRow {
            id: track.id.clone(),
            row_key,
            index: u32::try_from(index).unwrap_or(u32::MAX),
            title: track.title.clone(),
            line: artist_names::line(&track.artist_names(), locale),
            duration: track
                .duration_secs
                .filter(|s| *s > 0.0)
                .map(time_format::duration),
            images: track.image.as_ref().map(|i| ImageUrls::of(source, i)),
            tint_key: track.image.as_ref().and_then(|i| tint_key(source, i)),
            playing: playing == Some(track.id.as_str()),
            favourite: track.favourite,
            album: album_title(track),
            album_id: track.album_id.clone(),
            artist_id: track.artist_id.clone(),
            download: downloads.song(&track.id),
            artists: track.artist_links(),
        })
        .collect()
}

/// The card of an album; the second line is the year (artist pages) or the artists.
pub(crate) fn album_card(
    source: &dyn MusicSource,
    locale: &str,
    album: &Album,
    year_line: bool,
) -> AlbumCard {
    AlbumCard {
        id: album.id.clone(),
        row_key: album.id.clone(),
        title: album.title.clone(),
        line: if year_line {
            album.year.filter(|y| *y > 0).map(|y| y.to_string())
        } else {
            artist_names::line(&album.artist_names(), locale)
        },
        images: album.image.as_ref().map(|i| ImageUrls::of(source, i)),
        tint_key: album.image.as_ref().and_then(|i| tint_key(source, i)),
        kind: album.kind,
        track_count: album.track_count,
        image_auth: None,
        artist_id: album.artist_id.clone(),
        favourite: Some(album.favourite),
    }
}

/// The cards show the copy on the device: it does not know the hearts.
pub(crate) fn hide_hearts(cards: &mut [AlbumCard]) {
    for card in cards {
        card.favourite = None;
    }
}

/// The cards of one list, each with its own `row_key`.
pub(crate) fn album_cards<'a>(
    source: &dyn MusicSource,
    locale: &str,
    albums: impl IntoIterator<Item = &'a Album>,
    year_line: bool,
) -> Vec<AlbumCard> {
    let mut cards: Vec<AlbumCard> = albums
        .into_iter()
        .map(|a| album_card(source, locale, a, year_line))
        .collect();
    let keys = unique_keys(cards.iter().map(|c| c.id.clone()).collect());
    for (card, key) in cards.iter_mut().zip(keys) {
        card.row_key = key;
    }
    cards
}

/// Up to four distinct covers of `tracks`, one per album (Navidrome gives every song with a picture
/// in its file an id of its own, for the same cover), in the diagonal mosaic order of the start page.
pub(crate) fn mosaic_of(source: &dyn MusicSource, tracks: &[Track]) -> Vec<ImageUrls> {
    let mut seen: Vec<ImageRef> = Vec::new();
    let mut albums: Vec<&str> = Vec::new();
    for track in tracks {
        let Some(image) = &track.image else { continue };
        let album = track.album_id.as_deref();
        if seen.len() < 4
            && !seen.iter().any(|s| s.id == image.id)
            && !album.is_some_and(|a| albums.contains(&a))
        {
            seen.push(image.clone());
            albums.extend(album);
        }
    }
    swiftly_music::start_rules::mosaic_order(&seen)
        .iter()
        .map(|i| ImageUrls::of(source, i))
        .collect()
}

/// "12 Songs".
pub(crate) fn songs_text(tr: &Translator, n: usize) -> String {
    tr.plural("%lld Songs", i64::try_from(n).unwrap_or(i64::MAX), &[])
}

/// "7 Alben".
pub(crate) fn albums_text(tr: &Translator, n: usize) -> String {
    tr.plural("%lld Alben", i64::try_from(n).unwrap_or(i64::MAX), &[])
}

/// "41 Min." or "1 Std. 5 Min."; `None` for no length.
pub(crate) fn length_text(tr: &Translator, seconds: f64) -> Option<String> {
    let minutes = time_format::minutes(seconds);
    match minutes {
        0 => None,
        1..=59 => Some(tr.t_args("%lld Min.", &[Arg::Int(i64::from(minutes))])),
        _ => Some(tr.t_args(
            "%lld Std. %lld Min.",
            &[
                Arg::Int(i64::from(minutes / 60)),
                Arg::Int(i64::from(minutes % 60)),
            ],
        )),
    }
}

/// "3 Songs \u{b7} 12 Min.": the parts that are known, joined.
pub(crate) fn facts_of(tr: &Translator, tracks: &[Track], stated_songs: Option<usize>) -> String {
    let songs = stated_songs.filter(|n| *n > 0).unwrap_or(tracks.len());
    let seconds: f64 = tracks.iter().filter_map(|t| t.duration_secs).sum();
    let mut parts = Vec::new();
    if songs > 0 {
        parts.push(songs_text(tr, songs));
    }
    if let Some(text) = length_text(tr, seconds) {
        parts.push(text);
    }
    parts.join(" \u{b7} ")
}

/// What an [`EntityRow`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityKind {
    /// A playlist.
    Playlist,
    /// An album.
    Album,
    /// An artist (the host draws the photo round).
    Artist,
    /// A song.
    Song,
}

/// One row of the library or of a search result: any of the four kinds, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityRow {
    /// Unique over the kinds (`album:a1`): what the host keeps as the row's identity.
    pub key: String,
    /// What it is.
    pub kind: EntityKind,
    /// The server's id (what the screen opens or plays).
    pub id: String,
    /// The first line.
    pub title: String,
    /// The second line: artists, number of songs or albums.
    pub line: Option<String>,
    /// The cover or photo; `None` without one.
    pub images: Option<ImageUrls>,
    /// The key of the cover tint.
    pub tint_key: Option<String>,
    /// The heart of a song row; `false` on the other kinds.
    pub favourite: bool,
    /// For an album: how many tracks it has, if the server says (one track: a single the host
    /// plays on a tap); `None` on the other kinds.
    pub track_count: Option<u32>,
    /// For a song: the album it is on, if the server says; `None` on the other kinds.
    pub album_id: Option<String>,
    /// For a song: its (first) artist, if the server says; `None` on the other kinds.
    pub artist_id: Option<String>,
    /// The album, playlist or song is on this device whole (the small filled mark).
    pub downloaded: bool,
    /// For a song: every artist of `line`, in its order; one with an id opens its page. Empty on
    /// the other kinds.
    pub artists: Vec<ArtistRef>,
    /// Where the download of the song, album or playlist stands (the ring of a running one moves in
    /// steps of a twentieth); `NotLoaded` where the page does not know.
    pub download: DownloadState,
    /// For a song: it is the one the player holds.
    pub playing: bool,
    /// How long the album, playlist or song runs, in seconds, if known; `None` for an artist.
    pub duration_secs: Option<f64>,
    /// `duration_secs` as a song row writes it: "4:07".
    pub duration: Option<String>,
    /// For a song: the title of its album; `None` when nobody says one and on the other kinds.
    pub album: Option<String>,
}

/// **What stands at a row besides the server's answer**: the download and the running song, for the
/// pages with [`EntityRow`]s.
pub(crate) struct Marks {
    downloads: Arc<DownloadSnapshot>,
    playing: Option<String>,
}

impl Marks {
    pub(crate) fn of<T: HttpTransport + 'static>(core: &MusicCore<T>) -> Self {
        Self {
            downloads: core.downloads(),
            playing: core.playing(),
        }
    }

    fn download(&self, row: &EntityRow, on_device: bool) -> DownloadState {
        let state = match row.kind {
            EntityKind::Song => self.downloads.song(&row.id),
            // The key of a row is the key of its collection.
            EntityKind::Album | EntityKind::Playlist => self.downloads.collection(&row.key),
            EntityKind::Artist => DownloadState::NotLoaded,
        };
        if on_device && state == DownloadState::NotLoaded {
            DownloadState::Loaded
        } else {
            state
        }
    }

    fn playing(&self, row: &EntityRow) -> bool {
        row.kind == EntityKind::Song && self.playing.as_deref() == Some(row.id.as_str())
    }

    /// Whether the row already shows this.
    pub(crate) fn stand_at(&self, row: &EntityRow, on_device: bool) -> bool {
        row.download == self.download(row, on_device) && row.playing == self.playing(row)
    }

    /// Puts them at the row; `on_device`: the page knows from elsewhere that it is there whole.
    pub(crate) fn put(&self, row: &mut EntityRow, on_device: bool) {
        row.download = self.download(row, on_device);
        row.playing = self.playing(row);
        row.downloaded = on_device || row.download == DownloadState::Loaded;
    }

    /// Changes when something became whole or went from the device, not with every packet.
    pub(crate) fn loaded(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        for (id, state) in &self.downloads.songs {
            if *state == SongState::Loaded {
                id.hash(&mut hasher);
            }
        }
        for (key, state) in &self.downloads.collections {
            (key, *state == CollectionState::Loaded).hash(&mut hasher);
        }
        hasher.finish()
    }
}

/// The row of a library entry.
pub(crate) fn entity_row(
    source: &dyn MusicSource,
    tr: &Translator,
    locale: &str,
    entry: &LibraryEntry,
) -> EntityRow {
    let image = |i: Option<&ImageRef>| i.map(|i| ImageUrls::of(source, i));
    let tint = |i: Option<&ImageRef>| i.and_then(|i| tint_key(source, i));
    let (kind, id, title, line, img, favourite) = match entry {
        LibraryEntry::Playlist(p) => (
            EntityKind::Playlist,
            &p.id,
            &p.name,
            p.track_count.map(|n| songs_text(tr, n as usize)),
            p.image.as_ref(),
            false,
        ),
        LibraryEntry::Album(a) => (
            EntityKind::Album,
            &a.id,
            &a.title,
            artist_names::line(&a.artist_names(), locale),
            a.image.as_ref(),
            false,
        ),
        LibraryEntry::Artist(k) => (
            EntityKind::Artist,
            &k.id,
            &k.name,
            k.album_count
                .filter(|n| *n > 0)
                .map(|n| albums_text(tr, n as usize)),
            k.image.as_ref(),
            false,
        ),
        LibraryEntry::Track(t) => (
            EntityKind::Song,
            &t.id,
            &t.title,
            artist_names::line(&t.artist_names(), locale),
            t.image.as_ref(),
            t.favourite,
        ),
    };
    let duration_secs = match entry {
        LibraryEntry::Album(a) => a.duration_secs,
        LibraryEntry::Playlist(p) => p.duration_secs,
        LibraryEntry::Track(t) => t.duration_secs,
        LibraryEntry::Artist(_) => None,
    }
    .filter(|s| *s > 0.0);
    EntityRow {
        key: entry.key(),
        kind,
        id: id.clone(),
        title: title.clone(),
        line,
        images: image(img),
        tint_key: tint(img),
        favourite,
        track_count: match entry {
            LibraryEntry::Album(a) => a.track_count,
            _ => None,
        },
        album_id: match entry {
            LibraryEntry::Track(t) => t.album_id.clone(),
            _ => None,
        },
        artist_id: match entry {
            LibraryEntry::Track(t) => t.artist_id.clone(),
            _ => None,
        },
        downloaded: false,
        artists: match entry {
            LibraryEntry::Track(t) => t.artist_links(),
            _ => Vec::new(),
        },
        download: DownloadState::NotLoaded,
        playing: false,
        duration_secs,
        duration: duration_secs.map(time_format::duration),
        album: match entry {
            LibraryEntry::Track(t) => album_title(t),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftly_music::model::{Artist, SourceKind};
    use swiftly_music::{AccountKey, MockSource};

    fn source() -> MockSource {
        MockSource::new(
            SourceKind::Jellyfin,
            AccountKey::new("https://music.example.org", "anna"),
            "anna",
        )
    }

    fn album(id: &str, track_count: Option<u32>) -> Album {
        Album {
            track_count,
            ..Album::new(id, format!("Album {id}"))
        }
    }

    #[test]
    fn an_album_card_carries_the_track_count() {
        let source = source();
        let card = |a: &Album| album_card(&source, "de", a, false);
        assert_eq!(card(&album("s", Some(1))).track_count, Some(1));
        assert_eq!(card(&album("l", Some(12))).track_count, Some(12));
        assert_eq!(card(&album("u", None)).track_count, None);
    }

    #[test]
    fn a_song_or_album_that_comes_twice_has_two_row_keys() {
        let source = source();
        let song = |id: &str| Track::new(id, "Song");
        let songs = [song("a"), song("b"), song("a")];
        let rows = song_rows(&source, "de", &songs, None, &DownloadSnapshot::default());
        let keys: Vec<&str> = rows.iter().map(|r| r.row_key.as_str()).collect();
        assert_eq!(keys, ["a", "b", "a#2"]);
        assert_eq!(rows[2].id, "a", "the id stays the track's");
        let albums = [album("x", None), album("x", None)];
        let cards = album_cards(&source, "de", &albums, false);
        assert_eq!(
            (cards[0].row_key.as_str(), cards[1].row_key.as_str()),
            ("x", "x#2")
        );
    }

    #[test]
    fn only_an_album_row_carries_a_track_count() {
        let source = source();
        let tr = Translator::new(swiftly_l10n::Locale::parse("de"));
        let row = |e: LibraryEntry| entity_row(&source, &tr, "de", &e).track_count;
        assert_eq!(row(LibraryEntry::Album(album("s", Some(1)))), Some(1));
        assert_eq!(row(LibraryEntry::Album(album("u", None))), None);
        assert_eq!(
            row(LibraryEntry::Artist(Artist {
                album_count: Some(1),
                ..Artist::new("ar", "Anna")
            })),
            None
        );
        assert_eq!(row(LibraryEntry::Track(Track::new("t", "Song"))), None);
    }

    #[test]
    fn song_rows_and_song_entities_carry_album_and_artist_ids() {
        let source = source();
        let tr = Translator::new(swiftly_l10n::Locale::parse("de"));
        let track = Track {
            album_id: Some("al".into()),
            artist_id: Some("ar".into()),
            artists: vec!["Anna".into(), "Ben".into()],
            artist_refs: vec![ArtistRef::new("ar", "Anna"), ArtistRef::new("br", "Ben")],
            ..Track::new("t", "Song")
        };
        let rows = song_rows(
            &source,
            "de",
            std::slice::from_ref(&track),
            None,
            &DownloadSnapshot::default(),
        );
        assert_eq!(rows[0].download, DownloadState::NotLoaded);
        assert_eq!(rows[0].album_id.as_deref(), Some("al"));
        assert_eq!(rows[0].artist_id.as_deref(), Some("ar"));
        let both = [ArtistRef::new("ar", "Anna"), ArtistRef::new("br", "Ben")];
        assert_eq!(rows[0].artists, both);
        let row = entity_row(&source, &tr, "de", &LibraryEntry::Track(track));
        assert_eq!(row.album_id.as_deref(), Some("al"));
        assert_eq!(row.artist_id.as_deref(), Some("ar"));
        assert_eq!(row.artists, both);
        let album = entity_row(&source, &tr, "de", &LibraryEntry::Album(album("a", None)));
        assert_eq!((album.album_id, album.artist_id), (None, None));
    }

    #[test]
    fn a_song_row_carries_the_title_of_its_album() {
        let source = source();
        let row = |album: Option<&str>| {
            let track = Track {
                album: album.map(str::to_owned),
                ..Track::new("t", "Song")
            };
            song_rows(&source, "de", &[track], None, &DownloadSnapshot::default())
                .remove(0)
                .album
        };
        assert_eq!(row(Some("Alpha")).as_deref(), Some("Alpha"));
        assert_eq!(row(Some("  ")), None, "an empty title is none");
        assert_eq!(row(None), None);
    }

    #[test]
    fn a_row_says_how_long_it_runs() {
        let source = source();
        let tr = Translator::new(swiftly_l10n::Locale::parse("de"));
        let row = |e: LibraryEntry| entity_row(&source, &tr, "de", &e).duration_secs;
        let long = |secs: Option<f64>| {
            LibraryEntry::Album(Album {
                duration_secs: secs,
                ..album("a", None)
            })
        };
        assert_eq!(row(long(Some(1800.0))), Some(1800.0));
        assert_eq!(row(long(Some(0.0))), None, "no length is none");
        assert_eq!(row(long(None)), None);
        assert_eq!(row(LibraryEntry::Artist(Artist::new("ar", "Anna"))), None);
    }

    #[test]
    fn a_song_entity_writes_length_and_album_like_a_song_row() {
        let source = source();
        let tr = Translator::new(swiftly_l10n::Locale::parse("de"));
        let song = Track {
            album: Some("Alpha".into()),
            duration_secs: Some(247.0),
            ..Track::new("t", "Song")
        };
        let row = song_rows(
            &source,
            "de",
            std::slice::from_ref(&song),
            None,
            &DownloadSnapshot::default(),
        )
        .remove(0);
        let entity = |e: LibraryEntry| entity_row(&source, &tr, "de", &e);
        let same = entity(LibraryEntry::Track(song));
        assert_eq!(same.duration.as_deref(), Some("4:07"));
        assert_eq!((same.duration, same.album), (row.duration, row.album));
        let bare = entity(LibraryEntry::Track(Track::new("t", "Song")));
        assert_eq!((bare.duration, bare.album), (None, None));
        let long = entity(LibraryEntry::Album(Album {
            duration_secs: Some(247.0),
            ..album("a", None)
        }));
        assert_eq!(long.duration.as_deref(), Some("4:07"));
        assert_eq!(long.album, None, "the row is the album");
    }
}
