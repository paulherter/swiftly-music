//! The UI-free view models of the Swiftly Music core. Desktop uses them in-process, the Apple and
//! Android apps through `swiftly-music-uniffi`.
//!
//! * [`MusicCore`]: the account list ([`MusicAccount`]), the active source, the per-account store,
//!   the entity cache and the shared cover tints.
//! * [`SignInVm`]: address entry, detecting Jellyfin or Subsonic, name and password, as one state
//!   enum ([`SignInState`]) with one reducer; the screen reads [`SignInView`] with every text ready.
//!
//! * [`StartVm`]: the start page, seven rails over `swiftly_music::home::Home` and one status enum.
//! * [`AlbumVm`]: one album page, head, track rows, play and heart intents, going out to a
//!   [`PlaySink`] (the player of the next step).
//!
//! * The pages of the rest of the app, one state enum each: [`TrackListVm`] (playlist, Lieblingssongs
//!   and the two mixes; the screens call it `PlaylistVm` and `MixVm`), [`ArtistVm`], [`GenreVm`],
//!   [`LibraryVm`], [`SearchVm`] and [`RailListVm`] (the "Alle" list of a start rail). They share
//!   one favourite store in the core, so a heart is the same heart on every screen.
//!
//! * [`AutoBrowseVm`]: the browse tree of the car (CarPlay, Android Auto), tabs, lazily loaded paged
//!   lists and the play actions, over the same pages' data.
//!
//! * [`PlayerVm`]: the audio player over the pure state machine of `swiftly-queue`: runs its
//!   commands (engine, address, reports, listens, radio, saved queue, timers) and shows `now` and
//!   `queue`; it is the [`PlaySink`] the screens send their play requests to.
//!
//! * [`RequestsVm`]: asking a Swiftly Engine for music the library lacks (search, artist and album pages
//!   of the catalogue, requests and their statuses); invisible on every other server.
//!
//! * [`DeviceApprovalVm`]: approves another device by its Quick Connect code (servers that offer it).
//!
//! The pattern is the player's view models: `send(intent)`, `Arc` snapshots of the parts, a
//! `version()` and an async `changed(seen)`.

pub mod account;
pub mod address;
pub mod album;
pub mod artist;
pub mod auto_browse;
mod cell;
pub mod collection_play;
pub mod connect;
pub mod core;
pub mod device_approval;
pub mod downloaded;
mod engine_missing;
mod favourites;
pub mod genre;
pub mod host;
pub mod library_page;
pub mod list_end;
pub mod lyrics_part;
mod network;
pub mod outside;
pub mod own_headers;
pub mod play;
pub mod player;
pub mod playlist_edit;
pub mod rail_list;
pub mod requests;
pub mod rows;
pub mod search;
pub mod settings;
pub mod sign_in;
pub mod sign_in_text;
pub mod sleep_timer;
pub mod smart_downloads;
pub mod start;
pub mod tracklist;
pub mod view;
pub mod words;

pub use account::{MusicAccount, StoredMode};
pub use address::normalize_address;
pub use album::{
    AlbumHead, AlbumIntent, AlbumScreen, AlbumView, AlbumVm, Heart, MORE_BY_MAX, MoreBy, TrackRow,
    album_part,
};
pub use artist::{
    AboutSource, ArtistHead, ArtistIntent, ArtistProfile, ArtistScreen, ArtistView, ArtistVm,
    Fetched, LibraryCover, MissingRelease, MissingReleases, PhotoCredit, RequestPhase, artist_part,
};
pub use auto_browse::{
    AutoBook, AutoBrowseVm, AutoIntent, AutoLimits, AutoListState, AutoListView, AutoNode,
    AutoNodeKind, AutoRoot, AutoTab, AutoTabIcon,
};
pub use collection_play::{
    CollectionAction, CollectionIntent, CollectionView, CollectionVm, collection_part,
};
pub use connect::{
    ConnectIntent, ConnectNotice, ConnectSocket, ConnectVm, ControlKind, DeviceRole, DeviceRow,
    DevicesPart, ElsewherePlaying, OutputPart, OutputState, RemoteControl, RemotePart, RemotePhase,
    RemoteRow, RemoteSong, SavedQueueOffer, connect_part,
};
pub use core::{
    AccountRow, AccountsPart, DownloadRequest, MusicCore, MusicHost, part as core_part,
};
pub use device_approval::{
    DeviceApprovalIntent, DeviceApprovalStep, DeviceApprovalView, DeviceApprovalVm,
    device_approval_part,
};
pub use downloaded::{
    DownloadedIntent, DownloadedScreen, DownloadedView, DownloadedVm, downloaded_part,
};
pub use genre::{GenreHead, GenreIntent, GenreScreen, GenreView, GenreVm, genre_part};
pub use host::{Sleeper, Spawner};
pub use library_page::{
    CapsuleChip, LibraryCapsule, LibraryChoice, LibraryIntent, LibraryScreen, LibraryView,
    LibraryVm, PinnedKind, PinnedView, SortChoice, library_part,
};
pub use list_end::ListEnd;
pub use lyrics_part::{LyricsLine, LyricsOrigin, LyricsPart, LyricsState, line_at_ms};
pub use outside::{
    BoxFuture, OutsideAlbum, OutsideArtist, OutsideItem, OutsideKind, OutsideNewReleases,
    OutsideSearch, OutsideSection, OutsideTrack,
};
pub use play::{PlayRequest, PlaySink};
pub use player::{
    AudioEngine, AudioEvent, Connection, FailKind, FailReason, NowPart, OutputTarget, PlayContext,
    PlayState, PlayerIntent, PlayerVm, PositionAnchor, QueuePart, QueueRow, Repeat, RowPlace,
    SleepPart, VolumePart, carousel_step, player_part,
};
pub use playlist_edit::{
    AddSubject, EditControls, EditState, PickerRow, PlaylistEditIntent, PlaylistEditScreen,
    PlaylistEditView, PlaylistEditVm,
};
pub use rail_list::{RailListIntent, RailListScreen, RailListView, RailListVm, rail_list_part};
pub use requests::{
    AlbumSearch, OutsideAlbumPage, OutsideAlbumScreen, OutsideArtistPage, OutsideArtistScreen,
    OutsideHits, POLL_SECONDS, RequestArrival, RequestItemState, RequestLists, RequestRow,
    RequestStatus, RequestsAvailability, RequestsIntent, RequestsPart, RequestsSearch, RequestsVm,
    requests_part,
};
pub use rows::{AlbumCard, EntityKind, EntityRow, SongRow};
pub use search::{
    GenreTile, ResultsView, SearchChip, SearchIntent, SearchScreen, SearchView, SearchVm,
    TopResult, search_part,
};
pub use settings::{
    MusicSettingsIntent, MusicSettingsPart, MusicSettingsVm, QUALITY_LEVELS, part as settings_part,
};
pub use sign_in::{
    Detected, MusicService, People, PublicPerson, QuickEnd, QuickPhase, SignInFailure,
    SignInIntent, SignInState, SignInVm,
};
pub use sign_in_text::{PersonRow, QuickConnectView, ServiceRow, SignInStep, SignInView};
pub use sleep_timer::{SLEEP_CHOICES, SleepChoice, SleepMenu, SleepOption, SleepState, sleep_menu};
pub use smart_downloads::{
    SmartBudgetChoice, SmartDownloadsIntent, SmartDownloadsView, SmartDownloadsVm, SmartKindChoice,
    smart_downloads_part,
};
pub use start::{
    ALBUM_MAX_RAILS, Badge, BadgeKind, GridKind, MAX_RAILS, MIN_RAILS, RAIL_MIN_TILES, Rail,
    RailKind, RailsPart, SMALL_LIBRARY_ALBUMS, StartGridItem, StartIntent, StartStatus, StartVm,
    Tile, TileTarget, start_part,
};
pub use swiftly_jellyfin::OwnHeader;
pub use swiftly_music::connect::DeviceKind;
pub use swiftly_music::offline::{
    Command as DownloadCommand, DiskFile, DownloadSnapshot, DownloadState, SmartBudget, SmartKind,
    SmartKinds, SmartSettings, SmartState,
};
pub use swiftly_queue::equalizer::EqPreset;
pub use tracklist::{
    ARTIST_TOP_ALL, MixVm, PlaylistVm, TrackListHead, TrackListIntent, TrackListKind,
    TrackListScreen, TrackListTarget, TrackListView, TrackListVm, tracklist_part,
};
pub use view::{FAVOURITES_TINT_KEY, ImageUrls, Now, TINT_EDGE, system_now, tint_key};
pub use words::{LyricsMessage, MusicWords};
