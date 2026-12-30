//! The answers of the Subsonic interface as values (`Modelle.swift`).
//!
//! Field names follow the specification (subsonic.org, API 1.16.1) and the OpenSubsonic
//! additions, in snake_case. Everything except the id is optional: no server fills everything,
//! and what is missing must not break the answer (see `lenient`). Each model implements
//! `serde::Deserialize` for the **wire format** by reading leniently; there is no `Serialize`,
//! because a derived one would write other names than the ones read.
#![allow(missing_docs)]

use serde::Deserialize;
use serde_json::Value;

use crate::lenient::{Fields, FromJson};
use crate::time::Timestamp;

macro_rules! lenient_deserialize {
    ($($model:ty),* $(,)?) => {$(
        impl<'de> Deserialize<'de> for $model {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = Value::deserialize(deserializer)?;
                <$model as FromJson>::from_json(&value).ok_or_else(|| {
                    serde::de::Error::custom(concat!("not a valid ", stringify!($model)))
                })
            }
        }
    )*};
}

/// An id with a name: a music folder, or an artist inside an album or song.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct NamedRef {
    pub id: String,
    pub name: String,
}

/// `getMusicFolders` entry: the server's libraries.
pub type MusicFolder = NamedRef;

impl FromJson for NamedRef {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            id: f.id()?,
            name: f.text("name").unwrap_or_default(),
        })
    }
}

/// `ArtistID3`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub cover_art: Option<String>,
    pub album_count: Option<i64>,
    pub starred: Option<Timestamp>,
    pub artist_image_url: Option<String>,
    pub sort_name: Option<String>,
}

impl FromJson for Artist {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            id: f.id()?,
            name: f.text("name").unwrap_or_default(),
            cover_art: f.non_empty("coverArt"),
            album_count: f.int("albumCount"),
            starred: f.time("starred"),
            artist_image_url: f.non_empty("artistImageUrl"),
            sort_name: f.text("sortName"),
        })
    }
}

/// `AlbumID3`, and with `songs` filled also `AlbumWithSongsID3`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub artist: Option<String>,
    pub artist_id: Option<String>,
    /// OpenSubsonic.
    pub display_artist: Option<String>,
    pub artists: Vec<NamedRef>,
    pub cover_art: Option<String>,
    pub song_count: Option<i64>,
    /// Seconds.
    pub duration: Option<i64>,
    pub play_count: Option<i64>,
    pub created: Option<Timestamp>,
    pub starred: Option<Timestamp>,
    /// When last played (OpenSubsonic).
    pub played: Option<Timestamp>,
    pub year: Option<i64>,
    pub genre: Option<String>,
    pub genres: Vec<String>,
    pub is_compilation: Option<bool>,
    pub sort_name: Option<String>,
    /// OpenSubsonic: `album`, `ep`, `single`, `live` … as the server writes them.
    pub release_types: Vec<String>,
    /// Only filled by `getAlbum`.
    pub songs: Vec<Song>,
}

impl FromJson for Album {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            id: f.id()?,
            // `name` with ID3, `title` in the old folder view.
            name: f
                .text("name")
                .or_else(|| f.text("title"))
                .or_else(|| f.text("album"))
                .unwrap_or_default(),
            artist: f.text("artist"),
            artist_id: f.text("artistId"),
            display_artist: f.text("displayArtist"),
            artists: f.list("artists"),
            cover_art: f.non_empty("coverArt"),
            song_count: f.int("songCount"),
            duration: f.int("duration"),
            play_count: f.int("playCount"),
            created: f.time("created"),
            starred: f.time("starred"),
            played: f.time("played"),
            year: f.positive("year"),
            genre: f.non_empty("genre"),
            genres: f.names("genres"),
            is_compilation: f.bool("isCompilation"),
            sort_name: f.text("sortName"),
            release_types: f
                .list::<String>("releaseTypes")
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect(),
            songs: f.list("song"),
        })
    }
}

impl Album {
    /// The name under the title: OpenSubsonic's `displayArtist`, else `artist`, else the joined
    /// `artists`.
    pub fn artist_line(&self) -> Option<String> {
        artist_line(&self.display_artist, &self.artist, &self.artists)
    }

    /// All genres, the old single field included.
    pub fn all_genres(&self) -> Vec<String> {
        if !self.genres.is_empty() {
            return self.genres.clone();
        }
        self.genre.iter().cloned().collect()
    }
}

fn artist_line(
    display: &Option<String>,
    artist: &Option<String>,
    artists: &[NamedRef],
) -> Option<String> {
    if let Some(d) = display.as_ref().filter(|d| !d.is_empty()) {
        return Some(d.clone());
    }
    if let Some(a) = artist.as_ref().filter(|a| !a.is_empty()) {
        return Some(a.clone());
    }
    if artists.is_empty() {
        None
    } else {
        Some(
            artists
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        )
    }
}

/// OpenSubsonic `ReplayGain`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReplayGain {
    pub track_gain: Option<f64>,
    pub album_gain: Option<f64>,
    pub track_peak: Option<f64>,
    pub album_peak: Option<f64>,
    /// Gain to use when the track has no measured one (`fallbackGain`).
    pub fallback_gain: Option<f64>,
}

impl FromJson for ReplayGain {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            track_gain: f.float("trackGain"),
            album_gain: f.float("albumGain"),
            track_peak: f.float("trackPeak"),
            album_peak: f.float("albumPeak"),
            fallback_gain: f.float("fallbackGain"),
        })
    }
}

/// `Child`: a song (or an audiobook part, `kind == "audiobook"`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Song {
    pub id: String,
    pub parent: Option<String>,
    pub title: String,
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub artist: Option<String>,
    pub artist_id: Option<String>,
    pub display_artist: Option<String>,
    pub artists: Vec<NamedRef>,
    pub display_album_artist: Option<String>,
    pub album_artists: Vec<NamedRef>,
    pub track: Option<i64>,
    pub disc_number: Option<i64>,
    pub year: Option<i64>,
    pub genre: Option<String>,
    pub cover_art: Option<String>,
    /// Bytes.
    pub size: Option<i64>,
    pub content_type: Option<String>,
    pub suffix: Option<String>,
    pub transcoded_content_type: Option<String>,
    pub transcoded_suffix: Option<String>,
    /// Seconds.
    pub duration: Option<i64>,
    /// kbit/s.
    pub bit_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    /// Hz.
    pub sampling_rate: Option<i64>,
    pub channel_count: Option<i64>,
    pub play_count: Option<i64>,
    pub played: Option<Timestamp>,
    pub created: Option<Timestamp>,
    pub starred: Option<Timestamp>,
    /// The wire field `type`.
    pub kind: Option<String>,
    pub is_video: Option<bool>,
    pub replay_gain: Option<ReplayGain>,
}

impl FromJson for Song {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            id: f.id()?,
            parent: f.text("parent"),
            title: f
                .text("title")
                .or_else(|| f.text("name"))
                .unwrap_or_default(),
            album: f.text("album"),
            album_id: f.text("albumId"),
            artist: f.text("artist"),
            artist_id: f.text("artistId"),
            display_artist: f.text("displayArtist"),
            artists: f.list("artists"),
            display_album_artist: f.text("displayAlbumArtist"),
            album_artists: f.list("albumArtists"),
            track: f.positive("track"),
            disc_number: f.positive("discNumber"),
            year: f.positive("year"),
            genre: f.non_empty("genre"),
            cover_art: f.non_empty("coverArt"),
            size: f.int("size"),
            content_type: f.text("contentType"),
            suffix: f.text("suffix"),
            transcoded_content_type: f.text("transcodedContentType"),
            transcoded_suffix: f.text("transcodedSuffix"),
            duration: f.int("duration"),
            bit_rate: f.positive("bitRate"),
            // Navidrome writes 0 when it does not know the depth (lossy formats have none):
            // 0 means "unknown", not "zero bit".
            bit_depth: f.positive("bitDepth"),
            sampling_rate: f.positive("samplingRate"),
            channel_count: f.positive("channelCount"),
            play_count: f.int("playCount"),
            played: f.time("played"),
            created: f.time("created"),
            starred: f.time("starred"),
            kind: f.text("type"),
            is_video: f.bool("isVideo"),
            replay_gain: f.one("replayGain"),
        })
    }
}

impl Song {
    /// The artist line: `displayArtist`, else `artist`, else the joined `artists`.
    pub fn artist_line(&self) -> Option<String> {
        artist_line(&self.display_artist, &self.artist, &self.artists)
    }
}

/// `ArtistWithAlbumsID3`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ArtistWithAlbums {
    pub artist: Artist,
    pub albums: Vec<Album>,
}

impl FromJson for ArtistWithAlbums {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            artist: Artist::from_json(value)?,
            albums: f.list("album"),
        })
    }
}

/// One letter group of `getArtists` / `getIndexes`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ArtistIndex {
    pub name: String,
    pub artists: Vec<Artist>,
}

impl FromJson for ArtistIndex {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            name: f.text("name").unwrap_or_default(),
            artists: f.list("artist"),
        })
    }
}

/// The `artists` answer: the groups by first letter.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ArtistsResponse {
    pub ignored_articles: Option<String>,
    pub index: Vec<ArtistIndex>,
}

impl FromJson for ArtistsResponse {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            ignored_articles: f.text("ignoredArticles"),
            index: f.list("index"),
        })
    }
}

impl ArtistsResponse {
    /// All artists in one list, without the grouping by first letter.
    pub fn into_artists(self) -> Vec<Artist> {
        self.index.into_iter().flat_map(|g| g.artists).collect()
    }
}

/// `Genre` of `getGenres`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Genre {
    /// The genre's name (the wire field `value`).
    pub name: String,
    pub song_count: Option<i64>,
    pub album_count: Option<i64>,
}

impl FromJson for Genre {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        let name = f
            .text("value")
            .or_else(|| f.text("name"))
            .filter(|n| !n.is_empty())?;
        Some(Self {
            name,
            song_count: f.int("songCount"),
            album_count: f.int("albumCount"),
        })
    }
}

/// `Playlist`, and with `songs` filled also `PlaylistWithSongs`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub comment: Option<String>,
    pub owner: Option<String>,
    pub is_public: Option<bool>,
    pub song_count: Option<i64>,
    /// Seconds.
    pub duration: Option<i64>,
    pub created: Option<Timestamp>,
    pub changed: Option<Timestamp>,
    pub cover_art: Option<String>,
    pub songs: Vec<Song>,
}

impl FromJson for Playlist {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            id: f.id()?,
            name: f.text("name").unwrap_or_default(),
            comment: f.text("comment"),
            owner: f.text("owner"),
            is_public: f.bool("public"),
            song_count: f.int("songCount"),
            duration: f.int("duration"),
            created: f.time("created"),
            changed: f.time("changed"),
            cover_art: f.non_empty("coverArt"),
            songs: f.list("entry"),
        })
    }
}

/// `searchResult3`, and the same shape for `starred2`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SearchResult {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub songs: Vec<Song>,
}

impl FromJson for SearchResult {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            artists: f.list("artist"),
            albums: f.list("album"),
            songs: f.list("song"),
        })
    }
}

/// One line of a lyric from `getLyricsBySongId`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct LyricLine {
    /// Milliseconds from the start of the song; `None` for unsynced text.
    pub start: Option<i64>,
    pub value: String,
}

impl FromJson for LyricLine {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            start: f.int("start"),
            value: f.text("value").unwrap_or_default(),
        })
    }
}

/// `structuredLyrics`: a lyric in one language (OpenSubsonic `songLyrics`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct StructuredLyrics {
    pub lang: Option<String>,
    pub synced: bool,
    /// Milliseconds by which all times shift. Positive means the text comes **earlier** (as the
    /// OpenSubsonic description says).
    pub offset: i64,
    pub display_artist: Option<String>,
    pub display_title: Option<String>,
    pub lines: Vec<LyricLine>,
}

impl FromJson for StructuredLyrics {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            lang: f.text("lang"),
            synced: f.bool("synced").unwrap_or(false),
            offset: f.int("offset").unwrap_or(0),
            display_artist: f.text("displayArtist"),
            display_title: f.text("displayTitle"),
            lines: f.list("line"),
        })
    }
}

/// `lyrics` of the legacy `getLyrics`: text only, without times.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct PlainLyrics {
    pub artist: Option<String>,
    pub title: Option<String>,
    pub value: String,
}

impl FromJson for PlainLyrics {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            artist: f.text("artist"),
            title: f.text("title"),
            value: f.text("value").unwrap_or_default(),
        })
    }
}

/// An OpenSubsonic extension, such as `songLyrics`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Extension {
    pub name: String,
    pub versions: Vec<i64>,
}

impl Extension {
    /// Structured lyrics (`getLyricsBySongId`).
    pub const SONG_LYRICS: &'static str = "songLyrics";
    /// Sign-in with `apiKey` instead of user and password.
    pub const API_KEY_AUTHENTICATION: &'static str = "apiKeyAuthentication";
    /// The values of a call may come as a form in the body instead of in the address.
    pub const FORM_POST: &'static str = "formPost";
}

impl FromJson for Extension {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            name: f.text("name").unwrap_or_default(),
            versions: f.list("versions"),
        })
    }
}

/// True if the list names this extension.
pub fn has_extension(extensions: &[Extension], name: &str) -> bool {
    extensions.iter().any(|e| e.name == name)
}

/// The queue the server keeps per account (`getPlayQueue` / `savePlayQueue`).
///
/// Subsonic has no channel from the server to the apps: nobody can pause or steer a playback on
/// another device. What exists is a stored queue per account: the songs, the current one, the
/// position, and which program stored it when. That lets one device go on where another stopped;
/// nothing more.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayQueue {
    pub songs: Vec<Song>,
    /// Id of the current song.
    pub current: Option<String>,
    /// Milliseconds into the current song.
    pub position: i64,
    pub username: Option<String>,
    pub changed: Option<Timestamp>,
    /// The program name (`c`) of whoever stored it: "Swiftly Music" for us, "Feishin" or
    /// "Symfonium" for others.
    pub changed_by: Option<String>,
}

impl FromJson for PlayQueue {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            songs: f.list("entry"),
            current: f.text("current"),
            position: f.int("position").unwrap_or(0),
            username: f.text("username"),
            changed: f.time("changed"),
            changed_by: f.text("changedBy"),
        })
    }
}

/// One entry of `getNowPlaying`: a song that somebody on the server plays right now.
///
/// Subsonic lists what each user plays on which client, so an account can see that another of its
/// own devices is playing; it cannot steer that device.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlayingEntry {
    pub song: Song,
    pub username: Option<String>,
    /// How long ago the server heard from that client (0 = just now).
    pub minutes_ago: i64,
    pub player_id: Option<String>,
    /// The client's own name for itself, such as "Feishin".
    pub player_name: Option<String>,
}

impl FromJson for NowPlayingEntry {
    fn from_json(value: &Value) -> Option<Self> {
        let f = Fields::new(value)?;
        Some(Self {
            song: Song::from_json(value)?,
            username: f.text("username"),
            minutes_ago: f.int("minutesAgo").unwrap_or(0).max(0),
            player_id: f.text("playerId"),
            player_name: f.text("playerName"),
        })
    }
}

/// What every answer says about the server.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ServerInfo {
    /// The version of the interface, such as `1.16.1`.
    pub version: Option<String>,
    /// The name of the implementation, such as `navidrome` (OpenSubsonic only).
    pub server_type: Option<String>,
    pub server_version: Option<String>,
    pub open_subsonic: bool,
}

impl ServerInfo {
    /// How the server calls itself: "Navidrome 0.64.0", else "Subsonic 1.16.1".
    pub fn display_name(&self) -> String {
        if let Some(kind) = self.server_type.as_deref().filter(|t| !t.is_empty()) {
            let mut chars = kind.chars();
            let name: String = chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default();
            if let Some(short) = self
                .server_version
                .as_deref()
                .and_then(|v| v.split(' ').find(|p| !p.is_empty()))
            {
                return format!("{name} {short}");
            }
            return name;
        }
        match &self.version {
            Some(v) => format!("Subsonic {v}"),
            None => "Subsonic".to_owned(),
        }
    }
}

lenient_deserialize!(
    NamedRef,
    Artist,
    Album,
    ReplayGain,
    Song,
    ArtistWithAlbums,
    ArtistIndex,
    ArtistsResponse,
    Genre,
    Playlist,
    SearchResult,
    LyricLine,
    StructuredLyrics,
    PlainLyrics,
    Extension,
    PlayQueue,
);
