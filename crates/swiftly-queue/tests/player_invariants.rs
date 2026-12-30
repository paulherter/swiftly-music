//! Property test for the audio player: whatever mix of intents, engine events and host answers
//! arrives (also stale and nonsensical ones), the machine never panics and never reaches an
//! impossible state, and the reports to the server keep their order: every start is followed by
//! at most one stop for the same entry, progress only comes inside a run, one run at a time.
//! (New test; the old player had no such check.)

use std::collections::VecDeque;

use proptest::prelude::*;
use swiftly_queue::item::QueueItem;
use swiftly_queue::network::Connection;
use swiftly_queue::play_rule::{PlayKind, PlayPath};
use swiftly_queue::player::{
    AudioEvent, Command, EngineCommand, FailKind, Input, Intent, Now, Player, ReportKind,
    Resolution, Scrobble, Settings, State,
};
use swiftly_queue::queue::{EntryId, Queue, Repeat, SplitMix64};

#[derive(Debug, Clone)]
enum Step {
    PlayQueue(usize, Option<usize>, bool, bool),
    PlayPause,
    Stop,
    Next,
    Previous,
    Seek(f64),
    Repeat(u8),
    Shuffle(bool),
    PlayNext(usize),
    AddToEnd(usize),
    Remove(usize),
    Move(usize, i64),
    ClearUpcoming,
    Jump(usize),
    Clear,
    Volume(f64),
    Mute(bool),
    Net(u8),
    Tick,
    InterruptionBegan,
    InterruptionEnded(bool),
    OutputLost,
    Answer(usize, bool, bool),
    CopyReady(usize),
    Radio(usize, usize),
    RadioFailed(usize),
    ScrobbleFailed,
    Settings(bool, bool, bool),
    Loaded(Option<f64>),
    Playing,
    Paused,
    Buffering,
    Position(f64),
    ItemEnded,
    Advanced,
    Failed,
    LineFailed(bool),
    PreloadFailed,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0usize..6, proptest::option::of(0usize..8), any::<bool>(), any::<bool>())
            .prop_map(|(n, s, sh, al)| Step::PlayQueue(n, s, sh, al)),
        3 => Just(Step::PlayPause),
        1 => Just(Step::Stop),
        3 => Just(Step::Next),
        2 => Just(Step::Previous),
        3 => (-10.0f64..400.0).prop_map(Step::Seek),
        1 => (0u8..3).prop_map(Step::Repeat),
        1 => any::<bool>().prop_map(Step::Shuffle),
        1 => (0usize..4).prop_map(Step::PlayNext),
        1 => (0usize..4).prop_map(Step::AddToEnd),
        1 => any::<usize>().prop_map(Step::Remove),
        1 => (any::<usize>(), -3i64..8).prop_map(|(i, t)| Step::Move(i, t)),
        1 => Just(Step::ClearUpcoming),
        1 => any::<usize>().prop_map(Step::Jump),
        1 => Just(Step::Clear),
        1 => (-0.5f64..1.5).prop_map(Step::Volume),
        1 => any::<bool>().prop_map(Step::Mute),
        2 => (0u8..3).prop_map(Step::Net),
        3 => Just(Step::Tick),
        1 => Just(Step::InterruptionBegan),
        1 => any::<bool>().prop_map(Step::InterruptionEnded),
        1 => Just(Step::OutputLost),
        8 => (any::<usize>(), proptest::bool::weighted(0.85), any::<bool>())
            .prop_map(|(i, ok, flac)| Step::Answer(i, ok, flac)),
        1 => any::<usize>().prop_map(Step::CopyReady),
        1 => (any::<usize>(), 0usize..5).prop_map(|(i, n)| Step::Radio(i, n)),
        1 => any::<usize>().prop_map(Step::RadioFailed),
        1 => Just(Step::ScrobbleFailed),
        1 => (any::<bool>(), any::<bool>(), any::<bool>()).prop_map(|(a, b, c)| Step::Settings(a, b, c)),
        6 => proptest::option::of(1.0f64..400.0).prop_map(Step::Loaded),
        6 => Just(Step::Playing),
        2 => Just(Step::Paused),
        2 => Just(Step::Buffering),
        8 => (-1.0f64..420.0).prop_map(Step::Position),
        2 => Just(Step::ItemEnded),
        2 => Just(Step::Advanced),
        2 => Just(Step::Failed),
        2 => any::<bool>().prop_map(Step::LineFailed),
        1 => Just(Step::PreloadFailed),
    ]
}

fn pick(q: &Queue, i: usize) -> EntryId {
    let e = q.entries();
    if e.is_empty() {
        EntryId(i as u64 % 5)
    } else {
        e[i % e.len()].id
    }
}

fn items(n: usize, counter: &mut u64, seed: usize) -> Vec<QueueItem> {
    (0..n)
        .map(|k| {
            *counter += 1;
            let mut item = QueueItem::new("s", format!("i{counter}"));
            item.duration = match (seed + k) % 4 {
                0 => None,
                1 => Some(30.0),
                2 => Some(200.0),
                _ => Some(900.0),
            };
            item.playable = !(seed + k).is_multiple_of(3);
            item.audiobook = (seed + k).is_multiple_of(7);
            item
        })
        .collect()
}

/// The reports as the server sees them.
#[derive(Default)]
struct Server {
    open: Option<EntryId>,
    heard_in_run: bool,
}

fn check_commands(
    cmds: &[Command],
    step: &Step,
    server: &mut Server,
    player: &Player<SplitMix64>,
) -> Result<(), TestCaseError> {
    let state_now = player.state();
    for c in cmds {
        match c {
            Command::Report(r) => {
                prop_assert!(r.position.is_finite() && r.position >= 0.0, "{r:?}");
                match r.kind {
                    ReportKind::Start => {
                        prop_assert!(server.open.is_none(), "start inside a run: {r:?}");
                        server.open = Some(r.entry);
                        server.heard_in_run = false;
                        prop_assert!(state_now == State::Playing, "start while {state_now:?}");
                    }
                    ReportKind::Progress => {
                        prop_assert_eq!(server.open, Some(r.entry), "progress outside its run");
                    }
                    ReportKind::Stopped => {
                        prop_assert_eq!(server.open, Some(r.entry), "stop without its start");
                        server.open = None;
                    }
                }
            }
            Command::Scrobble(s) => {
                if matches!(s, Scrobble::Heard { .. }) {
                    prop_assert!(server.open.is_some(), "heard outside a run");
                    prop_assert!(!server.heard_in_run, "heard twice in one run");
                    server.heard_in_run = true;
                }
            }
            Command::StorePending { .. } if !matches!(step, Step::ScrobbleFailed) => {
                prop_assert!(server.open.is_some(), "stored listen outside a run");
                prop_assert!(!server.heard_in_run, "listen counted twice in one run");
                server.heard_in_run = true;
            }
            Command::Engine(EngineCommand::Load { start_s, gain, .. }) => {
                prop_assert!(
                    matches!(state_now, State::Loading { .. }),
                    "load while {state_now:?}"
                );
                prop_assert!(start_s.is_finite() && *start_s >= 0.0);
                prop_assert!((0.0..=1.0).contains(gain), "gain {gain}");
            }
            Command::Engine(EngineCommand::Play) => {
                prop_assert!(
                    matches!(state_now, State::Playing | State::Buffering),
                    "play while {state_now:?}"
                );
            }
            Command::Engine(EngineCommand::PreloadNext { .. }) => {
                prop_assert!(!player.queue().repeats_current(), "preload for repeat one");
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_state(
    player: &Player<SplitMix64>,
    server: &Server,
    now: Now,
) -> Result<(), TestCaseError> {
    let q = player.queue();
    match player.state() {
        State::Idle => {
            prop_assert!(q.is_empty(), "idle with a queue");
            prop_assert_eq!(player.current_entry(), None);
        }
        s => {
            prop_assert!(!q.is_empty(), "{s:?} without a queue");
            prop_assert!(q.current().is_some(), "{s:?} without a current entry");
            prop_assert_eq!(player.current_entry(), q.current().map(|e| e.id), "{:?}", s);
        }
    }
    if matches!(
        player.state(),
        State::Idle | State::Ended | State::Failed(_)
    ) {
        prop_assert!(server.open.is_none(), "run open while {:?}", player.state());
    }
    prop_assert!(player.position().is_finite() && player.position() >= 0.0);
    prop_assert!(player.display_position(now.mono).is_finite());
    prop_assert!(player.duration().is_none_or(|d| d > 0.0));
    prop_assert!(player.next_deadline().is_none_or(f64::is_finite));
    prop_assert_eq!(player.saved_queue(now).is_some(), q.current().is_some());
    Ok(())
}

/// A host and an engine that do what they are asked, so the sequences get far into the states.
fn reactions(cmds: &[Command], counter: &mut u64) -> VecDeque<Input> {
    let mut out = VecDeque::new();
    for c in cmds {
        match c {
            Command::ResolveUrl { entry, item, .. } => {
                let sum: u32 = item.id.bytes().map(u32::from).sum();
                let resolution = if sum.is_multiple_of(6) {
                    Resolution::Unavailable
                } else {
                    let ext = if sum.is_multiple_of(3) { "flac" } else { "mp3" };
                    Resolution::path(PlayPath::new(
                        &format!("https://s/{}.{ext}", item.id),
                        PlayKind::Direct,
                    ))
                };
                out.push_back(
                    Intent::UrlResolved {
                        entry: *entry,
                        resolution,
                    }
                    .into(),
                );
            }
            Command::Engine(EngineCommand::Load { .. }) => {
                out.push_back(
                    AudioEvent::Loaded {
                        duration: Some(200.0),
                    }
                    .into(),
                );
            }
            Command::Engine(EngineCommand::Play) => out.push_back(AudioEvent::Playing.into()),
            Command::Engine(EngineCommand::Pause) => out.push_back(AudioEvent::Paused.into()),
            Command::FetchExactCopy { entry, .. } => out.push_back(
                Intent::ExactCopyReady {
                    entry: *entry,
                    url: "file:///c/x.flac".into(),
                }
                .into(),
            ),
            Command::RequestRadio { entry, .. } => {
                *counter += 1;
                out.push_back(
                    Intent::RadioSuggestions {
                        entry: *entry,
                        items: vec![QueueItem::new("s", format!("r{counter}"))],
                    }
                    .into(),
                );
            }
            _ => {}
        }
    }
    out
}

fn run(steps: Vec<(Step, f64)>, reactive: bool) -> Result<(), TestCaseError> {
    let mut player = Player::new(Settings::default(), SplitMix64::new(11));
    let mut counter_react = 0u64;
    let mut server = Server::default();
    let mut clock = 1000.0;
    let mut counter = 0u64;
    let mut asked: Vec<EntryId> = Vec::new();
    let mut copies: Vec<EntryId> = Vec::new();
    for (step, dt) in steps {
        clock += dt;
        let now = Now::new(clock, 1_700_000_000.0 + clock);
        let q = player.queue().clone();
        let cmds = match step.clone() {
            Step::PlayQueue(n, start, shuffle, album) => player.handle(
                Intent::PlayQueue {
                    items: items(n, &mut counter, n),
                    start,
                    shuffle,
                    album,
                    start_at: None,
                    origin: None,
                },
                now,
            ),
            Step::PlayPause => player.handle(Intent::PlayPause, now),
            Step::Stop => player.handle(Intent::Stop, now),
            Step::Next => player.handle(Intent::Next, now),
            Step::Previous => player.handle(Intent::Previous, now),
            Step::Seek(s) => player.handle(Intent::Seek(s), now),
            Step::Repeat(r) => player.handle(
                Intent::SetRepeat([Repeat::Off, Repeat::All, Repeat::One][r as usize]),
                now,
            ),
            Step::Shuffle(on) => player.handle(Intent::SetShuffle(on), now),
            Step::PlayNext(n) => player.handle(Intent::PlayNext(items(n, &mut counter, 1)), now),
            Step::AddToEnd(n) => player.handle(Intent::AddToEnd(items(n, &mut counter, 2)), now),
            Step::Remove(i) => player.handle(Intent::Remove(pick(&q, i)), now),
            Step::Move(i, to) => player.handle(
                Intent::MoveEntry {
                    id: pick(&q, i),
                    to,
                },
                now,
            ),
            Step::ClearUpcoming => player.handle(Intent::ClearUpcoming, now),
            Step::Jump(i) => player.handle(Intent::JumpTo(pick(&q, i)), now),
            Step::Clear => player.handle(Intent::Clear, now),
            Step::Volume(v) => player.handle(Intent::SetVolume(v), now),
            Step::Mute(m) => player.handle(Intent::SetMuted(m), now),
            Step::Net(n) => player.handle(
                Intent::NetworkChanged(
                    [Connection::Wifi, Connection::Cellular, Connection::None][n as usize],
                ),
                now,
            ),
            Step::Tick => player.handle(Intent::Tick, now),
            Step::InterruptionBegan => player.handle(Intent::InterruptionBegan, now),
            Step::InterruptionEnded(r) => {
                player.handle(Intent::InterruptionEnded { should_resume: r }, now)
            }
            Step::OutputLost => player.handle(Intent::OutputLost, now),
            Step::Answer(i, ok, flac) => {
                let entry = if asked.is_empty() {
                    pick(&q, i)
                } else {
                    asked[i % asked.len()]
                };
                let resolution = if ok {
                    let ext = if flac { "flac" } else { "mp3" };
                    Resolution::path(PlayPath::new(
                        &format!("https://s/{}.{ext}", entry.0),
                        PlayKind::Direct,
                    ))
                } else {
                    Resolution::Unavailable
                };
                player.handle(Intent::UrlResolved { entry, resolution }, now)
            }
            Step::CopyReady(i) => {
                let entry = if copies.is_empty() {
                    pick(&q, i)
                } else {
                    copies[i % copies.len()]
                };
                player.handle(
                    Intent::ExactCopyReady {
                        entry,
                        url: "file:///c/x.flac".into(),
                    },
                    now,
                )
            }
            Step::Radio(i, n) => player.handle(
                Intent::RadioSuggestions {
                    entry: pick(&q, i),
                    items: items(n, &mut counter, 3),
                },
                now,
            ),
            Step::RadioFailed(i) => player.handle(Intent::RadioFailed { entry: pick(&q, i) }, now),
            Step::ScrobbleFailed => player.handle(
                Intent::ScrobbleFailed {
                    item: QueueItem::new("s", "x"),
                    started: 1.0,
                },
                now,
            ),
            Step::Settings(a, b, c) => player.handle(
                Intent::SetSettings(Settings {
                    radio: a,
                    level_loudness: b,
                    saver: c,
                    ..Settings::default()
                }),
                now,
            ),
            Step::Loaded(d) => player.handle(AudioEvent::Loaded { duration: d }, now),
            Step::Playing => player.handle(AudioEvent::Playing, now),
            Step::Paused => player.handle(AudioEvent::Paused, now),
            Step::Buffering => player.handle(AudioEvent::Buffering, now),
            Step::Position(p) => player.handle(AudioEvent::Position(p), now),
            Step::ItemEnded => player.handle(AudioEvent::ItemEnded, now),
            Step::Advanced => player.handle(AudioEvent::AdvancedToPreloaded, now),
            Step::Failed => player.handle(AudioEvent::Failed(FailKind::Decode), now),
            Step::LineFailed(answered) => player.handle(
                AudioEvent::Failed(if answered {
                    FailKind::Network
                } else {
                    FailKind::Unreachable
                }),
                now,
            ),
            Step::PreloadFailed => player.handle(AudioEvent::PreloadFailed(FailKind::Network), now),
        };
        for c in &cmds {
            match c {
                Command::ResolveUrl { entry, .. } => asked.push(*entry),
                Command::FetchExactCopy { entry, .. } => copies.push(*entry),
                _ => {}
            }
        }
        check_commands(&cmds, &step, &mut server, &player)?;
        check_state(&player, &server, now)?;
        if reactive {
            let mut inbox: VecDeque<Input> = reactions(&cmds, &mut counter_react);
            let mut guard = 0;
            while let Some(input) = inbox.pop_front() {
                guard += 1;
                if guard > 60 {
                    break;
                }
                let more = player.handle(input, now);
                check_commands(&more, &Step::Tick, &mut server, &player)?;
                check_state(&player, &server, now)?;
                inbox.extend(reactions(&more, &mut counter_react));
            }
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Nothing answers: random events, stale answers, wrong entries.
    #[test]
    fn no_sequence_breaks_the_player(steps in proptest::collection::vec((step(), 0.0f64..4.0), 1..90)) {
        run(steps, false)?;
    }

    /// The host answers every question and the engine follows every command: the player gets
    /// to play, pause, skip, fail and end for real.
    #[test]
    fn no_sequence_breaks_a_player_with_a_willing_host(steps in proptest::collection::vec((step(), 0.0f64..4.0), 1..120)) {
        run(steps, true)?;
    }
}
