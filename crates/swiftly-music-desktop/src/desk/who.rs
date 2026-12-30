//! "Wer hört?" when the app opens (`WhoListens.swift`): the Player's cover over the window, asked once, before the first
//! page is used. A person that is chosen plays from then on; the page changes behind the cover while it fades.

use std::collections::HashSet;

use swiftly_desktop::desk::BASE_FACTOR;
use swiftly_desktop::who_cover::{Ask, Choice, Person, WhoCover};
use swiftly_l10n::tr;
use swiftly_layout::Size;
use swiftly_music_vm as vm;
use swiftly_render::DrawList;
use swiftly_ui::a11y::A11yNode;

use super::{Desk, active_account};

/// Whether the question comes: it is on, somebody is signed in, and there is more than one person to choose from. The same
/// name on two servers is one person.
pub fn asks(rows: &[vm::AccountRow], on: bool) -> bool {
    let people: HashSet<String> = rows
        .iter()
        .map(|r| r.user_name.trim().to_lowercase())
        .collect();
    on && people.len() > 1 && rows.iter().any(|r| r.active)
}

/// The address of an account's server: its key is "address|user".
fn server(key: &str) -> &str {
    key.split('|').next().unwrap_or_default()
}

/// Nodes of the cover in the points of the window.
pub(super) fn to_window(nodes: &mut [A11yNode]) {
    for n in nodes {
        n.bounds = n.bounds.map(|b| b.map(|v| v / BASE_FACTOR));
        to_window(&mut n.children);
    }
}

impl Desk {
    /// Asks at the start, where it is to be asked.
    pub(super) fn ask_who_listens(&mut self) {
        let accounts = self.wiring.core.accounts();
        if self.signed_in() && asks(&accounts.rows, self.wiring.core.settings().part().ask_who) {
            self.show_who(&accounts.rows);
        }
    }

    /// The cover over the window with the people of `rows`, in the order they have now: a switch must not move them.
    pub fn show_who(&mut self, rows: &[vm::AccountRow]) {
        let people = rows
            .iter()
            .map(|r| Person {
                key: r.key.clone(),
                name: r.user_name.clone(),
                address: r.image_url.clone(),
                active: r.active,
                server: server(&r.key).to_owned(),
            })
            .collect();
        let host = rows.iter().find(|r| r.active).or(rows.first());
        let ask = Ask {
            title: tr("Wer hört?"),
            wide: true,
            names: rows
                .iter()
                .map(|r| (server(&r.key).to_owned(), r.server_name.clone()))
                .collect(),
        };
        let cover = WhoCover::new(
            self.who_env(),
            self.kit.cx.clone(),
            people,
            host.map_or("", |r| r.server_name.as_str()),
            self.kit.hub.borrow().clone(),
            None,
        );
        self.fields.blur(self.drawn_at);
        self.who = Some(cover.asking(ask));
        self.dirty = true;
    }

    /// The cover stands at the full size of the window: fewer points than the app, each of them larger.
    fn who_env(&self) -> swiftly_ui::Env {
        let mut env = *self.ui.env();
        env.size = Size {
            w: self.size.w * BASE_FACTOR,
            h: self.size.h * BASE_FACTOR,
        };
        env.scale = self.kit.scale / BASE_FACTOR;
        env
    }

    pub(super) fn resize_who(&mut self) {
        let env = self.who_env();
        if let Some(w) = &mut self.who {
            w.set_env(env);
        }
    }

    /// Whether the cover asks: it takes every click and key. On its way out it is only a picture.
    pub fn who_asks(&self) -> bool {
        self.who.as_ref().is_some_and(WhoCover::open)
    }

    /// The cover while it asks, and the pointer in its points.
    pub(super) fn who_under(&mut self, x: f32, y: f32) -> Option<(&mut WhoCover, f32, f32)> {
        let w = self.who.as_mut().filter(|w| w.open())?;
        Some((w, x * BASE_FACTOR, y * BASE_FACTOR))
    }

    /// Escape: it goes without a choice.
    pub(super) fn leave_who(&mut self) {
        if let Some(w) = &mut self.who {
            w.close();
        }
    }

    /// Lays the cover over the picture of the window.
    pub(super) fn draw_who(&mut self, list: &mut DrawList, now: f64) {
        let Some(w) = &mut self.who else {
            return;
        };
        let (mut cover, wants) = w.frame(now);
        if w.gone() {
            self.who = None;
            self.dirty = true;
            return;
        }
        cover.rebase_scale(list.scale());
        list.append_shifted(&cover, 0.0);
        self.drain_who();
        self.dirty |= wants;
    }

    /// What was chosen on it.
    pub(super) fn drain_who(&mut self) {
        let Some(w) = &mut self.who else {
            return;
        };
        match w.take_choice() {
            None => return,
            Some(Choice::Quiet) => {
                w.close();
                let off = vm::MusicSettingsIntent::SetAskWho(false);
                self.wiring.core.settings().send(off);
            }
            Some(Choice::Pick(key)) => {
                // In a wide window nothing travels: the cover fades into the page.
                w.pick(&key, None);
                if active_account(&self.wiring).is_some_and(|k| k != key) {
                    self.wiring.core.switch_to(&key);
                }
            }
        }
        self.dirty = true;
    }
}
