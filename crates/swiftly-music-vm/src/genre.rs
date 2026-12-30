//! **`GenreVm`: one genre page.** Head (name, counts, cover), the Genre-Mix button and the albums
//! of the genre.
//!
//! The servers have no "albums of this genre" request, so the page scans the library's albums
//! (newest first, [`SCAN_PAGE`] at a time) and keeps those that name the genre, until a page of
//! [`SHOWN_PER_STEP`] is found, the library ends, or [`MAX_PAGES_PER_STEP`] pages were read. `LoadMore`
//! continues where the scan stopped. If the source one day filters by genre, only `scan` changes.
//!
//! When the server gives no answer the page shows the downloaded albums of the genre, and the mix button plays
//! its loaded songs.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::future::join;
use swiftly_images::CoverTint;
use swiftly_l10n::{Locale, Translator};
use swiftly_music::genre_merge::genre_key;
use swiftly_music::genre_mix::genre_mix;
use swiftly_music::genre_split::split_genres;
use swiftly_music::list_state::{Paging, PagingEvent, is_connectivity};
use swiftly_music::model::{Album, CollectionKind, CollectionRef, Genre, Track};
use swiftly_music::source::{AlbumSort, FavouriteTarget, ListQuery};
use swiftly_music::{MusicError, MusicSource};
use swiftly_net::HttpTransport;
use swiftly_runtime::bell::Changed;

use crate::cell::Cell;
use crate::core::MusicCore;
use crate::downloaded::genre_on_device;
use crate::favourites::flip_album;
use crate::list_end::ListEnd;
use crate::network::{Comeback, keep_place};
use crate::play::{PlayRequest, PlaySink};
use crate::rows::{AlbumCard, album_cards, albums_text, hide_hearts, songs_text};
use crate::sign_in_text::music_error_text;
use crate::tracklist::MIX_SONGS;
use crate::view::{ImageUrls, tint_key};

/// Albums asked for per request.
pub const SCAN_PAGE: usize = 200;
/// A scan step stops once it found this many albums of the genre.
pub const SHOWN_PER_STEP: usize = 24;
/// A scan step reads at most this many pages.
pub const MAX_PAGES_PER_STEP: usize = 5;

/// Bits of the parts of [`GenreVm`].
pub mod genre_part {
    /// The whole page.
    pub const VIEW: u32 = 1;
}

/// The head of the page.
#[derive(Debug, Clone, PartialEq)]
pub struct GenreHead {
    /// The genre's name.
    pub name: String,
    /// "12 Alben \u{b7} 140 Songs": the parts the server knows.
    pub facts: String,
    /// The genre's picture, if the server has one.
    pub image: Option<ImageUrls>,
    /// The key of the tint of the picture, else of the first album cover found.
    pub tint_key: Option<String>,
    /// "Genre-Mix": the label of the mix button.
    pub mix_label: String,
}

/// The screen as one enum.
#[derive(Debug, Clone, PartialEq)]
pub enum GenreScreen {
    /// Placeholders.
    Loading,
    /// Head and albums.
    Loaded {
        /// The head.
        head: GenreHead,
        /// The albums found so far.
        albums: Vec<AlbumCard>,
        /// The end of the list: complete, more to scan, a step running, or a step that failed.
        end: ListEnd,
    },
    /// The scan ended and found no album.
    Empty {
        /// The head.
        head: GenreHead,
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

/// The one part of [`GenreVm`].
#[derive(Debug, Clone, PartialEq)]
pub struct GenreView {
    /// The screen.
    pub screen: GenreScreen,
    /// A mix that could not start, in words, until the next intent.
    pub notice: Option<String>,
    /// "Alben".
    pub albums_title: String,
    /// Why the page shows only what is on the device, in words: the server gave no answer. `None`
    /// as soon as it does.
    pub outage: Option<String>,
}

/// What the screen can ask of [`GenreVm`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenreIntent {
    /// The page appears: loads (once).
    Load,
    /// "Erneut versuchen".
    Retry,
    /// The list reached its end: scans further.
    LoadMore,
    /// "Erneut versuchen" at the list end: the step that failed, again.
    RetryMore,
    /// The Genre-Mix button: plays an instant mix of the genre.
    PlayMix,
    /// The notice was read.
    DismissNotice,
}

#[allow(clippy::large_enum_variant)]
enum Data {
    Loading,
    Loaded {
        info: Option<Genre>,
        albums: Vec<Album>,
        /// Where the scan goes on; `Complete` when the library is read to its end.
        paging: Paging,
    },
    Failed(MusicError),
}

struct Live {
    data: Data,
    /// The genre's loaded songs, while the page shows only what is on the device: the server gave no answer.
    on_device: Option<Vec<Track>>,
    /// Why the server gave no answer, for [`GenreView::outage`]; read only with `on_device`.
    unreached: Option<MusicError>,
    loading: bool,
    /// The network came back while a request was on its way: ask again if that one fails.
    again: bool,
    run: u64,
    notice: Option<Notice>,
}

/// Why the mix button did not start a mix.
enum Notice {
    /// Every server name of the genre failed; the last error.
    Failed(MusicError),
    /// The server answered, but has no songs for the mix.
    NoMix,
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    source: Option<Arc<dyn MusicSource>>,
    genre: String,
    sink: Arc<dyn PlaySink>,
    translator: Translator,
    locale: String,
    live: Mutex<Live>,
    comeback: Comeback,
    cell: Cell<GenreView>,
}

/// One genre page's view model.
pub struct GenreVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for GenreVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

type Found = (Vec<Album>, Option<usize>);

/// What the server says about the genre. A server that lists its genres without counts (Jellyfin) is asked
/// for the two numbers of this one; without an answer the head's line stays short.
async fn info_with_counts(source: &dyn MusicSource, name: &str) -> Option<Genre> {
    let wanted = genre_key(name);
    let known = source
        .genres()
        .await
        .ok()
        .and_then(|all| all.into_iter().find(|g| genre_key(&g.name) == wanted));
    if known
        .as_ref()
        .is_some_and(|g| g.album_count.is_some_and(|n| n > 0))
    {
        return known;
    }
    let mut genre = known.clone().unwrap_or_else(|| Genre {
        name: name.to_owned(),
        ..Genre::default()
    });
    let Ok((albums, songs)) = source.genre_counts(&genre).await else {
        return known;
    };
    genre.album_count = albums;
    genre.track_count = songs;
    Some(genre)
}

/// The genre's head after another look: what is known stays when the server did not say it this time.
fn known_info(old: Option<Genre>, new: Option<Genre>) -> Option<Genre> {
    match (old, new) {
        (Some(old), Some(new)) if old.album_count.is_some() && new.album_count.is_none() => {
            Some(old)
        }
        (old, new) => new.or(old),
    }
}

/// The genres the page's name stands for (a stored text may hold several), as keys to compare.
fn wanted_keys(genre: &str) -> Vec<String> {
    let mut wanted: Vec<String> = split_genres(genre).iter().map(|g| genre_key(g)).collect();
    if wanted.is_empty() {
        wanted.push(genre_key(genre));
    }
    wanted
}

/// Reads library pages from `offset` and keeps the albums that name `genre` (all of them, if a stored
/// text still holds several).
async fn scan(
    source: &dyn MusicSource,
    genre: &str,
    mut offset: usize,
) -> Result<Found, MusicError> {
    let wanted = wanted_keys(genre);
    let mut found = Vec::new();
    let mut next = Some(offset);
    for _ in 0..MAX_PAGES_PER_STEP {
        let Some(start) = next else { break };
        offset = start;
        let page = source
            .albums(ListQuery {
                offset,
                count: SCAN_PAGE,
                ..ListQuery::new(AlbumSort::New)
            })
            .await?;
        next = page.next_offset;
        found.extend(page.items.into_iter().filter(|a| {
            let named: Vec<String> = a.genres.iter().map(|g| genre_key(g)).collect();
            wanted.iter().all(|w| named.contains(w))
        }));
        if found.len() >= SHOWN_PER_STEP {
            break;
        }
    }
    Ok((found, next))
}

impl<T: HttpTransport + 'static> GenreVm<T> {
    /// The page of `genre` on the core's active account. Send [`GenreIntent::Load`] when it appears.
    pub fn new(
        core: MusicCore<T>,
        locale: Locale,
        genre: impl Into<String>,
        sink: Arc<dyn PlaySink>,
    ) -> Self {
        let source = core.active_source();
        let vm = Self {
            shell: Arc::new(Shell {
                core,
                source,
                genre: genre.into(),
                sink,
                locale: locale.tag(),
                translator: Translator::new(locale),
                live: Mutex::new(Live {
                    data: Data::Loading,
                    on_device: None,
                    unreached: None,
                    loading: false,
                    again: false,
                    run: 0,
                    notice: None,
                }),
                comeback: Comeback::default(),
                cell: Cell::new(GenreView {
                    screen: GenreScreen::Loading,
                    notice: None,
                    albums_title: String::new(),
                    outage: None,
                }),
            }),
        };
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_library(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.library_chosen();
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
        vm.rebuild();
        vm
    }

    /// Another music library was chosen: the list starts over, its cursor belongs to the old one.
    fn library_chosen(&self) {
        {
            let mut live = self.live();
            if !live.loading && matches!(live.data, Data::Loading) {
                return;
            }
            live.run += 1;
            live.loading = false;
            live.data = Data::Loading;
            live.on_device = None;
        }
        self.load(false);
    }

    /// The heart of an album changed on some screen.
    fn collection_heart(&self, target: &FavouriteTarget, on: bool) {
        let changed = match &mut self.live().data {
            Data::Loaded { albums, .. } => flip_album(albums, target, on),
            _ => false,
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
    pub fn view(&self) -> Arc<GenreView> {
        self.shell.cell.get()
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.shell.cell.version()
    }

    /// Waits until the view model is newer than `seen`. While somebody waits here the page counts as
    /// looked at: it follows the network's return.
    pub fn changed(&self, seen: u64) -> Changed {
        let changed = self.shell.cell.changed(seen);
        self.catch_up();
        changed
    }

    /// The head's picture was decoded: computes its tint once under the head's `tint_key`.
    pub fn cover_seen(&self, rgba: &[u8], width: usize, height: usize) -> Option<CoverTint> {
        let key = match &self.view().screen {
            GenreScreen::Loaded { head, .. } | GenreScreen::Empty { head, .. } => {
                head.tint_key.clone()
            }
            _ => None,
        }?;
        self.shell.core.cover_seen(&key, rgba, width, height)
    }

    /// An intent from the screen. Never blocks.
    pub fn send(&self, intent: GenreIntent) {
        match intent {
            GenreIntent::Load => self.load(false),
            GenreIntent::Retry => self.load(true),
            GenreIntent::LoadMore => self.load_more(false),
            GenreIntent::RetryMore => self.load_more(true),
            GenreIntent::PlayMix => self.play_mix(),
            GenreIntent::DismissNotice => {
                self.live().notice = None;
                self.rebuild();
            }
        }
    }

    fn spawn(&self, task: impl std::future::Future<Output = ()> + Send + 'static) {
        self.shell.core.inner().host.spawner.spawn(Box::pin(task));
    }

    fn load(&self, retry: bool) {
        let run = {
            let mut live = self.live();
            let wanted = match live.data {
                Data::Loading => !live.loading,
                Data::Failed(_) => retry,
                Data::Loaded { .. } => live.on_device.is_some() && !live.loading,
            };
            if !wanted {
                return;
            }
            live.loading = true;
            live.again = false;
            live.run += 1;
            if live.on_device.is_none() {
                live.data = Data::Loading;
            }
            live.run
        };
        self.rebuild();
        self.ask(run);
    }

    /// The network is back: asks again now when somebody looks at the page, else once somebody does.
    fn network_back(&self) {
        self.shell.comeback.note();
        self.catch_up();
    }

    /// Asks again if the page is behind and somebody looks at it.
    fn catch_up(&self) {
        if self.shell.cell.watched() && self.shell.comeback.take(&self.shell.core) {
            self.ask_again();
        }
    }

    /// The first step of the scan again. What is shown stays until the answer is there.
    fn ask_again(&self) {
        let run = {
            let mut live = self.live();
            if live.loading {
                live.again = true;
                return;
            }
            match &live.data {
                Data::Loaded { .. } => {
                    live.loading = true;
                    live.again = false;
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

    /// Asks the server for the genre and the first step of its albums.
    fn ask(&self, run: u64) {
        let since = self.shell.core.heart_moment();
        let Some(source) = self.shell.source.clone() else {
            self.loaded(run, since, Err(MusicError::NotSignedIn));
            return;
        };
        let me = self.clone();
        let genre = self.shell.genre.clone();
        self.spawn(async move {
            let (info, found) = join(
                info_with_counts(&*source, &genre),
                scan(&*source, &genre, 0),
            )
            .await;
            me.loaded(run, since, found.map(|(albums, next)| (info, albums, next)));
        });
    }

    /// `since`: when the request left ([`MusicCore::heart_moment`]).
    #[allow(clippy::type_complexity)]
    fn loaded(
        &self,
        run: u64,
        since: u64,
        result: Result<(Option<Genre>, Vec<Album>, Option<usize>), MusicError>,
    ) {
        if let Some(source) = &self.shell.source {
            self.shell.core.login_seen(source, result.as_ref().err());
        }
        let again = {
            let mut live = self.live();
            if live.run != run {
                return;
            }
            live.loading = false;
            let again = live.again && result.is_err();
            match result {
                Ok((info, mut albums, next)) => {
                    self.shell.core.hearts_since(since).onto_albums(&mut albums);
                    if live.on_device.take().is_some() {
                        live.data = Data::Loading;
                    }
                    live.data = match std::mem::replace(&mut live.data, Data::Loading) {
                        Data::Loaded {
                            info: old_info,
                            albums: old,
                            paging,
                        } => {
                            let (albums, paging) =
                                keep_place(&old, paging, albums, next, |a| a.id.as_str());
                            Data::Loaded {
                                info: known_info(old_info, info),
                                albums,
                                paging,
                            }
                        }
                        Data::Loading | Data::Failed(_) => Data::Loaded {
                            info,
                            albums,
                            paging: Paging::from_next(next),
                        },
                    };
                }
                // What the server said before stays.
                Err(_) if matches!(live.data, Data::Loaded { .. }) => {}
                Err(error) => {
                    let wanted = wanted_keys(&self.shell.genre);
                    let kept = is_connectivity(&error)
                        .then(|| {
                            genre_on_device(&self.shell.core, |text| {
                                let named: Vec<String> =
                                    split_genres(text).iter().map(|g| genre_key(g)).collect();
                                wanted.iter().all(|w| named.contains(w))
                            })
                        })
                        .flatten();
                    live.data = match kept {
                        Some((albums, songs)) => {
                            live.on_device = Some(songs);
                            live.unreached = Some(error);
                            Data::Loaded {
                                info: None,
                                albums,
                                paging: Paging::Complete,
                            }
                        }
                        None => Data::Failed(error),
                    };
                }
            }
            again
        };
        if again {
            self.network_back();
        }
        self.rebuild();
    }

    /// The next scan step; `retry` first re-arms a step that failed (the same cursor).
    fn load_more(&self, retry: bool) {
        let (run, offset) = {
            let mut live = self.live();
            let run = live.run;
            let Data::Loaded { paging, .. } = &mut live.data else {
                return;
            };
            if retry {
                *paging = paging.reduce(PagingEvent::Retry);
            }
            let Some(offset) = paging.next() else {
                return;
            };
            *paging = paging.reduce(PagingEvent::Requested);
            (run, offset)
        };
        self.rebuild();
        let Some(source) = self.shell.source.clone() else {
            return;
        };
        let me = self.clone();
        let genre = self.shell.genre.clone();
        let since = self.shell.core.heart_moment();
        self.spawn(async move {
            let result = scan(&*source, &genre, offset).await;
            {
                let mut live = me.live();
                if live.run != run {
                    return;
                }
                if let Data::Loaded { albums, paging, .. } = &mut live.data {
                    match result {
                        Ok((mut found, after)) => {
                            me.shell.core.hearts_since(since).onto_albums(&mut found);
                            for album in found {
                                if !albums.iter().any(|a| a.id == album.id) {
                                    albums.push(album);
                                }
                            }
                            *paging = paging.reduce(PagingEvent::Arrived { next: after });
                        }
                        // A failed step keeps the list and its cursor; the end offers a retry.
                        Err(_) => *paging = paging.reduce(PagingEvent::Failed),
                    }
                }
            }
            me.rebuild();
        });
    }

    fn play_mix(&self) {
        let Some(source) = self.shell.source.clone() else {
            return;
        };
        self.live().notice = None;
        self.rebuild();
        let loaded = self.live().on_device.clone();
        if let Some(tracks) = loaded.filter(|songs| !songs.is_empty()) {
            self.shell.sink.play(PlayRequest {
                collection: mix_of(self.shell.genre.clone()),
                tracks,
                start: 0,
                shuffle: true,
            });
            return;
        }
        let me = self.clone();
        // The shown name and every name the server has for it.
        let (genre, names) = match &self.live().data {
            // Without spellings the server's list did not know it: it is asked again.
            Data::Loaded {
                info: Some(info), ..
            } if !info.variants.is_empty() => (info.name.clone(), Some(info.spellings())),
            _ => (self.shell.genre.clone(), None),
        };
        let wish = self.shell.core.wish_play();
        self.spawn(async move {
            let result = match names {
                Some(names) => source.genre_songs(&names, MIX_SONGS).await,
                None => genre_mix(&*source, &genre, MIX_SONGS).await,
            };
            if !me.shell.core.still_wished(&wish) {
                return;
            }
            match result {
                Ok(tracks) if !tracks.is_empty() => me.shell.sink.play(PlayRequest {
                    collection: mix_of(genre),
                    tracks,
                    start: 0,
                    shuffle: false,
                }),
                Ok(_) => {
                    me.live().notice = Some(Notice::NoMix);
                    me.rebuild();
                }
                Err(error) => {
                    me.live().notice = Some(Notice::Failed(error));
                    me.rebuild();
                }
            }
        });
    }

    fn rebuild(&self) {
        let live = self.live();
        let view = build_view(&self.shell, &live);
        self.shell.cell.put(view);
    }
}

/// What the player remembers the mix of `genre` as.
fn mix_of(genre: String) -> CollectionRef {
    let id = format!("mix:g:{}", genre_key(&genre));
    CollectionRef::new(CollectionKind::Playlist, id, genre)
}

fn build_view<T: HttpTransport + 'static>(shell: &Shell<T>, live: &Live) -> GenreView {
    let tr = &shell.translator;
    let screen = match (&live.data, &shell.source) {
        (Data::Loading, _) | (Data::Loaded { .. }, None) => GenreScreen::Loading,
        (Data::Failed(error), _) => GenreScreen::Error {
            message: music_error_text(tr, error),
            retry_label: tr.t("Erneut versuchen"),
        },
        (
            Data::Loaded {
                info,
                albums,
                paging,
            },
            Some(source),
        ) => {
            let source = &**source;
            let complete = *paging == Paging::Complete;
            let head = head_of(shell, source, info.as_ref(), albums, complete);
            if albums.is_empty() && complete {
                GenreScreen::Empty {
                    head,
                    title: tr.t("Hier ist noch nichts"),
                }
            } else {
                let mut cards = album_cards(source, &shell.locale, albums, false);
                if live.on_device.is_some() {
                    hide_hearts(&mut cards);
                }
                GenreScreen::Loaded {
                    head,
                    albums: cards,
                    end: ListEnd::of(tr, *paging),
                }
            }
        }
    };
    GenreView {
        screen,
        notice: live.notice.as_ref().map(|notice| match notice {
            Notice::Failed(error) => music_error_text(tr, error),
            Notice::NoMix => tr.t("Für dieses Genre gibt es keinen Mix."),
        }),
        albums_title: tr.t("Alben"),
        outage: live
            .unreached
            .as_ref()
            .filter(|_| live.on_device.is_some())
            .map(|e| music_error_text(tr, e))
            .filter(|text| !text.is_empty()),
    }
}

fn head_of<T: HttpTransport + 'static>(
    shell: &Shell<T>,
    source: &dyn MusicSource,
    info: Option<&Genre>,
    albums: &[Album],
    complete: bool,
) -> GenreHead {
    let tr = &shell.translator;
    let mut facts = Vec::new();
    // The sum over several server names counts an album twice that carries two of them; once the whole
    // library is read, the albums on the page are the number.
    let summed = info.is_some_and(|g| g.spellings().len() > 1);
    let count = if summed && complete && !albums.is_empty() {
        Some(albums.len())
    } else {
        info.and_then(|g| g.album_count).map(|n| n as usize)
    };
    if let Some(n) = count.filter(|n| *n > 0) {
        facts.push(albums_text(tr, n));
    }
    if let Some(n) = info.and_then(|g| g.track_count).filter(|n| *n > 0) {
        facts.push(songs_text(tr, n as usize));
    }
    let image = info
        .and_then(|g| g.image.as_ref())
        .or_else(|| albums.iter().find_map(|a| a.image.as_ref()));
    GenreHead {
        name: info.map_or_else(|| shell.genre.clone(), |g| g.name.clone()),
        facts: facts.join(" \u{b7} "),
        image: info
            .and_then(|g| g.image.as_ref())
            .map(|i| ImageUrls::of(source, i)),
        tint_key: image.and_then(|i| tint_key(source, i)),
        mix_label: tr.t("Genre-Mix"),
    }
}
