//! Tests of the smart downloads: the planner, the state machine, and both over the real download
//! manager (a manual album is never evicted, a replan evicts what fell out).

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use swiftly_queue::network::Connection;

use super::*;
use crate::ids::AccountKey;
use crate::model::{AudioFormat, CollectionKind, CollectionRef, Track};
use crate::source::{PlayKind, PlayRoute};

// ---------------------------------------------------------------- helpers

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

fn gb(n: u64) -> u64 {
    n * GB
}

fn on(budget: SmartBudget) -> SmartSettings {
    SmartSettings {
        budget,
        kinds: SmartKinds::default(),
    }
}

fn ids(plan: &SmartPlan) -> Vec<&str> {
    plan.tracks.iter().map(|t| t.id.as_str()).collect()
}

fn none() -> (BTreeSet<String>, BTreeMap<String, u64>) {
    (BTreeSet::new(), BTreeMap::new())
}

// ---------------------------------------------------------------- settings

#[test]
fn budget_levels_and_snapping() {
    assert_eq!(SmartBudget::Off.bytes(), None);
    assert_eq!(SmartBudget::Gb5.bytes(), Some(5_000_000_000));
    assert_eq!(SmartBudget::Gb100.bytes(), Some(100_000_000_000));
    assert_eq!(SmartBudget::from_gb(0), SmartBudget::Off);
    assert_eq!(SmartBudget::from_gb(-3), SmartBudget::Off);
    assert_eq!(SmartBudget::from_gb(7), SmartBudget::Gb5);
    assert_eq!(SmartBudget::from_gb(8), SmartBudget::Gb10);
    assert_eq!(SmartBudget::from_gb(40), SmartBudget::Gb50);
    assert_eq!(SmartBudget::from_gb(1000), SmartBudget::Gb100);
    for b in SmartBudget::ALL {
        assert_eq!(SmartBudget::from_gb(i64::from(b.gb())), b);
    }
}

#[test]
fn kinds_switch_one_at_a_time() {
    let k = SmartKinds::default().with(SmartKind::Recent, false);
    assert!(k.favourites && !k.recent && k.frequent && k.new);
    assert!(!k.has(SmartKind::Recent));
}

// ---------------------------------------------------------------- sizes

#[test]
fn size_from_bytes_then_bitrate_then_defaults() {
    assert_eq!(track_bytes(&song("a", 4_000_000)), 4_000_000);
    let mut t = Track::new("b", "b");
    t.duration_secs = Some(200.0);
    t.format = Some(AudioFormat {
        bitrate_kbps: Some(320),
        ..AudioFormat::default()
    });
    assert_eq!(track_bytes(&t), 8_000_000);
    // No bit rate: 256 kbit/s.
    t.format = None;
    assert_eq!(track_bytes(&t), 6_400_000);
    // Nothing known: 8 MB. A size of 0 does not count as known.
    assert_eq!(track_bytes(&Track::new("c", "c")), 8_000_000);
    assert_eq!(track_bytes(&song("d", 0)), 8_000_000);
}

// ---------------------------------------------------------------- planner

fn candidates() -> SmartCandidates {
    let list = |p: &str, n: usize| -> Vec<Track> {
        (0..n).map(|i| song(&format!("{p}{i}"), gb(1))).collect()
    };
    SmartCandidates {
        favourites: list("f", 3),
        recent: list("r", 3),
        frequent: list("q", 3),
        new: list("n", 3),
    }
}

#[test]
fn priority_is_favourites_recent_frequent_new() {
    let (manual, sizes) = none();
    let plan = plan(&on(SmartBudget::Gb10), &candidates(), &manual, &sizes);
    assert_eq!(
        ids(&plan),
        ["f0", "f1", "f2", "r0", "r1", "r2", "q0", "q1", "q2", "n0"]
    );
    assert_eq!(plan.bytes, gb(10));
}

#[test]
fn a_full_budget_cuts_the_lowest_priority() {
    let (manual, sizes) = none();
    let plan = plan(&on(SmartBudget::Gb5), &candidates(), &manual, &sizes);
    assert_eq!(ids(&plan), ["f0", "f1", "f2", "r0", "r1"]);
}

#[test]
fn off_plans_nothing_and_a_switched_off_kind_is_skipped() {
    let (manual, sizes) = none();
    assert_eq!(
        plan(&on(SmartBudget::Off), &candidates(), &manual, &sizes),
        SmartPlan::default()
    );
    let settings = SmartSettings {
        budget: SmartBudget::Gb5,
        kinds: SmartKinds::default().with(SmartKind::Favourites, false),
    };
    let plan = plan(&settings, &candidates(), &manual, &sizes);
    assert_eq!(ids(&plan), ["r0", "r1", "r2", "q0", "q1"]);
}

#[test]
fn a_song_counts_once_under_its_highest_kind() {
    let mut c = candidates();
    c.recent.insert(0, song("f1", gb(1)));
    let (manual, sizes) = none();
    let plan = plan(&on(SmartBudget::Gb5), &c, &manual, &sizes);
    assert_eq!(ids(&plan), ["f0", "f1", "f2", "r0", "r1"]);
}

#[test]
fn a_song_that_does_not_fit_is_skipped_and_a_smaller_one_still_loads() {
    let c = SmartCandidates {
        favourites: vec![
            song("big", gb(4)),
            song("huge", gb(4)),
            song("small", gb(1)),
        ],
        ..SmartCandidates::default()
    };
    let (manual, sizes) = none();
    let plan = plan(&on(SmartBudget::Gb5), &c, &manual, &sizes);
    assert_eq!(ids(&plan), ["big", "small"]);
}

#[test]
fn manual_songs_are_left_out_and_do_not_use_the_budget() {
    let manual: BTreeSet<String> = ["f0", "r0"].into_iter().map(str::to_owned).collect();
    let plan = plan(
        &on(SmartBudget::Gb5),
        &candidates(),
        &manual,
        &BTreeMap::new(),
    );
    assert_eq!(ids(&plan), ["f1", "f2", "r1", "r2", "q0"]);
    assert_eq!(plan.skipped_manual, 2);
}

#[test]
fn audiobook_parts_never_load() {
    let mut part = song("p", 1000);
    part.is_audiobook_part = true;
    let c = SmartCandidates {
        favourites: vec![part, song("a", 1000)],
        ..SmartCandidates::default()
    };
    let (manual, sizes) = none();
    assert_eq!(
        ids(&plan(&on(SmartBudget::Gb5), &c, &manual, &sizes)),
        ["a"]
    );
}

#[test]
fn the_real_size_of_a_loaded_file_counts() {
    let c = SmartCandidates {
        favourites: vec![song("a", gb(1)), song("b", gb(1))],
        ..SmartCandidates::default()
    };
    // `a` turned out to be 5 GB on the device: it fills the budget, `b` does not fit.
    let sizes: BTreeMap<String, u64> = [("a".to_owned(), gb(5))].into();
    let plan = plan(&on(SmartBudget::Gb5), &c, &BTreeSet::new(), &sizes);
    assert_eq!(ids(&plan), ["a"]);
    assert_eq!(plan.bytes, gb(5));
}

// ---------------------------------------------------------------- machine

fn use_of(total: usize, done: usize, auto_bytes: u64) -> SmartUse {
    SmartUse {
        total,
        done,
        auto_bytes,
        manual_bytes: 0,
    }
}

fn running(settings: SmartSettings) -> SmartMachine {
    let mut m = SmartMachine::new(SmartSettings::default());
    m.event(SmartEvent::Environment {
        network_ok: true,
        free_space: Some(gb(50)),
    });
    m.event(SmartEvent::Settings(settings));
    m
}

fn plan_ready(m: &mut SmartMachine, tracks: Vec<Track>) -> Vec<SmartCommand> {
    m.event(SmartEvent::PlanReady {
        settings: m.settings(),
        plan: SmartPlan {
            tracks,
            ..SmartPlan::default()
        },
    })
}

#[test]
fn from_off_through_planning_and_downloading_to_up_to_date() {
    let s = on(SmartBudget::Gb5);
    let mut m = SmartMachine::new(SmartSettings::default());
    assert_eq!(m.state(), SmartState::Off);
    assert_eq!(m.event(SmartEvent::Settings(s)), [SmartCommand::Plan(s)]);
    assert_eq!(m.state(), SmartState::Planning);
    let tracks = vec![song("a", 10), song("b", 10)];
    let out = plan_ready(&mut m, tracks.clone());
    assert_eq!(out, [SmartCommand::Apply(tracks)]);
    // Nothing reported yet: the network is not known to be fine.
    assert_eq!(m.state(), SmartState::PausedNoWifi);
    m.event(SmartEvent::Environment {
        network_ok: true,
        free_space: Some(gb(50)),
    });
    m.event(SmartEvent::Progress(use_of(2, 1, 10)));
    assert_eq!(
        m.state(),
        SmartState::Downloading {
            done: 1,
            total: 2,
            bytes: 10
        }
    );
    m.event(SmartEvent::Progress(use_of(2, 2, 20)));
    assert_eq!(m.state(), SmartState::UpToDate);
}

#[test]
fn an_empty_plan_is_up_to_date_and_clears_the_set() {
    let mut m = running(on(SmartBudget::Gb5));
    assert_eq!(
        plan_ready(&mut m, Vec::new()),
        [SmartCommand::Apply(vec![])]
    );
    assert_eq!(m.state(), SmartState::UpToDate);
}

#[test]
fn switching_off_removes_the_smart_songs() {
    let mut m = running(on(SmartBudget::Gb5));
    plan_ready(&mut m, vec![song("a", 10)]);
    let out = m.event(SmartEvent::Settings(on(SmartBudget::Off)));
    assert_eq!(out, [SmartCommand::Apply(vec![])]);
    assert_eq!(m.state(), SmartState::Off);
    // Off plans nothing on a refresh, but clears what a run before left behind.
    assert_eq!(m.event(SmartEvent::Refresh), [SmartCommand::Apply(vec![])]);
    assert_eq!(m.state(), SmartState::Off);
}

#[test]
fn waiting_for_wifi_and_back() {
    let mut m = running(on(SmartBudget::Gb5));
    plan_ready(&mut m, vec![song("a", 10)]);
    m.event(SmartEvent::Progress(use_of(1, 0, 0)));
    assert!(matches!(m.state(), SmartState::Downloading { .. }));
    let out = m.event(SmartEvent::Environment {
        network_ok: false,
        free_space: Some(gb(50)),
    });
    assert!(out.is_empty(), "the manager waits by itself: {out:?}");
    assert_eq!(m.state(), SmartState::PausedNoWifi);
    m.event(SmartEvent::Environment {
        network_ok: true,
        free_space: Some(gb(50)),
    });
    assert!(matches!(m.state(), SmartState::Downloading { .. }));
}

#[test]
fn low_disk_pauses_once_and_resumes_when_space_is_back() {
    let mut m = running(on(SmartBudget::Gb5));
    plan_ready(&mut m, vec![song("a", 10)]);
    m.event(SmartEvent::Progress(use_of(1, 0, 0)));
    let low = SmartEvent::Environment {
        network_ok: true,
        free_space: Some(LOW_DISK_BYTES - 1),
    };
    assert_eq!(m.event(low.clone()), [SmartCommand::Pause]);
    assert_eq!(m.state(), SmartState::PausedLowDisk);
    // A second report of the same does not pause again.
    assert!(m.event(low).is_empty());
    // Exactly 2 GB is enough.
    let out = m.event(SmartEvent::Environment {
        network_ok: true,
        free_space: Some(LOW_DISK_BYTES),
    });
    assert_eq!(out, [SmartCommand::Resume]);
    assert!(matches!(m.state(), SmartState::Downloading { .. }));
}

#[test]
fn low_disk_holds_through_a_plan_and_lets_go_as_soon_as_space_is_back() {
    let s = on(SmartBudget::Gb5);
    let environment = |free| SmartEvent::Environment {
        network_ok: true,
        free_space: Some(free),
    };
    let mut m = running(s);
    plan_ready(&mut m, vec![song("a", 10)]);
    m.event(SmartEvent::Progress(use_of(1, 0, 0)));
    assert_eq!(
        m.event(environment(LOW_DISK_BYTES - 1)),
        [SmartCommand::Pause]
    );
    // No song starts for the time of a plan, only to be stopped after it.
    assert_eq!(m.event(SmartEvent::Refresh), [SmartCommand::Plan(s)]);
    assert_eq!(
        plan_ready(&mut m, vec![song("a", 10)]),
        [SmartCommand::Apply(vec![song("a", 10)])]
    );
    assert_eq!(m.state(), SmartState::PausedLowDisk);
    // A plan that fails does not keep them back once there is space.
    m.event(SmartEvent::Refresh);
    assert!(m.event(SmartEvent::PlanFailed).is_empty());
    assert_eq!(m.event(environment(LOW_DISK_BYTES)), [SmartCommand::Resume]);
}

#[test]
fn low_disk_with_nothing_left_to_load_is_up_to_date() {
    let mut m = running(on(SmartBudget::Gb5));
    plan_ready(&mut m, vec![song("a", 10)]);
    m.event(SmartEvent::Progress(use_of(1, 1, 10)));
    assert!(
        m.event(SmartEvent::Environment {
            network_ok: true,
            free_space: Some(0),
        })
        .is_empty()
    );
    assert_eq!(m.state(), SmartState::UpToDate);
}

#[test]
fn a_failed_plan_is_an_error_and_the_next_refresh_tries_again() {
    let s = on(SmartBudget::Gb5);
    let mut m = running(s);
    m.event(SmartEvent::PlanFailed);
    assert_eq!(m.state(), SmartState::Error);
    assert_eq!(m.event(SmartEvent::Refresh), [SmartCommand::Plan(s)]);
    assert_eq!(m.state(), SmartState::Planning);
}

#[test]
fn a_plan_for_old_settings_is_not_applied() {
    let old = on(SmartBudget::Gb5);
    let new = on(SmartBudget::Gb25);
    let mut m = running(old);
    // The user changes the budget while the plan for the old one runs: no second Plan yet.
    assert!(m.event(SmartEvent::Settings(new)).is_empty());
    let out = m.event(SmartEvent::PlanReady {
        settings: old,
        plan: SmartPlan {
            tracks: vec![song("a", 1)],
            ..SmartPlan::default()
        },
    });
    assert_eq!(out, [SmartCommand::Plan(new)]);
    assert_eq!(m.state(), SmartState::Planning);
    assert_eq!(
        plan_ready(&mut m, vec![song("b", 1)]),
        [SmartCommand::Apply(vec![song("b", 1)])]
    );
}

#[test]
fn a_refresh_while_planning_plans_once_more_afterwards() {
    let s = on(SmartBudget::Gb5);
    let mut m = running(s);
    assert!(m.event(SmartEvent::Refresh).is_empty());
    assert_eq!(
        plan_ready(&mut m, vec![song("a", 1)]),
        [SmartCommand::Plan(s)]
    );
    assert_eq!(m.state(), SmartState::Planning);
}

#[test]
fn commands_become_manager_intents() {
    assert_eq!(
        apply_intent(&SmartCommand::Plan(on(SmartBudget::Gb5)), 0),
        None
    );
    assert_eq!(
        apply_intent(&SmartCommand::Pause, 0),
        Some(Intent::HoldSmart(true))
    );
    assert_eq!(
        apply_intent(&SmartCommand::Resume, 0),
        Some(Intent::HoldSmart(false))
    );
    assert_eq!(
        apply_intent(&SmartCommand::Apply(Vec::new()), 0),
        Some(Intent::Remove {
            key: SMART_KEY.into()
        })
    );
    let Some(Intent::Add {
        reference, tracks, ..
    }) = apply_intent(&SmartCommand::Apply(vec![song("a", 1)]), 5)
    else {
        panic!("expected an Add");
    };
    assert_eq!(reference.key(), SMART_KEY);
    assert_eq!(tracks.len(), 1);
}

// ---------------------------------------------------------------- over the manager

struct Routes;

impl DownloadRoutes for Routes {
    fn route_for(&self, track: &Track) -> Option<PlayRoute> {
        Some(PlayRoute {
            address: format!("https://server/{}", track.id),
            mime: None,
            kind: PlayKind::Direct,
            format: track.format.clone(),
            transcode: None,
            session: None,
        })
    }
}

fn manager() -> Offline {
    let mut o = Offline::new(
        &AccountKey::new("https://music.example", "u1"),
        Directory::new(),
        false,
    );
    o.event(
        Event::NetworkChanged {
            connection: Connection::Wifi,
            now: 0.0,
        },
        &Routes,
    );
    o
}

/// Answers every download with a finished file of the size the song announced, until none runs.
fn settle(o: &mut Offline, mut commands: Vec<Command>, sizes: &BTreeMap<String, u64>) {
    let mut guard = 0;
    while let Some(Command::Download { transfer, url, .. }) = commands
        .iter()
        .find(|c| matches!(c, Command::Download { .. }))
        .cloned()
    {
        guard += 1;
        assert!(guard < 500, "downloads do not end");
        let id = url.rsplit('/').next().unwrap_or_default().to_owned();
        commands = o.event(
            Event::Finished {
                transfer,
                size: sizes.get(&id).copied().unwrap_or(1000),
                now: 10,
            },
            &Routes,
        );
    }
}

fn apply(o: &mut Offline, settings: &SmartSettings, c: &SmartCandidates) -> SmartPlan {
    let dir = o.directory();
    let manual: BTreeSet<String> = dir.manual_ids().into_iter().map(str::to_owned).collect();
    let made = plan(settings, c, &manual, &dir.sizes());
    let sizes: BTreeMap<String, u64> = made
        .tracks
        .iter()
        .map(|t| (t.id.clone(), track_bytes(t)))
        .collect();
    let intent = apply_intent(&SmartCommand::Apply(made.tracks.clone()), 100).expect("intent");
    let out = o.intent(intent, &Routes);
    settle(o, out, &sizes);
    made
}

fn manual_album(o: &mut Offline, id: &str, tracks: &[Track]) {
    let out = o.intent(
        Intent::Add {
            reference: CollectionRef::new(CollectionKind::Album, id, id),
            tracks: tracks.to_vec(),
            free_space: None,
            now: 1,
        },
        &Routes,
    );
    let sizes = tracks
        .iter()
        .map(|t| (t.id.clone(), track_bytes(t)))
        .collect();
    settle(o, out, &sizes);
}

#[test]
fn a_song_the_server_refuses_for_good_is_not_waited_for() {
    let mut o = manager();
    let c = SmartCandidates {
        favourites: vec![song("a", 1000), song("b", 1000), song("c", 1000)],
        ..SmartCandidates::default()
    };
    let made = plan(
        &on(SmartBudget::Gb5),
        &c,
        &BTreeSet::new(),
        &BTreeMap::new(),
    );
    let intent = apply_intent(&SmartCommand::Apply(made.tracks), 100).expect("intent");
    let mut todo = o.intent(intent, &Routes);
    while let Some(command) = todo.pop() {
        if let Command::Download { transfer, url, .. } = command {
            let event = if url.ends_with("/b") {
                Event::Failed {
                    transfer,
                    kind: FailKind::Permanent,
                }
            } else {
                Event::Finished {
                    transfer,
                    size: 1000,
                    now: 10,
                }
            };
            todo.extend(o.event(event, &Routes));
        }
    }
    assert_eq!(o.song_state("b"), SongState::Failed);
    let usage = o.smart_use();
    assert_eq!((usage.total, usage.done), (2, 2));
}

#[test]
fn a_replan_evicts_what_fell_out_but_never_a_manual_song() {
    let mut o = manager();
    let album_tracks = vec![song("m1", 1000), song("m2", 1000)];
    manual_album(&mut o, "al", &album_tracks);
    // Candidates: m1 is also a favourite (manual: skipped), a and b are new.
    let c = SmartCandidates {
        favourites: vec![song("m1", 1000), song("a", 1000)],
        new: vec![song("b", 1000)],
        ..SmartCandidates::default()
    };
    let first = apply(&mut o, &on(SmartBudget::Gb5), &c);
    assert_eq!(ids(&first), ["a", "b"]);
    for id in ["m1", "m2", "a", "b"] {
        assert!(o.directory().is_loaded(id), "{id} should be on the device");
    }
    let usage = o.directory().smart_use();
    assert_eq!((usage.total, usage.done), (2, 2));
    assert_eq!(usage.auto_bytes, 2000);
    assert_eq!(usage.manual_bytes, 2000);

    // The favourites change: `a` is gone, `m2` (manual) is suggested now.
    let c2 = SmartCandidates {
        favourites: vec![song("m2", 1000), song("b", 1000)],
        ..SmartCandidates::default()
    };
    let second = apply(&mut o, &on(SmartBudget::Gb5), &c2);
    assert_eq!(ids(&second), ["b"]);
    assert!(!o.directory().is_loaded("a"), "a fell out and goes");
    for id in ["m1", "m2", "b"] {
        assert!(o.directory().is_loaded(id), "{id} stays");
    }
    // Off: every smart song goes, the album stays.
    let out = o.intent(
        apply_intent(&SmartCommand::Apply(Vec::new()), 200).expect("intent"),
        &Routes,
    );
    assert!(out.iter().any(|c| matches!(c, Command::Delete { .. })));
    assert!(!o.directory().is_loaded("b"));
    assert!(o.directory().is_loaded("m1") && o.directory().is_loaded("m2"));
    assert_eq!(o.directory().smart_use().total, 0);
}

#[test]
fn the_smart_set_is_no_collection_of_the_user() {
    let mut o = manager();
    let c = SmartCandidates {
        favourites: vec![song("a", 1000)],
        ..SmartCandidates::default()
    };
    apply(&mut o, &on(SmartBudget::Gb5), &c);
    assert!(o.directory().smart().is_some());
    assert!(
        o.directory()
            .collections_of(CollectionKind::Playlist)
            .is_empty()
    );
    assert!(o.downloaded().playlists.is_empty());
}

#[test]
fn a_manual_download_queues_before_the_smart_set() {
    let mut o = manager();
    o.intent(Intent::Stop, &Routes);
    let c = SmartCandidates {
        favourites: vec![song("s1", 1000), song("s2", 1000)],
        ..SmartCandidates::default()
    };
    let first = plan(
        &on(SmartBudget::Gb5),
        &c,
        &BTreeSet::new(),
        &BTreeMap::new(),
    );
    o.intent(
        apply_intent(&SmartCommand::Apply(first.tracks), 5).expect("intent"),
        &Routes,
    );
    o.intent(
        Intent::Add {
            reference: CollectionRef::new(CollectionKind::Album, "al", "al"),
            tracks: vec![song("m1", 1000)],
            free_space: None,
            now: 50,
        },
        &Routes,
    );
    let queue: Vec<&str> = o
        .directory()
        .queue()
        .into_iter()
        .map(|t| t.id.as_str())
        .collect();
    assert_eq!(queue, ["m1", "s1", "s2"]);
}

// ---------------------------------------------------------------- properties

fn arb_track() -> impl Strategy<Value = Track> {
    (0usize..14, prop::option::of(1_000u64..3_000_000_000)).prop_map(|(i, size)| {
        let mut t = Track::new(format!("t{i}"), format!("t{i}"));
        // The same id always has the same size, as on a real server.
        t.size_bytes = size.map(|_| (i as u64 + 1) * 400_000_000);
        t.duration_secs = Some(100.0 + i as f64 * 20.0);
        t
    })
}

fn arb_candidates() -> impl Strategy<Value = SmartCandidates> {
    let list = || prop::collection::vec(arb_track(), 0..10);
    (list(), list(), list(), list()).prop_map(|(favourites, recent, frequent, new)| {
        SmartCandidates {
            favourites,
            recent,
            frequent,
            new,
        }
    })
}

fn arb_settings() -> impl Strategy<Value = SmartSettings> {
    (0usize..6, any::<[bool; 4]>()).prop_map(|(b, k)| SmartSettings {
        budget: SmartBudget::ALL[b],
        kinds: SmartKinds {
            favourites: k[0],
            recent: k[1],
            frequent: k[2],
            new: k[3],
        },
    })
}

fn arb_manual() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set((0usize..14).prop_map(|i| format!("t{i}")), 0..6)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// The plan never exceeds the budget, never holds a manual or a duplicate song, and only
    /// songs of the kinds that are on.
    #[test]
    fn the_plan_stays_in_budget_and_out_of_the_users_songs(
        settings in arb_settings(),
        c in arb_candidates(),
        manual in arb_manual(),
    ) {
        let made = plan(&settings, &c, &manual, &BTreeMap::new());
        let budget = settings.budget.bytes().unwrap_or(0);
        let total: u64 = made.tracks.iter().map(track_bytes).sum();
        prop_assert!(total <= budget);
        prop_assert_eq!(total, made.bytes);
        let mut seen = BTreeSet::new();
        for t in &made.tracks {
            prop_assert!(!manual.contains(&t.id), "manual song planned: {}", t.id);
            prop_assert!(seen.insert(t.id.clone()), "duplicate {}", t.id);
            let offered = SmartKind::ALL
                .into_iter()
                .filter(|k| settings.kinds.has(*k))
                .any(|k| c.of(k).iter().any(|x| x.id == t.id));
            prop_assert!(offered, "{} is of no enabled kind", t.id);
        }
    }

    /// Planning is idempotent: again with the same input, and again once the plan is loaded.
    #[test]
    fn replanning_gives_the_same_plan(
        settings in arb_settings(),
        c in arb_candidates(),
        manual in arb_manual(),
    ) {
        let first = plan(&settings, &c, &manual, &BTreeMap::new());
        prop_assert_eq!(&first, &plan(&settings, &c, &manual, &BTreeMap::new()));
        let loaded: BTreeMap<String, u64> =
            first.tracks.iter().map(|t| (t.id.clone(), track_bytes(t))).collect();
        prop_assert_eq!(&first, &plan(&settings, &c, &manual, &loaded));
    }

    /// Over the real manager and a run of changing plans: the user's songs are never evicted, the
    /// smart songs stay in budget, and no file is left that nothing needs.
    #[test]
    fn manual_songs_survive_any_run_of_plans(
        manual_ids in prop::collection::btree_set(0usize..14, 1..6),
        rounds in prop::collection::vec((arb_settings(), arb_candidates()), 1..6),
    ) {
        let mut o = manager();
        let manual_tracks: Vec<Track> = manual_ids
            .iter()
            .map(|i| {
                let mut t = song(&format!("t{i}"), 1000);
                t.size_bytes = Some((*i as u64 + 1) * 400_000_000);
                t
            })
            .collect();
        manual_album(&mut o, "al", &manual_tracks);
        for (settings, c) in rounds {
            let made = apply(&mut o, &settings, &c);
            let dir = o.directory();
            for t in &manual_tracks {
                prop_assert!(dir.is_loaded(&t.id), "manual {} was evicted", t.id);
            }
            let budget = settings.budget.bytes().unwrap_or(0);
            prop_assert!(dir.smart_use().auto_bytes <= budget);
            let wanted: BTreeSet<&str> = made.tracks.iter().map(|t| t.id.as_str()).collect();
            let manual: BTreeSet<&str> = manual_tracks.iter().map(|t| t.id.as_str()).collect();
            for f in dir.files() {
                prop_assert!(
                    wanted.contains(f.track.id.as_str()) || manual.contains(f.track.id.as_str()),
                    "{} is on the device and nothing wants it",
                    f.track.id
                );
            }
        }
    }
}

// ---------------------------------------------------------------- a killed run

/// The disk and the host's side of the manager: what lands, what is deleted, what was saved.
/// `kill` loses the commands that did not run yet, as a killed app does.
struct Device {
    /// Name to size, the account's folder.
    disk: BTreeMap<String, u64>,
    /// The running transfer: id, file name, size.
    inflight: Option<(u64, String, u64)>,
    /// What the last `Save` wrote.
    saved: Directory,
    /// Deletes the host has not run yet.
    deletes: Vec<String>,
    sizes: BTreeMap<String, u64>,
}

fn account() -> AccountKey {
    AccountKey::new("https://music.example", "u1")
}

fn name_of(id: &str) -> String {
    format!("{}.flac", file_stem(id))
}

impl Device {
    fn new(sizes: BTreeMap<String, u64>) -> Self {
        Self {
            disk: BTreeMap::new(),
            inflight: None,
            saved: Directory::new(),
            deletes: Vec::new(),
            sizes,
        }
    }

    /// Takes what the manager asked for: saves, starts a transfer, queues deletes.
    fn take(&mut self, o: &Offline, commands: Vec<Command>) {
        for c in commands {
            match c {
                Command::Save => self.saved = o.directory().clone(),
                Command::Download {
                    transfer,
                    url,
                    path,
                    ..
                } => {
                    let id = url.rsplit('/').next().unwrap_or_default();
                    let name = path.rsplit('/').next().unwrap_or_default().to_owned();
                    self.inflight =
                        Some((transfer, name, self.sizes.get(id).copied().unwrap_or(1)));
                }
                Command::Cancel { transfer } => {
                    if self.inflight.as_ref().is_some_and(|(t, ..)| *t == transfer) {
                        self.inflight = None;
                    }
                }
                Command::Delete { path } => {
                    self.deletes
                        .push(path.rsplit('/').next().unwrap_or_default().to_owned());
                }
                _ => {}
            }
        }
    }

    fn run_deletes(&mut self) {
        for name in std::mem::take(&mut self.deletes) {
            self.disk.remove(&name);
        }
    }

    /// The transfer ends: the file lands and the manager is told.
    fn finish(&mut self, o: &mut Offline) {
        self.run_deletes();
        let Some((transfer, name, size)) = self.inflight.take() else {
            return;
        };
        self.disk.insert(name, size);
        let out = o.event(
            Event::Finished {
                transfer,
                size,
                now: 10,
            },
            &Routes,
        );
        self.take(o, out);
    }

    /// The listing the host sends at start.
    fn listing(&self) -> Vec<DiskFile> {
        self.disk
            .iter()
            .map(|(name, size)| DiskFile {
                name: name.clone(),
                size: *size,
            })
            .collect()
    }

    /// A new run over what was saved: the manager asks for the folder and is set right by it.
    fn restart(&mut self, now: i64) -> Offline {
        self.inflight = None;
        let mut o = Offline::new(&account(), self.saved.clone(), false);
        let scan = o.scan_request();
        assert!(matches!(scan, Command::ListFolder { .. }));
        let out = o.event(
            Event::NetworkChanged {
                connection: Connection::Wifi,
                now: 0.0,
            },
            &Routes,
        );
        assert!(out.is_empty(), "nothing loads before the listing: {out:?}");
        self.take(&o, out);
        let out = o.event(
            Event::FolderListed {
                files: self.listing(),
                now,
            },
            &Routes,
        );
        self.take(&o, out);
        o
    }
}

fn smart_tracks(ids: &[usize]) -> Vec<Track> {
    ids.iter()
        .map(|i| song(&format!("t{i}"), 1_000 + *i as u64))
        .collect()
}

#[test]
fn files_of_a_killed_run_are_taken_over_or_deleted() {
    let wanted = smart_tracks(&[1, 2]);
    let sizes: BTreeMap<String, u64> = [("t1", 1_001), ("t2", 1_002), ("t3", 1_003)]
        .map(|(k, v)| (k.to_owned(), v))
        .into();
    let mut dev = Device::new(sizes);
    let mut o = dev.restart(1);
    let out = o.intent(
        apply_intent(&SmartCommand::Apply(wanted), 5).expect("intent"),
        &Routes,
    );
    dev.take(&o, out);
    dev.finish(&mut o); // t1 is on the disk and in the index
    assert!(dev.saved.is_loaded("t1"));
    // t2 lands while the app is dead: on the disk, not in the index. A half file and a file of
    // a song nobody wants lie there too; the old app's index must stay.
    dev.disk.insert(name_of("t2"), 1_002);
    dev.disk.insert(format!("{}.part", name_of("t2")), 400);
    dev.disk.insert(name_of("t3"), 1_003);
    dev.disk.insert("verzeichnis.json".into(), 77);
    let o = dev.restart(2);
    dev.run_deletes();
    assert!(o.directory().is_loaded("t1") && o.directory().is_loaded("t2"));
    assert!(dev.saved.is_loaded("t2"), "the adoption is saved");
    assert_eq!(dev.disk.keys().cloned().collect::<Vec<_>>(), {
        let mut v = vec![name_of("t1"), name_of("t2"), "verzeichnis.json".to_owned()];
        v.sort();
        v
    });
    assert!(o.loading().is_none(), "everything planned is on the device");
}

#[test]
fn a_whole_file_needs_the_size_the_server_gave() {
    let mut dev = Device::new(BTreeMap::new());
    let mut o = dev.restart(1);
    let out = o.intent(
        apply_intent(&SmartCommand::Apply(smart_tracks(&[1])), 5).expect("intent"),
        &Routes,
    );
    dev.take(&o, out);
    dev.inflight = None;
    // A file that is shorter than the server says is a broken one, not a loaded song.
    dev.disk.insert(name_of("t1"), 10);
    let o = dev.restart(2);
    dev.run_deletes();
    assert!(!o.directory().is_loaded("t1"));
    assert!(dev.disk.is_empty());
    assert!(o.loading().is_some(), "it loads again");
}

#[test]
fn a_recorded_file_that_is_gone_is_queued_again_and_nothing_loads_before_the_listing() {
    let mut dev = Device::new(BTreeMap::from([("t1".to_owned(), 1_001)]));
    let mut o = dev.restart(1);
    let out = o.intent(
        apply_intent(&SmartCommand::Apply(smart_tracks(&[1])), 5).expect("intent"),
        &Routes,
    );
    dev.take(&o, out);
    dev.finish(&mut o);
    dev.disk.clear(); // the system emptied the folder
    let mut again = Offline::new(&account(), dev.saved.clone(), false);
    let _ = again.scan_request();
    again.event(
        Event::NetworkChanged {
            connection: Connection::Wifi,
            now: 0.0,
        },
        &Routes,
    );
    // The route to load exists, but the manager waits for the listing.
    let out = again.intent(Intent::Continue, &Routes);
    assert!(
        !out.iter().any(|c| matches!(c, Command::Download { .. })),
        "{out:?}"
    );
    let out = again.event(
        Event::FolderListed {
            files: Vec::new(),
            now: 3,
        },
        &Routes,
    );
    assert!(!again.directory().is_loaded("t1"));
    assert!(out.iter().any(|c| matches!(c, Command::Save)));
    assert!(
        out.iter().any(|c| matches!(c, Command::Download { .. })),
        "{out:?}"
    );
}

#[test]
fn transfer_ids_do_not_repeat_across_runs() {
    // A late report of a transfer of a killed run must not meet a new transfer: ids start at the
    // clock, far above anything a counter from 1 would reach.
    let mut o = manager();
    let out = o.intent(
        apply_intent(&SmartCommand::Apply(smart_tracks(&[1])), 5).expect("intent"),
        &Routes,
    );
    let Some(Command::Download { transfer, .. }) = out
        .into_iter()
        .find(|c| matches!(c, Command::Download { .. }))
    else {
        panic!("a download");
    };
    assert!(transfer > 1 << 40, "{transfer}");
}

/// What a test run can do between the start and the end.
#[derive(Debug, Clone)]
enum Op {
    /// The smart set becomes these songs (indices into the ten songs).
    Smart(Vec<usize>),
    /// The smart downloads go off.
    Off,
    /// The running transfer ends.
    Finish,
    /// The app is killed; the flags say what happens around it, then it starts again.
    Kill {
        /// The running transfer's file lands, unreported.
        land: bool,
        /// A half file of it stays.
        part: bool,
        /// How many of the host's queued deletes ran before the kill (0 = none).
        deletes_run: usize,
    },
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => prop::collection::vec(0usize..10, 0..8).prop_map(Op::Smart),
        1 => Just(Op::Off),
        4 => Just(Op::Finish),
        3 => (any::<bool>(), any::<bool>(), 0usize..4)
            .prop_map(|(land, part, deletes_run)| Op::Kill { land, part, deletes_run }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// Any run of plans, finishes, kills and restarts, then Off: no smart file is left on the
    /// disk or in the index, and every file of the user's album is intact (a song both the user
    /// and the smart set want counts as the user's).
    #[test]
    fn off_ends_with_no_smart_file_and_every_manual_file(
        shared in any::<bool>(),
        ops in prop::collection::vec(arb_op(), 0..24),
    ) {
        let all = smart_tracks(&(0..10).collect::<Vec<_>>());
        let sizes: BTreeMap<String, u64> =
            all.iter().map(|t| (t.id.clone(), t.size_bytes.unwrap_or(1))).collect();
        let mut manual: Vec<Track> = vec![song("m1", 2_001), song("m2", 2_002)];
        if shared {
            manual.push(all[0].clone());
        }
        let mut sizes = sizes;
        for t in &manual {
            sizes.insert(t.id.clone(), t.size_bytes.unwrap_or(1));
        }
        let mut dev = Device::new(sizes);
        let mut o = dev.restart(1);
        let out = o.intent(
            Intent::Add {
                reference: CollectionRef::new(CollectionKind::Album, "al", "al"),
                tracks: manual.clone(),
                free_space: None,
                now: 1,
            },
            &Routes,
        );
        dev.take(&o, out);
        for _ in 0..manual.len() {
            dev.finish(&mut o);
        }
        prop_assert!(manual.iter().all(|t| dev.disk.contains_key(&name_of(&t.id))));

        for op in ops {
            match op {
                Op::Smart(ids) => {
                    let intent = apply_intent(&SmartCommand::Apply(smart_tracks(&ids)), 5)
                        .expect("intent");
                    let out = o.intent(intent, &Routes);
                    dev.take(&o, out);
                }
                Op::Off => {
                    let intent = apply_intent(&SmartCommand::Apply(Vec::new()), 6).expect("intent");
                    let out = o.intent(intent, &Routes);
                    dev.take(&o, out);
                }
                Op::Finish => dev.finish(&mut o),
                Op::Kill { land, part, deletes_run } => {
                    if let Some((_, name, size)) = dev.inflight.clone() {
                        if land {
                            dev.disk.insert(name.clone(), size);
                        }
                        if part {
                            dev.disk.insert(format!("{name}.part"), size / 2);
                        }
                    }
                    let run = deletes_run.min(dev.deletes.len());
                    let kept = dev.deletes.split_off(run);
                    dev.run_deletes();
                    drop(kept); // the rest of the commands died with the app
                    o = dev.restart(7);
                }
            }
        }
        // The user switches off, the host runs everything, the app restarts once more.
        let intent = apply_intent(&SmartCommand::Apply(Vec::new()), 9).expect("intent");
        let out = o.intent(intent, &Routes);
        dev.take(&o, out);
        for _ in 0..4 {
            dev.finish(&mut o);
        }
        dev.run_deletes();
        let o = dev.restart(11);
        dev.run_deletes();

        let want: BTreeSet<String> = manual.iter().map(|t| name_of(&t.id)).collect();
        let have: BTreeSet<String> = dev.disk.keys().cloned().collect();
        prop_assert_eq!(&have, &want, "the disk holds the user's files and nothing else");
        for t in &manual {
            prop_assert!(o.directory().is_loaded(&t.id), "{} left the index", t.id);
        }
        prop_assert_eq!(o.directory().files().count(), manual.len());
        prop_assert!(dev.saved.smart().is_none());
    }
}
