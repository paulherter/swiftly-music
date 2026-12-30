//! **`TrackListVm`: a page that is a list of songs**: a playlist, the favourite songs (Lieblingssongs)
//! and the two kinds of instant mix. The screens call it `PlaylistVm` and `MixVm`; it is one engine
//! because they show the same thing (head, play and shuffle, song rows with hearts) and must
//! behave the same.
//!
//! The screen is one enum ([`TrackListScreen`]): loading, loaded, empty, error. Hearts go through
//! the shared favourite store of the core ([`MusicCore`]), so a heart flipped here is flipped on the
//! album page and in the player too. Playing goes out as a [`PlayRequest`] to the [`PlaySink`].
//! A mix is not put into the recent list (it is not a thing the server holds).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_images::CoverTint;
use swiftly_l10n::{Locale, Translator};
use swiftly_music::list_state::is_connectivity;
use swiftly_music::model::{
    Artist, CollectionKind, CollectionRef, Playlist, PlaylistEntryId, SourceKind, Track,
};
use swiftly_music::offline::{
    DownloadState, FAVOURITES_ID, FAVOURITES_KEY, SONGS_KEY, songs_reference,
};
use swiftly_music::playlist_order;
use swiftly_music::source::{FavouriteTarget, PlaylistDetail};
use swiftly_music::start_rules::MixSuggestionTarget;
use swiftly_music::{MusicError, MusicSource};
use swiftly_net::HttpTransport;
use swiftly_runtime::bell::Changed;

use crate::cell::Cell;
use crate::core::{DownloadRequest, MusicCore};
use crate::downloaded::{playlist_on_device, titled};
use crate::network::{Asked, Comeback, outage_text};
use crate::play::{
    PlayRequest, PlaySink, enqueue_at, request_song_download, start_song_mix, track_at,
};
use crate::playlist_edit::{
    EditControls, EditState, busy_text, controls_of, drop_download, editable, failure_of, inserted,
    offline_text, renumber,
};
use crate::rows::{SongRow, facts_of, mosaic_of, song_rows};
use crate::sign_in_text::music_error_text;
use crate::view::{FAVOURITES_TINT_KEY, ImageUrls, Now, tint_key};

/// How many songs an instant mix asks for.
pub const MIX_SONGS: usize = 50;
/// How many songs the "Alle" list of an artist's Top-Songs asks for.
pub const ARTIST_TOP_ALL: usize = 50;

/// Bits of the parts of [`TrackListVm`].
pub mod tracklist_part {
    /// The whole page.
    pub const VIEW: u32 = 1;
}

/// What the page lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackListTarget {
    /// A playlist of the server.
    Playlist {
        /// The playlist's id; also the id of the row "Einzelne Songs" of the Geladen page.
        id: String,
    },
    /// The user's favourite songs ("Lieblingssongs").
    Favourites,
    /// An instant mix for an artist or a genre.
    Mix {
        /// What it is for.
        target: MixSuggestionTarget,
    },
    /// The artist's most played songs, the whole list behind "Alle" next to Top-Songs.
    ArtistTop {
        /// The artist's id.
        id: String,
        /// The artist's name (the page's title).
        name: String,
    },
}

/// Which page it is (the screen picks its look by it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackListKind {
    /// A playlist.
    Playlist,
    /// The favourite songs.
    Favourites,
    /// "Künstler-Mix".
    ArtistMix,
    /// "Genre-Mix".
    GenreMix,
    /// An artist's Top-Songs.
    ArtistTop,
}

/// The head of the page.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackListHead {
    /// Which page.
    pub kind: TrackListKind,
    /// The playlist's name, "Lieblingssongs", or the artist's or genre's name.
    pub title: String,
    /// "Künstler-Mix" / "Genre-Mix" on a mix, else `None`.
    pub caption: Option<String>,
    /// "12 Songs · 41 Min.": the parts the server knows.
    pub facts: String,
    /// The playlist's own cover; `None` without one.
    pub cover: Option<ImageUrls>,
    /// Up to four song covers (row by row) for a head without its own cover; empty on Lieblingssongs.
    pub mosaic: Vec<ImageUrls>,
    /// The key of the cover tint: the cover, else the first mosaic cover.
    pub tint_key: Option<String>,
    /// The playlist's heart; `None` where the page has none (mixes, Lieblingssongs, servers
    /// without playlist hearts).
    pub favourite: Option<bool>,
    /// Where the download of the list stands; `None` on pages that cannot be downloaded as a whole
    /// (mixes). Top-Songs load song by song and show one state over all of them.
    pub download: Option<DownloadState>,
}

/// The screen as one enum.
#[derive(Debug, Clone, PartialEq)]
pub enum TrackListScreen {
    /// Placeholders.
    Loading,
    /// Head and rows.
    Loaded {
        /// The head.
        head: TrackListHead,
        /// The songs in order.
        rows: Vec<SongRow>,
    },
    /// The list exists and holds no songs.
    Empty {
        /// The head.
        head: TrackListHead,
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

/// The one part of [`TrackListVm`].
#[derive(Debug, Clone, PartialEq)]
pub struct TrackListView {
    /// The screen.
    pub screen: TrackListScreen,
    /// A heart that the server refused, in words, until the next intent.
    pub notice: Option<String>,
    /// The play button.
    pub play_label: String,
    /// The shuffle button.
    pub shuffle_label: String,
    /// Where the last edit of the playlist stands.
    pub edit: EditState,
    /// What the page may edit, with its texts; `None`: read-only (Lieblingssongs, mixes, the
    /// playlist of someone else).
    pub controls: Option<EditControls>,
    /// "Laden": the download button and the song menu while not loaded.
    pub download_label: String,
    /// "Download entfernen": the button and the menu once loaded.
    pub remove_download_label: String,
    /// Why the page shows the copy on the device, in words: the server gave no answer. `None`
    /// while the first try is on its way and once the server answered.
    pub outage: Option<String>,
}

/// What the screen can ask of [`TrackListVm`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackListIntent {
    /// The page appears: loads the list (once; a second `Load` does nothing).
    Load,
    /// "Erneut versuchen" after an error.
    Retry,
    /// "Abspielen".
    PlayAll,
    /// "Zufall".
    Shuffle,
    /// A tap on the row at this index.
    PlayFrom {
        /// The row's `index`.
        index: u32,
    },
    /// **Play next** (swipe action): the song at this row goes right behind the running one.
    PlayNext {
        /// The row's `index`.
        index: u32,
    },
    /// **Add to queue** (swipe action): the song at this row goes to the end of the queue.
    AddToQueue {
        /// The row's `index`.
        index: u32,
    },
    /// **"Als Nächstes"** in the page's menu: the whole list goes right behind the running song.
    PlayAllNext,
    /// **"Ans Ende der Warteschlange"** in the page's menu: the whole list goes to the end.
    AddAllToQueue,
    /// **"Mix zu diesem Song"** on a row: a mix of songs like the song at this row.
    SongMix {
        /// The row's `index`.
        index: u32,
    },
    /// A tap on the heart of the row at this index.
    ToggleSongHeart {
        /// The row's `index`.
        index: u32,
    },
    /// A tap on the playlist's heart.
    TogglePlaylistHeart,
    /// **"Laden"**: the whole list onto the device (only where `head.download` is `Some`).
    Download,
    /// **"Download entfernen"**: the playlist's files go (songs another download needs stay).
    RemoveDownload,
    /// "Laden" on one row (`SongRow.index`): only that song.
    DownloadSong {
        /// The row's `index`.
        index: u32,
    },
    /// "Download entfernen" on one row: the song leaves the single-song set.
    RemoveSongDownload {
        /// The row's `index`.
        index: u32,
    },
    /// **Rename the playlist** (optimistic; the old name comes back if the server refuses).
    RenamePlaylist {
        /// The new name.
        name: String,
    },
    /// **Delete the playlist** (ask `controls.delete_title` first). `edit` becomes `Saving`,
    /// then `Deleted` and the page closes; a refusal leaves the page as it is.
    DeletePlaylist,
    /// **Take the song at this row out of the playlist** (optimistic; it returns at its place if
    /// the server refuses). Removals, moves, undos and a new name may follow each other at once:
    /// the page shows each immediately and the server gets them one by one. If one fails, it and
    /// all behind it are taken back: the page shows the last state the server confirmed.
    RemoveSong {
        /// The row's `index`.
        index: u32,
    },
    /// **Undo of [`TrackListIntent::RemoveSong`]**: puts the song removed from the playlist (named
    /// by `track_id`; the page remembers the last songs it took out) back at its old place
    /// `index`, the `index` that `RemoveSong` was sent with. Optimistic like every edit; the
    /// song goes out again if the server refuses. Follows an edit that is still saving; refused
    /// offline or without the right to edit. A song the page did not remove does nothing.
    ///
    /// Servers: neither Subsonic nor Jellyfin can insert at a place, so the core appends the
    /// song, reads the playlist again (Jellyfin names the new entry only then) and moves it from
    /// the end to `index` (Jellyfin: `Move`; Subsonic: the whole order is written anew). If only
    /// the move fails, the page shows the song at the end, which is where the server has it.
    RestoreSong {
        /// The row the song stood on before `RemoveSong`.
        index: u32,
        /// The removed song's id (`SongRow.id`).
        track_id: String,
    },
    /// **Move a song** (optimistic; it goes back if the server refuses). `to` is the row it
    /// ends up on, counted in the NEW order: a list that names the place before taking out
    /// (SwiftUI `onMove`) passes `to = before - 1` when `before > from`, else `before`.
    MoveSong {
        /// The row's `index` now.
        from: u32,
        /// The row it stands on afterwards.
        to: u32,
    },
    /// The device's network state; offline, edits are refused with `edit == Offline`.
    SetOnline {
        /// Whether there is a network.
        online: bool,
    },
    /// The notice was read (also ends `Failed` and `Offline`).
    DismissNotice,
    /// The player's current track changed (`None`: nothing plays).
    SetPlaying {
        /// The track's id.
        track_id: Option<String>,
    },
}

#[allow(clippy::large_enum_variant)]
enum Data {
    Loading,
    Loaded {
        playlist: Option<Playlist>,
        tracks: Vec<Track>,
        /// Per track its entry in the playlist (empty for lists that are no playlist).
        entry_ids: Vec<PlaylistEntryId>,
    },
    Failed(MusicError),
}

struct Live {
    data: Data,
    loading: bool,
    /// `data` is the copy on the device: the server has not answered yet, cannot be reached, or
    /// (the songs loaded one by one) does not know the list at all.
    from_device: bool,
    /// Why the server gave no answer; read only with `from_device`.
    unreached: Option<MusicError>,
    run: u64,
    /// What the request on its way has to respect.
    asked: Asked,
    /// `edit_run` when that request left: an answer older than an edit does not count.
    asked_edit: u64,
    edit_run: u64,
    playing: Option<String>,
    notice: Option<MusicError>,
    playlist_heart_in_flight: bool,
    edit: EditState,
    /// The words of a refused or failed edit, or of a mix that did not come (the heart's refusal is
    /// `notice`).
    edit_notice: Option<String>,
    online: bool,
    /// The songs taken out by `RemoveSong`, newest last (for `RestoreSong`).
    removed: Vec<Track>,
    /// The edits made while the server still worked on one, oldest first. The page shows them
    /// already; each leaves when the one before it is saved.
    waiting: VecDeque<Step>,
    /// The edit on its way deletes the playlist: nothing may follow it.
    deleting: bool,
}

impl Live {
    /// A request for the list leaves now.
    fn asked_now(&mut self) {
        let own = match &self.data {
            Data::Loaded {
                playlist: Some(playlist),
                ..
            } if !self.playlist_heart_in_flight => Some(playlist.favourite),
            _ => None,
        };
        self.asked.start(own);
        self.asked_edit = self.edit_run;
    }
}

/// How many removed songs the page remembers for an undo: a screen may offer one undo for all
/// songs removed one after another.
const REMOVED_KEPT: usize = 200;

/// One edit of the playlist page.
enum PageEdit {
    Rename(String),
    Delete,
    Remove(usize),
    Move(usize, usize),
    /// A removed song comes back to this place.
    Restore(usize, Box<Track>),
}

/// What the page takes from the server after an edit that ends differently from what it showed.
enum Adopt {
    /// The page stands as the edit left it (or as the undo takes it back).
    Nothing,
    /// The playlist as the server holds it now.
    Detail(Box<PlaylistDetail>),
    /// The page does not know the server's order any more: loads again.
    Reload,
}

/// What takes an optimistic edit back (the inverse, so a heart flipped meanwhile stays).
enum Undo {
    Name(String),
    Insert(usize, Box<Track>, PlaylistEntryId),
    /// A restored song goes out again (its place) and can be restored once more.
    Remove(usize, Box<Track>),
    Move(usize, usize),
    Nothing,
}

/// One edit the page already shows.
struct Step {
    edit: PageEdit,
    /// The playlist before it, which is what the server holds once the edits before it are saved.
    before: PlaylistDetail,
    undo: Undo,
}

/// Shows `edit` on the page. `None`: there is nothing to change.
fn apply(live: &mut Live, kind: SourceKind, edit: PageEdit) -> Option<Step> {
    let Data::Loaded {
        playlist: Some(playlist),
        tracks,
        entry_ids,
    } = &mut live.data
    else {
        return None;
    };
    let before = PlaylistDetail {
        playlist: playlist.clone(),
        tracks: tracks.clone(),
        entry_ids: entry_ids.clone(),
    };
    let undo = match &edit {
        PageEdit::Rename(name) => {
            let name = name.trim();
            if name.is_empty() || name == playlist.name {
                return None;
            }
            Undo::Name(std::mem::replace(&mut playlist.name, name.to_owned()))
        }
        PageEdit::Delete => Undo::Nothing,
        PageEdit::Remove(index) => {
            if *index >= tracks.len() || *index >= entry_ids.len() {
                return None;
            }
            let track = tracks.remove(*index);
            remember_removed(&mut live.removed, track.clone());
            let entry = entry_ids.remove(*index);
            renumber(kind, entry_ids);
            playlist.track_count = playlist.track_count.map(|n| n.saturating_sub(1));
            Undo::Insert(*index, Box::new(track), entry)
        }
        PageEdit::Restore(index, track) => {
            let place = (*index).min(tracks.len()).min(entry_ids.len());
            tracks.insert(place, (**track).clone());
            // The server names the entry only after it holds the song.
            entry_ids.insert(place, PlaylistEntryId(String::new()));
            renumber(kind, entry_ids);
            playlist.track_count = playlist.track_count.map(|n| n + 1);
            // Back in: a second tap on the same undo does nothing.
            forget_removed(&mut live.removed, &track.id);
            Undo::Remove(place, track.clone())
        }
        PageEdit::Move(from, to) => {
            if from == to || *from >= tracks.len() || *to >= tracks.len() {
                return None;
            }
            *tracks = playlist_order::moved(tracks, *from, *to);
            *entry_ids = playlist_order::moved(entry_ids, *from, *to);
            renumber(kind, entry_ids);
            Undo::Move(*to, *from)
        }
    };
    Some(Step { edit, before, undo })
}

/// Takes the newest shown edit back.
fn take_back(live: &mut Live, kind: SourceKind, undo: Undo) {
    let Data::Loaded {
        playlist: Some(playlist),
        tracks,
        entry_ids,
    } = &mut live.data
    else {
        return;
    };
    match undo {
        Undo::Name(old) => playlist.name = old,
        Undo::Insert(index, track, entry) => {
            // Still on the server: there is nothing to undo.
            forget_removed(&mut live.removed, &track.id);
            *tracks = inserted(tracks, index, *track);
            *entry_ids = inserted(entry_ids, index, entry);
            playlist.track_count = playlist.track_count.map(|n| n + 1);
        }
        Undo::Move(from, to) => {
            *tracks = playlist_order::moved(tracks, from, to);
            *entry_ids = playlist_order::moved(entry_ids, from, to);
        }
        Undo::Remove(index, track) => {
            if index < tracks.len() && index < entry_ids.len() {
                tracks.remove(index);
                entry_ids.remove(index);
                playlist.track_count = playlist.track_count.map(|n| n.saturating_sub(1));
            }
            remember_removed(&mut live.removed, *track);
        }
        Undo::Nothing => {}
    }
    renumber(kind, entry_ids);
}

/// Once per removal: a playlist may hold the same song twice.
fn remember_removed(removed: &mut Vec<Track>, track: Track) {
    removed.push(track);
    if removed.len() > REMOVED_KEPT {
        removed.remove(0);
    }
}

/// One removal of the song is undone; another of the same song still counts.
fn forget_removed(removed: &mut Vec<Track>, id: &str) {
    if let Some(last) = removed.iter().rposition(|t| t.id == id) {
        removed.remove(last);
    }
}

/// The ids of the songs the page shows, in order.
fn shown_ids(live: &Live) -> Vec<String> {
    match &live.data {
        Data::Loaded { tracks, .. } => tracks.iter().map(|t| t.id.clone()).collect(),
        _ => Vec::new(),
    }
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    source: Option<Arc<dyn MusicSource>>,
    target: TrackListTarget,
    sink: Arc<dyn PlaySink>,
    translator: Translator,
    locale: String,
    now: Now,
    live: Mutex<Live>,
    comeback: Comeback,
    cell: Cell<TrackListView>,
}

/// A song-list page's view model: `send(intent)`, the `view()` snapshot, `version()`, `changed(seen)`.
pub struct TrackListVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

/// The playlist page (and Lieblingssongs).
pub type PlaylistVm<T> = TrackListVm<T>;
/// The mix page.
pub type MixVm<T> = TrackListVm<T>;

impl<T: HttpTransport + 'static> Clone for TrackListVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

impl<T: HttpTransport + 'static> TrackListVm<T> {
    /// The page for `target` on the core's active account; texts in `locale`. Send
    /// [`TrackListIntent::Load`] when it appears.
    pub fn new(
        core: MusicCore<T>,
        locale: Locale,
        target: TrackListTarget,
        sink: Arc<dyn PlaySink>,
        now: Now,
    ) -> Self {
        let source = core.active_source();
        let translator = Translator::new(locale.clone());
        // Recently heard and the downloads name the favourites like a playlist.
        let target = match target {
            TrackListTarget::Playlist { id } if id == FAVOURITES_ID => TrackListTarget::Favourites,
            other => other,
        };
        let shell = Shell {
            core,
            source,
            target,
            sink,
            locale: locale.tag(),
            translator,
            now,
            live: Mutex::new(Live {
                data: Data::Loading,
                loading: false,
                from_device: false,
                unreached: None,
                run: 0,
                asked: Asked::default(),
                asked_edit: 0,
                edit_run: 0,
                playing: None,
                notice: None,
                playlist_heart_in_flight: false,
                edit: EditState::Idle,
                edit_notice: None,
                online: true,
                removed: Vec::new(),
                waiting: VecDeque::new(),
                deleting: false,
            }),
            comeback: Comeback::default(),
            cell: Cell::new(TrackListView {
                screen: TrackListScreen::Loading,
                notice: None,
                play_label: String::new(),
                shuffle_label: String::new(),
                edit: EditState::Idle,
                controls: None,
                download_label: String::new(),
                remove_download_label: String::new(),
                outage: None,
            }),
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
                let vm = Self { shell };
                if vm.only_on_device() && vm.live().from_device {
                    vm.live().data = vm.device_copy();
                    vm.rebuild();
                } else {
                    vm.mark_rows();
                }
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
        vm.shell.core.listen_playlist_pages(move |id, name| {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.edited_elsewhere(id, name);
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

    /// The playlist was renamed or (`None`) deleted on another screen, for example in the sidebar
    /// next to this page: the head takes the name, a deleted playlist closes its page.
    fn edited_elsewhere(&self, id: &str, name: Option<&str>) {
        if !matches!(&self.shell.target, TrackListTarget::Playlist { id: own } if own == id) {
            return;
        }
        {
            let mut live = self.live();
            match (name, &mut live.data) {
                (None, _) => live.edit = EditState::Deleted,
                (
                    Some(name),
                    Data::Loaded {
                        playlist: Some(playlist),
                        ..
                    },
                ) => name.clone_into(&mut playlist.name),
                _ => return,
            }
        }
        self.rebuild();
    }

    /// The heart of the playlist changed, here or on another screen.
    fn collection_heart(&self, target: &FavouriteTarget, on: bool) {
        {
            let mut live = self.live();
            match &mut live.data {
                Data::Loaded {
                    playlist: Some(playlist),
                    ..
                } if matches!(target, FavouriteTarget::Playlist(id) if *id == playlist.id)
                    && playlist.favourite != on =>
                {
                    playlist.favourite = on;
                }
                _ => return,
            }
        }
        self.rebuild();
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// What the page shows now.
    pub fn view(&self) -> Arc<TrackListView> {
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

    /// **The cover was decoded** (RGBA, any size): computes its tint once and remembers it in the
    /// core under the head's `tint_key`.
    pub fn cover_seen(&self, rgba: &[u8], width: usize, height: usize) -> Option<CoverTint> {
        let key = match &self.view().screen {
            TrackListScreen::Loaded { head, .. } | TrackListScreen::Empty { head, .. } => {
                head.tint_key.clone()
            }
            _ => None,
        }?;
        self.shell.core.cover_seen(&key, rgba, width, height)
    }

    /// An intent from the screen. Never blocks: requests run on the host's spawner.
    pub fn send(&self, intent: TrackListIntent) {
        match intent {
            TrackListIntent::Load => self.load(false),
            TrackListIntent::Retry => self.load(true),
            TrackListIntent::PlayAll => self.play(0, false),
            TrackListIntent::Shuffle => self.play(0, true),
            TrackListIntent::PlayFrom { index } => self.play(index as usize, false),
            TrackListIntent::PlayNext { index } => self.enqueue(index as usize, true),
            TrackListIntent::AddToQueue { index } => self.enqueue(index as usize, false),
            TrackListIntent::PlayAllNext => self.enqueue_all(true),
            TrackListIntent::AddAllToQueue => self.enqueue_all(false),
            TrackListIntent::SongMix { index } => self.song_mix(index as usize),
            TrackListIntent::ToggleSongHeart { index } => self.toggle_song(index as usize),
            TrackListIntent::TogglePlaylistHeart => self.toggle_playlist(),
            TrackListIntent::Download => self.download(),
            TrackListIntent::RemoveDownload => self.remove_download(),
            TrackListIntent::DownloadSong { index } => self.download_song(index as usize, true),
            TrackListIntent::RemoveSongDownload { index } => {
                self.download_song(index as usize, false);
            }
            TrackListIntent::RenamePlaylist { name } => self.edit(PageEdit::Rename(name)),
            TrackListIntent::DeletePlaylist => self.edit(PageEdit::Delete),
            TrackListIntent::RemoveSong { index } => self.edit(PageEdit::Remove(index as usize)),
            TrackListIntent::RestoreSong { index, track_id } => {
                self.restore(index as usize, &track_id)
            }
            TrackListIntent::MoveSong { from, to } => {
                self.edit(PageEdit::Move(from as usize, to as usize));
            }
            TrackListIntent::SetOnline { online } => {
                {
                    let mut live = self.live();
                    live.online = online;
                    if online && live.edit == EditState::Offline {
                        live.edit = EditState::Idle;
                        live.edit_notice = None;
                    }
                }
                self.rebuild();
                // The network is back: the server's list takes the place of the copy.
                if online && self.live().from_device {
                    self.load(false);
                }
            }
            TrackListIntent::DismissNotice => {
                {
                    let mut live = self.live();
                    live.notice = None;
                    live.edit_notice = None;
                    if matches!(live.edit, EditState::Failed | EditState::Offline) {
                        live.edit = EditState::Idle;
                    }
                }
                self.rebuild();
            }
            TrackListIntent::SetPlaying { track_id } => {
                self.live().playing = track_id;
                self.mark_rows();
            }
        }
    }

    /// The running song or a download moved: only the marks of the rows changed, the list itself stays
    /// as it was built. It runs on the thread of the tap that changed the song.
    fn mark_rows(&self) {
        // Builds and stores go one after the other.
        let live = self.live();
        let shown = self.view();
        let (Data::Loaded { tracks, .. }, TrackListScreen::Loaded { head, rows }) =
            (&live.data, &shown.screen)
        else {
            drop(live);
            self.rebuild();
            return;
        };
        let downloads = self.shell.core.downloads();
        let whole = head_download(&self.shell.target, tracks, &downloads);
        let playing = live.playing.as_deref();
        if head.download == whole
            && rows.iter().all(|row| {
                row.playing == (playing == Some(row.id.as_str()))
                    && row.download == downloads.song(&row.id)
            })
        {
            return;
        }
        let mut view = (*shown).clone();
        if let TrackListScreen::Loaded { head, rows } = &mut view.screen {
            head.download = whole;
            for row in rows {
                row.playing = playing == Some(row.id.as_str());
                row.download = downloads.song(&row.id);
            }
        }
        self.shell.cell.put(view);
    }

    fn heart_elsewhere(&self, id: &str, on: bool) {
        let changed = {
            let mut live = self.live();
            if live.loading {
                live.asked.heart(id, on);
            }
            match &mut live.data {
                Data::Loaded { tracks, .. } => {
                    let mut any = false;
                    for t in tracks
                        .iter_mut()
                        .filter(|t| t.id == id && t.favourite != on)
                    {
                        t.favourite = on;
                        any = true;
                    }
                    any
                }
                _ => false,
            }
        };
        if changed {
            self.rebuild();
        }
    }

    // ---- loading

    /// The songs loaded one by one: a set of this device the server does not know.
    fn only_on_device(&self) -> bool {
        matches!(&self.shell.target, TrackListTarget::Playlist { id }
            if CollectionRef::new(CollectionKind::Playlist, id.clone(), "").key() == SONGS_KEY)
    }

    /// The playlist as it lies on the device; an empty list when it does not.
    fn device_copy(&self) -> Data {
        let (core, tr) = (&self.shell.core, &self.shell.translator);
        let copy = match &self.shell.target {
            TrackListTarget::Playlist { id } => {
                playlist_on_device(core, tr, id).map(|(playlist, tracks)| (Some(playlist), tracks))
            }
            TrackListTarget::Favourites => {
                playlist_on_device(core, tr, FAVOURITES_ID).map(|(_, tracks)| (None, tracks))
            }
            _ => None,
        };
        let (playlist, tracks) = match copy {
            Some((playlist, mut tracks)) => {
                self.shell.core.heart_overlay(&mut tracks);
                (playlist, tracks)
            }
            // The last song went: the list keeps its name.
            None => (
                self.only_on_device().then(|| {
                    let named = titled(&self.shell.translator, &songs_reference());
                    Playlist::new(named.id, named.title)
                }),
                Vec::new(),
            ),
        };
        Data::Loaded {
            playlist,
            tracks,
            entry_ids: Vec::new(),
        }
    }

    /// Asks the server. A playlist on the device is there at once and stays when the server cannot
    /// be reached; the server's answer replaces it.
    fn load(&self, retry: bool) {
        if self.only_on_device() {
            {
                let mut live = self.live();
                live.data = self.device_copy();
                live.from_device = true;
            }
            self.rebuild();
            return;
        }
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
                let copy = self.device_copy();
                live.from_device =
                    matches!(&copy, Data::Loaded { tracks, .. } if !tracks.is_empty());
                live.data = if live.from_device {
                    copy
                } else {
                    Data::Loading
                };
            }
            live.asked_now();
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

    /// The server's list again. What is shown stays until the answer is there.
    fn ask_again(&self) {
        if self.only_on_device() {
            return;
        }
        let run = {
            let mut live = self.live();
            if live.loading {
                live.asked.again = true;
                return;
            }
            match &live.data {
                Data::Loaded { .. } => match live.edit {
                    // The edit goes first; its end asks.
                    EditState::Saving => {
                        self.shell.comeback.note();
                        return;
                    }
                    EditState::Deleted => return,
                    // Every answer is another mix, no news.
                    _ if matches!(self.shell.target, TrackListTarget::Mix { .. }) => return,
                    _ => {
                        live.loading = true;
                        live.asked_now();
                        Some(live.run)
                    }
                },
                Data::Failed(error) if is_connectivity(error) => None,
                Data::Loading | Data::Failed(_) => return,
            }
        };
        match run {
            Some(run) => self.ask(run),
            None => self.load(true),
        }
    }

    /// Asks the server for the list.
    fn ask(&self, run: u64) {
        let since = self.shell.core.heart_moment();
        let Some(source) = self.shell.source.clone() else {
            self.loaded(run, since, Err(MusicError::NotSignedIn));
            return;
        };
        let me = self.clone();
        let target = self.shell.target.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let result = fetch(&*source, &target).await;
                me.loaded(run, since, result);
            }));
    }

    /// `since`: when the request left ([`MusicCore::heart_moment`]).
    fn loaded(&self, run: u64, since: u64, result: Result<Fetched, MusicError>) {
        if let Some(source) = &self.shell.source {
            self.shell.core.login_seen(source, result.as_ref().err());
        }
        // A playlist on the device follows what the server just said.
        let read = match (&result, &self.shell.target, &self.shell.source) {
            (
                Ok(Fetched {
                    playlist: Some(playlist),
                    tracks,
                    ..
                }),
                TrackListTarget::Playlist { id },
                Some(source),
            ) => Some(DownloadRequest::PlaylistRead {
                account: source.account(),
                playlist: Playlist {
                    id: id.clone(),
                    ..playlist.clone()
                },
                tracks: tracks.clone(),
            }),
            (Ok(Fetched { tracks, .. }), TrackListTarget::Favourites, Some(source)) => {
                Some(DownloadRequest::PlaylistRead {
                    account: source.account(),
                    playlist: favourites_playlist(&self.shell.translator),
                    tracks: tracks.clone(),
                })
            }
            _ => None,
        };
        let again = {
            let mut live = self.live();
            if live.run != run {
                return;
            }
            live.loading = false;
            if live.edit_run != live.asked_edit && matches!(live.data, Data::Loaded { .. }) {
                // An edit was made meanwhile and the answer may not know it: another one is asked for.
                drop(live);
                self.network_back();
                return;
            }
            let again = live.asked.again && result.is_err();
            match result {
                Ok(Fetched {
                    mut playlist,
                    mut tracks,
                    entry_ids,
                }) => {
                    live.asked.keep_hearts(&mut tracks);
                    self.shell.core.heart_overlay(&mut tracks);
                    if let Some(p) = &mut playlist {
                        self.shell
                            .core
                            .hearts_since(since)
                            .onto_playlists(std::slice::from_mut(p));
                    }
                    if let (
                        Data::Loaded {
                            playlist: Some(shown),
                            ..
                        },
                        Some(fresh),
                    ) = (&live.data, &mut playlist)
                    {
                        fresh.favourite = live.asked.own_heart(
                            shown.favourite,
                            fresh.favourite,
                            live.playlist_heart_in_flight,
                        );
                    }
                    live.from_device = false;
                    live.unreached = None;
                    live.data = Data::Loaded {
                        playlist,
                        tracks,
                        entry_ids,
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
        if let Some(read) = read {
            self.shell.core.request_download(read);
        }
    }

    // ---- downloads

    /// The whole list, with the tracks the page has. Only a playlist of the server and the
    /// favourites can be downloaded as a whole (see `TrackListHead::download`).
    fn download(&self) {
        if let Some(tracks) = self.single_songs() {
            let downloads = self.shell.core.downloads();
            let tracks: Vec<Track> = tracks
                .into_iter()
                .filter(|t| downloads.song(&t.id) != DownloadState::Loaded)
                .collect();
            if !tracks.is_empty() {
                let request = DownloadRequest::Songs { tracks };
                self.shell.core.request_download(request);
            }
            return;
        }
        if download_key(&self.shell.target).is_none() {
            return;
        }
        let request = {
            let live = self.live();
            let Data::Loaded {
                playlist, tracks, ..
            } = &live.data
            else {
                return;
            };
            DownloadRequest::Collection {
                reference: self.collection(playlist.as_ref()),
                tracks: tracks.clone(),
            }
        };
        self.shell.core.request_download(request);
    }

    /// The songs of a list the server does not keep (Top-Songs): they load each on its own.
    fn single_songs(&self) -> Option<Vec<Track>> {
        if !matches!(self.shell.target, TrackListTarget::ArtistTop { .. }) {
            return None;
        }
        match &self.live().data {
            Data::Loaded { tracks, .. } => Some(tracks.clone()),
            _ => None,
        }
    }

    fn remove_download(&self) {
        let request = if let Some(tracks) = self.single_songs() {
            DownloadRequest::RemoveSongs {
                ids: tracks.into_iter().map(|t| t.id).collect(),
            }
        } else if let Some(key) = download_key(&self.shell.target) {
            DownloadRequest::RemoveCollection { key }
        } else {
            return;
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
        request_song_download(&self.shell.core, track, on);
    }

    // ---- playing

    fn collection(&self, playlist: Option<&Playlist>) -> CollectionRef {
        let tr = &self.shell.translator;
        match (&self.shell.target, playlist) {
            (TrackListTarget::Playlist { .. }, Some(p)) => CollectionRef::from_playlist(p, None),
            (TrackListTarget::Playlist { id }, None) => {
                CollectionRef::new(CollectionKind::Playlist, id.clone(), "")
            }
            (TrackListTarget::Favourites, _) => CollectionRef::new(
                CollectionKind::Playlist,
                FAVOURITES_ID,
                tr.t("Lieblingssongs"),
            ),
            (
                TrackListTarget::Mix {
                    target: MixSuggestionTarget::Artist { id, name },
                },
                _,
            ) => CollectionRef::new(CollectionKind::Artist, id.clone(), name.clone()),
            (
                TrackListTarget::Mix {
                    target: MixSuggestionTarget::Genre(name),
                },
                _,
            ) => CollectionRef::new(
                CollectionKind::Playlist,
                format!("mix:g:{}", name.to_lowercase()),
                name.clone(),
            ),
            (TrackListTarget::ArtistTop { id, name }, _) => {
                CollectionRef::new(CollectionKind::Artist, id.clone(), name.clone())
            }
        }
    }

    fn play(&self, start: usize, shuffle: bool) {
        let request = {
            let live = self.live();
            let Data::Loaded {
                playlist, tracks, ..
            } = &live.data
            else {
                return;
            };
            if tracks.is_empty() || start >= tracks.len() {
                return;
            }
            PlayRequest {
                collection: self.collection(playlist.as_ref()),
                tracks: tracks.clone(),
                start,
                shuffle,
            }
        };
        if matches!(self.shell.target, TrackListTarget::Playlist { .. })
            && let Some(store) = self.shell.core.active_store()
        {
            store.remember_recent(request.collection.clone(), (self.shell.now)());
        }
        self.live().notice = None;
        self.rebuild();
        self.shell.sink.play(request);
    }

    /// One song of the list joins the running queue.
    fn enqueue(&self, index: usize, next: bool) {
        let live = self.live();
        let Data::Loaded { tracks, .. } = &live.data else {
            return;
        };
        enqueue_at(&*self.shell.sink, tracks, index, next);
    }

    /// The whole list joins the running queue.
    fn enqueue_all(&self, next: bool) {
        let tracks = {
            let live = self.live();
            let Data::Loaded { tracks, .. } = &live.data else {
                return;
            };
            tracks.clone()
        };
        if !tracks.is_empty() {
            self.shell.sink.enqueue(tracks, next);
        }
    }

    fn song_mix(&self, index: usize) {
        let track = {
            let live = self.live();
            let Data::Loaded { tracks, .. } = &live.data else {
                return;
            };
            track_at(tracks, index)
        };
        self.live().edit_notice = None;
        self.rebuild();
        let me = self.clone();
        start_song_mix(
            &self.shell.core,
            self.shell.source.clone(),
            Arc::clone(&self.shell.sink),
            &self.shell.translator,
            track,
            move |notice| {
                me.live().edit_notice = Some(notice);
                me.rebuild();
            },
        );
    }

    // ---- hearts

    fn toggle_song(&self, index: usize) {
        let Some(source) = self.shell.source.clone() else {
            return;
        };
        let (id, on) = {
            let live = self.live();
            let Data::Loaded { tracks, .. } = &live.data else {
                return;
            };
            let Some(track) = tracks.get(index) else {
                return;
            };
            (track.id.clone(), !track.favourite)
        };
        self.live().notice = None;
        let me = self.clone();
        // The core announces to every screen, this one included, and flips back on a refusal.
        self.shell
            .core
            .toggle_track_heart(source, &id, on, move |error| {
                me.live().notice = Some(error);
                me.rebuild();
            });
    }

    fn toggle_playlist(&self) {
        let Some(source) = self.shell.source.clone() else {
            return;
        };
        let (target, on) = {
            let mut live = self.live();
            // The copy on the device does not know the heart.
            if live.playlist_heart_in_flight || live.from_device {
                return;
            }
            let Data::Loaded {
                playlist: Some(playlist),
                ..
            } = &mut live.data
            else {
                return;
            };
            if !source.capabilities().playlist_favourites {
                return;
            }
            let on = !playlist.favourite;
            let target = FavouriteTarget::Playlist(playlist.id.clone());
            if !self.shell.core.begin_collection_heart(&target, on) {
                return;
            }
            playlist.favourite = on;
            live.playlist_heart_in_flight = true;
            live.notice = None;
            (target, on)
        };
        self.rebuild();
        let me = self.clone();
        self.shell
            .core
            .set_heart_remote(source, target, on, move |result| {
                {
                    let mut live = me.live();
                    live.playlist_heart_in_flight = false;
                    if let Err(error) = result {
                        if let Data::Loaded {
                            playlist: Some(playlist),
                            ..
                        } = &mut live.data
                        {
                            playlist.favourite = !on;
                        }
                        live.notice = Some(error);
                    }
                }
                me.rebuild();
            });
    }

    // ---- editing the playlist

    /// **One edit of the playlist page**, optimistic. `edit` goes `Idle` -> `Saving` here and
    /// moves on in `finish_edit` (or is refused here); no other place changes it. While one is
    /// saving, the next is shown at once and waits for its turn.
    fn edit(&self, edit: PageEdit) {
        let tr = &self.shell.translator;
        let Some(source) = self.shell.source.clone() else {
            return;
        };
        let first = {
            let mut guard = self.live();
            let live = &mut *guard;
            if !matches!(self.shell.target, TrackListTarget::Playlist { .. }) {
                // Lieblingssongs, mixes and Top-Songs are no playlists of the server.
                live.edit_notice = Some(tr.t("Lieblingssongs lassen sich hier nicht ändern."));
                drop(guard);
                self.rebuild();
                return;
            }
            let Data::Loaded {
                playlist: Some(playlist),
                ..
            } = &live.data
            else {
                return;
            };
            let saving = live.edit == EditState::Saving;
            let refusal = if !editable(&*source, playlist) {
                Some((tr.t("Dieses Konto darf das nicht."), live.edit))
            } else if saving && (live.deleting || matches!(edit, PageEdit::Delete)) {
                Some((busy_text(tr), EditState::Saving))
            } else if !live.online || live.from_device {
                // The copy on the device has no places the server could change. An edit on its way
                // still ends in `finish_edit`.
                let state = if saving {
                    EditState::Saving
                } else {
                    EditState::Offline
                };
                Some((offline_text(tr), state))
            } else {
                None
            };
            if let Some((text, state)) = refusal {
                live.edit_notice = Some(text);
                live.edit = state;
                drop(guard);
                self.rebuild();
                return;
            }
            let Some(step) = apply(live, source.kind(), edit) else {
                return;
            };
            live.notice = None;
            live.edit_notice = None;
            if saving {
                live.waiting.push_back(step);
                None
            } else {
                live.edit = EditState::Saving;
                live.deleting = matches!(step.edit, PageEdit::Delete);
                live.edit_run += 1;
                Some((step, live.edit_run))
            }
        };
        self.rebuild();
        if let Some((step, run)) = first {
            self.save(source, step, run);
        }
    }

    /// Sends an edit the page already shows.
    fn save(&self, source: Arc<dyn MusicSource>, step: Step, run: u64) {
        let me = self.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let Step { edit, before, undo } = step;
                let id = before.playlist.id.clone();
                let (result, adopt) = match &edit {
                    PageEdit::Rename(name) => (
                        source.rename_playlist(&id, name.trim()).await,
                        Adopt::Nothing,
                    ),
                    PageEdit::Delete => {
                        let result = source.delete_playlist(&id).await;
                        if result.is_ok() {
                            drop_download(&me.shell.core, &*source, &id);
                        }
                        (result, Adopt::Nothing)
                    }
                    PageEdit::Remove(index) => (
                        source.remove_from_playlist(&id, &[*index], &before).await,
                        Adopt::Nothing,
                    ),
                    PageEdit::Move(from, to) => (
                        source.move_in_playlist(&id, *from, *to, &before).await,
                        Adopt::Nothing,
                    ),
                    PageEdit::Restore(index, track) => {
                        restore_on_server(&*source, &id, *index, track).await
                    }
                };
                me.finish_edit(source, run, &edit, undo, result, adopt);
            }));
    }

    /// The server answered: the next waiting edit leaves, or `Saving` -> `Idle` / `Deleted`; or
    /// the change and all behind it are taken back and `Saving` -> `Failed` / `Offline`, the words
    /// in the notice.
    fn finish_edit(
        &self,
        source: Arc<dyn MusicSource>,
        run: u64,
        edit: &PageEdit,
        undo: Undo,
        result: Result<(), MusicError>,
        adopt: Adopt,
    ) {
        let kind = source.kind();
        let ok = result.is_ok();
        let mut reload = false;
        let next;
        {
            let mut guard = self.live();
            let live = &mut *guard;
            if live.edit_run != run {
                return;
            }
            live.deleting = false;
            // What waits is taken back when the edit before it failed, or for a moment while the
            // page takes the server's list. Afterwards the page shows this edit as the last one.
            let mut again = Vec::new();
            if !ok || matches!(adopt, Adopt::Detail(_)) {
                while let Some(step) = live.waiting.pop_back() {
                    take_back(live, kind, step.undo);
                    again.push(step.edit);
                }
            }
            let mut failed = None;
            match result {
                Ok(()) => {
                    live.edit = if matches!(edit, PageEdit::Delete) {
                        EditState::Deleted
                    } else {
                        EditState::Idle
                    };
                    if let Adopt::Detail(detail) = adopt {
                        let expected = shown_ids(live);
                        self.adopt(live, *detail, Some(kind));
                        if again.is_empty() || shown_ids(live) == expected {
                            for edit in again.into_iter().rev() {
                                if let Some(step) = apply(live, kind, edit) {
                                    live.waiting.push_back(step);
                                }
                            }
                        } else {
                            // The places of the waiting edits name other songs now.
                            failed = Some(MusicError::playlist_changed());
                        }
                    }
                }
                Err(error) => {
                    // Someone else changed the playlist: nothing was written, the page reads it.
                    let adopt = if error.is_playlist_changed() {
                        Adopt::Reload
                    } else {
                        adopt
                    };
                    match adopt {
                        Adopt::Detail(detail) => self.adopt(live, *detail, Some(kind)),
                        Adopt::Reload => {
                            if let Undo::Insert(_, track, _) = &undo {
                                // Still on the server: there is nothing to undo.
                                forget_removed(&mut live.removed, &track.id);
                            }
                            live.data = Data::Loading;
                            live.loading = false;
                            reload = true;
                        }
                        Adopt::Nothing => take_back(live, kind, undo),
                    }
                    failed = Some(error);
                }
            }
            if let Some(error) = failed {
                let (state, text) = failure_of(&self.shell.translator, &error);
                live.edit = state;
                live.edit_notice = Some(text);
            }
            next = live.waiting.pop_front().map(|step| {
                live.edit = EditState::Saving;
                live.edit_run += 1;
                (step, live.edit_run)
            });
        }
        self.rebuild();
        if reload {
            self.load(false);
        }
        if ok {
            self.shell.core.announce_playlists();
        }
        if let Some((step, run)) = next {
            self.save(source, step, run);
        }
        // The network came back while the server worked on the edit.
        self.catch_up();
    }

    /// The page takes the playlist as the server holds it.
    fn adopt(&self, live: &mut Live, detail: PlaylistDetail, kind: Option<SourceKind>) {
        let PlaylistDetail {
            playlist: fresh,
            mut tracks,
            mut entry_ids,
        } = detail;
        self.shell.core.heart_overlay(&mut tracks);
        if let Some(kind) = kind {
            renumber(kind, &mut entry_ids);
        }
        if let Data::Loaded {
            playlist: Some(playlist),
            tracks: shown,
            entry_ids: shown_ids,
        } = &mut live.data
        {
            playlist.track_count = fresh.track_count.or(Some(count_of(tracks.len())));
            *shown = tracks;
            *shown_ids = entry_ids;
        }
    }

    /// **Undo of a removal**: the song goes back to `index`.
    fn restore(&self, index: usize, track_id: &str) {
        let track = self
            .live()
            .removed
            .iter()
            .rev()
            .find(|t| t.id == track_id)
            .cloned();
        if let Some(track) = track {
            self.edit(PageEdit::Restore(index, Box::new(track)));
        }
    }

    // ---- view

    fn rebuild(&self) {
        let live = self.live();
        let view = build_view(&self.shell, &live);
        self.shell.cell.put(view);
    }
}

/// The server side of [`TrackListIntent::RestoreSong`]: append, read, move from the end to `index`.
/// Returns what the page takes over: the playlist as the server holds it after the last step that
/// worked.
async fn restore_on_server(
    source: &dyn MusicSource,
    id: &str,
    index: usize,
    track: &Track,
) -> (Result<(), MusicError>, Adopt) {
    if let Err(error) = source
        .append_to_playlist(id, std::slice::from_ref(track))
        .await
    {
        return (Err(error), Adopt::Nothing);
    }
    // Jellyfin names the new entry only now.
    let fresh = match source.playlist(id).await {
        Ok(fresh) => fresh,
        Err(error) => return (Err(error), Adopt::Reload),
    };
    let last = fresh.tracks.len().saturating_sub(1);
    let at_the_end = fresh.tracks.last().is_some_and(|t| t.id == track.id);
    if !at_the_end || index >= last {
        return (Ok(()), Adopt::Detail(Box::new(fresh)));
    }
    match source.move_in_playlist(id, last, index, &fresh).await {
        Ok(()) => {
            let moved = PlaylistDetail {
                tracks: playlist_order::moved(&fresh.tracks, last, index),
                entry_ids: playlist_order::moved(&fresh.entry_ids, last, index),
                playlist: fresh.playlist,
            };
            (Ok(()), Adopt::Detail(Box::new(moved)))
        }
        // The song is in, at the end: that is where the server has it.
        Err(error) => (Err(error), Adopt::Detail(Box::new(fresh))),
    }
}

fn count_of(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

struct Fetched {
    playlist: Option<Playlist>,
    tracks: Vec<Track>,
    entry_ids: Vec<PlaylistEntryId>,
}

async fn fetch(source: &dyn MusicSource, target: &TrackListTarget) -> Result<Fetched, MusicError> {
    let plain = |tracks| Fetched {
        playlist: None,
        tracks,
        entry_ids: Vec::new(),
    };
    match target {
        TrackListTarget::Playlist { id } => {
            let detail = source.playlist(id).await?;
            Ok(Fetched {
                playlist: Some(detail.playlist),
                tracks: detail.tracks,
                entry_ids: detail.entry_ids,
            })
        }
        TrackListTarget::Favourites => Ok(plain(source.favourite_tracks().await?)),
        TrackListTarget::ArtistTop { id, name } => {
            let artist = Artist::new(id.clone(), name.clone());
            Ok(plain(source.top_tracks(&artist, ARTIST_TOP_ALL).await?))
        }
        TrackListTarget::Mix { target } => {
            let songs = match target {
                MixSuggestionTarget::Artist { id, name } => {
                    swiftly_music::artist_mix::artist_mix(source, id, name, MIX_SONGS).await?
                }
                MixSuggestionTarget::Genre(name) => {
                    swiftly_music::genre_mix::genre_mix(source, name, MIX_SONGS).await?
                }
            };
            Ok(plain(songs))
        }
    }
}

fn build_view<T: HttpTransport + 'static>(shell: &Shell<T>, live: &Live) -> TrackListView {
    let tr = &shell.translator;
    let screen = match &live.data {
        Data::Loading => TrackListScreen::Loading,
        Data::Failed(error) => TrackListScreen::Error {
            message: music_error_text(tr, error),
            retry_label: tr.t("Erneut versuchen"),
        },
        Data::Loaded {
            playlist, tracks, ..
        } => {
            let downloads = shell.core.downloads();
            let head = head_of(
                shell,
                playlist.as_ref(),
                tracks,
                &downloads,
                live.from_device,
            );
            match (&shell.source, tracks.is_empty()) {
                (_, true) | (None, _) => TrackListScreen::Empty {
                    head,
                    title: tr.t("Hier ist noch nichts"),
                },
                (Some(source), false) => TrackListScreen::Loaded {
                    head,
                    rows: song_rows(
                        &**source,
                        &shell.locale,
                        tracks,
                        live.playing.as_deref(),
                        &downloads,
                    ),
                },
            }
        }
    };
    TrackListView {
        screen,
        notice: live
            .edit_notice
            .clone()
            .or_else(|| live.notice.as_ref().map(|e| music_error_text(tr, e))),
        play_label: tr.t("Abspielen (Musik)"),
        shuffle_label: tr.t("Zufall"),
        edit: live.edit,
        controls: controls_for(shell, live),
        download_label: tr.t("Laden"),
        remove_download_label: tr.t("Download entfernen"),
        outage: outage_text(tr, live.unreached.as_ref().filter(|_| live.from_device)),
    }
}

/// The edit controls: only on a loaded playlist of the user's own.
fn controls_for<T: HttpTransport + 'static>(shell: &Shell<T>, live: &Live) -> Option<EditControls> {
    let (
        Data::Loaded {
            playlist: Some(playlist),
            ..
        },
        Some(source),
        false,
    ) = (&live.data, &shell.source, live.from_device)
    else {
        return None;
    };
    (matches!(shell.target, TrackListTarget::Playlist { .. }) && editable(&**source, playlist))
        .then(|| controls_of(&shell.translator, &playlist.name))
}

/// The key a list is downloaded under; `None` for what cannot be downloaded as a whole.
fn download_key(target: &TrackListTarget) -> Option<String> {
    match target {
        TrackListTarget::Playlist { id } => {
            Some(CollectionRef::new(CollectionKind::Playlist, id.clone(), "").key())
        }
        TrackListTarget::Favourites => Some(FAVOURITES_KEY.to_owned()),
        TrackListTarget::Mix { .. } | TrackListTarget::ArtistTop { .. } => None,
    }
}

/// The favourite songs as the downloads name them. No song count: the server states none, so an
/// empty answer never empties the copy on the device.
pub(crate) fn favourites_playlist(tr: &Translator) -> Playlist {
    Playlist::new(FAVOURITES_ID, tr.t("Lieblingssongs"))
}

fn head_of<T: HttpTransport + 'static>(
    shell: &Shell<T>,
    playlist: Option<&Playlist>,
    tracks: &[Track],
    downloads: &swiftly_music::offline::DownloadSnapshot,
    from_device: bool,
) -> TrackListHead {
    let tr = &shell.translator;
    let source = shell.source.as_deref();
    let (kind, title, caption) = match &shell.target {
        TrackListTarget::Playlist { .. } => (
            TrackListKind::Playlist,
            playlist.map(|p| p.name.clone()).unwrap_or_default(),
            None,
        ),
        TrackListTarget::Favourites => (TrackListKind::Favourites, tr.t("Lieblingssongs"), None),
        TrackListTarget::ArtistTop { name, .. } => (
            TrackListKind::ArtistTop,
            name.clone(),
            Some(tr.t("Top-Songs")),
        ),
        TrackListTarget::Mix {
            target: MixSuggestionTarget::Artist { name, .. },
        } => (
            TrackListKind::ArtistMix,
            name.clone(),
            Some(tr.t("Künstler-Mix")),
        ),
        TrackListTarget::Mix {
            target: MixSuggestionTarget::Genre(name),
        } => (
            TrackListKind::GenreMix,
            name.clone(),
            Some(tr.t("Genre-Mix")),
        ),
    };
    let cover = playlist
        .and_then(|p| p.image.as_ref())
        .and_then(|i| source.map(|s| ImageUrls::of(s, i)));
    let mosaic = match (kind, source) {
        (TrackListKind::Favourites, _) | (_, None) => Vec::new(),
        (TrackListKind::ArtistTop, Some(s)) => mosaic_of(s, tracks),
        (_, Some(s)) if cover.is_none() => mosaic_of(s, tracks),
        _ => Vec::new(),
    };
    // Lieblingssongs have no cover: their wash is the app's own colour, seeded in the core.
    let tint = if kind == TrackListKind::Favourites {
        Some(FAVOURITES_TINT_KEY.to_owned())
    } else {
        playlist
            .and_then(|p| p.image.as_ref())
            .or_else(|| tracks.iter().find_map(|t| t.image.as_ref()))
            .and_then(|i| source.and_then(|s| tint_key(s, i)))
    };
    TrackListHead {
        kind,
        title,
        caption,
        facts: facts_of(
            tr,
            tracks,
            playlist
                .and_then(|p| p.track_count)
                .filter(|_| tracks.is_empty())
                .map(|n| n as usize),
        ),
        cover,
        mosaic,
        tint_key: tint,
        favourite: playlist
            .filter(|_| !from_device)
            .filter(|_| source.is_some_and(|s| s.capabilities().playlist_favourites))
            .map(|p| p.favourite),
        download: head_download(&shell.target, tracks, downloads),
    }
}

/// Where the download of the whole list stands; `None` for what cannot be downloaded as a whole.
fn head_download(
    target: &TrackListTarget,
    tracks: &[Track],
    downloads: &swiftly_music::offline::DownloadSnapshot,
) -> Option<DownloadState> {
    match target {
        TrackListTarget::ArtistTop { .. } => songs_download(tracks, downloads),
        target => download_key(target).map(|key| downloads.collection(&key)),
    }
}

/// One state for songs that load each on its own: like a collection's, songs on the device out of
/// all while one is on its way. `None` for no songs.
fn songs_download(
    tracks: &[Track],
    downloads: &swiftly_music::offline::DownloadSnapshot,
) -> Option<DownloadState> {
    let states: Vec<DownloadState> = tracks.iter().map(|t| downloads.song(&t.id)).collect();
    let count = |wanted: DownloadState| states.iter().filter(|s| **s == wanted).count();
    let loaded = count(DownloadState::Loaded);
    Some(if states.is_empty() {
        return None;
    } else if loaded == states.len() {
        DownloadState::Loaded
    } else if states
        .iter()
        .any(|s| matches!(s, DownloadState::Loading { .. }))
    {
        DownloadState::Loading {
            done: u64::from(count_of(loaded)),
            total: u64::from(count_of(states.len())),
        }
    } else if count(DownloadState::Waiting) > 0 {
        DownloadState::Waiting
    } else if count(DownloadState::Failed) > 0 {
        DownloadState::Failed
    } else {
        DownloadState::NotLoaded
    })
}
