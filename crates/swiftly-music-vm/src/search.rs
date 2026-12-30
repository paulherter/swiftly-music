//! **`SearchVm`: the search tab.** The idle page (recent searches, genres with a tint), and the
//! results (top result, songs, albums, artists, playlists) as one enum over
//! [`swiftly_music::library::SearchState`].
//!
//! * **Debounce:** typing starts a search only after [`SEARCH_DEBOUNCE`] without another keystroke
//!   (the view model sleeps on the host's [`Sleeper`]; a newer keystroke makes the older wait void).
//!   The page shows the searching state at once and keeps the old results under it.
//! * **Recent searches** are persisted per account, newest first, [`MAX_RECENT`] at most, in the typed
//!   settings store under `letzteSuchen.<account>` (one term per line). A term is remembered when
//!   the user submits it or opens a result ([`SearchIntent::Submit`]), not on every keystroke.
//! * **Top result rule:** the first artist whose name starts with the term (ignoring case), else the
//!   first song. With a kind capsule selected there is no top result.
//! * **Artist section rule:** the Künstler section is left out when its only artist is already the
//!   top result.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_l10n::{Locale, Translator};
use swiftly_music::MusicSource;
use swiftly_music::library::{SEARCH_DEBOUNCE, SearchEvent, SearchKind, SearchState};
use swiftly_music::library_order::LibraryEntry;
use swiftly_music::list_state::is_connectivity;
use swiftly_music::model::{Album, CollectionKind, CollectionRef, Genre, Track};
use swiftly_music::source::{MusicError, SearchResults};
use swiftly_music::subsonic_source::fold;
use swiftly_net::HttpTransport;
use swiftly_runtime::bell::Changed;
use swiftly_settings::Value;
use swiftly_settings::keys::search_history_key;

use crate::cell::Cell;
use crate::core::MusicCore;
use crate::host::Sleeper;
use crate::network::outage_text;
use crate::outside::{OutsideItem, OutsideKind, OutsideSearch};
use crate::play::{
    PlayRequest, PlaySink, enqueue_by_id, request_song_download, start_song_mix, track_by_id,
};
use crate::rows::{EntityRow, Marks, entity_row};
use crate::sign_in_text::music_error_text;
use crate::view::{ImageUrls, tint_key};

/// Recent searches kept.
pub const MAX_RECENT: usize = 10;
/// Genres shown on the idle page.
pub const IDLE_GENRES: usize = 24;

/// Bits of the parts of [`SearchVm`].
pub mod search_part {
    /// The whole page.
    pub const VIEW: u32 = 1;
}

/// One genre tile of the idle page.
#[derive(Debug, Clone, PartialEq)]
pub struct GenreTile {
    /// The genre's name (what `GenreVm` takes).
    pub name: String,
    /// Its picture, if the server has one.
    pub images: Option<ImageUrls>,
    /// The key of the tint of the picture.
    pub tint_key: Option<String>,
}

/// One capsule of the results.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchChip {
    /// Which kind of hit; `None` is the first capsule "Alle".
    pub kind: Option<SearchKind>,
    /// Its label.
    pub label: String,
    /// It is the selected one.
    pub selected: bool,
}

/// The best hit.
#[derive(Debug, Clone, PartialEq)]
pub struct TopResult {
    /// The hit: an artist, a song, an album or a playlist.
    pub row: EntityRow,
    /// "Top-Treffer".
    pub title: String,
}

/// The hits to show.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ResultsView {
    /// The best hit (only without a capsule selected).
    pub top: Option<TopResult>,
    /// Songs, in the server's order.
    pub songs: Vec<EntityRow>,
    /// Albums.
    pub albums: Vec<EntityRow>,
    /// Artists (without the top result when it is their only one).
    pub artists: Vec<EntityRow>,
    /// Playlists.
    pub playlists: Vec<EntityRow>,
    /// Hits the library lacks ("Nicht in deiner Bibliothek"), after the library hits; empty without
    /// a Swiftly Engine that takes requests. Their status is `RequestsPart::state_of(key)`.
    pub outside: Vec<OutsideItem>,
    /// "Nicht in deiner Bibliothek".
    pub outside_title: String,
}

/// The page as one enum.
#[derive(Debug, Clone, PartialEq)]
pub enum SearchScreen {
    /// Nothing typed.
    Idle {
        /// "Zuletzt gesucht".
        recents_title: String,
        /// "Löschen".
        clear_label: String,
        /// The recent terms, newest first.
        recents: Vec<String>,
        /// "Genres".
        genres_title: String,
        /// The genres.
        genres: Vec<GenreTile>,
        /// The genres are still on their way: the page holds their place instead of a hint.
        genres_loading: bool,
    },
    /// A search is running (or waits for the debounce); the old hits stay under it.
    Searching {
        /// The term.
        term: String,
        /// The hits of the previous term, still shown.
        previous: Option<ResultsView>,
    },
    /// Hits.
    Results {
        /// The term.
        term: String,
        /// The hits.
        results: ResultsView,
    },
    /// Nothing found.
    NoResults {
        /// The term.
        term: String,
        /// "Nichts gefunden".
        title: String,
    },
    /// The search failed.
    Failed {
        /// The term.
        term: String,
        /// What went wrong, in words.
        message: String,
        /// The button.
        retry_label: String,
    },
    /// No network.
    Offline {
        /// The term.
        term: String,
        /// "Kein Netz".
        title: String,
        /// The button.
        retry_label: String,
    },
}

/// The one part of [`SearchVm`].
#[derive(Debug, Clone, PartialEq)]
pub struct SearchView {
    /// What stands in the field.
    pub text: String,
    /// The four capsules (shown with results).
    pub chips: Vec<SearchChip>,
    /// The selected capsule; `None` = all.
    pub selected: Option<SearchKind>,
    /// "Kein Netz – nur Geladenes" above device results; `None` with network.
    pub note: Option<String>,
    /// The page.
    pub screen: SearchScreen,
    /// A heart that the server refused or a mix that did not come, in words, until
    /// [`SearchIntent::DismissNotice`] or the next term.
    pub notice: Option<String>,
    /// Why the genres are missing, in words, while the server does not answer; `None` once it did. The page then sends
    /// [`SearchIntent::Load`] again at its pace: that asks quietly, without the placeholders.
    pub outage: Option<String>,
}

/// What the screen can ask of [`SearchVm`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchIntent {
    /// The tab appears, or the account changed: loads the recent terms and the genres.
    Load,
    /// The text field changed.
    SetText {
        /// The whole text now.
        text: String,
    },
    /// The user submitted the term or opened a result: remembers it as a recent search.
    Submit,
    /// A tap on a recent term: puts it into the field and searches.
    TapRecent {
        /// The term.
        term: String,
    },
    /// "Löschen": forgets every recent term.
    ClearRecents,
    /// A swipe on one recent row: forgets that term only.
    RemoveRecent {
        /// The term.
        term: String,
    },
    /// A tap on a capsule; a second tap on the selected one clears it.
    ToggleKind {
        /// Which kind.
        kind: SearchKind,
    },
    /// A tap on the first capsule "Alle": clears the kind.
    ClearKind,
    /// "Erneut versuchen".
    Retry,
    /// The device's network state.
    SetOnline {
        /// Whether there is a network.
        online: bool,
    },
    /// A tap on a song hit: plays the songs of the results from there.
    PlaySong {
        /// The song's id.
        id: String,
    },
    /// **Play next** on a song hit (swipe or row menu): the song goes right behind the running one.
    SongPlayNext {
        /// The song's id.
        id: String,
    },
    /// **The heart** on a song hit: flips it everywhere (the shared favourite store of the core)
    /// and asks the server. A refused heart flips back.
    ToggleFavourite {
        /// The song's id.
        id: String,
    },
    /// **"Mix zu diesem Song"** on a song hit: a mix of songs like that one.
    SongMix {
        /// The song's id.
        id: String,
    },
    /// **Add to queue** on a song hit: the song goes to the end of the queue.
    SongAddToQueue {
        /// The song's id.
        id: String,
    },
    /// **"Laden"** on a song hit: only that song.
    DownloadSong {
        /// The song's id.
        id: String,
    },
    /// **"Download entfernen"** on a song hit.
    RemoveSongDownload {
        /// The song's id.
        id: String,
    },
    /// The notice was read.
    DismissNotice,
}

struct Live {
    source: Option<Arc<dyn MusicSource>>,
    state: SearchState,
    text: String,
    kind: Option<SearchKind>,
    online: bool,
    /// Moves with every keystroke that changes the term; a sleeping search wakes up void.
    typed: u64,
    recents: Vec<String>,
    genres: Vec<Genre>,
    /// A genre fetch for the current source has not answered yet.
    genres_pending: bool,
    /// Why the last genre fetch for the current source failed.
    genres_failed: Option<MusicError>,
    /// A genre fetch is on its way, a quiet one included.
    genres_asked: bool,
    /// How often the network came back; a genre fetch that fails across a return is asked again.
    returns: u64,
    /// What the catalogue outside the library found for the term it names.
    outside: Option<(String, Vec<OutsideItem>)>,
    /// The results in `state` came from the files on the device (no network), not from the server.
    from_device: bool,
    notice: Option<String>,
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    sink: Arc<dyn PlaySink>,
    sleeper: Arc<dyn Sleeper>,
    translator: Translator,
    locale: String,
    live: Mutex<Live>,
    cell: Cell<SearchView>,
    outside_source: Mutex<Option<Arc<dyn OutsideSearch>>>,
}

/// The search tab's view model.
pub struct SearchVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for SearchVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

impl<T: HttpTransport + 'static> SearchVm<T> {
    /// The search tab; `sleeper` times the debounce. Send [`SearchIntent::Load`] when it appears.
    pub fn new(
        core: MusicCore<T>,
        locale: Locale,
        sink: Arc<dyn PlaySink>,
        sleeper: Arc<dyn Sleeper>,
    ) -> Self {
        let vm = Self {
            shell: Arc::new(Shell {
                core,
                sink,
                sleeper,
                locale: locale.tag(),
                translator: Translator::new(locale),
                live: Mutex::new(Live {
                    source: None,
                    state: SearchState::Idle,
                    text: String::new(),
                    kind: None,
                    online: true,
                    typed: 0,
                    recents: Vec::new(),
                    genres: Vec::new(),
                    genres_pending: false,
                    genres_failed: None,
                    genres_asked: false,
                    returns: 0,
                    outside: None,
                    from_device: false,
                    notice: None,
                }),
                outside_source: Mutex::new(None),
                cell: Cell::new(SearchView {
                    text: String::new(),
                    chips: Vec::new(),
                    selected: None,
                    note: None,
                    screen: SearchScreen::Searching {
                        term: String::new(),
                        previous: None,
                    },
                    notice: None,
                    outage: None,
                }),
            }),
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
                Self { shell }.marks_moved();
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_playing(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.marks_moved();
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_library(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.library_chosen();
                true
            })
        });
        vm
    }

    /// A download or the running song moved: the hits on screen follow.
    fn marks_moved(&self) {
        let hits = self.live().state.results().is_some();
        if hits {
            self.rebuild();
        }
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// What the tab shows now.
    pub fn view(&self) -> Arc<SearchView> {
        self.shell.cell.get()
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.shell.cell.version()
    }

    /// Waits until the view model is newer than `seen`.
    pub fn changed(&self, seen: u64) -> Changed {
        self.shell.cell.changed(seen)
    }

    /// An intent from the screen. Never blocks.
    pub fn send(&self, intent: SearchIntent) {
        match intent {
            SearchIntent::Load => self.load(),
            SearchIntent::SetText { text } => self.set_text(&text),
            SearchIntent::Submit => {
                let term = self.live().state.term().to_owned();
                self.remember(&term);
            }
            SearchIntent::TapRecent { term } => {
                self.set_text(&term);
                self.remember(&term);
            }
            SearchIntent::ClearRecents => {
                self.live().recents.clear();
                self.save_recents();
                self.rebuild();
            }
            SearchIntent::RemoveRecent { term } => {
                let term = term.trim().to_lowercase();
                self.live().recents.retain(|t| t.to_lowercase() != term);
                self.save_recents();
                self.rebuild();
            }
            SearchIntent::ToggleKind { kind } => {
                {
                    let mut live = self.live();
                    live.kind = (live.kind != Some(kind)).then_some(kind);
                }
                self.rebuild();
            }
            SearchIntent::ClearKind => {
                self.live().kind = None;
                self.rebuild();
            }
            SearchIntent::Retry => {
                let term = {
                    let mut live = self.live();
                    let state = std::mem::replace(&mut live.state, SearchState::Idle);
                    live.state = state.reduce(SearchEvent::Retry);
                    live.typed += 1;
                    live.state.term().to_owned()
                };
                self.rebuild();
                if !term.is_empty() {
                    self.search_after(0.0, term);
                }
            }
            SearchIntent::SetOnline { online } => {
                let (retry, again, genres) = {
                    let mut live = self.live();
                    let back = online && !live.online;
                    live.online = online;
                    live.returns += u64::from(back);
                    // A search on its way goes on with what is on the device; whatever waits or runs is void.
                    let device = (!online
                        && live.source.is_some()
                        && matches!(live.state, SearchState::Searching { .. }))
                    .then(|| {
                        live.typed += 1;
                        live.state.term().to_owned()
                    });
                    // Hits from the files ask the server again when the network is back.
                    let again = (back && live.from_device).then(|| {
                        live.typed += 1;
                        let term = live.state.term().to_owned();
                        // The same term is no news to the reducer: start from Idle, the device hits go.
                        live.state = SearchState::Idle.reduce(SearchEvent::Typed(term.clone()));
                        term
                    });
                    (
                        back && matches!(live.state, SearchState::Offline { .. }),
                        again.or(device),
                        // The genres could not be read without a network.
                        back && live.source.is_some()
                            && live.genres.is_empty()
                            && !live.genres_pending,
                    )
                };
                self.rebuild();
                if genres {
                    self.load();
                }
                if retry {
                    self.send(SearchIntent::Retry);
                } else if let Some(term) = again.filter(|t| !t.is_empty()) {
                    self.search_after(0.0, term);
                }
            }
            SearchIntent::PlaySong { id } => self.play_song(&id),
            SearchIntent::DownloadSong { id } => {
                request_song_download(&self.shell.core, self.song(&id), true);
            }
            SearchIntent::RemoveSongDownload { id } => {
                request_song_download(&self.shell.core, self.song(&id), false);
            }
            SearchIntent::SongPlayNext { id } => self.enqueue_song(&id, true),
            SearchIntent::SongAddToQueue { id } => self.enqueue_song(&id, false),
            SearchIntent::SongMix { id } => self.song_mix(&id),
            SearchIntent::ToggleFavourite { id } => self.toggle_song_heart(&id),
            SearchIntent::DismissNotice => {
                self.live().notice = None;
                self.rebuild();
            }
        }
    }

    /// Another music library was chosen: its genres are read, and a term in the field is searched
    /// again there. An answer still on its way is dropped.
    fn library_chosen(&self) {
        let term = {
            let mut live = self.live();
            if live.source.is_none() {
                return;
            }
            live.genres.clear();
            live.genres_failed = None;
            live.genres_asked = false;
            live.typed += 1;
            let term = live.state.term().to_owned();
            // The same term is no news to the reducer: start from Idle.
            live.state = SearchState::Idle.reduce(SearchEvent::Typed(term.clone()));
            term
        };
        self.load();
        if !term.is_empty() {
            self.search_after(0.0, term);
        }
    }

    // ---- recents

    fn history_key(source: &dyn MusicSource) -> String {
        search_history_key(Some(&source.account().storage_name()))
    }

    fn load(&self) {
        let source = self.shell.core.active_source();
        let recents = source
            .as_deref()
            .map(|s| {
                let key = Self::history_key(s);
                match self.shell.core.inner().host.store.get(&key) {
                    Some(Value::Str(text)) => text
                        .lines()
                        .filter(|l| !l.trim().is_empty())
                        .map(str::to_owned)
                        .take(MAX_RECENT)
                        .collect(),
                    _ => Vec::new(),
                }
            })
            .unwrap_or_default();
        let (rebound, returns) = {
            let mut live = self.live();
            let same = match (&live.source, &source) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            if !same {
                live.state = SearchState::Idle;
                live.text.clear();
                live.typed += 1;
                live.genres.clear();
                live.genres_failed = None;
                live.genres_asked = false;
            }
            live.source = source.clone();
            live.recents = recents;
            // After a failure it asks quietly, and never while the last request still waits.
            let quiet = live.genres_failed.is_some();
            let rebound = !same || (live.genres.is_empty() && !(quiet && live.genres_asked));
            live.genres_pending = rebound && live.source.is_some() && !quiet;
            live.genres_asked |= rebound && live.source.is_some();
            (rebound, live.returns)
        };
        self.rebuild();
        if let (true, Some(source)) = (rebound, source) {
            let library = source.selected_library();
            let me = self.clone();
            self.shell
                .core
                .inner()
                .host
                .spawner
                .spawn(Box::pin(async move {
                    let fetched = source.genres().await;
                    let still = me
                        .live()
                        .source
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(s, &source))
                        && source.selected_library() == library;
                    if still {
                        let again = {
                            let mut live = me.live();
                            live.genres_pending = false;
                            live.genres_asked = false;
                            let again = fetched.is_err() && live.returns != returns;
                            live.genres_failed = fetched.as_ref().err().cloned();
                            if let Ok(mut genres) = fetched {
                                genres.sort_by(|a, b| {
                                    b.album_count
                                        .unwrap_or(0)
                                        .cmp(&a.album_count.unwrap_or(0))
                                        .then_with(|| a.name.cmp(&b.name))
                                });
                                genres.truncate(IDLE_GENRES);
                                live.genres = genres;
                            }
                            again
                        };
                        me.rebuild();
                        if again {
                            me.load();
                        }
                    }
                }));
        }
    }

    /// Plugs in the search outside the library; its hits come after the library's.
    pub fn set_outside_search(&self, source: Arc<dyn OutsideSearch>) {
        *self
            .shell
            .outside_source
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(source);
    }

    fn remember(&self, term: &str) {
        let term = term.trim();
        if term.is_empty() {
            return;
        }
        {
            let mut live = self.live();
            live.recents
                .retain(|t| t.to_lowercase() != term.to_lowercase());
            live.recents.insert(0, term.to_owned());
            live.recents.truncate(MAX_RECENT);
        }
        self.save_recents();
        self.rebuild();
    }

    fn save_recents(&self) {
        let (source, recents) = {
            let live = self.live();
            (live.source.clone(), live.recents.clone())
        };
        let Some(source) = source else { return };
        let key = Self::history_key(&*source);
        let store = &self.shell.core.inner().host.store;
        if recents.is_empty() {
            let _ = store.remove(&key);
        } else {
            let _ = store.set(&key, Value::Str(recents.join("\n")));
        }
    }

    // ---- searching

    fn set_text(&self, text: &str) {
        let term = {
            let mut live = self.live();
            text.clone_into(&mut live.text);
            let before = live.state.term().to_owned();
            let was_searching = matches!(live.state, SearchState::Searching { .. });
            let state = std::mem::replace(&mut live.state, SearchState::Idle);
            live.state = state.reduce(SearchEvent::Typed(text.to_owned()));
            let after = live.state.term().to_owned();
            let searching = matches!(live.state, SearchState::Searching { .. });
            if after == before && (!searching || was_searching) {
                // Nothing new, or the same term again while it is searching: the running wait
                // covers it. A failed or offline term typed again turns into Searching without a
                // running wait, so it falls through and searches.
                None
            } else {
                live.typed += 1;
                live.notice = None;
                Some(after)
            }
        };
        self.rebuild();
        if let Some(term) = term.filter(|t| !t.is_empty()) {
            self.search_after(SEARCH_DEBOUNCE.as_secs_f64(), term);
        }
    }

    /// Waits `seconds`, then searches `term` unless a newer keystroke came meanwhile.
    fn search_after(&self, seconds: f64, term: String) {
        let (source, generation) = {
            let live = self.live();
            let Some(source) = live.source.clone() else {
                return;
            };
            (source, live.typed)
        };
        let me = self.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                if seconds > 0.0 {
                    me.shell.sleeper.sleep(seconds).await;
                }
                let online = {
                    let live = me.live();
                    if live.typed != generation {
                        return;
                    }
                    live.online
                };
                let device = if online {
                    None
                } else {
                    me.device_results(&term)
                };
                let event = if let Some(results) = device.clone() {
                    SearchEvent::Answered {
                        term: term.clone(),
                        results,
                    }
                } else if online {
                    let answer = source.search(&term).await;
                    me.shell.core.login_seen(&source, answer.as_ref().err());
                    match answer {
                        Ok(results) => SearchEvent::Answered {
                            term: term.clone(),
                            results,
                        },
                        Err(error) => SearchEvent::Failed {
                            term: term.clone(),
                            error,
                        },
                    }
                } else {
                    SearchEvent::WentOffline
                };
                {
                    let mut live = me.live();
                    if live.typed != generation {
                        return;
                    }
                    let state = std::mem::replace(&mut live.state, SearchState::Idle);
                    live.state = state.reduce(event);
                    live.from_device = device.is_some();
                }
                me.rebuild();
                let outside = me
                    .shell
                    .outside_source
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                if let (true, Some(outside)) = (online, outside) {
                    let hits = outside.search(&term).await;
                    {
                        let mut live = me.live();
                        if live.typed != generation {
                            return;
                        }
                        live.outside = Some((term.clone(), hits));
                    }
                    me.rebuild();
                }
            }));
    }

    /// Without network: the downloaded songs, albums, artists and playlists in whose names every word of `term` stands,
    /// whatever its accents ("beatles help" finds Help! by The Beatles). `None` when nothing is on the device (the page
    /// then says "Kein Netz" as it always did).
    fn device_results(&self, term: &str) -> Option<SearchResults> {
        let directory = self.shell.core.active_store()?.load_offline(None);
        directory.files().next()?;
        let device = crate::library_page::downloaded_of(&directory);
        let needle = fold(term);
        let words: Vec<&str> = needle.split_whitespace().collect();
        let has = |names: Vec<String>| {
            let names: Vec<String> = names.iter().map(|name| fold(name)).collect();
            words
                .iter()
                .all(|word| names.iter().any(|name| name.contains(*word)))
        };
        // The directory knows an album by its title only; its songs name the artists.
        let album_names = |album: &Album| {
            let mut names = vec![album.title.clone()];
            for track in &device.tracks {
                if track.album_id.as_ref() == Some(&album.id) {
                    names.extend(track.artist_names());
                }
            }
            names
        };
        let song_names = |track: &Track| {
            let mut names = vec![track.title.clone()];
            names.extend(track.artist_names());
            names.extend(track.album.clone());
            names
        };
        Some(SearchResults {
            tracks: device
                .tracks
                .iter()
                .filter(|t| has(song_names(t)))
                .cloned()
                .collect(),
            albums: device
                .albums
                .iter()
                .filter(|a| has(album_names(a)))
                .cloned()
                .collect(),
            artists: device
                .artists
                .iter()
                .filter(|a| has(vec![a.name.clone()]))
                .cloned()
                .collect(),
            playlists: device
                .playlists
                .iter()
                .filter(|p| has(vec![p.name.clone()]))
                .cloned()
                .collect(),
        })
    }

    fn play_song(&self, id: &str) {
        let request = {
            let live = self.live();
            let Some(results) = live.state.results() else {
                return;
            };
            let Some(start) = results.tracks.iter().position(|t| t.id == id) else {
                return;
            };
            PlayRequest {
                collection: CollectionRef::new(
                    CollectionKind::Playlist,
                    "search",
                    live.state.term().to_owned(),
                ),
                tracks: results.tracks.clone(),
                start,
                shuffle: false,
            }
        };
        self.shell.sink.play(request);
    }

    fn toggle_song_heart(&self, id: &str) {
        let (source, on) = {
            let live = self.live();
            let Some(source) = live.source.clone() else {
                return;
            };
            let Some(track) = live
                .state
                .results()
                .and_then(|r| r.tracks.iter().find(|t| t.id == id))
            else {
                return;
            };
            (source, !track.favourite)
        };
        // Announced to every screen, this one included, outside the lock.
        self.live().notice = None;
        let me = self.clone();
        self.shell
            .core
            .toggle_track_heart(source, id, on, move |error| {
                me.live().notice = Some(music_error_text(&me.shell.translator, &error));
                me.rebuild();
            });
    }

    /// Another screen (or this one) changed the heart of a song.
    fn heart_elsewhere(&self, id: &str, on: bool) {
        let changed = self.live().state.set_track_heart(id, on);
        if changed {
            self.rebuild();
        }
    }

    fn enqueue_song(&self, id: &str, next: bool) {
        let live = self.live();
        let Some(results) = live.state.results() else {
            return;
        };
        enqueue_by_id(&*self.shell.sink, &results.tracks, id, next);
    }

    /// The song hit with this id.
    fn song(&self, id: &str) -> Option<Track> {
        let live = self.live();
        track_by_id(&live.state.results()?.tracks, id)
    }

    fn song_mix(&self, id: &str) {
        let track = self.song(id);
        self.live().notice = None;
        self.rebuild();
        let me = self.clone();
        start_song_mix(
            &self.shell.core,
            self.shell.core.active_source(),
            Arc::clone(&self.shell.sink),
            &self.shell.translator,
            track,
            move |notice| {
                me.live().notice = Some(notice);
                me.rebuild();
            },
        );
    }

    fn rebuild(&self) {
        let live = self.live();
        let view = build_view(&self.shell, &live);
        self.shell.cell.put(view);
    }
}

/// The top result: what begins with the term, then what has a word that does, then what has it anywhere
/// in its name; an artist before a song, an album, a playlist. A term no name has gives the first song.
fn top_entry(results: &SearchResults, term: &str) -> Option<LibraryEntry> {
    let term = fold(term.trim());
    let begins = |name: &str| name.starts_with(&term);
    let word = |name: &str| {
        name.match_indices(&term)
            .any(|(at, _)| !name[..at].ends_with(char::is_alphanumeric))
    };
    let within = |name: &str| name.contains(&term);
    let ranks: [&dyn Fn(&str) -> bool; 3] = [&begins, &word, &within];
    ranks
        .iter()
        .find_map(|fits| entry_called(results, fits))
        .or_else(|| Some(LibraryEntry::Track(results.tracks.first()?.clone())))
}

fn entry_called(results: &SearchResults, fits: &dyn Fn(&str) -> bool) -> Option<LibraryEntry> {
    let called = |name: &str| fits(&fold(name));
    let artist = results.artists.iter().find(|a| called(&a.name));
    let song = results.tracks.iter().find(|t| called(&t.title));
    let album = results.albums.iter().find(|a| called(&a.title));
    let playlist = results.playlists.iter().find(|p| called(&p.name));
    artist
        .map(|a| LibraryEntry::Artist(a.clone()))
        .or_else(|| song.map(|t| LibraryEntry::Track(t.clone())))
        .or_else(|| album.map(|a| LibraryEntry::Album(a.clone())))
        .or_else(|| playlist.map(|p| LibraryEntry::Playlist(p.clone())))
}

fn results_view<T: HttpTransport + 'static>(
    shell: &Shell<T>,
    source: &dyn MusicSource,
    results: &SearchResults,
    term: &str,
    kind: Option<SearchKind>,
    outside: Vec<OutsideItem>,
) -> ResultsView {
    let tr = &shell.translator;
    let marks = Marks::of(&shell.core);
    let row = |e: &LibraryEntry| {
        let mut row = entity_row(source, tr, &shell.locale, e);
        marks.put(&mut row, false);
        row
    };
    let top = if kind.is_none() {
        top_entry(results, term)
    } else {
        None
    };
    let top_artist = top.as_ref().and_then(|e| match e {
        LibraryEntry::Artist(a) => Some(a.id.clone()),
        _ => None,
    });
    let want = |k: SearchKind| kind.is_none() || kind == Some(k);
    ResultsView {
        outside,
        outside_title: tr.t("Nicht in deiner Bibliothek"),
        songs: if want(SearchKind::Songs) {
            results
                .tracks
                .iter()
                .cloned()
                .map(|t| row(&LibraryEntry::Track(t)))
                .collect()
        } else {
            Vec::new()
        },
        albums: if want(SearchKind::Albums) {
            results
                .albums
                .iter()
                .cloned()
                .map(|a| row(&LibraryEntry::Album(a)))
                .collect()
        } else {
            Vec::new()
        },
        artists: if want(SearchKind::Artists)
            && !(results.artists.len() == 1
                && top_artist.as_deref() == results.artists.first().map(|a| a.id.as_str()))
        {
            results
                .artists
                .iter()
                .cloned()
                .map(|a| row(&LibraryEntry::Artist(a)))
                .collect()
        } else {
            Vec::new()
        },
        playlists: if want(SearchKind::Playlists) {
            results
                .playlists
                .iter()
                .cloned()
                .map(|p| row(&LibraryEntry::Playlist(p)))
                .collect()
        } else {
            Vec::new()
        },
        top: top.map(|e| TopResult {
            row: row(&e),
            title: tr.t("Top-Treffer"),
        }),
    }
}

/// Whether a hit outside the library shows under the selected capsule.
fn under_capsule(capsule: Option<SearchKind>, hit: OutsideKind) -> bool {
    match capsule {
        None => true,
        Some(SearchKind::Artists) => hit == OutsideKind::Artist,
        Some(SearchKind::Albums) => matches!(hit, OutsideKind::Album | OutsideKind::Single),
        Some(SearchKind::Songs) => hit == OutsideKind::Song,
        Some(SearchKind::Playlists) => false,
    }
}

fn build_view<T: HttpTransport + 'static>(shell: &Shell<T>, live: &Live) -> SearchView {
    let tr = &shell.translator;
    let source = live.source.as_deref();
    let retry_label = tr.t("Erneut versuchen");
    let term = live.state.term().to_owned();
    // Hits outside the library belong to the term they were fetched for; a capsule keeps its own kind
    // (there are no playlists outside the library).
    let outside_now: Vec<OutsideItem> = live
        .outside
        .as_ref()
        .filter(|(t, _)| *t == term)
        .map(|(_, hits)| {
            hits.iter()
                .filter(|hit| under_capsule(live.kind, hit.kind))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let results = |r: &SearchResults| {
        source.map(|s| results_view(shell, s, r, &term, live.kind, outside_now.clone()))
    };
    let screen = match &live.state {
        SearchState::Idle => SearchScreen::Idle {
            recents_title: tr.t("Zuletzt gesucht"),
            clear_label: tr.t("Löschen"),
            recents: live.recents.clone(),
            genres_title: tr.t("Genres"),
            genres: source
                .map(|s| {
                    live.genres
                        .iter()
                        .map(|g| GenreTile {
                            name: g.name.clone(),
                            images: g.image.as_ref().map(|i| ImageUrls::of(s, i)),
                            tint_key: g.image.as_ref().and_then(|i| tint_key(s, i)),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            genres_loading: source.is_some() && live.genres_pending,
        },
        SearchState::Searching { term, previous } => SearchScreen::Searching {
            term: term.clone(),
            previous: previous.as_deref().and_then(results),
        },
        SearchState::Results { term, results: r } => match results(r) {
            Some(results) => SearchScreen::Results {
                term: term.clone(),
                results,
            },
            None => SearchScreen::Searching {
                term: term.clone(),
                previous: None,
            },
        },
        SearchState::NoResults { term } if !outside_now.is_empty() => SearchScreen::Results {
            term: term.clone(),
            results: ResultsView {
                outside: outside_now.clone(),
                outside_title: tr.t("Nicht in deiner Bibliothek"),
                ..ResultsView::default()
            },
        },
        SearchState::NoResults { term } => SearchScreen::NoResults {
            term: term.clone(),
            title: tr.t("Nichts gefunden"),
        },
        SearchState::Failed { term, error } if is_connectivity(error) => SearchScreen::Offline {
            term: term.clone(),
            title: tr.t("Kein Netz"),
            retry_label,
        },
        SearchState::Failed { term, error } => SearchScreen::Failed {
            term: term.clone(),
            message: music_error_text(tr, error),
            retry_label,
        },
        SearchState::Offline { term } => SearchScreen::Offline {
            term: term.clone(),
            title: tr.t("Kein Netz"),
            retry_label,
        },
    };
    let device_screen = matches!(
        screen,
        SearchScreen::Results { .. } | SearchScreen::NoResults { .. }
    );
    SearchView {
        notice: live.notice.clone(),
        outage: outage_text(tr, live.genres_failed.as_ref()),
        note: (!live.online && live.from_device && device_screen)
            .then(|| tr.t("Kein Netz – nur Geladenes")),
        text: live.text.clone(),
        chips: [
            // l10n:keep (catalogue keys: translated by `tr.t` below)
            (None, "Alle"),
            (Some(SearchKind::Songs), "Songs"),
            // l10n:keep (catalogue keys: translated by `tr.t` below)
            (Some(SearchKind::Albums), "Alben"),
            (Some(SearchKind::Artists), "Künstler"),
            // l10n:keep (catalogue keys: translated by `tr.t` below)
            (Some(SearchKind::Playlists), "Playlists"),
        ]
        .iter()
        .map(|(kind, key)| SearchChip {
            kind: *kind,
            label: tr.t(key),
            selected: live.kind == *kind,
        })
        .collect(),
        selected: live.kind,
        screen,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftly_music::model::{Artist, Playlist};

    #[test]
    fn the_top_hit_is_what_is_called_like_the_term() {
        let mut found = SearchResults {
            tracks: vec![Track::new("t1", "Harbor 1"), Track::new("t2", "Harbor 2")],
            albums: vec![
                Album::new("a0", "On Paper"),
                Album::new("a1", "Paper Moons"),
            ],
            playlists: vec![Playlist::new("p1", "Paper and Ink")],
            ..SearchResults::default()
        };
        let top = |found: &SearchResults| top_entry(found, " paper").map(|e| e.key());
        assert_eq!(top(&found).as_deref(), Some("album:a1"));
        found.albums.clear();
        assert_eq!(top(&found).as_deref(), Some("playlist:p1"));
        found.playlists.clear();
        assert_eq!(top(&found).as_deref(), Some("track:t1"));
        found.tracks.push(Track::new("t3", "Paper Planes"));
        found.albums.push(Album::new("a1", "Paper Moons"));
        assert_eq!(top(&found).as_deref(), Some("track:t3"));
        found.artists.push(Artist::new("k1", "Paper Route"));
        assert_eq!(top(&found).as_deref(), Some("artist:k1"));
    }

    /// The server also finds the songs of an album by the album's name: the album stands above them.
    #[test]
    fn an_album_with_the_term_in_its_name_is_above_songs_without_it() {
        let mut found = SearchResults {
            tracks: vec![Track::new("t1", "Echo 1"), Track::new("t2", "Harbor 2")],
            albums: vec![Album::new("a1", "Wallpaper"), Album::new("a2", "On Paper")],
            ..SearchResults::default()
        };
        let top = |found: &SearchResults| top_entry(found, "paper").map(|e| e.key());
        assert_eq!(top(&found).as_deref(), Some("album:a2"));
        found.albums.pop();
        assert_eq!(top(&found).as_deref(), Some("album:a1"));
        found.albums.clear();
        assert_eq!(top(&found).as_deref(), Some("track:t1"));
    }
}
