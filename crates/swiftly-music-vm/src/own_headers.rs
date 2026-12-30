//! **The user's own request headers** for a server behind a gateway (Cloudflare Access, Authelia, Pangolin), by the
//! Player's rules: the table is `swiftly_jellyfin::OwnHeaders`, keyed by the server's address, so only requests to that
//! server carry them. It is kept in the secret store, because a value is a password in all but name; nothing here logs one.

use swiftly_accounts::{SecretRead, SecretStore};
use swiftly_jellyfin::{OwnHeader, OwnHeaders};
use swiftly_net::{HttpRequest, ServerMove, Url};

/// Where the table lives in the secret store.
pub const OWN_HEADERS_KEY: &str = "musik.eigene_header";

/// Sets the headers of the request's server on the request (nothing for a server without any). A second call changes nothing.
pub fn apply(request: &mut HttpRequest) {
    OwnHeaders::apply(request);
}

/// The headers a host adds to a request of its own to `url` (downloads, the web socket).
pub fn of(url: &str) -> Vec<OwnHeader> {
    Url::parse(url)
        .map(|url| OwnHeaders::of(&url))
        .unwrap_or_default()
}

/// A name the app sets itself.
pub fn locked(name: &str) -> bool {
    OwnHeaders::is_locked(name)
}

/// The whole table as text, for a host with a picture loader of its own. It holds secrets: never log it.
pub fn table() -> String {
    OwnHeaders::store()
}

/// Reads the stored table; what this run already holds is newer and stays.
pub(crate) fn load(secrets: &dyn SecretStore) {
    if let Some(stored) = secrets.get(OWN_HEADERS_KEY) {
        OwnHeaders::join(&stored, &[]);
    }
}

fn write(secrets: &dyn SecretStore) {
    if OwnHeaders::is_empty() {
        secrets.remove(OWN_HEADERS_KEY);
    } else {
        secrets.set(OWN_HEADERS_KEY, &OwnHeaders::store());
    }
}

/// What the core remembers next to the table: the address check whose sign-in is still open, and changes that could not be
/// stored yet.
#[derive(Default)]
pub(crate) struct HeaderDesk {
    /// Moves with every check that begins or is left; a check that ends late finds another number.
    number: u64,
    check: Option<Check>,
    /// Servers changed while the store could not be read. What is stored for them is out of date.
    unsaved: Vec<Url>,
}

/// One address check: the headers just typed are down for every address it may ask, until somebody has signed in there.
struct Check {
    /// The addresses it touches, each with what stood there before.
    before: Vec<(Url, Vec<OwnHeader>)>,
    typed: bool,
    changed: bool,
}

impl HeaderDesk {
    /// Stores the table. `changed`: the servers whose headers were set or taken away since the last time. Everything else
    /// that is stored stays, also when it could not be read at the start; while it cannot be read (the keychain of a locked
    /// device) nothing is written, and the next time makes up for it.
    pub(crate) fn save(&mut self, secrets: &dyn SecretStore, changed: &[Url]) {
        self.unsaved.extend_from_slice(changed);
        match secrets.read(OWN_HEADERS_KEY) {
            SecretRead::Value(stored) => OwnHeaders::join(&stored, &self.unsaved),
            SecretRead::Missing => {}
            SecretRead::Unreadable => return,
        }
        self.unsaved.clear();
        write(secrets);
    }

    /// Reads the stored table again; what was changed while it could not be read stays changed. Writes nothing.
    pub(crate) fn reread(&self, secrets: &dyn SecretStore) {
        if let Some(stored) = secrets.get(OWN_HEADERS_KEY) {
            OwnHeaders::join(&stored, &self.unsaved);
        }
    }

    /// Forgets the headers of a server nobody is signed in at any more; `others` are the servers still in use.
    pub(crate) fn forget(&mut self, secrets: &dyn SecretStore, server: &str, others: &[String]) {
        let Ok(server) = Url::parse(server) else {
            return;
        };
        let others: Vec<Url> = others.iter().filter_map(|o| Url::parse(o).ok()).collect();
        // Joined before, not after: that would bring back what has just gone.
        let readable = match secrets.read(OWN_HEADERS_KEY) {
            SecretRead::Value(stored) => {
                OwnHeaders::join(&stored, &self.unsaved);
                true
            }
            SecretRead::Missing => true,
            SecretRead::Unreadable => false,
        };
        let gone = OwnHeaders::forget_server(&server, &others);
        if !readable {
            self.unsaved.push(server);
        } else if gone || !self.unsaved.is_empty() {
            self.unsaved.clear();
            write(secrets);
        }
    }

    /// An address check begins. `in_use`: somebody is signed in at the server. Without typed headers that server keeps the
    /// ones it has; any other starts with none, so headers of an earlier try do not go along unseen. Gives the number of
    /// the check.
    pub(crate) fn begin(&mut self, typed: &[OwnHeader], asked: &[&str], in_use: bool) -> u64 {
        self.leave();
        let typed = OwnHeaders::cleaned(typed);
        let before: Vec<_> = asked
            .iter()
            .filter_map(|a| Url::parse(a).ok())
            .map(|url| {
                let was = OwnHeaders::registered(&url);
                (url, was)
            })
            .collect();
        let changed = !typed.is_empty() || !in_use;
        if changed {
            for (url, _) in &before {
                OwnHeaders::set_down(&typed, url);
            }
        }
        self.check = Some(Check {
            before,
            typed: !typed.is_empty(),
            changed,
        });
        self.number
    }

    /// The server of check `number` answered at `at` and has moved to `moved` under the same name, if at all. Gives the
    /// address to go on with; the headers are there and nowhere else. `None` for a check that was left.
    pub(crate) fn settled(
        &mut self,
        number: u64,
        at: &str,
        moved: Option<&ServerMove>,
    ) -> Option<String> {
        if number != self.number {
            return None;
        }
        let check = self.check.as_mut()?;
        let here = Url::parse(at).ok();
        let mut was_here = None;
        for (url, was) in &check.before {
            if Some(url) == here.as_ref() {
                was_here = Some(was.clone());
            } else if check.changed {
                OwnHeaders::set_down(was, url);
            }
        }
        if let Some(to) = moved.and_then(|m| Url::parse(&m.to).ok())
            && !check.before.iter().any(|(url, _)| *url == to)
        {
            let was = OwnHeaders::registered(&to);
            check.before.push((to, was));
        }
        Some(OwnHeaders::settled(at, moved, check.typed, was_here))
    }

    /// Check `number` ended without a server to sign in to, or nobody waits for it any more.
    pub(crate) fn refused(&mut self, number: u64) {
        if number == self.number {
            self.leave();
        }
    }

    /// The sign-in is left: the table is as it was before its address check. Returns whether there was one.
    pub(crate) fn leave(&mut self) -> bool {
        self.number += 1;
        let Some(check) = self.check.take() else {
            return false;
        };
        for (url, was) in &check.before {
            OwnHeaders::set_down(was, url);
        }
        true
    }

    /// Somebody has signed in: the headers of the check stay.
    pub(crate) fn keep(&mut self) {
        self.number += 1;
        self.check = None;
    }
}
