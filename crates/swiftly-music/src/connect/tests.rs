//! The old Connect tests with the same values (`ConnectTests`, `ConnectAblaufTests`), tests of the
//! machines on top, and a property test over random poll / command / socket sequences.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::float_cmp)]

use proptest::prelude::*;
use serde_json::{Value, json};
use swiftly_jellyfin::MusicSession;
use swiftly_queue::item::QueueItem;
use swiftly_queue::player::Intent;
use swiftly_queue::queue::Repeat;

use super::action::RemoteAction;
use super::channel::{self, Channel};
use super::controller::{
    Command, Connect, Event, Hint, Inbox, LocalView, Purpose, SendKind, State,
};
use super::device_name::readable;
use super::devices::{
    HandoverKind, PAUSE_TIMEOUT, SWIFTLY_PROGRAMS, active_there, choose, handover_kind,
    index_after_gap, runs_elsewhere, window,
};
use super::order::{ChannelMessage, Order, Placement};
use super::session::{DeviceKind, Session, Song};
use super::view::{AFTER_COMMAND_LAG, Change, HANDOVER_GRACE, PRIORITY, RemoteView, Sequence};

const T0: f64 = 1_000_000.0;

fn parse(text: &str) -> Option<ChannelMessage> {
    ChannelMessage::parse(text)
}

fn order(text: &str) -> Order {
    match parse(text) {
        Some(ChannelMessage::Order(o)) => o,
        other => panic!("no order: {other:?}"),
    }
}

// ---- reading the socket ------------------------------------------------------------------------

#[test]
fn play_ids_start_position_kind() {
    let text = r#"{"MessageType":"Play","Data":{"ItemIds":["a","b","c"],"StartIndex":1,"StartPositionTicks":300000000,"PlayCommand":"PlayNow","ControllingUserId":"u1"}}"#;
    assert_eq!(
        order(text),
        Order::Play {
            ids: vec!["a".into(), "b".into(), "c".into()],
            at: 1,
            position: Some(30.0),
            how: Placement::Now
        }
    );
}

#[test]
fn play_kinds_and_the_command_as_a_number() {
    fn how(command: &str) -> Option<Placement> {
        let t = format!(
            r#"{{"MessageType":"Play","Data":{{"ItemIds":["a"],"PlayCommand":{command}}}}}"#
        );
        match parse(&t) {
            Some(ChannelMessage::Order(Order::Play { how, .. })) => Some(how),
            _ => None,
        }
    }
    assert_eq!(how(r#""PlayNext""#), Some(Placement::Next));
    assert_eq!(how(r#""PlayLast""#), Some(Placement::Last));
    assert_eq!(how(r#""PlayShuffle""#), Some(Placement::Shuffled));
    assert_eq!(how(r#""PlayInstantMix""#), Some(Placement::Mix));
    assert_eq!(how("2"), Some(Placement::Last));
    assert_eq!(how("4"), Some(Placement::Shuffled));
}

#[test]
fn play_without_ids_is_no_order_and_a_start_outside_is_clamped() {
    assert_eq!(
        parse(r#"{"MessageType":"Play","Data":{"ItemIds":[]}}"#),
        Some(ChannelMessage::Other("Play".into()))
    );
    let t = r#"{"MessageType":"Play","Data":{"ItemIds":["a","b"],"StartIndex":9}}"#;
    assert_eq!(
        order(t),
        Order::Play {
            ids: vec!["a".into(), "b".into()],
            at: 1,
            position: None,
            how: Placement::Now
        }
    );
}

#[test]
fn playstate_every_command_seek_in_seconds() {
    fn state(command: &str, extra: &str) -> Option<ChannelMessage> {
        parse(&format!(
            r#"{{"MessageType":"Playstate","Data":{{"Command":"{command}"{extra}}}}}"#
        ))
    }
    let o = |c: &str| state(c, "").unwrap();
    assert_eq!(o("Pause"), ChannelMessage::Order(Order::Pause));
    assert_eq!(o("Unpause"), ChannelMessage::Order(Order::Proceed));
    assert_eq!(o("PlayPause"), ChannelMessage::Order(Order::Toggle));
    assert_eq!(o("Stop"), ChannelMessage::Order(Order::Stop));
    assert_eq!(o("NextTrack"), ChannelMessage::Order(Order::Next));
    assert_eq!(o("PreviousTrack"), ChannelMessage::Order(Order::Previous));
    assert_eq!(o("FastForward"), ChannelMessage::Order(Order::Forward));
    assert_eq!(o("Rewind"), ChannelMessage::Order(Order::Back));
    assert_eq!(
        state("Seek", r#","SeekPositionTicks":1250000000"#),
        Some(ChannelMessage::Order(Order::Seek(125.0)))
    );
    assert_eq!(o("Seek"), ChannelMessage::Other("Playstate".into()));
    assert_eq!(o("Tanzen"), ChannelMessage::Other("Playstate".into()));
    // Ticks as text, and a negative target never goes below zero.
    assert_eq!(
        state("Seek", r#","SeekPositionTicks":"-5""#),
        Some(ChannelMessage::Order(Order::Seek(0.0)))
    );
}

#[test]
fn general_command_volume_as_text_repeat_shuffle_mute() {
    fn general(name: &str, args: &str) -> ChannelMessage {
        parse(&format!(
            r#"{{"MessageType":"GeneralCommand","Data":{{"Name":"{name}","Arguments":{args}}}}}"#
        ))
        .unwrap()
    }
    let o = |x| ChannelMessage::Order(x);
    assert_eq!(
        general("SetVolume", r#"{"Volume":"40"}"#),
        o(Order::Volume(40))
    );
    assert_eq!(
        general("SetVolume", r#"{"Volume":"140"}"#),
        o(Order::Volume(100))
    );
    assert_eq!(
        general("SetVolume", r#"{"Volume":-3}"#),
        o(Order::Volume(0))
    );
    assert_eq!(
        general("SetRepeatMode", r#"{"RepeatMode":"RepeatOne"}"#),
        o(Order::Repeat(Repeat::One))
    );
    assert_eq!(
        general("SetRepeatMode", r#"{"RepeatMode":"RepeatNone"}"#),
        o(Order::Repeat(Repeat::Off))
    );
    assert_eq!(
        general("SetShuffleQueue", r#"{"ShuffleMode":"Shuffle"}"#),
        o(Order::Shuffle(true))
    );
    assert_eq!(
        general("SetShuffleQueue", r#"{"ShuffleMode":"Sorted"}"#),
        o(Order::Shuffle(false))
    );
    assert_eq!(general("ToggleMute", "{}"), o(Order::Mute(None)));
    assert_eq!(general("Mute", "{}"), o(Order::Mute(Some(true))));
    assert_eq!(
        general("DisplayMessage", "{}"),
        ChannelMessage::Other("GeneralCommand".into())
    );
}

#[test]
fn keep_alive_request_foreign_and_nonsense() {
    assert_eq!(
        parse(r#"{"MessageType":"ForceKeepAlive","Data":60}"#),
        Some(ChannelMessage::KeepAliveRequested)
    );
    assert_eq!(
        parse(r#"{"MessageType":"UserDataChanged","Data":{}}"#),
        Some(ChannelMessage::Other("UserDataChanged".into()))
    );
    assert_eq!(parse("kein json"), None);
}

// ---- the socket's life -------------------------------------------------------------------------

#[test]
fn wait_after_losses_2_4_8_16_then_30() {
    let waits: Vec<f64> = (1..=7).map(channel::reconnect_wait).collect();
    assert_eq!(waits, vec![2.0, 4.0, 8.0, 16.0, 30.0, 30.0, 30.0]);
}

#[test]
fn the_channel_keeps_alive_every_30_s_answers_the_server_and_backs_off() {
    let mut c = Channel::new();
    assert_eq!(
        c.handle(channel::Event::Start, 0.0),
        vec![channel::Command::Open]
    );
    assert_eq!(c.handle(channel::Event::Start, 1.0), vec![]);
    assert_eq!(c.next_deadline(), Some(30.0));
    assert_eq!(c.handle(channel::Event::Tick, 29.9), vec![]);
    assert_eq!(
        c.handle(channel::Event::Tick, 30.0),
        vec![channel::Command::Send(channel::KEEP_ALIVE)]
    );
    assert_eq!(c.next_deadline(), Some(60.0));
    // The server asks for one at once.
    let out = c.handle(
        channel::Event::Message(r#"{"MessageType":"ForceKeepAlive","Data":60}"#.into()),
        31.0,
    );
    assert_eq!(out, vec![channel::Command::Send(channel::KEEP_ALIVE)]);
    // A command is handed on.
    let out = c.handle(
        channel::Event::Message(r#"{"MessageType":"Playstate","Data":{"Command":"Pause"}}"#.into()),
        32.0,
    );
    assert_eq!(out, vec![channel::Command::Deliver(Order::Pause)]);
    // Lost after a message: 2 s.
    assert_eq!(
        c.handle(channel::Event::Lost, 40.0),
        vec![channel::Command::Close]
    );
    assert_eq!(c.next_deadline(), Some(42.0));
    assert_eq!(c.handle(channel::Event::Tick, 41.9), vec![]);
    assert_eq!(
        c.handle(channel::Event::Tick, 42.0),
        vec![channel::Command::Open]
    );
    // Lost again without a message in between: 4 s, then 8 s.
    c.handle(channel::Event::Lost, 43.0);
    assert_eq!(c.next_deadline(), Some(47.0));
    assert_eq!(
        c.handle(channel::Event::Tick, 47.0),
        vec![channel::Command::Open]
    );
    c.handle(channel::Event::Lost, 48.0);
    assert_eq!(c.next_deadline(), Some(56.0));
    // A message ends the count: the next loss waits 2 s again.
    c.handle(channel::Event::Tick, 56.0);
    c.handle(
        channel::Event::Message(r#"{"MessageType":"UserDataChanged"}"#.into()),
        57.0,
    );
    c.handle(channel::Event::Lost, 58.0);
    assert_eq!(c.next_deadline(), Some(60.0));
}

#[test]
fn stopping_ends_every_timer_and_an_old_line_that_breaks_later_counts_for_nothing() {
    let mut c = Channel::new();
    c.handle(channel::Event::Start, 0.0);
    assert_eq!(
        c.handle(channel::Event::Stop, 5.0),
        vec![channel::Command::Close]
    );
    assert!(!c.wanted());
    assert_eq!(c.next_deadline(), None);
    assert_eq!(c.handle(channel::Event::Lost, 6.0), vec![]);
    assert_eq!(c.handle(channel::Event::Tick, 100.0), vec![]);
    assert_eq!(c.handle(channel::Event::Message("{}".into()), 7.0), vec![]);
    // Wanted again while waiting for a retry: knock at once.
    c.handle(channel::Event::Start, 10.0);
    c.handle(channel::Event::Lost, 11.0);
    assert_eq!(
        c.handle(channel::Event::Start, 11.5),
        vec![channel::Command::Open]
    );
    // A loss while already waiting is an old line.
    c.handle(channel::Event::Lost, 12.0);
    assert_eq!(c.handle(channel::Event::Lost, 12.5), vec![]);
}

// ---- commands to other devices -----------------------------------------------------------------

fn path(a: &RemoteAction) -> String {
    a.request("s").path
}

#[test]
fn playback_commands_go_to_playing_command() {
    assert_eq!(path(&RemoteAction::Pause), "Sessions/s/Playing/Pause");
    assert_eq!(path(&RemoteAction::Proceed), "Sessions/s/Playing/Unpause");
    assert_eq!(path(&RemoteAction::Toggle), "Sessions/s/Playing/PlayPause");
    assert_eq!(path(&RemoteAction::Next), "Sessions/s/Playing/NextTrack");
    assert_eq!(
        path(&RemoteAction::Previous),
        "Sessions/s/Playing/PreviousTrack"
    );
    assert_eq!(path(&RemoteAction::Stop), "Sessions/s/Playing/Stop");
    let seek = RemoteAction::Seek(61.5).request("s");
    assert_eq!(seek.path, "Sessions/s/Playing/Seek");
    assert_eq!(
        seek.query,
        vec![("seekPositionTicks".to_owned(), "615000000".to_owned())]
    );
}

#[test]
fn repeat_and_shuffle_are_a_general_command_in_the_body() {
    let a = RemoteAction::Repeat(Repeat::All).request("s");
    assert_eq!(a.path, "Sessions/s/Command");
    let body = a.body.unwrap();
    assert_eq!(body["Name"], "SetRepeatMode");
    assert_eq!(body["Arguments"]["RepeatMode"], "RepeatAll");
    let m = RemoteAction::Shuffle(false).request("s").body.unwrap();
    assert_eq!(m["Arguments"]["ShuffleMode"], "Sorted");
}

fn ids(n: usize) -> Vec<String> {
    (0..n).map(|i| i.to_string()).collect()
}

#[test]
fn handing_over_queue_start_and_position_in_the_address() {
    let play = RemoteAction::Play {
        ids: vec!["a".into(), "b".into(), "c".into()],
        at: 2,
        position: 12.0,
    };
    let a = play.request("s");
    assert_eq!(a.path, "Sessions/s/Playing");
    assert_eq!(
        a.query,
        vec![
            ("playCommand".to_owned(), "PlayNow".to_owned()),
            ("itemIds".to_owned(), "a,b,c".to_owned()),
            ("startIndex".to_owned(), "2".to_owned()),
            ("startPositionTicks".to_owned(), "120000000".to_owned()),
        ]
    );
    let none = RemoteAction::Play {
        ids: vec!["a".into()],
        at: 0,
        position: 0.0,
    }
    .request("s");
    assert!(none.query.iter().all(|(k, _)| k != "startPositionTicks"));
    assert_eq!(
        RemoteAction::PlayNext(vec!["x".into()]).request("s").query[0].1,
        "PlayNext"
    );
    assert_eq!(
        RemoteAction::PlayLast(vec!["x".into()]).request("s").query[0].1,
        "PlayLast"
    );
    // A long list goes out in its window of 200, around the running song.
    let long = RemoteAction::Play {
        ids: ids(500),
        at: 250,
        position: 0.0,
    }
    .request("s");
    let sent: Vec<&str> = long.query[1].1.split(',').collect();
    assert_eq!(sent.len(), 200);
    assert_eq!(sent[20], "250");
    assert_eq!(long.query[2].1, "20");
}

#[test]
fn window_short_queues_whole_long_ones_around_the_running_song() {
    let short: Vec<String> = vec!["a".into(), "b".into(), "c".into()];
    assert_eq!(window(&short, 1, 200).0, short);
    assert_eq!(window(&short, 7, 200).1, 2);
    assert!(window(&[], 0, 200).0.is_empty());
    let long = ids(500);
    let mid = window(&long, 250, 200);
    assert_eq!(mid.0.len(), 200);
    assert_eq!(mid.0[mid.1], "250");
    assert_eq!(mid.1, 20); // 20 songs of lookback
    let end = window(&long, 490, 200);
    assert_eq!(end.0.last().unwrap(), "499");
    assert_eq!(end.0[end.1], "490");
    let start = window(&long, 3, 200);
    assert_eq!(start.0[0], "0");
    assert_eq!(start.1, 3);
}

#[test]
fn hand_over_or_control() {
    assert_eq!(handover_kind(true, true, true), HandoverKind::Handover);
    assert_eq!(handover_kind(false, true, true), HandoverKind::Control);
    assert_eq!(handover_kind(false, true, false), HandoverKind::Handover);
    assert_eq!(handover_kind(false, false, false), HandoverKind::Control);
}

#[test]
fn a_missing_song_moves_the_start_on() {
    let all: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
    let found: Vec<String> = ["a", "c", "d"].map(String::from).to_vec();
    assert_eq!(index_after_gap(2, &all, &found), 1); // c
    assert_eq!(index_after_gap(1, &all, &found), 1); // b missing -> c
    assert_eq!(index_after_gap(3, &all, &found), 2);
    assert_eq!(index_after_gap(0, &all, &[]), 0);
}

// ---- devices -----------------------------------------------------------------------------------

fn fixture_sessions(polled_at: f64) -> Vec<Session> {
    let raw: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/jf_sessions.json")).unwrap();
    MusicSession::list_from_value(&raw)
        .iter()
        .map(|s| Session::from_jellyfin(s, polled_at))
        .collect()
}

#[test]
fn reading_a_session_song_state_queue_switches() {
    let all = fixture_sessions(0.0);
    assert_eq!(all.len(), 5); // the entry without a text id falls out
    let web = all.iter().find(|s| s.id == "s-web").unwrap();
    assert_eq!(web.song.as_ref().map(|s| s.id.as_str()), Some("l2"));
    assert_eq!(web.position, 73.5);
    assert!(web.playing());
    assert_eq!(web.repeat, Repeat::All);
    assert!(web.shuffled);
    assert_eq!(web.volume, Some(80));
    assert_eq!(web.queue, vec!["l1", "l2", "l3"]);
    assert_eq!(web.index(), Some(1));
    assert!(web.commands.iter().any(|c| c == "Play"));
    assert!(web.last_check_in.is_some());
    let tv = all.iter().find(|s| s.id == "s-tv").unwrap();
    assert!(tv.song.is_none());
    assert!(tv.plays_other);
    assert_eq!(tv.kind(), DeviceKind::Tv);
}

#[test]
fn device_list_not_us_not_foreign_accounts_only_what_takes_commands_playing_first() {
    let all = fixture_sessions(0.0);
    let list = choose(&all, "ich", "u1", None);
    assert_eq!(
        list.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        vec!["s-web", "s-tv"]
    );
    // Only Swiftly programs are offered in the sheet: none of the fixture is "Swiftly Music" but
    // the own session, and that is excluded.
    assert!(choose(&all, "ich", "u1", Some(&SWIFTLY_PROGRAMS)).is_empty());
}

#[test]
fn plays_elsewhere_the_own_device_that_plays_and_reported() {
    let now = swiftly_model::parse_timestamp("2026-09-24T10:00:30Z").unwrap();
    let all = fixture_sessions(now);
    let hit = runs_elsewhere(&all, "ich", "u1", None, now);
    assert_eq!(hit.map(|s| s.id), Some("s-web".to_owned()));
    assert!(runs_elsewhere(&all, "ich", "u1", None, now + 600.0).is_none());
    // From the device itself nothing plays elsewhere.
    assert!(runs_elsewhere(&all, "web-1", "u1", None, now).is_none());
}

#[test]
fn device_names_bent_utf8_and_percent_signs_read_back() {
    assert_eq!(
        readable("Paul\u{E2}\u{80}\u{99}s MacBook"),
        "Paul\u{2019}s MacBook"
    );
    assert_eq!(readable("Paulâ€™s MacBook"), "Paul\u{2019}s MacBook");
    assert_eq!(
        readable("Paul%E2%80%99s%20MacBook"),
        "Paul\u{2019}s MacBook"
    );
    assert_eq!(readable("Paul%27s MacBook"), "Paul's MacBook");
    assert_eq!(readable("Paul's MacBook"), "Paul's MacBook");
    // Literal percent signs stay: a name with a space and a "%20" next to it is not encoded, and
    // broken UTF-8 neither.
    assert_eq!(readable("R%20D Lab"), "R%20D Lab");
    assert_eq!(readable("Wohnzimmer%20TV"), "Wohnzimmer TV");
    assert_eq!(readable("100%FF Ton"), "100%FF Ton");
    assert_eq!(readable("Paul\u{2019}s MacBook"), "Paul\u{2019}s MacBook");
    assert_eq!(readable("Café Küche"), "Café Küche");
    assert_eq!(readable("100% Wohnzimmer"), "100% Wohnzimmer");
    assert_eq!(readable(""), "");
}

#[test]
fn a_device_name_from_sessions_goes_through_the_repair() {
    let raw = json!([{"Id":"s1","UserId":"u1","DeviceId":"d1","DeviceName":"Paul\u{e2}\u{80}\u{99}s MacBook",
        "Client":"Jellyfin Media Player","SupportsRemoteControl":true,"PlayableMediaTypes":["Audio"]}]);
    let s = Session::from_jellyfin(&MusicSession::list_from_value(&raw)[0], 0.0);
    assert_eq!(s.device_name, "Paul\u{2019}s MacBook");
}

// ---- the view of another device ----------------------------------------------------------------

fn web_at(position: f64, paused: bool, song: &str, check_in: Option<f64>, entry: &str) -> Session {
    let mut s = Session::new("s-web", "Firefox");
    s.user_id = Some("u1".into());
    s.device_id = Some("web-1".into());
    s.program = Some("Jellyfin Web".into());
    s.song = Some(Song::new(song, song).with_duration(200.0));
    s.paused = paused;
    s.position = position;
    s.queue = vec!["l1".into(), "l2".into(), "l3".into()];
    s.entries = vec![
        "playlistItem0".into(),
        "playlistItem1".into(),
        "playlistItem2".into(),
    ];
    s.entry_id = Some(entry.into());
    s.last_check_in = check_in;
    s
}

fn web() -> Session {
    web_at(73.5, false, "l2", None, "playlistItem1")
}

#[test]
fn the_position_counts_as_of_the_poll_runs_on_from_there_never_past_the_end() {
    // The server counted the two seconds since the report already; only the fraction is missing.
    let v = RemoteView::new(
        &web_at(73.5, false, "l2", Some(T0 - 2.4), "playlistItem1"),
        T0,
    );
    assert!((v.position(T0) - 73.9).abs() < 0.001);
    assert!((v.position(T0 + 10.0) - 83.9).abs() < 0.001);
    assert!(v.position(T0 + 59.0) <= 200.0);
    let halt = RemoteView::new(
        &web_at(73.5, true, "l2", Some(T0 - 5.0), "playlistItem1"),
        T0,
    );
    assert_eq!(halt.position(T0 + 30.0), 73.5);
}

#[test]
fn plays_only_with_a_song_not_paused() {
    assert!(RemoteView::new(&web(), T0).plays());
    assert!(!RemoteView::new(&web_at(73.5, true, "l2", None, "playlistItem1"), T0).plays());
}

#[test]
fn without_a_report_time_the_same_position_says_nothing_new_and_the_calculation_runs_on() {
    let mut v = RemoteView::new(&web(), T0);
    assert_eq!(v.poll(&[web()], None, T0 + 5.0), Change::Same);
    assert!((v.position(T0 + 5.0) - 78.5).abs() < 0.001);
    v.poll(
        &[web_at(90.0, false, "l2", None, "playlistItem1")],
        None,
        T0 + 6.0,
    );
    assert_eq!(v.position(T0 + 6.0), 90.0);
}

#[test]
fn an_own_command_counts_at_once_and_beats_every_poll_that_cannot_know_it() {
    let mut v = RemoteView::new(&web(), T0);
    let n = v.note(&RemoteAction::Pause, T0);
    assert!(v.paused());
    v.poll(&[web()], None, T0 + 1.0);
    assert!(v.paused()); // not at the server yet
    v.done(n, T0 + 1.2);
    v.poll(&[web()], None, T0 + 2.0);
    assert!(v.paused()); // arrived, but the device needs time
    let mark = v.mark(T0 + 1.2 + AFTER_COMMAND_LAG + 0.1);
    v.poll(&[web()], Some(mark), T0 + 4.0);
    assert!(!v.paused()); // after that what the device says counts again
    v.note(&RemoteAction::Seek(500.0), T0);
    assert_eq!(v.position(T0), 200.0); // never behind the end
}

#[test]
fn a_poll_that_began_before_the_last_tap_does_not_overwrite_it() {
    let mut v = RemoteView::new(&web(), T0);
    let one = v.note(&RemoteAction::Pause, T0);
    v.done(one, T0);
    // Pause, done, lag over: then a poll begins ...
    let mark = v.mark(T0 + 3.0);
    // ... and while it runs, play is pressed.
    v.note(&RemoteAction::Proceed, T0 + 3.1);
    v.poll(
        &[web_at(73.5, true, "l2", None, "playlistItem1")],
        Some(mark),
        T0 + 3.3,
    );
    assert!(!v.paused());
}

#[test]
fn a_command_without_an_answer_counts_for_the_priority_period_at_most() {
    let mut v = RemoteView::new(&web(), T0);
    v.note(&RemoteAction::Pause, T0);
    v.poll(&[web()], None, T0 + PRIORITY - 1.0);
    assert!(v.paused());
    v.poll(&[web()], None, T0 + PRIORITY + 1.0);
    assert!(!v.paused());
}

#[test]
fn a_device_that_reports_no_song_for_a_beat_keeps_the_last_one_paused() {
    let mut v = RemoteView::new(&web(), T0);
    let empty = Session::new("s-web", "Firefox");
    v.poll(&[empty], None, T0 + 2.0);
    assert_eq!(v.song().map(|s| s.id.as_str()), Some("l2"));
    assert!(v.paused());
    assert!(v.stopped());
    assert_eq!(v.recall(T0 + 2.0).map(|r| r.at), Some(1));
    // Play starts the queue over there anew, at the position.
    match v.resolve(&RemoteAction::Toggle, T0 + 2.0) {
        Some(RemoteAction::Play { ids, at, .. }) => {
            assert_eq!(ids, vec!["l1", "l2", "l3"]);
            assert_eq!(at, 1);
        }
        other => panic!("no restart: {other:?}"),
    }
    v.poll(&[web()], None, T0 + 9.0);
    assert!(!v.stopped());
}

#[test]
fn toggle_becomes_pause_or_proceed_by_the_shown_state() {
    let mut v = RemoteView::new(&web(), T0);
    assert_eq!(
        v.resolve(&RemoteAction::Toggle, T0),
        Some(RemoteAction::Pause)
    );
    v.note(&RemoteAction::Pause, T0);
    assert_eq!(
        v.resolve(&RemoteAction::Toggle, T0),
        Some(RemoteAction::Proceed)
    );
    assert_eq!(
        v.resolve(&RemoteAction::Proceed, T0),
        Some(RemoteAction::Proceed)
    );
    assert_eq!(v.resolve(&RemoteAction::Next, T0), Some(RemoteAction::Next));
}

#[test]
fn commands_one_after_the_other_the_same_is_replaced() {
    let mut q = Sequence::new();
    q.enqueue(RemoteAction::Pause, 1);
    assert_eq!(q.start_next().map(|c| c.action), Some(RemoteAction::Pause));
    assert!(q.start_next().is_none()); // one is on its way
    q.enqueue(RemoteAction::Proceed, 2);
    q.enqueue(RemoteAction::Next, 3);
    q.enqueue(RemoteAction::Pause, 4); // like the one on its way: nothing new
    assert_eq!(
        q.waiting()
            .iter()
            .map(|c| c.action.clone())
            .collect::<Vec<_>>(),
        vec![RemoteAction::Next]
    );
    assert_eq!(q.finish().map(|c| c.number), Some(4)); // completes the 4 too
    q.enqueue(RemoteAction::Proceed, 5);
    q.enqueue(RemoteAction::Seek(10.0), 6);
    q.enqueue(RemoteAction::Seek(20.0), 7);
    assert_eq!(q.start_next().map(|c| c.action), Some(RemoteAction::Next));
    q.finish();
    assert_eq!(
        q.start_next().map(|c| c.action),
        Some(RemoteAction::Proceed)
    );
    q.finish();
    let last = q.start_next().unwrap();
    assert_eq!((last.number, last.action), (7, RemoteAction::Seek(20.0)));
    q.finish();
    assert!(q.is_empty());
}

#[test]
fn after_a_handover_the_old_answer_of_the_device_does_not_count() {
    let mut v = RemoteView::new(&web_at(10.0, false, "l3", None, "playlistItem2"), T0);
    v.expect("l3", T0);
    assert_eq!(v.poll(&[web()], None, T0 + 1.0), Change::Same);
    assert_eq!(v.song().map(|s| s.id.as_str()), Some("l3"));
    let next = web_at(11.0, false, "l3", None, "playlistItem2");
    assert_ne!(v.poll(&[next], None, T0 + 2.0), Change::Queue);
    // If it still reports the old one after the grace period, the old one counts.
    let mut late = RemoteView::new(&web_at(10.0, false, "l3", None, "playlistItem2"), T0);
    late.expect("l3", T0);
    late.poll(&[web()], None, T0 + HANDOVER_GRACE + 1.0);
    assert_eq!(late.song().map(|s| s.id.as_str()), Some("l2"));
}

#[test]
fn gone_only_after_three_missing_polls() {
    let mut v = RemoteView::new(&web(), T0);
    assert_eq!(v.poll(&[], None, T0), Change::Same);
    assert_eq!(v.poll(&[], None, T0), Change::Same);
    assert_eq!(v.poll(&[], None, T0), Change::Gone);
    let mut two = RemoteView::new(&web(), T0);
    two.poll(&[], None, T0);
    two.poll(&[web()], None, T0); // a hiccup does not count on
    two.poll(&[], None, T0);
    assert_eq!(two.poll(&[], None, T0), Change::Same);
}

#[test]
fn recall_queue_place_in_it_position_carried_on() {
    let v = RemoteView::new(&web_at(73.5, false, "l2", Some(T0), "playlistItem1"), T0);
    let r = v.recall(T0 + 4.0).unwrap();
    assert_eq!(r.ids, vec!["l1", "l2", "l3"]);
    assert_eq!(r.at, 1);
    assert!((r.position - 77.5).abs() < 0.001);
    assert!(
        RemoteView::new(&Session::new("x", "TV"), T0)
            .recall(T0)
            .is_none()
    );
}

// ---- The whole way against a rebuilt server -----------------------------------------------------

/// The ISO form the server writes, with milliseconds.
fn iso(t: f64) -> String {
    let mut secs = t.floor() as i64;
    let mut ms = ((t - t.floor()) * 1000.0).round() as i64;
    if ms == 1000 {
        secs += 1;
        ms = 0;
    }
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{ms:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[test]
fn the_iso_helper_round_trips_through_the_reader() {
    for t in [0.5_f64, 1_790_000_016.2, 1_790_000_033.4] {
        let back = swiftly_model::parse_timestamp(&iso(t)).unwrap();
        assert!((back - t).abs() < 0.0006, "{t} -> {back}");
    }
}

const A0: f64 = 1_790_000_000.0;

fn length(song: &str) -> f64 {
    match song {
        "a1" => 200.0,
        "a2" => 210.0,
        "a3" => 190.0,
        "b1" => 240.0,
        "b2" => 230.0,
        "b3" => 250.0,
        _ => f64::INFINITY,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Version {
    /// 10.8 to 10.11: start and stop bring the queue.
    V10_11,
    /// Like 10.11, but the stop report of the old song came after the start of the new one.
    LateStop,
    /// `master`: only the stop sets the queue.
    Master,
}

/// One session as Jellyfin's `SessionManager` keeps it: only what Connect reads. Rebuilt from the
/// source (jellyfin 10.8.13 to 10.11.0 and `master`): the server counts `PositionTicks` itself, one
/// per second after every real report, without touching `LastPlaybackCheckIn`; `NowPlayingQueue`
/// is replaced only by reports that bring one; a stop sets queue and `PlaylistItemId` from the stop
/// report and deletes `NowPlayingItem`; Jellyfin Web counts `PlaylistItemId` from `playlistItem0`
/// on every page load.
struct Server {
    version: Version,
    song: Option<&'static str>,
    reported: f64,
    report_at: Option<f64>,
    paused: bool,
    paused_since: Option<f64>,
    queue: Vec<(String, String)>,
    entry: Option<String>,
    activity: Option<f64>,
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

impl Server {
    fn new(version: Version) -> Self {
        Self {
            version,
            song: None,
            reported: 0.0,
            report_at: None,
            paused: false,
            paused_since: None,
            queue: Vec::new(),
            entry: None,
            activity: None,
        }
    }

    /// `POST /Sessions/Playing`.
    fn start(
        &mut self,
        song: &'static str,
        position: f64,
        entry: &str,
        queue: &[(&str, &str)],
        t: f64,
    ) {
        self.update(song, position, false, entry, t);
        if self.version != Version::Master && !queue.is_empty() {
            self.queue = pairs(queue);
        }
    }

    /// `POST /Sessions/Playing/Progress`, Jellyfin Web without a queue.
    fn progress(
        &mut self,
        song: Option<&'static str>,
        entry: Option<&str>,
        position: f64,
        paused: bool,
        t: f64,
    ) {
        let Some(song) = song.or(self.song) else {
            return;
        };
        let entry = entry
            .map(str::to_owned)
            .or_else(|| self.entry.clone())
            .unwrap_or_default();
        self.update(song, position, paused, &entry, t);
    }

    /// `POST /Sessions/Playing/Stopped`.
    fn stop(&mut self, entry: &str, queue: &[(&str, &str)], t: f64) {
        self.queue = pairs(queue);
        self.entry = Some(entry.to_owned());
        self.song = None;
        self.reported = 0.0;
        self.paused = false;
        self.activity = Some(t);
    }

    fn update(&mut self, song: &'static str, position: f64, paused: bool, entry: &str, t: f64) {
        self.song = Some(song);
        self.activity = Some(t);
        self.report_at = Some(t);
        if paused && self.paused_since.is_none() {
            self.paused_since = Some(t);
        } else if !paused {
            self.paused_since = None;
        }
        self.paused = paused;
        self.reported = position;
        self.entry = Some(entry.to_owned());
    }

    /// `PositionTicks` at `t`: every full second after the report one more, never to the end.
    fn position_ticks(&self, t: f64) -> i64 {
        let mut s = self.reported;
        if let (Some(song), false, Some(at)) = (self.song, self.paused, self.report_at) {
            let mut steps = (t - at).floor().max(0.0);
            let len = length(song);
            while steps > 0.0 && self.reported + steps >= len {
                steps -= 1.0;
            }
            s += steps;
        }
        (s * 10_000_000.0).round() as i64
    }

    fn json(&self, t: f64) -> Value {
        let mut s = json!({
            "Id": "s-mac", "UserId": "u1", "DeviceId": "mac-1", "DeviceName": "Paul’s MacBook",
            "Client": "Jellyfin Web", "SupportsRemoteControl": true,
            "PlayableMediaTypes": ["Audio", "Video"],
            "PlayState": {"PositionTicks": self.position_ticks(t), "IsPaused": self.paused,
                          "RepeatMode": "RepeatNone", "PlaybackOrder": "Default"},
            "NowPlayingQueue": self.queue.iter()
                .map(|(id, entry)| json!({"Id": id, "PlaylistItemId": entry})).collect::<Vec<_>>(),
            "LastActivityDate": iso(self.activity.unwrap_or(t)),
            "LastPlaybackCheckIn": self.report_at.map_or_else(
                || "0001-01-01T00:00:00.0000000Z".to_owned(), iso),
        });
        let o = s.as_object_mut().unwrap();
        if let Some(e) = &self.entry {
            o.insert("PlaylistItemId".into(), json!(e));
        }
        if let Some(p) = self.paused_since {
            o.insert("LastPausedDate".into(), json!(iso(p)));
        }
        if let Some(song) = self.song {
            o.insert(
                "NowPlayingItem".into(),
                json!({"Id": song, "Name": song, "Type": "Audio", "MediaType": "Audio",
                       "RunTimeTicks": (length(song) * 10_000_000.0) as i64}),
            );
        }
        json!([s])
    }

    /// A poll at time `t`, as the source reads it.
    fn poll(&self, t: f64) -> Vec<Session> {
        MusicSession::list_from_value(&self.json(t))
            .iter()
            .map(|s| {
                let mut x = Session::from_jellyfin(s, t);
                // The device reports its length through `RunTimeTicks`, as the source reads it.
                if let Some(song) = &mut x.song {
                    song.duration = Some(length(&song.id));
                }
                x
            })
            .collect()
    }
}

#[test]
fn the_position_follows_the_device_within_a_second_and_does_not_jump_back() {
    for offset in [0.0, 0.3, 0.7] {
        let mut server = Server::new(Version::V10_11);
        let start = A0;
        let truth = |t: f64| 12.0 + (t - start);
        server.start(
            "b2",
            12.0,
            "playlistItem1",
            &[("b1", "playlistItem0"), ("b2", "playlistItem1")],
            start,
        );
        let mut view: Option<RemoteView> = None;
        let (mut worst, mut worst_jump, mut last) = (0.0_f64, 0.0_f64, None::<f64>);
        let mut report_until = start;
        for step in 0..120 {
            let t = start + offset + f64::from(step) * 0.5;
            // Real reports of the device every 10 s.
            while report_until + 10.0 <= t {
                report_until += 10.0;
                server.progress(None, None, truth(report_until), false, report_until);
            }
            if step % 4 == 0 {
                let polled = server.poll(t);
                match &mut view {
                    None => view = Some(RemoteView::new(&polled[0], t)),
                    Some(v) => {
                        v.poll(&polled, None, t);
                    }
                }
            }
            let shown = view.as_ref().unwrap().position(t);
            worst = worst.max((shown - truth(t)).abs());
            if let Some(l) = last {
                worst_jump = worst_jump.max(l - shown);
            }
            last = Some(shown);
        }
        assert!(
            worst <= 1.0,
            "offset {offset}: position up to {worst} s off"
        );
        assert!(
            worst_jump <= 0.25,
            "offset {offset}: display jumps back {worst_jump} s"
        );
    }
}

/// Before, the app sent a1 to a3 to the Mac; then somebody starts another album there. The server
/// keeps the old queue.
fn history(version: Version, reloaded: bool) -> Server {
    let mut server = Server::new(version);
    let a = [
        ("a1", "playlistItem0"),
        ("a2", "playlistItem1"),
        ("a3", "playlistItem2"),
    ];
    server.start("a2", 40.0, "playlistItem1", &a, A0);
    server.progress(None, None, 50.0, false, A0 + 10.0);
    let b = if reloaded {
        [
            ("b1", "playlistItem0"),
            ("b2", "playlistItem1"),
            ("b3", "playlistItem2"),
        ]
    } else {
        [
            ("b1", "playlistItem3"),
            ("b2", "playlistItem4"),
            ("b3", "playlistItem5"),
        ]
    };
    server.stop("playlistItem1", &a, A0 + 15.0);
    server.start("b2", 0.0, b[1].1, &b, A0 + 16.0);
    if version == Version::LateStop {
        server.stop("playlistItem1", &a, A0 + 16.2);
    }
    server.progress(Some("b2"), Some(b[1].1), 10.0, false, A0 + 26.0);
    server
}

#[test]
fn another_song_than_in_the_old_queue_shows_this_song() {
    for (version, reloaded) in [
        (Version::Master, false),
        (Version::Master, true),
        (Version::LateStop, false),
        (Version::LateStop, true),
        (Version::V10_11, false),
        (Version::V10_11, true),
    ] {
        let server = history(version, reloaded);
        let t = A0 + 33.4;
        let session = server.poll(t).remove(0);
        let view = RemoteView::new(&session, t);
        assert_eq!(
            view.song().map(|s| s.id.as_str()),
            Some("b2"),
            "{version:?} {reloaded}"
        );
        // What the sheet shows: the song at `index` in `ids`.
        let (ids, index) = view.queue();
        let shown = index.and_then(|i| ids.get(i));
        assert_eq!(
            shown.map(String::as_str),
            Some("b2"),
            "{version:?} {reloaded}: {:?}",
            server.json(t)
        );
        // "This phone": the same song at the same place (true: 17.4 s).
        let r = view.recall(t).expect("nothing to take back");
        assert_eq!(r.ids[r.at], "b2");
        assert!(
            (r.position - 17.4).abs() <= 1.0,
            "position {} instead of 17.4",
            r.position
        );
    }
}

#[test]
fn the_queue_over_there_counts_only_if_the_running_song_stands_at_its_entry() {
    let server = history(Version::V10_11, false);
    let s = server.poll(A0 + 30.0).remove(0);
    assert_eq!(s.queue, vec!["b1", "b2", "b3"]);
    assert_eq!(s.index(), Some(1));
    let old = history(Version::Master, true).poll(A0 + 30.0).remove(0);
    // playlistItem1 stands at a2 in the old queue: that is not b2.
    assert_eq!(old.index(), None);
}

#[test]
fn a_tap_controls_what_runs_or_was_just_paused_over_there() {
    let mut server = history(Version::Master, true);
    let mut t = A0 + 30.0;
    let mut s = server.poll(t).remove(0);
    s.polled_at = Some(t);
    assert_eq!(
        handover_kind(false, true, active_there(&s, t)),
        HandoverKind::Control
    );
    server.progress(None, None, 14.0, true, t);
    t += 60.0;
    s = server.poll(t).remove(0);
    s.polled_at = Some(t);
    assert!(s.paused_since.is_some());
    assert!(active_there(&s, t));
    t += PAUSE_TIMEOUT;
    s.polled_at = Some(t);
    assert!(!active_there(&s, t));
    // Between two songs (no running item) nothing is there.
    server.stop("playlistItem1", &[], t);
    s = server.poll(t).remove(0);
    assert!(!active_there(&s, t));
}

#[test]
fn continue_here_the_same_song_at_the_same_place_within_a_second() {
    for version in [Version::Master, Version::V10_11] {
        let mut server = history(version, true);
        let truth = |t: f64| t - (A0 + 16.0);
        let mut t = A0 + 27.3;
        let mut view = RemoteView::new(&server.poll(t).remove(0), t);
        for step in 1..=20 {
            t = A0 + 27.3 + f64::from(step) * 2.0;
            if (truth(t) as i64) / 10 > (truth(t - 2.0) as i64) / 10 {
                let report = A0 + 16.0 + ((truth(t) as i64) / 10 * 10) as f64;
                server.progress(None, None, truth(report), false, report);
            }
            view.poll(&server.poll(t), None, t);
            let (ids, index) = view.queue();
            assert_eq!(index.map(|i| ids[i].as_str()), Some("b2"));
        }
        t += 0.4;
        view.poll(&server.poll(t), None, t);
        let r = view.recall(t).unwrap();
        assert_eq!(r.ids[r.at], "b2");
        assert!(
            (r.position - truth(t)).abs() <= 1.0,
            "position {} instead of {}",
            r.position,
            truth(t)
        );
    }
}

// ---- the Connect machine -----------------------------------------------------------------------

fn dev(id: &str, name: &str) -> Session {
    let mut s = Session::new(id, name);
    s.user_id = Some("u1".into());
    s.device_id = Some(format!("{id}-dev"));
    s.program = Some("Swiftly Music".into());
    s
}

fn playing_dev() -> Session {
    let mut s = web();
    s.program = Some("Swiftly Music".into());
    s
}

fn songs(n: usize) -> Vec<Song> {
    (0..n)
        .map(|i| Song::new(format!("a{i}"), format!("A{i}")))
        .collect()
}

fn local(plays: bool, n: usize, at: Option<usize>, position: f64) -> LocalView {
    LocalView {
        plays,
        queue: songs(n),
        at,
        position,
        muted: false,
    }
}

fn items(ids: &[&str]) -> Vec<QueueItem> {
    ids.iter().map(|i| QueueItem::new("src", *i)).collect()
}

/// A signed-in machine with `list` as the polled device list.
fn with_devices(list: Vec<Session>, now: f64) -> Connect {
    let mut c = Connect::new("me", "u1");
    assert_eq!(
        c.handle(Event::SignedIn, now),
        vec![Command::ReportCapabilities]
    );
    c.handle(Event::SheetOpen(true), now);
    assert_eq!(c.handle(Event::Tick, now), vec![Command::Poll]);
    c.handle(Event::Polled(list), now + 0.1);
    c
}

/// A machine that controls `playing_dev()`, sheet closed.
fn controlling(now: f64) -> Connect {
    let mut c = with_devices(vec![playing_dev()], now);
    c.handle(
        Event::Tap {
            device: "s-web".into(),
            local: local(false, 0, None, 0.0),
        },
        now,
    );
    let mut fresh = playing_dev();
    fresh.polled_at = Some(now);
    c.handle(Event::FreshSession(Some(fresh)), now);
    c.handle(Event::SheetOpen(false), now);
    assert!(matches!(c.state(), State::Controlling(_)));
    c
}

fn pointer(out: &[Command]) -> Vec<&Command> {
    out.iter().collect()
}

#[test]
fn polling_only_while_the_sheet_is_open_or_it_runs_over_there_one_at_a_time() {
    let mut c = Connect::new("me", "u1");
    assert!(c.handle(Event::Tick, T0).is_empty()); // not signed in
    c.handle(Event::SignedIn, T0);
    assert!(c.handle(Event::Tick, T0).is_empty()); // nobody looks
    assert_eq!(c.next_deadline(), None);
    c.handle(Event::SheetOpen(true), T0);
    assert_eq!(c.handle(Event::Tick, T0), vec![Command::Poll]);
    assert!(c.handle(Event::Tick, T0 + 1.0).is_empty()); // one at a time
    c.handle(Event::Polled(vec![]), T0 + 1.0);
    assert!(c.handle(Event::Tick, T0 + 3.9).is_empty()); // 3 s pace with the sheet open
    assert_eq!(c.handle(Event::Tick, T0 + 4.0), vec![Command::Poll]);
    // Abandoned polls are no miss; three real failures are a disturbance and the sheet rests.
    c.handle(Event::PollFailed { cancelled: true }, T0 + 5.0);
    assert_ne!(
        c.watchdog_state(),
        swiftly_queue::poll_watchdog::State::Disturbed
    );
    let mut now = T0 + 5.0;
    for _ in 0..3 {
        now += 4.0;
        assert_eq!(c.handle(Event::Tick, now), vec![Command::Poll]);
        c.handle(Event::PollFailed { cancelled: false }, now);
    }
    assert_eq!(
        c.watchdog_state(),
        swiftly_queue::poll_watchdog::State::Disturbed
    );
    assert!(c.handle(Event::Tick, now + 10.0).is_empty());
    // In the background nothing is asked.
    c.handle(Event::Foreground(false), now + 11.0);
    assert_eq!(c.next_deadline(), None);
}

#[test]
fn the_list_holds_only_swiftly_devices_of_the_own_account() {
    let mut other = dev("s-x", "Foreign");
    other.user_id = Some("u2".into());
    let mut me = dev("s-me", "Me");
    me.device_id = Some("me".into());
    let mut finamp = dev("s-f", "Phone");
    finamp.program = Some("Finamp".into());
    let c = with_devices(vec![dev("s-a", "TV"), other, me, finamp, playing_dev()], T0);
    let names: Vec<&str> = c.devices().iter().map(|d| d.id.as_str()).collect();
    assert_eq!(names, vec!["s-web", "s-a"]); // what plays first
}

#[test]
fn a_tap_while_music_plays_here_hands_the_queue_over_in_a_window_and_stops_here() {
    let mut c = with_devices(vec![dev("s-tv", "TV")], T0);
    let out = c.handle(
        Event::Tap {
            device: "s-tv".into(),
            local: local(true, 300, Some(250), 42.0),
        },
        T0 + 1.0,
    );
    assert_eq!(
        out,
        vec![Command::FetchSession {
            id: "s-tv".into(),
            after: 0.0
        }]
    );
    // A second tap while it resolves starts no second one.
    assert!(
        c.handle(
            Event::Tap {
                device: "s-tv".into(),
                local: local(true, 300, Some(250), 42.0)
            },
            T0 + 1.1
        )
        .is_empty()
    );
    let mut fresh = dev("s-tv", "TV");
    fresh.polled_at = Some(T0 + 1.2);
    let out = c.handle(Event::FreshSession(Some(fresh)), T0 + 1.2);
    let [
        Command::Remote {
            session,
            action: RemoteAction::Play { ids, at, position },
            send,
        },
    ] = &out[..]
    else {
        panic!("{out:?}")
    };
    assert_eq!(
        (session.as_str(), *send, *position),
        ("s-tv", SendKind::Handover, 42.0)
    );
    assert_eq!(ids.len(), 200);
    assert_eq!(ids[*at], "a250");
    assert!(matches!(c.state(), State::Handing(_)));
    let out = c.handle(
        Event::Sent {
            send: SendKind::Handover,
            ok: true,
        },
        T0 + 1.5,
    );
    assert!(out.contains(&Command::Player(Intent::Pause)));
    let view = c.remote().expect("controlling");
    assert_eq!(view.song().map(|s| s.id.as_str()), Some("a250"));
    assert_eq!(c.controllers(), 1);
}

#[test]
fn a_handover_that_is_not_answered_leaves_everything_as_it_was() {
    let mut c = with_devices(vec![dev("s-tv", "TV")], T0);
    c.handle(
        Event::Tap {
            device: "s-tv".into(),
            local: local(true, 5, Some(1), 3.0),
        },
        T0,
    );
    c.handle(Event::FreshSession(Some(dev("s-tv", "TV"))), T0);
    let out = c.handle(
        Event::Sent {
            send: SendKind::Handover,
            ok: false,
        },
        T0 + 1.0,
    );
    assert_eq!(out, vec![Command::Hint(Hint::NotResponding("TV".into()))]);
    assert_eq!(*c.state(), State::Idle);
}

#[test]
fn a_tap_while_something_plays_there_only_controls_it_and_pauses_here() {
    let mut c = with_devices(vec![playing_dev()], T0);
    c.handle(
        Event::Tap {
            device: "s-web".into(),
            local: local(false, 5, Some(1), 3.0),
        },
        T0,
    );
    let mut fresh = playing_dev();
    fresh.polled_at = Some(T0);
    let out = c.handle(Event::FreshSession(Some(fresh)), T0);
    assert_eq!(out, vec![Command::Player(Intent::Pause), Command::Mirror]);
    assert_eq!(c.remote().map(|v| v.device_name.as_str()), Some("Firefox"));
}

#[test]
fn between_two_songs_the_session_is_asked_once_more() {
    let mut c = with_devices(vec![playing_dev()], T0);
    c.handle(
        Event::Tap {
            device: "s-web".into(),
            local: local(false, 0, None, 0.0),
        },
        T0,
    );
    let mut between = dev("s-web", "Firefox");
    between.last_check_in = Some(T0 - 3.0);
    between.polled_at = Some(T0);
    let out = c.handle(Event::FreshSession(Some(between)), T0);
    assert_eq!(
        out,
        vec![Command::FetchSession {
            id: "s-web".into(),
            after: 1.5
        }]
    );
    let mut playing = playing_dev();
    playing.polled_at = Some(T0 + 1.5);
    let out = c.handle(Event::FreshSession(Some(playing)), T0 + 1.5);
    assert!(out.contains(&Command::Mirror));
    assert!(matches!(c.state(), State::Controlling(_)));
}

#[test]
fn moving_from_one_device_to_the_next_stops_the_first() {
    let mut c = controlling(T0);
    let mut tv = dev("s-tv", "TV");
    tv.polled_at = Some(T0 + 5.0);
    c.handle(Event::Polled(vec![playing_dev(), tv.clone()]), T0 + 5.0);
    c.handle(
        Event::Tap {
            device: "s-tv".into(),
            local: LocalView::default(),
        },
        T0 + 6.0,
    );
    assert!(matches!(c.state(), State::Resolving(_)));
    tv.polled_at = Some(T0 + 6.0);
    let out = c.handle(Event::FreshSession(Some(tv)), T0 + 6.0);
    // The first device's queue counts as "here": it goes over.
    assert!(
        matches!(
            &out[..],
            [Command::Remote {
                send: SendKind::Handover,
                ..
            }]
        ),
        "{out:?}"
    );
    let out = c.handle(
        Event::Sent {
            send: SendKind::Handover,
            ok: true,
        },
        T0 + 6.5,
    );
    assert!(out.contains(&Command::Remote {
        session: "s-web".into(),
        action: RemoteAction::Stop,
        send: SendKind::Fire
    }));
    assert_eq!(c.remote().map(|v| v.session_id.as_str()), Some("s-tv"));
}

#[test]
fn buttons_follow_at_once_go_one_after_the_other_and_no_poll_overtakes_them() {
    let mut c = controlling(T0);
    let out = c.handle(Event::Button(RemoteAction::Toggle), T0 + 1.0);
    assert!(out.contains(&Command::Remote {
        session: "s-web".into(),
        action: RemoteAction::Pause,
        send: SendKind::Button
    }));
    assert!(c.remote().unwrap().paused());
    // The next tap waits: one is on its way.
    let out = c.handle(Event::Button(RemoteAction::Toggle), T0 + 1.1);
    assert_eq!(pointer(&out), vec![&Command::Mirror]);
    // A poll that began before the tap and was answered now must not switch the button back.
    assert_eq!(c.handle(Event::Tick, T0 + 2.0), vec![Command::Poll]);
    let out = c.handle(
        Event::Sent {
            send: SendKind::Button,
            ok: true,
        },
        T0 + 2.2,
    );
    assert!(out.contains(&Command::Remote {
        session: "s-web".into(),
        action: RemoteAction::Proceed,
        send: SendKind::Button
    }));
    let mut playing = playing_dev();
    playing.polled_at = Some(T0 + 2.5);
    c.handle(Event::Polled(vec![playing]), T0 + 2.5);
    assert!(!c.remote().unwrap().paused()); // proceed is the last word
    // Answered: look again as soon as the device can have carried it out.
    c.handle(
        Event::Sent {
            send: SendKind::Button,
            ok: false,
        },
        T0 + 3.0,
    );
    assert_eq!(c.next_deadline(), Some(T0 + 3.0 + AFTER_COMMAND_LAG + 0.1));
}

#[test]
fn a_poll_never_overwrites_an_unconfirmed_command() {
    let mut c = controlling(T0);
    assert_eq!(c.handle(Event::Tick, T0 + 2.0), vec![Command::Poll]);
    c.handle(Event::Button(RemoteAction::Pause), T0 + 2.1);
    let mut playing = playing_dev();
    playing.polled_at = Some(T0 + 2.3);
    c.handle(Event::Polled(vec![playing]), T0 + 2.3);
    assert!(c.remote().unwrap().paused());
}

#[test]
fn three_missed_polls_and_the_queue_stands_ready_here_paused() {
    let mut c = controlling(T0);
    let mut now = T0;
    let mut out = Vec::new();
    for _ in 0..3 {
        now += 3.0;
        assert_eq!(c.handle(Event::Tick, now), vec![Command::Poll]);
        out = c.handle(Event::Polled(vec![]), now + 0.1);
    }
    assert_eq!(
        out,
        vec![
            Command::Hint(Hint::GoneQueueReady("Firefox".into())),
            Command::ResolveSongs {
                ids: vec!["l1".into(), "l2".into(), "l3".into()],
                purpose: Purpose::TakeBack
            }
        ]
    );
    let out = c.handle(
        Event::SongsResolved {
            purpose: Purpose::TakeBack,
            items: Some(items(&["l1", "l2", "l3"])),
        },
        now + 1.0,
    );
    let [
        Command::Player(Intent::PlayQueue {
            start, start_at, ..
        }),
        Command::Player(Intent::Pause),
        Command::Mirror,
    ] = &out[..]
    else {
        panic!("{out:?}")
    };
    assert_eq!(*start, Some(1));
    assert!(start_at.unwrap() >= 73.5);
    assert_eq!(*c.state(), State::Idle);
}

#[test]
fn continue_here_songs_first_then_stop_over_there_then_play_at_the_same_place() {
    let mut c = controlling(T0);
    let out = c.handle(Event::TakeBack, T0 + 10.0);
    assert_eq!(out, vec![Command::FetchSessions]);
    let mut fresh = playing_dev();
    fresh.position = 83.5;
    fresh.polled_at = Some(T0 + 10.0);
    let out = c.handle(Event::FreshSessions(Some(vec![fresh])), T0 + 10.0);
    assert_eq!(
        out,
        vec![Command::ResolveSongs {
            ids: vec!["l1".into(), "l2".into(), "l3".into()],
            purpose: Purpose::TakeBack
        }]
    );
    let out = c.handle(
        Event::SongsResolved {
            purpose: Purpose::TakeBack,
            items: Some(items(&["l1", "l2", "l3"])),
        },
        T0 + 10.5,
    );
    assert_eq!(
        out,
        vec![Command::Remote {
            session: "s-web".into(),
            action: RemoteAction::Stop,
            send: SendKind::TakeBackStop
        }]
    );
    let out = c.handle(
        Event::Sent {
            send: SendKind::TakeBackStop,
            ok: true,
        },
        T0 + 11.0,
    );
    let [
        Command::Player(Intent::PlayQueue {
            start,
            start_at,
            items,
            ..
        }),
        Command::Mirror,
    ] = &out[..]
    else {
        panic!("{out:?}")
    };
    assert_eq!((*start, items.len()), (Some(1), 3));
    assert!((start_at.unwrap() - 84.5).abs() < 1.0, "{start_at:?}");
    assert_eq!(*c.state(), State::Idle);
}

#[test]
fn continue_here_when_the_songs_do_not_load_or_the_device_does_not_stop_everything_stays() {
    let mut c = controlling(T0);
    c.handle(Event::TakeBack, T0 + 10.0);
    c.handle(Event::FreshSessions(None), T0 + 10.0);
    let out = c.handle(
        Event::SongsResolved {
            purpose: Purpose::TakeBack,
            items: None,
        },
        T0 + 11.0,
    );
    assert_eq!(
        out,
        vec![Command::Hint(Hint::QueueNotLoaded("Firefox".into()))]
    );
    assert!(matches!(c.state(), State::Controlling(_)));
    // The device is still listed and does not answer the stop: nothing is lost, it stays controlled.
    c.handle(Event::TakeBack, T0 + 12.0);
    c.handle(Event::FreshSessions(None), T0 + 12.0);
    c.handle(
        Event::SongsResolved {
            purpose: Purpose::TakeBack,
            items: Some(items(&["l1", "l2", "l3"])),
        },
        T0 + 12.5,
    );
    let out = c.handle(
        Event::Sent {
            send: SendKind::TakeBackStop,
            ok: false,
        },
        T0 + 13.0,
    );
    assert_eq!(
        out,
        vec![Command::Hint(Hint::NotResponding("Firefox".into()))]
    );
    assert!(matches!(c.state(), State::Controlling(_)));
    // The device is not listed any more: there is nothing to stop over there, the music goes on here.
    c.handle(Event::Polled(vec![]), T0 + 14.0);
    c.handle(Event::TakeBack, T0 + 15.0);
    c.handle(Event::FreshSessions(None), T0 + 15.0);
    c.handle(
        Event::SongsResolved {
            purpose: Purpose::TakeBack,
            items: Some(items(&["l1", "l2", "l3"])),
        },
        T0 + 15.5,
    );
    let out = c.handle(
        Event::Sent {
            send: SendKind::TakeBackStop,
            ok: false,
        },
        T0 + 16.0,
    );
    assert!(
        matches!(
            &out[..],
            [Command::Player(Intent::PlayQueue { .. }), Command::Mirror]
        ),
        "{out:?}"
    );
    assert_eq!(*c.state(), State::Idle);
}

#[test]
fn letting_go_stops_asking_and_sending() {
    let mut c = controlling(T0);
    assert_eq!(c.handle(Event::Release, T0 + 1.0), vec![Command::Mirror]);
    assert_eq!(*c.state(), State::Idle);
    assert!(
        c.handle(Event::Button(RemoteAction::Pause), T0 + 2.0)
            .is_empty()
    );
    assert_eq!(c.next_deadline(), None);
}

#[test]
fn orders_from_other_devices_become_player_intents() {
    let mut c = Connect::new("me", "u1");
    let l = LocalView {
        plays: true,
        queue: songs(3),
        at: Some(1),
        position: 5.0,
        muted: true,
    };
    let run = |c: &mut Connect, o: Order| {
        c.handle(
            Event::Incoming {
                order: o,
                local: l.clone(),
            },
            T0,
        )
    };
    assert_eq!(
        run(&mut c, Order::Pause),
        vec![Command::Player(Intent::Pause)]
    );
    assert_eq!(
        run(&mut c, Order::Proceed),
        vec![Command::Player(Intent::Play)]
    );
    assert_eq!(
        run(&mut c, Order::Toggle),
        vec![Command::Player(Intent::PlayPause)]
    );
    assert_eq!(
        run(&mut c, Order::Stop),
        vec![Command::Player(Intent::Stop)]
    );
    assert_eq!(
        run(&mut c, Order::Next),
        vec![Command::Player(Intent::Next)]
    );
    assert_eq!(
        run(&mut c, Order::Previous),
        vec![Command::Player(Intent::Previous)]
    );
    assert_eq!(
        run(&mut c, Order::Seek(125.0)),
        vec![Command::Player(Intent::Seek(125.0))]
    );
    // The same jumps as Jellyfin Web: 30 ahead, 10 back, never below zero.
    assert_eq!(
        run(&mut c, Order::Forward),
        vec![Command::Player(Intent::Seek(35.0))]
    );
    assert_eq!(
        run(&mut c, Order::Back),
        vec![Command::Player(Intent::Seek(0.0))]
    );
    assert_eq!(
        run(&mut c, Order::Volume(40)),
        vec![Command::Player(Intent::SetVolume(0.4))]
    );
    assert_eq!(
        run(&mut c, Order::Mute(None)),
        vec![Command::Player(Intent::SetMuted(false))]
    );
    assert_eq!(
        run(&mut c, Order::Mute(Some(true))),
        vec![Command::Player(Intent::SetMuted(true))]
    );
    assert_eq!(
        run(&mut c, Order::Repeat(Repeat::One)),
        vec![Command::Player(Intent::SetRepeat(Repeat::One))]
    );
    assert_eq!(
        run(&mut c, Order::Shuffle(true)),
        vec![Command::Player(Intent::SetShuffle(true))]
    );
}

#[test]
fn a_play_order_loads_its_songs_then_plays_them_from_the_asked_place() {
    let mut c = Connect::new("me", "u1");
    let play = Order::Play {
        ids: vec!["a".into(), "b".into(), "c".into()],
        at: 1,
        position: Some(30.0),
        how: Placement::Now,
    };
    let out = c.handle(
        Event::Incoming {
            order: play,
            local: LocalView::default(),
        },
        T0,
    );
    assert_eq!(
        out,
        vec![Command::ResolveSongs {
            ids: vec!["a".into(), "b".into(), "c".into()],
            purpose: Purpose::Order
        }]
    );
    assert!(matches!(c.inbox(), Inbox::Loading { .. }));
    // "b" does not exist any more: the start moves on to "c".
    let out = c.handle(
        Event::SongsResolved {
            purpose: Purpose::Order,
            items: Some(items(&["a", "c"])),
        },
        T0 + 1.0,
    );
    let [
        Command::Player(Intent::PlayQueue {
            start,
            start_at,
            items,
            ..
        }),
    ] = &out[..]
    else {
        panic!("{out:?}")
    };
    assert_eq!((*start, *start_at, items.len()), (Some(1), Some(30.0), 2));
    assert_eq!(*c.inbox(), Inbox::Empty);
}

#[test]
fn play_next_play_last_shuffle_and_mix() {
    let mut c = Connect::new("me", "u1");
    let mut run = |how: Placement| {
        let o = Order::Play {
            ids: vec!["a".into()],
            at: 0,
            position: None,
            how,
        };
        c.handle(
            Event::Incoming {
                order: o,
                local: LocalView::default(),
            },
            T0,
        );
        c.handle(
            Event::SongsResolved {
                purpose: Purpose::Order,
                items: Some(items(&["a"])),
            },
            T0,
        )
    };
    assert_eq!(
        run(Placement::Next),
        vec![Command::Player(Intent::PlayNext(items(&["a"])))]
    );
    assert_eq!(
        run(Placement::Last),
        vec![Command::Player(Intent::AddToEnd(items(&["a"])))]
    );
    assert!(matches!(
        &run(Placement::Shuffled)[..],
        [Command::Player(Intent::PlayQueue {
            shuffle: true,
            start: None,
            ..
        })]
    ));
    assert_eq!(
        run(Placement::Mix),
        vec![Command::StartInstantMix {
            seed: items(&["a"]).remove(0)
        }]
    );
}

#[test]
fn while_controlling_another_device_only_a_play_now_ends_the_control() {
    let mut c = controlling(T0);
    let l = LocalView::default();
    // Nothing plays here that a command could pause or skip.
    assert!(
        c.handle(
            Event::Incoming {
                order: Order::Pause,
                local: l.clone()
            },
            T0 + 1.0
        )
        .is_empty()
    );
    assert!(
        c.handle(
            Event::Incoming {
                order: Order::Volume(10),
                local: l.clone()
            },
            T0 + 1.0
        )
        .is_empty()
    );
    // Play next / last wait for nothing here.
    let next = Order::Play {
        ids: vec!["a".into()],
        at: 0,
        position: None,
        how: Placement::Next,
    };
    c.handle(
        Event::Incoming {
            order: next,
            local: l.clone(),
        },
        T0 + 2.0,
    );
    assert!(
        c.handle(
            Event::SongsResolved {
                purpose: Purpose::Order,
                items: Some(items(&["a"]))
            },
            T0 + 2.0
        )
        .is_empty()
    );
    assert!(matches!(c.state(), State::Controlling(_)));
    // Whoever sends us something wants to hear it here.
    let now = Order::Play {
        ids: vec!["a".into()],
        at: 0,
        position: None,
        how: Placement::Now,
    };
    c.handle(
        Event::Incoming {
            order: now,
            local: l,
        },
        T0 + 3.0,
    );
    let out = c.handle(
        Event::SongsResolved {
            purpose: Purpose::Order,
            items: Some(items(&["a"])),
        },
        T0 + 3.0,
    );
    assert_eq!(out[0], Command::Mirror);
    assert!(matches!(&out[1], Command::Player(Intent::PlayQueue { .. })));
    assert_eq!(*c.state(), State::Idle);
    assert_eq!(c.controllers(), 0);
}

#[test]
fn signing_out_ends_everything() {
    let mut c = controlling(T0);
    assert_eq!(c.handle(Event::SignedOut, T0 + 1.0), vec![Command::Mirror]);
    assert_eq!(*c.state(), State::Idle);
    assert!(c.devices().is_empty());
    assert_eq!(c.next_deadline(), None);
}

#[test]
fn a_stage_in_the_wrong_state_is_ignored_and_keeps_the_state() {
    let mut c = controlling(T0);
    for e in [
        Event::FreshSession(None),
        Event::FreshSessions(None),
        Event::Sent {
            send: SendKind::Handover,
            ok: true,
        },
        Event::SongsResolved {
            purpose: Purpose::TakeBack,
            items: Some(items(&["x"])),
        },
    ] {
        c.handle(e, T0 + 1.0);
        assert!(matches!(c.state(), State::Controlling(_)));
    }
}

// ---- random sequences --------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Step {
    Tick(f64),
    Poll {
        dt: f64,
        present: bool,
        song: u8,
        paused: bool,
        position: f64,
        other: bool,
    },
    PollFailed(bool),
    Sheet(bool),
    Tap {
        plays: bool,
        queue: u8,
    },
    Fresh(bool),
    FreshAll(bool),
    Sent(u8, bool),
    Button(u8, f64),
    TakeBack,
    Release,
    Resolved(u8, u8),
    Incoming(u8, f64),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0.0..12.0).prop_map(Step::Tick),
        (
            0.0..12.0,
            any::<bool>(),
            0..4_u8,
            any::<bool>(),
            -50.0..400.0,
            any::<bool>()
        )
            .prop_map(|(dt, present, song, paused, position, other)| Step::Poll {
                dt,
                present,
                song,
                paused,
                position,
                other
            }),
        any::<bool>().prop_map(Step::PollFailed),
        any::<bool>().prop_map(Step::Sheet),
        (any::<bool>(), 0..40_u8).prop_map(|(plays, queue)| Step::Tap { plays, queue }),
        any::<bool>().prop_map(Step::Fresh),
        any::<bool>().prop_map(Step::FreshAll),
        (0..4_u8, any::<bool>()).prop_map(|(k, ok)| Step::Sent(k, ok)),
        (0..12_u8, -100.0..500.0).prop_map(|(k, s)| Step::Button(k, s)),
        Just(Step::TakeBack),
        Just(Step::Release),
        (0..2_u8, 0..4_u8).prop_map(|(p, n)| Step::Resolved(p, n)),
        (0..16_u8, -100.0..500.0).prop_map(|(k, v)| Step::Incoming(k, v)),
    ]
}

fn random_session(song: u8, paused: bool, position: f64, now: f64) -> Session {
    let mut s = dev("s-web", "Firefox");
    s.paused = paused;
    s.position = position.max(0.0);
    s.last_check_in = Some(now - 1.3);
    s.polled_at = Some(now);
    if song > 0 {
        let id = format!("l{song}");
        s.song = Some(Song::new(id, "T").with_duration(200.0));
        s.queue = vec!["l1".into(), "l2".into(), "l3".into()];
        s.entries = s.queue.iter().map(|q| format!("e{q}")).collect();
        s.entry_id = Some(format!("el{song}"));
    }
    s
}

fn action_of(k: u8, v: f64) -> RemoteAction {
    match k {
        0 => RemoteAction::Pause,
        1 => RemoteAction::Proceed,
        2 | 3 => RemoteAction::Toggle,
        4 => RemoteAction::Stop,
        5 => RemoteAction::Next,
        6 => RemoteAction::Previous,
        7 => RemoteAction::Seek(v),
        8 => RemoteAction::Repeat(Repeat::All),
        9 => RemoteAction::Shuffle(v > 0.0),
        10 => RemoteAction::PlayNext(vec!["x".into()]),
        _ => RemoteAction::PlayLast(vec!["x".into()]),
    }
}

fn order_of(k: u8, v: f64) -> Order {
    match k {
        0 => Order::Pause,
        1 => Order::Proceed,
        2 => Order::Toggle,
        3 => Order::Stop,
        4 => Order::Next,
        5 => Order::Previous,
        6 => Order::Seek(v),
        7 => Order::Forward,
        8 => Order::Back,
        9 => Order::Volume(v as i64),
        10 => Order::Mute(None),
        11 => Order::Repeat(Repeat::One),
        12 | 13 => Order::Play {
            ids: vec!["l1".into(), "l2".into()],
            at: 1,
            position: Some(v.max(0.0)),
            how: Placement::Now,
        },
        14 => Order::Play {
            ids: vec!["l1".into()],
            at: 0,
            position: None,
            how: Placement::Next,
        },
        _ => Order::Play {
            ids: vec!["l1".into()],
            at: 0,
            position: None,
            how: Placement::Mix,
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Whatever polls, commands and socket orders arrive in whatever order: never two controllers,
    /// nothing plays here while another device is controlled, and no position is ever negative.
    #[test]
    fn random_sequences_keep_one_controller_and_no_negative_position(steps in prop::collection::vec(step(), 1..80)) {
        let mut c = Connect::new("me", "u1");
        let mut now = T0;
        let mut here_plays = false;
        let mut out = c.handle(Event::SignedIn, now);
        for st in steps {
            let local = |plays: bool, queue: u8| LocalView {
                plays, queue: songs(usize::from(queue)),
                at: (queue > 0).then_some(usize::from(queue) / 2), position: 3.0, muted: false,
            };
            let events: Vec<Event> = match st {
                Step::Tick(dt) => { now += dt; vec![Event::Tick] }
                Step::Poll { dt, present, song, paused, position, other } => {
                    now += dt;
                    let mut list = Vec::new();
                    if present { list.push(random_session(song, paused, position, now)); }
                    if other { list.push(dev("s-tv", "TV")); }
                    vec![Event::Polled(list)]
                }
                Step::PollFailed(c) => vec![Event::PollFailed { cancelled: c }],
                Step::Sheet(o) => vec![Event::SheetOpen(o)],
                Step::Tap { plays, queue } => vec![Event::Tap {
                    device: if queue % 2 == 0 { "s-web".into() } else { "s-tv".into() },
                    local: local(here_plays && plays, queue),
                }],
                Step::Fresh(some) => vec![Event::FreshSession(some.then(|| random_session(1, false, 10.0, now)))],
                Step::FreshAll(some) => vec![Event::FreshSessions(some.then(|| vec![random_session(2, false, 20.0, now)]))],
                Step::Sent(k, ok) => vec![Event::Sent {
                    send: [SendKind::Handover, SendKind::Button, SendKind::TakeBackStop, SendKind::Fire][usize::from(k)],
                    ok,
                }],
                Step::Button(k, v) => vec![Event::Button(action_of(k, v))],
                Step::TakeBack => vec![Event::TakeBack],
                Step::Release => vec![Event::Release],
                Step::Resolved(p, n) => {
                    let ids: Vec<&str> = ["l1", "l2", "l3"].into_iter().take(usize::from(n)).collect();
                    vec![Event::SongsResolved {
                        purpose: if p == 0 { Purpose::TakeBack } else { Purpose::Order },
                        items: (n > 0).then(|| items(&ids)),
                    }]
                }
                Step::Incoming(k, v) => vec![Event::Incoming {
                    order: order_of(k, v),
                    local: LocalView { plays: here_plays, queue: songs(3), at: Some(1), position: 5.0, muted: false },
                }],
            };
            for e in events {
                out = c.handle(e, now);
                for cmd in &out {
                    match cmd {
                        Command::Player(i) => match i {
                            Intent::Play | Intent::PlayQueue { .. } => here_plays = true,
                            Intent::PlayPause => here_plays = !here_plays,
                            Intent::Pause | Intent::Stop => here_plays = false,
                            Intent::Seek(s) => prop_assert!(s.is_finite() && *s >= 0.0, "seek {s}"),
                            _ => {}
                        },
                        Command::StartInstantMix { .. } => here_plays = true,
                        Command::Remote { action: RemoteAction::Seek(s), session, .. } => {
                            let r = RemoteAction::Seek(*s).request(session);
                            let ticks: i64 = r.query[0].1.parse().unwrap();
                            prop_assert!(ticks >= 0);
                        }
                        _ => {}
                    }
                }
                prop_assert!(c.controllers() <= 1);
                if c.is_remote_active() {
                    prop_assert!(!here_plays, "music plays here while another device is controlled: {:?}", c.state());
                }
                if let Some(v) = c.remote() {
                    for dt in [0.0, 1.0, 30.0, 500.0] {
                        let p = v.position(now + dt);
                        prop_assert!(p.is_finite() && p >= 0.0, "position {p}");
                        if let Some(d) = v.duration() { prop_assert!(p <= d + 1e-9); }
                    }
                }
            }
        }
        let _ = out;
    }

    /// A poll that began before the last own command never undoes it (within the priority period).
    #[test]
    fn a_poll_begun_before_a_command_never_overwrites_it(
        song in 1..4_u8, position in 0.0..300.0_f64, paused in any::<bool>(), k in 0..3_u8, dt in 0.1..2.0_f64,
    ) {
        let mut c = controlling(T0);
        // The poll begins ...
        let out = c.handle(Event::Tick, T0 + 2.0);
        prop_assert_eq!(out, vec![Command::Poll]);
        // ... the user taps ...
        let action = [RemoteAction::Pause, RemoteAction::Proceed, RemoteAction::Toggle][usize::from(k)].clone();
        let wanted = c.remote().unwrap().resolve(&action, T0 + 2.1).unwrap();
        c.handle(Event::Button(action), T0 + 2.1);
        let shown = c.remote().unwrap().paused();
        prop_assert_eq!(shown, wanted == RemoteAction::Pause);
        // ... and the answer of the earlier poll arrives with whatever state it saw.
        let at = T0 + 2.1 + dt;
        c.handle(Event::Polled(vec![random_session(song, paused, position, at)]), at);
        prop_assert_eq!(c.remote().unwrap().paused(), shown);
    }
}

// ---- a row of the queue over there ---------------------------------------------------------------

#[test]
fn a_row_tap_plays_the_queue_there_from_that_row_and_the_mirror_follows_at_once() {
    let mut v = RemoteView::new(&web(), T0);
    let jump = v.jump(2, "l3").unwrap();
    assert_eq!(
        jump,
        RemoteAction::Play {
            ids: vec!["l1".into(), "l2".into(), "l3".into()],
            at: 2,
            position: 0.0,
        }
    );
    // On the wire: the whole queue, the row as start index, no start position.
    let wire = jump.request("s-web");
    assert_eq!(wire.path, "Sessions/s-web/Playing");
    assert!(
        wire.query
            .iter()
            .any(|(k, v)| k == "startIndex" && v == "2")
    );
    assert!(!wire.query.iter().any(|(k, _)| k == "startPositionTicks"));
    v.note(&jump, T0 + 1.0);
    assert_eq!(v.queue().1, Some(2));
    assert_eq!(v.song().map(|s| s.id.as_str()), Some("l3"));
    assert!(v.plays());
    assert_eq!(v.position(T0 + 1.0), 0.0);
    // The device still reports the old song for a beat: that does not count.
    assert_eq!(v.poll(&[web()], None, T0 + 2.0), Change::Same);
    assert_eq!(v.song().map(|s| s.id.as_str()), Some("l3"));
    // Then it reports the new one.
    let there = web_at(1.0, false, "l3", None, "playlistItem2");
    v.poll(&[there], None, T0 + 3.0);
    assert_eq!(v.queue().1, Some(2));
    assert_eq!(v.song().map(|s| s.title.as_str()), Some("l3"));
}

#[test]
fn a_row_of_a_moved_queue_finds_its_song_and_a_vanished_song_sends_nothing() {
    let v = RemoteView::new(&web(), T0);
    // The row showed "l3" at 0, but the queue moved: the song counts, not the place.
    assert!(matches!(
        v.jump(0, "l3"),
        Some(RemoteAction::Play { at: 2, .. })
    ));
    assert!(matches!(
        v.jump(9, "l1"),
        Some(RemoteAction::Play { at: 0, .. })
    ));
    assert_eq!(v.jump(1, "gone"), None);
    assert_eq!(
        RemoteView::new(&Session::new("x", "TV"), T0).jump(0, "l1"),
        None
    );
}

#[test]
fn a_row_tap_shows_the_full_song_when_the_server_sent_the_queue_songs() {
    let mut s = web();
    s.queue_full = vec![
        Song::new("l1", "Eins"),
        Song::new("l2", "Zwei"),
        Song::new("l3", "Drei").with_duration(180.0),
    ];
    let mut v = RemoteView::new(&s, T0);
    let jump = v.jump(0, "l1").unwrap();
    v.note(&jump, T0);
    assert_eq!(v.song().map(|s| s.title.as_str()), Some("Eins"));
    let jump = v.jump(2, "l3").unwrap();
    v.note(&jump, T0);
    assert_eq!(v.duration(), Some(180.0));
    // Without the queue songs only the id is known (the host fills in the rest).
    let mut bare = RemoteView::new(&web(), T0);
    let jump = bare.jump(0, "l1").unwrap();
    bare.note(&jump, T0);
    assert_eq!(
        bare.song().map(|s| (s.id.as_str(), s.title.as_str())),
        Some(("l1", ""))
    );
}

#[test]
fn the_running_row_tapped_starts_its_song_over_and_a_paused_device_plays() {
    let mut v = RemoteView::new(&web_at(73.5, true, "l2", None, "playlistItem1"), T0);
    let jump = v.jump(1, "l2").unwrap();
    v.note(&jump, T0);
    assert!(v.plays());
    assert_eq!(v.position(T0), 0.0);
    assert_eq!(v.song().map(|s| s.id.as_str()), Some("l2"));
}

#[test]
fn a_row_tap_goes_out_as_a_button_only_while_controlling() {
    let mut c = controlling(T0);
    let out = c.handle(
        Event::Jump {
            at: 0,
            track_id: "l1".into(),
        },
        T0 + 1.0,
    );
    assert!(out.contains(&Command::Mirror));
    assert!(out.contains(&Command::Remote {
        session: "s-web".into(),
        action: RemoteAction::Play {
            ids: vec!["l1".into(), "l2".into(), "l3".into()],
            at: 0,
            position: 0.0,
        },
        send: SendKind::Button
    }));
    assert_eq!(c.remote().unwrap().queue().1, Some(0));
    // A row that is gone: nothing goes out.
    assert!(
        c.handle(
            Event::Jump {
                at: 1,
                track_id: "gone".into(),
            },
            T0 + 1.1,
        )
        .is_empty()
    );
    // Not controlling: nothing.
    let mut idle = Connect::new("me", "u1");
    assert!(
        idle.handle(
            Event::Jump {
                at: 0,
                track_id: "l1".into(),
            },
            T0,
        )
        .is_empty()
    );
}

// ---- one device per profile ------------------------------------------------------------------------

fn pauses(out: &[Command]) -> Vec<&str> {
    out.iter()
        .filter_map(|c| match c {
            Command::Remote {
                session,
                action: RemoteAction::Pause,
                send: SendKind::Fire,
            } => Some(session.as_str()),
            _ => None,
        })
        .collect()
}

/// `playing_dev()` as `id` of the device `id-dev`, asked at `now`.
fn plays_there(id: &str, now: f64) -> Session {
    let mut s = playing_dev();
    s.id = id.into();
    s.device_id = Some(format!("{id}-dev"));
    s.polled_at = Some(now);
    s.last_check_in = Some(now);
    s.last_activity = Some(now);
    s
}

/// Signed in, nothing plays here, nobody looks at the sheet.
fn resting(now: f64) -> Connect {
    let mut c = Connect::new("me", "u1");
    c.handle(Event::SignedIn, now);
    c.handle(Event::Plays(false), now);
    c
}

#[test]
fn music_that_starts_here_pauses_the_other_swiftly_devices_of_the_profile() {
    let mut c = resting(T0);
    assert_eq!(c.handle(Event::Plays(true), T0), vec![Command::FindOthers]);
    let mut web = plays_there("engine", T0);
    web.program = Some("Swiftly Web".into());
    let mut rests = plays_there("rests", T0);
    rests.paused = true;
    let mut own = plays_there("own", T0);
    own.device_id = Some("me".into());
    let mut brother = plays_there("brother", T0);
    brother.user_id = Some("u2".into());
    let mut finamp = plays_there("finamp", T0);
    finamp.program = Some("Finamp".into());
    let mut alone = plays_there("alone", T0);
    alone.takes_commands = false;
    let all = vec![
        plays_there("mac", T0),
        web,
        rests,
        own,
        brother,
        finamp,
        alone,
    ];
    let out = c.handle(Event::Others(Some(all)), T0 + 0.1);
    assert_eq!(pauses(&out), vec!["mac", "engine"]);
    assert_eq!(out.len(), 2);
    assert_eq!(*c.state(), State::Idle);
}

#[test]
fn a_late_answer_pauses_nobody_when_the_music_here_stopped_or_went_over() {
    let mut c = resting(T0);
    c.handle(Event::Plays(true), T0);
    c.handle(Event::Plays(false), T0 + 0.1);
    let all = || Some(vec![plays_there("mac", T0)]);
    assert!(c.handle(Event::Others(all()), T0 + 0.2).is_empty());
    let mut c = with_devices(vec![dev("tv", "TV")], T0);
    c.handle(Event::Plays(true), T0);
    c.handle(
        Event::Tap {
            device: "tv".into(),
            local: local(true, 3, Some(0), 1.0),
        },
        T0,
    );
    assert!(c.handle(Event::Others(all()), T0 + 0.2).is_empty());
}

#[test]
fn a_resting_device_shows_the_one_that_starts_to_play() {
    let mut c = resting(T0);
    assert_eq!(c.next_deadline(), Some(T0 + 1.5));
    assert_eq!(c.handle(Event::Tick, T0 + 1.5), vec![Command::Poll]);
    c.handle(Event::Polled(vec![]), T0 + 1.5);
    assert_eq!(c.next_deadline(), Some(T0 + 11.5), "every ten seconds");
    c.handle(Event::Tick, T0 + 11.5);
    let there = plays_there("mac", T0 + 11.5);
    let out = c.handle(Event::Polled(vec![there.clone()]), T0 + 11.5);
    assert!(matches!(&out[..], [Command::FetchSession { id, .. }] if id == "mac"));
    let out = c.handle(Event::FreshSession(Some(there)), T0 + 11.6);
    assert!(
        !out.iter().any(|c| matches!(c, Command::Remote { .. })),
        "only shown, nothing sent: {out:?}"
    );
    assert_eq!(c.remote().map(|v| v.session_id.as_str()), Some("mac"));
    // In the background and while music plays here nobody looks around.
    let mut c = resting(T0);
    c.handle(Event::Foreground(false), T0);
    assert_eq!(c.next_deadline(), None);
    c.handle(Event::Foreground(true), T0);
    c.handle(Event::Plays(true), T0);
    assert_eq!(c.next_deadline(), None);
}

#[test]
fn a_look_by_itself_never_sends_the_queue_that_rests_here() {
    let mut c = resting(T0);
    c.handle(Event::Tick, T0 + 1.5);
    c.handle(Event::Polled(vec![plays_there("mac", T0 + 1.5)]), T0 + 1.5);
    c.handle(Event::Here(local(false, 5, Some(2), 40.0)), T0 + 1.6);
    // It stopped between the two questions.
    let out = c.handle(Event::FreshSession(Some(dev("mac", "Mac"))), T0 + 1.6);
    assert!(out.is_empty(), "{out:?}");
    assert_eq!(*c.state(), State::Idle);
}

#[test]
fn a_device_that_was_let_go_is_shown_again_only_after_it_stopped() {
    let mut c = controlling(T0);
    c.handle(Event::Plays(false), T0);
    let id = c.remote().unwrap().session_id.clone();
    c.handle(Event::Release, T0 + 1.0);
    let mut now = T0 + 20.0;
    let mut look = |c: &mut Connect, list: Vec<Session>| {
        c.handle(Event::Tick, now);
        let out = c.handle(Event::Polled(list), now);
        now += 20.0;
        out
    };
    let mut there = plays_there(&id, T0 + 20.0);
    assert!(look(&mut c, vec![there.clone()]).is_empty());
    there.paused = true;
    assert!(look(&mut c, vec![there.clone()]).is_empty());
    there.paused = false;
    there.last_activity = Some(T0 + 60.0);
    assert!(matches!(
        &look(&mut c, vec![there])[..],
        [Command::FetchSession { .. }]
    ));
}

#[test]
fn paused_by_another_device_it_soon_looks_who_plays() {
    let mut c = resting(T0);
    c.handle(Event::Plays(true), T0);
    let out = c.handle(
        Event::Incoming {
            order: Order::Pause,
            local: local(true, 3, Some(0), 5.0),
        },
        T0 + 60.0,
    );
    assert_eq!(out, vec![Command::Player(Intent::Pause)]);
    c.handle(Event::Plays(false), T0 + 60.0);
    assert_eq!(c.next_deadline(), Some(T0 + 61.5));
}

#[test]
fn the_queue_goes_over_from_where_the_song_stands_when_it_goes() {
    let mut c = with_devices(vec![dev("tv", "TV")], T0);
    c.handle(
        Event::Tap {
            device: "tv".into(),
            local: local(true, 5, Some(1), 30.0),
        },
        T0,
    );
    // The answer took two seconds and the next song began.
    c.handle(Event::Here(local(true, 5, Some(2), 0.5)), T0 + 2.0);
    let out = c.handle(Event::FreshSession(Some(dev("tv", "TV"))), T0 + 2.0);
    let [
        Command::Remote {
            action: RemoteAction::Play { at, position, .. },
            ..
        },
    ] = &out[..]
    else {
        panic!("{out:?}")
    };
    assert_eq!((*at, *position), (2, 0.5));
}

#[test]
fn a_server_that_counts_exactly_gets_nothing_added() {
    let mut s = web_at(30.25, false, "l2", Some(T0 - 3.6), "p1");
    s.polled_at = Some(T0);
    assert!((RemoteView::new(&s, T0).position(T0) - 30.85).abs() < 0.001);
    s.exact_position = true;
    assert!((RemoteView::new(&s, T0).position(T0) - 30.25).abs() < 0.001);
}
