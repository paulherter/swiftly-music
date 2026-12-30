//! Signing in (token, password fallback, API key), detecting a server, the request each call
//! sends, the media addresses, and that no secret reaches `Debug` or error output.
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use common::{BASE, client, credentials, endpoint, fixture, mock, query, raw_query, values};
use futures_executor::block_on;
use swiftly_net::{ErrorKind, HttpResponse, MockTransport};
use swiftly_subsonic::{
    AlbumList, AuthMode, Credentials, SearchQuery, StarTarget, StreamOptions, SubsonicClient,
    SubsonicError, Timestamp, media_cache_key, redact_url,
};

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

// ---- auth parameters --------------------------------------------------------------------

#[test]
fn token_request_carries_u_t_s_v_c_f_and_no_password() {
    let c = SubsonicClient::new(
        mock(),
        Credentials::new(BASE, "demo", "sesame").expect("credentials"),
    )
    .with_salt("c19b2d");
    block_on(c.ping()).expect("ping");
    let request = c.transport().requests().remove(0);
    let q = query(&request);
    assert_eq!(endpoint(&request), "ping.view");
    assert_eq!(request.header("Accept"), Some("application/json"));
    assert_eq!(q["u"], "demo");
    assert_eq!(
        q["t"], "26719a1196d2a940705a59634eb18eab",
        "md5(\"sesame\" + \"c19b2d\")"
    );
    assert_eq!(q["s"], "c19b2d");
    assert_eq!(
        (q["v"].as_str(), q["c"].as_str(), q["f"].as_str()),
        ("1.16.1", "Swiftly Music", "json")
    );
    assert!(!q.contains_key("p") && !q.contains_key("apiKey"));
    assert!(
        !raw_query(&request).contains("sesame"),
        "the password never stands in the address"
    );
}

#[test]
fn one_salt_for_the_session_keeps_media_addresses_stable() {
    let c = SubsonicClient::new(mock(), credentials());
    block_on(c.ping()).expect("ping");
    block_on(c.ping()).expect("ping");
    let requests = c.transport().requests();
    assert_eq!(query(&requests[0])["s"], query(&requests[1])["s"]);
    assert_eq!(query(&requests[0])["t"], query(&requests[1])["t"]);
    assert_eq!(
        c.cover_art_url("a", Some(300)).unwrap(),
        c.cover_art_url("a", Some(300)).unwrap()
    );
    // A new client (a new session) draws a new salt of twelve hex characters.
    let other = SubsonicClient::new(mock(), credentials());
    block_on(other.ping()).expect("ping");
    let salt = query(&other.transport().requests()[0])["s"].clone();
    assert_eq!(salt.len(), 12);
    assert_ne!(salt, query(&requests[0])["s"]);
}

#[test]
fn password_mode_sends_hex_encoded_enc_and_no_token() {
    let c = SubsonicClient::new(
        mock(),
        Credentials::new(BASE, "demo", "sesame")
            .expect("credentials")
            .with_mode(AuthMode::Password),
    );
    let url = c.cover_art_url("al-1", Some(300)).expect("url");
    let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(q["p"], "enc:736573616d65");
    assert!(!q.contains_key("t") && !q.contains_key("s"));
    assert_eq!(q["size"], "300");
    assert!(!q.contains_key("f"), "pictures are no JSON");
}

#[test]
fn plus_in_a_query_is_sent_as_percent_2b() {
    let c = client(mock());
    block_on(c.search(&SearchQuery::new("C++"))).expect("search");
    let raw = raw_query(&c.transport().requests()[0]);
    assert!(raw.contains("query=C%2B%2B"), "{raw}");
    // A user name with "+" must survive too.
    let user = SubsonicClient::new(mock(), Credentials::new(BASE, "a+b", "p").unwrap());
    block_on(user.ping()).expect("ping");
    assert!(raw_query(&user.transport().requests()[0]).contains("u=a%2Bb"));
}

#[test]
fn server_under_a_sub_path() {
    let creds = Credentials::new("https://example.org/navidrome/", "demo", "demo").unwrap();
    let c = SubsonicClient::new(mock(), creds);
    let url = c.stream_url("x", &StreamOptions::raw()).expect("url");
    assert_eq!(url.path(), "/navidrome/rest/stream.view");
}

// ---- connect, fallback, detect ----------------------------------------------------------

#[test]
fn connect_with_token_when_the_server_can() {
    let (c, info) = block_on(SubsonicClient::connect(mock(), credentials())).expect("connect");
    assert_eq!(c.mode(), AuthMode::Token);
    assert_eq!(info.display_name(), "Navidrome 0.64.0");
    assert_eq!(c.transport().requests().len(), 1);
}

#[test]
fn connect_falls_back_to_the_password_on_41() {
    let mock = MockTransport::new()
        .route("ping.view", 200, &fixture("fehler41.json"))
        .route("ping.view", 200, &fixture("ping.json"));
    let (c, _) = block_on(SubsonicClient::connect(mock, credentials())).expect("connect");
    assert_eq!(c.mode(), AuthMode::Password);
    assert_eq!(c.current_credentials().mode, AuthMode::Password);
    let requests = c.transport().requests();
    assert_eq!(requests.len(), 2);
    assert!(query(&requests[0]).contains_key("t"));
    assert_eq!(query(&requests[1])["p"], "enc:64656d6f");
    assert!(!query(&requests[1]).contains_key("t"));
}

#[test]
fn code_42_also_falls_back() {
    let refused = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":42,"message":"x"}}}"#;
    let mock = MockTransport::new().route("ping.view", 200, refused).route(
        "ping.view",
        200,
        &fixture("ping.json"),
    );
    let (c, _) = block_on(SubsonicClient::connect(mock, credentials())).expect("connect");
    assert_eq!(c.mode(), AuthMode::Password);
}

#[test]
fn wrong_password_40_throws_without_a_second_try() {
    let mock = MockTransport::new().route("ping.view", 200, &fixture("fehler40.json"));
    let c = SubsonicClient::new(mock, credentials());
    let error = block_on(c.sign_in()).expect_err("error");
    assert!(error.is_wrong_credentials());
    assert_eq!(
        c.transport().requests().len(),
        1,
        "the password is not sent a second time"
    );
    assert_eq!(c.mode(), AuthMode::Token);
}

#[test]
fn fallback_in_the_middle_of_a_session_changes_the_mode() {
    let mock = MockTransport::new()
        .route("getAlbum.view", 200, &fixture("fehler41.json"))
        .route("getAlbum.view", 200, &fixture("getAlbum.json"));
    let c = client(mock);
    let album = block_on(c.album("4QZO6nBGty9odiq7pUok5n")).expect("album");
    assert_eq!(album.name, "Love (All I Was Able To Say)");
    assert_eq!(c.mode(), AuthMode::Password);
    assert!(query(&c.transport().requests()[1]).contains_key("p"));
    // A second call goes straight with the password.
    block_on(c.album("x")).expect("album");
    assert_eq!(c.transport().requests().len(), 3);
}

#[test]
fn a_subsonic_server_gives_itself_away_without_a_sign_in() {
    let mock =
        MockTransport::new().route("ping.view", 200, &fixture("fehler10_ohneAnmeldung.json"));
    let info = block_on(SubsonicClient::detect(&mock, BASE)).expect("detected");
    assert_eq!(info.server_type.as_deref(), Some("navidrome"));
    let request = mock.requests().remove(0);
    let q = query(&request);
    assert!(!q.contains_key("u") && !q.contains_key("t") && !q.contains_key("apiKey"));
    assert_eq!((q["v"].as_str(), q["f"].as_str()), ("1.16.1", "json"));
}

#[test]
fn a_web_page_is_no_subsonic() {
    let mock = MockTransport::new().route("ping.view", 200, &fixture("keinSubsonic.html"));
    assert_eq!(
        block_on(SubsonicClient::detect(&mock, BASE)).unwrap_err(),
        SubsonicError::NotSubsonic
    );
    let proxy = MockTransport::new().route("ping.view", 502, "Bad Gateway");
    assert_eq!(
        block_on(SubsonicClient::detect(&proxy, BASE)).unwrap_err(),
        SubsonicError::Http(502)
    );
    assert_eq!(
        block_on(SubsonicClient::detect(&proxy, "ftp://x")).unwrap_err(),
        SubsonicError::Address
    );
}

// ---- API key ----------------------------------------------------------------------------

const KEY_EXTENSIONS: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","openSubsonic":true,
    "openSubsonicExtensions":[{"name":"apiKeyAuthentication","versions":[1]}]}}"#;

#[test]
fn api_key_is_used_when_the_server_lists_it() {
    let mock = MockTransport::new()
        .route("getOpenSubsonicExtensions.view", 200, KEY_EXTENSIONS)
        .route("ping.view", 200, &fixture("ping.json"));
    let creds = credentials().with_api_key("KEY-123");
    let (c, _) = block_on(SubsonicClient::connect(mock, creds)).expect("connect");
    assert_eq!(c.mode(), AuthMode::ApiKey);
    let requests = c.transport().requests();
    let probe = query(&requests[0]);
    assert!(
        !probe.contains_key("apiKey") && !probe.contains_key("u"),
        "the probe is public"
    );
    let ping = query(&requests[1]);
    assert_eq!(ping["apiKey"], "KEY-123");
    assert!(
        !ping.contains_key("u") && !ping.contains_key("t") && !ping.contains_key("s"),
        "no u beside a key"
    );
    // Later calls and media addresses use the key too.
    let url = c.cover_art_url("al-1", None).expect("url");
    assert!(url.query().unwrap_or_default().contains("apiKey=KEY-123"));
}

#[test]
fn api_key_without_server_support_uses_the_password_or_fails() {
    let creds = credentials().with_api_key("KEY-123");
    let (c, _) = block_on(SubsonicClient::connect(mock(), creds)).expect("falls back to the token");
    assert_eq!(c.mode(), AuthMode::Token);

    let only_key = Credentials::new(BASE, "demo", "")
        .unwrap()
        .with_api_key("KEY-123");
    let error = block_on(SubsonicClient::connect(mock(), only_key)).expect_err("error");
    assert_eq!(error, SubsonicError::ApiKeyUnsupported);
}

// ---- requests of the calls --------------------------------------------------------------

#[test]
fn music_folder_goes_on_lists_and_search_only() {
    let c = client(mock());
    c.set_music_folder(Some("2".into()));
    block_on(c.album_list(&AlbumList::Newest, 10, 0)).expect("list");
    block_on(c.search(&SearchQuery::new("x"))).expect("search");
    block_on(c.artists()).expect("artists");
    block_on(c.starred()).expect("starred");
    block_on(c.album("x")).expect("album");
    block_on(c.artist("x")).expect("artist");
    let requests = c.transport().requests();
    let folder: Vec<Option<String>> = requests
        .iter()
        .map(|r| query(r).remove("musicFolderId"))
        .collect();
    let two = Some("2".to_owned());
    assert_eq!(
        folder,
        [two.clone(), two.clone(), two.clone(), two, None, None]
    );
    c.set_music_folder(None);
    block_on(c.album_list(&AlbumList::Newest, 10, 0)).expect("list");
    assert!(!query(&c.transport().last_request().unwrap()).contains_key("musicFolderId"));
}

#[test]
fn playlist_edits_send_the_right_values() {
    let c = client(mock());
    assert!(
        block_on(c.create_playlist("Sommer", &ids(&["a", "b"])))
            .expect("created")
            .is_none(),
        "older servers return nothing"
    );
    block_on(c.add_to_playlist("p1", &ids(&["x", "y"]))).expect("add");
    block_on(c.remove_from_playlist("p", &[0, 3])).expect("remove");
    block_on(c.rename_playlist("p", "Neu")).expect("rename");
    block_on(c.rewrite_playlist("p", &ids(&["b", "a"]))).expect("rewrite");
    block_on(c.delete_playlist("p")).expect("delete");
    let r = c.transport().requests();
    assert_eq!(endpoint(&r[0]), "createPlaylist.view");
    assert!(raw_query(&r[0]).contains("name=Sommer&songId=a&songId=b"));
    assert_eq!(endpoint(&r[1]), "updatePlaylist.view");
    assert!(raw_query(&r[1]).contains("playlistId=p1&songIdToAdd=x&songIdToAdd=y"));
    assert!(raw_query(&r[2]).contains("songIndexToRemove=0&songIndexToRemove=3"));
    assert!(raw_query(&r[3]).contains("playlistId=p&name=Neu"));
    assert_eq!(endpoint(&r[4]), "createPlaylist.view");
    assert!(raw_query(&r[4]).contains("playlistId=p&songId=b&songId=a"));
    assert_eq!(endpoint(&r[5]), "deletePlaylist.view");
    assert_eq!(query(&r[5])["id"], "p");
}

#[test]
fn the_order_of_a_large_playlist_goes_into_the_body_where_the_server_takes_forms() {
    let many: Vec<String> = (0..400).map(|i| format!("song-{i:04}&")).collect();
    let forms = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","openSubsonicExtensions":[{"name":"formPost","versions":[1]}]}}"#;
    let ok = r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#;
    let c = client(
        MockTransport::new()
            .route("getOpenSubsonicExtensions.view", 200, forms)
            .route("createPlaylist.view", 200, ok),
    );
    block_on(c.rewrite_playlist("p", &many)).expect("rewrite");
    let sent = c.transport().last_request().expect("sent");
    assert_eq!(sent.method, swiftly_net::Method::Post);
    let body = String::from_utf8(sent.body.clone().expect("a body")).expect("text");
    assert!(body.starts_with("playlistId=p&songId=song-0000%26&songId=song-0001%26&"));
    assert!(body.ends_with("&songId=song-0399%26"));
    // The sign-in stays in the address, and nothing of the order is there.
    assert!(raw_query(&sent).contains("u=") && !raw_query(&sent).contains("songId"));

    // A server that knows no forms gets the address as before; a short order asks nothing.
    let old = client(
        MockTransport::new()
            .route("getOpenSubsonicExtensions.view", 404, "")
            .route("createPlaylist.view", 200, ok),
    );
    block_on(old.rewrite_playlist("p", &many)).expect("rewrite");
    let sent = old.transport().last_request().expect("sent");
    assert_eq!(sent.method, swiftly_net::Method::Get);
    assert!(raw_query(&sent).contains("songId=song-0399"));
    let before = old.transport().requests().len();
    block_on(old.rewrite_playlist("p", &many[..3])).expect("rewrite");
    assert_eq!(old.transport().requests().len(), before + 1);
}

#[test]
fn a_newer_server_returns_the_created_playlist() {
    let c = client(MockTransport::new().route(
        "createPlaylist.view",
        200,
        &fixture("getPlaylist.json"),
    ));
    let created = block_on(c.create_playlist("Sommer", &[]))
        .expect("created")
        .expect("some");
    assert_eq!(created.name, "Ashlizzlle");
}

#[test]
fn star_unstar_and_scrobble() {
    let c = client(mock());
    block_on(c.star(&StarTarget::Album("al1".into()), true)).expect("star");
    block_on(c.star(&StarTarget::Song("l1".into()), false)).expect("unstar");
    block_on(c.star(&StarTarget::Artist("ar1".into()), true)).expect("star");
    block_on(c.scrobble(
        "l1",
        Some(Timestamp::from_unix_millis(1_700_000_000_000)),
        true,
    ))
    .expect("scrobble");
    block_on(c.scrobble("l1", None, false)).expect("scrobble");
    let r = c.transport().requests();
    assert_eq!(
        (endpoint(&r[0]).as_str(), query(&r[0])["albumId"].as_str()),
        ("star.view", "al1")
    );
    assert_eq!(
        (endpoint(&r[1]).as_str(), query(&r[1])["id"].as_str()),
        ("unstar.view", "l1")
    );
    assert_eq!(query(&r[2])["artistId"], "ar1");
    let q = query(&r[3]);
    assert_eq!(
        (q["submission"].as_str(), q["time"].as_str()),
        ("true", "1700000000000")
    );
    let q = query(&r[4]);
    assert_eq!(q["submission"], "false");
    assert!(!q.contains_key("time"));
}

#[test]
fn star_many_songs_in_one_call_and_none_without_a_call() {
    let c = client(mock());
    block_on(c.star_songs(&ids(&["l1", "l2", "l3"]), true)).expect("star");
    block_on(c.star_songs(&[], true)).expect("nothing");
    block_on(c.star_songs(&ids(&["l4"]), false)).expect("unstar");
    let r = c.transport().requests();
    assert_eq!(r.len(), 2);
    assert_eq!(
        (endpoint(&r[0]).as_str(), values(&r[0], "id")),
        ("star.view", ids(&["l1", "l2", "l3"]))
    );
    assert_eq!(
        (endpoint(&r[1]).as_str(), values(&r[1], "id")),
        ("unstar.view", ids(&["l4"]))
    );
}

#[test]
fn save_play_queue_sends_ids_current_and_position() {
    let c = client(mock());
    block_on(c.save_play_queue(&ids(&["a", "b", "c"]), Some("b"), 12_345)).expect("save");
    block_on(c.save_play_queue(&[], Some("b"), 5)).expect("clear");
    block_on(c.save_play_queue(&ids(&["a"]), Some("a"), -50)).expect("save");
    let r = c.transport().requests();
    assert_eq!(endpoint(&r[0]), "savePlayQueue.view");
    assert_eq!(values(&r[0], "id"), ids(&["a", "b", "c"]));
    let q = query(&r[0]);
    assert_eq!(
        (
            q["current"].as_str(),
            q["position"].as_str(),
            q["c"].as_str()
        ),
        ("b", "12345", "Swiftly Music")
    );
    let cleared = query(&r[1]);
    assert!(
        !cleared.contains_key("id") && !cleared.contains_key("current"),
        "no songs deletes the queue"
    );
    assert_eq!(
        query(&r[2])["position"],
        "0",
        "a negative position is clamped"
    );
}

// ---- media addresses --------------------------------------------------------------------

#[test]
fn stream_download_cover_and_avatar_addresses() {
    let c = client(mock());
    let raw = c.stream_url("l1", &StreamOptions::raw()).expect("url");
    assert_eq!(raw.path(), "/rest/stream.view");
    let q: std::collections::HashMap<_, _> = raw.query_pairs().into_owned().collect();
    assert_eq!((q["id"].as_str(), q["format"].as_str()), ("l1", "raw"));
    assert!(!q.contains_key("f"), "media is no JSON");
    assert!(q.contains_key("t") && q.contains_key("s") && q.contains_key("u"));
    let transcoded = StreamOptions {
        format: Some("mp3".into()),
        max_bit_rate: Some(320),
        estimate_content_length: true,
    };
    let url = c.stream_url("l1", &transcoded).expect("url");
    let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(
        (
            q["format"].as_str(),
            q["maxBitRate"].as_str(),
            q["estimateContentLength"].as_str()
        ),
        ("mp3", "320", "true")
    );
    let plain = c.stream_url("l1", &StreamOptions::default()).expect("url");
    assert!(!plain.query().unwrap().contains("format="));
    assert_eq!(c.download_url("l1").unwrap().path(), "/rest/download.view");
    let avatar = c.avatar_url().unwrap();
    assert!(
        avatar.path().ends_with("getAvatar.view")
            && avatar.query().unwrap().contains("username=demo")
    );
    let cover = c.cover_art_url("al-1", Some(300)).unwrap();
    assert!(cover.query().unwrap().contains("id=al-1&size=300"));
}

// ---- no secrets in output ---------------------------------------------------------------

#[test]
fn debug_and_errors_never_show_the_password_token_salt_or_key() {
    let creds = Credentials::new(BASE, "demo", "hunter2")
        .unwrap()
        .with_api_key("KEY-123");
    let c = SubsonicClient::new(
        MockTransport::new().route_error("ping.view", ErrorKind::Network { code: -1001 }),
        creds,
    )
    .with_salt("saltsalt1234");
    let error = block_on(c.ping()).expect_err("transport failure");
    assert_eq!(
        error,
        SubsonicError::Transport(ErrorKind::Network { code: -1001 })
    );
    let shown = format!("{c:?} {error:?} {error} {:?}", c.current_credentials());
    for secret in [
        "hunter2",
        "KEY-123",
        "saltsalt1234",
        "88b00d07513c63c102bab4107b2a696d",
    ] {
        assert!(!shown.contains(secret), "{secret} leaked: {shown}");
    }
}

#[test]
fn redacted_addresses_hide_the_sign_in() {
    let c = SubsonicClient::new(mock(), credentials().with_api_key("KEY-123"))
        .with_salt("saltsalt1234");
    let token_url = c.stream_url("l1", &StreamOptions::raw()).unwrap();
    let text = redact_url(&token_url);
    assert!(!text.contains("saltsalt1234"), "{text}");
    let token = query_value(&token_url, "t");
    assert!(!text.contains(&token), "{text}");
    assert!(text.contains("id=l1") && text.contains("u=demo"), "{text}");
    // The same cover under another way of signing in has the same cache key.
    let password = SubsonicClient::new(mock(), credentials().with_mode(AuthMode::Password));
    let a = c.cover_art_url("al-1", Some(300)).unwrap();
    let b = password.cover_art_url("al-1", Some(300)).unwrap();
    assert_eq!(media_cache_key(&a), media_cache_key(&b));
    assert!(media_cache_key(&a).contains("id=al-1"));
    assert!(!media_cache_key(&a).contains("saltsalt1234"));
}

fn query_value(url: &swiftly_net::Url, name: &str) -> String {
    url.query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

// ---- a way over another server ------------------------------------------------------------

/// Another server's answer refuses no sign-in, confirms no change and never brings the password into an address.
#[test]
fn another_servers_answer_is_no_answer() {
    for (status, body) in [
        (200, fixture("ping.json")),
        (200, fixture("fehler40.json")),
        (200, fixture("fehler41.json")),
        (401, "{}".to_owned()),
        (403, "{}".to_owned()),
    ] {
        let c = client(MockTransport::new().fallback(HttpResponse {
            elsewhere: true,
            ..HttpResponse::new(status, body.clone())
        }));
        let answer = block_on(c.ping());
        assert!(
            matches!(
                answer,
                Err(SubsonicError::Transport(ErrorKind::Transport(_)))
            ),
            "{status} {body}: {answer:?}"
        );
        assert_eq!(c.transport().requests().len(), 1, "asked once: {body}");
        assert_eq!(c.mode(), AuthMode::Token, "{body}");
    }
}
