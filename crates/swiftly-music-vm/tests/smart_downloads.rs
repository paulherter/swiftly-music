#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

//! Smart downloads over the view model: settings, planning against a source, the manager's
//! commands for the host, low disk, Wi-Fi only, eviction and switching off.

mod common;

use common::*;
use swiftly_l10n::Locale;
use swiftly_music::model::{CollectionKind, CollectionRef, Track};
use swiftly_music::offline::{Directory, StoredFile};
use swiftly_music::source::PlayKind;
use swiftly_music::start_rules::MixSuggestionTarget;
use swiftly_music_vm::{
    Connection, DiskFile, DownloadCommand, MusicSettingsIntent, SmartBudget,
    SmartDownloadsIntent as I, SmartDownloadsVm, SmartKind, SmartState,
};

const GB: u64 = 1_000_000_000;

fn vm_for(rig: &Rig) -> SmartDownloadsVm<swiftly_net::MockTransport> {
    SmartDownloadsVm::with_clock(rig.core.clone(), Locale::parse("de"), now())
}

fn wifi() -> I {
    I::NetworkChanged {
        connection: Connection::Wifi,
        now: 0.0,
    }
}

/// Runs the host's part: every download command is answered with a finished file.
fn finish_downloads(vm: &SmartDownloadsVm<swiftly_net::MockTransport>) -> Vec<String> {
    let mut loaded = Vec::new();
    for _ in 0..50 {
        let commands = vm.take_commands();
        let Some(DownloadCommand::Download { transfer, path, .. }) = commands
            .iter()
            .find(|c| matches!(c, DownloadCommand::Download { .. }))
            .cloned()
        else {
            return loaded;
        };
        loaded.push(path);
        vm.send(I::TransferFinished {
            transfer,
            size: 1_000,
        });
    }
    panic!("downloads do not end");
}

fn start(rig: &Rig) -> SmartDownloadsVm<swiftly_net::MockTransport> {
    start_with_disk(rig, &[])
}

/// A file as the host lists it.
fn disk(name: &str, size: u64) -> DiskFile {
    DiskFile {
        name: name.to_owned(),
        size,
    }
}

/// Starts the page the way the host does: the first command is the folder listing, answered with
/// `files`; nothing loads before that.
fn start_with_disk(rig: &Rig, files: &[DiskFile]) -> SmartDownloadsVm<swiftly_net::MockTransport> {
    rig.core
        .settings()
        .send(MusicSettingsIntent::SetSmartBudget(SmartBudget::Gb5));
    let vm = vm_for(rig);
    vm.send(I::SetFreeSpace(Some(50 * GB)));
    vm.send(wifi());
    vm.send(I::Refresh);
    answer_listing(&vm, files);
    vm
}

/// Takes the pending commands, finds the `ListFolder` one among them and answers it.
fn answer_listing(vm: &SmartDownloadsVm<swiftly_net::MockTransport>, files: &[DiskFile]) {
    let commands = vm.take_commands();
    assert!(
        commands.iter().any(
            |c| matches!(c, DownloadCommand::ListFolder { path } if path.starts_with("Musik/"))
        ),
        "the folder is listed first: {commands:?}"
    );
    vm.send(I::FolderListed {
        files: files.to_vec(),
    });
}

#[test]
fn off_by_default_and_the_view_names_every_choice() {
    let (rig, _s) = rig_with(music());
    let vm = vm_for(&rig);
    let view = vm.view();
    assert_eq!(view.state, SmartState::Off);
    assert_eq!(view.title, "Smart Downloads");
    let labels: Vec<&str> = view
        .budget_choices
        .iter()
        .map(|c| c.label.as_str())
        .collect();
    assert_eq!(labels, ["Aus", "5 GB", "10 GB", "25 GB", "50 GB", "100 GB"]);
    assert!(view.budget_choices[0].selected);
    let kinds: Vec<&str> = view.kind_choices.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "Lieblingssongs",
            "Zuletzt gehört",
            "Oft gehört",
            "Neu hinzugefügt"
        ]
    );
    assert!(view.kind_choices.iter().all(|c| c.on));
    // Refreshing while off plans nothing.
    vm.send(I::Refresh);
    assert_eq!(rig.spawner.pending(), 0);
    assert_eq!(vm.view().state, SmartState::Off);
}

#[test]
fn the_settings_reach_the_view() {
    let (rig, _s) = rig_with(music());
    let vm = vm_for(&rig);
    let s = rig.core.settings();
    s.send(MusicSettingsIntent::SetSmartBudget(SmartBudget::Gb25));
    s.send(MusicSettingsIntent::SetSmartKind(SmartKind::New, false));
    let view = vm.view();
    assert_eq!(view.settings.budget, SmartBudget::Gb25);
    assert_eq!(view.budget_bytes, 25 * GB);
    assert!(
        view.budget_choices
            .iter()
            .any(|c| c.selected && c.label == "25 GB")
    );
    assert!(!view.kind_choices[3].on);
}

#[test]
fn plans_loads_song_by_song_and_ends_up_to_date() {
    let (rig, _s) = rig_with(music());
    let vm = start(&rig);
    assert_eq!(vm.view().state, SmartState::Planning);
    rig.spawner.run_all();
    let view = vm.view();
    assert_eq!(view.songs_total, 3);
    assert!(
        matches!(
            view.state,
            SmartState::Downloading {
                done: 0,
                total: 3,
                ..
            }
        ),
        "{:?}",
        view.state
    );
    assert_eq!(view.status, "Lädt 0 von 3 Songs");
    // One song at a time, the favourite first.
    let first = vm.take_commands();
    let downloads: Vec<_> = first
        .iter()
        .filter(|c| matches!(c, DownloadCommand::Download { .. }))
        .collect();
    assert_eq!(downloads.len(), 1);
    let DownloadCommand::Download { transfer, path, .. } = downloads[0] else {
        unreachable!()
    };
    assert!(path.contains("t1"), "the favourite loads first: {path}");
    vm.send(I::TransferFinished {
        transfer: *transfer,
        size: 1_000,
    });
    assert!(matches!(
        vm.view().state,
        SmartState::Downloading {
            done: 1,
            total: 3,
            bytes: 1_000
        }
    ));
    let rest = finish_downloads(&vm);
    assert_eq!(rest.len(), 2);
    let view = vm.view();
    assert_eq!(view.state, SmartState::UpToDate);
    assert_eq!(view.status, "Alles auf dem Gerät");
    assert_eq!((view.songs_done, view.auto_bytes), (3, 3_000));
    // The directory was saved: a restart finds the smart set.
    let saved = rig.core.active_store().expect("store").load_offline(None);
    assert_eq!(saved.smart_use().done, 3);
}

#[test]
fn low_disk_pauses_and_goes_on_when_space_is_back() {
    let (rig, _s) = rig_with(music());
    let vm = start(&rig);
    rig.spawner.run_all();
    let commands = vm.take_commands();
    let transfer = commands
        .iter()
        .find_map(|c| match c {
            DownloadCommand::Download { transfer, .. } => Some(*transfer),
            _ => None,
        })
        .expect("a download");
    vm.send(I::SetFreeSpace(Some(GB)));
    assert_eq!(vm.view().state, SmartState::PausedLowDisk);
    assert_eq!(vm.view().status, "Pausiert, zu wenig Speicher");
    let cancel = vm.take_commands();
    assert!(
        cancel
            .iter()
            .any(|c| matches!(c, DownloadCommand::Cancel { transfer: t } if *t == transfer)),
        "{cancel:?}"
    );
    vm.send(I::SetFreeSpace(Some(3 * GB)));
    assert!(matches!(vm.view().state, SmartState::Downloading { .. }));
    assert!(
        vm.take_commands()
            .iter()
            .any(|c| matches!(c, DownloadCommand::Download { .. })),
        "loading goes on"
    );
}

#[test]
fn mobile_data_with_wifi_only_waits() {
    let (rig, _s) = rig_with(music());
    let vm = start(&rig);
    rig.spawner.run_all();
    vm.take_commands();
    vm.send(I::NetworkChanged {
        connection: Connection::Cellular,
        now: 100.0,
    });
    // The debounce: a change counts after 5 s without a contrary report.
    vm.send(I::Tick { now: 106.0 });
    assert_eq!(vm.view().state, SmartState::PausedNoWifi);
    assert_eq!(vm.view().status, "Wartet auf WLAN");
    rig.core
        .settings()
        .send(MusicSettingsIntent::SetWifiOnlyDownloads(false));
    assert!(matches!(vm.view().state, SmartState::Downloading { .. }));
}

#[test]
fn a_changed_plan_evicts_and_the_users_downloads_stay() {
    let (rig, source) = rig_with(music());
    // The user downloaded an album that holds t2 and t3 before.
    let store = rig.core.active_store().expect("store");
    let tracks = vec![Track::new("t2", "Song t2"), Track::new("t3", "Song t3")];
    let mut dir = Directory::new();
    dir.add_collection(
        CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
        tracks.clone(),
        1,
    );
    for t in &tracks {
        dir.record(StoredFile {
            track: t.clone(),
            path: format!("{}.mp3", t.id),
            size: 5_000,
            kind: PlayKind::Direct,
            mime: None,
            loaded_at: 2,
        });
    }
    store.save_offline(&dir).expect("save");
    let vm = start_with_disk(&rig, &[disk("t2.mp3", 5_000), disk("t3.mp3", 5_000)]);
    rig.spawner.run_all();
    finish_downloads(&vm);
    let view = vm.view();
    // Only t1 is smart; t2 and t3 are the user's and count as information.
    assert_eq!(view.state, SmartState::UpToDate);
    assert_eq!((view.songs_total, view.songs_done), (1, 1));
    assert_eq!(view.manual_bytes, 10_000);
    assert_eq!(view.manual_label, "Eigene Downloads");

    // The user switches every kind off: the plan is empty and t1 goes.
    let _ = &source;
    for kind in SmartKind::ALL {
        rig.core
            .settings()
            .send(MusicSettingsIntent::SetSmartKind(kind, false));
    }
    rig.spawner.run_all();
    let commands = vm.take_commands();
    let deleted: Vec<_> = commands
        .iter()
        .filter_map(|c| match c {
            DownloadCommand::Delete { path } => Some(path.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(deleted.len(), 1, "{commands:?}");
    assert!(deleted[0].contains("t1"));
    let saved = store.load_offline(None);
    assert!(saved.is_loaded("t2") && saved.is_loaded("t3"));
    assert!(!saved.is_loaded("t1"));
}

#[test]
fn switching_off_removes_the_smart_songs_only() {
    let (rig, _s) = rig_with(music());
    let vm = start(&rig);
    rig.spawner.run_all();
    finish_downloads(&vm);
    assert_eq!(vm.view().state, SmartState::UpToDate);
    rig.core
        .settings()
        .send(MusicSettingsIntent::SetSmartBudget(SmartBudget::Off));
    assert_eq!(vm.view().state, SmartState::Off);
    let deletes = vm
        .take_commands()
        .into_iter()
        .filter(|c| matches!(c, DownloadCommand::Delete { .. }))
        .count();
    assert_eq!(deletes, 3);
    let saved = rig.core.active_store().expect("store").load_offline(None);
    assert_eq!(saved.files().count(), 0);
}

#[test]
fn remove_all_deletes_manual_and_smart_files_and_keeps_the_budget() {
    let (rig, _s) = rig_with(music());
    // The user's own album (t2, t3) already lies on the device before the smart songs load.
    let store = rig.core.active_store().expect("store");
    let tracks = vec![Track::new("t2", "Song t2"), Track::new("t3", "Song t3")];
    let mut dir = Directory::new();
    dir.add_collection(
        CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
        tracks.clone(),
        1,
    );
    for t in &tracks {
        dir.record(StoredFile {
            track: t.clone(),
            path: format!("{}.mp3", t.id),
            size: 5_000,
            kind: PlayKind::Direct,
            mime: None,
            loaded_at: 2,
        });
    }
    store.save_offline(&dir).expect("save");
    let vm = start_with_disk(&rig, &[disk("t2.mp3", 5_000), disk("t3.mp3", 5_000)]);
    rig.spawner.run_all();
    let loaded = finish_downloads(&vm);
    assert!(!loaded.is_empty());
    let before = store.load_offline(None);
    assert!(
        before.files().count() > 2,
        "smart files joined the manual ones"
    );
    vm.send(I::RemoveAll);
    let deletes = vm
        .take_commands()
        .into_iter()
        .filter(|c| matches!(c, DownloadCommand::Delete { .. }))
        .count();
    assert_eq!(deletes, before.files().count());
    let saved = store.load_offline(None);
    assert_eq!(saved.files().count(), 0);
    assert_eq!(saved.collections().count(), 0);
    // The budget stays; nothing is planned until the next refresh.
    assert_ne!(vm.view().settings.budget, SmartBudget::Off);
    assert_eq!(vm.view().auto_bytes, 0);
    assert_eq!(vm.view().manual_bytes, 0);
    rig.spawner.run_all();
    assert!(
        vm.take_commands()
            .iter()
            .all(|c| !matches!(c, DownloadCommand::Download { .. }))
    );
    vm.send(I::Refresh);
    rig.spawner.run_all();
    assert!(
        !finish_downloads(&vm).is_empty(),
        "the next refresh plans again"
    );
}

#[test]
fn a_server_that_does_not_answer_is_an_error_and_a_refresh_tries_again() {
    let (rig, source) = rig_with(music());
    source.fail_call(
        "favourite_tracks",
        Some(swiftly_music::MusicError::NotFound),
    );
    let vm = start(&rig);
    rig.spawner.run_all();
    assert_eq!(vm.view().state, SmartState::Error);
    assert_eq!(vm.view().status, "Konnte nicht geplant werden");
    source.fail_call("favourite_tracks", None);
    vm.send(I::Refresh);
    rig.spawner.run_all();
    assert!(matches!(vm.view().state, SmartState::Downloading { .. }));
}

/// The names the songs of a finished run have on the disk, as the host would list them.
fn listing_of(
    vm: &SmartDownloadsVm<swiftly_net::MockTransport>,
    loaded: &[String],
) -> Vec<DiskFile> {
    let _ = vm;
    loaded
        .iter()
        .map(|p| disk(p.rsplit('/').next().unwrap_or(p), 1_000))
        .collect()
}

#[test]
fn nothing_loads_before_the_folder_is_listed() {
    let (rig, _s) = rig_with(music());
    rig.core
        .settings()
        .send(MusicSettingsIntent::SetSmartBudget(SmartBudget::Gb5));
    let vm = vm_for(&rig);
    vm.send(I::SetFreeSpace(Some(50 * GB)));
    vm.send(wifi());
    vm.send(I::Refresh);
    rig.spawner.run_all();
    let commands = vm.take_commands();
    assert!(
        matches!(commands.first(), Some(DownloadCommand::ListFolder { .. })),
        "{commands:?}"
    );
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, DownloadCommand::Download { .. })),
        "no download before the listing: {commands:?}"
    );
    vm.send(I::FolderListed { files: Vec::new() });
    assert!(
        vm.take_commands()
            .iter()
            .any(|c| matches!(c, DownloadCommand::Download { .. }))
    );
}

#[test]
fn a_killed_run_leaves_files_the_next_start_takes_over() {
    let (rig, _s) = rig_with(music());
    let vm = start(&rig);
    rig.spawner.run_all();
    // One song finishes; the second finishes while the app is dead: the file lands, the report
    // and the save never happen.
    let first = vm
        .take_commands()
        .into_iter()
        .find_map(|c| match c {
            DownloadCommand::Download { transfer, path, .. } => Some((transfer, path)),
            _ => None,
        })
        .expect("a download");
    vm.send(I::TransferFinished {
        transfer: first.0,
        size: 1_000,
    });
    let second = vm
        .take_commands()
        .into_iter()
        .find_map(|c| match c {
            DownloadCommand::Download { path, .. } => Some(path),
            _ => None,
        })
        .expect("the next download");
    drop(vm);
    let name = |p: &str| p.rsplit('/').next().unwrap_or(p).to_owned();
    let files = vec![
        disk(&name(&first.1), 1_000),
        disk(&name(&second), 1_000),
        disk("zzz-1f.flac.part", 300),
        disk("verzeichnis.json", 99),
    ];
    // The next start (budget still 5 GB).
    let vm = vm_for(&rig);
    vm.send(I::SetFreeSpace(Some(50 * GB)));
    vm.send(wifi());
    vm.send(I::Refresh);
    answer_listing(&vm, &files);
    rig.spawner.run_all();
    let commands = vm.take_commands();
    let deleted: Vec<&str> = commands
        .iter()
        .filter_map(|c| match c {
            DownloadCommand::Delete { path } => Some(path.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(deleted.len(), 1, "{commands:?}");
    assert!(deleted[0].ends_with("zzz-1f.flac.part"), "{deleted:?}");
    let saved = rig.core.active_store().expect("store").load_offline(None);
    assert!(
        saved.is_loaded("t1") && saved.is_loaded("t2"),
        "{:?}",
        saved.sizes()
    );
}

#[test]
fn off_after_a_killed_run_removes_every_smart_file_and_no_manual_one() {
    let (rig, _s) = rig_with(music());
    // The user's album (t2, t3) and a run of the smart downloads that loaded t1 and then died.
    let store = rig.core.active_store().expect("store");
    let tracks = vec![Track::new("t2", "Song t2"), Track::new("t3", "Song t3")];
    let mut dir = Directory::new();
    dir.add_collection(
        CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
        tracks.clone(),
        1,
    );
    for t in &tracks {
        dir.record(StoredFile {
            track: t.clone(),
            path: format!("{}.mp3", t.id),
            size: 5_000,
            kind: PlayKind::Direct,
            mime: None,
            loaded_at: 2,
        });
    }
    store.save_offline(&dir).expect("save");
    let vm = start_with_disk(&rig, &[disk("t2.mp3", 5_000), disk("t3.mp3", 5_000)]);
    rig.spawner.run_all();
    let loaded = finish_downloads(&vm);
    assert_eq!(loaded.len(), 1, "{loaded:?}");
    let mut on_disk = listing_of(&vm, &loaded);
    on_disk.push(disk("t2.mp3", 5_000));
    on_disk.push(disk("t3.mp3", 5_000));
    drop(vm);
    // The app was killed. A file of the smart set landed too late to be reported, and the budget
    // went to Off in a run whose delete commands never ran.
    let stray = format!("{}.mp3", swiftly_music::offline::file_stem("t9"));
    on_disk.push(disk(&stray, 1_000));
    rig.core
        .settings()
        .send(MusicSettingsIntent::SetSmartBudget(SmartBudget::Off));
    let vm = vm_for(&rig);
    vm.send(I::Refresh);
    answer_listing(&vm, &on_disk);
    let commands = vm.take_commands();
    let mut deleted: Vec<String> = commands
        .iter()
        .filter_map(|c| match c {
            DownloadCommand::Delete { path } => {
                Some(path.rsplit('/').next().unwrap_or(path).to_owned())
            }
            _ => None,
        })
        .collect();
    deleted.sort();
    let mut expected = vec![
        stray,
        loaded[0].rsplit('/').next().unwrap_or_default().to_owned(),
    ];
    expected.sort();
    assert_eq!(deleted, expected, "{commands:?}");
    assert_eq!(vm.view().state, SmartState::Off);
    let saved = store.load_offline(None);
    assert!(saved.is_loaded("t2") && saved.is_loaded("t3"));
    assert_eq!(saved.files().count(), 2);
}

// ---------------------------------------------------------------- the user's own downloads

use std::sync::Arc;

use swiftly_music::model::Playlist;
use swiftly_music::source::PlaylistDetail;
use swiftly_music_vm::{
    AlbumIntent, AlbumScreen, AlbumVm, DownloadState, DownloadedIntent, DownloadedScreen,
    DownloadedVm, PlaylistEditIntent, PlaylistEditVm, TrackListIntent, TrackListScreen,
    TrackListTarget, TrackListVm,
};

/// The manager's host with the smart downloads off: network, free space, the folder listed.
fn host(rig: &Rig) -> SmartDownloadsVm<swiftly_net::MockTransport> {
    let vm = vm_for(rig);
    vm.send(I::SetFreeSpace(Some(50 * GB)));
    vm.send(wifi());
    vm.send(I::Refresh);
    answer_listing(&vm, &[]);
    vm
}

fn album_page(rig: &Rig, id: &str) -> AlbumVm<swiftly_net::MockTransport> {
    let vm = AlbumVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        id,
        Arc::new(RecordingSink::default()),
        now(),
    );
    vm.send(AlbumIntent::Load);
    rig.spawner.run_all();
    vm
}

fn album_states(vm: &AlbumVm<swiftly_net::MockTransport>) -> (DownloadState, Vec<DownloadState>) {
    match &vm.view().screen {
        AlbumScreen::Loaded { head, rows } => {
            (head.download, rows.iter().map(|r| r.download).collect())
        }
        other => panic!("expected Loaded, got {other:?}"),
    }
}

fn deletes(commands: &[DownloadCommand]) -> usize {
    commands
        .iter()
        .filter(|c| matches!(c, DownloadCommand::Delete { .. }))
        .count()
}

#[test]
fn laden_on_the_album_page_loads_the_album_and_the_head_and_rows_follow() {
    let (rig, source) = rig_with(music());
    let host = host(&rig);
    let page = album_page(&rig, "a1");
    assert_eq!(page.view().download_label, "Laden");
    assert_eq!(page.view().remove_download_label, "Download entfernen");
    assert_eq!(album_states(&page).0, DownloadState::NotLoaded);
    let before = source.calls().len();

    page.send(AlbumIntent::Download);
    // The page's tracks are used: no second request to the server.
    assert_eq!(source.calls().len(), before, "{:?}", source.calls());
    let (head, rows) = album_states(&page);
    assert_eq!(head, DownloadState::Loading { done: 0, total: 3 });
    assert_eq!(rows[0], DownloadState::Loading { done: 0, total: 0 });
    assert_eq!(rows[1], DownloadState::Waiting);

    let loaded = finish_downloads(&host);
    assert_eq!(loaded.len(), 3, "{loaded:?}");
    let (head, rows) = album_states(&page);
    assert_eq!(head, DownloadState::Loaded);
    assert!(rows.iter().all(|r| *r == DownloadState::Loaded), "{rows:?}");
    assert_eq!(rig.core.downloads().used_bytes, 3_000);
    assert_eq!(host.view().used_bytes, 3_000);
    assert_eq!(host.view().used_label, "Speicher");
    assert_eq!(
        host.view().manual_bytes,
        3_000,
        "the user's own, not the smart set's"
    );
    assert_eq!(host.view().auto_bytes, 0);

    page.send(AlbumIntent::RemoveDownload);
    assert_eq!(album_states(&page).0, DownloadState::NotLoaded);
    assert_eq!(deletes(&host.take_commands()), 3);
    assert_eq!(rig.core.downloads().used_bytes, 0);
}

#[test]
fn commands_ring_the_bell_even_when_the_page_looks_the_same() {
    let (rig, _source) = rig_with(music());
    let host = host(&rig);
    let page = album_page(&rig, "a1");
    host.take_commands();
    let (view, seen) = (host.view(), host.version());

    // Smart downloads are off, so nothing on their page changes when an album starts to load.
    page.send(AlbumIntent::Download);
    assert_eq!(host.view(), view);
    assert!(
        host.version() > seen,
        "the host sleeps on the bell and would never take the download"
    );
    assert!(
        host.take_commands()
            .iter()
            .any(|c| matches!(c, DownloadCommand::Download { .. }))
    );

    // Nothing waits and nothing changed: the bell stays quiet, or a host that reports after every
    // ring would go round for ever.
    let seen = host.version();
    host.send(I::SetFreeSpace(Some(50 * GB)));
    assert!(host.take_commands().is_empty());
    assert_eq!(host.version(), seen);
}

#[test]
fn laden_on_one_row_loads_only_that_song_and_entfernen_takes_it_off() {
    let (rig, _s) = rig_with(music());
    let host = host(&rig);
    let page = album_page(&rig, "a1");
    page.send(AlbumIntent::DownloadSong(1));
    let (head, rows) = album_states(&page);
    assert_eq!(
        head,
        DownloadState::NotLoaded,
        "the album as a whole is not asked for"
    );
    assert_eq!(rows[1], DownloadState::Loading { done: 0, total: 0 });
    assert_eq!(rows[0], DownloadState::NotLoaded);
    let loaded = finish_downloads(&host);
    assert_eq!(loaded.len(), 1, "{loaded:?}");
    assert_eq!(album_states(&page).1[1], DownloadState::Loaded);
    // The Geladen page has no album for it, but one row for the songs loaded one by one.
    let downloaded = DownloadedVm::new(rig.core.clone(), Locale::parse("de"));
    downloaded.send(DownloadedIntent::Load);
    let DownloadedScreen::Loaded { rows } = &downloaded.view().screen else {
        panic!("expected Loaded, got {:?}", downloaded.view().screen);
    };
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].key, "playlist:swiftly-songs");
    assert_eq!(rows[0].title, "Einzelne Songs");
    assert_eq!(rows[0].line.as_deref(), Some("1 Song"));
    assert_eq!(downloaded.view().used_bytes, 1_000);

    page.send(AlbumIntent::RemoveSongDownload(1));
    assert_eq!(album_states(&page).1[1], DownloadState::NotLoaded);
    assert_eq!(deletes(&host.take_commands()), 1);
    assert!(matches!(
        downloaded.view().screen,
        DownloadedScreen::Empty { .. }
    ));
}

#[test]
fn the_row_of_the_single_songs_opens_as_a_list_the_server_is_never_asked_for() {
    let (rig, source) = rig_with(music());
    let host = host(&rig);
    let album = album_page(&rig, "a1");
    album.send(AlbumIntent::DownloadSong(0));
    album.send(AlbumIntent::DownloadSong(2));
    finish_downloads(&host);
    let asked = source.calls().len();

    let sink = Arc::new(RecordingSink::default());
    let page = TrackListVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        TrackListTarget::Playlist {
            id: "swiftly-songs".into(),
        },
        sink.clone(),
        now(),
    );
    page.send(TrackListIntent::Load);
    rig.spawner.run_all();
    let shown = |vm: &TrackListVm<swiftly_net::MockTransport>| match &vm.view().screen {
        TrackListScreen::Loaded { head, rows } => (
            head.title.clone(),
            rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>(),
        ),
        other => panic!("expected Loaded, got {other:?}"),
    };
    assert_eq!(
        shown(&page),
        (
            "Einzelne Songs".to_owned(),
            vec!["t1".to_owned(), "t3".to_owned()]
        )
    );
    assert!(
        page.view().controls.is_none(),
        "no playlist to rename or delete"
    );
    page.send(TrackListIntent::PlayFrom { index: 1 });
    assert_eq!(sink.requests()[0].tracks.len(), 2);
    assert_eq!(source.calls().len(), asked, "{:?}", source.calls());
    assert!(
        rig.core
            .active_store()
            .expect("store")
            .load_recent()
            .is_empty(),
        "no tile on the start page that the server could not open"
    );

    // A song removed here leaves the list at once.
    page.send(TrackListIntent::RemoveSongDownload { index: 0 });
    assert_eq!(shown(&page).1, ["t3"]);
    page.send(TrackListIntent::RemoveDownload);
    assert!(matches!(page.view().screen, TrackListScreen::Empty { .. }));
}

#[test]
fn the_host_intents_ask_the_server_for_the_tracks_and_load() {
    let (rig, _s) = rig_with(music());
    let host = host(&rig);
    host.send(I::DownloadCollection {
        reference: CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
    });
    rig.spawner.run_all();
    assert_eq!(
        rig.core.downloads().collection("album:a1"),
        DownloadState::Loading { done: 0, total: 3 }
    );
    assert_eq!(finish_downloads(&host).len(), 3);
    assert_eq!(
        rig.core.downloads().collection("album:a1"),
        DownloadState::Loaded
    );

    host.send(I::RemoveCollection {
        key: "album:a1".into(),
    });
    assert_eq!(
        rig.core.downloads().collection("album:a1"),
        DownloadState::NotLoaded
    );
    assert_eq!(deletes(&host.take_commands()), 3);

    host.send(I::DownloadSong { id: "t2".into() });
    rig.spawner.run_all();
    assert_eq!(
        rig.core.downloads().song("t2"),
        DownloadState::Loading { done: 0, total: 0 }
    );
    assert_eq!(finish_downloads(&host).len(), 1);
    assert_eq!(rig.core.downloads().song("t2"), DownloadState::Loaded);
    host.send(I::RemoveSong { id: "t2".into() });
    assert_eq!(rig.core.downloads().song("t2"), DownloadState::NotLoaded);
    assert_eq!(deletes(&host.take_commands()), 1);
}

#[test]
fn laden_says_why_when_the_server_does_not_name_the_songs() {
    let (rig, source) = rig_with(music());
    let host = host(&rig);
    let album = || I::DownloadCollection {
        reference: CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
    };
    for (call, intent) in [
        ("album", album()),
        ("tracks_by_ids", I::DownloadSong { id: "t2".into() }),
    ] {
        source.fail_call(call, Some(swiftly_music::MusicError::Http { status: 500 }));
        host.send(intent);
        assert_eq!(host.view().notice, None);
        rig.spawner.run_all();
        let said = host.view().notice.clone().expect("words");
        assert!(!said.is_empty());
        host.send(I::DismissNotice);
        assert_eq!(host.view().notice, None, "read");
        source.fail_call(call, None);
    }
    // The next try works and says nothing.
    host.send(album());
    rig.spawner.run_all();
    assert_eq!(host.view().notice, None);
    assert_eq!(finish_downloads(&host).len(), 3);
}

#[test]
fn a_playlist_page_downloads_as_a_whole_and_a_mix_page_cannot() {
    let tracks: Vec<Track> = ["t1", "t2"]
        .iter()
        .map(|id| Track {
            album_id: Some("a1".into()),
            artist_id: Some("ar1".into()),
            ..Track::new(*id, format!("Song {id}"))
        })
        .collect();
    let source =
        music()
            .with_tracks(tracks.clone())
            .with_playlists(vec![PlaylistDetail::with_positions(
                Playlist::new("p2", "Mit Songs"),
                tracks,
            )]);
    let (rig, _s) = rig_with(source);
    let host = host(&rig);
    let page = TrackListVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        TrackListTarget::Playlist { id: "p2".into() },
        Arc::new(RecordingSink::default()),
        now(),
    );
    page.send(TrackListIntent::Load);
    rig.spawner.run_all();
    let head = |vm: &TrackListVm<swiftly_net::MockTransport>| match &vm.view().screen {
        TrackListScreen::Loaded { head, rows } => (
            head.download,
            rows.iter().map(|r| r.download).collect::<Vec<_>>(),
        ),
        other => panic!("expected Loaded, got {other:?}"),
    };
    assert_eq!(head(&page).0, Some(DownloadState::NotLoaded));
    page.send(TrackListIntent::Download);
    assert_eq!(
        head(&page).0,
        Some(DownloadState::Loading { done: 0, total: 2 })
    );
    assert_eq!(finish_downloads(&host).len(), 2);
    assert_eq!(
        head(&page),
        (Some(DownloadState::Loaded), vec![DownloadState::Loaded; 2])
    );
    // The Geladen page lists the playlist and removes it on request.
    let downloaded = DownloadedVm::new(rig.core.clone(), Locale::parse("de"));
    downloaded.send(DownloadedIntent::Load);
    let DownloadedScreen::Loaded { rows } = &downloaded.view().screen else {
        panic!("expected Loaded, got {:?}", downloaded.view().screen);
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key, "playlist:p2");
    downloaded.send(DownloadedIntent::Remove {
        key: rows[0].key.clone(),
    });
    assert!(
        matches!(downloaded.view().screen, DownloadedScreen::Empty { .. }),
        "{:?}",
        downloaded.view().screen
    );
    assert_eq!(head(&page).0, Some(DownloadState::NotLoaded));
    assert_eq!(deletes(&host.take_commands()), 2);

    // A mix is gone tomorrow: no download button, the rows still say where each song stands.
    let mix = TrackListVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        TrackListTarget::Mix {
            target: MixSuggestionTarget::Artist {
                id: "ar1".into(),
                name: "Anna".into(),
            },
        },
        Arc::new(RecordingSink::default()),
        now(),
    );
    mix.send(TrackListIntent::Load);
    rig.spawner.run_all();
    assert_eq!(head(&mix).0, None);
    mix.send(TrackListIntent::Download);
    assert!(host.take_commands().is_empty());
}

#[test]
fn without_space_the_album_is_refused_with_a_notice_the_user_can_dismiss() {
    let big = music().with_tracks(vec![Track {
        album_id: Some("a1".into()),
        size_bytes: Some(10 * GB),
        ..Track::new("t1", "Song t1")
    }]);
    let (rig, _s) = rig_with(big);
    let host = host(&rig);
    host.send(I::SetFreeSpace(Some(GB)));
    let page = album_page(&rig, "a1");
    page.send(AlbumIntent::Download);
    assert_eq!(album_states(&page).0, DownloadState::NotLoaded);
    assert_eq!(
        host.view().notice.as_deref(),
        Some("Nicht genug Speicherplatz.")
    );
    assert!(host.take_commands().is_empty());
    host.send(I::DismissNotice);
    assert_eq!(host.view().notice, None);
}

#[test]
fn the_users_songs_leave_the_smart_set_and_the_smart_songs_never_touch_them() {
    let (rig, _s) = rig_with(music());
    let vm = start(&rig);
    rig.spawner.run_all();
    finish_downloads(&vm);
    assert_eq!(vm.view().state, SmartState::UpToDate);
    let smart_before = vm.view().auto_bytes;
    assert!(smart_before > 0);
    // "Laden" on the album: its songs are the user's now, the smart set is planned again.
    let page = album_page(&rig, "a1");
    page.send(AlbumIntent::Download);
    rig.spawner.run_all();
    finish_downloads(&vm);
    let view = vm.view();
    assert_eq!(view.manual_bytes, 3_000);
    assert_eq!(
        view.auto_bytes, 0,
        "songs of the user's downloads do not count as smart"
    );
    assert_eq!(view.used_bytes, 3_000);
    assert_eq!(album_states(&page).0, DownloadState::Loaded);
    // Turning the smart downloads off leaves the user's album alone.
    rig.core
        .settings()
        .send(MusicSettingsIntent::SetSmartBudget(SmartBudget::Off));
    rig.spawner.run_all();
    assert_eq!(deletes(&vm.take_commands()), 0);
    assert_eq!(album_states(&page).0, DownloadState::Loaded);
}

// ---------------------------------------------------------------- playlists on the device

/// The playlist "p2" with these songs, as the server holds it.
fn server_playlist(ids: &[&str], stated: Option<u32>) -> Vec<PlaylistDetail> {
    let tracks = ids
        .iter()
        .map(|id| Track::new(*id, format!("Song {id}")))
        .collect();
    let playlist = Playlist {
        track_count: stated,
        ..Playlist::new("p2", "Mit Songs")
    };
    vec![PlaylistDetail::with_positions(playlist, tracks)]
}

/// A host whose account has "p2" with t1 and t2 on the device.
fn with_loaded_playlist() -> (
    Rig,
    Arc<swiftly_music::MockSource>,
    SmartDownloadsVm<swiftly_net::MockTransport>,
) {
    let (rig, source) = rig_with(music().with_playlists(server_playlist(&["t1", "t2"], Some(2))));
    let vm = host(&rig);
    vm.send(I::DownloadCollection {
        reference: CollectionRef::new(CollectionKind::Playlist, "p2", "Mit Songs"),
    });
    rig.spawner.run_all();
    assert_eq!(finish_downloads(&vm).len(), 2);
    (rig, source, vm)
}

fn on_device(rig: &Rig) -> Vec<String> {
    let store = rig.core.active_store().expect("store");
    let mut ids: Vec<String> = store
        .load_offline(None)
        .files()
        .map(|f| f.track.id.clone())
        .collect();
    ids.sort();
    ids
}

#[test]
fn a_playlist_on_the_device_follows_the_server_at_the_next_start() {
    let (rig, source, vm) = with_loaded_playlist();
    source.replace_playlists(server_playlist(&["t2", "t3"], Some(2)));
    vm.send(I::Refresh);
    rig.spawner.run_all();
    let commands = vm.take_commands();
    assert_eq!(deletes(&commands), 1, "t1 left the playlist: {commands:?}");
    let transfer = commands
        .iter()
        .find_map(|c| match c {
            DownloadCommand::Download { transfer, .. } => Some(*transfer),
            _ => None,
        })
        .expect("the new song loads");
    vm.send(I::TransferFinished {
        transfer,
        size: 1_000,
    });
    assert_eq!(on_device(&rig), ["t2", "t3"]);
    // Right after that the server is not asked again (a refresh comes after every song).
    let asked = source.calls().len();
    vm.send(I::Refresh);
    rig.spawner.run_all();
    assert_eq!(source.calls().len(), asked);
}

#[test]
fn an_error_or_a_broken_empty_answer_deletes_nothing_from_a_playlist() {
    let (rig, source, vm) = with_loaded_playlist();
    source.fail_call(
        "playlist",
        Some(swiftly_music::MusicError::Net(
            swiftly_net::ErrorKind::Network { code: -1009 },
        )),
    );
    vm.send(I::Refresh);
    rig.spawner.run_all();
    assert_eq!(on_device(&rig), ["t1", "t2"]);
    // The server names two songs and sends none.
    source.fail_call("playlist", None);
    source.replace_playlists(server_playlist(&[], Some(2)));
    vm.send(I::Refresh);
    rig.spawner.run_all();
    assert_eq!(on_device(&rig), ["t1", "t2"]);
    assert_eq!(deletes(&vm.take_commands()), 0);
}

#[test]
fn deleting_a_playlist_in_the_app_takes_its_download_along() {
    let from_the_library = |rig: &Rig| {
        let sheet = PlaylistEditVm::new(rig.core.clone(), Locale::parse("de"));
        sheet.send(PlaylistEditIntent::AskDelete {
            playlist_id: "p2".into(),
            name: "Mit Songs".into(),
        });
        sheet.send(PlaylistEditIntent::ConfirmDelete);
        rig.spawner.run_all();
    };
    let from_its_page = |rig: &Rig| {
        let page = list_page(rig, TrackListTarget::Playlist { id: "p2".into() });
        page.send(TrackListIntent::DeletePlaylist);
        rig.spawner.run_all();
    };
    for delete in [&from_the_library as &dyn Fn(&Rig), &from_its_page] {
        let (rig, source, vm) = with_loaded_playlist();
        // The server refuses: everything stays.
        source.fail_call(
            "delete_playlist",
            Some(swiftly_music::MusicError::Http { status: 500 }),
        );
        delete(&rig);
        assert_eq!(on_device(&rig), ["t1", "t2"]);
        assert_eq!(deletes(&vm.take_commands()), 0);
        source.fail_call("delete_playlist", None);
        delete(&rig);
        assert!(on_device(&rig).is_empty());
        assert_eq!(deletes(&vm.take_commands()), 2);
    }
}

#[test]
fn a_playlist_emptied_on_the_server_gives_its_space_back() {
    let (rig, source, vm) = with_loaded_playlist();
    source.replace_playlists(server_playlist(&[], Some(0)));
    vm.send(I::Refresh);
    rig.spawner.run_all();
    assert!(on_device(&rig).is_empty());
    assert_eq!(deletes(&vm.take_commands()), 2);
}

#[test]
fn opening_a_playlist_on_the_device_loads_its_new_songs() {
    let (rig, source, vm) = with_loaded_playlist();
    source.replace_playlists(server_playlist(&["t1", "t2", "t3"], Some(3)));
    let page = TrackListVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        TrackListTarget::Playlist { id: "p2".into() },
        Arc::new(RecordingSink::default()),
        now(),
    );
    page.send(TrackListIntent::Load);
    rig.spawner.run_all();
    assert_eq!(finish_downloads(&vm).len(), 1);
    assert_eq!(on_device(&rig), ["t1", "t2", "t3"]);
}

#[test]
fn the_playlists_are_looked_at_again_when_the_network_is_back() {
    let (rig, source, vm) = with_loaded_playlist();
    vm.send(I::NetworkChanged {
        connection: Connection::None,
        now: 100.0,
    });
    vm.send(I::Tick { now: 106.0 });
    source.replace_playlists(server_playlist(&["t2"], Some(1)));
    vm.send(I::NetworkChanged {
        connection: Connection::Wifi,
        now: 200.0,
    });
    vm.send(I::Tick { now: 206.0 });
    rig.spawner.run_all();
    assert_eq!(on_device(&rig), ["t2"]);
}

#[test]
fn the_quality_for_downloads_goes_into_the_address_of_what_loads_from_now_on() {
    let (rig, _s) = rig_with(music());
    let vm = host(&rig);
    let address = |vm: &SmartDownloadsVm<swiftly_net::MockTransport>| {
        vm.take_commands()
            .into_iter()
            .find_map(|c| match c {
                DownloadCommand::Download { url, transfer, .. } => Some((url, transfer)),
                _ => None,
            })
            .expect("a download")
    };
    let settings = rig.core.settings();
    // The network's quality says nothing about downloads.
    settings.send(MusicSettingsIntent::SetQualityWifi(128));
    vm.send(I::DownloadSong { id: "t1".into() });
    rig.spawner.run_all();
    let (url, transfer) = address(&vm);
    assert!(url.ends_with("/t1"), "the original: {url}");
    vm.send(I::TransferFinished {
        transfer,
        size: 1_000,
    });
    settings.send(MusicSettingsIntent::SetQualityDownload(192));
    vm.send(I::DownloadSong { id: "t2".into() });
    rig.spawner.run_all();
    let (url, _) = address(&vm);
    assert!(url.ends_with("/t2?kbps=192"), "{url}");
}

#[test]
fn after_signing_in_again_the_downloads_ask_with_the_new_sign_in() {
    let (rig, old) = rig_with(music());
    let host = host(&rig);
    let new = sign_in_mock(&rig, music());
    let (asked_old, asked_new) = (old.calls().len(), new.calls().len());
    host.send(I::DownloadSong { id: "t2".into() });
    rig.spawner.run_all();
    assert_eq!(finish_downloads(&host).len(), 1);
    assert_eq!(old.calls().len(), asked_old, "{:?}", old.calls());
    assert!(new.calls().len() > asked_new);
}

/// The transfer and the path of the one song that loads.
fn loading(vm: &SmartDownloadsVm<swiftly_net::MockTransport>) -> (u64, String) {
    vm.take_commands()
        .into_iter()
        .find_map(|c| match c {
            DownloadCommand::Download { transfer, path, .. } => Some((transfer, path)),
            _ => None,
        })
        .expect("a download")
}

#[test]
fn the_app_in_front_goes_on_with_the_downloads_an_error_stopped() {
    let (rig, _s) = rig_with(music());
    let vm = host(&rig);
    vm.send(I::DownloadSong { id: "t1".into() });
    vm.send(I::DownloadSong { id: "t2".into() });
    rig.spawner.run_all();
    let (transfer, _) = loading(&vm);
    vm.send(I::TransferFailed {
        transfer,
        permanent: false,
    });
    assert!(finish_downloads(&vm).is_empty(), "the error stops the run");
    // The app comes to the front (smart downloads are off).
    vm.send(I::Refresh);
    assert_eq!(finish_downloads(&vm).len(), 2);
    assert_eq!(on_device(&rig), ["t1", "t2"]);
}

#[test]
fn a_refused_sign_in_stops_the_downloads_once_and_a_new_one_loads_them_all() {
    let (rig, _s) = rig_with(music());
    let vm = host(&rig);
    vm.send(I::DownloadSong { id: "t1".into() });
    vm.send(I::DownloadSong { id: "t2".into() });
    rig.spawner.run_all();
    let (transfer, _) = loading(&vm);
    // A 401 is reported as "for now".
    vm.send(I::TransferFailed {
        transfer,
        permanent: false,
    });
    assert!(finish_downloads(&vm).is_empty(), "nothing else is asked");
    assert_eq!(rig.core.downloads().song("t2"), DownloadState::Waiting);
    sign_in_mock(&rig, music());
    vm.send(I::Refresh);
    assert_eq!(finish_downloads(&vm).len(), 2);
    for id in ["t1", "t2"] {
        assert_eq!(rig.core.downloads().song(id), DownloadState::Loaded);
    }
}

/// Puts a file where the host would, relative to the data folder.
fn put_file(rig: &Rig, path: &str, bytes: &[u8]) {
    let file = rig.dir.join(path);
    std::fs::create_dir_all(file.parent().expect("a folder")).expect("folder");
    std::fs::write(file, bytes).expect("file");
}

#[test]
fn an_error_text_in_place_of_a_song_is_not_a_downloaded_song() {
    let (rig, _s) = rig_with(music());
    let vm = host(&rig);
    vm.send(I::DownloadSong { id: "t1".into() });
    vm.send(I::DownloadSong { id: "t2".into() });
    rig.spawner.run_all();
    let (transfer, path) = loading(&vm);
    put_file(&rig, &path, SUBSONIC_WRONG_LOGIN.as_bytes());
    vm.send(I::TransferFinished {
        transfer,
        size: SUBSONIC_WRONG_LOGIN.len() as u64,
    });
    let commands = vm.take_commands();
    assert_eq!(deletes(&commands), 1, "{commands:?}");
    assert!(on_device(&rig).is_empty());
    // After the next look at the app both load; what the bytes are is what counts.
    vm.send(I::Refresh);
    for _ in 0..2 {
        let (transfer, path) = loading(&vm);
        put_file(&rig, &path, b"ID3\x04\x00\x00\x00\x00\x00\x00");
        vm.send(I::TransferFinished { transfer, size: 10 });
    }
    assert_eq!(on_device(&rig), ["t1", "t2"]);
}

#[test]
fn an_error_text_kept_as_a_song_by_an_earlier_run_is_loaded_again() {
    let (rig, _s) = rig_with(music());
    let folder = swiftly_music::offline::account_folder(
        &rig.core.active_source().expect("a source").account(),
    );
    let name = format!("{}.mp3", swiftly_music::offline::file_stem("t1"));
    let path = format!("{folder}/{name}");
    let track = Track::new("t1", "Song t1");
    let mut dir = Directory::new();
    dir.add_song(track.clone(), 1);
    dir.record(StoredFile {
        track,
        path: name.clone(),
        size: 100,
        kind: PlayKind::Direct,
        mime: None,
        loaded_at: 2,
    });
    let store = rig.core.active_store().expect("store");
    store.save_offline(&dir).expect("save");
    put_file(&rig, &path, SUBSONIC_WRONG_LOGIN.as_bytes());
    let vm = vm_for(&rig);
    vm.send(wifi());
    vm.send(I::Refresh);
    answer_listing(&vm, &[disk(&name, 100)]);
    let commands = vm.take_commands();
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, DownloadCommand::Delete { path: p } if *p == path)),
        "{commands:?}"
    );
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, DownloadCommand::Download { path: p, .. } if *p == path)),
        "{commands:?}"
    );
}

#[test]
fn a_list_with_fewer_songs_than_the_server_counts_only_adds_to_a_playlist() {
    let (rig, source, vm) = with_loaded_playlist();
    // The server names three songs and sends one of them, a new one.
    source.replace_playlists(server_playlist(&["t3"], Some(3)));
    vm.send(I::Refresh);
    rig.spawner.run_all();
    let commands = vm.take_commands();
    assert_eq!(deletes(&commands), 0, "{commands:?}");
    assert!(
        ["t1", "t2"]
            .iter()
            .all(|id| on_device(&rig).iter().any(|d| d == id))
    );
}

// ---------------------------------------------------------------- Lieblingssongs, single rows

fn list_page(rig: &Rig, target: TrackListTarget) -> TrackListVm<swiftly_net::MockTransport> {
    let page = TrackListVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        target,
        Arc::new(RecordingSink::default()),
        now(),
    );
    page.send(TrackListIntent::Load);
    rig.spawner.run_all();
    page
}

/// The page's download state and the ids of its rows.
fn list_state(
    page: &TrackListVm<swiftly_net::MockTransport>,
) -> (Option<DownloadState>, Vec<String>) {
    match &page.view().screen {
        TrackListScreen::Loaded { head, rows } => {
            (head.download, rows.iter().map(|r| r.id.clone()).collect())
        }
        other => panic!("expected Loaded, got {other:?}"),
    }
}

#[test]
fn the_favourites_load_as_a_whole_and_follow_the_hearts() {
    let (rig, source) = rig_with(music());
    let host = host(&rig);
    let page = list_page(&rig, TrackListTarget::Favourites);
    assert_eq!(list_state(&page).0, Some(DownloadState::NotLoaded));
    page.send(TrackListIntent::Download);
    assert_eq!(finish_downloads(&host).len(), 1);
    assert_eq!(list_state(&page).0, Some(DownloadState::Loaded));
    assert_eq!(on_device(&rig), ["t1"]);

    // A new heart: the next refresh brings the song, and no playlist "favourites" is asked for.
    let album = album_page(&rig, "a1");
    album.send(AlbumIntent::ToggleFavourite(
        swiftly_music_vm::Heart::Track(2),
    ));
    rig.spawner.run_all();
    host.send(I::Refresh);
    rig.spawner.run_all();
    assert_eq!(finish_downloads(&host).len(), 1);
    assert_eq!(on_device(&rig), ["t1", "t3"]);
    assert!(
        !source.calls().iter().any(|c| c.starts_with("playlist ")),
        "{:?}",
        source.calls()
    );

    // Geladen lists them under their name; the row opens the same page, also without the server.
    let downloaded = DownloadedVm::new(rig.core.clone(), Locale::parse("de"));
    downloaded.send(DownloadedIntent::Load);
    let DownloadedScreen::Loaded { rows } = &downloaded.view().screen else {
        panic!("expected Loaded, got {:?}", downloaded.view().screen);
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Lieblingssongs");
    source.fail_with(Some(swiftly_music::MusicError::Net(
        swiftly_net::ErrorKind::Network { code: -1009 },
    )));
    let offline = list_page(
        &rig,
        TrackListTarget::Playlist {
            id: rows[0].id.clone(),
        },
    );
    assert_eq!(list_state(&offline).1, ["t1", "t3"]);
    offline.send(TrackListIntent::RemoveDownload);
    assert!(on_device(&rig).is_empty());
}

#[test]
fn a_song_loads_from_the_library_and_the_top_songs_and_the_row_follows() {
    use swiftly_music_vm::{
        ArtistIntent, ArtistScreen, ArtistVm, LibraryCapsule, LibraryIntent, LibraryVm,
    };
    let song = |id: &str| Track {
        artist_id: Some("ar1".into()),
        ..Track::new(id, format!("Song {id}"))
    };
    let (rig, _s) = rig_with(
        music()
            .with_artists(vec![swiftly_music::model::Artist::new("ar1", "Anna")])
            .with_tracks(vec![song("t1"), song("t2")]),
    );
    let host = host(&rig);
    let sink = Arc::new(RecordingSink::default());
    let artist = ArtistVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "ar1",
        sink.clone(),
        now(),
    );
    artist.send(ArtistIntent::Load);
    rig.spawner.run_all();
    let first = |vm: &ArtistVm<swiftly_net::MockTransport>| match &vm.view().screen {
        ArtistScreen::Loaded { top_songs, .. } => (top_songs[0].id.clone(), top_songs[0].download),
        other => panic!("expected Loaded, got {other:?}"),
    };
    let id = first(&artist).0;
    artist.send(ArtistIntent::DownloadSong { index: 0 });
    finish_downloads(&host);
    assert_eq!(first(&artist).1, DownloadState::Loaded);
    assert_eq!(on_device(&rig), std::slice::from_ref(&id));
    artist.send(ArtistIntent::RemoveSongDownload { index: 0 });
    assert_eq!(first(&artist).1, DownloadState::NotLoaded);
    assert!(on_device(&rig).is_empty());

    let library = LibraryVm::new(rig.core.clone(), Locale::parse("de"), sink);
    library.send(LibraryIntent::Load);
    rig.spawner.run_all();
    library.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Songs,
    });
    rig.spawner.run_all();
    library.send(LibraryIntent::DownloadSong { id: "t2".into() });
    finish_downloads(&host);
    assert_eq!(on_device(&rig), ["t2"]);
    library.send(LibraryIntent::RemoveSongDownload { id: "t2".into() });
    assert!(on_device(&rig).is_empty());
}

/// "Alle laden" on the top songs: one tap, one state over all, the same rules as every download.
#[test]
fn the_top_songs_load_with_one_tap_and_show_one_state() {
    let song = |id: &str| Track {
        artist_id: Some("ar1".into()),
        ..Track::new(id, format!("Song {id}"))
    };
    let (rig, _s) = rig_with(music().with_tracks(vec![song("t1"), song("t2"), song("t3")]));
    let host = host(&rig);
    let page = list_page(
        &rig,
        TrackListTarget::ArtistTop {
            id: "ar1".into(),
            name: "Anna".into(),
        },
    );
    assert_eq!(list_state(&page).0, Some(DownloadState::NotLoaded));
    page.send(TrackListIntent::DownloadSong { index: 0 });
    assert_eq!(finish_downloads(&host).len(), 1);
    assert_eq!(list_state(&page).0, Some(DownloadState::NotLoaded));

    // On mobile data they wait, as the setting for downloads says.
    host.send(I::NetworkChanged {
        connection: Connection::Cellular,
        now: 100.0,
    });
    host.send(I::Tick { now: 106.0 });
    page.send(TrackListIntent::Download);
    assert_eq!(list_state(&page).0, Some(DownloadState::Waiting));
    assert!(finish_downloads(&host).is_empty());
    host.send(I::NetworkChanged {
        connection: Connection::Wifi,
        now: 200.0,
    });
    host.send(I::Tick { now: 206.0 });
    assert_eq!(
        list_state(&page).0,
        Some(DownloadState::Loading { done: 1, total: 3 })
    );
    assert_eq!(
        finish_downloads(&host).len(),
        2,
        "the loaded one stays as it is"
    );
    assert_eq!(list_state(&page).0, Some(DownloadState::Loaded));

    page.send(TrackListIntent::RemoveDownload);
    assert_eq!(list_state(&page).0, Some(DownloadState::NotLoaded));
    assert!(on_device(&rig).is_empty());
}

/// The rows of the search and the library say where a download stands and what is there.
#[test]
fn search_and_library_rows_show_the_download() {
    use swiftly_music_vm::{
        EntityRow, LibraryIntent, LibraryScreen, LibraryVm, SearchIntent, SearchScreen, SearchVm,
    };
    let (rig, _s) = rig_with(music());
    let host = host(&rig);
    let sink = Arc::new(RecordingSink::default());
    let clock = swiftly_runtime::FakeClock::new();
    let search = SearchVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        sink.clone(),
        Arc::new(ClockSleeper(clock.clone())),
    );
    search.send(SearchIntent::Load);
    search.send(SearchIntent::SetText {
        text: "Song t1".into(),
    });
    rig.spawner.poll_all();
    clock.advance(std::time::Duration::from_secs(2));
    rig.spawner.poll_all();
    let hit = || -> EntityRow {
        match &search.view().screen {
            SearchScreen::Results { results, .. } => results
                .songs
                .iter()
                .chain(results.top.iter().map(|t| &t.row))
                .find(|r| r.id == "t1")
                .cloned()
                .expect("the song"),
            other => panic!("expected Results, got {other:?}"),
        }
    };
    let library = LibraryVm::new(rig.core.clone(), Locale::parse("de"), sink);
    library.send(LibraryIntent::Load);
    rig.spawner.poll_all();
    let tile = || -> EntityRow {
        match &library.view().screen {
            LibraryScreen::Loaded { rows, .. } => rows
                .iter()
                .find(|r| r.key == "album:a1")
                .cloned()
                .expect("the album"),
            other => panic!("expected Loaded, got {other:?}"),
        }
    };
    assert_eq!(
        (hit().download, hit().downloaded),
        (DownloadState::NotLoaded, false)
    );

    album_page_on(&rig).send(AlbumIntent::Download);
    let transfer = host
        .take_commands()
        .iter()
        .find_map(|c| match c {
            DownloadCommand::Download { transfer, .. } => Some(*transfer),
            _ => None,
        })
        .expect("a download");
    assert!(matches!(tile().download, DownloadState::Loading { .. }));
    let progress = |done: u64| {
        host.send(I::TransferProgress {
            transfer,
            done,
            total: Some(1_000),
        });
    };
    progress(500);
    assert_eq!(
        hit().download,
        DownloadState::Loading {
            done: 10,
            total: 20
        }
    );
    // Not every packet builds the page anew.
    let seen = search.version();
    progress(510);
    progress(520);
    assert_eq!(search.version(), seen);

    host.send(I::TransferFinished {
        transfer,
        size: 1_000,
    });
    assert_eq!(
        (hit().download, hit().downloaded),
        (DownloadState::Loaded, true)
    );
    finish_downloads(&host);
    rig.spawner.poll_all();
    assert_eq!(
        (tile().download, tile().downloaded),
        (DownloadState::Loaded, true)
    );

    host.send(I::RemoveCollection {
        key: "album:a1".into(),
    });
    rig.spawner.poll_all();
    for row in [hit(), tile()] {
        assert_eq!(
            (row.download, row.downloaded),
            (DownloadState::NotLoaded, false)
        );
    }
}

/// The album page without running what waits for the clock.
fn album_page_on(rig: &Rig) -> AlbumVm<swiftly_net::MockTransport> {
    let vm = AlbumVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "a1",
        Arc::new(RecordingSink::default()),
        now(),
    );
    vm.send(AlbumIntent::Load);
    rig.spawner.poll_all();
    vm
}

/// Three hearts in a row plan the smart set once, a moment later; without one nothing is asked.
#[test]
fn a_heart_plans_the_smart_set_again_once_and_by_itself() {
    let (rig, source) = rig_with(music());
    let host = start(&rig);
    rig.spawner.poll_all();
    finish_downloads(&host);
    let clock = swiftly_runtime::FakeClock::new();
    let sleeper: Arc<dyn swiftly_music_vm::Sleeper> = Arc::new(ClockSleeper(clock.clone()));
    host.follow_listening(&sleeper);
    let page = album_page_on(&rig);
    let plans = || {
        source
            .calls()
            .iter()
            .filter(|c| c.starts_with("favourite_tracks"))
            .count()
    };
    let before = plans();
    clock.advance(std::time::Duration::from_secs(600));
    rig.spawner.poll_all();
    assert_eq!(plans(), before, "nobody used the app");

    for _ in 0..3 {
        page.send(AlbumIntent::ToggleFavourite(
            swiftly_music_vm::Heart::Track(1),
        ));
        rig.spawner.poll_all();
    }
    clock.advance(std::time::Duration::from_secs(2));
    rig.spawner.poll_all();
    assert_eq!(plans(), before, "not yet");
    clock.advance(std::time::Duration::from_secs(2));
    rig.spawner.poll_all();
    assert_eq!(plans(), before + 1);
}

/// What was loaded for the road has its text there too, also when the song never played here.
#[test]
fn a_loaded_song_brings_its_lyrics_along() {
    use swiftly_music::lyrics::Lyrics;
    let load = |lyrics_on: bool| {
        let source = music()
            .with_lyrics("t1", Lyrics::parse_lrc("[00:01.00]one"))
            .with_lyrics("t2", Lyrics::parse_lrc("[00:01.00]two"));
        let (rig, source) = rig_with(source);
        rig.core
            .settings()
            .send(MusicSettingsIntent::SetLyrics(lyrics_on));
        let host = start(&rig);
        let sleeper: Arc<dyn swiftly_music_vm::Sleeper> =
            Arc::new(ClockSleeper(swiftly_runtime::FakeClock::new()));
        host.follow_listening(&sleeper);
        rig.spawner.poll_all();
        finish_downloads(&host);
        album_page_on(&rig).send(AlbumIntent::Download);
        let loaded = finish_downloads(&host);
        rig.spawner.poll_all();
        let asked: Vec<String> = source
            .calls()
            .into_iter()
            .filter(|c| c.starts_with("lyrics "))
            .collect();
        (rig, source, loaded, asked)
    };
    let (rig, source, _, asked) = load(true);
    assert!(asked.contains(&"lyrics t1".to_owned()), "{asked:?}");
    let once = asked.len();
    // Kept: the player finds the text without asking the server.
    let lookup = swiftly_music::lyrics_lookup::LyricsLookup::new(
        rig.core.entity_cache(),
        swiftly_music::lrclib::LrcLibClient::new(swiftly_net::MockTransport::new(), "1"),
        Arc::new(NoTimer),
    );
    source.fail_call(
        "lyrics",
        Some(swiftly_music::MusicError::Http { status: 500 }),
    );
    let track = Track::new("t1", "Song t1");
    let found = futures_executor::block_on(lookup.find(&*source, &track, false)).expect("kept");
    assert!(found.found.is_some());
    let calls = source.calls();
    assert_eq!(
        calls.iter().filter(|c| c.starts_with("lyrics ")).count(),
        once
    );

    let (.., asked) = load(false);
    assert!(asked.is_empty(), "the setting is off: {asked:?}");
}

struct NoTimer;

impl swiftly_net::Timer for NoTimer {
    fn sleep(
        &self,
        _: std::time::Duration,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        Box::pin(std::future::pending())
    }
}

#[test]
fn the_start_page_and_its_alle_list_mark_an_album_as_soon_as_it_is_loaded() {
    use swiftly_music_vm::{
        RailKind, RailListIntent, RailListScreen, RailListVm, StartIntent, StartVm,
    };
    let (rig, source) = rig_with(music());
    let host = host(&rig);
    let start = StartVm::new(rig.core.clone(), Locale::parse("de"), now());
    start.send(StartIntent::Load);
    let list = RailListVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        RailKind::Added,
        now(),
    );
    list.send(RailListIntent::Load);
    rig.spawner.run_all();
    let marks = || {
        let rails = start.rails();
        let on_start: Vec<bool> = rails
            .rails
            .iter()
            .flat_map(|r| r.tiles.iter())
            .filter(|t| t.id == "album:a1")
            .map(|t| t.downloaded)
            .collect();
        assert!(!on_start.is_empty(), "a1 stands on the start page");
        let RailListScreen::Loaded { tiles, .. } = &list.view().screen else {
            panic!("expected Loaded, got {:?}", list.view().screen);
        };
        let in_list = tiles.iter().find(|t| t.id == "album:a1").expect("a1");
        (on_start, in_list.downloaded)
    };
    let (on_start, in_list) = marks();
    assert!(on_start.iter().all(|m| !m) && !in_list);

    let page = album_page(&rig, "a1");
    let (asked, seen) = (source.calls().len(), start.version());
    page.send(AlbumIntent::Download);
    rig.spawner.run_all();
    let (on_start, in_list) = marks();
    assert!(on_start.iter().all(|m| !m) && !in_list, "still loading");
    assert_eq!(start.version(), seen, "nothing to draw while it loads");

    finish_downloads(&host);
    rig.spawner.run_all();
    let (on_start, in_list) = marks();
    assert!(on_start.iter().all(|m| *m), "{on_start:?}");
    assert!(in_list);
    assert!(start.version() > seen, "the page is told");

    page.send(AlbumIntent::RemoveDownload);
    rig.spawner.run_all();
    let (on_start, in_list) = marks();
    assert!(on_start.iter().all(|m| !m) && !in_list, "it went again");
    assert_eq!(source.calls().len(), asked, "the server is never asked");
}

#[test]
fn entfernen_on_a_song_a_loaded_album_needs_says_why_it_stays() {
    let (rig, _s) = rig_with(music());
    let host = host(&rig);
    let page = album_page(&rig, "a1");
    page.send(AlbumIntent::Download);
    finish_downloads(&host);
    assert_eq!(album_states(&page).0, DownloadState::Loaded);
    page.send(AlbumIntent::RemoveSongDownload(1));
    assert_eq!(album_states(&page).1[1], DownloadState::Loaded);
    assert_eq!(
        host.view().notice.as_deref(),
        Some("Der Song bleibt geladen, weil ein Album oder eine Playlist ihn braucht.")
    );
}

// ---------------------------------------------------------------- what must not happen silently

#[test]
fn an_outage_while_planning_deletes_no_smart_song() {
    use swiftly_music::MusicError;
    use swiftly_net::ErrorKind;
    for error in [
        MusicError::Net(ErrorKind::Network { code: -1009 }),
        MusicError::Http { status: 503 },
        // Not one album opens: the server is broken, not the albums.
        MusicError::Http { status: 500 },
    ] {
        let (rig, source) = rig_with(music());
        let vm = start(&rig);
        rig.spawner.run_all();
        finish_downloads(&vm);
        assert_eq!(on_device(&rig), ["t1", "t2", "t3"]);
        // The lists still answer, the albums do not any more.
        source.fail_call("album", Some(error.clone()));
        vm.send(I::Refresh);
        rig.spawner.run_all();
        assert_eq!(deletes(&vm.take_commands()), 0, "{error:?}");
        assert_eq!(on_device(&rig), ["t1", "t2", "t3"], "{error:?}");
        assert_eq!(vm.view().state, SmartState::Error, "{error:?}");
        source.fail_call("album", None);
        vm.send(I::Refresh);
        rig.spawner.run_all();
        assert_eq!(vm.view().state, SmartState::UpToDate);
    }
}

#[test]
fn albums_that_are_gone_from_the_server_leave_the_smart_set() {
    let (rig, source) = rig_with(music());
    let vm = start(&rig);
    rig.spawner.run_all();
    finish_downloads(&vm);
    source.fail_call("album", Some(swiftly_music::MusicError::NotFound));
    vm.send(I::Refresh);
    rig.spawner.run_all();
    assert_eq!(on_device(&rig), ["t1"], "only the favourite is left");
}

#[test]
fn low_disk_holds_back_the_smart_songs_and_not_the_users_own() {
    let (rig, _s) = rig_with(music());
    let vm = start(&rig);
    rig.spawner.run_all();
    vm.send(I::SetFreeSpace(Some(GB)));
    assert_eq!(vm.view().state, SmartState::PausedLowDisk);
    vm.take_commands();
    vm.send(I::DownloadSong { id: "t1".into() });
    rig.spawner.run_all();
    let commands = vm.take_commands();
    let transfer = commands
        .iter()
        .find_map(|c| match c {
            DownloadCommand::Download { transfer, .. } => Some(*transfer),
            _ => None,
        })
        .expect("the user's song loads");
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, DownloadCommand::Cancel { .. })),
        "{commands:?}"
    );
    vm.send(I::TransferFinished {
        transfer,
        size: 1_000,
    });
    assert!(finish_downloads(&vm).is_empty(), "the smart songs wait");
    assert_eq!(on_device(&rig), ["t1"]);
    vm.send(I::SetFreeSpace(Some(3 * GB)));
    assert_eq!(finish_downloads(&vm).len(), 2);
}

#[test]
fn a_plan_does_not_put_a_song_that_fails_before_the_others_again() {
    let (rig, _s) = rig_with(music());
    let vm = start(&rig);
    rig.spawner.run_all();
    let (transfer, path) = loading(&vm);
    assert!(path.contains("t1"), "{path}");
    vm.send(I::TransferFailed {
        transfer,
        permanent: false,
    });
    vm.send(I::Refresh);
    rig.spawner.run_all();
    let order = finish_downloads(&vm);
    assert_eq!(order.len(), 3, "{order:?}");
    assert!(
        order[2].contains("t1"),
        "the failed one comes last: {order:?}"
    );
}

#[test]
fn a_plan_on_its_way_does_not_bring_back_what_the_user_removed() {
    let (rig, _s) = rig_with(music());
    let vm = start(&rig);
    rig.spawner.run_all();
    finish_downloads(&vm);
    vm.send(I::Refresh);
    vm.send(I::RemoveAll);
    rig.spawner.run_all();
    assert!(finish_downloads(&vm).is_empty());
    assert!(on_device(&rig).is_empty());
    vm.send(I::Refresh);
    rig.spawner.run_all();
    assert_eq!(finish_downloads(&vm).len(), 3, "the next refresh plans");
}

#[test]
fn entfernen_on_a_song_the_smart_downloads_keep_names_them() {
    let (rig, _s) = rig_with(music());
    let vm = start(&rig);
    rig.spawner.run_all();
    finish_downloads(&vm);
    vm.send(I::RemoveSong { id: "t1".into() });
    assert_eq!(
        vm.view().notice.as_deref(),
        Some("Der Song bleibt geladen, weil Smart Downloads ihn behält.")
    );
}

fn started(vm: &SmartDownloadsVm<swiftly_net::MockTransport>) -> Vec<(u64, String)> {
    vm.take_commands()
        .into_iter()
        .filter_map(|c| match c {
            DownloadCommand::Download { transfer, path, .. } => Some((transfer, path)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_host_whose_system_loads_gets_an_album_at_once_also_after_signing_in_later() {
    let (rig, _s) = rig_with(music());
    let vm = vm_for(&rig);
    // Said at start, before an account is there to load for.
    vm.send(I::HandAhead(true));
    vm.send(I::SetFreeSpace(Some(50 * GB)));
    vm.send(wifi());
    answer_listing(&vm, &[]);
    vm.send(I::DownloadCollection {
        reference: CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
    });
    rig.spawner.run_all();
    let batch = started(&vm);
    assert!(batch.len() > 1, "a batch in the front: {batch:?}");
}

#[test]
fn the_background_reaches_the_engine_and_an_old_transfer_is_taken_over() {
    let (rig, _s) = rig_with(music());
    let vm = vm_for(&rig);
    vm.send(I::Background(true));
    vm.send(I::SetFreeSpace(Some(50 * GB)));
    vm.send(wifi());
    answer_listing(&vm, &[]);
    vm.send(I::DownloadCollection {
        reference: CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
    });
    rig.spawner.run_all();
    let batch = started(&vm);
    assert!(batch.len() > 1, "a batch at once: {batch:?}");

    // The next run of the app over the same storage.
    let vm = vm_for(&rig);
    vm.send(I::SetFreeSpace(Some(50 * GB)));
    vm.send(wifi());
    vm.send(I::TransfersAlive {
        transfers: vec![batch[0].clone()],
    });
    answer_listing(&vm, &[]);
    assert!(started(&vm).is_empty(), "the first song still loads");
    vm.send(I::TransferFinished {
        transfer: batch[0].0,
        size: 1_000,
    });
    let next = started(&vm);
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].1, batch[1].1);
}

/// The server goes away in the middle of a plan: the first album opened, the next one does not.
#[test]
fn an_outage_after_some_albums_opened_deletes_no_smart_song() {
    use swiftly_music::MusicError;
    let song = |id: &str, album: &str| Track {
        album_id: Some(album.into()),
        ..Track::new(id, format!("Song {id}"))
    };
    let unavailable = |status| MusicError::Http { status };
    for error in [
        unavailable(503),
        unavailable(502),
        unavailable(504),
        unavailable(429),
        unavailable(408),
        MusicError::Net(swiftly_net::ErrorKind::Network { code: -1009 }),
    ] {
        let songs = vec![song("t1", "a1"), song("t2", "a2"), song("t3", "a3")];
        let (rig, source) = rig_with(music().with_tracks(songs));
        let vm = start(&rig);
        rig.spawner.run_all();
        finish_downloads(&vm);
        assert_eq!(on_device(&rig), ["t1", "t2", "t3"]);
        source.fail_call("album a2", Some(error.clone()));
        let before = source.calls().len();
        vm.send(I::Refresh);
        rig.spawner.run_all();
        let asked = source.calls().split_off(before);
        assert!(
            asked.iter().any(|c| c == "album a1") && asked.iter().any(|c| c == "album a2"),
            "one opened before the other failed: {asked:?}"
        );
        assert_eq!(deletes(&vm.take_commands()), 0, "{error:?}");
        assert_eq!(on_device(&rig), ["t1", "t2", "t3"], "{error:?}");
        assert_eq!(vm.view().state, SmartState::Error, "{error:?}");
    }
}
