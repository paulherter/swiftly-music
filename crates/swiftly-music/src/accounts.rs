//! **Several accounts, also on different servers, and which one is active** (`Konten.swift`).
//!
//! Same rules as the account bundle of the player: signing in a second time with the same account
//! must not list it twice; removing the active one makes another active; and the single sign-in of
//! an older version lives on as the first account. Each rule is tested without a device.
//!
//! The list is persisted through the `SecretStore` seam of `swiftly-accounts` under
//! [`ACCOUNTS_KEY`]. The JSON keys are the Swift Codable keys (`konten`, `aktiv`), so a list
//! written by the old app reads here.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use swiftly_accounts::SecretStore;

use crate::ids::AccountKey;

/// The secret store key of the account list.
pub const ACCOUNTS_KEY: &str = "musik.konten";
/// The key of the single sign-in of older versions; migrated into the list.
pub const LEGACY_ACCOUNT_KEY: &str = "musik.zugang";

/// A stored account, whatever the server: the app keeps its sign-in (token or access data) in it;
/// here only whom it belongs to counts.
pub trait AccountEntry: Serialize + DeserializeOwned + Clone + PartialEq {
    /// The account this entry signs in.
    fn account_key(&self) -> AccountKey;
}

/// Several accounts and the active one. Never empty.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountList<E: AccountEntry> {
    accounts: Vec<E>,
    active_key: String,
}

impl<E: AccountEntry> AccountList<E> {
    /// A list with one account, which is active.
    pub fn new(first: E) -> Self {
        let active_key = first.account_key().key();
        Self {
            accounts: vec![first],
            active_key,
        }
    }

    /// From stored values; `None` when there is nothing. A pointer into the void means the first.
    pub fn from_parts(accounts: Vec<E>, active: Option<&AccountKey>) -> Option<Self> {
        let first = accounts.first()?;
        let active_key = active.map_or_else(|| first.account_key().key(), AccountKey::key);
        Some(Self {
            accounts,
            active_key,
        })
    }

    /// In the order they were added.
    pub fn accounts(&self) -> &[E] {
        &self.accounts
    }

    /// The account the app is signed in with now. If the pointer points nowhere the first counts:
    /// a list without an active account does not exist.
    pub fn active(&self) -> &E {
        self.accounts
            .iter()
            .find(|a| a.account_key().key() == self.active_key)
            .unwrap_or(&self.accounts[0])
    }

    /// The others, in their order.
    pub fn others(&self) -> Vec<&E> {
        let active = self.active().account_key().key();
        self.accounts
            .iter()
            .filter(|a| a.account_key().key() != active)
            .collect()
    }

    /// **Takes an account in and makes it active.** If it is already there, the new sign-in
    /// replaces the old one in its place: a new token, a changed server name.
    pub fn add(&mut self, new: E) {
        let key = new.account_key().key();
        match self
            .accounts
            .iter()
            .position(|a| a.account_key().key() == key)
        {
            Some(i) => self.accounts[i] = new,
            None => self.accounts.push(new),
        }
        self.active_key = key;
    }

    /// A list from what was there and the new account.
    pub fn added(new: E, existing: Option<Self>) -> Self {
        match existing {
            None => Self::new(new),
            Some(mut list) => {
                list.add(new);
                list
            }
        }
    }

    /// Switches to an account that exists; an unknown one changes nothing.
    pub fn switch_to(&mut self, key: &AccountKey) {
        let key = key.key();
        if self.accounts.iter().any(|a| a.account_key().key() == key) {
            self.active_key = key;
        }
    }

    /// **Without this account**; `None` if none is left. If it was the active one, the next in the
    /// row becomes active, at the end the one before. Signing out affects only that account.
    pub fn removed(&self, key: &AccountKey) -> Option<Self> {
        let key = key.key();
        let Some(i) = self
            .accounts
            .iter()
            .position(|a| a.account_key().key() == key)
        else {
            return Some(self.clone());
        };
        let mut rest = self.accounts.clone();
        rest.remove(i);
        if rest.is_empty() {
            return None;
        }
        let was_active = key == self.active().account_key().key();
        let active = if was_active {
            rest[i.min(rest.len() - 1)].account_key()
        } else {
            self.active().account_key()
        };
        Self::from_parts(rest, Some(&active))
    }

    /// **Reads the stored data**: the new list, or the single sign-in of before. If the list fails
    /// to read, the single one counts: better one account than the sign-in screen.
    pub fn from_storage(list: Option<&str>, single: Option<&str>) -> Option<Self> {
        if let Some(parsed) = list.and_then(|t| serde_json::from_str::<Self>(t).ok()) {
            return Some(parsed);
        }
        let old: E = serde_json::from_str(single?).ok()?;
        Some(Self::new(old))
    }

    /// The list as JSON text.
    pub fn to_json(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    /// Reads the list from the store (migrating the single sign-in of older versions).
    pub fn load(store: &dyn SecretStore) -> Option<Self> {
        Self::from_storage(
            store.get(ACCOUNTS_KEY).as_deref(),
            store.get(LEGACY_ACCOUNT_KEY).as_deref(),
        )
    }

    /// Writes the list; `None` clears both keys. The old single key goes only when the list lies
    /// safe.
    pub fn save(store: &dyn SecretStore, list: Option<&Self>) {
        let Some(json) = list.and_then(Self::to_json) else {
            store.remove(ACCOUNTS_KEY);
            store.remove(LEGACY_ACCOUNT_KEY);
            return;
        };
        store.set(ACCOUNTS_KEY, &json);
        store.remove(LEGACY_ACCOUNT_KEY);
    }
}

#[derive(Serialize)]
struct WireOut<'a, E> {
    konten: &'a [E],
    aktiv: String,
}

#[derive(Deserialize)]
struct WireIn {
    konten: Vec<serde_json::Value>,
    #[serde(default)]
    aktiv: Option<String>,
}

impl<E: AccountEntry> Serialize for AccountList<E> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireOut {
            konten: &self.accounts,
            aktiv: self.active().account_key().key(),
        }
        .serialize(serializer)
    }
}

impl<'de, E: AccountEntry> Deserialize<'de> for AccountList<E> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = WireIn::deserialize(deserializer)?;
        // An entry that cannot be read costs only itself.
        let accounts: Vec<E> = wire
            .konten
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect();
        let first = accounts
            .first()
            .ok_or_else(|| serde::de::Error::custom("no accounts"))?;
        let active_key = match wire.aktiv {
            Some(key) if !key.is_empty() => key,
            _ => first.account_key().key(),
        };
        Ok(Self {
            accounts,
            active_key,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftly_accounts::MemorySecretStore;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Probe {
        server: String,
        user: String,
        #[serde(default = "token_a")]
        token: String,
    }

    fn token_a() -> String {
        "a".into()
    }

    impl Probe {
        fn new(server: &str, user: &str) -> Self {
            Self {
                server: server.into(),
                user: user.into(),
                token: token_a(),
            }
        }
    }

    impl AccountEntry for Probe {
        fn account_key(&self) -> AccountKey {
            AccountKey::new(&self.server, &self.user)
        }
    }

    fn anna() -> Probe {
        Probe::new("https://musik.example", "anna")
    }
    fn ben() -> Probe {
        Probe::new("https://musik.example", "ben")
    }
    fn cleo() -> Probe {
        Probe::new("http://navidrome.local:4533", "cleo")
    }

    // "Das erste Konto gilt"
    #[test]
    fn the_first_account_is_active() {
        let list = AccountList::added(anna(), None);
        assert_eq!(list.accounts(), [anna()]);
        assert_eq!(list.active(), &anna());
        assert!(list.others().is_empty());
    }

    // "Ein weiteres Konto kommt hinten dazu und gilt, auch auf einem anderen Server"
    #[test]
    fn another_account_is_appended_and_active_also_on_another_server() {
        let mut list = AccountList::new(anna());
        list.add(ben());
        list.add(cleo());
        assert_eq!(list.accounts(), [anna(), ben(), cleo()]);
        assert_eq!(list.active(), &cleo());
        assert_eq!(list.others(), [&anna(), &ben()]);
    }

    // "Dasselbe Konto noch einmal ersetzt die alte Anmeldung an ihrer Stelle"
    #[test]
    fn the_same_account_again_replaces_the_old_sign_in_in_place() {
        let mut list = AccountList::new(anna());
        list.add(ben());
        let new_anna = Probe {
            token: "b".into(),
            ..Probe::new("https://MUSIK.example/", "anna")
        };
        list.add(new_anna.clone());
        assert_eq!(list.accounts().len(), 2);
        assert_eq!(list.accounts()[0].token, "b");
        assert_eq!(list.active(), &new_anna);
    }

    // "Wechseln nur zu einem Konto, das es gibt"
    #[test]
    fn switching_only_to_an_account_that_exists() {
        let mut list = AccountList::new(anna());
        list.add(ben());
        list.switch_to(&anna().account_key());
        assert_eq!(list.active(), &anna());
        list.switch_to(&cleo().account_key());
        assert_eq!(list.active(), &anna());
    }

    // "Wird das aktive entfernt, gilt das nächste, am Ende das davor"
    #[test]
    fn removing_the_active_one_activates_the_next_at_the_end_the_one_before() {
        let mut list = AccountList::new(anna());
        list.add(ben());
        list.add(cleo());
        list.switch_to(&ben().account_key());
        let without_ben = list.removed(&ben().account_key()).expect("rest");
        assert_eq!(without_ben.accounts(), [anna(), cleo()]);
        assert_eq!(without_ben.active(), &cleo());
        let without_cleo = without_ben.removed(&cleo().account_key()).expect("rest");
        assert_eq!(without_cleo.active(), &anna());
    }

    // "Ein anderes als das aktive entfernen lässt das aktive stehen"
    #[test]
    fn removing_another_one_keeps_the_active_one() {
        let mut list = AccountList::new(anna());
        list.add(ben());
        let rest = list.removed(&anna().account_key()).expect("rest");
        assert_eq!(rest.active(), &ben());
    }

    // "Ohne das letzte Konto bleibt keine Reihe"
    #[test]
    fn without_the_last_account_no_list_is_left() {
        assert!(
            AccountList::new(anna())
                .removed(&anna().account_key())
                .is_none()
        );
    }

    // "Die Reihe übersteht die Ablage samt aktivem Konto"
    #[test]
    fn the_list_survives_storage_with_its_active_account() {
        let mut list = AccountList::new(anna());
        list.add(ben());
        list.switch_to(&anna().account_key());
        let json = list.to_json().expect("json");
        let read = AccountList::<Probe>::from_storage(Some(&json), None).expect("read");
        assert_eq!(read, list);
        assert_eq!(read.active(), &anna());
    }

    // "Die Anmeldung von vorher wird das erste Konto"
    #[test]
    fn the_sign_in_of_before_becomes_the_first_account() {
        let old = serde_json::to_string(&anna()).expect("json");
        let list = AccountList::<Probe>::from_storage(None, Some(&old)).expect("read");
        assert_eq!(list.accounts(), [anna()]);
    }

    // "Eine kaputte Reihe fällt auf die alte Anmeldung zurück, ein kaputter Eintrag nur auf sich"
    #[test]
    fn a_broken_list_falls_back_to_the_old_sign_in_a_broken_entry_costs_only_itself() {
        let old = serde_json::to_string(&anna()).expect("json");
        let junk = r#"{"konten": 3}"#;
        let from_junk = AccountList::<Probe>::from_storage(Some(junk), Some(&old)).expect("old");
        assert_eq!(from_junk.accounts(), [anna()]);

        let half = r#"{"konten": [{"server": "https://musik.example", "user": "ben", "token": "a"}, {"falsch": 1}],
                       "aktiv": "nichts"}"#;
        let list = AccountList::<Probe>::from_storage(Some(half), None).expect("half");
        assert_eq!(list.accounts(), [ben()]);
        assert_eq!(list.active(), &ben());
        assert!(AccountList::<Probe>::from_storage(None, None).is_none());
    }

    #[test]
    fn the_same_account_ignores_case_and_trailing_slash() {
        let a = AccountKey::new("https://MUSIK.example//", "x");
        let b = AccountKey::new("https://musik.example", "x");
        assert_eq!(a.key(), b.key());
        assert_ne!(a.key(), AccountKey::new("https://musik.example", "y").key());
    }

    // "Die Ablage eines Kontos heißt je Server und Benutzer anders"
    #[test]
    fn the_storage_name_differs_per_server_and_user() {
        let a = AccountKey::new("https://a.example", "1");
        let b = AccountKey::new("https://a.example", "2");
        assert_ne!(a.storage_name(), b.storage_name());
        assert_eq!(
            a.storage_name(),
            AccountKey::new("https://a.example", "1").storage_name()
        );
    }

    #[test]
    fn the_store_round_trip_migrates_the_single_key_and_clears_both() {
        let store = MemorySecretStore::new();
        store.set(
            LEGACY_ACCOUNT_KEY,
            &serde_json::to_string(&anna()).expect("json"),
        );
        let list = AccountList::<Probe>::load(&store).expect("migrated");
        assert_eq!(list.accounts(), [anna()]);
        AccountList::save(&store, Some(&list));
        assert!(store.get(ACCOUNTS_KEY).is_some());
        assert!(store.get(LEGACY_ACCOUNT_KEY).is_none());
        assert_eq!(AccountList::<Probe>::load(&store), Some(list));
        AccountList::<Probe>::save(&store, None);
        assert!(store.get(ACCOUNTS_KEY).is_none());
        assert!(AccountList::<Probe>::load(&store).is_none());
    }
}
