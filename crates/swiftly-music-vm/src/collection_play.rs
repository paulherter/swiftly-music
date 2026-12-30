//! **`CollectionVm`: an album, a playlist or an artist straight from its tile or row**, without its
//! page: play, shuffle, "Als Nächstes", "Zur Warteschlange", the download and the heart.
//!
//! One object for the whole app. An album that lies on the device whole starts from there at once;
//! everything else asks the server first ([`CollectionView::busy`] meanwhile) and falls back to
//! what lies on the device. A newer play replaces one that still waits, and one that waits never
//! interrupts something the user started since.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_l10n::{Locale, Translator};
use swiftly_music::artist_mix::artist_mix;
use swiftly_music::ids::AccountKey;
use swiftly_music::model::{CollectionKind, CollectionRef, Playlist, Track};
use swiftly_music::offline::{Directory, DownloadState, FAVOURITES_ID, SONGS_KEY};
use swiftly_music::source::{FavouriteTarget, MixTarget};
use swiftly_music::{MusicError, MusicSource};
use swiftly_net::HttpTransport;
use swiftly_runtime::bell::Changed;

use crate::cell::Cell;
use crate::core::{DownloadRequest, MusicCore};
use crate::downloaded::titled;
use crate::play::{PlayRequest, PlaySink, passing_mix};
use crate::sign_in_text::music_error_text;
use crate::start::GENRE_MIX_PREFIX;
use crate::tracklist::{ARTIST_TOP_ALL, MIX_SONGS};

/// Bits of the parts of [`CollectionVm`].
pub mod collection_part {
    /// What is under way and how the last one went.
    pub const VIEW: u32 = 1;
}

/// What to do with a collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectionAction {
    /// Play it from the start; an audiobook goes on where it was left.
    Play,
    /// Play it in random order (an artist: every song, not only the top ones).
    Shuffle,
    /// Play songs like it: "Mix zu diesem Album". Not for audiobooks, the favourites and genre mixes.
    Mix,
    /// Behind the song that plays.
    PlayNext,
    /// At the end of the queue.
    AddToQueue,
    /// Onto the device, under the same rules as every download. Not for artists and genre mixes.
    Download,
    /// Off the device.
    RemoveDownload,
    /// Give it a heart, on every screen at once, without waiting for the server. For albums, and
    /// for artists and playlists where the server knows such hearts; anything else does nothing.
    Favourite,
    /// Take the heart away again.
    Unfavourite,
}

/// What a tile can ask of [`CollectionVm`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CollectionIntent {
    /// Do this with that collection.
    Run {
        /// The collection of the tile or row.
        reference: CollectionRef,
        /// What to do.
        action: CollectionAction,
    },
    /// Forget everything that still waits for the server.
    Cancel,
    /// The notice was seen.
    DismissNotice,
}

/// The one part of [`CollectionVm`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CollectionView {
    /// The keys (`album:7`) of the collections that wait for the server.
    pub busy: Vec<String>,
    /// Why the last one did not work, ready to show.
    pub notice: Option<String>,
    /// The collection `notice` is about: the app may open its page.
    pub failed: Option<CollectionRef>,
    /// What worked last, until the next one starts or the notice is dismissed.
    pub done: Option<CollectionAction>,
}

struct Waiting {
    id: u64,
    key: String,
    action: CollectionAction,
    account: AccountKey,
    /// Set for what starts playing.
    wish: Option<u64>,
}

#[derive(Default)]
struct Live {
    next_id: u64,
    waiting: Vec<Waiting>,
    notice: Option<String>,
    failed: Option<CollectionRef>,
    done: Option<CollectionAction>,
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    translator: Translator,
    sink: Arc<dyn PlaySink>,
    live: Mutex<Live>,
    cell: Cell<CollectionView>,
}

/// The view model; cheap to clone.
pub struct CollectionVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for CollectionVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

impl<T: HttpTransport + 'static> CollectionVm<T> {
    /// Nothing is under way yet.
    pub fn new(core: MusicCore<T>, locale: Locale, sink: Arc<dyn PlaySink>) -> Self {
        Self {
            shell: Arc::new(Shell {
                core,
                translator: Translator::new(locale),
                sink,
                live: Mutex::new(Live::default()),
                cell: Cell::new(CollectionView::default()),
            }),
        }
    }

    /// What the app shows now.
    pub fn view(&self) -> Arc<CollectionView> {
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

    /// An intent. Never blocks.
    pub fn send(&self, intent: CollectionIntent) {
        match intent {
            CollectionIntent::Run { reference, action } => self.run(reference, action),
            CollectionIntent::Cancel => self.update(|live| live.waiting.clear()),
            CollectionIntent::DismissNotice => self.update(Live::settle),
        }
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the state and shows it, under one lock.
    fn update<R>(&self, change: impl FnOnce(&mut Live) -> R) -> R {
        let mut live = self.live();
        let out = change(&mut live);
        self.shell.cell.put(CollectionView {
            busy: live.waiting.iter().map(|w| w.key.clone()).collect(),
            notice: live.notice.clone(),
            failed: live.failed.clone(),
            done: live.done,
        });
        out
    }

    fn run(&self, reference: CollectionRef, action: CollectionAction) {
        let core = &self.shell.core;
        let key = reference.key();
        match action {
            CollectionAction::RemoveDownload => {
                core.request_download(DownloadRequest::RemoveCollection { key });
                return;
            }
            CollectionAction::Download => {
                let there = !matches!(
                    core.downloads().collection(&key),
                    DownloadState::NotLoaded | DownloadState::Failed
                );
                if there || !loads_whole(&reference) {
                    return;
                }
            }
            CollectionAction::Mix if !has_mix(&reference) => return,
            CollectionAction::Favourite => return self.set_heart(reference, action, true),
            CollectionAction::Unfavourite => return self.set_heart(reference, action, false),
            _ => {}
        }
        let Some(source) = core.active_source() else {
            return;
        };
        let started = self.update(|live| {
            if live
                .waiting
                .iter()
                .any(|w| w.key == key && w.action == action)
            {
                return None;
            }
            if plays(action) {
                live.waiting.retain(|w| !plays(w.action));
            }
            live.settle();
            live.next_id += 1;
            live.waiting.push(Waiting {
                id: live.next_id,
                key: key.clone(),
                action,
                account: source.account(),
                wish: plays(action).then(|| core.newest_wish()),
            });
            Some(live.next_id)
        });
        let Some(id) = started else {
            return;
        };
        // A released album does not change: what lies here whole needs no server.
        if reference.kind == CollectionKind::Album
            && needs_songs_only(action)
            && let Some((found, tracks, true)) = self.on_device(&key)
        {
            self.finish(id, &reference, Ok((found, tracks)));
            return;
        }
        let me = self.clone();
        let task = async move {
            let shuffle = action == CollectionAction::Shuffle;
            let favourites = me.shell.translator.t("Lieblingssongs");
            let result = if action == CollectionAction::Mix {
                collection_mix(&*source, &reference, &me.shell.translator).await
            } else {
                collection_tracks(&*source, &reference, shuffle, &favourites).await
            };
            me.shell.core.login_seen(&source, result.as_ref().err());
            let result = match result {
                Err(error) if needs_songs_only(action) => me
                    .on_device(&key)
                    .map(|(found, tracks, _)| (found, tracks))
                    .ok_or(error),
                other => other,
            };
            me.finish(id, &reference, result);
        };
        self.shell.core.inner().host.spawner.spawn(Box::pin(task));
    }

    /// The heart is on every screen at once; when the server refuses, it goes back and the notice
    /// says why. A tap while an earlier one of the same collection is on its way does nothing.
    fn set_heart(&self, reference: CollectionRef, action: CollectionAction, on: bool) {
        let core = &self.shell.core;
        let Some(source) = core.active_source() else {
            return;
        };
        let Some(target) = heart_of(&*source, &reference) else {
            return;
        };
        if !core.begin_collection_heart(&target, on) {
            return;
        }
        self.update(|live| {
            live.settle();
            live.done = Some(action);
        });
        let me = self.clone();
        let account = source.account();
        core.set_heart_remote(source, target, on, move |result| {
            let Err(error) = result else {
                return;
            };
            let now = me.shell.core.active_source().map(|s| s.account());
            if now.as_ref() == Some(&account) {
                let text = music_error_text(&me.shell.translator, &error);
                me.update(|live| live.fail(text, &reference));
            }
        });
    }

    /// The songs of a collection that lie on the device, and whether that is all of them.
    fn on_device(&self, key: &str) -> Option<(CollectionRef, Vec<Track>, bool)> {
        let directory = self.shell.core.active_store()?.offline_cached();
        let (found, tracks, whole) = loaded_tracks(&directory, key)?;
        Some((titled(&self.shell.translator, &found), tracks, whole))
    }

    /// The songs are here, or not: does what was asked, unless it is no longer wanted.
    fn finish(
        &self,
        id: u64,
        reference: &CollectionRef,
        result: Result<(CollectionRef, Vec<Track>), MusicError>,
    ) {
        let core = &self.shell.core;
        let account = core.active_source().map(|s| s.account());
        let ready = self.update(|live| {
            let place = live.waiting.iter().position(|w| w.id == id)?;
            let asked = live.waiting.remove(place);
            // Another account, or the user asked for something else since: too late.
            if account.as_ref() != Some(&asked.account)
                || asked.wish.is_some_and(|wish| !core.is_newest_wish(wish))
            {
                return None;
            }
            match result {
                Ok((_, tracks)) if tracks.is_empty() => {
                    live.fail(self.shell.translator.t("Hier ist noch nichts"), reference);
                    None
                }
                Ok((collection, tracks)) => {
                    live.done = Some(asked.action);
                    Some((asked.action, collection, tracks))
                }
                Err(error) => {
                    live.fail(music_error_text(&self.shell.translator, &error), reference);
                    None
                }
            }
        });
        let Some((action, collection, mut tracks)) = ready else {
            return;
        };
        core.heart_overlay(&mut tracks);
        match action {
            CollectionAction::Play | CollectionAction::Shuffle | CollectionAction::Mix => {
                let shuffle = action == CollectionAction::Shuffle;
                self.shell.sink.play(PlayRequest {
                    start: first_track(&collection, &tracks, shuffle),
                    collection,
                    tracks,
                    shuffle,
                });
            }
            CollectionAction::PlayNext => self.shell.sink.enqueue(tracks, true),
            CollectionAction::AddToQueue => self.shell.sink.enqueue(tracks, false),
            CollectionAction::Download => {
                core.request_download(DownloadRequest::Collection {
                    reference: collection,
                    tracks,
                });
            }
            CollectionAction::RemoveDownload
            | CollectionAction::Favourite
            | CollectionAction::Unfavourite => {}
        }
    }
}

impl Live {
    /// The last result was seen, or something new starts.
    fn settle(&mut self) {
        self.notice = None;
        self.failed = None;
        self.done = None;
    }

    fn fail(&mut self, notice: String, reference: &CollectionRef) {
        self.done = None;
        self.notice = Some(notice);
        self.failed = Some(reference.clone());
    }
}

fn plays(action: CollectionAction) -> bool {
    matches!(
        action,
        CollectionAction::Play | CollectionAction::Shuffle | CollectionAction::Mix
    )
}

/// The songs of the collection are enough, wherever they come from: a mix wants the server's, a
/// download the whole list.
fn needs_songs_only(action: CollectionAction) -> bool {
    !matches!(action, CollectionAction::Mix | CollectionAction::Download)
}

/// Whether there can be songs like this collection.
fn has_mix(reference: &CollectionRef) -> bool {
    reference.kind != CollectionKind::Audiobook
        && reference.id != FAVOURITES_ID
        && !reference.id.starts_with("mix:")
}

/// What the heart of this collection is at the server; `None` where it knows none.
fn heart_of(source: &dyn MusicSource, reference: &CollectionRef) -> Option<FavouriteTarget> {
    let id = reference.id.clone();
    let can = source.capabilities();
    match reference.kind {
        CollectionKind::Album => Some(FavouriteTarget::Album(id)),
        CollectionKind::Artist => can.artist_favourites.then_some(FavouriteTarget::Artist(id)),
        CollectionKind::Playlist => (can.playlist_favourites
            && id != FAVOURITES_ID
            && !id.starts_with("mix:")
            && reference.key() != SONGS_KEY)
            .then_some(FavouriteTarget::Playlist(id)),
        CollectionKind::Audiobook => None,
    }
}

/// Whether the downloads keep this collection as one.
fn loads_whole(reference: &CollectionRef) -> bool {
    reference.kind != CollectionKind::Artist && !reference.id.starts_with("mix:")
}

/// The songs of a downloaded collection whose files are here, in order, and whether none is
/// missing. A playlist's id may name an audiobook.
pub(crate) fn loaded_tracks(
    directory: &Directory,
    key: &str,
) -> Option<(CollectionRef, Vec<Track>, bool)> {
    let collection = directory.collection(key).or_else(|| {
        let id = key.strip_prefix("playlist:")?;
        directory.collection(&format!("audiobook:{id}"))
    })?;
    let tracks: Vec<Track> = collection
        .tracks
        .iter()
        .filter(|t| directory.is_loaded(&t.id))
        .cloned()
        .collect();
    let whole = tracks.len() == collection.tracks.len();
    (!tracks.is_empty()).then(|| (collection.reference.clone(), tracks, whole))
}

/// Where a collection starts: a book that was begun resumes in its first part with a saved place
/// (the player goes on at that place), everything else at the front.
pub(crate) fn first_track(collection: &CollectionRef, tracks: &[Track], shuffle: bool) -> usize {
    if collection.kind != CollectionKind::Audiobook || shuffle {
        return 0;
    }
    tracks
        .iter()
        .position(|t| t.resume_secs.is_some())
        .unwrap_or(0)
}

/// **The songs of a collection from the server**, with what they are played from. `shuffle` asks an
/// artist for every song instead of the top ones.
pub(crate) async fn collection_tracks(
    source: &dyn MusicSource,
    reference: &CollectionRef,
    shuffle: bool,
    favourites_title: &str,
) -> Result<(CollectionRef, Vec<Track>), MusicError> {
    let id = reference.id.as_str();
    match reference.kind {
        CollectionKind::Album => {
            let detail = source.album(id).await?;
            Ok((
                CollectionRef::from_album(&detail.album, None),
                detail.tracks,
            ))
        }
        CollectionKind::Playlist if id == FAVOURITES_ID => Ok((
            CollectionRef::new(CollectionKind::Playlist, id, favourites_title),
            source.favourite_tracks().await?,
        )),
        CollectionKind::Playlist if id.starts_with(GENRE_MIX_PREFIX) => {
            let genre = reference.title.as_str();
            Ok((
                CollectionRef::new(CollectionKind::Playlist, id, genre),
                swiftly_music::genre_mix::genre_mix(source, genre, MIX_SONGS).await?,
            ))
        }
        CollectionKind::Playlist => {
            let detail = source.playlist(id).await?;
            Ok((
                CollectionRef::from_playlist(&detail.playlist, None),
                detail.tracks,
            ))
        }
        CollectionKind::Audiobook => {
            let detail = source.audiobook(id).await?;
            Ok((
                CollectionRef::from_audiobook(&detail.audiobook, None),
                detail.parts,
            ))
        }
        CollectionKind::Artist => {
            let artist = source.artist(id).await?.artist;
            let tracks = if shuffle {
                source.all_tracks(&artist).await?
            } else {
                source.top_tracks(&artist, ARTIST_TOP_ALL).await?
            };
            Ok((CollectionRef::from_artist(&artist, None), tracks))
        }
    }
}

/// **Songs like a collection**, for "Mix zu diesem Album".
async fn collection_mix(
    source: &dyn MusicSource,
    reference: &CollectionRef,
    tr: &Translator,
) -> Result<(CollectionRef, Vec<Track>), MusicError> {
    let id = reference.id.as_str();
    let (from, target) = match reference.kind {
        CollectionKind::Album => {
            // The mix of some servers goes by the artist and the genre of the album.
            let album = source.album(id).await?.album;
            let from = passing_mix(tr, &format!("a:{id}"), &album.title);
            (from, MixTarget::Album(album))
        }
        CollectionKind::Artist => {
            let mix = artist_mix(source, id, &reference.title, MIX_SONGS).await?;
            let from = CollectionRef::new(CollectionKind::Artist, id, reference.title.as_str());
            return Ok((from, mix));
        }
        CollectionKind::Playlist => (
            passing_mix(tr, &format!("p:{id}"), &reference.title),
            MixTarget::Playlist(Playlist::new(id, reference.title.as_str())),
        ),
        CollectionKind::Audiobook => return Err(MusicError::Unsupported),
    };
    Ok((from, source.instant_mix(&target, MIX_SONGS).await?))
}
