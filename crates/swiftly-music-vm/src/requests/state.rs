//! The state behind [`crate::RequestsVm`] and the pure step from one to the next: no network, no
//! clock, no texts.

use std::collections::{HashMap, HashSet};

use swiftly_engine_music::{
    AlbumHit, AlbumPage, ArtistDiscography, ArtistHit, CatalogSearch, EngineMusicError, ErrorCode,
    MusicRequest, NewRequest, RequestKind, RequestRef, RequestState, Rights, TrackHit,
};

/// The Engine answers a search from this many characters on.
pub(super) const MIN_TERM: usize = 2;
/// And up to this many.
const MAX_TERM: usize = 100;

/// The key of a thing in the catalogue.
pub(super) fn key_of(kind: RequestKind, mbid: &str) -> String {
    let kind = match kind {
        RequestKind::Artist => "artist",
        RequestKind::Album => "album",
        RequestKind::Track => "track",
    };
    format!("{kind}:{}", mbid.to_ascii_lowercase())
}

/// The id in a key; a bare id counts as an album (the artist page's missing releases).
pub(super) fn mbid_of(key: &str) -> &str {
    key.split_once(':').map_or(key, |(_, mbid)| mbid)
}

/// What a search asks for: trimmed, cut to what the Engine takes; empty below its minimum.
pub(super) fn searchable(text: &str) -> String {
    let term: String = text.trim().chars().take(MAX_TERM).collect();
    if term.chars().count() < MIN_TERM {
        String::new()
    } else {
        term
    }
}

/// Whether the account can ask for music at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Access {
    /// Not found out yet.
    #[default]
    Unknown,
    /// No Engine, no music requests there, or no right to ask: nothing shows.
    Off,
    /// The account may ask.
    On(Rights),
}

/// Something that is fetched.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Load<V> {
    Loading,
    Loaded(V),
    Failed(EngineMusicError),
}

/// A page of the catalogue that is open, in one or in several views (two tabs, twice in one stack).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Open<V> {
    pub(super) mbid: String,
    /// The views that show it: the page goes with the last one.
    pub(super) views: u32,
    pub(super) load: Load<V>,
}

/// The catalogue search.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) enum Search {
    /// Nothing (or too little) typed.
    #[default]
    Idle,
    /// On its way; the hits of the term before stay under it.
    Running {
        term: String,
        previous: Option<CatalogSearch>,
    },
    Found {
        term: String,
        hits: CatalogSearch,
    },
    Failed {
        term: String,
        error: EngineMusicError,
    },
}

impl Search {
    pub(super) fn term(&self) -> &str {
        match self {
            Self::Idle => "",
            Self::Running { term, .. } | Self::Found { term, .. } | Self::Failed { term, .. } => {
                term
            }
        }
    }
}

/// Why a request was declined, failed or does not get on.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Why {
    /// The server's words for a declined or failed one.
    pub(super) text: Option<String>,
    pub(super) code: Option<ErrorCode>,
}

impl Why {
    pub(super) fn of(request: &MusicRequest) -> Self {
        Self {
            text: request.reason().map(str::to_owned),
            code: request.code(),
        }
    }
}

/// Where the request for one key stands. A key without a standing was not asked for.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Standing {
    /// The request is on its way to the server.
    Sending,
    /// What the server says, and why.
    Server(RequestState, Why),
    /// Somebody else asked for it; this account may not see that request.
    AskedByOther,
    /// The quota is used up.
    Quota,
    /// The request did not get through.
    Refused(EngineMusicError),
}

impl Standing {
    fn of(request: &MusicRequest) -> Option<Self> {
        Some(Self::Server(request.state?, Why::of(request)))
    }

    /// Whether a tap may ask (again).
    pub(super) fn can_ask(&self) -> bool {
        match self {
            Self::Sending | Self::AskedByOther => false,
            Self::Server(state, _) => {
                matches!(state, RequestState::Declined | RequestState::Failed)
            }
            Self::Quota | Self::Refused(_) => true,
        }
    }

    fn is_open(&self) -> bool {
        matches!(self, Self::Server(state, _) if state.is_open())
    }
}

/// What a request needs, learned from every catalogue entry seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Known {
    pub(super) kind: RequestKind,
    pub(super) mbid: String,
    pub(super) title: String,
    pub(super) artist: Option<String>,
    /// For a song: MusicBrainz id of the album it is on, whose cover stands for it.
    pub(super) album: Option<String>,
}

/// The lists of requests.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) enum Lists {
    #[default]
    Loading,
    Loaded,
    Failed(EngineMusicError),
}

/// Something that came into the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Arrival {
    pub(super) key: String,
    pub(super) known: Known,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct State {
    pub(super) access: Access,
    pub(super) search: Search,
    /// The open artist pages by MusicBrainz id, oldest first.
    pub(super) artists: Vec<Open<ArtistDiscography>>,
    /// The open album pages by MusicBrainz id, oldest first.
    pub(super) albums: Vec<Open<AlbumPage>>,
    pub(super) known: HashMap<String, Known>,
    /// The library's ids of what it holds, by key: only the catalogue's pages say them.
    pub(super) library_ids: HashMap<String, String>,
    pub(super) standings: HashMap<String, Standing>,
    /// What the catalogue says the library does not hold: an old request that once brought it is no
    /// proof against that.
    pub(super) missing: HashSet<String>,
    /// The request ids behind the keys that are still under way.
    pub(super) followed: HashMap<String, String>,
    pub(super) lists: Lists,
    /// The account's own requests, newest first.
    pub(super) mine: Vec<MusicRequest>,
    /// The requests of everybody that wait for approval (managers only).
    pub(super) waiting: Vec<MusicRequest>,
    /// Requests that are being withdrawn, approved or declined right now.
    pub(super) busy: HashSet<String>,
    pub(super) notice: Option<EngineMusicError>,
    /// What came into the library and was not dismissed yet.
    pub(super) arrivals: Vec<Arrival>,
    /// Moves whenever the library gained something through a request.
    pub(super) library_changes: u64,
}

/// What happened.
#[derive(Debug)]
pub(super) enum Event {
    Access(Access),
    /// The search field changed (already through [`searchable`]).
    Typed(String),
    Searched {
        term: String,
        result: Result<CatalogSearch, EngineMusicError>,
    },
    /// Hits fetched for another page.
    Seen(CatalogSearch),
    /// Things another page shows, without a word about their requests.
    Learned(Vec<Known>),
    ArtistOpened(String),
    /// A page that failed is asked for again by a view that is counted already.
    ArtistRetried(String),
    ArtistClosed(String),
    ArtistCame(String, Result<ArtistDiscography, EngineMusicError>),
    AlbumOpened(String),
    /// As [`Event::ArtistRetried`].
    AlbumRetried(String),
    AlbumClosed(String),
    AlbumCame(String, Result<Box<AlbumPage>, EngineMusicError>),
    Asking(String),
    Asked {
        key: String,
        result: Result<Option<MusicRequest>, EngineMusicError>,
    },
    ListsAgain,
    Listed {
        mine: Vec<MusicRequest>,
        /// `None`: the account is no manager.
        waiting: Option<Vec<MusicRequest>>,
        /// Requests of others that cover something seen: by key, `None` when it is gone.
        followed: Vec<(String, Option<MusicRequest>)>,
    },
    ListsFailed(EngineMusicError),
    /// A withdraw, approve or decline is on its way.
    Acting(String),
    Withdrawn(String, Result<(), EngineMusicError>),
    Decided(String, Result<(), EngineMusicError>),
    DismissNotice,
    DismissArrival(String),
}

impl Event {
    /// The server's word that it has no music requests (any more).
    fn switched_off(&self) -> bool {
        let error = match self {
            Self::Searched { result, .. } => result.as_ref().err(),
            Self::ArtistCame(_, result) => result.as_ref().err(),
            Self::AlbumCame(_, result) => result.as_ref().err(),
            Self::Asked { result, .. } => result.as_ref().err(),
            Self::Withdrawn(_, result) | Self::Decided(_, result) => result.as_ref().err(),
            Self::ListsFailed(error) => Some(error),
            _ => None,
        };
        matches!(error, Some(EngineMusicError::NotSetUp))
    }
}

impl State {
    /// Switched off while the app was open: nothing of the requests stays. An open list is
    /// empty, open pages stay with what they show, one that still loads says that there is nothing.
    fn switch_off(&mut self) {
        let mut old = std::mem::take(self);
        for page in &mut old.artists {
            page.end_loading();
        }
        for page in &mut old.albums {
            page.end_loading();
        }
        *self = Self {
            access: Access::Off,
            lists: Lists::Loaded,
            artists: old.artists,
            albums: old.albums,
            known: old.known,
            library_ids: old.library_ids,
            arrivals: old.arrivals,
            library_changes: old.library_changes,
            ..Self::default()
        };
    }

    /// The request a tap on `key` makes; `None` when the thing is unknown or already asked for.
    pub(super) fn request_for(&self, key: &str) -> Option<NewRequest> {
        if self.standings.get(key).is_some_and(|s| !s.can_ask()) {
            return None;
        }
        let known = self.known.get(key)?;
        Some(NewRequest {
            kind: known.kind,
            mbid: known.mbid.clone(),
            title: known.title.clone(),
            artist: known.artist.clone(),
        })
    }

    /// Whether the lists are worth another look: not read yet, or something may still change.
    pub(super) fn has_open(&self) -> bool {
        self.lists != Lists::Loaded
            || matches!(self.access, Access::On(rights) if rights.manage)
            || !self.followed.is_empty()
            || self
                .mine
                .iter()
                .any(|r| r.state.is_some_and(RequestState::is_open))
    }

    fn learn(&mut self, mut known: Known) {
        if known.mbid.is_empty() || known.title.is_empty() {
            return;
        }
        let key = key_of(known.kind, &known.mbid);
        if known.album.is_none() {
            known.album = self.known.get(&key).and_then(|old| old.album.clone());
        }
        self.known.insert(key, known);
    }

    /// Notes the library's id of `key`. A search does not say it: a known one stays while the
    /// library holds the thing.
    fn learn_library_id(&mut self, key: String, id: Option<&String>, in_library: bool) {
        match id.filter(|id| !id.is_empty()) {
            Some(id) => {
                self.library_ids.insert(key, id.clone());
            }
            None if !in_library => {
                self.library_ids.remove(&key);
            }
            None => {}
        }
    }

    /// Notes where `key` stands now. Moving from under way into the library is an arrival.
    fn stand(&mut self, key: &str, standing: Standing) {
        let before = self.standings.get(key);
        if before == Some(&standing) {
            return;
        }
        let gained = matches!(
            standing,
            Standing::Server(
                RequestState::Available | RequestState::PartiallyAvailable,
                _
            )
        );
        if gained && before.is_some_and(Standing::is_open) {
            self.library_changes += 1;
            if matches!(standing, Standing::Server(RequestState::Available, _))
                && let Some(known) = self.known.get(key).cloned()
            {
                self.arrivals.retain(|a| a.key != key);
                self.arrivals.push(Arrival {
                    key: key.to_owned(),
                    known,
                });
            }
        }
        if !standing.is_open() {
            self.followed.remove(key);
        }
        self.standings.insert(key.to_owned(), standing);
    }

    /// A catalogue entry says whether the library holds it and which request covers it.
    fn entry(&mut self, known: Known, in_library: bool, requested: Option<&RequestRef>) {
        let key = key_of(known.kind, &known.mbid);
        // An artist in the library may still lack most of the discography: only a request counts.
        let known_kind = known.kind;
        let held = in_library && known_kind != RequestKind::Artist;
        self.learn(known);
        if self.standings.get(&key) == Some(&Standing::Sending) {
            return;
        }
        if held || requested.is_some() || known_kind == RequestKind::Artist {
            self.missing.remove(&key);
        } else {
            self.missing.insert(key.clone());
        }
        if held {
            self.stand(
                &key,
                Standing::Server(RequestState::Available, Why::default()),
            );
        } else if let Some(requested) = requested
            && let Some(state) = requested.state
        {
            self.stand(&key, Standing::Server(state, Why::default()));
            if state.is_open() {
                self.followed.insert(key, requested.id.clone());
            }
        } else if requested.is_none()
            && known_kind != RequestKind::Artist
            && matches!(
                self.standings.get(&key),
                Some(Standing::Server(RequestState::Available, _))
            )
        {
            // It left the library again.
            self.standings.remove(&key);
        }
    }

    fn artist_entry(&mut self, a: &ArtistHit) {
        let known = Known {
            kind: RequestKind::Artist,
            mbid: a.mbid.clone(),
            title: a.name.clone(),
            artist: None,
            album: None,
        };
        self.learn_library_id(
            key_of(RequestKind::Artist, &a.mbid),
            a.library_artist_id.as_ref(),
            a.in_library,
        );
        self.entry(known, a.in_library, a.requested.as_ref());
    }

    fn album_entry(&mut self, a: &AlbumHit) {
        let known = Known {
            kind: RequestKind::Album,
            mbid: a.mbid.clone(),
            title: a.title.clone(),
            artist: a.artist.clone(),
            album: None,
        };
        self.learn_library_id(
            key_of(RequestKind::Album, &a.mbid),
            a.library_album_id.as_ref(),
            a.in_library,
        );
        self.entry(known, a.in_library, a.requested.as_ref());
    }

    fn track_entry(&mut self, t: &TrackHit) {
        let known = Known {
            kind: RequestKind::Track,
            mbid: t.mbid.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album_mbid.clone().filter(|m| !m.is_empty()),
        };
        self.entry(known, t.in_library, t.requested.as_ref());
    }

    fn hits(&mut self, hits: &CatalogSearch) {
        for a in &hits.artists {
            self.artist_entry(a);
        }
        for a in &hits.albums {
            self.album_entry(a);
        }
        for t in &hits.tracks {
            self.track_entry(t);
        }
    }

    fn album_page(&mut self, page: &AlbumPage) {
        let album = AlbumHit {
            in_library: page.in_library || page.album.in_library,
            ..page.album.clone()
        };
        self.album_entry(&album);
        if let Some(request) = &page.request {
            let key = key_of(RequestKind::Album, &page.album.mbid);
            self.request(&key, request);
        }
        for track in &page.tracks {
            let Some(mbid) = track.mbid.clone().filter(|m| !m.is_empty()) else {
                continue;
            };
            let known = Known {
                kind: RequestKind::Track,
                mbid,
                title: track.title.clone(),
                artist: page.album.artist.clone(),
                album: Some(page.album.mbid.clone()).filter(|m| !m.is_empty()),
            };
            self.entry(known, track.in_library, track.requested.as_ref());
        }
    }

    /// Takes over what the server says about the request for `key`.
    fn request(&mut self, key: &str, request: &MusicRequest) {
        let Some(standing) = Standing::of(request) else {
            return;
        };
        let now = self.standings.get(key);
        // An older refusal does not replace the news that a new try went wrong too.
        let newer_here = matches!(
            now,
            Some(Standing::Quota | Standing::AskedByOther | Standing::Refused(_))
        );
        // The library holds it: the request may lag behind or be an old refused one.
        let held = matches!(now, Some(Standing::Server(RequestState::Available, _)));
        if held || now == Some(&Standing::Sending) || (standing.can_ask() && newer_here) {
            return;
        }
        // An old request that brought it once; what just came in was under way until now.
        if matches!(standing, Standing::Server(RequestState::Available, _)) {
            if self.missing.contains(key) && !now.is_some_and(Standing::is_open) {
                return;
            }
            self.missing.remove(key);
        }
        let open = standing.is_open();
        self.stand(key, standing);
        if open {
            self.followed.insert(key.to_owned(), request.id.clone());
        }
    }

    /// The requests of a list, newest first: the first one per key counts.
    fn requests(&mut self, list: &[MusicRequest]) {
        let mut seen = HashSet::new();
        for request in list {
            let Some(kind) = request.kind else { continue };
            if request.mbid.is_empty() {
                continue;
            }
            let key = key_of(kind, &request.mbid);
            if !seen.insert(key.clone()) {
                continue;
            }
            if !self.known.contains_key(&key) {
                self.learn(Known {
                    kind,
                    mbid: request.mbid.clone(),
                    title: request.title.clone(),
                    artist: request.artist.clone(),
                    album: None,
                });
            }
            self.request(&key, request);
        }
    }

    /// The request is gone: its key can be asked for again.
    fn forget(&mut self, id: &str) {
        let gone = self
            .mine
            .iter()
            .chain(&self.waiting)
            .find(|r| r.id == id)
            .and_then(|r| Some(key_of(r.kind?, &r.mbid)));
        if let Some(key) = gone {
            self.standings.remove(&key);
            self.followed.remove(&key);
        }
        self.mine.retain(|r| r.id != id);
        self.waiting.retain(|r| r.id != id);
    }
}

impl<V> Open<V> {
    fn end_loading(&mut self) {
        if matches!(self.load, Load::Loading) {
            self.load = Load::Failed(EngineMusicError::NotSetUp);
        }
    }
}

/// Puts `load` on the page `mbid`, if it is open. A failed refresh does not take a loaded page away.
fn page_came<V>(pages: &mut [Open<V>], mbid: &str, load: Load<V>) {
    if let Some(page) = pages.iter_mut().find(|p| p.mbid == mbid)
        && !(matches!(load, Load::Failed(_)) && matches!(page.load, Load::Loaded(_)))
    {
        page.load = load;
    }
}

/// One more view shows the page `mbid`; one that is loaded stays as it is, a failed one loads again.
fn page_opened<V>(pages: &mut Vec<Open<V>>, mbid: String) {
    page_retried(pages, &mbid);
    match pages.iter_mut().find(|p| p.mbid == mbid) {
        Some(page) => page.views += 1,
        None => pages.push(Open {
            mbid,
            views: 1,
            load: Load::Loading,
        }),
    }
}

/// A failed page loads again.
fn page_retried<V>(pages: &mut [Open<V>], mbid: &str) {
    if let Some(page) = pages.iter_mut().find(|p| p.mbid == mbid)
        && matches!(page.load, Load::Failed(_))
    {
        page.load = Load::Loading;
    }
}

/// One view of the page `mbid` went away; the last one takes the page along.
fn page_closed<V>(pages: &mut Vec<Open<V>>, mbid: &str) {
    if let Some(page) = pages.iter_mut().find(|p| p.mbid == mbid) {
        page.views = page.views.saturating_sub(1);
    }
    pages.retain(|p| p.views > 0);
}

/// One step. Pure: what has to be fetched or sent is the view model's business.
pub(super) fn reduce(state: &mut State, event: Event) {
    if event.switched_off() {
        state.switch_off();
        return;
    }
    match event {
        Event::Access(access) => state.access = access,
        Event::Typed(term) => {
            if term.is_empty() {
                state.search = Search::Idle;
            } else if state.search.term() != term || matches!(state.search, Search::Failed { .. }) {
                let previous = match std::mem::take(&mut state.search) {
                    Search::Found { hits, .. } => Some(hits),
                    Search::Running { previous, .. } => previous,
                    Search::Idle | Search::Failed { .. } => None,
                };
                state.search = Search::Running { term, previous };
            }
        }
        Event::Searched { term, result } => {
            if state.search.term() != term {
                return;
            }
            state.search = match result {
                Ok(hits) => {
                    state.hits(&hits);
                    Search::Found { term, hits }
                }
                Err(error) => Search::Failed { term, error },
            };
        }
        Event::Seen(hits) => state.hits(&hits),
        Event::Learned(things) => {
            for known in things {
                state.learn(known);
            }
        }
        Event::ArtistOpened(mbid) => page_opened(&mut state.artists, mbid),
        Event::ArtistRetried(mbid) => page_retried(&mut state.artists, &mbid),
        Event::ArtistClosed(mbid) => page_closed(&mut state.artists, &mbid),
        Event::ArtistCame(mbid, result) => {
            if let Ok(page) = &result {
                if let Some(artist) = &page.artist {
                    state.artist_entry(artist);
                }
                for album in &page.albums {
                    state.album_entry(album);
                }
            }
            let load = result.map_or_else(Load::Failed, Load::Loaded);
            page_came(&mut state.artists, &mbid, load);
        }
        Event::AlbumOpened(mbid) => page_opened(&mut state.albums, mbid),
        Event::AlbumRetried(mbid) => page_retried(&mut state.albums, &mbid),
        Event::AlbumClosed(mbid) => page_closed(&mut state.albums, &mbid),
        Event::AlbumCame(mbid, result) => {
            if let Ok(page) = &result {
                state.album_page(page);
            }
            let load = result.map_or_else(Load::Failed, |page| Load::Loaded(*page));
            page_came(&mut state.albums, &mbid, load);
        }
        Event::Asking(key) => {
            state.notice = None;
            state.standings.insert(key, Standing::Sending);
        }
        Event::Asked { key, result } => {
            state.standings.remove(&key);
            match result {
                Ok(Some(request)) => {
                    let standing = Standing::of(&request)
                        .unwrap_or(Standing::Server(RequestState::Pending, Why::default()));
                    if standing.is_open() {
                        state.followed.insert(key.clone(), request.id.clone());
                    }
                    state.standings.insert(key, standing);
                    state.mine.retain(|r| r.id != request.id);
                    state.mine.insert(0, request);
                }
                Ok(None) => {
                    state
                        .standings
                        .insert(key, Standing::Server(RequestState::Pending, Why::default()));
                }
                Err(error) => {
                    let standing = match error {
                        EngineMusicError::NotFound => Standing::AskedByOther,
                        EngineMusicError::RateLimited { .. } => Standing::Quota,
                        error => Standing::Refused(error),
                    };
                    state.standings.insert(key, standing);
                }
            }
        }
        Event::ListsAgain => {
            if matches!(state.lists, Lists::Failed(_)) {
                state.lists = Lists::Loading;
            }
        }
        Event::Listed {
            mine,
            waiting,
            followed,
        } => {
            state.lists = Lists::Loaded;
            state.requests(&mine);
            for (key, request) in followed {
                match request {
                    Some(request) => state.request(&key, &request),
                    None => {
                        state.standings.remove(&key);
                        state.followed.remove(&key);
                    }
                }
            }
            state.mine = mine;
            state.waiting = waiting.unwrap_or_default();
        }
        Event::ListsFailed(error) => {
            // What is on the screen stays; the next round tries again.
            if state.lists != Lists::Loaded {
                state.lists = Lists::Failed(error);
            }
        }
        Event::Acting(id) => {
            state.notice = None;
            state.busy.insert(id);
        }
        Event::Withdrawn(id, result) => {
            state.busy.remove(&id);
            match result {
                // Gone already counts as withdrawn.
                Ok(()) | Err(EngineMusicError::NotFound) => state.forget(&id),
                // No longer pending: the list that is read next says what it is now.
                Err(EngineMusicError::Forbidden | EngineMusicError::Invalid) => {}
                Err(error) => state.notice = Some(error),
            }
        }
        Event::Decided(id, result) => {
            state.busy.remove(&id);
            match result {
                Ok(()) | Err(EngineMusicError::NotFound | EngineMusicError::Invalid) => {
                    state.waiting.retain(|r| r.id != id);
                }
                Err(error) => state.notice = Some(error),
            }
        }
        Event::DismissNotice => state.notice = None,
        Event::DismissArrival(key) => state.arrivals.retain(|a| a.key != key),
    }
}
