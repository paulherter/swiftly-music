//! Which account something belongs to (`Kontokennung`).
//!
//! A downloaded track belongs to its account: under the server's id alone a second account would
//! see the first one's tracks and state. [`AccountKey`] is the server plus the user id;
//! [`ScopedId`] pairs it with an item id.

use serde::{Deserialize, Serialize};

/// Who is signed in at which server: the key for everything stored per account.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AccountKey {
    /// The server address as the account was added.
    pub server: String,
    /// The user's id on that server (Subsonic: the user name).
    pub user_id: String,
}

impl AccountKey {
    /// A key for `server` and `user_id`.
    pub fn new(server: impl Into<String>, user_id: impl Into<String>) -> Self {
        Self {
            server: server.into(),
            user_id: user_id.into(),
        }
    }

    /// **When two sign-ins are the same account**: same server (case and trailing slashes do not
    /// count) and same user.
    pub fn key(&self) -> String {
        let mut server = self.server.to_lowercase();
        while server.ends_with('/') {
            server.pop();
        }
        format!("{server}|{}", self.user_id)
    }

    /// A name that works as a file or folder name: FNV-1a (64 bit) of `server|user` as written,
    /// in hex. Unchanged from the Swift app, so folders written there are found again.
    pub fn storage_name(&self) -> String {
        let raw = format!("{}|{}", self.server, self.user_id);
        let mut value: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in raw.bytes() {
            value ^= u64::from(byte);
            value = value.wrapping_mul(0x0100_0000_01b3);
        }
        format!("{value:x}")
    }
}

/// An item id together with its account: the form that is safe where several accounts mix
/// (downloads, recently heard, the queue).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ScopedId {
    /// The owning account.
    pub account: AccountKey,
    /// The server's id of the item.
    pub id: String,
}

impl ScopedId {
    /// `id` of an item of `account`.
    pub fn new(account: AccountKey, id: impl Into<String>) -> Self {
        Self {
            account,
            id: id.into(),
        }
    }
}

impl std::fmt::Display for ScopedId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}#{}", self.account.key(), self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_ignores_server_case_and_any_number_of_trailing_slashes() {
        let a = AccountKey::new("https://M.Example///", "Anna");
        let b = AccountKey::new("https://m.example", "Anna");
        assert_eq!(a.key(), b.key());
        assert_eq!(a.key(), "https://m.example|Anna");
    }

    #[test]
    fn key_keeps_user_case_and_separates_users_and_servers() {
        let k = |s: &str, u: &str| AccountKey::new(s, u).key();
        assert_ne!(k("https://a", "Anna"), k("https://a", "anna"));
        assert_ne!(k("https://a", "x"), k("https://b", "x"));
        assert_eq!(k("/", "u"), "|u");
        assert_eq!(k("", ""), "|");
    }

    #[test]
    fn storage_name_is_stable_hex_and_uses_the_raw_spelling() {
        let a = AccountKey::new("https://m.example", "anna");
        assert_eq!(a.storage_name(), a.clone().storage_name());
        assert!(a.storage_name().chars().all(|c| c.is_ascii_hexdigit()));
        assert!(!a.storage_name().is_empty() && a.storage_name().len() <= 16);
        // Same account by `key()`, but a folder written for the other spelling is not reused.
        assert_ne!(
            a.storage_name(),
            AccountKey::new("https://m.example/", "anna").storage_name()
        );
        // FNV-1a of the empty-ish input "|" is the offset basis xor 0x7c times the prime.
        let expected = (0xcbf2_9ce4_8422_2325_u64 ^ 0x7c).wrapping_mul(0x0100_0000_01b3);
        assert_eq!(
            AccountKey::new("", "").storage_name(),
            format!("{expected:x}")
        );
    }

    #[test]
    fn scoped_id_equality_hash_and_display_follow_the_normalised_account() {
        use std::collections::HashSet;
        let a = ScopedId::new(AccountKey::new("https://m.example/", "anna"), "t1");
        assert_eq!(a.to_string(), "https://m.example|anna#t1");
        let other = ScopedId::new(AccountKey::new("https://m.example", "ben"), "t1");
        assert_ne!(a.to_string(), other.to_string());
        let set: HashSet<ScopedId> = [a.clone(), other].into_iter().collect();
        assert_eq!(set.len(), 2);
        assert!(set.contains(&a));
    }
}
