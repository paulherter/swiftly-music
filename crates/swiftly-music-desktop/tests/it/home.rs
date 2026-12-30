//! The app's own folder.

use swiftly_music_desktop::home;

fn fresh(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("swiftly-music-home-{name}-{}", std::process::id()))
}

#[test]
fn the_installation_keeps_its_id() {
    let dir = fresh("id");
    let first = home::open(&dir).map(|s| s.install_id).unwrap_or_default();
    let second = home::open(&dir).map(|s| s.install_id).unwrap_or_default();
    assert_eq!(first.len(), 32);
    assert_eq!(first, second);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_broken_settings_file_does_not_stop_the_start() {
    let dir = fresh("broken");
    assert!(std::fs::create_dir_all(&dir).is_ok());
    assert!(std::fs::write(dir.join("settings.json"), "{ nonsense").is_ok());
    assert!(home::open(&dir).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}
