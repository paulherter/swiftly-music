//! Tests of the offline machine: every transition, the cases of the old `Ablage` with the same
//! values, and a property test over random sequences with a model of the host's disk.

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use swiftly_queue::network::Connection;

use super::*;
use crate::ids::AccountKey;
use crate::model::{AudioFormat, CollectionKind, CollectionRef, Track};
use crate::source::{PlayKind, PlayRoute, Transcode};

const FOLDER_ROOT: &str = "/data";

// ---------------------------------------------------------------- doubles and helpers

/// Download addresses by track id; some tracks have none, some are converted by the server.
#[derive(Default)]
struct Routes {
    none: BTreeSet<String>,
    converted: BTreeSet<String>,
}

impl DownloadRoutes for Routes {
    fn route_for(&self, track: &Track) -> Option<PlayRoute> {
        if self.none.contains(&track.id) {
            return None;
        }
        let converted = self.converted.contains(&track.id);
        Some(PlayRoute {
            address: format!("https://server/{}", track.id),
            mime: None,
            kind: if converted {
                PlayKind::Transcoded
            } else {
                PlayKind::Direct
            },
            format: track.format.clone(),
            transcode: converted.then(|| Transcode {
                codec: "mp3".into(),
                bitrate_kbps: 320,
            }),
            session: None,
        })
    }
}

fn account() -> AccountKey {
    AccountKey::new("https://music.example", "u1")
}

fn song(id: &str, size: u64) -> Track {
    Track {
        size_bytes: Some(size),
        format: Some(AudioFormat {
            container: Some("flac".into()),
            ..AudioFormat::default()
        }),
        ..Track::new(id, id)
    }
}

fn songs(ids: &[&str]) -> Vec<Track> {
    ids.iter().map(|id| song(id, 1000)).collect()
}

fn album(id: &str) -> CollectionRef {
    CollectionRef::new(CollectionKind::Album, id, id)
}

fn playlist(id: &str) -> CollectionRef {
    CollectionRef::new(CollectionKind::Playlist, id, id)
}

fn offline() -> Offline {
    Offline::new(&account(), Directory::new(), false)
}

fn add(reference: CollectionRef, ids: &[&str], now: i64) -> Intent {
    Intent::Add {
        reference,
        tracks: songs(ids),
        free_space: None,
        now,
    }
}

fn wifi(now: f64) -> Event {
    Event::NetworkChanged {
        connection: Connection::Wifi,
        now,
    }
}

fn net(connection: Connection, now: f64) -> Event {
    Event::NetworkChanged { connection, now }
}

fn downloads(commands: &[Command]) -> Vec<(TransferId, String, String)> {
    commands
        .iter()
        .filter_map(|c| match c {
            Command::Download {
                transfer,
                url,
                path,
                ..
            } => Some((*transfer, url.clone(), path.clone())),
            _ => None,
        })
        .collect()
}

fn one_download(commands: &[Command]) -> TransferId {
    let list = downloads(commands);
    assert_eq!(
        list.len(),
        1,
        "expected exactly one download in {commands:?}"
    );
    list[0].0
}

fn finished(transfer: TransferId) -> Event {
    Event::Finished {
        transfer,
        size: 1000,
        now: 42,
    }
}

fn failed(transfer: TransferId, kind: FailKind) -> Event {
    Event::Failed { transfer, kind }
}

/// An offline state with the network on Wi-Fi.
fn online() -> Offline {
    let mut o = offline();
    o.event(wifi(0.0), &Routes::default());
    o
}

fn has(commands: &[Command], wanted: &Command) -> bool {
    commands.contains(wanted)
}

fn has_notice(commands: &[Command], notice: Notice) -> bool {
    has(commands, &Command::Notice(notice))
}

fn stem_path(o: &Offline, id: &str, ext: &str) -> String {
    format!("{}/{}.{ext}", o.folder(), file_stem(id))
}

// ---------------------------------------------------------------- the network gate

#[test]
fn nothing_starts_before_the_network_is_reported() {
    let mut o = offline();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    assert!(downloads(&out).is_empty());
    assert!(has(&out, &Command::Save));
    assert!(has_notice(&out, Notice::WaitsForNetwork));
    assert_eq!(o.song_state("a"), SongState::WaitingForWifi);
    assert_eq!(
        o.collection_state("album:al1"),
        CollectionState::WaitingForWifi
    );
    assert_eq!(o.waiting(), Some(Wait::NoNetwork));
    // The first report counts at once.
    let out = o.event(wifi(0.0), &routes);
    assert_eq!(downloads(&out).len(), 1);
    assert_eq!(o.waiting(), None);
}

#[test]
fn loads_one_song_at_a_time_in_order() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    let first = downloads(&out);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].1, "https://server/a");
    assert_eq!(first[0].2, stem_path(&o, "a", "flac"));
    assert_eq!(o.loading(), Some("a"));
    assert!(matches!(o.song_state("a"), SongState::Loading { .. }));
    assert_eq!(o.song_state("b"), SongState::Queued);
    assert_eq!(
        o.collection_state("album:al1"),
        CollectionState::Loading { done: 0, total: 2 }
    );

    let out = o.event(finished(first[0].0), &routes);
    assert!(has(&out, &Command::Save));
    let second = downloads(&out);
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].1, "https://server/b");
    assert_eq!(o.song_state("a"), SongState::Loaded);
    assert_eq!(
        o.collection_state("album:al1"),
        CollectionState::Loading { done: 1, total: 2 }
    );

    let out = o.event(finished(second[0].0), &routes);
    assert!(downloads(&out).is_empty());
    assert_eq!(o.collection_state("album:al1"), CollectionState::Loaded);
    assert_eq!(o.loading(), None);
    assert_eq!(o.used(), 2000);
}

#[test]
fn the_loaded_file_is_recorded_with_what_the_download_told() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    o.event(
        Event::Finished {
            transfer: one_download(&out),
            size: 777,
            now: 99,
        },
        &routes,
    );
    let f = o.directory().file("a").expect("file").clone();
    assert_eq!((f.size, f.loaded_at, f.kind), (777, 99, PlayKind::Direct));
    assert_eq!(f.path, format!("{}.flac", file_stem("a")));
    // The extension's media type, as the server named none.
    assert_eq!(f.mime.as_deref(), Some("audio/flac"));
    assert_eq!(o.local_path("a"), Some(stem_path(&o, "a", "flac")));
}

#[test]
fn a_converted_song_is_stored_as_mp3() {
    let mut o = online();
    let routes = Routes {
        converted: ["a".to_owned()].into(),
        ..Routes::default()
    };
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    assert_eq!(downloads(&out)[0].2, stem_path(&o, "a", "mp3"));
    o.event(finished(one_download(&out)), &routes);
    let f = o.directory().file("a").expect("file");
    assert_eq!(
        (f.kind, f.mime.as_deref()),
        (PlayKind::Transcoded, Some("audio/mpeg"))
    );
}

#[test]
fn a_track_without_container_is_stored_as_mp3() {
    let mut o = online();
    let routes = Routes::default();
    let tracks = vec![Track::new("x", "x")];
    let out = o.intent(
        Intent::Add {
            reference: album("al1"),
            tracks,
            free_space: None,
            now: 1,
        },
        &routes,
    );
    assert_eq!(downloads(&out)[0].2, stem_path(&o, "x", "mp3"));
}

#[test]
fn progress_moves_forward_only_and_only_for_the_running_transfer() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    let t = one_download(&out);
    o.event(
        Event::Progress {
            transfer: t,
            done: 250,
            total: Some(1000),
        },
        &routes,
    );
    assert_eq!(
        o.song_state("a"),
        SongState::Loading {
            done: 250,
            total: Some(1000)
        }
    );
    assert!((o.song_state("a").fraction() - 0.25).abs() < 1e-9);
    // A late, smaller report does not move the bar back.
    o.event(
        Event::Progress {
            transfer: t,
            done: 100,
            total: None,
        },
        &routes,
    );
    assert_eq!(
        o.song_state("a"),
        SongState::Loading {
            done: 250,
            total: Some(1000)
        }
    );
    // The report of another transfer is not heard.
    o.event(
        Event::Progress {
            transfer: t + 1000,
            done: 999,
            total: None,
        },
        &routes,
    );
    assert_eq!(
        o.song_state("a"),
        SongState::Loading {
            done: 250,
            total: Some(1000)
        }
    );
    assert_eq!(SongState::Loaded.fraction(), 1.0);
    assert_eq!(SongState::Queued.fraction(), 0.0);
}

#[test]
fn only_over_wifi_waits_on_mobile_data_and_goes_on_with_wifi() {
    let mut o = Offline::new(&account(), Directory::new(), true);
    let routes = Routes::default();
    o.event(net(Connection::Cellular, 0.0), &routes);
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    assert!(downloads(&out).is_empty());
    assert!(has_notice(&out, Notice::WaitsForWifi));
    assert_eq!(o.waiting(), Some(Wait::WifiOnly));
    assert_eq!(o.song_state("a"), SongState::WaitingForWifi);

    // Wi-Fi counts after 5 s without a contrary report, not before.
    let out = o.event(wifi(10.0), &routes);
    assert_eq!(out, vec![Command::WakeAt { at: 15.0 }]);
    let out = o.event(Event::Tick { now: 14.9 }, &routes);
    assert_eq!(out, vec![Command::WakeAt { at: 15.0 }]);
    assert!(downloads(&out).is_empty());
    let out = o.event(Event::Tick { now: 15.0 }, &routes);
    assert_eq!(downloads(&out).len(), 1);
    assert!(matches!(
        out[0],
        Command::Download {
            allow_cellular: false,
            ..
        }
    ));
}

#[test]
fn without_the_wifi_rule_mobile_data_is_fine_and_the_download_may_use_it() {
    let mut o = offline();
    let routes = Routes::default();
    o.event(net(Connection::Cellular, 0.0), &routes);
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    assert!(matches!(
        out[1],
        Command::Download {
            allow_cellular: true,
            ..
        }
    ));
}

#[test]
fn no_connection_waits() {
    let mut o = offline();
    let routes = Routes::default();
    o.event(net(Connection::None, 0.0), &routes);
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    assert!(downloads(&out).is_empty());
    assert!(has_notice(&out, Notice::WaitsForNetwork));
}

#[test]
fn flutter_under_five_seconds_changes_nothing() {
    let mut o = Offline::new(&account(), Directory::new(), true);
    let routes = Routes::default();
    o.event(wifi(0.0), &routes);
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    let t = one_download(&out);
    // wifi -> cellular -> wifi within 2.5 s: the transfer is not touched.
    let out = o.event(net(Connection::Cellular, 10.0), &routes);
    assert_eq!(out, vec![Command::WakeAt { at: 15.0 }]);
    let out = o.event(wifi(12.5), &routes);
    assert!(out.is_empty());
    let out = o.event(Event::Tick { now: 20.0 }, &routes);
    assert!(out.is_empty());
    assert_eq!(o.loading(), Some("a"));
    assert_eq!(o.connection(), Some(Connection::Wifi));
    o.event(finished(t), &routes);
    assert_eq!(o.collection_state("album:al1"), CollectionState::Loaded);
}

#[test]
fn a_lasting_loss_of_the_network_cancels_and_it_starts_over_when_back() {
    let mut o = Offline::new(&account(), Directory::new(), true);
    let routes = Routes::default();
    o.event(wifi(0.0), &routes);
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    let first = one_download(&out);
    o.event(net(Connection::None, 10.0), &routes);
    let out = o.event(Event::Tick { now: 15.0 }, &routes);
    assert!(has(&out, &Command::Cancel { transfer: first }));
    assert_eq!(o.loading(), None);
    assert_eq!(o.song_state("a"), SongState::WaitingForWifi);
    assert_eq!(
        o.collection_state("album:al1"),
        CollectionState::WaitingForWifi
    );
    // Back on Wi-Fi: a new transfer.
    o.event(wifi(20.0), &routes);
    let out = o.event(Event::Tick { now: 25.0 }, &routes);
    let second = one_download(&out);
    assert_ne!(first, second);
}

#[test]
fn switching_the_wifi_rule_on_stops_a_mobile_transfer_and_off_starts_it() {
    let mut o = offline();
    let routes = Routes::default();
    o.event(net(Connection::Cellular, 0.0), &routes);
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    let first = one_download(&out);
    let out = o.intent(Intent::SetWifiOnly(true), &routes);
    assert_eq!(out, vec![Command::Cancel { transfer: first }]);
    assert_eq!(o.song_state("a"), SongState::WaitingForWifi);
    assert!(o.wifi_only());
    // Same value again: nothing happens.
    assert!(o.intent(Intent::SetWifiOnly(true), &routes).is_empty());
    let out = o.intent(Intent::SetWifiOnly(false), &routes);
    one_download(&out);
}

// ---------------------------------------------------------------- failures

#[test]
fn a_permanent_failure_skips_the_song_and_the_queue_goes_on() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    let out = o.event(failed(one_download(&out), FailKind::Permanent), &routes);
    assert!(has_notice(&out, Notice::SongFailed));
    assert_eq!(downloads(&out)[0].1, "https://server/b");
    assert_eq!(o.song_state("a"), SongState::Failed);
    // One song failed, another loads: the collection is still loading.
    assert_eq!(
        o.collection_state("album:al1"),
        CollectionState::Loading { done: 0, total: 2 }
    );
    let out = o.event(finished(one_download(&out)), &routes);
    assert!(downloads(&out).is_empty());
    // Every missing song failed.
    assert_eq!(o.collection_state("album:al1"), CollectionState::Failed);
    // A permanent failure stays for this start, also after "continue" and a new add.
    assert!(downloads(&o.intent(Intent::Continue, &routes)).is_empty());
    assert!(downloads(&o.intent(add(album("al1"), &["a", "b"], 2), &routes)).is_empty());
    assert_eq!(o.song_state("a"), SongState::Failed);
}

#[test]
fn a_song_without_an_address_is_skipped_without_a_hint() {
    let mut o = online();
    let routes = Routes {
        none: ["a".to_owned()].into(),
        ..Routes::default()
    };
    let out = o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    assert_eq!(downloads(&out)[0].1, "https://server/b");
    assert!(!has_notice(&out, Notice::SongFailed));
    assert_eq!(o.song_state("a"), SongState::Failed);
}

#[test]
fn a_transient_failure_stops_the_run_until_the_next_trigger() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    let out = o.event(failed(one_download(&out), FailKind::Transient), &routes);
    assert!(has_notice(&out, Notice::SongFailed));
    // Not circling: nothing new starts.
    assert!(downloads(&out).is_empty());
    assert_eq!(o.song_state("a"), SongState::Failed);
    assert_eq!(o.song_state("b"), SongState::Queued);
    assert_eq!(o.collection_state("album:al1"), CollectionState::Queued);
    // "Continue" tries the failed one again.
    let out = o.intent(Intent::Continue, &routes);
    assert_eq!(downloads(&out)[0].1, "https://server/a");
    assert!(matches!(o.song_state("a"), SongState::Loading { .. }));
}

#[test]
fn a_transient_failure_is_tried_again_after_a_network_change_or_a_new_add() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    o.event(failed(one_download(&out), FailKind::Transient), &routes);
    // A change of the connection that holds.
    o.event(net(Connection::Cellular, 10.0), &routes);
    let out = o.event(Event::Tick { now: 15.0 }, &routes);
    let t = one_download(&out);
    o.event(failed(t, FailKind::Transient), &routes);
    // A new collection.
    let out = o.intent(add(album("al2"), &["z"], 2), &routes);
    assert_eq!(downloads(&out).len(), 1);
}

#[test]
fn a_retry_goes_on_after_an_error_with_the_songs_not_tried_yet() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    // Nothing stopped the loading: a retry changes nothing.
    assert!(o.intent(Intent::Retry, &routes).is_empty());
    o.event(failed(one_download(&out), FailKind::Transient), &routes);
    assert_eq!(o.loading(), None);
    let out = o.intent(Intent::Retry, &routes);
    assert_eq!(downloads(&out)[0].1, "https://server/b");
    assert_eq!(o.song_state("a"), SongState::Queued);
    // The one that failed comes last, once: a new error stops the run again.
    let out = o.event(finished(one_download(&out)), &routes);
    assert_eq!(downloads(&out)[0].1, "https://server/a");
    let out = o.event(failed(one_download(&out), FailKind::Transient), &routes);
    assert!(downloads(&out).is_empty(), "no circling: {out:?}");
    // It is the only one left and gets its try with the next retry.
    let out = o.intent(Intent::Retry, &routes);
    assert_eq!(downloads(&out)[0].1, "https://server/a");
}

#[test]
fn a_retry_does_not_wake_a_stopped_manager() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    o.event(failed(one_download(&out), FailKind::Transient), &routes);
    o.intent(Intent::Stop, &routes);
    assert!(downloads(&o.intent(Intent::Retry, &routes)).is_empty());
}

#[test]
fn a_report_of_an_old_transfer_cannot_finish_or_fail_the_new_one() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    let old = one_download(&out);
    o.intent(Intent::Stop, &routes);
    let out = o.intent(Intent::Continue, &routes);
    let new = one_download(&out);
    // The old one reports: ignored, the file is cleaned (it may have landed).
    let out = o.event(failed(old, FailKind::Permanent), &routes);
    assert!(out.is_empty());
    let out = o.event(finished(old), &routes);
    assert!(
        out.is_empty(),
        "the old transfer's report is stale: {out:?}"
    );
    assert!(matches!(o.song_state("a"), SongState::Loading { .. }));
    o.event(finished(new), &routes);
    assert_eq!(o.song_state("a"), SongState::Loaded);
    // Unknown ids are ignored too.
    assert!(o.event(finished(new + 5000), &routes).is_empty());
    assert!(
        o.event(failed(new + 5000, FailKind::Transient), &routes)
            .is_empty()
    );
}

// ---------------------------------------------------------------- adding and space

#[test]
fn not_enough_space_refuses_before_loading() {
    let mut o = online();
    let routes = Routes::default();
    let big = vec![song("a", 600_000_000), song("b", 300_000_000)];
    let refused = o.intent(
        Intent::Add {
            reference: album("al1"),
            tracks: big.clone(),
            free_space: Some(1_099_999_999),
            now: 1,
        },
        &routes,
    );
    assert_eq!(refused, vec![Command::Notice(Notice::NotEnoughSpace)]);
    assert!(o.directory().collection("album:al1").is_none());
    // Exactly the needed space plus the padding is enough.
    let out = o.intent(
        Intent::Add {
            reference: album("al1"),
            tracks: big,
            free_space: Some(900_000_000 + SPACE_PADDING),
            now: 1,
        },
        &routes,
    );
    assert_eq!(downloads(&out).len(), 1);
    // Unknown sizes need no check.
    let out = o.intent(
        Intent::Add {
            reference: album("al2"),
            tracks: vec![Track::new("u", "u")],
            free_space: Some(0),
            now: 2,
        },
        &routes,
    );
    assert!(!has_notice(&out, Notice::NotEnoughSpace));
}

#[test]
fn what_is_loaded_already_does_not_count_for_the_space() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    o.event(finished(one_download(&out)), &routes);
    let out = o.intent(
        Intent::Add {
            reference: playlist("p1"),
            tracks: vec![song("a", 5_000_000_000)],
            free_space: Some(1),
            now: 2,
        },
        &routes,
    );
    assert!(!has_notice(&out, Notice::NotEnoughSpace));
    assert_eq!(o.collection_state("playlist:p1"), CollectionState::Loaded);
}

#[test]
fn artists_and_empty_collections_are_not_loadable() {
    let mut o = online();
    let routes = Routes::default();
    let artist = CollectionRef::new(CollectionKind::Artist, "x", "x");
    assert!(o.intent(add(artist, &["a"], 1), &routes).is_empty());
    assert!(o.intent(add(album("al1"), &[], 1), &routes).is_empty());
    assert_eq!(o.directory().collections().count(), 0);
}

#[test]
fn a_collection_that_gained_a_track_loads_only_the_new_one() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    o.event(finished(one_download(&out)), &routes);
    let out = o.intent(add(album("al1"), &["a", "b"], 5), &routes);
    assert_eq!(downloads(&out)[0].1, "https://server/b");
    assert_eq!(
        o.collection_state("album:al1"),
        CollectionState::Loading { done: 1, total: 2 }
    );
}

#[test]
fn a_collection_that_lost_a_track_deletes_its_file_and_stops_its_transfer() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    o.event(finished(one_download(&out)), &routes);
    // "b" loads now; the album comes back without "a" and "b".
    let b = o.loading().map(str::to_owned);
    assert_eq!(b.as_deref(), Some("b"));
    let out = o.intent(add(album("al1"), &["c"], 5), &routes);
    assert!(has(
        &out,
        &Command::Delete {
            path: stem_path(&o, "a", "flac")
        }
    ));
    assert!(out.iter().any(|c| matches!(c, Command::Cancel { .. })));
    assert_eq!(downloads(&out)[0].1, "https://server/c");
    assert!(!o.directory().is_loaded("a"));
}

fn update(reference: CollectionRef, ids: &[&str], free_space: Option<u64>) -> Intent {
    Intent::Update {
        reference,
        tracks: songs(ids),
        free_space,
        now: 9,
    }
}

#[test]
fn a_loaded_playlist_follows_the_server_and_keeps_its_place() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(playlist("p"), &["a", "b"], 1), &routes);
    let out = o.event(finished(one_download(&out)), &routes);
    o.event(finished(one_download(&out)), &routes);
    // The same list again: nothing to do, nothing to save.
    assert!(
        o.intent(update(playlist("p"), &["a", "b"], None), &routes)
            .is_empty()
    );
    let gone = stem_path(&o, "a", "flac");
    let out = o.intent(update(playlist("p"), &["c", "b"], None), &routes);
    assert!(has(&out, &Command::Delete { path: gone }));
    assert_eq!(downloads(&out)[0].1, "https://server/c");
    assert!(has(&out, &Command::Save));
    let kept = o.directory().collection("playlist:p").expect("stays");
    assert_eq!(kept.created, 1, "its place in the list stays");
    // Emptied on the server: the files go, the playlist stays and is filled again later.
    o.intent(update(playlist("p"), &[], None), &routes);
    assert_eq!(o.directory().files().count(), 0);
    let out = o.intent(update(playlist("p"), &["d"], None), &routes);
    assert_eq!(downloads(&out)[0].1, "https://server/d");
}

#[test]
fn an_update_never_loads_what_is_not_on_the_device_and_respects_the_space() {
    let mut o = online();
    let routes = Routes::default();
    assert!(
        o.intent(update(playlist("p"), &["a"], None), &routes)
            .is_empty()
    );
    assert_eq!(o.directory().collections().count(), 0);
    let out = o.intent(add(playlist("p"), &["a", "b"], 1), &routes);
    let out = o.event(finished(one_download(&out)), &routes);
    o.event(finished(one_download(&out)), &routes);
    // "c" does not fit: it stays out, "a" still goes.
    let out = o.intent(update(playlist("p"), &["b", "c"], Some(10)), &routes);
    assert!(has_notice(&out, Notice::NotEnoughSpace));
    assert!(downloads(&out).is_empty());
    assert!(!o.directory().is_loaded("a"));
    assert!(o.directory().is_loaded("b"));
    // The next look at the server finds the same: said once is enough.
    let out = o.intent(update(playlist("p"), &["b", "c"], Some(10)), &routes);
    assert!(out.is_empty(), "{out:?}");
    // Another song that does not fit is news.
    let out = o.intent(update(playlist("p"), &["b", "c", "d"], Some(10)), &routes);
    assert!(has_notice(&out, Notice::NotEnoughSpace));
}

// ---------------------------------------------------------------- removing

#[test]
fn removing_deletes_only_files_no_other_collection_needs() {
    // AblageTests.geteilt: album a, b; playlist b, c.
    let mut o = online();
    let routes = Routes::default();
    o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    o.intent(add(playlist("p1"), &["b", "c"], 2), &routes);
    for _ in 0..3 {
        let t = o.running_transfer().expect("running");
        o.event(finished(t), &routes);
    }
    assert_eq!(o.collection_state("album:al1"), CollectionState::Loaded);
    assert_eq!(o.collection_state("playlist:p1"), CollectionState::Loaded);
    let out = o.intent(
        Intent::Remove {
            key: "album:al1".into(),
        },
        &routes,
    );
    let deletes: Vec<&Command> = out
        .iter()
        .filter(|c| matches!(c, Command::Delete { .. }))
        .collect();
    assert_eq!(
        deletes,
        [&Command::Delete {
            path: stem_path(&o, "a", "flac")
        }]
    );
    assert!(has(&out, &Command::Save));
    assert!(o.directory().is_loaded("b"));
    assert_eq!(o.collection_state("playlist:p1"), CollectionState::Loaded);
    assert_eq!(o.collection_state("album:al1"), CollectionState::NotLoaded);
    // Unknown collection: nothing.
    assert!(
        o.intent(
            Intent::Remove {
                key: "album:weg".into()
            },
            &routes
        )
        .is_empty()
    );
}

#[test]
fn removing_the_collection_of_the_running_song_cancels_it_and_goes_on() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    let t = one_download(&out);
    o.intent(add(album("al2"), &["z"], 2), &routes);
    let out = o.intent(
        Intent::Remove {
            key: "album:al1".into(),
        },
        &routes,
    );
    assert!(has(&out, &Command::Cancel { transfer: t }));
    assert_eq!(downloads(&out)[0].1, "https://server/z");
    // The cancelled transfer finished anyway: its file is deleted, not recorded.
    let late = o.event(finished(t), &routes);
    assert_eq!(
        late,
        vec![Command::Delete {
            path: stem_path(&o, "a", "flac")
        }]
    );
    assert!(!o.directory().is_loaded("a"));
}

#[test]
fn removing_a_collection_whose_song_is_still_needed_keeps_the_transfer() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    let t = one_download(&out);
    o.intent(add(playlist("p1"), &["a"], 2), &routes);
    let out = o.intent(
        Intent::Remove {
            key: "album:al1".into(),
        },
        &routes,
    );
    assert!(!out.iter().any(|c| matches!(c, Command::Cancel { .. })));
    o.event(finished(t), &routes);
    assert_eq!(o.collection_state("playlist:p1"), CollectionState::Loaded);
}

#[test]
fn a_late_report_does_not_delete_a_file_that_is_in_use_again() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    let old = one_download(&out);
    o.intent(
        Intent::Remove {
            key: "album:al1".into(),
        },
        &routes,
    );
    // Added again: a new transfer into the same path.
    let out = o.intent(add(album("al1"), &["a"], 3), &routes);
    let new = one_download(&out);
    let late = o.event(finished(old), &routes);
    assert!(
        late.is_empty(),
        "the path is used by the new transfer: {late:?}"
    );
    o.event(finished(new), &routes);
    assert!(o.directory().is_loaded("a"));
}

#[test]
fn remove_all_cancels_deletes_and_empties() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    o.event(finished(one_download(&out)), &routes);
    let running = o.running_transfer().expect("running");
    let out = o.intent(Intent::RemoveAll, &routes);
    assert!(has(&out, &Command::Cancel { transfer: running }));
    assert!(has(
        &out,
        &Command::Delete {
            path: stem_path(&o, "a", "flac")
        }
    ));
    assert!(has(&out, &Command::Save));
    assert_eq!(o.directory().collections().count(), 0);
    assert_eq!(o.directory().files().count(), 0);
    assert_eq!(o.loading(), None);
    assert_eq!(o.song_state("a"), SongState::NotLoaded);
}

#[test]
fn orphans_are_deleted_on_request() {
    let mut dir = Directory::new();
    dir.record(crate::offline::StoredFile {
        track: song("x", 10),
        path: "x.flac".into(),
        size: 10,
        kind: PlayKind::Direct,
        mime: None,
        loaded_at: 0,
    });
    let mut o = Offline::new(&account(), dir, false);
    let routes = Routes::default();
    let out = o.intent(Intent::RemoveOrphans, &routes);
    assert_eq!(
        out,
        vec![
            Command::Delete {
                path: format!("{}/x.flac", o.folder())
            },
            Command::Save
        ]
    );
    assert!(o.intent(Intent::RemoveOrphans, &routes).is_empty());
}

// ---------------------------------------------------------------- the disk, stop

#[test]
fn a_file_missing_from_the_disk_is_loaded_again() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    o.event(finished(one_download(&out)), &routes);
    let out = o.event(
        Event::FileMissing {
            track_id: "a".into(),
        },
        &routes,
    );
    assert!(has(&out, &Command::Save));
    assert_eq!(downloads(&out).len(), 1);
    assert_eq!(
        o.directory()
            .collection("album:al1")
            .map(|c| c.tracks.len()),
        Some(1)
    );
    // A track that is not loaded: nothing.
    assert!(
        o.event(
            Event::FileMissing {
                track_id: "nope".into()
            },
            &routes
        )
        .is_empty()
    );
}

#[test]
fn stop_cancels_and_keeps_everything_and_continue_goes_on() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    let t = one_download(&out);
    let out = o.intent(Intent::Stop, &routes);
    assert_eq!(out, vec![Command::Cancel { transfer: t }]);
    assert!(o.directory().collection("album:al1").is_some());
    // Adding while stopped only records.
    let out = o.intent(add(album("al2"), &["z"], 2), &routes);
    assert!(downloads(&out).is_empty());
    let out = o.intent(Intent::Continue, &routes);
    assert_eq!(downloads(&out)[0].1, "https://server/a");
}

#[test]
fn a_restart_goes_on_with_what_is_missing() {
    let routes = Routes::default();
    let mut o = online();
    let out = o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    o.event(finished(one_download(&out)), &routes);
    // The app ends; the directory is read again and the network reported.
    let dir = o.directory().clone();
    let mut again = Offline::new(&account(), dir, false);
    // The first report counts at once and starts the missing song by itself.
    let out = again.event(wifi(0.0), &routes);
    assert_eq!(downloads(&out)[0].1, "https://server/b");
    assert_eq!(again.song_state("a"), SongState::Loaded);
}

// ---------------------------------------------------------------- playing from the file

#[test]
fn a_loaded_song_plays_from_its_file_an_other_from_the_server() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a", "b"], 1), &routes);
    o.event(finished(one_download(&out)), &routes);
    let remote = routes.route_for(&song("a", 1));
    let local = o
        .playback_route("a", remote.clone(), "/Users/p/Library/Application Support")
        .expect("route");
    assert_eq!(
        local.address,
        format!(
            "file:///Users/p/Library/Application%20Support/{}/{}.flac",
            o.folder(),
            file_stem("a")
        )
    );
    assert_eq!(local.kind, PlayKind::Direct);
    assert_eq!(local.mime.as_deref(), Some("audio/flac"));
    assert_eq!(local.transcode, None);
    // "b" is not loaded: the server's route.
    let remote_b = routes.route_for(&song("b", 1));
    assert_eq!(
        o.playback_route("b", remote_b.clone(), FOLDER_ROOT),
        remote_b
    );
    assert_eq!(o.playback_route("b", None, FOLDER_ROOT), None);
    assert!(o.local_route("b", FOLDER_ROOT).is_none());
}

#[test]
fn a_converted_file_plays_as_mp3_at_320() {
    let mut o = online();
    let routes = Routes {
        converted: ["a".to_owned()].into(),
        ..Routes::default()
    };
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    o.event(finished(one_download(&out)), &routes);
    let local = o.local_route("a", FOLDER_ROOT).expect("route");
    assert_eq!(local.kind, PlayKind::Transcoded);
    assert_eq!(
        local.transcode,
        Some(Transcode {
            codec: "mp3".into(),
            bitrate_kbps: 320
        })
    );
    assert!(local.address.ends_with(".mp3"));
}

#[test]
fn a_file_in_a_chosen_quality_says_its_rate_and_counts_with_its_real_size() {
    /// Every song converted to 128 kbit/s.
    struct Small;
    impl DownloadRoutes for Small {
        fn route_for(&self, track: &Track) -> Option<PlayRoute> {
            Some(PlayRoute {
                address: format!("https://server/{}", track.id),
                mime: None,
                kind: PlayKind::Transcoded,
                format: track.format.clone(),
                transcode: Some(Transcode {
                    codec: "mp3".into(),
                    bitrate_kbps: 128,
                }),
                session: None,
            })
        }
    }
    let mut o = online();
    // 200 s: 40 MB as the original, 3.2 MB at 128 kbit/s.
    let track = Track {
        duration_secs: Some(200.0),
        ..song("a", 40_000_000)
    };
    let out = o.intent(
        Intent::Add {
            reference: album("al1"),
            tracks: vec![track],
            free_space: Some(3_200_000 + SPACE_PADDING),
            now: 1,
        },
        &Small,
    );
    assert!(!has_notice(&out, Notice::NotEnoughSpace));
    o.event(
        Event::Finished {
            transfer: one_download(&out),
            size: 3_210_000,
            now: 2,
        },
        &Small,
    );
    let local = o.local_route("a", FOLDER_ROOT).expect("route");
    assert_eq!(local.transcode.map(|t| t.bitrate_kbps), Some(128));
}

// ---------------------------------------------------------------- names and the library row

#[test]
fn the_account_folder_differs_per_account_and_is_stable() {
    // AblageTests / `kontoname`: one folder per server and user.
    let a = AccountKey::new("https://a.example", "1");
    let b = AccountKey::new("https://a.example", "2");
    assert_ne!(account_folder(&a), account_folder(&b));
    assert_eq!(
        account_folder(&a),
        account_folder(&AccountKey::new("https://a.example", "1"))
    );
    assert!(account_folder(&a).starts_with("Musik/"));
}

#[test]
fn file_names_are_letters_digits_and_a_hash() {
    // FNV-1a 64 of "a".
    assert_eq!(file_stem("a"), "a-af63dc4c8601ec8c");
    let odd = file_stem("../etc/pass wd:1");
    assert!(odd.starts_with("etcpasswd1-"));
    assert!(odd.chars().all(|c| c.is_alphanumeric() || c == '-'));
    // Only the first 40 letters stay readable; the hash still tells the ids apart.
    let long_a = "x".repeat(60) + "a";
    let long_b = "x".repeat(60) + "b";
    assert!(file_stem(&long_a).starts_with(&format!("{}-", "x".repeat(40))));
    assert_ne!(file_stem(&long_a), file_stem(&long_b));
}

#[test]
fn file_urls_encode_what_is_not_safe() {
    assert_eq!(
        file_url("/a b/c#d/é.flac"),
        "file:///a%20b/c%23d/%C3%A9.flac"
    );
    assert_eq!(file_url("/plain-1_2.~/x"), "file:///plain-1_2.~/x");
}

#[test]
fn the_library_row_lists_every_collection_newest_first() {
    let mut o = online();
    let routes = Routes::default();
    o.intent(add(album("al1"), &["a"], 1), &routes);
    o.intent(add(album("al2"), &["b", "c"], 2), &routes);
    o.intent(add(playlist("p1"), &["a"], 3), &routes);
    let out = o.intent(
        add(
            CollectionRef::new(CollectionKind::Audiobook, "h", "H"),
            &["h1"],
            4,
        ),
        &routes,
    );
    assert!(downloads(&out).is_empty(), "one at a time: still loading");
    let t = o.running_transfer().expect("running");
    o.event(finished(t), &routes);
    let d = o.downloaded();
    let ids: Vec<&str> = d.albums.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["al2", "al1"]);
    assert_eq!(d.albums[0].track_count, Some(2));
    assert_eq!(d.playlists.len(), 1);
    assert_eq!(d.songs, 1);
}

#[test]
fn collection_states_of_waiting_queue_entries() {
    let mut o = online();
    let routes = Routes::default();
    o.intent(add(album("al1"), &["a"], 1), &routes);
    o.intent(add(album("al2"), &["b"], 2), &routes);
    // al1 loads; al2 waits its turn.
    assert_eq!(
        o.collection_state("album:al1"),
        CollectionState::Loading { done: 0, total: 1 }
    );
    assert_eq!(o.collection_state("album:al2"), CollectionState::Queued);
    assert_eq!(o.collection_state("album:none"), CollectionState::NotLoaded);
    assert_eq!(o.song_state("nope"), SongState::NotLoaded);
}

// ---------------------------------------------------------------- the property test

/// The host as the tests see it: a disk, the transfers that run, those that were cancelled and
/// may still finish, and the timer.
#[derive(Default)]
struct Host {
    disk: BTreeSet<String>,
    active: BTreeMap<TransferId, String>,
    cancelled: Vec<(TransferId, String)>,
    wake: Option<f64>,
    background: bool,
    ahead: bool,
    /// More than one song may still run: handed out in the background or ahead of time.
    batch: bool,
}

impl Host {
    fn apply(&mut self, commands: Vec<Command>) {
        for c in commands {
            match c {
                Command::Download { transfer, path, .. } => {
                    self.active.insert(transfer, path);
                    assert!(
                        self.background || self.ahead || self.active.len() <= 1,
                        "two songs load at once"
                    );
                }
                Command::Cancel { transfer } => {
                    let path = self
                        .active
                        .remove(&transfer)
                        .expect("cancel of a running transfer");
                    self.cancelled.push((transfer, path));
                }
                Command::Delete { path } => {
                    self.disk.remove(&path);
                }
                Command::WakeAt { at } => self.wake = Some(at),
                // Covers are checked by their own tests; the default routes give none.
                Command::DownloadCover { .. }
                | Command::ListFolder { .. }
                | Command::Save
                | Command::Notice(_) => {}
            }
        }
    }
}

#[derive(Debug, Clone)]
enum Op {
    Add(usize, Vec<usize>),
    Remove(usize),
    RemoveAll,
    Finish,
    Fail(bool),
    LateFinish,
    Report(u8, f64),
    Tick,
    Missing(usize),
    Continue,
    Stop,
    WifiOnly(bool),
    Progress(u64),
    Background(bool),
    HandAhead(bool),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (0usize..3, proptest::collection::vec(0usize..6, 1..5)).prop_map(|(c, t)| Op::Add(c, t)),
        3 => (0usize..3).prop_map(Op::Remove),
        1 => Just(Op::RemoveAll),
        6 => Just(Op::Finish),
        2 => any::<bool>().prop_map(Op::Fail),
        2 => Just(Op::LateFinish),
        3 => (0u8..3, 0.0f64..8.0).prop_map(|(c, dt)| Op::Report(c, dt)),
        2 => Just(Op::Tick),
        1 => (0usize..6).prop_map(Op::Missing),
        1 => Just(Op::Continue),
        1 => Just(Op::Stop),
        1 => any::<bool>().prop_map(Op::WifiOnly),
        2 => (0u64..2000).prop_map(Op::Progress),
        1 => any::<bool>().prop_map(Op::Background),
        1 => any::<bool>().prop_map(Op::HandAhead),
    ]
}

fn collection_ref(index: usize) -> CollectionRef {
    let kind = [
        CollectionKind::Album,
        CollectionKind::Playlist,
        CollectionKind::Audiobook,
    ][index % 3];
    CollectionRef::new(kind, format!("c{index}"), format!("c{index}"))
}

/// What must hold after every step.
fn check(o: &Offline, host: &Host, expected: &BTreeSet<String>) {
    // Never a file deleted that a collection still needs: everything the directory counts as loaded
    // lies on the disk.
    for f in o.directory().files() {
        let path = format!("{}/{}", o.folder(), f.path);
        assert!(
            host.disk.contains(&path),
            "{path} is loaded but gone from the disk"
        );
        // And every recorded file is needed by some collection.
        assert!(
            o.directory().is_needed(&f.track.id),
            "{path} is not needed by anyone"
        );
    }
    // Never a collection lost or invented.
    let keys: BTreeSet<String> = o
        .directory()
        .collections()
        .map(|c| c.reference.key())
        .collect();
    assert_eq!(&keys, expected);
    // One song at a time but for a batch, and the machine and the host agree on it.
    assert!(host.batch || host.active.len() <= 1);
    for t in host.active.keys() {
        assert!(o.song_of(*t).is_some(), "a transfer nobody listens to");
    }
    assert_eq!(o.loading().is_some(), !host.active.is_empty());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn random_sequences_never_delete_a_needed_file_nor_lose_a_collection(
        ops in proptest::collection::vec(op(), 1..45),
    ) {
        let routes = Routes {
            none: ["t5".to_owned()].into(),
            converted: ["t2".to_owned()].into(),
        };
        let mut o = Offline::new(&account(), Directory::new(), false);
        let mut host = Host::default();
        let mut expected: BTreeSet<String> = BTreeSet::new();
        let mut now = 0.0f64;
        let tick = |o: &mut Offline, host: &mut Host, now: f64, e: Event| {
            let out = o.event(e, &routes);
            host.apply(out);
            let _ = now;
        };
        for op in ops {
            match op {
                Op::Add(c, tracks) => {
                    let r = collection_ref(c);
                    let list: Vec<Track> = tracks.iter().map(|i| song(&format!("t{i}"), 1000)).collect();
                    // The same track twice in a list is allowed (a playlist can repeat a song).
                    expected.insert(r.key());
                    let out = o.intent(Intent::Add { reference: r, tracks: list, free_space: None, now: now as i64 }, &routes);
                    host.apply(out);
                }
                Op::Remove(c) => {
                    let r = collection_ref(c);
                    expected.remove(&r.key());
                    let out = o.intent(Intent::Remove { key: r.key() }, &routes);
                    host.apply(out);
                }
                Op::RemoveAll => {
                    expected.clear();
                    let out = o.intent(Intent::RemoveAll, &routes);
                    host.apply(out);
                }
                Op::Finish => {
                    if let Some((&t, path)) = host.active.iter().next().map(|(t, p)| (t, p.clone())) {
                        host.active.remove(&t);
                        host.disk.insert(path);
                        tick(&mut o, &mut host, now, finished(t));
                    }
                }
                Op::Fail(permanent) => {
                    if let Some((&t, _)) = host.active.iter().next() {
                        host.active.remove(&t);
                        let kind = if permanent { FailKind::Permanent } else { FailKind::Transient };
                        tick(&mut o, &mut host, now, failed(t, kind));
                    }
                }
                Op::LateFinish => {
                    if !host.cancelled.is_empty() {
                        let (t, path) = host.cancelled.remove(0);
                        host.disk.insert(path);
                        tick(&mut o, &mut host, now, finished(t));
                    }
                }
                Op::Report(c, dt) => {
                    now += dt;
                    let connection = [Connection::Wifi, Connection::Cellular, Connection::None][usize::from(c)];
                    tick(&mut o, &mut host, now, net(connection, now));
                }
                Op::Tick => {
                    if let Some(at) = host.wake.take() {
                        now = now.max(at);
                        tick(&mut o, &mut host, now, Event::Tick { now });
                    }
                }
                Op::Missing(i) => {
                    let id = format!("t{i}");
                    if let Some(f) = o.directory().file(&id) {
                        let path = format!("{}/{}", o.folder(), f.path);
                        host.disk.remove(&path);
                        tick(&mut o, &mut host, now, Event::FileMissing { track_id: id });
                    }
                }
                Op::Continue => {
                    let out = o.intent(Intent::Continue, &routes);
                    host.apply(out);
                }
                Op::Stop => {
                    let out = o.intent(Intent::Stop, &routes);
                    host.apply(out);
                }
                Op::WifiOnly(v) => {
                    let out = o.intent(Intent::SetWifiOnly(v), &routes);
                    host.apply(out);
                }
                Op::Background(on) => {
                    host.background = on;
                    host.batch |= on;
                    let out = o.intent(Intent::Background(on), &routes);
                    host.apply(out);
                }
                Op::HandAhead(on) => {
                    host.ahead = on;
                    host.batch |= on;
                    let out = o.intent(Intent::HandAhead(on), &routes);
                    host.apply(out);
                }
                Op::Progress(done) => {
                    if let Some((&t, _)) = host.active.iter().next() {
                        tick(&mut o, &mut host, now, Event::Progress { transfer: t, done, total: Some(2000) });
                    }
                }
            }
            check(&o, &host, &expected);
            host.batch = host.background || host.ahead || host.active.len() > 1;
        }

        // The end: the cancelled transfers that finished anyway report late; then the disk holds
        // only the recorded files (and the path the running transfer will fill).
        while let Some((t, path)) = (!host.cancelled.is_empty()).then(|| host.cancelled.remove(0)) {
            host.disk.insert(path);
            tick(&mut o, &mut host, now, finished(t));
        }
        let wanted: BTreeSet<String> = o
            .directory()
            .files()
            .map(|f| format!("{}/{}", o.folder(), f.path))
            .collect();
        // (A cancelled transfer that wrote a file into the path a running one will use is no leak.)
        let active: BTreeSet<String> = host.active.values().cloned().collect();
        let leaked: BTreeSet<&String> = host.disk.difference(&wanted).filter(|p| !active.contains(*p)).collect();
        prop_assert!(leaked.is_empty(), "files left behind: {leaked:?}");
        check(&o, &host, &expected);

        // A restart: stop what runs, let its late report come, read the directory again. On
        // Wi-Fi everything that can load loads, one song after the other.
        let out = o.intent(Intent::Stop, &routes);
        host.apply(out);
        while let Some((t, path)) = (!host.cancelled.is_empty()).then(|| host.cancelled.remove(0)) {
            host.disk.insert(path);
            tick(&mut o, &mut host, now, finished(t));
        }
        host.background = false;
        host.ahead = false;
        host.batch = false;
        let mut o = Offline::new(&account(), o.directory().clone(), false);
        tick(&mut o, &mut host, now, net(Connection::Wifi, now));
        let mut guard = 0;
        while let Some((&t, path)) = host.active.iter().next().map(|(t, p)| (t, p.clone())) {
            host.active.remove(&t);
            host.disk.insert(path);
            tick(&mut o, &mut host, now, finished(t));
            guard += 1;
            prop_assert!(guard < 100, "the queue does not end");
        }
        check(&o, &host, &expected);
        for key in &expected {
            let missing = o.missing(key);
            // Only a track without an address (t5) may stay missing.
            prop_assert!(missing.iter().all(|t| t.id == "t5"), "{key}: {missing:?}");
        }
    }
}

// ---------------------------------------------------------------- covers

/// Routes that also know a cover address; `no_cover` albums have none.
#[derive(Default)]
struct CoverRoutes {
    inner: Routes,
    no_cover: BTreeSet<String>,
}

impl DownloadRoutes for CoverRoutes {
    fn route_for(&self, track: &Track) -> Option<PlayRoute> {
        self.inner.route_for(track)
    }

    fn cover_url(&self, image: &crate::model::ImageRef) -> Option<String> {
        (!self.no_cover.contains(&image.id)).then(|| format!("https://server/cover/{}", image.id))
    }
}

/// A song of an album, with the picture the server gives it (the album's id).
fn album_song(id: &str, album: &str) -> Track {
    Track {
        album_id: Some(album.to_owned()),
        image: Some(crate::model::ImageRef::new(album)),
        ..song(id, 1000)
    }
}

fn add_tracks(reference: CollectionRef, tracks: Vec<Track>, now: i64) -> Intent {
    Intent::Add {
        reference,
        tracks,
        free_space: None,
        now,
    }
}

fn cover_downloads(commands: &[Command]) -> Vec<(TransferId, String, String)> {
    commands
        .iter()
        .filter_map(|c| match c {
            Command::DownloadCover {
                transfer,
                url,
                path,
                ..
            } => Some((*transfer, url.clone(), path.clone())),
            _ => None,
        })
        .collect()
}

fn cover_path_of(o: &Offline, album: &str) -> String {
    format!("{}/{}", o.folder(), cover_name(album))
}

/// Finishes the running song; returns the commands and the cover transfer when one started.
fn finish_song(o: &mut Offline, r: &CoverRoutes, commands: &[Command]) -> Vec<Command> {
    o.event(finished(one_download(commands)), r)
}

#[test]
fn the_cover_of_an_album_loads_once_after_its_first_song() {
    let r = CoverRoutes::default();
    let mut o = online();
    let start = o.intent(
        add_tracks(
            album("al"),
            vec![album_song("a", "al"), album_song("b", "al")],
            0,
        ),
        &r,
    );
    // Nothing is on the device yet, so no cover yet.
    assert!(cover_downloads(&start).is_empty());
    let after_a = finish_song(&mut o, &r, &start);
    let covers = cover_downloads(&after_a);
    assert_eq!(covers.len(), 1, "{after_a:?}");
    assert_eq!(covers[0].1, "https://server/cover/al");
    assert_eq!(covers[0].2, cover_path_of(&o, "al"));
    // The second song finishes while the cover runs or after: still only one cover.
    let after_b = finish_song(&mut o, &r, &after_a);
    assert!(cover_downloads(&after_b).is_empty());
    let done = o.event(finished(covers[0].0), &r);
    assert!(has(&done, &Command::Save));
    assert!(cover_downloads(&done).is_empty());
    assert_eq!(o.cover_path("al"), Some(cover_path_of(&o, "al")));
}

#[test]
fn the_address_of_a_picture_finds_the_cover_on_the_device() {
    let r = CoverRoutes::default();
    let mut o = online();
    let with_own_picture = Track {
        image: Some(crate::model::ImageRef::new("mf-a_1")),
        ..album_song("a", "al")
    };
    let start = o.intent(add_tracks(album("al"), vec![with_own_picture], 0), &r);
    let jellyfin = |id: &str, kind: &str| {
        format!("https://server/base/Items/{id}/Images/{kind}?tag=t&fillWidth=600&api_key=k")
    };
    let subsonic = |id: &str| format!("https://server/rest/getCoverArt?u=u&t=t&id={id}&size=300");
    // Not on the device yet.
    assert_eq!(o.cover_for_address(&jellyfin("al", "Primary")), None);
    let after = finish_song(&mut o, &r, &start);
    o.event(finished(cover_downloads(&after)[0].0), &r);

    let stored = Some(cover_path_of(&o, "al"));
    for address in [
        jellyfin("al", "Primary"),
        subsonic("al"),
        subsonic("al-al_65f0"),
        subsonic("al-al"),
        subsonic("mf-a_1"),
    ] {
        assert_eq!(o.cover_for_address(&address), stored, "{address}");
    }
    for address in [
        jellyfin("al", "Backdrop"),
        jellyfin("another", "Primary"),
        subsonic("al-album_65f0"),
        subsonic("ar-al_1"),
        "https://server/Users/al/Images/Primary".to_owned(),
        "https://elsewhere/release/al/front?id=al".to_owned(),
        "no address".to_owned(),
    ] {
        assert_eq!(o.cover_for_address(&address), None, "{address}");
    }
}

#[test]
fn a_cover_on_the_disk_is_not_loaded_again_also_after_a_restart() {
    let r = CoverRoutes::default();
    let mut o = online();
    let start = o.intent(add_tracks(album("al"), vec![album_song("a", "al")], 0), &r);
    let after = finish_song(&mut o, &r, &start);
    let cover = cover_downloads(&after)[0].0;
    o.event(finished(cover), &r);
    let bytes = store::encode_directory(o.directory());
    let mut again = Offline::new(&account(), store::decode_directory(&bytes), false);
    assert_eq!(again.cover_path("al"), o.cover_path("al"));
    let out = again.event(wifi(0.0), &r);
    let out: Vec<Command> = out
        .into_iter()
        .chain(again.intent(Intent::Continue, &r))
        .collect();
    assert!(cover_downloads(&out).is_empty(), "{out:?}");
}

#[test]
fn a_directory_without_covers_gets_them_when_the_network_is_there() {
    let r = CoverRoutes::default();
    let mut o = online();
    let start = o.intent(add_tracks(album("al"), vec![album_song("a", "al")], 0), &r);
    let after = finish_song(&mut o, &r, &start);
    // Lose the running cover (the app was closed) and start from the stored directory.
    let bytes = store::encode_directory(o.directory());
    assert!(!cover_downloads(&after).is_empty());
    let mut again = Offline::new(&account(), store::decode_directory(&bytes), false);
    // The first network report already starts what is missing.
    let out = again.event(wifi(0.0), &r);
    assert_eq!(cover_downloads(&out).len(), 1, "{out:?}");
}

#[test]
fn the_cover_goes_with_the_last_song_of_its_album_not_before() {
    let r = CoverRoutes::default();
    let mut o = online();
    // Two collections with songs of the same album.
    let first = o.intent(add_tracks(album("al"), vec![album_song("a", "al")], 0), &r);
    let after = finish_song(&mut o, &r, &first);
    o.event(finished(cover_downloads(&after)[0].0), &r);
    let second = o.intent(
        add_tracks(playlist("p"), vec![album_song("b", "al")], 1),
        &r,
    );
    finish_song(&mut o, &r, &second);
    let path = cover_path_of(&o, "al");
    // The album goes: song a is deleted, song b (playlist) stays, so the cover stays.
    let out = o.intent(
        Intent::Remove {
            key: album("al").key(),
        },
        &r,
    );
    assert!(!has(&out, &Command::Delete { path: path.clone() }));
    assert!(o.cover_path("al").is_some());
    // The playlist goes: the last song, and the cover with it.
    let out = o.intent(
        Intent::Remove {
            key: playlist("p").key(),
        },
        &r,
    );
    assert!(has(&out, &Command::Delete { path }));
    assert!(has(&out, &Command::Save));
    assert!(o.cover_path("al").is_none());
}

#[test]
fn remove_all_deletes_every_cover() {
    let r = CoverRoutes::default();
    let mut o = online();
    let first = o.intent(add_tracks(album("al"), vec![album_song("a", "al")], 0), &r);
    let after = finish_song(&mut o, &r, &first);
    o.event(finished(cover_downloads(&after)[0].0), &r);
    let path = cover_path_of(&o, "al");
    let out = o.intent(Intent::RemoveAll, &r);
    assert!(has(&out, &Command::Delete { path }));
    assert_eq!(o.directory().covers().count(), 0);
}

#[test]
fn a_cover_that_finishes_after_its_album_went_is_deleted() {
    let r = CoverRoutes::default();
    let mut o = online();
    let first = o.intent(add_tracks(album("al"), vec![album_song("a", "al")], 0), &r);
    let after = finish_song(&mut o, &r, &first);
    let cover = cover_downloads(&after)[0].0;
    let path = cover_path_of(&o, "al");
    // Removing the album stops the cover transfer.
    let out = o.intent(
        Intent::Remove {
            key: album("al").key(),
        },
        &r,
    );
    assert!(has(&out, &Command::Cancel { transfer: cover }));
    // It finished anyway: the late report deletes what landed.
    let late = o.event(finished(cover), &r);
    assert!(has(&late, &Command::Delete { path }));
    assert!(o.cover_path("al").is_none());
}

#[test]
fn a_failed_cover_does_not_stop_the_songs_and_is_tried_again_on_the_next_trigger() {
    let r = CoverRoutes::default();
    let mut o = online();
    let start = o.intent(
        add_tracks(
            album("al"),
            vec![album_song("a", "al"), album_song("b", "al")],
            0,
        ),
        &r,
    );
    let after = finish_song(&mut o, &r, &start);
    let cover = cover_downloads(&after)[0].0;
    let out = o.event(failed(cover, FailKind::Transient), &r);
    assert!(has(
        &out,
        &Command::Delete {
            path: cover_path_of(&o, "al")
        }
    ));
    assert!(!has_notice(&out, Notice::SongFailed));
    assert!(cover_downloads(&out).is_empty(), "no circling: {out:?}");
    // The second song goes on regardless.
    assert!(o.loading().is_some());
    let retry = o.intent(Intent::Continue, &r);
    assert_eq!(cover_downloads(&retry).len(), 1);
}

#[test]
fn an_album_without_a_cover_address_loads_nothing_and_does_not_loop() {
    let r = CoverRoutes {
        no_cover: ["al".to_owned()].into(),
        ..CoverRoutes::default()
    };
    let mut o = online();
    let start = o.intent(add_tracks(album("al"), vec![album_song("a", "al")], 0), &r);
    let after = finish_song(&mut o, &r, &start);
    assert!(cover_downloads(&after).is_empty());
    assert!(o.cover_path("al").is_none());
}

#[test]
fn a_lost_network_stops_the_cover_and_it_starts_over_when_back() {
    let r = CoverRoutes::default();
    let mut o = online();
    let start = o.intent(
        add_tracks(
            album("al"),
            vec![album_song("a", "al"), album_song("b", "al")],
            0,
        ),
        &r,
    );
    let after = finish_song(&mut o, &r, &start);
    let cover = cover_downloads(&after)[0].0;
    let out = o.event(net(Connection::None, 10.0), &r);
    let out: Vec<Command> = out
        .into_iter()
        .chain(o.event(Event::Tick { now: 20.0 }, &r))
        .collect();
    assert!(has(&out, &Command::Cancel { transfer: cover }), "{out:?}");
    let back = o.event(net(Connection::Wifi, 30.0), &r);
    let back: Vec<Command> = back
        .into_iter()
        .chain(o.event(Event::Tick { now: 40.0 }, &r))
        .collect();
    assert_eq!(cover_downloads(&back).len(), 1, "{back:?}");
}

// ---------------------------------------------------------------- single songs and the button state

fn add_song(id: &str, size: u64, free: Option<u64>) -> Intent {
    Intent::AddSong {
        track: song(id, size),
        free_space: free,
        now: 1,
    }
}

#[test]
fn a_single_song_loads_in_the_songs_set_and_leaves_the_lists_of_albums_and_playlists_alone() {
    let r = Routes::default();
    let mut o = online();
    let out = o.intent(add_song("s1", 1000, Some(10_000_000_000)), &r);
    let transfer = one_download(&out);
    assert_eq!(
        o.song_state("s1"),
        SongState::Loading {
            done: 0,
            total: Some(1000)
        }
    );
    assert_eq!(
        o.snapshot().song("s1"),
        DownloadState::Loading { done: 0, total: 20 }
    );
    assert!(o.directory().is_single("s1"));
    assert!(
        o.directory()
            .collections_of(CollectionKind::Playlist)
            .is_empty()
    );
    assert!(
        o.downloaded().playlists.is_empty(),
        "the songs set is no playlist row"
    );
    o.event(finished(transfer), &r);
    assert_eq!(o.song_state("s1"), SongState::Loaded);
    assert_eq!(o.snapshot().song("s1"), DownloadState::Loaded);
    assert_eq!(o.downloaded().songs, 1);
    assert_eq!(o.snapshot().used_bytes, 1000);
    // The set is the user's own: the smart planner must never evict it.
    assert!(o.directory().manual_ids().contains("s1"));
    assert_eq!(o.directory().smart_use().manual_bytes, 1000);
}

#[test]
fn a_single_song_without_space_is_refused_with_a_notice() {
    let r = Routes::default();
    let mut o = online();
    let out = o.intent(add_song("s1", 1000, Some(1000 + SPACE_PADDING - 1)), &r);
    assert!(has_notice(&out, Notice::NotEnoughSpace), "{out:?}");
    assert!(downloads(&out).is_empty());
    assert_eq!(o.snapshot().song("s1"), DownloadState::NotLoaded);
}

#[test]
fn removing_a_single_song_deletes_its_file_unless_an_album_still_needs_it() {
    let r = Routes::default();
    let mut o = online();
    // s1 on its own, s2 on its own and in album a.
    let t = one_download(&o.intent(add_song("s1", 1000, None), &r));
    o.event(finished(t), &r);
    let t = one_download(&o.intent(add_song("s2", 1000, None), &r));
    o.event(finished(t), &r);
    o.intent(add(album("a"), &["s2"], 2), &r);
    assert_eq!(o.collection_state("album:a"), CollectionState::Loaded);

    let out = o.intent(Intent::RemoveSong { id: "s1".into() }, &r);
    assert!(
        has(
            &out,
            &Command::Delete {
                path: stem_path(&o, "s1", "flac")
            }
        ),
        "{out:?}"
    );
    assert!(has(&out, &Command::Save));
    assert_eq!(o.snapshot().song("s1"), DownloadState::NotLoaded);

    let out = o.intent(Intent::RemoveSong { id: "s2".into() }, &r);
    assert!(
        !out.iter().any(|c| matches!(c, Command::Delete { .. })),
        "the album keeps the file: {out:?}"
    );
    assert!(!o.directory().is_single("s2"));
    assert_eq!(o.snapshot().song("s2"), DownloadState::Loaded);
    assert_eq!(o.snapshot().collection("album:a"), DownloadState::Loaded);
    assert!(has(&out, &Command::Notice(Notice::StillNeeded)), "{out:?}");
    // The empty set is gone; removing again only says why the song stays.
    assert!(o.directory().collection(SONGS_KEY).is_none());
    assert_eq!(
        o.intent(Intent::RemoveSong { id: "s2".into() }, &r),
        [Command::Notice(Notice::StillNeeded)]
    );
}

#[test]
fn removing_a_single_song_that_loads_now_cancels_its_transfer() {
    let r = Routes::default();
    let mut o = online();
    let t = one_download(&o.intent(add_song("s1", 1000, None), &r));
    let out = o.intent(Intent::RemoveSong { id: "s1".into() }, &r);
    assert!(has(&out, &Command::Cancel { transfer: t }), "{out:?}");
    assert_eq!(o.snapshot().song("s1"), DownloadState::NotLoaded);
}

#[test]
fn the_button_state_follows_a_collection_through_every_step() {
    let r = Routes::default();
    let mut o = offline();
    assert_eq!(o.snapshot().collection("album:a"), DownloadState::NotLoaded);
    // Added without a network: waits.
    o.intent(add(album("a"), &["s1", "s2"], 1), &r);
    assert_eq!(o.snapshot().collection("album:a"), DownloadState::Waiting);
    assert_eq!(o.snapshot().song("s1"), DownloadState::Waiting);
    // Wi-Fi: the first song loads, the collection shows tracks done of total.
    let out = o.event(wifi(0.0), &r);
    let t = one_download(&out);
    assert_eq!(
        o.snapshot().collection("album:a"),
        DownloadState::Loading { done: 0, total: 2 }
    );
    o.event(
        Event::Progress {
            transfer: t,
            done: 300,
            total: Some(1000),
        },
        &r,
    );
    assert_eq!(
        o.snapshot().song("s1"),
        DownloadState::Loading { done: 6, total: 20 }
    );
    // The next packet is no news for a screen.
    let before = o.snapshot();
    o.event(
        Event::Progress {
            transfer: t,
            done: 340,
            total: Some(1000),
        },
        &r,
    );
    assert_eq!(o.snapshot(), before);
    assert_eq!(o.snapshot().song("s2"), DownloadState::Waiting);
    let out = o.event(finished(t), &r);
    let t2 = one_download(&out);
    assert_eq!(
        o.snapshot().collection("album:a"),
        DownloadState::Loading { done: 1, total: 2 }
    );
    assert_eq!(o.snapshot().song("s1"), DownloadState::Loaded);
    // The second one fails (the line broke): song and album show it.
    o.event(failed(t2, FailKind::Transient), &r);
    assert_eq!(o.snapshot().song("s2"), DownloadState::Failed);
    assert_eq!(o.snapshot().collection("album:a"), DownloadState::Failed);
    // "Continue" tries again and finishes: loaded.
    let out = o.intent(Intent::Continue, &r);
    let t3 = one_download(&out);
    o.event(finished(t3), &r);
    assert_eq!(o.snapshot().collection("album:a"), DownloadState::Loaded);
    assert_eq!(o.snapshot().used_bytes, 2000);
    // Removed: nothing left.
    o.intent(
        Intent::Remove {
            key: "album:a".into(),
        },
        &r,
    );
    assert_eq!(o.snapshot().collection("album:a"), DownloadState::NotLoaded);
    assert_eq!(o.snapshot().song("s1"), DownloadState::NotLoaded);
    assert_eq!(o.snapshot().used_bytes, 0);
}

#[test]
fn a_file_of_a_loaded_song_shows_loaded_in_the_snapshot_even_when_nobody_lists_it_any_more() {
    // A directory read from storage can hold a file whose collection went (an abort before the
    // orphans were removed): the snapshot still says it lies there.
    let dir = Directory::from_parts(
        vec![StoredFile {
            track: song("s1", 1000),
            path: "s1.flac".into(),
            size: 1000,
            kind: PlayKind::Direct,
            mime: None,
            loaded_at: 1,
        }],
        Vec::new(),
    );
    let o = Offline::new(&account(), dir, false);
    assert_eq!(o.snapshot().song("s1"), DownloadState::Loaded);
    assert_eq!(o.snapshot().used_bytes, 1000);
}

// ---------------------------------------------------------------- the rule, empty files, the space

/// The one download in `commands`: its transfer and whether it may use mobile data.
fn one_rule(commands: &[Command]) -> (TransferId, bool) {
    one_download(commands);
    commands
        .iter()
        .find_map(|c| match c {
            Command::Download {
                transfer,
                allow_cellular,
                ..
            } => Some((*transfer, *allow_cellular)),
            _ => None,
        })
        .expect("a download")
}

#[test]
fn a_running_song_starts_again_under_a_changed_wifi_rule() {
    let mut o = online();
    let routes = Routes::default();
    let (first, mobile) = one_rule(&o.intent(add(album("al1"), &["a"], 1), &routes));
    assert!(mobile);
    // On Wi-Fi both rules allow it, but what runs keeps the rule it was started with.
    let out = o.intent(Intent::SetWifiOnly(true), &routes);
    assert!(has(&out, &Command::Cancel { transfer: first }), "{out:?}");
    let (second, mobile) = one_rule(&out);
    assert!(!mobile, "it would go on over mobile data");
    let out = o.intent(Intent::SetWifiOnly(false), &routes);
    assert!(has(&out, &Command::Cancel { transfer: second }), "{out:?}");
    let (third, mobile) = one_rule(&out);
    assert!(mobile, "it would wait for Wi-Fi for ever");
    o.event(finished(third), &routes);
    assert_eq!(o.song_state("a"), SongState::Loaded);
}

#[test]
fn an_empty_file_is_no_song() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    let empty = Event::Finished {
        transfer: one_download(&out),
        size: 0,
        now: 42,
    };
    let out = o.event(empty, &routes);
    assert!(has_notice(&out, Notice::SongFailed), "{out:?}");
    let path = stem_path(&o, "a", "flac");
    assert!(has(&out, &Command::Delete { path }), "{out:?}");
    assert_eq!(o.song_state("a"), SongState::Failed);
}

#[test]
fn an_empty_file_an_earlier_run_took_for_a_song_is_loaded_again() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a"], 1), &routes);
    o.event(finished(one_download(&out)), &routes);
    let mut file = o.directory().file("a").expect("loaded").clone();
    let name = file.path.clone();
    file.size = 0;
    let mut directory = o.directory().clone();
    directory.record(file);

    let mut o = Offline::new(&account(), directory, false);
    o.scan_request();
    o.event(wifi(0.0), &routes);
    let listed = Event::FolderListed {
        files: vec![DiskFile { name, size: 0 }],
        now: 5,
    };
    let out = o.event(listed, &routes);
    let path = stem_path(&o, "a", "flac");
    assert!(has(&out, &Command::Delete { path }), "{out:?}");
    one_download(&out);
    assert!(matches!(o.song_state("a"), SongState::Loading { .. }));
}

#[test]
fn what_waits_already_counts_for_the_space() {
    let mut o = online();
    let routes = Routes::default();
    let album_of = |id: &str, song_id: &str| Intent::Add {
        reference: album(id),
        tracks: vec![song(song_id, 1_500_000_000)],
        free_space: Some(3_000_000_000),
        now: 1,
    };
    let first = o.intent(album_of("al1", "a"), &routes);
    assert!(!has_notice(&first, Notice::NotEnoughSpace));
    let second = o.intent(album_of("al2", "b"), &routes);
    assert!(has_notice(&second, Notice::NotEnoughSpace), "{second:?}");
    let single = o.intent(add_song("c", 1_500_000_000, Some(3_000_000_000)), &routes);
    assert!(has_notice(&single, Notice::NotEnoughSpace), "{single:?}");
    // The same album again asks for nothing new.
    let again = o.intent(album_of("al1", "a"), &routes);
    assert!(!has_notice(&again, Notice::NotEnoughSpace), "{again:?}");
}

// ---------------------------------------------------------------- a batch in the background

fn many(count: usize) -> Vec<String> {
    (0..count).map(|i| format!("s{i}")).collect()
}

fn add_many(reference: CollectionRef, ids: &[String], now: i64) -> Intent {
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    add(reference, &ids, now)
}

#[test]
fn in_the_background_a_whole_batch_is_handed_out() {
    let mut o = online();
    let routes = Routes::default();
    let ids = many(BACKGROUND_BATCH + 2);
    let first = one_download(&o.intent(add_many(album("al1"), &ids, 1), &routes));
    let rest = downloads(&o.intent(Intent::Background(true), &routes));
    assert_eq!(rest.len(), BACKGROUND_BATCH - 1);
    assert_eq!(rest[0].1, "https://server/s1");
    assert_eq!(
        o.collection_state("album:al1"),
        CollectionState::Loading {
            done: 0,
            total: ids.len()
        }
    );
    // Any of them may be done first; its place is given away at once.
    let next = downloads(&o.event(finished(rest[3].0), &routes));
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].1, format!("https://server/s{BACKGROUND_BATCH}"));
    assert_eq!(o.song_state("s4"), SongState::Loaded);
    // Each report counts for its own song.
    o.event(
        Event::Progress {
            transfer: rest[0].0,
            done: 700,
            total: Some(1000),
        },
        &routes,
    );
    assert_eq!(
        o.song_state("s1"),
        SongState::Loading {
            done: 700,
            total: Some(1000)
        }
    );
    assert_eq!(o.song_of(first), Some("s0"));
}

#[test]
fn back_in_the_front_the_batch_goes_on_and_nothing_joins_it() {
    let mut o = online();
    let routes = Routes::default();
    let first = one_download(&o.intent(add(album("al1"), &["a", "b", "c"], 1), &routes));
    let rest = downloads(&o.intent(Intent::Background(true), &routes));
    assert_eq!(rest.len(), 2);
    assert!(o.intent(Intent::Background(false), &routes).is_empty());
    let out = o.intent(add(album("al2"), &["d", "e"], 2), &routes);
    assert!(downloads(&out).is_empty());
    assert!(downloads(&o.event(finished(first), &routes)).is_empty());
    assert!(downloads(&o.event(finished(rest[0].0), &routes)).is_empty());
    // The last one is done: one at a time again.
    one_download(&o.event(finished(rest[1].0), &routes));
}

#[test]
fn a_batch_of_smart_songs_does_not_hold_up_a_wish_of_the_user() {
    let mut o = online();
    let routes = Routes::default();
    o.intent(
        add(
            crate::offline::directory::smart_reference(),
            &["a", "b", "c"],
            1,
        ),
        &routes,
    );
    o.intent(Intent::Background(true), &routes);
    o.intent(Intent::Background(false), &routes);
    let out = downloads(&o.intent(add(album("al1"), &["x", "y"], 2), &routes));
    assert_eq!(out.len(), 1, "one of the user's songs at a time");
    assert_eq!(out[0].1, "https://server/x");
}

#[test]
fn a_server_that_goes_away_fails_the_batch_with_one_word() {
    let mut o = online();
    let routes = Routes::default();
    let first = one_download(&o.intent(add(album("al1"), &["a", "b", "c", "d"], 1), &routes));
    let rest = downloads(&o.intent(Intent::Background(true), &routes));
    let out = o.event(failed(first, FailKind::Transient), &routes);
    assert!(has_notice(&out, Notice::SongFailed));
    assert!(downloads(&out).is_empty(), "nothing new is asked for");
    let out = o.event(failed(rest[0].0, FailKind::Transient), &routes);
    assert!(!has_notice(&out, Notice::SongFailed));
    // What did get through counts.
    o.event(finished(rest[1].0), &routes);
    assert_eq!(o.song_state("c"), SongState::Loaded);
    // The next trigger brings back the two that failed, next to the one that still runs.
    let again = downloads(&o.intent(Intent::Retry, &routes));
    assert_eq!(again.len(), 2);
    assert_eq!(o.song_of(rest[2].0), Some("d"));
}

#[test]
fn a_change_of_the_line_leaves_the_system_what_it_was_given() {
    // Only over Wi-Fi, the phone locked: out of the house and home again.
    let mut o = Offline::new(&account(), Directory::new(), true);
    let routes = Routes::default();
    o.event(wifi(0.0), &routes);
    let first = downloads(&o.intent(add(album("al1"), &["a", "b", "c"], 1), &routes));
    let rest = downloads(&o.intent(Intent::Background(true), &routes));
    for (connection, at) in [
        (Connection::Cellular, 10.0),
        (Connection::None, 20.0),
        (Connection::Wifi, 30.0),
    ] {
        let mut out = o.event(net(connection, at), &routes);
        out.extend(o.event(Event::Tick { now: at + 5.0 }, &routes));
        assert!(downloads(&out).is_empty(), "{connection:?}: {out:?}");
        assert!(
            !out.iter().any(|c| matches!(c, Command::Cancel { .. })),
            "{connection:?}: {out:?}"
        );
        let waits = o.song_state("b") == SongState::WaitingForWifi;
        assert_eq!(waits, connection != Connection::Wifi, "{connection:?}");
    }
    for (transfer, ..) in first.iter().chain(&rest) {
        o.event(finished(*transfer), &routes);
    }
    assert_eq!(o.collection_state("album:al1"), CollectionState::Loaded);
}

#[test]
fn nothing_new_begins_in_the_background_over_a_line_that_is_not_allowed() {
    let mut o = Offline::new(&account(), Directory::new(), true);
    let routes = Routes::default();
    o.event(wifi(0.0), &routes);
    let ids = many(BACKGROUND_BATCH + 2);
    let first = one_download(&o.intent(add_many(album("al1"), &ids, 1), &routes));
    o.intent(Intent::Background(true), &routes);
    o.event(net(Connection::Cellular, 10.0), &routes);
    o.event(Event::Tick { now: 15.0 }, &routes);
    assert!(downloads(&o.event(finished(first), &routes)).is_empty());
    // The rule itself still stops what was started under the other one.
    let out = o.intent(Intent::SetWifiOnly(false), &routes);
    let stopped = out
        .iter()
        .filter(|c| matches!(c, Command::Cancel { .. }))
        .count();
    assert_eq!(stopped, BACKGROUND_BATCH - 1);
    assert_eq!(downloads(&out).len(), BACKGROUND_BATCH);
}

#[test]
fn one_song_that_fails_in_the_background_does_not_end_the_run() {
    let mut o = online();
    let routes = Routes::default();
    let ids = many(BACKGROUND_BATCH + 4);
    let first = one_download(&o.intent(add_many(album("al1"), &ids, 1), &routes));
    let rest = downloads(&o.intent(Intent::Background(true), &routes));
    let out = o.event(failed(first, FailKind::Transient), &routes);
    assert_eq!(downloads(&out).len(), 1, "its place is given away");
    // Between two songs that get through a failure counts anew.
    for pair in rest[..4].chunks(2) {
        o.event(finished(pair[0].0), &routes);
        o.event(failed(pair[1].0, FailKind::Transient), &routes);
    }
    // Nothing is left to hand out; back in the front the ones that failed get their turn.
    for (transfer, ..) in &rest[4..] {
        o.event(finished(*transfer), &routes);
    }
    while let Some(transfer) = o.running_transfer() {
        o.event(finished(transfer), &routes);
    }
    assert_eq!(o.song_state("s0"), SongState::Failed);
    let mut next = downloads(&o.intent(Intent::Background(false), &routes));
    let mut again = 0;
    while let Some((transfer, ..)) = next.first() {
        again += 1;
        next = downloads(&o.event(finished(*transfer), &routes));
    }
    assert_eq!(again, 3);
    assert_eq!(o.collection_state("album:al1"), CollectionState::Loaded);
}

#[test]
fn a_batch_stops_asking_after_some_failures_in_a_row_and_goes_on_with_one_that_gets_through() {
    let mut o = online();
    let routes = Routes::default();
    let ids = many(BACKGROUND_BATCH + 10);
    o.intent(add_many(album("al1"), &ids, 1), &routes);
    let rest = downloads(&o.intent(Intent::Background(true), &routes));
    let mut said = 0;
    for (i, (transfer, ..)) in rest[..6].iter().enumerate() {
        let out = o.event(failed(*transfer, FailKind::Transient), &routes);
        said += usize::from(has_notice(&out, Notice::SongFailed));
        let asks = i + 1 < FAILURES_IN_A_ROW as usize;
        assert_eq!(downloads(&out).len(), usize::from(asks), "failure {i}");
    }
    assert_eq!(said, 1);
    // The server is back, and only the system's own report says so: the free places fill up.
    let out = o.event(finished(rest[6].0), &routes);
    assert_eq!(downloads(&out).len(), 5);
}

#[test]
fn locking_the_phone_tries_again_what_an_error_stopped() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add(album("al1"), &["a", "b", "c"], 1), &routes);
    o.event(failed(one_download(&out), FailKind::Transient), &routes);
    assert_eq!(o.loading(), None);
    let batch = downloads(&o.intent(Intent::Background(true), &routes));
    assert_eq!(batch.len(), 3);
    assert_eq!(batch[2].1, "https://server/a", "the one that failed last");
}

#[test]
fn a_host_whose_system_loads_gets_the_wishes_of_the_user_ahead() {
    let mut o = online();
    let routes = Routes::default();
    o.intent(Intent::HandAhead(true), &routes);
    let smart = crate::offline::directory::smart_reference();
    let out = downloads(&o.intent(add(smart, &["x", "y"], 1), &routes));
    assert_eq!(out.len(), 1, "smart songs one at a time");
    let ids = many(BACKGROUND_BATCH + 2);
    let own = downloads(&o.intent(add_many(album("al1"), &ids, 2), &routes));
    assert_eq!(
        own.len(),
        BACKGROUND_BATCH - 1,
        "in order, next to the smart one"
    );
    assert_eq!(own[0].1, "https://server/s0");
    // Locking changes nothing that runs.
    assert!(o.intent(Intent::Background(true), &routes).is_empty());
    // Taking the album away stops all of it.
    let out = o.intent(
        Intent::Remove {
            key: "album:al1".to_owned(),
        },
        &routes,
    );
    let stopped = out
        .iter()
        .filter(|c| matches!(c, Command::Cancel { .. }))
        .count();
    assert_eq!(stopped, own.len());
}

#[test]
fn removing_an_album_stops_only_its_songs_of_the_batch() {
    let mut o = online();
    let routes = Routes::default();
    let a = one_download(&o.intent(add(album("al1"), &["a", "b"], 1), &routes));
    o.intent(add(album("al2"), &["c"], 2), &routes);
    let rest = downloads(&o.intent(Intent::Background(true), &routes));
    let out = o.intent(
        Intent::Remove {
            key: "album:al1".to_owned(),
        },
        &routes,
    );
    assert!(has(&out, &Command::Cancel { transfer: a }));
    assert!(has(
        &out,
        &Command::Cancel {
            transfer: rest[0].0
        }
    ));
    assert!(!has(
        &out,
        &Command::Cancel {
            transfer: rest[1].0
        }
    ));
    // Off the Wi-Fi with mobile data forbidden everything stops.
    let out = o.intent(Intent::Stop, &routes);
    assert!(has(
        &out,
        &Command::Cancel {
            transfer: rest[1].0
        }
    ));
}

#[test]
fn after_a_restart_the_transfers_the_system_still_runs_go_on() {
    let routes = Routes::default();
    let mut old = online();
    let first = downloads(&old.intent(add(album("al1"), &["a", "b", "c"], 1), &routes));
    let rest = downloads(&old.intent(Intent::Background(true), &routes));
    // The app is gone; `a` landed meanwhile, `b` still loads, `c` was lost, one nobody wants runs.
    let mut o = Offline::new(&account(), old.directory().clone(), false);
    o.scan_request();
    o.event(wifi(0.0), &routes);
    let stray = (77, format!("{}/x-0000000000000000.flac", o.folder()));
    o.event(
        Event::TransfersAlive(vec![
            (first[0].0, first[0].2.clone()),
            (rest[0].0, rest[0].2.clone()),
            stray,
        ]),
        &routes,
    );
    let out = o.event(
        Event::FolderListed {
            files: vec![DiskFile {
                name: first[0].2.rsplit('/').next().expect("name").to_owned(),
                size: 1000,
            }],
            now: 2,
        },
        &routes,
    );
    assert_eq!(o.song_state("a"), SongState::Loaded);
    assert!(has(&out, &Command::Cancel { transfer: 77 }));
    assert!(has(
        &out,
        &Command::Cancel {
            transfer: first[0].0
        }
    ));
    assert!(!has(
        &out,
        &Command::Cancel {
            transfer: rest[0].0
        }
    ));
    assert_eq!(o.song_of(rest[0].0), Some("b"), "taken over");
    assert!(downloads(&out).is_empty(), "one at a time in the front");
    let next = downloads(&o.event(finished(rest[0].0), &routes));
    assert_eq!(o.song_state("b"), SongState::Loaded);
    assert_eq!(next[0].1, "https://server/c");
}

#[test]
fn a_left_over_transfer_that_ends_before_the_listing_is_not_waited_for() {
    let routes = Routes::default();
    let mut old = online();
    let first = downloads(&old.intent(add(album("al1"), &["a"], 1), &routes));
    let mut o = Offline::new(&account(), old.directory().clone(), false);
    o.scan_request();
    o.event(wifi(0.0), &routes);
    o.event(
        Event::TransfersAlive(vec![(first[0].0, first[0].2.clone())]),
        &routes,
    );
    o.event(failed(first[0].0, FailKind::Transient), &routes);
    let out = o.event(
        Event::FolderListed {
            files: Vec::new(),
            now: 2,
        },
        &routes,
    );
    assert_ne!(one_download(&out), first[0].0, "asked for anew");
}

#[test]
fn a_running_cover_starts_again_under_a_changed_wifi_rule() {
    let r = CoverRoutes::default();
    let mut o = online();
    let start = o.intent(add_tracks(album("al"), vec![album_song("a", "al")], 0), &r);
    let after = finish_song(&mut o, &r, &start);
    let rule = |commands: &[Command]| {
        let found = commands.iter().find_map(|c| match c {
            Command::DownloadCover {
                transfer,
                allow_cellular,
                ..
            } => Some((*transfer, *allow_cellular)),
            _ => None,
        });
        found.unwrap_or_else(|| panic!("a cover in {commands:?}"))
    };
    let (first, mobile) = rule(&after);
    assert!(mobile);
    let out = o.intent(Intent::SetWifiOnly(true), &r);
    assert!(has(&out, &Command::Cancel { transfer: first }), "{out:?}");
    let (second, mobile) = rule(&out);
    assert!(!mobile, "it would go on over mobile data");
    o.event(finished(second), &r);
    assert_eq!(o.cover_path("al"), Some(cover_path_of(&o, "al")));
}

const FREE: Option<u64> = Some(3_000_000_000);

/// A collection with one song of 1.5 GB: one fits into [`FREE`], two do not.
fn add_big(reference: CollectionRef, id: &str) -> Intent {
    Intent::Add {
        reference,
        tracks: vec![song(id, 1_500_000_000)],
        free_space: FREE,
        now: 1,
    }
}

#[test]
fn an_update_counts_what_waits_already_for_the_space() {
    let routes = Routes::default();
    let with_the_playlist = || {
        let mut o = online();
        let out = o.intent(add(playlist("p"), &["x"], 1), &routes);
        o.event(finished(one_download(&out)), &routes);
        o
    };
    let grown = || Intent::Update {
        reference: playlist("p"),
        tracks: vec![song("x", 1000), song("b", 1_500_000_000)],
        free_space: FREE,
        now: 9,
    };
    let out = with_the_playlist().intent(grown(), &routes);
    assert!(!has_notice(&out, Notice::NotEnoughSpace), "{out:?}");

    let mut o = with_the_playlist();
    o.intent(add_big(album("al1"), "a"), &routes);
    let out = o.intent(grown(), &routes);
    assert!(has_notice(&out, Notice::NotEnoughSpace), "{out:?}");
    let kept = o.directory().collection("playlist:p").expect("stays");
    assert_eq!(kept.tracks.len(), 1, "the song without room stays out");
}

#[test]
fn smart_songs_that_wait_take_no_space_from_the_users_own() {
    let mut o = online();
    let routes = Routes::default();
    let smart = SmartCommand::Apply(vec![song("s", 2_900_000_000)]);
    o.intent(apply_intent(&smart, 1).expect("an intent"), &routes);
    assert_eq!(o.loading(), Some("s"));
    let out = o.intent(add_big(album("al1"), "a"), &routes);
    assert!(!has_notice(&out, Notice::NotEnoughSpace), "{out:?}");
    assert!(o.directory().collection("album:al1").is_some());
}

#[test]
fn a_song_that_failed_for_good_takes_no_space() {
    let mut o = online();
    let routes = Routes::default();
    let out = o.intent(add_big(album("al1"), "a"), &routes);
    o.event(failed(one_download(&out), FailKind::Permanent), &routes);
    let out = o.intent(add_big(album("al2"), "b"), &routes);
    assert!(!has_notice(&out, Notice::NotEnoughSpace), "{out:?}");
    assert!(o.directory().collection("album:al2").is_some());
}
