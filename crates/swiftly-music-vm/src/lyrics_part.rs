//! **The lyrics of the running song** as a part of the player: one state enum, the lines with
//! their start times, and the index of the line that is sung now.
//!
//! The part only changes when something a screen draws changes (the state, the lines, the
//! current index), never per frame: the player re-reads the position on every input and arms its
//! timer for the start of the next line, so the index moves exactly when a line begins.

use std::collections::VecDeque;
use std::sync::Arc;

use swiftly_music::lyrics::{DEFAULT_LEAD_SECS, Lyrics};
pub use swiftly_music::lyrics_lookup::LyricsOrigin;
use swiftly_music::lyrics_lookup::Outcome;

/// How many songs' lyrics are kept (a song that was fetched, or found to have none).
const CACHE_SONGS: usize = 24;

/// What the lyrics view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricsState {
    /// The setting `playback.lyrics` is off: nothing is fetched, nothing shown.
    Disabled,
    /// Nothing plays, or the server has no lyrics for the song.
    Missing,
    /// The lyrics are being fetched.
    Loading,
    /// Lines with start times: `current` follows the playback position and a tap on a line
    /// seeks to it.
    Synced,
    /// Text without times: `current` is always `None`, `start_ms` of every line is 0.
    Plain,
    /// The fetch failed (offline, server error): offer a retry.
    Failed,
}

/// One line of lyrics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsLine {
    /// The text; empty for a pause between two verses.
    pub text: String,
    /// Milliseconds from the start of the song, offset already applied; 0 in a plain text.
    pub start_ms: u64,
}

/// The lyrics of the running song.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsPart {
    /// Moves when anything but `current` changes. While a song is sung only `current` moves.
    pub text: u64,
    /// The song the lyrics belong to; `None` when nothing plays.
    pub track_id: Option<String>,
    /// What to show.
    pub state: LyricsState,
    /// The lines (empty unless `Synced` or `Plain`).
    pub lines: Arc<Vec<LyricsLine>>,
    /// The line that is sung now (`Synced` only; `None` before the first line).
    pub current: Option<usize>,
    /// Who delivered the text (`Synced` and `Plain` only), for "Text von LrcLib".
    pub source: Option<LyricsOrigin>,
}

/// How much earlier the highlight moves on, in milliseconds (the same as [`DEFAULT_LEAD_SECS`]).
const LEAD_MS: u64 = (DEFAULT_LEAD_SECS * 1000.0) as u64;

impl LyricsPart {
    /// **The line sung at `position_ms`** (milliseconds into the song): the last line whose start
    /// is reached, with the same short lead as `current`; `None` before the first line and when
    /// the lyrics are not synced. A binary search, cheap enough for every frame of a scrub.
    pub fn line_at(&self, position_ms: u64) -> Option<usize> {
        if self.state != LyricsState::Synced {
            return None;
        }
        line_at_ms(&self.lines, position_ms)
    }

    /// Nothing to show.
    /// Everything but the current line (and the counter itself) is the same.
    pub(crate) fn has_text_of(&self, other: &Self) -> bool {
        self.track_id == other.track_id
            && self.state == other.state
            && self.source == other.source
            && self.lines == other.lines
    }

    pub(crate) fn idle() -> Self {
        Self {
            text: 0,
            track_id: None,
            state: LyricsState::Missing,
            lines: Arc::new(Vec::new()),
            current: None,
            source: None,
        }
    }
}

/// The last of the (time-ordered) `lines` that has started at `position_ms` plus the lead.
pub fn line_at_ms(lines: &[LyricsLine], position_ms: u64) -> Option<usize> {
    let at = position_ms.saturating_add(LEAD_MS);
    lines.partition_point(|l| l.start_ms <= at).checked_sub(1)
}

/// Lyrics that were fetched, with the lines the screen draws.
#[derive(Debug)]
pub(crate) struct Loaded {
    lyrics: Lyrics,
    lines: Arc<Vec<LyricsLine>>,
    origin: LyricsOrigin,
}

impl Loaded {
    pub(crate) fn new(lyrics: Lyrics, origin: LyricsOrigin) -> Self {
        let lines = lyrics
            .lines()
            .iter()
            .map(|l| LyricsLine {
                text: l.text.clone(),
                start_ms: l
                    .time_secs
                    .map_or(0, |t| (t.max(0.0) * 1000.0).round() as u64),
            })
            .collect();
        Self {
            lyrics,
            lines: Arc::new(lines),
            origin,
        }
    }
}

#[derive(Debug, Clone)]
enum Load {
    /// No song, or the setting is off.
    Idle,
    Loading,
    Ready(Arc<Loaded>),
    Missing,
    Failed,
}

/// What the player has to do after the song or the setting changed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    Nothing,
    /// Fetch the lyrics of this track.
    Fetch(String),
}

/// The state machine of the lyrics: which song, what was loaded, the cache.
#[derive(Debug)]
pub(crate) struct LyricsLive {
    /// The song and the setting the state is for.
    key: Option<(Option<String>, bool)>,
    load: Load,
    /// The running song is known to have none and is asked again behind that answer.
    asking: bool,
    cache: VecDeque<(String, Option<Arc<Loaded>>)>,
    /// The next song whose lyrics are being fetched ahead of time.
    prefetching: Option<String>,
    /// Songs a prefetch was started for (successful or not): none is started twice, so a failed
    /// one does not repeat at every refresh. Forgotten when the online setting changes.
    prefetch_tried: VecDeque<String>,
}

impl LyricsLive {
    pub(crate) fn new() -> Self {
        Self {
            key: None,
            load: Load::Idle,
            asking: false,
            cache: VecDeque::new(),
            prefetching: None,
            prefetch_tried: VecDeque::new(),
        }
    }

    /// Forgets everything (another account: the same ids mean other songs).
    pub(crate) fn reset(&mut self) {
        self.key = None;
        self.load = Load::Idle;
        self.asking = false;
        self.cache.clear();
        self.prefetching = None;
        self.prefetch_tried.clear();
    }

    /// **The song after this one, to fetch ahead of time**, once per song: its lyrics are then
    /// there when it starts. Only while the running song is settled (its own fetch is never
    /// slowed down), the setting is on and the song is not known yet.
    pub(crate) fn prefetch_wanted(&mut self, next: Option<&str>, enabled: bool) -> Option<String> {
        let id = next?;
        let current = self.key.as_ref().and_then(|(t, _)| t.as_deref());
        if !enabled
            || self.asking
            || matches!(self.load, Load::Loading | Load::Idle)
            || self.prefetching.is_some()
            || current == Some(id)
            || self.cache.iter().any(|(c, _)| c == id)
            || self.prefetch_tried.iter().any(|t| t == id)
        {
            return None;
        }
        self.prefetching = Some(id.to_owned());
        self.prefetch_tried.push_back(id.to_owned());
        while self.prefetch_tried.len() > CACHE_SONGS {
            self.prefetch_tried.pop_front();
        }
        Some(id.to_owned())
    }

    /// The answer of a prefetch. A settled answer joins the in-session list (a failure is dropped:
    /// the song is asked again when it plays). `true` when the running song was the one asked for
    /// and its state changed.
    pub(crate) fn prefetched(&mut self, track: &str, answer: Result<Outcome, ()>) -> bool {
        if self.prefetching.as_deref() == Some(track) {
            self.prefetching = None;
        }
        let current = self.key.as_ref().and_then(|(t, _)| t.as_deref()) == Some(track);
        if current {
            // The song started meanwhile: the answer is its answer.
            return self.finish(track, answer);
        }
        let Ok(outcome) = answer else {
            return false;
        };
        let loaded = outcome
            .found
            .filter(|f| !f.lyrics.is_empty())
            .map(|f| Arc::new(Loaded::new(f.lyrics, f.origin)));
        if outcome.settled || loaded.is_some() {
            self.cache.retain(|(c, _)| c != track);
            self.cache.push_back((track.to_owned(), loaded));
            while self.cache.len() > CACHE_SONGS {
                self.cache.pop_front();
            }
        }
        false
    }

    /// Follows the running song and the setting. Returns what to fetch, once per song. A song that
    /// had no lyrics shows that at once and is asked again behind it: how long a "none" counts is
    /// the lookup's to decide (`NONE_TTL_SECS`), not this list's.
    pub(crate) fn follow(&mut self, track: Option<&str>, enabled: bool) -> Wanted {
        let key = (track.map(str::to_owned), enabled);
        if self.key.as_ref() == Some(&key) {
            return Wanted::Nothing;
        }
        self.key = Some(key);
        self.asking = false;
        let (Some(id), true) = (track, enabled) else {
            self.load = Load::Idle;
            return Wanted::Nothing;
        };
        match self.cache.iter().find(|(c, _)| c == id) {
            Some((_, Some(loaded))) => self.load = Load::Ready(Arc::clone(loaded)),
            Some((_, None)) => {
                self.load = Load::Missing;
                self.asking = true;
                return Wanted::Fetch(id.to_owned());
            }
            None => {
                self.load = Load::Loading;
                return Wanted::Fetch(id.to_owned());
            }
        }
        Wanted::Nothing
    }

    /// The LrcLib setting changed: what was settled before is asked again. A song without lyrics
    /// may have some now, and lyrics that came from LrcLib are gone when it is off.
    pub(crate) fn online_changed(&mut self) {
        self.cache
            .retain(|(_, l)| l.as_ref().is_some_and(|l| l.origin == LyricsOrigin::Server));
        self.prefetch_tried.clear();
        let again = match &self.load {
            Load::Missing => true,
            Load::Ready(l) => l.origin == LyricsOrigin::LrcLib,
            _ => false,
        };
        if again {
            self.key = None;
        }
    }

    /// The answer of a fetch; ignored when the song moved on. `true` when it changed the state.
    ///
    /// An answer that is not `settled` (LrcLib could not be asked) shows "none" for now but is
    /// not kept, so the next visit of the song asks again.
    pub(crate) fn finish(&mut self, track: &str, answer: Result<Outcome, ()>) -> bool {
        let current = self.key.as_ref().and_then(|(t, _)| t.as_deref()) == Some(track);
        let again = std::mem::take(&mut self.asking);
        if !current || !(again || matches!(self.load, Load::Loading)) {
            self.asking = again;
            return false;
        }
        match answer {
            Ok(outcome) => {
                let loaded = outcome
                    .found
                    .filter(|f| !f.lyrics.is_empty())
                    .map(|f| Arc::new(Loaded::new(f.lyrics, f.origin)));
                self.load = match &loaded {
                    Some(l) => Load::Ready(Arc::clone(l)),
                    None => Load::Missing,
                };
                self.cache.retain(|(c, _)| c != track);
                if outcome.settled || loaded.is_some() {
                    self.cache.push_back((track.to_owned(), loaded));
                }
                while self.cache.len() > CACHE_SONGS {
                    self.cache.pop_front();
                }
            }
            // The server's earlier "none" stands: nobody waits for this second look.
            Err(()) if again => return false,
            Err(()) => self.load = Load::Failed,
        }
        !(again && matches!(self.load, Load::Missing))
    }

    /// "Erneut versuchen", and the lyrics were opened: the track to fetch again when the last
    /// fetch failed or found none. The "none" stays on the screen meanwhile.
    pub(crate) fn retry(&mut self) -> Option<String> {
        let id = self.key.as_ref().and_then(|(t, _)| t.clone())?;
        match self.load {
            Load::Failed => self.load = Load::Loading,
            Load::Missing if !self.asking => self.asking = true,
            _ => return None,
        }
        Some(id)
    }

    /// Where a tap on line `index` seeks to (seconds).
    pub(crate) fn seek_target(&self, index: usize) -> Option<f64> {
        match &self.load {
            Load::Ready(l) => l.lyrics.seek_target(index),
            _ => None,
        }
    }

    /// The part at `position` (seconds into the song).
    pub(crate) fn part(&self, position: f64) -> LyricsPart {
        let track_id = self.key.as_ref().and_then(|(t, _)| t.clone());
        let enabled = self.key.as_ref().is_none_or(|(_, e)| *e);
        let empty = || Arc::new(Vec::new());
        let (state, lines, current, source) = match (&self.load, enabled) {
            (_, false) => (LyricsState::Disabled, empty(), None, None),
            (Load::Idle | Load::Missing, true) => (LyricsState::Missing, empty(), None, None),
            (Load::Loading, true) => (LyricsState::Loading, empty(), None, None),
            (Load::Failed, true) => (LyricsState::Failed, empty(), None, None),
            (Load::Ready(l), true) => {
                if l.lyrics.is_synced() {
                    let ms = (position.max(0.0) * 1000.0).round() as u64;
                    let current = line_at_ms(&l.lines, ms);
                    (
                        LyricsState::Synced,
                        Arc::clone(&l.lines),
                        current,
                        Some(l.origin),
                    )
                } else {
                    (
                        LyricsState::Plain,
                        Arc::clone(&l.lines),
                        None,
                        Some(l.origin),
                    )
                }
            }
        };
        LyricsPart {
            text: 0,
            track_id,
            state,
            lines,
            current,
            source,
        }
    }

    /// Seconds of song until the next line becomes the current one; `None` when the lyrics are
    /// not synced or the last line is reached.
    pub(crate) fn next_change_in(&self, position: f64) -> Option<f64> {
        let Load::Ready(l) = &self.load else {
            return None;
        };
        if !l.lyrics.is_synced() {
            return None;
        }
        let at = position + DEFAULT_LEAD_SECS;
        l.lyrics
            .lines()
            .iter()
            .filter_map(|line| line.time_secs)
            .find(|t| *t > at)
            .map(|t| t - at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftly_music::lyrics::LyricLine;
    use swiftly_music::lyrics_lookup::FoundLyrics;

    fn found(lyrics: Lyrics) -> Result<Outcome, ()> {
        Ok(Outcome {
            found: Some(FoundLyrics {
                lyrics,
                origin: LyricsOrigin::Server,
            }),
            settled: true,
        })
    }

    fn none() -> Result<Outcome, ()> {
        Ok(Outcome {
            found: None,
            settled: true,
        })
    }

    fn synced() -> Lyrics {
        Lyrics::parse_lrc("[00:01.00]one\n[00:05.00]two\n[00:09.00]three")
    }

    fn live_with(track: &str, lyrics: Lyrics) -> LyricsLive {
        let mut l = LyricsLive::new();
        assert_eq!(l.follow(Some(track), true), Wanted::Fetch(track.into()));
        assert!(l.finish(track, found(lyrics)));
        l
    }

    #[test]
    fn the_next_song_is_fetched_ahead_once_and_starts_from_the_list() {
        let mut l = LyricsLive::new();
        // Nothing runs yet, or the running song is still loading: nothing ahead of time.
        assert_eq!(l.prefetch_wanted(Some("b"), true), None);
        assert_eq!(l.follow(Some("a"), true), Wanted::Fetch("a".into()));
        assert_eq!(l.prefetch_wanted(Some("b"), true), None);
        assert!(l.finish("a", found(synced())));
        // Settled: the next song is asked for once, not again while it runs or after it failed.
        assert_eq!(l.prefetch_wanted(Some("b"), false), None);
        assert_eq!(l.prefetch_wanted(None, true), None);
        assert_eq!(
            l.prefetch_wanted(Some("a"), true),
            None,
            "not the running song"
        );
        assert_eq!(l.prefetch_wanted(Some("b"), true), Some("b".to_owned()));
        assert_eq!(l.prefetch_wanted(Some("c"), true), None, "one at a time");
        assert!(!l.prefetched("b", found(synced())));
        assert_eq!(l.prefetch_wanted(Some("b"), true), None, "known now");
        // "b" starts: from the list, no fetch, the text is there at once.
        assert_eq!(l.follow(Some("b"), true), Wanted::Nothing);
        assert_eq!(l.part(0.0).state, LyricsState::Synced);
        // A failed prefetch is not repeated at every refresh, and it is asked again when it plays.
        assert_eq!(l.prefetch_wanted(Some("c"), true), Some("c".to_owned()));
        assert!(!l.prefetched("c", Err(())));
        assert_eq!(l.prefetch_wanted(Some("c"), true), None);
        assert_eq!(l.follow(Some("c"), true), Wanted::Fetch("c".into()));
    }

    #[test]
    fn a_prefetch_that_answers_after_the_song_started_is_its_answer() {
        let mut l = LyricsLive::new();
        l.follow(Some("a"), true);
        assert!(l.finish("a", none()));
        assert_eq!(l.prefetch_wanted(Some("b"), true), Some("b".to_owned()));
        assert_eq!(l.follow(Some("b"), true), Wanted::Fetch("b".into()));
        assert!(l.prefetched("b", found(synced())));
        assert_eq!(l.part(0.0).state, LyricsState::Synced);
    }

    #[test]
    fn an_unsettled_prefetch_is_not_kept_and_the_online_switch_asks_again() {
        let mut l = LyricsLive::new();
        l.follow(Some("a"), true);
        assert!(l.finish("a", none()));
        assert_eq!(l.prefetch_wanted(Some("b"), true), Some("b".to_owned()));
        let unsettled = Ok(Outcome {
            found: None,
            settled: false,
        });
        assert!(!l.prefetched("b", unsettled));
        assert_eq!(l.follow(Some("b"), true), Wanted::Fetch("b".into()));
        // LrcLib switched on or off: what was tried ahead may be tried again.
        assert!(l.finish("b", none()));
        assert_eq!(l.prefetch_wanted(Some("c"), true), Some("c".to_owned()));
        assert!(!l.prefetched("c", Err(())));
        l.online_changed();
        assert_eq!(l.prefetch_wanted(Some("c"), true), Some("c".to_owned()));
    }

    #[test]
    fn fetches_once_per_song_and_caches() {
        let mut l = LyricsLive::new();
        assert_eq!(l.follow(Some("a"), true), Wanted::Fetch("a".into()));
        assert_eq!(l.part(0.0).state, LyricsState::Loading);
        assert_eq!(l.follow(Some("a"), true), Wanted::Nothing);
        assert!(l.finish("a", found(synced())));
        assert_eq!(l.follow(Some("b"), true), Wanted::Fetch("b".into()));
        assert!(l.finish("b", none()));
        assert_eq!(l.part(0.0).state, LyricsState::Missing);
        // Back to "a": from the cache, no fetch.
        assert_eq!(l.follow(Some("a"), true), Wanted::Nothing);
        assert_eq!(l.part(0.0).state, LyricsState::Synced);
        // "b" had no lyrics: that shows at once, and the lookup is asked behind it.
        assert_eq!(l.follow(Some("b"), true), Wanted::Fetch("b".into()));
        assert_eq!(l.part(0.0).state, LyricsState::Missing);
        assert_eq!(l.follow(Some("b"), true), Wanted::Nothing);
        assert!(!l.finish("b", none()), "nothing changed");
        assert_eq!(l.part(0.0).state, LyricsState::Missing);
    }

    #[test]
    fn a_none_is_asked_again_when_the_lyrics_are_opened() {
        let mut l = LyricsLive::new();
        assert_eq!(l.retry(), None, "no song");
        l.follow(Some("a"), true);
        assert!(l.finish("a", none()));
        assert_eq!(l.retry(), Some("a".to_owned()));
        assert_eq!(l.part(0.0).state, LyricsState::Missing, "no flicker");
        assert_eq!(l.retry(), None, "one at a time");
        // The network is gone: the server's earlier word stands, and the next opening asks again.
        assert!(!l.finish("a", Err(())));
        assert_eq!(l.part(0.0).state, LyricsState::Missing);
        assert_eq!(l.retry(), Some("a".to_owned()));
        // A late answer for another song does not end it.
        assert!(!l.finish("x", none()));
        assert!(l.finish("a", found(synced())));
        assert_eq!(l.part(0.0).state, LyricsState::Synced);
        assert_eq!(l.retry(), None, "there is a text");
    }

    #[test]
    fn a_none_that_got_a_text_shows_it_when_the_song_returns() {
        let mut l = LyricsLive::new();
        l.follow(Some("a"), true);
        assert!(l.finish("a", none()));
        l.follow(Some("b"), true);
        assert!(l.finish("b", none()));
        assert_eq!(l.follow(Some("a"), true), Wanted::Fetch("a".into()));
        assert!(l.finish("a", found(synced())));
        assert_eq!(l.part(0.0).state, LyricsState::Synced);
        l.follow(Some("b"), true);
        assert_eq!(l.follow(Some("a"), true), Wanted::Nothing, "kept now");
    }

    #[test]
    fn an_answer_for_an_old_song_is_ignored() {
        let mut l = LyricsLive::new();
        l.follow(Some("a"), true);
        l.follow(Some("b"), true);
        assert!(!l.finish("a", found(synced())));
        assert_eq!(l.part(0.0).state, LyricsState::Loading);
        assert_eq!(l.part(0.0).track_id.as_deref(), Some("b"));
    }

    #[test]
    fn the_current_line_follows_the_position_and_moves_only_at_line_starts() {
        let l = live_with("a", synced());
        assert_eq!(l.part(0.0).current, None);
        assert_eq!(l.part(1.0).current, Some(0));
        assert_eq!(l.part(4.7).current, Some(0));
        // The lead of 0.2 s: 4.8 + 0.2 reaches 5.0.
        assert_eq!(l.part(4.8).current, Some(1));
        assert_eq!(l.part(100.0).current, Some(2));
        // Equal parts while the index stays: no churn.
        assert_eq!(l.part(5.1), l.part(8.0));
        assert_ne!(l.part(8.0), l.part(8.9));
    }

    #[test]
    fn next_change_in_names_the_start_of_the_next_line() {
        let l = live_with("a", synced());
        assert!((l.next_change_in(0.0).unwrap() - 0.8).abs() < 1e-9);
        assert!((l.next_change_in(1.0).unwrap() - 3.8).abs() < 1e-9);
        assert_eq!(l.next_change_in(8.9), None);
        let plain = live_with("p", Lyrics::parse_lrc("just\ntext"));
        assert_eq!(plain.next_change_in(0.0), None);
    }

    #[test]
    fn plain_text_has_no_current_line_and_no_times() {
        let l = live_with("p", Lyrics::parse_lrc("la\n\nla la"));
        let p = l.part(30.0);
        assert_eq!(p.state, LyricsState::Plain);
        assert_eq!(p.current, None);
        assert_eq!(p.lines.len(), 3);
        assert!(p.lines.iter().all(|x| x.start_ms == 0));
        assert_eq!(l.seek_target(0), None);
    }

    #[test]
    fn start_times_are_milliseconds_with_the_offset() {
        let l = live_with(
            "a",
            Lyrics::parse_lrc("[offset:+500]\n[00:02.50]x\n[00:04.00]y"),
        );
        let starts: Vec<u64> = l.part(0.0).lines.iter().map(|x| x.start_ms).collect();
        assert_eq!(starts, [2000, 3500]);
        assert_eq!(l.seek_target(1), Some(3.5));
    }

    #[test]
    fn disabled_fetches_nothing_and_switching_on_fetches() {
        let mut l = LyricsLive::new();
        assert_eq!(l.follow(Some("a"), false), Wanted::Nothing);
        assert_eq!(l.part(0.0).state, LyricsState::Disabled);
        assert_eq!(l.follow(Some("a"), true), Wanted::Fetch("a".into()));
        assert!(l.finish("a", found(synced())));
        assert_eq!(l.follow(Some("a"), false), Wanted::Nothing);
        assert_eq!(l.part(5.0).state, LyricsState::Disabled);
        assert!(l.part(5.0).lines.is_empty());
        // On again: from the cache.
        assert_eq!(l.follow(Some("a"), true), Wanted::Nothing);
        assert_eq!(l.part(5.0).state, LyricsState::Synced);
    }

    #[test]
    fn a_failure_is_not_cached_and_retry_fetches_again() {
        let mut l = LyricsLive::new();
        l.follow(Some("a"), true);
        assert!(l.finish("a", Err(())));
        assert_eq!(l.part(0.0).state, LyricsState::Failed);
        assert_eq!(l.retry(), Some("a".to_owned()));
        assert_eq!(l.part(0.0).state, LyricsState::Loading);
        assert_eq!(l.retry(), None);
        assert!(l.finish("a", found(synced())));
        assert_eq!(l.part(0.0).state, LyricsState::Synced);
    }

    #[test]
    fn nothing_playing_is_missing_and_empty_lyrics_count_as_none() {
        let mut l = LyricsLive::new();
        assert_eq!(l.follow(None, true), Wanted::Nothing);
        assert_eq!(l.part(0.0).state, LyricsState::Missing);
        l.follow(Some("a"), true);
        let only_pauses = Lyrics::new(vec![LyricLine::new(None, "  ")]);
        assert!(l.finish("a", found(only_pauses)));
        assert_eq!(l.part(0.0).state, LyricsState::Missing);
    }

    #[test]
    fn the_cache_is_bounded() {
        let mut l = LyricsLive::new();
        for i in 0..(CACHE_SONGS + 5) {
            let id = format!("t{i}");
            assert!(matches!(l.follow(Some(&id), true), Wanted::Fetch(_)));
            l.finish(&id, none());
        }
        assert_eq!(l.cache.len(), CACHE_SONGS);
        assert!(matches!(l.follow(Some("t0"), true), Wanted::Fetch(_)));
    }

    #[test]
    fn line_at_is_a_binary_search_over_the_start_times_with_the_lead() {
        let l = live_with("a", synced());
        let part = l.part(0.0);
        assert_eq!(part.line_at(0), None);
        assert_eq!(part.line_at(799), None);
        // The lead of 200 ms: 800 + 200 reaches the first start at 1000.
        assert_eq!(part.line_at(800), Some(0));
        assert_eq!(part.line_at(4_799), Some(0));
        assert_eq!(part.line_at(4_800), Some(1));
        assert_eq!(part.line_at(u64::MAX), Some(2));
        // It agrees with `current` of the part at the same position.
        assert_eq!(l.part(4.8).current, l.part(0.0).line_at(4_800));
    }

    #[test]
    fn line_at_is_none_unless_synced() {
        let plain = live_with("p", Lyrics::parse_lrc("la\nla la"));
        assert_eq!(plain.part(0.0).line_at(10_000), None);
        assert_eq!(LyricsPart::idle().line_at(10_000), None);
    }

    #[test]
    fn the_part_names_who_delivered_the_text() {
        let mut l = LyricsLive::new();
        l.follow(Some("a"), true);
        assert_eq!(l.part(0.0).source, None);
        let from_net = Outcome {
            found: Some(FoundLyrics {
                lyrics: synced(),
                origin: LyricsOrigin::LrcLib,
            }),
            settled: true,
        };
        assert!(l.finish("a", Ok(from_net)));
        assert_eq!(l.part(0.0).source, Some(LyricsOrigin::LrcLib));
    }

    #[test]
    fn an_unsettled_none_shows_nothing_but_is_asked_again_next_time() {
        let mut l = LyricsLive::new();
        l.follow(Some("a"), true);
        let offline = Outcome {
            found: None,
            settled: false,
        };
        assert!(l.finish("a", Ok(offline)));
        assert_eq!(l.part(0.0).state, LyricsState::Missing);
        l.follow(Some("b"), true);
        assert_eq!(l.follow(Some("a"), true), Wanted::Fetch("a".into()));
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            // The binary search is the last line that has started, found the slow way.
            #[test]
            fn line_at_matches_a_linear_scan(
                mut starts in proptest::collection::vec(0u64..600_000, 0..40),
                at in 0u64..700_000,
            ) {
                starts.sort_unstable();
                let lines: Vec<LyricsLine> = starts
                    .iter()
                    .map(|s| LyricsLine { text: "x".into(), start_ms: *s })
                    .collect();
                let slow = lines.iter().rposition(|l| l.start_ms <= at + LEAD_MS);
                prop_assert_eq!(line_at_ms(&lines, at), slow);
                // Time only moves the highlight forward.
                let later = line_at_ms(&lines, at + 1_000);
                prop_assert!(later >= line_at_ms(&lines, at));
            }
        }
    }

    /// A real answer of `GET Audio/{id}/Lyrics` (Engine staging, Jellyfin format, recorded 06.12.), read the way
    /// the Jellyfin source reads it, ends as `LyricsState::Synced` with the lines lit from their start times:
    /// never `Plain`, never `Missing` (06.12.: no test demanded "synced" for real server text, so it could vanish unseen).
    #[test]
    fn real_jellyfin_answer_ends_synced() {
        let v: serde_json::Value = serde_json::from_str(include_str!(
            "../../swiftly-jellyfin/tests/fixtures/music_lyrics_synced.json"
        ))
        .expect("fixture");
        let text = swiftly_jellyfin::Lyrics::from_json(&v);
        assert!(!text.is_empty() && text.is_synced());
        let lyrics = Lyrics::new(
            text.lines
                .iter()
                .map(|l| LyricLine::new(l.start_seconds(), l.text.clone()))
                .collect(),
        );
        let mut l = LyricsLive::new();
        assert_eq!(l.follow(Some("t"), true), Wanted::Fetch("t".into()));
        assert_eq!(l.part(0.0).state, LyricsState::Loading);
        assert!(l.finish("t", found(lyrics)));
        let part = l.part(0.0);
        assert_eq!(part.state, LyricsState::Synced);
        assert_eq!(part.lines.len(), 12);
        assert_eq!(part.current, None, "before the first line (10.87 s)");
        assert_eq!(l.part(12.0).current, Some(0));
        assert_eq!(
            l.part(15.5).current,
            Some(1),
            "second line starts at 14.31 s"
        );
        assert_eq!(
            l.seek_target(1).map(|s| (s * 100.0).round() / 100.0),
            Some(14.31)
        );
    }
}
