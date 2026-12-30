//! The look of the app (`LookStore` of the Apple app) in Music's own settings: the original, in its season the gift of the
//! season, and the looks of the supporters, which anybody may try on while the page is open. A look changes the accent, the
//! warning colour that goes with it, the light of the pages and of the sign-in.

use std::sync::Arc;

use swiftly_desktop::{crash, look_glow};
use swiftly_l10n::tr;
use swiftly_settings::{KeyValueStore, StoreError, Value};
use swiftly_support::gift::{LookEffects, SeasonEffect};
use swiftly_support::{
    Calendar, Look, LookAccent, LookGlow, LookSeason, LookSelection, LookStore, SupportStore,
    Timestamp, passed_on,
};

use crate::player_support::Seen;

/// Music's settings under the stores of the support core.
#[derive(Clone)]
pub(crate) struct Own(pub(crate) Arc<dyn KeyValueStore>);

impl KeyValueStore for Own {
    fn get(&self, key: &str) -> Option<Value> {
        self.0.get(key)
    }
    fn set(&self, key: &str, value: Value) -> Result<(), StoreError> {
        self.0.set(key, value)
    }
    fn remove(&self, key: &str) -> Result<(), StoreError> {
        self.0.remove(key)
    }
    fn keys(&self) -> Vec<String> {
        self.0.keys()
    }
    fn is_unreadable(&self, key: &str) -> bool {
        self.0.is_unreadable(key)
    }
}

/// A look on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// Its stable id.
    pub id: &'static str,
    /// What it is called.
    pub name: &'static str,
    /// The app shows it now, worn or tried on.
    pub worn: bool,
    /// Only a supporter keeps it; anybody may try it on.
    pub locked: bool,
    /// The look itself.
    pub look: Look,
}

/// What the page "Aussehen" says about the looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LooksShown {
    /// The name of the look the app shows now.
    pub worn: &'static str,
    /// Every look, in the order of the Apple app.
    pub offers: Vec<Offer>,
    /// The light behind the pages ("Startseiten-Schein").
    pub glow: LookGlow,
    /// The accent.
    pub accent: LookAccent,
    /// Whether the snow falls ("Schneefall"); `None`: the look has none, or not in this season.
    pub snow: Option<bool>,
    /// The person supports Swiftly.
    pub supporter: bool,
}

/// The looks of the support window from left to right, the app's own in the middle. Winter joins in its season; Halloween
/// waits for its new icon (`SupportLooks.page`).
pub fn wheel_looks(now: Timestamp, calendar: Calendar) -> Vec<Look> {
    let mut all = vec![
        Look::EMERALD,
        Look::GOLD,
        Look::EMBER,
        Look::SUNSET,
        Look::ORIGINAL,
        Look::NEON_NIGHT,
        Look::AURORA,
        Look::ICE,
        Look::SILVER,
    ];
    if LookSeason::WINTER.is_active(now, calendar) {
        all.push(Look::WINTER);
    }
    all
}

/// See the module.
pub struct Looks {
    store: LookStore<Own>,
}

impl Looks {
    /// [`Looks::beside`] without a Player on this computer.
    pub fn open(settings: Arc<dyn KeyValueStore>, now: Timestamp, calendar: Calendar) -> Self {
        Self::beside(settings, &Seen::nothing(now as i64), now, calendar)
    }

    /// The look the last run left, after what the Player says. One whose season is over goes, back to the one before it.
    pub fn beside(
        settings: Arc<dyn KeyValueStore>,
        player: &Seen,
        now: Timestamp,
        calendar: Calendar,
    ) -> Self {
        let mut looks = Self {
            store: LookStore::load(Own(settings)),
        };
        looks.follow(player);
        log(looks.store.end_season(now, calendar));
        looks
    }

    /// Takes over what the Player's settings say now: the support, the gifts, and its look while none was chosen here. A look
    /// that is being tried on stays when the support has just come.
    pub fn follow(&mut self, player: &Seen) {
        let before = self.supports();
        let note = player.note.as_deref();
        log(passed_on::follow(&mut self.store, note, player.at));
        // A support of its own (the code confirmed on the phone) counts beside the Player's.
        let own = SupportStore::new(self.store.store().clone());
        if own.status().is_supporter() {
            log(self.store.set_supporter(true));
        }
        if self.supports() && !before && self.store.state().is_previewing() {
            log(self.store.keep());
        }
    }

    /// Whether the person supports Swiftly.
    pub fn supports(&self) -> bool {
        self.store.state().is_supporter()
    }

    /// The looks as they stand.
    pub fn shown(&self, now: Timestamp, calendar: Calendar) -> LooksShown {
        let selection = self.store.selection();
        let palette = selection.palette();
        let offers = self
            .store
            .picker_looks(now, calendar)
            .into_iter()
            .map(|look| Offer {
                id: look.id,
                name: tr(look.name_key),
                worn: look == palette.look,
                locked: !look.is_gift && !self.store.state().may_wear(&LookSelection::of(look.id)),
                look,
            })
            .collect();
        let look = palette.look;
        let snows = LookEffects::kind(&look) == Some(SeasonEffect::Snow)
            && look
                .availability
                .is_some_and(|season| season.is_active(now, calendar));
        LooksShown {
            snow: snows.then(|| self.store.effects_on()),
            worn: tr(palette.look.name_key),
            offers,
            glow: palette.glow,
            accent: palette.accent,
            supporter: self.supports(),
        }
    }

    /// Wears a look; the gift of the season is picked up with it. One that is not free is only tried on, until
    /// [`Looks::leave`].
    pub fn wear(&mut self, id: &str) {
        let look = Look::with_id(id);
        if look.is_gift && !self.store.state().owned().contains(look.id) {
            log(self.store.end_preview());
            log(self.store.claim(&look));
        } else {
            let next = self.store.selection().switching(&look);
            self.put(next);
        }
    }

    /// The switch "Schneefall".
    pub fn set_snow(&mut self, on: bool) {
        log(self.store.set_effects_on(on));
    }

    /// Another light behind the pages.
    pub fn set_glow(&mut self, glow: LookGlow) {
        let mut next = self.store.selection();
        next.glow = (glow != next.look().default_glow).then_some(glow);
        self.put(next);
    }

    /// Another accent.
    pub fn set_accent(&mut self, id: &str) {
        let mut next = self.store.selection();
        next.accent_id = (id != next.look().accent.id).then(|| id.to_owned());
        self.put(next);
    }

    /// The page closes: what was only tried on goes. Returns whether there was something.
    pub fn leave(&mut self) -> bool {
        let tried = self.store.state().is_previewing();
        if tried {
            log(self.store.end_preview());
        }
        tried
    }

    /// What may be worn is kept, anything else is tried on.
    fn put(&mut self, mut next: LookSelection) {
        if self.store.state().may_wear(&next) {
            log(self.store.end_preview());
            log(self.store.choose(next));
            return;
        }
        if !self.store.state().is_previewing() {
            log(self.store.begin_preview());
        }
        // A look that is tried on shows in its own colour.
        if matches!(next.glow, None | Some(LookGlow::Off)) {
            next.glow = Some(LookGlow::Soft);
        }
        log(self.store.try_on(next));
    }

    /// Gives the window the colours of the look: the first one is there at once, a later one comes in one run.
    pub fn apply(&self) {
        look_glow::apply(&self.store);
    }
}

/// A look that could not be stored is worn until the app ends.
fn log<T>(stored: Result<T, StoreError>) {
    if let Err(e) = stored {
        crash::note_error("settings write failed", &format!("look: {e:?}"));
    }
}
