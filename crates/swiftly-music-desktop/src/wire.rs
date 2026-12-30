//! The host of the music core: runtime, network, stores, sound output, and the view models the window shows.

use std::cell::OnceCell;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use swiftly_audio::AudioEngine as _;
use swiftly_audio_out::{DeviceSink, OutputOptions};
use swiftly_desktop::looks_panel;
use swiftly_l10n::Locale;
use swiftly_music_vm as vm;
use swiftly_net::{Priority, RequestOptions, scoped};
use swiftly_queue::equalizer::EQ_BANDS;
use swiftly_runtime::bell::Changed;
use swiftly_runtime::clock::SystemClock;
use swiftly_settings::{KeyValueStore, Value};

use crate::asking;
use crate::connect::{self, Heard};
use crate::downloads::{Downloads, Listeners};
use crate::home;
use crate::looks::Looks;
use crate::net::MusicTransport;
use crate::speakers::Speakers;
use crate::view::side::Pane;

/// What the column on the right shows.
const PANE: &str = "music.column.pane";

/// A view model with the watch that rings the window for it.
macro_rules! opened {
    ($wiring:expr, $made:expr) => {{
        let made = $made;
        let (vm, seen) = (made.clone(), made.version());
        Open {
            _watch: $wiring.ring(seen, move |v| vm.changed(v)),
            vm: made,
        }
    }};
}

/// Called from any thread when something the window shows has changed.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Runs view model effects on the app's runtime. Every effect belongs to a page that is showing, so its requests go out
/// ahead of background work.
struct CoreSpawner(tokio::runtime::Handle);

impl vm::Spawner for CoreSpawner {
    fn spawn(&self, task: Pin<Box<dyn Future<Output = ()> + Send>>) {
        // Detached on purpose: a view model ends its own runs.
        drop(self.0.spawn(scoped(
            RequestOptions::with_priority(Priority::Visible),
            task,
        )));
    }
}

struct TokioSleeper;

impl vm::Sleeper for TokioSleeper {
    fn sleep(&self, seconds: f64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let wait = Duration::try_from_secs_f64(seconds.max(0.0)).unwrap_or(Duration::ZERO);
        Box::pin(async move { tokio::time::sleep(wait).await })
    }
}

/// The engine the player view model drives.
struct EngineBridge(swiftly_audio::RustEngine);

impl vm::AudioEngine for EngineBridge {
    fn load(&self, url: &str, start_s: f64, gain: f32) {
        self.0.load(url, start_s, gain);
    }
    fn preload_next(&self, url: &str, gain: f32) {
        self.0.preload_next(url, gain);
    }
    fn clear_preload(&self) {
        self.0.clear_preload();
    }
    fn play(&self) {
        self.0.play();
    }
    fn pause(&self) {
        self.0.pause();
    }
    fn seek(&self, seconds: f64) {
        self.0.seek(seconds);
    }
    fn set_gain(&self, gain: f32) {
        self.0.set_gain(gain);
    }
    fn stop(&self) {
        self.0.stop();
    }
    fn set_crossfade(&self, seconds: f32) {
        self.0.set_crossfade(seconds);
    }
    fn set_equalizer(&self, gains_db: [f32; EQ_BANDS]) {
        self.0.set_equalizer(gains_db);
    }
}

/// The view models of the signed-in app.
pub struct Session {
    /// Start.
    pub start: vm::StartVm<MusicTransport>,
    /// The player and its queue.
    pub player: vm::PlayerVm<MusicTransport>,
    /// The other devices: which there are, and which one plays.
    pub connect: vm::ConnectVm<MusicTransport>,
    /// The sidebar's own library: neither its capsule nor its order is the library page's.
    pub shelf: vm::LibraryVm<MusicTransport>,
    /// Plays a whole collection from its tile.
    pub collection: vm::CollectionVm<MusicTransport>,
    /// Makes playlists and puts songs into them.
    pub edit: vm::PlaylistEditVm<MusicTransport>,
    /// Asks the server for music the library lacks.
    pub requests: vm::RequestsVm<MusicTransport>,
    /// Invented requests, for the proofs and tests.
    scripted: OnceCell<Arc<vm::RequestsPart>>,
    library: OnceCell<Open<vm::LibraryVm<MusicTransport>>>,
    search: OnceCell<Open<vm::SearchVm<MusicTransport>>>,
    downloaded: OnceCell<Open<vm::DownloadedVm<MusicTransport>>>,
    /// The songs on this computer.
    pub downloads: Downloads,
    /// The Sonos speakers of the network.
    pub(crate) speakers: Speakers,
    watches: Vec<Watch>,
    /// Keeps the engine's way back to the player open; the engine itself holds it weakly, or neither would ever end.
    _back: PlayerSlot,
    /// The same for the line to the server.
    _line: connect::Slot,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.connect.send(vm::ConnectIntent::Stop);
        // Every account has a player of its own: the one before must not play on behind it.
        self.player.retire();
    }
}

/// Where the engine finds the player it reports to.
type PlayerSlot = Arc<Mutex<Option<vm::PlayerVm<MusicTransport>>>>;

/// Rings the window as long as it lives.
struct Watch(tokio::task::JoinHandle<()>);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The host: the core and what it stands on.
pub struct Wiring {
    /// The core.
    pub core: vm::MusicCore<MusicTransport>,
    /// The network, for the picture loader.
    pub transport: MusicTransport,
    /// Where the core works.
    pub handle: tokio::runtime::Handle,
    /// The folder of the database and the songs on this computer.
    data_dir: PathBuf,
    /// The settings of this computer.
    settings: Arc<dyn KeyValueStore>,
    /// What gets the support from a phone; one per app, whatever window asks.
    #[cfg(feature = "share")]
    receiver: swiftly_licence::receive::OneReceiver<MusicTransport>,
    /// Where the licence lies.
    #[cfg(feature = "share")]
    secrets: Arc<dyn swiftly_accounts::SecretStore>,
    locale: Locale,
    wake: Wake,
    _core_watch: Watch,
    /// Last: everything above may still hold tasks on it.
    _runtime: tokio::runtime::Runtime,
}

impl Wiring {
    /// Opens the core over the stores in `dir`.
    pub fn open(dir: &Path, locale: Locale, wake: Wake) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("swiftly-music")
            .enable_all()
            .build()
            .map_err(|e| format!("runtime: {e}"))?;
        let handle = runtime.handle().clone();
        let transport = MusicTransport::new(handle.clone())?;
        let stores = home::open(dir)?;
        let data_dir = stores.data_dir.clone();
        let settings = Arc::clone(&stores.settings);
        #[cfg(feature = "share")]
        let secrets = Arc::clone(&stores.secrets);
        let core = vm::MusicCore::new(vm::MusicHost {
            transport: Arc::new(transport.clone()),
            secrets: stores.secrets,
            store: stores.settings,
            spawner: Arc::new(CoreSpawner(handle.clone())),
            data_dir: stores.data_dir,
            install_id: stores.install_id,
            device_name: device_name(),
            app_version: crate::VERSION.to_owned(),
        })
        .map_err(|e| format!("database: {e:?}"))?;
        let core_watch = {
            let (core, seen) = (core.clone(), core.version());
            watch(&handle, Arc::clone(&wake), seen, move |v| core.changed(v))
        };
        Ok(Self {
            core,
            transport,
            handle,
            data_dir,
            settings,
            #[cfg(feature = "share")]
            receiver: Default::default(),
            #[cfg(feature = "share")]
            secrets,
            locale,
            wake,
            _core_watch: core_watch,
            _runtime: runtime,
        })
    }

    /// The sign-in, from the address on.
    pub fn sign_in(&self) -> SignIn {
        let view_model = self.core.sign_in_vm(
            self.locale.clone(),
            Arc::new(TokioSleeper),
            Arc::new(SystemClock::new()),
        );
        let watch = {
            let (vm, seen) = (view_model.clone(), view_model.version());
            watch(&self.handle, Arc::clone(&self.wake), seen, move |v| {
                vm.changed(v)
            })
        };
        SignIn {
            vm: view_model,
            _watch: watch,
        }
    }

    /// The view models of the account that is signed in, loading.
    pub fn session(&self) -> Session {
        let (player, back) = self.player();
        let line = connect::Slot::default();
        let connect = vm::ConnectVm::new(
            self.core.clone(),
            player.clone(),
            Arc::new(connect::Socket::new(&line)),
            Arc::new(TokioSleeper),
            vm::system_now(),
        );
        *line.lock().unwrap_or_else(PoisonError::into_inner) = Some(connect.clone());
        let sink: Arc<dyn vm::PlaySink> = Arc::new(player.clone());
        let start = vm::StartVm::new(self.core.clone(), self.locale.clone(), vm::system_now());
        let shelf = vm::LibraryVm::new(self.core.clone(), self.locale.clone(), Arc::clone(&sink));
        let collection = vm::CollectionVm::new(self.core.clone(), self.locale.clone(), sink);
        let edit = vm::PlaylistEditVm::new(self.core.clone(), self.locale.clone());
        let requests = vm::RequestsVm::new(
            self.core.clone(),
            self.locale.clone(),
            Arc::new(TokioSleeper),
        );
        start.set_outside_new_releases(Arc::new(requests.clone()));
        let downloads = Downloads::start(
            vm::SmartDownloadsVm::new(self.core.clone(), self.locale.clone()),
            self.data_dir.clone(),
            self.transport.clone(),
            &self.handle,
            &(Arc::new(TokioSleeper) as Arc<dyn vm::Sleeper>),
            Listeners {
                player: player.clone(),
                start: start.clone(),
                shelf: shelf.clone(),
                edit: edit.clone(),
            },
        );
        let mut watches = Vec::new();
        {
            let (vm, seen) = (start.clone(), start.version());
            watches.push(self.ring(seen, move |v| vm.changed(v)));
            let (vm, seen) = (player.clone(), player.version());
            watches.push(self.ring(seen, move |v| vm.changed(v)));
            let (vm, seen) = (connect.clone(), connect.version());
            watches.push(self.ring(seen, move |v| vm.changed(v)));
            let (vm, seen) = (shelf.clone(), shelf.version());
            watches.push(self.ring(seen, move |v| vm.changed(v)));
            let (vm, seen) = (collection.clone(), collection.version());
            watches.push(self.ring(seen, move |v| vm.changed(v)));
            let (vm, seen) = (edit.clone(), edit.version());
            watches.push(self.ring(seen, move |v| vm.changed(v)));
            let (vm, seen) = (requests.clone(), requests.version());
            watches.push(self.ring(seen, move |v| vm.changed(v)));
            let (vm, seen) = (downloads.vm().clone(), downloads.vm().version());
            watches.push(self.ring(seen, move |v| vm.changed(v)));
            let settings = self.core.settings();
            let seen = settings.version();
            watches.push(self.ring(seen, move |v| {
                keep_lyrics(&settings);
                settings.changed(v)
            }));
        }
        player.send(vm::PlayerIntent::Restore);
        connect.send(vm::ConnectIntent::Start);
        requests.send(vm::RequestsIntent::Check);
        start.send(vm::StartIntent::Load);
        load_library(&shelf);
        Session {
            start,
            player,
            connect,
            shelf,
            collection,
            edit,
            requests,
            scripted: OnceCell::new(),
            library: OnceCell::new(),
            search: OnceCell::new(),
            downloaded: OnceCell::new(),
            downloads,
            speakers: Speakers::default(),
            watches,
            _back: back,
            _line: line,
        }
    }

    /// The library page; made and loading from the first time on.
    pub fn library<'a>(&self, session: &'a Session) -> &'a vm::LibraryVm<MusicTransport> {
        &session
            .library
            .get_or_init(|| {
                let made =
                    vm::LibraryVm::new(self.core.clone(), self.locale.clone(), session.sink());
                let open = opened!(self, made);
                load_library(&open.vm);
                open
            })
            .vm
    }

    /// The search; made and loading from the first time on.
    pub fn search<'a>(&self, session: &'a Session) -> &'a vm::SearchVm<MusicTransport> {
        &session
            .search
            .get_or_init(|| {
                let made = vm::SearchVm::new(
                    self.core.clone(),
                    self.locale.clone(),
                    session.sink(),
                    Arc::new(TokioSleeper),
                );
                made.set_outside_search(Arc::new(session.requests.clone()));
                let open = opened!(self, made);
                open.vm.send(vm::SearchIntent::Load);
                open
            })
            .vm
    }

    /// What is on this computer; made and read from the first time on.
    pub fn downloaded<'a>(&self, session: &'a Session) -> &'a vm::DownloadedVm<MusicTransport> {
        &session
            .downloaded
            .get_or_init(|| {
                let made = vm::DownloadedVm::new(self.core.clone(), self.locale.clone());
                let open = opened!(self, made);
                open.vm.send(vm::DownloadedIntent::Load);
                open
            })
            .vm
    }

    /// The page of one album, loading.
    pub fn album(&self, session: &Session, id: &str) -> Open<vm::AlbumVm<MusicTransport>> {
        let made = vm::AlbumVm::new(
            self.core.clone(),
            self.locale.clone(),
            id,
            session.sink(),
            vm::system_now(),
        );
        let open = opened!(self, made);
        open.vm.send(vm::AlbumIntent::Load);
        open
    }

    /// A playlist, Lieblingssongs, a mix or the best known songs of an artist, loading.
    pub fn tracks(
        &self,
        session: &Session,
        target: vm::TrackListTarget,
    ) -> Open<vm::TrackListVm<MusicTransport>> {
        let made = vm::TrackListVm::new(
            self.core.clone(),
            self.locale.clone(),
            target,
            session.sink(),
            vm::system_now(),
        );
        let open = opened!(self, made);
        open.vm.send(vm::TrackListIntent::Load);
        open
    }

    /// The page of one artist, loading.
    pub fn artist(&self, session: &Session, id: &str) -> Open<vm::ArtistVm<MusicTransport>> {
        let made = vm::ArtistVm::new(
            self.core.clone(),
            self.locale.clone(),
            id,
            session.sink(),
            vm::system_now(),
        );
        made.set_missing_releases(Arc::new(session.requests.clone()));
        let open = opened!(self, made);
        open.vm.send(vm::ArtistIntent::Load);
        open
    }

    /// The page of one genre, loading.
    pub fn genre(&self, session: &Session, name: &str) -> Open<vm::GenreVm<MusicTransport>> {
        let made = vm::GenreVm::new(self.core.clone(), self.locale.clone(), name, session.sink());
        let open = opened!(self, made);
        open.vm.send(vm::GenreIntent::Load);
        open
    }

    /// The longer list behind a rail of Start, loading.
    pub fn rail(&self, kind: vm::RailKind) -> Open<vm::RailListVm<MusicTransport>> {
        let made = vm::RailListVm::new(
            self.core.clone(),
            self.locale.clone(),
            kind,
            vm::system_now(),
        );
        let open = opened!(self, made);
        open.vm.send(vm::RailListIntent::Load);
        open
    }

    /// Every album of an artist, loading.
    pub fn artist_albums(&self, id: &str) -> Open<vm::RailListVm<MusicTransport>> {
        let made = vm::RailListVm::artist_albums(
            self.core.clone(),
            self.locale.clone(),
            id,
            vm::system_now(),
        );
        let open = opened!(self, made);
        open.vm.send(vm::RailListIntent::Load);
        open
    }

    /// Whether the person wants to ask for music on this computer.
    pub fn asks_wanted(&self) -> bool {
        self.settings.get_bool(asking::WANTED).unwrap_or(true)
    }

    /// The switch "Anfragen" was turned.
    pub fn set_asks_wanted(&self, on: bool) {
        let store = self.settings.as_ref();
        swiftly_desktop::store::set_logged(store, asking::WANTED, Value::Bool(on));
    }

    /// What the column on the right showed last.
    pub(crate) fn pane(&self) -> Pane {
        Pane::of(self.settings.get_string(PANE).as_deref())
    }

    /// The column shows something else from now on.
    pub(crate) fn keep_pane(&self, pane: Pane) {
        let store = self.settings.as_ref();
        let word = Value::Str(pane.word().to_owned());
        swiftly_desktop::store::set_logged(store, PANE, word);
    }

    /// The look the person wears.
    pub(crate) fn looks(&self) -> Looks {
        let (now, calendar) = looks_panel::moment();
        let player = crate::player_support::look();
        Looks::beside(Arc::clone(&self.settings), &player, now, calendar)
    }

    /// What this app itself knows of the support: a support that came with the code, and what the rare hint on Start remembers.
    pub(crate) fn support_records(&self) -> swiftly_support::SupportStore<crate::looks::Own> {
        swiftly_support::SupportStore::new(crate::looks::Own(Arc::clone(&self.settings)))
    }

    /// The line to the service that connects devices. Nothing is asked before the window opens or the start looks after a
    /// support that came this way.
    #[cfg(feature = "share")]
    pub(crate) fn support_link(
        &self,
    ) -> Option<swiftly_desktop::share_link::Link<MusicTransport, crate::looks::Own>> {
        swiftly_desktop::share_link::Link::new(
            &self.receiver,
            self.transport.clone(),
            Arc::clone(&self.secrets),
            crate::looks::Own(Arc::clone(&self.settings)),
            self.handle.clone(),
            swiftly_licence::wire::AskingApp::Music,
        )
    }

    /// The page that lets another device in with a code, asking whether the server offers it.
    pub fn device_approval(&self) -> Open<vm::DeviceApprovalVm<MusicTransport>> {
        let made = vm::DeviceApprovalVm::new(self.core.clone(), self.locale.clone());
        let open = opened!(self, made);
        open.vm.send(vm::DeviceApprovalIntent::Load);
        open
    }

    /// Asks the server whether it answers and takes the sign-in; the answer of the run `run` lands in `answer`.
    pub(crate) fn check_connection(&self, run: u64, answer: &Answer) {
        let (core, wake, answer) = (self.core.clone(), self.wake(), Arc::clone(answer));
        drop(self.handle.spawn(scoped(
            RequestOptions::with_priority(Priority::Visible),
            async move {
                let said = core.check_connection().await;
                *answer.lock().unwrap_or_else(PoisonError::into_inner) = Some((run, said));
                wake();
            },
        )));
    }

    /// What the window wakes with, for work of its own on other threads.
    pub(crate) fn wake(&self) -> Wake {
        Arc::clone(&self.wake)
    }

    fn ring(&self, seen: u64, next: impl Fn(u64) -> Changed + Send + 'static) -> Watch {
        watch(&self.handle, Arc::clone(&self.wake), seen, next)
    }

    /// The player over the default sound device (silent with `SWIFTLY_MUTE`, which the output itself honours).
    fn player(&self) -> (vm::PlayerVm<MusicTransport>, PlayerSlot) {
        let slot = PlayerSlot::default();
        let events: swiftly_audio::EventSink = {
            let slot = Arc::downgrade(&slot);
            Arc::new(move |event| {
                let vm = slot
                    .upgrade()
                    .and_then(|s| s.lock().unwrap_or_else(PoisonError::into_inner).clone());
                if let Some(vm) = vm {
                    vm.engine_event(event);
                }
            })
        };
        let sink = DeviceSink::new(
            OutputOptions {
                surround: false,
                awake_reason: crate::PRODUCT_NAME.to_owned(),
            },
            |_| {},
        );
        // Songs on the device (`file://`) are read from the disk, everything else over the network.
        let fetcher = Arc::new(swiftly_audio::SchemeFetcher::new(Arc::new(
            swiftly_audio::TransportFetcher::new(
                Arc::new(self.transport.clone()),
                self.handle.clone(),
                Vec::new(),
            ),
        )));
        let engine = Arc::new(EngineBridge(swiftly_audio::RustEngine::new(
            fetcher,
            Arc::new(sink),
            events,
            swiftly_audio::EngineConfig::default(),
        )));
        let player = vm::PlayerVm::new(
            self.core.clone(),
            engine,
            Arc::new(TokioSleeper),
            Arc::new(SystemClock::new()),
            vm::system_now(),
        );
        *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(player.clone());
        (player, slot)
    }
}

/// Where the answer to a check of the connection lands, with the number of its run.
pub(crate) type Answer = Arc<Mutex<Option<(u64, swiftly_music::connection::ConnectionCheck)>>>;

/// The sign-in while it shows.
pub struct SignIn {
    /// Its view model.
    pub vm: vm::SignInVm<MusicTransport>,
    _watch: Watch,
}

/// A page that is open: its view model, which rings the window as long as it lives.
pub struct Open<V> {
    /// The view model.
    pub vm: V,
    _watch: Watch,
}

impl Session {
    /// Where the pages put what they play.
    fn sink(&self) -> Arc<dyn vm::PlaySink> {
        Arc::new(self.player.clone())
    }

    /// The song the player shows, here or on the device that is controlled.
    pub fn heard(&self) -> Heard {
        let (remote, output) = (self.connect.remote(), self.connect.output());
        connect::heard(self.player.now(), remote.as_deref(), &output.state)
    }

    /// The switch "Nur Heruntergeladenes" was turned: every list of the library that was opened follows it.
    pub(crate) fn downloaded_only_changed(&self) {
        self.opened_libraries()
            .for_each(|library| library.send(vm::LibraryIntent::DownloadedOnlyChanged));
    }

    /// Where asking for music stands: whether the server takes requests, the pages outside the library, every request.
    pub fn asking(&self) -> Arc<vm::RequestsPart> {
        let scripted = self.scripted.get().map(Arc::clone);
        scripted.unwrap_or_else(|| self.requests.part())
    }

    /// Shows this from now on instead of what the server says (proofs and tests only; the first call counts).
    #[doc(hidden)]
    pub fn script_requests(&self, part: vm::RequestsPart) {
        let _ = self.scripted.set(Arc::new(part));
    }

    /// Music that was asked for came in: Start and the lists that were opened read again.
    pub(crate) fn library_gained(&self) {
        self.start.send(vm::StartIntent::Refresh);
        self.opened_libraries()
            .for_each(|library| library.send(vm::LibraryIntent::Refresh));
    }

    fn opened_libraries(&self) -> impl Iterator<Item = &vm::LibraryVm<MusicTransport>> {
        std::iter::once(&self.shelf).chain(self.library.get().map(|o| &o.vm))
    }

    /// How many view models ring the window (for the tests).
    pub fn watched(&self) -> usize {
        self.watches.len()
    }
}

/// The first look of a library. "Zuletzt" (added and played, mixed) replaces "Zuletzt gehört", as on the Mac.
fn load_library(library: &vm::LibraryVm<MusicTransport>) {
    library.send(vm::LibraryIntent::Load);
    if library.view().sort == swiftly_music::library_order::LibrarySort::RecentlyPlayed {
        library.send(vm::LibraryIntent::SetSort {
            sort: swiftly_music::library_order::LibrarySort::Recent,
        });
    }
}

fn watch(
    handle: &tokio::runtime::Handle,
    wake: Wake,
    mut seen: u64,
    next: impl Fn(u64) -> Changed + Send + 'static,
) -> Watch {
    Watch(handle.spawn(async move {
        loop {
            seen = next(seen).await.version;
            wake();
        }
    }))
}

/// The name of this computer as the server lists it.
fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| crate::PRODUCT_NAME.to_owned())
}

/// The Mac, Windows and Linux have no switch for the lyrics any more: whoever had them off, here or on
/// another device, has them again.
fn keep_lyrics(settings: &vm::MusicSettingsVm) {
    if !settings.part().lyrics {
        settings.send(vm::MusicSettingsIntent::SetLyrics(true));
    }
}
