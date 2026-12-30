# Building Swiftly Music

## Run the app

```bash
./dev doctor    # says what is missing on this computer, and how to get it
./dev run       # builds and starts the real app
./dev demo      # the same, with a small server with invented albums beside it
```

**On a Mac** start `./dev server` in one terminal and `./dev iphone` in a second one: the app for Windows and Linux cannot be built on a Mac yet.

[Contributing](../CONTRIBUTING.md) leads through it step by step. This page has what lies behind it.

**The first build takes long:** a few minutes on a fast computer, half an hour or more on an old one, and it needs about 10 GB of free space. Later builds take seconds. A build of your own keeps its settings and sign-ins in `build/profile`, apart from an installed Swiftly Music.

**On Windows start it with `.\dev`,** as above; `.\dev doctor` prints the `winget` lines for what is missing. The plain `cargo run` stops at once with "stopped, no folder of its own was chosen": nothing is broken, run `.\dev run` instead.

**By hand, without `./dev`, on Linux:** install the packages of your system and [Rust](https://rustup.rs), then run the last command.

| System | Packages |
|---|---|
| Fedora | `sudo dnf install -y git curl gcc gcc-c++ cmake pkgconf-pkg-config fontconfig-devel alsa-lib-devel` |
| Ubuntu, Debian | `sudo apt install -y git curl build-essential cmake pkg-config libfontconfig1-dev libasound2-dev` |
| Arch | `sudo pacman -S --needed git curl base-devel cmake pkgconf fontconfig alsa-lib` |

```bash
SWIFTLY_CONFIG_DIR=build/profile cargo run -p swiftly-music-desktop
```

The finished file is `target/debug/swiftly-music`, on Windows after `.\dev run` it is `target\debug\swiftly-music.exe`. It needs the same folder; in PowerShell set it first: `$env:SWIFTLY_CONFIG_DIR = "build/profile"`.

**Android** needs a Mac or Linux (on Windows use WSL) and [Android Studio](https://developer.android.com/studio), with "NDK (Side by side)" in version 27 from its SDK Manager. `./dev android` builds the core and the app and opens it on the connected phone, TV or emulator.

**iPhone, iPad, Apple TV and Mac** need a Mac with an Apple chip and Xcode 26 or newer. `./dev iphone`, `./dev ipad` and `./dev appletv` open the app in the simulator, `./dev mac` opens the Mac app (close an installed one first). These commands build for the simulator and for this Mac, not for an iPhone, iPad or Apple TV of your own.

## If it does not start

`./dev doctor` finds missing programs by itself. The words on the left are what the terminal or the app says.

| You see | Do |
|---|---|
| "swiftly-desktop: stopped, no folder of its own was chosen (thread 'main'). Tests and check runs never use the profile of the person at this computer: set SWIFTLY_CONFIG_DIR to a fresh folder, or open the core with store::open_in_config_dir." | Start it with `./dev run`. By hand: `SWIFTLY_CONFIG_DIR=build/profile` is missing in front of the command. In PowerShell run `$env:SWIFTLY_CONFIG_DIR = "build/profile"` first |
| `cargo build` is done, but where is the app? | It only builds. The file is `target/debug/swiftly-music` (`target\debug\swiftly-music.exe`), with `--release` it is in `target/release` |
| "`cargo run` could not determine which binary to run" | `-p swiftly-music-desktop` is missing |
| "could not find `Cargo.toml`" | You are not in the folder of the code: `cd swiftly-music` |
| "cargo: command not found" | Rust is missing, or this terminal is older than Rust: open a new one |
| "rustc … is not supported by the following packages" | This is the Rust of your distribution. Install Rust with [rustup](https://rustup.rs); the right version then comes by itself |
| "linker `cc` not found", "The pkg-config command could not be found", "The system library `fontconfig` required by crate `yeslogic-fontconfig-sys` was not found" or the same with `alsa` | The packages for your system are missing, see the table above |
| "linker `link.exe` not found" (Windows) | The Visual Studio Build Tools are missing or have no C++ part, `.\dev doctor` prints the line that installs them |
| "Failed to create surface for any enabled backend" or "no GPU adapter" | There is no graphics driver with Vulkan or OpenGL: install `mesa-vulkan-drivers` (`vulkan-swrast` on Arch) |
| "neither WAYLAND_DISPLAY nor WAYLAND_SOCKET nor DISPLAY is set" | You are in a terminal without a desktop, for example over SSH. Start it on the computer itself |
| "No space left on device" | Free about 10 GB. `cargo clean` empties `target/` |
| "Permission denied" for `./dev` | The file lost its right to be started, for example in a downloaded zip: `sh dev doctor`, and so on |
| The app speaks German | Start it with `./dev`, or write `SWIFTLY_LANGUAGE=en` in front of the command |

Something else? Ask in an [issue](https://github.com/paulherter/swiftly-music/issues/new/choose) or on [Discord](https://discord.gg/MeGwfv3UwN), with the last twenty lines of the terminal and the name of your system.

## What is built with what

The core and the Windows and Linux app are Rust. The Apple apps are SwiftUI and
the Android app is Kotlin, both on top of the Rust core. Rust 1.99.0 is pinned
in `rust-toolchain.toml`; `rustup` installs it on the first `cargo` call.

## Tests and checks

```bash
cargo test -p swiftly-music -p swiftly-music-vm      # the rules of the app, no device needed
cargo fmt --all -- --check
cargo clippy -p swiftly-music-desktop --all-targets -- -D warnings
```

On Linux, `pkg-config`, the fontconfig and ALSA development headers and `cmake`
must be installed (`pkg-config libfontconfig1-dev libasound2-dev cmake` on Debian
and Ubuntu).

## Windows and Linux

The app is `crates/swiftly-music-desktop`: its own Rust UI in a window, drawn
with wgpu.

```bash
SWIFTLY_CONFIG_DIR=build/profile cargo run -p swiftly-music-desktop --release
```

Packages are made on Linux:

```bash
SWIFTLY_BETA=1 SWIFTLY_SHARE=0 Werkzeuge/package-music.sh
```

It writes a `.tar.gz`, `.deb` and `.rpm` and, with
[`cargo-xwin`](https://github.com/rust-cross/cargo-xwin) and NSIS installed, the
Windows installer to `target/music-dist`. `SWIFTLY_LINUX_ONLY=1` stops after the
three for Linux.

## iPhone, iPad, Apple TV and Mac

A Mac with an Apple chip, Xcode 26 or newer and `xcodegen` (`brew install xcodegen`).
The project links the Rust core as a binary framework that is not checked in. One
command makes it, builds the app and opens it:

```bash
./dev doctor apple   # says what is missing
./dev iphone         # or: ipad, appletv, mac
```

Afterwards you can open `Swiftly.xcodeproj` in Xcode and pick the scheme
`SwiftlyMusic-iOS` or `SwiftlyMusic-tvOS`. After a change under `crates/` run the
command again.

## Android

A JDK, the Android SDK, NDK 27 and `cargo-ndk`;
`Werkzeuge/android-environment.sh` sets them up for the shell on a Mac. The core
comes first:

```bash
Werkzeuge/rust-kern-android.sh all music
cd Android && ./gradlew -Pswiftly.music :music:assembleDebug
```

The same app runs on phones, tablets and Android TV.

## Where the code lives

```
crates/swiftly-music/          The rules: queue, library, lyrics, downloads, devices
crates/swiftly-music-vm/       What each page shows, for every app
crates/swiftly-music-desktop/  Windows and Linux
crates/swiftly-ui/             The parts of the Windows and Linux app, shared with Swiftly Player
crates/swiftly-subsonic/       Navidrome and other Subsonic servers
crates/swiftly-jellyfin/       Jellyfin
Sources/Music/                 iPhone, iPad, Mac and Apple TV
Sources/Shared/, iOS/, tvOS/   Pages and parts shared with Swiftly Player
Packages/SwiftlyDesign/        The design parts of the Apple apps
Android/music/                 Phone, tablet and Android TV
Android/design/                The design parts of the Android apps
translations/                  All texts
```

Anything that decides *behaviour* belongs in the core, not in a page: what
follows a song, which album belongs on Home, when a download is removed. The
core has tests that run without a simulator or a device.
