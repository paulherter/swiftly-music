//! **One music server, whatever kind** (`Musikquelle.swift`).
//!
//! The screens know only the [`MusicSource`] trait. Jellyfin and Subsonic implement it in their own
//! adapters; what one cannot do it reports through [`Capabilities`] instead of an error.
//! The trait is object safe (`Arc<dyn MusicSource>`), its futures are `Send`.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use swiftly_jellyfin::{MusicSession, RemoteRequest};
use swiftly_net::ErrorKind;
use swiftly_queue::queue::Repeat;

use crate::ids::AccountKey;
use crate::lyrics::Lyrics;
use crate::model::{
    Album, Artist, Audiobook, Genre, ImageRef, Page, Playlist, PlaylistEntryId, SourceKind, Track,
    UnixMillis,
};

// ---------------------------------------------------------------- errors and login state

/// What went wrong with a call to a music server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MusicError {
    /// A transport or Jellyfin-side failure (`swiftly-net`).
    Net(ErrorKind),
    /// An HTTP status outside 2xx from a Subsonic server.
    Http {
        /// The status code.
        status: u16,
    },
    /// Subsonic's own error inside a `subsonic-response`: 40 wrong login, 44 invalid token,
    /// 70 not found, 50 forbidden ...
    Server {
        /// The Subsonic error code.
        code: i32,
        /// The server's message, if any.
        message: Option<String>,
    },
    /// The address answers, but is no Subsonic server.
    NotSubsonic,
    /// The answer could not be read.
    Decoding(String),
    /// The item does not exist (any more).
    NotFound,
    /// This server cannot do that (see [`Capabilities`]).
    Unsupported,
    /// No account is signed in.
    NotSignedIn,
}

impl MusicError {
    /// **The playlist on the server is no longer the one the change was made on** (someone else
    /// edited it meanwhile): nothing was written. Subsonic has no code for it; 409 is HTTP's.
    pub fn playlist_changed() -> Self {
        Self::Server {
            code: 409,
            message: None,
        }
    }

    /// Whether this is [`playlist_changed`](Self::playlist_changed): the list has to be read again.
    pub fn is_playlist_changed(&self) -> bool {
        *self == Self::playlist_changed()
    }
}

impl std::fmt::Display for MusicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Net(kind) => write!(f, "network: {kind:?}"),
            Self::Http { status } => write!(f, "http {status}"),
            Self::Server { code, message } => match message {
                Some(m) => write!(f, "server error {code}: {m}"),
                None => write!(f, "server error {code}"),
            },
            Self::NotSubsonic => f.write_str("not a Subsonic server"),
            Self::Decoding(text) => write!(f, "decoding: {text}"),
            Self::NotFound => f.write_str("not found"),
            Self::Unsupported => f.write_str("not supported by this server"),
            Self::NotSignedIn => f.write_str("not signed in"),
        }
    }
}

impl std::error::Error for MusicError {}

impl From<ErrorKind> for MusicError {
    fn from(kind: ErrorKind) -> Self {
        Self::Net(kind)
    }
}

/// **What the server says about the stored sign-in** (`Anmeldestand`). Only an explicit refusal
/// means "invalid"; a network error means "unknown". Signing someone out who listens to downloaded
/// music on a plane would be wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginStatus {
    /// The server accepts it.
    Valid,
    /// The server refused it: 401/403, Subsonic 40 or 44.
    Invalid,
    /// Not known (network, other status).
    Unknown,
}

impl LoginStatus {
    /// An HTTP status: only 401 and 403 refuse.
    pub fn from_status(status: u16) -> Self {
        match status {
            401 | 403 => Self::Invalid,
            200..=299 => Self::Valid,
            _ => Self::Unknown,
        }
    }

    /// An error while checking. Subsonic answers 40 (name or password) or 44 (token invalid);
    /// Jellyfin with the HTTP status.
    pub fn from_error(error: &MusicError) -> Self {
        match error {
            MusicError::Server { code: 40 | 44, .. } => Self::Invalid,
            MusicError::Http { status } => Self::from_status(*status),
            MusicError::Net(ErrorKind::Http { status, .. }) => Self::from_status(*status),
            _ => Self::Unknown,
        }
    }
}

/// What a request says without a network (`NSURLErrorNotConnectedToInternet`).
pub(crate) fn no_network() -> MusicError {
    MusicError::Net(swiftly_net::ErrorKind::Network { code: -1009 })
}

/// The first of these errors with which the server refused the sign-in.
pub(crate) fn refused_login<const N: usize>(
    errors: [Option<&MusicError>; N],
) -> Option<MusicError> {
    errors
        .into_iter()
        .flatten()
        .find(|e| LoginStatus::from_error(e) == LoginStatus::Invalid)
        .cloned()
}

// ---------------------------------------------------------------- requests

/// What albums are sorted by. The order of the cases is the order of the picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AlbumSort {
    /// Newest added first.
    New,
    /// By title.
    Name,
    /// By artist.
    Artist,
    /// By year.
    Year,
    /// Recently heard.
    RecentlyPlayed,
    /// Most heard.
    MostPlayed,
    /// Random.
    Random,
}

/// What tracks are sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrackSort {
    /// By title.
    Name,
    /// Newest first.
    New,
    /// Recently heard.
    RecentlyPlayed,
    /// Most heard.
    MostPlayed,
    /// Random.
    Random,
}

/// What playlists are sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlaylistSort {
    /// By name.
    Name,
    /// Recently changed first.
    Changed,
}

/// Artists exist only by name: Subsonic gives no other order, and a picker with one choice is no
/// picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArtistSort {
    /// By name.
    Name,
}

/// What the server narrows down. "Downloaded" is not among it: only the device knows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct ServerFilter {
    /// Only favourites.
    pub only_favourites: bool,
    /// Only what was never heard.
    pub only_unheard: bool,
}

/// A request for a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ListQuery<S> {
    /// The order.
    pub sort: S,
    /// The server-side filter.
    pub filter: ServerFilter,
    /// Where the page starts.
    pub offset: usize,
    /// How many entries.
    pub count: usize,
}

impl<S> ListQuery<S> {
    /// The first 100 entries in `sort` order, unfiltered.
    pub fn new(sort: S) -> Self {
        Self {
            sort,
            filter: ServerFilter::default(),
            offset: 0,
            count: 100,
        }
    }
}

// ---------------------------------------------------------------- answers

/// An album with its tracks.
#[derive(Debug, Clone, PartialEq)]
pub struct AlbumDetail {
    /// The album.
    pub album: Album,
    /// Its tracks in play order.
    pub tracks: Vec<Track>,
}

/// An artist page.
#[derive(Debug, Clone, PartialEq)]
pub struct ArtistDetail {
    /// The artist.
    pub artist: Artist,
    /// The albums.
    pub albums: Vec<Album>,
    /// Number of tracks, if known.
    pub track_count: Option<u32>,
    /// Genres, most frequent first.
    pub genres: Vec<String>,
    /// The biography as plain text (no HTML, no "Read more" link); `None` if the server has none.
    pub about: Option<String>,
}

/// Turns a server's biography (Jellyfin `Overview`, Subsonic `biography`) into plain text: tags
/// go (`<br>` and `</p>` become line breaks), the "Read more on Last.fm" link goes, common
/// entities are decoded. Empty after that: `None`.
pub fn plain_biography(raw: &str) -> Option<String> {
    let mut text = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(open) = rest.find('<') {
        text.push_str(&rest[..open]);
        let after = &rest[open..];
        let Some(close) = after.find('>') else {
            // A lone "<" is text.
            text.push_str(after);
            rest = "";
            break;
        };
        let tag = after[1..close].trim().to_ascii_lowercase();
        let name = tag.trim_start_matches('/');
        if name.starts_with("br")
            || (tag.starts_with('/') && (name.starts_with('p') || name.starts_with("div")))
        {
            text.push('\n');
        }
        rest = &after[close + 1..];
    }
    text.push_str(rest);
    let text = text
        .replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    // The trailing link text ("Read more on Last.fm").
    let mut out = text.trim().to_owned();
    if let Some(at) = out.rfind("Read more on Last.fm")
        && out[at..].trim_end_matches(['.', ' ', '\n']).len() == "Read more on Last.fm".len()
    {
        out.truncate(at);
    }
    let lines: Vec<&str> = out.lines().map(str::trim).collect();
    let joined = lines.join("\n");
    let mut result = String::new();
    let mut blank = 0;
    for line in joined.lines() {
        if line.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str(line);
    }
    let result = result.trim().to_owned();
    (!result.is_empty()).then_some(result)
}

/// A playlist with its tracks and their entry ids.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistDetail {
    /// The playlist.
    pub playlist: Playlist,
    /// The tracks in order.
    pub tracks: Vec<Track>,
    /// Per track the id **of the entry**: for Jellyfin the `PlaylistItemId` (not the track id: the
    /// same track may stand twice), for Subsonic the position.
    pub entry_ids: Vec<PlaylistEntryId>,
}

impl PlaylistDetail {
    /// A playlist whose entry ids are the positions (Subsonic).
    pub fn with_positions(playlist: Playlist, tracks: Vec<Track>) -> Self {
        let entry_ids = (0..tracks.len())
            .map(|i| PlaylistEntryId(i.to_string()))
            .collect();
        Self {
            playlist,
            tracks,
            entry_ids,
        }
    }
}

/// An audiobook with its parts.
#[derive(Debug, Clone, PartialEq)]
pub struct AudiobookDetail {
    /// The book.
    pub audiobook: Audiobook,
    /// Its parts in order.
    pub parts: Vec<Track>,
}

/// Search results.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchResults {
    /// Tracks.
    pub tracks: Vec<Track>,
    /// Albums.
    pub albums: Vec<Album>,
    /// Artists.
    pub artists: Vec<Artist>,
    /// Playlists.
    pub playlists: Vec<Playlist>,
}

impl SearchResults {
    /// Nothing found.
    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
            && self.albums.is_empty()
            && self.artists.is_empty()
            && self.playlists.is_empty()
    }
}

/// What an instant mix is built for.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)] // a short-lived request value, boxing would only add noise
pub enum MixTarget {
    /// An album.
    Album(Album),
    /// An artist.
    Artist {
        /// The artist's id.
        id: String,
        /// The artist's name.
        name: String,
    },
    /// A track.
    Track(Track),
    /// A playlist.
    Playlist(Playlist),
    /// A genre, by the server's own name.
    Genre(String),
}

/// What a favourite refers to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FavouriteTarget {
    /// A track id.
    Track(String),
    /// An album id.
    Album(String),
    /// An artist id.
    Artist(String),
    /// A playlist id.
    Playlist(String),
}

/// A library of the server (Jellyfin: libraries of kind music, Subsonic: music folders).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MusicLibrary {
    /// Id.
    pub id: String,
    /// Name.
    pub name: String,
}

/// What a server can do: the screens set their choices by it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capabilities {
    /// The album orders the server supports.
    pub album_sorts: Vec<AlbumSort>,
    /// The track orders the server supports.
    pub track_sorts: Vec<TrackSort>,
    /// Artists can be marked as favourite.
    pub artist_favourites: bool,
    /// Playlists can be marked as favourite.
    pub playlist_favourites: bool,
    /// The server keeps a saved play queue ([`MusicSource::server_queue`]).
    pub server_queue: bool,
}

// ---------------------------------------------------------------- playback

/// Whether the file plays as it lies on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayKind {
    /// The file plays as it is.
    Direct,
    /// The server converts, because the device cannot play the format.
    Transcoded,
}

/// Where the server converts to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Transcode {
    /// The target codec (`mp3`).
    pub codec: String,
    /// kbit/s.
    pub bitrate_kbps: u32,
}

/// **How a track gets to the device:** address, kind and what the codec plaque says about it.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayRoute {
    /// The stream address.
    pub address: String,
    /// The media type for engines that cannot tell from the address (Subsonic's `stream.view` has
    /// no file extension).
    pub mime: Option<String>,
    /// Direct or converted.
    pub kind: PlayKind,
    /// The format of the file on the server.
    pub format: Option<crate::model::AudioFormat>,
    /// When converting: the target.
    pub transcode: Option<Transcode>,
    /// Jellyfin's `PlaySessionId`; `None` for Subsonic.
    pub session: Option<String>,
}

/// What the player reports to the server.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackState {
    /// The track.
    pub track: Track,
    /// Seconds.
    pub position_secs: f64,
    /// Paused.
    pub paused: bool,
    /// Direct or converted.
    pub kind: PlayKind,
    /// Jellyfin's play session id.
    pub session: Option<String>,
    /// Shuffled.
    pub shuffled: bool,
    /// **The queue, so another device sees it** (Jellyfin's `NowPlayingQueue`): track ids.
    pub queue: Vec<String>,
    /// Where the current track stands in [`queue`](Self::queue).
    pub index: Option<usize>,
    /// Repeat mode.
    pub repeat: Repeat,
    /// 0..=100, what another device set with `SetVolume`.
    pub volume: u8,
    /// Muted.
    pub muted: bool,
}

impl PlaybackState {
    /// A state with default queue, repeat off and full volume.
    pub fn new(track: Track, position_secs: f64, paused: bool, kind: PlayKind) -> Self {
        Self {
            track,
            position_secs,
            paused,
            kind,
            session: None,
            shuffled: false,
            queue: Vec::new(),
            index: None,
            repeat: Repeat::Off,
            volume: 100,
            muted: false,
        }
    }
}

/// A play report (`Wiedergabemeldung`).
#[derive(Debug, Clone, PartialEq)]
pub enum PlayReport {
    /// The track really plays, not when it is queued.
    Started(PlaybackState),
    /// Every ten seconds and on every state change.
    Progress(PlaybackState),
    /// With the position **before** stopping.
    Stopped(PlaybackState),
    /// Half or four minutes are heard: once per play. `started` is when the track began.
    Heard {
        /// The track.
        track: Track,
        /// When it began.
        started: UnixMillis,
    },
}

/// **The queue on the server** (`getPlayQueue` / `savePlayQueue`).
///
/// Subsonic has no channel from the server to the apps: nobody can stop or steer playback on
/// another device. What exists is one saved queue per account: tracks, the current one, the
/// place, and which program saved it when.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerQueue {
    /// The tracks in order.
    pub tracks: Vec<Track>,
    /// The id of the current track.
    pub current: Option<String>,
    /// Milliseconds into the current track.
    pub position_ms: u64,
    /// The user.
    pub user: Option<String>,
    /// When it was saved.
    pub changed: Option<UnixMillis>,
    /// The program name that saved it.
    pub changed_by: Option<String>,
}

/// A song that one client of the account plays right now (Subsonic `getNowPlaying`). The server
/// lists it; nothing can steer that client, but its saved queue can be taken over.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    /// The song.
    pub track: Track,
    /// The user that plays it.
    pub user: Option<String>,
    /// The client's own name ("Feishin"), if it gave one.
    pub client: Option<String>,
    /// The client's id on the server, if it gave one.
    pub client_id: Option<String>,
    /// How many minutes ago the server last heard from it (0 = just now).
    pub minutes_ago: u32,
}

// ---------------------------------------------------------------- the trait

/// One music server of one account, whatever kind.
#[async_trait]
pub trait MusicSource: Send + Sync {
    /// Jellyfin or Subsonic.
    fn kind(&self) -> SourceKind;
    /// The account this source talks for.
    fn account(&self) -> AccountKey;
    /// The user's display name.
    fn user_name(&self) -> String;
    /// What the screens may offer.
    fn capabilities(&self) -> Capabilities;

    // Library
    /// Albums.
    async fn albums(&self, query: ListQuery<AlbumSort>) -> Result<Page<Album>, MusicError>;
    /// Artists.
    async fn artists(&self, query: ListQuery<ArtistSort>) -> Result<Page<Artist>, MusicError>;
    /// Playlists.
    async fn playlists(&self) -> Result<Vec<Playlist>, MusicError>;
    /// Tracks.
    async fn tracks(&self, query: ListQuery<TrackSort>) -> Result<Page<Track>, MusicError>;
    /// Genres of the library.
    async fn genres(&self) -> Result<Vec<Genre>, MusicError>;
    /// **How many albums and songs a genre has**, for its page when [`genres`](Self::genres) came
    /// without counts. Default: what the genre itself says.
    async fn genre_counts(&self, genre: &Genre) -> Result<(Option<u32>, Option<u32>), MusicError> {
        Ok((genre.album_count, genre.track_count))
    }
    /// Audiobooks (Jellyfin only; Subsonic returns an empty list).
    async fn audiobooks(&self) -> Result<Vec<Audiobook>, MusicError>;
    /// Whether the server has audiobooks: only then the fourth area exists.
    async fn has_audiobooks(&self) -> bool;

    // Pages
    /// An album with its tracks.
    async fn album(&self, id: &str) -> Result<AlbumDetail, MusicError>;
    /// An artist page.
    async fn artist(&self, id: &str) -> Result<ArtistDetail, MusicError>;
    /// The most heard tracks of an artist, by the server's own count.
    async fn top_tracks(&self, artist: &Artist, count: usize) -> Result<Vec<Track>, MusicError>;
    /// All tracks of an artist: the albums newest first, each in its order: for "Play" and
    /// "Shuffle" on the artist page.
    async fn all_tracks(&self, artist: &Artist) -> Result<Vec<Track>, MusicError>;
    /// A playlist with its tracks.
    async fn playlist(&self, id: &str) -> Result<PlaylistDetail, MusicError>;
    /// An audiobook with its parts.
    async fn audiobook(&self, id: &str) -> Result<AudiobookDetail, MusicError>;

    // Start page
    /// Recently added albums.
    async fn recently_added(&self, count: usize) -> Result<Vec<Album>, MusicError>;
    /// Albums played from lately, newest first.
    async fn recently_played(&self, count: usize) -> Result<Vec<Album>, MusicError>;
    /// The albums of the songs heard lately, newest first, **even if only one song of the album
    /// was heard** (the start grid: listening inside a playlist must still bring albums).
    /// Servers that count at the album already do ([`recently_played`](Self::recently_played));
    /// Jellyfin counts at the song and overrides this without its "at least half" rule.
    async fn recently_heard_albums(&self, count: usize) -> Result<Vec<Album>, MusicError> {
        self.recently_played(count).await
    }
    /// Most played albums.
    async fn frequent_albums(&self, count: usize) -> Result<Vec<Album>, MusicError>;
    /// An instant mix ("radio") for a target.
    async fn instant_mix(&self, target: &MixTarget, count: usize)
    -> Result<Vec<Track>, MusicError>;

    /// **Random songs of a genre** that the server knows under each of `names` (its own names, see
    /// [`server_names`](crate::genre_mix::server_names)), no doubles, at most `count`. A name that
    /// fails is skipped while another answers. Use [`genre_mix`](crate::genre_mix::genre_mix) for a
    /// genre by the name the apps show.
    async fn genre_songs(&self, names: &[String], count: usize) -> Result<Vec<Track>, MusicError> {
        let mut answers = Vec::with_capacity(names.len());
        for name in names {
            answers.push(
                self.instant_mix(&MixTarget::Genre(name.clone()), count)
                    .await,
            );
        }
        crate::genre_mix::in_turns(answers, count)
    }

    /// **"Mix zu diesem Song"**: songs that sound like `track`, the song itself first, no doubles,
    /// at most `count`. Jellyfin asks `Items/{id}/InstantMix`; Subsonic asks `getSimilarSongs` for
    /// the song, then `getSimilarSongs2` for its artist, then takes the artist's own songs and
    /// last a random pick of the song's genre. Empty only when the server has nothing at all.
    async fn similar_songs(&self, track: &Track, count: usize) -> Result<Vec<Track>, MusicError>;

    /// The artists of the library the server finds similar to this one, most similar first
    /// (Jellyfin `Artists/{id}/Similar`, Navidrome `getArtistInfo2`). Empty by default, and when
    /// the server has no data for it.
    async fn similar_artists(
        &self,
        _artist_id: &str,
        _count: usize,
    ) -> Result<Vec<Artist>, MusicError> {
        Ok(Vec::new())
    }

    /// Songs the artist is on, found beyond the artist's own albums: a sampler or a feature
    /// (Jellyfin `Items?ArtistIds=`, Subsonic `search3` by the name, kept by the song's artist
    /// id). Empty by default, and when the server finds none.
    async fn appearances(&self, _artist: &Artist, _count: usize) -> Result<Vec<Track>, MusicError> {
        Ok(Vec::new())
    }

    /// Search. An empty term on Subsonic means the whole collection, paged by the caller.
    async fn search(&self, term: &str) -> Result<SearchResults, MusicError>;
    /// The lyrics of a track; `None` when there are none (a 404 is no error).
    async fn lyrics(&self, track: &Track) -> Result<Option<Lyrics>, MusicError>;
    /// Sets or clears a favourite.
    async fn set_favourite(&self, target: &FavouriteTarget, on: bool) -> Result<(), MusicError>;
    /// Many tracks at once to the favourite songs or out of them (see
    /// [`favourite_pick`](crate::favourite_pick)). Without an own way: one after the other.
    async fn set_favourites(&self, ids: &[String], on: bool) -> Result<(), MusicError> {
        for id in ids {
            self.set_favourite(&FavouriteTarget::Track(id.clone()), on)
                .await?;
        }
        Ok(())
    }
    /// The tracks with a heart.
    async fn favourite_tracks(&self) -> Result<Vec<Track>, MusicError>;

    // Playback
    /// `session` is a new id per play (Jellyfin's `PlaySessionId`); `max_kbps` the highest rate
    /// for the network the device is in, `None` for original.
    fn play_route(&self, track: &Track, session: &str, max_kbps: Option<u32>) -> Option<PlayRoute>;
    /// The song converted by the server whatever its format says: for a file this device could not
    /// decode. `None`: the source cannot convert.
    fn converted_play_route(
        &self,
        _track: &Track,
        _session: &str,
        _max_kbps: Option<u32>,
    ) -> Option<PlayRoute> {
        None
    }
    /// **The address a Sonos speaker plays**: it fetches by itself and cannot send headers, so the
    /// access is in the address. The file as it is when Sonos can play it, else MP3 at 320 kbit/s
    /// ([`crate::sonos::rules::conversion`]). `None` when this login cannot give such an address
    /// (Subsonic without a token: the address would carry the password).
    fn sonos_route(&self, _track: &Track) -> Option<PlayRoute> {
        None
    }
    /// The address to download to the device: the original file when the device can play it,
    /// else the same conversion as when streaming. `max_kbps` is the highest rate the user wants for
    /// downloads, `None` for original; with one, the same rule as in [`play_route`](Self::play_route).
    fn download_route(&self, track: &Track, max_kbps: Option<u32>) -> Option<PlayRoute>;
    /// **Negotiate with the server before playing**: what it allows direct and up to which rate
    /// (Jellyfin asks `PlaybackInfo` with a device profile). Subsonic has nothing to do.
    async fn prepare(&self, _tracks: &[Track], _max_kbps: Option<u32>) {}
    /// Reports playback to the server.
    async fn report(&self, report: PlayReport);
    /// **A track counts as heard**, with an error so the player can queue it for later. `late`:
    /// it played while the server was unreachable. Jellyfin counts a track live itself (through
    /// "stopped") and needs only the late one; Subsonic scrobbles in both cases.
    async fn scrobble(
        &self,
        track: &Track,
        started: UnixMillis,
        late: bool,
    ) -> Result<(), MusicError>;
    /// The saved play queue, if the server keeps one ([`Capabilities::server_queue`]).
    async fn server_queue(&self) -> Result<Option<ServerQueue>, MusicError> {
        Ok(None)
    }
    /// Saves the play queue on the server.
    async fn save_server_queue(
        &self,
        _track_ids: &[String],
        _current: Option<&str>,
        _position_ms: u64,
    ) -> Result<(), MusicError> {
        Err(MusicError::Unsupported)
    }

    /// What the clients of the server play now (Navidrome `getNowPlaying`); Connect uses it to
    /// notice that another device of the account plays, so the saved queue can be offered.
    async fn now_playing(&self) -> Result<Vec<NowPlaying>, MusicError> {
        Err(MusicError::Unsupported)
    }

    // Connect
    /// The tracks of these ids, in the order of `ids` (those that exist). Connect resolves the
    /// queue of another device with it.
    async fn tracks_by_ids(&self, _ids: &[String]) -> Result<Vec<Track>, MusicError> {
        Err(MusicError::Unsupported)
    }
    /// **Jellyfin only:** the sessions of the account (`GET Sessions`), unfiltered. Subsonic has no
    /// channel between devices and answers [`MusicError::Unsupported`].
    async fn connect_sessions(&self) -> Result<Vec<MusicSession>, MusicError> {
        Err(MusicError::Unsupported)
    }
    /// **Jellyfin only:** one command to another session.
    async fn connect_send(&self, _request: &RemoteRequest) -> Result<(), MusicError> {
        Err(MusicError::Unsupported)
    }
    /// **Jellyfin only:** announces this device as a music client that can be controlled
    /// (`POST Sessions/Capabilities/Full`), or with `connected` = false as one that is not.
    async fn connect_capabilities(&self, _connected: bool) -> Result<(), MusicError> {
        Err(MusicError::Unsupported)
    }
    /// **Jellyfin only:** the address of the socket on which other devices order this one.
    fn connect_socket_url(&self, _device_id: &str) -> Option<String> {
        None
    }

    // Quick Connect, the approving side
    /// Whether another device can be signed in from here with the code it shows. An error means the
    /// server did not answer.
    async fn device_approval_offered(&self) -> Result<bool, MusicError> {
        Ok(false)
    }
    /// Signs the device that shows `code` in with this account.
    ///
    /// # Errors
    /// [`ErrorKind::QuickConnectExpired`] for a code the server does not know (wrong or expired, it
    /// makes no difference), `QuickConnectDisabled` when the server has it switched off, a refusal
    /// or a transport error.
    async fn approve_device(&self, _code: &str) -> Result<(), MusicError> {
        Err(MusicError::Unsupported)
    }

    // Playlists
    /// Creates a playlist holding `tracks`.
    async fn create_playlist(&self, name: &str, tracks: &[Track]) -> Result<Playlist, MusicError>;
    /// Renames a playlist.
    async fn rename_playlist(&self, id: &str, name: &str) -> Result<(), MusicError>;
    /// Deletes a playlist.
    async fn delete_playlist(&self, id: &str) -> Result<(), MusicError>;
    /// Adds at the end.
    async fn append_to_playlist(&self, id: &str, tracks: &[Track]) -> Result<(), MusicError>;
    /// Removes the entries at `positions`, counted in `before`, the playlist as it was loaded. A
    /// server that knows only places answers [`MusicError::playlist_changed`] when `before` no
    /// longer holds, and so does [`move_in_playlist`](Self::move_in_playlist).
    async fn remove_from_playlist(
        &self,
        id: &str,
        positions: &[usize],
        before: &PlaylistDetail,
    ) -> Result<(), MusicError>;
    /// Moves the entry at `from` to `to` (counted in the new order).
    async fn move_in_playlist(
        &self,
        id: &str,
        from: usize,
        to: usize,
        before: &PlaylistDetail,
    ) -> Result<(), MusicError>;

    // Libraries
    /// The music libraries of the server.
    async fn libraries(&self) -> Result<Vec<MusicLibrary>, MusicError>;
    /// The chosen library; `None` means all.
    fn selected_library(&self) -> Option<String>;
    /// **Show only one library**; `None` means all. Applies to lists, start page and search, not
    /// to single pages.
    fn select_library(&self, id: Option<String>);

    // Pictures
    /// The address of a picture with edge length `edge` (pixels).
    fn image_url(&self, image: &ImageRef, edge: u32) -> Option<String>;
    /// The address of a wide photo with `width` pixels.
    fn hero_image_url(&self, image: &ImageRef, width: u32) -> Option<String>;
    /// The user's profile picture.
    fn profile_image_url(&self, edge: u32) -> Option<String>;

    /// Signs the device out at the server, as far as the server knows that.
    async fn sign_out(&self);
    /// **Is the stored sign-in still valid?** Asked at start, before the app acts as signed in.
    async fn check_login(&self) -> LoginStatus;
    /// **One round trip that proves the server answers and takes the sign-in**; gives what the
    /// server calls itself ("Navidrome 0.64.0", "Jellyfin 10.10.3"). Jellyfin asks `Users/Me` and
    /// `System/Info`, Subsonic `ping`. See [`crate::connection`].
    async fn probe(&self) -> Result<String, MusicError> {
        Err(MusicError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // AnmeldestandTests: "Nur 401 und 403 lehnen ab"
    #[test]
    fn only_401_and_403_refuse() {
        for (status, expected) in [
            (200, LoginStatus::Valid),
            (204, LoginStatus::Valid),
            (401, LoginStatus::Invalid),
            (403, LoginStatus::Invalid),
            (404, LoginStatus::Unknown),
            (500, LoginStatus::Unknown),
            (503, LoginStatus::Unknown),
        ] {
            assert_eq!(
                LoginStatus::from_status(status),
                expected,
                "status {status}"
            );
        }
    }

    // "Subsonic: falsches Passwort und ungültiger Schlüssel lehnen ab"
    #[test]
    fn subsonic_wrong_password_and_invalid_token_refuse() {
        let server = |code| MusicError::Server {
            code,
            message: None,
        };
        assert_eq!(LoginStatus::from_error(&server(40)), LoginStatus::Invalid);
        assert_eq!(LoginStatus::from_error(&server(44)), LoginStatus::Invalid);
        assert_eq!(
            LoginStatus::from_error(&MusicError::Http { status: 401 }),
            LoginStatus::Invalid
        );
        assert_eq!(LoginStatus::from_error(&server(0)), LoginStatus::Unknown);
        assert_eq!(
            LoginStatus::from_error(&MusicError::NotSubsonic),
            LoginStatus::Unknown
        );
    }

    // "Ein Netzfehler heißt „weiß nicht“, nie „abmelden“"
    #[test]
    fn a_network_error_means_unknown_never_sign_out() {
        assert_eq!(
            LoginStatus::from_error(&MusicError::Net(ErrorKind::Network { code: -1009 })),
            LoginStatus::Unknown
        );
        assert_eq!(
            LoginStatus::from_error(&MusicError::Net(ErrorKind::Network { code: -1001 })),
            LoginStatus::Unknown
        );
        assert_eq!(
            LoginStatus::from_error(&MusicError::Net(ErrorKind::Http {
                status: 401,
                body: None
            })),
            LoginStatus::Invalid
        );
    }

    // "Wo die nächste Seite anfängt" (ZeitformatTests.seite)
    #[test]
    fn page_continuation() {
        use crate::model::next_page_start as next;
        assert_eq!(next(0, 100, 100, None), Some(100));
        assert_eq!(next(0, 40, 100, None), None);
        assert_eq!(next(100, 100, 100, Some(200)), None);
        assert_eq!(next(100, 50, 100, Some(400)), Some(150));
        assert_eq!(next(0, 0, 100, Some(10)), None);
    }

    #[test]
    fn positions_are_the_default_entry_ids() {
        let d = PlaylistDetail::with_positions(
            Playlist::new("p", "P"),
            vec![Track::new("a", "A"), Track::new("b", "B")],
        );
        assert_eq!(
            d.entry_ids,
            [PlaylistEntryId("0".into()), PlaylistEntryId("1".into())]
        );
    }
}

#[cfg(test)]
mod biography_tests {
    use super::plain_biography;

    #[test]
    fn tags_entities_and_the_read_more_link_go() {
        assert_eq!(
            plain_biography(
                "Born in <b>Oslo</b> &amp; raised.<br/>Next. <a href=\"x\">Read more on Last.fm</a>"
            )
            .as_deref(),
            Some("Born in Oslo & raised.\nNext.")
        );
        assert_eq!(
            plain_biography("Plain text. Read more on Last.fm").as_deref(),
            Some("Plain text.")
        );
        assert_eq!(plain_biography("a < b").as_deref(), Some("a < b"));
    }

    #[test]
    fn empty_is_none() {
        assert_eq!(plain_biography(""), None);
        assert_eq!(plain_biography(" <p></p> "), None);
    }
}
