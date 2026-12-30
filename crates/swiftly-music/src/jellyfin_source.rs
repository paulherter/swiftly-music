//! **Music from a Jellyfin server** (`JellyfinQuelle.swift`, `Jellyfinfavoriten.swift`, `Aushandeln.swift`).
//!
//! [`JellyfinMusic`] implements [`MusicSource`] over a [`JellyfinClient`]. Signing in goes through the client (password or
//! Quick Connect); everything else asks the server with the same session. The rules of the old app, kept:
//!
//! * The client says it is **"Swiftly Music"** and has an **own device id**: with the player's id on the same device the
//!   server would drop the player's sign-in. The device name is ASCII: a curly apostrophe in it broke the `Authorization`
//!   header ([`client_config`]).
//! * The stored sign-in is dropped only on 401 or 403 ([`MusicSource::check_login`]); a network error means "unknown".
//! * One chosen library narrows albums, tracks, artists and search (`ParentId`), never single pages or favourites.
//! * "Recently played" albums come from the played songs, because Jellyfin counts at the song; an album stays only if at
//!   least half of its songs were played. The start grid is the exception ([`MusicSource::recently_heard_albums`]): there one heard song brings its album.
//! * A heart set while the track plays is set again after each report ([`FavoriteHold`]).
//! * Playlist entries are removed and moved by their `PlaylistItemId`, not by track id.
//! * Lyrics: no text is `None`, not an error. The album's `NormalizationGain` becomes the album loudness of its tracks.
//! * Before playing, `PlaybackInfo` with the device profile says what the server allows; the answer decides between the
//!   direct file and an MP3 conversion. The token stands in the address (`ApiKey`).

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use futures_util::future::join_all;
use serde_json::{Map, Value, json};
use swiftly_jellyfin::{
    ALBUM_FIELDS, ArtistsQuery, ClientConfig, DIRECT_CONTAINERS, FavoriteHold, JellyfinClient,
    LoginCode, MusicSession, RemoteRequest, ServerDecision, Session, TRACK_FIELDS, TRANSCODE_CODEC,
    encode_query_value, token_name, transcode_bitrate, transcode_bitrate_with_server,
};
use swiftly_model::{Item, NameId, parse_timestamp};
use swiftly_net::{ErrorKind, HttpTransport, TransportReason, Url};
use swiftly_queue::loudness::Loudness;
use swiftly_queue::queue::Repeat;

use crate::artist_names;
use crate::genre_mix::{in_turns, piped};
use crate::genre_split::split_all;
use crate::ids::AccountKey;
use crate::list_state::is_connectivity;
use crate::lyrics::{LyricLine, Lyrics};
use crate::model::{
    Album, Artist, ArtistRef, AudioFormat, Audiobook, Genre, ImageRef, Page, Playlist,
    PlaylistEntryId, SourceKind, Track, UnixMillis,
};
use crate::release_kind::{is_placeholder, release_kind};
use crate::source::{
    AlbumDetail, AlbumSort, ArtistDetail, ArtistSort, AudiobookDetail, Capabilities,
    FavouriteTarget, ListQuery, LoginStatus, MixTarget, MusicError, MusicLibrary, MusicSource,
    PlayKind, PlayReport, PlayRoute, PlaybackState, PlaylistDetail, SearchResults, ServerFilter,
    TrackSort, Transcode,
};
use crate::start_rules::RecentlyHeard;

/// The name under which the server lists this client.
pub const PROGRAM: &str = "Swiftly Music";
/// Songs of a playlist per request.
const PLAYLIST_PAGE: usize = 500;
/// How many songs the "recently played" derivation looks at.
const PLAYED_SONGS: usize = 800;
/// The queue another device sees: at most this many entries around the current track, this many of them before it.
const QUEUE_WINDOW: usize = 200;
const QUEUE_LOOKBACK: usize = 20;
/// The edges a picture is asked for (the image cache keys by them).
const IMAGE_TIERS: [u32; 4] = [120, 300, 600, 1000];
const IMAGE_TIER_MAX: u32 = 1200;

type Pairs = Vec<(String, String)>;

// ---------------------------------------------------------------- who the client is

/// A device name the `Authorization` header carries safely: ASCII only. Curly quotes become a straight apostrophe, umlauts
/// their base letters, everything else non-ASCII is dropped; an empty result is "Device".
pub fn ascii_device_name(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        match c {
            '\u{2018}' | '\u{2019}' | '\u{201C}' | '\u{201D}' | '"' => out.push('\''),
            '\u{e4}' => out.push('a'),
            '\u{f6}' => out.push('o'),
            '\u{fc}' => out.push('u'),
            '\u{c4}' => out.push('A'),
            '\u{d6}' => out.push('O'),
            '\u{dc}' => out.push('U'),
            '\u{df}' => out.push_str("ss"),
            c if c.is_ascii_graphic() || c == ' ' => out.push(c),
            _ => {}
        }
    }
    let name = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        "Device".into()
    } else {
        name
    }
}

/// The client configuration of the music app: program "Swiftly Music", an own device id (`swiftly-music-<install_id>`, never
/// the player's) and an ASCII device name.
pub fn client_config(install_id: &str, device_name: &str, version: &str) -> ClientConfig {
    ClientConfig::new(
        &format!("swiftly-music-{install_id}"),
        &ascii_device_name(device_name),
        version,
    )
    .program(PROGRAM)
}

// ---------------------------------------------------------------- the source

/// The music of one Jellyfin account.
pub struct JellyfinMusic<T: HttpTransport> {
    client: JellyfinClient<T>,
    account: AccountKey,
    user_id: String,
    user_name: String,
    library: Mutex<Option<String>>,
    hold: FavoriteHold,
    /// The song whose playback is being reported: only its heart is held against the reports.
    playing: Mutex<Option<String>>,
    /// What the server said to a track, per limit it was asked with: the answer for a mobile network must not hold
    /// on Wi-Fi.
    decisions: Mutex<HashMap<(String, Option<u32>), ServerDecision>>,
    /// The song whose last play report did not reach the server.
    unreported: Mutex<Option<String>>,
}

fn lock<R>(m: &Mutex<R>) -> MutexGuard<'_, R> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn net(error: ErrorKind) -> MusicError {
    match error {
        ErrorKind::Http { status: 404, .. } => MusicError::NotFound,
        ErrorKind::NotAuthenticated => MusicError::NotSignedIn,
        other => MusicError::Net(other),
    }
}

/// What Jellyfin means when it does not approve a Quick Connect code. An unknown and an expired code are
/// both 404. Quick Connect switched off is a 401 with a sentence: it must not pass for a refused sign-in.
fn approval_failure(error: ErrorKind) -> MusicError {
    MusicError::Net(match error {
        ErrorKind::Http { status: 404, .. } => ErrorKind::QuickConnectExpired,
        ErrorKind::Http {
            status: 401,
            body: Some(text),
        } if text.to_lowercase().contains("quick connect") => {
            ErrorKind::Transport(TransportReason::QuickConnectDisabled)
        }
        other => return net(other),
    })
}

impl<T: HttpTransport> JellyfinMusic<T> {
    /// The source of a client that has a session (after [`JellyfinClient::authenticate`], Quick Connect or
    /// [`JellyfinClient::set_session`]).
    ///
    /// # Errors
    /// [`MusicError::NotSignedIn`] without a session.
    pub fn from_client(client: JellyfinClient<T>) -> Result<Self, MusicError> {
        let session = client.current_session().ok_or(MusicError::NotSignedIn)?;
        Ok(Self {
            account: AccountKey::new(session.server_url.clone(), session.user_id.clone()),
            user_id: session.user_id,
            user_name: session.user_name,
            client,
            library: Mutex::new(None),
            hold: FavoriteHold::new(),
            playing: Mutex::new(None),
            decisions: Mutex::new(HashMap::new()),
            unreported: Mutex::new(None),
        })
    }

    /// A stored sign-in.
    ///
    /// # Errors
    /// [`MusicError::Net`] when the address is not valid.
    pub fn from_session(
        transport: T,
        session: Session,
        config: ClientConfig,
    ) -> Result<Self, MusicError> {
        let client = JellyfinClient::new(transport, &session.server_url, config).map_err(net)?;
        client.set_session(Some(session));
        Self::from_client(client)
    }

    /// Signs in with name and password.
    ///
    /// # Errors
    /// The server's refusal or a transport error.
    pub async fn sign_in(
        transport: T,
        server: &str,
        user: &str,
        password: &str,
        config: ClientConfig,
    ) -> Result<Self, MusicError> {
        let client = JellyfinClient::new(transport, server, config).map_err(net)?;
        client.authenticate(user, password).await.map_err(net)?;
        Self::from_client(client)
    }

    /// Signs in with an approved Quick Connect code (`client.quick_connect_start()` and `quick_connect_released()` of the
    /// same server and client configuration run before).
    ///
    /// # Errors
    /// The server's refusal or a transport error.
    pub async fn sign_in_quick_connect(
        transport: T,
        server: &str,
        code: &LoginCode,
        config: ClientConfig,
    ) -> Result<Self, MusicError> {
        let client = JellyfinClient::new(transport, server, config).map_err(net)?;
        client.sign_in_with_quick_connect(code).await.map_err(net)?;
        Self::from_client(client)
    }

    /// The client underneath: Quick Connect polling and everything the music trait does not cover.
    pub fn client(&self) -> &JellyfinClient<T> {
        &self.client
    }

    /// The session, as it must be stored.
    pub fn session(&self) -> Option<Session> {
        self.client.current_session()
    }

    fn library(&self) -> Option<String> {
        lock(&self.library).clone()
    }

    // ---- asking

    async fn raw(&self, path: &str, pairs: &Pairs) -> Result<Value, MusicError> {
        let refs: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();
        self.client.raw_json(path, &refs).await.map_err(net)
    }

    /// `GET Items` with the user and the library narrowing.
    async fn rows(&self, pairs: Pairs) -> Result<Listing, MusicError> {
        let mut all: Pairs = vec![p("userId", &self.user_id)];
        all.extend(narrowed(pairs, self.library().as_deref()));
        Ok(Listing::read(&self.raw("Items", &all).await?))
    }

    /// `GET Items` without the narrowing.
    async fn rows_everywhere(&self, pairs: Pairs) -> Result<Listing, MusicError> {
        let mut all: Pairs = vec![p("userId", &self.user_id)];
        all.extend(pairs);
        Ok(Listing::read(&self.raw("Items", &all).await?))
    }

    /// The whole list, `page` rows at a time; `narrow`: from the chosen library only.
    async fn all_rows(
        &self,
        pairs: Pairs,
        page: usize,
        narrow: bool,
    ) -> Result<Vec<Row>, MusicError> {
        let mut all: Vec<Row> = Vec::new();
        let mut start = 0;
        loop {
            let mut ask = pairs.clone();
            ask.push(p("StartIndex", start));
            ask.push(p("Limit", page));
            let found = if narrow {
                self.rows(ask).await?
            } else {
                self.rows_everywhere(ask).await?
            };
            start += page;
            // A broken row drops out of an answer, so the number of rows alone is no proof of the end.
            let last = found.rows.is_empty()
                || found
                    .total
                    .map_or(found.rows.len() < page, |total| start >= total);
            // A server that ignores the start would send its first page for ever.
            let again = found.rows.first().map(|r| &r.item.id) == all.first().map(|r| &r.item.id);
            if again && !all.is_empty() {
                return Ok(all);
            }
            all.extend(found.rows);
            if last {
                return Ok(all);
            }
        }
    }

    async fn row(&self, id: &str, extra: Pairs) -> Result<Row, MusicError> {
        let mut all: Pairs = vec![p("userId", &self.user_id)];
        all.extend(extra);
        Row::from_value(&self.raw(&format!("Items/{id}"), &all).await?)
            .ok_or_else(|| MusicError::Decoding(format!("Items/{id}: no item")))
    }

    // ---- albums from songs

    /// **Albums by their songs.** Jellyfin keeps "last played" and the count at the song, not at the album: fetch the
    /// songs in that order and take their albums in it, each once. With `half`, an album stays only if at least half of its
    /// songs were played (counted at the same songs, no further request); three times the wanted albums are looked at.
    async fn albums_from_songs(
        &self,
        field: &str,
        half: bool,
        offset: usize,
        count: usize,
        filter: ServerFilter,
    ) -> Result<Page<Album>, MusicError> {
        let mut query = vec![
            // l10n:keep (Jellyfin query value)
            p("IncludeItemTypes", "Audio"),
            p("Recursive", "true"),
            p("Filters", "IsPlayed"),
            p("Limit", PLAYED_SONGS),
            p("EnableImages", "false"),
            p("EnableUserData", "true"),
        ];
        query.extend(sorted(field, true));
        let songs = self.rows(query).await?;
        let mut order: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut when: HashMap<String, UnixMillis> = HashMap::new();
        let mut played: HashMap<String, u32> = HashMap::new();
        for row in &songs.rows {
            let Some(id) = row.item.album_id.clone() else {
                continue;
            };
            *played.entry(id.clone()).or_insert(0) += 1;
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(at) = row.last_played() {
                when.insert(id.clone(), at);
            }
            order.push(id);
        }
        let wanted = if half { count.saturating_mul(3) } else { count };
        let part: Vec<String> = order.iter().skip(offset).take(wanted).cloned().collect();
        if part.is_empty() {
            return Ok(Page::new(Vec::new(), Some(order.len()), None));
        }
        let mut query = list_base("MusicAlbum", ALBUM_FIELDS);
        query.push(p("Ids", part.join(",")));
        query.extend(filters(filter, &[]));
        let found = self.rows(query).await?;
        let by_id: HashMap<&str, &Row> =
            found.rows.iter().map(|r| (r.item.id.as_str(), r)).collect();
        let mut albums: Vec<Album> = part
            .iter()
            .filter_map(|id| {
                let mut album = album_from(by_id.get(id.as_str())?);
                if let Some(at) = when.get(id) {
                    album.last_played = Some(*at);
                }
                Some(album)
            })
            .collect();
        if half {
            albums.retain(|a| {
                RecentlyHeard::album_heard(played.get(&a.id).copied().unwrap_or(0), a.track_count)
            });
            albums.truncate(count);
            return Ok(Page::new(albums, None, None));
        }
        let next = offset + part.len();
        Ok(Page::new(
            albums,
            Some(order.len()),
            (next < order.len()).then_some(next),
        ))
    }

    async fn track_page(
        &self,
        query: Pairs,
        offset: usize,
        count: usize,
    ) -> Result<Page<Track>, MusicError> {
        let found = self.rows(query).await?;
        Ok(Page::window(
            found.rows.iter().map(track_from).collect(),
            offset,
            count,
            found.total,
        ))
    }

    // ---- addresses

    fn address(&self, path: &str, pairs: &Pairs) -> Option<String> {
        let mut text = self
            .client
            .base_url()
            .as_str()
            .trim_end_matches('/')
            .to_string();
        for segment in path.split('/') {
            text.push('/');
            for b in segment.bytes() {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                    text.push(char::from(b));
                } else {
                    text.push_str(&format!("%{b:02X}"));
                }
            }
        }
        text.push('?');
        let items: Vec<String> = pairs
            .iter()
            .map(|(n, v)| format!("{}={}", encode_query_value(n), encode_query_value(v)))
            .collect();
        text.push_str(&items.join("&"));
        Url::parse(&text).ok().map(|u| u.to_string())
    }

    fn token(&self) -> Option<(&'static str, String)> {
        let session = self.client.current_session()?;
        Some((token_name(self.client.server_kind()), session.access_token))
    }

    fn picture(&self, image: &ImageRef, size: &[(&str, u32)], quality: u32) -> Option<String> {
        let (token_key, token) = self.token()?;
        let kind = if image.backdrop {
            "Backdrop"
        } else {
            "Primary"
        };
        let mut pairs: Pairs = Vec::new();
        if let Some(tag) = &image.tag {
            pairs.push(p("tag", tag));
        }
        for (name, value) in size {
            pairs.push(p(name, value));
        }
        pairs.push(p("quality", quality));
        pairs.push(p(token_key, token));
        self.address(&format!("Items/{}/Images/{kind}", image.id), &pairs)
    }

    // ---- playing

    fn route(
        &self,
        track: &Track,
        session: Option<&str>,
        max_kbps: Option<u32>,
    ) -> Option<PlayRoute> {
        let format = track.format.as_ref().map(model_format);
        let decision = lock(&self.decisions)
            .get(&(track.id.clone(), max_kbps))
            .copied();
        let kbit = if session.is_some() {
            transcode_bitrate_with_server(
                format.as_ref(),
                max_kbps.map(i64::from),
                decision.as_ref(),
            )
        } else {
            // Downloading takes the original unless the device cannot play it or the user wants less.
            transcode_bitrate(format.as_ref(), max_kbps.map(i64::from))
        };
        self.route_with(track, session, kbit)
    }

    /// The route for a decided rate: `None` is the file as it is, `Some` MP3 at that rate.
    fn route_with(
        &self,
        track: &Track,
        session: Option<&str>,
        kbit: Option<i64>,
    ) -> Option<PlayRoute> {
        let source_id = track.source_id.as_deref();
        let session_text = session.map(str::to_owned);
        match kbit {
            None => {
                let container = track
                    .format
                    .as_ref()
                    .and_then(|f| f.container.clone())
                    .map(|c| c.to_ascii_lowercase())
                    .filter(|c| DIRECT_CONTAINERS.contains(&c.as_str()));
                let url = self
                    .client
                    .audio_stream_url(&track.id, container.as_deref(), source_id, session)
                    .ok()?;
                let mime = track
                    .format
                    .as_ref()
                    .and_then(|f| f.mime.clone())
                    .or_else(|| mime_of(container.as_deref()).map(str::to_owned));
                Some(PlayRoute {
                    address: url.to_string(),
                    mime,
                    kind: PlayKind::Direct,
                    format: track.format.clone(),
                    transcode: None,
                    session: session_text,
                })
            }
            Some(kbit) => {
                let url = self
                    .client
                    .audio_transcode_url(&track.id, kbit, source_id, session)
                    .ok()?;
                Some(PlayRoute {
                    address: url.to_string(),
                    mime: Some("audio/mpeg".into()),
                    kind: PlayKind::Transcoded,
                    format: track.format.clone(),
                    transcode: Some(Transcode {
                        codec: TRANSCODE_CODEC.into(),
                        bitrate_kbps: u32::try_from(kbit).unwrap_or(320),
                    }),
                    session: session_text,
                })
            }
        }
    }
}

// ---------------------------------------------------------------- the trait

#[async_trait]
impl<T: HttpTransport + 'static> MusicSource for JellyfinMusic<T> {
    fn kind(&self) -> SourceKind {
        SourceKind::Jellyfin
    }

    fn account(&self) -> AccountKey {
        self.account.clone()
    }

    fn user_name(&self) -> String {
        self.user_name.clone()
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            album_sorts: vec![
                AlbumSort::New,
                AlbumSort::Name,
                AlbumSort::Artist,
                AlbumSort::Year,
                AlbumSort::RecentlyPlayed,
                AlbumSort::MostPlayed,
                AlbumSort::Random,
            ],
            track_sorts: vec![
                TrackSort::Name,
                TrackSort::New,
                TrackSort::RecentlyPlayed,
                TrackSort::MostPlayed,
                TrackSort::Random,
            ],
            artist_favourites: true,
            playlist_favourites: true,
            server_queue: false,
        }
    }

    // ---- library

    async fn albums(&self, query: ListQuery<AlbumSort>) -> Result<Page<Album>, MusicError> {
        let sort = match query.sort {
            AlbumSort::RecentlyPlayed => {
                return self
                    .albums_from_songs("DatePlayed", false, query.offset, query.count, query.filter)
                    .await;
            }
            AlbumSort::MostPlayed => {
                return self
                    .albums_from_songs("PlayCount", false, query.offset, query.count, query.filter)
                    .await;
            }
            // The name decides between equal ones: without it two pages may repeat an album and skip another.
            AlbumSort::New => newest_first("DateCreated"),
            AlbumSort::Name => sorted("SortName", false),
            AlbumSort::Artist => sorted("AlbumArtist,SortName", false),
            AlbumSort::Year => newest_first("ProductionYear"),
            AlbumSort::Random => vec![p("SortBy", "Random")],
        };
        let mut pairs = list_base("MusicAlbum", ALBUM_FIELDS);
        pairs.extend(sort);
        pairs.extend(filters(query.filter, &[]));
        pairs.extend(paged(query.offset, query.count));
        let found = self.rows(pairs).await?;
        Ok(Page::window(
            found.rows.iter().map(album_from).collect(),
            query.offset,
            query.count,
            found.total,
        ))
    }

    async fn artists(&self, query: ListQuery<ArtistSort>) -> Result<Page<Artist>, MusicError> {
        let answer = self
            .client
            .album_artists(&ArtistsQuery {
                parent_id: self.library(),
                limit: to_i64(query.count),
                start_index: to_i64(query.offset),
                favorites_only: query.filter.only_favourites,
                ..ArtistsQuery::default()
            })
            .await
            .map_err(net)?;
        let total = usize::try_from(answer.total_record_count).ok();
        Ok(Page::window(
            answer.items.iter().map(artist_from).collect(),
            query.offset,
            query.count,
            total,
        ))
    }

    async fn playlists(&self) -> Result<Vec<Playlist>, MusicError> {
        // l10n:keep (Jellyfin query value)
        let mut pairs = list_base("Playlist", "ChildCount,DateCreated,SortName");
        pairs.push(p("MediaTypes", "Audio"));
        pairs.extend(sorted("SortName", false));
        Ok(self
            .rows(pairs)
            .await?
            .rows
            .iter()
            .map(|r| playlist_from(&r.item))
            .collect())
    }

    async fn tracks(&self, query: ListQuery<TrackSort>) -> Result<Page<Track>, MusicError> {
        let (sort, extra): (Pairs, &[&str]) = match query.sort {
            TrackSort::Name => (sorted("SortName", false), &[]),
            TrackSort::New => (sorted("DateCreated", true), &[]),
            TrackSort::RecentlyPlayed => (sorted("DatePlayed", true), &["IsPlayed"]),
            TrackSort::MostPlayed => (sorted("PlayCount", true), &["IsPlayed"]),
            TrackSort::Random => (vec![p("SortBy", "Random")], &[]),
        };
        // l10n:keep (Jellyfin query value)
        let mut pairs = list_base("Audio", TRACK_FIELDS);
        pairs.extend(sort);
        pairs.extend(filters(query.filter, extra));
        pairs.extend(paged(query.offset, query.count));
        self.track_page(pairs, query.offset, query.count).await
    }

    async fn genres(&self) -> Result<Vec<Genre>, MusicError> {
        let mut pairs: Pairs = vec![
            p("userId", &self.user_id),
            p("Fields", "ItemCounts"),
            p("EnableImageTypes", "Primary"),
            p("ImageTypeLimit", 1),
            p("EnableUserData", "false"),
        ];
        pairs.extend(sorted("SortName", false));
        if let Some(library) = self.library() {
            pairs.push(p("parentId", library));
        }
        let answer = self.raw("MusicGenres", &pairs).await?;
        Ok(crate::genre_merge::merge_genres(
            Listing::read(&answer)
                .rows
                .iter()
                .map(|row| Genre {
                    name: row.item.name.clone(),
                    album_count: row.count("AlbumCount"),
                    track_count: row.count("SongCount"),
                    image: primary_image(&row.item),
                    ..Genre::default()
                })
                .collect::<Vec<_>>(),
        ))
    }

    /// Jellyfin counts per genre only when `MusicGenres` is asked with item types, and since 10.11 those
    /// numbers are the ones of the whole library. So the two lists of the genre are asked for their totals.
    async fn genre_counts(&self, genre: &Genre) -> Result<(Option<u32>, Option<u32>), MusicError> {
        let requests = piped(&genre.spellings());
        let mut totals: [Option<u32>; 2] = [None, None];
        for (total, kind) in totals.iter_mut().zip(["MusicAlbum", "Audio"]) {
            for names in &requests {
                let mut pairs = list_base(kind, "");
                pairs.push(p("Genres", names));
                pairs.push(p("Limit", 1));
                let found = self
                    .rows(pairs)
                    .await?
                    .total
                    .and_then(|n| u32::try_from(n).ok());
                *total = match (*total, found) {
                    (Some(a), Some(b)) => Some(a.saturating_add(b)),
                    (a, b) => a.or(b),
                };
            }
        }
        let [albums, songs] = totals;
        Ok((albums, songs))
    }

    async fn audiobooks(&self) -> Result<Vec<Audiobook>, MusicError> {
        let mut pairs = list_base("AudioBook", "ParentId,DateCreated,SortName");
        pairs.extend(sorted("SortName", false));
        let found = self.all_rows(pairs, 3000, true).await?;
        let parts: Vec<(Row, Track)> = found
            .into_iter()
            .map(|row| {
                let track = track_from(&row);
                (row, track)
            })
            .collect();
        Ok(group_audiobooks(&parts))
    }

    async fn has_audiobooks(&self) -> bool {
        let pairs = vec![
            p("IncludeItemTypes", "AudioBook"),
            p("Recursive", "true"),
            p("Limit", 1),
            p("EnableImages", "false"),
            p("EnableUserData", "false"),
        ];
        match self.rows(pairs).await {
            Ok(found) => found.total.unwrap_or(found.rows.len()) > 0,
            Err(_) => false,
        }
    }

    // ---- pages

    async fn album(&self, id: &str) -> Result<AlbumDetail, MusicError> {
        // l10n:keep (Jellyfin query value)
        let head = self.row(id, vec![p("Fields", "Studios")]).await?;
        let mut pairs = list_base("Audio", TRACK_FIELDS);
        pairs.push(p("ParentId", id));
        pairs.extend(sorted("ParentIndexNumber,IndexNumber,SortName", false));
        let songs = self.rows(pairs).await?;
        let mut album = album_from(&head);
        // The album level sits at the album, not at the song: it holds for all of them.
        let tracks: Vec<Track> = songs
            .rows
            .iter()
            .map(|row| {
                let mut track = track_from(row);
                if let Some(level) = normalization_gain_of(&head.item) {
                    let mut loudness: Loudness = track.gains.unwrap_or_default();
                    loudness.album = Some(level);
                    track.gains = Some(loudness);
                }
                track
            })
            .collect();
        if album.track_count.is_none() {
            album.track_count = u32::try_from(tracks.len()).ok();
        }
        if album.duration_secs.is_none() {
            let sum: f64 = tracks.iter().filter_map(|t| t.duration_secs).sum();
            album.duration_secs = (sum > 0.0).then_some(sum);
        }
        Ok(AlbumDetail { album, tracks })
    }

    async fn artist(&self, id: &str) -> Result<ArtistDetail, MusicError> {
        // l10n:keep (Jellyfin query value)
        let head = self.row(id, vec![p("Fields", "Genres,Overview")]).await?;
        let mut by_album_artist = list_base("MusicAlbum", ALBUM_FIELDS);
        by_album_artist.push(p("AlbumArtistIds", id));
        by_album_artist.extend(sorted("ProductionYear,SortName", true));
        let mut albums: Vec<Album> = self
            .rows_everywhere(by_album_artist)
            .await?
            .rows
            .iter()
            .map(album_from)
            .collect();
        if albums.is_empty() {
            // Who only sings on other artists' albums is album artist nowhere.
            let mut by_artist = list_base("MusicAlbum", ALBUM_FIELDS);
            by_artist.push(p("ArtistIds", id));
            by_artist.extend(sorted("ProductionYear,SortName", true));
            albums = self
                .rows_everywhere(by_artist)
                .await
                .map(|l| l.rows.iter().map(album_from).collect())
                .unwrap_or_default();
        }
        let count = self
            .rows_everywhere(vec![
                // l10n:keep (Jellyfin query value)
                p("IncludeItemTypes", "Audio"),
                p("Recursive", "true"),
                p("ArtistIds", id),
                p("Limit", 1),
                p("EnableImages", "false"),
                p("EnableUserData", "false"),
            ])
            .await
            .ok()
            .and_then(|l| l.total)
            .and_then(|n| u32::try_from(n).ok());
        let mut artist = artist_from(&head.item);
        artist.album_count = u32::try_from(albums.len()).ok();
        let own = split_all(head.item.genres.as_deref().unwrap_or_default());
        let genres = if own.is_empty() {
            let all: Vec<String> = albums.iter().flat_map(|a| a.genres.clone()).collect();
            crate::frequency::rank_by_frequency(&all)
        } else {
            own
        };
        Ok(ArtistDetail {
            artist,
            albums,
            track_count: count,
            genres,
            about: head
                .item
                .overview
                .as_deref()
                .and_then(crate::source::plain_biography),
        })
    }

    async fn top_tracks(&self, artist: &Artist, count: usize) -> Result<Vec<Track>, MusicError> {
        // l10n:keep (Jellyfin query value)
        let mut pairs = list_base("Audio", TRACK_FIELDS);
        pairs.push(p("ArtistIds", &artist.id));
        pairs.push(p("Filters", "IsPlayed"));
        pairs.push(p("Limit", count));
        pairs.extend(sorted("PlayCount", true));
        let found = self.rows_everywhere(pairs).await?;
        Ok(found
            .rows
            .iter()
            .map(track_from)
            .filter(|t| t.play_count.unwrap_or(0) > 0)
            .collect())
    }

    async fn appearances(&self, artist: &Artist, count: usize) -> Result<Vec<Track>, MusicError> {
        let mut pairs = list_base("Audio", TRACK_FIELDS);
        pairs.push(p("ArtistIds", &artist.id));
        pairs.push(p("Limit", count));
        pairs.extend(sorted(
            "Album,ParentIndexNumber,IndexNumber,SortName",
            false,
        ));
        let found = self.rows_everywhere(pairs).await?;
        Ok(found.rows.iter().map(track_from).collect())
    }

    async fn all_tracks(&self, artist: &Artist) -> Result<Vec<Track>, MusicError> {
        // One request, ascending by album and number; the albums newest first come from a stable sort by year (several
        // directions in one request exist only since Jellyfin 10.9).
        // l10n:keep (Jellyfin query value)
        let mut pairs = list_base("Audio", TRACK_FIELDS);
        pairs.push(p("ArtistIds", &artist.id));
        pairs.extend(sorted(
            "Album,ParentIndexNumber,IndexNumber,SortName",
            false,
        ));
        let mut tracks: Vec<Track> = self
            .all_rows(pairs, 1500, false)
            .await?
            .iter()
            .map(track_from)
            .collect();
        tracks.sort_by_key(|t| std::cmp::Reverse(t.year.unwrap_or(0)));
        Ok(tracks)
    }

    async fn playlist(&self, id: &str) -> Result<PlaylistDetail, MusicError> {
        let head = self.row(id, Vec::new()).await?;
        // A few hundred songs at a time: thousands in one answer take the server longer than a request may last.
        let mut found = Listing {
            rows: Vec::new(),
            total: None,
        };
        let mut start = 0;
        loop {
            let pairs: Pairs = vec![
                p("userId", &self.user_id),
                p("Fields", TRACK_FIELDS),
                p("EnableUserData", "true"),
                p("EnableImageTypes", "Primary"),
                p("ImageTypeLimit", 1),
                p("StartIndex", start),
                p("Limit", PLAYLIST_PAGE),
            ];
            let page = Listing::read(&self.raw(&format!("Playlists/{id}/Items"), &pairs).await?);
            let got = page.rows.len();
            found.total = page.total.or(found.total);
            found.rows.extend(page.rows);
            start += PLAYLIST_PAGE;
            // More than asked for: the server gives the whole list at once.
            if got == 0
                || got > PLAYLIST_PAGE
                || found
                    .total
                    .map_or(got < PLAYLIST_PAGE, |total| start >= total)
            {
                break;
            }
        }
        // The list changed between two pages: an entry read twice is one entry.
        let mut seen = HashSet::new();
        found.rows.retain(|r| {
            r.item
                .playlist_item_id
                .as_ref()
                .is_none_or(|entry| seen.insert(entry.clone()))
        });
        let mut playlist = playlist_from(&head.item);
        let tracks: Vec<Track> = found.rows.iter().map(track_from).collect();
        // Fewer songs than the server counts: its count stays. "3 songs" and none or one here is a
        // broken answer, not a shorter playlist (the downloads go by it).
        if !tracks.is_empty() {
            playlist.track_count = playlist
                .track_count
                .max(found.total.and_then(|n| u32::try_from(n).ok()))
                .max(u32::try_from(tracks.len()).ok());
        }
        if playlist.duration_secs.is_none() {
            let sum: f64 = tracks.iter().filter_map(|t| t.duration_secs).sum();
            playlist.duration_secs = (sum > 0.0).then_some(sum);
        }
        let entry_ids = found
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                PlaylistEntryId(
                    r.item
                        .playlist_item_id
                        .clone()
                        .unwrap_or_else(|| i.to_string()),
                )
            })
            .collect();
        Ok(PlaylistDetail {
            playlist,
            tracks,
            entry_ids,
        })
    }

    async fn audiobook(&self, id: &str) -> Result<AudiobookDetail, MusicError> {
        let parts: Vec<(Row, Track)> = match BookKey::parse(id) {
            BookKey::Part(item_id) => {
                let row = self.row(&item_id, Vec::new()).await?;
                let track = track_from(&row);
                vec![(row, track)]
            }
            BookKey::Folder { parent, album } => {
                let mut pairs = list_base("AudioBook", TRACK_FIELDS);
                pairs.push(p("ParentId", parent));
                pairs.extend(sorted("ParentIndexNumber,IndexNumber,SortName", false));
                self.rows(pairs)
                    .await?
                    .rows
                    .into_iter()
                    .filter(|r| {
                        album
                            .as_deref()
                            .is_none_or(|a| r.item.album.as_deref().unwrap_or(&r.item.name) == a)
                    })
                    .map(|row| {
                        let track = track_from(&row);
                        (row, track)
                    })
                    .collect()
            }
        };
        let Some(built) = group_audiobooks(&parts).into_iter().next() else {
            return Err(MusicError::NotFound);
        };
        // Under the id it was asked for: otherwise "recently heard" would hold it twice.
        let audiobook = Audiobook {
            id: id.to_owned(),
            ..built
        };
        Ok(AudiobookDetail {
            audiobook,
            parts: parts.into_iter().map(|(_, t)| t).collect(),
        })
    }

    // ---- start page

    async fn recently_added(&self, count: usize) -> Result<Vec<Album>, MusicError> {
        Ok(self
            .albums(ListQuery {
                count,
                ..ListQuery::new(AlbumSort::New)
            })
            .await?
            .items)
    }

    async fn recently_played(&self, count: usize) -> Result<Vec<Album>, MusicError> {
        Ok(self
            .albums_from_songs("DatePlayed", true, 0, count, ServerFilter::default())
            .await?
            .items)
    }

    async fn recently_heard_albums(&self, count: usize) -> Result<Vec<Album>, MusicError> {
        Ok(self
            .albums_from_songs("DatePlayed", false, 0, count, ServerFilter::default())
            .await?
            .items)
    }

    async fn frequent_albums(&self, count: usize) -> Result<Vec<Album>, MusicError> {
        Ok(self
            .albums(ListQuery {
                count,
                ..ListQuery::new(AlbumSort::MostPlayed)
            })
            .await?
            .items)
    }

    async fn instant_mix(
        &self,
        target: &MixTarget,
        count: usize,
    ) -> Result<Vec<Track>, MusicError> {
        let id = match target {
            MixTarget::Album(a) => a.id.clone(),
            MixTarget::Artist { id, .. } => id.clone(),
            MixTarget::Track(t) => return self.similar_songs(t, count).await,
            MixTarget::Playlist(pl) => pl.id.clone(),
            MixTarget::Genre(name) => {
                // A genre mix is a random pick from the genre anyway; by name it saves looking up the id.
                // l10n:keep (Jellyfin query value)
                let mut pairs = list_base("Audio", TRACK_FIELDS);
                pairs.push(p("Genres", name));
                pairs.push(p("SortBy", "Random"));
                pairs.push(p("Limit", count));
                return Ok(self
                    .rows(pairs)
                    .await?
                    .rows
                    .iter()
                    .map(track_from)
                    .collect());
            }
        };
        let pairs: Pairs = vec![
            p("userId", &self.user_id),
            p("Limit", count),
            p("Fields", TRACK_FIELDS),
            p("EnableUserData", "true"),
            p("EnableImageTypes", "Primary"),
            p("ImageTypeLimit", 1),
        ];
        let answer = self.raw(&format!("Items/{id}/InstantMix"), &pairs).await?;
        Ok(Listing::read(&answer).rows.iter().map(track_from).collect())
    }

    /// One request for all names (as many as an address holds), so the pick is random over all songs.
    async fn genre_songs(&self, names: &[String], count: usize) -> Result<Vec<Track>, MusicError> {
        let requests: Vec<MixTarget> = piped(names).into_iter().map(MixTarget::Genre).collect();
        let answers = join_all(requests.iter().map(|r| self.instant_mix(r, count))).await;
        in_turns(answers, count)
    }

    async fn similar_songs(&self, track: &Track, count: usize) -> Result<Vec<Track>, MusicError> {
        let pairs: Pairs = vec![
            p("userId", &self.user_id),
            p("Limit", count),
            p("Fields", TRACK_FIELDS),
            p("EnableUserData", "true"),
            p("EnableImageTypes", "Primary"),
            p("ImageTypeLimit", 1),
        ];
        let answer = self
            .raw(&format!("Items/{}/InstantMix", track.id), &pairs)
            .await?;
        // The song first (the server may or may not list it), no doubles.
        let mut seen = std::collections::HashSet::new();
        let mut mix: Vec<Track> = std::iter::once(track.clone())
            .chain(Listing::read(&answer).rows.iter().map(track_from))
            .filter(|t| seen.insert(t.id.clone()))
            .collect();
        mix.truncate(count);
        Ok(mix)
    }

    async fn similar_artists(
        &self,
        artist_id: &str,
        count: usize,
    ) -> Result<Vec<Artist>, MusicError> {
        let mut pairs: Pairs = vec![
            p("userId", &self.user_id),
            p("Limit", count),
            p("EnableImageTypes", "Primary,Backdrop"),
            p("ImageTypeLimit", 1),
        ];
        if let Some(library) = self.library() {
            pairs.push(p("parentId", library));
        }
        let answer = self
            .raw(&format!("Artists/{artist_id}/Similar"), &pairs)
            .await?;
        Ok(Listing::read(&answer)
            .rows
            .iter()
            .map(|r| artist_from(&r.item))
            .collect())
    }

    async fn search(&self, term: &str) -> Result<SearchResults, MusicError> {
        let such = || vec![p("searchTerm", term)];
        // l10n:keep (Jellyfin query value)
        let mut tracks = list_base("Audio", TRACK_FIELDS);
        tracks.extend(such());
        tracks.push(p("Limit", 25));
        let mut albums = list_base("MusicAlbum", ALBUM_FIELDS);
        albums.extend(such());
        albums.push(p("Limit", 12));
        // l10n:keep (Jellyfin query value)
        let mut playlists = list_base("Playlist", "ChildCount");
        playlists.extend(such());
        // l10n:keep (Jellyfin query value)
        playlists.push(p("MediaTypes", "Audio"));
        playlists.push(p("Limit", 8));
        let mut artists = such();
        if let Some(library) = self.library() {
            artists.push(p("parentId", library));
        }
        artists.extend([
            p("userId", &self.user_id),
            p("Limit", 6),
            p("EnableUserData", "true"),
            p("EnableImageTypes", "Primary,Backdrop"),
            p("ImageTypeLimit", 1),
        ]);
        let tracks = self.rows(tracks).await?;
        let albums = self.rows(albums).await?;
        let playlists = self.rows(playlists).await?;
        let artists = Listing::read(&self.raw("Artists", &artists).await?);
        Ok(SearchResults {
            tracks: tracks.rows.iter().map(track_from).collect(),
            albums: albums.rows.iter().map(album_from).collect(),
            artists: artists.rows.iter().map(|r| artist_from(&r.item)).collect(),
            playlists: playlists
                .rows
                .iter()
                .map(|r| playlist_from(&r.item))
                .collect(),
        })
    }

    async fn lyrics(&self, track: &Track) -> Result<Option<Lyrics>, MusicError> {
        let Some(text) = self.client.lyrics(&track.id).await.map_err(net)? else {
            return Ok(None);
        };
        let lines = text
            .lines
            .iter()
            .map(|l| LyricLine::new(l.start_seconds(), l.text.clone()))
            .collect();
        let lyrics = Lyrics::new(lines);
        Ok((!lyrics.is_empty()).then_some(lyrics))
    }

    async fn set_favourite(&self, target: &FavouriteTarget, on: bool) -> Result<(), MusicError> {
        let id = match target {
            FavouriteTarget::Track(id)
            | FavouriteTarget::Album(id)
            | FavouriteTarget::Artist(id)
            | FavouriteTarget::Playlist(id) => id,
        };
        // The track is playing: the next report would undo the heart unless it is set again. For any other track nothing
        // may be kept, or a heart that was changed elsewhere since comes back with its next playback.
        let track = matches!(target, FavouriteTarget::Track(_))
            && lock(&self.playing).as_deref() == Some(id.as_str());
        if track {
            self.hold.remember(id, on);
        }
        let sent = self.client.favorite_set(id, on).await.map_err(net);
        if sent.is_err() && track {
            // The heart jumps back for the user, so nothing may set it again behind their back.
            self.hold.forget(id);
        }
        sent
    }

    async fn favourite_tracks(&self) -> Result<Vec<Track>, MusicError> {
        // All hearts, without the library: a heart also sits on songs from outside it (instant mix, a queue from another
        // device), which would be gone after the next load.
        // l10n:keep (Jellyfin query value)
        let mut pairs = list_base("Audio", TRACK_FIELDS);
        pairs.push(p("Filters", "IsFavorite"));
        pairs.extend(sorted("SortName", false));
        Ok(self
            .rows_everywhere(pairs)
            .await?
            .rows
            .iter()
            .map(track_from)
            .collect())
    }

    // ---- playback

    async fn tracks_by_ids(&self, ids: &[String]) -> Result<Vec<Track>, MusicError> {
        let mut found: HashMap<String, Track> = HashMap::new();
        // The ids go in the address: chunks keep it short.
        for chunk in ids.chunks(100) {
            // l10n:keep (Jellyfin query value)
            let mut pairs = list_base("Audio", TRACK_FIELDS);
            pairs.push(p("Ids", chunk.join(",")));
            for row in &self.rows_everywhere(pairs).await?.rows {
                let track = track_from(row);
                found.insert(track.id.clone(), track);
            }
        }
        Ok(ids.iter().filter_map(|id| found.get(id).cloned()).collect())
    }

    async fn connect_sessions(&self) -> Result<Vec<MusicSession>, MusicError> {
        self.client.music_sessions().await.map_err(net)
    }

    async fn connect_send(&self, request: &RemoteRequest) -> Result<(), MusicError> {
        self.client.remote_post(request).await.map_err(net)
    }

    async fn connect_capabilities(&self, connected: bool) -> Result<(), MusicError> {
        self.client
            .report_music_capabilities(connected)
            .await
            .map_err(net)
    }

    fn connect_socket_url(&self, device_id: &str) -> Option<String> {
        self.client.socket_url(device_id).ok().map(String::from)
    }

    async fn device_approval_offered(&self) -> Result<bool, MusicError> {
        match self.raw("QuickConnect/Enabled", &Vec::new()).await {
            Ok(answer) => Ok(answer == Value::Bool(true)),
            // The server answered, only not with yes: an old one, or one that has it switched off.
            // A server that is starting or busy (5xx, 429) has not said no.
            Err(
                MusicError::NotFound
                | MusicError::Net(ErrorKind::Http {
                    status: 400..=407, ..
                }),
            ) => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn approve_device(&self, code: &str) -> Result<(), MusicError> {
        let result = self
            .client
            .quick_connect_share(code)
            .await
            .map_err(approval_failure);
        // A Swiftly Engine answers a wrong and an expired code with the bare 401 of an ended
        // sign-in: while the server still takes the sign-in, it is the code.
        if matches!(
            result,
            Err(MusicError::Net(ErrorKind::Http { status: 401, .. }))
        ) && self.check_login().await == LoginStatus::Valid
        {
            return Err(MusicError::Net(ErrorKind::QuickConnectExpired));
        }
        result
    }

    fn play_route(&self, track: &Track, session: &str, max_kbps: Option<u32>) -> Option<PlayRoute> {
        self.route(track, Some(session), max_kbps)
    }

    fn converted_play_route(
        &self,
        track: &Track,
        session: &str,
        max_kbps: Option<u32>,
    ) -> Option<PlayRoute> {
        let kbit = i64::from(max_kbps.unwrap_or(320).min(320));
        self.route_with(track, Some(session), Some(kbit))
    }

    fn download_route(&self, track: &Track, max_kbps: Option<u32>) -> Option<PlayRoute> {
        self.route(track, None, max_kbps)
    }

    fn sonos_route(&self, track: &Track) -> Option<PlayRoute> {
        let format = track.format.as_ref();
        let kbit = match crate::sonos::rules::conversion(format) {
            None => None,
            Some(c) => Some(c.bitrate),
        };
        self.route_with(track, None, kbit)
    }

    async fn prepare(&self, tracks: &[Track], max_kbps: Option<u32>) {
        for track in tracks {
            let asked = (track.id.clone(), max_kbps);
            if lock(&self.decisions).contains_key(&asked) {
                continue;
            }
            // When the server does not answer, the own rule holds as before.
            let Ok(info) = self
                .client
                .audio_playback_info(&track.id, max_kbps.map(i64::from))
                .await
            else {
                continue;
            };
            if let Some(decision) = ServerDecision::from_playback_info(&info) {
                lock(&self.decisions).insert(asked, decision);
            }
        }
    }

    async fn report(&self, report: PlayReport) {
        let (path, body, id, ended) = match &report {
            PlayReport::Started(s) => (
                "Sessions/Playing",
                progress_body(s, None),
                s.track.id.clone(),
                false,
            ),
            PlayReport::Progress(s) => (
                "Sessions/Playing/Progress",
                progress_body(s, Some(if s.paused { "pause" } else { "timeupdate" })),
                s.track.id.clone(),
                false,
            ),
            PlayReport::Stopped(s) => (
                "Sessions/Playing/Stopped",
                stopped_body(s),
                s.track.id.clone(),
                true,
            ),
            // Jellyfin counts a track itself when the playback ends.
            PlayReport::Heard { .. } => return,
        };
        {
            let mut playing = lock(&self.playing);
            if !ended {
                *playing = Some(id.clone());
            } else if playing.as_ref() == Some(&id) {
                *playing = None;
            }
        }
        let lost = self
            .client
            .post_report(path, &body)
            .await
            .is_err_and(|e| is_connectivity(&MusicError::Net(e)));
        *lock(&self.unreported) = lost.then(|| id.clone());
        let _ = self
            .client
            .favorite_after_report(&self.hold, &id, ended)
            .await;
    }

    async fn scrobble(
        &self,
        track: &Track,
        started: UnixMillis,
        late: bool,
    ) -> Result<(), MusicError> {
        // Live, Jellyfin counts at "stopped"; later, the track is marked as played at the time it ran. A server that does
        // not hear the reports of this song (away from home, with a network) will not count it: kept for later.
        if !late {
            return if lock(&self.unreported).as_deref() == Some(track.id.as_str()) {
                Err(MusicError::Net(ErrorKind::Transport(
                    TransportReason::NoHttpResponse,
                )))
            } else {
                Ok(())
            };
        }
        self.client
            .played_at(&track.id, &iso8601(started))
            .await
            .map_err(net)
    }

    // ---- playlists

    async fn create_playlist(&self, name: &str, tracks: &[Track]) -> Result<Playlist, MusicError> {
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        let id = self.client.playlist_create(name, &ids).await.map_err(net)?;
        let sum: f64 = tracks.iter().filter_map(|t| t.duration_secs).sum();
        Ok(Playlist {
            track_count: u32::try_from(tracks.len()).ok(),
            duration_secs: Some(sum),
            changed: Some(now_millis()),
            ..Playlist::new(id, name)
        })
    }

    async fn rename_playlist(&self, id: &str, name: &str) -> Result<(), MusicError> {
        self.client.playlist_rename(id, name).await.map_err(net)
    }

    async fn delete_playlist(&self, id: &str) -> Result<(), MusicError> {
        self.client.playlist_delete(id).await.map_err(net)
    }

    async fn append_to_playlist(&self, id: &str, tracks: &[Track]) -> Result<(), MusicError> {
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        self.client.playlist_add(id, &ids).await.map_err(net)
    }

    async fn remove_from_playlist(
        &self,
        id: &str,
        positions: &[usize],
        before: &PlaylistDetail,
    ) -> Result<(), MusicError> {
        // By the entry id, not the track id: with a track in the list twice the wrong one would go.
        let entries: Vec<String> = positions
            .iter()
            .filter_map(|i| before.entry_ids.get(*i).map(|e| e.0.clone()))
            .collect();
        self.client.playlist_remove(id, &entries).await.map_err(net)
    }

    async fn move_in_playlist(
        &self,
        id: &str,
        from: usize,
        to: usize,
        before: &PlaylistDetail,
    ) -> Result<(), MusicError> {
        let Some(entry) = before.entry_ids.get(from) else {
            return Ok(());
        };
        self.client
            .playlist_move(id, &entry.0, to_i64(to))
            .await
            .map_err(net)
    }

    // ---- libraries

    async fn libraries(&self) -> Result<Vec<MusicLibrary>, MusicError> {
        let views = self.client.user_views(false).await.map_err(net)?;
        Ok(views
            .into_iter()
            .filter(|v| {
                v.collection_type
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case("music"))
            })
            .map(|v| MusicLibrary {
                id: v.id,
                name: v.name,
            })
            .collect())
    }

    fn selected_library(&self) -> Option<String> {
        self.library()
    }

    fn select_library(&self, id: Option<String>) {
        *lock(&self.library) = id;
    }

    // ---- pictures

    fn image_url(&self, image: &ImageRef, edge: u32) -> Option<String> {
        let edge = image_tier(edge);
        self.picture(image, &[("fillWidth", edge), ("fillHeight", edge)], 90)
    }

    fn hero_image_url(&self, image: &ImageRef, width: u32) -> Option<String> {
        self.picture(image, &[("maxWidth", image_tier(width))], 85)
    }

    fn profile_image_url(&self, edge: u32) -> Option<String> {
        let (token_key, token) = self.token()?;
        let pairs = vec![
            p("fillWidth", image_tier(edge)),
            p("quality", 90),
            p(token_key, token),
        ];
        self.address(&format!("Users/{}/Images/Primary", self.user_id), &pairs)
    }

    async fn sign_out(&self) {
        self.client.sign_off().await;
    }

    async fn check_login(&self) -> LoginStatus {
        // One call that only a valid token passes; only an explicit refusal means "invalid".
        match self
            .raw(&format!("Users/{}", self.user_id), &Vec::new())
            .await
        {
            Ok(_) => LoginStatus::Valid,
            Err(MusicError::NotFound) => LoginStatus::Unknown,
            Err(e) => LoginStatus::from_error(&e),
        }
    }

    async fn probe(&self) -> Result<String, MusicError> {
        // `Users/Me` is the call only a valid token passes; `System/Info` names the server. A
        // user who may not read it (403) still gets a name from the public one.
        self.raw("Users/Me", &Vec::new()).await?;
        let info = match self.raw("System/Info", &Vec::new()).await {
            Ok(info) => info,
            Err(_) => self.raw("System/Info/Public", &Vec::new()).await?,
        };
        // l10n:keep (Jellyfin query value)
        let version = info.get("Version").and_then(Value::as_str).unwrap_or("");
        Ok(format!("Jellyfin {version}").trim().to_owned())
    }
}

// ---------------------------------------------------------------- queries

fn p(name: &str, value: impl ToString) -> (String, String) {
    (name.to_owned(), value.to_string())
}

fn to_i64(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// What every list request brings.
fn list_base(types: &str, fields: &str) -> Pairs {
    vec![
        p("IncludeItemTypes", types),
        p("Recursive", "true"),
        p("Fields", fields),
        p("EnableUserData", "true"),
        p("EnableImageTypes", "Primary,Backdrop"),
        p("ImageTypeLimit", 1),
    ]
}

fn paged(offset: usize, count: usize) -> Pairs {
    vec![p("StartIndex", offset), p("Limit", count)]
}

fn sorted(by: &str, descending: bool) -> Pairs {
    vec![
        p("SortBy", by),
        p(
            "SortOrder",
            if descending {
                "Descending"
            } else {
                "Ascending"
            },
        ),
    ]
}

/// The highest value first, equal ones by name.
fn newest_first(by: &str) -> Pairs {
    vec![
        p("SortBy", format!("{by},SortName")),
        p("SortOrder", "Descending,Ascending"),
    ]
}

fn filters(filter: ServerFilter, extra: &[&str]) -> Pairs {
    let mut list: Vec<&str> = extra.to_vec();
    if filter.only_favourites {
        list.push("IsFavorite");
    }
    if filter.only_unheard {
        list.push("IsUnplayed");
    }
    if list.is_empty() {
        Vec::new()
    } else {
        vec![p("Filters", list.join(","))]
    }
}

/// **A list narrowed to the chosen library**: only albums, tracks and artists; playlists and audiobooks lie elsewhere, and a
/// request by ids or inside a folder is narrow enough.
fn narrowed(mut pairs: Pairs, library: Option<&str>) -> Pairs {
    let Some(library) = library else { return pairs };
    if pairs.iter().any(|(n, _)| n == "ParentId" || n == "Ids") {
        return pairs;
    }
    let types = pairs
        .iter()
        .find(|(n, _)| n == "IncludeItemTypes")
        .map(|(_, v)| v.as_str());
    if matches!(types, Some("MusicAlbum" | "Audio" | "MusicArtist")) {
        pairs.push(p("ParentId", library));
    }
    pairs
}

/// The edge a picture is asked for: the next of 120, 300, 600, 1000, else 1200.
fn image_tier(edge: u32) -> u32 {
    IMAGE_TIERS
        .iter()
        .copied()
        .find(|t| edge <= *t)
        .unwrap_or(IMAGE_TIER_MAX)
}

// ---------------------------------------------------------------- reading answers

/// One entry of a list: the typed item and the raw object for what the model does not carry (`PlayCount`, `Path`, counts).
struct Row {
    item: Item,
    raw: Value,
}

struct Listing {
    rows: Vec<Row>,
    total: Option<usize>,
}

impl Listing {
    /// Reads an answer entry by entry: one broken entry (no id) drops out alone.
    fn read(answer: &Value) -> Self {
        let rows = answer
            .get("Items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Row::from_value)
            .collect();
        let total = answer
            .get("TotalRecordCount")
            .and_then(Value::as_i64)
            .and_then(|n| usize::try_from(n).ok());
        Self { rows, total }
    }
}

impl Row {
    fn from_value(value: &Value) -> Option<Self> {
        let raw = tidy(value);
        let item: Item = serde_json::from_value(raw.clone()).ok()?;
        (!item.id.is_empty()).then_some(Self { item, raw })
    }

    fn whole(&self, v: Option<&Value>) -> Option<u32> {
        let v = v?;
        let n = v.as_i64().or_else(|| {
            v.as_f64()
                .filter(|f| f.is_finite() && f.abs() < 9e18)
                .map(|f| f as i64)
        })?;
        u32::try_from(n).ok()
    }

    fn play_count(&self) -> Option<u32> {
        self.whole(self.raw.get("UserData").and_then(|u| u.get("PlayCount")))
    }

    fn count(&self, key: &str) -> Option<u32> {
        self.whole(self.raw.get(key))
    }

    /// The file path: of the first version, else of the item.
    fn path(&self) -> Option<String> {
        let own = self
            .raw
            .get("MediaSources")
            .and_then(Value::as_array)
            .and_then(|s| s.first())
            .and_then(|s| s.get("Path"))
            .and_then(Value::as_str);
        own.or_else(|| self.raw.get("Path").and_then(Value::as_str))
            .map(str::to_owned)
    }

    fn last_played(&self) -> Option<UnixMillis> {
        millis(self.item.user_data.as_ref()?.last_played_date.as_deref()?)
    }
}

/// **A field with an unexpected type empties only itself**, not the whole entry (`JellyfinDaten.swift`): the whole-number
/// fields of an entry are read as a number or left out; a fraction is cut off.
fn tidy(value: &Value) -> Value {
    let mut tidy = value.clone();
    if let Some(map) = tidy.as_object_mut() {
        for key in [
            "RunTimeTicks",
            "IndexNumber",
            "ParentIndexNumber",
            "ProductionYear",
            "ChildCount",
            "SongCount",
        ] {
            let Some(found) = map.get(key) else { continue };
            let number = found.as_i64().or_else(|| {
                found
                    .as_f64()
                    .filter(|f| f.is_finite() && f.abs() < 9e18)
                    .map(|f| f as i64)
            });
            match number {
                Some(n) => map.insert(key.to_owned(), json!(n)),
                None => map.remove(key),
            };
        }
    }
    tidy
}

/// The day of a Jellyfin timestamp (`2024-03-12T00:00:00.0000000Z`) as `YYYY-MM-DD`; `None` unless it starts with
/// a real date. The day is taken as written: a release day is not a moment, so no time zone moves it.
fn day_of(text: &str) -> Option<String> {
    let day = text.get(..10)?;
    let bytes = day.as_bytes();
    let digits = |r: std::ops::Range<usize>| bytes[r].iter().all(u8::is_ascii_digit);
    (bytes[4] == b'-' && bytes[7] == b'-' && digits(0..4) && digits(5..7) && digits(8..10))
        .then(|| day.to_owned())
}

fn millis(text: &str) -> Option<UnixMillis> {
    let secs = parse_timestamp(text)?;
    secs.is_finite()
        .then(|| (secs * 1000.0).round() as UnixMillis)
}

fn seconds(ticks: Option<i64>) -> Option<f64> {
    ticks.filter(|t| *t > 0).map(|t| t as f64 / 10_000_000.0)
}

fn count_of(n: Option<i64>) -> Option<u32> {
    n.and_then(|n| u32::try_from(n).ok())
}

fn primary_image(item: &Item) -> Option<ImageRef> {
    let tag = item.image_tags.as_ref()?.get("Primary")?.clone();
    Some(ImageRef {
        id: item.id.clone(),
        tag: Some(tag),
        backdrop: false,
    })
}

/// `(id, name)` of a list of references; one without an id drops out.
fn references(list: Option<&Vec<NameId>>) -> Vec<(String, String)> {
    list.into_iter()
        .flatten()
        .filter_map(|r| Some((r.id.clone()?, r.name.clone().unwrap_or_default())))
        .collect()
}

/// The artists with their ids, all lists one after the other: the names shown may come from any of
/// them, and [`Track::artist_links`] looks each name up here.
fn artist_refs(lists: &[&[(String, String)]]) -> Vec<ArtistRef> {
    let mut refs: Vec<ArtistRef> = Vec::new();
    for (id, name) in lists.iter().copied().flatten() {
        if !id.is_empty() && !name.is_empty() && !refs.iter().any(|r| &r.name == name) {
            refs.push(ArtistRef::new(id.clone(), name.clone()));
        }
    }
    refs
}

/// **The artist line: the first value that is not empty.**
fn line_of(single: Option<&str>, list: &[String], otherwise: &[String]) -> Option<String> {
    if let Some(s) = single.filter(|s| !s.is_empty()) {
        return Some(s.to_owned());
    }
    for names in [list, otherwise] {
        let kept: Vec<&str> = names
            .iter()
            .map(String::as_str)
            .filter(|n| !n.is_empty())
            .collect();
        if !kept.is_empty() {
            return Some(kept.join(", "));
        }
    }
    None
}

/// **The container by the file extension, else by what Jellyfin says.** Jellyfin names MP4 relatives as a list
/// (`mov,mp4,m4a,...`); the extension is clearer.
fn container_of(path: Option<&str>, container: Option<&str>) -> Option<String> {
    if let Some(path) = path
        && let Some((_, ext)) = path.rsplit_once('.')
    {
        let ext = ext.to_lowercase();
        if !ext.is_empty() && ext.len() <= 5 && !ext.contains('/') && !ext.contains('\\') {
            return Some(ext);
        }
    }
    let parts: Vec<String> = container?
        .to_lowercase()
        .split(',')
        .map(str::to_owned)
        .collect();
    for preferred in ["m4a", "m4b", "mp4", "flac", "mp3", "ogg", "opus", "wav"] {
        if parts.iter().any(|p| p == preferred) {
            return Some(preferred.to_owned());
        }
    }
    parts.into_iter().next()
}

fn format_of(row: &Row) -> Option<AudioFormat> {
    let item = &row.item;
    let listed = item
        .media_sources
        .as_ref()
        .and_then(|s| s.first())
        .and_then(|s| s.container.clone())
        .or_else(|| item.container.clone());
    let model = item.audio_format().unwrap_or_default();
    let kilobits = model.kilobits();
    let format = AudioFormat {
        codec: model.codec.map(|c| c.to_lowercase()),
        container: container_of(row.path().as_deref(), listed.as_deref()),
        bitrate_kbps: kilobits.and_then(|k| u32::try_from(k).ok()),
        bit_depth: model
            .bit_depth
            .filter(|d| *d > 0)
            .and_then(|d| u32::try_from(d).ok()),
        sample_rate_hz: model.sample_rate.and_then(|r| u32::try_from(r).ok()),
        channels: model.channels.and_then(|c| u32::try_from(c).ok()),
        mime: None,
    };
    (format != AudioFormat::default()).then_some(format)
}

fn model_format(f: &AudioFormat) -> swiftly_model::AudioFormat {
    swiftly_model::AudioFormat {
        container: f.container.clone(),
        codec: f.codec.clone(),
        bit_depth: f.bit_depth.map(i64::from),
        sample_rate: f.sample_rate_hz.map(i64::from),
        bit_rate: f.bitrate_kbps.map(|k| i64::from(k) * 1000),
        channels: f.channels.map(i64::from),
    }
}

fn mime_of(container: Option<&str>) -> Option<&'static str> {
    match container?.to_ascii_lowercase().as_str() {
        "mp3" | "mpeg" | "mpga" => Some("audio/mpeg"),
        "m4a" | "m4b" | "mp4" | "alac" => Some("audio/mp4"),
        "aac" | "adts" => Some("audio/aac"),
        "flac" => Some("audio/flac"),
        "wav" | "wave" => Some("audio/wav"),
        "aif" | "aiff" | "aifc" => Some("audio/aiff"),
        "caf" => Some("audio/x-caf"),
        _ => None,
    }
}

fn album_from(row: &Row) -> Album {
    let item = &row.item;
    // Without an album artist (or with a placeholder) the song artists count, not "Unknown".
    let album_artist = item.album_artist.clone().filter(|a| !is_placeholder(a));
    let album_list: Vec<(String, String)> = references(item.album_artists.as_ref())
        .into_iter()
        .filter(|(_, name)| !is_placeholder(name))
        .collect();
    let artist_items = references(item.artist_items.as_ref());
    let song_artists = item.artists.clone().unwrap_or_default();
    let album_names: Vec<String> = album_list.iter().map(|(_, n)| n.clone()).collect();
    let item_names: Vec<String> = artist_items.iter().map(|(_, n)| n.clone()).collect();
    let single: Vec<String> = album_artist.iter().cloned().collect();
    let mut album = Album {
        id: item.id.clone(),
        title: item.name.clone(),
        artist: line_of(album_artist.as_deref(), &album_names, &song_artists),
        artists: artist_names::first_list(&[&album_names, &single, &item_names, &song_artists]),
        artist_refs: artist_refs(&[&album_list, &artist_items]),
        artist_id: album_list
            .first()
            .map(|(id, _)| id.clone())
            .or_else(|| artist_items.first().map(|(id, _)| id.clone())),
        year: item.production_year.and_then(|y| i32::try_from(y).ok()),
        release_date: item.premiere_date.as_deref().and_then(day_of),
        label: item
            .studios
            .as_ref()
            .and_then(|s| {
                s.iter()
                    .find_map(|n| n.name.as_deref().map(str::trim).filter(|n| !n.is_empty()))
            })
            .map(str::to_owned),
        genres: split_all(item.genres.as_deref().unwrap_or_default()),
        track_count: count_of(item.child_count.or(item.song_count)),
        duration_secs: seconds(item.run_time_ticks),
        image: primary_image(item),
        favourite: item
            .user_data
            .as_ref()
            .and_then(|u| u.is_favorite)
            .unwrap_or(false),
        play_count: row.play_count(),
        last_played: row.last_played(),
        added: item.date_created.as_deref().and_then(millis),
        kind: None,
    };
    album.kind = Some(release_kind(&album, &[]));
    album
}

/// Jellyfin measures against -18 LUFS: the server's `NormalizationGain`, else the gain that
/// follows from the measured `LUFS`.
const REFERENCE_LUFS: f64 = -18.0;

fn normalization_gain_of(item: &Item) -> Option<f64> {
    item.normalization_gain
        .or_else(|| item.lufs.map(|l| REFERENCE_LUFS - l))
        .filter(|g| g.is_finite())
}

/// The picture of a song: its album's, else its own.
pub(crate) fn song_image(item: &Item) -> Option<ImageRef> {
    let own_image = primary_image(item);
    let album_image = item.album_id.as_ref().map(|id| ImageRef {
        id: id.clone(),
        tag: item.album_primary_image_tag.clone(),
        backdrop: false,
    });
    if item.album_primary_image_tag.is_some() {
        album_image
    } else {
        own_image.or(album_image)
    }
}

fn track_from(row: &Row) -> Track {
    let item = &row.item;
    let source = item.media_sources.as_ref().and_then(|s| s.first());
    let resume = item
        .user_data
        .as_ref()
        .and_then(|u| u.playback_position_ticks)
        .map(|t| t as f64 / 10_000_000.0)
        .filter(|s| *s > 1.0)
        .filter(|_| item.user_data.as_ref().and_then(|u| u.played) != Some(true));
    let item_artists = references(item.artist_items.as_ref());
    let song_artists = item.artists.clone().unwrap_or_default();
    let album_artist: Vec<String> = item.album_artist.iter().cloned().collect();
    let item_names: Vec<String> = item_artists.iter().map(|(_, n)| n.clone()).collect();
    let loudness = normalization_gain_of(item).map(|g| Loudness {
        track: Some(g),
        ..Loudness::default()
    });
    Track {
        id: item.id.clone(),
        title: item.name.clone(),
        artist: line_of(None, &song_artists, &album_artist),
        artists: artist_names::first_list(&[&item_names, &song_artists, &album_artist]),
        artist_refs: artist_refs(&[&item_artists, &references(item.album_artists.as_ref())]),
        artist_id: item_artists.first().map(|(id, _)| id.clone()).or_else(|| {
            references(item.album_artists.as_ref())
                .first()
                .map(|(id, _)| id.clone())
        }),
        album: item.album.clone(),
        album_id: item.album_id.clone(),
        track_number: count_of(item.index_number),
        disc_number: count_of(item.parent_index_number),
        duration_secs: seconds(item.run_time_ticks),
        image: song_image(item),
        favourite: item
            .user_data
            .as_ref()
            .and_then(|u| u.is_favorite)
            .unwrap_or(false),
        play_count: row.play_count(),
        format: format_of(row),
        source_id: source.and_then(|s| s.id.clone()),
        size_bytes: source
            .and_then(|s| s.size)
            .and_then(|n| u64::try_from(n).ok()),
        is_audiobook_part: item.type_.as_deref() == Some("AudioBook"),
        resume_secs: resume,
        has_lyrics: item.has_lyrics,
        genre: item.genres.as_ref().and_then(|g| g.first().cloned()),
        year: item.production_year.and_then(|y| i32::try_from(y).ok()),
        gains: loudness,
    }
}

fn artist_from(item: &Item) -> Artist {
    let primary = primary_image(item);
    let backdrop = item
        .backdrop_image_tags
        .as_ref()
        .and_then(|t| t.first())
        .map(|tag| ImageRef {
            id: item.id.clone(),
            tag: Some(tag.clone()),
            backdrop: true,
        });
    Artist {
        id: item.id.clone(),
        name: item.name.clone(),
        hero_image: backdrop.or_else(|| primary.clone()),
        image: primary,
        album_count: count_of(item.child_count),
        favourite: item
            .user_data
            .as_ref()
            .and_then(|u| u.is_favorite)
            .unwrap_or(false),
    }
}

fn playlist_from(item: &Item) -> Playlist {
    Playlist {
        id: item.id.clone(),
        name: item.name.clone(),
        track_count: count_of(item.child_count),
        duration_secs: seconds(item.run_time_ticks),
        image: primary_image(item),
        changed: item.date_created.as_deref().and_then(millis),
        favourite: item
            .user_data
            .as_ref()
            .and_then(|u| u.is_favorite)
            .unwrap_or(false),
        owner: None,
    }
}

// ---------------------------------------------------------------- audiobooks

/// What an audiobook id stands for: one file, or a folder (with an album tag when the folder holds several books).
#[derive(Debug, PartialEq, Eq)]
enum BookKey {
    Part(String),
    Folder {
        parent: String,
        album: Option<String>,
    },
}

impl BookKey {
    fn parse(id: &str) -> Self {
        if let Some(rest) = id.strip_prefix("teil:") {
            return Self::Part(rest.to_owned());
        }
        if let Some(rest) = id.strip_prefix("ordner:") {
            return match rest.split_once('|') {
                Some((parent, album)) => Self::Folder {
                    parent: parent.to_owned(),
                    album: Some(album.to_owned()),
                },
                None => Self::Folder {
                    parent: rest.to_owned(),
                    album: None,
                },
            };
        }
        Self::Part(id.to_owned())
    }
}

/// **Audiobooks from their parts.** Jellyfin keeps every file as an own `AudioBook`. A book of several files lies in one
/// folder; a folder of single `.m4b` files holds several books. So: per folder by album tag, one tag one book.
fn group_audiobooks(parts: &[(Row, Track)]) -> Vec<Audiobook> {
    let mut folder_order: Vec<String> = Vec::new();
    let mut by_folder: HashMap<String, Vec<&(Row, Track)>> = HashMap::new();
    for part in parts {
        let folder = part.0.item.parent_id.clone().unwrap_or_else(|| "?".into());
        if !by_folder.contains_key(&folder) {
            folder_order.push(folder.clone());
        }
        by_folder.entry(folder).or_default().push(part);
    }
    let mut books = Vec::new();
    for folder in &folder_order {
        let content = by_folder.get(folder).cloned().unwrap_or_default();
        let mut album_order: Vec<String> = Vec::new();
        let mut by_album: HashMap<String, Vec<&(Row, Track)>> = HashMap::new();
        for part in content {
            let album = part
                .0
                .item
                .album
                .clone()
                .unwrap_or_else(|| part.0.item.name.clone());
            if !by_album.contains_key(&album) {
                album_order.push(album.clone());
            }
            by_album.entry(album).or_default().push(part);
        }
        for album in &album_order {
            let group = by_album.get(album).cloned().unwrap_or_default();
            let Some(first) = group.first() else { continue };
            let item = &first.0.item;
            let id = if group.len() == 1 && (album_order.len() > 1 || folder == "?") {
                format!("teil:{}", item.id)
            } else if album_order.len() == 1 {
                format!("ordner:{folder}")
            } else {
                format!("ordner:{folder}|{album}")
            };
            let image = group
                .iter()
                .find_map(|part| primary_image(&part.0.item))
                .or_else(|| (folder != "?").then(|| ImageRef::new(folder.clone())));
            let duration: f64 = group.iter().filter_map(|part| part.1.duration_secs).sum();
            let title = if group.len() == 1 && item.album.is_none() {
                item.name.clone()
            } else {
                album.clone()
            };
            let authors = item.artists.clone().unwrap_or_default();
            let played = |part: &&(Row, Track)| {
                part.0.item.user_data.as_ref().and_then(|u| u.played) == Some(true)
            };
            let heard: f64 = group
                .iter()
                .map(|part| {
                    if played(part) {
                        part.1.duration_secs.unwrap_or(0.0)
                    } else {
                        part.1.resume_secs.unwrap_or(0.0)
                    }
                })
                .sum();
            books.push(Audiobook {
                finished: group.iter().all(played),
                progress_secs: (heard > 0.0).then_some(heard),
                resume_part: group
                    .iter()
                    .position(|part| part.1.resume_secs.is_some())
                    .and_then(|i| u32::try_from(i).ok()),
                id,
                title,
                author: line_of(item.album_artist.as_deref(), &authors, &[]),
                image,
                duration_secs: (duration > 0.0).then_some(duration),
                year: item.production_year.and_then(|y| i32::try_from(y).ok()),
                part_count: u32::try_from(group.len()).ok(),
            });
        }
    }
    books
}

// ---------------------------------------------------------------- reports

/// The part of a long queue another device sees: at most [`QUEUE_WINDOW`] entries around `from`, [`QUEUE_LOOKBACK`] of them
/// before it (what comes counts more than what played), and where `from` stands in it.
fn queue_window(ids: &[String], from: usize) -> (Vec<String>, usize) {
    if ids.is_empty() {
        return (Vec::new(), 0);
    }
    let from = from.min(ids.len() - 1);
    if ids.len() <= QUEUE_WINDOW {
        return (ids.to_vec(), from);
    }
    let start = from
        .saturating_sub(QUEUE_LOOKBACK)
        .min(ids.len() - QUEUE_WINDOW);
    let end = (start + QUEUE_WINDOW).min(ids.len());
    (ids[start..end].to_vec(), from - start)
}

fn ticks(position_secs: f64) -> i64 {
    if position_secs.is_finite() {
        (position_secs.max(0.0) * 10_000_000.0) as i64
    } else {
        0
    }
}

fn media_source(state: &PlaybackState) -> String {
    state
        .track
        .source_id
        .clone()
        .unwrap_or_else(|| state.track.id.clone())
}

/// The body of start and progress, in Jellyfin's spelling.
fn progress_body(state: &PlaybackState, event: Option<&str>) -> Value {
    let repeat = state.repeat;
    let mut body = Map::new();
    body.insert("ItemId".into(), json!(state.track.id));
    body.insert("MediaSourceId".into(), json!(media_source(state)));
    if let Some(session) = &state.session {
        body.insert("PlaySessionId".into(), json!(session));
    }
    body.insert("PositionTicks".into(), json!(ticks(state.position_secs)));
    body.insert("IsPaused".into(), json!(state.paused));
    body.insert("CanSeek".into(), json!(true));
    body.insert(
        "PlayMethod".into(),
        json!(if state.kind == PlayKind::Direct {
            "DirectPlay"
        } else {
            "Transcode"
        }),
    );
    body.insert(
        "PlaybackOrder".into(),
        json!(if state.shuffled { "Shuffle" } else { "Default" }),
    );
    body.insert(
        "RepeatMode".into(),
        json!(match repeat {
            Repeat::Off => "RepeatNone",
            Repeat::All => "RepeatAll",
            Repeat::One => "RepeatOne",
        }),
    );
    if let Some(event) = event {
        body.insert("EventName".into(), json!(event));
    }
    body.insert("VolumeLevel".into(), json!(state.volume));
    body.insert("IsMuted".into(), json!(state.muted));
    // Whoever steers us sees the queue this way; the same cap as when handing over.
    let (ids, at) = queue_window(&state.queue, state.index.unwrap_or(0));
    if !ids.is_empty() {
        let entries: Vec<Value> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| json!({ "Id": id, "PlaylistItemId": format!("playlistItem{i}") }))
            .collect();
        body.insert("NowPlayingQueue".into(), Value::Array(entries));
        if state.index.is_some() {
            body.insert("PlaylistItemId".into(), json!(format!("playlistItem{at}")));
        }
    }
    Value::Object(body)
}

/// The body of "stopped": the position **before** stopping, no pause flag.
fn stopped_body(state: &PlaybackState) -> Value {
    let mut body = Map::new();
    body.insert("ItemId".into(), json!(state.track.id));
    body.insert("MediaSourceId".into(), json!(media_source(state)));
    if let Some(session) = &state.session {
        body.insert("PlaySessionId".into(), json!(session));
    }
    body.insert("PositionTicks".into(), json!(ticks(state.position_secs)));
    body.insert("Failed".into(), json!(false));
    Value::Object(body)
}

// ---------------------------------------------------------------- time

fn now_millis() -> UnixMillis {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// `2026-09-23T10:00:00Z`: how Jellyfin wants `datePlayed`.
fn iso8601(millis: UnixMillis) -> String {
    let secs = millis.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // Days since 1970-01-01 to the civil date (proleptic Gregorian).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = if month_part < 10 {
        month_part + 3
    } else {
        month_part - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // QuellenTests "Der Behälter nach Endung, sonst aus Jellyfins Liste"
    #[test]
    fn the_container_by_extension_else_from_jellyfins_list() {
        assert_eq!(
            container_of(Some("/m/a.FLAC"), Some("flac")).as_deref(),
            Some("flac")
        );
        assert_eq!(
            container_of(None, Some("mov,mp4,m4a,3gp,3g2,mj2")).as_deref(),
            Some("m4a")
        );
        assert_eq!(
            container_of(Some("/m/ohne-endung"), Some("ogg")).as_deref(),
            Some("ogg")
        );
        assert_eq!(container_of(None, None), None);
    }

    #[test]
    fn the_device_name_is_ascii() {
        assert_eq!(
            ascii_device_name("Pauls \u{2019}Kiste\u{2019}"),
            "Pauls 'Kiste'"
        );
        assert_eq!(ascii_device_name("B\u{fc}ro-Mac"), "Buro-Mac");
        assert_eq!(ascii_device_name("\u{1F4F1}"), "Device");
        assert_eq!(ascii_device_name("iPhone  15"), "iPhone 15");
    }

    #[test]
    fn dates_are_written_in_utc_and_read_back() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        for text in [
            "2026-09-23T10:00:00Z",
            "2024-02-29T23:59:59Z",
            "2000-03-01T00:00:00Z",
        ] {
            let at = millis(text).unwrap_or(0);
            assert_eq!(iso8601(at), text);
        }
    }

    #[test]
    fn the_queue_window_keeps_what_comes() {
        let ids: Vec<String> = (0..500).map(|i| i.to_string()).collect();
        let (window, at) = queue_window(&ids, 300);
        assert_eq!(window.len(), 200);
        assert_eq!(window.get(at).map(String::as_str), Some("300"));
        assert_eq!(at, 20);
        let (tail, at) = queue_window(&ids, 499);
        assert_eq!(tail.first().map(String::as_str), Some("300"));
        assert_eq!(tail.get(at).map(String::as_str), Some("499"));
        assert_eq!(queue_window(&ids[..3], 7), (ids[..3].to_vec(), 2));
        assert_eq!(queue_window(&[], 0), (Vec::new(), 0));
    }

    #[test]
    fn pictures_come_in_tiers() {
        assert_eq!(
            [1, 120, 121, 300, 450, 600, 999, 1000, 1001, 4000].map(image_tier),
            [120, 120, 300, 300, 600, 600, 1000, 1000, 1200, 1200]
        );
    }

    #[test]
    fn a_book_key_is_a_part_or_a_folder() {
        assert_eq!(BookKey::parse("teil:h3"), BookKey::Part("h3".into()));
        assert_eq!(BookKey::parse("h3"), BookKey::Part("h3".into()));
        assert_eq!(
            BookKey::parse("ordner:f|Der Sandmann"),
            BookKey::Folder {
                parent: "f".into(),
                album: Some("Der Sandmann".into())
            }
        );
        assert_eq!(
            BookKey::parse("ordner:f"),
            BookKey::Folder {
                parent: "f".into(),
                album: None
            }
        );
    }
}
