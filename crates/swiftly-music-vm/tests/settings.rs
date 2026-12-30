#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

//! The settings view model: defaults, persistence in the host's store, change notices, and what the
//! player reads from it.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::*;
use swiftly_music_vm::{
    Connection, EqPreset, MusicSettingsIntent as I, MusicSettingsVm, QUALITY_LEVELS,
};
use swiftly_settings::{KeyValueStore, MemoryStore, Value};

#[test]
fn defaults_then_writes_reach_the_store_and_survive_a_restart() {
    let store = Arc::new(MemoryStore::new());
    let vm = MusicSettingsVm::new(store.clone());
    let part = vm.part();
    assert_eq!(part.quality_wifi_kbps, 0);
    assert_eq!(
        part.quality_cellular_kbps, 0,
        "the original, also on a mobile network"
    );
    assert_eq!(part.quality_download_kbps, 0);
    assert!(part.loudness_levelling && part.lyrics && part.scrobble && part.cover_tint);
    assert!(part.lyrics_online, "LrcLib is on by default");
    assert!(
        part.autoplay_similar,
        "similar music keeps playing by default"
    );
    assert!(part.wifi_only_downloads);

    vm.send(I::SetQualityCellular(128));
    vm.send(I::SetQualityDownload(200));
    assert_eq!(vm.part().download_kbps(), Some(192), "the nearest level");
    assert_eq!(store.get("quality.download_kbps"), Some(Value::Int(192)));
    vm.send(I::SetScrobble(false));
    vm.send(I::SetLyricsOnline(false));
    assert_eq!(
        store.get("playback.lyrics_online"),
        Some(Value::Bool(false))
    );
    vm.send(I::SetWifiOnlyDownloads(false));
    assert_eq!(store.get("quality.cellular_kbps"), Some(Value::Int(128)));
    assert_eq!(store.get("playback.scrobble"), Some(Value::Bool(false)));
    // A new view model over the same store (the app restarted) reads the same.
    let again = MusicSettingsVm::new(store);
    assert_eq!(*again.part(), *vm.part());
    assert!(!again.part().scrobble);
}

#[test]
fn autoplay_similar_is_on_until_switched_off_and_the_choice_survives_a_restart() {
    let store = Arc::new(MemoryStore::new());
    let vm = MusicSettingsVm::new(store.clone());
    // Nobody touched it: on, and nothing is written (an old install gets the new default).
    assert!(vm.part().autoplay_similar);
    assert_eq!(store.get("playback.autoplay_similar"), None);
    vm.send(I::SetAutoplaySimilar(false));
    assert!(!vm.part().autoplay_similar);
    assert_eq!(
        store.get("playback.autoplay_similar"),
        Some(Value::Bool(false))
    );
    // The app restarted: the explicit "off" stays.
    let again = MusicSettingsVm::new(store.clone());
    assert!(!again.part().autoplay_similar);
    again.send(I::SetAutoplaySimilar(true));
    assert_eq!(
        store.get("playback.autoplay_similar"),
        Some(Value::Bool(true))
    );
}

#[test]
fn a_quality_snaps_to_an_offered_level_and_follows_the_network() {
    let vm = MusicSettingsVm::new(Arc::new(MemoryStore::new()));
    vm.send(I::SetQualityWifi(300));
    vm.send(I::SetQualityCellular(100));
    let part = vm.part();
    assert_eq!(part.quality_wifi_kbps, 320);
    assert_eq!(part.quality_cellular_kbps, 128);
    assert!(QUALITY_LEVELS.contains(&part.quality_wifi_kbps));
    assert_eq!(part.max_kbps(Connection::Wifi), Some(320));
    assert_eq!(part.max_kbps(Connection::Cellular), Some(128));
    vm.send(I::SetQualityWifi(0));
    assert_eq!(
        vm.part().max_kbps(Connection::Wifi),
        None,
        "0 = the original"
    );
}

#[test]
fn listeners_and_the_bell_hear_a_change_once() {
    let vm = MusicSettingsVm::new(Arc::new(MemoryStore::new()));
    let heard = Arc::new(AtomicUsize::new(0));
    let h = heard.clone();
    vm.listen(move |_| {
        h.fetch_add(1, Ordering::SeqCst);
        true
    });
    let gone = Arc::new(AtomicUsize::new(0));
    let g = gone.clone();
    vm.listen(move |_| {
        g.fetch_add(1, Ordering::SeqCst);
        false
    });
    let seen = vm.version();
    vm.send(I::SetLyrics(false));
    assert!(vm.version() > seen);
    // The same value again rings nothing.
    vm.send(I::SetLyrics(false));
    assert_eq!(heard.load(Ordering::SeqCst), 1);
    // A listener that answers "gone" is dropped after its first call.
    vm.send(I::SetLyrics(true));
    assert_eq!(heard.load(Ordering::SeqCst), 2);
    assert_eq!(gone.load(Ordering::SeqCst), 1);
}

#[test]
fn reload_picks_up_a_synced_change() {
    let store = Arc::new(MemoryStore::new());
    let vm = MusicSettingsVm::new(store.clone());
    store
        .set("appearance.cover_tint", Value::Bool(false))
        .expect("set");
    assert!(vm.part().cover_tint, "not read yet");
    vm.send(I::Reload);
    assert!(!vm.part().cover_tint);
}

#[test]
fn the_core_has_one_settings_object_for_everyone() {
    let (rig, _source) = rig_with(music());
    let a = rig.core.settings();
    let b = rig.core.settings();
    a.send(I::SetCoverTint(false));
    assert!(!b.part().cover_tint);
}

#[test]
fn crossfade_and_equalizer_default_to_off_and_survive_a_restart() {
    let store = Arc::new(MemoryStore::new());
    let vm = MusicSettingsVm::new(store.clone());
    let part = vm.part();
    assert_eq!(part.crossfade_s, 0, "exact gapless by default");
    assert_eq!(part.eq_preset, EqPreset::Off);
    assert_eq!(
        part.eq_gains(),
        [0.0; 10],
        "off is flat, so the engine bypasses"
    );
    vm.send(I::SetCrossfade(99));
    assert_eq!(vm.part().crossfade_s, 12, "at most 12 s");
    vm.send(I::SetCrossfade(5));
    vm.send(I::SetEqPreset(EqPreset::Vocal));
    vm.send(I::SetEqBand { band: 0, db: -20 });
    assert_eq!(store.get("playback.crossfade_s"), Some(Value::Int(5)));
    assert_eq!(
        store.get("playback.eq_preset"),
        Some(Value::Str("custom".into()))
    );
    let again = MusicSettingsVm::new(store);
    assert_eq!(again.part().crossfade_s, 5);
    assert_eq!(again.part().eq_preset, EqPreset::Custom);
    assert_eq!(
        again.part().eq_custom,
        [-12, -2, -1, 1, 3, 4, 4, 2, 0, -2],
        "the Vocal curve with the first band at the lowest value"
    );
    assert_eq!(*again.part(), *vm.part());
}

#[test]
fn nur_heruntergeladenes_is_off_until_switched_on_and_survives_a_restart() {
    let store = Arc::new(MemoryStore::new());
    let vm = MusicSettingsVm::new(store.clone());
    assert!(!vm.part().downloaded_only);
    assert_eq!(store.get("library.downloaded_only"), None);
    vm.send(I::SetDownloadedOnly(true));
    assert!(vm.part().downloaded_only);
    assert_eq!(
        store.get("library.downloaded_only"),
        Some(Value::Bool(true))
    );
    let again = MusicSettingsVm::new(store);
    assert!(again.part().downloaded_only);
}

#[test]
fn requests_and_the_question_at_the_start_are_on_until_switched_off() {
    let store = Arc::new(MemoryStore::new());
    let vm = MusicSettingsVm::new(store.clone());
    assert!(vm.part().requests && vm.part().ask_who);
    vm.send(I::SetRequests(false));
    assert!(!vm.part().requests && vm.part().ask_who);
    vm.send(I::SetAskWho(false));
    let again = MusicSettingsVm::new(store);
    assert!(!again.part().requests && !again.part().ask_who);
}
