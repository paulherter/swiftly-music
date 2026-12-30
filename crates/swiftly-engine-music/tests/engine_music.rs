//! The calls against a recorded Engine: addresses, bodies, loose reading and every error kind.
#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

use std::future::Future;
use std::sync::Arc;

use futures_executor::block_on;
use swiftly_engine_music::{
    AlbumHit, CoverSize, EngineMusic, EngineMusicError, NewRequest, RequestFilter, RequestKind,
    RequestState, names_match, split_releases,
};
use swiftly_net::{ErrorKind, HttpRequest, HttpResponse, HttpTransport, Method, MockTransport};

/// The mock behind an `Arc`, so a test still reads what was sent.
struct Wire(Arc<MockTransport>);

impl HttpTransport for Wire {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, ErrorKind>> + Send {
        self.0.send(request)
    }
}

fn engine(mock: MockTransport) -> (EngineMusic<Wire>, Arc<MockTransport>) {
    let mock = Arc::new(mock);
    let engine = EngineMusic::new(Wire(mock.clone()), "https://engine.example.org/home", "tok")
        .expect("an address");
    (engine, mock)
}

fn last(mock: &MockTransport) -> HttpRequest {
    mock.last_request().expect("a request")
}

fn body(request: &HttpRequest) -> serde_json::Value {
    serde_json::from_slice(request.body.as_deref().expect("a body")).expect("json")
}

#[test]
fn the_system_answer_tells_an_engine_from_other_servers() {
    let (e, mock) = engine(MockTransport::new().route(
        "swiftly/v1/system",
        200,
        r#"{"product":"swiftly-engine","features":["music-api","music-requests"],"new":1}"#,
    ));
    let system = block_on(e.system()).expect("system");
    assert!(system.is_engine() && system.has("music-requests") && !system.has("other"));
    assert_eq!(
        last(&mock).url.as_str(),
        "https://engine.example.org/home/swiftly/v1/system"
    );
    assert_eq!(
        last(&mock).header("Authorization"),
        None,
        "the probe needs no token"
    );

    let (e, _) = engine(MockTransport::new().route("swiftly/v1/system", 404, "Not Found"));
    assert_eq!(block_on(e.system()), Err(EngineMusicError::NotFound));
    let (e, _) = engine(MockTransport::new());
    assert!(!block_on(e.system()).expect("some json").is_engine());
}

#[test]
fn rights_are_read_and_missing_ones_are_off() {
    let (e, mock) = engine(MockTransport::new().route(
        "music/requests/rights",
        200,
        r#"{"perm":9,"request":true,"autoApprove":false,"manage":false,"view":true,"quotaAlbums":5,"quotaDays":7}"#,
    ));
    let rights = block_on(e.rights()).expect("rights");
    assert!(rights.can_request() && rights.view && !rights.manage && !rights.auto_approve);
    assert_eq!((rights.quota_albums, rights.quota_days), (Some(5), 7));
    assert_eq!(last(&mock).header("Authorization"), Some("Bearer tok"));

    let (e, _) = engine(MockTransport::new().route("music/requests/rights", 200, "{}"));
    assert!(!block_on(e.rights()).expect("rights").can_request());
}

#[test]
fn a_search_brings_the_three_kinds_and_skips_what_does_not_decode() {
    let answer = r#"{"artists":[{"mbid":"m1","name":"Anna","inLibrary":true,"requested":null}, 7],
      "albums":[{"mbid":"g1","title":"Neu","artist":"Anna","primaryType":"Album","year":2026,
                 "coverUrl":"/swiftly/v1/music/cover/release-group/g1","inLibrary":false,
                 "requested":{"id":"r1","state":"processing"}},
                {"title":"no id"}],
      "tracks":[{"mbid":"t1","title":"Lied","albumMbid":"g1","durationMs":121000,"inLibrary":false,
                 "requested":{"id":"r2","state":"brand_new_state"}}]}"#;
    let (e, mock) = engine(MockTransport::new().route("music-requests/search", 200, answer));
    let hits = block_on(e.search("anna & ben")).expect("hits");
    assert_eq!(
        (hits.artists.len(), hits.albums.len(), hits.tracks.len()),
        (1, 1, 1)
    );
    assert_eq!(
        hits.albums[0].requested.as_ref().and_then(|r| r.state),
        Some(RequestState::Processing)
    );
    let unknown = hits.tracks[0].requested.as_ref().expect("still a request");
    assert_eq!((unknown.id.as_str(), unknown.state), ("r2", None));
    assert_eq!(
        last(&mock).url.query(),
        Some("q=anna+%26+ben&kinds=artist%2Calbum%2Ctrack")
    );
    // An older Engine without songs.
    let (e, _) = engine(MockTransport::new().route(
        "music-requests/search",
        200,
        r#"{"artists":[],"albums":[]}"#,
    ));
    assert!(block_on(e.search("anna")).expect("hits").tracks.is_empty());
}

#[test]
fn the_pages_of_an_artist_and_an_album_are_read() {
    let mock = MockTransport::new()
        .route(
            "music-requests/artists/m1",
            200,
            r#"{"artist":{"mbid":"m1","name":"Anna","country":"DE","libraryArtistId":"ar1"},
                "albums":[{"mbid":"g1","title":"Neu","libraryAlbumId":"al1","inLibrary":true}]}"#,
        )
        .route(
            "music-requests/albums/g1",
            200,
            r#"{"album":{"mbid":"g1","title":"Neu","libraryAlbumId":"al1"},"inLibrary":true,
                "tracks":[{"mbid":null,"disc":1,"number":1,"title":"Eins","durationMs":null,"inLibrary":true,"requested":null}],
                "request":{"id":"r1","kind":"album","mbid":"g1","title":"Neu","state":"available"}}"#,
        );
    let (e, _) = engine(mock);
    let artist = block_on(e.artist("m1")).expect("artist");
    let head = artist.artist.expect("head");
    assert_eq!(head.library_artist_id.as_deref(), Some("ar1"));
    assert_eq!(artist.albums[0].library_album_id.as_deref(), Some("al1"));
    let album = block_on(e.album("g1")).expect("album");
    assert_eq!(album.tracks[0].mbid, None);
    assert_eq!(
        album.request.and_then(|r| r.state),
        Some(RequestState::Available)
    );
}

#[test]
fn new_releases_and_a_library_artist_are_read() {
    let mock = MockTransport::new()
        .route(
            "music/discover/new-releases",
            200,
            r#"{"title":"x","available":true,"partial":true,"since":"2026-01-01","items":[
                {"mbid":"g1","title":"Neu","artist":"Anna","artistMbid":"m1","primaryType":"EP","releasedOn":"2026-02-03","coverUrl":"/swiftly/v1/music/cover/release-group/g1"}]}"#,
        )
        .route(
            "music/artists/ar1",
            200,
            r#"{"artist":{"id":"ar1","mbid":"m1","cover":{"itemId":"ar1","tag":"t9"}},"overview":"<p>x</p>","overviewSource":{"name":"W"}}"#,
        );
    let (e, mock) = engine(mock);
    let new = block_on(e.new_releases(90, 12)).expect("new");
    assert_eq!(new.items[0].released_on.as_deref(), Some("2026-02-03"));
    assert_eq!(last(&mock).url.query(), Some("days=90&limit=12"));
    let artist = block_on(e.library_artist("ar1")).expect("artist");
    assert_eq!(
        (artist.mbid(), artist.picture()),
        (Some("m1"), Some(("ar1", "t9")))
    );
    assert_eq!(artist.overview_source, None, "half a credit is none");
}

#[test]
fn a_request_is_posted_read_listed_and_taken_back() {
    let made = r#"{"area":"music","id":"r1","kind":"album","mbid":"g1","title":"Neu","artist":"Anna","state":"pending","userId":"u1","approvedBy":null,"error":null,"createdAt":1764950000000,"updatedAt":1764950000000}"#;
    let mock = MockTransport::new()
        .route_method(Method::Post, "music/requests", 200, made)
        .route_method(
            Method::Get,
            "music/requests",
            200,
            &format!(r#"{{"requests":[{made},{{}}]}}"#),
        )
        .route_method(Method::Get, "music/requests/r1", 200, made)
        .route_method(
            Method::Delete,
            "music/requests/r1",
            200,
            r#"{"deleted":true}"#,
        );
    let (e, mock) = engine(mock);
    let new = NewRequest {
        kind: RequestKind::Album,
        mbid: "g1".into(),
        title: "Neu".into(),
        artist: Some("Anna".into()),
    };
    let made = block_on(e.request(&new))
        .expect("taken")
        .expect("a request");
    assert_eq!(
        (made.id.as_str(), made.state),
        ("r1", Some(RequestState::Pending))
    );
    assert_eq!(
        body(&last(&mock)),
        serde_json::json!({"kind":"album","mbid":"g1","title":"Neu","artist":"Anna"})
    );
    // An artist request has no artist field: the server refuses unknown and accepts missing ones.
    let artist = NewRequest {
        kind: RequestKind::Artist,
        artist: None,
        ..new
    };
    let _ = block_on(e.request(&artist));
    assert!(body(&last(&mock)).get("artist").is_none());

    let list = block_on(e.requests(RequestFilter {
        mine: true,
        state: Some(RequestState::Pending),
        limit: Some(100),
    }))
    .expect("list");
    assert_eq!(list.len(), 1, "the entry without an id is left out");
    assert_eq!(
        last(&mock).url.query(),
        Some("mine=true&state=pending&limit=100")
    );
    let _ = block_on(e.requests(RequestFilter::default()));
    assert_eq!(last(&mock).url.query(), None);
    assert_eq!(block_on(e.request_by_id("r1")).expect("one").id, "r1");
    block_on(e.withdraw("r1")).expect("deleted");
    assert_eq!(last(&mock).method, Method::Delete);
}

#[test]
fn who_asked_is_told_only_where_the_server_says() {
    for (extra, person) in [
        (r#","userName":"Anna""#, Some("Anna")),
        (r#","userName":"  ""#, None),
        (r#","userName":null"#, None),
        (r#","userName":7"#, None),
        ("", None),
    ] {
        let text = format!(r#"{{"requests":[{{"id":"r1","userId":"u1"{extra}}}]}}"#);
        let mock = MockTransport::new().route_method(Method::Get, "music/requests", 200, &text);
        let (e, _) = engine(mock);
        let list = block_on(e.requests(RequestFilter::default())).expect("list");
        assert_eq!(list.len(), 1, "{extra}");
        assert_eq!(list[0].person(), person, "{extra}");
    }
}

#[test]
fn a_manager_approves_and_declines_with_or_without_a_reason() {
    let (e, mock) = engine(MockTransport::new());
    block_on(e.approve("r1")).expect("approved");
    assert!(
        last(&mock)
            .url
            .path()
            .ends_with("/music/requests/r1/approve")
    );
    block_on(e.decline("r1", Some(" too long "))).expect("declined");
    assert!(
        last(&mock)
            .url
            .path()
            .ends_with("/music/requests/r1/decline")
    );
    assert_eq!(body(&last(&mock)), serde_json::json!({"reason":"too long"}));
    block_on(e.decline("r1", Some(" "))).expect("declined");
    assert_eq!(body(&last(&mock)), serde_json::json!({}));
}

#[test]
fn every_state_is_known_and_a_new_one_is_none() {
    for (text, state, open) in [
        ("pending", RequestState::Pending, true),
        ("approved", RequestState::Approved, true),
        ("processing", RequestState::Processing, true),
        (
            "partially_available",
            RequestState::PartiallyAvailable,
            true,
        ),
        ("available", RequestState::Available, false),
        ("declined", RequestState::Declined, false),
        ("failed", RequestState::Failed, false),
    ] {
        assert_eq!(RequestState::parse(text), Some(state));
        assert_eq!(state.is_open(), open, "{text}");
        let request: swiftly_engine_music::MusicRequest =
            serde_json::from_value(serde_json::json!({"id":"r","state":text,"error":"why"}))
                .expect("request");
        // The note is shown only where it explains the end of a request.
        let shown = matches!(state, RequestState::Declined | RequestState::Failed);
        assert_eq!(request.reason(), shown.then_some("why"), "{text}");
    }
    assert_eq!(RequestState::parse("tomorrow"), None);
}

/// A way that led over another server says nothing about the sign-in, and nothing about what a request did.
#[test]
fn another_servers_answer_refuses_and_confirms_nothing() {
    for status in [201, 401, 403, 404] {
        let foreign = || HttpResponse {
            elsewhere: true,
            ..HttpResponse::new(status, "{}")
        };
        let (e, _) = engine(MockTransport::new().route_response("decline", foreign()));
        let answer = block_on(e.decline("r", None));
        assert!(
            matches!(answer, Err(EngineMusicError::Unavailable(_))),
            "{status}: {answer:?}"
        );
        if status > 400 {
            let (e, _) =
                engine(MockTransport::new().route_response("music-requests/search", foreign()));
            let answer = block_on(e.search("anna"));
            assert!(
                matches!(answer, Err(EngineMusicError::Unavailable(_))),
                "{status}: {answer:?}"
            );
        }
    }
}

#[test]
fn each_refusal_has_its_own_kind() {
    let ask = |response: HttpResponse| {
        let (e, _) = engine(MockTransport::new().route_response("music-requests/search", response));
        block_on(e.search("anna")).expect_err("refused")
    };
    assert_eq!(ask(HttpResponse::new(400, "{}")), EngineMusicError::Invalid);
    assert_eq!(
        ask(HttpResponse::new(401, "{}")),
        EngineMusicError::Unauthorized
    );
    assert_eq!(
        ask(HttpResponse::new(403, "{}")),
        EngineMusicError::Forbidden
    );
    assert_eq!(
        ask(HttpResponse::new(404, "{}")),
        EngineMusicError::NotFound
    );
    assert_eq!(
        ask(HttpResponse::new(404, r#"{"code":"music_not_set_up"}"#)),
        EngineMusicError::NotSetUp
    );
    assert_eq!(
        ask(HttpResponse::new(429, r#"{"code":"rate_limited"}"#).with_header("Retry-After", "30")),
        EngineMusicError::RateLimited {
            retry_after: Some(30)
        }
    );
    assert_eq!(
        ask(HttpResponse::new(429, "{}")),
        EngineMusicError::RateLimited { retry_after: None }
    );
    assert_eq!(
        ask(HttpResponse::new(502, r#"{"code":"external_failed"}"#)),
        EngineMusicError::CatalogDown
    );
    assert!(matches!(
        ask(HttpResponse::new(500, "")),
        EngineMusicError::Unavailable(ErrorKind::Http { status: 500, .. })
    ));
    assert!(matches!(
        ask(HttpResponse::new(200, "no json")),
        EngineMusicError::Decoding(_)
    ));
    let (e, _) = engine(
        MockTransport::new()
            .route_error("music-requests/search", ErrorKind::Network { code: -1009 }),
    );
    assert_eq!(
        block_on(e.search("anna")),
        Err(EngineMusicError::Unavailable(ErrorKind::Network {
            code: -1009
        }))
    );
}

#[test]
fn a_gateways_own_page_is_never_a_taken_request() {
    let gateway =
        || HttpResponse::new(200, "<html>Sign in</html>").with_header("Content-Type", "text/html");
    let new = NewRequest {
        kind: RequestKind::Album,
        mbid: "g1".into(),
        title: "Neu".into(),
        artist: None,
    };
    let answered = |response: HttpResponse| {
        engine(MockTransport::new().route_response("music/requests", response)).0
    };
    assert!(matches!(
        block_on(answered(gateway()).request(&new)),
        Err(EngineMusicError::Unavailable(ErrorKind::Http {
            status: 200,
            ..
        }))
    ));
    assert!(matches!(
        block_on(answered(HttpResponse::new(200, "ok")).request(&new)),
        Err(EngineMusicError::Decoding(_))
    ));
    assert_eq!(
        block_on(answered(HttpResponse::new(201, "")).request(&new)),
        Ok(None)
    );
    let (e, _) = engine(MockTransport::new().route_response("music/requests/r1", gateway()));
    assert!(block_on(e.withdraw("r1")).is_err());
}

#[test]
fn pictures_stay_on_the_engine() {
    let (e, _) = engine(MockTransport::new());
    let base = "https://engine.example.org/home/swiftly/v1";
    assert_eq!(e.base().as_str(), format!("{base}/"));
    assert_eq!(
        e.picture("/swiftly/v1/music/cover/release-group/g1")
            .expect("own path")
            .as_str(),
        format!("{base}/music/cover/release-group/g1")
    );
    for foreign in [
        "https://other.example.org/x.jpg",
        "//other.example.org/x",
        "/x",
        "/swiftly/v1/../../x",
    ] {
        assert_eq!(e.picture(foreign), None, "{foreign}");
    }
    assert_eq!(
        e.cover("g1", CoverSize::Large).as_str(),
        format!("{base}/music/cover/release-group/g1?size=500")
    );
    assert_eq!(
        e.artist_picture("m1").as_str(),
        format!("{base}/music/artist-picture/m1")
    );
    assert_eq!(
        e.item_picture("i1", "t").as_str(),
        format!("{base}/images/i1/primary?tag=t")
    );
    assert_eq!(
        format!("{e:?}"),
        "EngineMusic { .. }",
        "no token in the log"
    );
}

fn release(mbid: &str, artist: Option<&str>, kind: Option<&str>, secondary: &[&str]) -> AlbumHit {
    AlbumHit {
        mbid: mbid.into(),
        artist_mbid: artist.map(Into::into),
        primary_type: kind.map(Into::into),
        secondary_types: secondary.iter().map(|s| (*s).to_owned()).collect(),
        ..AlbumHit::default()
    }
}

#[test]
fn a_discography_splits_into_albums_singles_the_rest_and_appearances() {
    let groups = split_releases(
        "M1",
        vec![
            release("album", Some("m1"), Some("Album"), &[]),
            release("live", Some("m1"), Some("Album"), &["Live"]),
            release("single", Some("m1"), Some("Single"), &[]),
            release("ep", None, Some("EP"), &[]),
            release("remix", Some("m1"), Some("Single"), &["Remix"]),
            release("odd", Some("m1"), None, &[]),
            release("guest", Some("m2"), Some("Album"), &[]),
            release("sampler", Some("m2"), Some("Album"), &["Compilation"]),
        ],
    );
    let ids = |list: &[AlbumHit]| list.iter().map(|a| a.mbid.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&groups.albums), ["album"]);
    assert_eq!(ids(&groups.singles), ["single", "ep"]);
    assert_eq!(ids(&groups.others), ["live", "remix", "odd"]);
    assert_eq!(ids(&groups.appearances), ["guest", "sampler"]);
}

#[test]
fn titles_match_without_case_brackets_and_tails() {
    assert!(names_match("Neu (Deluxe)", "neu"));
    assert!(names_match("Eins - Remastered 2011", "EINS!"));
    assert!(!names_match("Neu", "Alt"));
    assert!(!names_match("(...)", "[...]"), "nothing left is no match");
}
