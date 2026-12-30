//! The support of the Player on the same computer: a key that holds unlocks, nothing else does, and its file stays as it is.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use swiftly_music_desktop::looks::{Looks, LooksShown};
use swiftly_music_desktop::player_support::{self, Seen};
use swiftly_settings::{JsonFileStore, KeyValueStore, MemoryStore, Value};
use swiftly_support::supporter_key::{TEST_PUBLIC_KEY_BASE64, decode_public_key};
use swiftly_support::{Calendar, LookSelection};

// Keys of the test pair (`swiftly-support/tests/it/supporter_key.rs`); no app counts them.
const MONTHLY: &str = "SS2-AIAACAKRBBISOAAREIZUIVLGO6EJTKV3ZTO65722N7B2WICNF3VXWHLLDQOVVU6UNFIEFEBC2EJZ7HTDYFTQ63RSH5W55ZLFZZL5AY2GQEBGUIFKT5DSDMC7WI4FHJSAAXDLBFOKR2DH2NC5565OHLIP";
const LIFETIME: &str = "SS2-AIAACASRBAAAB77O3XGLXKUZRB3WMVKEGMRBCAAHDD6WZNFCPGHPSRYLTY46EOCMCQPD7HWRLPQ2ALYGOGHETIIDG2WKJXHZOG6ZXT6CNFHISLXS5C7QNROB6W3CRGYQYTKLEVSSJ4UAS";
const MARKED_TEST: &str = "SS2-AIAQCASRBAAAB77O3XGLXKUZRB3WMVKEGMRBCAFEKIVZPSPBPNLQIYYZKR4IB6RODDCCFVB3P7NC5ARBF2ROUZ3TDJGNURUP2Z53XUZLXPD36X7BZL4JX5BJWM2G6JVBTYEZOWCASE5Q6";
const OTHER_APP: &str = "SS2-AIAAEASRBAAAAAAREIZUIVLGO6EJTKV3ZTO6574WLEGQ2BL33KQDBU5LMGRMF4S3TQO3TVNLLKZ6HEXJA3X66OUNIES53NNXBWBEEMK5JQZOKNXMYTHAT2CYEIDMPEXWJQVYGHESCVNQQ";
/// The last moment of the monthly key, 18.11.2026, and the first one after it.
const ENDS: i64 = 1_794_960_000_000;

/// The folder of an invented Player.
struct Player(PathBuf);

impl Player {
    fn new(name: &str) -> Self {
        let name = format!("swiftly-music-player-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(std::fs::create_dir_all(&dir).is_ok());
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("settings.json")
    }

    /// Settings as the Player's own store writes them: it wears Neon, picked Winter up and says of itself that it is
    /// supported.
    fn keeps(self, key: Option<&str>) -> Self {
        let written = JsonFileStore::open(self.file()).and_then(|store| {
            if let Some(key) = key {
                store.set("support.key", Value::Str(key.to_owned()))?;
            }
            let status = r#"{"kind":"supporter","source":"key"}"#;
            store.set("support.status", Value::Str(status.to_owned()))?;
            store.set("support.plan", Value::Str("lifetime".to_owned()))?;
            store.set("look.owned", Value::StrList(vec!["winter".to_owned()]))?;
            let neon = LookSelection::of("neonNight").encoded();
            store.set("look.selection", Value::Data(neon))?;
            store.set("player.volume", Value::Double(0.5))
        });
        assert!(written.is_ok(), "{written:?}");
        self
    }

    fn seen(&self, now_ms: i64) -> Seen {
        player_support::read(&self.0, &trusted(), now_ms)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn trusted() -> Vec<u8> {
    decode_public_key(TEST_PUBLIC_KEY_BASE64).map_or_else(Vec::new, |k| k.to_vec())
}

/// Music started for the first time beside that Player.
fn started(seen: &Seen) -> LooksShown {
    let now = seen.at as f64;
    let settings: Arc<dyn KeyValueStore> = Arc::new(MemoryStore::new());
    Looks::beside(settings, seen, now, Calendar::UTC).shown(now, Calendar::UTC)
}

fn worn(shown: &LooksShown) -> Option<&'static str> {
    shown.offers.iter().find(|o| o.worn).map(|o| o.look.id)
}

/// What can be seen of a folder: every name in it with its bytes, times and rights.
fn state(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut all: Vec<String> = entries
        .map(|e| {
            let about = e.metadata().map(|m| (m.modified().ok(), m.permissions()));
            format!(
                "{:?} {about:?} {:?}",
                e.path(),
                std::fs::read(e.path()).ok()
            )
        })
        .collect();
    all.sort();
    all
}

#[test]
fn a_key_that_holds_unlocks_and_brings_the_look_of_the_player() {
    let player = Player::new("holds").keeps(Some(LIFETIME));
    let before = state(&player.0);
    let shown = started(&player.seen(ENDS));
    assert!(shown.supporter);
    assert_eq!(worn(&shown), Some("neonNight"));
    assert!(shown.offers.iter().all(|o| !o.locked));
    assert_eq!(state(&player.0), before, "the Player's folder is as it was");
}

#[test]
fn a_monthly_key_counts_up_to_its_last_day() {
    let player = Player::new("monthly").keeps(Some(MONTHLY));
    assert!(started(&player.seen(ENDS - 1)).supporter);
    let after = started(&player.seen(ENDS));
    assert!(!after.supporter);
    assert_eq!(worn(&after), Some("original"));
}

#[test]
fn neither_a_wrong_key_nor_the_status_alone_unlocks() {
    let cut = &LIFETIME[..LIFETIME.len() - 4];
    let turned = LIFETIME.replace("SRBAAAB77", "SRBAAAB76");
    for key in [
        None,
        Some(""),
        Some("SS2-AAAA"),
        Some(cut),
        Some(&turned),
        Some(MARKED_TEST),
        Some(OTHER_APP),
    ] {
        let player = Player::new("wrong").keeps(key);
        let shown = started(&player.seen(ENDS));
        assert!(!shown.supporter, "{key:?}");
        assert_eq!(worn(&shown), Some("original"), "{key:?}");
        // What was a gift stays one, and only that.
        let open = |id| shown.offers.iter().any(|o| o.look.id == id && !o.locked);
        assert!(!open("neonNight") && !open("gold"), "{key:?}");
    }
    // The real shop never signed a key of the test pair.
    let player = Player::new("real").keeps(Some(LIFETIME));
    let real = swiftly_support::supporter_key::public_key();
    assert!(!started(&player_support::read(&player.0, &real, ENDS)).supporter);
}

#[test]
fn a_player_that_cannot_be_read_says_nothing_and_is_left_alone() {
    let player = Player::new("broken");
    assert_eq!(player.seen(ENDS), Seen::nothing(ENDS / 1000), "no file");
    assert!(state(&player.0).is_empty());
    for bytes in [&b""[..], b"{ nonsense", b"[1]", b"\xff\xfe"] {
        assert!(std::fs::write(player.file(), bytes).is_ok());
        let before = state(&player.0);
        assert_eq!(player.seen(ENDS).note, None, "{bytes:?}");
        assert_eq!(state(&player.0), before);
    }
    let gone = player.0.join("not-there");
    assert_eq!(player_support::read(&gone, &trusted(), ENDS).note, None);
    assert!(!gone.exists());
}

#[test]
fn a_test_never_reads_the_player_of_the_person_at_this_computer() {
    assert_eq!(swiftly_desktop::store::player_dir(), None);
    assert_eq!(player_support::look().note, None);
}
