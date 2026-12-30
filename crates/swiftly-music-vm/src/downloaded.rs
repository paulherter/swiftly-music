//! **`DownloadedVm`: the "Geladen" page**, everything that lies on the device (albums and
//! playlists of the download directory), in the rows and the sort of the library. It reads the
//! directory of the active account, so it needs no network. The songs loaded one by one share one
//! row, which opens like a playlist; a started but unfinished download
//! says how far it is ("3 von 12 Songs").
//!
//! One enum for the screen ([`DownloadedScreen`]): loading, loaded, empty. The page listens to
//! the core's download states and reads the directory again when they move; "Entfernen" on a row
//! ([`DownloadedIntent::Remove`]) goes to the download manager's host through the core.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_l10n::{Arg, Locale, Translator};
use swiftly_music::genre_split::split_genres;
use swiftly_music::library_order::{LibraryEntry, LibrarySort, order_library};
use swiftly_music::model::{Album, Artist, CollectionKind, CollectionRef, Playlist, Track};
use swiftly_music::offline::{
    Collection, Directory, DownloadState, FAVOURITES_KEY, Progress, SONGS_KEY,
};
use swiftly_net::HttpTransport;
use swiftly_rules::natural_order::StandardCollator;
use swiftly_runtime::bell::Changed;

use crate::cell::Cell;
use crate::core::{DownloadRequest, MusicCore};
use crate::library_page::SortChoice;
use crate::rows::{EntityRow, entity_row, songs_text};

/// Bits of the parts of [`DownloadedVm`].
pub mod downloaded_part {
    /// The whole page.
    pub const VIEW: u32 = 1;
}

/// The screen as one enum.
#[derive(Debug, Clone, PartialEq)]
pub enum DownloadedScreen {
    /// Not read yet.
    Loading,
    /// The rows, in the order of the sort.
    Loaded {
        /// One row per downloaded album or playlist, and one for the songs loaded one by one; that
        /// one opens like a playlist.
        rows: Vec<EntityRow>,
    },
    /// Nothing on the device.
    Empty {
        /// "Noch nichts geladen".
        title: String,
        /// "Tipp auf einem Album auf Laden. Dann läuft es auch ohne Netz."
        text: String,
    },
}

/// The one part of [`DownloadedVm`].
#[derive(Debug, Clone, PartialEq)]
pub struct DownloadedView {
    /// "Geladen".
    pub title: String,
    /// "12 Songs" (empty while nothing is loaded).
    pub songs: String,
    /// Bytes used on the device.
    pub used_bytes: u64,
    /// The sort in use.
    pub sort: LibrarySort,
    /// The sort menu.
    pub sort_choices: Vec<SortChoice>,
    /// The screen.
    pub screen: DownloadedScreen,
}

/// What the screen can ask of [`DownloadedVm`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadedIntent {
    /// The page appears, or a download finished or was removed: reads the directory again.
    Load,
    /// A choice in the sort menu.
    SetSort {
        /// The sort.
        sort: LibrarySort,
    },
    /// **"Entfernen"** on a row (swipe or menu): the collection with this `EntityRow.key` leaves
    /// the device; files another download needs stay.
    Remove {
        /// The row's key ([`swiftly_music::model::CollectionRef::key`]).
        key: String,
    },
}

struct Live {
    directory: Option<Directory>,
    played: HashMap<String, i64>,
    sort: LibrarySort,
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    translator: Translator,
    locale: String,
    collator: StandardCollator,
    live: Mutex<Live>,
    cell: Cell<DownloadedView>,
}

/// The "Geladen" page's view model.
pub struct DownloadedVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for DownloadedVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

impl<T: HttpTransport + 'static> DownloadedVm<T> {
    /// The page on the core's active account. Send [`DownloadedIntent::Load`] when it appears.
    pub fn new(core: MusicCore<T>, locale: Locale) -> Self {
        let tag = locale.tag();
        let collator = StandardCollator::new(&tag)
            .or_else(|_| StandardCollator::new("en"))
            .unwrap_or_else(|_| unreachable!("the root collation always builds"));
        let vm = Self {
            shell: Arc::new(Shell {
                core,
                translator: Translator::new(locale),
                locale: tag,
                collator,
                live: Mutex::new(Live {
                    directory: None,
                    played: HashMap::new(),
                    sort: LibrarySort::RecentlyPlayed,
                }),
                cell: Cell::new(DownloadedView {
                    title: String::new(),
                    songs: String::new(),
                    used_bytes: 0,
                    sort: LibrarySort::RecentlyPlayed,
                    sort_choices: Vec::new(),
                    screen: DownloadedScreen::Loading,
                }),
            }),
        };
        vm.rebuild();
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_downloads(move || {
            weak.upgrade().is_some_and(|shell| {
                let vm = Self { shell };
                if vm.live().directory.is_some() {
                    vm.send(DownloadedIntent::Load);
                }
                true
            })
        });
        vm
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// What the page shows now.
    pub fn view(&self) -> Arc<DownloadedView> {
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
    pub fn send(&self, intent: DownloadedIntent) {
        match intent {
            DownloadedIntent::Load => {
                let store = self.shell.core.active_store();
                let directory = store
                    .as_ref()
                    .map_or_else(Directory::new, |s| s.load_offline(None));
                let played = store
                    .map(|s| s.load_recent())
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|r| r.time.map(|t| (r.key(), t)))
                    .collect();
                let mut live = self.live();
                live.directory = Some(directory);
                live.played = played;
            }
            DownloadedIntent::SetSort { sort } => self.live().sort = sort,
            DownloadedIntent::Remove { key } => {
                // The host answers by publishing the states, which reads the directory again.
                self.shell
                    .core
                    .request_download(DownloadRequest::RemoveCollection { key });
                return;
            }
        }
        self.rebuild();
    }

    fn rebuild(&self) {
        let view = build_view(&self.shell, &self.live());
        self.shell.cell.put(view);
    }
}

/// The reference with a title to show: the songs loaded one by one have none of their own, and the
/// favourites follow the language.
pub(crate) fn titled(tr: &Translator, reference: &CollectionRef) -> CollectionRef {
    let mut named = reference.clone();
    if reference.key() == SONGS_KEY {
        named.title = tr.t("Einzelne Songs");
    } else if reference.key() == FAVOURITES_KEY {
        named.title = tr.t("Lieblingssongs");
    }
    named
}

/// How long the songs run together; `None` as long as one of them has no length.
fn length_of(tracks: &[Track]) -> Option<f64> {
    let known: Option<Vec<f64>> = tracks
        .iter()
        .map(|t| t.duration_secs.filter(|s| *s > 0.0))
        .collect();
    known
        .filter(|all| !all.is_empty())
        .map(|all| all.iter().sum())
}

/// An album of the download directory with all its songs, as far as the directory knows it.
fn album_of(c: &Collection) -> Album {
    let r = &c.reference;
    Album {
        image: r.image.clone(),
        kind: r.album_kind,
        artist: c.tracks.iter().find_map(|t| t.artist.clone()),
        artist_id: c.tracks.iter().find_map(|t| t.artist_id.clone()),
        added: Some(c.created),
        duration_secs: length_of(&c.tracks),
        ..Album::new(r.id.clone(), r.title.clone())
    }
}

/// A playlist of the download directory (an audiobook, or the songs loaded one by one).
fn playlist_of(tr: &Translator, c: &Collection) -> Playlist {
    let r = titled(tr, &c.reference);
    let image = r.image.or_else(|| {
        (c.reference.key() == SONGS_KEY)
            .then(|| c.tracks.iter().find_map(|t| t.image.clone()))
            .flatten()
    });
    Playlist {
        image,
        track_count: u32::try_from(c.tracks.len()).ok(),
        changed: Some(c.created),
        duration_secs: length_of(&c.tracks),
        ..Playlist::new(r.id, r.title)
    }
}

/// **The album as it lies on the device**, for its page before the server answers or without a
/// network. `None` when it was not downloaded.
pub(crate) fn album_on_device<T: HttpTransport + 'static>(
    core: &MusicCore<T>,
    id: &str,
) -> Option<(Album, Vec<Track>)> {
    let directory = core.active_store()?.offline_cached();
    let c = directory
        .collection(&format!("album:{id}"))
        .filter(|c| !c.tracks.is_empty())?;
    let album = Album {
        year: c.tracks.iter().find_map(|t| t.year),
        genres: c
            .tracks
            .iter()
            .find_map(|t| t.genre.as_deref().map(split_genres))
            .unwrap_or_default(),
        ..album_of(c)
    };
    Some((album, c.tracks.clone()))
}

/// What the device holds of one artist.
pub(crate) struct ArtistOnDevice {
    /// The artist, with only the id and the name.
    pub(crate) artist: Artist,
    /// The downloaded albums that are the artist's own.
    pub(crate) albums: Vec<Album>,
    /// The downloaded albums of others the artist is on.
    pub(crate) appears_on: Vec<Album>,
    /// Every loaded song of the artist, album by album.
    pub(crate) songs: Vec<Track>,
    /// Those of them that are on none of the albums.
    pub(crate) loose: Vec<Track>,
}

/// **The artist as the library names them without a network**: their loaded songs and the downloaded albums those are
/// on. `None` when no song of theirs is on the device.
pub(crate) fn artist_on_device<T: HttpTransport + 'static>(
    core: &MusicCore<T>,
    id: &str,
) -> Option<ArtistOnDevice> {
    let directory = core.active_store()?.offline_cached();
    let theirs = |t: &Track| {
        t.artist_id.as_deref() == Some(id)
            || t.artist_refs.iter().any(|r| r.id.as_deref() == Some(id))
    };
    let mut songs: Vec<Track> = directory
        .files()
        .map(|f| &f.track)
        .filter(|t| theirs(t))
        .cloned()
        .collect();
    let name = songs.iter().find_map(|t| {
        t.artist_refs
            .iter()
            .find(|r| r.id.as_deref() == Some(id))
            .map(|r| r.name.clone())
            .or_else(|| t.artist_names().first().cloned())
    })?;
    songs.sort_by(|a, b| {
        let place = |t: &Track| {
            (
                t.album.clone(),
                t.album_id.clone(),
                t.disc_number,
                t.track_number,
            )
        };
        place(a).cmp(&place(b))
    });
    let (mut albums, mut appears_on) = (Vec::new(), Vec::new());
    for c in directory.collections_of(CollectionKind::Album) {
        if c.tracks.iter().any(theirs)
            && let Some((album, _)) = album_on_device(core, &c.reference.id)
        {
            if album.artist_id.as_deref() == Some(id) {
                albums.push(album);
            } else {
                appears_on.push(album);
            }
        }
    }
    let listed = |t: &Track| {
        albums
            .iter()
            .chain(&appears_on)
            .any(|a| t.album_id.as_ref() == Some(&a.id))
    };
    let loose = songs.iter().filter(|t| !listed(t)).cloned().collect();
    Some(ArtistOnDevice {
        artist: Artist::new(id, name),
        albums,
        appears_on,
        songs,
        loose,
    })
}

/// **The genre as the device holds it**: the downloaded albums with a song that names it, and every loaded song that
/// does. `None` without such an album. `names` says whether a song's genre text is meant.
pub(crate) fn genre_on_device<T: HttpTransport + 'static>(
    core: &MusicCore<T>,
    names: impl Fn(&str) -> bool,
) -> Option<(Vec<Album>, Vec<Track>)> {
    let directory = core.active_store()?.offline_cached();
    let meant = |t: &Track| t.genre.as_deref().is_some_and(&names);
    let albums: Vec<Album> = directory
        .collections_of(CollectionKind::Album)
        .into_iter()
        .filter(|c| c.tracks.iter().any(meant))
        .filter_map(|c| album_on_device(core, &c.reference.id))
        .map(|(album, _)| album)
        .collect();
    let songs = directory
        .files()
        .map(|f| &f.track)
        .filter(|t| meant(t))
        .cloned()
        .collect();
    (!albums.is_empty()).then_some((albums, songs))
}

/// The same for a playlist, an audiobook, or the songs loaded one by one.
pub(crate) fn playlist_on_device<T: HttpTransport + 'static>(
    core: &MusicCore<T>,
    tr: &Translator,
    id: &str,
) -> Option<(Playlist, Vec<Track>)> {
    let directory = core.active_store()?.offline_cached();
    let c = directory
        .collection(&format!("playlist:{id}"))
        .or_else(|| directory.collection(&format!("audiobook:{id}")))
        .filter(|c| !c.tracks.is_empty())?;
    Some((playlist_of(tr, c), c.tracks.clone()))
}

fn entry_of(tr: &Translator, c: &Collection) -> Option<LibraryEntry> {
    let r = &c.reference;
    match r.kind {
        CollectionKind::Album => Some(LibraryEntry::Album(album_of(c))),
        CollectionKind::Playlist | CollectionKind::Audiobook => {
            Some(LibraryEntry::Playlist(playlist_of(tr, c)))
        }
        CollectionKind::Artist => None,
    }
}

fn build_view<T: HttpTransport + 'static>(shell: &Shell<T>, live: &Live) -> DownloadedView {
    let tr = &shell.translator;
    let label = |s: LibrarySort| {
        tr.t(match s {
            LibrarySort::Recent => "Zuletzt",
            LibrarySort::RecentlyPlayed => "Zuletzt gehört",
            LibrarySort::RecentlyAdded => "Zuletzt hinzugefügt",
            LibrarySort::Name => "Name",
            LibrarySort::Artist => "Künstler",
            LibrarySort::Year => "Jahr",
        })
    };
    let sort_choices = [
        LibrarySort::RecentlyPlayed,
        LibrarySort::RecentlyAdded,
        LibrarySort::Name,
    ]
    .iter()
    .map(|s| SortChoice {
        sort: *s,
        label: label(*s),
        selected: *s == live.sort,
    })
    .collect();
    let (screen, songs, used_bytes) = match (&live.directory, shell.core.active_source()) {
        (None, _) => (DownloadedScreen::Loading, String::new(), 0),
        (Some(dir), source) => {
            let collections: Vec<&Collection> = dir
                .collections_of(CollectionKind::Album)
                .into_iter()
                .chain(dir.collections_of(CollectionKind::Playlist))
                .chain(dir.collections_of(CollectionKind::Audiobook))
                .chain(dir.collection(SONGS_KEY).filter(|c| !c.tracks.is_empty()))
                .collect();
            let entries: Vec<LibraryEntry> =
                collections.iter().filter_map(|c| entry_of(tr, c)).collect();
            match source {
                Some(source) if !entries.is_empty() => {
                    let ordered = order_library(&entries, live.sort, &live.played, &shell.collator);
                    let rows = ordered
                        .iter()
                        .map(|e| {
                            let mut row = entity_row(&*source, tr, &shell.locale, e);
                            let progress = collections
                                .iter()
                                .find(|c| c.reference.id == row.id)
                                .map(|c| dir.progress(&c.reference.key()));
                            row.downloaded = progress == Some(Progress::Whole);
                            row.download = shell.core.downloads().collection(&row.key);
                            if row.downloaded {
                                row.download = DownloadState::Loaded;
                            }
                            // An unfinished download says how far it is.
                            if let Some(Progress::Partial { done, of }) = progress {
                                row.line = Some(tr.plural(
                                    "%2$lld von %1$lld Songs",
                                    i64::try_from(of).unwrap_or(i64::MAX),
                                    &[Arg::Int(i64::try_from(done).unwrap_or(i64::MAX))],
                                ));
                            }
                            row
                        })
                        .collect();
                    (
                        DownloadedScreen::Loaded { rows },
                        songs_text(tr, dir.files().count()),
                        dir.used(),
                    )
                }
                _ => (
                    DownloadedScreen::Empty {
                        title: tr.t("Noch nichts geladen"),
                        text: tr.t("Tipp auf einem Album auf Laden. Dann läuft es auch ohne Netz."),
                    },
                    String::new(),
                    dir.used(),
                ),
            }
        }
    };
    DownloadedView {
        title: tr.t("Geladen"),
        songs,
        used_bytes,
        sort: live.sort,
        sort_choices,
        screen,
    }
}
