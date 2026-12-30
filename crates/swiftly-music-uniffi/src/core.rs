//! `MusicCore`: the entry point of the music app, one per app. It opens the account list and the
//! cache, and hands out the view models, the look and support models and the picture loader.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use async_compat::Compat;
use futures_util::FutureExt;
use swiftly_audio as audio;
use swiftly_images::{MemoryPressure, TrimLevel};
use swiftly_l10n::Locale;
use swiftly_music_vm as vm;
use swiftly_runtime::SystemClock;

use crate::album::AlbumVm;
use crate::audio::{EngineBridge, PcmSink, SinkBridge};
use crate::error::CoreError;
use crate::host::{CoreSpawner, Secrets, TokioSleeper};
use crate::images::{ImageDevice, ImageLoader};
use crate::looks::{LookModel, SupportModel};
use crate::player::PlayerVm;
use crate::records::{AccountsPart, Change, ConnectionCheck, CoverTint, OwnHeader, RailKind};
use crate::requests::RequestsVm;
use crate::runtime::{self, CoreRuntime};
use crate::sign_in::SignInVm;
use crate::start::StartVm;
use crate::stores::{KeyValueStore, SecretStore};
use crate::transport::{CoreTransport, HttpClient};
use crate::typed_store::TypedStore;

/// What the core needs from the host platform.
#[uniffi::export(with_foreign)]
pub trait MusicPlatform: Send + Sync {
    /// The name the server lists this device under.
    fn device_name(&self) -> String;
    /// One log line. Never contains a secret.
    fn log(&self, line: String);
    /// A folder the core keeps its files in (the cache database, queue files). Apple:
    /// `Application Support/` of the app. The core creates it.
    fn data_dir(&self) -> String;
}

/// The music core. One per app.
#[derive(uniffi::Object)]
pub struct MusicCore {
    pub(crate) core: vm::MusicCore<CoreTransport>,
    platform: Arc<dyn MusicPlatform>,
    store: Arc<dyn KeyValueStore>,
    transport: CoreTransport,
    /// The runtime of the effects: an owned multi-thread runtime, or (if it could not be built) the
    /// handle of the `async-compat` one.
    runtime: Option<Arc<CoreRuntime>>,
    fallback: Option<tokio::runtime::Handle>,
    pressure: Arc<MemoryPressure>,
    #[cfg(feature = "share")]
    pub(crate) sharing: crate::share_core::Sharing,
}

impl MusicCore {
    /// The host's HTTP, for the exports that live in their own file.
    #[cfg(feature = "share")]
    pub(crate) fn foreign(&self) -> crate::transport::ForeignTransport {
        self.transport.foreign().clone()
    }

    fn spawner(&self) -> Result<CoreSpawner, CoreError> {
        match (&self.runtime, &self.fallback) {
            (Some(owned), _) => Ok(CoreSpawner {
                handle: owned.handle().clone(),
                _owner: Some(Arc::clone(owned)),
            }),
            (None, Some(handle)) => Ok(CoreSpawner {
                handle: handle.clone(),
                _owner: None,
            }),
            (None, None) => Err(CoreError::Failed {
                message: "the async runtime is not available".to_owned(),
            }),
        }
    }
}

#[uniffi::export]
impl MusicCore {
    /// Opens the core: reads the stored accounts (the secret store holds the list) and builds the
    /// active account's source without a request. `install_id` is a random id of this installation
    /// (the Jellyfin device id is made from it), `app_version` goes to the server.
    #[uniffi::constructor]
    pub fn new(
        platform: Arc<dyn MusicPlatform>,
        secrets: Arc<dyn SecretStore>,
        store: Arc<dyn KeyValueStore>,
        http: Arc<dyn HttpClient>,
        install_id: String,
        app_version: String,
    ) -> Result<Arc<Self>, CoreError> {
        // A panic message can carry text from a server or a URL: it goes to the host log scrubbed.
        let log_sink = Arc::clone(&platform);
        swiftly_net::redact::install_panic_hook(move |line| log_sink.log(line));
        platform.log("music core: created".to_owned());
        let runtime = match CoreRuntime::new(runtime::worker_count()) {
            Ok(r) => Some(Arc::new(r)),
            Err(e) => {
                platform.log(format!(
                    "music core: own runtime failed ({e}), using the shared one"
                ));
                None
            }
        };
        // The handle of the async-compat runtime: entering `Compat` makes it the current one.
        let fallback = Compat::new(async { tokio::runtime::Handle::current() }).now_or_never();
        let spawner = match (&runtime, &fallback) {
            (Some(owned), _) => CoreSpawner {
                handle: owned.handle().clone(),
                _owner: Some(Arc::clone(owned)),
            },
            (None, Some(handle)) => CoreSpawner {
                handle: handle.clone(),
                _owner: None,
            },
            (None, None) => {
                return Err(CoreError::Failed {
                    message: "the async runtime is not available".to_owned(),
                });
            }
        };
        let transport = CoreTransport::new(http);
        #[cfg(feature = "share")]
        let sharing = crate::share_core::Sharing::new(Arc::clone(&secrets));
        let core = vm::MusicCore::new(vm::MusicHost {
            transport: Arc::new(transport.clone()),
            secrets: Arc::new(Secrets(secrets)),
            store: Arc::new(TypedStore::new(Arc::clone(&store))),
            spawner: Arc::new(spawner),
            data_dir: PathBuf::from(platform.data_dir()),
            install_id,
            device_name: platform.device_name(),
            app_version,
        })
        .map_err(|e| CoreError::Failed {
            message: format!("cache: {e:?}"),
        })?;
        let this = Self {
            core,
            platform,
            store,
            transport,
            runtime,
            fallback,
            pressure: Arc::new(MemoryPressure::new()),
            #[cfg(feature = "share")]
            sharing,
        };
        Ok(Arc::new(this))
    }

    /// The account list as it is drawn.
    pub fn accounts(&self) -> AccountsPart {
        AccountsPart::clone(&self.core.accounts())
    }

    /// The version of the core; every change moves it.
    pub fn version(&self) -> u64 {
        self.core.version()
    }

    /// Returns at once when the core is newer than `seen`, else waits; the answer names the parts that
    /// changed (`part_accounts`, `part_tints`). Cancelling the Swift `Task` drops this future.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn changed(&self, seen: u64) -> Result<Change, CoreError> {
        Ok(self.core.changed(seen).await)
    }

    /// **"Verbindung prüfen"**: one round trip to the active account's server (Subsonic `ping`,
    /// Jellyfin `Users/Me` and `System/Info`), timed. `Unauthorized` means: sign in again.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn check_connection(&self) -> Result<ConnectionCheck, CoreError> {
        Ok(self.core.check_connection().await)
    }

    /// Whether the start could not read the accounts (a launch before the first unlock) and nobody has signed in or read them
    /// since. Until then do not ask for a server: call [`Self::reread_accounts`] after the unlock.
    pub fn accounts_unreadable(&self) -> bool {
        self.core.accounts_unreadable()
    }

    /// Reads the stored accounts again after such a launch; safe to call at any time. Returns whether an account is active
    /// afterwards. A player that is there already needs its `AccountChanged` then, as after a switch.
    pub fn reread_accounts(&self) -> bool {
        self.core.reread_accounts()
    }

    /// Makes the account with this key the active one.
    pub fn switch_to(&self, key: String) {
        self.core.switch_to(&key);
    }

    /// Removes the account with this key from this device (the server is not told).
    pub fn sign_out(&self, key: String) {
        self.core.sign_out(&key);
    }

    /// A cover was decoded (`width * height` RGBA pixels, any size): computes its tint once and
    /// remembers it under `url` (the `tint_key` of a tile, an album head or the now part). `None` if the
    /// buffer does not fit the size.
    pub fn cover_seen(
        &self,
        url: String,
        rgba: Vec<u8>,
        width: u32,
        height: u32,
    ) -> Option<CoverTint> {
        self.core
            .cover_seen(
                &url,
                &rgba,
                usize::try_from(width).ok()?,
                usize::try_from(height).ok()?,
            )
            .map(CoverTint::from)
    }

    /// The remembered tint of a cover, `None` if it was never seen.
    pub fn tint(&self, url: String) -> Option<CoverTint> {
        self.core.tint(&url).map(CoverTint::from)
    }

    /// The sign-in flow, texts in `locale` (`de`, `en`, `ru`).
    pub fn sign_in_vm(&self, locale: String) -> Arc<SignInVm> {
        SignInVm::wrap(self.core.sign_in_vm(
            Locale::parse(&locale),
            Arc::new(TokioSleeper),
            Arc::new(SystemClock::new()),
        ))
    }

    /// The user's own headers of an account's server. The values are secrets: show them, never log them.
    pub fn own_headers(&self, key: String) -> Vec<OwnHeader> {
        self.core.own_headers(&key)
    }

    /// Sets the own headers of an account's server; an empty list takes them away.
    pub fn set_own_headers(&self, key: String, headers: Vec<OwnHeader>) {
        self.core.set_own_headers(&key, &headers);
    }

    /// The start page, texts in `locale`.
    pub fn start_vm(&self, locale: String) -> Arc<StartVm> {
        StartVm::wrap(vm::StartVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            vm::system_now(),
        ))
    }

    /// Asking a Swiftly Engine for what the library lacks. Send `Check` when the app opens or comes back
    /// and after an account change; plug it into `StartVm.set_outside_new_releases`,
    /// `SearchVm.set_outside_search` and `ArtistVm.set_missing_releases` before their `Load`.
    pub fn requests_vm(&self, locale: String) -> Arc<RequestsVm> {
        RequestsVm::wrap(vm::RequestsVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            Arc::new(TokioSleeper),
        ))
    }

    /// The page of one album on the active account; `player` receives what is played from it.
    pub fn album_vm(
        &self,
        locale: String,
        album_id: String,
        player: Arc<PlayerVm>,
    ) -> Arc<AlbumVm> {
        AlbumVm::wrap(vm::AlbumVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            album_id,
            player.sink(),
            vm::system_now(),
        ))
    }

    /// The player over the active account. The core decodes and streams the audio itself; `sink`
    /// plays the PCM it hands over. `stream` delivers the body of a server transcode while it arrives
    /// (without it a transcode plays after its whole download). Send `Restore` once after sign-in.
    pub fn player_vm(
        &self,
        sink: Arc<dyn PcmSink>,
        stream: Option<Arc<dyn crate::stream::StreamHttp>>,
    ) -> Result<Arc<PlayerVm>, CoreError> {
        let spawner = self.spawner()?;
        let slot: Arc<Mutex<Option<vm::PlayerVm<CoreTransport>>>> = Arc::default();
        let weak = Arc::downgrade(&slot);
        let events: audio::EventSink = Arc::new(move |event| {
            let vm = weak
                .upgrade()
                .and_then(|slot| slot.lock().unwrap_or_else(PoisonError::into_inner).clone());
            if let Some(vm) = vm {
                vm.engine_event(event);
            }
        });
        // Songs on the device (`file://`) are read from the disk, everything else over the host's HTTP.
        let fetcher = Arc::new(audio::SchemeFetcher::new(Arc::new(
            audio::TransportFetcher::new(
                Arc::new(crate::stream::StreamTransport::new(
                    self.transport.clone(),
                    stream,
                    PathBuf::from(self.platform.data_dir()),
                )),
                spawner.handle,
                Vec::new(),
            ),
        )));
        let engine = Arc::new(EngineBridge(audio::RustEngine::new(
            fetcher,
            Arc::new(SinkBridge(sink)),
            events,
            audio::EngineConfig::default(),
        )));
        let player = vm::PlayerVm::new(
            self.core.clone(),
            engine,
            Arc::new(TokioSleeper),
            Arc::new(SystemClock::new()),
            vm::system_now(),
        );
        *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(player.clone());
        Ok(PlayerVm::wrap(player, slot))
    }

    /// Connect over the active account and `player`: other devices, hand-over, control. `socket` is
    /// the host's web socket client. Send `Start` once after sign-in and the player's `Restore`.
    pub fn connect_vm(
        &self,
        player: Arc<PlayerVm>,
        socket: Arc<dyn crate::connect::ConnectSocket>,
    ) -> Result<Arc<crate::connect::ConnectVm>, CoreError> {
        let _ = self.spawner()?;
        Ok(crate::connect::ConnectVm::wrap(vm::ConnectVm::new(
            self.core.clone(),
            player.vm(),
            crate::connect::socket(socket),
            Arc::new(TokioSleeper),
            vm::system_now(),
        )))
    }

    /// The settings of the music app (one object; the app keeps no setting of its own).
    pub fn settings_vm(&self) -> Arc<crate::connect::MusicSettingsVm> {
        crate::connect::MusicSettingsVm::wrap(self.core.settings())
    }

    /// A playlist page on the active account (`None`: Lieblingssongs); `player` receives what is played.
    pub fn playlist_vm(
        &self,
        locale: String,
        playlist_id: Option<String>,
        player: Arc<PlayerVm>,
    ) -> Arc<crate::pages::PlaylistVm> {
        let target = playlist_id.map_or(vm::TrackListTarget::Favourites, |id| {
            vm::TrackListTarget::Playlist { id }
        });
        crate::pages::PlaylistVm::wrap(vm::TrackListVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            target,
            player.sink(),
            vm::system_now(),
        ))
    }

    /// The whole list behind "Alle" next to an artist's Top-Songs (a song-list page).
    pub fn artist_top_vm(
        &self,
        locale: String,
        artist_id: String,
        artist_name: String,
        player: Arc<PlayerVm>,
    ) -> Arc<crate::pages::PlaylistVm> {
        crate::pages::PlaylistVm::wrap(vm::TrackListVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            vm::TrackListTarget::ArtistTop {
                id: artist_id,
                name: artist_name,
            },
            player.sink(),
            vm::system_now(),
        ))
    }

    /// The "Alle" list of an artist's albums (the same list view as the start rails').
    pub fn artist_albums_vm(
        &self,
        locale: String,
        artist_id: String,
    ) -> Arc<crate::pages::RailListVm> {
        crate::pages::RailListVm::wrap(vm::RailListVm::artist_albums(
            self.core.clone(),
            Locale::parse(&locale),
            artist_id,
            vm::system_now(),
        ))
    }

    /// An instant mix page for an artist or a genre.
    pub fn mix_vm(
        &self,
        locale: String,
        target: swiftly_music::start_rules::MixSuggestionTarget,
        player: Arc<PlayerVm>,
    ) -> Arc<crate::pages::MixVm> {
        crate::pages::MixVm::wrap(vm::TrackListVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            vm::TrackListTarget::Mix { target },
            player.sink(),
            vm::system_now(),
        ))
    }

    /// An artist page.
    pub fn artist_vm(
        &self,
        locale: String,
        artist_id: String,
        player: Arc<PlayerVm>,
    ) -> Arc<crate::pages::ArtistVm> {
        crate::pages::ArtistVm::wrap(vm::ArtistVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            artist_id,
            player.sink(),
            vm::system_now(),
        ))
    }

    /// A genre page.
    pub fn genre_vm(
        &self,
        locale: String,
        genre: String,
        player: Arc<PlayerVm>,
    ) -> Arc<crate::pages::GenreVm> {
        crate::pages::GenreVm::wrap(vm::GenreVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            genre,
            player.sink(),
        ))
    }

    /// The library tab.
    pub fn library_vm(
        &self,
        locale: String,
        player: Arc<PlayerVm>,
    ) -> Arc<crate::pages::LibraryVm> {
        crate::pages::LibraryVm::wrap(vm::LibraryVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            player.sink(),
        ))
    }

    /// The search tab.
    pub fn search_vm(&self, locale: String, player: Arc<PlayerVm>) -> Arc<crate::pages::SearchVm> {
        crate::pages::SearchVm::wrap(vm::SearchVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            player.sink(),
            Arc::new(TokioSleeper),
        ))
    }

    /// The sheet "Zu Playlist hinzufügen" and the rename, delete and create of playlists
    /// (closed until `OpenAdd`, `Create`, `Rename` or `AskDelete`).
    pub fn playlist_edit_vm(&self, locale: String) -> Arc<crate::pages::PlaylistEditVm> {
        crate::pages::PlaylistEditVm::wrap(vm::PlaylistEditVm::new(
            self.core.clone(),
            Locale::parse(&locale),
        ))
    }

    /// Approving another device by its Quick Connect code on the active account. Send `Load` when the
    /// settings or the page appear and after an account change; only a server that offers it says `offered`.
    pub fn device_approval_vm(&self, locale: String) -> Arc<crate::pages::DeviceApprovalVm> {
        crate::pages::DeviceApprovalVm::wrap(vm::DeviceApprovalVm::new(
            self.core.clone(),
            Locale::parse(&locale),
        ))
    }

    /// Playing, queueing and downloading an album, a playlist or an artist from its tile or row,
    /// without its page (one per app).
    pub fn collection_vm(
        &self,
        locale: String,
        player: Arc<PlayerVm>,
    ) -> Arc<crate::pages::CollectionVm> {
        crate::pages::CollectionVm::wrap(vm::CollectionVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            player.sink(),
        ))
    }

    /// The "Geladen" page: what lies on the device.
    pub fn downloaded_vm(&self, locale: String) -> Arc<crate::pages::DownloadedVm> {
        crate::pages::DownloadedVm::wrap(vm::DownloadedVm::new(
            self.core.clone(),
            Locale::parse(&locale),
        ))
    }

    /// Smart downloads: keeps music on the device up to the chosen size, and owns the download
    /// manager of the active account (see `SmartDownloadsVm`).
    pub fn smart_downloads_vm(&self, locale: String) -> Arc<crate::smart::SmartDownloadsVm> {
        let downloads = vm::SmartDownloadsVm::new(self.core.clone(), Locale::parse(&locale));
        let sleeper: Arc<dyn vm::Sleeper> = Arc::new(TokioSleeper);
        downloads.follow_listening(&sleeper);
        crate::smart::SmartDownloadsVm::wrap(downloads)
    }

    /// The browse tree of the car (CarPlay, Android Auto): `player` receives what is played.
    pub fn auto_browse_vm(
        &self,
        locale: String,
        player: Arc<PlayerVm>,
    ) -> Arc<crate::auto::AutoBrowseVm> {
        crate::auto::AutoBrowseVm::wrap(vm::AutoBrowseVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            player.sink(),
        ))
    }

    /// The "Alle" list behind one start rail.
    pub fn rail_list_vm(&self, locale: String, kind: RailKind) -> Arc<crate::pages::RailListVm> {
        crate::pages::RailListVm::wrap(vm::RailListVm::new(
            self.core.clone(),
            Locale::parse(&locale),
            kind,
            vm::system_now(),
        ))
    }

    /// The look state (selection, gifts, try-on, effects switch) over the host's key-value store.
    pub fn look_model(&self) -> Arc<LookModel> {
        LookModel::build(Arc::clone(&self.store))
    }

    /// The support state (status, watch time, prompt history) over the host's key-value store.
    pub fn support_model(&self) -> Arc<SupportModel> {
        SupportModel::build(Arc::clone(&self.store))
    }

    /// The picture loader: memory cache, disk plate in `cache_dir` (`None` keeps everything in
    /// memory), fetch through the host's HTTP. One per app; a memory warning reaches it through
    /// `memory_warning`.
    pub fn image_loader(&self, cache_dir: Option<String>, device: ImageDevice) -> Arc<ImageLoader> {
        let loader = ImageLoader::build(self.transport.foreign().clone(), cache_dir, device);
        self.pressure.register(&loader.trim_sink());
        loader
    }

    /// The host reports memory pressure (iOS memory warning): `0` keeps a quarter of the image
    /// memory, anything else drops all rebuildable memory. Answers how many caches reacted.
    pub fn memory_warning(&self, level: u8) -> u32 {
        let reached = self.pressure.warn(TrimLevel::from_code(level));
        self.platform.log(format!(
            "music core: memory warning level {level}, {reached} caches trimmed"
        ));
        u32::try_from(reached).unwrap_or(u32::MAX)
    }
}

/// Bit of `Change.parts` of `MusicCore::changed`: the account list or the active account changed.
#[uniffi::export]
pub fn part_accounts() -> u32 {
    vm::core_part::ACCOUNTS
}

/// Bit of `Change.parts` of `MusicCore::changed`: the user's own headers changed; a host that keeps a copy reads
/// `own_headers_table` again.
#[uniffi::export]
pub fn part_own_headers() -> u32 {
    vm::core_part::OWN_HEADERS
}

/// The user's own headers for a request the host sends itself (a download, the web socket). Secrets: never log them.
#[uniffi::export]
pub fn own_headers_for(url: String) -> Vec<OwnHeader> {
    vm::own_headers::of(&url)
}

/// Does the app set this header itself? The user's own cannot take its place.
#[uniffi::export]
pub fn own_header_locked(name: String) -> bool {
    vm::own_headers::locked(&name)
}

/// The own headers of all servers as text, for the host's picture loader. It holds secrets: never log it.
#[uniffi::export]
pub fn own_headers_table() -> String {
    vm::own_headers::table()
}

/// Bit of `Change.parts` of `MusicCore::changed`: a cover tint was computed.
#[uniffi::export]
pub fn part_tints() -> u32 {
    vm::core_part::TINTS
}

/// Bit of `Change.parts` of `StartVm::changed`: the rails.
#[uniffi::export]
pub fn part_start_rails() -> u32 {
    vm::start_part::RAILS
}

/// Bit of `Change.parts` of `StartVm::changed`: the page status.
#[uniffi::export]
pub fn part_start_status() -> u32 {
    vm::start_part::STATUS
}

/// Bit of `Change.parts` of `AlbumVm::changed`: the whole view.
#[uniffi::export]
pub fn part_album_view() -> u32 {
    vm::album_part::VIEW
}

/// Bit of `Change.parts` of `PlayerVm::changed`: what plays now.
#[uniffi::export]
pub fn part_player_now() -> u32 {
    vm::player_part::NOW
}

/// Bit of `Change.parts` of `PlayerVm::changed`: the queue.
#[uniffi::export]
pub fn part_player_queue() -> u32 {
    vm::player_part::QUEUE
}

/// Bit of `Change.parts` of `PlayerVm::changed`: the lyrics of the running song.
#[uniffi::export]
pub fn part_player_lyrics() -> u32 {
    vm::player_part::LYRICS
}

/// Bit of `Change.parts` of `PlayerVm::changed`: the sleep timer.
#[uniffi::export]
pub fn part_player_sleep() -> u32 {
    vm::player_part::SLEEP
}

/// Bit of `Change.parts` of `PlayerVm::changed`: how loud this device plays.
#[uniffi::export]
pub fn part_player_volume() -> u32 {
    vm::player_part::VOLUME
}

/// Bit of `Change.parts` of `SignInVm::changed`: the whole view.
#[uniffi::export]
pub fn part_sign_in_view() -> u32 {
    vm::sign_in::part::VIEW
}
