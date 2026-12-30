//! The page view models of the rest of the app as objects: playlist and mix (one engine), artist,
//! genre, library, search and the "Alle" list of a start rail. Their records are shaped here with
//! `#[uniffi::remote]` (a mismatch does not compile); only the rail list is mirrored, because it
//! carries start tiles.

use std::sync::Arc;

use swiftly_music::library::SearchKind;
use swiftly_music::library_order::LibrarySort;
use swiftly_music::start_rules::MixSuggestionTarget;
use swiftly_music_vm as vm;
pub use swiftly_music_vm::{
    AddSubject, AlbumCard, ArtistHead, ArtistIntent, ArtistScreen, ArtistView, CapsuleChip,
    CollectionAction, CollectionIntent, CollectionView, DeviceApprovalIntent, DeviceApprovalStep,
    DeviceApprovalView, DownloadedIntent, DownloadedScreen, DownloadedView, EditControls,
    EditState, EntityKind, EntityRow, GenreHead, GenreIntent, GenreScreen, GenreTile, GenreView,
    LibraryCapsule, LibraryChoice, LibraryIntent, LibraryScreen, LibraryView, ListEnd,
    MissingRelease, OutsideItem, OutsideKind, PickerRow, PinnedKind, PinnedView,
    PlaylistEditIntent, PlaylistEditScreen, PlaylistEditView, RailListIntent, RequestPhase,
    ResultsView, SearchChip, SearchIntent, SearchScreen, SearchView, SongRow, SortChoice,
    TopResult, TrackListHead, TrackListIntent, TrackListKind, TrackListScreen, TrackListTarget,
    TrackListView,
};

use crate::error::CoreError;
use crate::records::{
    AlbumKind, ArtistRef, Change, CollectionRef, CoverTint, DownloadState, ImageUrls, Tile,
    tile_list,
};
use crate::transport::CoreTransport;

/// The end of a paged list: what the shared list-end footer draws.
#[uniffi::remote(Enum)]
pub enum ListEnd {
    Complete,
    More,
    Loading,
    Failed {
        message: String,
        retry_label: String,
    },
}

#[uniffi::remote(Enum)]
pub enum EntityKind {
    Playlist,
    Album,
    Artist,
    Song,
}

#[uniffi::remote(Record)]
pub struct SongRow {
    pub id: String,
    pub row_key: String,
    pub index: u32,
    pub title: String,
    pub line: Option<String>,
    pub duration: Option<String>,
    pub images: Option<ImageUrls>,
    pub tint_key: Option<String>,
    pub playing: bool,
    pub favourite: bool,
    pub album_id: Option<String>,
    pub artist_id: Option<String>,
    pub download: DownloadState,
    pub artists: Vec<ArtistRef>,
    #[uniffi(default = None)]
    pub album: Option<String>,
}

#[uniffi::remote(Record)]
pub struct AlbumCard {
    pub id: String,
    pub row_key: String,
    pub title: String,
    pub line: Option<String>,
    pub images: Option<ImageUrls>,
    pub tint_key: Option<String>,
    pub kind: Option<AlbumKind>,
    pub track_count: Option<u32>,
    pub image_auth: Option<String>,
    #[uniffi(default = None)]
    pub artist_id: Option<String>,
    #[uniffi(default = None)]
    pub favourite: Option<bool>,
}

#[uniffi::remote(Record)]
pub struct EntityRow {
    pub key: String,
    pub kind: EntityKind,
    pub id: String,
    pub title: String,
    pub line: Option<String>,
    pub images: Option<ImageUrls>,
    pub tint_key: Option<String>,
    pub favourite: bool,
    pub track_count: Option<u32>,
    pub album_id: Option<String>,
    pub artist_id: Option<String>,
    pub downloaded: bool,
    pub artists: Vec<ArtistRef>,
    pub download: DownloadState,
    pub playing: bool,
    #[uniffi(default = None)]
    pub duration_secs: Option<f64>,
    #[uniffi(default = None)]
    pub duration: Option<String>,
    #[uniffi(default = None)]
    pub album: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum TrackListKind {
    Playlist,
    Favourites,
    ArtistMix,
    GenreMix,
    ArtistTop,
}

#[uniffi::remote(Enum)]
pub enum TrackListTarget {
    Playlist { id: String },
    Favourites,
    Mix { target: MixSuggestionTarget },
    ArtistTop { id: String, name: String },
}

#[uniffi::remote(Record)]
pub struct TrackListHead {
    pub kind: TrackListKind,
    pub title: String,
    pub caption: Option<String>,
    pub facts: String,
    pub cover: Option<ImageUrls>,
    pub mosaic: Vec<ImageUrls>,
    pub tint_key: Option<String>,
    pub favourite: Option<bool>,
    pub download: Option<DownloadState>,
}

#[uniffi::remote(Enum)]
pub enum TrackListScreen {
    Loading,
    Loaded {
        head: TrackListHead,
        rows: Vec<SongRow>,
    },
    Empty {
        head: TrackListHead,
        title: String,
    },
    Error {
        message: String,
        retry_label: String,
    },
}

#[uniffi::remote(Record)]
pub struct TrackListView {
    pub screen: TrackListScreen,
    pub notice: Option<String>,
    pub play_label: String,
    pub shuffle_label: String,
    pub edit: EditState,
    pub controls: Option<EditControls>,
    pub download_label: String,
    pub remove_download_label: String,
    #[uniffi(default = None)]
    pub outage: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum EditState {
    Idle,
    Saving,
    Offline,
    Failed,
    Deleted,
}

#[uniffi::remote(Record)]
pub struct EditControls {
    pub name: String,
    pub rename_title: String,
    pub rename_button: String,
    pub delete_label: String,
    pub delete_title: String,
    pub delete_message: String,
    pub remove_label: String,
    pub add_label: String,
}

#[uniffi::remote(Enum)]
pub enum AddSubject {
    Songs { ids: Vec<String> },
    Album { id: String },
    Playlist { id: String },
}

#[uniffi::remote(Record)]
pub struct PickerRow {
    pub id: String,
    pub name: String,
    pub line: Option<String>,
    pub cover: Option<ImageUrls>,
}

#[uniffi::remote(Enum)]
pub enum PlaylistEditScreen {
    Closed,
    Loading,
    Picker {
        title: String,
        new_label: String,
        rows: Vec<PickerRow>,
    },
    AlreadyIn {
        playlist_id: String,
        title: String,
        message: String,
        add_label: String,
    },
    ConfirmDelete {
        playlist_id: String,
        title: String,
        message: String,
        action_label: String,
    },
    Saving,
    Done {
        message: String,
    },
    Offline {
        message: String,
    },
    Failed {
        message: String,
    },
}

#[uniffi::remote(Record)]
pub struct PlaylistEditView {
    pub screen: PlaylistEditScreen,
}

#[uniffi::remote(Enum)]
pub enum PlaylistEditIntent {
    OpenAdd { subject: AddSubject },
    Create { name: String },
    AddTo { playlist_id: String },
    AddAnyway { playlist_id: String },
    Rename { playlist_id: String, name: String },
    AskDelete { playlist_id: String, name: String },
    ConfirmDelete,
    Close,
    SetOnline { online: bool },
}

#[uniffi::remote(Enum)]
pub enum TrackListIntent {
    Load,
    Retry,
    PlayAll,
    Shuffle,
    PlayFrom { index: u32 },
    PlayNext { index: u32 },
    AddToQueue { index: u32 },
    PlayAllNext,
    AddAllToQueue,
    SongMix { index: u32 },
    ToggleSongHeart { index: u32 },
    TogglePlaylistHeart,
    Download,
    RemoveDownload,
    DownloadSong { index: u32 },
    RemoveSongDownload { index: u32 },
    RenamePlaylist { name: String },
    DeletePlaylist,
    RemoveSong { index: u32 },
    RestoreSong { index: u32, track_id: String },
    MoveSong { from: u32, to: u32 },
    SetOnline { online: bool },
    DismissNotice,
    SetPlaying { track_id: Option<String> },
}

#[uniffi::remote(Record)]
pub struct MissingRelease {
    pub key: String,
    pub title: String,
    pub year: Option<i32>,
    pub kind: Option<AlbumKind>,
    pub image_url: Option<String>,
    pub artist: String,
    pub image_auth: Option<String>,
    pub phase: RequestPhase,
}

#[uniffi::remote(Enum)]
pub enum RequestPhase {
    Idle,
    Sending,
    Requested,
    Failed,
}

#[uniffi::remote(Record)]
pub struct ArtistHead {
    pub name: String,
    pub hero: Option<ImageUrls>,
    pub photo: Option<ImageUrls>,
    pub tint_key: Option<String>,
    pub facts: String,
    pub genres: Vec<String>,
    pub favourite: Option<bool>,
    pub about: Option<String>,
    pub image_auth: Option<String>,
    pub credit: Option<String>,
    pub credit_url: Option<String>,
    pub stand_in: Option<ImageUrls>,
    pub stand_in_tint_key: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum ArtistScreen {
    Loading,
    Loaded {
        head: ArtistHead,
        top_songs: Vec<SongRow>,
        albums: Vec<AlbumCard>,
        singles: Vec<AlbumCard>,
        missing: Vec<MissingRelease>,
        similar: Vec<EntityRow>,
        appears_on: Vec<AlbumCard>,
    },
    Error {
        message: String,
        retry_label: String,
    },
}

#[uniffi::remote(Record)]
pub struct ArtistView {
    pub screen: ArtistScreen,
    pub notice: Option<String>,
    pub play_label: String,
    pub shuffle_label: String,
    pub top_songs_title: String,
    pub albums_title: String,
    pub singles_title: String,
    pub about_title: String,
    pub similar_title: String,
    pub appears_title: String,
    pub missing_title: String,
    pub get_all_label: String,
    #[uniffi(default = None)]
    pub outage: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum ArtistIntent {
    Load,
    Retry,
    PlayTop,
    Shuffle,
    PlayFrom { index: u32 },
    SongPlayNext { index: u32 },
    SongAddToQueue { index: u32 },
    SongMix { index: u32 },
    DownloadSong { index: u32 },
    RemoveSongDownload { index: u32 },
    ToggleSongHeart { index: u32 },
    ToggleArtistHeart,
    GetAllMissing,
    RequestMissing { key: String },
    DismissNotice,
    SetPlaying { track_id: Option<String> },
}

#[uniffi::remote(Record)]
pub struct GenreHead {
    pub name: String,
    pub facts: String,
    pub image: Option<ImageUrls>,
    pub tint_key: Option<String>,
    pub mix_label: String,
}

#[uniffi::remote(Enum)]
pub enum GenreScreen {
    Loading,
    Loaded {
        head: GenreHead,
        albums: Vec<AlbumCard>,
        end: ListEnd,
    },
    Empty {
        head: GenreHead,
        title: String,
    },
    Error {
        message: String,
        retry_label: String,
    },
}

#[uniffi::remote(Record)]
pub struct GenreView {
    pub screen: GenreScreen,
    pub notice: Option<String>,
    pub albums_title: String,
    #[uniffi(default = None)]
    pub outage: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum GenreIntent {
    Load,
    Retry,
    LoadMore,
    RetryMore,
    PlayMix,
    DismissNotice,
}

#[uniffi::remote(Enum)]
pub enum LibrarySort {
    Recent,
    RecentlyPlayed,
    RecentlyAdded,
    Name,
    Artist,
    Year,
}

#[uniffi::remote(Enum)]
pub enum LibraryCapsule {
    Playlists,
    Albums,
    Artists,
    Songs,
}

#[uniffi::remote(Record)]
pub struct CapsuleChip {
    pub capsule: LibraryCapsule,
    pub label: String,
    pub selected: bool,
}

#[uniffi::remote(Record)]
pub struct SortChoice {
    pub sort: LibrarySort,
    pub label: String,
    pub selected: bool,
}

#[uniffi::remote(Enum)]
pub enum PinnedKind {
    Favourites,
    Downloaded,
}

#[uniffi::remote(Record)]
pub struct PinnedView {
    pub kind: PinnedKind,
    pub title: String,
    pub line: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum LibraryScreen {
    Loading,
    Loaded {
        rows: Vec<EntityRow>,
        end: ListEnd,
        refreshing: bool,
    },
    Empty {
        title: String,
    },
    Offline {
        title: String,
        retry_label: String,
    },
    Failed {
        message: String,
        retry_label: String,
    },
}

#[uniffi::remote(Record)]
pub struct LibraryChoice {
    pub id: Option<String>,
    pub name: String,
    pub selected: bool,
}

#[uniffi::remote(Record)]
pub struct LibraryView {
    pub capsules: Vec<CapsuleChip>,
    pub selected: Option<LibraryCapsule>,
    pub sort: LibrarySort,
    pub sort_label: String,
    pub sort_choices: Vec<SortChoice>,
    pub pinned: Vec<PinnedView>,
    pub device_only: bool,
    pub note: Option<String>,
    pub count: Option<u32>,
    pub screen: LibraryScreen,
    pub libraries: Vec<LibraryChoice>,
    pub shuffle_label: String,
    pub shuffling: bool,
    pub notice: Option<String>,
    pub outage: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum LibraryIntent {
    Load,
    Refresh,
    Retry,
    SetOnline { online: bool },
    DownloadedOnlyChanged,
    ToggleCapsule { capsule: LibraryCapsule },
    SetSort { sort: LibrarySort },
    SelectLibrary { id: Option<String> },
    ShuffleAll,
    DismissNotice,
    LoadMore,
    RetryMore,
    PlaySong { id: String },
    SongPlayNext { id: String },
    SongAddToQueue { id: String },
    SongMix { id: String },
    DownloadSong { id: String },
    RemoveSongDownload { id: String },
    ToggleFavourite { id: String },
    RecentChanged,
    DownloadsChanged,
}

#[uniffi::remote(Enum)]
pub enum SearchKind {
    Songs,
    Albums,
    Artists,
    Playlists,
}

#[uniffi::remote(Record)]
pub struct GenreTile {
    pub name: String,
    pub images: Option<ImageUrls>,
    pub tint_key: Option<String>,
}

#[uniffi::remote(Record)]
pub struct SearchChip {
    pub kind: Option<SearchKind>,
    pub label: String,
    pub selected: bool,
}

#[uniffi::remote(Record)]
pub struct TopResult {
    pub row: EntityRow,
    pub title: String,
}

#[uniffi::remote(Record)]
pub struct ResultsView {
    pub top: Option<TopResult>,
    pub songs: Vec<EntityRow>,
    pub albums: Vec<EntityRow>,
    pub artists: Vec<EntityRow>,
    pub playlists: Vec<EntityRow>,
    pub outside: Vec<OutsideItem>,
    pub outside_title: String,
}

#[uniffi::remote(Record)]
pub struct OutsideItem {
    pub key: String,
    pub kind: OutsideKind,
    pub title: String,
    pub line: Option<String>,
    pub year: Option<i32>,
    pub image_url: Option<String>,
    pub in_library: bool,
}

#[uniffi::remote(Enum)]
pub enum OutsideKind {
    Artist,
    Album,
    Single,
    Song,
}

#[uniffi::remote(Enum)]
pub enum SearchScreen {
    Idle {
        recents_title: String,
        clear_label: String,
        recents: Vec<String>,
        genres_title: String,
        genres: Vec<GenreTile>,
        genres_loading: bool,
    },
    Searching {
        term: String,
        previous: Option<ResultsView>,
    },
    Results {
        term: String,
        results: ResultsView,
    },
    NoResults {
        term: String,
        title: String,
    },
    Failed {
        term: String,
        message: String,
        retry_label: String,
    },
    Offline {
        term: String,
        title: String,
        retry_label: String,
    },
}

#[uniffi::remote(Record)]
pub struct SearchView {
    pub text: String,
    pub chips: Vec<SearchChip>,
    pub selected: Option<SearchKind>,
    pub note: Option<String>,
    pub screen: SearchScreen,
    #[uniffi(default = None)]
    pub notice: Option<String>,
    #[uniffi(default = None)]
    pub outage: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum SearchIntent {
    Load,
    SetText { text: String },
    Submit,
    TapRecent { term: String },
    ClearRecents,
    RemoveRecent { term: String },
    ToggleKind { kind: SearchKind },
    ClearKind,
    Retry,
    SetOnline { online: bool },
    PlaySong { id: String },
    SongPlayNext { id: String },
    SongAddToQueue { id: String },
    SongMix { id: String },
    DownloadSong { id: String },
    RemoveSongDownload { id: String },
    ToggleFavourite { id: String },
    DismissNotice,
}

/// What to do with an album, a playlist, an artist or an audiobook from its tile. `Download` does
/// nothing for artists and genre mixes, `Mix` nothing for audiobooks, favourites and genre mixes.
/// `Favourite` and `Unfavourite` set the heart at once, without `busy`; they do nothing where the
/// server knows no such heart (the tile's `favourite` is missing there).
#[uniffi::remote(Enum)]
pub enum CollectionAction {
    Play,
    Shuffle,
    Mix,
    PlayNext,
    AddToQueue,
    Download,
    RemoveDownload,
    Favourite,
    Unfavourite,
}

/// A tile without a `CollectionRef`: the favourites are the playlist with the id `favourites`, a
/// genre mix the playlist `mix:g:<genre, lower case>` with the genre as its title.
#[uniffi::remote(Enum)]
pub enum CollectionIntent {
    Run {
        reference: CollectionRef,
        action: CollectionAction,
    },
    Cancel,
    DismissNotice,
}

/// `busy`: the keys (`album:7`) that wait for the server. `failed`: what `notice` is about, to open
/// its page. `done`: what worked last.
#[uniffi::remote(Record)]
pub struct CollectionView {
    pub busy: Vec<String>,
    pub notice: Option<String>,
    pub failed: Option<CollectionRef>,
    pub done: Option<CollectionAction>,
}

/// Where the approval of another device stands. `Unavailable`: this server offers no Quick Connect.
#[uniffi::remote(Enum)]
pub enum DeviceApprovalStep {
    Checking,
    Unavailable,
    Enter,
    Sending,
    Approved,
}

/// Approving another device by its Quick Connect code; show the row in the settings only when `offered`.
#[uniffi::remote(Record)]
pub struct DeviceApprovalView {
    pub offered: bool,
    pub step: DeviceApprovalStep,
    pub title: String,
    pub hint: String,
    pub code_label: String,
    pub button_label: String,
    pub error: Option<String>,
    pub done: Option<String>,
}

/// The code opens the account: never log it.
#[uniffi::remote(Enum)]
pub enum DeviceApprovalIntent {
    Load,
    Submit { code: String },
}

#[uniffi::remote(Enum)]
pub enum DownloadedScreen {
    Loading,
    Loaded { rows: Vec<EntityRow> },
    Empty { title: String, text: String },
}

#[uniffi::remote(Record)]
pub struct DownloadedView {
    pub title: String,
    pub songs: String,
    pub used_bytes: u64,
    pub sort: LibrarySort,
    pub sort_choices: Vec<SortChoice>,
    pub screen: DownloadedScreen,
}

#[uniffi::remote(Enum)]
pub enum DownloadedIntent {
    Load,
    SetSort { sort: LibrarySort },
    Remove { key: String },
}

#[uniffi::remote(Enum)]
pub enum RailListIntent {
    Load,
    Retry,
    LoadMore,
    RetryMore,
}

/// The screen of an "Alle" list.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum RailListScreen {
    Loading,
    Loaded {
        tiles: Vec<Tile>,
        end: ListEnd,
    },
    Empty {
        title: String,
    },
    Offline {
        title: String,
        retry_label: String,
    },
    Failed {
        message: String,
        retry_label: String,
    },
}

/// The page of an "Alle" list.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RailListView {
    pub title: String,
    pub screen: RailListScreen,
}

impl From<&vm::RailListView> for RailListView {
    fn from(v: &vm::RailListView) -> Self {
        use vm::RailListScreen as S;
        Self {
            title: v.title.clone(),
            screen: match &v.screen {
                S::Loading => RailListScreen::Loading,
                S::Loaded { tiles, end } => RailListScreen::Loaded {
                    tiles: tile_list(tiles),
                    end: end.clone(),
                },
                S::Empty { title } => RailListScreen::Empty {
                    title: title.clone(),
                },
                S::Offline { title, retry_label } => RailListScreen::Offline {
                    title: title.clone(),
                    retry_label: retry_label.clone(),
                },
                S::Failed {
                    message,
                    retry_label,
                } => RailListScreen::Failed {
                    message: message.clone(),
                    retry_label: retry_label.clone(),
                },
            },
        }
    }
}

/// The bit every page view model of this file rings (they have one part: the whole page).
#[uniffi::export]
pub fn part_page_view() -> u32 {
    1
}

macro_rules! page_object {
    ($name:ident, $inner:ty, $view:ty, $intent:ty, $conv:expr, $doc:literal) => {
        #[doc = $doc]
        #[derive(uniffi::Object)]
        pub struct $name {
            vm: $inner,
        }

        impl $name {
            pub(crate) fn wrap(vm: $inner) -> Arc<Self> {
                Arc::new(Self { vm })
            }
        }

        #[uniffi::export]
        impl $name {
            /// The whole screen.
            pub fn view(&self) -> $view {
                ($conv)(&*self.vm.view())
            }

            /// The version of the view model.
            pub fn version(&self) -> u64 {
                self.vm.version()
            }

            /// An intent. Never blocks.
            pub fn send(&self, intent: $intent) {
                self.vm.send(intent);
            }

            /// Returns at once when the view model is newer than `seen`, else waits. Cancelling the
            /// Swift `Task` drops this future.
            #[uniffi::method(async_runtime = "tokio")]
            pub async fn changed(&self, seen: u64) -> Result<Change, CoreError> {
                Ok(self.vm.changed(seen).await)
            }
        }
    };
}

macro_rules! tinted {
    ($name:ident) => {
        #[uniffi::export]
        impl $name {
            /// The head's picture was decoded (`width * height` RGBA pixels): computes its tint
            /// and remembers it under the head's `tint_key`.
            pub fn cover_seen(&self, rgba: Vec<u8>, width: u32, height: u32) -> Option<CoverTint> {
                self.vm
                    .cover_seen(
                        &rgba,
                        usize::try_from(width).ok()?,
                        usize::try_from(height).ok()?,
                    )
                    .map(CoverTint::from)
            }
        }
    };
}

page_object!(
    PlaylistVm,
    vm::TrackListVm<CoreTransport>,
    TrackListView,
    TrackListIntent,
    Clone::clone,
    "A playlist page (or Lieblingssongs)."
);
page_object!(
    MixVm,
    vm::TrackListVm<CoreTransport>,
    TrackListView,
    TrackListIntent,
    Clone::clone,
    "An instant mix page."
);
page_object!(
    ArtistVm,
    vm::ArtistVm<CoreTransport>,
    ArtistView,
    ArtistIntent,
    Clone::clone,
    "An artist page."
);
page_object!(
    GenreVm,
    vm::GenreVm<CoreTransport>,
    GenreView,
    GenreIntent,
    Clone::clone,
    "A genre page."
);
page_object!(
    LibraryVm,
    vm::LibraryVm<CoreTransport>,
    LibraryView,
    LibraryIntent,
    Clone::clone,
    "The library tab."
);
page_object!(
    SearchVm,
    vm::SearchVm<CoreTransport>,
    SearchView,
    SearchIntent,
    Clone::clone,
    "The search tab."
);
page_object!(
    RailListVm,
    vm::RailListVm<CoreTransport>,
    RailListView,
    RailListIntent,
    RailListView::from,
    "The full list of a start rail."
);
page_object!(
    PlaylistEditVm,
    vm::PlaylistEditVm<CoreTransport>,
    PlaylistEditView,
    PlaylistEditIntent,
    Clone::clone,
    "The add-to-playlist sheet and the rename, delete and create of playlists."
);
page_object!(
    DownloadedVm,
    vm::DownloadedVm<CoreTransport>,
    DownloadedView,
    DownloadedIntent,
    Clone::clone,
    "The \"Geladen\" page."
);
page_object!(
    CollectionVm,
    vm::CollectionVm<CoreTransport>,
    CollectionView,
    CollectionIntent,
    Clone::clone,
    "Plays, queues and downloads a collection from its tile."
);
page_object!(
    DeviceApprovalVm,
    vm::DeviceApprovalVm<CoreTransport>,
    DeviceApprovalView,
    DeviceApprovalIntent,
    Clone::clone,
    "Approves another device by its Quick Connect code."
);
#[uniffi::export]
impl ArtistVm {
    /// Plugs in the releases the library lacks (before `Load`): `missing` in the loaded screen and
    /// the intent `GetAllMissing` ("Alle holen").
    pub fn set_missing_releases(&self, requests: Arc<crate::requests::RequestsVm>) {
        self.vm.set_missing_releases(requests.source());
    }
}

#[uniffi::export]
impl SearchVm {
    /// Plugs in the search outside the library (before `Load`): `ResultsView.outside` ("Nicht in
    /// deiner Bibliothek") after the library's hits.
    pub fn set_outside_search(&self, requests: Arc<crate::requests::RequestsVm>) {
        self.vm.set_outside_search(requests.source());
    }
}

tinted!(PlaylistVm);
tinted!(MixVm);
tinted!(ArtistVm);
tinted!(GenreVm);
