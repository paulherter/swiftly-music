//! The small menu under the profile picture (`WideMenus.profile`): the accounts of this computer, one more, the settings and
//! signing out.

use swiftly_l10n::tr;
use swiftly_ui::components::color;
use swiftly_ui::profile_menu::{self, Entry, Keys, Who};
use swiftly_ui::{Env, Node};

use super::kit::{self, Kit};
use super::settings::SettingsDo;
use super::{Do, sign_in};

/// `WideMetric.menuProfile`.
const WIDTH: f32 = 312.0;
/// The accounts, which scroll when they are many.
pub(crate) const LIST: &str = "people-list";
const CLOSE: &str = "people-close";
const NOTHING: &str = "people-ground";

/// One account of this computer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Person {
    pub key: String,
    pub name: String,
    /// Which service, and where.
    pub under: String,
    pub image: Option<String>,
    pub active: bool,
}

/// The open menu.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PeopleShown {
    /// Where the picture stands that opened it.
    pub at: [f32; 4],
    pub people: Vec<Person>,
    /// The row the arrow keys stand on.
    pub lit: Option<usize>,
}

/// What stands under the accounts: key, symbol, words, what it does; a line between the groups.
fn ways() -> [Vec<(&'static str, &'static str, &'static str, SettingsDo)>; 2] {
    [
        vec![
            (
                "people-add",
                "plus",
                tr("Konto hinzufügen"),
                SettingsDo::AddAccount,
            ),
            (
                "people-settings",
                "gear",
                tr("Einstellungen"),
                SettingsDo::Open,
            ),
        ],
        vec![(
            "people-out",
            "sign-out",
            tr("Abmelden"),
            SettingsDo::AskSignOut,
        )],
    ]
}

/// What the rows do, from the first account to the last way.
pub(crate) fn deeds(people: &[Person]) -> Vec<Do> {
    let switch = |p: &Person| SettingsDo::Switch(p.key.clone());
    let ways = ways().into_iter().flatten().map(|w| w.3);
    (people.iter().map(switch).chain(ways))
        .map(Do::Settings)
        .collect()
}

pub(crate) fn menu(kit: &Kit, m: &PeopleShown, env: &Env) -> Node {
    let mut rows = Vec::new();
    for (i, p) in m.people.iter().enumerate() {
        let key = format!("people:{}", p.key);
        let _ = kit.on(&key, Do::Settings(SettingsDo::Switch(p.key.clone())));
        let who = Who {
            key: &key,
            name: &p.name,
            under: &p.under,
            active: p.active,
            switch: tr("Konto wechseln"),
            lit: m.lit == Some(i),
        };
        let face = sign_in::face(kit, &p.name, p.image.as_deref(), profile_menu::FACE);
        rows.push(profile_menu::person_row(
            &kit.cx,
            &kit.icons,
            color(kit::accent()),
            &who,
            face,
        ));
    }
    let mut at = m.people.len();
    let groups = ways().map(|group| {
        group
            .into_iter()
            .map(|(key, symbol, label, what)| {
                let _ = kit.on(key, Do::Settings(what));
                let lit = m.lit == Some(at);
                at += 1;
                Entry {
                    key,
                    symbol,
                    label,
                    lit,
                }
            })
            .collect()
    });
    let _ = kit.on(CLOSE, Do::People(false));
    let _ = kit.on(NOTHING, Do::Hold);
    let keys = Keys {
        menu: "people",
        card: "people-card",
        people: LIST,
        close: CLOSE,
        nothing: NOTHING,
    };
    profile_menu::menu(
        &kit.cx, &kit.icons, env.size, WIDTH, m.at, rows, &groups, &keys,
    )
}
