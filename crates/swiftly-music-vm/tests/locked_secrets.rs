//! A launch before the first unlock: the store has the accounts but does not hand them out yet.
//! The table of the own headers is one for the whole process, so the hosts here have names of their own.

#![allow(clippy::expect_used)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::{ManualSpawner, Rig, jellyfin};
use swiftly_accounts::{MemorySecretStore, SecretRead, SecretStore};
use swiftly_l10n::Locale;
use swiftly_music::accounts::ACCOUNTS_KEY;
use swiftly_music_vm::own_headers::OWN_HEADERS_KEY;
use swiftly_music_vm::{MusicCore, MusicHost, OwnHeader, SignInIntent};
use swiftly_runtime::FakeClock;

struct Vault {
    inside: Arc<MemorySecretStore>,
    locked: AtomicBool,
}

impl SecretStore for Vault {
    fn get(&self, name: &str) -> Option<String> {
        match self.read(name) {
            SecretRead::Value(value) => Some(value),
            _ => None,
        }
    }

    fn read(&self, name: &str) -> SecretRead {
        if self.locked.load(Ordering::SeqCst) {
            SecretRead::Unreadable
        } else {
            self.inside.read(name)
        }
    }

    fn set(&self, name: &str, value: &str) {
        self.inside.set(name, value);
    }

    fn remove(&self, name: &str) {
        self.inside.remove(name);
    }
}

fn sign_in(
    rig: &Rig,
    core: &MusicCore<swiftly_net::MockTransport>,
    spawner: &ManualSpawner,
    server: &str,
) {
    let clock = FakeClock::new();
    let vm = core.sign_in_vm(
        Locale::parse("de"),
        Arc::new(common::ClockSleeper(clock.clone())),
        Arc::new(clock),
    );
    vm.send(SignInIntent::SubmitAddress {
        address: server.into(),
        headers: vec![],
    });
    spawner.poll_all();
    vm.send(SignInIntent::SubmitCredentials {
        name: "anna".into(),
        password: "pw".into(),
    });
    spawner.poll_all();
    assert!(!rig.transport.requests().is_empty());
}

#[test]
fn a_sign_in_after_a_locked_launch_keeps_the_stored_accounts_and_headers() {
    let first = Rig::new(jellyfin());
    sign_in(
        &first,
        &first.core,
        &first.spawner,
        "https://vault1.example.de",
    );
    let key = first.core.accounts().active().expect("account").key.clone();
    let gate = vec![OwnHeader::new("X-Gate", "made-up-value")];
    first.core.set_own_headers(&key, &gate);

    let vault = Arc::new(Vault {
        inside: Arc::clone(&first.secrets),
        locked: AtomicBool::new(true),
    });
    let spawner = Arc::new(ManualSpawner::default());
    let core = MusicCore::new(MusicHost {
        transport: Arc::clone(&first.transport),
        secrets: Arc::<Vault>::clone(&vault),
        store: Arc::clone(&first.store) as _,
        spawner: Arc::<ManualSpawner>::clone(&spawner),
        data_dir: first.dir.join("again"),
        install_id: "install1".into(),
        device_name: "Test".into(),
        app_version: "1.0.0".into(),
    })
    .expect("core");
    assert!(!core.accounts().signed_in(), "nothing can be read yet");

    vault.locked.store(false, Ordering::SeqCst);
    sign_in(&first, &core, &spawner, "https://vault2.example.de");
    assert_eq!(core.account_list().expect("list").accounts().len(), 2);
    assert_eq!(
        first
            .restarted()
            .core
            .account_list()
            .expect("list")
            .accounts()
            .len(),
        2
    );

    // A header taken away while the store is locked does not come back with the next change.
    vault.locked.store(true, Ordering::SeqCst);
    core.set_own_headers(&key, &[]);
    vault.locked.store(false, Ordering::SeqCst);
    let other = core.accounts().active().expect("account").key.clone();
    core.set_own_headers(&other, &gate);
    let stored = first.secrets.get(OWN_HEADERS_KEY).expect("stored");
    assert!(stored.contains("vault2") && !stored.contains("vault1"));
}

#[test]
fn accounts_are_there_after_the_unlock_without_a_new_sign_in() {
    let first = Rig::new(jellyfin());
    sign_in(
        &first,
        &first.core,
        &first.spawner,
        "https://vault3.example.de",
    );
    let key = first.core.accounts().active().expect("account").key.clone();
    let stored = first.secrets.get(ACCOUNTS_KEY).expect("stored");
    assert!(!first.core.accounts_unreadable());

    let vault = Arc::new(Vault {
        inside: Arc::clone(&first.secrets),
        locked: AtomicBool::new(true),
    });
    let core = MusicCore::new(MusicHost {
        transport: Arc::clone(&first.transport),
        secrets: Arc::<Vault>::clone(&vault),
        store: Arc::clone(&first.store) as _,
        spawner: Arc::new(ManualSpawner::default()),
        data_dir: first.dir.join("unlock"),
        install_id: "install1".into(),
        device_name: "Test".into(),
        app_version: "1.0.0".into(),
    })
    .expect("core");
    assert!(core.accounts_unreadable());

    let before = core.version();
    assert!(!core.reread_accounts(), "still locked");
    assert!(core.accounts_unreadable());
    assert_eq!(core.version(), before);
    assert_eq!(first.secrets.get(ACCOUNTS_KEY).as_ref(), Some(&stored));

    vault.locked.store(false, Ordering::SeqCst);
    assert!(
        core.accounts_unreadable(),
        "nobody knows yet whether there are accounts"
    );
    assert!(core.reread_accounts());
    assert!(!core.accounts_unreadable());
    assert!(core.version() > before, "the screens hear of it");
    assert_eq!(core.accounts().active().expect("account").key, key);
    assert!(core.active_source().is_some());
    assert_eq!(first.secrets.get(ACCOUNTS_KEY), Some(stored));

    // Asked again it changes nothing.
    let after = core.version();
    assert!(core.reread_accounts());
    assert_eq!(core.version(), after);
}

#[test]
fn an_unlocked_store_without_accounts_leads_to_the_sign_in() {
    let first = Rig::new(jellyfin());
    let vault = Arc::new(Vault {
        inside: Arc::new(MemorySecretStore::default()),
        locked: AtomicBool::new(true),
    });
    let core = MusicCore::new(MusicHost {
        transport: Arc::clone(&first.transport),
        secrets: Arc::<Vault>::clone(&vault),
        store: Arc::clone(&first.store) as _,
        spawner: Arc::new(ManualSpawner::default()),
        data_dir: first.dir.join("empty"),
        install_id: "install1".into(),
        device_name: "Test".into(),
        app_version: "1.0.0".into(),
    })
    .expect("core");
    assert!(core.accounts_unreadable());
    vault.locked.store(false, Ordering::SeqCst);
    assert!(!core.reread_accounts());
    assert!(!core.accounts_unreadable());
}
