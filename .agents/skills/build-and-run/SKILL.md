---
name: build-and-run
description: Set up, build, run and test Swiftly Music on Windows, Linux, iPhone, iPad, Mac, Apple TV, Android and Android TV, only the part that changed, with a test server and invented music. Use before the first build, to see a change running, to take pictures, or when a build fails.
---

# Build and run

Run everything from the repository root. `./dev` (Windows: `.\dev`) lists the commands; each one shows what it calls before it runs. Before the first build: `./dev doctor`, for the phones and TVs `./dev doctor android` or `./dev doctor apple`. It installs nothing; show the person the lines it prints. The Rust version is pinned; `rustup` fetches it on the first build.

**The cheapest proof first:** `./dev check` (seconds) → `./dev test` → `./dev demo` or `./dev picture` → the app of the system you changed.

## A server to test with

```
./dev server
```

A small Navidrome-like server on this computer with invented albums, painted covers and sine tones as songs. It needs only Python. User `fixture`, password `fixture`. Address: `http://127.0.0.1:47533`, from the Android emulator `http://10.0.2.2:47533`. Leave it running while you work. Never use a real server.

| You want | Do |
|---|---|
| a large library | `./dev server --more-songs 5000` |
| long songs | `--long 240` (seconds; the length of the albums stays short) |
| every album marked as an album, none as an EP | `--albums` |
| no answer, empty, slow, signed out | open `http://127.0.0.1:47533/fixture/mode?state=down`, or `silent`, `empty`, `slow`, `expired`; back with `ok` |
| every song played before | the same address with `heard` |
| a refused heart, a very long album name and a missing cover | `refuses-hearts`, `odd-albums` |

It speaks the Subsonic language only. For a change that touches Jellyfin, the tests in `crates/swiftly-music/tests/jellyfin_source.rs` and `crates/swiftly-jellyfin` are the proof; say in the pull request that nobody saw it on a Jellyfin server.

`cargo run -p swiftly-desktop` also exists here. It belongs to Swiftly Player and shows films, no music.

## Which part

| You changed | Build and test |
|---|---|
| `translations/` | the two text commands below |
| one crate in `crates/` | `cargo test -p <crate>`, then the app you look at |
| `crates/swiftly-music-desktop`, `crates/swiftly-ui` | the desktop app, see below |
| `Sources/Music`, `Packages/SwiftlyDesign` | the Apple app of that device |
| `Android/` | the Android app |

`./dev test --list` says it for your changes, `./dev test` runs it.

## Core

```
cargo test -p swiftly-music -p swiftly-music-vm                           # about a minute
cargo clippy -p swiftly-music-vm --all-targets --locked -- -D warnings    # half a minute
cargo fmt --all -- --check                                                # 12 seconds
```

The times are from a fast desktop computer that had built before. The first build takes several times as long.

A change to the queue or the sound: `cargo test -p swiftly-queue -p swiftly-audio`, then listen to an album with short songs from start to end.

## Windows and Linux

`./dev demo` starts the app with the fixture server beside it, `./dev run` the app alone. By hand: `SWIFTLY_CONFIG_DIR=build/profile cargo run -p swiftly-music-desktop`. On Windows start the app with `.\dev`, which sets the folder.

Sign in to the fixture server as Navidrome. `SWIFTLY_CONFIG_DIR` gives your build a folder of its own, so it never touches the installed app; without it the app stops at once. In PowerShell set it first: `$env:SWIFTLY_CONFIG_DIR = "build/profile"`. The app speaks the language of your computer; `SWIFTLY_LANGUAGE=en` changes that. On Linux install `pkg-config`, `cmake` and the fontconfig and ALSA headers first.

On a Mac this app cannot be built yet (`swiftly-audio-out` has no media keys there): use `./dev server` and `./dev iphone`.

**A picture without a window**: `./dev picture page.png` shows Home. For another page, with the test server running:

```
SWIFTLY_CONFIG_DIR=build/pictures SWIFTLY_MUTE=1 \
SWIFTLY_MUSIC_PROOF=http://127.0.0.1:47533 SWIFTLY_MUSIC_PROOF_PNG=page.png \
SWIFTLY_MUSIC_PROOF_SIZE=1280x800 SWIFTLY_MUSIC_PROOF_STEPS="album:al1" \
cargo run -p swiftly-music-desktop
```

The first build takes two to three minutes, a picture after that 8 seconds. Without steps it shows Home; `SWIFTLY_MUSIC_PROOF_SIZE=1280x2600` shows all of it. Take the "before" picture before you change anything. Steps are separated by spaces, for example `artist:ar1`, `playlist:pl1`, `favourites`, `play`, `scroll:400`; all of them are in `crates/swiftly-music-desktop/src/proof.rs`. In PowerShell set each variable first, like the folder above.

## iPhone, iPad, Apple TV, Mac

Needs a Mac with an Apple chip, Xcode and `xcodegen`; `./dev doctor apple` says what is missing. `./dev iphone`, `./dev ipad` and `./dev appletv` build the core when it changed, then the app, and open it in the simulator. `./dev mac` builds the Mac app, which is the iPad app built for the Mac, and opens it. These commands build for the simulator and for this Mac, not for an iPhone, iPad or Apple TV of your own. The project links the core of Swiftly Music.

Run the command again after every change; it builds the core only when something in `crates/` changed. It also writes `Swiftly.xcodeproj`, so after the first time you can work in Xcode or build by hand:

```
xcrun simctl list devices available  # choose a simulator you have
xcodebuild -project Swiftly.xcodeproj -scheme SwiftlyMusic-iOS -destination 'platform=iOS Simulator,name=<your iPhone or iPad>' -quiet build
xcodebuild -project Swiftly.xcodeproj -scheme SwiftlyMusic-tvOS -destination 'platform=tvOS Simulator,name=<your Apple TV>' -quiet build
```

Or open `Swiftly.xcodeproj` and press Run. Leave the simulator open between builds. The project file is generated and stays out of commits.

After changing an exported type in `crates/swiftly-music-uniffi`: `cargo run --locked -p xtask -- swift-bindings --core music --features share --write`, and commit the result.

Debug builds sign in and open a page by themselves; the arguments are in `Sources/Music/iOS/MusicProof.swift`:

```
xcrun simctl launch booted de.paulherter.swiftly.music -MusicProofSignIn "http://127.0.0.1:47533|fixture|fixture" -MusicProofTab library
xcrun simctl io booted screenshot page.png
```

`-MusicWorstCase long`, `many` or `empty` fills the pages with the worst data.

## Android and Android TV

Needs a JDK, the Android SDK, the NDK and `cargo-ndk`; `Werkzeuge/android-environment.sh` prepares the shell on a Mac.

```
Werkzeuge/rust-kern-android.sh all music     # the core; again after every change in crates/
cd Android
./gradlew -Pswiftly.music :music:installDebug
./gradlew -Pswiftly.music :music:testDebugUnitTest
```

`-Pswiftly.music` is needed in every call. One app for phone, tablet and TV; use a TV emulator for the TV screens. With `ANDROID_ABIS=x86_64` before the first line (`arm64-v8a` on a Mac with Apple silicon) only the core for the emulator is built.

Debug builds open a page by themselves here too; the names are in `Android/music/src/main/java/de/paulherter/swiftly/music/MusicProof.kt`:

```
adb shell "am start -n de.paulherter.swiftly.music/.MainActivity --es MusicProofSignIn 'http://10.0.2.2:47533|fixture|fixture' --es MusicProofTab library"
adb exec-out screencap -p > page.png
```

## Texts

```
cargo run --locked -q -p swiftly-l10n --features supporter-key --bin l10n -- fill --mark-fresh de "<key>"   # only for a new text
cargo run --locked -q -p swiftly-l10n --features supporter-key --bin l10n -- generate
cargo run --locked -q -p swiftly-l10n --features supporter-key --bin l10n -- check
```

`generate` writes the files the apps read; commit them with your change.

## When it does not build

| You see | Do |
|---|---|
| Apple: missing symbols or types from the core | delete the folder `Packages/SwiftlyMusicCore/SwiftlyMusicCoreFFI.xcframework`, then the same `./dev` command again |
| Kotlin: missing types of `de.paulherter.swiftly.music.core` | `Werkzeuge/rust-kern-android.sh all music` |
| Gradle does not know `:music` | `-Pswiftly.music` is missing |
| `swift-bindings … --check` fails | the same command with `--write` |
| "no folder of its own was chosen" on desktop | set `SWIFTLY_CONFIG_DIR`, as in the command above |
| Linux: ALSA or fontconfig not found | install their development headers |
| A test fails that you did not touch | run it once in a clone without your change; if it is red there too, name it in the pull request |
