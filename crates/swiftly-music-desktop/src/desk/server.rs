//! The server's return. A server that comes back tells nobody, so while something on the window waits for one the desk asks it
//! now and then, and with its first answer everything that waits asks again: the page, the sidebar's list, the pictures.

use std::sync::{Arc, PoisonError};

use swiftly_music::connection::ConnectionCheck;
use swiftly_music_vm as vm;

use super::{Desk, Main, Phase};
use crate::view::PageIntent;
use crate::view::page::PageShown;
use crate::wire::Answer;

/// Short at first, then twice a minute.
const PAUSES_MS: [f64; 5] = [3_000.0, 6_000.0, 12_000.0, 24_000.0, 30_000.0];

/// The pause before the ask number `turn`.
fn pause(turn: usize) -> f64 {
    PAUSES_MS[turn.min(PAUSES_MS.len() - 1)]
}

/// Where something of the window stands towards its server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// It stands on what the server said.
    There,
    /// It loads, or never asks.
    Open,
    /// The server did not answer.
    Away,
}

impl Reach {
    fn of(outage: bool, loaded: bool, failed: bool) -> Self {
        if outage || failed {
            Self::Away
        } else if loaded {
            Self::There
        } else {
            Self::Open
        }
    }
}

/// When the server is asked. It asks nothing itself.
#[derive(Default)]
struct Knocks {
    turn: usize,
    due: Option<f64>,
    asking: bool,
}

impl Knocks {
    /// Whether to ask now. The pauses grow until something is loaded: a page that loads in between is no answer yet.
    fn at(&mut self, reach: Reach, now: f64) -> bool {
        if reach != Reach::Away {
            self.due = None;
            if reach == Reach::There {
                self.turn = 0;
            }
            return false;
        }
        if self.asking {
            return false;
        }
        let due = *self.due.get_or_insert_with(|| now + pause(self.turn));
        if now < due {
            return false;
        }
        self.due = None;
        self.turn += 1;
        self.asking = true;
        true
    }
}

/// See the module.
#[derive(Default)]
pub(super) struct Server {
    knocks: Knocks,
    /// The number of the last ask: an answer to an older one is dropped.
    run: u64,
    answer: Answer,
}

impl Server {
    /// When it asks next.
    pub(super) fn next(&self) -> Option<f64> {
        self.knocks.due
    }
}

/// The ring of "Erneut versuchen" is seen this long at least: a server that is off refuses at once.
const TRY_LEAST_MS: f64 = 700.0;

/// "Erneut versuchen" was pressed: from then until the server has answered or given up.
#[derive(Default)]
pub(super) struct Trial {
    since: Option<f64>,
    answer: Answer,
}

impl Trial {
    /// Starts one; what the server says lands in the answer it gives back.
    pub(super) fn begin(&mut self, now: f64) -> Answer {
        self.since = Some(now);
        // The answer to an older one lands where nobody looks.
        self.answer = Answer::default();
        Arc::clone(&self.answer)
    }

    pub(super) fn runs(&self) -> bool {
        self.since.is_some()
    }

    /// Ends it once the server has said something and the ring was seen.
    pub(super) fn follow(&mut self, now: f64) {
        let said = || {
            let answer = self.answer.lock();
            answer.unwrap_or_else(PoisonError::into_inner).is_some()
        };
        if self.since.is_some_and(|t| now >= t + TRY_LEAST_MS) && said() {
            self.since = None;
        }
    }

    /// When it can end without news.
    pub(super) fn next(&self, now: f64) -> Option<f64> {
        self.since.map(|t| t + TRY_LEAST_MS).filter(|t| *t > now)
    }
}

fn library(v: &vm::LibraryView) -> Reach {
    use vm::LibraryScreen as S;
    Reach::of(
        v.outage.is_some(),
        matches!(v.screen, S::Loaded { .. } | S::Empty { .. }),
        matches!(v.screen, S::Offline { .. } | S::Failed { .. }),
    )
}

fn again(v: &vm::LibraryView) -> vm::LibraryIntent {
    match v.screen {
        vm::LibraryScreen::Offline { .. } | vm::LibraryScreen::Failed { .. } => {
            vm::LibraryIntent::Retry
        }
        _ => vm::LibraryIntent::Refresh,
    }
}

/// Where a page stands towards its server, and how it asks again. Start is asked elsewhere.
pub(crate) fn page_reach(page: &PageShown) -> (Reach, Option<PageIntent>) {
    match page {
        PageShown::Album(v) => {
            use vm::AlbumScreen as S;
            let loaded = matches!(v.screen, S::Loaded { .. } | S::Empty { .. });
            let failed = matches!(v.screen, S::Error { .. });
            (
                Reach::of(v.outage.is_some(), loaded, failed),
                Some(PageIntent::Album(vm::AlbumIntent::Retry)),
            )
        }
        PageShown::Tracks(v) => {
            use vm::TrackListScreen as S;
            let loaded = matches!(v.screen, S::Loaded { .. } | S::Empty { .. });
            let failed = matches!(v.screen, S::Error { .. });
            (
                Reach::of(v.outage.is_some(), loaded, failed),
                Some(PageIntent::Tracks(vm::TrackListIntent::Retry)),
            )
        }
        PageShown::Artist(v) => {
            use vm::ArtistScreen as S;
            let loaded = matches!(v.screen, S::Loaded { .. });
            let failed = matches!(v.screen, S::Error { .. });
            (
                Reach::of(v.outage.is_some(), loaded, failed),
                Some(PageIntent::Artist(vm::ArtistIntent::Retry)),
            )
        }
        PageShown::Genre(v) => {
            use vm::GenreScreen as S;
            let loaded = matches!(v.screen, S::Loaded { .. } | S::Empty { .. });
            let failed = matches!(v.screen, S::Error { .. });
            (
                Reach::of(v.outage.is_some(), loaded, failed),
                Some(PageIntent::Genre(vm::GenreIntent::Retry)),
            )
        }
        PageShown::Rail(v) => {
            use vm::RailListScreen as S;
            let loaded = matches!(v.screen, S::Loaded { .. } | S::Empty { .. });
            let failed = matches!(v.screen, S::Offline { .. } | S::Failed { .. });
            (
                Reach::of(false, loaded, failed),
                Some(PageIntent::Rail(vm::RailListIntent::Retry)),
            )
        }
        PageShown::Library(v) => (library(v), Some(PageIntent::Library(again(v)))),
        PageShown::Search(v) => search(v),
        PageShown::Start
        | PageShown::Downloaded(_)
        | PageShown::Outside(..)
        | PageShown::Requests(_) => (Reach::Open, None),
    }
}

/// A search that failed, and the genres before the first letter.
fn search(v: &vm::SearchView) -> (Reach, Option<PageIntent>) {
    use vm::SearchScreen as S;
    let (loaded, failed, ask) = match &v.screen {
        S::Failed { .. } | S::Offline { .. } => (false, true, Some(vm::SearchIntent::Retry)),
        S::Idle { genres, .. } if genres.is_empty() => {
            (false, v.outage.is_some(), Some(vm::SearchIntent::Load))
        }
        S::Idle { .. } | S::Results { .. } | S::NoResults { .. } => (true, false, None),
        S::Searching { .. } => (false, false, None),
    };
    (
        Reach::of(false, loaded, failed),
        ask.map(PageIntent::Search),
    )
}

fn start(m: &Main) -> Reach {
    use vm::StartStatus as S;
    let status = m.session.start.status();
    Reach::of(
        m.session.start.rails().outage.is_some(),
        matches!(*status, S::Content { .. } | S::Empty { .. }),
        matches!(*status, S::Offline { .. } | S::Failed { .. }),
    )
}

impl Desk {
    /// Asks the server while something waits for it, and passes its answer on.
    pub(super) fn follow_server(&mut self, now: f64) {
        let Phase::Main(m) = &mut self.phase else {
            return;
        };
        let page = m.page(&self.wiring);
        let shelf = m.session.shelf.view();
        let (reach, ask) = match page {
            PageShown::Start => (start(m), None),
            _ => page_reach(&page),
        };
        let landed = (m.server.answer.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .take_if(|(run, _)| *run == m.server.run);
        if let Some((_, check)) = landed {
            m.server.knocks.asking = false;
            if matches!(check, ConnectionCheck::Ok { .. }) {
                if reach == Reach::Away {
                    match ask {
                        Some(ask) => m.send(&self.wiring, ask),
                        None => m.session.start.send(vm::StartIntent::Refresh),
                    }
                }
                if library(&shelf) == Reach::Away {
                    m.session.shelf.send(again(&shelf));
                }
                if let Some(hub) = self.kit.hub.borrow().as_ref() {
                    hub.server_back();
                }
                self.grounds.server_back();
                self.dirty = true;
            }
        }
        // The page counts first; the sidebar's list alone is reason enough.
        let waits = if library(&shelf) == Reach::Away {
            Reach::Away
        } else {
            reach
        };
        if m.server.knocks.at(waits, now) {
            m.server.run += 1;
            self.wiring
                .check_connection(m.server.run, &Arc::clone(&m.server.answer));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_asks_soon_and_then_ever_less_often() {
        let mut knocks = Knocks::default();
        let mut now = 0.0;
        for pause in [3_000.0, 6_000.0, 12_000.0, 24_000.0, 30_000.0, 30_000.0] {
            assert!(!knocks.at(Reach::Away, now));
            assert_eq!(knocks.due, Some(now + pause));
            assert!(!knocks.at(Reach::Away, now + pause - 1.0));
            now += pause;
            assert!(knocks.at(Reach::Away, now));
            assert!(!knocks.at(Reach::Away, now + 60_000.0), "one at a time");
            knocks.asking = false;
        }
    }

    #[test]
    fn a_page_that_only_loads_does_not_start_the_pauses_again() {
        let mut knocks = Knocks::default();
        assert!(!knocks.at(Reach::Away, 0.0));
        assert!(knocks.at(Reach::Away, 3_000.0));
        knocks.asking = false;
        assert!(!knocks.at(Reach::Open, 3_100.0));
        assert_eq!(knocks.due, None);
        assert!(!knocks.at(Reach::Away, 3_200.0));
        assert_eq!(knocks.due, Some(9_200.0));
        assert!(!knocks.at(Reach::There, 4_000.0));
        assert!(!knocks.at(Reach::Away, 5_000.0));
        assert_eq!(knocks.due, Some(8_000.0));
    }

    #[test]
    fn a_try_is_seen_and_ends_with_the_answer() {
        let mut trial = Trial::default();
        assert!(!trial.runs());
        let old = trial.begin(0.0);
        let answer = trial.begin(1_000.0);
        let say = |to: &Answer| {
            *to.lock().unwrap_or_else(PoisonError::into_inner) =
                Some((0, ConnectionCheck::Unreachable));
        };
        // The server says nothing: the ring stays.
        say(&old);
        assert_eq!(trial.next(1_000.0), Some(1_700.0));
        trial.follow(5_000.0);
        assert!(trial.runs());
        assert_eq!(trial.next(5_000.0), None);
        // It refuses at once: the ring is seen all the same.
        let quick = trial.begin(6_000.0);
        say(&answer);
        say(&quick);
        trial.follow(6_100.0);
        assert!(trial.runs());
        trial.follow(6_700.0);
        assert!(!trial.runs());
    }

    #[test]
    fn an_old_list_with_the_sentence_waits_too() {
        assert_eq!(Reach::of(true, true, false), Reach::Away);
        assert_eq!(Reach::of(false, false, true), Reach::Away);
        assert_eq!(Reach::of(false, true, false), Reach::There);
        assert_eq!(Reach::of(false, false, false), Reach::Open);
    }
}
