//! **`SubsonicMusic`: the [`MusicSource`] of a Navidrome / OpenSubsonic server**
//! (`SubsonicQuelle.swift`, `Serverschlange.swift`).
//!
//! Subsonic knows less than Jellyfin: no list of all tracks (the search with an empty term gives
//! them, page by page), no sort order for tracks, no audiobooks, no "unplayed" filter, and no play
//! report except `scrobble`. What is missing is told through [`Capabilities`]; a call the API
//! cannot do at all returns [`MusicError::Unsupported`], never a panic.
//!
//! The rules kept from the old app:
//!
//! * "Unplayed" is not asked of the server: the albums or tracks come page by page and are
//!   filtered here until the page is full; the next page counts on in the server's list.
//! * Top tracks of an artist are the own play counts: the artist's albums (the most played, at
//!   most 12), their tracks, ordered by `playCount`. `getTopSongs` asks Last.fm and knows nothing
//!   of the own plays.
//! * Instant mix: similar tracks; without them the artist's tracks shuffled (the first ten
//!   albums); without an artist a random pick of the genre.
//! * `musicFolderId` goes only on lists and the search (the client does that), a chosen library
//!   also drops what was remembered for the other one.
//! * Hearts for many tracks: `star`/`unstar` with at most 50 ids per call. Playlist edits go by
//!   position (descending when removing), moving rewrites the whole order.
//! * Scrobble: `submission=false` when a track starts, `submission=true` with the start time in
//!   milliseconds when it was heard.
//! * The saved queue (`getPlayQueue` / `savePlayQueue`) keeps at most 200 ids around the current
//!   track; whether it is worth an offer is `swiftly_queue::server_queue::offer_worthwhile`.
//! * Loudness comes from `replayGain`; covers are asked in the tiers 120, 300, 600 and 1000
//!   pixels, else 1200, so the image cache hits.
//! * Streaming: the file as it lies (`format=raw`) unless the device cannot play it or the
//!   network rule's limit is below it; then MP3 with `maxBitRate` and an estimated length.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use futures_util::future::{join, join_all};
use swiftly_net::HttpTransport;
use swiftly_queue::play_rule::{self, AudioFormat as RuleFormat, Conversion};
use swiftly_queue::server_queue::{HANDOVER_AT_MOST, window};
use swiftly_subsonic as sub;
use swiftly_subsonic::{
    AlbumList, MAX_PAGE, RandomSongsQuery, SearchQuery, StarTarget, StreamOptions, SubsonicClient,
    SubsonicError, Timestamp,
};

use crate::artist_names;
use crate::favourite_pick;
use crate::frequency::rank_by_frequency;
use crate::genre_mix::server_names;
use crate::genre_split::split_all;
use crate::ids::AccountKey;
use crate::lyrics::{LyricLine, Lyrics};
use crate::model::{
    Album, AlbumKind, Artist, ArtistRef, AudioFormat, Audiobook, Genre, ImageRef, Page, Playlist,
    SourceKind, Track, UnixMillis,
};
use crate::playlist_order;
use crate::release_kind::release_kind;
use crate::source::{
    AlbumDetail, AlbumSort, ArtistDetail, ArtistSort, AudiobookDetail, Capabilities,
    FavouriteTarget, ListQuery, LoginStatus, MixTarget, MusicError, MusicLibrary, MusicSource,
    NowPlaying, PlayKind, PlayReport, PlayRoute, PlaylistDetail, SearchResults, ServerQueue,
    TrackSort, Transcode,
};

type Result<T> = std::result::Result<T, MusicError>;

/// How long the list of artists and of playlists is remembered (they come whole, in one call).
const MEMO_TTL: Duration = Duration::from_secs(60);

/// The albums asked at the same time when a whole artist is read.
const CONCURRENT_ALBUMS: usize = favourite_pick::CONCURRENT;

/// A genre mix asks for at most this many server names; the server takes one per request.
const GENRE_NAMES_PER_MIX: usize = 40;

impl From<SubsonicError> for MusicError {
    fn from(error: SubsonicError) -> Self {
        match error {
            SubsonicError::Address | SubsonicError::NotSubsonic => Self::NotSubsonic,
            SubsonicError::Http(status) => Self::Http { status },
            SubsonicError::Server { code, message } => Self::Server {
                code: i32::try_from(code).unwrap_or(0),
                message,
            },
            SubsonicError::Decode(text) => Self::Decoding(text),
            SubsonicError::Transport(kind) => Self::Net(kind),
            SubsonicError::ApiKeyUnsupported => Self::Unsupported,
        }
    }
}

// ---------------------------------------------------------------- mapping

fn small(value: Option<i64>) -> Option<u32> {
    value.and_then(|n| u32::try_from(n).ok())
}

/// The server's own word for "this song has no lyrics" (code 70, or 404).
fn says_no_lyrics(e: &SubsonicError) -> bool {
    e.is_not_found() || matches!(e, SubsonicError::Http(404))
}

fn year_of(value: Option<i64>) -> Option<i32> {
    value.and_then(|n| i32::try_from(n).ok())
}

fn count_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn millis(time: Option<Timestamp>) -> Option<UnixMillis> {
    time.map(Timestamp::unix_millis)
}

/// The artists one by one: the server's list, else the single name, each split and without
/// duplicates (`Kuenstlernamen.liste`).
fn names_of(artists: &[sub::NamedRef], single: Option<&String>) -> Vec<String> {
    let raw: Vec<String> = if artists.is_empty() {
        single.cloned().into_iter().collect()
    } else {
        artists.iter().map(|a| a.name.clone()).collect()
    };
    artist_names::list(&raw)
}

/// The artists with their ids (OpenSubsonic only; older servers name one artist, whose id is
/// `artistId`).
fn refs_of(artists: &[sub::NamedRef]) -> Vec<ArtistRef> {
    artists
        .iter()
        .filter(|a| !a.id.is_empty() && !a.name.is_empty())
        .map(|a| ArtistRef::new(a.id.clone(), a.name.clone()))
        .collect()
}

/// What the server says about the kind of release, `releaseTypes` first, then the compilation flag.
pub(crate) fn album_kind(types: &[String], compilation: Option<bool>) -> Option<AlbumKind> {
    let has = |name: &str| types.iter().any(|t| t.eq_ignore_ascii_case(name));
    if has("ep") {
        Some(AlbumKind::Ep)
    } else if has("single") {
        Some(AlbumKind::Single)
    } else if has("live") {
        Some(AlbumKind::Live)
    } else if has("compilation") || compilation == Some(true) {
        Some(AlbumKind::Compilation)
    } else if has("album") {
        Some(AlbumKind::Album)
    } else {
        None
    }
}

/// Subsonic names no codec, only the extension. An `.m4a` with a bit depth is ALAC: Navidrome
/// sets the depth only for lossless files.
pub(crate) fn codec(suffix: Option<&str>, bit_depth: Option<i64>) -> Option<&'static str> {
    Some(match suffix? {
        "mp3" => "mp3",
        "flac" => "flac",
        "m4a" | "m4b" | "mp4" => {
            if bit_depth.is_some() {
                "alac"
            } else {
                "aac"
            }
        }
        "aac" => "aac",
        "alac" => "alac",
        "ogg" | "oga" => "vorbis",
        "opus" => "opus",
        "wav" | "aif" | "aiff" => "pcm",
        "wma" => "wmav2",
        "ape" => "ape",
        "wv" => "wavpack",
        "dsf" | "dff" => "dsd",
        _ => return None,
    })
}

/// `replayGain` as the queue crate's loudness; nothing without a value.
pub(crate) fn loudness_of(gain: Option<&sub::ReplayGain>) -> Option<crate::Loudness> {
    let gain = gain?;
    let loudness = crate::Loudness {
        // `fallbackGain` is for a track without a measured gain of its own.
        track: gain.track_gain.or_else(|| {
            gain.album_gain
                .is_none()
                .then_some(gain.fallback_gain)
                .flatten()
        }),
        album: gain.album_gain,
        track_peak: gain.track_peak,
        album_peak: gain.album_peak,
    };
    (!loudness.is_empty()).then_some(loudness)
}

pub(crate) fn album_from(a: &sub::Album) -> Album {
    let mut album = Album {
        id: a.id.clone(),
        title: a.name.clone(),
        artist: a.artist_line(),
        artists: names_of(&a.artists, a.artist.as_ref()),
        artist_refs: refs_of(&a.artists),
        artist_id: a
            .artist_id
            .clone()
            .or_else(|| a.artists.first().map(|r| r.id.clone())),
        year: year_of(a.year),
        release_date: None,
        label: None,
        genres: split_all(&a.all_genres()),
        track_count: small(a.song_count),
        duration_secs: a.duration.map(|d| d as f64),
        image: a.cover_art.as_ref().map(ImageRef::new),
        favourite: a.starred.is_some(),
        play_count: small(a.play_count),
        last_played: millis(a.played),
        added: millis(a.created),
        kind: album_kind(&a.release_types, a.is_compilation),
    };
    // When the server names no kind, the rule decides.
    album.kind = Some(release_kind(&album, &[]));
    album
}

pub(crate) fn track_from(s: &sub::Song) -> Track {
    let suffix = s.suffix.as_ref().map(|e| e.to_lowercase());
    let format = AudioFormat {
        codec: codec(suffix.as_deref(), s.bit_depth).map(str::to_owned),
        container: suffix.clone(),
        bitrate_kbps: small(s.bit_rate),
        bit_depth: small(s.bit_depth),
        sample_rate_hz: small(s.sampling_rate),
        channels: small(s.channel_count),
        mime: s.content_type.clone(),
    };
    Track {
        id: s.id.clone(),
        title: s.title.clone(),
        artist: s.artist_line(),
        artists: names_of(&s.artists, s.artist.as_ref()),
        artist_refs: refs_of(&s.artists),
        artist_id: s
            .artist_id
            .clone()
            .or_else(|| s.artists.first().map(|r| r.id.clone())),
        album: s.album.clone(),
        album_id: s.album_id.clone(),
        track_number: small(s.track),
        disc_number: small(s.disc_number),
        duration_secs: s.duration.map(|d| d as f64),
        image: s.cover_art.as_ref().map(ImageRef::new),
        favourite: s.starred.is_some(),
        play_count: small(s.play_count),
        format: Some(format),
        source_id: None,
        size_bytes: s.size.and_then(|n| u64::try_from(n).ok()),
        is_audiobook_part: s
            .kind
            .as_deref()
            .is_some_and(|k| k.eq_ignore_ascii_case("audiobook")),
        resume_secs: None,
        has_lyrics: None,
        genre: s.genre.clone(),
        year: year_of(s.year),
        gains: loudness_of(s.replay_gain.as_ref()),
    }
}

pub(crate) fn artist_from(a: &sub::Artist) -> Artist {
    let image = a.cover_art.as_ref().map(ImageRef::new);
    Artist {
        id: a.id.clone(),
        name: a.name.clone(),
        hero_image: image.clone(),
        image,
        album_count: small(a.album_count),
        favourite: a.starred.is_some(),
    }
}

pub(crate) fn playlist_from(p: &sub::Playlist) -> Playlist {
    Playlist {
        id: p.id.clone(),
        name: p.name.clone(),
        track_count: small(p.song_count),
        duration_secs: p.duration.map(|d| d as f64),
        image: p.cover_art.as_ref().map(ImageRef::new),
        changed: millis(p.changed.or(p.created)),
        favourite: false,
        owner: p.owner.clone(),
    }
}

fn album_list_of(sort: AlbumSort) -> AlbumList {
    match sort {
        AlbumSort::New => AlbumList::Newest,
        AlbumSort::Name => AlbumList::ByName,
        AlbumSort::Artist => AlbumList::ByArtist,
        // From "far in the future" down to 0: descending, the newest year first.
        AlbumSort::Year => AlbumList::ByYear { from: 9999, to: 0 },
        AlbumSort::RecentlyPlayed => AlbumList::Recent,
        AlbumSort::MostPlayed => AlbumList::Frequent,
        AlbumSort::Random => AlbumList::Random,
    }
}

/// The cover size that is asked: points x 3 rounded up land in the tiers 120, 300, 600 and 1000
/// pixels, anything larger in 1200. Few sizes, so the image cache hits.
pub(crate) fn cover_tier(edge: u32) -> u32 {
    [120, 300, 600, 1000]
        .into_iter()
        .find(|tier| edge <= *tier)
        .unwrap_or(1200)
}

/// Lower-case, without accents: "Bjork" finds "Björk" (`diacriticInsensitive`).
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            '\u{300}'..='\u{36f}' => {}
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'ď' | 'đ' => out.push('d'),
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => out.push('e'),
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => out.push('i'),
            'ł' => out.push('l'),
            'ñ' | 'ń' | 'ň' => out.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => out.push('o'),
            'ř' => out.push('r'),
            'ś' | 'š' | 'ş' => out.push('s'),
            'ť' => out.push('t'),
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ź' | 'ż' | 'ž' => out.push('z'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            other => out.push(other),
        }
    }
    out
}

/// One page cut out of a list the server gave whole.
fn slice_page<U, T>(all: Vec<U>, offset: usize, count: usize, map: impl Fn(U) -> T) -> Page<T> {
    let total = all.len();
    let items: Vec<T> = all.into_iter().skip(offset).take(count).map(map).collect();
    let next = offset + items.len();
    Page::new(items, Some(total), (next < total).then_some(next))
}

fn plays(count: Option<i64>) -> i64 {
    count.unwrap_or(0)
}

/// Whether a song of an artist's album is the artist's own (a compilation holds others').
fn is_by(song: &sub::Song, artist_id: &str) -> bool {
    song.artist_id.as_deref().is_none_or(|id| id == artist_id)
        || song.artists.iter().any(|a| a.id == artist_id)
}

fn next_random(state: &mut u64) -> u64 {
    // SplitMix64: small, and good enough to shuffle a mix.
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

// ---------------------------------------------------------------- the source

/// What the source remembers for a short time.
struct Memo {
    artists: Option<(Instant, Vec<sub::Artist>)>,
    playlists: Option<(Instant, Vec<sub::Playlist>)>,
    extensions: Option<HashSet<String>>,
    shuffle: u64,
}

/// One Subsonic / OpenSubsonic server of one account.
pub struct SubsonicMusic<T: HttpTransport> {
    client: SubsonicClient<T>,
    account: AccountKey,
    user_name: String,
    memo: Mutex<Memo>,
}

impl<T: HttpTransport> SubsonicMusic<T> {
    /// A source over a signed-in client (`SubsonicClient::connect`).
    pub fn new(client: SubsonicClient<T>) -> Self {
        let credentials = client.current_credentials();
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|d| u64::try_from(d.as_nanos()).ok())
            .unwrap_or(1);
        Self {
            account: AccountKey::new(credentials.server.as_str(), credentials.user.clone()),
            user_name: credentials.user,
            memo: Mutex::new(Memo {
                artists: None,
                playlists: None,
                extensions: None,
                shuffle: seed,
            }),
            client,
        }
    }

    /// The same source with a fixed seed for the instant mix's shuffle (tests).
    #[must_use]
    pub fn with_shuffle_seed(self, seed: u64) -> Self {
        self.memo().shuffle = seed;
        self
    }

    /// The client underneath, for what the trait does not cover (sign-in way, the transport).
    pub fn client(&self) -> &SubsonicClient<T> {
        &self.client
    }

    fn memo(&self) -> MutexGuard<'_, Memo> {
        self.memo.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn forget_artists(&self) {
        self.memo().artists = None;
    }

    fn forget_playlists(&self) {
        self.memo().playlists = None;
    }

    /// Reads the playlist right before it is changed by place: only when the server still holds
    /// the songs of `before`, in that order, do the places mean the same songs.
    async fn still_holds(&self, id: &str, before: &PlaylistDetail) -> Result<()> {
        let now = self.client.playlist(id).await?;
        let same = now
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .eq(before.tracks.iter().map(|t| t.id.as_str()));
        if same {
            Ok(())
        } else {
            Err(MusicError::playlist_changed())
        }
    }

    /// `getArtists` gives all at once: remembered for the pages after the first, so not every page asks again.
    /// `anew` asks the server in any case: a first page says what is there now, and whether the server answers at all.
    async fn all_artists(&self, anew: bool) -> Result<Vec<sub::Artist>> {
        let fresh = self
            .memo()
            .artists
            .as_ref()
            .filter(|(at, _)| !anew && at.elapsed() < MEMO_TTL)
            .map(|(_, list)| list.clone());
        if let Some(list) = fresh {
            return Ok(list);
        }
        let list = self.client.artists().await?;
        self.memo().artists = Some((Instant::now(), list.clone()));
        Ok(list)
    }

    async fn all_playlists(&self) -> Result<Vec<sub::Playlist>> {
        let fresh = self
            .memo()
            .playlists
            .as_ref()
            .filter(|(at, _)| at.elapsed() < MEMO_TTL)
            .map(|(_, list)| list.clone());
        if let Some(list) = fresh {
            return Ok(list);
        }
        let list = self.client.playlists().await?;
        self.memo().playlists = Some((Instant::now(), list.clone()));
        Ok(list)
    }

    /// The names of the OpenSubsonic extensions; remembered once the server has answered. An error is "not reached", which is
    /// not the same as "none".
    async fn ask_extension_names(&self) -> std::result::Result<HashSet<String>, SubsonicError> {
        if let Some(names) = self.memo().extensions.clone() {
            return Ok(names);
        }
        let list = self.client.extensions().await?;
        let names: HashSet<String> = list.into_iter().map(|e| e.name).collect();
        self.memo().extensions = Some(names.clone());
        Ok(names)
    }

    /// The tracks of each album, in the order of `ids`. A few at a time; an album that fails
    /// gives an empty list (one broken album must not lose the rest). When none came, that is the
    /// answer: "nothing here" would be wrong.
    async fn songs_of_albums(&self, ids: &[String]) -> Result<Vec<Vec<sub::Song>>> {
        let mut all = Vec::with_capacity(ids.len());
        let mut failed = Vec::new();
        for chunk in ids.chunks(CONCURRENT_ALBUMS) {
            let parts = join_all(
                chunk
                    .iter()
                    .map(|id| async move { self.client.album(id).await.map(|a| a.songs) }),
            )
            .await;
            for part in parts {
                all.push(part.unwrap_or_else(|error| {
                    failed.push(error);
                    Vec::new()
                }));
            }
        }
        match failed.pop() {
            Some(error) if failed.len() + 1 == ids.len() => Err(error.into()),
            _ => Ok(all),
        }
    }

    /// Similar tracks (Navidrome needs Last.fm for them and gives none without it); else the
    /// tracks of the artist's first ten albums, shuffled.
    async fn similar_or_artist(&self, artist_id: &str, count: usize) -> Result<Vec<sub::Song>> {
        let similar = self
            .client
            .similar_songs(artist_id, count_u32(count))
            .await
            .unwrap_or_default();
        if !similar.is_empty() {
            return Ok(similar);
        }
        let albums = self.client.artist(artist_id).await?.albums;
        let ids: Vec<String> = albums.iter().take(10).map(|a| a.id.clone()).collect();
        let songs: Vec<sub::Song> = self
            .songs_of_albums(&ids)
            .await?
            .into_iter()
            .flatten()
            .collect();
        let mut songs = self.shuffled(songs);
        songs.truncate(count);
        Ok(songs)
    }

    async fn random_of_genre(&self, genre: &str, count: usize) -> Result<Vec<sub::Song>> {
        Ok(self
            .client
            .random_songs(&RandomSongsQuery {
                count: count_u32(count),
                genre: Some(genre.to_owned()),
                ..RandomSongsQuery::default()
            })
            .await?)
    }

    /// Random songs of a genre known under each of `names`, a few requests at a time. A name that
    /// fails is skipped while another answers.
    async fn random_of_names(&self, names: &[String], count: usize) -> Result<Vec<sub::Song>> {
        // Very many names: a random part of them, so every one has its turn over time.
        let mut names = names.to_vec();
        if names.len() > GENRE_NAMES_PER_MIX {
            names = self.shuffled(names);
            names.truncate(GENRE_NAMES_PER_MIX);
        }
        let mut found = Vec::new();
        let mut answered = names.is_empty();
        let mut last_error = None;
        for chunk in names.chunks(CONCURRENT_ALBUMS) {
            for answer in join_all(chunk.iter().map(|n| self.random_of_genre(n, count))).await {
                match answer {
                    Ok(songs) => {
                        answered = true;
                        found.extend(songs);
                    }
                    Err(error) => last_error = Some(error),
                }
            }
        }
        if let (false, Some(error)) = (answered, last_error) {
            return Err(error);
        }
        let mut seen = HashSet::new();
        found.retain(|s| seen.insert(s.id.clone()));
        if names.len() > 1 {
            found = self.shuffled(found);
        }
        found.truncate(count);
        Ok(found)
    }

    fn shuffled<I>(&self, mut items: Vec<I>) -> Vec<I> {
        let mut memo = self.memo();
        for i in (1..items.len()).rev() {
            let j = usize::try_from(next_random(&mut memo.shuffle) % (i as u64 + 1)).unwrap_or(0);
            items.swap(i, j);
        }
        items
    }

    /// The route for a file that is played as it is.
    fn direct_route(&self, track: &Track, address: swiftly_net::Url) -> PlayRoute {
        PlayRoute {
            address: address.to_string(),
            mime: direct_mime(track),
            kind: PlayKind::Direct,
            format: track.format.clone(),
            transcode: None,
            session: None,
        }
    }

    /// The route for a conversion: MP3 with a top rate and an estimated length, so the player
    /// has a duration and a seek bar.
    fn converted_route(&self, track: &Track, conversion: &Conversion) -> Option<PlayRoute> {
        let rate = u32::try_from(conversion.bitrate).ok()?;
        let options = StreamOptions {
            format: Some(conversion.codec.clone()),
            max_bit_rate: Some(rate),
            estimate_content_length: true,
        };
        let address = self.client.stream_url(&track.id, &options).ok()?;
        Some(PlayRoute {
            address: address.to_string(),
            mime: Some("audio/mpeg".to_owned()),
            kind: PlayKind::Transcoded,
            format: track.format.clone(),
            transcode: Some(Transcode {
                codec: conversion.codec.clone(),
                bitrate_kbps: rate,
            }),
            session: None,
        })
    }
}

fn rule_format(format: Option<&AudioFormat>) -> Option<RuleFormat> {
    format.map(|f| RuleFormat {
        codec: f.codec.clone(),
        container: f.container.clone(),
        bitrate: f.bitrate_kbps.map(i64::from),
        bit_depth: f.bit_depth.map(i64::from),
        sample_rate: f.sample_rate_hz.map(i64::from),
        channels: f.channels.map(i64::from),
        mime: f.mime.clone(),
    })
}

/// The media type for engines that cannot tell from `stream.view`: the server's, else by extension.
fn direct_mime(track: &Track) -> Option<String> {
    let format = track.format.as_ref()?;
    if let Some(mime) = format.mime.as_deref().filter(|m| m.starts_with("audio/")) {
        return Some(mime.to_owned());
    }
    play_rule::mime_for_container(format.container.as_deref()).map(str::to_owned)
}

impl<T: HttpTransport + 'static> SubsonicMusic<T> {
    /// Random songs of the genre `name` or, for a text of several, of any of them.
    async fn random_like_genre(&self, name: &str, count: usize) -> Result<Vec<sub::Song>> {
        let genres = self.genres().await.unwrap_or_default();
        self.random_of_names(&server_names(&genres, name), count)
            .await
    }
}

#[async_trait]
impl<T: HttpTransport + 'static> MusicSource for SubsonicMusic<T> {
    fn kind(&self) -> SourceKind {
        SourceKind::Subsonic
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
            track_sorts: vec![TrackSort::Name, TrackSort::Random],
            artist_favourites: true,
            playlist_favourites: false,
            server_queue: true,
        }
    }

    // ------------------------------------------------------------ library

    async fn albums(&self, query: ListQuery<AlbumSort>) -> Result<Page<Album>> {
        let ListQuery {
            sort,
            filter,
            offset,
            count,
        } = query;
        let list = if filter.only_favourites {
            AlbumList::Starred
        } else {
            album_list_of(sort)
        };
        if !filter.only_unheard {
            let albums = self
                .client
                .album_list(&list, count_u32(count), count_u32(offset))
                .await?;
            let items = albums.iter().map(album_from).collect();
            return Ok(Page::window(items, offset, count, None));
        }
        // Subsonic has no "unheard": fetch page after page and sort out here until the page is
        // full. `next_offset` then counts on in the server's list, not in the filtered one.
        let step = count.max(100).min(usize::try_from(MAX_PAGE).unwrap_or(500));
        let mut found = Vec::new();
        let mut at = offset;
        while found.len() < count {
            let albums = self
                .client
                .album_list(&list, count_u32(step), count_u32(at))
                .await?;
            at += albums.len();
            found.extend(
                albums
                    .iter()
                    .filter(|a| plays(a.play_count) == 0 && a.played.is_none())
                    .map(album_from),
            );
            if albums.len() < step {
                return Ok(Page::new(found, None, None));
            }
        }
        Ok(Page::new(found, None, Some(at)))
    }

    async fn artists(&self, query: ListQuery<ArtistSort>) -> Result<Page<Artist>> {
        let mut all = self.all_artists(query.offset == 0).await?;
        if query.filter.only_favourites {
            all.retain(|a| a.starred.is_some());
        }
        Ok(slice_page(all, query.offset, query.count, |a| {
            artist_from(&a)
        }))
    }

    async fn playlists(&self) -> Result<Vec<Playlist>> {
        let list = self.client.playlists().await?;
        self.memo().playlists = Some((Instant::now(), list.clone()));
        Ok(list.iter().map(playlist_from).collect())
    }

    async fn tracks(&self, query: ListQuery<TrackSort>) -> Result<Page<Track>> {
        let ListQuery {
            sort,
            filter,
            offset,
            count,
        } = query;
        if filter.only_favourites {
            let mut songs = self.client.starred().await?.songs;
            songs.retain(|s| !filter.only_unheard || plays(s.play_count) == 0);
            return Ok(slice_page(songs, offset, count, |s| track_from(&s)));
        }
        if sort == TrackSort::Random {
            let songs = self
                .client
                .random_songs(&RandomSongsQuery {
                    count: count_u32(count),
                    ..RandomSongsQuery::default()
                })
                .await?;
            return Ok(Page::new(
                songs.iter().map(track_from).collect(),
                None,
                None,
            ));
        }
        // All tracks: the search with an empty term, page by page.
        let step = if filter.only_unheard {
            count.max(200)
        } else {
            count
        };
        let mut found = Vec::new();
        let mut at = offset;
        let mut previous_first: Option<String> = None;
        loop {
            let result = self
                .client
                .search(&SearchQuery {
                    artist_count: 0,
                    album_count: 0,
                    song_count: count_u32(step),
                    song_offset: count_u32(at),
                    ..SearchQuery::new("")
                })
                .await?;
            let songs = result.songs;
            at += songs.len();
            found.extend(
                songs
                    .iter()
                    .filter(|s| !filter.only_unheard || plays(s.play_count) == 0)
                    .map(track_from),
            );
            // A server that ignores the offset would give the same page for ever.
            let first = songs.first().map(|s| s.id.clone());
            if songs.len() < step || (first.is_some() && first == previous_first) {
                return Ok(Page::new(found, None, None));
            }
            previous_first = first;
            if found.len() >= count {
                break;
            }
        }
        Ok(Page::new(found, None, Some(at)))
    }

    async fn genres(&self) -> Result<Vec<Genre>> {
        let genres = self.client.genres().await?;
        Ok(crate::genre_merge::merge_genres(
            genres
                .iter()
                .map(|g| Genre {
                    name: g.name.clone(),
                    album_count: small(g.album_count),
                    track_count: small(g.song_count),
                    image: None,
                    ..Genre::default()
                })
                .collect::<Vec<_>>(),
        ))
    }

    async fn audiobooks(&self) -> Result<Vec<Audiobook>> {
        Ok(Vec::new())
    }

    async fn has_audiobooks(&self) -> bool {
        false
    }

    // ------------------------------------------------------------ pages

    async fn album(&self, id: &str) -> Result<AlbumDetail> {
        let a = self.client.album(id).await?;
        let mut album = album_from(&a);
        let tracks: Vec<Track> = a.songs.iter().map(track_from).collect();
        if album.track_count.is_none() {
            album.track_count = Some(count_u32(tracks.len()));
        }
        Ok(AlbumDetail { album, tracks })
    }

    async fn artist(&self, id: &str) -> Result<ArtistDetail> {
        let found = self.client.artist(id).await?;
        let mut albums: Vec<Album> = found.albums.iter().map(album_from).collect();
        albums.sort_by_key(|a| Reverse(a.year.unwrap_or(0)));
        let mut artist = artist_from(&found.artist);
        artist.album_count = Some(count_u32(albums.len()));
        let track_counts: Vec<u32> = found
            .albums
            .iter()
            .filter_map(|a| small(a.song_count))
            .collect();
        let genres: Vec<String> = albums.iter().flat_map(|a| a.genres.clone()).collect();
        // The biography is a nicety: a server without one (or a failing call) leaves it out.
        let about = self
            .client
            .artist_biography(id)
            .await
            .ok()
            .flatten()
            .as_deref()
            .and_then(crate::source::plain_biography);
        Ok(ArtistDetail {
            about,
            artist,
            albums,
            track_count: (!track_counts.is_empty()).then(|| track_counts.iter().sum()),
            genres: rank_by_frequency(&genres),
        })
    }

    async fn top_tracks(&self, artist: &Artist, count: usize) -> Result<Vec<Track>> {
        let mut albums = self.client.artist(&artist.id).await?.albums;
        albums.sort_by_key(|a| Reverse(plays(a.play_count)));
        albums.truncate(12);
        let ids: Vec<String> = albums
            .iter()
            .filter(|a| a.play_count.unwrap_or(1) > 0)
            .map(|a| a.id.clone())
            .collect();
        let mut songs: Vec<sub::Song> = self
            .songs_of_albums(&ids)
            .await?
            .into_iter()
            .flatten()
            .filter(|s| plays(s.play_count) > 0 && is_by(s, &artist.id))
            .collect();
        songs.sort_by_key(|s| Reverse(plays(s.play_count)));
        songs.truncate(count);
        Ok(songs.iter().map(track_from).collect())
    }

    async fn all_tracks(&self, artist: &Artist) -> Result<Vec<Track>> {
        let mut albums = self.client.artist(&artist.id).await?.albums;
        albums.sort_by_key(|a| Reverse(a.year.unwrap_or(0)));
        let ids: Vec<String> = albums.iter().map(|a| a.id.clone()).collect();
        Ok(self
            .songs_of_albums(&ids)
            .await?
            .iter()
            .flatten()
            .map(track_from)
            .collect())
    }

    async fn playlist(&self, id: &str) -> Result<PlaylistDetail> {
        let p = self.client.playlist(id).await?;
        let mut playlist = playlist_from(&p);
        let tracks: Vec<Track> = p.songs.iter().map(track_from).collect();
        // Fewer songs than the server counts: its count stays (see the Jellyfin source).
        if !tracks.is_empty() {
            playlist.track_count = playlist.track_count.max(Some(count_u32(tracks.len())));
        }
        Ok(PlaylistDetail::with_positions(playlist, tracks))
    }

    async fn audiobook(&self, _id: &str) -> Result<AudiobookDetail> {
        Err(MusicError::Unsupported)
    }

    // ------------------------------------------------------------ start page

    async fn recently_added(&self, count: usize) -> Result<Vec<Album>> {
        let albums = self
            .client
            .album_list(&AlbumList::Newest, count_u32(count), 0)
            .await?;
        Ok(albums.iter().map(album_from).collect())
    }

    async fn recently_played(&self, count: usize) -> Result<Vec<Album>> {
        let albums = self
            .client
            .album_list(&AlbumList::Recent, count_u32(count), 0)
            .await?;
        Ok(albums.iter().map(album_from).collect())
    }

    async fn frequent_albums(&self, count: usize) -> Result<Vec<Album>> {
        let albums = self
            .client
            .album_list(&AlbumList::Frequent, count_u32(count), 0)
            .await?;
        Ok(albums.iter().map(album_from).collect())
    }

    async fn instant_mix(&self, target: &MixTarget, count: usize) -> Result<Vec<Track>> {
        let mut found: Vec<sub::Song> = Vec::new();
        match target {
            MixTarget::Genre(name) => found = self.random_of_genre(name, count).await?,
            MixTarget::Artist { id, .. } => found = self.similar_or_artist(id, count).await?,
            MixTarget::Album(album) => {
                if let Some(id) = &album.artist_id {
                    found = self.similar_or_artist(id, count).await?;
                }
                if found.is_empty()
                    && let Some(genre) = album.genres.first()
                {
                    found = self.random_like_genre(genre, count).await?;
                }
            }
            MixTarget::Track(track) => return self.similar_songs(track, count).await,
            MixTarget::Playlist(playlist) => {
                let songs = self.client.playlist(&playlist.id).await?.songs;
                let artist_ids: Vec<String> =
                    songs.iter().filter_map(|s| s.artist_id.clone()).collect();
                if let Some(top) = rank_by_frequency(&artist_ids).into_iter().next() {
                    found = self
                        .client
                        .similar_songs(&top, count_u32(count))
                        .await
                        .unwrap_or_default();
                }
                if found.is_empty() {
                    found = self.shuffled(songs);
                }
            }
        }
        // No doubles.
        let mut seen = HashSet::new();
        Ok(found
            .into_iter()
            .filter(|s| seen.insert(s.id.clone()))
            .take(count)
            .map(|s| track_from(&s))
            .collect())
    }

    async fn genre_songs(&self, names: &[String], count: usize) -> Result<Vec<Track>> {
        let found = self.random_of_names(names, count).await?;
        Ok(found.iter().map(track_from).collect())
    }

    async fn similar_songs(&self, track: &Track, count: usize) -> Result<Vec<Track>> {
        // The song itself leads; its album page is the one place that gives it back in full.
        let front = match &track.album_id {
            Some(album_id) => self
                .client
                .album(album_id)
                .await
                .ok()
                .and_then(|a| a.songs.into_iter().find(|s| s.id == track.id)),
            None => None,
        };
        let mut found = self
            .client
            .similar_songs_to_song(&track.id, count_u32(count))
            .await
            .unwrap_or_default();
        if found.is_empty()
            && let Some(id) = &track.artist_id
        {
            found = self.similar_or_artist(id, count).await?;
        }
        if found.is_empty()
            && let Some(genre) = &track.genre
        {
            found = self.random_like_genre(genre, count).await?;
        }
        // The song leads, from its album's answer when there is one, else as it was given.
        let lead = front.as_ref().map_or_else(|| track.clone(), track_from);
        let mut seen = HashSet::from([lead.id.clone()]);
        let mut mix = vec![lead];
        mix.extend(
            found
                .iter()
                .filter(|s| seen.insert(s.id.clone()))
                .map(track_from),
        );
        mix.truncate(count);
        Ok(mix)
    }

    // ------------------------------------------------------------ search, lyrics, hearts

    async fn similar_artists(&self, artist_id: &str, count: usize) -> Result<Vec<Artist>> {
        let similar = self
            .client
            .similar_artists(artist_id, count_u32(count))
            .await?;
        Ok(similar.iter().map(artist_from).collect())
    }

    async fn appearances(&self, artist: &Artist, count: usize) -> Result<Vec<Track>> {
        let query = SearchQuery {
            artist_count: 0,
            album_count: 0,
            song_count: count_u32(count.saturating_mul(4).max(50)),
            ..SearchQuery::new(&artist.name)
        };
        let found = self.client.search(&query).await?;
        Ok(found
            .songs
            .iter()
            .filter(|s| {
                s.artist_id.as_deref() == Some(artist.id.as_str())
                    || s.artists.iter().any(|a| a.id == artist.id)
            })
            .take(count)
            .map(track_from)
            .collect())
    }

    async fn search(&self, term: &str) -> Result<SearchResults> {
        let query = SearchQuery {
            artist_count: 6,
            album_count: 12,
            song_count: 25,
            ..SearchQuery::new(term)
        };
        // `search3` does not search playlists: they come from the own list.
        let needle = fold(term);
        let lists = async {
            if needle.is_empty() {
                Vec::new()
            } else {
                self.all_playlists().await.unwrap_or_default()
            }
        };
        let (found, lists) = join(self.client.search(&query), lists).await;
        let found = found?;
        Ok(SearchResults {
            tracks: found.songs.iter().map(track_from).collect(),
            albums: found.albums.iter().map(album_from).collect(),
            artists: found.artists.iter().map(artist_from).collect(),
            playlists: lists
                .iter()
                .filter(|p| fold(&p.name).contains(&needle))
                .take(8)
                .map(playlist_from)
                .collect(),
        })
    }

    async fn lyrics(&self, track: &Track) -> Result<Option<Lyrics>> {
        // Timed, when the server can (OpenSubsonic `songLyrics`), else the old way by artist and
        // title. That can be timed too: some servers return the content of an `.lrc` there.
        // Both are asked at once: a song without structured lyrics needs the old call anyway,
        // and one round trip less shows on every song a remote server has no text for.
        // A call that did not get through is an error and never "no lyrics": that answer is kept.
        let structured = async {
            let names = match self.ask_extension_names().await {
                Ok(names) => names,
                Err(e @ (SubsonicError::Transport(_) | SubsonicError::Http(500..))) => {
                    return Err(e);
                }
                // A server that does not know the call has no extensions.
                Err(_) => HashSet::new(),
            };
            if !names.contains(sub::Extension::SONG_LYRICS) {
                return Ok(None);
            }
            let texts = match self.client.lyrics_by_song_id(&track.id).await {
                Ok(texts) => texts,
                Err(e) if says_no_lyrics(&e) => return Ok(None),
                Err(e) => return Err(e),
            };
            let Some(text) = texts.iter().find(|t| t.synced).or_else(|| texts.first()) else {
                return Ok(None);
            };
            let lines = text
                .lines
                .iter()
                .map(|line| {
                    // The offset is added to the start: -100 means 0.1 s later.
                    let time = text
                        .synced
                        .then_some(line.start)
                        .flatten()
                        .map(|start| (start - text.offset).max(0) as f64 / 1000.0);
                    LyricLine::new(time, line.value.clone())
                })
                .collect();
            let lyrics = Lyrics::new(lines);
            Ok((!lyrics.is_empty()).then_some(lyrics))
        };
        let legacy = async {
            let artist = track.artist.as_deref().filter(|a| !a.is_empty())?;
            Some(self.client.lyrics(artist, &track.title).await)
        };
        let (structured, legacy) = join(structured, legacy).await;
        if let Ok(Some(lyrics)) = structured {
            return Ok(Some(lyrics));
        }
        let old = match legacy {
            None | Some(Ok(None)) => None,
            Some(Ok(Some(old))) => {
                Some(Lyrics::parse_lrc(&old.value)).filter(|lyrics| !lyrics.is_empty())
            }
            // "No lyrics" is no error.
            Some(Err(e)) if says_no_lyrics(&e) => None,
            Some(Err(e)) => return Err(e.into()),
        };
        match (old, structured) {
            (None, Err(e)) => Err(e.into()),
            (old, _) => Ok(old),
        }
    }

    async fn set_favourite(&self, target: &FavouriteTarget, on: bool) -> Result<()> {
        let star = match target {
            FavouriteTarget::Track(id) => StarTarget::Song(id.clone()),
            FavouriteTarget::Album(id) => StarTarget::Album(id.clone()),
            FavouriteTarget::Artist(id) => StarTarget::Artist(id.clone()),
            // Subsonic has no favourite playlists (see `Capabilities::playlist_favourites`).
            FavouriteTarget::Playlist(_) => return Err(MusicError::Unsupported),
        };
        self.client.star(&star, on).await?;
        self.forget_artists();
        Ok(())
    }

    /// `star` takes many `id`: at most 50 per call, to keep the address short.
    async fn set_favourites(&self, ids: &[String], on: bool) -> Result<()> {
        for batch in favourite_pick::bundles(ids, favourite_pick::PER_CALL) {
            self.client.star_songs(&batch, on).await?;
        }
        self.forget_artists();
        Ok(())
    }

    async fn favourite_tracks(&self) -> Result<Vec<Track>> {
        let starred = self.client.starred().await?;
        Ok(starred.songs.iter().map(track_from).collect())
    }

    // ------------------------------------------------------------ playback

    fn play_route(
        &self,
        track: &Track,
        _session: &str,
        max_kbps: Option<u32>,
    ) -> Option<PlayRoute> {
        let format = rule_format(track.format.as_ref());
        match play_rule::conversion_with_limit(format.as_ref(), max_kbps.map(i64::from)) {
            Some(conversion) => self.converted_route(track, &conversion),
            None => {
                let address = self
                    .client
                    .stream_url(&track.id, &StreamOptions::raw())
                    .ok()?;
                Some(self.direct_route(track, address))
            }
        }
    }

    fn converted_play_route(
        &self,
        track: &Track,
        _session: &str,
        max_kbps: Option<u32>,
    ) -> Option<PlayRoute> {
        let conversion = Conversion {
            codec: "mp3".to_owned(),
            bitrate: i64::from(max_kbps.unwrap_or(320).min(320)),
        };
        self.converted_route(track, &conversion)
    }

    fn sonos_route(&self, track: &Track) -> Option<PlayRoute> {
        // Only with a token: the password fallback would put the password into the address, and
        // the Sonos app shows that address to everyone.
        if self.client.mode() != swiftly_subsonic::AuthMode::Token {
            return None;
        }
        match crate::sonos::rules::conversion(track.format.as_ref()) {
            Some(conversion) => self.converted_route(track, &conversion),
            None => {
                let address = self
                    .client
                    .stream_url(&track.id, &StreamOptions::raw())
                    .ok()?;
                Some(self.direct_route(track, address))
            }
        }
    }

    fn download_route(&self, track: &Track, max_kbps: Option<u32>) -> Option<PlayRoute> {
        let format = rule_format(track.format.as_ref());
        match play_rule::conversion_with_limit(format.as_ref(), max_kbps.map(i64::from)) {
            Some(conversion) => self.converted_route(track, &conversion),
            None => {
                let address = self.client.download_url(&track.id).ok()?;
                Some(self.direct_route(track, address))
            }
        }
    }

    async fn report(&self, report: PlayReport) {
        // A failed report is lost on purpose: the heard-count goes through `scrobble`, which
        // reports its error so the player can queue it.
        match report {
            PlayReport::Started(state) => {
                let _ = self.client.scrobble(&state.track.id, None, false).await;
            }
            PlayReport::Heard { track, started } => {
                let _ = self
                    .client
                    .scrobble(&track.id, Some(Timestamp::from_unix_millis(started)), true)
                    .await;
            }
            PlayReport::Progress(_) | PlayReport::Stopped(_) => {}
        }
    }

    async fn scrobble(&self, track: &Track, started: UnixMillis, _late: bool) -> Result<()> {
        self.client
            .scrobble(&track.id, Some(Timestamp::from_unix_millis(started)), true)
            .await?;
        Ok(())
    }

    async fn server_queue(&self) -> Result<Option<ServerQueue>> {
        let Some(queue) = self.client.play_queue().await? else {
            return Ok(None);
        };
        let tracks: Vec<Track> = queue.songs.iter().map(track_from).collect();
        // A current id that is not in the list means the first one.
        let current = queue
            .current
            .filter(|id| tracks.iter().any(|t| &t.id == id))
            .or_else(|| tracks.first().map(|t| t.id.clone()));
        Ok(Some(ServerQueue {
            tracks,
            current,
            position_ms: u64::try_from(queue.position).unwrap_or(0),
            user: queue.username,
            changed: millis(queue.changed),
            changed_by: queue.changed_by,
        }))
    }

    async fn now_playing(&self) -> Result<Vec<NowPlaying>> {
        let entries = self.client.now_playing().await?;
        Ok(entries
            .iter()
            .map(|e| NowPlaying {
                track: track_from(&e.song),
                user: e.username.clone(),
                client: e.player_name.clone(),
                client_id: e.player_id.clone(),
                minutes_ago: u32::try_from(e.minutes_ago).unwrap_or(0),
            })
            .collect())
    }

    /// At most 200 ids around the current track: the ids stand in the address.
    async fn save_server_queue(
        &self,
        track_ids: &[String],
        current: Option<&str>,
        position_ms: u64,
    ) -> Result<()> {
        let from = current
            .and_then(|c| track_ids.iter().position(|id| id == c))
            .unwrap_or(0);
        let (part, _) = window(track_ids, from, HANDOVER_AT_MOST);
        let position = i64::try_from(position_ms).unwrap_or(i64::MAX);
        self.client
            .save_play_queue(&part, current, position)
            .await?;
        Ok(())
    }

    // ------------------------------------------------------------ playlists

    /// Creates the playlist with the first 50 tracks and adds the rest in bundles of 50: the ids
    /// stand in the address.
    async fn create_playlist(&self, name: &str, tracks: &[Track]) -> Result<Playlist> {
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        let mut bundles = playlist_order::standard_bundles(&ids).into_iter();
        let first = bundles.next().unwrap_or_default();
        let playlist = match self.client.create_playlist(name, &first).await? {
            Some(playlist) => playlist,
            None => {
                // Older servers say only "ok": the newest playlist of that name is it.
                let list = self.client.playlists().await?;
                list.into_iter()
                    .filter(|p| p.name == name)
                    .max_by_key(|p| millis(p.created))
                    .ok_or(MusicError::Server {
                        code: 70,
                        message: None,
                    })?
            }
        };
        for rest in bundles {
            self.client.add_to_playlist(&playlist.id, &rest).await?;
        }
        self.forget_playlists();
        let mut created = playlist_from(&playlist);
        created.track_count = Some(count_u32(tracks.len()));
        Ok(created)
    }

    async fn rename_playlist(&self, id: &str, name: &str) -> Result<()> {
        self.client.rename_playlist(id, name).await?;
        self.forget_playlists();
        Ok(())
    }

    async fn delete_playlist(&self, id: &str) -> Result<()> {
        self.client.delete_playlist(id).await?;
        self.forget_playlists();
        Ok(())
    }

    async fn append_to_playlist(&self, id: &str, tracks: &[Track]) -> Result<()> {
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        for bundle in playlist_order::standard_bundles(&ids) {
            self.client.add_to_playlist(id, &bundle).await?;
        }
        self.forget_playlists();
        Ok(())
    }

    /// **Descending**: the positions count in the list as it was loaded; a server that removes
    /// one after the other would hit the wrong ones going up.
    async fn remove_from_playlist(
        &self,
        id: &str,
        positions: &[usize],
        before: &PlaylistDetail,
    ) -> Result<()> {
        self.still_holds(id, before).await?;
        let mut places: Vec<u32> = positions
            .iter()
            .filter_map(|p| u32::try_from(*p).ok())
            .collect();
        places.sort_unstable_by(|a, b| b.cmp(a));
        places.dedup();
        self.client.remove_from_playlist(id, &places).await?;
        self.forget_playlists();
        Ok(())
    }

    /// Subsonic cannot move: the whole order is written anew.
    async fn move_in_playlist(
        &self,
        id: &str,
        from: usize,
        to: usize,
        before: &PlaylistDetail,
    ) -> Result<()> {
        self.still_holds(id, before).await?;
        let moved = playlist_order::moved(&before.tracks, from, to);
        let ids: Vec<String> = moved.iter().map(|t| t.id.clone()).collect();
        self.client.rewrite_playlist(id, &ids).await?;
        Ok(())
    }

    // ------------------------------------------------------------ libraries

    async fn libraries(&self) -> Result<Vec<MusicLibrary>> {
        let folders = self.client.music_folders().await?;
        Ok(folders
            .into_iter()
            .map(|f| MusicLibrary {
                id: f.id,
                name: f.name,
            })
            .collect())
    }

    fn selected_library(&self) -> Option<String> {
        self.client.music_folder()
    }

    fn select_library(&self, id: Option<String>) {
        self.client.set_music_folder(id);
        // The artists of the other library must not be paged from.
        self.forget_artists();
    }

    // ------------------------------------------------------------ pictures

    fn image_url(&self, image: &ImageRef, edge: u32) -> Option<String> {
        let url = self
            .client
            .cover_art_url(&image.id, Some(cover_tier(edge)))
            .ok()?;
        Some(url.to_string())
    }

    fn hero_image_url(&self, image: &ImageRef, width: u32) -> Option<String> {
        self.image_url(image, width)
    }

    fn profile_image_url(&self, _edge: u32) -> Option<String> {
        Some(self.client.avatar_url().ok()?.to_string())
    }

    async fn sign_out(&self) {}

    /// `ping` with the stored sign-in: Subsonic has no token that expires, but a password that
    /// can change.
    async fn check_login(&self) -> LoginStatus {
        match self.client.ping().await {
            Ok(_) => LoginStatus::Valid,
            Err(e) => LoginStatus::from_error(&MusicError::from(e)),
        }
    }

    async fn probe(&self) -> Result<String> {
        let info = self.client.ping().await.map_err(MusicError::from)?;
        Ok(info.display_name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // "Eine .m4a mit Bittiefe ist ALAC"
    #[test]
    fn an_m4a_with_bit_depth_is_alac() {
        assert_eq!(codec(Some("m4a"), Some(24)), Some("alac"));
        assert_eq!(codec(Some("m4a"), None), Some("aac"));
        assert_eq!(codec(Some("ogg"), None), Some("vorbis"));
        assert_eq!(codec(Some("xyz"), None), None);
        assert_eq!(codec(None, None), None);
    }

    // "Subsonic: releaseTypes vor der Regel, ohne Angabe die Regel" + "Favoriten mit Veroeffentlichungsart"
    #[test]
    fn release_types_come_before_the_rule() {
        let types = |t: &[&str]| t.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(album_kind(&types(&["album"]), None), Some(AlbumKind::Album));
        assert_eq!(album_kind(&types(&[]), None), None);
        assert_eq!(
            album_kind(&types(&["EP"]), Some(false)),
            Some(AlbumKind::Ep)
        );
        assert_eq!(
            album_kind(&types(&[]), Some(true)),
            Some(AlbumKind::Compilation)
        );
        assert_eq!(
            album_kind(&types(&["Live", "Album"]), None),
            Some(AlbumKind::Live)
        );
    }

    // "Subsonic: replayGain wird zur Lautheit, ohne Werte zu nichts"
    #[test]
    fn replay_gain_becomes_loudness_and_nothing_without_values() {
        assert_eq!(loudness_of(None), None);
        assert_eq!(loudness_of(Some(&sub::ReplayGain::default())), None);
        let gain = sub::ReplayGain {
            track_gain: Some(-6.5),
            album_peak: Some(0.9),
            ..sub::ReplayGain::default()
        };
        let loudness = loudness_of(Some(&gain)).expect("loudness");
        assert_eq!(loudness.track, Some(-6.5));
        assert_eq!(loudness.album, None);
        assert_eq!(loudness.album_peak, Some(0.9));
    }

    #[test]
    fn covers_are_asked_in_five_sizes() {
        for (edge, tier) in [
            (0, 120),
            (100, 120),
            (120, 120),
            (121, 300),
            (300, 300),
            (450, 600),
            (600, 600),
            (900, 1000),
            (1000, 1000),
            (1001, 1200),
            (4000, 1200),
        ] {
            assert_eq!(cover_tier(edge), tier, "edge {edge}");
        }
    }

    #[test]
    fn folding_ignores_case_and_accents() {
        assert_eq!(fold("Björk"), "bjork");
        assert_eq!(fold("Beyoncé"), "beyonce");
        assert_eq!(fold("Straße"), "strasse");
        assert_eq!(fold("e\u{301}"), "e");
        assert!(fold("NACHTFAHRT mix").contains(&fold("nachtfahrt")));
    }

    #[test]
    fn a_page_cut_from_a_whole_list_knows_where_it_goes_on() {
        let page = slice_page((0..10).collect(), 0, 4, |n| n);
        assert_eq!(
            (page.items, page.total, page.next_offset),
            (vec![0, 1, 2, 3], Some(10), Some(4))
        );
        let page = slice_page((0..10).collect(), 8, 4, |n| n);
        assert_eq!((page.items, page.next_offset), (vec![8, 9], None));
        assert!(slice_page(Vec::<u8>::new(), 0, 4, |n| n).items.is_empty());
    }

    #[test]
    fn errors_map_by_cause() {
        let code = |c| MusicError::from(SubsonicError::server(c));
        assert_eq!(
            code(70),
            MusicError::Server {
                code: 70,
                message: None
            }
        );
        assert_eq!(
            MusicError::from(SubsonicError::Http(503)),
            MusicError::Http { status: 503 }
        );
        assert_eq!(
            MusicError::from(SubsonicError::NotSubsonic),
            MusicError::NotSubsonic
        );
        assert_eq!(
            MusicError::from(SubsonicError::ApiKeyUnsupported),
            MusicError::Unsupported
        );
        assert_eq!(LoginStatus::from_error(&code(40)), LoginStatus::Invalid);
    }

    #[test]
    fn the_shuffle_is_a_permutation_and_repeatable_with_a_seed() {
        let make = || {
            SubsonicMusic::new(SubsonicClient::new(
                swiftly_net::MockTransport::new(),
                sub::Credentials::new("https://m.example", "u", "p").expect("credentials"),
            ))
            .with_shuffle_seed(7)
        };
        let a = make().shuffled((0..20).collect::<Vec<_>>());
        let b = make().shuffled((0..20).collect::<Vec<_>>());
        assert_eq!(a, b);
        assert_ne!(a, (0..20).collect::<Vec<_>>());
        let mut sorted = a;
        sorted.sort_unstable();
        assert_eq!(sorted, (0..20).collect::<Vec<_>>());
    }
}
