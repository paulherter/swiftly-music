# One settings row, all files

Follow the switch `playback.lyrics_online` ("Lyrics from the web"). It is on by default and synced between a person's devices. `grep -rni "lyrics_\{0,1\}online" crates Sources/Music Android Packages` shows every place; do the same for your key.

## Core, once for all systems

| Step | File | What |
|---|---|---|
| 1 | `crates/swiftly-settings/src/keys.rs` | the key: name, default, scope (`Synced` follows the person, `Device` stays here), and where it is used. The name is saved on people's devices and never changes again. New names are English |
| 2 | `crates/swiftly-music-vm/src/settings.rs` | the value in `MusicSettingsPart`, an intent to change it, one line that reads and one that writes |
| 3 | `crates/swiftly-music-uniffi/src/connect.rs` | the same value and the same intent for Swift and Kotlin, and both conversions. Then write the bindings again (`.agents/skills/build-and-run/SKILL.md`) |
| 4 | `Packages/SwiftlyMusicCore/Sources/SwiftlyMusicCore/MusicSettingsModel.swift` | a function that sets it, for the Apple screens |
| 5 | `translations/de/app.json`, `translations/en/app.json` | the title. No second line that explains |
| 6, only `Synced` | `crates/swiftly-settings/src/sync.rs`, `crates/swiftly-sync/src/settings.rs` | the key in both lists |

Then use the value where it does something. `lyrics_online` is read in `crates/swiftly-music-vm/src/player.rs`: the core does it, and every system has it at once.

## Each system

The rows are drawn by each screen. Keep group, order and words the same everywhere.

| System | File | What |
|---|---|---|
| iPhone | `Sources/Music/iOS/Settings/MusicSettingsScreen.swift` | a `SwiftlyRow` with a switch in the right group |
| iPad | `Sources/Music/Wide/Settings/WidePlaybackPages.swift` | the same row |
| Mac | `Sources/Music/Wide/Settings/WindowPages.swift` | the same row |
| Apple TV | `Sources/Music/TV/MusicTVSettings.swift` | a spot for the focus, in its area **and** in the list of spots |
| | `Sources/Music/TV/MusicTVSettingsPages.swift` | the row |
| Android phone, tablet | `Android/music/src/main/java/de/paulherter/swiftly/music/SettingsPages.kt` | the row |
| Android TV | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvProfile.kt` | a spot, and its place in `tvSettingsSpots` |
| | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvSettingsPages.kt` | the row |
| Windows, Linux | `crates/swiftly-music-desktop/src/view/settings/pages.rs` | the row, with the key as its name |

On a TV the row and its spot belong together: a spot without a row, or a row without one, and the remote gets stuck.

## Tests that must know it

| File | What |
|---|---|
| `crates/swiftly-music-vm/tests/settings.rs` | default, change, what is saved |
| `crates/swiftly-settings/tests/it/settings.rs` | the list of names, the defaults, the synced ones |
| `Android/music/src/test/java/de/paulherter/swiftly/music/tv/TvSettingsTest.kt` | the spots on Android TV |
| `crates/swiftly-music-desktop/tests/it/settings.rs` | the row on desktop |

And one test of your own that changes it and sees the effect, like the ones for lyrics in `crates/swiftly-music-vm/tests/player.rs`. `cargo test -p swiftly-music-vm -p swiftly-settings -p swiftly-sync` runs the core part.
