//! Invented requests for the pictures and tests: the local test server takes none.

use swiftly_music_vm as vm;
use vm::{OutsideItem, OutsideKind as Kind, RequestStatus as Status};

/// The album page that can be asked for, the one that waits, and the artist.
pub const FREE: &str = "album:frei";
/// See [`FREE`].
pub const WAITS: &str = "album:wartet";
/// See [`FREE`].
pub const ARTIST: &str = "artist:vogt";

fn state(key: &str, status: Status, label: &str) -> vm::RequestItemState {
    vm::RequestItemState {
        key: key.to_owned(),
        can_request: matches!(status, Status::Failed { .. }),
        status,
        label: label.to_owned(),
        detail: None,
    }
}

/// A server that takes requests, with a list of them, two album pages and one of an artist. `covers` are the pictures of
/// the test server; `arrived`: one of them has just come in.
pub fn part(covers: &[String], arrived: bool) -> vm::RequestsPart {
    let cover = |at: usize| covers.get(at % covers.len().max(1)).cloned();
    let row = |at: usize, key: &str, kind: Kind, title: &str, state: vm::RequestItemState| {
        let open = state.status == Status::Pending;
        vm::RequestRow {
            id: format!("r{at}"),
            key: key.to_owned(),
            kind,
            title: title.to_owned(),
            line: (kind != Kind::Artist).then(|| "Marlene Voss".to_owned()),
            image_url: cover(at),
            can_retry: state.can_request,
            status: state.status,
            label: state.label,
            detail: None,
            percent: None,
            album_search: None,
            created_at: None,
            can_withdraw: open,
            can_decide: false,
            busy: false,
            person: Some("Lena".to_owned()),
        }
    };
    let waits = || state(WAITS, Status::Pending, "Wartet auf Freigabe");
    let failed = || {
        state(
            "album:kies",
            Status::Failed { reason: None },
            "Fehlgeschlagen",
        )
    };
    let mine = vec![
        row(0, WAITS, Kind::Album, "Wintergarten", waits()),
        row(
            1,
            "album:iris",
            Kind::Album,
            "Iris",
            state("album:iris", Status::Processing, "Wird geladen"),
        ),
        row(
            2,
            "artist:falk",
            Kind::Artist,
            "Jonas Falk",
            state("artist:falk", Status::PartiallyAvailable, "Teilweise da"),
        ),
        row(3, "album:kies", Kind::Single, "Kies", failed()),
    ];
    let waiting = (4..7)
        .map(|at| vm::RequestRow {
            can_withdraw: false,
            can_decide: true,
            ..row(at, WAITS, Kind::Album, "Hafenlicht", waits())
        })
        .collect();
    let tracks = ["Glasdach", "Farn", "Erste Reihe", "Orangen", "Nachtfrost"];
    let album = |key: &str, title: &str, at: usize| vm::OutsideAlbumPage {
        key: key.to_owned(),
        screen: vm::OutsideAlbumScreen::Loaded {
            album: vm::OutsideAlbum {
                key: key.to_owned(),
                title: title.to_owned(),
                artist: "Marlene Voss".to_owned(),
                artist_key: Some(ARTIST.to_owned()),
                kind_label: Some("Album".to_owned()),
                year: Some(2024),
                image_url: cover(at),
                tracks: (1..)
                    .zip(tracks)
                    .map(|(index, title)| vm::OutsideTrack {
                        key: None,
                        disc: 1,
                        index,
                        title: title.to_owned(),
                        duration: Some("3:20".to_owned()),
                        in_library: false,
                    })
                    .collect(),
                in_library: false,
                library_id: None,
            },
        },
    };
    let item = |at: usize, key: &str, title: &str, year: i32| OutsideItem {
        key: key.to_owned(),
        kind: Kind::Album,
        title: title.to_owned(),
        line: None,
        year: Some(year),
        image_url: cover(at),
        in_library: false,
    };
    let arrival = vm::RequestArrival {
        key: FREE.to_owned(),
        kind: Kind::Album,
        title: "Falter".to_owned(),
        line: Some("Nova Linde".to_owned()),
        image_url: cover(2),
        library_id: Some("al1".to_owned()),
    };
    vm::RequestsPart {
        availability: vm::RequestsAvailability::On {
            manage: true,
            auto_approve: false,
            quota: None,
            quota_days: 7,
        },
        image_auth: None,
        image_base: None,
        search: vm::RequestsSearch::Idle,
        artists: vec![vm::OutsideArtistPage {
            key: ARTIST.to_owned(),
            screen: vm::OutsideArtistScreen::Loaded {
                artist: vm::OutsideArtist {
                    key: ARTIST.to_owned(),
                    name: "Marlene Vogt".to_owned(),
                    line: None,
                    image_url: cover(3),
                    sections: vec![vm::OutsideSection {
                        title: "Alben".to_owned(),
                        items: vec![
                            item(4, FREE, "Hafenlicht", 2024),
                            item(5, WAITS, "Oktober", 2021),
                            item(6, "album:kies", "Inseln", 2018),
                        ],
                    }],
                    library_id: None,
                },
            },
        }],
        albums: vec![
            album(FREE, "Hafenlicht", 4),
            album(WAITS, "Wintergarten", 0),
        ],
        states: vec![
            waits(),
            failed(),
            state("album:iris", Status::Processing, "Wird geladen"),
            state("artist:falk", Status::PartiallyAvailable, "Teilweise da"),
        ],
        lists: vm::RequestLists::Loaded { mine, waiting },
        mine_title: "Meine Anfragen".to_owned(),
        waiting_title: "Wartet auf Freigabe".to_owned(),
        empty_text: "Noch nichts angefragt.".to_owned(),
        request_label: "Anfragen".to_owned(),
        withdraw_label: "Zurückziehen".to_owned(),
        approve_label: "Freigeben".to_owned(),
        decline_label: "Ablehnen".to_owned(),
        arrivals: if arrived { vec![arrival] } else { Vec::new() },
        library_changes: 0,
        notice: None,
    }
}
