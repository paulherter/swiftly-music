//! **The sleep timer of the player as one state machine.**
//!
//! Off, counting down to a moment, or waiting for the end of the song that plays. Every change is
//! [`reduce`]: a pure function from the state and an event (a choice, or the clock looking again) to
//! the next state and a [`Step`] the player carries out (how far to fade the sound, whether to
//! pause, when to look again). The player owns the clock, the engine and the timer task; nothing
//! in here reads a clock or sleeps, so a test drives it with plain numbers.
//!
//! The sound fades out over the last [`FADE_SECS`] before the end, linearly down to silence, then
//! the player pauses. "End of song" stops [`END_MARGIN`] before the song's end so the next song
//! never starts.

use swiftly_l10n::Translator;

/// How long the sound fades out before the timer ends.
pub const FADE_SECS: f64 = 10.0;

/// "End of song" pauses this long before the song ends (the fade is silent by then).
pub const END_MARGIN: f64 = 0.3;

/// How often the fade is looked at while it runs.
pub const FADE_TICK: f64 = 0.25;

/// What the user picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepChoice {
    /// No timer.
    Off,
    /// Stop after this many minutes.
    Minutes {
        /// The length.
        minutes: u32,
    },
    /// Stop when the song that plays ends.
    EndOfSong,
}

/// The choices of the menu, in this order.
pub const SLEEP_CHOICES: [SleepChoice; 7] = [
    SleepChoice::Off,
    SleepChoice::Minutes { minutes: 5 },
    SleepChoice::Minutes { minutes: 15 },
    SleepChoice::Minutes { minutes: 30 },
    SleepChoice::Minutes { minutes: 45 },
    SleepChoice::Minutes { minutes: 60 },
    SleepChoice::EndOfSong,
];

/// One row of the sleep timer menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SleepOption {
    /// What the row sets.
    pub choice: SleepChoice,
    /// The row's text in the user's language.
    pub label: String,
    /// The row is the timer that runs now.
    pub selected: bool,
}

/// The sleep timer menu, every text ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SleepMenu {
    /// The heading.
    pub title: String,
    /// The rows in menu order ([`SLEEP_CHOICES`]).
    pub options: Vec<SleepOption>,
}

/// The menu with `selected` marked.
pub fn sleep_menu(tr: &Translator, selected: SleepChoice) -> SleepMenu {
    SleepMenu {
        title: tr.t("Einschlaf-Timer"),
        options: SLEEP_CHOICES
            .iter()
            .map(|&choice| SleepOption {
                choice,
                label: match choice {
                    SleepChoice::Off => tr.t("Aus"),
                    SleepChoice::Minutes { minutes } => {
                        tr.plural("%lld Minuten", i64::from(minutes), &[])
                    }
                    SleepChoice::EndOfSong => tr.t("Ende des Songs"),
                },
                selected: choice == selected,
            })
            .collect(),
    }
}

/// Where the timer is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SleepState {
    /// No timer.
    Off,
    /// Counting down; `ends_at` is on the player's monotonic clock.
    Countdown {
        /// The minutes that were picked (for the menu).
        minutes: u32,
        /// The moment the sound is silent and the player pauses.
        ends_at: f64,
    },
    /// Until the song that plays ends. `entry` is the song the last look saw: a song without a
    /// known length cannot be timed, so the timer ends when another song takes over.
    SongEnd {
        /// The queue entry seen at the last look.
        entry: Option<u64>,
    },
}

impl SleepState {
    /// The choice that leads to this state (the selected row of the menu).
    pub fn choice(&self) -> SleepChoice {
        match self {
            Self::Off => SleepChoice::Off,
            Self::Countdown { minutes, .. } => SleepChoice::Minutes { minutes: *minutes },
            Self::SongEnd { .. } => SleepChoice::EndOfSong,
        }
    }
}

/// What the player knows about the song that plays, at the moment of a look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SongClock {
    /// The queue entry.
    pub entry: u64,
    /// Seconds left in the song, when the length is known.
    pub remaining: Option<f64>,
    /// The sound is running (the position moves).
    pub playing: bool,
    /// It is meant to play: also while it loads or waits for data.
    pub wanted: bool,
}

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SleepEvent {
    /// The user picked a choice.
    Choose(SleepChoice),
    /// Time has passed (a timer woke, or the song changed): look again.
    Look,
    /// The song played to its end (nobody skipped it).
    SongOver,
}

/// What the player does after a look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    /// The factor on the engine's volume: 1.0 untouched, 0.0 silent.
    pub fade: f32,
    /// Pause the player now (the timer just ran out; the state is `Off` already).
    pub pause: bool,
    /// Look again in this many seconds; `None` when nothing is due.
    pub look_in: Option<f64>,
}

impl Step {
    const IDLE: Self = Self {
        fade: 1.0,
        pause: false,
        look_in: None,
    };
}

/// The fade factor `left` seconds before silence, over a fade of `span` seconds (`span` or more:
/// untouched).
fn fade_over(left: f64, span: f64) -> f32 {
    let f = (left / span).clamp(0.0, 1.0);
    #[allow(clippy::cast_possible_truncation)] // a factor between 0 and 1
    {
        f as f32
    }
}

/// **The one place where the state changes.** `now` is the player's monotonic clock in seconds,
/// `song` what plays (`None`: nothing is queued).
pub fn reduce(
    state: &SleepState,
    event: SleepEvent,
    now: f64,
    song: Option<SongClock>,
) -> (SleepState, Step) {
    let state = match event {
        SleepEvent::Choose(SleepChoice::Off) => SleepState::Off,
        SleepEvent::Choose(SleepChoice::Minutes { minutes }) if minutes > 0 => {
            SleepState::Countdown {
                minutes,
                ends_at: now + f64::from(minutes) * 60.0,
            }
        }
        SleepEvent::Choose(SleepChoice::Minutes { .. }) => SleepState::Off,
        SleepEvent::Choose(SleepChoice::EndOfSong) => SleepState::SongEnd {
            entry: song.map(|s| s.entry),
        },
        // Its end came before the timer's (the server gave too long a length): this was the last song.
        SleepEvent::SongOver if matches!(state, SleepState::SongEnd { entry: Some(_) }) => {
            return (
                SleepState::Off,
                Step {
                    fade: 1.0,
                    // Also while the next one is still loading.
                    pause: true,
                    look_in: None,
                },
            );
        }
        SleepEvent::Look | SleepEvent::SongOver => *state,
    };
    match state {
        SleepState::Off => (SleepState::Off, Step::IDLE),
        SleepState::Countdown { ends_at, .. } => {
            let left = ends_at - now;
            if left <= 0.0 {
                return (
                    SleepState::Off,
                    Step {
                        fade: 1.0,
                        pause: song.is_some_and(|s| s.wanted),
                        look_in: None,
                    },
                );
            }
            let fading = left <= FADE_SECS;
            (
                state,
                Step {
                    fade: fade_over(left, FADE_SECS),
                    pause: false,
                    // Idle until the fade starts, then every tick, the last one exactly at the end.
                    look_in: Some(if fading {
                        FADE_TICK.min(left)
                    } else {
                        left - FADE_SECS
                    }),
                },
            )
        }
        SleepState::SongEnd { entry } => song_end(entry, song),
    }
}

fn song_end(bound: Option<u64>, song: Option<SongClock>) -> (SleepState, Step) {
    let Some(song) = song else {
        // Nothing plays: wait for a song (the queue may be about to start).
        return (SleepState::SongEnd { entry: bound }, Step::IDLE);
    };
    let Some(remaining) = song.remaining else {
        // No length: it cannot be faded. Another song than the one seen means this one is over.
        if bound.is_some_and(|b| b != song.entry) {
            return (
                SleepState::Off,
                Step {
                    fade: 1.0,
                    pause: song.wanted,
                    look_in: None,
                },
            );
        }
        return (
            SleepState::SongEnd {
                entry: Some(song.entry),
            },
            Step::IDLE,
        );
    };
    let state = SleepState::SongEnd {
        entry: Some(song.entry),
    };
    let left = remaining - END_MARGIN;
    if left <= 0.0 {
        return (
            SleepState::Off,
            Step {
                fade: 1.0,
                pause: song.wanted,
                look_in: None,
            },
        );
    }
    // Nothing is due while the song stands still: a seek or the play button looks again.
    let look_in = song.playing.then(|| {
        if left <= FADE_SECS - END_MARGIN {
            FADE_TICK.min(left)
        } else {
            left - (FADE_SECS - END_MARGIN)
        }
    });
    (
        state,
        Step {
            fade: fade_over(left, FADE_SECS - END_MARGIN),
            pause: false,
            look_in,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(entry: u64, remaining: Option<f64>) -> Option<SongClock> {
        Some(SongClock {
            entry,
            remaining,
            playing: true,
            wanted: true,
        })
    }

    fn start(choice: SleepChoice, now: f64, song: Option<SongClock>) -> (SleepState, Step) {
        reduce(&SleepState::Off, SleepEvent::Choose(choice), now, song)
    }

    fn look(state: &SleepState, now: f64, song: Option<SongClock>) -> (SleepState, Step) {
        reduce(state, SleepEvent::Look, now, song)
    }

    #[test]
    fn off_does_nothing_and_asks_for_nothing() {
        let (state, step) = look(&SleepState::Off, 5.0, playing(1, Some(100.0)));
        assert_eq!(state, SleepState::Off);
        assert_eq!(step, Step::IDLE);
        let (state, _) = start(SleepChoice::Minutes { minutes: 0 }, 0.0, None);
        assert_eq!(state, SleepState::Off);
    }

    #[test]
    fn a_countdown_waits_until_the_fade_then_ticks_and_pauses_at_the_end() {
        let (state, step) = start(SleepChoice::Minutes { minutes: 5 }, 100.0, playing(1, None));
        assert_eq!(
            state,
            SleepState::Countdown {
                minutes: 5,
                ends_at: 400.0
            }
        );
        // 300 s left: untouched, the next look is when the fade starts.
        assert_eq!(
            (step.fade, step.pause, step.look_in),
            (1.0, false, Some(290.0))
        );

        let (state, step) = look(&state, 390.0, playing(1, None));
        assert_eq!((step.fade, step.look_in), (1.0, Some(0.25)));
        // The fade is linear: 5 s left is half.
        let (state, step) = look(&state, 395.0, playing(1, None));
        assert!((step.fade - 0.5).abs() < 1e-6, "{}", step.fade);
        assert_eq!(step.look_in, Some(0.25));
        // The last tick does not overshoot the end.
        let (state, step) = look(&state, 399.9, playing(1, None));
        assert!(step.fade < 0.02);
        assert!((step.look_in.expect("look") - 0.1).abs() < 1e-9);

        let (state, step) = look(&state, 400.0, playing(1, None));
        assert_eq!(state, SleepState::Off);
        assert!(step.pause);
        assert_eq!(step.look_in, None);
    }

    #[test]
    fn a_countdown_that_ends_in_a_pause_has_nothing_to_pause() {
        let (state, _) = start(SleepChoice::Minutes { minutes: 5 }, 0.0, None);
        let paused = Some(SongClock {
            entry: 1,
            remaining: None,
            playing: false,
            wanted: false,
        });
        let (state, step) = look(&state, 301.0, paused);
        assert_eq!(state, SleepState::Off);
        assert!(!step.pause);
        assert_eq!(
            step.fade, 1.0,
            "the sound is back at full volume for the next play"
        );
    }

    #[test]
    fn choosing_off_in_the_middle_of_a_fade_brings_the_sound_back() {
        let (state, _) = start(SleepChoice::Minutes { minutes: 5 }, 0.0, playing(1, None));
        let (state, step) = look(&state, 296.0, playing(1, None));
        assert!(step.fade < 0.5);
        let (state, step) = reduce(
            &state,
            SleepEvent::Choose(SleepChoice::Off),
            296.0,
            playing(1, None),
        );
        assert_eq!(state, SleepState::Off);
        assert_eq!((step.fade, step.pause, step.look_in), (1.0, false, None));
    }

    #[test]
    fn a_new_choice_replaces_the_running_timer() {
        let (state, _) = start(SleepChoice::Minutes { minutes: 5 }, 0.0, None);
        let (state, _) = reduce(
            &state,
            SleepEvent::Choose(SleepChoice::Minutes { minutes: 60 }),
            10.0,
            None,
        );
        assert_eq!(
            state,
            SleepState::Countdown {
                minutes: 60,
                ends_at: 3610.0
            }
        );
        assert_eq!(state.choice(), SleepChoice::Minutes { minutes: 60 });
    }

    #[test]
    fn end_of_song_fades_over_the_last_ten_seconds_and_pauses_before_the_song_ends() {
        let (state, step) = start(SleepChoice::EndOfSong, 0.0, playing(7, Some(100.0)));
        assert_eq!(state, SleepState::SongEnd { entry: Some(7) });
        assert_eq!(step.fade, 1.0);
        // The look is when the fade starts: 10 s before the end.
        assert!(
            (step.look_in.expect("look") - 90.0).abs() < 1e-9,
            "{:?}",
            step.look_in
        );

        let (state, step) = look(&state, 0.0, playing(7, Some(10.0)));
        assert_eq!(
            step.fade, 1.0,
            "ten seconds left: the fade is about to start"
        );
        let (state, step) = look(&state, 0.0, playing(7, Some(5.0)));
        assert!((step.fade - 4.7 / 9.7).abs() < 1e-5);
        assert!(!step.pause);
        let (state, step) = look(&state, 0.0, playing(7, Some(0.2)));
        assert_eq!(state, SleepState::Off);
        assert!(step.pause);
    }

    #[test]
    fn end_of_song_holds_its_fade_in_a_pause_and_asks_for_no_look() {
        let (state, _) = start(SleepChoice::EndOfSong, 0.0, playing(7, Some(100.0)));
        let paused = Some(SongClock {
            entry: 7,
            remaining: Some(4.0),
            playing: false,
            wanted: false,
        });
        let (state, step) = look(&state, 0.0, paused);
        assert!(step.fade < 0.5 && step.fade > 0.0);
        assert_eq!((step.pause, step.look_in), (false, None));
        assert_eq!(state, SleepState::SongEnd { entry: Some(7) });
    }

    #[test]
    fn end_of_song_follows_a_skip_to_another_song_that_has_a_length() {
        let (state, _) = start(SleepChoice::EndOfSong, 0.0, playing(7, Some(100.0)));
        let (state, step) = look(&state, 0.0, playing(8, Some(200.0)));
        assert_eq!(state, SleepState::SongEnd { entry: Some(8) });
        assert!(!step.pause);
    }

    #[test]
    fn end_of_song_without_a_length_ends_when_another_song_takes_over() {
        let (state, _) = start(SleepChoice::EndOfSong, 0.0, playing(7, None));
        let (state, step) = look(&state, 0.0, playing(7, None));
        assert_eq!(
            (state, step.pause),
            (SleepState::SongEnd { entry: Some(7) }, false)
        );
        let (state, step) = look(&state, 0.0, playing(8, None));
        assert_eq!(state, SleepState::Off);
        assert!(step.pause);
    }

    #[test]
    fn end_of_song_with_nothing_queued_waits_for_a_song() {
        let (state, step) = start(SleepChoice::EndOfSong, 0.0, None);
        assert_eq!(state, SleepState::SongEnd { entry: None });
        assert_eq!(step, Step::IDLE);
        let (state, _) = look(&state, 0.0, playing(3, Some(50.0)));
        assert_eq!(state, SleepState::SongEnd { entry: Some(3) });
    }

    #[test]
    fn the_menu_lists_the_seven_choices_in_german_and_marks_the_running_one() {
        let tr = Translator::new(swiftly_l10n::Locale::parse("de"));
        let menu = sleep_menu(&tr, SleepChoice::Minutes { minutes: 30 });
        let labels: Vec<&str> = menu.options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Aus",
                "5 Minuten",
                "15 Minuten",
                "30 Minuten",
                "45 Minuten",
                "60 Minuten",
                "Ende des Songs"
            ]
        );
        assert_eq!(menu.title, "Einschlaf-Timer");
        let selected: Vec<bool> = menu.options.iter().map(|o| o.selected).collect();
        assert_eq!(selected, [false, false, false, true, false, false, false]);
        let en = sleep_menu(
            &Translator::new(swiftly_l10n::Locale::parse("en")),
            SleepChoice::Off,
        );
        assert_eq!(en.options[6].label, "End of song");
    }
}
