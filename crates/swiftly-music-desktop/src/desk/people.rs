//! The menu under the profile picture.

use swiftly_ui::{Dir, NavKey, profile_menu};

use super::{Desk, Session};
use crate::view::people::{self, PeopleShown, Person};
use crate::wire::Wiring;

/// The open menu: the row the arrow keys stand on.
#[derive(Default)]
pub(super) struct People {
    lit: Option<usize>,
}

fn known(wiring: &Wiring) -> Vec<Person> {
    let accounts = wiring.core.accounts();
    let person = |a: &swiftly_music_vm::AccountRow| Person {
        key: a.key.clone(),
        name: a.user_name.clone(),
        under: format!("{} \u{00B7} {}", a.service.name(), a.server_name),
        image: a.image_url.clone(),
        active: a.active,
    };
    accounts.rows.iter().map(person).collect()
}

impl People {
    pub(super) fn shown(&self, wiring: &Wiring, at: Option<[f32; 4]>) -> Option<PeopleShown> {
        Some(PeopleShown {
            at: at?,
            people: known(wiring),
            lit: self.lit,
        })
    }
}

impl Desk {
    pub(super) fn open_people(&mut self, open: bool) {
        self.dirty = true;
        self.close_menu();
        let session: Option<&Session> = self.session();
        self.people = (open && session.is_some()).then(People::default);
    }

    /// Takes the menu away; whether it stood.
    pub(super) fn close_people(&mut self) -> bool {
        self.dirty = true;
        self.people.take().is_some()
    }

    /// A key while the menu is open: the arrows walk through its rows, Enter takes one.
    pub(super) fn people_key(&mut self, key: NavKey, down: bool, now: f64) -> bool {
        if self.people.is_none() {
            return false;
        }
        let mut deeds = people::deeds(&known(&self.wiring));
        let Some(menu) = self.people.as_mut().filter(|_| down) else {
            return true;
        };
        match key {
            NavKey::Arrow(Dir::Up) | NavKey::ShiftTab => {
                menu.lit = profile_menu::step(menu.lit, false, deeds.len());
            }
            NavKey::Arrow(Dir::Down) | NavKey::Tab => {
                menu.lit = profile_menu::step(menu.lit, true, deeds.len());
            }
            NavKey::Enter => {
                if let Some(i) = menu.lit.filter(|i| *i < deeds.len()) {
                    self.perform(deeds.swap_remove(i), None, now);
                }
            }
            NavKey::Escape => {
                self.close_people();
            }
            _ => {}
        }
        true
    }

    /// The pointer turns the wheel beside the accounts: nothing behind the menu moves.
    pub(super) fn beside_people(&self) -> bool {
        let (x, y) = self.pointer;
        self.people.is_some() && !self.within(people::LIST, x, y)
    }
}
