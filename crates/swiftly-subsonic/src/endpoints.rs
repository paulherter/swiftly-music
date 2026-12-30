//! The endpoints the Swift client calls, plus the media address builders.

use serde_json::Value;
use swiftly_net::{HttpTransport, Url};

use crate::address::{Param, param};
use crate::client::{EXTENSIONS, SubsonicClient};
use crate::envelope::Shape;
use crate::error::SubsonicError;
use crate::lenient::{Fields, FromJson};
use crate::models::{
    Album, Artist, ArtistWithAlbums, ArtistsResponse, Extension, Genre, MusicFolder,
    NowPlayingEntry, PlainLyrics, PlayQueue, Playlist, SearchResult, ServerInfo, Song,
    StructuredLyrics,
};
use crate::time::Timestamp;

/// The most `getAlbumList2` and `getRandomSongs` return per call; the interface gives no more.
pub const MAX_PAGE: u32 = 500;

/// Which album list `getAlbumList2` should return.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AlbumList {
    /// Newest first.
    Newest,
    /// Recently played.
    Recent,
    /// Played most.
    Frequent,
    /// Random.
    Random,
    /// With a star.
    Starred,
    /// By album name.
    ByName,
    /// By artist name.
    ByArtist,
    /// Highest rated.
    Highest,
    /// From `from` to `to`; if `from` is above `to`, the server sorts descending.
    ByYear {
        /// First year.
        from: i32,
        /// Last year.
        to: i32,
    },
    /// One genre.
    ByGenre(String),
}

impl AlbumList {
    fn params(&self) -> Vec<Param> {
        let simple = |t: &str| vec![param("type", t)];
        match self {
            Self::Newest => simple("newest"),
            Self::Recent => simple("recent"),
            Self::Frequent => simple("frequent"),
            Self::Random => simple("random"),
            Self::Starred => simple("starred"),
            Self::ByName => simple("alphabeticalByName"),
            Self::ByArtist => simple("alphabeticalByArtist"),
            Self::Highest => simple("highest"),
            Self::ByYear { from, to } => vec![
                param("type", "byYear"),
                param("fromYear", from),
                param("toYear", to),
            ],
            Self::ByGenre(genre) => vec![param("type", "byGenre"), param("genre", genre)],
        }
    }
}

/// What a star applies to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum StarTarget {
    /// A song, by id.
    Song(String),
    /// An album, by id.
    Album(String),
    /// An artist, by id.
    Artist(String),
}

impl StarTarget {
    fn param(&self) -> Param {
        match self {
            Self::Song(id) => param("id", id),
            Self::Album(id) => param("albumId", id),
            Self::Artist(id) => param("artistId", id),
        }
    }
}

/// A `search3` call. An empty `query` returns the whole collection on Navidrome and most others,
/// page by page through the offsets (there is no "all songs" endpoint in Subsonic).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    /// The search text.
    pub query: String,
    /// How many artists.
    pub artist_count: u32,
    /// How many albums.
    pub album_count: u32,
    /// How many songs.
    pub song_count: u32,
    /// Where the artists start.
    pub artist_offset: u32,
    /// Where the albums start.
    pub album_offset: u32,
    /// Where the songs start.
    pub song_offset: u32,
}

impl SearchQuery {
    /// The usual page: 5 artists, 10 albums, 20 songs from the start.
    pub fn new(query: &str) -> Self {
        Self {
            query: query.to_owned(),
            artist_count: 5,
            album_count: 10,
            song_count: 20,
            artist_offset: 0,
            album_offset: 0,
            song_offset: 0,
        }
    }
}

/// A `getRandomSongs` call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RandomSongsQuery {
    /// How many, 1 to [`MAX_PAGE`].
    pub count: u32,
    /// Only this genre.
    pub genre: Option<String>,
    /// Only from this year on.
    pub from_year: Option<i32>,
    /// Only up to this year.
    pub to_year: Option<i32>,
}

impl Default for RandomSongsQuery {
    fn default() -> Self {
        Self {
            count: 50,
            genre: None,
            from_year: None,
            to_year: None,
        }
    }
}

/// How a song should be streamed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StreamOptions {
    /// `raw` is the file as it lies; another format lets the server transcode.
    pub format: Option<String>,
    /// The highest bit rate in kbit/s (`maxBitRate`).
    pub max_bit_rate: Option<u32>,
    /// With a transcode the server estimates the length (`estimateContentLength`), so the player
    /// has a duration and a seek bar.
    pub estimate_content_length: bool,
}

impl StreamOptions {
    /// The file as it lies (`format=raw`).
    pub fn raw() -> Self {
        Self {
            format: Some("raw".into()),
            ..Self::default()
        }
    }
}

fn read_list<T: FromJson>(value: &Value, name: &str) -> Option<Vec<T>> {
    Fields::new(value).map(|f| f.list(name))
}

fn ids(name: &str, values: &[String]) -> Vec<Param> {
    values.iter().map(|v| param(name, v)).collect()
}

impl<T: HttpTransport> SubsonicClient<T> {
    /// Reachable and signed in? Returns what the server says about itself. Falls back from the
    /// token to the password on 41 or 42.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn ping(&self) -> Result<ServerInfo, SubsonicError> {
        let shape: Shape<()> = Shape {
            key: None,
            read: |_| Some(()),
        };
        self.call_with_info("ping", &[], &shape)
            .await
            .map(|(info, ())| info)
    }

    /// The OpenSubsonic extensions. A server without OpenSubsonic does not know the endpoint:
    /// that is no fault but an empty list.
    ///
    /// # Errors
    /// Network failures and unreadable answers.
    pub async fn extensions(&self) -> Result<Vec<Extension>, SubsonicError> {
        match self
            .call("getOpenSubsonicExtensions", &[], &EXTENSIONS)
            .await
        {
            Err(
                SubsonicError::Server { .. }
                | SubsonicError::Http(404)
                | SubsonicError::NotSubsonic,
            ) => Ok(Vec::new()),
            other => other,
        }
    }

    /// `getMusicFolders`: the libraries of the server.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn music_folders(&self) -> Result<Vec<MusicFolder>, SubsonicError> {
        let shape = Shape {
            key: Some("musicFolders"),
            read: |v| read_list(v, "musicFolder"),
        };
        self.call("getMusicFolders", &[], &shape).await
    }

    /// `getArtists`: all artists in one list, without the grouping by first letter.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn artists(&self) -> Result<Vec<Artist>, SubsonicError> {
        Ok(self.artists_by_index().await?.into_artists())
    }

    /// `getArtists` with the groups by first letter.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn artists_by_index(&self) -> Result<ArtistsResponse, SubsonicError> {
        let shape = Shape {
            key: Some("artists"),
            read: ArtistsResponse::from_json,
        };
        // `Shape` needs `Default`; `ArtistsResponse` has it.
        self.call("getArtists", &[], &shape).await
    }

    /// `getArtist`: an artist with the albums.
    ///
    /// # Errors
    /// Code 70 if the server returns no artist; see [`SubsonicError`].
    pub async fn artist(&self, id: &str) -> Result<ArtistWithAlbums, SubsonicError> {
        let shape: Shape<Option<ArtistWithAlbums>> = Shape {
            key: Some("artist"),
            read: |v| ArtistWithAlbums::from_json(v).map(Some),
        };
        self.call("getArtist", &[param("id", id)], &shape)
            .await?
            .ok_or_else(|| SubsonicError::server(70))
    }

    /// `getAlbumList2`: at most [`MAX_PAGE`] per call.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn album_list(
        &self,
        kind: &AlbumList,
        count: u32,
        offset: u32,
    ) -> Result<Vec<Album>, SubsonicError> {
        let mut params = kind.params();
        params.push(param("size", count.clamp(1, MAX_PAGE)));
        params.push(param("offset", offset));
        let shape = Shape {
            key: Some("albumList2"),
            read: |v| read_list(v, "album"),
        };
        self.call("getAlbumList2", &params, &shape).await
    }

    /// `getAlbum`: an album with its songs.
    ///
    /// # Errors
    /// Code 70 if the server returns no album; see [`SubsonicError`].
    pub async fn album(&self, id: &str) -> Result<Album, SubsonicError> {
        let shape: Shape<Option<Album>> = Shape {
            key: Some("album"),
            read: |v| Album::from_json(v).map(Some),
        };
        self.call("getAlbum", &[param("id", id)], &shape)
            .await?
            .ok_or_else(|| SubsonicError::server(70))
    }

    /// `getGenres`.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn genres(&self) -> Result<Vec<Genre>, SubsonicError> {
        let shape = Shape {
            key: Some("genres"),
            read: |v| read_list(v, "genre"),
        };
        self.call("getGenres", &[], &shape).await
    }

    // ---- playlists --------------------------------------------------------------------------

    /// `getPlaylists`.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn playlists(&self) -> Result<Vec<Playlist>, SubsonicError> {
        let shape = Shape {
            key: Some("playlists"),
            read: |v| read_list(v, "playlist"),
        };
        self.call("getPlaylists", &[], &shape).await
    }

    /// `getPlaylist`: one playlist with its songs.
    ///
    /// # Errors
    /// Code 70 if the server returns no playlist; see [`SubsonicError`].
    pub async fn playlist(&self, id: &str) -> Result<Playlist, SubsonicError> {
        self.call("getPlaylist", &[param("id", id)], &PLAYLIST)
            .await?
            .ok_or_else(|| SubsonicError::server(70))
    }

    /// `createPlaylist`: newer servers return the new playlist, older ones only "ok"; then `None`.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn create_playlist(
        &self,
        name: &str,
        song_ids: &[String],
    ) -> Result<Option<Playlist>, SubsonicError> {
        let mut params = vec![param("name", name)];
        params.extend(ids("songId", song_ids));
        self.call("createPlaylist", &params, &PLAYLIST).await
    }

    /// `updatePlaylist` with `songIdToAdd`: appended at the end.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn add_to_playlist(
        &self,
        id: &str,
        song_ids: &[String],
    ) -> Result<(), SubsonicError> {
        let mut params = vec![param("playlistId", id)];
        params.extend(ids("songIdToAdd", song_ids));
        self.call("updatePlaylist", &params, &NOTHING).await
    }

    /// `updatePlaylist` with `songIndexToRemove`: positions count from 0 in the list as the server
    /// has it right now.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn remove_from_playlist(
        &self,
        id: &str,
        positions: &[u32],
    ) -> Result<(), SubsonicError> {
        let mut params = vec![param("playlistId", id)];
        params.extend(positions.iter().map(|p| param("songIndexToRemove", p)));
        self.call("updatePlaylist", &params, &NOTHING).await
    }

    /// `updatePlaylist` with `name`.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn rename_playlist(&self, id: &str, name: &str) -> Result<(), SubsonicError> {
        let params = [param("playlistId", id), param("name", name)];
        self.call("updatePlaylist", &params, &NOTHING).await
    }

    /// **Rewrite**: `createPlaylist` with `playlistId` replaces the songs by this sequence; that
    /// is how Subsonic reorders.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn rewrite_playlist(
        &self,
        id: &str,
        song_ids: &[String],
    ) -> Result<(), SubsonicError> {
        let mut params = vec![param("playlistId", id)];
        params.extend(ids("songId", song_ids));
        self.call_long("createPlaylist", &params, &PLAYLIST)
            .await
            .map(|_| ())
    }

    /// `deletePlaylist`.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn delete_playlist(&self, id: &str) -> Result<(), SubsonicError> {
        self.call("deletePlaylist", &[param("id", id)], &NOTHING)
            .await
    }

    // ---- search, lists, lyrics --------------------------------------------------------------

    /// `search3`.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn search(&self, query: &SearchQuery) -> Result<SearchResult, SubsonicError> {
        let mut params = vec![
            param("query", &query.query),
            param("artistCount", query.artist_count),
            param("albumCount", query.album_count),
            param("songCount", query.song_count),
        ];
        if query.artist_offset > 0 {
            params.push(param("artistOffset", query.artist_offset));
        }
        if query.album_offset > 0 {
            params.push(param("albumOffset", query.album_offset));
        }
        if query.song_offset > 0 {
            params.push(param("songOffset", query.song_offset));
        }
        let shape = Shape {
            key: Some("searchResult3"),
            read: SearchResult::from_json,
        };
        self.call("search3", &params, &shape).await
    }

    /// `getStarred2`: everything with a star, artists, albums and songs.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn starred(&self) -> Result<SearchResult, SubsonicError> {
        let shape = Shape {
            key: Some("starred2"),
            read: SearchResult::from_json,
        };
        self.call("getStarred2", &[], &shape).await
    }

    /// `getRandomSongs`.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn random_songs(&self, query: &RandomSongsQuery) -> Result<Vec<Song>, SubsonicError> {
        let mut params = vec![param("size", query.count.clamp(1, MAX_PAGE))];
        if let Some(genre) = &query.genre {
            params.push(param("genre", genre));
        }
        if let Some(year) = query.from_year {
            params.push(param("fromYear", year));
        }
        if let Some(year) = query.to_year {
            params.push(param("toYear", year));
        }
        let shape = Shape {
            key: Some("randomSongs"),
            read: |v| read_list(v, "song"),
        };
        self.call("getRandomSongs", &params, &shape).await
    }

    /// `getSimilarSongs2`: similar songs to an **artist**. Navidrome asks Last.fm for it; without
    /// that connection the list is empty, which is the caller's business.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn similar_songs(
        &self,
        artist_id: &str,
        count: u32,
    ) -> Result<Vec<Song>, SubsonicError> {
        let shape = Shape {
            key: Some("similarSongs2"),
            read: |v| read_list(v, "song"),
        };
        let params = [param("id", artist_id), param("count", count)];
        self.call("getSimilarSongs2", &params, &shape).await
    }

    /// `getSimilarSongs`: songs similar to one **song** (any item id works: the OpenSubsonic call
    /// takes a song, an album or an artist). Navidrome asks Last.fm or its other agents; without
    /// them the list is empty, which is the caller's business.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn similar_songs_to_song(
        &self,
        song_id: &str,
        count: u32,
    ) -> Result<Vec<Song>, SubsonicError> {
        let shape = Shape {
            key: Some("similarSongs"),
            read: |v| read_list(v, "song"),
        };
        let params = [param("id", song_id), param("count", count)];
        self.call("getSimilarSongs", &params, &shape).await
    }

    /// `getArtistInfo2`: the artists the server finds similar to an **artist**, only those the
    /// library holds (`includeNotPresent=false`). Navidrome asks Last.fm; without that connection
    /// the list is empty, which is the caller's business.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn similar_artists(
        &self,
        artist_id: &str,
        count: u32,
    ) -> Result<Vec<Artist>, SubsonicError> {
        let shape = Shape {
            key: Some("artistInfo2"),
            read: |v| read_list(v, "similarArtist"),
        };
        let params = [
            param("id", artist_id),
            param("count", count),
            param("includeNotPresent", "false"),
        ];
        self.call("getArtistInfo2", &params, &shape).await
    }

    /// `getArtistInfo2`: the artist's biography (HTML as the server keeps it); `None` without one.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn artist_biography(&self, artist_id: &str) -> Result<Option<String>, SubsonicError> {
        let shape = Shape {
            key: Some("artistInfo2"),
            read: |v| Some(Fields::new(v).and_then(|f| f.non_empty("biography"))),
        };
        let params = [param("id", artist_id), param("count", 0u32)];
        self.call("getArtistInfo2", &params, &shape).await
    }

    /// `getTopSongs` of an artist, by name.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn top_songs(
        &self,
        artist_name: &str,
        count: u32,
    ) -> Result<Vec<Song>, SubsonicError> {
        let shape = Shape {
            key: Some("topSongs"),
            read: |v| read_list(v, "song"),
        };
        let params = [param("artist", artist_name), param("count", count)];
        self.call("getTopSongs", &params, &shape).await
    }

    /// `getLyricsBySongId`: timed lyrics (OpenSubsonic `songLyrics`), one per language.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn lyrics_by_song_id(
        &self,
        song_id: &str,
    ) -> Result<Vec<StructuredLyrics>, SubsonicError> {
        let shape = Shape {
            key: Some("lyricsList"),
            read: |v| read_list(v, "structuredLyrics"),
        };
        self.call("getLyricsBySongId", &[param("id", song_id)], &shape)
            .await
    }

    /// The old way by artist and title: text only, without times. An empty text means none.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn lyrics(
        &self,
        artist: &str,
        title: &str,
    ) -> Result<Option<PlainLyrics>, SubsonicError> {
        let shape: Shape<Option<PlainLyrics>> = Shape {
            key: Some("lyrics"),
            read: |v| PlainLyrics::from_json(v).map(Some),
        };
        let params = [param("artist", artist), param("title", title)];
        let found = self.call("getLyrics", &params, &shape).await?;
        Ok(found.filter(|l| !l.value.trim().is_empty()))
    }

    // ---- stars, scrobbles, play queue -------------------------------------------------------

    /// `star` or `unstar`.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn star(&self, target: &StarTarget, on: bool) -> Result<(), SubsonicError> {
        self.call(
            if on { "star" } else { "unstar" },
            &[target.param()],
            &NOTHING,
        )
        .await
    }

    /// **Many songs in one call:** `star` and `unstar` take `id` any number of times (API 1.8).
    /// Whoever sends more than a few dozen splits it up, or the address gets too long.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn star_songs(&self, song_ids: &[String], on: bool) -> Result<(), SubsonicError> {
        if song_ids.is_empty() {
            return Ok(());
        }
        self.call(
            if on { "star" } else { "unstar" },
            &ids("id", song_ids),
            &NOTHING,
        )
        .await
    }

    /// `scrobble`: `submission: false` reports "playing now", `true` counts the song as heard, as
    /// Last.fm and the play count expect. `time` is when it was played.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn scrobble(
        &self,
        id: &str,
        time: Option<Timestamp>,
        submission: bool,
    ) -> Result<(), SubsonicError> {
        let mut params = vec![param("id", id), param("submission", submission)];
        if let Some(time) = time {
            params.push(param("time", time.unix_millis()));
        }
        self.call("scrobble", &params, &NOTHING).await
    }

    /// `getPlayQueue`: `None` if none is stored.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn play_queue(&self) -> Result<Option<PlayQueue>, SubsonicError> {
        let shape: Shape<Option<PlayQueue>> = Shape {
            key: Some("playQueue"),
            read: |v| PlayQueue::from_json(v).map(Some),
        };
        let queue = self.call("getPlayQueue", &[], &shape).await?;
        Ok(queue.filter(|q| !q.songs.is_empty()))
    }

    /// `getNowPlaying`: what the users of the server play right now, one entry per client.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn now_playing(&self) -> Result<Vec<NowPlayingEntry>, SubsonicError> {
        let shape = Shape {
            key: Some("nowPlaying"),
            read: |v| read_list(v, "entry"),
        };
        self.call("getNowPlaying", &[], &shape).await
    }

    /// `savePlayQueue`: the songs in order, the current one and the position in milliseconds.
    /// Without songs the server deletes the queue.
    ///
    /// # Errors
    /// See [`SubsonicError`].
    pub async fn save_play_queue(
        &self,
        song_ids: &[String],
        current: Option<&str>,
        position_ms: i64,
    ) -> Result<(), SubsonicError> {
        let mut params = ids("id", song_ids);
        if let (Some(current), false) = (current, song_ids.is_empty()) {
            params.push(param("current", current));
            params.push(param("position", position_ms.max(0)));
        }
        self.call("savePlayQueue", &params, &NOTHING).await
    }

    // ---- media addresses --------------------------------------------------------------------

    /// **The play address.** Carries the sign-in of this session, so treat it as a secret: log it
    /// only through [`redact_url`](crate::redact_url), key caches by
    /// [`media_cache_key`](crate::media_cache_key).
    ///
    /// # Errors
    /// [`SubsonicError::Address`] if no address can be built.
    pub fn stream_url(&self, id: &str, options: &StreamOptions) -> Result<Url, SubsonicError> {
        let mut params = vec![param("id", id)];
        if let Some(format) = &options.format {
            params.push(param("format", format));
        }
        if let Some(rate) = options.max_bit_rate {
            params.push(param("maxBitRate", rate));
        }
        if options.estimate_content_length {
            params.push(param("estimateContentLength", "true"));
        }
        self.url_for("stream", &params, Some(self.mode()), false)
    }

    /// The original file, to download onto the device.
    ///
    /// # Errors
    /// [`SubsonicError::Address`] if no address can be built.
    pub fn download_url(&self, id: &str) -> Result<Url, SubsonicError> {
        self.url_for("download", &[param("id", id)], Some(self.mode()), false)
    }

    /// The cover, `size` pixels on a side. Stable for the whole session (one salt), so an image
    /// cache hits.
    ///
    /// # Errors
    /// [`SubsonicError::Address`] if no address can be built.
    pub fn cover_art_url(&self, id: &str, size: Option<u32>) -> Result<Url, SubsonicError> {
        let mut params = vec![param("id", id)];
        if let Some(size) = size {
            params.push(param("size", size));
        }
        self.url_for("getCoverArt", &params, Some(self.mode()), false)
    }

    /// The profile picture of the signed-in user.
    ///
    /// # Errors
    /// [`SubsonicError::Address`] if no address can be built.
    pub fn avatar_url(&self) -> Result<Url, SubsonicError> {
        let params = [param("username", &self.credentials.user)];
        self.url_for("getAvatar", &params, Some(self.mode()), false)
    }
}

/// Answers without payload (`star`, `scrobble`, `deletePlaylist` …).
const NOTHING: Shape<()> = Shape {
    key: None,
    read: |_| Some(()),
};

/// `playlist`, one playlist; `None` where the server sends none (older `createPlaylist`).
const PLAYLIST: Shape<Option<Playlist>> = Shape {
    key: Some("playlist"),
    read: |v| Playlist::from_json(v).map(Some),
};
