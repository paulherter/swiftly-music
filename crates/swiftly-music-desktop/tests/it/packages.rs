//! What the packages of `Werkzeuge/package-music.sh` install fits the program: its id, its name, its icon and its version.

use swiftly_music_desktop::{APP_ID, PRODUCT_NAME, VERSION, VERSION_ROW};

const DESKTOP_FILE: &str =
    include_str!("../../../../Distribution/music/de.paulherter.swiftly.music.desktop");
const PACKAGER: &str = include_str!("../../../../Werkzeuge/package-music.sh");
const RESOURCE: &str = include_str!("../../assets/swiftly-music.rc");

fn key(name: &str) -> Option<&'static str> {
    DESKTOP_FILE
        .lines()
        .find_map(|l| l.strip_prefix(name).and_then(|r| r.strip_prefix('=')))
}

#[test]
fn the_launcher_belongs_to_the_window() {
    assert_eq!(key("StartupWMClass"), Some(APP_ID));
    assert_eq!(key("Name"), Some(PRODUCT_NAME));
    assert_eq!(key("Exec"), Some("swiftly-music"));
    assert_eq!(key("Icon"), Some("swiftly-music"));
    assert!(PACKAGER.contains(&format!("ID={APP_ID}\n")));
    assert!(RESOURCE.contains("\"ProductName\", \"Swiftly Music\""));
}

/// Nothing of the Player's packages: the two apps stand side by side on one computer.
#[test]
fn the_packages_do_not_touch_the_player() {
    for word in ["swiftly-jellyfin", "swiftly-player", "Swiftly Player"] {
        assert!(!DESKTOP_FILE.contains(word), "{word}");
        assert!(!RESOURCE.contains(word), "{word}");
    }
    assert!(PACKAGER.contains("PKG=swiftly-music\n"));
}

#[test]
fn the_launcher_icons_have_round_corners() -> Result<(), String> {
    for side in [32_u32, 48, 64, 128, 256] {
        let path = format!(
            "{}/../../Distribution/music/icons/swiftly-music-{side}.png",
            env!("CARGO_MANIFEST_DIR")
        );
        let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
        let icon = swiftly_images::decode::decode(&bytes, 4096).map_err(|e| format!("{e:?}"))?;
        assert_eq!((icon.width, icon.height), (side, side), "{path}");
        let alpha = |x: u32, y: u32| icon.rgba[((y * side + x) * 4 + 3) as usize];
        let last = side - 1;
        for (x, y) in [(0, 0), (last, 0), (0, last), (last, last)] {
            assert_eq!(alpha(x, y), 0, "{path}: the corner ({x},{y}) is not cut");
        }
        assert_eq!(alpha(side / 2, side / 2), 255, "{path}");
    }
    Ok(())
}

/// Version and build number are the ones of the Apple apps. A snapshot without `project-music.yml` skips.
#[test]
fn the_version_is_the_one_of_the_apple_apps() -> Result<(), String> {
    let project = concat!(env!("CARGO_MANIFEST_DIR"), "/../../project-music.yml");
    let Ok(text) = std::fs::read_to_string(project) else {
        swiftly_test_support::skip!(Ok(()); "no project-music.yml here");
    };
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.trim().strip_prefix(key))
            .map(|v| v.trim().trim_matches('"').to_owned())
            .ok_or(format!("{key} is missing"))
    };
    assert_eq!(VERSION, value("MARKETING_VERSION:")?);
    let build = value("CURRENT_PROJECT_VERSION:")?;
    assert_eq!(VERSION_ROW, format!("{PRODUCT_NAME} {VERSION} ({build})"));
    Ok(())
}
