//! Asking for music, as the desk keeps it: what became possible or came in is told to the other pages, the core follows the
//! requests while a page shows them, and the card about music that arrived has its time.

use std::sync::Arc;

use swiftly_music_vm as vm;

use super::{Desk, Phase};
use crate::asking::{self, ARRIVAL_MS};
use crate::pages::Outside;
use crate::view::outside::ArrivalShown;
use crate::view::page::outside_album;
use crate::wire::{Session, Wiring};

/// Whether the account may ask is looked at again when the window comes back after this long.
const LOOK_AGAIN_MS: f64 = 60_000.0;

/// See the module.
#[derive(Default)]
pub(super) struct Asks {
    possible: bool,
    gained: u64,
    /// The core follows the requests for the page in front.
    follows: bool,
    checked: f64,
    /// The window cannot be seen.
    covered: bool,
    arrival: Option<Standing>,
    /// "Anfragen" shows what waits for a decision.
    pub(super) decides: bool,
}

struct Standing {
    key: String,
    until: f64,
    /// The arrival does not say which album of the library it is: its page knows.
    _page: Option<Outside>,
}

impl Asks {
    /// Where the requests stand; `None` where nothing about asking may show.
    pub(super) fn shown(
        &self,
        session: &Session,
        wiring: &Wiring,
    ) -> Option<Arc<vm::RequestsPart>> {
        let part = session.asking();
        (part.is_on() && wiring.asks_wanted()).then_some(part)
    }

    /// The card that stands.
    pub(super) fn arrival(&self, session: &Session) -> Option<ArrivalShown> {
        let part = session.asking();
        let key = &self.arrival.as_ref()?.key;
        let a = part.arrivals.iter().find(|a| a.key == *key)?;
        let known = || match outside_album(&part, key) {
            Some(vm::OutsideAlbumScreen::Loaded { album }) => album.library_id.clone(),
            _ => None,
        };
        let asked = || {
            let row = asking::mine(&part).iter().find(|r| r.key == *key)?;
            row.image_url.clone()
        };
        let person = a.kind == vm::OutsideKind::Artist;
        Some(ArrivalShown {
            key: a.key.clone(),
            title: a.title.clone(),
            image: a.image_url.clone().or_else(asked),
            person,
            album: if person {
                None
            } else {
                a.library_id.clone().or_else(known)
            },
        })
    }

    /// When the card goes.
    pub(super) fn next(&self) -> Option<f64> {
        self.arrival.as_ref().map(|a| a.until)
    }
}

impl Desk {
    pub(super) fn follow_requests(&mut self, now: f64) {
        let Phase::Main(m) = &mut self.phase else {
            // The next person's server gets nothing of the last one's.
            self.wiring.transport.lend(None);
            return;
        };
        let part = m.session.asking();
        let lent = part.image_base.clone().zip(part.image_auth.clone());
        self.wiring.transport.lend(lent);
        if part.is_on() != m.asks.possible {
            m.asks.possible = part.is_on();
            m.session.start.send(vm::StartIntent::OutsideChanged);
        }
        // The count starts again with another account; only a higher one is news.
        if part.library_changes > m.asks.gained {
            m.session.library_gained();
        }
        m.asks.gained = part.library_changes;
        let on = m.asks.shown(&m.session, &self.wiring).is_some();
        let follows = m.page(&self.wiring).follows_requests(on);
        if follows != m.asks.follows {
            m.asks.follows = follows;
            m.session.requests.send(if follows {
                vm::RequestsIntent::PageOpened
            } else {
                vm::RequestsIntent::PageClosed
            });
        }
        if let Some(over) = m.asks.arrival.as_ref().filter(|a| now >= a.until) {
            let key = over.key.clone();
            (m.session.requests).send(vm::RequestsIntent::DismissArrival { key });
        }
        let part = m.session.asking();
        let first = part.arrivals.first().filter(|_| on).map(|a| &a.key);
        if first != m.asks.arrival.as_ref().map(|a| &a.key) {
            m.asks.arrival = first.map(|key| Standing {
                key: key.clone(),
                until: now + ARRIVAL_MS,
                _page: asking::is_album(key).then(|| Outside::open(&m.session.requests, key)),
            });
            self.dirty = true;
        }
    }

    /// The window is covered or minimized, or it can be seen again. Nobody waits for news of a window that cannot be seen.
    pub fn set_front(&mut self, front: bool) {
        if let Phase::Main(m) = &mut self.phase
            && m.asks.covered == front
        {
            m.asks.covered = !front;
            (m.session.requests).send(vm::RequestsIntent::Foreground { front });
        }
    }

    /// The window has the keyboard again: what the account may do can have changed meanwhile.
    pub fn came_back(&mut self, now: f64) {
        // The Player may have a supporter by now.
        self.follow_player(&crate::player_support::look());
        if let Phase::Main(m) = &mut self.phase
            && now - m.asks.checked >= LOOK_AGAIN_MS
        {
            m.asks.checked = now;
            m.session.requests.send(vm::RequestsIntent::Check);
        }
    }
}
