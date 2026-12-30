//! The open list "Swiftly Connect": it follows the core while it stands, and goes once the sound has arrived.

use std::sync::Arc;

use swiftly_l10n::tr;
use swiftly_music_vm as vm;
use swiftly_ui::components::color;
use swiftly_ui::popover::{MenuEntry, MenuItem};

use super::Desk;
use crate::connect::{self, Act, GIVE_UP_MS, LANDED_MS, Look, SEARCH_AFTER_MS};
use crate::metric;
use crate::view::kit::{Spin, accent};
use crate::view::{Do, player_bar};

/// See the module.
pub(super) struct Devices {
    since: f64,
    /// The list as it was at the opening: another one is an answer.
    first: Arc<vm::DevicesPart>,
    /// The sound is on its way to another device.
    moving: bool,
    /// It has arrived; at this moment the list goes.
    lands: Option<f64>,
    rows: Vec<MenuEntry>,
}

impl Devices {
    /// When the list changes without news.
    pub(super) fn next(&self, now: f64) -> Option<f64> {
        [
            Some(self.since + SEARCH_AFTER_MS),
            Some(self.since + GIVE_UP_MS),
            self.lands,
        ]
        .into_iter()
        .flatten()
        .filter(|t| *t > now)
        .reduce(f64::min)
    }

    /// Whether a spinner stands in the list.
    pub(super) fn turns(&self) -> bool {
        (self.rows.iter()).any(|r| matches!(r, MenuEntry::Item(item) if item.busy.is_some()))
    }
}

/// Whether the list stays when one of its rows is chosen: one sees the sound move, or what the new look finds.
pub(super) fn stays(what: &Do) -> bool {
    matches!(what, Do::PlayOn(_) | Do::PlayHere | Do::DevicesAgain)
}

impl Desk {
    pub(super) fn devices_menu(&mut self, now: f64) {
        let Some(s) = self.session() else {
            return;
        };
        let mut open = Devices {
            since: now,
            first: s.connect.devices(),
            moving: connect::moving(&s.connect.output().state),
            lands: None,
            rows: Vec::new(),
        };
        open.rows = self.device_rows(&open, now);
        self.open_menu(
            open.rows.clone(),
            player_bar::DEVICES,
            None,
            metric::DEVICES,
        );
        if self.menu_is_open() {
            self.devices = Some(open);
            self.connect(vm::ConnectIntent::SheetOpen(true));
            self.look_for_speakers();
        }
    }

    fn look_for_speakers(&self) {
        if let Some(s) = self.session() {
            s.speakers.look(&s.connect);
        }
    }

    /// The list is gone: the core need not look for devices any more.
    pub(super) fn leave_devices(&mut self) {
        if self.devices.take().is_some() {
            self.connect(vm::ConnectIntent::SheetOpen(false));
        }
    }

    pub(super) fn connect(&self, intent: vm::ConnectIntent) {
        if let Some(s) = self.session() {
            s.connect.send(intent);
        }
    }

    /// "Erneut versuchen".
    pub(super) fn look_again(&mut self, now: f64) {
        let Some(s) = self.session() else {
            return;
        };
        let first = s.connect.devices();
        if first.unreachable {
            s.connect.send(vm::ConnectIntent::RetryDevices);
        } else {
            s.connect.send(vm::ConnectIntent::SheetOpen(false));
            s.connect.send(vm::ConnectIntent::SheetOpen(true));
        }
        s.speakers.look(&s.connect);
        if let Some(open) = &mut self.devices {
            open.since = now;
            open.first = first;
        }
    }

    /// Brings the open list to what the core says now.
    pub(super) fn follow_devices(&mut self, now: f64) {
        let Some(mut open) = self.devices.take() else {
            return;
        };
        let moving = self
            .session()
            .is_some_and(|s| connect::moving(&s.connect.output().state));
        if open.moving && !moving {
            open.lands = Some(now + LANDED_MS);
        }
        open.moving = moving;
        let landed = open.lands.is_some_and(|at| now >= at);
        let rows = self.device_rows(&open, now);
        if rows != open.rows {
            self.menu.borrow_mut().replace(rows.clone());
            self.menu_seen += 1;
            open.rows = rows;
        }
        self.devices = Some(open);
        if landed {
            self.close_menu();
        }
    }

    fn device_rows(&self, open: &Devices, now: f64) -> Vec<MenuEntry> {
        let Some(s) = self.session() else {
            return Vec::new();
        };
        let devices = s.connect.devices();
        let connect = self.wiring().core.settings().part().swiftly_connect;
        let look = Look {
            connect,
            online: s.downloads.online(),
            answered: !Arc::ptr_eq(&devices, &open.first),
            open_ms: now - open.since,
        };
        let rows = connect::rows(&devices, &s.connect.output(), look);
        let turn = if self.less_motion() {
            0.0
        } else {
            Spin::turn_at(now)
        };
        let title = if connect {
            crate::connect::NAME
        } else {
            tr("Abspielen auf")
        };
        let title = MenuItem::new(self.act("devices-title", Do::Hold), title);
        let mut out = vec![MenuEntry::Item(title.disabled())];
        out.extend(rows.into_iter().map(|row| {
            let still = row.act == Act::Nothing || row.busy;
            let what = match row.act {
                Act::Nothing | Act::Close => Do::Hold,
                Act::Here => Do::PlayHere,
                Act::On(session) => Do::PlayOn(session),
                Act::TakeOver => Do::TakeOverQueue,
                Act::Again => Do::DevicesAgain,
            };
            let action = self.act(&format!("device:{}", row.key), what);
            let mut item = MenuItem::new(action, row.label).marked(row.active);
            if let Some(glyph) = row.glyph {
                item = item.icon(glyph);
            }
            if row.busy {
                item = item.busy(turn, color(accent()));
            }
            if let Some(detail) = row.detail {
                item = item.shortcut(detail);
            }
            MenuEntry::Item(if still { item.disabled() } else { item })
        }));
        out
    }
}
