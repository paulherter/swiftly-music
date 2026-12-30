//! The speed rules of the lyrics lookup, on a fake clock: the head start, the grace, the time
//! limits, LrcLib never being told about a song the (quick) server has a text for, and what is
//! kept in the cache. Every answer takes the fake time it is given; nothing sleeps for real.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use swiftly_cache::{CacheConfig, EntityCache};
use swiftly_jellyfin::{ClientConfig, JellyfinClient, ServerKind, Session};
use swiftly_music::jellyfin_source::JellyfinMusic;
use swiftly_music::lrclib::LrcLibClient;
use swiftly_music::lyrics_lookup::{
    GRACE, HEAD_START, LRCLIB_LIMIT, LyricsLookup, LyricsOrigin, Outcome, SERVER_LIMIT,
};
use swiftly_music::{MusicError, Track};
use swiftly_net::{
    ErrorKind, HttpRequest, HttpResponse, HttpTransport, MockTransport, Timer, url_error,
};

const GET_SYNCED: &str = include_str!("fixtures/lrclib/get_synced.json");
const NOT_FOUND: &str = include_str!("fixtures/lrclib/not_found.json");
const SEARCH_NOTHING: &str = "[]";
const JELLYFIN_LYRICS: &str = include_str!("fixtures/jellyfin/lyrics.json");

// ---------------------------------------------------------------- the fake clock

/// Time that only moves when the test says so.
#[derive(Clone, Default)]
struct Clock(Arc<Mutex<Duration>>);

impl Clock {
    fn now(&self) -> Duration {
        *self.0.lock().unwrap()
    }

    fn advance(&self, by: Duration) {
        *self.0.lock().unwrap() += by;
    }
}

struct Sleep {
    clock: Clock,
    until: Duration,
}

impl Future for Sleep {
    type Output = ();

    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        if self.clock.now() >= self.until {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

impl Timer for Clock {
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(Sleep {
            clock: self.clone(),
            until: self.now() + duration,
        })
    }
}

/// A transport whose answers take `delay` of fake time (`None`: they never come).
#[derive(Clone)]
struct Slow {
    inner: Arc<MockTransport>,
    clock: Clock,
    delay: Option<Duration>,
}

impl Slow {
    fn new(clock: &Clock, delay_ms: Option<u64>, inner: MockTransport) -> Self {
        Self {
            inner: Arc::new(inner),
            clock: clock.clone(),
            delay: delay_ms.map(Duration::from_millis),
        }
    }

    fn asked(&self) -> Vec<String> {
        self.inner
            .requests()
            .iter()
            .map(|r| r.url.path().to_owned())
            .collect()
    }
}

impl HttpTransport for Slow {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, ErrorKind>> + Send {
        let me = self.clone();
        async move {
            match me.delay {
                Some(d) => me.clock.sleep(d).await,
                None => std::future::pending::<()>().await,
            }
            me.inner.send(request).await
        }
    }
}

// ---------------------------------------------------------------- the rig

/// A server (Jellyfin, one request per song) and LrcLib, each with its own delay.
struct Rig {
    clock: Clock,
    server: Slow,
    lrclib: Slow,
    source: JellyfinMusic<Slow>,
    lookup: LyricsLookup<Slow>,
}

fn rig(server_ms: Option<u64>, server_body: Option<&str>, lrclib_ms: Option<u64>) -> Rig {
    let clock = Clock::default();
    let server_mock = match server_body {
        Some(body) => MockTransport::new().route("/Lyrics", 200, body),
        None => MockTransport::new().route("/Lyrics", 404, "{}"),
    };
    let server = Slow::new(&clock, server_ms, server_mock);
    let lrclib = Slow::new(
        &clock,
        lrclib_ms,
        MockTransport::new()
            .route("/api/get", 200, GET_SYNCED)
            .route("/api/search", 200, SEARCH_NOTHING),
    );
    let address = "https://musik.example.de";
    let client = JellyfinClient::new(
        server.clone(),
        address,
        ClientConfig::new("g", "iPhone", "1.0.0"),
    )
    .unwrap();
    client.set_session(Some(Session {
        access_token: "tok".into(),
        user_id: "u1".into(),
        user_name: "Paula".into(),
        server_url: address.into(),
        kind: ServerKind::Jellyfin,
    }));
    let source = JellyfinMusic::from_client(client).unwrap();
    let cache = EntityCache::in_memory(CacheConfig::default()).unwrap();
    let lookup = LyricsLookup::new(
        cache,
        LrcLibClient::new(lrclib.clone(), "1.4"),
        Arc::new(clock.clone()),
    );
    Rig {
        clock,
        server,
        lrclib,
        source,
        lookup,
    }
}

fn track(id: &str) -> Track {
    Track {
        artist: Some("Lina Brenner".into()),
        album: Some("Nachtfahrt".into()),
        duration_secs: Some(214.0),
        ..Track::new(id, "Nachtfahrt")
    }
}

/// Runs one lookup on the fake clock, a millisecond at a time. Returns the fake time at which it
/// finished, or `None` when it was still waiting at `limit_ms`.
fn run(
    rig: &Rig,
    track: &Track,
    online: bool,
    limit_ms: u64,
) -> Option<(u64, Result<Outcome, MusicError>)> {
    let started = rig.clock.now();
    let mut find = Box::pin(rig.lookup.find(&rig.source, track, online));
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..=limit_ms {
        if let Poll::Ready(out) = find.as_mut().poll(&mut cx) {
            return Some(((rig.clock.now() - started).as_millis() as u64, out));
        }
        rig.clock.advance(Duration::from_millis(1));
    }
    None
}

fn ms(d: Duration) -> u64 {
    d.as_millis() as u64
}

// ---------------------------------------------------------------- tests

#[test]
fn a_quick_server_with_a_text_is_never_bypassed_and_lrclib_hears_nothing() {
    let r = rig(Some(150), Some(JELLYFIN_LYRICS), Some(50));
    let (took, out) = run(&r, &track("a"), true, 5_000).expect("answer");
    assert_eq!(took, 150);
    assert_eq!(out.unwrap().found.unwrap().origin, LyricsOrigin::Server);
    assert!(r.lrclib.asked().is_empty(), "no word to LrcLib");
}

#[test]
fn when_the_server_has_none_lrclib_starts_at_once_not_after_the_head_start() {
    let r = rig(Some(100), None, Some(200));
    let (took, out) = run(&r, &track("b"), true, 5_000).expect("answer");
    // 100 ms for the server's "none", then 200 ms for LrcLib's `get`.
    assert_eq!(took, 300);
    let out = out.unwrap();
    assert_eq!(out.found.unwrap().origin, LyricsOrigin::LrcLib);
    assert!(out.settled);
}

#[test]
fn a_hanging_server_does_not_hold_lrclib_back_the_text_shows_after_head_start_and_grace() {
    // The server never answers: LrcLib starts after the head start, answers 100 ms later, and
    // the text waits one grace for the server before it shows.
    let r = rig(None, None, Some(100));
    let (took, out) = run(&r, &track("c"), true, 10_000).expect("answer");
    assert_eq!(took, ms(HEAD_START) + 100 + ms(GRACE));
    assert!(took < 1_500, "under the target of 1.5 s: {took} ms");
    let out = out.unwrap();
    assert_eq!(out.found.unwrap().origin, LyricsOrigin::LrcLib);
    // The server was not heard: the stand-in is shown but not kept, so the next ask goes out again.
    let asked = r.lrclib.asked().len();
    let _second = run(&r, &track("c"), true, 10_000).expect("second");
    assert!(r.lrclib.asked().len() > asked);
}

#[test]
fn a_slow_server_that_delivers_within_the_grace_wins_over_lrclib() {
    // Server 800 ms, LrcLib starts at 600 and answers at 700: the server's text arrives 100 ms
    // later, inside the grace of 400 ms.
    let r = rig(Some(800), Some(JELLYFIN_LYRICS), Some(100));
    let (took, out) = run(&r, &track("d"), true, 10_000).expect("answer");
    assert_eq!(took, 800);
    assert_eq!(out.unwrap().found.unwrap().origin, LyricsOrigin::Server);
}

#[test]
fn a_server_that_is_late_after_the_grace_loses_to_lrclib() {
    let r = rig(Some(2_000), Some(JELLYFIN_LYRICS), Some(100));
    let (took, out) = run(&r, &track("e"), true, 10_000).expect("answer");
    assert_eq!(took, ms(HEAD_START) + 100 + ms(GRACE));
    assert_eq!(out.unwrap().found.unwrap().origin, LyricsOrigin::LrcLib);
}

#[test]
fn a_slow_server_with_none_ends_with_lrclib_kept_in_the_cache() {
    // Server "none" at 900 ms, LrcLib has the text at 700 ms: inside the grace the server
    // says none, so LrcLib's text stands, and it is kept (the server did answer).
    let r = rig(Some(900), None, Some(100));
    let (took, out) = run(&r, &track("f"), true, 10_000).expect("answer");
    assert_eq!(took, 900);
    assert_eq!(out.unwrap().found.unwrap().origin, LyricsOrigin::LrcLib);
    let asked = (r.server.asked().len(), r.lrclib.asked().len());
    let (again, out) = run(&r, &track("f"), true, 10_000).expect("cache");
    assert_eq!(again, 0, "from the cache, at once");
    assert!(out.unwrap().found.is_some());
    assert_eq!((r.server.asked().len(), r.lrclib.asked().len()), asked);
}

#[test]
fn a_server_that_never_answers_ends_after_its_limit_when_lrclib_has_nothing() {
    let r = rig(None, None, Some(50));
    // LrcLib: `get` finds nothing in the fake answer? Use a track LrcLib has no text for.
    let lrclib_nothing = Slow::new(
        &r.clock,
        Some(50),
        MockTransport::new()
            .route("/api/get", 404, NOT_FOUND)
            .route("/api/search", 200, SEARCH_NOTHING),
    );
    let lookup = LyricsLookup::new(
        EntityCache::in_memory(CacheConfig::default()).unwrap(),
        LrcLibClient::new(lrclib_nothing, "1.4"),
        Arc::new(r.clock.clone()),
    );
    let r = Rig { lookup, ..r };
    let (took, out) = run(&r, &track("g"), true, 20_000).expect("answer");
    assert_eq!(took, ms(SERVER_LIMIT));
    match out {
        Err(MusicError::Net(ErrorKind::Network { code })) => {
            assert_eq!(code, url_error::TIMED_OUT);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn lrclib_that_hangs_is_given_up_after_its_limit_and_nothing_is_kept() {
    let r = rig(Some(100), None, None);
    let (took, out) = run(&r, &track("h"), true, 20_000).expect("answer");
    assert_eq!(took, 100 + ms(LRCLIB_LIMIT));
    let out = out.unwrap();
    assert!(out.found.is_none());
    assert!(!out.settled, "LrcLib was not reached: not a final none");
    // Not kept: the next ask goes out to the server again.
    let asked = r.server.asked().len();
    let _ = run(&r, &track("h"), true, 20_000);
    assert!(r.server.asked().len() > asked);
}

#[test]
fn with_the_setting_off_only_the_server_is_asked_and_its_limit_still_holds() {
    let r = rig(Some(100), None, Some(50));
    let (took, out) = run(&r, &track("i"), false, 5_000).expect("answer");
    assert_eq!(took, 100);
    assert!(out.unwrap().found.is_none());
    assert!(r.lrclib.asked().is_empty());
    let hang = rig(None, None, Some(50));
    let (took, out) = run(&hang, &track("i"), false, 20_000).expect("answer");
    assert_eq!(took, ms(SERVER_LIMIT));
    assert!(out.is_err());
}

#[test]
fn a_track_without_title_or_artist_does_not_ask_lrclib_and_is_not_remembered_as_none() {
    let r = rig(Some(50), None, Some(50));
    let bare = Track::new("bare", "");
    let (took, out) = run(&r, &bare, true, 5_000).expect("answer");
    assert_eq!(took, 50);
    assert!(out.unwrap().found.is_none());
    assert!(r.lrclib.asked().is_empty());
    // Once the track is known (title and artist), LrcLib is asked: the earlier "none" did not stick.
    let (_, out) = run(&r, &track("bare"), true, 5_000).expect("answer");
    assert_eq!(out.unwrap().found.unwrap().origin, LyricsOrigin::LrcLib);
    assert!(!r.lrclib.asked().is_empty());
}
