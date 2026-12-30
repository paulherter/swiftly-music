//! Asking a Swiftly Engine for music: when it exists at all, searching, the pages outside the library,
//! every status of a request, the lists, following and what the other pages get from it.
#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

mod common;

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use common::{ManualSpawner, RecordingSink, Rig, now};
use futures_executor::block_on;
use swiftly_accounts::MemorySecretStore;
use swiftly_l10n::Locale;
use swiftly_music::model::{Album, Artist, SourceKind};
use swiftly_music::{AccountKey, MockSource, MusicSource};
use swiftly_music_vm::{
    ArtistIntent, ArtistScreen, ArtistVm, MissingReleases, MusicAccount, MusicCore, MusicHost,
    OutsideAlbumScreen, OutsideArtistScreen, OutsideItem, OutsideKind, OutsideNewReleases,
    OutsideSearch, RequestLists, RequestPhase, RequestRow, RequestStatus, RequestsAvailability,
    RequestsIntent, RequestsSearch, RequestsVm, Sleeper, Spawner, StartIntent, StartVm,
};
use swiftly_net::{ErrorKind, HttpRequest, HttpResponse, HttpTransport, Method, MockTransport};
use swiftly_settings::MemoryStore;

const ENGINE: &str = r#"{"product":"swiftly-engine","features":["music-api","music-requests"]}"#;
const RIGHTS: &str = r#"{"perm":9,"request":true,"autoApprove":false,"manage":false,"view":true,"quotaAlbums":5,"quotaDays":7}"#;
const MANAGER: &str = r#"{"perm":15,"request":true,"autoApprove":true,"manage":true,"view":true,"quotaAlbums":null,"quotaDays":7}"#;
const HITS: &str = r#"{"artists":[{"mbid":"m-anna","name":"Anna","disambiguation":"Sängerin","country":"DE","inLibrary":false,"requested":null},
   {"mbid":"m-lib","name":"Anna Alt","inLibrary":true,"requested":null}],
 "albums":[{"mbid":"g-new","title":"Neu","artist":"Anna","artistMbid":"m-anna","primaryType":"Album","year":2026,
   "coverUrl":"/swiftly/v1/music/cover/release-group/g-new","inLibrary":false,"requested":null},
  {"mbid":"g-have","title":"Da","artist":"Anna","primaryType":"EP","year":2020,"inLibrary":true,"requested":null}],
 "tracks":[{"mbid":"t-1","title":"Lied","artist":"Anna","albumTitle":"Neu","durationMs":121000,"inLibrary":false,"requested":null}]}"#;

// ---- the host of the tests

/// Short waits (typing, a search's turn) end at once; the long one between two looks at the requests
/// ends when the test lets the time pass.
#[derive(Default)]
struct Clock(Arc<AtomicU32>);

struct Until(Arc<AtomicU32>, u32);

impl Future for Until {
    type Output = ();
    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        if self.0.load(Ordering::SeqCst) > self.1 {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

impl Sleeper for Clock {
    fn sleep(&self, seconds: f64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        if seconds < 10.0 {
            return Box::pin(async {});
        }
        assert!((seconds - swiftly_music_vm::POLL_SECONDS).abs() < 0.001);
        Box::pin(Until(self.0.clone(), self.0.load(Ordering::SeqCst)))
    }
}

struct Page {
    rig: Rig,
    vm: RequestsVm<MockTransport>,
    clock: Arc<Clock>,
}

impl Page {
    fn send(&self, intent: RequestsIntent) {
        self.vm.send(intent);
        self.rig.spawner.poll_all();
    }

    fn twenty_seconds_pass(&self) {
        self.clock.0.fetch_add(1, Ordering::SeqCst);
        self.rig.spawner.poll_all();
    }

    fn search(&self, text: &str) {
        self.send(RequestsIntent::SetTerm { text: text.into() });
    }

    fn ask(&self, key: &str) {
        self.send(RequestsIntent::Request { key: key.into() });
    }

    fn status(&self, key: &str) -> RequestStatus {
        self.vm.part().state_of(key)
    }

    /// Path and method of what was sent since the last call.
    fn sent(&self) -> Vec<(Method, String)> {
        let sent = self
            .rig
            .transport
            .requests()
            .iter()
            .map(|r| (r.method, r.url.path().to_owned()))
            .collect();
        self.rig.transport.clear_requests();
        sent
    }

    fn rows(&self) -> (Vec<RequestRow>, Vec<RequestRow>) {
        match &self.vm.part().lists {
            RequestLists::Loaded { mine, waiting } => (mine.clone(), waiting.clone()),
            other => panic!("expected lists, got {other:?}"),
        }
    }
}

fn account(user: &str) -> MusicAccount {
    MusicAccount::Jellyfin {
        server: "https://engine.example.org".into(),
        user_id: user.into(),
        user_name: user.into(),
        token: format!("tok-{user}"),
        server_name: "Home".into(),
        server_description: "Jellyfin".into(),
    }
}

fn library() -> Arc<dyn MusicSource> {
    Arc::new(
        MockSource::new(
            SourceKind::Jellyfin,
            AccountKey::new("https://engine.example.org", "anna"),
            "anna",
        )
        .with_albums(vec![Album {
            artist_id: Some("ar1".into()),
            ..Album::new("a1", "Alpha")
        }])
        .with_artists(vec![Artist::new("ar1", "Anna")]),
    )
}

fn page_for(mock: MockTransport, account: MusicAccount) -> Page {
    let rig = Rig::new(mock);
    rig.core.adopt(account, library());
    let clock = Arc::new(Clock::default());
    let vm = RequestsVm::new(rig.core.clone(), Locale::parse("de"), clock.clone());
    Page { rig, vm, clock }
}

fn page(mock: MockTransport) -> Page {
    page_for(mock, account("anna"))
}

fn engine() -> MockTransport {
    engine_with(RIGHTS)
}

fn engine_with(rights: &str) -> MockTransport {
    MockTransport::new()
        .route("swiftly/v1/system", 200, ENGINE)
        .route("music/requests/rights", 200, rights)
}

fn request(id: &str, mbid: &str, state: &str) -> String {
    format!(
        r#"{{"area":"music","id":"{id}","kind":"album","mbid":"{mbid}","title":"Neu","artist":"Anna","state":"{state}","userId":"anna","error":"a note","createdAt":1764950000000}}"#
    )
}

fn list(requests: &[String]) -> String {
    format!(r#"{{"requests":[{}]}}"#, requests.join(","))
}

// ---- whether it exists

#[test]
fn without_an_engine_nothing_shows_and_nothing_is_asked() {
    let p = page(MockTransport::new().route("swiftly/v1/system", 404, "Not Found"));
    assert_eq!(p.vm.part().availability, RequestsAvailability::Unknown);
    p.send(RequestsIntent::Check);
    assert_eq!(p.vm.part().availability, RequestsAvailability::Off);
    assert!(!p.vm.part().is_on());
    p.search("anna");
    p.send(RequestsIntent::PageOpened);
    p.twenty_seconds_pass();
    assert!(block_on(OutsideSearch::search(&p.vm, "anna")).is_empty());
    assert!(block_on(p.vm.new_releases(vec![], 2025)).is_empty());
    assert!(block_on(p.vm.missing("ar1", "Anna")).is_empty());
    assert_eq!(p.vm.part().search, RequestsSearch::Idle);
    assert_eq!(
        p.sent(),
        [(Method::Get, "/swiftly/v1/system".to_owned())],
        "one question, remembered"
    );

    // A Subsonic account asks nothing at all.
    let p = page_for(MockTransport::new(), common::account());
    p.send(RequestsIntent::Check);
    assert_eq!(p.vm.part().availability, RequestsAvailability::Off);
    p.search("anna");
    p.send(RequestsIntent::PageOpened);
    assert!(block_on(OutsideSearch::search(&p.vm, "anna")).is_empty());
    assert!(p.sent().is_empty());
}

#[test]
fn an_engine_without_music_requests_or_without_the_right_shows_nothing() {
    for (status, rights) in [
        (404, r#"{"code":"not_found"}"#),
        (404, r#"{"code":"music_not_set_up"}"#),
        (403, r#"{"code":"forbidden"}"#),
        (200, r#"{"request":false,"manage":false,"view":true}"#),
        (200, "{}"),
    ] {
        let p = page(
            MockTransport::new()
                .route("swiftly/v1/system", 200, ENGINE)
                .route("music/requests/rights", status, rights),
        );
        p.send(RequestsIntent::Check);
        assert_eq!(
            p.vm.part().availability,
            RequestsAvailability::Off,
            "{status} {rights}"
        );
        assert!(block_on(OutsideSearch::search(&p.vm, "anna")).is_empty());
        assert!(
            p.sent()
                .iter()
                .all(|(_, path)| !path.contains("music-requests"))
        );
    }
}

#[test]
fn the_rights_are_told_and_a_failed_question_is_asked_again() {
    let p = page(
        MockTransport::new()
            .route("swiftly/v1/system", 200, ENGINE)
            .route("music/requests/rights", 503, "")
            .route("music/requests/rights", 200, RIGHTS),
    );
    p.send(RequestsIntent::Check);
    assert_eq!(
        p.vm.part().availability,
        RequestsAvailability::Unknown,
        "not judged"
    );
    p.send(RequestsIntent::Check);
    assert_eq!(
        p.vm.part().availability,
        RequestsAvailability::On {
            manage: false,
            auto_approve: false,
            quota: Some(5),
            quota_days: 7
        }
    );
    assert_eq!(p.vm.part().image_auth.as_deref(), Some("Bearer tok-anna"));
    assert_eq!(
        p.vm.part().image_base.as_deref(),
        Some("https://engine.example.org/swiftly/v1/")
    );
}

// ---- searching

#[test]
fn a_search_shows_artists_albums_and_songs_with_what_the_library_holds_marked() {
    let p = page(engine().route("music-requests/search", 200, HITS));
    p.search("a");
    assert_eq!(
        p.vm.part().search,
        RequestsSearch::Idle,
        "one letter is too little"
    );
    assert!(p.sent().is_empty());
    p.search("  anna ");
    let RequestsSearch::Results { term, hits } = &p.vm.part().search else {
        panic!("expected results, got {:?}", p.vm.part().search);
    };
    assert_eq!(term, "anna");
    assert_eq!(hits.artists[0].key, "artist:m-anna");
    assert_eq!(hits.artists[0].line.as_deref(), Some("Sängerin \u{b7} DE"));
    assert_eq!(hits.albums[0].line.as_deref(), Some("Anna \u{b7} 2026"));
    assert_eq!(
        hits.albums[0].image_url.as_deref(),
        Some("https://engine.example.org/swiftly/v1/music/cover/release-group/g-new?size=250")
    );
    assert_eq!(hits.albums[1].kind, OutsideKind::Single);
    assert!(hits.albums[1].in_library);
    assert_eq!(hits.songs[0].line.as_deref(), Some("Anna \u{b7} Neu"));
    assert_eq!(p.status("album:g-new"), RequestStatus::Idle);
    assert_eq!(p.status("album:g-have"), RequestStatus::Available);
    assert_eq!(
        p.status("artist:m-lib"),
        RequestStatus::Idle,
        "more of an artist can be asked for"
    );
}

#[test]
fn typing_sends_only_the_last_term() {
    let p = page(engine().route("music-requests/search", 200, HITS));
    p.send(RequestsIntent::Check);
    let _ = p.sent();
    for text in ["an", "ann", "anna"] {
        p.vm.send(RequestsIntent::SetTerm { text: text.into() });
    }
    assert!(
        matches!(&p.vm.part().search, RequestsSearch::Searching { term, .. } if term == "anna")
    );
    p.rig.spawner.poll_all();
    let queries: Vec<String> = p
        .rig
        .transport
        .requests()
        .iter()
        .filter_map(|r| r.url.query().map(str::to_owned))
        .collect();
    assert_eq!(queries.len(), 1, "{queries:?}");
    assert!(queries[0].starts_with("q=anna&"));
    // The same text again is no news.
    p.search("anna");
    assert_eq!(p.sent().len(), 1);
}

#[test]
fn an_empty_answer_a_slow_down_and_a_dead_catalogue_each_say_so() {
    let mock = engine()
        .route(
            "music-requests/search",
            200,
            r#"{"artists":[],"albums":[]}"#,
        )
        .route_response(
            "music-requests/search",
            HttpResponse::new(429, r#"{"code":"rate_limited"}"#).with_header("Retry-After", "5"),
        )
        .route(
            "music-requests/search",
            502,
            r#"{"code":"external_failed"}"#,
        )
        .route("music-requests/search", 403, "{}")
        .route("music-requests/search", 200, HITS);
    let p = page(mock);
    p.search("nobody");
    assert!(matches!(p.vm.part().search, RequestsSearch::Empty { .. }));
    let message = || match &p.vm.part().search {
        RequestsSearch::Error { message, .. } => message.clone(),
        other => panic!("expected an error, got {other:?}"),
    };
    p.search("anna");
    let slow = message();
    p.send(RequestsIntent::RetrySearch);
    let dead = message();
    p.send(RequestsIntent::RetrySearch);
    let forbidden = message();
    assert_ne!(slow, dead);
    assert_ne!(dead, forbidden);
    assert_eq!(forbidden, "Dieses Konto darf das nicht.");
    p.send(RequestsIntent::RetrySearch);
    assert!(matches!(p.vm.part().search, RequestsSearch::Results { .. }));
}

/// An Engine whose search answers only when the gate opens; counts how many run side by side.
struct SlowEngine {
    mock: MockTransport,
    gate: Arc<AtomicBool>,
    running: AtomicU32,
    most: AtomicU32,
}

struct Gate(Arc<AtomicBool>);

impl Future for Gate {
    type Output = ();
    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        if self.0.load(Ordering::SeqCst) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

impl HttpTransport for SlowEngine {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, ErrorKind> {
        if request.url.path().ends_with("music-requests/search") {
            let now = self.running.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(now, Ordering::SeqCst);
            Gate(self.gate.clone()).await;
            self.running.fetch_sub(1, Ordering::SeqCst);
        }
        self.mock.send(request).await
    }
}

/// The typing pause is over at once; waiting for a search's turn takes one more poll each time.
struct Turns(Mutex<Vec<f64>>);

struct NextPoll(bool);

impl Future for NextPoll {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            return Poll::Ready(());
        }
        self.0 = true;
        Poll::Pending
    }
}

impl Sleeper for Turns {
    fn sleep(&self, seconds: f64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        self.0.lock().expect("lock").push(seconds);
        Box::pin(NextPoll(false))
    }
}

#[test]
fn there_is_never_a_second_search_on_its_way() {
    let gate = Arc::new(AtomicBool::new(false));
    let transport = Arc::new(SlowEngine {
        mock: engine().route("music-requests/search", 200, HITS),
        gate: gate.clone(),
        running: AtomicU32::new(0),
        most: AtomicU32::new(0),
    });
    let spawner = Arc::new(ManualSpawner::default());
    let dir = std::env::temp_dir().join(format!("swiftly-requests-test-{}", std::process::id()));
    let core = MusicCore::new(MusicHost {
        transport: transport.clone(),
        secrets: Arc::new(MemorySecretStore::default()),
        store: Arc::new(MemoryStore::new()),
        spawner: spawner.clone(),
        data_dir: dir.clone(),
        install_id: "install1".into(),
        device_name: "Test".into(),
        app_version: "1.0.0".into(),
    })
    .expect("core");
    core.adopt(account("anna"), library());
    let vm = RequestsVm::new(core, Locale::parse("de"), Arc::new(Turns(Mutex::default())));
    let turns = |n: u32| (0..n).for_each(|_| spawner.poll_once());
    for text in ["anna", "anna b", "anna be"] {
        vm.send(RequestsIntent::SetTerm { text: text.into() });
        turns(4);
    }
    assert_eq!(
        transport.running.load(Ordering::SeqCst),
        1,
        "the first one still runs"
    );
    gate.store(true, Ordering::SeqCst);
    turns(8);
    assert_eq!(transport.most.load(Ordering::SeqCst), 1);
    let terms: Vec<String> = transport
        .mock
        .requests()
        .iter()
        .filter(|r| r.url.path().ends_with("search"))
        .filter_map(|r| {
            r.url
                .query_pairs()
                .next()
                .map(|(_, term)| term.into_owned())
        })
        .collect();
    assert_eq!(terms, ["anna", "anna be"], "the one in between is skipped");
    assert!(matches!(&vm.part().search, RequestsSearch::Results { term, .. } if term == "anna be"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_library_search_waits_and_asks_once_more_when_it_was_too_fast() {
    let slow =
        || HttpResponse::new(429, r#"{"code":"rate_limited"}"#).with_header("Retry-After", "7");
    let rig = Rig::new(
        engine()
            .route_response("music-requests/search", slow())
            .route("music-requests/search", 200, HITS),
    );
    rig.core.adopt(account("anna"), library());
    let sleeps = Arc::new(Turns(Mutex::default()));
    let vm = RequestsVm::new(rig.core.clone(), Locale::parse("de"), sleeps.clone());
    let found = Arc::new(Mutex::new(None));
    let (put, search) = (found.clone(), OutsideSearch::search(&vm, "anna"));
    rig.spawner.spawn(Box::pin(async move {
        *put.lock().expect("lock") = Some(search.await);
    }));
    for _ in 0..12 {
        rig.spawner.poll_once();
    }
    let items = found.lock().expect("lock").take().expect("an answer");
    assert_eq!(keys(&items), ["artist:m-anna", "album:g-new", "track:t-1"]);
    let pauses = sleeps.0.lock().expect("lock").clone();
    assert_eq!(
        pauses.iter().filter(|s| (**s - 7.0).abs() < 0.001).count(),
        1,
        "{pauses:?}"
    );
}

// ---- the pages

const DISCOGRAPHY: &str = r#"{"artist":{"mbid":"m-anna","name":"Anna","country":"DE","inLibrary":true,"requested":null,"libraryArtistId":"ar1"},"albums":[
 {"mbid":"g-new","title":"Neu","artist":"Anna","artistMbid":"m-anna","primaryType":"Album","year":2026,"coverUrl":"/swiftly/v1/music/cover/release-group/g-new","inLibrary":false,"requested":null},
 {"mbid":"g-single","title":"Solo","artist":"Anna","artistMbid":"m-anna","primaryType":"Single","year":2025,"inLibrary":false,"requested":{"id":"r1","state":"pending"}},
 {"mbid":"g-live","title":"Live","artist":"Anna","artistMbid":"m-anna","primaryType":"Album","secondaryTypes":["Live"],"year":2024,"inLibrary":false,"requested":null},
 {"mbid":"g-guest","title":"Gast","artist":"Ben","artistMbid":"m-ben","primaryType":"Single","year":2023,"inLibrary":false,"requested":null}]}"#;

#[test]
fn an_artist_opens_with_albums_singles_the_rest_and_appearances() {
    let p = page(engine().route("music-requests/artists/m-anna", 200, DISCOGRAPHY));
    p.vm.send(RequestsIntent::OpenArtist {
        key: "artist:m-anna".into(),
    });
    assert_eq!(p.vm.part().artists[0].screen, OutsideArtistScreen::Loading);
    p.rig.spawner.poll_all();
    let part = p.vm.part();
    let OutsideArtistScreen::Loaded { artist } = &part.artists[0].screen else {
        panic!("expected the page, got {:?}", part.artists[0].screen);
    };
    assert_eq!(
        (artist.name.as_str(), artist.library_id.as_deref()),
        ("Anna", Some("ar1"))
    );
    let sections: Vec<(&str, Vec<&str>)> = artist
        .sections
        .iter()
        .map(|s| {
            let titles = s.items.iter().map(|i| i.title.as_str()).collect();
            (s.title.as_str(), titles)
        })
        .collect();
    assert_eq!(
        sections,
        [
            ("Alben", vec!["Neu"]),
            ("Singles und EPs", vec!["Solo"]),
            ("Weiteres", vec!["Live"]),
            ("Erscheint auf", vec!["Gast"]),
        ]
    );
    assert_eq!(artist.sections[0].items[0].line.as_deref(), Some("2026"));
    assert_eq!(
        artist.sections[3].items[0].line.as_deref(),
        Some("Ben \u{b7} 2023")
    );
    assert_eq!(p.status("album:g-single"), RequestStatus::Pending);
    p.send(RequestsIntent::CloseArtist {
        key: "artist:m-anna".into(),
    });
    assert!(p.vm.part().artists.is_empty());
}

#[test]
fn an_album_opens_with_its_songs_and_the_librarys_id() {
    let answer = r#"{"album":{"mbid":"g-new","title":"Neu","artist":"Anna","artistMbid":"m-anna","primaryType":"EP","year":2026,"libraryAlbumId":"al1"},
      "inLibrary":false,"tracks":[
      {"mbid":"t-1","disc":1,"number":1,"title":"Eins","durationMs":247000,"inLibrary":true,"requested":null},
      {"mbid":null,"disc":1,"number":2,"title":"Zwei","durationMs":null,"inLibrary":false,"requested":null}],
      "request":{"id":"r1","kind":"album","mbid":"g-new","title":"Neu","state":"partially_available"}}"#;
    let p = page(engine().route("music-requests/albums/g-new", 200, answer));
    p.send(RequestsIntent::OpenAlbum {
        key: "album:g-new".into(),
    });
    let part = p.vm.part();
    let OutsideAlbumScreen::Loaded { album } = &part.albums[0].screen else {
        panic!("expected the page, got {:?}", part.albums[0].screen);
    };
    assert_eq!(album.kind_label.as_deref(), Some("EP"));
    assert_eq!(album.artist_key.as_deref(), Some("artist:m-anna"));
    assert_eq!(album.library_id.as_deref(), Some("al1"));
    assert_eq!(album.tracks[0].duration.as_deref(), Some("4:07"));
    assert!(album.tracks[0].in_library);
    assert_eq!(
        album.tracks[1].key, None,
        "no recording, nothing to ask for"
    );
    assert_eq!(p.status("album:g-new"), RequestStatus::PartiallyAvailable);
    assert_eq!(p.status("track:t-1"), RequestStatus::Available);
}

#[test]
fn a_page_that_fails_says_why_and_opens_on_the_next_try() {
    let p = page(
        engine()
            .route(
                "music-requests/artists/m-anna",
                502,
                r#"{"code":"external_failed"}"#,
            )
            .route("music-requests/artists/m-anna", 200, DISCOGRAPHY)
            .route("music-requests/albums/g-new", 404, "{}"),
    );
    let open = RequestsIntent::OpenArtist {
        key: "artist:m-anna".into(),
    };
    p.send(open.clone());
    assert!(matches!(
        p.vm.part().artists[0].screen,
        OutsideArtistScreen::Error { .. }
    ));
    p.send(open);
    assert!(matches!(
        p.vm.part().artists[0].screen,
        OutsideArtistScreen::Loaded { .. }
    ));
    p.send(RequestsIntent::OpenAlbum {
        key: "album:g-new".into(),
    });
    let part = p.vm.part();
    let OutsideAlbumScreen::Error { message, .. } = &part.albums[0].screen else {
        panic!("expected an error");
    };
    assert_eq!(message, "Das gibt es auf dem Server nicht.");
}

#[test]
fn a_page_open_twice_stays_until_the_last_view_is_gone() {
    let album = r#"{"album":{"mbid":"g-new","title":"Neu","artist":"Anna"},"tracks":[]}"#;
    let p = page(
        engine()
            .route("music-requests/albums/g-new", 502, "{}")
            .route("music-requests/albums/g-new", 200, album),
    );
    let key = || "album:g-new".to_owned();
    p.send(RequestsIntent::OpenAlbum { key: key() });
    assert!(matches!(
        p.vm.part().albums[0].screen,
        OutsideAlbumScreen::Error { .. }
    ));
    // Trying again is no second view.
    p.send(RequestsIntent::RetryPage { key: key() });
    assert!(matches!(
        p.vm.part().albums[0].screen,
        OutsideAlbumScreen::Loaded { .. }
    ));
    p.send(RequestsIntent::OpenAlbum { key: key() });
    assert_eq!(p.vm.part().albums.len(), 1, "one page, two views");
    p.send(RequestsIntent::CloseAlbum { key: key() });
    assert!(matches!(
        p.vm.part().albums[0].screen,
        OutsideAlbumScreen::Loaded { .. }
    ));
    p.send(RequestsIntent::CloseAlbum { key: key() });
    assert!(p.vm.part().albums.is_empty());
    // One close too many does no harm.
    p.send(RequestsIntent::CloseAlbum { key: key() });
    assert!(p.vm.part().albums.is_empty());
}

#[test]
fn an_open_page_asks_again_when_the_network_is_back_and_a_closed_one_does_not() {
    let answer =
        |title: &str| format!(r#"{{"album":{{"mbid":"g-new","title":"{title}"}},"tracks":[]}}"#);
    let path = "music-requests/albums/g-new";
    let p = page(
        engine()
            .route(path, 200, &answer("Neu"))
            .route_error(path, ErrorKind::Network { code: -1009 })
            .route(path, 200, &answer("Neuer")),
    );
    let net = StartVm::new(p.rig.core.clone(), Locale::parse("de"), now());
    let goes_and_comes = || {
        net.send(StartIntent::SetOnline(false));
        net.send(StartIntent::SetOnline(true));
    };
    let title = || match &p.vm.part().albums[0].screen {
        OutsideAlbumScreen::Loaded { album } => album.title.clone(),
        other => panic!("expected the page, got {other:?}"),
    };
    let key = || "album:g-new".to_owned();
    p.send(RequestsIntent::OpenAlbum { key: key() });
    let _ = p.sent();

    net.send(StartIntent::SetOnline(true));
    p.rig.spawner.poll_all();
    assert!(p.sent().is_empty(), "it never went away");

    goes_and_comes();
    assert_eq!(title(), "Neu", "the page stays while it loads");
    p.rig.spawner.poll_all();
    assert_eq!(p.sent().len(), 1);
    assert_eq!(title(), "Neu", "a failure leaves the page");

    goes_and_comes();
    goes_and_comes();
    // The first answer is good: the second return needs none of its own.
    p.rig.spawner.poll_all();
    assert_eq!(p.sent().len(), 1);
    assert_eq!(title(), "Neuer");

    p.send(RequestsIntent::CloseAlbum { key: key() });
    goes_and_comes();
    p.rig.spawner.poll_all();
    assert!(p.sent().is_empty());
}

// ---- asking

#[test]
fn one_tap_goes_idle_sending_waiting_and_sends_kind_id_title_and_artist() {
    let p = page(
        engine()
            .route("music-requests/search", 200, HITS)
            .route_method(
                Method::Post,
                "music/requests",
                200,
                &request("r1", "g-new", "pending"),
            ),
    );
    p.search("anna");
    let _ = p.sent();
    p.vm.send(RequestsIntent::Request {
        key: "album:g-new".into(),
    });
    assert_eq!(
        p.status("album:g-new"),
        RequestStatus::Sending,
        "before the answer"
    );
    p.rig.spawner.poll_all();
    assert_eq!(p.status("album:g-new"), RequestStatus::Pending);
    let post = p.rig.transport.last_request().expect("a request");
    let body: serde_json::Value =
        serde_json::from_slice(post.body.as_deref().expect("body")).expect("json");
    assert_eq!(
        body,
        serde_json::json!({"kind":"album","mbid":"g-new","title":"Neu","artist":"Anna"})
    );
    // A second tap sends nothing, and an unknown key neither.
    let _ = p.sent();
    p.ask("album:g-new");
    p.ask("album:g-unknown");
    assert!(p.sent().is_empty());
    // An artist and a song go out as such.
    p.ask("artist:m-anna");
    p.ask("track:t-1");
    let kinds: Vec<String> = p
        .rig
        .transport
        .requests()
        .iter()
        .filter_map(|r| {
            let body: serde_json::Value = serde_json::from_slice(r.body.as_deref()?).ok()?;
            body["kind"].as_str().map(str::to_owned)
        })
        .collect();
    assert_eq!(kinds, ["artist", "track"]);
}

#[test]
fn every_refusal_of_a_request_has_its_own_status_and_only_some_ask_again() {
    let cases = [
        (
            403,
            RequestStatus::Failed {
                reason: Some("Dieses Konto darf das nicht.".into()),
            },
            true,
        ),
        (404, RequestStatus::AskedByOther, false),
        (429, RequestStatus::QuotaReached, true),
    ];
    for (code, expected, again) in cases {
        let p = page(
            engine()
                .route("music-requests/search", 200, HITS)
                .route_method(Method::Post, "music/requests", code, "{}")
                .route_method(
                    Method::Post,
                    "music/requests",
                    200,
                    &request("r1", "g-new", "approved"),
                ),
        );
        p.search("anna");
        p.ask("album:g-new");
        assert_eq!(p.status("album:g-new"), expected, "{code}");
        let part = p.vm.part();
        let state = part
            .states
            .iter()
            .find(|s| s.key == "album:g-new")
            .expect("a state");
        assert_eq!(state.can_request, again, "{code}");
        assert!(state.detail.is_some(), "{code} explains itself");
        p.ask("album:g-new");
        let after = if again {
            RequestStatus::Approved
        } else {
            expected
        };
        assert_eq!(p.status("album:g-new"), after, "{code}");
    }
    // A gateway's own page and a text that is no answer: nothing was asked for, however good the status.
    let page_of_a_gateway =
        HttpResponse::new(200, "<html>Sign in</html>").with_header("Content-Type", "text/html");
    for answer in [page_of_a_gateway, HttpResponse::new(200, "ok")] {
        let p = page(
            engine()
                .route("music-requests/search", 200, HITS)
                .route_response("swiftly/v1/music/requests", answer),
        );
        p.send(RequestsIntent::Check);
        p.search("anna");
        p.ask("album:g-new");
        assert!(matches!(
            p.status("album:g-new"),
            RequestStatus::Failed { reason: Some(_) }
        ));
    }
    // The catalogue or the server is away: a failure that a tap repeats.
    for code in [502, 500] {
        let p = page(
            engine()
                .route("music-requests/search", 200, HITS)
                .route_method(Method::Post, "music/requests", code, "{}"),
        );
        p.search("anna");
        p.ask("album:g-new");
        assert!(matches!(
            p.status("album:g-new"),
            RequestStatus::Failed { reason: Some(_) }
        ));
    }
}

#[test]
fn requests_switched_off_while_the_app_is_open_go_away_and_nobody_asked_before() {
    const SWITCHED_OFF: &str = r#"{"code":"music_not_set_up"}"#;
    let p = page(
        engine()
            .route("music-requests/search", 200, HITS)
            .route_method(Method::Post, "music/requests", 404, SWITCHED_OFF),
    );
    p.search("anna");
    p.ask("album:g-new");
    assert_eq!(p.vm.part().availability, RequestsAvailability::Off);
    assert!(
        p.vm.part()
            .states
            .iter()
            .all(|s| s.status != RequestStatus::AskedByOther)
    );

    let p = page(engine().route("music-requests/search", 404, SWITCHED_OFF));
    p.search("anna");
    assert_eq!(p.vm.part().availability, RequestsAvailability::Off);
    assert_eq!(p.vm.part().search, RequestsSearch::Idle);
}

/// Whatever is asked first after the switch: the requests go away without an error.
#[test]
fn requests_switched_off_go_away_wherever_the_server_says_so_first() {
    const SWITCHED_OFF: &str = r#"{"code":"music_not_set_up"}"#;
    let gone = |p: &Page, what: &str| {
        let part = p.vm.part();
        assert_eq!(part.availability, RequestsAvailability::Off, "{what}");
        assert!(part.states.is_empty(), "{what}");
        assert!(part.notice.is_none(), "{what}");
        assert!(!matches!(part.lists, RequestLists::Error { .. }), "{what}");
        if let RequestLists::Loaded { mine, waiting } = &part.lists {
            assert!(mine.is_empty() && waiting.is_empty(), "{what}");
        }
    };

    let p = page(engine().route("music-requests/artists/m-anna", 404, SWITCHED_OFF));
    p.send(RequestsIntent::OpenArtist {
        key: "artist:m-anna".into(),
    });
    gone(&p, "an artist page");

    let p = page(engine().route("music-requests/albums/g-new", 404, SWITCHED_OFF));
    p.send(RequestsIntent::OpenAlbum {
        key: "album:g-new".into(),
    });
    gone(&p, "an album page");

    let p = page(engine().route("music-requests/search", 404, SWITCHED_OFF));
    assert!(block_on(OutsideSearch::search(&p.vm, "anna")).is_empty());
    gone(&p, "the library's search");

    // The list is there, then the next look finds the switch off.
    let with_list = || {
        engine().route_method(
            Method::Get,
            "music/requests",
            200,
            &list(&[request("r1", "g-new", "pending")]),
        )
    };
    let p = page(with_list().route_method(Method::Get, "music/requests", 404, SWITCHED_OFF));
    p.send(RequestsIntent::PageOpened);
    assert_eq!(p.rows().0.len(), 1);
    p.twenty_seconds_pass();
    gone(&p, "the list");

    let p = page(with_list().route_method(Method::Delete, "music/requests/r1", 404, SWITCHED_OFF));
    p.send(RequestsIntent::PageOpened);
    p.send(RequestsIntent::Withdraw { id: "r1".into() });
    gone(&p, "a withdrawal");
}

#[test]
fn every_state_of_the_server_has_a_status_and_only_a_refusal_shows_the_note() {
    let note = Some("a note".to_owned());
    // The server's words for a failure are not for everybody.
    let own = Some("Das konnte nicht geholt werden.".to_owned());
    for (wire, status) in [
        ("pending", RequestStatus::Pending),
        ("approved", RequestStatus::Approved),
        ("processing", RequestStatus::Processing),
        ("partially_available", RequestStatus::PartiallyAvailable),
        ("available", RequestStatus::Available),
        (
            "declined",
            RequestStatus::Declined {
                reason: note.clone(),
            },
        ),
        (
            "failed",
            RequestStatus::Failed {
                reason: own.clone(),
            },
        ),
    ] {
        let p = page(engine().route_method(
            Method::Get,
            "music/requests",
            200,
            &list(&[request("r1", "g-new", wire)]),
        ));
        p.send(RequestsIntent::PageOpened);
        assert_eq!(p.status("album:g-new"), status, "{wire}");
        let (mine, _) = p.rows();
        assert_eq!(mine[0].status, status);
        assert!(!mine[0].label.is_empty());
        let refused = matches!(wire, "declined" | "failed");
        let detail = match wire {
            "declined" => note.clone(),
            "failed" => own.clone(),
            _ => None,
        };
        assert_eq!(mine[0].detail, detail, "{wire}");
        assert_eq!(mine[0].can_retry, refused, "{wire}");
        assert_eq!(mine[0].can_withdraw, wire == "pending", "{wire}");
        assert!(!mine[0].can_decide);
    }
    // A state of a newer server costs only itself.
    let p = page(engine().route_method(
        Method::Get,
        "music/requests",
        200,
        &list(&[
            request("r1", "g-1", "brand_new"),
            request("r2", "g-2", "pending"),
        ]),
    ));
    p.send(RequestsIntent::PageOpened);
    assert_eq!(p.status("album:g-1"), RequestStatus::Idle);
    assert_eq!(p.rows().0.len(), 1);
}

#[test]
fn a_manager_reads_what_the_server_says_about_a_failure() {
    let p = page(engine_with(MANAGER).route_method(
        Method::Get,
        "music/requests",
        200,
        &list(&[request("r1", "g-new", "failed")]),
    ));
    p.send(RequestsIntent::PageOpened);
    assert_eq!(p.rows().0[0].detail.as_deref(), Some("a note"));
}

/// The Engine leaves the field out where it cannot tell (Soulseek, Lidarr, while sorting in).
#[test]
fn a_row_says_how_far_it_is_loaded_only_while_the_server_can_tell() {
    for (state, field, percent) in [
        ("processing", r#""percent":42"#, Some(42)),
        ("processing", r#""percent":0"#, Some(0)),
        ("processing", r#""x":1"#, None),
        ("processing", r#""percent":null"#, None),
        ("processing", r#""percent":140"#, None),
        ("processing", r#""percent":"half""#, None),
        ("available", r#""percent":100"#, None),
    ] {
        let one = request("r1", "g-new", state).replacen('{', &format!("{{{field},"), 1);
        let p = page(engine().route_method(Method::Get, "music/requests", 200, &list(&[one])));
        p.send(RequestsIntent::PageOpened);
        assert_eq!(p.rows().0[0].percent, percent, "{state} {field}");
    }
}

#[test]
fn a_declined_request_is_asked_for_again_from_the_list() {
    let p = page(
        engine()
            .route_method(
                Method::Get,
                "music/requests",
                200,
                &list(&[request("r1", "g-new", "declined")]),
            )
            .route_method(
                Method::Post,
                "music/requests",
                200,
                &request("r2", "g-new", "pending"),
            ),
    );
    p.send(RequestsIntent::PageOpened);
    p.ask("album:g-new");
    assert_eq!(p.status("album:g-new"), RequestStatus::Pending);
    let (mine, _) = p.rows();
    assert_eq!(
        mine.iter()
            .map(|r| (r.id.as_str(), r.can_retry))
            .collect::<Vec<_>>(),
        [("r2", false), ("r1", false)],
        "nothing to repeat while the new one waits"
    );
}

// ---- following

#[test]
fn requests_are_followed_only_while_a_page_is_open_until_the_library_has_them() {
    let at = |state: &str| list(&[request("r1", "g-new", state)]);
    let p = page(
        engine()
            .route_method(Method::Get, "music/requests", 200, &at("pending"))
            .route_method(Method::Get, "music/requests", 200, &at("processing"))
            .route_method(Method::Get, "music/requests", 200, &at("available")),
    );
    p.send(RequestsIntent::Check);
    let _ = p.sent();
    p.twenty_seconds_pass();
    assert!(p.sent().is_empty(), "no page, no question");
    p.send(RequestsIntent::PageOpened);
    assert_eq!(p.status("album:g-new"), RequestStatus::Pending);
    p.twenty_seconds_pass();
    assert_eq!(p.status("album:g-new"), RequestStatus::Processing);
    assert_eq!(p.vm.part().library_changes, 0);
    // Two pages, one closes: still followed. None open: the questions stop.
    p.send(RequestsIntent::PageOpened);
    p.send(RequestsIntent::PageClosed);
    p.send(RequestsIntent::PageClosed);
    let _ = p.sent();
    p.twenty_seconds_pass();
    p.twenty_seconds_pass();
    assert!(p.sent().is_empty(), "closed pages ask nothing");
    // Back on the page: it came in meanwhile.
    p.send(RequestsIntent::PageOpened);
    let part = p.vm.part();
    assert_eq!(p.status("album:g-new"), RequestStatus::Available);
    assert_eq!(part.library_changes, 1, "the host asks the library again");
    assert_eq!(part.arrivals.len(), 1);
    assert_eq!(part.arrivals[0].title, "Neu");
    assert_eq!(
        part.arrivals[0].image_url.as_deref(),
        Some("https://engine.example.org/swiftly/v1/music/cover/release-group/g-new?size=250")
    );
    assert_eq!(part.arrivals[0].library_id, None, "no list says it");
    // Nothing is under way any more: nothing to ask.
    let _ = p.sent();
    p.twenty_seconds_pass();
    assert!(p.sent().is_empty());
    p.send(RequestsIntent::DismissArrival {
        key: "album:g-new".into(),
    });
    assert!(p.vm.part().arrivals.is_empty());
}

#[test]
fn an_arrival_opens_in_the_library_once_a_page_said_where() {
    let page_text = r#"{"album":{"mbid":"g-new","title":"Neu","artist":"Anna","inLibrary":true,"libraryAlbumId":"al1"},"inLibrary":true,"tracks":[]}"#;
    let p = page(
        engine()
            .route_method(
                Method::Get,
                "music/requests",
                200,
                &list(&[request("r1", "g-new", "processing")]),
            )
            .route("music-requests/albums/g-new", 200, page_text),
    );
    p.send(RequestsIntent::PageOpened);
    assert!(p.vm.part().arrivals.is_empty());
    p.send(RequestsIntent::OpenAlbum {
        key: "album:g-new".into(),
    });
    let part = p.vm.part();
    assert_eq!(part.arrivals.len(), 1);
    assert_eq!(part.arrivals[0].library_id.as_deref(), Some("al1"));
}

#[test]
fn a_song_that_arrives_shows_the_cover_of_its_album() {
    let hits = r#"{"tracks":[{"mbid":"t-1","title":"Lied","artist":"Anna","albumMbid":"g-new","inLibrary":false,"requested":null}]}"#;
    let at = |state: &str| {
        list(&[request("r1", "t-1", state).replacen(r#""kind":"album""#, r#""kind":"track""#, 1)])
    };
    let p = page(
        engine()
            .route("music-requests/search", 200, hits)
            .route_method(Method::Get, "music/requests", 200, &at("processing"))
            .route_method(Method::Get, "music/requests", 200, &at("available")),
    );
    p.search("lied");
    p.send(RequestsIntent::PageOpened);
    p.twenty_seconds_pass();
    let part = p.vm.part();
    assert_eq!(part.arrivals.len(), 1);
    assert_eq!(part.arrivals[0].kind, OutsideKind::Song);
    assert_eq!(
        part.arrivals[0].image_url.as_deref(),
        Some("https://engine.example.org/swiftly/v1/music/cover/release-group/g-new?size=250")
    );
    assert_eq!(part.arrivals[0].library_id, None);
}

#[test]
fn a_manager_reads_who_asked() {
    let named = request("r1", "g-1", "pending").replacen('{', r#"{"userName":" Ben ","#, 1);
    let mock = engine_with(MANAGER)
        // The own list first, then the waiting ones.
        .route_method(Method::Get, "music/requests", 200, &list(&[]))
        .route_method(
            Method::Get,
            "music/requests",
            200,
            &list(&[named, request("r2", "g-2", "pending")]),
        );
    let p = page(mock);
    p.send(RequestsIntent::PageOpened);
    let (_, waiting) = p.rows();
    let people: Vec<Option<&str>> = waiting.iter().map(|r| r.person.as_deref()).collect();
    assert_eq!(people, [Some("Ben"), None], "a deleted account has no name");
}

#[test]
fn nothing_is_followed_while_the_app_is_in_the_back() {
    let p = page(engine_with(MANAGER).route_method(
        Method::Get,
        "music/requests",
        200,
        &list(&[request("r1", "g-new", "pending")]),
    ));
    p.send(RequestsIntent::PageOpened);
    p.send(RequestsIntent::Foreground { front: false });
    let _ = p.sent();
    p.twenty_seconds_pass();
    p.twenty_seconds_pass();
    assert!(p.sent().is_empty());
    p.send(RequestsIntent::Foreground { front: true });
    assert!(!p.sent().is_empty(), "the first look comes at once");
    // Coming to the front again starts nothing twice.
    p.send(RequestsIntent::Foreground { front: true });
    assert!(p.sent().is_empty());
}

#[test]
fn many_requests_of_others_are_all_looked_at_in_turn() {
    let albums: Vec<String> = (0..12)
        .map(|n| {
            format!(
                r#"{{"mbid":"g{n}","title":"T{n}","inLibrary":false,"requested":{{"id":"r{n}","state":"processing"}}}}"#
            )
        })
        .collect();
    let p = page(
        engine()
            .route(
                "music-requests/search",
                200,
                &format!(r#"{{"albums":[{}]}}"#, albums.join(",")),
            )
            .route_method(Method::Get, "music/requests", 200, &list(&[])),
    );
    p.search("anna");
    let _ = p.sent();
    let mut seen = std::collections::BTreeSet::new();
    let mut look = || {
        let ids: Vec<String> = p
            .sent()
            .into_iter()
            .filter_map(|(_, path)| {
                path.split_once("music/requests/r")
                    .map(|(_, id)| id.to_owned())
            })
            .filter(|id| id.parse::<u32>().is_ok())
            .collect();
        assert_eq!(ids.len(), 10, "{ids:?}");
        seen.extend(ids);
    };
    p.send(RequestsIntent::PageOpened);
    look();
    p.twenty_seconds_pass();
    look();
    assert_eq!(seen.len(), 12);
}

#[test]
fn what_was_there_before_is_no_arrival() {
    let p = page(engine().route_method(
        Method::Get,
        "music/requests",
        200,
        &list(&[request("r1", "g-new", "available")]),
    ));
    p.send(RequestsIntent::PageOpened);
    assert_eq!(p.vm.part().library_changes, 0);
    assert!(p.vm.part().arrivals.is_empty());
}

#[test]
fn a_request_of_somebody_else_is_followed_by_its_id() {
    let hits = HITS.replacen(
        r#""inLibrary":false,"requested":null},
  {"mbid":"g-have""#,
        r#""inLibrary":false,"requested":{"id":"r9","state":"processing"}},
  {"mbid":"g-have""#,
        1,
    );
    let p = page(
        engine()
            .route("music-requests/search", 200, &hits)
            .route_method(Method::Get, "music/requests", 200, &list(&[]))
            .route_method(
                Method::Get,
                "music/requests/r9",
                200,
                &request("r9", "g-new", "available"),
            ),
    );
    p.search("anna");
    assert_eq!(p.status("album:g-new"), RequestStatus::Processing);
    p.send(RequestsIntent::PageOpened);
    assert_eq!(p.status("album:g-new"), RequestStatus::Available);
    assert!(p.rows().0.is_empty(), "not one of mine");
}

// ---- taking back and deciding

#[test]
fn a_waiting_request_is_withdrawn_and_can_be_asked_for_again() {
    let p = page(
        engine()
            .route_method(
                Method::Get,
                "music/requests",
                200,
                &list(&[request("r1", "g-new", "pending")]),
            )
            .route_method(Method::Get, "music/requests", 200, &list(&[]))
            .route_method(
                Method::Delete,
                "music/requests/r1",
                200,
                r#"{"deleted":true}"#,
            ),
    );
    p.send(RequestsIntent::PageOpened);
    p.vm.send(RequestsIntent::Withdraw { id: "r1".into() });
    assert!(p.rows().0[0].busy);
    p.rig.spawner.poll_all();
    assert!(p.rows().0.is_empty());
    assert_eq!(p.status("album:g-new"), RequestStatus::Idle);
}

#[test]
fn a_request_approved_meanwhile_is_not_withdrawn_but_shown_as_it_is() {
    let p = page(
        engine()
            .route_method(
                Method::Get,
                "music/requests",
                200,
                &list(&[request("r1", "g-new", "pending")]),
            )
            .route_method(
                Method::Get,
                "music/requests",
                200,
                &list(&[request("r1", "g-new", "approved")]),
            )
            .route_method(Method::Delete, "music/requests/r1", 403, "{}"),
    );
    p.send(RequestsIntent::PageOpened);
    p.send(RequestsIntent::Withdraw { id: "r1".into() });
    assert_eq!(p.status("album:g-new"), RequestStatus::Approved);
    assert_eq!(p.vm.part().notice, None);
    assert!(!p.rows().0[0].busy);
}

#[test]
fn a_manager_sees_what_waits_and_approves_or_declines_it() {
    let both = list(&[
        request("r1", "g-1", "pending"),
        request("r2", "g-2", "pending"),
    ]);
    let mock = engine_with(MANAGER)
        // Every look reads the own list first, then the waiting ones.
        .route_method(Method::Get, "music/requests", 200, &list(&[]))
        .route_method(Method::Get, "music/requests", 200, &both)
        .route_method(Method::Get, "music/requests", 200, &list(&[]))
        .route_method(
            Method::Get,
            "music/requests",
            200,
            &list(&[request("r2", "g-2", "pending")]),
        )
        .route_method(Method::Get, "music/requests", 200, &list(&[]))
        .route_method(Method::Post, "requests/r1/approve", 200, "{}")
        .route_method(Method::Post, "requests/r2/decline", 500, "{}")
        .route_method(Method::Post, "requests/r2/decline", 200, "{}");
    let p = page(mock);
    p.send(RequestsIntent::PageOpened);
    assert!(matches!(
        p.vm.part().availability,
        RequestsAvailability::On {
            manage: true,
            quota: None,
            ..
        }
    ));
    let (_, waiting) = p.rows();
    assert_eq!(waiting.len(), 2);
    assert!(waiting.iter().all(|r| r.can_decide && !r.can_withdraw));
    p.send(RequestsIntent::Approve { id: "r1".into() });
    assert_eq!(
        p.rows().1.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["r2"]
    );
    let decline = RequestsIntent::Decline {
        id: "r2".into(),
        reason: Some("too long".into()),
    };
    p.vm.send(decline.clone());
    p.rig.spawner.poll_once();
    assert!(p.vm.part().notice.is_some(), "a failure is told");
    p.rig.spawner.poll_all();
    p.send(RequestsIntent::DismissNotice);
    assert_eq!(p.vm.part().notice, None);
    p.vm.send(decline);
    p.rig.spawner.poll_all();
    assert!(p.rows().1.is_empty());
    let decided = p
        .rig
        .transport
        .requests()
        .into_iter()
        .rfind(|r| r.url.path().ends_with("decline"))
        .expect("sent");
    assert_eq!(
        decided.body.as_deref(),
        Some(br#"{"reason":"too long"}"#.as_slice())
    );
}

// ---- the account

#[test]
fn another_account_starts_empty() {
    let p = page(
        engine()
            .route("music-requests/search", 200, HITS)
            .route_method(
                Method::Post,
                "music/requests",
                200,
                &request("r1", "g-new", "pending"),
            ),
    );
    p.search("anna");
    p.ask("album:g-new");
    assert_eq!(p.status("album:g-new"), RequestStatus::Pending);
    p.rig.core.adopt(account("ben"), library());
    p.send(RequestsIntent::Check);
    let part = p.vm.part();
    assert_eq!(part.search, RequestsSearch::Idle);
    assert!(part.states.is_empty());
    assert!(part.is_on());
    assert_eq!(part.image_auth.as_deref(), Some("Bearer tok-ben"));
    // Signed in to Subsonic: everything is gone.
    p.rig
        .core
        .adopt(common::account(), Arc::new(common::music()));
    p.send(RequestsIntent::Check);
    assert_eq!(p.vm.part().availability, RequestsAvailability::Off);
    assert_eq!(p.vm.part().image_auth, None);
}

// ---- what the other pages get

fn keys(items: &[OutsideItem]) -> Vec<&str> {
    items.iter().map(|i| i.key.as_str()).collect()
}

#[test]
fn the_library_search_gets_artists_albums_then_songs_the_library_lacks() {
    let p = page(engine().route("music-requests/search", 200, HITS));
    let items = block_on(OutsideSearch::search(&p.vm, "anna"));
    assert_eq!(keys(&items), ["artist:m-anna", "album:g-new", "track:t-1"]);
    // What it showed can be asked for.
    p.ask("track:t-1");
    assert_eq!(p.status("track:t-1"), RequestStatus::Pending);
}

#[test]
fn the_start_page_gets_the_new_releases() {
    let p = page(engine().route(
        "music/discover/new-releases",
        200,
        r#"{"available":true,"items":[{"mbid":"g-new","title":"Neu","artist":"Anna","artistMbid":"m-anna","primaryType":"Single","releasedOn":"2026-02-03","coverUrl":"/swiftly/v1/music/cover/release-group/g-new"}]}"#,
    ));
    let items = block_on(p.vm.new_releases(vec![], 2025));
    assert_eq!(keys(&items), ["album:g-new"]);
    assert_eq!(
        (items[0].kind, items[0].year),
        (OutsideKind::Single, Some(2026))
    );
    p.ask("album:g-new");
    assert_eq!(p.status("album:g-new"), RequestStatus::Pending);
}

#[test]
fn the_artist_page_asks_through_the_same_statuses() {
    let p = page(
        engine()
            .route(
                "swiftly/v1/music/artists/ar1",
                200,
                r#"{"artist":{"id":"ar1","mbid":"m-anna"}}"#,
            )
            .route("music-requests/artists/m-anna", 200, DISCOGRAPHY)
            .route_method(
                Method::Post,
                "music/requests",
                200,
                &request("r1", "g-new", "pending"),
            ),
    );
    let artist = ArtistVm::new(
        p.rig.core.clone(),
        Locale::parse("de"),
        "ar1",
        Arc::new(RecordingSink::default()),
        now(),
    );
    artist.set_missing_releases(Arc::new(p.vm.clone()));
    artist.send(ArtistIntent::Load);
    p.rig.spawner.poll_all();
    let missing = || match &artist.view().screen {
        ArtistScreen::Loaded { missing, .. } => missing.clone(),
        other => panic!("expected the page, got {other:?}"),
    };
    assert_eq!(
        missing()
            .iter()
            .map(|m| (m.key.clone(), m.phase))
            .collect::<Vec<_>>(),
        [
            ("album:g-new".to_owned(), RequestPhase::Idle),
            ("album:g-single".to_owned(), RequestPhase::Requested)
        ]
    );
    assert_eq!(p.status("album:g-single"), RequestStatus::Pending);
    let _ = p.sent();
    // "Alle holen" asks for what was not asked for yet, one request each.
    artist.send(ArtistIntent::GetAllMissing);
    p.rig.spawner.poll_all();
    assert_eq!(
        p.sent(),
        [(Method::Post, "/swiftly/v1/music/requests".to_owned())]
    );
    assert_eq!(missing()[0].phase, RequestPhase::Requested);
    assert_eq!(p.status("album:g-new"), RequestStatus::Pending);
}

#[test]
fn get_all_ends_when_the_quota_is_used_up() {
    let albums: Vec<String> = (0..6)
        .map(|n| {
            format!(
                r#"{{"mbid":"g{n}","title":"T{n}","artist":"Anna","artistMbid":"m-anna","primaryType":"Album","inLibrary":false}}"#
            )
        })
        .collect();
    let p = page(
        engine()
            .route(
                "swiftly/v1/music/artists/ar1",
                200,
                r#"{"artist":{"id":"ar1","mbid":"m-anna"}}"#,
            )
            .route(
                "music-requests/artists/m-anna",
                200,
                &format!(r#"{{"albums":[{}]}}"#, albums.join(",")),
            )
            .route_method(Method::Post, "music/requests", 200, "{}")
            .route_method(Method::Post, "music/requests", 429, "{}"),
    );
    let artist = ArtistVm::new(
        p.rig.core.clone(),
        Locale::parse("de"),
        "ar1",
        Arc::new(RecordingSink::default()),
        now(),
    );
    artist.set_missing_releases(Arc::new(p.vm.clone()));
    artist.send(ArtistIntent::Load);
    p.rig.spawner.poll_all();
    let _ = p.sent();
    artist.send(ArtistIntent::GetAllMissing);
    p.rig.spawner.poll_all();
    assert_eq!(
        p.sent().len(),
        3,
        "one taken, two refused, the rest is not tried"
    );
}

// ---- why it does not get on

#[test]
fn a_code_of_the_server_becomes_a_sentence_for_everybody() {
    let whole = "Dein Server holt nur ganze Alben.";
    let nobody = "Das bietet gerade niemand an.";
    let so_far = "Bisher bietet das niemand an. Der Server sucht weiter.";
    let generic = "Das konnte nicht geholt werden.";
    for (kind, state, code, detail, search) in [
        ("track", "failed", r#""no_single_songs""#, Some(whole), true),
        ("album", "failed", r#""nobody_has_it""#, Some(nobody), false),
        (
            "album",
            "processing",
            r#""nobody_has_it""#,
            Some(so_far),
            false,
        ),
        ("album", "available", r#""nobody_has_it""#, None, false),
        // A code of a later server, and no code at all.
        ("album", "failed", r#""moon_phase""#, Some(generic), false),
        ("album", "failed", "null", Some(generic), false),
        ("album", "processing", "7", None, false),
    ] {
        let one = request("r1", "g-new", state)
            .replacen("\"album\"", &format!("\"{kind}\""), 1)
            .replacen('{', &format!(r#"{{"errorCode":{code},"#), 1);
        let p = page(engine().route_method(Method::Get, "music/requests", 200, &list(&[one])));
        p.send(RequestsIntent::PageOpened);
        let row = p.rows().0.remove(0);
        assert_eq!(row.detail.as_deref(), detail, "{state} {code}");
        let term = row.album_search.map(|s| (s.label, s.term));
        let expected = ("Album suchen".to_owned(), "Anna Neu".to_owned());
        assert_eq!(term, search.then_some(expected), "{state} {code}");
        // The page of the thing itself says the same.
        let part = p.vm.part();
        assert_eq!(part.states[0].detail.as_deref(), detail, "{state} {code}");
    }
}

/// An album of which only some songs are left: the catalogue says so, and the request that once
/// brought it must not put it back into the library.
#[test]
fn an_old_request_does_not_bring_back_what_the_library_lacks() {
    let at = |state: &str| list(&[request("r1", "g-new", state)]);
    let p = page(
        engine()
            .route("music-requests/search", 200, HITS)
            .route_method(Method::Get, "music/requests", 200, &at("available")),
    );
    p.search("anna");
    assert_eq!(p.status("album:g-new"), RequestStatus::Idle);
    p.send(RequestsIntent::PageOpened);
    assert_eq!(p.status("album:g-new"), RequestStatus::Idle, "ask again");

    // Under way until now: that is an arrival, whatever the catalogue said before.
    let p = page(
        engine()
            .route("music-requests/search", 200, HITS)
            .route_method(Method::Get, "music/requests", 200, &at("processing"))
            .route_method(Method::Get, "music/requests", 200, &at("available")),
    );
    p.search("anna");
    p.send(RequestsIntent::PageOpened);
    assert_eq!(p.status("album:g-new"), RequestStatus::Processing);
    p.twenty_seconds_pass();
    assert_eq!(p.status("album:g-new"), RequestStatus::Available);
    assert_eq!(p.vm.part().arrivals.len(), 1);
}
