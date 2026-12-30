//! A [`MusicSource`] for tests: data in memory, every write logged, failures on demand.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use swiftly_jellyfin::{MusicSession, RemoteRequest};

use crate::ids::AccountKey;
use crate::lyrics::Lyrics;
use crate::model::{
    Album, Artist, Audiobook, Genre, ImageRef, Page, Playlist, PlaylistEntryId, SourceKind, Track,
    UnixMillis,
};
use crate::playlist_order;
use crate::source::{
    AlbumDetail, AlbumSort, ArtistDetail, ArtistSort, AudiobookDetail, Capabilities,
    FavouriteTarget, ListQuery, LoginStatus, MixTarget, MusicError, MusicLibrary, MusicSource,
    NowPlaying, PlayKind, PlayReport, PlayRoute, PlaylistDetail, SearchResults, ServerQueue,
    TrackSort, Transcode,
};

#[derive(Default)]
struct State {
    albums: Vec<Album>,
    artists: Vec<Artist>,
    tracks: Vec<Track>,
    genres: Vec<Genre>,
    playlists: Vec<PlaylistDetail>,
    audiobooks: Vec<AudiobookDetail>,
    lyrics: HashMap<String, Lyrics>,
    similar: HashMap<String, Vec<Artist>>,
    no_song_mix: bool,
    artist_mix: Option<Vec<Track>>,
    converts: bool,
    about: HashMap<String, String>,
    libraries: Vec<MusicLibrary>,
    selected_library: Option<String>,
    switch_on: Option<(String, String)>,
    queue: Option<ServerQueue>,
    login: Option<LoginStatus>,
    fail: Option<MusicError>,
    fail_calls: Vec<(String, MusicError)>,
    signed_out: bool,
    next_playlist: u32,
    calls: Vec<String>,
    reports: Vec<PlayReport>,
    scrobbles: Vec<(String, UnixMillis, bool)>,
    sessions: Vec<MusicSession>,
    now_playing: Vec<NowPlaying>,
    sent: Vec<RemoteRequest>,
    send_refused: bool,
    capabilities_reported: u32,
    connected: bool,
}

/// An in-memory music source. Fill it with the `with_*` builders, call it like a real one, then
/// read [`calls`](Self::calls), [`reports`](Self::reports) and [`scrobbles`](Self::scrobbles).
pub struct MockSource {
    kind: SourceKind,
    account: AccountKey,
    user_name: String,
    state: Mutex<State>,
}

impl MockSource {
    /// An empty source for an account.
    pub fn new(kind: SourceKind, account: AccountKey, user_name: impl Into<String>) -> Self {
        Self {
            kind,
            account,
            user_name: user_name.into(),
            state: Mutex::new(State::default()),
        }
    }

    fn st(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sets the albums.
    pub fn with_albums(self, albums: Vec<Album>) -> Self {
        self.st().albums = albums;
        self
    }

    /// Sets the artists.
    pub fn with_artists(self, artists: Vec<Artist>) -> Self {
        self.st().artists = artists;
        self
    }

    /// Sets the tracks (they belong to albums by `album_id`).
    pub fn with_tracks(self, tracks: Vec<Track>) -> Self {
        self.st().tracks = tracks;
        self
    }

    /// Replaces the albums from now on.
    pub fn replace_albums(&self, albums: Vec<Album>) {
        self.st().albums = albums;
    }

    /// Replaces the tracks of a source that is already in use (the server's catalogue changed
    /// between two pages).
    pub fn replace_tracks(&self, tracks: Vec<Track>) {
        self.st().tracks = tracks;
    }

    /// Replaces the playlists of a source that is already in use.
    pub fn replace_playlists(&self, playlists: Vec<PlaylistDetail>) {
        self.st().playlists = playlists;
    }

    /// Replaces the artists of a source that is already in use.
    pub fn replace_artists(&self, artists: Vec<Artist>) {
        self.st().artists = artists;
    }

    /// Another account (its key names the stored settings).
    pub fn with_account(self, account: AccountKey) -> Self {
        Self { account, ..self }
    }

    /// Sets the genres.
    pub fn with_genres(self, genres: Vec<Genre>) -> Self {
        self.st().genres = genres;
        self
    }

    /// Sets the playlists.
    pub fn with_playlists(self, playlists: Vec<PlaylistDetail>) -> Self {
        self.st().playlists = playlists;
        self
    }

    /// Sets the audiobooks.
    pub fn with_audiobooks(self, audiobooks: Vec<AudiobookDetail>) -> Self {
        self.st().audiobooks = audiobooks;
        self
    }

    /// Sets the artists the server finds similar to `artist_id`.
    pub fn with_similar_artists(self, artist_id: &str, similar: Vec<Artist>) -> Self {
        self.st().similar.insert(artist_id.to_owned(), similar);
        self
    }

    /// Sets the raw biography the server holds for `artist_id` (HTML allowed).
    pub fn with_artist_about(self, artist_id: &str, about: &str) -> Self {
        self.st()
            .about
            .insert(artist_id.to_owned(), about.to_owned());
        self
    }

    /// Sets the lyrics of a track.
    pub fn with_lyrics(self, track_id: &str, lyrics: Lyrics) -> Self {
        self.st().lyrics.insert(track_id.to_string(), lyrics);
        self
    }

    /// The server converts a file the device cannot decode.
    pub fn with_conversion(self) -> Self {
        self.st().converts = true;
        self
    }

    /// Sets the libraries.
    pub fn with_libraries(self, libraries: Vec<MusicLibrary>) -> Self {
        self.st().libraries = libraries;
        self
    }

    /// What the server answers to the mix of any artist; without it the artist's own songs.
    pub fn with_artist_mix(self, mix: Vec<Track>) -> Self {
        self.st().artist_mix = Some(mix);
        self
    }

    /// The server knows no song mix: `similar_songs` answers with an empty list.
    pub fn without_song_mix(self) -> Self {
        self.st().no_song_mix = true;
        self
    }

    /// Changes what `check_login` answers from now on.
    pub fn set_login(&self, status: LoginStatus) {
        self.st().login = Some(status);
    }

    /// Sets what `check_login` answers (default [`LoginStatus::Valid`]).
    pub fn with_login(self, status: LoginStatus) -> Self {
        self.st().login = Some(status);
        self
    }

    /// Makes every fallible call fail with `error` until [`fail_with`](Self::fail_with)`(None)`.
    pub fn fail_with(&self, error: Option<MusicError>) {
        self.st().fail = error;
    }

    /// Makes only the calls named `call` (the first word of a [`calls`](Self::calls) line, like
    /// `genres`) fail; `None` ends it. The others keep answering. A whole line (`album a2`) names
    /// only that call.
    pub fn fail_call(&self, call: &str, error: Option<MusicError>) {
        let mut state = self.st();
        state.fail_calls.retain(|(name, _)| name != call);
        if let Some(error) = error {
            state.fail_calls.push((call.to_owned(), error));
        }
    }

    /// The user picks `library` while the next call named `call` is on its way to the server.
    pub fn select_library_during(&self, call: &str, library: &str) {
        self.st().switch_on = Some((call.to_owned(), library.to_owned()));
    }

    /// What `GET Sessions` answers from now on (Connect).
    pub fn set_sessions(&self, sessions: Vec<MusicSession>) {
        self.st().sessions = sessions;
    }

    /// What `getNowPlaying` answers from now on (Navidrome).
    pub fn set_now_playing(&self, entries: Vec<NowPlaying>) {
        self.st().now_playing = entries;
    }

    /// The commands sent to other sessions so far.
    pub fn sent(&self) -> Vec<RemoteRequest> {
        self.st().sent.clone()
    }

    /// Whether the other device takes our commands (default yes); `false` answers every command with
    /// a refusal.
    pub fn set_send_ok(&self, ok: bool) {
        self.st().send_refused = !ok;
    }

    /// What the last announcement said: other devices may control this one.
    pub fn connected(&self) -> bool {
        self.st().connected
    }

    /// How often the capabilities were announced.
    pub fn capabilities_reported(&self) -> u32 {
        self.st().capabilities_reported
    }

    /// The calls so far, as short lines like `set_favourite track:t1 true`.
    pub fn calls(&self) -> Vec<String> {
        self.st().calls.clone()
    }

    /// The play reports so far.
    pub fn reports(&self) -> Vec<PlayReport> {
        self.st().reports.clone()
    }

    /// The scrobbles so far: track id, start, late.
    pub fn scrobbles(&self) -> Vec<(String, UnixMillis, bool)> {
        self.st().scrobbles.clone()
    }

    /// Whether `sign_out` was called.
    pub fn signed_out(&self) -> bool {
        self.st().signed_out
    }

    /// A call: logs it and returns the injected failure, if any.
    fn call(&self, line: impl Into<String>) -> Result<MutexGuard<'_, State>, MusicError> {
        let mut state = self.st();
        let line = line.into();
        let name = line.split(' ').next().unwrap_or_default().to_owned();
        state.calls.push(line.clone());
        if let Some((_, library)) = state.switch_on.take_if(|(call, _)| *call == name) {
            state.selected_library = Some(library);
        }
        if let Some((_, error)) = state
            .fail_calls
            .iter()
            .find(|(call, _)| *call == name || *call == line)
        {
            return Err(error.clone());
        }
        match &state.fail {
            Some(error) => Err(error.clone()),
            None => Ok(state),
        }
    }
}

fn page<T: Clone>(all: &[T], offset: usize, count: usize) -> Page<T> {
    let items: Vec<T> = all.iter().skip(offset).take(count).cloned().collect();
    Page::window(items, offset, count, Some(all.len()))
}

/// The name a server sorts by: without "The" in front, numbers filled up with zeros, so 10 comes after 9.
fn server_name(title: &str) -> String {
    let mut out = String::new();
    let mut digits = String::new();
    let title = title.to_lowercase();
    let title = title.strip_prefix("the ").unwrap_or(&title);
    for c in title.chars().chain(['\0']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            out.push_str(&format!("{digits:0>10}"));
            digits.clear();
        }
        out.push(c);
    }
    out
}

fn track_order(a: &Track, b: &Track) -> std::cmp::Ordering {
    (a.disc_number, a.track_number).cmp(&(b.disc_number, b.track_number))
}

#[async_trait]
impl MusicSource for MockSource {
    fn kind(&self) -> SourceKind {
        self.kind
    }

    fn account(&self) -> AccountKey {
        self.account.clone()
    }

    fn user_name(&self) -> String {
        self.user_name.clone()
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            album_sorts: if self.kind == SourceKind::Jellyfin {
                vec![
                    AlbumSort::New,
                    AlbumSort::Name,
                    AlbumSort::Artist,
                    AlbumSort::Year,
                ]
            } else {
                vec![AlbumSort::New, AlbumSort::Name]
            },
            // A Subsonic server lists songs in one order only.
            track_sorts: if self.kind == SourceKind::Jellyfin {
                vec![TrackSort::Name, TrackSort::New, TrackSort::RecentlyPlayed]
            } else {
                vec![TrackSort::Name]
            },
            artist_favourites: self.kind == SourceKind::Jellyfin,
            playlist_favourites: self.kind == SourceKind::Jellyfin,
            server_queue: self.kind == SourceKind::Subsonic,
        }
    }

    async fn albums(&self, query: ListQuery<AlbumSort>) -> Result<Page<Album>, MusicError> {
        let state = self.call("albums")?;
        let mut all: Vec<Album> = state
            .albums
            .iter()
            .filter(|a| !query.filter.only_favourites || a.favourite)
            .filter(|a| !query.filter.only_unheard || a.play_count.unwrap_or(0) == 0)
            .cloned()
            .collect();
        // One order alone can fail: `albums RecentlyPlayed`.
        let line = format!("albums {:?}", query.sort);
        if let Some((_, error)) = state.fail_calls.iter().find(|(name, _)| *name == line) {
            return Err(error.clone());
        }
        match query.sort {
            AlbumSort::Name => all.sort_by_cached_key(|a| server_name(&a.title)),
            AlbumSort::Artist => {
                all.sort_by_cached_key(|a| (a.artist.clone(), server_name(&a.title)));
            }
            AlbumSort::Year => {
                all.sort_by_cached_key(|a| (std::cmp::Reverse(a.year), server_name(&a.title)));
            }
            AlbumSort::New => all.sort_by_key(|a| std::cmp::Reverse(a.added)),
            AlbumSort::RecentlyPlayed if all.iter().any(|a| a.last_played.is_some()) => {
                all.retain(|a| a.last_played.is_some());
                all.sort_by_key(|a| std::cmp::Reverse(a.last_played));
            }
            _ => {}
        }
        Ok(page(&all, query.offset, query.count))
    }

    async fn artists(&self, query: ListQuery<ArtistSort>) -> Result<Page<Artist>, MusicError> {
        let state = self.call("artists")?;
        let mut all = state.artists.clone();
        all.sort_by_key(|a| a.name.to_lowercase());
        Ok(page(&all, query.offset, query.count))
    }

    async fn playlists(&self) -> Result<Vec<Playlist>, MusicError> {
        let state = self.call("playlists")?;
        Ok(state.playlists.iter().map(|d| d.playlist.clone()).collect())
    }

    async fn tracks(&self, query: ListQuery<TrackSort>) -> Result<Page<Track>, MusicError> {
        let state = self.call("tracks")?;
        let mut all: Vec<Track> = state
            .tracks
            .iter()
            .filter(|t| !query.filter.only_favourites || t.favourite)
            .cloned()
            .collect();
        if query.sort == TrackSort::Name {
            all.sort_by_key(|t| t.title.to_lowercase());
        }
        Ok(page(&all, query.offset, query.count))
    }

    async fn genres(&self) -> Result<Vec<Genre>, MusicError> {
        Ok(crate::genre_merge::merge_genres(
            self.call("genres")?.genres.clone(),
        ))
    }

    async fn genre_counts(&self, genre: &Genre) -> Result<(Option<u32>, Option<u32>), MusicError> {
        let state = self.call("genre_counts")?;
        let names = genre.spellings();
        let count = |n: usize| u32::try_from(n).ok();
        let albums = state
            .albums
            .iter()
            .filter(|a| a.genres.iter().any(|g| names.contains(g)));
        let songs = state
            .tracks
            .iter()
            .filter(|t| t.genre.as_ref().is_some_and(|g| names.contains(g)));
        Ok((count(albums.count()), count(songs.count())))
    }

    async fn audiobooks(&self) -> Result<Vec<Audiobook>, MusicError> {
        let state = self.call("audiobooks")?;
        Ok(state
            .audiobooks
            .iter()
            .map(|d| d.audiobook.clone())
            .collect())
    }

    async fn has_audiobooks(&self) -> bool {
        !self.st().audiobooks.is_empty()
    }

    async fn album(&self, id: &str) -> Result<AlbumDetail, MusicError> {
        let state = self.call(format!("album {id}"))?;
        let album = state
            .albums
            .iter()
            .find(|a| a.id == id)
            .ok_or(MusicError::NotFound)?;
        let mut tracks: Vec<Track> = state
            .tracks
            .iter()
            .filter(|t| t.album_id.as_deref() == Some(id))
            .cloned()
            .collect();
        tracks.sort_by(track_order);
        Ok(AlbumDetail {
            album: album.clone(),
            tracks,
        })
    }

    async fn artist(&self, id: &str) -> Result<ArtistDetail, MusicError> {
        let state = self.call(format!("artist {id}"))?;
        let artist = state
            .artists
            .iter()
            .find(|a| a.id == id)
            .ok_or(MusicError::NotFound)?;
        let albums: Vec<Album> = state
            .albums
            .iter()
            .filter(|a| a.artist_id.as_deref() == Some(id))
            .cloned()
            .collect();
        let genres = crate::frequency::rank_by_frequency(
            &albums
                .iter()
                .flat_map(|a| a.genres.clone())
                .collect::<Vec<_>>(),
        );
        let track_count = state
            .tracks
            .iter()
            .filter(|t| t.artist_id.as_deref() == Some(id))
            .count();
        Ok(ArtistDetail {
            artist: artist.clone(),
            albums,
            track_count: Some(u32::try_from(track_count).unwrap_or(u32::MAX)),
            genres,
            about: state
                .about
                .get(id)
                .and_then(|text| crate::source::plain_biography(text)),
        })
    }

    async fn top_tracks(&self, artist: &Artist, count: usize) -> Result<Vec<Track>, MusicError> {
        let state = self.call(format!("top_tracks {}", artist.id))?;
        let mut tracks: Vec<Track> = state
            .tracks
            .iter()
            .filter(|t| t.artist_id.as_deref() == Some(artist.id.as_str()))
            .cloned()
            .collect();
        tracks.sort_by_key(|t| std::cmp::Reverse(t.play_count.unwrap_or(0)));
        tracks.truncate(count);
        Ok(tracks)
    }

    async fn all_tracks(&self, artist: &Artist) -> Result<Vec<Track>, MusicError> {
        let state = self.call(format!("all_tracks {}", artist.id))?;
        let mut albums: Vec<&Album> = state
            .albums
            .iter()
            .filter(|a| a.artist_id.as_deref() == Some(artist.id.as_str()))
            .collect();
        albums.sort_by_key(|a| std::cmp::Reverse(a.year));
        let mut result = Vec::new();
        for album in albums {
            let mut tracks: Vec<Track> = state
                .tracks
                .iter()
                .filter(|t| t.album_id.as_deref() == Some(album.id.as_str()))
                .cloned()
                .collect();
            tracks.sort_by(track_order);
            result.extend(tracks);
        }
        Ok(result)
    }

    async fn playlist(&self, id: &str) -> Result<PlaylistDetail, MusicError> {
        let state = self.call(format!("playlist {id}"))?;
        state
            .playlists
            .iter()
            .find(|d| d.playlist.id == id)
            .cloned()
            .ok_or(MusicError::NotFound)
    }

    async fn audiobook(&self, id: &str) -> Result<AudiobookDetail, MusicError> {
        let state = self.call(format!("audiobook {id}"))?;
        state
            .audiobooks
            .iter()
            .find(|d| d.audiobook.id == id)
            .cloned()
            .ok_or(MusicError::NotFound)
    }

    async fn recently_added(&self, count: usize) -> Result<Vec<Album>, MusicError> {
        let state = self.call("recently_added")?;
        let mut all = state.albums.clone();
        all.sort_by_key(|a| std::cmp::Reverse(a.added));
        all.truncate(count);
        Ok(all)
    }

    async fn recently_played(&self, count: usize) -> Result<Vec<Album>, MusicError> {
        let state = self.call("recently_played")?;
        let mut all: Vec<Album> = state
            .albums
            .iter()
            .filter(|a| a.last_played.is_some())
            .cloned()
            .collect();
        all.sort_by_key(|a| std::cmp::Reverse(a.last_played));
        all.truncate(count);
        Ok(all)
    }

    async fn similar_artists(
        &self,
        artist_id: &str,
        count: usize,
    ) -> Result<Vec<Artist>, MusicError> {
        let state = self.call(format!("similar_artists {artist_id}"))?;
        let mut found = state.similar.get(artist_id).cloned().unwrap_or_default();
        found.truncate(count);
        Ok(found)
    }

    async fn appearances(&self, artist: &Artist, count: usize) -> Result<Vec<Track>, MusicError> {
        let state = self.call(format!("appearances {}", artist.id))?;
        let mut found: Vec<Track> = state
            .tracks
            .iter()
            .filter(|t| t.artist_id.as_deref() == Some(artist.id.as_str()))
            .cloned()
            .collect();
        found.truncate(count);
        Ok(found)
    }

    async fn similar_songs(&self, track: &Track, count: usize) -> Result<Vec<Track>, MusicError> {
        let state = self.call(format!("similar_songs {}", track.id))?;
        if state.no_song_mix {
            return Ok(Vec::new());
        }
        // The song first; then the songs of its artist, else of its genre, else the rest.
        let same = |t: &Track| {
            t.id != track.id
                && ((track.artist_id.is_some() && t.artist_id == track.artist_id)
                    || (track.genre.is_some() && t.genre == track.genre))
        };
        let mut mix = vec![track.clone()];
        mix.extend(state.tracks.iter().filter(|t| same(t)).cloned());
        mix.truncate(count);
        Ok(mix)
    }

    async fn frequent_albums(&self, count: usize) -> Result<Vec<Album>, MusicError> {
        let state = self.call("frequent_albums")?;
        let mut all = state.albums.clone();
        all.sort_by_key(|a| std::cmp::Reverse(a.play_count.unwrap_or(0)));
        all.truncate(count);
        Ok(all)
    }

    async fn instant_mix(
        &self,
        target: &MixTarget,
        count: usize,
    ) -> Result<Vec<Track>, MusicError> {
        let state = self.call("instant_mix")?;
        if let (MixTarget::Artist { .. }, Some(mix)) = (target, &state.artist_mix) {
            return Ok(mix.iter().take(count).cloned().collect());
        }
        let matches = |t: &Track| match target {
            MixTarget::Album(a) => t.album_id.as_deref() == Some(a.id.as_str()),
            MixTarget::Artist { id, .. } => t.artist_id.as_deref() == Some(id.as_str()),
            MixTarget::Track(x) => t.id != x.id,
            MixTarget::Playlist(_) => true,
            MixTarget::Genre(g) => t.genre.as_deref() == Some(g.as_str()),
        };
        Ok(state
            .tracks
            .iter()
            .filter(|t| matches(t))
            .take(count)
            .cloned()
            .collect())
    }

    async fn search(&self, term: &str) -> Result<SearchResults, MusicError> {
        let state = self.call(format!("search {term}"))?;
        let needle = term.to_lowercase();
        let hit = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);
        Ok(SearchResults {
            tracks: state
                .tracks
                .iter()
                .filter(|t| hit(&t.title))
                .cloned()
                .collect(),
            albums: state
                .albums
                .iter()
                .filter(|a| hit(&a.title))
                .cloned()
                .collect(),
            artists: state
                .artists
                .iter()
                .filter(|a| hit(&a.name))
                .cloned()
                .collect(),
            playlists: state
                .playlists
                .iter()
                .filter(|d| hit(&d.playlist.name))
                .map(|d| d.playlist.clone())
                .collect(),
        })
    }

    async fn lyrics(&self, track: &Track) -> Result<Option<Lyrics>, MusicError> {
        let state = self.call(format!("lyrics {}", track.id))?;
        Ok(state.lyrics.get(&track.id).cloned())
    }

    async fn set_favourite(&self, target: &FavouriteTarget, on: bool) -> Result<(), MusicError> {
        let (kind, id) = match target {
            FavouriteTarget::Track(id) => ("track", id),
            FavouriteTarget::Album(id) => ("album", id),
            FavouriteTarget::Artist(id) => ("artist", id),
            FavouriteTarget::Playlist(id) => ("playlist", id),
        };
        let mut state = self.call(format!("set_favourite {kind}:{id} {on}"))?;
        match target {
            FavouriteTarget::Track(id) => state
                .tracks
                .iter_mut()
                .filter(|t| &t.id == id)
                .for_each(|t| t.favourite = on),
            FavouriteTarget::Album(id) => state
                .albums
                .iter_mut()
                .filter(|a| &a.id == id)
                .for_each(|a| a.favourite = on),
            FavouriteTarget::Artist(id) => state
                .artists
                .iter_mut()
                .filter(|a| &a.id == id)
                .for_each(|a| a.favourite = on),
            FavouriteTarget::Playlist(id) => state
                .playlists
                .iter_mut()
                .filter(|d| &d.playlist.id == id)
                .for_each(|d| d.playlist.favourite = on),
        }
        Ok(())
    }

    async fn favourite_tracks(&self) -> Result<Vec<Track>, MusicError> {
        let state = self.call("favourite_tracks")?;
        Ok(state
            .tracks
            .iter()
            .filter(|t| t.favourite)
            .cloned()
            .collect())
    }

    fn play_route(&self, track: &Track, session: &str, max_kbps: Option<u32>) -> Option<PlayRoute> {
        // Under a limit everything is converted, and the address says so.
        let limit = max_kbps.map(|k| format!("?kbps={k}")).unwrap_or_default();
        Some(PlayRoute {
            address: format!("mock://{}/stream/{}{limit}", self.account.server, track.id),
            mime: track.format.as_ref().and_then(|f| f.mime.clone()),
            kind: if max_kbps.is_some() {
                PlayKind::Transcoded
            } else {
                PlayKind::Direct
            },
            format: track.format.clone(),
            transcode: max_kbps.map(|bitrate_kbps| Transcode {
                codec: "mp3".into(),
                bitrate_kbps,
            }),
            session: (self.kind == SourceKind::Jellyfin).then(|| session.to_string()),
        })
    }

    fn converted_play_route(
        &self,
        track: &Track,
        session: &str,
        max_kbps: Option<u32>,
    ) -> Option<PlayRoute> {
        let converts = self.st().converts;
        converts
            .then(|| self.play_route(track, session, Some(max_kbps.unwrap_or(320))))
            .flatten()
    }

    fn download_route(&self, track: &Track, max_kbps: Option<u32>) -> Option<PlayRoute> {
        self.play_route(track, "", max_kbps)
    }

    fn sonos_route(&self, track: &Track) -> Option<PlayRoute> {
        self.play_route(track, "", None)
    }

    async fn report(&self, report: PlayReport) {
        let mut state = self.st();
        state.calls.push("report".into());
        state.reports.push(report);
    }

    async fn scrobble(
        &self,
        track: &Track,
        started: UnixMillis,
        late: bool,
    ) -> Result<(), MusicError> {
        let mut state = self.call(format!("scrobble {} {late}", track.id))?;
        state.scrobbles.push((track.id.clone(), started, late));
        Ok(())
    }

    async fn tracks_by_ids(&self, ids: &[String]) -> Result<Vec<Track>, MusicError> {
        let state = self.call("tracks_by_ids")?;
        Ok(ids
            .iter()
            .filter_map(|id| state.tracks.iter().find(|t| &t.id == id).cloned())
            .collect())
    }

    async fn connect_sessions(&self) -> Result<Vec<MusicSession>, MusicError> {
        if self.kind != SourceKind::Jellyfin {
            return Err(MusicError::Unsupported);
        }
        Ok(self.call("connect_sessions")?.sessions.clone())
    }

    async fn connect_send(&self, request: &RemoteRequest) -> Result<(), MusicError> {
        if self.kind != SourceKind::Jellyfin {
            return Err(MusicError::Unsupported);
        }
        let mut state = self.call(format!("connect_send {}", request.path))?;
        state.sent.push(request.clone());
        if state.send_refused {
            Err(MusicError::Unsupported)
        } else {
            Ok(())
        }
    }

    async fn connect_capabilities(&self, connected: bool) -> Result<(), MusicError> {
        if self.kind != SourceKind::Jellyfin {
            return Err(MusicError::Unsupported);
        }
        let mut state = self.call("connect_capabilities")?;
        state.capabilities_reported += 1;
        state.connected = connected;
        Ok(())
    }

    fn connect_socket_url(&self, device_id: &str) -> Option<String> {
        (self.kind == SourceKind::Jellyfin)
            .then(|| format!("wss://music.example.org/socket?ApiKey=t&deviceId={device_id}"))
    }

    async fn server_queue(&self) -> Result<Option<ServerQueue>, MusicError> {
        Ok(self.call("server_queue")?.queue.clone())
    }

    async fn now_playing(&self) -> Result<Vec<NowPlaying>, MusicError> {
        if self.kind != SourceKind::Subsonic {
            return Err(MusicError::Unsupported);
        }
        Ok(self.call("now_playing")?.now_playing.clone())
    }

    async fn save_server_queue(
        &self,
        track_ids: &[String],
        current: Option<&str>,
        position_ms: u64,
    ) -> Result<(), MusicError> {
        let mut state = self.call("save_server_queue")?;
        let tracks = track_ids
            .iter()
            .map(|id| {
                state
                    .tracks
                    .iter()
                    .find(|t| &t.id == id)
                    .cloned()
                    .unwrap_or_else(|| Track::new(id.clone(), ""))
            })
            .collect();
        state.queue = Some(ServerQueue {
            tracks,
            current: current.map(str::to_string),
            position_ms,
            user: Some(self.user_name.clone()),
            changed: Some(1_700_000_000_000),
            // l10n:keep (client program name)
            changed_by: Some("Swiftly Music".into()),
        });
        Ok(())
    }

    async fn create_playlist(&self, name: &str, tracks: &[Track]) -> Result<Playlist, MusicError> {
        let mut state = self.call(format!("create_playlist {name}"))?;
        state.next_playlist += 1;
        let playlist = Playlist {
            track_count: Some(u32::try_from(tracks.len()).unwrap_or(u32::MAX)),
            ..Playlist::new(format!("p{}", state.next_playlist), name)
        };
        state.playlists.push(PlaylistDetail::with_positions(
            playlist.clone(),
            tracks.to_vec(),
        ));
        Ok(playlist)
    }

    async fn rename_playlist(&self, id: &str, name: &str) -> Result<(), MusicError> {
        let mut state = self.call(format!("rename_playlist {id}"))?;
        let detail = state
            .playlists
            .iter_mut()
            .find(|d| d.playlist.id == id)
            .ok_or(MusicError::NotFound)?;
        detail.playlist.name = name.to_string();
        Ok(())
    }

    async fn delete_playlist(&self, id: &str) -> Result<(), MusicError> {
        let mut state = self.call(format!("delete_playlist {id}"))?;
        state.playlists.retain(|d| d.playlist.id != id);
        Ok(())
    }

    async fn append_to_playlist(&self, id: &str, tracks: &[Track]) -> Result<(), MusicError> {
        let mut state = self.call(format!("append_to_playlist {id} {}", tracks.len()))?;
        let detail = state
            .playlists
            .iter_mut()
            .find(|d| d.playlist.id == id)
            .ok_or(MusicError::NotFound)?;
        for track in tracks {
            detail
                .entry_ids
                .push(PlaylistEntryId(detail.tracks.len().to_string()));
            detail.tracks.push(track.clone());
        }
        Ok(())
    }

    async fn remove_from_playlist(
        &self,
        id: &str,
        positions: &[usize],
        before: &PlaylistDetail,
    ) -> Result<(), MusicError> {
        let mut state = self.call(format!("remove_from_playlist {id} {positions:?}"))?;
        let detail = state
            .playlists
            .iter_mut()
            .find(|d| d.playlist.id == id)
            .ok_or(MusicError::NotFound)?;
        let drop: std::collections::HashSet<usize> = positions.iter().copied().collect();
        detail.tracks = playlist_order::without(&before.tracks, &drop);
        detail.entry_ids = playlist_order::without(&before.entry_ids, &drop);
        Ok(())
    }

    async fn move_in_playlist(
        &self,
        id: &str,
        from: usize,
        to: usize,
        before: &PlaylistDetail,
    ) -> Result<(), MusicError> {
        let mut state = self.call(format!("move_in_playlist {id} {from} {to}"))?;
        let detail = state
            .playlists
            .iter_mut()
            .find(|d| d.playlist.id == id)
            .ok_or(MusicError::NotFound)?;
        detail.tracks = playlist_order::moved(&before.tracks, from, to);
        detail.entry_ids = playlist_order::moved(&before.entry_ids, from, to);
        Ok(())
    }

    async fn libraries(&self) -> Result<Vec<MusicLibrary>, MusicError> {
        Ok(self.call("libraries")?.libraries.clone())
    }

    fn selected_library(&self) -> Option<String> {
        self.st().selected_library.clone()
    }

    fn select_library(&self, id: Option<String>) {
        self.st().selected_library = id;
    }

    fn image_url(&self, image: &ImageRef, edge: u32) -> Option<String> {
        Some(format!(
            "mock://{}/image/{}?edge={edge}",
            self.account.server, image.id
        ))
    }

    fn hero_image_url(&self, image: &ImageRef, width: u32) -> Option<String> {
        Some(format!(
            "mock://{}/hero/{}?width={width}",
            self.account.server, image.id
        ))
    }

    fn profile_image_url(&self, _edge: u32) -> Option<String> {
        None
    }

    async fn sign_out(&self) {
        self.st().signed_out = true;
    }

    async fn check_login(&self) -> LoginStatus {
        self.st().login.unwrap_or(LoginStatus::Valid)
    }

    async fn probe(&self) -> Result<String, MusicError> {
        let login = self.call("probe")?.login;
        if login == Some(LoginStatus::Invalid) {
            return Err(MusicError::Server {
                code: 40,
                message: None,
            });
        }
        Ok("Mock 1.0".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::PlaybackState;
    use futures_executor::block_on;
    use std::sync::Arc;

    fn source() -> MockSource {
        let track = |id: &str, album: &str, n: u32| Track {
            album_id: Some(album.into()),
            track_number: Some(n),
            artist_id: Some("k1".into()),
            ..Track::new(id, id)
        };
        MockSource::new(
            SourceKind::Subsonic,
            AccountKey::new("https://m.example", "anna"),
            "Anna",
        )
        .with_albums(vec![
            Album {
                artist_id: Some("k1".into()),
                year: Some(2020),
                ..Album::new("a1", "Zeta")
            },
            Album {
                artist_id: Some("k1".into()),
                year: Some(2024),
                ..Album::new("a2", "Alpha")
            },
        ])
        .with_artists(vec![Artist::new("k1", "Lina")])
        .with_tracks(vec![
            track("t2", "a1", 2),
            track("t1", "a1", 1),
            track("t3", "a2", 1),
        ])
    }

    #[test]
    fn works_behind_a_trait_object() {
        let source: Arc<dyn MusicSource> = Arc::new(source());
        let page = block_on(source.albums(ListQuery::new(AlbumSort::Name))).expect("albums");
        assert_eq!(
            page.items
                .iter()
                .map(|a| a.title.as_str())
                .collect::<Vec<_>>(),
            ["Alpha", "Zeta"]
        );
        assert_eq!(page.next_offset, None);
        let detail = block_on(source.album("a1")).expect("album");
        assert_eq!(
            detail
                .tracks
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            ["t1", "t2"]
        );
        assert_eq!(block_on(source.album("nope")), Err(MusicError::NotFound));
    }

    #[test]
    fn pages_continue_until_the_end() {
        let source = source();
        let mut query = ListQuery::new(AlbumSort::Name);
        query.count = 1;
        let first = block_on(source.albums(query)).expect("first");
        assert_eq!(first.next_offset, Some(1));
        query.offset = 1;
        assert_eq!(
            block_on(source.albums(query)).expect("second").next_offset,
            None
        );
    }

    #[test]
    fn favourites_playlists_and_reports_are_recorded() {
        let source = source();
        block_on(source.set_favourites(&["t1".into(), "t3".into()], true)).expect("favourites");
        let hearts: Vec<String> = block_on(source.favourite_tracks())
            .expect("hearts")
            .into_iter()
            .map(|t| t.id)
            .collect();
        assert_eq!(hearts, ["t1", "t3"]);

        let tracks = [
            Track::new("t1", "t1"),
            Track::new("t2", "t2"),
            Track::new("t3", "t3"),
        ];
        let playlist = block_on(source.create_playlist("Mix", &tracks)).expect("create");
        let before = block_on(source.playlist(&playlist.id)).expect("detail");
        block_on(source.move_in_playlist(&playlist.id, 2, 0, &before)).expect("move");
        let after = block_on(source.playlist(&playlist.id)).expect("detail");
        assert_eq!(
            after
                .tracks
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            ["t3", "t1", "t2"]
        );
        block_on(source.remove_from_playlist(&playlist.id, &[0], &after)).expect("remove");
        assert_eq!(
            block_on(source.playlist(&playlist.id))
                .expect("detail")
                .tracks
                .len(),
            2
        );

        let state = PlaybackState::new(tracks[0].clone(), 12.0, false, PlayKind::Direct);
        block_on(source.report(PlayReport::Started(state)));
        block_on(source.scrobble(&tracks[0], 5, false)).expect("scrobble");
        assert_eq!(source.reports().len(), 1);
        assert_eq!(source.scrobbles(), [("t1".to_string(), 5, false)]);
        assert!(
            source
                .calls()
                .contains(&"set_favourite track:t1 true".to_string())
        );
    }

    #[test]
    fn an_injected_failure_reaches_the_caller_and_login_status_is_settable() {
        let source = source().with_login(LoginStatus::Invalid);
        source.fail_with(Some(MusicError::Server {
            code: 40,
            message: None,
        }));
        let error = block_on(source.playlists()).expect_err("fails");
        assert_eq!(LoginStatus::from_error(&error), LoginStatus::Invalid);
        assert_eq!(block_on(source.check_login()), LoginStatus::Invalid);
        source.fail_with(None);
        assert!(block_on(source.playlists()).is_ok());
        assert!(source.capabilities().server_queue);
        assert_eq!(block_on(source.server_queue()), Ok(None));
    }

    #[test]
    fn the_selected_library_is_kept() {
        let source = source();
        assert_eq!(source.selected_library(), None);
        source.select_library(Some("m2".into()));
        assert_eq!(source.selected_library().as_deref(), Some("m2"));
    }
}
