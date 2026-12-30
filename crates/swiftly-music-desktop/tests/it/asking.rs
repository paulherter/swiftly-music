//! What a page may do with something the library lacks, and what it says about the request.

use swiftly_music::model::AlbumKind;
use swiftly_music_desktop::asking::{self, Dot, Step, Under};
use swiftly_music_vm::{
    MissingRelease, OutsideAlbum, OutsideKind, OutsideTrack, RequestItemState, RequestLists,
    RequestRow, RequestStatus, RequestsAvailability, RequestsPart, RequestsSearch,
};

const KEY: &str = "album:1";

fn part(status: Option<RequestStatus>, can_request: bool, mine: Vec<RequestRow>) -> RequestsPart {
    RequestsPart {
        availability: RequestsAvailability::On {
            manage: false,
            auto_approve: false,
            quota: None,
            quota_days: 7,
        },
        image_auth: None,
        image_base: None,
        search: RequestsSearch::Idle,
        artists: Vec::new(),
        albums: Vec::new(),
        states: status
            .into_iter()
            .map(|status| RequestItemState {
                key: KEY.to_owned(),
                status,
                label: "Wort".to_owned(),
                detail: Some("Grund".to_owned()),
                can_request,
            })
            .collect(),
        lists: RequestLists::Loaded {
            mine,
            waiting: Vec::new(),
        },
        mine_title: String::new(),
        waiting_title: String::new(),
        empty_text: String::new(),
        request_label: String::new(),
        withdraw_label: String::new(),
        approve_label: String::new(),
        decline_label: String::new(),
        arrivals: Vec::new(),
        library_changes: 0,
        notice: None,
    }
}

fn row(status: RequestStatus) -> RequestRow {
    RequestRow {
        id: "r1".to_owned(),
        key: KEY.to_owned(),
        kind: OutsideKind::Album,
        title: "Wintergarten".to_owned(),
        line: Some("Marlene Voss".to_owned()),
        image_url: None,
        status,
        label: "Wort".to_owned(),
        detail: None,
        percent: None,
        album_search: None,
        created_at: None,
        can_withdraw: true,
        can_decide: false,
        can_retry: false,
        busy: false,
        person: Some("Lena".to_owned()),
    }
}

#[test]
fn what_nobody_asked_for_can_be_asked_for() {
    let nothing = part(None, true, Vec::new());
    assert_eq!(asking::step(&nothing, KEY, false), Step::Ask);
    assert!(asking::can_ask(&nothing, KEY));
    assert_eq!(asking::under(&nothing, KEY), None);
    // What the library has by now leads to its own page, whatever became of the request.
    assert_eq!(asking::step(&nothing, KEY, true), Step::Open);
}

#[test]
fn a_waiting_request_is_taken_back_only_by_who_made_it() {
    let own = part(
        Some(RequestStatus::Pending),
        false,
        vec![row(RequestStatus::Pending)],
    );
    let back = Step::Withdraw {
        id: "r1".to_owned(),
        busy: false,
    };
    assert_eq!(asking::step(&own, KEY, false), back);
    let other = part(Some(RequestStatus::AskedByOther), false, Vec::new());
    assert_eq!(asking::step(&other, KEY, false), Step::Nothing);
    let waits = Under::State {
        dot: Dot::Waits,
        label: "Wort".to_owned(),
        why: None,
    };
    assert_eq!(asking::under(&own, KEY), Some(waits));
}

#[test]
fn a_no_says_why_and_can_be_asked_again_where_the_server_lets() {
    let no = RequestStatus::Declined { reason: None };
    let again = part(Some(no.clone()), true, Vec::new());
    assert_eq!(asking::step(&again, KEY, false), Step::Again);
    assert_eq!(
        asking::step(&part(Some(no), false, Vec::new()), KEY, false),
        Step::Nothing
    );
    let why = Under::State {
        dot: Dot::Refused,
        label: "Wort".to_owned(),
        why: Some("Grund".to_owned()),
    };
    assert_eq!(asking::under(&again, KEY), Some(why));
}

#[test]
fn at_the_limit_the_button_stands_and_the_reason_under_it() {
    let full = part(Some(RequestStatus::QuotaReached), false, Vec::new());
    assert_eq!(asking::step(&full, KEY, false), Step::Full);
    let limit = Some(Under::Limit("Grund".to_owned()));
    assert_eq!(asking::under(&full, KEY), limit);
}

#[test]
fn only_albums_and_artists_have_a_page() {
    assert!(asking::has_page("album:1"));
    assert!(asking::has_page("artist:1"));
    assert!(!asking::has_page("track:1"));
}

#[test]
fn what_opens_the_pictures_goes_to_their_server_only() {
    let below = asking::is_below;
    assert!(below(
        "https://music.example/a.jpg",
        "https://music.example"
    ));
    assert!(below(
        "https://music.example/a.jpg",
        "https://music.example/"
    ));
    assert!(!below(
        "https://music.example.evil.test/a.jpg",
        "https://music.example"
    ));
    assert!(!below(
        "https://other.example/a.jpg",
        "https://music.example"
    ));
    assert!(!below("https://other.example/a.jpg", ""));
}

#[test]
fn a_row_says_who_asked_only_to_who_decides() {
    let mut r = row(RequestStatus::Failed { reason: None });
    assert_eq!(asking::request_line(&r, false), "Marlene Voss · Album");
    assert_eq!(
        asking::request_line(&r, true),
        "Marlene Voss · Album · von Lena"
    );
    r.detail = Some("Grund".to_owned());
    assert_eq!(asking::request_said(&r), "Wort · Grund");
    r.status = RequestStatus::Processing;
    assert_eq!(asking::request_said(&r), "Wort");
}

#[test]
fn the_chip_counts_what_waits() {
    let mut p = part(None, true, Vec::new());
    p.approve_label = "Freigeben".to_owned();
    assert!(!asking::manages(&p));
    assert_eq!(asking::approve_word(&p), "Freigeben");
    p.lists = RequestLists::Loaded {
        mine: Vec::new(),
        waiting: vec![row(RequestStatus::Pending); 3],
    };
    p.availability = RequestsAvailability::On {
        manage: true,
        auto_approve: true,
        quota: None,
        quota_days: 7,
    };
    assert!(asking::manages(&p));
    assert_eq!(asking::approve_word(&p), "Freigeben 3");
}

#[test]
fn the_facts_leave_out_what_nobody_knows() {
    let track = OutsideTrack {
        key: None,
        disc: 1,
        index: 1,
        title: "Farn".to_owned(),
        duration: None,
        in_library: false,
    };
    let mut album = OutsideAlbum {
        key: KEY.to_owned(),
        title: "Wintergarten".to_owned(),
        artist: "Marlene Voss".to_owned(),
        artist_key: None,
        kind_label: Some("Album".to_owned()),
        year: Some(2024),
        image_url: None,
        tracks: vec![track.clone(), track],
        in_library: false,
        library_id: None,
    };
    assert_eq!(asking::album_facts(&album), "Album · 2024 · 2 Songs");
    album.year = None;
    album.tracks.clear();
    assert_eq!(asking::album_facts(&album), "Album");
    let mut release = MissingRelease {
        key: KEY.to_owned(),
        title: "Kies".to_owned(),
        year: Some(2021),
        kind: Some(AlbumKind::Ep),
        image_url: None,
        artist: String::new(),
        image_auth: None,
        phase: Default::default(),
    };
    assert_eq!(asking::release_line(&release).as_deref(), Some("EP · 2021"));
    (release.kind, release.year) = (None, None);
    assert_eq!(asking::release_line(&release), None);
}
