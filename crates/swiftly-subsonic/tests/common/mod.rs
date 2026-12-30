//! Shared helpers: fixtures, a mock server that answers every endpoint with its fixture, and
//! readers for what the mock recorded.
#![allow(dead_code, clippy::expect_used, clippy::unwrap_used)]

use std::collections::HashMap;

use swiftly_net::{HttpRequest, MockTransport};
use swiftly_subsonic::{Credentials, SubsonicClient};

pub const BASE: &str = "https://music.example.org";

/// The fixture file `name` (with its extension) from `tests/fixtures`.
pub fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("fixture {path}: {e}"))
}

/// Every endpoint answers with the fixture of its name; the calls without payload answer `ping`.
pub fn mock() -> MockTransport {
    let mut mock = MockTransport::new();
    for endpoint in [
        "getAlbum",
        "getAlbumList2",
        "getArtist",
        "getArtists",
        "getLyrics",
        "getLyricsBySongId",
        "getMusicFolders",
        "getNowPlaying",
        "getOpenSubsonicExtensions",
        "getPlayQueue",
        "getPlaylist",
        "getPlaylists",
        "getRandomSongs",
        "getSimilarSongs2",
        "getStarred2",
        "search3",
        "savePlayQueue",
        "ping",
    ] {
        mock = mock.route(
            &format!("{endpoint}.view"),
            200,
            &fixture(&format!("{endpoint}.json")),
        );
    }
    for endpoint in [
        "star",
        "unstar",
        "scrobble",
        "deletePlaylist",
        "updatePlaylist",
        "createPlaylist",
    ] {
        mock = mock.route(&format!("{endpoint}.view"), 200, &fixture("ping.json"));
    }
    mock.route("getTopSongs.view", 200, &fixture("getTopSongs_leer.json"))
}

pub fn credentials() -> Credentials {
    Credentials::new(BASE, "demo", "demo").expect("credentials")
}

/// A client with a known salt over the given mock.
pub fn client(mock: MockTransport) -> SubsonicClient<MockTransport> {
    SubsonicClient::new(mock, credentials()).with_salt("abcdef123")
}

pub fn endpoint(request: &HttpRequest) -> String {
    request
        .url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or_default()
        .to_owned()
}

/// The query of a request as a map (the last value wins for a repeated name).
pub fn query(request: &HttpRequest) -> HashMap<String, String> {
    request
        .url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

/// Every value of a name that is repeated (`songId=a&songId=b`).
pub fn values(request: &HttpRequest, name: &str) -> Vec<String> {
    request
        .url
        .query_pairs()
        .filter(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
        .collect()
}

pub fn raw_query(request: &HttpRequest) -> String {
    request.url.query().unwrap_or_default().to_owned()
}
