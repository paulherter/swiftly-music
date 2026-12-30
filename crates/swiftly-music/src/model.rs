//! The models both servers share (`Modelle.swift`).
//!
//! Jellyfin and Subsonic describe the same things differently; this is the one shape the screens
//! calculate with. What a server does not know stays empty (`None`, empty list), and the screen
//! leaves it out instead of showing "0" or "unknown".
//!
//! Everything is serde, because stored values (downloaded tracks, "recently heard") must be read
//! across versions: every field except the id has a default, so a missing key never throws the
//! whole file away. Durations are seconds, instants are [`UnixMillis`].

use serde::{Deserialize, Serialize};
use swiftly_queue::loudness::Loudness;

use crate::release_kind::release_kind;

/// Milliseconds since 1970-01-01 UTC.
pub type UnixMillis = i64;

/// Which kind of server is behind an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    /// A Jellyfin server.
    Jellyfin,
    /// A Subsonic / OpenSubsonic server (Navidrome and others).
    Subsonic,
}

/// A picture on the server: for Jellyfin the item id with its `tag`, for Subsonic the `coverArt` id.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ImageRef {
    /// Item id or cover art id.
    pub id: String,
    /// Jellyfin's image tag (cache key), if known.
    #[serde(default)]
    pub tag: Option<String>,
    /// Jellyfin's wide backdrop instead of the cover.
    #[serde(default)]
    pub backdrop: bool,
}

impl ImageRef {
    /// A cover reference without tag.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            tag: None,
            backdrop: false,
        }
    }
}

/// One artist of a song or an album: the name shown and the page a tap opens.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ArtistRef {
    /// The name.
    #[serde(default)]
    pub name: String,
    /// The server's id; `None` when the server names this artist without one (no tap).
    #[serde(default)]
    pub id: Option<String>,
}

impl ArtistRef {
    /// An artist with a page.
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            id: Some(id.into()),
        }
    }
}

/// The format of a file as far as the server tells (`Tonformat`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AudioFormat {
    /// `flac`, `mp3`, `aac`, `alac`, `opus`, `vorbis`, `pcm_s16le` ...
    #[serde(default)]
    pub codec: Option<String>,
    /// File extension or container: `flac`, `mp3`, `m4a`, `ogg`, `wav` ...
    #[serde(default)]
    pub container: Option<String>,
    /// kbit/s.
    #[serde(default)]
    pub bitrate_kbps: Option<u32>,
    /// Bits per sample.
    #[serde(default)]
    pub bit_depth: Option<u32>,
    /// Hz.
    #[serde(default)]
    pub sample_rate_hz: Option<u32>,
    /// Channel count.
    #[serde(default)]
    pub channels: Option<u32>,
    /// The media type as the server gives it (`audio/flac`).
    #[serde(default)]
    pub mime: Option<String>,
}

/// How an album was released, as far as the server knows (OpenSubsonic).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlbumKind {
    /// A full album.
    Album,
    /// An EP.
    Ep,
    /// A single.
    Single,
    /// A live recording.
    Live,
    /// A compilation ("Various Artists").
    Compilation,
}

/// An album.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Album {
    /// The server's id.
    pub id: String,
    /// Title.
    #[serde(default)]
    pub title: String,
    /// The line under the title: all artists when there are several.
    #[serde(default)]
    pub artist: Option<String>,
    /// The artists one by one, as the server names them (see [`crate::artist_names`]).
    #[serde(default)]
    pub artists: Vec<String>,
    /// The artists the server gives with an id; read them through `artist_links`. Empty on servers
    /// that name one artist only, and on values stored before this field existed.
    #[serde(default)]
    pub artist_refs: Vec<ArtistRef>,
    /// The (first) artist's id.
    #[serde(default)]
    pub artist_id: Option<String>,
    /// Release year.
    #[serde(default)]
    pub year: Option<i32>,
    /// The full release day as the server says it, `YYYY-MM-DD`.
    #[serde(default)]
    pub release_date: Option<String>,
    /// The record label (Jellyfin: the first studio), if the server names one.
    #[serde(default)]
    pub label: Option<String>,
    /// Genres, one entry each (a server's "Rock, Pop" is taken apart).
    #[serde(default, deserialize_with = "crate::genre_split::read_split")]
    pub genres: Vec<String>,
    /// Number of tracks.
    #[serde(default)]
    pub track_count: Option<u32>,
    /// Seconds.
    #[serde(default)]
    pub duration_secs: Option<f64>,
    /// Cover.
    #[serde(default)]
    pub image: Option<ImageRef>,
    /// Marked as favourite.
    #[serde(default)]
    pub favourite: bool,
    /// How often heard, by the server's own count.
    #[serde(default)]
    pub play_count: Option<u32>,
    /// When last played from.
    #[serde(default)]
    pub last_played: Option<UnixMillis>,
    /// When added to the library.
    #[serde(default)]
    pub added: Option<UnixMillis>,
    /// Album, EP, single ... when the server says.
    #[serde(default)]
    pub kind: Option<AlbumKind>,
}

impl Album {
    /// An album with only id and title.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            ..Self::default()
        }
    }
}

/// An artist.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Artist {
    /// The server's id.
    pub id: String,
    /// Name.
    #[serde(default)]
    pub name: String,
    /// Portrait.
    #[serde(default)]
    pub image: Option<ImageRef>,
    /// A wide photo for the head of the artist page, if there is one.
    #[serde(default)]
    pub hero_image: Option<ImageRef>,
    /// Number of albums.
    #[serde(default)]
    pub album_count: Option<u32>,
    /// Marked as favourite.
    #[serde(default)]
    pub favourite: bool,
}

impl Artist {
    /// An artist with only id and name.
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            ..Self::default()
        }
    }
}

/// A track (`Lied`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// The server's id.
    pub id: String,
    /// Title.
    #[serde(default)]
    pub title: String,
    /// The artist line.
    #[serde(default)]
    pub artist: Option<String>,
    /// The artists one by one, as the server names them.
    #[serde(default)]
    pub artists: Vec<String>,
    /// The artists the server gives with an id; read them through `artist_links`. Empty on servers
    /// that name one artist only, and on values stored before this field existed.
    #[serde(default)]
    pub artist_refs: Vec<ArtistRef>,
    /// The (first) artist's id.
    #[serde(default)]
    pub artist_id: Option<String>,
    /// Album title.
    #[serde(default)]
    pub album: Option<String>,
    /// Album id.
    #[serde(default)]
    pub album_id: Option<String>,
    /// Track number on its disc.
    #[serde(default)]
    pub track_number: Option<u32>,
    /// Disc number.
    #[serde(default)]
    pub disc_number: Option<u32>,
    /// Seconds.
    #[serde(default)]
    pub duration_secs: Option<f64>,
    /// Cover.
    #[serde(default)]
    pub image: Option<ImageRef>,
    /// Marked as favourite.
    #[serde(default)]
    pub favourite: bool,
    /// How often heard.
    #[serde(default)]
    pub play_count: Option<u32>,
    /// The file's format.
    #[serde(default)]
    pub format: Option<AudioFormat>,
    /// Jellyfin's `MediaSourceId`.
    #[serde(default)]
    pub source_id: Option<String>,
    /// Bytes, for downloading.
    #[serde(default)]
    pub size_bytes: Option<u64>,
    /// A part of an audiobook: remembers the place, does not count as a track.
    #[serde(default)]
    pub is_audiobook_part: bool,
    /// Where an audiobook part continues, seconds.
    #[serde(default)]
    pub resume_secs: Option<f64>,
    /// Whether the server knows lyrics: `None` when it does not say.
    #[serde(default)]
    pub has_lyrics: Option<bool>,
    /// Genre as the server names it, unsplit: the server is asked with it. To show it, take it apart
    /// with [`split_genres`](crate::genre_split::split_genres).
    #[serde(default)]
    pub genre: Option<String>,
    /// Year.
    #[serde(default)]
    pub year: Option<i32>,
    /// ReplayGain / normalisation gain, in dB (`Lautheit`). Without a value the track stays as it is.
    #[serde(default, with = "loudness_serde")]
    pub gains: Option<Loudness>,
}

impl Track {
    /// A track with only id and title.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            ..Self::default()
        }
    }
}

/// The id of one entry in a playlist: for Jellyfin the `PlaylistItemId` (not the track id: the same
/// track may stand twice), for Subsonic the position.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PlaylistEntryId(pub String);

/// A playlist.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    /// The server's id.
    pub id: String,
    /// Name.
    #[serde(default)]
    pub name: String,
    /// Number of tracks.
    #[serde(default)]
    pub track_count: Option<u32>,
    /// Seconds.
    #[serde(default)]
    pub duration_secs: Option<f64>,
    /// Cover.
    #[serde(default)]
    pub image: Option<ImageRef>,
    /// When last changed.
    #[serde(default)]
    pub changed: Option<UnixMillis>,
    /// Marked as favourite.
    #[serde(default)]
    pub favourite: bool,
    /// Whose it is, if the server says (Subsonic `owner`).
    #[serde(default)]
    pub owner: Option<String>,
}

impl Playlist {
    /// A playlist with only id and name.
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            ..Self::default()
        }
    }
}

/// A genre of the library.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Genre {
    /// Name, also the key (servers have no genre ids).
    pub name: String,
    /// Number of albums.
    #[serde(default)]
    pub album_count: Option<u32>,
    /// Number of tracks.
    #[serde(default)]
    pub track_count: Option<u32>,
    /// A picture, if the server has one.
    #[serde(default)]
    pub image: Option<ImageRef>,
    /// Every spelling the server uses for this genre (merged duplicates); empty means just `name`.
    /// Ask the server with all of them ([`Genre::spellings`]).
    #[serde(default)]
    pub variants: Vec<String>,
}

impl Genre {
    /// All server spellings of this genre, at least `name`.
    pub fn spellings(&self) -> Vec<String> {
        if self.variants.is_empty() {
            vec![self.name.clone()]
        } else {
            self.variants.clone()
        }
    }
}

/// An audiobook: a collection of parts one hears in order. Jellyfin only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Audiobook {
    /// The server's id.
    pub id: String,
    /// Title.
    #[serde(default)]
    pub title: String,
    /// Author.
    #[serde(default)]
    pub author: Option<String>,
    /// Cover.
    #[serde(default)]
    pub image: Option<ImageRef>,
    /// Seconds, all parts together.
    #[serde(default)]
    pub duration_secs: Option<f64>,
    /// Year.
    #[serde(default)]
    pub year: Option<i32>,
    /// Number of parts.
    #[serde(default)]
    pub part_count: Option<u32>,
    /// Seconds heard in all: the parts played to the end plus the saved place of the others.
    /// `None` when nothing was heard.
    #[serde(default)]
    pub progress_secs: Option<f64>,
    /// Every part played to the end.
    #[serde(default)]
    pub finished: bool,
    /// Index of the part "Weiterhören" resumes in (the first one with a saved place); `None`
    /// when no part has one.
    #[serde(default)]
    pub resume_part: Option<u32>,
}

/// The four kinds of collections one can play from, and that appear in "recently heard". Single
/// tracks are deliberately none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CollectionKind {
    /// An album.
    Album,
    /// An artist.
    Artist,
    /// A playlist.
    Playlist,
    /// An audiobook.
    Audiobook,
}

impl CollectionKind {
    /// The word in [`CollectionRef::key`].
    pub fn name(self) -> &'static str {
        match self {
            Self::Album => "album",
            Self::Artist => "artist",
            Self::Playlist => "playlist",
            Self::Audiobook => "audiobook",
        }
    }
}

/// A reference to a collection, small enough to store (`Sammlungsverweis`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CollectionRef {
    /// What it is.
    pub kind: CollectionKind,
    /// The server's id of the collection.
    pub id: String,
    /// Title.
    #[serde(default)]
    pub title: String,
    /// Picture.
    #[serde(default)]
    pub image: Option<ImageRef>,
    /// When last played from.
    #[serde(default)]
    pub time: Option<UnixMillis>,
    /// For albums: album, EP or single; "recently heard" leaves out what does not belong. Older
    /// entries have none.
    #[serde(default)]
    pub album_kind: Option<AlbumKind>,
    /// For albums: the names of its artists, for the line under the title. Older entries have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<String>,
}

impl CollectionRef {
    /// A reference with only kind, id and title.
    pub fn new(kind: CollectionKind, id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            kind,
            id: id.into(),
            title: title.into(),
            image: None,
            time: None,
            album_kind: None,
            artists: Vec::new(),
        }
    }

    /// Unique over the four kinds: `album:7`, `artist:7` are two collections.
    pub fn key(&self) -> String {
        format!("{}:{}", self.kind.name(), self.id)
    }

    /// An album; its kind comes from the release rule.
    pub fn from_album(album: &Album, time: Option<UnixMillis>) -> Self {
        Self {
            kind: CollectionKind::Album,
            id: album.id.clone(),
            title: album.title.clone(),
            image: album.image.clone(),
            time: time.or(album.last_played),
            album_kind: Some(release_kind(album, &[])),
            artists: album.artist_names(),
        }
    }

    /// An artist.
    pub fn from_artist(artist: &Artist, time: Option<UnixMillis>) -> Self {
        Self {
            image: artist.image.clone(),
            time,
            ..Self::new(
                CollectionKind::Artist,
                artist.id.clone(),
                artist.name.clone(),
            )
        }
    }

    /// A playlist.
    pub fn from_playlist(playlist: &Playlist, time: Option<UnixMillis>) -> Self {
        Self {
            image: playlist.image.clone(),
            time,
            ..Self::new(
                CollectionKind::Playlist,
                playlist.id.clone(),
                playlist.name.clone(),
            )
        }
    }

    /// An audiobook.
    pub fn from_audiobook(book: &Audiobook, time: Option<UnixMillis>) -> Self {
        Self {
            image: book.image.clone(),
            time,
            ..Self::new(
                CollectionKind::Audiobook,
                book.id.clone(),
                book.title.clone(),
            )
        }
    }
}

/// One page of a long list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page<T> {
    /// The entries of this page.
    pub items: Vec<T>,
    /// How many there are in all, when the server says.
    pub total: Option<usize>,
    /// Where the next page starts; `None` means this was the last.
    pub next_offset: Option<usize>,
}

impl<T> Page<T> {
    /// A page with an explicit continuation.
    pub fn new(items: Vec<T>, total: Option<usize>, next_offset: Option<usize>) -> Self {
        Self {
            items,
            total,
            next_offset,
        }
    }

    /// A page of `items` that were asked for from `start` with a page size of `requested`.
    pub fn window(items: Vec<T>, start: usize, requested: usize, total: Option<usize>) -> Self {
        let next_offset = next_page_start(start, items.len(), requested, total);
        Self {
            items,
            total,
            next_offset,
        }
    }

    /// A single page that holds everything.
    pub fn whole(items: Vec<T>) -> Self {
        let total = Some(items.len());
        Self {
            items,
            total,
            next_offset: None,
        }
    }
}

/// Where the next page starts: `None` when less came than asked for or the end is reached.
pub fn next_page_start(
    start: usize,
    received: usize,
    requested: usize,
    total: Option<usize>,
) -> Option<usize> {
    let next = start + received;
    match total {
        Some(total) => (next < total && received > 0).then_some(next),
        None => (received >= requested && received > 0).then_some(next),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_key_never_throws_the_value_away() {
        let album: Album = serde_json::from_str(r#"{"id":"a1","title":"Kupfer"}"#).expect("album");
        assert_eq!(album, Album::new("a1", "Kupfer"));
        assert!(!album.favourite && album.genres.is_empty() && album.image.is_none());
        let track: Track =
            serde_json::from_str(r#"{"id":"t","format":{"codec":"flac"}}"#).expect("track");
        assert_eq!(track.format.and_then(|f| f.codec).as_deref(), Some("flac"));
        // The id is the one thing that must be there.
        assert!(serde_json::from_str::<Track>(r#"{"title":"x"}"#).is_err());
    }

    #[test]
    fn values_survive_a_round_trip() {
        let track = Track {
            artists: vec!["A".into(), "B".into()],
            disc_number: Some(2),
            track_number: Some(7),
            format: Some(AudioFormat {
                codec: Some("flac".into()),
                bit_depth: Some(24),
                sample_rate_hz: Some(96_000),
                bitrate_kbps: Some(2_300),
                ..AudioFormat::default()
            }),
            gains: Some(Loudness {
                track: Some(-6.5),
                track_peak: Some(0.9),
                ..Loudness::default()
            }),
            ..Track::new("t1", "Song")
        };
        let back: Track =
            serde_json::from_str(&serde_json::to_string(&track).expect("encode")).expect("decode");
        assert_eq!(back, track);
        assert!(!back.gains.expect("gains").is_empty());
        assert!(Loudness::default().is_empty());
        // The stored field names did not change with the type.
        let stored = serde_json::to_value(&track).expect("value");
        assert_eq!(stored["gains"]["track_db"], -6.5);
        let kind: SourceKind = serde_json::from_str("\"subsonic\"").expect("kind");
        assert_eq!(kind, SourceKind::Subsonic);
    }

    #[test]
    fn collection_keys_tell_the_kinds_apart() {
        let artist = CollectionRef::from_artist(&Artist::new("7", "Lina"), Some(5));
        let album = CollectionRef::from_album(&Album::new("7", "Kupfer"), None);
        assert_eq!(artist.key(), "artist:7");
        assert_eq!(album.key(), "album:7");
        assert_eq!(album.album_kind, Some(AlbumKind::Album));
        assert_eq!(
            CollectionRef::from_playlist(&Playlist::new("p", "P"), None).key(),
            "playlist:p"
        );
        assert_eq!(
            CollectionRef::from_audiobook(&Audiobook::default(), None).kind,
            CollectionKind::Audiobook
        );
    }

    #[test]
    fn a_page_without_total_continues_while_it_is_full() {
        let full = Page::window(vec![1, 2], 0, 2, None);
        assert_eq!(full.next_offset, Some(2));
        let last = Page::window(vec![3], 2, 2, None);
        assert_eq!(last.next_offset, None);
        assert_eq!(Page::whole(vec![1, 2, 3]).total, Some(3));
    }
}

/// `swiftly-queue`'s [`Loudness`] has no serde of its own; stored tracks keep the field names the
/// music model always wrote (`track_db`, `album_db`, `track_peak`, `album_peak`).
mod loudness_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use swiftly_queue::loudness::Loudness;

    #[derive(Serialize, Deserialize)]
    struct Stored {
        #[serde(default)]
        track_db: Option<f64>,
        #[serde(default)]
        album_db: Option<f64>,
        #[serde(default)]
        track_peak: Option<f64>,
        #[serde(default)]
        album_peak: Option<f64>,
    }

    pub fn serialize<S: Serializer>(
        value: &Option<Loudness>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value
            .map(|l| Stored {
                track_db: l.track,
                album_db: l.album,
                track_peak: l.track_peak,
                album_peak: l.album_peak,
            })
            .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Loudness>, D::Error> {
        Ok(
            Option::<Stored>::deserialize(deserializer)?.map(|s| Loudness {
                track: s.track_db,
                album: s.album_db,
                track_peak: s.track_peak,
                album_peak: s.album_peak,
            }),
        )
    }
}
