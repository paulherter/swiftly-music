//! The answers of the Engine, as far as a music app reads them.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// The `product` an Engine answers with.
const ENGINE_PRODUCT: &str = "swiftly-engine";

/// A list whose unreadable entries are left out.
fn entries<'de, D: Deserializer<'de>, V: DeserializeOwned>(d: D) -> Result<Vec<V>, D::Error> {
    let list = Option::<Vec<Value>>::deserialize(d)?.unwrap_or_default();
    Ok(list
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

/// A value that is `None` when it is missing, `null` or of a shape this version does not know.
fn loose<'de, D: Deserializer<'de>, V: DeserializeOwned>(d: D) -> Result<Option<V>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    Ok(value.and_then(|v| serde_json::from_value(v).ok()))
}

/// `GET /system`, as far as music needs it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct EngineSystem {
    /// `"swiftly-engine"` on an Engine.
    #[serde(default)]
    pub product: Option<String>,
    /// What this Engine offers (`"music-api"`, `"music-requests"`, ...).
    #[serde(default)]
    pub features: Vec<String>,
}

impl EngineSystem {
    /// Is this answer an Engine's?
    pub fn is_engine(&self) -> bool {
        self.product.as_deref() == Some(ENGINE_PRODUCT)
    }

    /// Whether the Engine lists `feature`.
    pub fn has(&self, feature: &str) -> bool {
        self.features.iter().any(|f| f == feature)
    }
}

/// `GET /music/requests/rights`: what the account may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rights {
    /// May ask for music.
    pub request: bool,
    /// Its requests start without anybody's approval.
    pub auto_approve: bool,
    /// May approve and decline the requests of everybody.
    pub manage: bool,
    /// May see the requests of everybody.
    pub view: bool,
    /// How many requests it may make within [`Rights::quota_days`]; `None`: no limit.
    pub quota_albums: Option<u32>,
    /// The days the limit counts over.
    pub quota_days: u32,
}

impl Rights {
    /// Whether the pages for asking exist for this account.
    pub fn can_request(&self) -> bool {
        self.request || self.manage
    }
}

/// What a request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RequestKind {
    /// Everything of an artist.
    Artist,
    /// One release group.
    Album,
    /// One recording.
    Track,
}

/// Where a request stands on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RequestState {
    /// Waits for somebody's approval.
    Pending,
    /// Approved, not started yet.
    Approved,
    /// Being fetched.
    Processing,
    /// A part is in the library.
    PartiallyAvailable,
    /// In the library.
    Available,
    /// Refused.
    Declined,
    /// It did not work.
    Failed,
}

impl RequestState {
    /// The state of the wire text; `None` for one this version does not know.
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "pending" => Self::Pending,
            "approved" => Self::Approved,
            "processing" => Self::Processing,
            "partially_available" => Self::PartiallyAvailable,
            "available" => Self::Available,
            "declined" => Self::Declined,
            "failed" => Self::Failed,
            _ => return None,
        })
    }

    /// Whether the server may still move it on.
    pub fn is_open(self) -> bool {
        matches!(
            self,
            Self::Pending | Self::Approved | Self::Processing | Self::PartiallyAvailable
        )
    }
}

fn state<'de, D: Deserializer<'de>>(d: D) -> Result<Option<RequestState>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    Ok(value
        .as_ref()
        .and_then(Value::as_str)
        .and_then(RequestState::parse))
}

/// The request that covers a catalogue entry (`requested` of a hit).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RequestRef {
    /// The request's id.
    pub id: String,
    /// Where it stands; `None` for a state this version does not know.
    #[serde(default, deserialize_with = "state")]
    pub state: Option<RequestState>,
}

/// An artist of the catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistHit {
    /// MusicBrainz id of the artist.
    pub mbid: String,
    /// The name.
    pub name: String,
    /// What tells artists of the same name apart.
    #[serde(default)]
    pub disambiguation: Option<String>,
    /// Country code.
    #[serde(default)]
    pub country: Option<String>,
    /// The library holds something of the artist.
    #[serde(default)]
    pub in_library: bool,
    /// The request that covers the whole artist.
    #[serde(default, deserialize_with = "loose")]
    pub requested: Option<RequestRef>,
    /// The library's id of the artist (only on the artist's page).
    #[serde(default)]
    pub library_artist_id: Option<String>,
}

/// A release group of the catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumHit {
    /// MusicBrainz id of the release group.
    pub mbid: String,
    /// The title.
    pub title: String,
    /// The artist as the release names it.
    #[serde(default)]
    pub artist: Option<String>,
    /// MusicBrainz id of the first artist.
    #[serde(default)]
    pub artist_mbid: Option<String>,
    /// `Album`, `Single`, `EP`, ...
    #[serde(default)]
    pub primary_type: Option<String>,
    /// `Live`, `Compilation`, `Remix`, ...
    #[serde(default)]
    pub secondary_types: Vec<String>,
    /// The year.
    #[serde(default)]
    pub year: Option<i32>,
    /// The first release day (`YYYY`, `YYYY-MM` or `YYYY-MM-DD`); may lie ahead.
    #[serde(default)]
    pub release_date: Option<String>,
    /// The Engine's path of the cover.
    #[serde(default)]
    pub cover_url: Option<String>,
    /// The library holds it.
    #[serde(default)]
    pub in_library: bool,
    /// The request that covers it.
    #[serde(default, deserialize_with = "loose")]
    pub requested: Option<RequestRef>,
    /// The library's id of the album (only on the artist's and the album's page).
    #[serde(default)]
    pub library_album_id: Option<String>,
}

/// A recording of the catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackHit {
    /// MusicBrainz id of the recording.
    pub mbid: String,
    /// The title.
    pub title: String,
    /// The artist.
    #[serde(default)]
    pub artist: Option<String>,
    /// MusicBrainz id of the artist.
    #[serde(default)]
    pub artist_mbid: Option<String>,
    /// MusicBrainz id of the release group it is on.
    #[serde(default)]
    pub album_mbid: Option<String>,
    /// That release group's title.
    #[serde(default)]
    pub album_title: Option<String>,
    /// The length.
    #[serde(default)]
    pub duration_ms: Option<u64>,
    /// The Engine's path of the cover.
    #[serde(default)]
    pub cover_url: Option<String>,
    /// The library holds it.
    #[serde(default)]
    pub in_library: bool,
    /// The request that covers it.
    #[serde(default, deserialize_with = "loose")]
    pub requested: Option<RequestRef>,
}

/// `GET /music-requests/search`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct CatalogSearch {
    /// Artists.
    #[serde(default, deserialize_with = "entries")]
    pub artists: Vec<ArtistHit>,
    /// Release groups.
    #[serde(default, deserialize_with = "entries")]
    pub albums: Vec<AlbumHit>,
    /// Recordings (an older Engine sends none).
    #[serde(default, deserialize_with = "entries")]
    pub tracks: Vec<TrackHit>,
}

/// `GET /music-requests/artists/{mbid}`: the artist and the whole discography, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct ArtistDiscography {
    /// The artist.
    #[serde(default, deserialize_with = "loose")]
    pub artist: Option<ArtistHit>,
    /// The releases.
    #[serde(default, deserialize_with = "entries")]
    pub albums: Vec<AlbumHit>,
}

/// A song on an album's page.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumTrack {
    /// MusicBrainz id of the recording, if the catalogue has one.
    #[serde(default)]
    pub mbid: Option<String>,
    /// The disc, from 1.
    #[serde(default)]
    pub disc: Option<u32>,
    /// The place on the disc, from 1.
    #[serde(default)]
    pub number: Option<u32>,
    /// The title.
    pub title: String,
    /// The length.
    #[serde(default)]
    pub duration_ms: Option<u64>,
    /// The library holds it.
    #[serde(default)]
    pub in_library: bool,
    /// The request that covers it.
    #[serde(default, deserialize_with = "loose")]
    pub requested: Option<RequestRef>,
}

/// `GET /music-requests/albums/{mbid}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumPage {
    /// The release group.
    #[serde(default)]
    pub album: AlbumHit,
    /// Its songs.
    #[serde(default, deserialize_with = "entries")]
    pub tracks: Vec<AlbumTrack>,
    /// The library holds it.
    #[serde(default)]
    pub in_library: bool,
    /// The request for it, in full.
    #[serde(default, deserialize_with = "loose")]
    pub request: Option<MusicRequest>,
}

/// One entry of [`NewReleases`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewRelease {
    /// MusicBrainz id of the release group.
    pub mbid: String,
    /// The title.
    pub title: String,
    /// The artist.
    #[serde(default)]
    pub artist: Option<String>,
    /// `Album`, `Single` or `EP`.
    #[serde(default)]
    pub primary_type: Option<String>,
    /// `YYYY-MM-DD`.
    #[serde(default)]
    pub released_on: Option<String>,
    /// The Engine's path of the cover.
    #[serde(default)]
    pub cover_url: Option<String>,
}

/// `GET /music/discover/new-releases`: what the library's artists put out lately and the library lacks.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewReleases {
    /// The catalogue can be asked at all.
    #[serde(default)]
    pub available: bool,
    /// The releases.
    #[serde(default, deserialize_with = "entries")]
    pub items: Vec<NewRelease>,
    /// The catalogue is slow: ask again after this many seconds.
    #[serde(default)]
    pub retry_after_secs: Option<u64>,
}

/// A request as the server keeps it. Only the id is certain; an answer without one is no request.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicRequest {
    /// The id.
    pub id: String,
    /// What it asks for; `None` for a kind this version does not know.
    #[serde(default, deserialize_with = "loose")]
    pub kind: Option<RequestKind>,
    /// MusicBrainz id of the thing.
    #[serde(default)]
    pub mbid: String,
    /// The title (of an artist: the name).
    #[serde(default)]
    pub title: String,
    /// The artist.
    #[serde(default)]
    pub artist: Option<String>,
    /// Where it stands; `None` for a state this version does not know.
    #[serde(default, deserialize_with = "state")]
    pub state: Option<RequestState>,
    /// Who asked.
    #[serde(default)]
    pub user_id: Option<String>,
    /// The name of who asked. Only accounts that may approve are told, and only by a newer Engine;
    /// missing for a deleted account. Only [`MusicRequest::person`] is meant to be shown.
    #[serde(default, deserialize_with = "loose")]
    pub user_name: Option<String>,
    /// The server's note. Only [`MusicRequest::reason`] is meant to be shown.
    #[serde(default)]
    pub error: Option<String>,
    /// When it was made, in milliseconds since 1970.
    #[serde(default)]
    pub created_at: Option<i64>,
    /// How far it is loaded, 0 to 100; missing where the server cannot tell. Only
    /// [`MusicRequest::progress`] is meant to be shown.
    #[serde(default, deserialize_with = "loose")]
    pub percent: Option<u8>,
    /// Why it does not get on, as a fixed code.
    #[serde(default, deserialize_with = "loose")]
    pub error_code: Option<ErrorCode>,
}

/// The reasons this version has words for; an unknown code is no code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Every connected service was searched and none has it.
    NobodyHasIt,
    /// The server fetches whole albums only (songs).
    NoSingleSongs,
}

impl MusicRequest {
    /// Who asked, by name, where the server says.
    pub fn person(&self) -> Option<&str> {
        self.user_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
    }

    /// Why it failed, or why it still waits while the server goes on searching.
    pub fn code(&self) -> Option<ErrorCode> {
        self.error_code.filter(|_| {
            matches!(
                self.state,
                Some(RequestState::Processing | RequestState::Failed)
            )
        })
    }

    /// How far it is loaded (0 to 100), while it is being loaded and the server can tell.
    pub fn progress(&self) -> Option<u8> {
        self.percent
            .filter(|p| *p <= 100 && self.state == Some(RequestState::Processing))
    }

    /// Why it was declined or failed. In every other state the server's note is a hint for the log.
    pub fn reason(&self) -> Option<&str> {
        match self.state {
            Some(RequestState::Declined | RequestState::Failed) => self
                .error
                .as_deref()
                .map(str::trim)
                .filter(|e| !e.is_empty()),
            _ => None,
        }
    }
}

/// `GET /music/requests`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub(crate) struct RequestList {
    #[serde(default, deserialize_with = "entries")]
    pub(crate) requests: Vec<MusicRequest>,
}

/// Where a biography comes from.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct OverviewSource {
    /// The source's name.
    pub name: String,
    /// The article.
    pub url: String,
    /// The licence.
    pub license: String,
}

/// Who made a picture.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PictureCredit {
    /// The author, if named.
    #[serde(default)]
    pub author: Option<String>,
    /// The licence.
    pub license: String,
    /// The picture's page at its source.
    pub source_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
struct Card {
    #[serde(default)]
    mbid: Option<String>,
    #[serde(default, deserialize_with = "loose")]
    cover: Option<Cover>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cover {
    item_id: String,
    #[serde(default)]
    tag: String,
}

/// `GET /music/artists/{id}`: what the Engine knows of an artist the library holds, beyond the plain
/// music server: the MusicBrainz id, and the picture and biography it filled in from open sources.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryArtist {
    #[serde(default, deserialize_with = "loose")]
    artist: Option<Card>,
    /// The biography (may hold HTML).
    #[serde(default)]
    pub overview: Option<String>,
    /// Where it comes from.
    #[serde(default, deserialize_with = "loose")]
    pub overview_source: Option<OverviewSource>,
    /// Who made the picture.
    #[serde(default, deserialize_with = "loose")]
    pub picture_credit: Option<PictureCredit>,
}

impl LibraryArtist {
    /// MusicBrainz id of the artist.
    pub fn mbid(&self) -> Option<&str> {
        self.artist
            .as_ref()?
            .mbid
            .as_deref()
            .filter(|m| !m.is_empty())
    }

    /// The item id and the tag of the picture (the tag may be empty).
    pub fn picture(&self) -> Option<(&str, &str)> {
        let cover = self.artist.as_ref()?.cover.as_ref()?;
        Some((&cover.item_id, &cover.tag))
    }
}
