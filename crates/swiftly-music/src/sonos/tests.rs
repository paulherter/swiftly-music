//! Tests of the Sonos module: the cases of the old `SonosTests` with the same values, against the
//! fake household of [`super::fake`], plus a property test over random topologies and commands.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use futures_executor::block_on;
use proptest::prelude::*;
use swiftly_net::{ErrorKind, HttpRequest, HttpResponse, HttpTransport, MockTransport, Url};
use swiftly_queue::item::QueueItem;
use swiftly_queue::queue::{EntryId, Queue, Repeat, SplitMix64};

use super::calls;
use super::client::{SonosClient, drive, send};
use super::control::{Command, Control, Event, Loss, Mode, Notice, Take, Track};
use super::fake::Fake;
use super::rules::{
    Reconcile, Sent, SongInfo, SonosQueue, Status, Transport, Verdict, can_play_direct, conversion,
    didl, didl_title, next_for_sonos, queue_window, verdict_queue, verdict_single, window_range,
};
use super::soap::{Request, Service, SonosError, format_time, parse_reply, parse_time};
use super::topology::{
    Description, Group, LeavePlan, Row, Speaker, SpeakerKind, base_of, leave_plan, parse_groups,
    speakers,
};
use super::volume::{STEP, group_average, scaled, stepped};
use super::watch::{START_TIMEOUT, StartWatch, poll_every};
use super::xml::Node;
use crate::model::AudioFormat;

const POSITION: &str = include_str!("fixtures/getpositioninfo.xml");
const TRANSPORT: &str = include_str!("fixtures/gettransportinfo.xml");
const MEDIA: &str = include_str!("fixtures/getmediainfo.xml");
const VOLUME: &str = include_str!("fixtures/getvolume.xml");
const FAULT: &str = include_str!("fixtures/fault.xml");
const ZONES: &str = include_str!("fixtures/getzonegroupstate.xml");
const ZONES_OLD: &str = include_str!("fixtures/getzonegroupstate_alt.xml");
const DESCRIPTION: &str = include_str!("fixtures/device_description.xml");

fn track_titled(i: u64, title: &str) -> Track {
    let url = format!("http://server.example/Audio/l{i}/stream.flac?static=true&ApiKey=k");
    let song = SongInfo {
        title: title.to_owned(),
        duration: Some(180.0),
        ..SongInfo::default()
    };
    Track {
        entry: EntryId(i),
        didl: didl(&song, &url, Some("audio/flac")),
        url,
    }
}

fn track(i: u64) -> Track {
    track_titled(i, &format!("Lied {i}"))
}

fn tracks(n: u64) -> Vec<Track> {
    (0..n).map(track).collect()
}

fn fmt(codec: &str, container: &str, depth: Option<u32>, rate: Option<u32>) -> AudioFormat {
    AudioFormat {
        codec: Some(codec.into()),
        container: Some(container.into()),
        bit_depth: depth,
        sample_rate_hz: rate,
        ..AudioFormat::default()
    }
}

fn speaker(id: &str) -> Speaker {
    Speaker {
        id: id.into(),
        name: id.into(),
        base: Url::parse("http://h:1400").expect("url"),
    }
}

fn group(id: &str, names: &[&str]) -> Group {
    let members: Vec<Speaker> = names.iter().map(|n| speaker(n)).collect();
    Group {
        id: id.into(),
        coordinator: members[0].clone(),
        members,
    }
}

/// Feeds one event to the machine against the fake household, time moving on by ten seconds.
fn go(h: &Arc<Fake>, c: &mut Control, t: &mut f64, event: Event) -> Vec<Notice> {
    *t += 10.0;
    let event = match event {
        Event::Poll { .. } => Event::Poll { now: *t },
        Event::Play { .. } => Event::Play { now: *t },
        other => other,
    };
    block_on(drive(&**h, c, event, *t))
}

fn polled(notices: &[Notice]) -> (Status, Verdict, Option<EntryId>) {
    notices
        .iter()
        .find_map(|n| match n {
            Notice::Polled {
                status,
                verdict,
                entry,
            } => Some((status.clone(), *verdict, *entry)),
            _ => None,
        })
        .expect("a poll result")
}

fn client(h: &Arc<Fake>, name: &str) -> SonosClient<Fake> {
    SonosClient::new(Arc::clone(h), h.speaker(name).base)
}

// MARK: interface

#[test]
fn envelope_has_service_headers_and_escaped_values_in_order() {
    let r = calls::load("http://s/a?x=1&y=2", "<DIDL/>");
    assert_eq!(r.path(), "/MediaRenderer/AVTransport/Control");
    assert_eq!(
        r.soap_action(),
        "\"urn:schemas-upnp-org:service:AVTransport:1#SetAVTransportURI\""
    );
    assert!(r.body.contains(
        "<InstanceID>0</InstanceID><CurrentURI>http://s/a?x=1&amp;y=2</CurrentURI>\
         <CurrentURIMetaData>&lt;DIDL/&gt;</CurrentURIMetaData>"
    ));
    let http = r.http(&Url::parse("http://192.168.1.21:1400").expect("url"));
    assert_eq!(
        http.url.as_str(),
        "http://192.168.1.21:1400/MediaRenderer/AVTransport/Control"
    );
    assert_eq!(http.header("SOAPACTION"), Some(r.soap_action().as_str()));
    assert_eq!(http.method.as_str(), "POST");
    // The envelope itself is well-formed and carries the values unchanged.
    let tree = Node::parse(&r.body).expect("well-formed");
    assert_eq!(
        tree.value("CurrentURI").as_deref(),
        Some("http://s/a?x=1&y=2")
    );
    assert_eq!(tree.value("CurrentURIMetaData").as_deref(), Some("<DIDL/>"));
}

#[test]
fn replies_give_position_duration_address_and_state() {
    let p = parse_reply(POSITION.as_bytes(), 200, "GetPositionInfo").expect("position");
    assert_eq!(parse_time(p.get("RelTime").map(String::as_str)), Some(73.0));
    assert_eq!(
        parse_time(p.get("TrackDuration").map(String::as_str)),
        Some(201.0)
    );
    assert_eq!(
        p["TrackURI"],
        "https://musik.example/Audio/l2/stream.flac?static=true&ApiKey=geheim"
    );
    assert_eq!(
        didl_title(p.get("TrackMetaData").map(String::as_str)).as_deref(),
        Some("Drift & Treiben")
    );
    let t = parse_reply(TRANSPORT.as_bytes(), 200, "GetTransportInfo").expect("transport");
    assert_eq!(
        Transport::parse(t.get("CurrentTransportState").map(String::as_str)),
        Transport::Paused
    );
    let m = parse_reply(MEDIA.as_bytes(), 200, "GetMediaInfo").expect("media");
    assert_eq!(m["NextURI"], "");
    let v = parse_reply(VOLUME.as_bytes(), 200, "GetVolume").expect("volume");
    assert_eq!(v["CurrentVolume"], "23");
}

#[test]
fn faults_carry_the_upnp_code_and_716_means_the_source_is_unreachable() {
    assert_eq!(
        parse_reply(FAULT.as_bytes(), 500, "Play"),
        Err(SonosError::Refused {
            status: 500,
            upnp: Some(701)
        })
    );
    assert!(
        SonosError::Refused {
            status: 500,
            upnp: Some(716)
        }
        .source_unreachable()
    );
    assert!(
        SonosError::Refused {
            status: 500,
            upnp: Some(714)
        }
        .source_unreachable()
    );
    assert!(
        !SonosError::Refused {
            status: 500,
            upnp: Some(402)
        }
        .source_unreachable()
    );
    assert_eq!(
        parse_reply(b"kein xml", 200, "Play"),
        Err(SonosError::Unreadable)
    );
}

#[test]
fn time_reads_and_writes_for_seek() {
    assert_eq!(parse_time(Some("0:03:21")), Some(201.0));
    assert_eq!(parse_time(Some("00:00:05.500")), Some(5.5));
    assert_eq!(parse_time(Some("NOT_IMPLEMENTED")), None);
    assert_eq!(parse_time(Some("")), None);
    assert_eq!(parse_time(None), None);
    assert_eq!(format_time(3725.9), "1:02:05");
    assert_eq!(format_time(-4.0), "0:00:00");
}

#[test]
fn groups_lead_with_the_coordinator_and_skip_stereo_second_box_sub_and_boost() {
    let w = parse_reply(ZONES.as_bytes(), 200, "GetZoneGroupState").expect("zones");
    let groups = parse_groups(&w["ZoneGroupState"]);
    let names: Vec<String> = groups.iter().map(Group::name).collect();
    assert_eq!(names, ["Fernsehzimmer", "Schlafzimmer", "Wohnzimmer + 1"]);
    let living = groups.last().expect("group");
    assert_eq!(living.coordinator.id, "RINCON_000E58A0000101400");
    let members: Vec<&str> = living.members.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(members, ["Wohnzimmer", "Küche"]);
    assert_eq!(
        living.coordinator.base.as_str(),
        "http://192.168.1.21:1400/"
    );
    assert_eq!(groups[1].members.len(), 1);
    assert_eq!(groups[0].members.len(), 1);
    let all: Vec<String> = speakers(&groups).into_iter().map(|s| s.name).collect();
    assert_eq!(
        all,
        ["Fernsehzimmer", "Küche", "Schlafzimmer", "Wohnzimmer"]
    );
    // Older firmware without <ZoneGroupState> around it.
    let old = parse_reply(ZONES_OLD.as_bytes(), 200, "GetZoneGroupState").expect("old zones");
    let old_names: Vec<String> = parse_groups(&old["ZoneGroupState"])
        .iter()
        .map(Group::name)
        .collect();
    assert_eq!(old_names, names);
}

#[test]
fn rows_keep_a_group_together_pending_moves_and_the_next_one_leads() {
    let bath = group("b:1", &["Badezimmer"]);
    let kitchen = group("k:1", &["Küche"]);
    let living = group("w:1", &["Wohnzimmer"]);
    let none = BTreeMap::new();
    let ids = |rows: &[Row]| {
        rows.iter()
            .map(|r| r.speaker.id.clone())
            .collect::<Vec<_>>()
    };
    let mut rows = Row::rows(
        &[bath.clone(), kitchen.clone(), living.clone()],
        Some("Badezimmer"),
        &none,
    );
    assert_eq!(ids(&rows), ["Badezimmer", "Küche", "Wohnzimmer"]);
    assert!(rows.iter().all(|r| r.head() && r.end));
    assert_eq!(
        rows.iter().map(|r| r.ours).collect::<Vec<_>>(),
        [true, false, false]
    );

    // Living room tapped: it moves up under the bathroom at once, one card.
    let pending = BTreeMap::from([("Wohnzimmer".to_owned(), true)]);
    rows = Row::rows(
        &[bath, kitchen.clone(), living],
        Some("Badezimmer"),
        &pending,
    );
    assert_eq!(ids(&rows), ["Badezimmer", "Wohnzimmer", "Küche"]);
    assert!(rows[0].head() && !rows[0].end && !rows[1].head() && rows[1].end);
    assert_eq!(rows[0].group.name(), "Badezimmer + 1");

    // The coordinator goes: the living room leads, the bathroom stands alone.
    let both = group("b:2", &["Badezimmer", "Wohnzimmer"]);
    let leaving = BTreeMap::from([("Badezimmer".to_owned(), false)]);
    rows = Row::rows(
        &[both.clone(), kitchen.clone()],
        Some("Badezimmer"),
        &leaving,
    );
    assert_eq!(ids(&rows), ["Wohnzimmer", "Badezimmer", "Küche"]);
    assert!(rows.iter().all(|r| r.head() && r.end));
    assert_eq!(
        rows.iter()
            .find(|r| r.speaker.id == "Wohnzimmer")
            .map(|r| r.group.id.as_str()),
        Some("b:2")
    );
    assert_eq!(
        rows.iter()
            .filter(|r| r.ours)
            .map(|r| r.speaker.id.clone())
            .collect::<Vec<_>>(),
        ["Wohnzimmer"]
    );
    // Also when the player already knows the new coordinator and the groups do not.
    let after = Row::rows(&[both, kitchen], Some("Wohnzimmer"), &leaving);
    assert_eq!(after, rows);
}

#[test]
fn speaker_kind_comes_from_the_model() {
    assert_eq!(
        SpeakerKind::from_model(Some("Sonos Arc Ultra")),
        SpeakerKind::Soundbar
    );
    assert_eq!(
        SpeakerKind::from_model(Some("Sonos Amp")),
        SpeakerKind::Amplifier
    );
    assert_eq!(
        SpeakerKind::from_model(Some("Sonos Roam 2")),
        SpeakerKind::Portable
    );
    assert_eq!(
        SpeakerKind::from_model(Some("Sonos Era 100")),
        SpeakerKind::Standing
    );
    assert_eq!(SpeakerKind::from_model(None), SpeakerKind::Standing);
}

#[test]
fn description_has_id_without_uuid_room_and_model_not_the_sub_device() {
    let d = Description::parse(DESCRIPTION.as_bytes()).expect("description");
    assert_eq!(d.id, "RINCON_000E58A0000101400");
    assert_eq!(d.room, "Wohnzimmer");
    assert_eq!(d.model.as_deref(), Some("Sonos One"));
}

#[test]
fn base_of_a_location_keeps_scheme_host_and_port() {
    let base = |s| base_of(s).map(|u| u.to_string());
    assert_eq!(
        base("http://192.168.1.20:1400/xml/device_description.xml").as_deref(),
        Some("http://192.168.1.20:1400/")
    );
    assert_eq!(
        base("http://192.168.1.20/xml/x.xml").as_deref(),
        Some("http://192.168.1.20:1400/")
    );
    assert_eq!(base("nonsense"), None);
}

#[test]
fn a_coordinator_that_leaves_hands_the_group_over_first() {
    let g = group("g:1", &["A", "B", "C"]);
    assert_eq!(leave_plan(&g, "A"), LeavePlan::Delegate(speaker("B")));
    assert_eq!(leave_plan(&g, "C"), LeavePlan::Standalone);
    assert_eq!(
        leave_plan(&group("g:2", &["A"]), "A"),
        LeavePlan::Standalone
    );
}

// MARK: rules

#[test]
fn direct_for_mp3_aac_and_flac_alac_up_to_24_48_else_mp3_320() {
    let c = |f: AudioFormat| conversion(Some(&f)).map(|c| (c.codec, c.bitrate));
    assert_eq!(c(fmt("mp3", "mp3", None, None)), None);
    assert_eq!(c(fmt("aac", "m4a", None, None)), None);
    assert_eq!(c(fmt("alac", "m4a", Some(24), Some(48_000))), None);
    assert_eq!(c(fmt("flac", "flac", Some(16), Some(44_100))), None);
    assert_eq!(
        c(fmt("flac", "flac", Some(24), Some(96_000))),
        Some(("mp3".to_owned(), 320))
    );
    assert!(c(fmt("opus", "ogg", None, None)).is_some());
    assert!(c(fmt("pcm_s16le", "wav", None, None)).is_some());
    assert_eq!(conversion(None), None);
    // Only a media type: judged by it.
    let mime = |m: &str| AudioFormat {
        mime: Some(m.into()),
        ..AudioFormat::default()
    };
    assert!(can_play_direct(Some(&mime("audio/flac"))));
    assert!(!can_play_direct(Some(&mime("audio/ogg"))));
}

#[test]
fn didl_has_title_artist_album_cover_and_address_all_escaped() {
    let song = SongInfo {
        title: "Rock & Roll".into(),
        artist: Some("AC/DC".into()),
        album: Some("<Live>".into()),
        duration: Some(201.0),
        cover: Some("http://s/Items/a/Images/Primary?maxWidth=600".into()),
    };
    let text = didl(
        &song,
        "http://s/Audio/l1/stream.flac?static=true&ApiKey=k",
        Some("audio/flac"),
    );
    let tree = Node::parse(&text).expect("well-formed");
    assert_eq!(tree.value("title").as_deref(), Some("Rock & Roll"));
    assert_eq!(tree.value("creator").as_deref(), Some("AC/DC"));
    assert_eq!(tree.value("album").as_deref(), Some("<Live>"));
    assert_eq!(
        tree.value("albumArtURI").as_deref(),
        Some("http://s/Items/a/Images/Primary?maxWidth=600")
    );
    assert_eq!(
        tree.value("res").as_deref(),
        Some("http://s/Audio/l1/stream.flac?static=true&ApiKey=k")
    );
    let res = tree.find("res").expect("res");
    assert_eq!(res.attr("protocolInfo"), Some("http-get:*:audio/flac:*"));
    assert_eq!(res.attr("duration"), Some("0:03:21.000"));
    assert_eq!(
        tree.value("class").as_deref(),
        Some("object.item.audioItem.musicTrack")
    );
}

fn queue_of(n: usize, at: usize, repeat: Repeat) -> Queue {
    let items: Vec<QueueItem> = (0..n)
        .map(|i| QueueItem::new("a", format!("l{i}")))
        .collect();
    let mut q = Queue::new();
    q.set(&items, Some(at), false, &mut SplitMix64::new(1));
    q.set_repeat(repeat);
    q
}

#[test]
fn next_for_sonos_is_the_next_of_the_queue_and_with_repeat_one_the_same() {
    let id = |q: &Queue| next_for_sonos(q).map(|e| e.item.id.clone());
    assert_eq!(id(&queue_of(3, 0, Repeat::Off)).as_deref(), Some("l1"));
    assert_eq!(id(&queue_of(3, 2, Repeat::Off)), None);
    assert_eq!(id(&queue_of(3, 2, Repeat::All)).as_deref(), Some("l0"));
    let one = queue_of(3, 1, Repeat::One);
    assert_eq!(
        next_for_sonos(&one).map(|e| e.id),
        one.current().map(|e| e.id)
    );
}

fn status(track: Option<&str>, next: Option<&str>) -> Status {
    Status::new(
        Transport::Playing,
        track,
        track,
        next,
        3.0,
        Some(180.0),
        None,
    )
}

#[test]
fn verdict_single_same_advanced_foreign_empty_also_with_the_same_address_twice() {
    let sent = Sent {
        url: "http://s/1?x=%2C".into(),
        entry: EntryId(1),
        next_url: Some("http://s/2".into()),
        next_entry: Some(EntryId(2)),
    };
    assert_eq!(
        verdict_single(&status(Some("http://s/1?x=%2C"), Some("http://s/2")), &sent),
        Verdict::Same
    );
    assert_eq!(
        verdict_single(&status(Some("http://s/1?x=,"), None), &sent),
        Verdict::Same
    );
    assert_eq!(
        verdict_single(&status(Some("http://s/2"), None), &sent),
        Verdict::Advanced
    );
    assert_eq!(
        verdict_single(&status(Some("x-sonos-spotify:abc"), None), &sent),
        Verdict::Foreign
    );
    assert_eq!(verdict_single(&status(None, None), &sent), Verdict::Empty);
    let twice = Sent {
        url: "http://s/1".into(),
        entry: EntryId(1),
        next_url: Some("http://s/1".into()),
        next_entry: Some(EntryId(1)),
    };
    assert_eq!(
        verdict_single(&status(Some("http://s/1"), Some("http://s/1")), &twice),
        Verdict::Same
    );
    assert_eq!(
        verdict_single(&status(Some("http://s/1"), None), &twice),
        Verdict::Advanced
    );
}

#[test]
fn start_watch_fails_once_after_the_timeout_and_not_when_it_plays() {
    let stands = Status::new(
        Transport::Stopped,
        Some("x"),
        Some("x"),
        None,
        0.0,
        None,
        None,
    );
    let mut a = StartWatch::new();
    a.started(100.0);
    assert!(!a.failed(&stands, 103.0));
    assert!(a.failed(&stands, 100.0 + START_TIMEOUT));
    assert!(!a.failed(&stands, 130.0));
    let plays = Status::new(
        Transport::Playing,
        Some("x"),
        Some("x"),
        None,
        1.0,
        None,
        None,
    );
    let mut b = StartWatch::new();
    b.started(100.0);
    assert!(!b.failed(&plays, 102.0));
    assert!(!b.failed(&stands, 120.0));
    assert_eq!(poll_every(true), 1.0);
    assert_eq!(poll_every(false), 5.0);
}

#[test]
fn window_is_at_most_200_around_the_running_song() {
    let (range, at) = window_range(500, 300).expect("window");
    assert_eq!(range.len(), 200);
    assert_eq!(range.start + at, 300);
    assert_eq!(at, 20);
    assert_eq!(window_range(3, 2), Some((0..3, 2)));
    let q = queue_of(500, 300, Repeat::Off);
    let (entries, at) = queue_window(&q);
    assert_eq!((entries.len(), at), (200, 20));
    assert_eq!(Some(entries[at].id), q.current().map(|e| e.id));
}

#[test]
fn reconcile_nothing_append_at_the_back_or_replace_behind_the_running_song() {
    let ids = |v: &[u64]| v.iter().map(|i| EntryId(*i)).collect::<Vec<_>>();
    let q = SonosQueue {
        order: ids(&[1, 2, 3]),
        urls: vec!["a".into(), "b".into(), "c".into()],
        current: 0,
        repeat: Repeat::Off,
    };
    assert_eq!(q.reconcile(&ids(&[2, 3])), Reconcile::Nothing);
    assert_eq!(q.reconcile(&ids(&[2, 3, 4])), Reconcile::Append { from: 2 });
    assert_eq!(
        q.reconcile(&ids(&[4, 2, 3])),
        Reconcile::Replace { from: 2, count: 2 }
    );
    assert_eq!(q.reconcile(&[]), Reconcile::Replace { from: 2, count: 2 });
}

#[test]
fn verdict_queue_same_advanced_foreign_and_empty_without_a_running_address() {
    let q = SonosQueue {
        order: vec![EntryId(1), EntryId(2)],
        urls: vec!["http://s/a".into(), "http://s/b".into()],
        current: 0,
        repeat: Repeat::Off,
    };
    let at = |number: Option<i64>, track: Option<&str>, loaded: Option<&str>| {
        verdict_queue(
            &Status::new(
                Transport::Playing,
                track,
                loaded,
                None,
                5.0,
                Some(180.0),
                number,
            ),
            &q,
            "RINCON_X",
        )
    };
    let queue_uri = Some("x-rincon-queue:RINCON_X#0");
    assert_eq!(
        at(Some(1), Some("http://s/a"), queue_uri),
        (Verdict::Same, Some(0))
    );
    assert_eq!(
        at(Some(2), Some("http://s/b"), queue_uri),
        (Verdict::Advanced, Some(1))
    );
    assert_eq!(
        at(Some(2), Some("http://anders"), queue_uri).0,
        Verdict::Foreign
    );
    assert_eq!(
        at(Some(1), Some("x"), Some("x-sonos-spotify:1")).0,
        Verdict::Foreign
    );
    assert_eq!(
        at(Some(9), Some("http://s/a"), queue_uri).0,
        Verdict::Foreign
    );
    assert_eq!(at(None, None, None).0, Verdict::Empty);
    // A queue emptied by a coordinator change still reports Track 1: not "on to the next song".
    assert_eq!(at(Some(1), None, queue_uri), (Verdict::Empty, None));
}

#[test]
fn volume_steps_of_four_stay_inside_0_to_100() {
    assert_eq!(STEP, 4);
    assert_eq!(stepped(20, 1), 24);
    assert_eq!(stepped(20, -1), 16);
    assert_eq!(stepped(98, 1), 100);
    assert_eq!(stepped(2, -1), 0);
    assert_eq!(group_average(&[10, 30, 20]), Some(20));
    assert_eq!(group_average(&[]), None);
    assert_eq!(scaled(&[10, 30], 20, 40), vec![20, 60]);
    assert_eq!(scaled(&[10, 30], 0, 40), vec![40, 40]);
    assert_eq!(scaled(&[80], 20, 100), vec![100]);
}

#[test]
fn xml_reads_entities_cdata_and_comments_and_refuses_broken_documents() {
    let n = Node::parse("<?xml version=\"1.0\"?><!-- c --><a:r x:k='1 &amp; 2'><b>&lt;x&gt; &#65;&#x42;</b><c><![CDATA[<raw>]]></c><d/></a:r>")
        .expect("valid");
    assert_eq!(n.name, "r");
    assert_eq!(n.attr("k"), Some("1 & 2"));
    assert_eq!(n.value("b").as_deref(), Some("<x> AB"));
    assert_eq!(n.value("c").as_deref(), Some("<raw>"));
    assert!(n.child("d").is_some());
    for broken in [
        "",
        "kein xml",
        "<a><b></a></b>",
        "<a>",
        "<a/>junk",
        "<a>&unknown;</a>",
        "<a x=1/>",
    ] {
        assert!(Node::parse(broken).is_none(), "{broken:?}");
    }
}

#[test]
fn mock_transport_sees_the_exact_request_of_a_play() {
    let mock = MockTransport::new().route(
        "/MediaRenderer/AVTransport/Control",
        200,
        "<s:Envelope xmlns:s=\"x\"><s:Body><u:PlayResponse xmlns:u=\"y\"/></s:Body></s:Envelope>",
    );
    let base = Url::parse("http://192.168.1.21:1400").expect("url");
    assert_eq!(
        block_on(send(&mock, &base, &calls::play())),
        Ok(BTreeMap::new())
    );
    let seen: HttpRequest = mock.last_request().expect("request");
    assert_eq!(
        seen.url.as_str(),
        "http://192.168.1.21:1400/MediaRenderer/AVTransport/Control"
    );
    assert_eq!(
        seen.header("SOAPACTION"),
        Some("\"urn:schemas-upnp-org:service:AVTransport:1#Play\"")
    );
    assert_eq!(
        seen.header("Content-Type"),
        Some("text/xml; charset=\"utf-8\"")
    );
    assert!(
        String::from_utf8_lossy(seen.body.as_deref().unwrap_or(&[])).contains("<Speed>1</Speed>")
    );
    assert_eq!(seen.timeout, Some(std::time::Duration::from_secs(4)));
}

// MARK: the run against a fake household

#[test]
fn load_play_pause_seek_goes_on_by_itself_and_the_next_is_pulled_after() {
    let h = Arc::new(Fake::new(&["Wohnzimmer"]));
    let wohn = h.speaker("Wohnzimmer");
    let (mut c, mut t) = (Control::new(), 0.0);
    go(
        &h,
        &mut c,
        &mut t,
        Event::Take(Take::load(wohn, track(0), Some(track(1)), 42.0, true)),
    );
    let z = h.state("Wohnzimmer");
    assert_eq!(z.state, "PLAYING");
    assert!(z.url.contains("/Audio/l0/") && z.next.contains("/Audio/l1/"));
    assert_eq!(z.pos, 42.0);
    assert_eq!(didl_title(Some(&z.meta)).as_deref(), Some("Lied 0"));
    assert_eq!(
        h.actions()[..5],
        [
            "SetPlayMode",
            "SetAVTransportURI",
            "SetNextAVTransportURI",
            "Seek",
            "Play"
        ]
    );

    let (s, v, _) = polled(&go(&h, &mut c, &mut t, Event::Poll { now: 0.0 }));
    assert_eq!((v, s.running(), s.position), (Verdict::Same, true, 42.0));

    go(&h, &mut c, &mut t, Event::Pause);
    assert_eq!(h.state("Wohnzimmer").state, "PAUSED_PLAYBACK");
    go(&h, &mut c, &mut t, Event::Seek(90.0));
    assert_eq!(h.state("Wohnzimmer").pos, 90.0);
    go(&h, &mut c, &mut t, Event::Play { now: 0.0 });

    // The song is over: Sonos goes to the next, we move up.
    h.song_ends("Wohnzimmer");
    let (_, v, entry) = polled(&go(&h, &mut c, &mut t, Event::Poll { now: 0.0 }));
    assert_eq!((v, entry), (Verdict::Advanced, Some(EntryId(1))));
    let follow = Event::Follow {
        current: EntryId(1),
        upcoming: vec![],
        next: Some(track(2)),
        repeat: Repeat::Off,
    };
    go(&h, &mut c, &mut t, follow.clone());
    let z = h.state("Wohnzimmer");
    assert!(z.url.contains("/Audio/l1/") && z.next.contains("/Audio/l2/"));
    let (_, v, entry) = polled(&go(&h, &mut c, &mut t, Event::Poll { now: 0.0 }));
    assert_eq!((v, entry), (Verdict::Same, Some(EntryId(1))));

    // The same next once more sends nothing.
    let before = h.actions().len();
    go(&h, &mut c, &mut t, follow);
    assert_eq!(h.actions().len(), before);

    // At the end of the queue: no next, it stops.
    go(
        &h,
        &mut c,
        &mut t,
        Event::Take(Take::load(
            h.speaker("Wohnzimmer"),
            track(2),
            None,
            0.0,
            true,
        )),
    );
    assert_eq!(h.state("Wohnzimmer").next, "");
    h.song_ends("Wohnzimmer");
    let (s, v, _) = polled(&go(&h, &mut c, &mut t, Event::Poll { now: 0.0 }));
    assert_eq!((v, s.running()), (Verdict::Empty, false));
}

#[test]
fn someone_else_takes_over_is_foreign_and_the_second_time_it_is_let_go() {
    let h = Arc::new(Fake::new(&["Küche"]));
    let (mut c, mut t) = (Control::new(), 0.0);
    go(
        &h,
        &mut c,
        &mut t,
        Event::Take(Take::load(h.speaker("Küche"), track(0), None, 0.0, true)),
    );
    h.foreign_play("Küche");
    let (_, v, _) = polled(&go(&h, &mut c, &mut t, Event::Poll { now: 0.0 }));
    assert_eq!(v, Verdict::Foreign);
    let n = go(&h, &mut c, &mut t, Event::Poll { now: 0.0 });
    assert!(n.contains(&Notice::Lost(Loss::Foreign)));
    assert!(c.link().is_none());
}

#[test]
fn an_address_it_cannot_reach_it_stands_and_the_start_watch_says_so() {
    let h = Arc::new(Fake::new(&["Bad"]));
    let (mut c, mut t) = (Control::new(), 0.0);
    let bad = Track {
        entry: EntryId(0),
        url: "http://unerreichbar.local/a.flac".into(),
        didl: String::new(),
    };
    go(
        &h,
        &mut c,
        &mut t,
        Event::Take(Take::load(h.speaker("Bad"), bad, None, 0.0, true)),
    );
    // The watch started with the answer to `Play`; 13 s later it is still not playing.
    t += 13.0;
    let n = block_on(drive(&*h, &mut c, Event::Poll { now: t }, t));
    assert!(n.contains(&Notice::StartFailed), "{n:?}");
}

#[test]
fn volume_of_one_speaker_and_of_the_group() {
    let h = Arc::new(Fake::new(&["Wohnzimmer", "Küche"]));
    let (wohn, kitchen) = (client(&h, "Wohnzimmer"), client(&h, "Küche"));
    block_on(async {
        wohn.set_volume(35).await.expect("set");
        assert_eq!(wohn.volume().await, Ok(35));
        wohn.set_volume(140).await.expect("set");
        assert_eq!(wohn.volume().await, Ok(100));
        kitchen.join(&h.id("Wohnzimmer")).await.expect("join");
        wohn.set_group_volume(30).await.expect("group");
        assert_eq!(wohn.group_volume().await, Ok(30));
        assert_eq!(kitchen.volume().await, Ok(30));
    });
    assert!(h.actions().contains(&"SnapshotGroupVolume".to_owned()));
}

#[test]
fn grouping_join_leave_and_the_coordinator_goes_while_it_plays() {
    let h = Arc::new(Fake::new(&["Wohnzimmer", "Küche", "Bad"]));
    let (wohn, kitchen, bad) = (
        client(&h, "Wohnzimmer"),
        client(&h, "Küche"),
        client(&h, "Bad"),
    );
    block_on(async {
        assert_eq!(wohn.groups().await.expect("groups").len(), 3);
        assert_eq!(
            wohn.description().await.expect("description").room,
            "Wohnzimmer"
        );
        kitchen.join(&h.id("Wohnzimmer")).await.expect("join");
        bad.join(&h.id("Wohnzimmer")).await.expect("join");
        let groups = bad.groups().await.expect("groups");
        assert_eq!(
            groups.iter().map(Group::name).collect::<Vec<_>>(),
            ["Wohnzimmer + 2"]
        );
        let members: Vec<&str> = groups[0].members.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(members, ["Wohnzimmer", "Bad", "Küche"]);
        // One member leaves.
        bad.standalone().await.expect("alone");
        let names: Vec<String> = wohn
            .groups()
            .await
            .expect("groups")
            .iter()
            .map(Group::name)
            .collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"Bad".to_owned()) && names.contains(&"Wohnzimmer + 1".to_owned()));
    });
    // The coordinator goes while it runs: the kitchen plays on.
    let (mut c, mut t) = (Control::new(), 0.0);
    go(
        &h,
        &mut c,
        &mut t,
        Event::Take(Take::load(
            h.speaker("Wohnzimmer"),
            track(0),
            None,
            10.0,
            true,
        )),
    );
    block_on(wohn.standalone()).expect("alone");
    let names: Vec<String> = block_on(wohn.groups())
        .expect("groups")
        .iter()
        .map(Group::name)
        .collect();
    assert_eq!(names.len(), 3);
    assert_eq!(h.state("Küche").state, "PLAYING");
    assert!(h.state("Küche").url.contains("/Audio/l0/"));
    assert_eq!(h.state("Wohnzimmer").state, "STOPPED");
}

#[test]
fn hand_back_paused_at_1_23_stays_paused_playing_goes_on_and_foreign_is_left_alone() {
    let h = Arc::new(Fake::new(&["Wohnzimmer"]));
    let (mut c, mut t) = (Control::new(), 0.0);
    let take = Take::new(
        h.speaker("Wohnzimmer"),
        &tracks(3),
        1,
        0.0,
        true,
        Repeat::Off,
    );
    go(&h, &mut c, &mut t, Event::Take(take));
    go(&h, &mut c, &mut t, Event::Seek(83.0));
    go(&h, &mut c, &mut t, Event::Pause);

    let n = go(&h, &mut c, &mut t, Event::HandBack);
    assert!(
        n.contains(&Notice::HandedBack {
            entry: Some(EntryId(1)),
            position: 83.0,
            was_playing: false
        }),
        "{n:?}"
    );
    assert_eq!(h.state("Wohnzimmer").state, "PAUSED_PLAYBACK");

    // Playing, past an hour ("1:02:05"): it goes on here, over there it stands.
    go(&h, &mut c, &mut t, Event::Seek(3725.0));
    go(&h, &mut c, &mut t, Event::Play { now: 0.0 });
    let n = go(&h, &mut c, &mut t, Event::HandBack);
    assert!(
        n.contains(&Notice::HandedBack {
            entry: Some(EntryId(1)),
            position: 3725.0,
            was_playing: true
        }),
        "{n:?}"
    );
    assert_eq!(h.state("Wohnzimmer").state, "PAUSED_PLAYBACK");

    // Something else plays there: nothing of ours, and the foreign music goes on.
    h.foreign_play("Wohnzimmer");
    let n = go(&h, &mut c, &mut t, Event::HandBack);
    assert!(n.contains(&Notice::NotOurs));
    assert_eq!(h.state("Wohnzimmer").state, "PLAYING");
}

#[test]
fn the_coordinator_goes_the_group_is_handed_over_and_song_position_and_queue_move_along() {
    let h = Arc::new(Fake::new(&["Badezimmer", "Wohnzimmer"]));
    let (mut c, mut t) = (Control::new(), 0.0);
    let take = Take::new(
        h.speaker("Badezimmer"),
        &tracks(4),
        2,
        50.0,
        true,
        Repeat::All,
    );
    go(&h, &mut c, &mut t, Event::Take(take));
    let wohn = client(&h, "Wohnzimmer");
    block_on(wohn.join(&h.id("Badezimmer"))).expect("join");
    let names = |h: &Arc<Fake>| -> Vec<String> {
        block_on(client(h, "Wohnzimmer").groups())
            .expect("groups")
            .iter()
            .map(Group::name)
            .collect()
    };
    assert_eq!(names(&h), ["Badezimmer + 1"]);

    let queue = match c.link().map(|l| l.mode.clone()) {
        Some(Mode::Queue(q)) => q,
        other => panic!("queue expected, got {other:?}"),
    };
    let n = go(
        &h,
        &mut c,
        &mut t,
        Event::Delegate {
            to: h.speaker("Wohnzimmer"),
        },
    );
    assert!(n.contains(&Notice::CoordinatorChanged(h.speaker("Wohnzimmer"))));
    let mut after = names(&h);
    after.sort();
    assert_eq!(after, ["Badezimmer", "Wohnzimmer"]);
    let z = h.state("Wohnzimmer");
    assert_eq!(
        (z.state.as_str(), z.number, z.mode.as_str()),
        ("PLAYING", 3, "REPEAT_ALL")
    );
    assert_eq!(h.state("Badezimmer").state, "STOPPED");
    assert_eq!(
        c.coordinator().map(|s| s.id.clone()),
        Some(h.id("Wohnzimmer"))
    );

    let (s, v, entry) = polled(&go(&h, &mut c, &mut t, Event::Poll { now: 0.0 }));
    assert_eq!(
        (v, entry, s.position),
        (Verdict::Same, Some(EntryId(2)), 50.0)
    );

    // The one that left reports Track 1 without a song: that is no "on".
    let old = block_on(client(&h, "Badezimmer").status()).expect("status");
    let (verdict, index) = verdict_queue(&old, &queue, &h.id("Badezimmer"));
    assert_ne!(verdict, Verdict::Advanced);
    assert_eq!(index, None);
}

#[test]
fn it_plays_the_whole_queue_without_the_phone_and_the_poll_reads_song_and_position_back() {
    let h = Arc::new(Fake::new(&["Wohnzimmer"]));
    let (mut c, mut t) = (Control::new(), 0.0);
    let take = Take::new(
        h.speaker("Wohnzimmer"),
        &tracks(4),
        1,
        30.0,
        true,
        Repeat::Off,
    );
    let n = go(&h, &mut c, &mut t, Event::Take(take));
    assert!(n.contains(&Notice::TakenOver { with_queue: true }));
    assert!(c.with_queue());
    let z = h.state("Wohnzimmer");
    assert_eq!(z.queue.len(), 4);
    let titles: Vec<_> = z
        .queue
        .iter()
        .map(|q| didl_title(Some(&q.1)).unwrap_or_default())
        .collect();
    assert_eq!(titles, ["Lied 0", "Lied 1", "Lied 2", "Lied 3"]);
    assert_eq!(z.url, format!("x-rincon-queue:{}#0", h.id("Wohnzimmer")));
    assert_eq!((z.number, z.pos, z.state.as_str()), (2, 30.0, "PLAYING"));

    // The phone sleeps: no command, it goes on.
    let commands = h.actions().len();
    h.song_ends("Wohnzimmer");
    h.song_ends("Wohnzimmer");
    h.run_on("Wohnzimmer", 42.0);
    assert_eq!(h.actions().len(), commands);
    assert_eq!(h.state("Wohnzimmer").number, 4);

    // Back in the app: the poll reads it back.
    let (s, v, entry) = polled(&go(&h, &mut c, &mut t, Event::Poll { now: 0.0 }));
    assert_eq!(
        (v, entry, s.position, s.running()),
        (Verdict::Advanced, Some(EntryId(3)), 42.0, true)
    );
    h.song_ends("Wohnzimmer");
    assert_eq!(h.state("Wohnzimmer").state, "STOPPED");
}

#[test]
fn changes_here_replace_behind_the_running_song_or_append_and_the_running_one_plays_on() {
    let h = Arc::new(Fake::new(&["Küche"]));
    let (mut c, mut t) = (Control::new(), 0.0);
    go(
        &h,
        &mut c,
        &mut t,
        Event::Take(Take::new(
            h.speaker("Küche"),
            &tracks(3),
            0,
            0.0,
            true,
            Repeat::Off,
        )),
    );
    h.run_on("Küche", 50.0);
    let titles = |h: &Arc<Fake>| -> Vec<String> {
        h.state("Küche")
            .queue
            .iter()
            .map(|q| didl_title(Some(&q.1)).unwrap_or_default())
            .collect()
    };

    // "Play next": replaces behind the running song.
    let mut upcoming = vec![track_titled(100, "Neu"), track(1), track(2)];
    let follow = |upcoming: &Vec<Track>, repeat| Event::Follow {
        current: EntryId(0),
        upcoming: upcoming.clone(),
        next: None,
        repeat,
    };
    go(&h, &mut c, &mut t, follow(&upcoming, Repeat::Off));
    assert_eq!(titles(&h), ["Lied 0", "Neu", "Lied 1", "Lied 2"]);
    let z = h.state("Küche");
    assert_eq!((z.number, z.pos, z.state.as_str()), (1, 50.0, "PLAYING"));

    // "Add to the end": only appends.
    let before = h.actions().len();
    upcoming.push(track_titled(101, "Ende"));
    go(&h, &mut c, &mut t, follow(&upcoming, Repeat::Off));
    assert!(!h.actions()[before..].contains(&"RemoveTrackRangeFromQueue".to_owned()));
    assert_eq!(h.state("Küche").queue.len(), 5);

    // Repeating Sonos does itself: one song stays one song.
    go(&h, &mut c, &mut t, follow(&upcoming, Repeat::One));
    assert_eq!(h.state("Küche").mode, "REPEAT_ONE");
    h.song_ends("Küche");
    assert_eq!(h.state("Küche").number, 1);

    // Choose a song of the queue: only jump.
    let n = go(
        &h,
        &mut c,
        &mut t,
        Event::Jump {
            entry: EntryId(1),
            position: 0.0,
            play: true,
        },
    );
    assert!(!n.iter().any(|n| matches!(n, Notice::NotInQueue(_))));
    let z = h.state("Küche");
    assert_eq!(z.number, 3);
    assert_eq!(didl_title(Some(&z.queue[2].1)).as_deref(), Some("Lied 1"));
    let n = go(
        &h,
        &mut c,
        &mut t,
        Event::Jump {
            entry: EntryId(999),
            position: 0.0,
            play: true,
        },
    );
    assert_eq!(n, vec![Notice::NotInQueue(EntryId(999))]);
}

#[test]
fn without_a_queue_it_falls_back_to_the_running_song_and_the_next_one_single() {
    let h = Arc::new(Fake::new(&["Bad"]));
    h.without_queue();
    let (mut c, mut t) = (Control::new(), 0.0);
    let n = go(
        &h,
        &mut c,
        &mut t,
        Event::Take(Take::new(
            h.speaker("Bad"),
            &tracks(3),
            0,
            0.0,
            true,
            Repeat::Off,
        )),
    );
    assert!(
        n.contains(&Notice::TakenOver { with_queue: false }),
        "{n:?}"
    );
    assert!(!c.with_queue());
    let z = h.state("Bad");
    assert!(z.url.contains("/Audio/l0/") && z.next.contains("/Audio/l1/"));
    assert_eq!(z.state, "PLAYING");
}

#[test]
fn with_a_queue_something_else_started_is_foreign() {
    let h = Arc::new(Fake::new(&["Flur"]));
    let (mut c, mut t) = (Control::new(), 0.0);
    go(
        &h,
        &mut c,
        &mut t,
        Event::Take(Take::new(
            h.speaker("Flur"),
            &tracks(2),
            0,
            0.0,
            true,
            Repeat::Off,
        )),
    );
    h.foreign_play("Flur");
    let (_, v, _) = polled(&go(&h, &mut c, &mut t, Event::Poll { now: 0.0 }));
    assert_eq!(v, Verdict::Foreign);
}

#[test]
fn songs_go_in_batches_of_16_and_the_window_is_200_around_the_running_song() {
    let h = Arc::new(Fake::new(&["Wohnzimmer"]));
    let (mut c, mut t) = (Control::new(), 0.0);
    go(
        &h,
        &mut c,
        &mut t,
        Event::Take(Take::new(
            h.speaker("Wohnzimmer"),
            &tracks(20),
            0,
            0.0,
            false,
            Repeat::Off,
        )),
    );
    let adds = h
        .actions()
        .iter()
        .filter(|a| *a == "AddMultipleURIsToQueue")
        .count();
    assert_eq!(adds, 2);
    assert_eq!(h.state("Wohnzimmer").queue.len(), 20);

    go(
        &h,
        &mut c,
        &mut t,
        Event::Take(Take::new(
            h.speaker("Wohnzimmer"),
            &tracks(500),
            300,
            0.0,
            false,
            Repeat::Off,
        )),
    );
    let z = h.state("Wohnzimmer");
    assert_eq!((z.queue.len(), z.number), (200, 21));
    assert_eq!(
        didl_title(Some(&z.queue[20].1)).as_deref(),
        Some("Lied 300")
    );
}

#[test]
fn the_queue_over_there_never_grows_past_200_when_it_is_refilled_at_the_back() {
    let h = Arc::new(Fake::new(&["Wohnzimmer"]));
    let (mut c, mut t) = (Control::new(), 0.0);
    go(
        &h,
        &mut c,
        &mut t,
        Event::Take(Take::new(
            h.speaker("Wohnzimmer"),
            &tracks(500),
            300,
            0.0,
            true,
            Repeat::Off,
        )),
    );
    // The speaker played on to song 340; our queue now wants 200 songs behind song 340.
    for _ in 0..20 {
        h.song_ends("Wohnzimmer");
    }
    let (_, v, entry) = polled(&go(&h, &mut c, &mut t, Event::Poll { now: 0.0 }));
    assert_eq!((v, entry), (Verdict::Advanced, Some(EntryId(320))));
    let upcoming: Vec<Track> = (321..520).map(track).collect();
    go(
        &h,
        &mut c,
        &mut t,
        Event::Follow {
            current: EntryId(320),
            upcoming,
            next: None,
            repeat: Repeat::Off,
        },
    );
    let z = h.state("Wohnzimmer");
    assert!(z.queue.len() <= 200, "{}", z.queue.len());
    assert_eq!(
        didl_title(Some(&z.queue[z.number - 1].1)).as_deref(),
        Some("Lied 320")
    );
    assert_eq!(
        didl_title(Some(&z.queue[z.queue.len() - 1].1)).as_deref(),
        Some("Lied 519")
    );
}

#[test]
fn one_call_at_a_time_events_wait_their_turn_and_a_poll_in_between_is_dropped() {
    let h = Arc::new(Fake::new(&["Wohnzimmer"]));
    let mut c = Control::new();
    let first = c.handle(Event::Take(Take::new(
        h.speaker("Wohnzimmer"),
        &tracks(2),
        0,
        0.0,
        true,
        Repeat::Off,
    )));
    assert!(matches!(first.as_slice(), [Command::Send { .. }]));
    assert!(c.busy());
    assert!(c.handle(Event::Play { now: 0.0 }).is_empty());
    assert!(c.handle(Event::Poll { now: 100.0 }).is_empty());
    // A late answer with a wrong token changes nothing.
    assert!(
        c.handle(Event::Answer {
            token: 999,
            result: Ok(BTreeMap::new()),
            now: 1.0
        })
        .is_empty()
    );
    assert!(c.busy());
}

struct Down;

impl HttpTransport for Down {
    async fn send(&self, _: HttpRequest) -> Result<HttpResponse, ErrorKind> {
        Err(ErrorKind::Transport(swiftly_net::TransportReason::Other(
            "down".into(),
        )))
    }
}

#[test]
fn three_missed_polls_in_a_row_and_the_speaker_is_gone() {
    let h = Arc::new(Fake::new(&["Wohnzimmer"]));
    let (mut c, mut t) = (Control::new(), 0.0);
    go(
        &h,
        &mut c,
        &mut t,
        Event::Take(Take::load(
            h.speaker("Wohnzimmer"),
            track(0),
            None,
            0.0,
            false,
        )),
    );
    for round in 1..=3 {
        t += 10.0;
        let n = block_on(drive(&Down, &mut c, Event::Poll { now: t }, t));
        assert_eq!(
            n.contains(&Notice::Lost(Loss::Gone)),
            round == 3,
            "round {round}"
        );
    }
    assert!(c.link().is_none());
}

// MARK: property test

#[derive(Debug, Clone)]
enum Op {
    Take {
        group: usize,
        songs: usize,
        at: usize,
        play: bool,
        repeat: u8,
    },
    Play,
    Pause,
    Stop,
    Seek(u32),
    Jump(usize),
    Follow {
        extra: usize,
        replace: bool,
        repeat: u8,
    },
    Poll,
    HandBack,
    Delegate,
    Release,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (0usize..4, 0usize..600, 0usize..700, any::<bool>(), 0u8..3)
            .prop_map(|(group, songs, at, play, repeat)| Op::Take { group, songs, at, play, repeat }),
        1 => Just(Op::Play),
        1 => Just(Op::Pause),
        1 => Just(Op::Stop),
        1 => (0u32..4000).prop_map(Op::Seek),
        2 => (0usize..700).prop_map(Op::Jump),
        3 => (0usize..250, any::<bool>(), 0u8..3).prop_map(|(extra, replace, repeat)| Op::Follow { extra, replace, repeat }),
        2 => Just(Op::Poll),
        1 => Just(Op::HandBack),
        2 => Just(Op::Delegate),
        1 => Just(Op::Release),
    ]
}

fn repeat_of(n: u8) -> Repeat {
    [Repeat::Off, Repeat::All, Repeat::One][usize::from(n % 3)]
}

/// The household as the test knows it, and what the machine did to it.
struct Harness {
    /// The group that holds our music: coordinator first.
    members: Option<Vec<Speaker>>,
    queue_len: usize,
    now: f64,
    fails: VecDeque<u8>,
}

impl Harness {
    fn answer(&mut self, request: &Request) -> Result<BTreeMap<String, String>, SonosError> {
        // About one call in ten fails, with a different error each time.
        match self.fails.pop_front().unwrap_or(1) {
            0 => return Err(SonosError::Unreachable),
            1 if self.fails.len().is_multiple_of(7) => {
                return Err(SonosError::Refused {
                    status: 500,
                    upnp: Some(800),
                });
            }
            _ => {}
        }
        match request.action.as_str() {
            "RemoveAllTracksFromQueue" => self.queue_len = 0,
            "AddMultipleURIsToQueue" => {
                self.queue_len += request
                    .arg("NumberOfURIs")
                    .and_then(|n| n.parse::<usize>().ok())
                    .unwrap_or(0);
            }
            "AddURIToQueue" => self.queue_len += 1,
            "RemoveTrackRangeFromQueue" => {
                let n = request
                    .arg("NumberOfTracks")
                    .and_then(|n| n.parse::<usize>().ok())
                    .unwrap_or(0);
                self.queue_len = self.queue_len.saturating_sub(n);
            }
            _ => {}
        }
        Ok(BTreeMap::new())
    }

    fn run(&mut self, c: &mut Control, event: Event) -> Result<(), TestCaseError> {
        let mut work: VecDeque<Command> = c.handle(event).into();
        while let Some(command) = work.pop_front() {
            match command {
                Command::Tell(Notice::CoordinatorChanged(to)) => {
                    if let Some(m) = &mut self.members {
                        m.retain(|s| s.id != to.id);
                        m.insert(0, to);
                        // The old coordinator stands alone now.
                        if m.len() > 1 {
                            m.remove(1);
                        }
                    }
                }
                Command::Tell(Notice::Lost(_)) => self.members = None,
                Command::Tell(_) => {}
                Command::Send { token, to, request } => {
                    if request.is_playback() {
                        let expected = self.members.as_ref().and_then(|m| m.first());
                        prop_assert_eq!(
                            Some(&to.id),
                            expected.map(|s| &s.id),
                            "{} went to a non-coordinator",
                            request.action
                        );
                    }
                    let result = self.answer(&request);
                    prop_assert!(
                        self.queue_len <= 200,
                        "queue of {} after {}",
                        self.queue_len,
                        request.action
                    );
                    work.extend(c.handle(Event::Answer {
                        token,
                        result,
                        now: self.now,
                    }));
                }
            }
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn never_sends_to_a_non_coordinator_and_the_queue_never_passes_200(
        sizes in prop::collection::vec(1usize..4, 1..5),
        ops in prop::collection::vec(op(), 1..40),
        fails in prop::collection::vec(0u8..12, 400),
    ) {
        let mut next = 0;
        let groups: Vec<Vec<Speaker>> = sizes.iter().map(|n| {
            (0..*n).map(|_| { next += 1; speaker(&format!("RINCON_{next}")) }).collect()
        }).collect();
        let mut h = Harness { members: None, queue_len: 0, now: 0.0, fails: fails.into() };
        let mut c = Control::new();
        for op in ops {
            h.now += 3.0;
            let event = match op {
                Op::Take { group, songs, at, play, repeat } => {
                    let g = groups[group % groups.len()].clone();
                    let take = Take::new(g[0].clone(), &tracks(songs as u64), at, 0.0, play, repeat_of(repeat));
                    h.members = Some(g);
                    h.queue_len = 0;
                    Event::Take(take)
                }
                Op::Play => Event::Play { now: h.now },
                Op::Pause => Event::Pause,
                Op::Stop => Event::Stop,
                Op::Seek(s) => Event::Seek(f64::from(s)),
                Op::Jump(i) => Event::Jump { entry: EntryId(i as u64), position: 0.0, play: true },
                Op::Follow { extra, replace, repeat } => {
                    let (current, mut upcoming) = match c.link().map(|l| &l.mode) {
                        Some(Mode::Queue(q)) => (
                            q.entry().unwrap_or(EntryId(0)),
                            q.upcoming().iter().map(|e| track(e.0)).collect::<Vec<_>>(),
                        ),
                        _ => (EntryId(0), Vec::new()),
                    };
                    if replace { upcoming.reverse(); }
                    upcoming.extend((0..extra as u64).map(|k| track(10_000 + k)));
                    Event::Follow { current, upcoming, next: Some(track(7)), repeat: repeat_of(repeat) }
                }
                Op::Poll => Event::Poll { now: h.now },
                Op::HandBack => Event::HandBack,
                Op::Release => { h.members = None; Event::Release }
                Op::Delegate => {
                    let to = h.members.as_ref().and_then(|m| m.get(1).cloned());
                    match to {
                        Some(to) => Event::Delegate { to },
                        None => Event::Pause,
                    }
                }
            };
            h.run(&mut c, event)?;
        }
    }
}

#[test]
fn request_is_playback_only_for_transport_and_queue_calls() {
    assert!(calls::play().is_playback());
    assert!(calls::seek_track(3).is_playback());
    assert!(calls::select_queue("RINCON_X").is_playback());
    assert!(calls::delegate("RINCON_Y").is_playback());
    assert!(!calls::join("RINCON_X").is_playback());
    assert!(!calls::standalone().is_playback());
    assert!(!calls::set_volume(10).is_playback());
    assert!(!Request::new(Service::ZoneGroupTopology, "GetZoneGroupState", &[]).is_playback());
}
