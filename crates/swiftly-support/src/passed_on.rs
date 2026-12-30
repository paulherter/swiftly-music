//! The support of Swiftly Player as Swiftly Music reads it on the same device: a small note the Player leaves (Apple: its
//! key ring group, Android: its provider), or what the Player's own settings prove (Windows, Linux). Music never writes
//! the note. The last one read is kept in Music's settings, so a note that cannot be read now changes nothing until its
//! own end.
//!
//! The shape of the note is shared with the Player and never changes within `v` 1:
//! `{"owned":["winter"],"plan":"monthly","selection":{"look":"winter"},"supporter":true,"until":1798380000,"v":1,"written":1795000000}`

use serde::{Deserialize, Serialize};
use swiftly_settings::{KeyValueStore, StoreError, Value};

use crate::look::{Look, LookSelection, storage_key};
use crate::look_store::LookStore;
use crate::support::SupportPlan;

/// Where Music keeps the last note; never change.
pub const KEPT: &str = "support.passedOn";
/// The only version there is.
const VERSION: u32 = 1;
/// No real note comes near this.
const LONGEST: usize = 8 * 1024;

/// One note.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PassedOn {
    /// The gifts picked up in the Player, by look id.
    #[serde(default)]
    pub owned: Vec<String>,
    /// `monthly`, `yearly` or `lifetime`; `None` without support.
    #[serde(default)]
    pub plan: Option<SupportPlan>,
    /// The look the Player wears.
    #[serde(default)]
    pub selection: Option<LookSelection>,
    /// Whether the Player counts this device as a supporter's.
    pub supporter: bool,
    /// Unix seconds up to which it counts, days of grace included; `None` for good.
    #[serde(default)]
    pub until: Option<i64>,
    /// The version of the shape.
    pub v: u32,
    /// Unix seconds of the writing.
    #[serde(default)]
    pub written: i64,
}

impl PassedOn {
    /// Reads a note; `None` for anything that is not one. A tip is no support, and a subscription without an end is not
    /// believed.
    pub fn parse(text: &str) -> Option<Self> {
        if text.len() > LONGEST {
            return None;
        }
        let note: Self = serde_json::from_str(text).ok()?;
        let sound = !note.supporter
            || match note.plan {
                Some(SupportPlan::Lifetime) => true,
                Some(SupportPlan::Monthly | SupportPlan::Yearly) => note.until.is_some(),
                _ => false,
            };
        (note.v == VERSION && sound).then_some(note)
    }

    /// Whether it unlocks at `now` (Unix seconds).
    pub fn counts(&self, now: i64) -> bool {
        self.supporter && self.until.is_none_or(|end| now < end)
    }

    fn text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Follows the Player. `note`: the text as read right now, `None` when there is none or it could not be read. Answers
/// whether this device is a supporter's. Gifts are added and never taken; the Player's look is taken over as long as
/// nobody has chosen one in Music.
pub fn follow<S: KeyValueStore>(
    looks: &mut LookStore<S>,
    note: Option<&str>,
    now: i64,
) -> Result<bool, StoreError> {
    let kept = match looks.store().get(KEPT) {
        Some(Value::Str(text)) => PassedOn::parse(&text),
        _ => None,
    };
    let read = note.and_then(PassedOn::parse);
    let news = read.is_some() && read != kept;
    let Some(current) = read.or(kept) else {
        looks.set_supporter(false)?;
        return Ok(false);
    };
    let counts = current.counts(now);
    // What is unlocked must not hang on the disk: first the state, then what is stored.
    looks.set_supporter(counts)?;
    let gifts: Vec<Look> = current
        .owned
        .iter()
        .map(|id| (id, Look::with_id(id)))
        .filter(|(id, look)| look.is_gift && look.id == id.as_str())
        .map(|(_, look)| look)
        .collect();
    looks.change(|state| state.receive_gifts(&gifts))?;
    if let Some(selection) = &current.selection
        && looks.store().get(storage_key::SELECTION).is_none()
        && Look::with_id(&selection.look_id).id == selection.look_id
    {
        looks.choose(selection.clone())?;
    }
    if news {
        looks.store().set(KEPT, Value::Str(current.text()))?;
    }
    Ok(counts)
}

/// What the settings of the Player prove on Windows and Linux, as a note: only a supporter key whose signature holds
/// counts, never the stored status. `key`, `owned`, `selection`: `support.key`, `look.owned`, `look.selection`.
#[cfg(feature = "supporter-key")]
pub fn from_player(
    key: Option<&str>,
    owned: Vec<String>,
    selection: Option<LookSelection>,
    now_ms: i64,
) -> String {
    from_player_with(
        &crate::supporter_keeper::trusted_key(),
        key,
        owned,
        selection,
        now_ms,
    )
}

/// The note in the text of the Player's `settings.json`, with keys signed for `trusted`. `None`, so that the last note
/// stands, when the text is no settings file or its key lies in a place only the Player reads.
#[cfg(feature = "supporter-key")]
pub fn from_player_settings(trusted: &[u8], text: &str, now_ms: i64) -> Option<String> {
    let file: serde_json::Map<String, serde_json::Value> = serde_json::from_str(text).ok()?;
    let value = |name: &str| {
        file.get(name)
            .and_then(swiftly_settings::store::value_from_json)
    };
    let key = match value(crate::supporter_keeper::KEY) {
        Some(Value::Str(key)) if key == swiftly_settings::MARK => return None,
        Some(Value::Str(key)) => Some(key),
        Some(Value::Data(key)) => String::from_utf8(key).ok(),
        _ => None,
    };
    let owned = match value(storage_key::OWNED) {
        Some(Value::StrList(owned)) => owned,
        _ => Vec::new(),
    };
    let selection = match value(storage_key::SELECTION) {
        Some(Value::Data(json)) => serde_json::from_slice(&json).ok(),
        _ => None,
    };
    Some(from_player_with(
        trusted,
        key.as_deref(),
        owned,
        selection,
        now_ms,
    ))
}

#[cfg(feature = "supporter-key")]
fn from_player_with(
    trusted: &[u8],
    key: Option<&str>,
    owned: Vec<String>,
    selection: Option<LookSelection>,
    now_ms: i64,
) -> String {
    let licence = key.and_then(|k| {
        use crate::supporter_key::{APP_SWIFTLY, verify};
        verify(k, trusted, APP_SWIFTLY, false, now_ms).ok()
    });
    PassedOn {
        owned,
        plan: licence.as_ref().map(|l| match l.plan {
            "monthly" => SupportPlan::Monthly,
            _ => SupportPlan::Lifetime,
        }),
        selection,
        supporter: licence.is_some(),
        until: licence
            .and_then(|l| l.expires_at_ms)
            .map(|end| end.div_euclid(1000)),
        v: VERSION,
        written: now_ms.div_euclid(1000),
    }
    .text()
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftly_settings::MemoryStore;

    const NOW: i64 = 1_798_380_000;

    fn note(body: &str) -> String {
        format!(r#"{{{body},"v":1,"written":{NOW}}}"#)
    }

    fn looks() -> LookStore<MemoryStore> {
        LookStore::load(MemoryStore::default())
    }

    #[test]
    fn a_supporter_of_the_player_is_one_here_and_wears_the_same_look() {
        let mut looks = looks();
        let text = note(
            r#""supporter":true,"plan":"lifetime","until":null,"owned":["winter"],"selection":{"look":"sunset","glow":null}"#,
        );
        assert!(follow(&mut looks, Some(&text), NOW).unwrap());
        assert_eq!(looks.selection().look_id, "sunset");
        assert!(looks.state().owned().contains("winter"));
        // Chosen here: the Player's look is not taken again.
        assert!(looks.choose(LookSelection::of("gold")).unwrap());
        assert!(follow(&mut looks, Some(&text), NOW).unwrap());
        assert_eq!(looks.selection().look_id, "gold");
    }

    #[test]
    fn a_note_that_is_gone_counts_until_its_own_end() {
        let mut looks = looks();
        let end = NOW + 100;
        let text = note(&format!(
            r#""supporter":true,"plan":"monthly","until":{end}"#
        ));
        assert!(follow(&mut looks, Some(&text), NOW).unwrap());
        assert!(follow(&mut looks, None, end - 1).unwrap());
        assert!(follow(&mut looks, Some("no note"), end - 1).unwrap());
        assert!(!follow(&mut looks, None, end).unwrap());
        assert!(!looks.state().is_supporter());
    }

    #[test]
    fn the_end_of_the_support_counts_at_once_and_leaves_the_gifts() {
        let mut looks = looks();
        let on = note(
            r#""supporter":true,"plan":"lifetime","owned":["winter"],"selection":{"look":"ice"}"#,
        );
        assert!(follow(&mut looks, Some(&on), NOW).unwrap());
        let off = note(r#""supporter":false,"owned":[]"#);
        assert!(!follow(&mut looks, Some(&off), NOW).unwrap());
        assert_eq!(looks.selection(), LookSelection::original());
        assert!(looks.state().owned().contains("winter"));
        assert!(!follow(&mut looks, None, NOW).unwrap());
    }

    #[test]
    fn nothing_read_is_nothing_unlocked() {
        let mut looks = looks();
        for text in [
            None,
            Some(String::new()),
            Some(note(r#""supporter":true"#)),
            Some(note(r#""supporter":true,"plan":"monthly""#)),
            Some(note(r#""supporter":true,"plan":"tip""#)),
            Some(r#"{"supporter":true,"plan":"lifetime","v":2}"#.to_owned()),
        ] {
            assert!(
                !follow(&mut looks, text.as_deref(), NOW).unwrap(),
                "{text:?}"
            );
        }
        assert!(looks.store().keys().is_empty());
    }

    #[test]
    fn a_look_that_may_not_be_worn_or_is_unknown_is_not_taken_over() {
        let mut looks = looks();
        for look in ["sunset", "somethingNew"] {
            let text = note(&format!(
                r#""supporter":false,"owned":["sunset","somethingNew"],"selection":{{"look":"{look}"}}"#
            ));
            assert!(!follow(&mut looks, Some(&text), NOW).unwrap());
            assert_eq!(looks.selection(), LookSelection::original());
        }
        assert!(looks.state().owned().is_empty());
    }

    #[cfg(feature = "supporter-key")]
    #[test]
    fn only_a_key_that_holds_proves_support() {
        let text = from_player(Some("SWIFTLY-NOT-A-KEY"), vec![], None, NOW * 1000);
        assert!(!PassedOn::parse(&text).unwrap().supporter);
        let text = from_player(None, vec!["winter".into()], None, NOW * 1000);
        let note = PassedOn::parse(&text).unwrap();
        assert!(!note.supporter && note.owned == ["winter"]);
    }

    #[test]
    fn a_yearly_plan_counts_with_its_end_only() {
        let end = NOW + 86_400;
        let yearly = format!(
            r#"{{"v":1,"supporter":true,"plan":"yearly","until":{end},"owned":["winter"],"written":{NOW}}}"#
        );
        let read = PassedOn::parse(&yearly).unwrap();
        assert_eq!(read.plan, Some(SupportPlan::Yearly));
        assert_eq!(read.owned, ["winter"]);
        let endless = yearly.replace(&format!(r#""until":{end},"#), "");
        assert_eq!(PassedOn::parse(&endless), None);
    }

    #[cfg(feature = "supporter-key")]
    #[test]
    fn the_settings_of_the_player_are_read_as_they_are_stored() {
        let parsed = |text: &str| {
            let note = from_player_settings(&crate::supporter_key::public_key(), text, NOW * 1000)?;
            PassedOn::parse(&note)
        };
        // `{"look":"winter"}` as the store writes it. The status alone proves nothing.
        let file = r#"{"look.owned":["winter"],"look.selection":{"$data":"eyJsb29rIjoid2ludGVyIn0="},
            "support.status":{"kind":"supporter","source":"key"},"support.plan":"lifetime"}"#;
        let note = parsed(file).unwrap();
        assert!(!note.supporter && note.plan.is_none());
        assert_eq!(note.owned, ["winter"]);
        assert_eq!(note.selection, Some(LookSelection::of("winter")));
        for unreadable in [
            "",
            "{ nonsense",
            "[]",
            r#"{"support.key":"swiftly:protected"}"#,
        ] {
            assert_eq!(parsed(unreadable), None, "{unreadable}");
        }
    }
}
