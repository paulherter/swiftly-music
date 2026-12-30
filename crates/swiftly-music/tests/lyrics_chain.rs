//! The chain of lyrics sources: the account's server first (OpenSubsonic structured, OpenSubsonic
//! `getLyrics`, Jellyfin), LrcLib only when the server has none, the answer kept per track in the
//! entity cache. Every source against recorded answers.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use futures_executor::block_on;
use swiftly_cache::{CacheConfig, EntityCache};
use swiftly_jellyfin::{ClientConfig, JellyfinClient, ServerKind, Session};
use swiftly_music::jellyfin_source::JellyfinMusic;
use swiftly_music::lrclib::{Found, Hit, LrcLibClient};
use swiftly_music::lyrics_lookup::{LyricsLookup, LyricsOrigin};
use swiftly_music::{MusicError, SubsonicMusic, Track};
use swiftly_net::{ErrorKind, HttpRequest, HttpResponse, HttpTransport, MockTransport, Timer};
use swiftly_subsonic::{Credentials, SubsonicClient};

const GET_SYNCED: &str = include_str!("fixtures/lrclib/get_synced.json");
const GET_PLAIN: &str = include_str!("fixtures/lrclib/get_plain.json");
const GET_INSTRUMENTAL: &str = include_str!("fixtures/lrclib/get_instrumental.json");
const NOT_FOUND: &str = include_str!("fixtures/lrclib/not_found.json");
const SEARCH: &str = include_str!("fixtures/lrclib/search.json");
const JELLYFIN_LYRICS: &str = include_str!("fixtures/jellyfin/lyrics.json");
const SUB_EXTENSIONS: &str =
    include_str!("../../swiftly-subsonic/tests/fixtures/getOpenSubsonicExtensions.json");
const SUB_NO_EXTENSIONS: &str = include_str!("../../swiftly-subsonic/tests/fixtures/fehler70.json");
const SUB_STRUCTURED: &str =
    include_str!("../../swiftly-subsonic/tests/fixtures/getLyricsBySongId.json");
const SUB_LEGACY: &str = include_str!("../../swiftly-subsonic/tests/fixtures/getLyrics.json");

/// A transport the test keeps a hand on, to read what LrcLib was asked.
#[derive(Clone)]
struct Seen(Arc<MockTransport>);

impl HttpTransport for Seen {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl std::future::Future<Output = Result<HttpResponse, ErrorKind>> + Send {
        self.0.send(request)
    }
}

/// A timer that never fires: no head start, no grace, no limit (the answers come at once).
struct Never;

impl Timer for Never {
    fn sleep(
        &self,
        _: std::time::Duration,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        Box::pin(std::future::pending())
    }
}

fn never_timer() -> Arc<dyn Timer> {
    Arc::new(Never)
}

fn track(id: &str) -> Track {
    Track {
        artist: Some("Lina Brenner".into()),
        album: Some("Nachtfahrt".into()),
        duration_secs: Some(214.0),
        ..Track::new(id, "Nachtfahrt")
    }
}

fn jellyfin(mock: MockTransport) -> JellyfinMusic<MockTransport> {
    let server = "https://musik.example.de";
    let client =
        JellyfinClient::new(mock, server, ClientConfig::new("g", "iPhone", "1.0.0")).unwrap();
    client.set_session(Some(Session {
        access_token: "tok".into(),
        user_id: "u1".into(),
        user_name: "Paula".into(),
        server_url: server.into(),
        kind: ServerKind::Jellyfin,
    }));
    JellyfinMusic::from_client(client).unwrap()
}

fn subsonic(mock: MockTransport) -> SubsonicMusic<MockTransport> {
    let credentials = Credentials::new("https://music.example.org", "demo", "demo").unwrap();
    SubsonicMusic::new(SubsonicClient::new(mock, credentials).with_salt("abc"))
}

fn make_lookup(lrclib: MockTransport) -> (LyricsLookup<Seen>, Seen) {
    let seen = Seen(Arc::new(lrclib));
    let cache = EntityCache::in_memory(CacheConfig::default()).unwrap();
    let client = LrcLibClient::new(seen.clone(), "1.4");
    (LyricsLookup::new(cache, client, never_timer()), seen)
}

fn texts(l: &swiftly_music::Lyrics) -> Vec<&str> {
    l.lines().iter().map(|x| x.text.as_str()).collect()
}

fn lrclib_calls(seen: &Seen) -> Vec<String> {
    seen.0
        .requests()
        .iter()
        .map(|r| r.url.path().to_owned())
        .collect()
}

// 1. OpenSubsonic structured lyrics: LrcLib is never asked, the second ask never leaves the cache
#[test]
fn opensubsonic_structured_lyrics_win_and_are_kept_per_track() {
    let source = subsonic(
        MockTransport::new()
            .route("getOpenSubsonicExtensions.view", 200, SUB_EXTENSIONS)
            .route("getLyricsBySongId.view", 200, SUB_STRUCTURED),
    );
    let (lookup, seen) = make_lookup(MockTransport::new());
    let first = block_on(lookup.find(&source, &track("s1"), true)).unwrap();
    let found = first.found.expect("lyrics");
    assert_eq!(found.origin, LyricsOrigin::Server);
    assert!(found.lyrics.is_synced());
    assert_eq!(found.lyrics.lines()[1].time_secs, Some(4.3));
    let asked = source.client().transport().requests().len();
    let second = block_on(lookup.find(&source, &track("s1"), true)).unwrap();
    assert_eq!(second.found.unwrap().lyrics, found.lyrics);
    assert_eq!(source.client().transport().requests().len(), asked);
    assert!(lrclib_calls(&seen).is_empty());
}

// 1b. A server without `songLyrics` is asked with the old `getLyrics`
#[test]
fn opensubsonic_without_the_extension_falls_back_to_get_lyrics() {
    let source = subsonic(
        MockTransport::new()
            .route("getOpenSubsonicExtensions.view", 200, SUB_NO_EXTENSIONS)
            .route("getLyrics.view", 200, SUB_LEGACY),
    );
    let (lookup, seen) = make_lookup(MockTransport::new());
    let out = block_on(lookup.find(&source, &track("s2"), true)).unwrap();
    assert_eq!(out.found.expect("lyrics").origin, LyricsOrigin::Server);
    assert!(lrclib_calls(&seen).is_empty());
}

// 2. Jellyfin `/Audio/{id}/Lyrics`
#[test]
fn jellyfin_lyrics_win_over_lrclib() {
    let source = jellyfin(MockTransport::new().route("Audio/j1/Lyrics", 200, JELLYFIN_LYRICS));
    let (lookup, seen) = make_lookup(MockTransport::new());
    let out = block_on(lookup.find(&source, &track("j1"), true)).unwrap();
    let found = out.found.expect("lyrics");
    assert_eq!(found.origin, LyricsOrigin::Server);
    let starts: Vec<Option<f64>> = found.lyrics.lines().iter().map(|l| l.time_secs).collect();
    assert_eq!(starts, [Some(0.0), Some(4.2), Some(8.0), Some(9.05)]);
    assert!(lrclib_calls(&seen).is_empty());
}

// 3. No lyrics on the server: LrcLib `get`, with all four values and the User-Agent
#[test]
fn lrclib_get_is_asked_when_the_server_has_none() {
    let source = jellyfin(MockTransport::new().route("Audio/j2/Lyrics", 404, "{}"));
    let (lookup, seen) = make_lookup(MockTransport::new().route("/api/get", 200, GET_SYNCED));
    let out = block_on(lookup.find(&source, &track("j2"), true)).unwrap();
    let found = out.found.expect("lyrics");
    assert_eq!(found.origin, LyricsOrigin::LrcLib);
    assert!(found.lyrics.is_synced());
    assert_eq!(found.lyrics.lines().len(), 4);
    assert_eq!(
        found.lyrics.lines()[0].text,
        "Die Stadt geht aus, Laterne für Laterne"
    );
    assert!(out.settled);

    let request = seen.0.requests().remove(0);
    assert_eq!(request.url.host_str(), Some("lrclib.net"));
    assert_eq!(request.url.path(), "/api/get");
    let query: std::collections::HashMap<String, String> = request
        .url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    assert_eq!(query["artist_name"], "Lina Brenner");
    assert_eq!(query["track_name"], "Nachtfahrt");
    assert_eq!(query["album_name"], "Nachtfahrt");
    assert_eq!(query["duration"], "214");
    assert_eq!(
        request.header("User-Agent"),
        Some("Swiftly Music v1.4 (https://swiftlyplayer.com)")
    );
}

// 3b. `get` finds nothing: the search picks the best hit (right length, right artist, synced first)
#[test]
fn lrclib_search_is_the_fallback_and_picks_the_best_hit() {
    let source = jellyfin(MockTransport::new().route("Audio/j3/Lyrics", 404, "{}"));
    let (lookup, seen) = make_lookup(
        MockTransport::new()
            .route("/api/get", 404, NOT_FOUND)
            .route("/api/search", 200, SEARCH),
    );
    let out = block_on(lookup.find(&source, &track("j3"), true)).unwrap();
    let found = out.found.expect("lyrics");
    assert_eq!(found.origin, LyricsOrigin::LrcLib);
    // Hit 24: Lina Brenner, 214 s, synced. Hit 21 is 87 s too long, 22 is another artist,
    // 23 is plain only.
    assert!(found.lyrics.is_synced());
    assert_eq!(lrclib_calls(&seen), ["/api/get", "/api/search"]);
    let search = &seen.0.requests()[1];
    let names: Vec<String> = search
        .url
        .query_pairs()
        .map(|(k, _)| k.into_owned())
        .collect();
    assert_eq!(names, ["artist_name", "track_name"]);
}

// 3c. A song without album or length goes straight to the search
#[test]
fn lrclib_without_album_or_length_goes_straight_to_the_search() {
    let source = jellyfin(MockTransport::new().route("Audio/j4/Lyrics", 404, "{}"));
    let (lookup, seen) = make_lookup(MockTransport::new().route("/api/search", 200, SEARCH));
    let bare = Track {
        artist: Some("Lina Brenner".into()),
        ..Track::new("j4", "Nachtfahrt")
    };
    let out = block_on(lookup.find(&source, &bare, true)).unwrap();
    assert!(out.found.is_some());
    assert_eq!(lrclib_calls(&seen), ["/api/search"]);
}

// 3d. Plain text from LrcLib is plain; an instrumental is "none"
#[test]
fn lrclib_plain_text_stays_plain_and_instrumental_means_none() {
    let source = jellyfin(MockTransport::new().route("Audio/j5/Lyrics", 404, "{}"));
    let (lookup, _) = make_lookup(MockTransport::new().route("/api/get", 200, GET_PLAIN));
    let out = block_on(lookup.find(&source, &track("j5"), true)).unwrap();
    let found = out.found.expect("lyrics");
    assert!(!found.lyrics.is_synced());
    assert_eq!(texts(&found.lyrics).len(), 4);

    let (lookup, _) = make_lookup(MockTransport::new().route("/api/get", 200, GET_INSTRUMENTAL));
    let out = block_on(lookup.find(&source, &track("j6"), true)).unwrap();
    assert_eq!(out.found, None);
    assert!(out.settled);
}

// 4. The setting off: LrcLib is not asked; switching it on asks the songs that were settled without it
#[test]
fn with_the_setting_off_lrclib_is_never_asked_and_switching_on_asks_again() {
    let source = jellyfin(MockTransport::new().route("Audio/j7/Lyrics", 404, "{}"));
    let (lookup, seen) = make_lookup(MockTransport::new().route("/api/get", 200, GET_SYNCED));
    let off = block_on(lookup.find(&source, &track("j7"), false)).unwrap();
    assert_eq!((off.found, off.settled), (None, true));
    assert!(lrclib_calls(&seen).is_empty());
    // Off again: from the cache, the server is not asked twice.
    let server_calls = source.client().transport().requests().len();
    block_on(lookup.find(&source, &track("j7"), false)).unwrap();
    assert_eq!(source.client().transport().requests().len(), server_calls);
    // On: LrcLib is asked now.
    let on = block_on(lookup.find(&source, &track("j7"), true)).unwrap();
    assert_eq!(on.found.expect("lyrics").origin, LyricsOrigin::LrcLib);
    assert_eq!(lrclib_calls(&seen), ["/api/get"]);
    // The same answer is kept while it is on ...
    block_on(lookup.find(&source, &track("j7"), true)).unwrap();
    assert_eq!(lrclib_calls(&seen), ["/api/get"]);
    // ... and with the setting off, text from LrcLib is not shown: the server answers alone.
    let off_again = block_on(lookup.find(&source, &track("j7"), false)).unwrap();
    assert_eq!(off_again.found, None);
}

// 5. Offline: LrcLib cannot be asked, the song shows no lyrics for now and nothing is remembered
#[test]
fn an_unreachable_lrclib_is_no_error_and_nothing_is_kept() {
    let source = jellyfin(MockTransport::new().route("Audio/j8/Lyrics", 404, "{}"));
    let (lookup, seen) = make_lookup(
        MockTransport::new().route_error("/api/get", ErrorKind::Network { code: -1009 }),
    );
    let out = block_on(lookup.find(&source, &track("j8"), true)).unwrap();
    assert_eq!((out.found, out.settled), (None, false));
    block_on(lookup.find(&source, &track("j8"), true)).unwrap();
    assert_eq!(
        lrclib_calls(&seen),
        ["/api/get", "/api/get"],
        "asked again, not cached"
    );
    // A 500 of LrcLib is the same.
    let (lookup, _) = make_lookup(MockTransport::new().route("/api/get", 500, "boom"));
    let out = block_on(lookup.find(&source, &track("j8"), true)).unwrap();
    assert!(!out.settled);
}

// 6. The server fails: an error, unless LrcLib has the text; the stand-in is not kept
#[test]
fn a_failing_server_is_an_error_unless_lrclib_has_the_text() {
    let source = jellyfin(MockTransport::new().route("Audio/j9/Lyrics", 500, "{}"));
    let (lookup, _) = make_lookup(
        MockTransport::new()
            .route("/api/get", 404, NOT_FOUND)
            .route("/api/search", 200, "[]"),
    );
    let err = block_on(lookup.find(&source, &track("j9"), true)).unwrap_err();
    assert!(matches!(err, MusicError::Net(_)), "{err:?}");
    assert!(block_on(lookup.find(&source, &track("j9"), false)).is_err());

    let (lookup, seen) = make_lookup(MockTransport::new().route("/api/get", 200, GET_SYNCED));
    let out = block_on(lookup.find(&source, &track("j9"), true)).unwrap();
    assert_eq!(out.found.unwrap().origin, LyricsOrigin::LrcLib);
    block_on(lookup.find(&source, &track("j9"), true)).unwrap();
    assert_eq!(
        lrclib_calls(&seen).len(),
        2,
        "not kept: the server may have it next time"
    );
}

// 7. The cache ages: lyrics for 30 days, "none" for ten minutes
#[test]
fn the_cache_forgets_none_after_ten_minutes_and_lyrics_after_thirty_days() {
    let clock = Arc::new(AtomicU64::new(1_000_000));
    let now: Arc<dyn Fn() -> f64 + Send + Sync> = {
        let clock = Arc::clone(&clock);
        Arc::new(move || clock.load(Ordering::SeqCst) as f64)
    };
    let cache = EntityCache::in_memory(CacheConfig {
        now: Arc::clone(&now),
        ..CacheConfig::default()
    })
    .unwrap();
    let seen = Seen(Arc::new(MockTransport::new()));
    let lookup =
        LyricsLookup::new(cache, LrcLibClient::new(seen, "1"), never_timer()).with_clock(now);
    let source = jellyfin(
        MockTransport::new()
            .route("Audio/none/Lyrics", 404, "{}")
            .route("Audio/has/Lyrics", 200, JELLYFIN_LYRICS),
    );
    let calls = |s: &JellyfinMusic<MockTransport>| s.client().transport().requests().len();

    block_on(lookup.find(&source, &track("none"), false)).unwrap();
    block_on(lookup.find(&source, &track("has"), false)).unwrap();
    assert_eq!(calls(&source), 2);

    clock.fetch_add(500, Ordering::SeqCst);
    block_on(lookup.find(&source, &track("none"), false)).unwrap();
    block_on(lookup.find(&source, &track("has"), false)).unwrap();
    assert_eq!(
        calls(&source),
        2,
        "minutes later everything is from the cache"
    );

    clock.fetch_add(200, Ordering::SeqCst);
    block_on(lookup.find(&source, &track("none"), false)).unwrap();
    block_on(lookup.find(&source, &track("has"), false)).unwrap();
    assert_eq!(
        calls(&source),
        3,
        "only the none is asked again after ten minutes"
    );

    clock.fetch_add(31 * 86_400, Ordering::SeqCst);
    block_on(lookup.find(&source, &track("has"), false)).unwrap();
    assert_eq!(calls(&source), 4);

    // Without the server the old text is better than none; an old "none" is no answer.
    clock.fetch_add(31 * 86_400, Ordering::SeqCst);
    let gone = jellyfin(
        MockTransport::new()
            .route("Audio/none/Lyrics", 500, "")
            .route("Audio/has/Lyrics", 500, ""),
    );
    let old = block_on(lookup.find(&gone, &track("has"), false)).unwrap();
    assert!(old.found.is_some());
    assert!(block_on(lookup.find(&gone, &track("none"), false)).is_err());
}

// 8. OpenSubsonic: the timed call fails while the old one says "none". That is no clear "none".
#[test]
fn a_timed_call_that_fails_is_an_error_and_no_kept_none() {
    let empty = include_str!("../../swiftly-subsonic/tests/fixtures/getLyrics_leer.json");
    let broken = |mock: MockTransport| subsonic(mock.route("getLyrics.view", 200, empty));
    let lost = || ErrorKind::Network { code: -1005 };
    let sources = [
        broken(
            MockTransport::new()
                .route("getOpenSubsonicExtensions.view", 200, SUB_EXTENSIONS)
                .route_error("getLyricsBySongId.view", lost()),
        ),
        broken(
            MockTransport::new()
                .route("getOpenSubsonicExtensions.view", 200, SUB_EXTENSIONS)
                .route("getLyricsBySongId.view", 502, ""),
        ),
        broken(MockTransport::new().route_error("getOpenSubsonicExtensions.view", lost())),
    ];
    for source in &sources {
        let (lookup, _) = make_lookup(MockTransport::new());
        assert!(block_on(lookup.find(source, &track("s9"), false)).is_err());
        // Nothing was kept: the same song, reached again, has its text.
        let healed = subsonic(
            MockTransport::new()
                .route("getOpenSubsonicExtensions.view", 200, SUB_EXTENSIONS)
                .route("getLyricsBySongId.view", 200, SUB_STRUCTURED),
        );
        let out = block_on(lookup.find(&healed, &track("s9"), false)).unwrap();
        assert!(out.found.is_some());
    }
}

// The hit selection on its own
#[test]
fn pick_prefers_the_matching_artist_then_synced_then_the_nearer_length() {
    let hits: Vec<Hit> = serde_json::from_str(SEARCH).unwrap();
    match swiftly_music::lrclib::pick(&hits, &track("x")) {
        Found::Lyrics(l) => assert!(l.is_synced()),
        other => panic!("{other:?}"),
    }
    // Only a hit that is far too long: nothing.
    assert_eq!(
        swiftly_music::lrclib::pick(&hits[..1], &track("x")),
        Found::Nothing
    );
    // Without a known length any hit counts, the title and the artist still decide.
    let unknown = Track {
        duration_secs: None,
        ..track("x")
    };
    // Hit 22 has the title but another artist, 23 the title and the artist (plain), 24 both and synced.
    match swiftly_music::lrclib::pick(&hits[1..3], &unknown) {
        Found::Lyrics(l) => assert!(!l.is_synced(), "the artist beats the other plain text"),
        other => panic!("{other:?}"),
    }
    match swiftly_music::lrclib::pick(&hits[1..], &unknown) {
        Found::Lyrics(l) => assert!(
            l.is_synced(),
            "the synced one wins at equal artist and title"
        ),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        swiftly_music::lrclib::pick(&[], &track("x")),
        Found::Nothing
    );
}

/// Live: LrcLib itself (`cargo test -p swiftly-music --test lyrics_chain -- --ignored --nocapture`).
#[test]
#[ignore = "needs the internet"]
fn live_lrclib_get_and_search() {
    use swiftly_net::ReqwestTransport;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let transport = ReqwestTransport::new().expect("transport");
        let client = LrcLibClient::new(transport, "live-test");
        let known = Track {
            artist: Some("Billie Eilish".into()),
            album: Some("HIT ME HARD AND SOFT".into()),
            duration_secs: Some(210.0),
            ..Track::new("t", "BIRDS OF A FEATHER")
        };
        let get = client.find(&known).await.expect("lrclib get");
        println!(
            "LIVE lrclib get/search BIRDS OF A FEATHER: {}",
            describe(&get)
        );
        let no_album = Track {
            album: None,
            duration_secs: None,
            ..known.clone()
        };
        let search = client.find(&no_album).await.expect("lrclib search");
        println!(
            "LIVE lrclib search (no album, no length): {}",
            describe(&search)
        );
        let none = Track {
            artist: Some("Zzyzx Qwerty".into()),
            album: None,
            duration_secs: None,
            ..Track::new("t2", "Nothing Here 9917")
        };
        println!(
            "LIVE lrclib unknown song: {}",
            describe(&client.find(&none).await.expect("lrclib unknown"))
        );
        assert!(matches!(get, Found::Lyrics(_)));
    });
}

fn describe(f: &Found) -> String {
    match f {
        Found::Lyrics(l) => format!("{} lines, synced={}", l.lines().len(), l.is_synced()),
        other => format!("{other:?}"),
    }
}
