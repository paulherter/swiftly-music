//! The exported surface of the Swiftly Music core (Swift and Kotlin bindings): `MusicCore` with
//! the view models `SignInVm`, `StartVm`, `AlbumVm`, `AutoBrowseVm` (the car) and `PlayerVm`, the foreign traits the host
//! implements (`MusicPlatform`, `PcmSink`, the stores and the HTTP client) and the records
//! of their parts.
//!
//! The base exports (stores, HTTP client, runtime, errors, looks, pictures) are the very files of
//! `swiftly-uniffi`, compiled a second time into this crate with `#[path]`: the Player and the
//! Music app never share a binary, and one source keeps both surfaces identical (the shared
//! Swift host classes of the Player compile against either module). The module names must stay
//! as they are: the included files refer to `crate::error`, `crate::stores`, ...

// The included files are written for a crate that uses all of them.
#[allow(dead_code)]
#[path = "../../swiftly-uniffi/src/error.rs"]
mod error;
#[allow(dead_code)]
#[path = "../../swiftly-uniffi/src/gift_flow.rs"]
mod gift_flow;
#[allow(dead_code)]
#[path = "../../swiftly-uniffi/src/images.rs"]
mod images;
#[allow(dead_code)]
#[path = "../../swiftly-uniffi/src/looks.rs"]
mod looks;
#[allow(dead_code)]
#[path = "../../swiftly-uniffi/src/core/runtime.rs"]
mod runtime;
#[cfg(feature = "share")]
#[allow(dead_code)]
#[path = "../../swiftly-uniffi/src/share.rs"]
mod share;
#[cfg(feature = "share-receive")]
#[allow(dead_code)]
#[path = "../../swiftly-uniffi/src/share_receive.rs"]
mod share_receive;
#[allow(dead_code)]
#[path = "../../swiftly-uniffi/src/stores.rs"]
mod stores;
#[allow(dead_code)]
#[path = "../../swiftly-uniffi/src/transport.rs"]
mod transport;
#[allow(dead_code)]
#[path = "../../swiftly-uniffi/src/typed_store.rs"]
mod typed_store;
#[allow(dead_code)]
#[path = "../../swiftly-uniffi/src/visual.rs"]
mod visual;

mod album;
mod audio;
mod auto;
mod backlog;
mod connect;
mod core;
mod engine;
mod host;
mod log_share;
mod pages;
mod player;
mod records;
mod request_gate;
mod requests;
#[cfg(feature = "share")]
mod share_core;
mod sign_in;
mod smart;
mod start;
mod stream;

pub use album::AlbumVm;
pub use audio::{PcmBlock, PcmFormat, PcmReader, PcmSink, PullStatus};
pub use auto::{
    AutoBrowseVm, AutoIntent, AutoLimits, AutoListState, AutoListView, AutoNode, AutoNodeKind,
    AutoRoot, AutoTab, AutoTabIcon,
};
pub use connect::{
    ConnectIntent, ConnectNotice, ConnectSocket, ConnectVm, ControlKind, DeviceKind, DeviceRole,
    DeviceRow, DevicesPart, ElsewherePlaying, LyricsMessage, MusicSettingsIntent,
    MusicSettingsPart, MusicSettingsVm, MusicWords, OutputPart, OutputState, RemoteControl,
    RemotePart, RemotePhase, RemoteRow, RemoteSong, SavedQueueOffer, part_connect_devices,
    part_connect_notice, part_connect_output, part_connect_remote, part_music_settings,
};
pub use core::{MusicCore, MusicPlatform};
pub use engine::{AudioEvent, FailKind};
pub use error::CoreError;
pub use gift_flow::{
    GiftEvalInput, GiftEvaluationInfo, GiftFlowModel, GiftOutcomeInfo, GiftStageInfo, gift_claim_ms,
};
pub use images::{ImageDevice, ImageLoader, ImagePixels, ImagePriority, ImageSlot, ImageStats};
pub use log_share::{
    log_share_file_name, log_share_system_ios, log_share_system_macos, log_share_text,
};
pub use looks::{
    LookAccentInfo, LookEffectContext, LookEffectPage, LookInfo, LookKeep, LookModel,
    LookPaletteInfo, LookSelectionInfo, SubtitleColour, SubtitleLookInfo, SubtitleOption,
    SubtitleOutline, SubtitlePosition, SubtitleSize, SubtitleStyleChoice, SupportDecision,
    SupportModel, SupportPlatformKind, SupportStatusInfo,
};
pub use pages::{
    ArtistVm, CollectionVm, DeviceApprovalVm, DownloadedVm, GenreVm, LibraryVm, MixVm, PlaylistVm,
    RailListScreen, RailListView, RailListVm, SearchVm, part_page_view,
};
pub use player::PlayerVm;
pub use records::*;
pub use requests::{
    OutsideAlbum, OutsideAlbumPage, OutsideAlbumScreen, OutsideArtist, OutsideArtistPage,
    OutsideArtistScreen, OutsideHits, OutsideSection, OutsideTrack, RequestArrival,
    RequestItemState, RequestLists, RequestRow, RequestStatus, RequestsAvailability,
    RequestsIntent, RequestsPart, RequestsSearch, RequestsVm, part_requests_view,
};
#[cfg(feature = "share")]
pub use share::{
    ShareAgain, ShareDevice, ShareModel, SharePurchase, ShareStep, ShareText, SharedDevice,
    SharedDevices,
};
#[cfg(feature = "share-receive")]
pub use share_receive::{
    ReceiveModel, ReceiveStep, ReceivedNow, ReceivedSupport, received_support_held,
    received_support_status,
};
pub use sign_in::SignInVm;
pub use smart::{
    DownloadCommand, NetworkKind, SmartBudget, SmartBudgetChoice, SmartDownloadsIntent,
    SmartDownloadsState, SmartDownloadsView, SmartDownloadsVm, SmartKind, SmartKindChoice,
    SmartKinds, SmartSettings, part_smart_downloads,
};
pub use start::StartVm;
pub use stores::{KeyValueStore, SecretError, SecretStore};
pub use stream::{StreamHttp, StreamSink};
pub use transport::{HttpClient, HttpFailure, NetHeader, NetMethod, NetRequest, NetResponse};
pub use visual::{
    LicenseEntry, MoodMesh, MoodPoint, ToneGridPoint, detail_mood_mesh, licenses_for_platform,
    mood_mesh, mood_noise_tile, picture_tones, tone_grid,
};

uniffi::setup_scaffolding!();
