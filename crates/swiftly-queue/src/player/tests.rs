//! Table-style unit tests of the player: one test per transition and per rule of the old
//! player. A small rig plays the host: it keeps the time, answers address questions and feeds
//! engine events.

use std::sync::Mutex;

use super::*;
use crate::loudness::Loudness;
use crate::play_rule::{AudioFormat, PlayKind, PlayPath};
use crate::queue::SplitMix64;

fn song(id: &str) -> QueueItem {
    QueueItem::new("s", id).with_duration(200.0)
}

fn songs(ids: &[&str]) -> Vec<QueueItem> {
    ids.iter().map(|i| song(i)).collect()
}

fn url(id: &str) -> String {
    format!("https://s/{id}.mp3")
}

/// An address for an item: ids ending in `F` are FLAC files.
fn path_for(item: &QueueItem) -> PlayPath {
    if item.id.ends_with('F') {
        let mut p = PlayPath::new(&format!("https://s/{}.flac", item.id), PlayKind::Direct);
        p.format = Some(AudioFormat::new(Some("flac"), Some("flac")));
        p
    } else {
        PlayPath::new(&url(&item.id), PlayKind::Direct)
    }
}

fn play_queue(items: Vec<QueueItem>) -> Intent {
    Intent::PlayQueue {
        items,
        start: None,
        shuffle: false,
        album: false,
        start_at: None,
        origin: None,
    }
}

fn loaded() -> AudioEvent {
    AudioEvent::Loaded {
        duration: Some(200.0),
    }
}

fn engine(c: &[Command]) -> Vec<EngineCommand> {
    c.iter()
        .filter_map(|c| match c {
            Command::Engine(e) => Some(e.clone()),
            _ => None,
        })
        .collect()
}

fn reports(c: &[Command]) -> Vec<(ReportKind, String, f64)> {
    c.iter()
        .filter_map(|c| match c {
            Command::Report(r) => Some((r.kind, r.item.id.clone(), r.position)),
            _ => None,
        })
        .collect()
}

fn kinds(c: &[Command]) -> Vec<ReportKind> {
    reports(c).into_iter().map(|r| r.0).collect()
}

fn resolves(c: &[Command]) -> Vec<(EntryId, QueueItem, UrlRole)> {
    c.iter()
        .filter_map(|c| match c {
            Command::ResolveUrl {
                entry, item, role, ..
            } => Some((*entry, item.clone(), *role)),
            _ => None,
        })
        .collect()
}

fn scrobbles(c: &[Command]) -> Vec<Scrobble> {
    c.iter()
        .filter_map(|c| match c {
            Command::Scrobble(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

fn load_cmd(id: &str, start_s: f64) -> EngineCommand {
    EngineCommand::Load {
        url: url(id),
        start_s,
        gain: 1.0,
    }
}

struct Rig {
    p: Player<SplitMix64>,
    t: f64,
}

impl Rig {
    fn new() -> Self {
        Self::with(Settings {
            exact_copy: true,
            ..Settings::default()
        })
    }

    fn with(settings: Settings) -> Self {
        Self {
            p: Player::new(settings, SplitMix64::new(7)),
            t: 100.0,
        }
    }

    fn now(&self) -> Now {
        Now::new(self.t, 1_700_000_000.0 + self.t)
    }

    fn send(&mut self, input: impl Into<Input>) -> Vec<Command> {
        let now = self.now();
        self.p.handle(input, now)
    }

    fn wait(&mut self, seconds: f64) {
        self.t += seconds;
    }

    fn entry(&self, i: usize) -> EntryId {
        self.p.queue().entries()[i].id
    }

    /// Answers every address question in `cmds` (and the ones that follow) with a plain
    /// address; returns what came back.
    fn answer(&mut self, cmds: &[Command]) -> Vec<Command> {
        let mut all = Vec::new();
        let mut todo: Vec<(EntryId, QueueItem, UrlRole)> = resolves(cmds);
        while let Some((entry, item, _)) = todo.pop() {
            let out = self.send(Intent::UrlResolved {
                entry,
                resolution: Resolution::path(path_for(&item)),
            });
            todo.extend(resolves(&out));
            all.extend(out);
        }
        all
    }

    /// Loaded, address of the next one, sound: the loading entry plays.
    fn settle(&mut self) -> Vec<Command> {
        let mut all = self.send(loaded());
        all.extend(self.answer(&all.clone()));
        all.extend(self.send(AudioEvent::Playing));
        all
    }

    /// A new queue up to the first sound; returns every command on the way.
    fn start(&mut self, ids: &[&str]) -> Vec<Command> {
        let mut all = self.send(play_queue(songs(ids)));
        all.extend(self.answer(&all.clone()));
        all.extend(self.settle());
        all
    }

    /// Position events every half second from `from` for `seconds`.
    fn listen(&mut self, from: f64, seconds: f64) -> Vec<Command> {
        let mut all = Vec::new();
        let steps = (seconds * 2.0).round() as usize;
        for i in 1..=steps {
            self.wait(0.5);
            all.extend(self.send(AudioEvent::Position(from + i as f64 * 0.5)));
        }
        all
    }
}

// MARK: starting

#[test]
fn a_new_queue_resolves_the_address_then_loads() {
    let mut r = Rig::new();
    let c = r.send(play_queue(songs(&["a", "b", "c"])));
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    assert_eq!(
        c,
        vec![Command::ResolveUrl {
            entry: r.entry(0),
            item: song("a"),
            network: Connection::Wifi,
            role: UrlRole::Current,
        }]
    );
    let c = r.send(Intent::UrlResolved {
        entry: r.entry(0),
        resolution: Resolution::path(path_for(&song("a"))),
    });
    assert_eq!(c, vec![Command::Engine(load_cmd("a", 0.0))]);
}

#[test]
fn loaded_plays_and_prepares_the_next_entry() {
    let mut r = Rig::new();
    let c = r.send(play_queue(songs(&["a", "b", "c"])));
    r.answer(&c);
    let c = r.send(loaded());
    assert_eq!(r.p.state(), State::Playing);
    assert_eq!(engine(&c), vec![EngineCommand::Play]);
    assert_eq!(resolves(&c).len(), 1);
    assert_eq!(resolves(&c)[0].0, r.entry(1));
    assert_eq!(resolves(&c)[0].2, UrlRole::Preload);
    let c = r.answer(&c);
    assert_eq!(
        engine(&c),
        vec![EngineCommand::PreloadNext {
            url: url("b"),
            gain: 1.0
        }]
    );
}

#[test]
fn the_start_report_waits_for_sound() {
    let mut r = Rig::new();
    let c = r.send(play_queue(songs(&["a", "b"])));
    r.answer(&c);
    let c = r.send(loaded());
    assert!(reports(&c).is_empty(), "no report before the first sound");
    let c = r.send(AudioEvent::Playing);
    let Command::Report(rep) = &c[0] else {
        panic!("expected the start report, got {c:?}");
    };
    assert_eq!(rep.kind, ReportKind::Start);
    assert_eq!(rep.item.id, "a");
    assert_eq!(rep.queue, vec!["a", "b"]);
    assert_eq!(rep.index, Some(0));
    assert!(!rep.paused);
    assert_eq!(rep.path_kind, Some(PlayKind::Direct));
    assert_eq!(
        scrobbles(&c),
        vec![Scrobble::NowPlaying {
            item: song("a"),
            started: 1_700_000_100.0
        }]
    );
}

#[test]
fn an_empty_queue_changes_nothing() {
    let mut r = Rig::new();
    assert!(r.send(play_queue(vec![])).is_empty());
    assert_eq!(r.p.state(), State::Idle);
}

#[test]
fn the_start_index_and_the_resume_point_are_kept() {
    let mut r = Rig::new();
    let c = r.send(Intent::PlayQueue {
        items: songs(&["a", "b", "c"]),
        start: Some(2),
        shuffle: false,
        album: false,
        start_at: Some(42.0),
        origin: Some("album:1".into()),
    });
    assert_eq!(r.p.queue().current().unwrap().item.id, "c");
    let c = r.answer(&c);
    assert_eq!(engine(&c), vec![load_cmd("c", 42.0)]);
    assert_eq!(r.p.position(), 42.0);
}

#[test]
fn shuffle_all_without_a_start_song_shuffles_the_first_too() {
    let mut r = Rig::new();
    r.send(Intent::PlayQueue {
        items: songs(&["a", "b", "c", "d", "e", "f"]),
        start: None,
        shuffle: true,
        album: false,
        start_at: None,
        origin: None,
    });
    assert!(r.p.queue().is_shuffled());
    assert_eq!(r.p.queue().entries().len(), 6);
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
}

// MARK: play and pause

#[test]
fn pause_and_resume_report_progress() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 5.0);
    let c = r.send(Intent::PlayPause);
    assert_eq!(r.p.state(), State::Paused);
    assert_eq!(engine(&c), vec![EngineCommand::Pause]);
    let Command::Report(rep) = &c[1] else {
        panic!("progress report expected: {c:?}")
    };
    assert_eq!(
        (rep.kind, rep.paused, rep.position),
        (ReportKind::Progress, true, 5.0)
    );
    let c = r.send(Intent::PlayPause);
    assert_eq!(r.p.state(), State::Playing);
    assert_eq!(engine(&c), vec![EngineCommand::Play]);
    assert_eq!(kinds(&c), vec![ReportKind::Progress]);
}

#[test]
fn resume_continues_from_the_shown_spot_not_a_stale_report() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 5.0);
    // The clock runs on for a while without engine reports.
    r.wait(3.0);
    r.send(Intent::PlayPause);
    let shown = r.p.display_position(r.t);
    assert!(shown > 7.5, "{shown}");
    // A stale report while paused (the engine says 0).
    r.send(AudioEvent::Position(0.0));
    let c = r.send(Intent::PlayPause);
    assert_eq!(engine(&c), vec![EngineCommand::Play]);
    assert!((r.p.display_position(r.t) - shown).abs() < 1e-6);
}

#[test]
fn the_display_stops_at_once_in_a_pause() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 5.0);
    r.wait(0.2);
    r.send(Intent::PlayPause);
    let at = r.p.display_position(r.t);
    r.wait(3.0);
    assert_eq!(r.p.display_position(r.t), at);
}

#[test]
fn play_pause_while_loading_flips_the_wish() {
    let mut r = Rig::new();
    r.send(play_queue(songs(&["a", "b"])));
    assert!(r.send(Intent::PlayPause).is_empty());
    assert_eq!(r.p.state(), State::Loading { autoplay: false });
    assert!(r.send(Intent::PlayPause).is_empty());
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
}

#[test]
fn paused_while_loading_stays_paused_when_ready() {
    let mut r = Rig::new();
    let c = r.send(play_queue(songs(&["a", "b"])));
    r.answer(&c);
    r.send(Intent::PlayPause);
    let c = r.send(loaded());
    assert_eq!(r.p.state(), State::Paused);
    assert!(!engine(&c).contains(&EngineCommand::Play));
    assert!(reports(&c).is_empty());
}

#[test]
fn play_pause_in_idle_does_nothing() {
    let mut r = Rig::new();
    assert!(r.send(Intent::PlayPause).is_empty());
    assert_eq!(r.p.state(), State::Idle);
}

#[test]
fn the_engine_pausing_by_itself_is_followed() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    let c = r.send(AudioEvent::Paused);
    assert_eq!(r.p.state(), State::Paused);
    assert_eq!(kinds(&c), vec![ReportKind::Progress]);
}

#[test]
fn a_late_answer_to_a_pause_is_no_pause_by_itself() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 5.0);
    for _ in 0..4 {
        r.send(Intent::PlayPause);
    }
    r.wait(0.1);
    for _ in 0..2 {
        assert!(engine(&r.send(AudioEvent::Paused)).is_empty());
        assert_eq!(r.p.state(), State::Playing);
        r.send(AudioEvent::Playing);
    }
    // Later the system pauses it: that is followed.
    r.wait(1.0);
    r.send(AudioEvent::Paused);
    assert_eq!(r.p.state(), State::Paused);
}

// MARK: next and previous

#[test]
fn next_uses_the_prepared_address_and_closes_the_run() {
    let mut r = Rig::new();
    r.start(&["a", "b", "c"]);
    r.listen(0.0, 30.0);
    let c = r.send(Intent::Next);
    assert_eq!(reports(&c), vec![(ReportKind::Stopped, "a".into(), 30.0)]);
    assert_eq!(engine(&c), vec![load_cmd("b", 0.0)]);
    assert!(resolves(&c).is_empty());
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    assert_eq!(r.p.queue().current().unwrap().item.id, "b");
    assert_eq!(r.p.position(), 0.0);
}

#[test]
fn next_at_the_end_does_nothing() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.send(Intent::Next);
    r.settle();
    let before = r.p.state();
    assert!(r.send(Intent::Next).is_empty());
    assert_eq!(r.p.state(), before);
    assert_eq!(r.p.queue().current().unwrap().item.id, "b");
}

#[test]
fn next_wraps_with_repeat_all() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.send(Intent::Next);
    r.settle();
    r.send(Intent::SetRepeat(Repeat::All));
    r.send(Intent::Next);
    assert_eq!(r.p.queue().current().unwrap().item.id, "a");
}

#[test]
fn next_in_a_pause_stays_in_the_pause() {
    let mut r = Rig::new();
    r.start(&["a", "b", "c"]);
    r.send(Intent::PlayPause);
    let c = r.send(Intent::Next);
    assert_eq!(r.p.state(), State::Loading { autoplay: false });
    assert_eq!(engine(&c), vec![load_cmd("b", 0.0)]);
    let c = r.send(loaded());
    assert_eq!(r.p.state(), State::Paused);
    assert!(!engine(&c).contains(&EngineCommand::Play));
}

fn on_second_song(r: &mut Rig) {
    r.start(&["a", "b", "c"]);
    r.send(Intent::Next);
    r.settle();
}

#[test]
fn previous_after_three_seconds_restarts_before_it_goes_back() {
    // (position in the song, expected: goes back)
    for (position, goes_back) in [
        (0.0, true),
        (2.5, true),
        (3.0, true),
        (3.5, false),
        (90.0, false),
    ] {
        let mut r = Rig::new();
        on_second_song(&mut r);
        r.send(AudioEvent::Position(position));
        let c = r.send(Intent::Previous);
        if goes_back {
            assert_eq!(r.p.queue().current().unwrap().item.id, "a", "at {position}");
            assert_eq!(r.p.state(), State::Loading { autoplay: true });
            assert_eq!(kinds(&c), vec![ReportKind::Stopped]);
        } else {
            assert_eq!(r.p.queue().current().unwrap().item.id, "b", "at {position}");
            assert_eq!(engine(&c), vec![EngineCommand::Seek(0.0)]);
            assert_eq!(r.p.position(), 0.0);
        }
    }
}

#[test]
fn a_stale_report_after_the_restart_does_not_make_the_second_previous_restart_again() {
    // Measured on the iPhone: 5 s in, Previous restarts the song; a stale engine report sent
    // before the seek landed (5.6 s) must not put the song back past 3 s, so a second Previous
    // within 3 s goes to the song before.
    let mut r = Rig::new();
    on_second_song(&mut r);
    r.wait(0.5);
    r.send(AudioEvent::Position(5.5));
    let c = r.send(Intent::Previous);
    assert_eq!(engine(&c), vec![EngineCommand::Seek(0.0)]);
    assert_eq!(r.p.queue().current().unwrap().item.id, "b");
    r.wait(0.1);
    r.send(AudioEvent::Position(5.6));
    assert!(
        r.p.position() < 1.0,
        "stale report moved the position to {}",
        r.p.position()
    );
    r.wait(0.5);
    let c = r.send(Intent::Previous);
    assert_eq!(r.p.queue().current().unwrap().item.id, "a");
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    assert_eq!(kinds(&c), vec![ReportKind::Stopped]);
}

#[test]
fn a_genuine_report_after_the_restart_still_counts() {
    // The engine landed the seek and reports from near the start; later reports move the
    // position again, and once past 3 s Previous restarts instead of going back.
    let mut r = Rig::new();
    on_second_song(&mut r);
    r.wait(0.5);
    r.send(AudioEvent::Position(5.5));
    r.send(Intent::Previous);
    r.wait(0.3);
    r.send(AudioEvent::Position(0.3));
    assert!((r.p.position() - 0.3).abs() < 1e-9);
    r.listen(0.3, 3.5);
    assert!((r.p.position() - 3.8).abs() < 1e-9);
    let c = r.send(Intent::Previous);
    assert_eq!(r.p.queue().current().unwrap().item.id, "b");
    assert_eq!(engine(&c), vec![EngineCommand::Seek(0.0)]);
}

#[test]
fn a_late_report_long_after_the_seek_counts_even_when_far_from_it() {
    // The engine never reported near the target (reports come every half second); after a
    // short window every report counts again, so the display cannot stick at the seek target.
    let mut r = Rig::new();
    on_second_song(&mut r);
    r.wait(0.5);
    r.send(AudioEvent::Position(5.5));
    r.send(Intent::Previous);
    r.wait(2.0);
    r.send(AudioEvent::Position(4.0));
    assert!((r.p.position() - 4.0).abs() < 1e-9);
}

#[test]
fn previous_rule_holds_in_every_shuffle_and_repeat_mode() {
    for shuffle in [false, true] {
        for repeat in [Repeat::Off, Repeat::All, Repeat::One] {
            for (position, goes_back) in [
                (0.0, true),
                (2.5, true),
                (3.0, true),
                (3.5, false),
                (8.0, false),
                (90.0, false),
            ] {
                let label = format!("shuffle {shuffle}, {repeat:?}, at {position}");
                let mut r = Rig::new();
                r.start(&["a", "b", "c", "d"]);
                r.send(Intent::SetShuffle(shuffle));
                r.send(Intent::SetRepeat(repeat));
                let c = r.send(Intent::Next);
                r.answer(&c);
                r.settle();
                let running = r.p.queue().current().unwrap().item.id.clone();
                let before = r.p.queue().previous_entry().unwrap().item.id.clone();
                r.send(AudioEvent::Position(position));
                assert_eq!(r.p.state(), State::Playing, "{label}");
                assert_eq!(r.p.position(), position, "{label}");
                let c = r.send(Intent::Previous);
                if goes_back {
                    assert_eq!(r.p.queue().current().unwrap().item.id, before, "{label}");
                    assert_eq!(r.p.state(), State::Loading { autoplay: true }, "{label}");
                    assert!(!engine(&c).contains(&EngineCommand::Seek(0.0)), "{label}");
                } else {
                    assert_eq!(r.p.queue().current().unwrap().item.id, running, "{label}");
                    assert_eq!(engine(&c), vec![EngineCommand::Seek(0.0)], "{label}");
                    assert_eq!(r.p.position(), 0.0, "{label}");
                }
            }
        }
    }
}

#[test]
fn previous_judges_the_shown_position_when_the_engine_reports_nothing() {
    // After a song change the engine may take a while before its first report; the shown clock
    // keeps running, so "Previous" 8 s in must restart the song, not go back.
    for shuffle in [false, true] {
        for repeat in [Repeat::Off, Repeat::All] {
            for automatic in [false, true] {
                let label = format!("shuffle {shuffle}, {repeat:?}, automatic {automatic}");
                let mut r = Rig::new();
                r.start(&["a", "b", "c", "d"]);
                for change in [Intent::SetShuffle(shuffle), Intent::SetRepeat(repeat)] {
                    // The next song is prepared, else the engine has nothing to go on with.
                    let c = r.send(change);
                    r.answer(&c);
                }
                if automatic {
                    let c = r.send(AudioEvent::AdvancedToPreloaded);
                    r.answer(&c);
                } else {
                    let c = r.send(Intent::Next);
                    r.answer(&c);
                    r.settle();
                }
                let running = r.p.queue().current().unwrap().item.id.clone();
                assert_ne!(running, "a", "{label}: the song changed");
                r.wait(8.0);
                assert!(r.p.display_position(r.now().mono) > 7.0, "{label}");
                assert_eq!(r.p.position(), 0.0, "{label}: no report came");
                let c = r.send(Intent::Previous);
                assert_eq!(r.p.queue().current().unwrap().item.id, running, "{label}");
                assert_eq!(engine(&c), vec![EngineCommand::Seek(0.0)], "{label}");
            }
        }
    }
}

#[test]
fn previous_on_the_first_song_restarts_it() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.send(AudioEvent::Position(1.0));
    let c = r.send(Intent::Previous);
    assert_eq!(engine(&c), vec![EngineCommand::Seek(0.0)]);
    assert_eq!(r.p.queue().current().unwrap().item.id, "a");
}

// MARK: seek

#[test]
fn seek_clamps_and_moves_the_clock_at_once() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.send(AudioEvent::Position(10.0));
    let c = r.send(Intent::Seek(50.0));
    assert_eq!(engine(&c), vec![EngineCommand::Seek(50.0)]);
    assert_eq!(reports(&c), vec![(ReportKind::Progress, "a".into(), 50.0)]);
    assert_eq!(r.p.position(), 50.0);
    assert_eq!(r.p.display_position(r.t), 50.0);
    // Never before the start, never closer than a quarter second to the end.
    assert_eq!(
        engine(&r.send(Intent::Seek(-5.0))),
        vec![EngineCommand::Seek(0.0)]
    );
    assert_eq!(
        engine(&r.send(Intent::Seek(500.0))),
        vec![EngineCommand::Seek(199.75)]
    );
}

#[test]
fn seek_is_ignored_without_a_running_song() {
    let mut r = Rig::new();
    assert!(r.send(Intent::Seek(5.0)).is_empty());
    r.send(play_queue(songs(&["a"])));
    assert!(r.send(Intent::Seek(5.0)).is_empty(), "still loading");
}

#[test]
fn a_small_deviation_glides_a_large_one_jumps() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.send(AudioEvent::Position(10.0));
    r.wait(0.5);
    // The display ran to 10.5; the report says 10.3: a glide, not a jump back.
    r.send(AudioEvent::Position(10.3));
    let shown = r.p.display_position(r.t);
    assert!(shown > 10.3 && shown <= 10.5 + 1e-9, "{shown}");
    r.wait(0.5);
    r.send(AudioEvent::Position(60.0));
    assert_eq!(r.p.display_position(r.t), 60.0);
}

// MARK: natural change and end

#[test]
fn the_gapless_change_closes_one_run_and_opens_the_next() {
    let mut r = Rig::new();
    r.start(&["a", "b", "c"]);
    r.listen(0.0, 198.0);
    let c = r.send(AudioEvent::AdvancedToPreloaded);
    assert_eq!(r.p.queue().current().unwrap().item.id, "b");
    assert_eq!(r.p.state(), State::Playing);
    // The stop of a natural end counts as the full length.
    assert_eq!(
        reports(&c),
        vec![
            (ReportKind::Stopped, "a".into(), 200.0),
            (ReportKind::Start, "b".into(), 0.0)
        ]
    );
    assert_eq!(engine(&c), vec![EngineCommand::SetGain(1.0)]);
    let next = resolves(&c);
    assert_eq!(next.len(), 1);
    assert_eq!((next[0].1.id.as_str(), next[0].2), ("c", UrlRole::Preload));
    assert_eq!(scrobbles(&c).len(), 1);
}

#[test]
fn a_change_without_anything_prepared_loads_the_next() {
    let mut r = Rig::new();
    r.send(play_queue(songs(&["a", "b"])));
    let c = r.send(Intent::UrlResolved {
        entry: r.entry(0),
        resolution: Resolution::path(path_for(&song("a"))),
    });
    assert_eq!(engine(&c), vec![load_cmd("a", 0.0)]);
    r.send(loaded());
    r.send(AudioEvent::Playing);
    // The preload answer never came; the item ends and the engine has nothing prepared.
    let c = r.send(AudioEvent::ItemEnded);
    assert_eq!(r.p.queue().current().unwrap().item.id, "b");
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    assert_eq!(kinds(&c), vec![ReportKind::Stopped]);
    assert_eq!(resolves(&c)[0].2, UrlRole::Current);
}

#[test]
fn repeat_one_starts_the_same_song_again_with_a_new_run() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    let c = r.send(Intent::SetRepeat(Repeat::One));
    assert_eq!(engine(&c), vec![EngineCommand::ClearPreload]);
    r.listen(0.0, 3.0);
    let c = r.send(AudioEvent::ItemEnded);
    assert_eq!(r.p.queue().current().unwrap().item.id, "a");
    assert_eq!(
        engine(&c),
        vec![EngineCommand::Seek(0.0), EngineCommand::Play]
    );
    assert_eq!(
        reports(&c),
        vec![
            (ReportKind::Stopped, "a".into(), 200.0),
            (ReportKind::Start, "a".into(), 0.0)
        ]
    );
    assert_eq!(scrobbles(&c).len(), 1);
    assert!(
        resolves(&c).is_empty(),
        "nothing is prepared for repeat one"
    );
    // Off again: the next song is prepared again.
    let c = r.send(Intent::SetRepeat(Repeat::Off));
    assert_eq!(resolves(&c)[0].1.id, "b");
}

#[test]
fn the_end_of_the_queue_stands_with_the_last_song_ready() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.send(AudioEvent::AdvancedToPreloaded);
    r.listen(0.0, 2.0);
    let c = r.send(AudioEvent::ItemEnded);
    assert_eq!(r.p.state(), State::Ended);
    assert_eq!(reports(&c), vec![(ReportKind::Stopped, "b".into(), 200.0)]);
    assert_eq!(engine(&c), vec![EngineCommand::Stop]);
    assert_eq!(r.p.position(), 0.0);
    assert_eq!(r.p.queue().current().unwrap().item.id, "b");
    // Play loads that last song again from the start.
    let c = r.send(Intent::PlayPause);
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    assert_eq!(resolves(&c)[0].1.id, "b");
}

#[test]
fn songs_added_after_the_end_are_reached_with_next() {
    let mut r = Rig::new();
    r.start(&["a"]);
    r.send(AudioEvent::ItemEnded);
    assert_eq!(r.p.state(), State::Ended);
    r.send(Intent::AddToEnd(songs(&["x"])));
    assert_eq!(r.p.state(), State::Ended);
    r.send(Intent::Next);
    assert_eq!(r.p.queue().current().unwrap().item.id, "x");
    // Standing before: the next song waits paused, like the old player.
    assert_eq!(r.p.state(), State::Loading { autoplay: false });
}

// MARK: failures

#[test]
fn failing_songs_are_skipped_three_in_a_row_stop() {
    let mut r = Rig::new();
    r.start(&["a", "b", "c", "d", "e"]);
    r.listen(0.0, 4.0);
    let c = r.send(AudioEvent::Failed(FailKind::Decode));
    assert_eq!(reports(&c), vec![(ReportKind::Stopped, "a".into(), 4.0)]);
    assert_eq!(engine(&c), vec![load_cmd("b", 0.0)]);
    let c = r.send(AudioEvent::Failed(FailKind::Network));
    assert_eq!(r.p.queue().current().unwrap().item.id, "c");
    r.answer(&c);
    let c = r.send(AudioEvent::Failed(FailKind::Other));
    assert_eq!(
        r.p.state(),
        State::Failed(FailReason::Engine(FailKind::Other))
    );
    assert_eq!(engine(&c), vec![EngineCommand::Stop]);
    assert_eq!(
        r.p.queue().current().unwrap().item.id,
        "c",
        "no fourth skip"
    );
    // Play tries the song again, with a fresh count.
    let c = r.send(Intent::PlayPause);
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    assert_eq!(resolves(&c)[0].1.id, "c");
}

#[test]
fn an_unreachable_server_stops_at_once_unless_a_song_is_on_the_device() {
    // Nothing of the queue was heard yet: the listener who tapped it is told at once.
    let mut r = Rig::new();
    let c = r.send(play_queue(songs(&["a", "b", "c", "d"])));
    r.answer(&c);
    let c = r.send(AudioEvent::Failed(FailKind::Unreachable));
    assert_eq!(
        r.p.state(),
        State::Failed(FailReason::Engine(FailKind::Unreachable))
    );
    assert_eq!(engine(&c), vec![EngineCommand::Stop]);
    assert_eq!(r.p.queue().current().unwrap().item.id, "a");

    let mut r = Rig::new();
    r.start(&["a", "b", "c", "d"]);
    let gone = |entry| Intent::ServerUnreachable {
        entry,
        on_device: vec!["a".into(), "c".into()],
    };
    // Late news about a song that does not run any more.
    r.send(gone(r.entry(1)));
    assert_eq!(r.p.queue().current().unwrap().item.id, "a");
    r.send(gone(r.entry(0)));
    assert_eq!(r.p.queue().current().unwrap().item.id, "c");
    assert!(matches!(r.p.state(), State::Loading { autoplay: true }));
    // An answer for a song that has no address yet belongs to nobody.
    r.send(gone(r.entry(2)));
    assert!(matches!(r.p.state(), State::Loading { .. }));
}

#[test]
fn after_a_lost_line_play_goes_on_where_the_song_stood() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 30.0);
    r.send(AudioEvent::Failed(FailKind::Unreachable));
    // Given up.
    r.wait(RESUME_ON_LINE);
    r.send(Intent::Tick);
    let c = r.send(Intent::PlayPause);
    assert_eq!(resolves(&c)[0].1.id, "a");
    let c = r.answer(&c);
    assert_eq!(engine(&c), vec![load_cmd("a", 30.0)]);
}

#[test]
fn music_that_lost_its_line_goes_on_by_itself_when_a_network_is_back() {
    let stopped = |kind| {
        let mut r = Rig::new();
        r.send(Intent::NetworkChanged(Connection::Wifi));
        r.start(&["a", "b"]);
        r.listen(0.0, 30.0);
        r.send(Intent::NetworkChanged(Connection::None));
        r.wait(8.0);
        r.send(Intent::Tick);
        r.send(AudioEvent::Failed(kind));
        assert_eq!(r.p.state(), State::Loading { autoplay: true });
        r
    };
    // At once, at its place, and the new line holds without the usual wait.
    let mut r = stopped(FailKind::Unreachable);
    r.wait(20.0);
    let c = r.send(Intent::NetworkChanged(Connection::Cellular));
    assert_eq!(r.p.connection(), Connection::Cellular);
    let c = r.answer(&c);
    assert_eq!(engine(&c), vec![load_cmd("a", 30.0)]);

    // Not after a long time, not without a network, and not once the listener paused or pulled the headphones.
    let mut r = stopped(FailKind::Unreachable);
    r.wait(RESUME_ON_LINE + 1.0);
    assert!(resolves(&r.send(Intent::NetworkChanged(Connection::Cellular))).is_empty());
    let mut r = stopped(FailKind::Unreachable);
    assert!(resolves(&r.send(Intent::NetworkChanged(Connection::None))).is_empty());
    for stop in [Intent::Pause, Intent::OutputLost, Intent::InterruptionBegan] {
        let mut r = stopped(FailKind::Unreachable);
        r.send(stop);
        assert!(resolves(&r.send(Intent::NetworkChanged(Connection::Wifi))).is_empty());
        assert!(matches!(r.p.state(), State::Failed(_)));
    }

    // Also when the line went between two songs.
    let mut r = Rig::new();
    r.send(Intent::NetworkChanged(Connection::Wifi));
    r.start(&["a", "b", "c"]);
    r.send(Intent::NetworkChanged(Connection::None));
    let c = r.send(Intent::JumpTo(r.entry(2)));
    let entry = resolves(&c)[0].0;
    r.send(Intent::UrlResolved {
        entry,
        resolution: Resolution::Unavailable,
    });
    assert_eq!(r.p.state(), State::Failed(FailReason::Offline));
    let c = r.send(Intent::NetworkChanged(Connection::Wifi));
    assert_eq!(resolves(&c)[0].1.id, "c");

    // A song that stood in a pause stays there.
    let mut r = Rig::new();
    r.send(Intent::NetworkChanged(Connection::Wifi));
    r.start(&["a", "b"]);
    r.listen(0.0, 30.0);
    r.send(Intent::Pause);
    r.send(AudioEvent::Failed(FailKind::Unreachable));
    assert!(resolves(&r.send(Intent::NetworkChanged(Connection::Cellular))).is_empty());
}

#[test]
fn after_a_lost_line_previous_the_bar_and_a_tap_on_the_song_work() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 30.0);
    r.send(AudioEvent::Failed(FailKind::Unreachable));
    r.send(Intent::Pause);
    assert!(matches!(r.p.state(), State::Failed(_)));
    // The bar moves without a loaded song, play starts there.
    assert!(engine(&r.send(Intent::Seek(50.0))).is_empty());
    assert_eq!(r.p.position(), 50.0);
    r.send(Intent::Previous);
    assert_eq!(r.p.position(), 0.0);
    r.send(Intent::Seek(50.0));
    // A tap on the song in the queue plays it again.
    let c = r.send(Intent::JumpTo(r.entry(0)));
    let c = r.answer(&c);
    assert_eq!(engine(&c), vec![load_cmd("a", 50.0)]);
    // On the running song that tap still does nothing.
    r.send(loaded());
    assert!(engine(&r.send(Intent::JumpTo(r.entry(0)))).is_empty());
    // A song that is broken starts over: the bar does not promise another place.
    let mut r = Rig::new();
    r.start(&["a"]);
    r.listen(0.0, 30.0);
    r.send(AudioEvent::Failed(FailKind::Decode));
    r.send(Intent::Seek(50.0));
    assert_eq!(r.p.position(), 0.0);
}

#[test]
fn next_begins_a_new_walk_over_missing_songs() {
    let mut r = Rig::new();
    r.send(Intent::NetworkChanged(Connection::Wifi));
    r.send(Intent::NetworkChanged(Connection::None));
    let missing = |r: &mut Rig, c: &[Command]| {
        let entry = resolves(c)[0].0;
        r.send(Intent::UrlResolved {
            entry,
            resolution: Resolution::Unavailable,
        })
    };
    // "a" is missing, "b" is there and not heard yet, then the user goes on to "c".
    let c = r.send(play_queue(songs(&["a", "b", "c"])));
    let c = missing(&mut r, &c);
    assert_eq!(resolves(&c)[0].1.id, "b");
    r.answer(&c);
    let c = r.send(Intent::Next);
    assert_eq!(resolves(&c)[0].1.id, "c");
    missing(&mut r, &c);
    assert_eq!(r.p.state(), State::Failed(FailReason::Offline));
    assert_eq!(r.p.queue().current().unwrap().item.id, "c");
}

#[test]
fn without_any_song_on_the_device_the_wanted_song_stands_ready_for_the_network() {
    let mut r = Rig::new();
    r.send(Intent::NetworkChanged(Connection::Wifi));
    // The network is gone a moment ago: the change does not hold yet, the sentence is right anyway.
    r.send(Intent::NetworkChanged(Connection::None));
    let mut c = r.send(play_queue(songs(&["a", "b", "c"])));
    while let Some((entry, _, _)) = resolves(&c).first().cloned() {
        c = r.send(Intent::UrlResolved {
            entry,
            resolution: Resolution::Unavailable,
        });
    }
    assert_eq!(r.p.state(), State::Failed(FailReason::Offline));
    assert_eq!(r.p.queue().current().unwrap().item.id, "a");
    // Back online: one tap is enough, nothing waits for the debounce.
    r.send(Intent::NetworkChanged(Connection::Wifi));
    let c = r.send(Intent::PlayPause);
    assert_eq!(resolves(&c)[0].1.id, "a");
    let c = r.answer(&c);
    assert_eq!(engine(&c), vec![load_cmd("a", 0.0)]);
}

#[test]
fn sound_resets_the_failure_count() {
    let mut r = Rig::new();
    r.start(&["a", "b", "c", "d", "e", "f"]);
    for _ in 0..2 {
        r.send(AudioEvent::Failed(FailKind::Decode));
        r.settle();
    }
    // Two skips, but sound in between: a third failure still skips.
    r.send(AudioEvent::Failed(FailKind::Decode));
    assert_eq!(r.p.queue().current().unwrap().item.id, "d");
    assert!(matches!(r.p.state(), State::Loading { .. }));
}

#[test]
fn a_failure_on_the_last_song_stops() {
    let mut r = Rig::new();
    r.start(&["a"]);
    r.send(AudioEvent::Failed(FailKind::Decode));
    assert!(matches!(r.p.state(), State::Failed(_)));
}

#[test]
fn an_unavailable_song_stops_online_without_skipping() {
    let mut r = Rig::new();
    let c = r.send(play_queue(songs(&["a", "b", "c"])));
    let c = {
        let e = resolves(&c)[0].0;
        r.send(Intent::UrlResolved {
            entry: e,
            resolution: Resolution::Unavailable,
        })
    };
    assert_eq!(r.p.state(), State::Failed(FailReason::Unplayable));
    assert_eq!(engine(&c), vec![EngineCommand::Stop]);
    assert_eq!(r.p.queue().current().unwrap().item.id, "a");
}

fn offline_queue() -> (Rig, Vec<Command>) {
    let mut r = Rig::new();
    r.send(Intent::NetworkChanged(Connection::None));
    let mut items = songs(&["a", "b", "c"]);
    items[0].playable = false;
    items[1].playable = false;
    let c = r.send(play_queue(items));
    (r, c)
}

#[test]
fn offline_an_unavailable_song_goes_to_the_next_playable_once() {
    let (mut r, c) = offline_queue();
    let e = resolves(&c)[0].0;
    let c = r.send(Intent::UrlResolved {
        entry: e,
        resolution: Resolution::Unavailable,
    });
    assert_eq!(r.p.queue().current().unwrap().item.id, "c");
    assert_eq!(resolves(&c)[0].1.id, "c");
    assert_eq!(resolves(&c)[0].2, UrlRole::Current);
    // Nothing playable behind it: stop, with the offline reason.
    let e = resolves(&c)[0].0;
    r.send(Intent::UrlResolved {
        entry: e,
        resolution: Resolution::Unavailable,
    });
    assert_eq!(r.p.state(), State::Failed(FailReason::Offline));
}

#[test]
fn offline_any_number_of_missing_songs_in_a_row_are_passed_over() {
    let mut r = Rig::new();
    r.send(Intent::NetworkChanged(Connection::None));
    let mut c = r.send(play_queue(songs(&["a", "b", "c", "d", "e", "f"])));
    // Four songs that are not on the device, then one that is.
    for expected in ["a", "b", "c", "d"] {
        let (entry, item, _) = resolves(&c).first().cloned().expect("a question");
        assert_eq!(item.id, expected);
        c = r.send(Intent::UrlResolved {
            entry,
            resolution: Resolution::Unavailable,
        });
    }
    assert_eq!(r.p.queue().current().unwrap().item.id, "e");
    assert!(matches!(r.p.state(), State::Loading { .. }));
}

#[test]
fn offline_skipping_never_runs_in_a_circle() {
    let mut r = Rig::new();
    r.send(Intent::NetworkChanged(Connection::None));
    r.send(Intent::SetRepeat(Repeat::All));
    let mut c = r.send(play_queue(songs(&["a", "b", "c"])));
    let mut answers = 0;
    while let Some((entry, _, _)) = resolves(&c).first().cloned() {
        answers += 1;
        assert!(answers <= MAX_FAILURES as usize + 1, "runs in a circle");
        c = r.send(Intent::UrlResolved {
            entry,
            resolution: Resolution::Unavailable,
        });
    }
    assert_eq!(r.p.state(), State::Failed(FailReason::Offline));
}

#[test]
fn an_engine_failure_offline_goes_to_the_next_playable_song() {
    let mut r = Rig::new();
    let mut items = songs(&["a", "b", "c"]);
    items[1].playable = false;
    let c = r.send(play_queue(items));
    r.answer(&c);
    r.settle();
    r.send(Intent::NetworkChanged(Connection::None));
    r.send(AudioEvent::Failed(FailKind::Network));
    assert_eq!(r.p.queue().current().unwrap().item.id, "c");
}

#[test]
fn a_failed_preload_is_not_tried_again_before_its_turn() {
    let mut r = Rig::new();
    let c = r.start(&["a", "b", "c"]);
    assert!(!resolves(&c).is_empty());
    r.send(AudioEvent::PreloadFailed(FailKind::Network));
    // Any further input: no new question for the same entry.
    let c = r.send(Intent::SetVolume(0.8));
    assert!(resolves(&c).is_empty());
    // Its turn: it gets a new try as the running song.
    let c = r.send(Intent::Next);
    assert_eq!(resolves(&c).len(), 1);
    assert_eq!(resolves(&c)[0].2, UrlRole::Current);
}

// MARK: reports

#[test]
fn progress_comes_every_ten_seconds() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.wait(9.0);
    assert!(kinds(&r.send(Intent::Tick)).is_empty());
    r.wait(1.0);
    assert_eq!(kinds(&r.send(Intent::Tick)), vec![ReportKind::Progress]);
    r.wait(5.0);
    assert!(kinds(&r.send(Intent::Tick)).is_empty());
    r.wait(5.0);
    assert_eq!(kinds(&r.send(Intent::Tick)), vec![ReportKind::Progress]);
}

#[test]
fn a_song_that_never_sounded_gets_no_stop() {
    let mut r = Rig::new();
    let c = r.send(play_queue(songs(&["a", "b", "c"])));
    r.answer(&c);
    let c = r.send(Intent::Next);
    assert!(reports(&c).is_empty());
    let c = r.send(Intent::Next);
    assert!(reports(&c).is_empty());
}

#[test]
fn stop_closes_the_run_and_play_begins_a_new_one() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 7.0);
    let c = r.send(Intent::Stop);
    assert_eq!(r.p.state(), State::Paused);
    assert_eq!(engine(&c), vec![EngineCommand::Pause]);
    assert_eq!(reports(&c), vec![(ReportKind::Stopped, "a".into(), 7.0)]);
    // A progress tick after the stop reports nothing.
    r.wait(20.0);
    assert!(reports(&r.send(Intent::Tick)).is_empty());
    let c = r.send(Intent::PlayPause);
    assert!(reports(&c).is_empty(), "the new run starts with sound");
    let c = r.send(AudioEvent::Playing);
    assert_eq!(kinds(&c), vec![ReportKind::Start]);
}

#[test]
fn volume_and_mute_set_the_gain_and_report() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    let c = r.send(Intent::SetVolume(0.5));
    assert_eq!(engine(&c), vec![EngineCommand::SetGain(0.5)]);
    assert_eq!(kinds(&c), vec![ReportKind::Progress]);
    let c = r.send(Intent::SetMuted(true));
    assert_eq!(engine(&c), vec![EngineCommand::SetGain(0.0)]);
    let Command::Report(rep) = &c[1] else {
        panic!()
    };
    assert!(rep.muted);
    let c = r.send(Intent::SetMuted(false));
    assert_eq!(engine(&c), vec![EngineCommand::SetGain(0.5)]);
}

// MARK: listens

#[test]
fn a_listen_counts_after_half_the_song_once() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    let c = r.listen(0.0, 99.0);
    assert!(scrobbles(&c).is_empty());
    let c = r.listen(99.0, 3.0);
    assert_eq!(
        scrobbles(&c),
        vec![Scrobble::Heard {
            item: song("a"),
            started: 1_700_000_100.0
        }]
    );
    assert!(scrobbles(&r.listen(102.0, 20.0)).is_empty());
}

#[test]
fn a_long_song_counts_after_four_minutes() {
    let mut r = Rig::new();
    let mut long = song("a");
    long.duration = Some(1000.0);
    let c = r.send(play_queue(vec![long, song("b")]));
    r.answer(&c);
    r.settle();
    assert!(scrobbles(&r.listen(0.0, 239.0)).is_empty());
    assert_eq!(scrobbles(&r.listen(239.0, 2.0)).len(), 1);
}

#[test]
fn a_jump_is_not_listening() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 20.0);
    r.send(Intent::Seek(150.0));
    // From the new place on only real listening counts: 20 s before, 20 s after.
    assert!(scrobbles(&r.listen(150.0, 20.0)).is_empty());
    assert!(scrobbles(&r.listen(170.0, 25.0)).is_empty());
}

#[test]
fn offline_a_listen_is_stored_for_later() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.send(Intent::NetworkChanged(Connection::None));
    let c = r.listen(0.0, 101.0);
    assert!(scrobbles(&c).is_empty());
    assert!(c.contains(&Command::StorePending {
        item: song("a"),
        started: 1_700_000_100.0
    }));
    // Back online: the host sends what was stored.
    r.send(Intent::NetworkChanged(Connection::Wifi));
    r.wait(6.0);
    assert!(r.send(Intent::Tick).contains(&Command::FlushPending));
}

#[test]
fn a_listen_that_failed_to_send_is_stored() {
    let mut r = Rig::new();
    let c = r.send(Intent::ScrobbleFailed {
        item: song("a"),
        started: 5.0,
    });
    assert_eq!(
        c,
        vec![Command::StorePending {
            item: song("a"),
            started: 5.0
        }]
    );
}

// MARK: radio

fn radio_on() -> Rig {
    Rig::with(Settings {
        radio: true,
        ..Settings::default()
    })
}

#[test]
fn the_radio_asks_once_per_song_when_the_queue_runs_out() {
    let mut r = radio_on();
    let c = r.send(play_queue(songs(&["a", "b"])));
    let ask = |c: &[Command]| {
        c.iter()
            .filter(|c| matches!(c, Command::RequestRadio { .. }))
            .count()
    };
    assert_eq!(ask(&c), 1);
    assert!(c.contains(&Command::RequestRadio {
        entry: r.entry(0),
        seed: song("a"),
        count: RADIO_REQUEST
    }));
    let c = r.answer(&c);
    assert_eq!(ask(&c), 0);
    assert_eq!(ask(&r.settle()), 0);
    // The next song asks again.
    assert_eq!(ask(&r.send(Intent::Next)), 1);
}

#[test]
fn the_radio_stays_quiet_when_it_should() {
    // Off, offline, with repeat, for an audiobook, with enough songs ahead.
    let mut r = Rig::new();
    assert!(!r.send(play_queue(songs(&["a"]))).iter().any(is_radio));
    let mut r = radio_on();
    r.send(Intent::NetworkChanged(Connection::None));
    assert!(!r.send(play_queue(songs(&["a"]))).iter().any(is_radio));
    let mut r = radio_on();
    r.send(Intent::SetRepeat(Repeat::All));
    assert!(!r.send(play_queue(songs(&["a"]))).iter().any(is_radio));
    let mut r = radio_on();
    let mut book = song("a");
    book.audiobook = true;
    assert!(!r.send(play_queue(vec![book])).iter().any(is_radio));
    let mut r = radio_on();
    assert!(
        !r.send(play_queue(songs(&["a", "b", "c"])))
            .iter()
            .any(is_radio)
    );
}

fn is_radio(c: &Command) -> bool {
    matches!(c, Command::RequestRadio { .. })
}

#[test]
fn radio_suggestions_are_appended_without_duplicates() {
    let mut r = radio_on();
    r.send(play_queue(songs(&["a", "b"])));
    r.send(Intent::RadioSuggestions {
        entry: r.entry(0),
        items: songs(&["b", "x", "y", "x"]),
    });
    let ids: Vec<_> =
        r.p.queue()
            .entries()
            .iter()
            .map(|e| e.item.id.clone())
            .collect();
    assert_eq!(ids, vec!["a", "b", "x", "y"]);
}

#[test]
fn a_song_added_while_a_similar_one_is_prepared_takes_its_place() {
    let mut r = radio_on();
    r.start(&["a"]);
    let c = r.send(Intent::RadioSuggestions {
        entry: r.entry(0),
        items: songs(&["x", "y"]),
    });
    let c = r.answer(&c);
    assert!(
        matches!(&engine(&c)[..], [EngineCommand::PreloadNext { url: u, .. }] if *u == url("x"))
    );
    // Prepared for the fade already: it goes, and the chosen one is prepared instead.
    let c = r.send(Intent::AddToEnd(songs(&["c"])));
    assert_eq!(engine(&c), vec![EngineCommand::ClearPreload]);
    let c = r.answer(&c);
    assert!(
        matches!(&engine(&c)[..], [EngineCommand::PreloadNext { url: u, .. }] if *u == url("c"))
    );
    r.send(Intent::AddToEnd(songs(&["d"])));
    let c = r.send(AudioEvent::AdvancedToPreloaded);
    r.answer(&c);
    assert_eq!(r.p.queue().current().unwrap().item.id, "c");
    let next: Vec<_> = r.p.queue().upcoming().iter().map(|e| &e.item.id).collect();
    assert_eq!(next, ["d", "x", "y"]);
}

#[test]
fn a_late_radio_answer_for_another_song_is_dropped() {
    let mut r = radio_on();
    let c = r.send(play_queue(songs(&["a", "b"])));
    r.answer(&c);
    let old = r.entry(0);
    r.send(Intent::Next);
    r.send(Intent::RadioSuggestions {
        entry: old,
        items: songs(&["x"]),
    });
    assert_eq!(r.p.queue().entries().len(), 2);
}

#[test]
fn a_draw_from_the_library_goes_on_without_the_radio() {
    let draw = |ids: &[&str]| Intent::PlayQueue {
        items: songs(ids),
        start: None,
        shuffle: true,
        album: false,
        start_at: None,
        origin: Some(crate::radio::WHOLE_LIBRARY.into()),
    };
    let mut r = Rig::new();
    assert!(!r.send(draw(&["a", "b", "c"])).iter().any(is_radio));
    assert!(r.send(Intent::Next).iter().any(is_radio));
    let entry = r.entry(1);
    let more: Vec<String> = (0..60).map(|n| format!("m{n}")).collect();
    let mut items: Vec<QueueItem> = more.iter().map(|id| song(id)).collect();
    items.push(song("a"));
    r.send(Intent::RadioSuggestions { entry, items });
    // All that is new, and as songs of the queue like the others.
    assert_eq!(r.p.queue().entries().len(), 63);
    assert!(r.p.queue().entries().iter().all(|e| !e.by_itself));
    // The list emptied by hand: only what is added after that plays.
    r.send(Intent::ClearUpcoming);
    let left = r.p.queue().entries().len();
    r.send(Intent::RadioSuggestions {
        entry,
        items: songs(&["late"]),
    });
    assert_eq!(r.p.queue().entries().len(), left);
    r.send(Intent::AddToEnd(songs(&["z"])));
    assert!(!r.send(Intent::Next).iter().any(is_radio));
    // Repeat goes round in what is there.
    let mut r = Rig::new();
    r.send(Intent::SetRepeat(Repeat::All));
    assert!(!r.send(draw(&["a"])).iter().any(is_radio));
}

fn draw_from_the_library(ids: &[&str]) -> Intent {
    Intent::PlayQueue {
        items: songs(ids),
        start: None,
        shuffle: true,
        album: false,
        start_at: None,
        origin: Some(crate::radio::WHOLE_LIBRARY.into()),
    }
}

#[test]
fn a_draw_that_failed_is_asked_for_again_in_the_same_song_but_not_at_once() {
    let mut r = Rig::new();
    let c = r.send(draw_from_the_library(&["a"]));
    assert_eq!(c.iter().filter(|c| is_radio(c)).count(), 1);
    let entry = r.entry(0);
    assert!(!r.send(Intent::RadioFailed { entry }).iter().any(is_radio));
    assert!(!r.send(Intent::Tick).iter().any(is_radio));
    r.t += RADIO_AGAIN;
    assert_eq!(
        r.send(Intent::Tick).iter().filter(|c| is_radio(c)).count(),
        1
    );
    // One question is on its way, no second one meanwhile.
    r.t += RADIO_AGAIN;
    assert!(!r.send(Intent::Tick).iter().any(is_radio));
    r.send(Intent::RadioSuggestions {
        entry,
        items: songs(&["a", "b", "b"]),
    });
    assert_eq!(r.p.queue().entries().len(), 2);
}

#[test]
fn similar_songs_that_do_not_come_are_not_asked_for_again() {
    let mut r = radio_on();
    assert!(r.send(play_queue(songs(&["a"]))).iter().any(is_radio));
    let entry = r.entry(0);
    r.send(Intent::RadioFailed { entry });
    r.t += RADIO_AGAIN;
    assert!(!r.send(Intent::Tick).iter().any(is_radio));
}

#[test]
fn a_library_that_was_drawn_whole_ends_and_repeats_no_song() {
    let mut r = Rig::new();
    let c = r.send(draw_from_the_library(&["a", "b"]));
    assert!(c.iter().any(is_radio));
    r.send(Intent::RadioSuggestions {
        entry: r.entry(0),
        items: songs(&["b", "a"]),
    });
    assert_eq!(r.p.queue().entries().len(), 2);
    r.t += RADIO_AGAIN;
    assert!(!r.send(Intent::Tick).iter().any(is_radio));
}

// MARK: loudness

#[test]
fn every_song_gets_its_own_level() {
    let mut r = Rig::new();
    let mut quiet = song("a");
    quiet.gain = Some(Loudness {
        track: Some(-6.0),
        ..Loudness::default()
    });
    let c = r.send(play_queue(vec![quiet.clone(), song("b")]));
    let c = r.answer(&c);
    let EngineCommand::Load { gain, .. } = engine(&c)[0].clone() else {
        panic!()
    };
    assert!((gain - 0.501).abs() < 0.001, "{gain}");
    // The prepared song carries its own level (none: 1).
    let c = r.send(loaded());
    let c = r.answer(&c);
    assert_eq!(
        engine(&c),
        vec![EngineCommand::PreloadNext {
            url: url("b"),
            gain: 1.0
        }]
    );
}

#[test]
fn the_prepared_song_is_asked_for_as_soon_as_the_running_one_has_loaded_with_its_own_level() {
    let mut r = Rig::new();
    let mut quiet = song("b");
    quiet.gain = Some(Loudness {
        track: Some(-6.0),
        track_peak: Some(0.9),
        ..Loudness::default()
    });
    let c = r.send(play_queue(vec![song("a"), quiet]));
    let c = r.answer(&c);
    // Loud-neutral running song at full level; the next is prepared at once, not near the end.
    let EngineCommand::Load { gain, .. } = engine(&c)[0].clone() else {
        panic!()
    };
    assert_eq!(gain, 1.0);
    let c = r.send(loaded());
    assert_eq!(resolves(&c)[0].1.id, "b");
    let c = r.answer(&c);
    let [EngineCommand::PreloadNext { gain, .. }] = engine(&c)[..] else {
        panic!("{c:?}")
    };
    assert!((gain - 0.501).abs() < 0.001, "{gain}");
}

#[test]
fn the_album_level_applies_only_to_an_album_in_its_own_order() {
    let loud = |album_db: f64| {
        let mut s = song("a");
        s.gain = Some(Loudness {
            track: Some(-6.0),
            album: Some(album_db),
            ..Loudness::default()
        });
        s
    };
    let load_gain = |album: bool, shuffle: bool, level: bool| {
        let mut r = Rig::with(Settings {
            level_loudness: level,
            ..Settings::default()
        });
        let c = r.send(Intent::PlayQueue {
            items: vec![loud(-12.0), song("b")],
            start: Some(0),
            shuffle,
            album,
            start_at: None,
            origin: None,
        });
        let c = r.answer(&c);
        let EngineCommand::Load { gain, .. } = engine(&c)[0].clone() else {
            panic!()
        };
        gain
    };
    assert!(
        (load_gain(true, false, true) - 0.251).abs() < 0.001,
        "album level"
    );
    assert!(
        (load_gain(false, false, true) - 0.501).abs() < 0.001,
        "track level"
    );
    assert!(
        (load_gain(true, true, true) - 0.501).abs() < 0.001,
        "shuffled: track level"
    );
    assert_eq!(load_gain(true, false, false), 1.0, "levelling off");
}

#[test]
fn an_album_keeps_its_level_over_a_restart_and_a_playlist_its_songs_levels() {
    let load_gain = |origin: &str| {
        let mut a = song("a");
        a.gain = Some(Loudness {
            track: Some(-6.0),
            album: Some(-12.0),
            ..Loudness::default()
        });
        let mut queue = Queue::new();
        queue.set(&[a, song("b")], Some(0), false, &mut SplitMix64::new(1));
        let mut r = Rig::with(Settings {
            level_loudness: true,
            ..Settings::default()
        });
        let c = r.send(Intent::Restore(Box::new(SavedQueue {
            queue,
            position_secs: 42.0,
            origin: Some(origin.into()),
            time: 5.0,
        })));
        let c = r.answer(&c);
        let EngineCommand::Load { gain, .. } = engine(&c)[0].clone() else {
            panic!()
        };
        gain
    };
    assert!((load_gain("album:9") - 0.251).abs() < 0.001);
    assert!((load_gain("playlist:9") - 0.501).abs() < 0.001);
}

// MARK: exact copy

fn flac_rig(settings: Settings) -> (Rig, Vec<Command>) {
    let mut r = Rig::with(Settings {
        exact_copy: true,
        ..settings
    });
    let mut c = r.send(play_queue(songs(&["aF", "b"])));
    c.extend(r.answer(&c.clone()));
    (r, c)
}

#[test]
fn the_exact_copy_is_fetched_for_streamed_flac_on_wifi_only() {
    let fetches = |c: &[Command]| {
        c.iter()
            .filter(|c| matches!(c, Command::FetchExactCopy { .. }))
            .count()
    };
    let (_, c) = flac_rig(Settings::default());
    assert_eq!(fetches(&c), 1);
    let (_, c) = flac_rig(Settings {
        saver: true,
        ..Settings::default()
    });
    assert_eq!(fetches(&c), 0);
    // Mobile data: not fetched, and not before the line holds, then fetched on Wi-Fi again.
    let mut r = Rig::new();
    r.send(Intent::NetworkChanged(Connection::Cellular));
    let c = r.send(play_queue(songs(&["aF"])));
    assert_eq!(fetches(&r.answer(&c)), 0);
    r.wait(1.0);
    r.send(Intent::NetworkChanged(Connection::Wifi));
    r.wait(6.0);
    assert_eq!(fetches(&r.send(Intent::Tick)), 1);
    // An mp3 never.
    let mut r = Rig::new();
    let c = r.send(play_queue(songs(&["a"])));
    assert_eq!(fetches(&r.answer(&c)), 0);
}

#[test]
fn the_exact_copy_is_off_unless_the_setting_asks_for_it() {
    let fetches = |c: &[Command]| {
        c.iter()
            .filter(|c| matches!(c, Command::FetchExactCopy { .. }))
            .count()
    };
    assert!(!Settings::default().exact_copy);
    let mut r = Rig::with(Settings::default());
    let c = r.send(play_queue(songs(&["aF", "b"])));
    assert_eq!(fetches(&r.answer(&c)), 0);
    // A line change to Wi-Fi does not start one either.
    r.send(Intent::NetworkChanged(Connection::Cellular));
    r.wait(6.0);
    r.send(Intent::Tick);
    r.send(Intent::NetworkChanged(Connection::Wifi));
    r.wait(6.0);
    assert_eq!(fetches(&r.send(Intent::Tick)), 0);
}

fn copy_ready(r: &mut Rig) -> Vec<Command> {
    r.send(Intent::ExactCopyReady {
        entry: r.entry(0),
        url: "file:///cache/aF.flac".into(),
    })
}

#[test]
fn the_copy_is_swapped_in_during_a_pause_at_the_same_place() {
    let (mut r, _) = flac_rig(Settings::default());
    r.settle();
    r.listen(0.0, 30.0);
    r.send(Intent::PlayPause);
    let c = copy_ready(&mut r);
    assert_eq!(
        engine(&c),
        vec![EngineCommand::Load {
            url: "file:///cache/aF.flac".into(),
            start_s: 30.0,
            gain: 1.0
        }]
    );
    assert_eq!(r.p.state(), State::Loading { autoplay: false });
    // The run goes on: ready again, still paused, no new start.
    let c = r.send(loaded());
    assert_eq!(r.p.state(), State::Paused);
    assert!(reports(&c).is_empty());
}

#[test]
fn while_playing_the_copy_waits_for_a_pause_or_a_slipped_jump() {
    let (mut r, _) = flac_rig(Settings::default());
    r.settle();
    r.listen(0.0, 30.0);
    let c = copy_ready(&mut r);
    assert!(
        engine(&c).is_empty(),
        "no swap while the sound runs sweetly"
    );
    assert_eq!(r.p.state(), State::Playing);
    // The next pause brings it.
    let c = r.send(Intent::PlayPause);
    assert!(
        matches!(engine(&c).last(), Some(EngineCommand::Load { start_s, .. }) if *start_s == 30.0)
    );
}

#[test]
fn a_jump_with_the_copy_there_lands_exact() {
    let (mut r, _) = flac_rig(Settings::default());
    r.settle();
    r.listen(0.0, 30.0);
    copy_ready(&mut r);
    let c = r.send(Intent::Seek(120.0));
    assert!(matches!(&engine(&c)[0], EngineCommand::Load { start_s, .. } if *start_s == 120.0));
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
}

#[test]
fn an_inexact_jump_slips_and_the_copy_corrects_it_while_playing() {
    let (mut r, _) = flac_rig(Settings::default());
    r.settle();
    r.listen(0.0, 30.0);
    let c = r.send(Intent::Seek(120.0));
    assert_eq!(engine(&c), vec![EngineCommand::Seek(120.0)]);
    let c = copy_ready(&mut r);
    // A swap in the middle of playing is for a slipped jump: a little ahead of the place.
    assert!(
        matches!(&engine(&c)[0], EngineCommand::Load { start_s, .. } if (*start_s - 120.35).abs() < 1e-9)
    );
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
}

#[test]
fn near_the_end_the_copy_is_dropped() {
    let (mut r, _) = flac_rig(Settings::default());
    r.settle();
    r.send(AudioEvent::Position(198.0));
    r.send(Intent::PlayPause);
    let c = copy_ready(&mut r);
    assert!(engine(&c).is_empty());
    r.send(Intent::PlayPause);
    r.send(AudioEvent::Position(150.0));
    let c = r.send(Intent::PlayPause);
    assert!(
        !engine(&c)
            .iter()
            .any(|e| matches!(e, EngineCommand::Load { .. }))
    );
}

#[test]
fn the_copy_of_the_next_song_replaces_its_stream_in_the_preload() {
    let mut r = Rig::new();
    let c = r.send(play_queue(songs(&["a", "bF", "c"])));
    r.answer(&c);
    r.settle();
    let e = r.entry(1);
    let c = r.send(Intent::ExactCopyReady {
        entry: e,
        url: "file:///cache/bF.flac".into(),
    });
    assert_eq!(
        engine(&c),
        vec![EngineCommand::PreloadNext {
            url: "file:///cache/bF.flac".into(),
            gain: 1.0
        }]
    );
    // A manual next loads from the copy, from the preload without a new question.
    let c = r.send(Intent::Next);
    assert!(
        matches!(&engine(&c)[0], EngineCommand::Load { url, .. } if url == "file:///cache/bF.flac")
    );
}

// MARK: network

#[test]
fn the_first_report_counts_at_once_and_flutter_is_debounced() {
    let mut r = Rig::new();
    r.send(Intent::NetworkChanged(Connection::Wifi));
    assert_eq!(r.p.connection(), Connection::Wifi);
    r.start(&["a", "b"]);
    r.send(Intent::NetworkChanged(Connection::Cellular));
    r.wait(4.0);
    assert!(engine(&r.send(Intent::Tick)).is_empty());
    assert_eq!(r.p.connection(), Connection::Wifi);
    // Back before it counted: stays.
    r.send(Intent::NetworkChanged(Connection::Wifi));
    r.wait(10.0);
    assert!(engine(&r.send(Intent::Tick)).is_empty());
    assert_eq!(r.p.connection(), Connection::Wifi);
    // A change that holds counts and the prepared song is asked again for the new line.
    r.send(Intent::NetworkChanged(Connection::Cellular));
    r.wait(5.0);
    let c = r.send(Intent::Tick);
    assert_eq!(r.p.connection(), Connection::Cellular);
    assert_eq!(engine(&c), vec![EngineCommand::ClearPreload]);
    assert!(matches!(
        &c.iter().find(|c| matches!(c, Command::ResolveUrl { .. })),
        Some(Command::ResolveUrl {
            network: Connection::Cellular,
            role: UrlRole::Preload,
            ..
        })
    ));
}

// MARK: queue edits

#[test]
fn play_next_and_add_on_an_empty_queue_start_playing() {
    for add_next in [true, false] {
        let mut r = Rig::new();
        let c = r.send(if add_next {
            Intent::PlayNext(songs(&["a"]))
        } else {
            Intent::AddToEnd(songs(&["a"]))
        });
        assert_eq!(r.p.state(), State::Loading { autoplay: true });
        assert_eq!(resolves(&c)[0].1.id, "a");
    }
}

#[test]
fn edits_keep_the_prepared_entry_the_next_one() {
    let mut r = Rig::new();
    r.start(&["a", "b", "c"]);
    // Remove the prepared one: it is dropped and the new next is asked for.
    let c = r.send(Intent::Remove(r.entry(1)));
    assert_eq!(engine(&c), vec![EngineCommand::ClearPreload]);
    assert_eq!(resolves(&c)[0].1.id, "c");
    r.answer(&c);
    // Play next puts a new song in front.
    let c = r.send(Intent::PlayNext(songs(&["x"])));
    assert_eq!(resolves(&c)[0].1.id, "x");
    r.answer(&c);
    // An edit that leaves the next alone asks nothing.
    let c = r.send(Intent::AddToEnd(songs(&["y"])));
    assert!(resolves(&c).is_empty() && engine(&c).is_empty());
    // Nothing upcoming: no preload.
    let c = r.send(Intent::ClearUpcoming);
    assert_eq!(engine(&c), vec![EngineCommand::ClearPreload]);
    assert!(resolves(&c).is_empty());
}

#[test]
fn repeat_all_on_the_last_song_prepares_the_first() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.send(Intent::Next);
    r.settle();
    let c = r.send(Intent::SetRepeat(Repeat::All));
    assert_eq!(resolves(&c)[0].1.id, "a");
}

#[test]
fn jumping_to_the_next_entry_uses_the_prepared_address() {
    let mut r = Rig::new();
    r.start(&["a", "b", "c"]);
    let c = r.send(Intent::JumpTo(r.entry(1)));
    assert_eq!(engine(&c), vec![load_cmd("b", 0.0)]);
    assert!(resolves(&c).is_empty());
}

#[test]
fn jumping_elsewhere_asks_and_jumping_to_the_running_one_does_nothing() {
    let mut r = Rig::new();
    r.start(&["a", "b", "c"]);
    assert!(r.send(Intent::JumpTo(r.entry(0))).is_empty());
    assert!(r.send(Intent::JumpTo(EntryId(999))).is_empty());
    let c = r.send(Intent::JumpTo(r.entry(2)));
    assert_eq!(kinds(&c), vec![ReportKind::Stopped]);
    assert_eq!(resolves(&c)[0].1.id, "c");
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
}

#[test]
fn shuffle_changes_the_prepared_song_when_the_next_changes() {
    let mut r = Rig::new();
    r.start(&["a", "b", "c", "d", "e", "f", "g", "h"]);
    r.send(Intent::SetShuffle(true));
    let next = r.p.queue().next_entry().unwrap().item.id.clone();
    assert_eq!(r.p.state(), State::Playing);
    // Whatever is next now is what a manual next loads.
    let c = r.answer(&[]);
    assert!(c.is_empty());
    let c = r.send(Intent::Next);
    assert_eq!(r.p.queue().current().unwrap().item.id, next);
    assert!(!c.is_empty());
}

#[test]
fn clear_stops_everything() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 3.0);
    let c = r.send(Intent::Clear);
    assert_eq!(r.p.state(), State::Idle);
    assert!(r.p.queue().is_empty());
    assert_eq!(reports(&c), vec![(ReportKind::Stopped, "a".into(), 3.0)]);
    assert_eq!(engine(&c), vec![EngineCommand::Stop]);
    assert_eq!(r.p.current_entry(), None);
}

// MARK: saving and restoring

#[test]
fn changes_are_collected_for_two_seconds_before_saving() {
    let mut r = Rig::new();
    r.send(play_queue(songs(&["a", "b"])));
    r.wait(1.0);
    assert!(r.send(Intent::Tick).is_empty());
    r.wait(1.0);
    let c = r.send(Intent::Tick);
    let Some(Command::SaveQueue(saved)) = c.first() else {
        panic!("save expected: {c:?}")
    };
    assert_eq!(saved.queue.entries().len(), 2);
    assert_eq!(saved.time, 1_700_000_102.0);
    assert!(r.send(Intent::Tick).is_empty());
}

#[test]
fn while_playing_the_queue_is_saved_every_five_seconds_and_a_long_one_every_thirty() {
    for (songs_in_it, every) in [(2, SAVE_EVERY), (LONG_QUEUE + 1, SAVE_LONG_EVERY)] {
        let ids: Vec<String> = (0..songs_in_it).map(|i| format!("s{i}")).collect();
        let mut r = Rig::new();
        r.start(&ids.iter().map(String::as_str).collect::<Vec<_>>());
        r.wait(2.0);
        r.send(Intent::Tick);
        r.wait(every - 1.0);
        let saves = |c: Vec<Command>| c.iter().any(|c| matches!(c, Command::SaveQueue(_)));
        assert!(!saves(r.send(Intent::Tick)), "{songs_in_it}");
        r.wait(1.0);
        assert!(saves(r.send(Intent::Tick)), "{songs_in_it}");
    }
}

#[test]
fn a_stored_queue_comes_back_paused_at_its_place() {
    let mut q = Queue::new();
    q.set(
        &songs(&["a", "b", "c"]),
        Some(1),
        false,
        &mut SplitMix64::new(1),
    );
    let saved = SavedQueue {
        queue: q,
        position_secs: 42.0,
        origin: Some("album:9".into()),
        time: 5.0,
    };
    let mut r = Rig::new();
    let c = r.send(Intent::Restore(Box::new(saved.clone())));
    assert_eq!(r.p.state(), State::Loading { autoplay: false });
    let c = r.answer(&c);
    assert_eq!(engine(&c), vec![load_cmd("b", 42.0)]);
    let c = r.send(loaded());
    assert_eq!(r.p.state(), State::Paused);
    assert!(!engine(&c).contains(&EngineCommand::Play));
    // Not over a queue that already exists.
    assert!(r.send(Intent::Restore(Box::new(saved))).is_empty());
}

// MARK: interruptions

#[test]
fn a_call_pauses_and_goes_on_only_if_it_ran() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.send(Intent::InterruptionBegan);
    assert_eq!(r.p.state(), State::Paused);
    let c = r.send(Intent::InterruptionEnded {
        should_resume: true,
    });
    assert_eq!(r.p.state(), State::Playing);
    assert!(engine(&c).contains(&EngineCommand::Play));
    // It was paused before the call: stays paused.
    r.send(Intent::PlayPause);
    r.send(Intent::InterruptionBegan);
    r.send(Intent::InterruptionEnded {
        should_resume: true,
    });
    assert_eq!(r.p.state(), State::Paused);
    // The system says no.
    r.send(Intent::PlayPause);
    r.send(Intent::InterruptionBegan);
    r.send(Intent::InterruptionEnded {
        should_resume: false,
    });
    assert_eq!(r.p.state(), State::Paused);
}

#[test]
fn pulling_the_headphones_pauses() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    let c = r.send(Intent::OutputLost);
    assert_eq!(r.p.state(), State::Paused);
    assert_eq!(engine(&c), vec![EngineCommand::Pause]);
}

#[test]
fn headphones_pulled_during_a_call_keep_it_silent_afterwards() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.send(Intent::InterruptionBegan);
    r.send(Intent::OutputLost);
    let c = r.send(Intent::InterruptionEnded {
        should_resume: true,
    });
    assert_eq!(r.p.state(), State::Paused);
    assert!(!engine(&c).contains(&EngineCommand::Play));
}

/// The queue changed in the moment the engine went on: what plays then is what the queue says, never the old next song.
#[test]
fn a_change_nobody_prepared_is_the_end_of_the_song() {
    let mut r = Rig::new();
    r.start(&["a", "b", "c"]);
    // Not answered yet: the engine knows only the old next song.
    let next = r.p.queue().next_entry().unwrap().id;
    r.send(Intent::Remove(next));
    r.send(AudioEvent::AdvancedToPreloaded);
    assert_eq!(r.p.queue().current().unwrap().item.id, "c");
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    // Repeat one, switched on in the last moment: the same song again.
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.send(Intent::SetRepeat(Repeat::One));
    let c = r.send(AudioEvent::AdvancedToPreloaded);
    assert_eq!(r.p.queue().current().unwrap().item.id, "a");
    assert!(engine(&c).contains(&EngineCommand::Seek(0.0)));
}

// MARK: buffering and stale input

#[test]
fn buffering_shows_only_after_the_threshold() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.send(AudioEvent::Position(5.0));
    r.send(AudioEvent::Buffering);
    assert_eq!(r.p.state(), State::Buffering);
    assert!(r.p.wants_play());
    assert!(!r.p.loading_visible(r.t + 0.39));
    assert!(r.p.loading_visible(r.t + 0.4));
    assert!(r.p.next_deadline().is_some());
    r.wait(0.2);
    r.send(AudioEvent::Playing);
    assert_eq!(r.p.state(), State::Playing);
    assert!(!r.p.loading_visible(r.t + 5.0));
}

#[test]
fn a_long_wait_names_its_reason_until_it_sounds_or_stands() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 30.0);
    let t = r.t;
    r.send(AudioEvent::Failed(FailKind::Unreachable));
    // The tries in between do not start the count anew.
    pass(&mut r, 7.0);
    assert_eq!(r.p.silent_line(r.t), None);
    assert!(
        r.p.next_deadline_from(r.t)
            .is_some_and(|d| d <= t + SILENT_AFTER)
    );
    pass(&mut r, 2.0);
    let gone = Some(FailReason::Engine(FailKind::Unreachable));
    assert_eq!(r.p.silent_line(r.t), gone);
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    r.send(Intent::Pause);
    assert_eq!(r.p.silent_line(r.t), None);

    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 30.0);
    r.send(AudioEvent::Buffering);
    r.wait(9.0);
    assert_eq!(r.p.silent_line(r.t), gone);
    r.send(AudioEvent::Playing);
    assert_eq!(r.p.silent_line(r.t), None);
}

#[test]
fn input_that_belongs_to_nothing_is_ignored() {
    let mut r = Rig::new();
    for e in [
        loaded(),
        AudioEvent::Playing,
        AudioEvent::Paused,
        AudioEvent::Buffering,
        AudioEvent::Position(5.0),
        AudioEvent::ItemEnded,
        AudioEvent::AdvancedToPreloaded,
        AudioEvent::Failed(FailKind::Other),
        AudioEvent::PreloadFailed(FailKind::Other),
    ] {
        assert!(r.send(e).is_empty(), "{e:?}");
        assert_eq!(r.p.state(), State::Idle);
    }
    for i in [
        Intent::Next,
        Intent::Previous,
        Intent::Stop,
        Intent::Remove(EntryId(3)),
        Intent::ClearUpcoming,
        Intent::UrlResolved {
            entry: EntryId(0),
            resolution: Resolution::Unavailable,
        },
    ] {
        assert!(r.send(i.clone()).is_empty(), "{i:?}");
    }
    // While loading, a position or an end belongs to the old item.
    r.send(play_queue(songs(&["a", "b"])));
    assert!(r.send(AudioEvent::Position(50.0)).is_empty());
    assert!(r.send(AudioEvent::ItemEnded).is_empty());
    assert_eq!(r.p.position(), 0.0);
    // An advance without a prepared item, and a second Loaded, change nothing.
    let c = r.answer(&[]);
    assert!(c.is_empty());
}

#[test]
fn an_answer_for_a_replaced_question_is_dropped() {
    let mut r = Rig::new();
    let c = r.send(play_queue(songs(&["a", "b"])));
    let old = resolves(&c)[0].0;
    r.send(play_queue(songs(&["x", "y"])));
    let c = r.send(Intent::UrlResolved {
        entry: old,
        resolution: Resolution::path(path_for(&song("a"))),
    });
    assert!(c.is_empty());
}

// MARK: the engine seam

#[derive(Default)]
struct Recorder(Mutex<Vec<String>>);

impl AudioEngine for Recorder {
    fn load(&self, url: &str, start_s: f64, gain: f32) {
        self.0
            .lock()
            .unwrap()
            .push(format!("load {url} {start_s} {gain}"));
    }
    fn preload_next(&self, url: &str, gain: f32) {
        self.0.lock().unwrap().push(format!("preload {url} {gain}"));
    }
    fn clear_preload(&self) {
        self.0.lock().unwrap().push("clear".into());
    }
    fn play(&self) {
        self.0.lock().unwrap().push("play".into());
    }
    fn pause(&self) {
        self.0.lock().unwrap().push("pause".into());
    }
    fn seek(&self, seconds: f64) {
        self.0.lock().unwrap().push(format!("seek {seconds}"));
    }
    fn set_gain(&self, gain: f32) {
        self.0.lock().unwrap().push(format!("gain {gain}"));
    }
    fn stop(&self) {
        self.0.lock().unwrap().push("stop".into());
    }
}

#[test]
fn engine_commands_reach_a_real_engine_in_order() {
    let engine = Recorder::default();
    for c in [
        EngineCommand::Load {
            url: "u".into(),
            start_s: 1.5,
            gain: 0.5,
        },
        EngineCommand::PreloadNext {
            url: "n".into(),
            gain: 1.0,
        },
        EngineCommand::ClearPreload,
        EngineCommand::Play,
        EngineCommand::Pause,
        EngineCommand::Seek(9.0),
        EngineCommand::SetGain(0.25),
        EngineCommand::Stop,
    ] {
        c.apply(&engine);
    }
    assert_eq!(
        *engine.0.lock().unwrap(),
        vec![
            "load u 1.5 0.5",
            "preload n 1",
            "clear",
            "play",
            "pause",
            "seek 9",
            "gain 0.25",
            "stop"
        ]
    );
}

// MARK: explicit play and pause, new queue, timers

#[test]
fn play_and_pause_have_a_fixed_meaning() {
    let mut r = Rig::new();
    assert!(r.send(Intent::Play).is_empty());
    assert!(r.send(Intent::Pause).is_empty());
    r.start(&["a", "b"]);
    assert!(r.send(Intent::Play).is_empty(), "already playing");
    assert_eq!(engine(&r.send(Intent::Pause)), vec![EngineCommand::Pause]);
    assert!(engine(&r.send(Intent::Pause)).is_empty(), "already paused");
    assert_eq!(engine(&r.send(Intent::Play)), vec![EngineCommand::Play]);
}

#[test]
fn play_after_a_failure_loads_the_song_again() {
    let mut r = Rig::new();
    r.start(&["a"]);
    r.send(AudioEvent::Failed(FailKind::Network));
    assert!(matches!(r.p.state(), State::Failed(_)));
    let c = r.send(Intent::Play);
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    assert_eq!(resolves(&c)[0].1.id, "a");
}

#[test]
fn a_new_queue_closes_the_run_of_the_old_one() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 12.0);
    let c = r.send(play_queue(songs(&["x", "y"])));
    assert_eq!(reports(&c), vec![(ReportKind::Stopped, "a".into(), 12.0)]);
    assert_eq!(r.p.queue().current().unwrap().item.id, "x");
}

#[test]
fn the_next_deadline_names_the_nearest_timer() {
    let mut r = Rig::new();
    assert_eq!(r.p.next_deadline(), None);
    r.start(&["a", "b"]);
    // Saving in two seconds is the nearest, then the progress report in ten.
    assert_eq!(r.p.next_deadline(), Some(100.0 + SAVE_DEBOUNCE));
    r.wait(2.0);
    r.send(Intent::Tick);
    // That save counts from now, then the progress report ten seconds after the start.
    assert_eq!(r.p.next_deadline(), Some(102.0 + SAVE_EVERY));
    r.wait(SAVE_EVERY);
    r.send(Intent::Tick);
    assert_eq!(r.p.next_deadline(), Some(100.0 + PROGRESS_EVERY));
    // A new line that has to hold for a while.
    let mut r = Rig::new();
    r.send(Intent::NetworkChanged(Connection::Wifi));
    r.send(Intent::NetworkChanged(Connection::Cellular));
    assert_eq!(r.p.next_deadline(), Some(r.t + 5.0));
}

#[test]
fn the_deadline_from_now_drops_a_passed_loading_timer() {
    let mut r = Rig::new();
    r.send(play_queue(songs(&["a", "b"])));
    // Waiting since the start: the indicator is due 0.4 s later, then it is spent.
    assert!(r.p.next_deadline_from(r.t).is_some());
    let loading = r.t + LOADING_THRESHOLD;
    assert_eq!(r.p.next_deadline(), Some(loading.min(r.t + SAVE_DEBOUNCE)));
    r.wait(LOADING_THRESHOLD + 0.1);
    assert!(r.p.next_deadline_from(r.t).is_none_or(|d| d > r.t));
    assert!(r.p.loading_visible(r.t));
    assert_eq!(r.p.position_rate(), 0.0);
}

// MARK: quality

#[test]
fn another_quality_asks_for_the_prepared_song_again_and_leaves_the_running_one() {
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    let c = r.send(Intent::QualityChanged);
    assert_eq!(engine(&c), vec![EngineCommand::ClearPreload]);
    let asked = resolves(&c);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].1.id, "b");
    assert_eq!(asked[0].2, UrlRole::Preload);
}

#[test]
fn a_file_that_cannot_be_decoded_goes_on_converted_at_its_place_and_only_once() {
    let converted = || PlayPath::new("https://server/mp3/a", PlayKind::Converted);
    let mut r = Rig::new();
    r.start(&["a", "b"]);
    r.listen(0.0, 4.0);
    let entry = r.p.current_entry().unwrap();
    let ask = |entry| Intent::PlayConverted {
        entry,
        path: Box::new(converted()),
    };
    let c = r.send(ask(entry));
    assert_eq!(
        engine(&c),
        vec![EngineCommand::Load {
            url: "https://server/mp3/a".into(),
            start_s: 4.0,
            gain: 1.0,
        }]
    );
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    // The conversion does not play either: the next song, as with any failure.
    let c = r.send(ask(entry));
    assert_eq!(r.p.queue().current().unwrap().item.id, "b");
    assert_eq!(engine(&r.answer(&c)), vec![load_cmd("b", 0.0)]);
    // An answer about the song before changes nothing.
    assert!(engine(&r.send(ask(entry))).is_empty());
}

fn upcoming(r: &Rig) -> Vec<String> {
    r.p.queue()
        .upcoming()
        .iter()
        .map(|e| e.item.id.clone())
        .collect()
}

#[test]
fn repeat_turned_on_later_takes_the_similar_songs_out_again() {
    let mut r = radio_on();
    r.start(&["a", "b"]);
    r.send(Intent::RadioSuggestions {
        entry: r.entry(0),
        items: songs(&["x", "y"]),
    });
    assert_eq!(upcoming(&r), ["b", "x", "y"]);
    r.send(Intent::SetRepeat(Repeat::All));
    assert_eq!(upcoming(&r), ["b"], "the album comes again, nothing else");
    // Without repeat the end is open again: it asks anew.
    let c = r.send(Intent::SetRepeat(Repeat::Off));
    assert!(c.iter().any(is_radio), "{c:?}");
}

#[test]
fn autoplay_turned_off_takes_the_similar_songs_out_but_not_the_one_that_plays() {
    let off = Settings::default();
    let mut r = radio_on();
    r.start(&["a"]);
    let c = r.send(Intent::RadioSuggestions {
        entry: r.entry(0),
        items: songs(&["x", "y"]),
    });
    r.answer(&c);
    r.send(AudioEvent::AdvancedToPreloaded);
    r.send(Intent::AddToEnd(songs(&["c"])));
    assert_eq!(upcoming(&r), ["c", "y"]);
    r.send(Intent::SetSettings(off));
    assert_eq!(r.p.queue().current().unwrap().item.id, "x");
    assert_eq!(upcoming(&r), ["c"]);
}

#[test]
fn similar_songs_that_arrive_after_autoplay_was_turned_off_are_dropped() {
    let mut r = radio_on();
    r.start(&["a", "b"]);
    r.send(Intent::SetSettings(Settings::default()));
    r.send(Intent::RadioSuggestions {
        entry: r.entry(0),
        items: songs(&["x", "y"]),
    });
    assert_eq!(upcoming(&r), ["b"]);
    // The same with repeat.
    let mut r = radio_on();
    r.start(&["a", "b"]);
    r.send(Intent::SetRepeat(Repeat::All));
    r.send(Intent::RadioSuggestions {
        entry: r.entry(0),
        items: songs(&["x", "y"]),
    });
    assert_eq!(upcoming(&r), ["b"]);
}

// MARK: the line goes away under the music

/// "a" of four songs has played for thirty seconds when its line fails.
fn lost() -> Rig {
    let mut r = Rig::new();
    r.send(Intent::NetworkChanged(Connection::Wifi));
    r.start(&["a", "b", "c", "d"]);
    r.listen(0.0, 30.0);
    r.send(AudioEvent::Failed(FailKind::Unreachable));
    r
}

/// Time passes as for a host that sleeps to the next deadline. Every load fails at once like the first; the
/// loads are returned with the seconds since the start.
fn pass(r: &mut Rig, seconds: f64) -> Vec<(f64, EngineCommand)> {
    let (began, end) = (r.t, r.t + seconds);
    let mut loads = Vec::new();
    for _ in 0..1000 {
        let Some(due) = r.p.next_deadline_from(r.t).filter(|d| *d <= end) else {
            r.t = end;
            return loads;
        };
        r.t = due.max(r.t);
        let c = r.send(Intent::Tick);
        let c = [c.clone(), r.answer(&c)].concat();
        for load in engine(&c) {
            if matches!(load, EngineCommand::Load { .. }) {
                loads.push((r.t - began, load));
                r.send(AudioEvent::Failed(FailKind::Unreachable));
            }
        }
    }
    panic!("the host never sleeps");
}

#[test]
fn a_lost_line_keeps_the_song_and_tries_with_growing_pauses_until_it_gives_up() {
    let mut r = lost();
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    assert!(r.p.wants_play());
    assert_eq!((r.p.position(), r.p.position_rate()), (30.0, 0.0));
    let tries = pass(&mut r, 600.0);
    let times: Vec<f64> = tries.iter().map(|t| t.0.round()).collect();
    assert_eq!(times, [1.0, 3.0, 7.0, 15.0, 31.0, 61.0, 91.0]);
    assert!(tries.iter().all(|t| t.1 == load_cmd("a", 30.0)));
    // Given up, and nothing starts by itself later: play goes on at the place.
    let reason = FailReason::Engine(FailKind::Unreachable);
    assert_eq!(r.p.state(), State::Failed(reason));
    assert_eq!(r.p.position(), 30.0);
    let c = r.send(Intent::NetworkChanged(Connection::Cellular));
    assert!(resolves(&c).is_empty());
    let c = r.send(Intent::Play);
    assert_eq!(engine(&r.answer(&c)), vec![load_cmd("a", 30.0)]);
}

#[test]
fn a_song_the_server_cannot_give_is_skipped_also_after_it_was_heard_or_waited_for() {
    // While it is heard: no waiting, the prepared song starts at once.
    let mut r = Rig::new();
    r.start(&["a", "b", "c", "d"]);
    r.listen(0.0, 30.0);
    let c = r.send(AudioEvent::Failed(FailKind::Network));
    assert_eq!(engine(&c), vec![load_cmd("b", 0.0)]);
    // The server is back after an outage, and answers 500 for the song.
    let mut r = lost();
    r.wait(1.0);
    let c = r.send(Intent::Tick);
    assert_eq!(engine(&r.answer(&c)), vec![load_cmd("a", 30.0)]);
    let c = r.send(AudioEvent::Failed(FailKind::Network));
    assert_eq!(engine(&r.answer(&c)), vec![load_cmd("b", 0.0)]);
    // Nothing of the outage is left, and three in a row stop the player.
    assert_eq!(r.p.try_due(), None);
    let c = r.send(AudioEvent::Failed(FailKind::Network));
    assert_eq!(engine(&r.answer(&c)), vec![load_cmd("c", 0.0)]);
    r.send(AudioEvent::Failed(FailKind::Network));
    let reason = FailReason::Engine(FailKind::Network);
    assert_eq!(r.p.state(), State::Failed(reason));
    assert!(pass(&mut r, 300.0).is_empty());
}

#[test]
fn the_player_gives_up_when_the_app_slept_through_the_time() {
    let mut r = lost();
    // Only the Unix clock ran on.
    let now = Now::new(r.t + 1.0, r.now().unix + 3600.0);
    let c = r.p.handle(Intent::Tick, now);
    assert!(resolves(&c).is_empty());
    assert!(matches!(r.p.state(), State::Failed(_)));
}

#[test]
fn a_line_that_is_back_goes_on_and_only_steady_sound_makes_the_pauses_short_again() {
    let mut r = lost();
    let again = |r: &mut Rig, pause: f64, at: f64| {
        r.wait(pause - 0.01);
        assert!(resolves(&r.send(Intent::Tick)).is_empty(), "before {pause}");
        r.wait(0.02);
        let c = r.send(Intent::Tick);
        assert_eq!(engine(&r.answer(&c)), vec![load_cmd("a", at)]);
        assert_eq!(engine(&r.settle())[0], EngineCommand::Play);
        assert_eq!(r.p.state(), State::Playing);
    };
    again(&mut r, 1.0, 30.0);
    // The song after it is prepared again, as for any song.
    assert!(r.p.preload.is_some());
    // A moment of sound, then the line is gone once more.
    r.listen(30.0, 4.0);
    r.send(AudioEvent::Failed(FailKind::Unreachable));
    again(&mut r, 2.0, 34.0);
    r.listen(34.0, 20.0);
    r.send(AudioEvent::Failed(FailKind::Unreachable));
    again(&mut r, 1.0, 54.0);
}

#[test]
fn whatever_the_listener_wants_wins_over_the_waiting() {
    // Silence: nothing comes by itself any more, play goes on at the place.
    for silence in [
        Intent::Pause,
        Intent::PlayPause,
        Intent::Stop,
        Intent::OutputLost,
    ] {
        let mut r = lost();
        let c = r.send(silence.clone());
        assert_eq!(engine(&c), vec![EngineCommand::Stop], "{silence:?}");
        assert!(!r.p.wants_play());
        assert!(pass(&mut r, 300.0).is_empty());
        let c = r.send(Intent::PlayPause);
        assert_eq!(engine(&r.answer(&c)), vec![load_cmd("a", 30.0)]);
    }
    // Also while a try is on its way: it ends in a pause, and its failure is not followed by another.
    for sound in [true, false] {
        let mut r = lost();
        r.wait(1.0);
        let c = r.send(Intent::Tick);
        r.answer(&c);
        r.send(Intent::Pause);
        if sound {
            assert!(!engine(&r.send(loaded())).contains(&EngineCommand::Play));
            assert_eq!(r.p.state(), State::Paused);
        } else {
            r.send(AudioEvent::Failed(FailKind::Unreachable));
            assert!(matches!(r.p.state(), State::Failed(_)));
        }
        assert!(pass(&mut r, 300.0).is_empty());
    }
    // Another song.
    let mut r = lost();
    let c = r.send(Intent::Next);
    assert_eq!(resolves(&c)[0].1.id, "b");
    assert_eq!(engine(&r.answer(&c)), vec![load_cmd("b", 0.0)]);
    r.settle();
    assert!(pass(&mut r, 9.0).is_empty());
    // Play, or a tap on the song: not in a while, now.
    for now in [Intent::Play, Intent::JumpTo(r.entry(0))] {
        let mut r = lost();
        let c = r.send(now);
        assert_eq!(engine(&r.answer(&c)), vec![load_cmd("a", 30.0)]);
    }
    // Another place, in the pause and while a try is on its way.
    let mut r = lost();
    r.send(Intent::Seek(50.0));
    assert_eq!(r.p.position(), 50.0);
    r.wait(1.0);
    let c = r.send(Intent::Tick);
    assert_eq!(engine(&r.answer(&c)), vec![load_cmd("a", 50.0)]);
    let c = r.send(Intent::Seek(70.0));
    assert_eq!(engine(&r.answer(&c)), vec![load_cmd("a", 70.0)]);
}

#[test]
fn a_reported_network_is_tried_at_once_and_no_network_is_not_asked() {
    // The system says there is none: nobody asks, until it reports one.
    let mut r = lost();
    r.send(Intent::NetworkChanged(Connection::None));
    assert!(pass(&mut r, 60.0).is_empty());
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    let c = r.send(Intent::NetworkChanged(Connection::Cellular));
    assert_eq!(engine(&r.answer(&c)), vec![load_cmd("a", 30.0)]);
    // The try is on its way over this very line: the same report again does not start it over.
    let c = r.send(Intent::NetworkChanged(Connection::Cellular));
    assert!(resolves(&c).is_empty());
    // Over another one it has to start anew.
    let c = r.send(Intent::NetworkChanged(Connection::Wifi));
    assert_eq!(engine(&r.answer(&c)), vec![load_cmd("a", 30.0)]);
    // No network until the end.
    let mut r = lost();
    r.send(Intent::NetworkChanged(Connection::None));
    pass(&mut r, RESUME_ON_LINE + 1.0);
    assert_eq!(r.p.state(), State::Failed(FailReason::Offline));
}

#[test]
fn a_try_without_a_network_does_not_walk_to_other_songs() {
    let mut r = lost();
    r.wait(1.0);
    let c = r.send(Intent::Tick);
    r.send(Intent::NetworkChanged(Connection::None));
    let c = r.send(Intent::UrlResolved {
        entry: resolves(&c)[0].0,
        resolution: Resolution::Unavailable,
    });
    assert!(resolves(&c).is_empty());
    assert_eq!(r.p.queue().current().unwrap().item.id, "a");
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
}

#[test]
fn a_call_while_the_song_waits_for_its_line_does_not_end_the_music() {
    let mut r = lost();
    r.send(Intent::InterruptionBegan);
    assert!(pass(&mut r, 30.0).is_empty());
    let c = r.send(Intent::InterruptionEnded {
        should_resume: true,
    });
    assert_eq!(engine(&r.answer(&c)), vec![load_cmd("a", 30.0)]);
}

#[test]
fn a_song_that_has_begun_and_one_on_repeat_are_not_left_for_one_on_the_device() {
    let gone = |entry| Intent::ServerUnreachable {
        entry,
        on_device: vec!["c".into()],
    };
    let mut r = Rig::new();
    r.start(&["a", "b", "c"]);
    r.listen(0.0, 30.0);
    r.send(gone(r.entry(0)));
    assert_eq!(r.p.state(), State::Loading { autoplay: true });
    assert_eq!(r.p.queue().current().unwrap().item.id, "a");
    // The next one has not begun: there the song on the device plays.
    let c = r.send(Intent::Next);
    r.answer(&c);
    r.send(gone(r.entry(1)));
    assert_eq!(r.p.queue().current().unwrap().item.id, "c");

    let mut r = Rig::new();
    r.start(&["a", "b", "c"]);
    r.send(Intent::SetRepeat(Repeat::One));
    r.send(AudioEvent::ItemEnded);
    r.send(gone(r.entry(0)));
    assert_eq!(r.p.queue().current().unwrap().item.id, "a");
    let tries = pass(&mut r, 2.0);
    assert_eq!(tries[0].1, load_cmd("a", 0.0));
}

#[test]
fn a_line_that_is_gone_at_the_change_waits_at_the_next_song() {
    let mut r = Rig::new();
    r.start(&["a", "b", "c", "d", "e"]);
    r.listen(0.0, 30.0);
    r.send(AudioEvent::PreloadFailed(FailKind::Unreachable));
    let c = r.send(AudioEvent::ItemEnded);
    assert_eq!(engine(&r.answer(&c)), vec![load_cmd("b", 0.0)]);
    r.send(AudioEvent::Failed(FailKind::Unreachable));
    let tries = pass(&mut r, 600.0);
    assert!(tries.iter().all(|t| t.1 == load_cmd("b", 0.0)), "{tries:?}");
    assert_eq!(tries.len(), 7);
    assert_eq!(r.p.queue().current().unwrap().item.id, "b");
}

#[test]
fn the_next_song_is_prepared_again_after_its_line_failed_but_a_broken_one_is_not() {
    let asked = |r: &mut Rig, seconds: f64| {
        let mut asked = Vec::new();
        for _ in 0..(seconds as usize) {
            r.wait(1.0);
            let c = r.send(Intent::Tick);
            if let Some((_, item, role)) = resolves(&c).first() {
                assert_eq!((item.id.as_str(), *role), ("b", UrlRole::Preload));
                asked.push(r.t);
                r.answer(&c);
                r.send(AudioEvent::PreloadFailed(FailKind::Unreachable));
            }
        }
        asked
    };
    let mut r = Rig::new();
    r.start(&["a", "b", "c"]);
    let t = r.t;
    r.send(AudioEvent::PreloadFailed(FailKind::Unreachable));
    let times = asked(&mut r, 170.0);
    assert_eq!(times, [t + 15.0, t + 45.0, t + 105.0, t + 165.0]);
    // Nobody needs it in a pause, and the host is not kept awake for it.
    r.send(Intent::Pause);
    assert!(asked(&mut r, 200.0).is_empty());
    assert_eq!(r.p.prepare_due(), None);
    r.send(Intent::Play);
    assert_eq!(asked(&mut r, 1.0).len(), 1);

    let mut r = Rig::new();
    r.start(&["a", "b", "c"]);
    r.send(AudioEvent::PreloadFailed(FailKind::Decode));
    assert!(asked(&mut r, 200.0).is_empty());
}

#[test]
fn a_speaker_that_takes_over_while_the_song_waits_is_not_sent_back() {
    let mut r = lost();
    r.send(AudioEvent::Position(31.0));
    assert_eq!(r.p.state(), State::Playing);
    assert_eq!(r.p.position(), 31.0);
    r.listen(31.0, 5.0);
    assert!(pass(&mut r, 1.0).is_empty());
}
