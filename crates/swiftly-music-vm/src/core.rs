//! **`MusicCore`: what every screen of the music app stands on.**
//!
//! The account list (persisted in the secret store), the active account's source, its
//! [`AccountStore`] (saved queue, recent list), the entity cache at a host path and the shared
//! cover tints. Everything a screen reads comes as an `Arc` snapshot, and one version counter
//! tells observers that something changed (`version()`, `changed(seen)`).
//!
//! The core is generic over the host's transport, so a test runs on a `MockTransport` and the
//! app on the host's HTTP client; the sources it hands out are `Arc<dyn MusicSource>`.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_accounts::{SecretRead, SecretStore};
use swiftly_cache::{CacheConfig, EntityCache};
use swiftly_images::{CoverTint, TintCache};
use swiftly_jellyfin::{ClientConfig, OwnHeader, OwnHeaders, Session};
use swiftly_l10n::Locale;
use swiftly_music::jellyfin_source::{JellyfinMusic, client_config};
use swiftly_music::model::{CollectionRef, Playlist, Track};
use swiftly_music::offline::DownloadSnapshot;
use swiftly_music::source::{FavouriteTarget, LoginStatus};
use swiftly_music::{
    AccountEntry, AccountKey, AccountList, MusicError, MusicLibrary, MusicSource, SourceKind,
    SubsonicMusic, persist::AccountStore,
};
use swiftly_net::{HttpTransport, Url};
use swiftly_runtime::Clock;
use swiftly_runtime::bell::{Bell, Changed};
use swiftly_settings::KeyValueStore;
use swiftly_subsonic::{Credentials, SubsonicClient};

use crate::account::MusicAccount;
use crate::host::{Shared, Sleeper, Spawner};
use crate::own_headers::HeaderDesk;
use crate::sign_in::{MusicService, SignInVm};

/// Bits of the parts of [`MusicCore`] (the `parts` mask of a change).
pub mod part {
    /// The account list and the active account.
    pub const ACCOUNTS: u32 = 1;
    /// The cover tints (a new one was computed).
    pub const TINTS: u32 = 2;
    /// The downloads: a song or a collection changed its [`DownloadSnapshot`] state.
    pub const DOWNLOADS: u32 = 4;
    /// The user's own headers: a host that keeps a copy of the table reads it again.
    pub const OWN_HEADERS: u32 = 8;
}

const ACCOUNTS_INDEX: usize = 0;
const TINTS_INDEX: usize = 1;
const DOWNLOADS_INDEX: usize = 2;
const OWN_HEADERS_INDEX: usize = 3;

/// **What a screen asks of the downloads** ("Laden", "Download entfernen" on an album, a playlist,
/// a song, the Geladen page). The core hands it to the one host of the download manager (the
/// smart downloads view model, [`crate::SmartDownloadsVm`]); without one it is dropped.
// A request is made once and consumed at once: boxing the track would only add indirection.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum DownloadRequest {
    /// Download a whole collection whose tracks the screen has.
    Collection {
        /// Album, playlist or audiobook.
        reference: CollectionRef,
        /// All its tracks, in order.
        tracks: Vec<Track>,
    },
    /// Download one song on its own.
    Song {
        /// The song.
        track: Track,
    },
    /// A page read this playlist from the server just now: when it is on the device, it follows
    /// (new songs load, removed ones go). Not a wish of the user.
    PlaylistRead {
        /// The account the page belongs to.
        account: AccountKey,
        /// The playlist as the server holds it.
        playlist: Playlist,
        /// All its tracks, in order.
        tracks: Vec<Track>,
    },
    /// Remove a collection ([`CollectionRef::key`]).
    RemoveCollection {
        /// The key.
        key: String,
    },
    /// Download several songs, each on its own (a list the server does not keep: Top-Songs).
    Songs {
        /// The songs.
        tracks: Vec<Track>,
    },
    /// Take one song out of the single-song set.
    RemoveSong {
        /// The track id.
        id: String,
    },
    /// Take several songs out of the single-song set.
    RemoveSongs {
        /// The track ids.
        ids: Vec<String>,
    },
}

/// Everything the host hands over once.
pub struct MusicHost<T> {
    /// The HTTP client of the host.
    pub transport: Arc<T>,
    /// Where the account list lives (the keychain).
    pub secrets: Arc<dyn SecretStore>,
    /// The small values per account (queue position, recent list).
    pub store: Arc<dyn KeyValueStore>,
    /// Runs the async effects of the view models.
    pub spawner: Arc<dyn Spawner>,
    /// A folder the core may keep files in (cache database, queue files).
    pub data_dir: PathBuf,
    /// A random id of this installation; the Jellyfin device id is `swiftly-music-<install_id>`,
    /// never the player's.
    pub install_id: String,
    /// The device name (made ASCII for the `Authorization` header).
    pub device_name: String,
    /// The app version, sent to Jellyfin.
    pub app_version: String,
}

/// One row of the account list, ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    /// The account's key ([`AccountKey::key`]), what the switch and sign-out intents take.
    pub key: String,
    /// The user's name.
    pub user_name: String,
    /// What the server calls itself.
    pub server_name: String,
    /// "Navidrome 0.64.0".
    pub server_description: String,
    /// Jellyfin or Subsonic.
    pub kind: SourceKind,
    /// Which service, for its mark and name.
    pub service: MusicService,
    /// The account the app plays from now.
    pub active: bool,
    /// The user's picture, ready to load (Jellyfin; the server answers 404 when the user has none). `None` on Subsonic.
    pub image_url: Option<String>,
    /// The server refuses the stored sign-in ("Die Anmeldung ist abgelaufen"): the user signs in
    /// again. The account and its downloads stay.
    pub expired: bool,
}

/// The `accounts` part.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AccountsPart {
    /// In the order they were added.
    pub rows: Vec<AccountRow>,
}

impl AccountsPart {
    /// Whether there is an account at all (no: show the sign-in).
    pub fn signed_in(&self) -> bool {
        !self.rows.is_empty()
    }

    /// The active row.
    pub fn active(&self) -> Option<&AccountRow> {
        self.rows.iter().find(|r| r.active)
    }
}

struct State {
    accounts: Option<AccountList<MusicAccount>>,
    source: Option<Arc<dyn MusicSource>>,
    store: Option<Arc<AccountStore>>,
    part: Arc<AccountsPart>,
    tints: TintCache,
    /// The keys of the accounts whose stored sign-in the server refuses.
    expired: HashSet<String>,
    /// The server is being asked whether the sign-in still holds (one question at a time).
    checking_login: bool,
    /// The store has not handed out the accounts since the start (a launch before the first unlock).
    unreadable: bool,
}

/// Music asked for whose songs are not here yet ([`MusicCore::wish_play`]).
#[derive(Debug, Clone)]
pub(crate) struct PlayWish {
    number: u64,
    account: Option<AccountKey>,
}

pub(crate) struct Inner<T> {
    pub(crate) host: MusicHost<T>,
    pub(crate) transport: Shared<T>,
    pub(crate) config: ClientConfig,
    cache: EntityCache,
    state: Mutex<State>,
    bell: Arc<Bell>,
    hearts: Mutex<Vec<HeartListener>>,
    collection_hearts: Mutex<Vec<CollectionHeartListener>>,
    playlist_listeners: Mutex<Vec<PlaylistListener>>,
    playlist_page_listeners: Mutex<Vec<PlaylistPageListener>>,
    library_listeners: Mutex<Vec<LibraryListener>>,
    /// Where every download stands, as the manager's host last published it.
    downloads: Mutex<Arc<DownloadSnapshot>>,
    download_listeners: Mutex<Vec<DownloadListener>>,
    /// The id of the song the player holds, for the rows that mark it.
    playing: Mutex<Playing>,
    playing_listeners: Mutex<Vec<PlayingListener>>,
    /// How often something was started from the front (a page, a tile, a mix).
    plays: AtomicU64,
    recent_listeners: Mutex<Vec<RecentListener>>,
    /// The one host of the download manager, which takes the screens' requests.
    download_handler: Mutex<Option<DownloadHandler>>,
    pub(crate) favourites: crate::favourites::FavouriteStore,
    /// Whether a server address answered as a Swiftly Engine (asked once per address).
    engine_known: Mutex<std::collections::HashMap<String, bool>>,
    settings: crate::settings::MusicSettingsVm,
    header_desk: Mutex<HeaderDesk>,
    /// Whether there is a network, and the pages that ask again when it is back.
    pub(crate) network: crate::network::Network,
}

/// A screen that shows download states: told that they changed, answers whether it is still alive.
type DownloadListener = Box<dyn Fn() -> bool + Send + Sync>;

/// A screen that marks the running song: told that it changed, answers whether it is still alive.
type PlayingListener = Box<dyn Fn() -> bool + Send + Sync>;

/// A screen that orders by what was played: told that something was, answers whether it is still alive.
type RecentListener = Box<dyn Fn() -> bool + Send + Sync>;

/// The host of the download manager: takes a request, answers whether it is still alive.
type DownloadHandler = Arc<dyn Fn(DownloadRequest) -> bool + Send + Sync>;

/// A screen that shows hearts: told `(track id, on)`, answers whether it is still alive.
type HeartListener = Box<dyn Fn(&str, bool) -> bool + Send + Sync>;
/// The same for the hearts of albums, artists and playlists.
type CollectionHeartListener = Box<dyn Fn(&FavouriteTarget, bool) -> bool + Send + Sync>;

/// The song that is marked as running, and the player that said so.
#[derive(Default)]
struct Playing {
    by: usize,
    track_id: Option<String>,
}

/// A screen that lists playlists: told that the server's playlists changed, answers whether it is still alive.
type PlaylistListener = Box<dyn Fn() -> bool + Send + Sync>;

/// An open playlist page: told `(playlist id, new name)`, `None` once the playlist is deleted; answers whether it is
/// still alive.
type PlaylistPageListener = Box<dyn Fn(&str, Option<&str>) -> bool + Send + Sync>;

/// A screen that shows lists of the server: told that another music library was chosen, answers whether it is still alive.
type LibraryListener = Box<dyn Fn() -> bool + Send + Sync>;

/// The core of the music app. Cheap to clone; clones share everything.
pub struct MusicCore<T: HttpTransport + 'static> {
    inner: Arc<Inner<T>>,
}

impl<T: HttpTransport + 'static> Clone for MusicCore<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

fn lock<R>(m: &Mutex<R>) -> MutexGuard<'_, R> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<T: HttpTransport + 'static> MusicCore<T> {
    /// Opens the core: reads the stored accounts and builds the active account's source (no
    /// network needed), opens the cache database (an in-memory cache when the file cannot be
    /// opened).
    ///
    /// # Errors
    /// Only when not even an in-memory cache database opens.
    pub fn new(host: MusicHost<T>) -> Result<Self, swiftly_cache::CacheError> {
        let _ = std::fs::create_dir_all(&host.data_dir);
        let cache =
            match EntityCache::open(&host.data_dir.join("cache.sqlite"), CacheConfig::default()) {
                Ok(cache) => cache,
                Err(_) => EntityCache::in_memory(CacheConfig::default())?,
            };
        let config = client_config(&host.install_id, &host.device_name, &host.app_version);
        let transport = Shared(Arc::clone(&host.transport));
        // The old app's accounts become this core's, once, before the list is read.
        crate::account::migrate_old_accounts(&*host.secrets);
        let accounts = AccountList::<MusicAccount>::load(&*host.secrets);
        let unreadable = accounts.is_none() && crate::account::locked(&*host.secrets);
        crate::own_headers::load(&*host.secrets);
        let settings = crate::settings::MusicSettingsVm::new(Arc::clone(&host.store));
        let inner = Inner {
            settings,
            host,
            transport,
            config,
            cache,
            state: Mutex::new(State {
                accounts: None,
                source: None,
                store: None,
                part: Arc::new(AccountsPart::default()),
                tints: seeded_tints(),
                expired: HashSet::new(),
                checking_login: false,
                unreadable,
            }),
            bell: Bell::new(),
            hearts: Mutex::new(Vec::new()),
            collection_hearts: Mutex::new(Vec::new()),
            playlist_listeners: Mutex::new(Vec::new()),
            playlist_page_listeners: Mutex::new(Vec::new()),
            library_listeners: Mutex::new(Vec::new()),
            downloads: Mutex::new(Arc::new(DownloadSnapshot::default())),
            download_listeners: Mutex::new(Vec::new()),
            playing: Mutex::new(Playing::default()),
            playing_listeners: Mutex::new(Vec::new()),
            plays: AtomicU64::new(0),
            recent_listeners: Mutex::new(Vec::new()),
            download_handler: Mutex::new(None),
            favourites: crate::favourites::FavouriteStore::default(),
            engine_known: Mutex::new(std::collections::HashMap::new()),
            header_desk: Mutex::new(HeaderDesk::default()),
            network: crate::network::Network::default(),
        };
        let core = Self {
            inner: Arc::new(inner),
        };
        if let Some(list) = accounts {
            core.take_stored(list, false);
        }
        Ok(core)
    }

    // ---- reading

    /// The settings of the music app (one object for the whole core).
    pub fn settings(&self) -> crate::settings::MusicSettingsVm {
        self.inner.settings.clone()
    }

    /// The account list as it is drawn.
    pub fn accounts(&self) -> Arc<AccountsPart> {
        Arc::clone(&lock(&self.inner.state).part)
    }

    /// The stored account list (with the secrets), for the host's own bookkeeping.
    pub fn account_list(&self) -> Option<AccountList<MusicAccount>> {
        lock(&self.inner.state).accounts.clone()
    }

    /// The source of the active account; `None` when nobody is signed in.
    pub fn active_source(&self) -> Option<Arc<dyn MusicSource>> {
        lock(&self.inner.state).source.clone()
    }

    /// What the active account keeps over a restart.
    pub fn active_store(&self) -> Option<Arc<AccountStore>> {
        lock(&self.inner.state).store.clone()
    }

    /// The entity cache (cheap clone, shares everything).
    pub fn entity_cache(&self) -> EntityCache {
        self.inner.cache.clone()
    }

    /// The sign-in flow, texts in `locale`. `sleeper` and `clock` time the wait for a Quick Connect approval.
    pub fn sign_in_vm(
        &self,
        locale: Locale,
        sleeper: Arc<dyn Sleeper>,
        clock: Arc<dyn Clock>,
    ) -> SignInVm<T> {
        SignInVm::new(self.clone(), locale, sleeper, clock)
    }

    // ---- own headers

    /// The user's own headers of an account's server (empty for an unknown key). The values are secrets: show them, never
    /// log them.
    pub fn own_headers(&self, key: &str) -> Vec<OwnHeader> {
        self.server_of(key)
            .map(|url| OwnHeaders::registered(&url))
            .unwrap_or_default()
    }

    /// Sets the own headers of an account's server; an empty list takes them away. Every request from now on follows.
    pub fn set_own_headers(&self, key: &str, headers: &[OwnHeader]) {
        if let Some(url) = self.server_of(key) {
            OwnHeaders::set_down(headers, &url);
            self.keep_own_headers(&[url]);
        }
    }

    /// Stores the table after a change at the `changed` servers and tells the hosts.
    pub(crate) fn keep_own_headers(&self, changed: &[Url]) {
        self.header_desk().save(&*self.inner.host.secrets, changed);
        self.own_headers_changed();
    }

    /// The open address check and what is still to be stored.
    pub(crate) fn header_desk(&self) -> MutexGuard<'_, HeaderDesk> {
        lock(&self.inner.header_desk)
    }

    /// Tells the hosts that the table is another one (also while an address is only checked: the pictures of "Wer hört?"
    /// come from there already).
    pub(crate) fn own_headers_changed(&self) {
        self.inner.bell.bump(&[OWN_HEADERS_INDEX]);
    }

    /// Whether somebody is signed in at this address.
    pub(crate) fn uses_server(&self, address: &str) -> bool {
        let Ok(url) = Url::parse(address) else {
            return false;
        };
        self.account_list().is_some_and(|list| {
            list.accounts()
                .iter()
                .any(|a| Url::parse(a.server()).is_ok_and(|s| s == url))
        })
    }

    fn server_of(&self, key: &str) -> Option<Url> {
        let list = self.account_list()?;
        let account = list
            .accounts()
            .iter()
            .find(|a| a.account_key().key() == key)?;
        Url::parse(account.server()).ok()
    }

    // ---- accounts

    /// **Takes a signed-in account in and makes it active.** Writes the list to the secret store.
    /// The same account again replaces its old sign-in in place.
    pub fn adopt(&self, account: MusicAccount, source: Arc<dyn MusicSource>) {
        let secrets = &*self.inner.host.secrets;
        // A launch before the first unlock could not read the accounts. They are still stored: add to them, never write over
        // them.
        let known = self.account_list().or_else(|| {
            crate::account::migrate_old_accounts(secrets);
            AccountList::load(secrets)
        });
        let list = AccountList::added(account, known);
        if secrets.read(swiftly_music::accounts::ACCOUNTS_KEY) != SecretRead::Unreadable {
            AccountList::save(secrets, Some(&list));
        }
        let store = self.store_for(&source.account());
        source.select_library(store.load_library());
        let key = source.account().key();
        let mut state = lock(&self.inner.state);
        state.expired.remove(&key);
        state.part = Arc::new(part_of(&list, &state.expired));
        state.accounts = Some(list);
        state.unreadable = false;
        state.source = Some(source);
        state.store = Some(store);
        drop(state);
        // The hearts on their way belong to the account that was active until now.
        self.inner.favourites.clear();
        self.flush_hearts();
        self.inner.bell.bump(&[ACCOUNTS_INDEX]);
    }

    /// Whether the start could not read the accounts and nobody has signed in or read them since. Until then nobody knows
    /// whether there are any: ask [`Self::reread_accounts`] after the unlock, not for a server.
    pub fn accounts_unreadable(&self) -> bool {
        lock(&self.inner.state).unreadable
    }

    /// **Reads the stored accounts again after a launch before the first unlock.** Does nothing when the start could read
    /// them, when somebody has signed in since, or while the store still cannot be read. Writes nothing but the one-time
    /// change of the old app's accounts. Returns whether an account is active afterwards.
    pub fn reread_accounts(&self) -> bool {
        let secrets = &*self.inner.host.secrets;
        if !self.accounts_unreadable() || crate::account::locked(secrets) {
            return self.accounts().signed_in();
        }
        crate::account::migrate_old_accounts(secrets);
        let list = AccountList::<MusicAccount>::load(secrets);
        // Before the source is built and before anybody hears of it: the first request may need them.
        self.header_desk().reread(secrets);
        {
            let mut state = lock(&self.inner.state);
            // Somebody else was faster (a second call, a sign-in).
            if !std::mem::take(&mut state.unreadable) {
                drop(state);
                return self.accounts().signed_in();
            }
        }
        if let Some(list) = list {
            self.take_stored(list, true);
        }
        self.own_headers_changed();
        self.accounts().signed_in()
    }

    /// The list as the store had it becomes the one in use.
    fn take_stored(&self, list: AccountList<MusicAccount>, ring: bool) {
        // The sign-in to a second server is gone; what it kept is not needed on the device any more.
        let secrets = &self.inner.host.secrets;
        for account in list.accounts() {
            let key = account.account_key().key();
            secrets.remove(&format!("droppedneedle.password|{key}"));
            secrets.remove(&format!("droppedneedle.token|{key}"));
        }
        self.set_accounts(Some(list), ring);
    }

    /// **"Verbindung prüfen"**: one round trip to the active account's server, timed and sorted.
    /// `NotSignedIn` as [`ConnectionCheck::Unauthorized`] when nobody is signed in.
    pub async fn check_connection(&self) -> swiftly_music::connection::ConnectionCheck {
        match self.active_source() {
            Some(source) => swiftly_music::connection::check_connection(&*source).await,
            None => swiftly_music::connection::ConnectionCheck::Unauthorized,
        }
    }

    /// Makes another existing account active (an unknown key changes nothing).
    pub fn switch_to(&self, key: &str) {
        let Some(mut list) = self.account_list() else {
            return;
        };
        let Some(target) = list
            .accounts()
            .iter()
            .find(|a| a.account_key().key() == key)
            .map(AccountEntry::account_key)
        else {
            return;
        };
        list.switch_to(&target);
        AccountList::save(&*self.inner.host.secrets, Some(&list));
        self.set_accounts(Some(list), true);
    }

    /// Signs one account out on this device: it leaves the list and the secret store; the next
    /// one becomes active, the last one leaves the app signed out. (The server-side session is
    /// not ended here.)
    pub fn sign_out(&self, key: &str) {
        let Some(list) = self.account_list() else {
            return;
        };
        let Some(target) = list
            .accounts()
            .iter()
            .find(|a| a.account_key().key() == key)
            .map(AccountEntry::account_key)
        else {
            return;
        };
        lock(&self.inner.state).expired.remove(key);
        let rest = list.removed(&target);
        AccountList::save(&*self.inner.host.secrets, rest.as_ref());
        // What the signed-out account left behind: its saved queue and the track details of it.
        // (Downloads stay: they are the person's music on this device.)
        self.store_for(&target).clear_queue();
        let _ = self
            .inner
            .host
            .store
            .remove(&crate::player::tracks_key(&target));
        let gone = list.accounts().iter().find(|a| a.account_key() == target);
        if let Some(gone) = gone {
            let others: Vec<String> = rest
                .iter()
                .flat_map(|l| l.accounts())
                .map(|a| a.server().to_owned())
                .collect();
            self.header_desk()
                .forget(&*self.inner.host.secrets, gone.server(), &others);
            self.own_headers_changed();
        }
        self.set_accounts(rest, true);
    }

    fn set_accounts(&self, list: Option<AccountList<MusicAccount>>, ring: bool) {
        // The active account did not change (another account left the list): its source and store
        // stay the very same objects, so a running player is not told "another account".
        let kept = {
            let state = lock(&self.inner.state);
            match (&state.accounts, &list, &state.source, &state.store) {
                (Some(old), Some(new), Some(source), Some(store))
                    if old.active() == new.active() =>
                {
                    Some((Arc::clone(source), Arc::clone(store)))
                }
                _ => None,
            }
        };
        let (source, store) = match kept {
            Some((source, store)) => (Some(source), Some(store)),
            None => {
                let source = list
                    .as_ref()
                    .and_then(|l| self.build_source(l.active()).ok());
                let store = source.as_ref().map(|s| self.store_for(&s.account()));
                // The remembered library is set before anything is loaded from the source.
                if let (Some(source), Some(store)) = (&source, &store) {
                    source.select_library(store.load_library());
                }
                (source, store)
            }
        };
        let mut state = lock(&self.inner.state);
        state.part = Arc::new(
            list.as_ref()
                .map(|l| part_of(l, &state.expired))
                .unwrap_or_default(),
        );
        state.accounts = list;
        state.source = source;
        state.store = store;
        drop(state);
        self.inner.favourites.clear();
        if ring {
            // Hearts this account set while its server was out of reach.
            self.flush_hearts();
            self.inner.bell.bump(&[ACCOUNTS_INDEX]);
        }
    }

    /// **A page heard from the server** (`error`: what it answered instead of the content). A
    /// refused sign-in is asked about once more (`check_login`), because one forbidden page is no
    /// expired sign-in; when the server confirms it, the account's row says `expired`. An answer
    /// on an account that is marked asks again too, so the mark goes once the server accepts the
    /// sign-in. Without a network nothing changes. Content (no `error`) also means the server is
    /// there: the hearts kept while it was out of reach go out. Call it outside any screen lock.
    pub(crate) fn login_seen(&self, source: &Arc<dyn MusicSource>, error: Option<&MusicError>) {
        if error.is_none() {
            self.flush_hearts();
        }
        let refused = error.is_some_and(|e| LoginStatus::from_error(e) == LoginStatus::Invalid);
        let key = source.account().key();
        {
            let mut state = lock(&self.inner.state);
            let marked = error.is_none() && state.expired.contains(&key);
            let current = state
                .source
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(s, source));
            if !(refused || marked) || !current || state.checking_login {
                return;
            }
            state.checking_login = true;
        }
        let core = self.clone();
        let source = Arc::clone(source);
        self.inner.host.spawner.spawn(Box::pin(async move {
            let status = source.check_login().await;
            core.login_checked(&source, &key, status);
        }));
    }

    fn login_checked(&self, source: &Arc<dyn MusicSource>, key: &str, status: LoginStatus) {
        {
            let mut state = lock(&self.inner.state);
            state.checking_login = false;
            // Signed in again or switched meanwhile: the answer is about an old sign-in.
            if !state
                .source
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(s, source))
            {
                return;
            }
            let changed = match status {
                LoginStatus::Invalid => state.expired.insert(key.to_owned()),
                LoginStatus::Valid => state.expired.remove(key),
                LoginStatus::Unknown => false,
            };
            if !changed {
                return;
            }
            let part = state
                .accounts
                .as_ref()
                .map(|l| part_of(l, &state.expired))
                .unwrap_or_default();
            state.part = Arc::new(part);
        }
        self.inner.bell.bump(&[ACCOUNTS_INDEX]);
    }

    pub(crate) fn store_for(&self, account: &AccountKey) -> Arc<AccountStore> {
        Arc::new(AccountStore::new(
            Arc::clone(&self.inner.host.store),
            self.inner.host.data_dir.join("accounts"),
            account,
        ))
    }

    /// The source of a stored account, built without any request.
    fn build_source(&self, account: &MusicAccount) -> Result<Arc<dyn MusicSource>, MusicError> {
        let transport = self.inner.transport.clone();
        match account {
            MusicAccount::Jellyfin {
                server,
                user_id,
                user_name,
                token,
                ..
            } => {
                let session = Session {
                    access_token: token.clone(),
                    user_id: user_id.clone(),
                    user_name: user_name.clone(),
                    server_url: server.clone(),
                    kind: swiftly_jellyfin::ServerKind::Jellyfin,
                };
                let source =
                    JellyfinMusic::from_session(transport, session, self.inner.config.clone())?;
                Ok(Arc::new(source))
            }
            MusicAccount::Subsonic {
                server,
                user,
                password,
                api_key,
                mode,
                ..
            } => {
                let mut credentials =
                    Credentials::new(server, user, password)?.with_mode((*mode).into());
                if let Some(key) = api_key {
                    credentials = credentials.with_api_key(key);
                }
                Ok(Arc::new(SubsonicMusic::new(SubsonicClient::new(
                    transport,
                    credentials,
                ))))
            }
        }
    }

    // ---- hearts

    /// Registers a screen that draws hearts. `on_heart(track id, on)` is called whenever ANY screen
    /// changed a track's heart (the album page and the player share one truth this way) and returns
    /// `false` once the screen is gone. It runs on the announcing thread, outside the announcer's
    /// locks, and must not announce itself.
    pub(crate) fn listen_hearts(
        &self,
        on_heart: impl Fn(&str, bool) -> bool + Send + Sync + 'static,
    ) {
        lock(&self.inner.hearts).push(Box::new(on_heart));
    }

    /// Tells every registered screen that the heart of `track_id` is `on` now (call outside any
    /// screen lock).
    pub(crate) fn announce_heart(&self, track_id: &str, on: bool) {
        lock(&self.inner.hearts).retain(|listener| listener(track_id, on));
    }

    /// As [`Self::listen_hearts`], for the hearts of albums, artists and playlists.
    pub(crate) fn listen_collection_hearts(
        &self,
        on_heart: impl Fn(&FavouriteTarget, bool) -> bool + Send + Sync + 'static,
    ) {
        lock(&self.inner.collection_hearts).push(Box::new(on_heart));
    }

    /// As [`Self::announce_heart`], for an album, artist or playlist.
    pub(crate) fn announce_collection_heart(&self, target: &FavouriteTarget, on: bool) {
        lock(&self.inner.collection_hearts).retain(|listener| listener(target, on));
    }

    // ---- playlists

    /// Registers a screen that lists playlists. `on_change` is called whenever a playlist was
    /// created, renamed, deleted or had songs added or removed, on ANY screen (after the server
    /// said yes); return `false` to unregister.
    pub(crate) fn listen_playlists(&self, on_change: impl Fn() -> bool + Send + Sync + 'static) {
        lock(&self.inner.playlist_listeners).push(Box::new(on_change));
    }

    /// Tells every registered screen that the server's playlists changed (call outside any
    /// screen lock).
    pub(crate) fn announce_playlists(&self) {
        lock(&self.inner.playlist_listeners).retain(|listener| listener());
    }

    /// Registers an open playlist page. `on_edit` is called with the playlist's id and its new name
    /// (`None`: deleted) after the server took an edit made on another screen; return `false` to
    /// unregister.
    pub(crate) fn listen_playlist_pages(
        &self,
        on_edit: impl Fn(&str, Option<&str>) -> bool + Send + Sync + 'static,
    ) {
        lock(&self.inner.playlist_page_listeners).push(Box::new(on_edit));
    }

    /// Tells every open playlist page that a playlist was renamed or (`None`) deleted (call outside
    /// any screen lock).
    pub(crate) fn announce_playlist_page(&self, id: &str, name: Option<&str>) {
        lock(&self.inner.playlist_page_listeners).retain(|listener| listener(id, name));
    }

    // ---- the chosen music library

    /// Registers a screen that shows lists of the server. `on_change` runs after another music
    /// library was chosen (outside any screen lock); return `false` to unregister.
    pub(crate) fn listen_library(&self, on_change: impl Fn() -> bool + Send + Sync + 'static) {
        lock(&self.inner.library_listeners).push(Box::new(on_change));
    }

    /// **Shows only one music library of the active account's server** (`None`: all of them):
    /// remembers the choice for this account and tells the start page, the library, the search and
    /// the car, which load again. The choice in use changes nothing. Call outside any screen lock.
    pub fn select_library(&self, id: Option<String>) {
        let (source, store) = {
            let state = lock(&self.inner.state);
            (state.source.clone(), state.store.clone())
        };
        let Some(source) = source else {
            return;
        };
        if source.selected_library() == id {
            return;
        }
        if let Some(store) = store {
            let _ = store.save_library(id.as_deref());
        }
        source.select_library(id);
        lock(&self.inner.library_listeners).retain(|listener| listener());
    }

    /// The server named its music libraries: a remembered choice it no longer has (or has as its
    /// only one) goes back to all of them. Call outside any screen lock.
    pub(crate) fn libraries_seen(&self, source: &Arc<dyn MusicSource>, all: &[MusicLibrary]) {
        let lost = !all.is_empty()
            && source
                .selected_library()
                .is_some_and(|chosen| all.len() == 1 || !all.iter().any(|l| l.id == chosen));
        let active = self.active_source();
        if lost && active.is_some_and(|s| Arc::ptr_eq(&s, source)) {
            self.select_library(None);
        }
    }

    /// Asks the server whether it still has the chosen music library ([`Self::libraries_seen`]).
    /// Without a choice nothing is asked; a failure changes nothing.
    pub(crate) fn check_library(&self, source: &Arc<dyn MusicSource>) {
        if source.selected_library().is_none() {
            return;
        }
        let core = self.clone();
        let source = Arc::clone(source);
        self.inner.host.spawner.spawn(Box::pin(async move {
            if let Ok(all) = source.libraries().await {
                core.libraries_seen(&source, &all);
            }
        }));
    }

    // ---- downloads

    /// **Where every download stands**, for the buttons and rows of the screens.
    pub fn downloads(&self) -> Arc<DownloadSnapshot> {
        Arc::clone(&lock(&self.inner.downloads))
    }

    /// Registers a screen that shows download states; `on_change` runs after every change (outside
    /// the announcer's locks) and returns `false` once the screen is gone.
    pub(crate) fn listen_downloads(&self, on_change: impl Fn() -> bool + Send + Sync + 'static) {
        lock(&self.inner.download_listeners).push(Box::new(on_change));
    }

    /// The manager's host publishes the new picture (call outside any screen lock): the
    /// screens are told, and the `downloads` part rings when it differs from the last one.
    pub(crate) fn publish_downloads(&self, snapshot: DownloadSnapshot) {
        {
            let mut held = lock(&self.inner.downloads);
            if **held == snapshot {
                return;
            }
            *held = Arc::new(snapshot);
        }
        lock(&self.inner.download_listeners).retain(|listener| listener());
        self.inner.bell.bump(&[DOWNLOADS_INDEX]);
    }

    /// The manager's host registers itself for the screens' requests (one at a time; a new one
    /// replaces the old).
    pub(crate) fn set_download_handler(
        &self,
        handler: impl Fn(DownloadRequest) -> bool + Send + Sync + 'static,
    ) {
        *lock(&self.inner.download_handler) = Some(Arc::new(handler));
    }

    /// **A screen asks for a download or its removal.** Goes to the manager's host; `false` when
    /// there is none (nothing happens then). Call outside any screen lock: the host answers by
    /// publishing the new states, which rings the screens back.
    pub fn request_download(&self, request: DownloadRequest) -> bool {
        let handler = lock(&self.inner.download_handler).clone();
        let Some(handler) = handler else {
            return false;
        };
        let alive = handler(request);
        if !alive {
            let mut slot = lock(&self.inner.download_handler);
            if slot.as_ref().is_some_and(|h| Arc::ptr_eq(h, &handler)) {
                *slot = None;
            }
        }
        alive
    }

    // ---- what plays

    /// The id of the song the player holds, playing or paused.
    pub(crate) fn playing(&self) -> Option<String> {
        lock(&self.inner.playing).track_id.clone()
    }

    /// Registers a screen that marks the running song; `on_change` runs after every change (outside
    /// the announcer's locks) and returns `false` once the screen is gone.
    pub(crate) fn listen_playing(&self, on_change: impl Fn() -> bool + Send + Sync + 'static) {
        lock(&self.inner.playing_listeners).push(Box::new(on_change));
    }

    /// The player `by` holds another song now, or none (call outside any screen lock and any lock of
    /// the player). `song` is asked under the lock, so the last word is the player's last state, not
    /// the slowest thread's. "None" counts from the player that named the song only: one that ends
    /// after an account switch must not take the mark from the new one.
    pub(crate) fn publish_playing(&self, by: usize, song: impl FnOnce() -> Option<String>) {
        {
            let mut held = lock(&self.inner.playing);
            let track_id = song();
            if track_id.is_none() && held.by != by {
                return;
            }
            // Two accounts of one server know a song by the same id: it is the new player's then.
            held.by = by;
            if held.track_id == track_id {
                return;
            }
            held.track_id = track_id;
        }
        lock(&self.inner.playing_listeners).retain(|listener| listener());
    }

    /// The user asks for music that the server has to be asked for first. Every older wish that
    /// still waits is over with this one; see [`Self::still_wished`].
    pub(crate) fn wish_play(&self) -> PlayWish {
        PlayWish {
            number: self.newest_wish(),
            account: self.active_source().map(|s| s.account()),
        }
    }

    /// The number of a new wish, for whoever keeps the account themselves. Takes no lock.
    pub(crate) fn newest_wish(&self) -> u64 {
        self.inner.plays.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Whether nothing newer was started or asked for since the wish `number`. Takes no lock.
    pub(crate) fn is_newest_wish(&self, number: u64) -> bool {
        self.inner.plays.load(Ordering::SeqCst) == number
    }

    /// Whether the user still waits for `wish`: nothing newer was started or asked for since, on
    /// any page, and the account is the same.
    pub(crate) fn still_wished(&self, wish: &PlayWish) -> bool {
        self.is_newest_wish(wish.number)
            && self.active_source().map(|s| s.account()) == wish.account
    }

    /// The player takes a new queue from a page, a tile or a mix.
    pub(crate) fn note_play(&self) {
        self.inner.plays.fetch_add(1, Ordering::SeqCst);
    }

    /// Registers a screen that orders by what was played on this device; `on_change` must only
    /// start its work, it runs inside the tap that plays.
    pub(crate) fn listen_recent(&self, on_change: impl Fn() -> bool + Send + Sync + 'static) {
        lock(&self.inner.recent_listeners).push(Box::new(on_change));
    }

    /// The device's recent list has a new first entry (call outside any screen lock).
    pub(crate) fn announce_recent(&self) {
        lock(&self.inner.recent_listeners).retain(|listener| listener());
    }

    // ---- cover tints

    /// **A cover was decoded** (`width * height` RGBA pixels, any size): computes its tint once,
    /// remembers it under `url` and rings the `tints` part. A cover seen before costs nothing and
    /// rings nothing. `None` if the buffer does not fit the size.
    pub fn cover_seen(
        &self,
        url: &str,
        rgba: &[u8],
        width: usize,
        height: usize,
    ) -> Option<CoverTint> {
        let mut state = lock(&self.inner.state);
        if let Some(known) = state.tints.remembered(url) {
            return Some(*known);
        }
        let tint = state.tints.tint_for(url, rgba, width, height)?;
        drop(state);
        self.inner.bell.bump(&[TINTS_INDEX]);
        Some(tint)
    }

    /// The remembered tint of a cover, `None` if it was never seen.
    pub fn tint(&self, url: &str) -> Option<CoverTint> {
        lock(&self.inner.state).tints.remembered(url).copied()
    }

    // ---- change notification

    /// The version of the core; every change moves it.
    pub fn version(&self) -> u64 {
        self.inner.bell.version()
    }

    /// Waits until the core is newer than `seen`; the answer names the parts ([`part`]) that
    /// changed after `seen`.
    pub fn changed(&self, seen: u64) -> Changed {
        self.inner.bell.changed(seen)
    }

    /// What was learned about `server` (`true` = a Swiftly Engine); `None` = not asked yet.
    pub(crate) fn engine_known(&self, server: &str) -> Option<bool> {
        lock(&self.inner.engine_known).get(server).copied()
    }

    /// Remembers the answer for `server`.
    pub(crate) fn set_engine_known(&self, server: &str, engine: bool) {
        lock(&self.inner.engine_known).insert(server.to_owned(), engine);
    }

    pub(crate) fn inner(&self) -> &Arc<Inner<T>> {
        &self.inner
    }
}

/// The tint cache with the one tint that has no picture: Lieblingssongs, in the app's accent
/// (`accent.selection`, #50D5DA).
fn seeded_tints() -> TintCache {
    let mut tints = TintCache::new();
    let pixels: Vec<u8> = [80, 213, 218, 255].repeat(16);
    let _ = tints.tint_for(crate::view::FAVOURITES_TINT_KEY, &pixels, 4, 4);
    tints
}

/// The account circle is 34 pt; three times that, so it is sharp on every phone.
const ACCOUNT_IMAGE_PX: i64 = 120;

fn part_of(list: &AccountList<MusicAccount>, expired: &HashSet<String>) -> AccountsPart {
    let active = list.active().account_key().key();
    AccountsPart {
        rows: list
            .accounts()
            .iter()
            .map(|a| AccountRow {
                key: a.account_key().key(),
                user_name: a.user_name().to_owned(),
                server_name: a.server_name().to_owned(),
                server_description: a.server_description().to_owned(),
                kind: a.kind(),
                service: a.service(),
                active: a.account_key().key() == active,
                image_url: a.image_url(ACCOUNT_IMAGE_PX),
                expired: expired.contains(&a.account_key().key()),
            })
            .collect(),
    }
}
