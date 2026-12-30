//! "Abspielen auf": the rows of the list, the song of another device, and the line to the server.

use std::cell::RefCell;
use std::sync::mpsc;

use swiftly_l10n::{Arg, t_args, tr};
use swiftly_music::model::ArtistRef;
use swiftly_music_desktop::connect::{
    Act, GIVE_UP_MS, Look, Row, SEARCH_AFTER_MS, Said, Way, follow, heard, moving, rows, way, words,
};
use swiftly_music_vm as vm;

fn row(session: &str, role: vm::DeviceRole, kind: vm::DeviceKind) -> vm::DeviceRow {
    vm::DeviceRow {
        session: session.to_owned(),
        label: format!("Device {session}"),
        role,
        kind,
        active: false,
        playing: false,
        song: None,
        artist: None,
        cover: None,
    }
}

fn this(active: bool) -> vm::DeviceRow {
    vm::DeviceRow {
        active,
        ..row("", vm::DeviceRole::ThisDevice, vm::DeviceKind::Unknown)
    }
}

fn devices(control: vm::ControlKind, list: Vec<vm::DeviceRow>) -> vm::DevicesPart {
    vm::DevicesPart {
        control,
        devices: list,
        saved_queue: None,
        playing_elsewhere: Vec::new(),
        unreachable: false,
    }
}

fn output(state: vm::OutputState) -> vm::OutputPart {
    vm::OutputPart {
        state,
        this_device: "Desk".to_owned(),
        control: vm::ControlKind::Full,
        volume: None,
    }
}

fn look(open_ms: f64) -> Look {
    Look {
        online: true,
        answered: false,
        open_ms,
        connect: true,
    }
}

#[test]
fn without_swiftly_connect_only_this_computer_and_the_speakers_stand() {
    let alone = devices(vm::ControlKind::None, vec![this(true)]);
    let off = Look {
        connect: false,
        ..look(GIVE_UP_MS)
    };
    let here = output(vm::OutputState::ThisDevice);
    assert_eq!(labels(&rows(&alone, &here, off)), [tr("Dieser Computer")]);
}

fn labels(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|r| r.label.as_str()).collect()
}

#[test]
fn a_quick_answer_shows_no_search() {
    let alone = devices(vm::ControlKind::Full, vec![this(true)]);
    let here = output(vm::OutputState::ThisDevice);
    let at = |ms| rows(&alone, &here, look(ms));
    assert_eq!(labels(&at(0.0)), [tr("Dieser Computer")]);
    let searches = tr("Sucht weitere Geräte …");
    assert_eq!(
        labels(&at(SEARCH_AFTER_MS)),
        [tr("Dieser Computer"), searches]
    );
    let none = tr("Keine anderen Geräte gefunden.");
    assert_eq!(labels(&at(GIVE_UP_MS)), [tr("Dieser Computer"), none]);
    // An answer without another device is an answer.
    let answered = Look {
        answered: true,
        ..look(0.0)
    };
    assert_eq!(
        labels(&rows(&alone, &here, answered)),
        [tr("Dieser Computer"), none]
    );
}

#[test]
fn a_device_says_what_it_is_or_what_it_plays() {
    use vm::{DeviceKind as K, DeviceRole as R};
    let browser = vm::DeviceRow {
        playing: true,
        song: Some("Song".to_owned()),
        ..row("b", R::Other, K::Computer)
    };
    let list = devices(
        vm::ControlKind::Full,
        vec![this(true), row("a", R::SwiftlyMusic, K::Computer), browser],
    );
    let shown = rows(&list, &output(vm::OutputState::ThisDevice), look(0.0));
    assert_eq!(shown.len(), 3);
    assert!(shown[0].active);
    assert_eq!(shown[0].act, Act::Close);
    assert_eq!(shown[1].detail.as_deref(), Some("Swiftly Music"));
    assert_eq!(shown[1].glyph, Some("laptop"));
    assert_eq!(shown[1].act, Act::On("a".to_owned()));
    let plays = t_args("Spielt gerade · %@", &[Arg::Str("Song".to_owned())]);
    assert_eq!(shown[2].detail, Some(plays));
    assert_eq!(shown[2].glyph, Some("monitor"));
}

#[test]
fn the_device_the_sound_goes_to_is_busy() {
    let there = row("a", vm::DeviceRole::SwiftlyMusic, vm::DeviceKind::Phone);
    let state = vm::OutputState::Switching {
        name: there.label.clone(),
    };
    assert!(moving(&state));
    let list = devices(vm::ControlKind::Full, vec![this(true), there]);
    let shown = rows(&list, &output(state), look(0.0));
    assert!(shown[1].busy && !shown[1].active);

    let playing = vm::DeviceRow {
        active: true,
        ..row("a", vm::DeviceRole::SwiftlyMusic, vm::DeviceKind::Phone)
    };
    let list = devices(vm::ControlKind::Full, vec![this(false), playing]);
    let away = vm::OutputState::Remote {
        session: "a".to_owned(),
        name: "Device a".to_owned(),
        kind: vm::DeviceKind::Phone,
    };
    assert!(!moving(&away));
    let shown = rows(&list, &output(away), look(0.0));
    assert_eq!(shown[0].act, Act::Here);
    assert_eq!(shown[1].act, Act::Close);
    assert!(shown[1].active);
}

#[test]
fn without_an_answer_the_list_offers_another_try() {
    let mut list = devices(vm::ControlKind::Full, vec![this(true)]);
    let here = output(vm::OutputState::ThisDevice);
    let offline = Look {
        online: false,
        ..look(0.0)
    };
    let again = tr("Erneut versuchen");
    let shown = rows(&list, &here, offline);
    assert_eq!(
        labels(&shown),
        [tr("Dieser Computer"), tr("Du bist offline."), again]
    );
    assert_eq!(shown[2].act, Act::Again);
    list.unreachable = true;
    let silent = tr("Der Server antwortet nicht.");
    assert_eq!(
        labels(&rows(&list, &here, look(0.0))),
        [tr("Dieser Computer"), silent, again]
    );
}

#[test]
fn navidrome_offers_the_queue_it_kept() {
    let mut list = devices(vm::ControlKind::SharedQueue, vec![this(true)]);
    list.playing_elsewhere.push(vm::ElsewherePlaying {
        client: String::new(),
        song: "Song".to_owned(),
        minutes_ago: 0,
    });
    list.saved_queue = Some(vm::SavedQueueOffer {
        song: "Kept".to_owned(),
        count: 12,
        position: 3.0,
    });
    let shown = rows(&list, &output(vm::OutputState::ThisDevice), look(0.0));
    assert_eq!(
        labels(&shown),
        [
            tr("Dieser Computer"),
            tr("Ein anderes Gerät"),
            tr("Hier weiterhören"),
            tr("Navidrome gibt nur die Warteschlange weiter."),
        ]
    );
    assert_eq!(shown[1].act, Act::Nothing);
    assert_eq!(shown[2].act, Act::TakeOver);
    let detail = shown[2].detail.as_deref().unwrap_or_default();
    assert!(detail.starts_with("Kept · 12"), "{detail}");
}

#[test]
fn the_buttons_go_where_the_music_is() {
    use vm::PlayerIntent as P;
    for (now, next) in [
        (vm::Repeat::Off, vm::Repeat::All),
        (vm::Repeat::All, vm::Repeat::One),
        (vm::Repeat::One, vm::Repeat::Off),
    ] {
        let wish = vm::ConnectIntent::Remote(vm::RemoteControl::SetRepeat(next));
        assert_eq!(way(&P::CycleRepeat, now), Way::There(wish));
    }
    let toggle = vm::ConnectIntent::Remote(vm::RemoteControl::Toggle);
    assert_eq!(way(&P::Toggle, vm::Repeat::Off), Way::There(toggle));
    // The queue here is not what one hears.
    assert_eq!(way(&P::ClearUpcoming, vm::Repeat::Off), Way::Nowhere);
    assert_eq!(way(&P::SetMuted(true), vm::Repeat::Off), Way::Here);
    assert_eq!(way(&P::SeekToLyric(3), vm::Repeat::Off), Way::Here);
}

#[test]
fn every_notice_names_the_device() {
    use vm::ConnectNotice as N;
    let name = || "Kitchen".to_owned();
    for notice in [
        N::NotResponding(name()),
        N::GoneQueueReady(name()),
        N::QueueNotLoaded(name()),
        N::TakenOver(name()),
        N::ServerNotReachable(name()),
        N::NothingToPlay(name()),
        N::SonosNotPossible(name()),
    ] {
        let said = words(&notice);
        assert!(said.contains("Kitchen") && !said.contains('%'), "{said}");
    }
}

/// An address on this computer where nobody listens.
fn nobody() -> Option<String> {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .ok()?
        .port();
    Some(format!("ws://127.0.0.1:{port}/socket"))
}

#[test]
fn a_line_that_does_not_come_about_is_lost_unless_nobody_waits() {
    let Some(address) = nobody() else {
        swiftly_test_support::skip!("no port on this computer");
    };
    let said = RefCell::new(Vec::new());
    let (orders, line) = mpsc::channel();
    follow(&address, &line, &|s| said.borrow_mut().push(s));
    assert_eq!(said.take(), [Said::Lost]);
    drop(orders);
    follow(&address, &line, &|s| said.borrow_mut().push(s));
    assert!(said.take().is_empty());
}

fn idle() -> vm::NowPart {
    vm::NowPart {
        entry: None,
        track_id: None,
        album_id: Some("mine".to_owned()),
        artist_id: Some("mine".to_owned()),
        title: String::new(),
        artist: None,
        album: Some("Mine".to_owned()),
        cover: None,
        tint_key: None,
        tint: None,
        duration: None,
        anchor: vm::PositionAnchor {
            pos: 0.0,
            rate: 0.0,
            mono_at: 0.0,
        },
        state: vm::PlayState::Idle,
        playing: false,
        loading_visible: false,
        favourite: false,
        repeat: vm::Repeat::Off,
        shuffle: false,
        step: None,
        output: vm::OutputTarget::ThisDevice,
        artists: Vec::new(),
        error: None,
        notice: None,
        download: None,
        quality: None,
        context: None,
    }
}

/// "Über den Song" and the names in the player lead to the same pages whichever device plays.
#[test]
fn another_devices_song_leads_to_its_album_and_artists() {
    let artists = vec![
        ArtistRef {
            id: Some("ar1".to_owned()),
            name: "One".to_owned(),
        },
        ArtistRef {
            id: None,
            name: "Two".to_owned(),
        },
    ];
    let own = std::sync::Arc::new(idle());
    let mut remote = vm::RemotePart {
        session: "s".to_owned(),
        device: "Phone".to_owned(),
        kind: vm::DeviceKind::Phone,
        phase: vm::RemotePhase::Playing,
        song: Some(vm::RemoteSong {
            track_id: "t1".to_owned(),
            title: "Song".to_owned(),
            artist: Some("One, Two".to_owned()),
            album: Some("Album".to_owned()),
            duration: Some(100.0),
            cover: None,
            favourite: false,
            album_id: Some("al1".to_owned()),
            artists: artists.clone(),
        }),
        anchor: own.anchor,
        queue: Vec::new(),
        current: None,
        repeat: vm::Repeat::Off,
        shuffle: false,
        volume: None,
    };
    let here = vm::OutputState::ThisDevice;
    let now = heard(std::sync::Arc::clone(&own), Some(&remote), &here).now;
    assert_eq!(now.album_id.as_deref(), Some("al1"));
    assert_eq!(now.album.as_deref(), Some("Album"));
    assert_eq!(now.artist_id.as_deref(), Some("ar1"));
    assert_eq!(now.artists, artists);
    // Until the server told more, nothing of the song here stands in its place.
    if let Some(song) = &mut remote.song {
        (song.album, song.album_id, song.artists) = (None, None, Vec::new());
    }
    let now = heard(own, Some(&remote), &here).now;
    assert_eq!(
        (&now.album_id, &now.album, &now.artist_id),
        (&None, &None, &None)
    );
}
