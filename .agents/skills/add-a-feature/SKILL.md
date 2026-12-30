---
name: add-a-feature
description: Add something new to Swiftly Music - a row of tiles on Home, a settings switch, a settings page, a whole page, a button or menu entry, a new text. Gives the order of work, the real files on every system and the tests that belong to it. Use for "I want to build", "add a row, setting, option, toggle, page or button".
---

# Add a feature

## 1. Is it wanted?

- Look in the open issues. A new page or a new behavior without an issue: let the person ask first. A small thing that makes something existing complete is fine.
- **A setting is the last answer, not the first.** Can the app decide it? Then no setting.
- It puts no gap between two songs, it makes the server convert nothing the person did not choose, and it brings no new service.

## 2. Where does it go?

Read from the top; the first line that fits decides.

| Question | Place |
|---|---|
| Can the app decide it correctly by itself? | no setting |
| Is it only about the song or the queue that is playing now? | the player |
| Is it only about one album, artist or playlist? | its page, or its menu |
| Is it about playing in general? | Playback |
| Is it about music on the device? | Downloads |
| Is it about how the app looks? | Appearance |
| Is it about the server or the connection to it? | Server |

- **Never a new switch on the first page of the profile.** That page leads to other pages.
- One switch, one place. Never the same one twice.
- The name says what happens and does not sound like one that exists. No explaining text under it.
- The server cannot do it? Then the row is not there.
- The default is what is right for someone who never opens the settings.

## 3. Plan it in six lines

Show this to the person before you build, in plain words. Nobody there to answer? Go on, and name in the pull request what you decided:

1. What the person using the app sees, hears and does.
2. The closest thing that exists today (page and file). You hide or change something? First find where it is drawn. It may not be there at all.
3. Which shared components it uses (`.agents/skills/use-the-design/SKILL.md`).
4. What the core decides, what the screens draw.
5. Which systems you build, which you can only write or must leave open.
6. What changes for people who do not use it? The right answer is **nothing**: no longer wait, no extra request at every start, nothing more on the screen.

## 4. Build in this order

**Core → texts → one system until it is right → the other systems → tests.** Build and look after each step. One finished system is worth more than six half ones.

### A row of tiles on Home

The core decides which rows Home has, their order, title and tiles. The screens draw what comes. All files, step by step: [row-of-tiles.md](references/row-of-tiles.md).

### A switch or a choice in the settings

The core holds the value, each screen draws the row. Follow one that exists, with all files: [settings-row.md](references/settings-row.md).

### A new settings page

1. Core: the values in `crates/swiftly-music-vm/src/settings.rs`, as for a row.
2. iPhone: a page of its own like `Sources/Music/iOS/Settings/EqualizerScreen.swift`, opened from `Sources/Music/iOS/Settings/MusicSettingsScreen.swift`.
3. iPad: the pages in `Sources/Music/Wide/Settings/WidePlaybackPages.swift`; Mac: `Sources/Music/Wide/Settings/WindowPages.swift`.
4. Apple TV: `Sources/Music/TV/MusicTVSettingsPages.swift`.
5. Android: `Android/music/src/main/java/de/paulherter/swiftly/music/EqualizerPage.kt` is the pattern, `Android/music/src/main/java/de/paulherter/swiftly/music/WideSettings.kt` the tablet; TV: `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvSettingsPages.kt`.
6. Windows, Linux: `crates/swiftly-music-desktop/src/view/settings/pages.rs`, one level deeper `crates/swiftly-music-desktop/src/view/settings/deeper.rs`.

### A new page that is not a setting

1. The closest page in the table of `.agents/skills/every-device/SKILL.md` is your pattern. Same frame, same order in the file.
2. Data comes from a view model in `crates/swiftly-music-vm` with **one** state: loading, content, empty, failed or offline. The screens do not decide anything.
3. The border to Swift and Kotlin is `crates/swiftly-music-uniffi`: small and typed, like its neighbours. Then write the bindings again (`.agents/skills/build-and-run/SKILL.md`).
4. Enter the page in the navigation:

| System | Files |
|---|---|
| iPhone | `Sources/Music/iOS/MusicRoute.swift`, `Sources/Music/iOS/MusicRoot.swift` |
| iPad, Mac | the same route, `Sources/Music/Wide/WideShell.swift` |
| Apple TV | `Sources/Music/TV/MusicTVHome.swift` |
| Android phone, tablet | `Android/music/src/main/java/de/paulherter/swiftly/music/MusicRoute.kt`, `Android/music/src/main/java/de/paulherter/swiftly/music/MusicRoot.kt` |
| Android TV | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvHome.kt` |
| Windows, Linux | `crates/swiftly-music-desktop/src/nav.rs`, `crates/swiftly-music-desktop/src/pages.rs`, `crates/swiftly-music-desktop/src/view/mod.rs` |

### A new entry in the menu of a song

The menu has the same entries in the same order everywhere: `Sources/Music/iOS/Pages/SongActions.swift`, `Sources/Music/Wide/WideMenus.swift`, `Sources/Music/TV/MusicTVSongMenu.swift`, `Android/music/src/main/java/de/paulherter/swiftly/music/Actions.kt`, `Android/music/src/main/java/de/paulherter/swiftly/music/WideMenus.kt`, `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvSongMenu.kt`, `crates/swiftly-music-desktop/src/view/menu.rs`.

### A new text

1. Add it to `translations/de/app.json` and `translations/en/app.json`, sorted by key. The key is the German wording. You write no German? Take a sensible key, put English in both and say so in the pull request.
2. Use it with the helper the neighbours use: `Text("<key>")` or `String(localized:)` in Swift, `translated` in Kotlin, `tr` or `tr.t` in Rust.
3. Mark the German text as read (`fill --mark-fresh de "<key>"`), write the generated files, then check them; the commands are in `.agents/skills/build-and-run/SKILL.md`. Red only with `missing` for other languages is fine: write those too, or leave them to the maintainers and say so.

How texts should sound: [DESIGN.md](../../../DESIGN.md), section 10.

## 5. Finish

- `.agents/skills/break-the-ui/SKILL.md` for what can be seen, `.agents/skills/every-device/SKILL.md` for the other systems.
- `./dev check`, then `./dev test`.
- `.agents/skills/review-a-feature/SKILL.md`: someone who did not build it looks at it.
- `.agents/skills/pull-request/SKILL.md`.
