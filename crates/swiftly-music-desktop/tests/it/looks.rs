//! The looks: which are free, what is kept over a restart, what is only tried on.

use std::sync::Arc;

use swiftly_desktop::look_glow;
use swiftly_music_desktop::home;
use swiftly_music_desktop::looks::{Looks, LooksShown, wheel_looks};
use swiftly_music_desktop::player_support::Seen;
use swiftly_settings::{KeyValueStore, MemoryStore};
use swiftly_support::{Calendar, Look, LookGlow, Timestamp};

const HERE: Calendar = Calendar::fixed(3600);

fn noon(year: i32, month: u32, day: u32) -> Timestamp {
    HERE.timestamp(year, month, day, 12, 0)
}

fn store() -> Arc<dyn KeyValueStore> {
    Arc::new(MemoryStore::new())
}

/// The id that is worn and all that anybody may keep.
fn ids(shown: LooksShown) -> (Vec<&'static str>, Vec<&'static str>) {
    let offers = shown.offers;
    let worn = offers.iter().filter(|o| o.worn).map(|o| o.id).collect();
    let free = offers.iter().filter(|o| !o.locked).map(|o| o.id).collect();
    (worn, free)
}

#[test]
fn out_of_season_only_the_original_is_free() {
    for (month, day) in [(12, 19), (1, 16), (6, 1), (10, 23), (11, 3)] {
        let now = noon(2026, month, day);
        let looks = Looks::open(store(), now, HERE);
        let shown = looks.shown(now, HERE);
        assert!(shown.offers.iter().any(|o| o.locked));
        let original = || vec!["original"];
        assert_eq!(ids(shown), (original(), original()), "{day}.{month}.");
    }
}

#[test]
fn in_season_the_original_and_its_gift_are_offered() {
    let day = |month, day, gift| {
        let now = noon(2026, month, day);
        let shown = Looks::open(store(), now, HERE).shown(now, HERE);
        assert_eq!(ids(shown), (vec!["original"], vec!["original", gift]));
    };
    day(12, 20, "winter");
    day(1, 15, "winter");
    day(10, 24, "halloween");
    day(11, 2, "halloween");
}

#[test]
fn only_winter_in_its_season_has_snow_and_a_switch_for_it() {
    let now = noon(2026, 12, 27);
    let mut looks = Looks::open(store(), now, HERE);
    looks.apply();
    assert_eq!(looks.shown(now, HERE).snow, None);
    assert!(!look_glow::snow_enabled());
    looks.wear("winter");
    looks.apply();
    assert_eq!(looks.shown(now, HERE).snow, Some(true));
    looks.set_snow(false);
    looks.apply();
    assert_eq!(looks.shown(now, HERE).snow, Some(false));
    assert!(!look_glow::snow_enabled());
    let summer = noon(2027, 6, 1);
    assert_eq!(looks.shown(summer, HERE).snow, None);
}

#[test]
fn a_look_is_worn_at_once_and_after_a_restart() {
    let dir = std::env::temp_dir().join(format!("swiftly-music-looks-{}", std::process::id()));
    let now = noon(2026, 12, 27);
    let open = || home::open(&dir).map(|s| Looks::open(s.settings, now, HERE));
    let winter = (vec!["winter"], vec!["original", "winter"]);
    let first = open().map(|mut looks| {
        looks.wear("winter");
        ids(looks.shown(now, HERE))
    });
    assert_eq!(first, Ok(winter.clone()));
    let again = open().map(|looks| {
        looks.apply();
        ids(looks.shown(now, HERE))
    });
    assert_eq!(again, Ok(winter));
    let frost = Look::WINTER.accent.main.hex;
    assert_eq!(look_glow::accent().rgba8 >> 8, frost);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn after_the_season_the_start_brings_the_original_back() {
    let settings = store();
    let (inside, after) = (noon(2027, 1, 15), noon(2027, 1, 16));
    let mut looks = Looks::open(Arc::clone(&settings), inside, HERE);
    looks.wear("winter");
    // Midnight in the running app changes nothing: the look goes with the next start.
    let shown = looks.shown(after, HERE);
    assert_eq!(shown.worn, looks_name("winter"));
    let looks = Looks::open(settings, after, HERE);
    let original = || vec!["original"];
    assert_eq!(ids(looks.shown(after, HERE)), (original(), original()));
    looks.apply();
    let teal = Look::ORIGINAL.accent.main.hex;
    assert_eq!(look_glow::accent().rgba8 >> 8, teal);
}

#[test]
fn a_look_that_is_not_free_is_not_worn() {
    let now = noon(2026, 12, 27);
    let settings = store();
    let worn = |looks: &Looks| ids(looks.shown(now, HERE)).0;
    let mut looks = Looks::open(Arc::clone(&settings), now, HERE);
    looks.wear("gold");
    // It is tried on, and nothing of it is kept.
    assert_eq!(worn(&looks), ["gold"]);
    let next_start = Looks::open(Arc::clone(&settings), now, HERE);
    assert_eq!(worn(&next_start), ["original"]);
    assert!(looks.leave());
    assert_eq!(worn(&looks), ["original"]);
    assert!(!looks.leave());
}

#[test]
fn the_light_of_the_pages_is_kept_and_an_accent_only_tried_on() {
    let now = noon(2026, 6, 1);
    let settings = store();
    let mut looks = Looks::open(Arc::clone(&settings), now, HERE);
    assert_eq!(looks.shown(now, HERE).glow, LookGlow::Off);
    looks.set_glow(LookGlow::None);
    looks.set_accent("coral");
    assert_eq!(looks.shown(now, HERE).accent.id, "coral");
    assert!(looks.leave());
    let shown = Looks::open(settings, now, HERE).shown(now, HERE);
    assert_eq!(shown.glow, LookGlow::None);
    assert_eq!(shown.accent.id, "teal");
}

fn looks_name(id: &str) -> &'static str {
    swiftly_l10n::tr(Look::with_id(id).name_key)
}

/// The Player says at `now` whether its person supports Swiftly.
fn seen(supporter: bool, now: Timestamp) -> Seen {
    Seen {
        note: Some(format!(
            r#"{{"supporter":{supporter},"plan":"lifetime","v":1}}"#
        )),
        at: now as i64,
    }
}

#[test]
fn who_supports_keeps_every_look_until_the_support_ends() {
    let now = noon(2026, 6, 1);
    let settings = store();
    let mut looks = Looks::beside(Arc::clone(&settings), &seen(true, now), now, HERE);
    assert!(looks.shown(now, HERE).supporter);
    assert!(looks.shown(now, HERE).offers.iter().all(|o| !o.locked));
    looks.wear("gold");
    assert!(!looks.leave(), "nothing was only tried on");
    // A Player that cannot be read now takes nothing away.
    let looks = Looks::open(Arc::clone(&settings), now, HERE);
    assert_eq!(ids(looks.shown(now, HERE)).0, ["gold"]);
    let ended = Looks::beside(settings, &seen(false, now), now, HERE);
    assert!(!ended.supports());
    assert_eq!(ids(ended.shown(now, HERE)).0, ["original"]);
}

#[test]
fn a_look_that_is_tried_on_stays_when_the_support_comes() {
    let now = noon(2026, 6, 1);
    let mut looks = Looks::open(store(), now, HERE);
    looks.wear("gold");
    looks.follow(&seen(true, now));
    assert!(!looks.leave());
    assert_eq!(ids(looks.shown(now, HERE)).0, ["gold"]);
}

#[test]
fn the_wheel_has_winter_in_its_season_and_never_halloween() {
    let has = |id: &str, now| wheel_looks(now, HERE).iter().any(|l| l.id == id);
    assert!(has("winter", noon(2026, 12, 27)));
    assert!(!has("winter", noon(2026, 6, 1)));
    assert!(!has("halloween", noon(2026, 10, 31)));
}
