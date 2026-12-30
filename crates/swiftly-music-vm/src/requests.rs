//! **`RequestsVm`: asking for music the library lacks**, over the Swiftly Engine the account is
//! signed in to. It searches the catalogue, opens artists and albums of it, sends a request with one
//! tap, follows every request with one status per key, lists the account's own requests and, for a
//! manager, those that wait for approval.
//!
//! Everything runs with the token of the signed-in account. Without an Engine (Jellyfin, Navidrome),
//! with requests switched off or without the right to ask, [`RequestsPart::availability`] is `Off`,
//! every seam answers "nothing" and no screen shows a part of it.
//!
//! Requests are read again every [`POLL_SECONDS`] seconds, only while a page is open
//! ([`RequestsIntent::PageOpened`], an open artist or album) and only while one of them may still
//! change. When something came into the library [`RequestsPart::library_changes`] moves; the host then
//! asks the library again.

mod state;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_engine_music::{
    AlbumHit, AlbumPage, ArtistDiscography, ArtistHit, CatalogSearch, CoverSize, EngineMusicError,
    ErrorCode, MusicRequest, NewRelease, RequestFilter, RequestKind, RequestState, TrackHit,
    split_releases,
};
use swiftly_l10n::error_text::readable_error;
use swiftly_l10n::{Locale, Translator};
use swiftly_music::library::SEARCH_DEBOUNCE;
use swiftly_music::time_format;
use swiftly_net::{ErrorKind, HttpTransport};
use swiftly_runtime::bell::Changed;

use crate::artist::{Fetched, MissingRelease, MissingReleases};
use crate::cell::Cell;
use crate::core::MusicCore;
use crate::engine_missing::{EngineLink, artist_beyond_library};
use crate::host::Sleeper;
use crate::outside::{
    BoxFuture, OutsideAlbum, OutsideArtist, OutsideItem, OutsideKind, OutsideNewReleases,
    OutsideSearch, OutsideSection, OutsideTrack,
};
use state::{
    Access, Event, Known, Lists, Load, Open, Search, Standing, State, Why, key_of, mbid_of, reduce,
    searchable,
};

/// Bits of the parts of [`RequestsVm`].
pub mod requests_part {
    /// Everything: availability, search, pages, statuses, lists.
    pub const VIEW: u32 = 1;
}

/// The seconds between two looks at the requests while a page is open.
pub const POLL_SECONDS: f64 = 20.0;
/// How long a search waits for the one before it to end, per look.
const TURN_SECONDS: f64 = 0.2;
/// How many requests a list holds.
const LIST_MAX: u32 = 100;
/// How many single requests of others one look asks for.
const FOLLOW_MAX: usize = 10;
/// The longest pause (seconds) after which a page asks again by itself.
const WAIT_MAX: u64 = 30;
/// The same for Start, whose other rails wait for the answer.
const START_WAIT_MAX: u64 = 5;
/// The window of "Neu erschienen".
const NEW_RELEASE_DAYS: u32 = 90;
/// How many new releases the start page gets.
const NEW_RELEASES_SHOWN: u32 = 12;

/// Whether the account can ask for music.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestsAvailability {
    /// Not found out yet: show nothing.
    Unknown,
    /// No Swiftly Engine, no music requests on it, or no right to ask: show nothing.
    Off,
    /// The account may ask.
    On {
        /// It may approve and decline the requests of everybody.
        manage: bool,
        /// Its requests start without anybody's approval.
        auto_approve: bool,
        /// How many requests it may make within `quota_days`; `None`: no limit.
        quota: Option<u32>,
        /// The days the limit counts over.
        quota_days: u32,
    },
}

/// Where the request for one item stands.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RequestStatus {
    /// Not asked for.
    #[default]
    Idle,
    /// The request is on its way.
    Sending,
    /// Waits for approval.
    Pending,
    /// Approved, not started yet.
    Approved,
    /// Being fetched.
    Processing,
    /// A part is in the library.
    PartiallyAvailable,
    /// In the library.
    Available,
    /// Refused by a manager.
    Declined {
        /// Why, if the manager wrote something.
        reason: Option<String>,
    },
    /// It did not work, on the server or on the way there.
    Failed {
        /// Why, in words.
        reason: Option<String>,
    },
    /// Somebody else asked for it already.
    AskedByOther,
    /// The account's limit is used up.
    QuotaReached,
}

/// The status of one item, by key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestItemState {
    /// `artist:<mbid>` / `album:<mbid>` / `track:<mbid>`.
    pub key: String,
    /// Where it stands.
    pub status: RequestStatus,
    /// The status in words ("Wartet auf Freigabe").
    pub label: String,
    /// The reason or the explanation under it.
    pub detail: Option<String>,
    /// Whether a tap asks (again).
    pub can_request: bool,
}

/// The catalogue search as one enum.
#[derive(Debug, Clone, PartialEq)]
pub enum RequestsSearch {
    /// Nothing typed.
    Idle,
    /// On its way; the hits of the term before stay under it.
    Searching {
        /// The term.
        term: String,
        /// The hits still shown.
        previous: Option<OutsideHits>,
    },
    /// Hits.
    Results {
        /// The term.
        term: String,
        /// The hits.
        hits: OutsideHits,
    },
    /// Nothing found.
    Empty {
        /// The term.
        term: String,
        /// The sentence.
        message: String,
    },
    /// The search failed.
    Error {
        /// The term.
        term: String,
        /// What went wrong, in words.
        message: String,
        /// The button.
        retry_label: String,
    },
}

/// The hits of a catalogue search: artists, then albums, then songs. What the library holds is in it
/// too, marked with [`OutsideItem::in_library`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OutsideHits {
    /// "Künstler".
    pub artists_title: String,
    /// Artists.
    pub artists: Vec<OutsideItem>,
    /// "Alben".
    pub albums_title: String,
    /// Albums, singles and EPs.
    pub albums: Vec<OutsideItem>,
    /// "Songs".
    pub songs_title: String,
    /// Songs.
    pub songs: Vec<OutsideItem>,
}

/// One open artist page.
#[derive(Debug, Clone, PartialEq)]
pub struct OutsideArtistPage {
    /// The key it was opened with.
    pub key: String,
    /// What it shows.
    pub screen: OutsideArtistScreen,
}

/// The artist page as one enum.
// One value per open page: boxing it would only add indirection for the host.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum OutsideArtistScreen {
    /// Placeholders.
    Loading,
    /// The page.
    Loaded {
        /// The artist.
        artist: OutsideArtist,
    },
    /// Loading failed; opening it again tries again.
    Error {
        /// What went wrong, in words.
        message: String,
        /// The button.
        retry_label: String,
    },
}

/// One open album page.
#[derive(Debug, Clone, PartialEq)]
pub struct OutsideAlbumPage {
    /// The key it was opened with.
    pub key: String,
    /// What it shows.
    pub screen: OutsideAlbumScreen,
}

/// The album page as one enum.
// One value per open page: boxing it would only add indirection for the host.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum OutsideAlbumScreen {
    /// Placeholders.
    Loading,
    /// The page.
    Loaded {
        /// The album.
        album: OutsideAlbum,
    },
    /// Loading failed; opening it again tries again.
    Error {
        /// What went wrong, in words.
        message: String,
        /// The button.
        retry_label: String,
    },
}

/// The way from a song nobody fetches alone to its album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumSearch {
    /// The button.
    pub label: String,
    /// What to search for ([`RequestsIntent::SetTerm`]).
    pub term: String,
}

/// One request in a list.
#[derive(Debug, Clone, PartialEq)]
pub struct RequestRow {
    /// The request's id (what withdraw, approve and decline take).
    pub id: String,
    /// The item's key (what the open and request intents take).
    pub key: String,
    /// What was asked for.
    pub kind: OutsideKind,
    /// The title (of an artist: the name).
    pub title: String,
    /// The artist.
    pub line: Option<String>,
    /// The cover or the artist's picture; loading it needs [`RequestsPart::image_auth`].
    pub image_url: Option<String>,
    /// Where it stands.
    pub status: RequestStatus,
    /// The status in words.
    pub label: String,
    /// Why it was declined or failed.
    pub detail: Option<String>,
    /// How far it is loaded, 0 to 100, for a bar. `None` where the server cannot tell: then only
    /// the words stand there.
    pub percent: Option<u8>,
    /// The server fetches whole albums only: a button that searches for the song's album.
    pub album_search: Option<AlbumSearch>,
    /// When it was made, in milliseconds since 1970.
    pub created_at: Option<i64>,
    /// The person can take it back (own, not approved yet).
    pub can_withdraw: bool,
    /// The person can approve or decline it.
    pub can_decide: bool,
    /// A tap asks for it again.
    pub can_retry: bool,
    /// Something is being done with it right now.
    pub busy: bool,
    /// Who asked, by name. `None` where the server does not say: to an account that may not
    /// approve, for a deleted account, and on an older Engine.
    pub person: Option<String>,
}

/// The lists of requests as one enum.
#[derive(Debug, Clone, PartialEq)]
pub enum RequestLists {
    /// Placeholders.
    Loading,
    /// The lists.
    Loaded {
        /// "Meine Anfragen", newest first.
        mine: Vec<RequestRow>,
        /// "Wartet auf Freigabe": the requests of everybody, for a manager; empty otherwise.
        waiting: Vec<RequestRow>,
    },
    /// Loading failed.
    Error {
        /// What went wrong, in words.
        message: String,
        /// The button.
        retry_label: String,
    },
}

/// Something that came into the library, for a hint shown once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestArrival {
    /// The item's key: opening it brings the library's id where `library_id` is missing.
    pub key: String,
    /// What it is.
    pub kind: OutsideKind,
    /// The title.
    pub title: String,
    /// The artist.
    pub line: Option<String>,
    /// The cover (of a song: its album's) or the artist's picture; loading it needs
    /// [`RequestsPart::image_auth`]. `None` for a song whose album nobody named.
    pub image_url: Option<String>,
    /// The library's id of the album or artist, if a page of the catalogue said it; `None` for a
    /// song.
    pub library_id: Option<String>,
}

/// The one part of the view model.
#[derive(Debug, Clone, PartialEq)]
pub struct RequestsPart {
    /// Whether anything of this may show.
    pub availability: RequestsAvailability,
    /// The `Authorization` value every picture address of this part wants.
    pub image_auth: Option<String>,
    /// The address those pictures stand below: `image_auth` goes nowhere else.
    pub image_base: Option<String>,
    /// The catalogue search.
    pub search: RequestsSearch,
    /// The open artist pages, in the order they were opened.
    pub artists: Vec<OutsideArtistPage>,
    /// The open album pages, in the order they were opened.
    pub albums: Vec<OutsideAlbumPage>,
    /// Every item that is not plain "not asked for", by key.
    pub states: Vec<RequestItemState>,
    /// The lists of requests.
    pub lists: RequestLists,
    /// "Meine Anfragen".
    pub mine_title: String,
    /// "Wartet auf Freigabe".
    pub waiting_title: String,
    /// "Noch nichts angefragt.", for an empty list.
    pub empty_text: String,
    /// "Anfragen", the button of an item that was not asked for.
    pub request_label: String,
    /// "Zurückziehen".
    pub withdraw_label: String,
    /// "Freigeben".
    pub approve_label: String,
    /// "Ablehnen".
    pub decline_label: String,
    /// What came into the library and was not dismissed yet.
    pub arrivals: Vec<RequestArrival>,
    /// Moves whenever the library gained something: ask Start, library and search again.
    pub library_changes: u64,
    /// A sentence about something that did not work, until dismissed.
    pub notice: Option<String>,
}

impl RequestsPart {
    /// Whether any part of asking for music may show.
    pub fn is_on(&self) -> bool {
        matches!(self.availability, RequestsAvailability::On { .. })
    }

    /// The status of `key` (`Idle` for one that was not asked for).
    pub fn state_of(&self, key: &str) -> RequestStatus {
        self.states
            .iter()
            .find(|s| s.key == key)
            .map(|s| s.status.clone())
            .unwrap_or_default()
    }
}

/// What a screen sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestsIntent {
    /// Find out (again) whether the account may ask: when the app opens or comes back, and after an
    /// account change.
    Check,
    /// The search field changed.
    SetTerm {
        /// Its text.
        text: String,
    },
    /// Search the same term again.
    RetrySearch,
    /// A page that shows statuses or the lists came up: the requests are followed while it is open.
    PageOpened,
    /// That page is gone.
    PageClosed,
    /// Read the requests now (pull to refresh, "Erneut versuchen").
    Refresh,
    /// Open an artist of the catalogue (again after a failure).
    OpenArtist {
        /// The artist's key.
        key: String,
    },
    /// The artist page is gone.
    CloseArtist {
        /// The artist's key.
        key: String,
    },
    /// Open an album of the catalogue (again after a failure).
    OpenAlbum {
        /// The album's key.
        key: String,
    },
    /// The album page is gone.
    CloseAlbum {
        /// The album's key.
        key: String,
    },
    /// "Try again" on an open artist or album page that failed. The view stays counted once.
    RetryPage {
        /// The key of the page.
        key: String,
    },
    /// The app came to the front or left it. In the back nothing is followed.
    Foreground {
        /// Whether it is in front now.
        front: bool,
    },
    /// Ask for an artist, an album or a song, also again after a refusal or a failure.
    Request {
        /// The item's key.
        key: String,
    },
    /// Take a request back that waits for approval.
    Withdraw {
        /// The request's id.
        id: String,
    },
    /// Approve a request (managers).
    Approve {
        /// The request's id.
        id: String,
    },
    /// Decline a request (managers).
    Decline {
        /// The request's id.
        id: String,
        /// Why, shown to the person who asked.
        reason: Option<String>,
    },
    /// Close the notice.
    DismissNotice,
    /// The hint about an arrival was seen.
    DismissArrival {
        /// The item's key.
        key: String,
    },
}

/// Why nothing can be asked right now.
enum Blocked {
    /// Not on this server or not for this account.
    Off,
    /// The account changed meanwhile.
    Stale,
    /// The server did not say.
    Failed(EngineMusicError),
}

struct Live {
    state: State,
    /// The account the state belongs to.
    account: Option<String>,
    /// Moves with the account: what was fetched for another one is dropped.
    epoch: u64,
    /// Moves with every change of the search field.
    typed: u64,
    /// Moves with every search of the library's search page.
    page_search: u64,
    /// A catalogue search is on its way: there is never a second one.
    searching: bool,
    /// The open pages the host told about.
    pages: u32,
    /// Moves when following starts or ends.
    follow: u64,
    following: bool,
    /// Moves with every read of the lists and every change made here: an older answer is dropped.
    listing: u64,
    /// The app is in front.
    front: bool,
    /// Where the next look at the requests of others starts, when they are more than one look takes.
    follow_from: usize,
    /// The open pages that ask again because the network is back; `true` when it went and came once
    /// more meanwhile.
    catching_up: HashMap<String, bool>,
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    sleeper: Arc<dyn Sleeper>,
    translator: Translator,
    live: Mutex<Live>,
    cell: Cell<RequestsPart>,
}

/// The view model. Cheap to clone; clones share everything.
pub struct RequestsVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for RequestsVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

/// The right to have the one catalogue search on its way; given back when dropped.
struct SearchTurn<T: HttpTransport + 'static>(RequestsVm<T>);

impl<T: HttpTransport + 'static> Drop for SearchTurn<T> {
    fn drop(&mut self) {
        self.0.live().searching = false;
    }
}

impl<T: HttpTransport + 'static> RequestsVm<T> {
    /// A view model over the core; send [`RequestsIntent::Check`] when the app opens.
    pub fn new(core: MusicCore<T>, locale: Locale, sleeper: Arc<dyn Sleeper>) -> Self {
        let translator = Translator::new(locale);
        let live = Live {
            state: State::default(),
            account: None,
            epoch: 0,
            typed: 0,
            page_search: 0,
            searching: false,
            pages: 0,
            follow: 0,
            following: false,
            listing: 0,
            front: true,
            follow_from: 0,
            catching_up: HashMap::new(),
        };
        let cell = Cell::new(build_part::<T>(&translator, &live.state, None));
        let vm = Self {
            shell: Arc::new(Shell {
                core,
                sleeper,
                translator,
                live: Mutex::new(live),
                cell,
            }),
        };
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_network(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.network_back();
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

    /// What the screens show now.
    pub fn part(&self) -> Arc<RequestsPart> {
        self.shell.cell.get()
    }

    /// The version; moves with every change.
    pub fn version(&self) -> u64 {
        self.shell.cell.version()
    }

    /// Waits until the version is newer than `seen`.
    pub fn changed(&self, seen: u64) -> Changed {
        self.shell.cell.changed(seen)
    }

    // ---- intents

    /// Takes what a screen wants. Returns at once; the part changes when something happens.
    pub fn send(&self, intent: RequestsIntent) {
        // The state must belong to the active account before anything goes into it.
        let _ = self.link();
        match intent {
            RequestsIntent::Check => {
                let me = self.clone();
                self.spawn(async move {
                    let _ = me.ask_rights().await;
                });
            }
            RequestsIntent::SetTerm { text } => self.set_term(&text),
            RequestsIntent::RetrySearch => {
                let term = self.live().state.search.term().to_owned();
                self.set_term(&term);
            }
            RequestsIntent::PageOpened => {
                self.live().pages += 1;
                self.steer_following();
            }
            RequestsIntent::PageClosed => {
                {
                    let mut live = self.live();
                    live.pages = live.pages.saturating_sub(1);
                }
                self.steer_following();
            }
            RequestsIntent::Refresh => {
                self.step(Event::ListsAgain);
                let me = self.clone();
                self.spawn(async move { me.read_lists().await });
            }
            RequestsIntent::OpenArtist { key } => {
                let mbid = mbid_of(&key).to_owned();
                self.step(Event::ArtistOpened(mbid.clone()));
                self.steer_following();
                let me = self.clone();
                self.spawn(async move { me.load_artist(mbid).await });
            }
            RequestsIntent::CloseArtist { key } => {
                self.step(Event::ArtistClosed(mbid_of(&key).to_owned()));
                self.steer_following();
            }
            RequestsIntent::OpenAlbum { key } => {
                let mbid = mbid_of(&key).to_owned();
                self.step(Event::AlbumOpened(mbid.clone()));
                self.steer_following();
                let me = self.clone();
                self.spawn(async move { me.load_album(mbid).await });
            }
            RequestsIntent::CloseAlbum { key } => {
                self.step(Event::AlbumClosed(mbid_of(&key).to_owned()));
                self.steer_following();
            }
            RequestsIntent::RetryPage { key } => {
                let mbid = mbid_of(&key).to_owned();
                let me = self.clone();
                if key == key_of(RequestKind::Artist, &mbid) {
                    self.step(Event::ArtistRetried(mbid.clone()));
                    self.spawn(async move { me.load_artist(mbid).await });
                } else {
                    self.step(Event::AlbumRetried(mbid.clone()));
                    self.spawn(async move { me.load_album(mbid).await });
                }
            }
            RequestsIntent::Foreground { front } => {
                self.live().front = front;
                self.steer_following();
            }
            RequestsIntent::Request { key } => {
                let me = self.clone();
                let asking = self.ask(key);
                me.spawn(async move {
                    asking.await;
                });
            }
            RequestsIntent::Withdraw { id } => self.act(id, Action::Withdraw),
            RequestsIntent::Approve { id } => self.act(id, Action::Approve),
            RequestsIntent::Decline { id, reason } => self.act(id, Action::Decline(reason)),
            RequestsIntent::DismissNotice => self.step(Event::DismissNotice),
            RequestsIntent::DismissArrival { key } => self.step(Event::DismissArrival(key)),
        }
    }

    fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) {
        self.shell.core.inner().host.spawner.spawn(Box::pin(task));
    }

    // ---- the state

    /// One step of the state and the new part.
    fn step(&self, event: Event) {
        reduce(&mut self.live().state, event);
        self.rebuild();
    }

    /// One step with something that was fetched; dropped when the account changed meanwhile. Returns
    /// whether it counted.
    fn apply(&self, epoch: u64, event: Event) -> bool {
        let gained = {
            let mut live = self.live();
            if live.epoch != epoch {
                return false;
            }
            let before = live.state.library_changes;
            reduce(&mut live.state, event);
            live.state.library_changes != before
        };
        self.rebuild();
        if gained {
            self.reload_pages();
        }
        true
    }

    fn rebuild(&self) {
        let live = self.live();
        let link = EngineLink::for_active(&self.shell.core);
        // Between an account change and the first call for the new account nothing of the old one shows.
        let part = if link.as_ref().map(|l| &l.account) == live.account.as_ref() {
            build_part(&self.shell.translator, &live.state, link.as_deref())
        } else {
            build_part::<T>(&self.shell.translator, &State::default(), None)
        };
        self.shell.cell.put(part);
    }

    /// The Engine link of the active account. A new account starts with an empty state.
    fn link(&self) -> (Option<Arc<EngineLink<T>>>, u64) {
        // Read under the lock: of two calls around an account change the later one must win.
        let mut live = self.live();
        let link = EngineLink::for_active(&self.shell.core);
        let account = link.as_ref().map(|l| l.account.clone());
        if live.account != account {
            live.account = account;
            live.epoch += 1;
            live.typed += 1;
            live.listing += 1;
            live.state = State::default();
        }
        if link.is_none() {
            live.state.access = Access::Off;
        }
        let epoch = live.epoch;
        drop(live);
        (link, epoch)
    }

    /// The link when the account may ask for music; asks the server the first time.
    async fn ready(&self) -> Result<(Arc<EngineLink<T>>, u64), Blocked> {
        let (link, epoch) = self.link();
        let Some(link) = link else {
            self.rebuild();
            return Err(Blocked::Off);
        };
        let access = self.live().state.access;
        match access {
            Access::On(_) => Ok((link, epoch)),
            Access::Off => Err(Blocked::Off),
            Access::Unknown => self.ask_rights().await,
        }
    }

    /// Asks the server what the account may do.
    async fn ask_rights(&self) -> Result<(Arc<EngineLink<T>>, u64), Blocked> {
        let (link, epoch) = self.link();
        self.rebuild();
        let Some(link) = link else {
            return Err(Blocked::Off);
        };
        let access = match link.is_engine().await {
            Err(error) => return Err(Blocked::Failed(error)),
            Ok(false) => Access::Off,
            Ok(true) => match link.api.rights().await {
                Ok(rights) if rights.can_request() => Access::On(rights),
                Ok(_)
                | Err(
                    EngineMusicError::NotSetUp
                    | EngineMusicError::NotFound
                    | EngineMusicError::Forbidden,
                ) => Access::Off,
                Err(error) => return Err(Blocked::Failed(error)),
            },
        };
        if !self.apply(epoch, Event::Access(access)) {
            return Err(Blocked::Stale);
        }
        match access {
            Access::On(_) => Ok((link, epoch)),
            _ => Err(Blocked::Off),
        }
    }

    // ---- searching

    fn set_term(&self, text: &str) {
        let term = searchable(text);
        let typed = {
            let mut live = self.live();
            let before = live.state.search.clone();
            reduce(&mut live.state, Event::Typed(term.clone()));
            if live.state.search == before {
                None
            } else {
                live.typed += 1;
                Some(live.typed)
            }
        };
        self.rebuild();
        if let Some(typed) = typed.filter(|_| !term.is_empty()) {
            let me = self.clone();
            self.spawn(async move { me.search_typed(term, typed).await });
        }
    }

    async fn search_typed(&self, term: String, typed: u64) {
        self.shell
            .sleeper
            .sleep(SEARCH_DEBOUNCE.as_secs_f64())
            .await;
        if self.live().typed != typed {
            return;
        }
        let (link, epoch) = match self.ready().await {
            Ok(ready) => ready,
            Err(Blocked::Stale) => return,
            Err(Blocked::Off) => {
                self.step(Event::Typed(String::new()));
                return;
            }
            Err(Blocked::Failed(error)) => {
                let epoch = self.live().epoch;
                self.apply(
                    epoch,
                    Event::Searched {
                        term,
                        result: Err(error),
                    },
                );
                return;
            }
        };
        let result = self
            .search_in_turn(&link, &term, |live| live.typed == typed)
            .await;
        let Some(result) = result else { return };
        self.apply(epoch, Event::Searched { term, result });
    }

    /// One catalogue search in its turn; `None` once `wanted` says no. When the Engine says "too fast"
    /// the turn is given back only after the pause it asked for, so the next search waits that long.
    async fn search_in_turn(
        &self,
        link: &EngineLink<T>,
        term: &str,
        wanted: impl Fn(&Live) -> bool,
    ) -> Option<Result<CatalogSearch, EngineMusicError>> {
        let turn = self.search_turn(wanted).await?;
        let result = link.api.search(term).await;
        if let Err(EngineMusicError::RateLimited { retry_after }) = &result {
            let pause = self.shell.sleeper.sleep(pause_seconds(*retry_after));
            self.spawn(async move {
                pause.await;
                drop(turn);
            });
        }
        Some(result)
    }

    /// Waits until no other catalogue search is on its way; `None` once `wanted` says no.
    async fn search_turn(&self, wanted: impl Fn(&Live) -> bool) -> Option<SearchTurn<T>> {
        loop {
            {
                let mut live = self.live();
                if !wanted(&live) {
                    return None;
                }
                if !live.searching {
                    live.searching = true;
                    drop(live);
                    return Some(SearchTurn(self.clone()));
                }
            }
            self.shell.sleeper.sleep(TURN_SECONDS).await;
        }
    }

    /// The catalogue's hits for the library's search page: artists, albums, then songs the library
    /// does not hold. A newer search of that page ends an older one.
    async fn search_for_page(&self, term: String, run: u64) -> Vec<OutsideItem> {
        let Ok((link, epoch)) = self.ready().await else {
            return Vec::new();
        };
        let wanted = |live: &Live| live.page_search == run;
        let mut result = self.search_in_turn(&link, &term, wanted).await;
        // The page has no word for "too fast" and nothing to tap: it asks once more by itself.
        if let Some(Err(EngineMusicError::RateLimited { retry_after })) = &result
            && retry_after.is_none_or(|secs| secs <= WAIT_MAX)
        {
            result = self.search_in_turn(&link, &term, wanted).await;
        }
        let hits = match result {
            Some(Ok(hits)) => hits,
            Some(Err(error @ EngineMusicError::NotSetUp)) => {
                self.apply(epoch, Event::ListsFailed(error));
                return Vec::new();
            }
            _ => return Vec::new(),
        };
        let items: Vec<OutsideItem> = hits
            .artists
            .iter()
            .map(|a| artist_item(&link, a))
            .chain(
                hits.albums
                    .iter()
                    .map(|a| album_item(&link, a, CoverSize::Small)),
            )
            .chain(hits.tracks.iter().map(|t| track_item(&link, t)))
            .filter(|i| !i.in_library)
            .collect();
        if self.apply(epoch, Event::Seen(hits)) {
            items
        } else {
            Vec::new()
        }
    }

    // ---- pages

    /// The network is back: every open page asks again and keeps what it shows meanwhile. The host
    /// closes a page as soon as another one covers it, so these are the ones on the screen.
    fn network_back(&self) {
        let _ = self.link();
        let open: Vec<(RequestKind, String)> = {
            let live = self.live();
            let artists = live.state.artists.iter();
            let albums = live.state.albums.iter();
            artists
                .map(|p| (RequestKind::Artist, p.mbid.clone()))
                .chain(albums.map(|p| (RequestKind::Album, p.mbid.clone())))
                .collect()
        };
        for (kind, mbid) in open {
            let key = key_of(kind, &mbid);
            {
                let mut live = self.live();
                if let Some(again) = live.catching_up.get_mut(&key) {
                    *again = true;
                    continue;
                }
                live.catching_up.insert(key.clone(), false);
            }
            let me = self.clone();
            self.spawn(async move {
                loop {
                    let came = match kind {
                        RequestKind::Artist => me.artist_came(mbid.clone()).await,
                        _ => me.album_came(mbid.clone()).await,
                    };
                    if me.caught_up(&key, came) {
                        return;
                    }
                }
            });
        }
    }

    /// The page `key` asked again. Whether that is all: a request that failed while the network went
    /// and came once more is repeated.
    fn caught_up(&self, key: &str, came: bool) -> bool {
        let mut live = self.live();
        let again = !came && live.catching_up.get(key).copied().unwrap_or(false);
        if again {
            live.catching_up.insert(key.to_owned(), false);
        } else {
            live.catching_up.remove(key);
        }
        !again
    }

    async fn load_artist(&self, mbid: String) {
        self.artist_came(mbid).await;
    }

    async fn load_album(&self, mbid: String) {
        self.album_came(mbid).await;
    }

    /// Loads an artist's page; whether the server answered with it.
    async fn artist_came(&self, mbid: String) -> bool {
        let (epoch, result) = match self.ready().await {
            Ok((link, epoch)) => (epoch, link.api.artist(&mbid).await),
            Err(blocked) => match self.blocked(blocked) {
                Some((epoch, error)) => (epoch, Err(error)),
                None => return false,
            },
        };
        let came = result.is_ok();
        self.apply(epoch, Event::ArtistCame(mbid, result));
        came
    }

    /// Loads an album's page; whether the server answered with it.
    async fn album_came(&self, mbid: String) -> bool {
        let (epoch, result) = match self.ready().await {
            Ok((link, epoch)) => (epoch, link.api.album(&mbid).await),
            Err(blocked) => match self.blocked(blocked) {
                Some((epoch, error)) => (epoch, Err(error)),
                None => return false,
            },
        };
        let came = result.is_ok();
        self.apply(epoch, Event::AlbumCame(mbid, result.map(Box::new)));
        came
    }

    /// The error an open page shows when nothing can be asked.
    fn blocked(&self, blocked: Blocked) -> Option<(u64, EngineMusicError)> {
        let error = match blocked {
            Blocked::Off => EngineMusicError::Forbidden,
            Blocked::Failed(error) => error,
            Blocked::Stale => return None,
        };
        Some((self.live().epoch, error))
    }

    /// The library gained something: the open pages learn its ids there.
    fn reload_pages(&self) {
        let (artists, albums) = {
            let live = self.live();
            let artists: Vec<String> = live.state.artists.iter().map(|p| p.mbid.clone()).collect();
            let albums: Vec<String> = live.state.albums.iter().map(|p| p.mbid.clone()).collect();
            (artists, albums)
        };
        for mbid in artists {
            let me = self.clone();
            self.spawn(async move { me.load_artist(mbid).await });
        }
        for mbid in albums {
            let me = self.clone();
            self.spawn(async move { me.load_album(mbid).await });
        }
    }

    // ---- requests

    /// Asks for `key`: marks it as on its way at once and sends it when the future runs. Whether it is
    /// asked for in the end; `false` when it is unknown or did not get through.
    fn ask(&self, key: String) -> BoxFuture<bool> {
        let (link, epoch) = self.link();
        let (new, already) = {
            let mut live = self.live();
            let new = live.state.request_for(&key);
            let already = live.state.standings.get(&key).is_some_and(|s| !s.can_ask());
            if new.is_some() {
                reduce(&mut live.state, Event::Asking(key.clone()));
            }
            (new, already)
        };
        let (Some(link), Some(new)) = (link, new) else {
            return Box::pin(async move { already });
        };
        self.rebuild();
        let me = self.clone();
        Box::pin(async move {
            let result = link.api.request(&new).await;
            let taken = matches!(result, Ok(_) | Err(EngineMusicError::NotFound));
            me.live().listing += 1;
            me.apply(epoch, Event::Asked { key, result }) && taken
        })
    }

    fn act(&self, id: String, action: Action) {
        let (link, epoch) = self.link();
        let Some(link) = link else { return };
        {
            let mut live = self.live();
            if live.state.busy.contains(&id) {
                return;
            }
            reduce(&mut live.state, Event::Acting(id.clone()));
        }
        self.rebuild();
        let me = self.clone();
        self.spawn(async move {
            let event = match action {
                Action::Withdraw => Event::Withdrawn(id.clone(), link.api.withdraw(&id).await),
                Action::Approve => Event::Decided(id.clone(), link.api.approve(&id).await),
                Action::Decline(reason) => {
                    Event::Decided(id.clone(), link.api.decline(&id, reason.as_deref()).await)
                }
            };
            me.live().listing += 1;
            if me.apply(epoch, event) {
                me.read_lists().await;
            }
        });
    }

    /// Reads the account's requests, for a manager those that wait for approval, and the few of other
    /// people that cover something seen.
    async fn read_lists(&self) {
        let (link, epoch) = match self.ready().await {
            Ok(ready) => ready,
            Err(Blocked::Failed(error)) => {
                self.step(Event::ListsFailed(error));
                return;
            }
            Err(_) => return,
        };
        let (run, manage) = {
            let mut live = self.live();
            live.listing += 1;
            (live.listing, manages(&live.state))
        };
        let read = async {
            let mine = link
                .api
                .requests(RequestFilter {
                    mine: true,
                    state: None,
                    limit: Some(LIST_MAX),
                })
                .await?;
            let waiting = if manage {
                let filter = RequestFilter {
                    mine: false,
                    state: Some(RequestState::Pending),
                    limit: Some(LIST_MAX),
                };
                Some(link.api.requests(filter).await?)
            } else {
                None
            };
            Ok::<_, EngineMusicError>((mine, waiting))
        }
        .await;
        let (mine, waiting) = match read {
            Ok(lists) => lists,
            Err(error) => {
                if self.live().listing == run {
                    self.apply(epoch, Event::ListsFailed(error));
                }
                return;
            }
        };
        // Followed keys the lists do not cover: requests of other people, or older than the lists.
        let others: Vec<(String, String)> = {
            let mut live = self.live();
            let mut others: Vec<(String, String)> = live
                .state
                .followed
                .iter()
                .filter(|(_, id)| {
                    !mine.iter().any(|r| r.id == **id)
                        && !waiting.iter().flatten().any(|r| r.id == **id)
                })
                .map(|(key, id)| (key.clone(), id.clone()))
                .collect();
            if others.len() > FOLLOW_MAX {
                // More than one look takes: each look goes on where the last one stopped.
                others.sort();
                let from = live.follow_from % others.len();
                others.rotate_left(from);
                others.truncate(FOLLOW_MAX);
                live.follow_from = from + FOLLOW_MAX;
            }
            others
        };
        let mut followed = Vec::new();
        for (key, id) in others {
            match link.api.request_by_id(&id).await {
                Ok(request) => followed.push((key, Some(request))),
                Err(EngineMusicError::NotFound) => followed.push((key, None)),
                Err(_) => {}
            }
        }
        if self.live().listing == run {
            self.apply(
                epoch,
                Event::Listed {
                    mine,
                    waiting,
                    followed,
                },
            );
        }
    }

    // ---- following

    /// Starts following when a page is open and the app in front, ends it otherwise.
    fn steer_following(&self) {
        let run = {
            let mut live = self.live();
            let shown =
                live.pages > 0 || !live.state.artists.is_empty() || !live.state.albums.is_empty();
            let open = shown && live.front;
            if open == live.following {
                return;
            }
            live.following = open;
            live.follow += 1;
            open.then_some(live.follow)
        };
        let Some(run) = run else { return };
        let weak = Arc::downgrade(&self.shell);
        self.spawn(async move {
            // The first look always; then only while something may still change.
            let mut first = true;
            loop {
                let Some(shell) = weak.upgrade() else { return };
                let me = Self { shell };
                let look = {
                    let live = me.live();
                    if live.follow != run {
                        return;
                    }
                    first || live.state.has_open()
                };
                first = false;
                if look {
                    me.read_lists().await;
                }
                let wait = me.shell.sleeper.sleep(POLL_SECONDS);
                drop(me);
                wait.await;
            }
        });
    }
}

/// How long to stay quiet after "too fast": what the Engine asked for, within reason.
fn pause_seconds(retry_after: Option<u64>) -> f64 {
    let secs = retry_after.unwrap_or(2).clamp(1, 2 * WAIT_MAX);
    f64::from(u32::try_from(secs).unwrap_or(u32::MAX))
}

/// What is done with one request.
enum Action {
    Withdraw,
    Approve,
    Decline(Option<String>),
}

// ---- the seams of the other pages

impl<T: HttpTransport + 'static> OutsideSearch for RequestsVm<T> {
    fn search(&self, term: &str) -> BoxFuture<Vec<OutsideItem>> {
        let term = searchable(term);
        let run = {
            let mut live = self.live();
            live.page_search += 1;
            live.page_search
        };
        let me = self.clone();
        Box::pin(async move {
            if term.is_empty() {
                return Vec::new();
            }
            me.search_for_page(term, run).await
        })
    }
}

impl<T: HttpTransport + 'static> OutsideNewReleases for RequestsVm<T> {
    /// The Engine knows the library's artists itself and names only what the library lacks.
    fn new_releases(
        &self,
        _artists: Vec<(String, String)>,
        _since_year: i32,
    ) -> BoxFuture<Vec<OutsideItem>> {
        let me = self.clone();
        Box::pin(async move {
            let Ok((link, epoch)) = me.ready().await else {
                return Vec::new();
            };
            let ask = || link.api.new_releases(NEW_RELEASE_DAYS, NEW_RELEASES_SHOWN);
            let Ok(mut new) = ask().await else {
                return Vec::new();
            };
            // A slow catalogue answers with nothing yet and says when to ask again.
            if new.items.is_empty()
                && let Some(secs) = new.retry_after_secs.filter(|secs| *secs <= START_WAIT_MAX)
            {
                me.shell.sleeper.sleep(pause_seconds(Some(secs))).await;
                let Ok(again) = ask().await else {
                    return Vec::new();
                };
                new = again;
            }
            let known = new
                .items
                .iter()
                .map(|release| Known {
                    kind: RequestKind::Album,
                    mbid: release.mbid.clone(),
                    title: release.title.clone(),
                    artist: release.artist.clone(),
                    album: None,
                })
                .collect();
            if !me.apply(epoch, Event::Learned(known)) {
                return Vec::new();
            }
            new.items
                .iter()
                .map(|release| new_release_item(&link, release))
                .collect()
        })
    }
}

impl<T: HttpTransport + 'static> MissingReleases for RequestsVm<T> {
    fn missing(&self, artist_id: &str, artist_name: &str) -> BoxFuture<Vec<MissingRelease>> {
        let fetched = self.fetch(artist_id, artist_name);
        Box::pin(async move { fetched.await.missing })
    }

    /// The Engine's list with keys of this view model, so the statuses of the releases are found.
    fn fetch(&self, artist_id: &str, _artist_name: &str) -> BoxFuture<Fetched> {
        let (link, epoch) = self.link();
        let Some(link) = link else {
            return Box::pin(async { Fetched::default() });
        };
        let id = artist_id.to_owned();
        let me = self.clone();
        Box::pin(async move {
            let (mut fetched, albums) = artist_beyond_library(&link, &id).await;
            for release in &mut fetched.missing {
                release.key = key_of(RequestKind::Album, &release.key);
            }
            let seen = CatalogSearch {
                albums,
                ..CatalogSearch::default()
            };
            me.apply(epoch, Event::Seen(seen));
            fetched
        })
    }

    fn request(&self, release: MissingRelease) -> BoxFuture<bool> {
        let _ = self.link();
        let key = key_of(RequestKind::Album, mbid_of(&release.key));
        self.step(Event::Learned(vec![Known {
            kind: RequestKind::Album,
            mbid: mbid_of(&release.key).to_owned(),
            title: release.title,
            artist: Some(release.artist).filter(|a| !a.is_empty()),
            album: None,
        }]));
        self.ask(key)
    }
}

// ---- items

/// "a · b" of the parts that say something.
fn joined(parts: &[Option<&str>]) -> Option<String> {
    let parts: Vec<&str> = parts
        .iter()
        .copied()
        .flatten()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}

fn artist_item<T: HttpTransport + 'static>(link: &EngineLink<T>, a: &ArtistHit) -> OutsideItem {
    OutsideItem {
        key: key_of(RequestKind::Artist, &a.mbid),
        kind: OutsideKind::Artist,
        title: a.name.clone(),
        line: joined(&[a.disambiguation.as_deref(), a.country.as_deref()]),
        year: None,
        image_url: Some(link.api.artist_picture(&a.mbid).to_string()),
        in_library: a.in_library,
    }
}

fn album_kind(primary_type: Option<&str>) -> OutsideKind {
    match primary_type {
        Some("Single" | "EP") => OutsideKind::Single,
        _ => OutsideKind::Album,
    }
}

/// `cover`: small for a row, large for a tile.
fn album_item<T: HttpTransport + 'static>(
    link: &EngineLink<T>,
    a: &AlbumHit,
    cover: CoverSize,
) -> OutsideItem {
    let year = a.year.map(|y| y.to_string());
    OutsideItem {
        key: key_of(RequestKind::Album, &a.mbid),
        kind: album_kind(a.primary_type.as_deref()),
        title: a.title.clone(),
        line: joined(&[a.artist.as_deref(), year.as_deref()]),
        year: a.year,
        image_url: link.cover(a.cover_url.as_deref(), cover),
        in_library: a.in_library,
    }
}

fn track_item<T: HttpTransport + 'static>(link: &EngineLink<T>, t: &TrackHit) -> OutsideItem {
    OutsideItem {
        key: key_of(RequestKind::Track, &t.mbid),
        kind: OutsideKind::Song,
        title: t.title.clone(),
        line: joined(&[t.artist.as_deref(), t.album_title.as_deref()]),
        year: None,
        image_url: link.cover(t.cover_url.as_deref(), CoverSize::Small),
        in_library: t.in_library,
    }
}

fn new_release_item<T: HttpTransport + 'static>(
    link: &EngineLink<T>,
    r: &NewRelease,
) -> OutsideItem {
    OutsideItem {
        key: key_of(RequestKind::Album, &r.mbid),
        kind: album_kind(r.primary_type.as_deref()),
        title: r.title.clone(),
        line: r.artist.clone(),
        year: r
            .released_on
            .as_deref()
            .and_then(|d| d.get(..4))
            .and_then(|y| y.parse().ok()),
        image_url: link.cover(r.cover_url.as_deref(), CoverSize::Large),
        in_library: false,
    }
}

// ---- the part

/// A failed call in words.
fn error_text(tr: &Translator, error: &EngineMusicError) -> String {
    match error {
        EngineMusicError::Unauthorized => readable_error(tr, &ErrorKind::NotAuthenticated),
        EngineMusicError::Forbidden => tr.t("Dieses Konto darf das nicht."),
        EngineMusicError::NotFound | EngineMusicError::NotSetUp => {
            tr.t("Das gibt es auf dem Server nicht.")
        }
        EngineMusicError::RateLimited { .. } => {
            tr.t("Der Musikkatalog ist gerade ausgelastet. Versuch es gleich nochmal.")
        }
        EngineMusicError::CatalogDown => {
            tr.t("Der Musikkatalog antwortet gerade nicht. Versuch es gleich nochmal.")
        }
        EngineMusicError::Invalid => tr.t("Konnte nicht angefragt werden."),
        EngineMusicError::Unavailable(kind) => readable_error(tr, kind),
        EngineMusicError::Decoding(text) => readable_error(tr, &ErrorKind::Decoding(text.clone())),
    }
}

/// The status of the wire state. A refusal carries the words of the person who refused. What the
/// server writes under a failure is technical or in its own language: only a manager reads it.
fn server_status(tr: &Translator, state: RequestState, why: &Why, manage: bool) -> RequestStatus {
    let reason = why.text.clone();
    match state {
        RequestState::Pending => RequestStatus::Pending,
        RequestState::Approved => RequestStatus::Approved,
        RequestState::Processing => RequestStatus::Processing,
        RequestState::PartiallyAvailable => RequestStatus::PartiallyAvailable,
        RequestState::Available => RequestStatus::Available,
        RequestState::Declined => RequestStatus::Declined { reason },
        RequestState::Failed => RequestStatus::Failed {
            reason: why
                .code
                .map(|code| code_text(tr, code, state))
                .or_else(|| reason.filter(|_| manage))
                .or_else(|| Some(tr.t("Das konnte nicht geholt werden."))),
        },
    }
}

/// Whether the person decides about the requests of everybody.
fn manages(state: &State) -> bool {
    matches!(state.access, Access::On(rights) if rights.manage)
}

fn status_of(tr: &Translator, standing: &Standing, manage: bool) -> RequestStatus {
    match standing {
        Standing::Sending => RequestStatus::Sending,
        Standing::Server(state, why) => server_status(tr, *state, why, manage),
        Standing::AskedByOther => RequestStatus::AskedByOther,
        Standing::Quota => RequestStatus::QuotaReached,
        Standing::Refused(error) => RequestStatus::Failed {
            reason: Some(error_text(tr, error)),
        },
    }
}

/// What a code of the server means. While it still searches, that is no failure.
fn code_text(tr: &Translator, code: ErrorCode, state: RequestState) -> String {
    match code {
        ErrorCode::NobodyHasIt if state == RequestState::Processing => {
            tr.t("Bisher bietet das niemand an. Der Server sucht weiter.")
        }
        ErrorCode::NobodyHasIt => tr.t("Das bietet gerade niemand an."),
        ErrorCode::NoSingleSongs => tr.t("Dein Server holt nur ganze Alben."),
    }
}

/// The explanation under a request that is being loaded, when it does not get on.
fn processing_detail(tr: &Translator, state: RequestState, why: &Why) -> Option<String> {
    let code = why.code.filter(|_| state == RequestState::Processing)?;
    Some(code_text(tr, code, state))
}

/// The status in words and the explanation under it.
fn status_words(tr: &Translator, status: &RequestStatus) -> (String, Option<String>) {
    match status {
        RequestStatus::Idle => (tr.t("Anfragen"), None),
        RequestStatus::Sending => (tr.t("Wird gesendet"), None),
        RequestStatus::Pending => (tr.t("Wartet auf Freigabe"), None),
        RequestStatus::Approved => (tr.t("Freigegeben"), None),
        RequestStatus::Processing => (tr.t("Wird geladen"), None),
        RequestStatus::PartiallyAvailable => (tr.t("Teilweise da"), None),
        RequestStatus::Available => (tr.t("In deiner Bibliothek"), None),
        RequestStatus::Declined { reason } => (tr.t("Abgelehnt"), reason.clone()),
        RequestStatus::Failed { reason } => (tr.t("Fehlgeschlagen"), reason.clone()),
        RequestStatus::AskedByOther => (
            tr.t("Angefragt"),
            Some(tr.t("Das hat schon jemand anderes angefragt.")),
        ),
        RequestStatus::QuotaReached => (
            tr.t("Limit erreicht"),
            Some(tr.t("Dein Limit ist aufgebraucht.")),
        ),
    }
}

fn hits_view<T: HttpTransport + 'static>(
    tr: &Translator,
    link: &EngineLink<T>,
    hits: &CatalogSearch,
) -> OutsideHits {
    OutsideHits {
        artists_title: tr.t("Künstler"),
        artists: hits.artists.iter().map(|a| artist_item(link, a)).collect(),
        albums_title: tr.t("Alben"),
        albums: hits
            .albums
            .iter()
            .map(|a| album_item(link, a, CoverSize::Small))
            .collect(),
        songs_title: tr.t("Songs"),
        songs: hits.tracks.iter().map(|t| track_item(link, t)).collect(),
    }
}

fn search_view<T: HttpTransport + 'static>(
    tr: &Translator,
    link: &EngineLink<T>,
    search: &Search,
) -> RequestsSearch {
    match search {
        Search::Idle => RequestsSearch::Idle,
        Search::Running { term, previous } => RequestsSearch::Searching {
            term: term.clone(),
            previous: previous.as_ref().map(|hits| hits_view(tr, link, hits)),
        },
        Search::Found { term, hits }
            if hits.artists.is_empty() && hits.albums.is_empty() && hits.tracks.is_empty() =>
        {
            RequestsSearch::Empty {
                term: term.clone(),
                message: tr.t("Nichts Passendes gefunden"),
            }
        }
        Search::Found { term, hits } => RequestsSearch::Results {
            term: term.clone(),
            hits: hits_view(tr, link, hits),
        },
        Search::Failed { term, error } => RequestsSearch::Error {
            term: term.clone(),
            message: error_text(tr, error),
            retry_label: tr.t("Erneut versuchen"),
        },
    }
}

fn artist_view<T: HttpTransport + 'static>(
    tr: &Translator,
    link: &EngineLink<T>,
    mbid: &str,
    page: &ArtistDiscography,
) -> OutsideArtist {
    let groups = split_releases(mbid, page.albums.clone());
    let own = |a: &AlbumHit| OutsideItem {
        // Under the artist's own name the year says enough.
        line: a.year.map(|y| y.to_string()),
        ..album_item(link, a, CoverSize::Large)
    };
    let sections = [
        (tr.t("Alben"), groups.albums.iter().map(own).collect()),
        (
            tr.t("Singles und EPs"),
            groups.singles.iter().map(own).collect(),
        ),
        (tr.t("Weiteres"), groups.others.iter().map(own).collect()),
        (
            tr.t("Erscheint auf"),
            groups
                .appearances
                .iter()
                .map(|a| album_item(link, a, CoverSize::Large))
                .collect::<Vec<OutsideItem>>(),
        ),
    ]
    .into_iter()
    .filter(|(_, items)| !items.is_empty())
    .map(|(title, items)| OutsideSection { title, items })
    .collect();
    let head = page.artist.as_ref();
    OutsideArtist {
        key: key_of(RequestKind::Artist, mbid),
        name: head.map(|a| a.name.clone()).unwrap_or_default(),
        line: head.and_then(|a| joined(&[a.disambiguation.as_deref(), a.country.as_deref()])),
        image_url: Some(link.api.artist_picture(mbid).to_string()),
        sections,
        library_id: head.and_then(|a| a.library_artist_id.clone()),
    }
}

fn album_view<T: HttpTransport + 'static>(
    tr: &Translator,
    link: &EngineLink<T>,
    mbid: &str,
    page: &AlbumPage,
) -> OutsideAlbum {
    let album = &page.album;
    let tracks = page
        .tracks
        .iter()
        .zip(1u32..)
        .map(|(t, place)| OutsideTrack {
            key: t
                .mbid
                .as_deref()
                .filter(|m| !m.is_empty())
                .map(|m| key_of(RequestKind::Track, m)),
            disc: t.disc.unwrap_or(1),
            index: t.number.unwrap_or(place),
            title: t.title.clone(),
            // Whole seconds are far below the precision limit of an f64.
            duration: t
                .duration_ms
                .map(|ms| time_format::duration((ms / 1000) as f64)),
            in_library: t.in_library,
        })
        .collect();
    OutsideAlbum {
        key: key_of(RequestKind::Album, mbid),
        title: album.title.clone(),
        artist: album.artist.clone().unwrap_or_default(),
        artist_key: album
            .artist_mbid
            .as_deref()
            .map(|m| key_of(RequestKind::Artist, m)),
        kind_label: match album.primary_type.as_deref() {
            Some("Album") => Some(tr.t("Album")),
            Some("Single") => Some(tr.t("Single")),
            Some("EP") => Some("EP".to_owned()),
            _ => None,
        },
        year: album.year,
        image_url: link.cover(album.cover_url.as_deref(), CoverSize::Large),
        tracks,
        in_library: page.in_library || album.in_library,
        library_id: album.library_album_id.clone(),
    }
}

fn kind_of(kind: RequestKind) -> OutsideKind {
    match kind {
        RequestKind::Artist => OutsideKind::Artist,
        RequestKind::Album => OutsideKind::Album,
        RequestKind::Track => OutsideKind::Song,
    }
}

/// The small picture of a thing outside the library; a song shows the cover of its `album`.
fn picture_of<T: HttpTransport + 'static>(
    link: &EngineLink<T>,
    kind: RequestKind,
    mbid: &str,
    album: Option<&str>,
) -> Option<String> {
    let cover = |group: &str| link.api.cover(group, CoverSize::Small).to_string();
    match kind {
        RequestKind::Artist => Some(link.api.artist_picture(mbid).to_string()),
        RequestKind::Album => Some(cover(mbid)),
        RequestKind::Track => album.map(cover),
    }
}

/// A row of a list; `None` for a kind or state this version does not know.
fn row<T: HttpTransport + 'static>(
    tr: &Translator,
    link: &EngineLink<T>,
    state: &State,
    request: &MusicRequest,
    for_manager: bool,
) -> Option<RequestRow> {
    let kind = request.kind?;
    let now = request.state?;
    let key = key_of(kind, &request.mbid);
    let why = Why::of(request);
    let status = server_status(tr, now, &why, manages(state));
    let (label, detail) = status_words(tr, &status);
    let whole_albums = why.code == Some(ErrorCode::NoSingleSongs) && kind == RequestKind::Track;
    let refused = matches!(now, RequestState::Declined | RequestState::Failed);
    Some(RequestRow {
        id: request.id.clone(),
        kind: kind_of(kind),
        title: request.title.clone(),
        line: request.artist.clone().filter(|a| !a.is_empty()),
        image_url: picture_of(link, kind, &request.mbid, None),
        status,
        label,
        detail: detail.or_else(|| processing_detail(tr, now, &why)),
        percent: request.progress(),
        album_search: whole_albums.then(|| AlbumSearch {
            label: tr.t("Album suchen"),
            term: [request.artist.as_deref().unwrap_or(""), &request.title]
                .join(" ")
                .trim()
                .to_owned(),
        }),
        created_at: request.created_at,
        can_withdraw: !for_manager && now == RequestState::Pending,
        can_decide: for_manager && now == RequestState::Pending,
        // Only while nothing newer runs for the same thing.
        can_retry: refused && state.request_for(&key).is_some(),
        busy: state.busy.contains(&request.id),
        person: request.person().map(str::to_owned),
        key,
    })
}

fn lists_view<T: HttpTransport + 'static>(
    tr: &Translator,
    link: &EngineLink<T>,
    state: &State,
) -> RequestLists {
    match &state.lists {
        Lists::Loading => RequestLists::Loading,
        Lists::Loaded => RequestLists::Loaded {
            mine: state
                .mine
                .iter()
                .filter_map(|r| row(tr, link, state, r, false))
                .collect(),
            waiting: state
                .waiting
                .iter()
                .filter_map(|r| row(tr, link, state, r, true))
                .collect(),
        },
        Lists::Failed(error) => RequestLists::Error {
            message: error_text(tr, error),
            retry_label: tr.t("Erneut versuchen"),
        },
    }
}

/// The whole part; without a link (no account on an Engine) everything in it is empty.
fn build_part<T: HttpTransport + 'static>(
    tr: &Translator,
    state: &State,
    link: Option<&EngineLink<T>>,
) -> RequestsPart {
    let mut part = RequestsPart {
        availability: match state.access {
            Access::Unknown => RequestsAvailability::Unknown,
            Access::Off => RequestsAvailability::Off,
            Access::On(rights) => RequestsAvailability::On {
                manage: rights.manage,
                auto_approve: rights.auto_approve || rights.manage,
                // The server never limits a manager.
                quota: rights.quota_albums.filter(|_| !rights.manage),
                quota_days: rights.quota_days,
            },
        },
        image_auth: None,
        image_base: None,
        search: RequestsSearch::Idle,
        artists: Vec::new(),
        albums: Vec::new(),
        states: Vec::new(),
        lists: RequestLists::Loading,
        mine_title: tr.t("Meine Anfragen"),
        waiting_title: tr.t("Wartet auf Freigabe"),
        empty_text: tr.t("Noch nichts angefragt."),
        request_label: tr.t("Anfragen"),
        withdraw_label: tr.t("Zurückziehen"),
        approve_label: tr.t("Freigeben"),
        decline_label: tr.t("Ablehnen"),
        arrivals: Vec::new(),
        library_changes: state.library_changes,
        notice: state.notice.as_ref().map(|e| error_text(tr, e)),
    };
    let Some(link) = link else {
        return part;
    };
    part.image_auth = Some(link.api.authorization());
    part.image_base = Some(link.api.base().to_string());
    part.search = search_view(tr, link, &state.search);
    part.artists = state
        .artists
        .iter()
        .map(|Open { mbid, load, .. }| OutsideArtistPage {
            key: key_of(RequestKind::Artist, mbid),
            screen: match load {
                Load::Loading => OutsideArtistScreen::Loading,
                Load::Loaded(page) => OutsideArtistScreen::Loaded {
                    artist: artist_view(tr, link, mbid, page),
                },
                Load::Failed(error) => OutsideArtistScreen::Error {
                    message: error_text(tr, error),
                    retry_label: tr.t("Erneut versuchen"),
                },
            },
        })
        .collect();
    part.albums = state
        .albums
        .iter()
        .map(|Open { mbid, load, .. }| OutsideAlbumPage {
            key: key_of(RequestKind::Album, mbid),
            screen: match load {
                Load::Loading => OutsideAlbumScreen::Loading,
                Load::Loaded(page) => OutsideAlbumScreen::Loaded {
                    album: album_view(tr, link, mbid, page),
                },
                Load::Failed(error) => OutsideAlbumScreen::Error {
                    message: error_text(tr, error),
                    retry_label: tr.t("Erneut versuchen"),
                },
            },
        })
        .collect();
    part.states = state
        .standings
        .iter()
        .map(|(key, standing)| {
            let status = status_of(tr, standing, manages(state));
            let (label, detail) = status_words(tr, &status);
            let detail = detail.or_else(|| match standing {
                Standing::Server(state, why) => processing_detail(tr, *state, why),
                _ => None,
            });
            RequestItemState {
                key: key.clone(),
                status,
                label,
                detail,
                can_request: standing.can_ask(),
            }
        })
        .collect();
    part.states.sort_by(|a, b| a.key.cmp(&b.key));
    part.lists = lists_view(tr, link, state);
    part.arrivals = state
        .arrivals
        .iter()
        .map(|a| RequestArrival {
            key: a.key.clone(),
            kind: kind_of(a.known.kind),
            title: a.known.title.clone(),
            line: a.known.artist.clone(),
            image_url: picture_of(link, a.known.kind, &a.known.mbid, a.known.album.as_deref()),
            library_id: state.library_ids.get(&a.key).cloned(),
        })
        .collect();
    part
}
