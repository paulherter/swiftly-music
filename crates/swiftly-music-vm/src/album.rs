//! **`AlbumVm`: one album page.** The head (title, artist line, "year · n Songs · duration", cover,
//! tint), the track rows and four intents: play all, shuffle, play from a row, toggle a heart.
//!
//! The screen is one enum ([`AlbumScreen`]): loading, loaded, empty (an album without tracks),
//! error. The heart is optimistic: the row flips at once and goes back, with a notice, when the
//! server says no. A heart with a request in flight ignores further taps, so the answers cannot
//! arrive out of order.
//!
//! Playing goes out as a [`PlayRequest`] to the [`PlaySink`] (the player), and the album is put
//! first in the device's recent list ([`AccountStore::remember_recent`]).
//!
//! **Downloads**: the head carries the album's [`DownloadState`] (the button: "Laden", the ring,
//! "Geladen") and every row its song's. `Download` / `RemoveDownload` and the per-song pair go
//! as a [`DownloadRequest`] through the core to the download manager's host; the page listens to
//! the core's download states and rebuilds when they move.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_images::CoverTint;
use swiftly_l10n::{Arg, Locale, Translator};
use swiftly_music::artist_names;
use swiftly_music::list_state::is_connectivity;
use swiftly_music::model::{Album, ArtistRef, CollectionRef, Track};
use swiftly_music::offline::DownloadState;
use swiftly_music::source::{AlbumDetail, FavouriteTarget};
use swiftly_music::time_format;
use swiftly_music::{MusicError, MusicSource};
use swiftly_net::HttpTransport;
use swiftly_runtime::bell::{Bell, Changed};

use crate::core::{DownloadRequest, MusicCore};
use crate::downloaded::album_on_device;
use crate::favourites::flip_album;
use crate::network::{Asked, Comeback, outage_text};
use crate::play::{PlayRequest, PlaySink, enqueue_at, start_song_mix, track_at};
use crate::rows::{AlbumCard, album_cards, length_text};
use crate::sign_in_text::music_error_text;
use crate::view::{ImageUrls, Now, tint_key};

/// Bits of the parts of [`AlbumVm`].
pub mod album_part {
    /// The whole page.
    pub const VIEW: u32 = 1;
}

/// The head of the page.
#[derive(Debug, Clone, PartialEq)]
pub struct AlbumHead {
    /// The album's title.
    pub title: String,
    /// "A, B und C"; `None` when the server names no artist.
    pub artist_line: Option<String>,
    /// "Rock · 2023 · 12 Songs · 41 Min.": the parts the server knows, in this order.
    pub facts: String,
    /// The cover at every tier; `None` without a cover.
    pub cover: Option<ImageUrls>,
    /// The key of the cover tint (see [`crate::TINT_EDGE`]).
    pub tint_key: Option<String>,
    /// The tint, once the cover was seen ([`AlbumVm::cover_seen`], or on any earlier screen under
    /// the same key).
    pub tint: Option<CoverTint>,
    /// The album has a heart.
    pub favourite: bool,
    /// Whether the server said so. While the page shows only the device's copy nobody knows: draw no
    /// heart button then (the intent does nothing).
    pub favourite_known: bool,
    /// The (first) artist's id, for "Go to artist".
    pub artist_id: Option<String>,
    /// Where the album's download stands (the download button).
    pub download: DownloadState,
    /// The release day in words ("12. März 2024"); `None` when the server knows no full date.
    pub release_date: Option<String>,
    /// How many tracks the album has (the stated count, else the loaded rows); `None` for none.
    pub track_count: Option<u32>,
    /// The album's length in seconds (stated, else summed over the tracks); `None` when unknown.
    pub duration_secs: Option<f64>,
    /// "14 Songs, 48 Minuten" / "14 Songs, 1 Stunde, 12 Minuten": the parts that are known;
    /// `None` when there is nothing to say.
    pub summary: Option<String>,
    /// The record label; `None` when the server names none.
    pub label: Option<String>,
    /// "Mehr von <Künstler>": the artist's other releases; `None` until they are loaded, when the
    /// artist has no other release or the request failed.
    pub more_by: Option<MoreBy>,
    /// Every artist of `artist_line`, in its order; one with an id opens its page.
    pub artists: Vec<ArtistRef>,
}

/// The rail under the end of an album page.
#[derive(Debug, Clone, PartialEq)]
pub struct MoreBy {
    /// "Mehr von <Künstler>".
    pub title: String,
    /// The artist's id (the rail's "show all" opens the artist).
    pub artist_id: String,
    /// The other albums and singles, newest first (at most [`MORE_BY_MAX`]); the second line is the year.
    pub albums: Vec<AlbumCard>,
}

/// How many releases the "Mehr von" rail holds.
pub const MORE_BY_MAX: usize = 20;

/// One row of the track list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackRow {
    /// The track's id.
    pub id: String,
    /// The position in the list (what `PlayFrom` takes).
    pub index: usize,
    /// The number shown: the track number, else the position.
    pub number: u32,
    /// The title.
    pub title: String,
    /// The artists that are not the album's: "feat." line, `None` when there are none.
    pub extra_artists: Option<String>,
    /// "4:07"; `None` when the server does not know.
    pub duration: Option<String>,
    /// This is the track playing now.
    pub playing: bool,
    /// The track has a heart.
    pub favourite: bool,
    /// The track's own (first) artist, if the server says; on a compilation not the album's artist
    /// (the host's "Zum Künstler").
    pub artist_id: Option<String>,
    /// Where the song's download stands ("Laden" / "Geladen" in the row's menu).
    pub download: DownloadState,
    /// Every artist of the song (the album's too); one with an id opens its page.
    pub artists: Vec<ArtistRef>,
    /// The disc the song is on; `None` on an album with one disc.
    pub disc: Option<u32>,
    /// "CD 2" above the first song of every disc; `None` on the other rows and on an album with
    /// one disc.
    pub disc_title: Option<String>,
}

/// The screen as one enum.
#[derive(Debug, Clone, PartialEq)]
pub enum AlbumScreen {
    /// Placeholders.
    Loading,
    /// Head and rows.
    Loaded {
        /// The head.
        head: AlbumHead,
        /// The tracks in order.
        rows: Vec<TrackRow>,
    },
    /// The album exists and has no tracks.
    Empty {
        /// The head.
        head: AlbumHead,
        /// "Hier ist noch nichts".
        title: String,
    },
    /// Loading failed.
    Error {
        /// What went wrong, in words.
        message: String,
        /// The button.
        retry_label: String,
    },
}

/// The one part of [`AlbumVm`].
#[derive(Debug, Clone, PartialEq)]
pub struct AlbumView {
    /// The screen.
    pub screen: AlbumScreen,
    /// A heart that the server refused or a mix that did not come, in words, until the next intent.
    pub notice: Option<String>,
    /// The play button.
    pub play_label: String,
    /// The shuffle button.
    pub shuffle_label: String,
    /// "Laden": the download button and the song menu while not loaded.
    pub download_label: String,
    /// "Download entfernen": the button and the menu once loaded.
    pub remove_download_label: String,
    /// Why the page shows the copy on the device, in words: the server gave no answer. `None`
    /// while the first try is on its way and once the server answered.
    pub outage: Option<String>,
}

/// Which heart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heart {
    /// The album's.
    Album,
    /// The track at this index.
    Track(usize),
}

/// What the screen can ask of [`AlbumVm`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlbumIntent {
    /// The page appears: loads the album (once; a second `Load` does nothing).
    Load,
    /// "Erneut versuchen" after an error.
    Retry,
    /// "Abspielen".
    PlayAll,
    /// "Zufall".
    Shuffle,
    /// A tap on the row at this index.
    PlayFrom(usize),
    /// "Play next" in the menu: the whole album behind the song that plays.
    PlayNext,
    /// "Add to queue" in the menu: the whole album at the end of the queue.
    AddToQueue,
    /// **Play next** on one row (swipe or row menu): the song at this index goes right behind the
    /// running one.
    SongPlayNext(usize),
    /// **Add to queue** on one row: the song at this index goes to the end of the queue.
    SongAddToQueue(usize),
    /// "Mix zu diesem Song" on one row (`TrackRow.index`): a mix of songs like that one.
    SongMix(usize),
    /// A tap on a heart.
    ToggleFavourite(Heart),
    /// **"Laden"**: the whole album onto the device (also a retry after `Failed`).
    Download,
    /// **"Download entfernen"**: the album's files go (songs another download needs stay).
    RemoveDownload,
    /// "Laden" on one row (`TrackRow.index`): only that song.
    DownloadSong(usize),
    /// "Download entfernen" on one row: the song leaves the single-song set.
    RemoveSongDownload(usize),
    /// The notice was read.
    DismissNotice,
    /// The player's current track changed (`None`: nothing plays).
    SetPlaying(Option<String>),
}

// One value per album page: boxing the album would only add indirection.
#[allow(clippy::large_enum_variant)]
enum Data {
    Loading,
    Loaded { album: Album, tracks: Vec<Track> },
    Failed(MusicError),
}

/// The artist's other releases, once the artist page answered.
struct MoreByData {
    artist_name: String,
    artist_id: String,
    albums: Vec<Album>,
}

struct Live {
    data: Data,
    /// A load is running (or done): `Load` starts one only when `data` is `Loading` and none runs.
    loading: bool,
    /// `data` is the copy on the device: the server has not answered yet, or cannot be reached.
    from_device: bool,
    /// Why the server gave no answer; read only with `from_device`.
    unreached: Option<MusicError>,
    /// Moves with every load; the answer of an abandoned one is dropped.
    run: u64,
    playing: Option<String>,
    notice: Option<String>,
    /// Hearts with a request in flight (`album` or `track:<id>`).
    pending: HashSet<String>,
    /// The "Mehr von" data of the loaded album (of this run).
    more_by: Option<MoreByData>,
    /// What the request on its way has to respect.
    asked: Asked,
    view: Arc<AlbumView>,
}

impl Live {
    /// A request for the page leaves now.
    fn asked_now(&mut self) {
        let own = match &self.data {
            Data::Loaded { album, .. } if !self.pending.contains("album") => Some(album.favourite),
            _ => None,
        };
        self.asked.start(own);
    }
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    source: Option<Arc<dyn MusicSource>>,
    album_id: String,
    sink: Arc<dyn PlaySink>,
    translator: Translator,
    locale: String,
    now: Now,
    live: Mutex<Live>,
    comeback: Comeback,
    bell: Arc<Bell>,
}

/// One album page's view model: `send(intent)`, the `view()` snapshot, `version()`, `changed(seen)`.
pub struct AlbumVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for AlbumVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

impl<T: HttpTransport + 'static> AlbumVm<T> {
    /// The page of `album_id` on the core's active account; texts in `locale`. Send
    /// [`AlbumIntent::Load`] when it appears.
    pub fn new(
        core: MusicCore<T>,
        locale: Locale,
        album_id: impl Into<String>,
        sink: Arc<dyn PlaySink>,
        now: Now,
    ) -> Self {
        let source = core.active_source();
        let shell = Shell {
            core,
            source,
            album_id: album_id.into(),
            sink,
            locale: locale.tag(),
            translator: Translator::new(locale),
            now,
            live: Mutex::new(Live {
                data: Data::Loading,
                loading: false,
                from_device: false,
                unreached: None,
                run: 0,
                playing: None,
                notice: None,
                pending: HashSet::new(),
                more_by: None,
                asked: Asked::default(),
                view: Arc::new(AlbumView {
                    screen: AlbumScreen::Loading,
                    notice: None,
                    play_label: String::new(),
                    shuffle_label: String::new(),
                    download_label: String::new(),
                    remove_download_label: String::new(),
                    outage: None,
                }),
            }),
            comeback: Comeback::default(),
            bell: Bell::new(),
        };
        let vm = Self {
            shell: Arc::new(shell),
        };
        vm.rebuild();
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_hearts(move |id, on| {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.heart_elsewhere(id, on);
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_downloads(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.rebuild();
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_collection_hearts(move |target, on| {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.collection_heart(target, on);
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_network(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.network_back();
                true
            })
        });
        vm
    }

    /// Another screen (the player) changed the heart of a track this page may list.
    fn heart_elsewhere(&self, id: &str, on: bool) {
        let changed = {
            let mut live = self.live();
            if live.loading {
                live.asked.heart(id, on);
            }
            match &mut live.data {
                Data::Loaded { tracks, .. } => {
                    tracks
                        .iter_mut()
                        .filter(|t| t.id == id && t.favourite != on)
                        .map(|t| t.favourite = on)
                        .count()
                        > 0
                }
                _ => false,
            }
        };
        if changed {
            self.rebuild();
        }
    }

    /// The heart of an album changed, here or on another screen: this one, or one of "Mehr von".
    fn collection_heart(&self, target: &FavouriteTarget, on: bool) {
        let changed = {
            let mut live = self.live();
            let own = match &mut live.data {
                Data::Loaded { album, .. } => flip_album(std::slice::from_mut(album), target, on),
                _ => false,
            };
            let more = live
                .more_by
                .as_mut()
                .is_some_and(|more| flip_album(&mut more.albums, target, on));
            own || more
        };
        if changed {
            self.rebuild();
        }
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// What the page shows now.
    pub fn view(&self) -> Arc<AlbumView> {
        Arc::clone(&self.live().view)
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.shell.bell.version()
    }

    /// Waits until the view model is newer than `seen`. While somebody waits here the page counts as
    /// looked at: it follows the network's return.
    pub fn changed(&self, seen: u64) -> Changed {
        let changed = self.shell.bell.changed(seen);
        self.catch_up();
        changed
    }

    /// **The cover was decoded** (RGBA, any size): computes its tint once, remembers it in the
    /// core under the head's `tint_key` and moves the version, so the head carries the tint. A
    /// cover seen before changes nothing. `None` without a cover or when the buffer does not fit.
    pub fn cover_seen(&self, rgba: &[u8], width: usize, height: usize) -> Option<CoverTint> {
        let key = self.head_tint_key()?;
        let tint = self.shell.core.cover_seen(&key, rgba, width, height)?;
        self.rebuild();
        Some(tint)
    }

    fn head_tint_key(&self) -> Option<String> {
        let live = self.live();
        match &live.data {
            Data::Loaded { album, .. } => album
                .image
                .as_ref()
                .and_then(|i| self.shell.source.as_deref().and_then(|s| tint_key(s, i))),
            _ => None,
        }
    }

    /// An intent from the screen. Never blocks: requests run on the host's spawner.
    pub fn send(&self, intent: AlbumIntent) {
        match intent {
            AlbumIntent::Load => self.load(false),
            AlbumIntent::Retry => self.load(true),
            AlbumIntent::PlayAll => self.play(0, false),
            AlbumIntent::Shuffle => self.play(0, true),
            AlbumIntent::PlayFrom(index) => self.play(index, false),
            AlbumIntent::PlayNext => self.enqueue(true),
            AlbumIntent::AddToQueue => self.enqueue(false),
            AlbumIntent::SongPlayNext(index) => self.enqueue_song(index, true),
            AlbumIntent::SongAddToQueue(index) => self.enqueue_song(index, false),
            AlbumIntent::SongMix(index) => self.song_mix(index),
            AlbumIntent::ToggleFavourite(heart) => self.toggle(heart),
            AlbumIntent::Download => self.download(),
            AlbumIntent::RemoveDownload => {
                self.shell
                    .core
                    .request_download(DownloadRequest::RemoveCollection {
                        key: CollectionRef::new(
                            swiftly_music::model::CollectionKind::Album,
                            self.shell.album_id.clone(),
                            "",
                        )
                        .key(),
                    });
            }
            AlbumIntent::DownloadSong(index) => self.download_song(index, true),
            AlbumIntent::RemoveSongDownload(index) => self.download_song(index, false),
            AlbumIntent::DismissNotice => {
                self.live().notice = None;
                self.rebuild();
            }
            AlbumIntent::SetPlaying(id) => {
                self.live().playing = id;
                self.rebuild();
            }
        }
    }

    // ---- loading

    /// Asks the server. An album on the device is there at once and stays when the server cannot be
    /// reached; the server's answer replaces it.
    fn load(&self, retry: bool) {
        let run = {
            let mut live = self.live();
            let wanted = match live.data {
                Data::Loading => !live.loading,
                Data::Failed(_) => retry,
                Data::Loaded { .. } => live.from_device && !live.loading,
            };
            if !wanted {
                return;
            }
            live.loading = true;
            live.run += 1;
            if !live.from_device {
                live.data = Data::Loading;
                if let Some((album, mut tracks)) =
                    album_on_device(&self.shell.core, &self.shell.album_id)
                {
                    self.shell.core.heart_overlay(&mut tracks);
                    live.data = Data::Loaded { album, tracks };
                    live.from_device = true;
                }
            }
            live.asked_now();
            live.run
        };
        self.rebuild();
        self.ask(run);
    }

    /// Asks the server for the album.
    fn ask(&self, run: u64) {
        let since = self.shell.core.heart_moment();
        let Some(source) = self.shell.source.clone() else {
            self.loaded(run, since, Err(MusicError::NotSignedIn));
            return;
        };
        let me = self.clone();
        let id = self.shell.album_id.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let result = source.album(&id).await;
                me.loaded(run, since, result);
            }));
    }

    /// The network is back: asks again now when somebody looks at the page, else once somebody does.
    fn network_back(&self) {
        self.shell.comeback.note();
        self.catch_up();
    }

    /// Asks again if the page is behind and somebody looks at it.
    fn catch_up(&self) {
        if self.shell.bell.waiting() > 0 && self.shell.comeback.take(&self.shell.core) {
            self.ask_again();
        }
    }

    /// The server's album again. What is shown stays until the answer is there.
    fn ask_again(&self) {
        let run = {
            let mut live = self.live();
            if live.loading {
                live.asked.again = true;
                return;
            }
            match &live.data {
                Data::Loaded { .. } => {
                    live.loading = true;
                    live.asked_now();
                    Some(live.run)
                }
                Data::Failed(error) if is_connectivity(error) => None,
                Data::Loading | Data::Failed(_) => return,
            }
        };
        match run {
            Some(run) => self.ask(run),
            None => self.load(true),
        }
    }

    /// `since`: when the request left ([`MusicCore::heart_moment`]).
    fn loaded(&self, run: u64, since: u64, result: Result<AlbumDetail, MusicError>) {
        let mut more_by_from: Option<String> = None;
        if let Some(source) = &self.shell.source {
            self.shell.core.login_seen(source, result.as_ref().err());
        }
        let again = {
            let mut live = self.live();
            if live.run != run {
                return;
            }
            live.loading = false;
            let again = live.asked.again && result.is_err();
            match result {
                Ok(mut detail) => {
                    live.asked.keep_hearts(&mut detail.tracks);
                    self.shell.core.heart_overlay(&mut detail.tracks);
                    self.shell
                        .core
                        .hearts_since(since)
                        .onto_albums(std::slice::from_mut(&mut detail.album));
                    if let Data::Loaded { album, .. } = &live.data {
                        detail.album.favourite = live.asked.own_heart(
                            album.favourite,
                            detail.album.favourite,
                            live.pending.contains("album"),
                        );
                    }
                    more_by_from = detail.album.artist_id.clone();
                    // The rail of the same artist stays until its own answer comes.
                    live.more_by = live
                        .more_by
                        .take()
                        .filter(|more| more_by_from.as_ref() == Some(&more.artist_id));
                    live.from_device = false;
                    live.unreached = None;
                    live.data = Data::Loaded {
                        album: detail.album,
                        tracks: detail.tracks,
                    };
                }
                // What is shown stays open: the copy on the device, or what the server said before.
                Err(error) if matches!(live.data, Data::Loaded { .. }) => {
                    live.unreached = Some(error);
                }
                Err(error) => live.data = Data::Failed(error),
            }
            again
        };
        if again {
            self.network_back();
        }
        self.rebuild();
        if let Some(artist_id) = more_by_from {
            self.load_more_by(run, artist_id);
        }
    }

    /// Asks for the artist's other releases (the same request as the artist page); the rail stays
    /// away when it fails or has nothing to show.
    fn load_more_by(&self, run: u64, artist_id: String) {
        let Some(source) = self.shell.source.clone() else {
            return;
        };
        let me = self.clone();
        let since = self.shell.core.heart_moment();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let Ok(mut detail) = source.artist(&artist_id).await else {
                    return;
                };
                {
                    let mut live = me.live();
                    if live.run != run {
                        return;
                    }
                    me.shell
                        .core
                        .hearts_since(since)
                        .onto_albums(&mut detail.albums);
                    live.more_by = Some(MoreByData {
                        artist_name: detail.artist.name.clone(),
                        artist_id,
                        albums: detail.albums,
                    });
                }
                me.rebuild();
            }));
    }

    // ---- playing

    fn play(&self, start: usize, shuffle: bool) {
        let request = {
            let live = self.live();
            let Data::Loaded { album, tracks } = &live.data else {
                return;
            };
            if tracks.is_empty() || start >= tracks.len() {
                return;
            }
            PlayRequest {
                collection: CollectionRef::from_album(album, None),
                tracks: tracks.clone(),
                start,
                shuffle,
            }
        };
        if let Some(store) = self.shell.core.active_store() {
            store.remember_recent(request.collection.clone(), (self.shell.now)());
        }
        self.live().notice = None;
        self.rebuild();
        self.shell.sink.play(request);
    }

    fn enqueue(&self, next: bool) {
        let tracks = {
            let live = self.live();
            let Data::Loaded { tracks, .. } = &live.data else {
                return;
            };
            tracks.clone()
        };
        self.shell.sink.enqueue(tracks, next);
    }

    fn enqueue_song(&self, index: usize, next: bool) {
        let live = self.live();
        let Data::Loaded { tracks, .. } = &live.data else {
            return;
        };
        enqueue_at(&*self.shell.sink, tracks, index, next);
    }

    fn song_mix(&self, index: usize) {
        let track = {
            let live = self.live();
            let Data::Loaded { tracks, .. } = &live.data else {
                return;
            };
            track_at(tracks, index)
        };
        self.live().notice = None;
        self.rebuild();
        let me = self.clone();
        start_song_mix(
            &self.shell.core,
            self.shell.source.clone(),
            Arc::clone(&self.shell.sink),
            &self.shell.translator,
            track,
            move |notice| {
                me.live().notice = Some(notice);
                me.rebuild();
            },
        );
    }

    // ---- downloads

    /// The whole album, with the tracks the page has (no second request to the server). Outside
    /// the page's lock: the host answers by publishing the states, which rebuilds this page.
    fn download(&self) {
        let request = {
            let live = self.live();
            let Data::Loaded { album, tracks } = &live.data else {
                return;
            };
            DownloadRequest::Collection {
                reference: CollectionRef::from_album(album, None),
                tracks: tracks.clone(),
            }
        };
        self.shell.core.request_download(request);
    }

    fn download_song(&self, index: usize, on: bool) {
        let track = {
            let live = self.live();
            let Data::Loaded { tracks, .. } = &live.data else {
                return;
            };
            track_at(tracks, index)
        };
        let Some(track) = track else {
            return;
        };
        let request = if on {
            DownloadRequest::Song { track }
        } else {
            DownloadRequest::RemoveSong { id: track.id }
        };
        self.shell.core.request_download(request);
    }

    // ---- hearts

    fn toggle(&self, heart: Heart) {
        let Some(source) = self.shell.source.clone() else {
            return;
        };
        let (target, key, on) = {
            let mut live = self.live();
            let live = &mut *live;
            // The copy on the device does not know the album's heart: a tap could send the wrong way.
            if live.from_device && matches!(heart, Heart::Album) {
                return;
            }
            let Data::Loaded { album, tracks } = &mut live.data else {
                return;
            };
            let (target, key, flag) = match heart {
                Heart::Album => (
                    FavouriteTarget::Album(album.id.clone()),
                    "album".to_owned(),
                    &mut album.favourite,
                ),
                Heart::Track(i) => {
                    let Some(track) = tracks.get_mut(i) else {
                        return;
                    };
                    (
                        FavouriteTarget::Track(track.id.clone()),
                        format!("track:{}", track.id),
                        &mut track.favourite,
                    )
                }
            };
            let started = match heart {
                Heart::Album => {
                    let begun = self.shell.core.begin_collection_heart(&target, !*flag);
                    if begun {
                        live.pending.insert(key.clone());
                    }
                    begun
                }
                Heart::Track(_) => {
                    let id = key.trim_start_matches("track:");
                    self.shell.core.begin_heart(id, !*flag)
                }
            };
            if !started {
                return;
            }
            *flag = !*flag;
            live.notice = None;
            (target, key, *flag)
        };
        self.rebuild();
        match &target {
            FavouriteTarget::Track(id) => self.shell.core.announce_heart(id, on),
            _ => self.shell.core.announce_collection_heart(&target, on),
        }
        let me = self.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let result = me.shell.core.send_heart(&source, &target, on).await;
                me.heart_answered(&target, &key, on, result);
            }));
    }

    fn heart_answered(
        &self,
        target: &FavouriteTarget,
        key: &str,
        on: bool,
        result: Result<(), MusicError>,
    ) {
        let failed = result.is_err();
        let ours = match target {
            FavouriteTarget::Track(id) => {
                self.shell.core.finish_heart(id);
                true
            }
            _ => self
                .shell
                .core
                .finish_collection_heart(target, on != failed),
        };
        {
            let mut live = self.live();
            live.pending.remove(key);
            if let Err(error) = result {
                if let Data::Loaded { album, tracks } = &mut live.data {
                    match target {
                        FavouriteTarget::Album(_) => album.favourite = !on,
                        FavouriteTarget::Track(id) => tracks
                            .iter_mut()
                            .filter(|t| &t.id == id)
                            .for_each(|t| t.favourite = !on),
                        FavouriteTarget::Artist(_) | FavouriteTarget::Playlist(_) => {}
                    }
                }
                live.notice = Some(music_error_text(&self.shell.translator, &error));
            }
        }
        self.rebuild();
        if failed && ours {
            match target {
                FavouriteTarget::Track(id) => self.shell.core.announce_heart(id, !on),
                _ => self.shell.core.announce_collection_heart(target, !on),
            }
        }
    }

    // ---- view

    /// Rebuilds the view from the data and rings when it changed.
    fn rebuild(&self) {
        // Build, compare and store under ONE lock: two threads building one after the other must
        // not store the older view last.
        let mut live = self.live();
        let view = build_view(&self.shell, &live);
        if *live.view != view {
            live.view = Arc::new(view);
            drop(live);
            self.shell.bell.bump(&[0]);
        }
    }
}

fn build_view<T: HttpTransport + 'static>(shell: &Shell<T>, live: &Live) -> AlbumView {
    let tr = &shell.translator;
    let screen = match &live.data {
        Data::Loading => AlbumScreen::Loading,
        Data::Failed(error) => AlbumScreen::Error {
            message: music_error_text(tr, error),
            retry_label: tr.t("Erneut versuchen"),
        },
        Data::Loaded { album, tracks } => {
            let downloads = shell.core.downloads();
            let head = head_of(
                shell,
                album,
                tracks,
                &downloads,
                live.more_by.as_ref(),
                live.from_device,
            );
            if tracks.is_empty() {
                AlbumScreen::Empty {
                    head,
                    title: tr.t("Hier ist noch nichts"),
                }
            } else {
                AlbumScreen::Loaded {
                    head,
                    rows: rows_of(shell, album, tracks, live.playing.as_deref(), &downloads),
                }
            }
        }
    };
    AlbumView {
        screen,
        notice: live.notice.clone(),
        play_label: tr.t("Abspielen (Musik)"),
        shuffle_label: tr.t("Zufall"),
        download_label: tr.t("Laden"),
        remove_download_label: tr.t("Download entfernen"),
        outage: outage_text(tr, live.unreached.as_ref().filter(|_| live.from_device)),
    }
}

fn head_of<T: HttpTransport + 'static>(
    shell: &Shell<T>,
    album: &Album,
    tracks: &[Track],
    downloads: &swiftly_music::offline::DownloadSnapshot,
    more_by: Option<&MoreByData>,
    from_device: bool,
) -> AlbumHead {
    let tr = &shell.translator;
    let source = shell.source.as_deref();
    let key = album
        .image
        .as_ref()
        .and_then(|i| source.and_then(|s| tint_key(s, i)));
    let songs = album
        .track_count
        .map(|n| n as usize)
        .filter(|&n| n > 0)
        .unwrap_or(tracks.len());
    let seconds = album
        .duration_secs
        .filter(|s| *s > 0.0)
        .unwrap_or_else(|| tracks.iter().filter_map(|t| t.duration_secs).sum());
    let mut facts: Vec<String> = Vec::new();
    // The server's first genre leads the line, like the draft ("Rock · 2014 · 15 Songs · 74 Min.").
    if let Some(genre) = album
        .genres
        .iter()
        .map(|g| g.trim())
        .find(|g| !g.is_empty())
    {
        facts.push(genre.to_string());
    }
    if let Some(year) = album.year.filter(|y| *y > 0) {
        facts.push(year.to_string());
    }
    if songs > 0 {
        facts.push(tr.plural("%lld Songs", i64::try_from(songs).unwrap_or(i64::MAX), &[]));
    }
    if let Some(text) = length_text(tr, seconds) {
        facts.push(text);
    }
    let known_seconds = (seconds > 0.0).then_some(seconds);
    let more_by = source.zip(more_by).and_then(|(source, data)| {
        let others = data
            .albums
            .iter()
            .filter(|a| a.id != album.id)
            .take(MORE_BY_MAX);
        let albums: Vec<AlbumCard> = album_cards(source, &shell.locale, others, true);
        (!albums.is_empty()).then(|| MoreBy {
            title: tr.t_args("Mehr von %@", &[Arg::Str(data.artist_name.clone())]),
            artist_id: data.artist_id.clone(),
            albums,
        })
    });
    AlbumHead {
        title: album.title.clone(),
        artist_line: artist_names::line(&album.artist_names(), &shell.locale),
        facts: facts.join(" \u{b7} "),
        cover: album
            .image
            .as_ref()
            .and_then(|i| source.map(|s| ImageUrls::of(s, i))),
        tint: key.as_deref().and_then(|k| shell.core.tint(k)),
        tint_key: key,
        favourite: album.favourite,
        favourite_known: !from_device,
        artist_id: album.artist_id.clone(),
        download: downloads.collection(&CollectionRef::from_album(album, None).key()),
        release_date: album
            .release_date
            .as_deref()
            .and_then(|day| date_text(tr, day)),
        track_count: u32::try_from(songs).ok().filter(|n| *n > 0),
        duration_secs: known_seconds,
        summary: summary_text(tr, songs, seconds),
        label: album
            .label
            .as_deref()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned),
        more_by,
        artists: album.artist_links(),
    }
}

/// "12. M\u{e4}rz 2024" from `YYYY-MM-DD`, month names and order through the l10n tables; `None` for anything that
/// is not a real day.
pub(crate) fn date_text(tr: &Translator, day: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "Monat Januar",
        "Monat Februar",
        "Monat M\u{e4}rz",
        "Monat April",
        "Monat Mai",
        "Monat Juni",
        "Monat Juli",
        "Monat August",
        "Monat September",
        "Monat Oktober",
        "Monat November",
        "Monat Dezember",
    ];
    let mut parts = day.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: usize = parts.next()?.parse().ok()?;
    let date: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || year < 1 || !(1..=31).contains(&date) {
        return None;
    }
    let name = tr.t(MONTHS.get(month.checked_sub(1)?)?);
    Some(tr.t_args(
        "%1$@. %2$@ %3$@",
        &[
            Arg::Str(date.to_string()),
            Arg::Str(name),
            Arg::Str(year.to_string()),
        ],
    ))
}

/// "14 Songs, 48 Minuten" (an hour or more: "14 Songs, 1 Stunde, 12 Minuten"); a part that is not known stays out.
pub(crate) fn summary_text(tr: &Translator, songs: usize, seconds: f64) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if songs > 0 {
        parts.push(tr.plural("%lld Songs", i64::try_from(songs).unwrap_or(i64::MAX), &[]));
    }
    let minutes = i64::from(time_format::minutes(seconds));
    if minutes >= 60 {
        parts.push(tr.plural("%lld Stunden", minutes / 60, &[]));
    }
    if minutes > 0 && (minutes < 60 || minutes % 60 != 0) {
        parts.push(tr.plural("%lld Minuten", minutes % 60, &[]));
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn rows_of<T: HttpTransport + 'static>(
    shell: &Shell<T>,
    album: &Album,
    tracks: &[Track],
    playing: Option<&str>,
    downloads: &swiftly_music::offline::DownloadSnapshot,
) -> Vec<TrackRow> {
    let own: HashSet<String> = album
        .artist_names()
        .iter()
        .map(|n| n.to_lowercase())
        .collect();
    let disc_of = |track: &Track| track.disc_number.filter(|n| *n > 0).unwrap_or(1);
    let discs: HashSet<u32> = tracks.iter().map(disc_of).collect();
    let several = discs.len() > 1;
    tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let disc = several.then(|| disc_of(track));
            let starts_disc = index
                .checked_sub(1)
                .and_then(|before| tracks.get(before))
                .is_none_or(|before| Some(disc_of(before)) != disc);
            let extra: Vec<String> = track
                .artist_names()
                .into_iter()
                .filter(|n| !own.contains(&n.to_lowercase()))
                .collect();
            TrackRow {
                id: track.id.clone(),
                index,
                number: track
                    .track_number
                    .filter(|n| *n > 0)
                    .unwrap_or_else(|| u32::try_from(index + 1).unwrap_or(u32::MAX)),
                title: track.title.clone(),
                extra_artists: artist_names::line(&extra, &shell.locale),
                duration: track
                    .duration_secs
                    .filter(|s| *s > 0.0)
                    .map(time_format::duration),
                playing: playing == Some(track.id.as_str()),
                favourite: track.favourite,
                artist_id: track.artist_id.clone(),
                download: downloads.song(&track.id),
                artists: track.artist_links(),
                disc,
                disc_title: disc
                    .filter(|_| starts_disc)
                    .map(|n| shell.translator.t_args("CD %@", &[Arg::Str(n.to_string())])),
            }
        })
        .collect()
}
