mod common;

use common::{Rig, jellyfin, music, navidrome, rig_with, sign_in_mock};
use swiftly_l10n::Locale;
use swiftly_music::source::LoginStatus;
use swiftly_music::{MusicError, SourceKind};
use swiftly_music_vm::{
    MusicAccount, SignInIntent, StartIntent, StoredMode, TrackListIntent, TrackListTarget,
    TrackListVm, core_part,
};

fn sign_in(rig: &Rig, server: &str, name: &str) {
    let vm = rig.vm("de");
    vm.send(SignInIntent::SubmitAddress {
        address: server.into(),
        headers: Vec::new(),
    });
    rig.spawner.run_all();
    vm.send(SignInIntent::SubmitCredentials {
        name: name.into(),
        password: "pw".into(),
    });
    rig.spawner.run_all();
}

#[test]
fn a_restart_reads_the_account_and_builds_its_source_without_a_request() {
    let rig = Rig::new(navidrome());
    sign_in(&rig, "https://music.example.org", "anna");
    let requests = rig.transport.requests().len();

    let again = rig.restarted();
    let source = again.core.active_source().expect("source after a restart");
    assert_eq!(source.kind(), SourceKind::Subsonic);
    assert_eq!(source.user_name(), "anna");
    assert_eq!(
        again.transport.requests().len(),
        requests,
        "no request to restore"
    );
    assert!(again.core.active_store().is_some());
    let list = again.core.account_list().expect("list");
    assert!(matches!(
        list.active(),
        MusicAccount::Subsonic {
            mode: StoredMode::Token,
            ..
        }
    ));
}

#[test]
fn a_jellyfin_account_comes_back_after_a_restart() {
    let rig = Rig::new(jellyfin());
    sign_in(&rig, "https://tv.example.de", "anna");
    let again = rig.restarted();
    let source = again.core.active_source().expect("source");
    assert_eq!(source.kind(), SourceKind::Jellyfin);
}

#[test]
fn the_account_row_carries_the_users_picture_on_jellyfin_only() {
    let rig = Rig::new(jellyfin());
    sign_in(&rig, "https://tv.example.de", "anna");
    let row = rig.core.accounts().active().expect("active").clone();
    let url = row
        .image_url
        .expect("a Jellyfin account has a picture address");
    assert!(url.starts_with("https://tv.example.de/"), "{url}");
    assert!(url.contains("/Images/Primary"), "{url}");

    let rig = Rig::new(navidrome());
    sign_in(&rig, "https://music.example.org", "anna");
    assert_eq!(
        rig.core.accounts().active().expect("active").image_url,
        None
    );
}

#[test]
fn two_accounts_switch_and_sign_out_one_by_one() {
    let rig = Rig::new(navidrome());
    sign_in(&rig, "https://music.example.org", "anna");
    sign_in(&rig, "https://music.example.org", "ben");
    let part = rig.core.accounts();
    assert_eq!(part.rows.len(), 2);
    assert_eq!(part.active().expect("active").user_name, "ben");

    let anna = part.rows[0].key.clone();
    rig.core.switch_to(&anna);
    assert_eq!(
        rig.core.accounts().active().expect("active").user_name,
        "anna"
    );
    assert_eq!(
        rig.core.active_source().expect("source").user_name(),
        "anna"
    );
    rig.core.switch_to("nobody|x");
    assert_eq!(
        rig.core.accounts().active().expect("active").user_name,
        "anna"
    );

    rig.core.sign_out(&anna);
    let part = rig.core.accounts();
    assert_eq!(part.rows.len(), 1);
    assert_eq!(rig.core.active_source().expect("source").user_name(), "ben");

    let ben = part.rows[0].key.clone();
    rig.core.sign_out(&ben);
    assert!(!rig.core.accounts().signed_in());
    assert!(rig.core.active_source().is_none());
    assert!(
        rig.restarted().core.active_source().is_none(),
        "the secret store is empty too"
    );
}

#[test]
fn the_same_account_signed_in_again_is_not_listed_twice() {
    let rig = Rig::new(navidrome());
    sign_in(&rig, "https://music.example.org", "anna");
    sign_in(&rig, "https://music.example.org/", "anna");
    assert_eq!(rig.core.accounts().rows.len(), 1);
}

/// A 2x2 picture of one colour.
fn pixels(r: u8, g: u8, b: u8) -> Vec<u8> {
    [r, g, b, 255].repeat(4)
}

#[test]
fn a_cover_tint_is_computed_once_and_rings_the_tints_part() {
    let rig = Rig::new(navidrome());
    let core = &rig.core;
    let before = core.version();
    assert!(core.tint("https://x/cover/1").is_none());

    let tint = core
        .cover_seen("https://x/cover/1", &pixels(200, 40, 40), 2, 2)
        .expect("tint");
    assert_eq!(core.tint("https://x/cover/1"), Some(tint));
    let after = core.version();
    assert!(after > before);
    let change = futures_executor::block_on(core.changed(before));
    assert_eq!(change.parts & core_part::TINTS, core_part::TINTS);
    assert_eq!(change.parts & core_part::ACCOUNTS, 0);

    // Seen again, even with other pixels: remembered, no new version.
    let again = core
        .cover_seen("https://x/cover/1", &pixels(0, 0, 255), 2, 2)
        .expect("tint");
    assert_eq!(again, tint);
    assert_eq!(core.version(), after);

    // A buffer of the wrong size gives nothing and rings nothing.
    assert!(
        core.cover_seen("https://x/cover/2", &[1, 2, 3], 2, 2)
            .is_none()
    );
    assert_eq!(core.version(), after);
}

#[test]
fn the_entity_cache_lives_under_the_host_path() {
    let rig = Rig::new(navidrome());
    let _cache = rig.core.entity_cache();
    assert!(rig.dir.join("cache.sqlite").exists());
}

#[test]
fn the_old_apps_account_is_the_first_launch_account() {
    use std::sync::Arc;
    use swiftly_accounts::{MemorySecretStore, SecretStore};
    let secrets = Arc::new(MemorySecretStore::default());
    secrets.set(
        "musik.konten",
        r#"{"konten":[{"serverart":"subsonic","servername":"navi.example","serverbeschreibung":"Navidrome 0.64.0","subsonic":{"server":"https://navi.example","benutzer":"anna","passwort":"pw","weise":"token"}}],"aktiv":"https://navi.example|anna"}"#,
    );
    let dir = std::env::temp_dir().join(format!("swiftly-music-vm-old-{}", std::process::id()));
    let rig = Rig::with(
        Arc::new(navidrome()),
        secrets,
        Arc::new(swiftly_settings::MemoryStore::new()),
        dir,
    );
    let source = rig
        .core
        .active_source()
        .expect("signed in from the old app");
    assert_eq!(source.kind(), SourceKind::Subsonic);
    assert_eq!(source.user_name(), "anna");
    assert_eq!(rig.core.accounts().rows.len(), 1);
    assert!(
        rig.transport.requests().is_empty(),
        "no request to carry over"
    );
}

#[test]
fn signing_out_removes_the_queue_file_and_track_details_of_that_account() {
    use swiftly_music::AccountEntry;
    use swiftly_settings::{KeyValueStore, Value};
    let rig = Rig::new(navidrome());
    sign_in(&rig, "https://music.example.org", "anna");
    let anna = rig
        .core
        .account_list()
        .expect("list")
        .active()
        .account_key();
    let key = format!("musik.player.tracks.{}", anna.key());
    rig.store.set(&key, Value::Str("blob".into())).expect("set");
    let file = rig
        .dir
        .join("accounts")
        .join(anna.storage_name())
        .join("queue.v1.json");
    std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
    std::fs::write(&file, b"{}").expect("queue file");
    rig.core.sign_out(&anna.key());
    assert!(rig.store.get(&key).is_none(), "tracks entry gone");
    assert!(!file.exists(), "queue file gone");
}

#[test]
fn the_connection_check_sorts_the_answer_of_the_active_server() {
    use futures_executor::block_on;
    use swiftly_music::connection::ConnectionCheck;
    use swiftly_music::mock::MockSource;
    use swiftly_music::source::MusicError;

    let rig = Rig::new(navidrome());
    // Nobody signed in.
    assert_eq!(
        block_on(rig.core.check_connection()),
        ConnectionCheck::Unauthorized
    );
    let source = common::sign_in_mock(
        &rig,
        MockSource::new(
            SourceKind::Subsonic,
            swiftly_music::AccountKey::new("https://m.example", "anna"),
            "Anna",
        ),
    );
    assert!(matches!(
        block_on(rig.core.check_connection()),
        ConnectionCheck::Ok { server_version, .. } if server_version == "Mock 1.0"
    ));
    source.fail_call(
        "probe",
        Some(MusicError::Net(swiftly_net::ErrorKind::Network {
            code: -1009,
        })),
    );
    assert_eq!(
        block_on(rig.core.check_connection()),
        ConnectionCheck::Unreachable
    );
    source.fail_call(
        "probe",
        Some(MusicError::Server {
            code: 44,
            message: None,
        }),
    );
    assert_eq!(
        block_on(rig.core.check_connection()),
        ConnectionCheck::Unauthorized
    );
    source.fail_call("probe", Some(MusicError::Http { status: 502 }));
    assert_eq!(
        block_on(rig.core.check_connection()),
        ConnectionCheck::Error {
            text: "http 502".into()
        }
    );
}

/// Whether the active account is marked expired; `None` without an active account.
fn expired(rig: &Rig) -> Option<bool> {
    rig.core.accounts().active().map(|a| a.expired)
}

/// Opens Lieblingssongs: one request to the server.
fn ask(rig: &Rig) {
    let page = TrackListVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        TrackListTarget::Favourites,
        std::sync::Arc::new(common::RecordingSink::default()),
        common::now(),
    );
    page.send(TrackListIntent::Load);
    rig.spawner.run_all();
}

#[test]
fn a_refused_sign_in_marks_the_account_and_signing_in_again_clears_it() {
    let (rig, source) = rig_with(music());
    ask(&rig);
    assert_eq!(expired(&rig), Some(false));
    let seen = rig.core.version();

    source.fail_with(Some(MusicError::Http { status: 401 }));
    source.set_login(LoginStatus::Invalid);
    ask(&rig);
    assert_eq!(expired(&rig), Some(true));
    assert!(rig.core.version() > seen, "the accounts part rang");
    assert!(rig.core.active_source().is_some(), "nobody is signed out");

    sign_in_mock(&rig, music());
    assert_eq!(expired(&rig), Some(false));
}

#[test]
fn a_forbidden_page_or_a_missing_network_is_no_expired_sign_in() {
    let (rig, source) = rig_with(music());
    source.fail_with(Some(MusicError::Http { status: 403 }));
    source.set_login(LoginStatus::Valid);
    ask(&rig);
    assert_eq!(
        expired(&rig),
        Some(false),
        "the server still takes the sign-in"
    );
    source.fail_with(Some(MusicError::Net(swiftly_net::ErrorKind::Network {
        code: -1009,
    })));
    source.set_login(LoginStatus::Unknown);
    ask(&rig);
    assert_eq!(expired(&rig), Some(false));
}

#[test]
fn the_mark_goes_when_the_server_takes_the_sign_in_again() {
    let (rig, source) = rig_with(music());
    source.fail_with(Some(MusicError::Http { status: 401 }));
    source.set_login(LoginStatus::Invalid);
    ask(&rig);
    assert_eq!(expired(&rig), Some(true));
    source.fail_with(None);
    source.set_login(LoginStatus::Valid);
    ask(&rig);
    assert_eq!(expired(&rig), Some(false));
}

#[test]
fn the_start_page_with_remembered_rails_still_finds_out_about_an_expired_sign_in() {
    let (rig, source) = rig_with(music());
    let start =
        swiftly_music_vm::StartVm::new(rig.core.clone(), Locale::parse("de"), common::now());
    start.send(StartIntent::Load);
    rig.spawner.run_all();
    assert_eq!(expired(&rig), Some(false));
    source.fail_with(Some(MusicError::Http { status: 401 }));
    source.set_login(LoginStatus::Invalid);
    start.send(StartIntent::Refresh);
    rig.spawner.run_all();
    assert_eq!(expired(&rig), Some(true));
}
