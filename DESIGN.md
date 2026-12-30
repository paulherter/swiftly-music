# The Swiftly design language

How everything in Swiftly looks, moves and speaks, and how to build something new that belongs. It is written for people and for AI tools. The values come from the code of today's app; where this page and the running app differ, the app is right, and please tell us. Swiftly Music and [Swiftly Player](https://github.com/paulherter/swiftly-player) share this language. Sections 6, 7, 11 and 12 say what is special about music.

- The components and where they are: [COMPONENTS.md](COMPONENTS.md)
- Building with them, step by step: `.agents/skills/use-the-design/SKILL.md`
- Motion in detail: `.agents/skills/motion/SKILL.md`

![The same start page on phone, tablet, desktop and TV](.github/images/design/four-layouts.webp)

Test server content with invented names. Covers made from CC0 works, The Cleveland Museum of Art.

## 1. The idea

1. **The pictures are the color.** Posters and covers bring the color, everything around them stays dark and quiet.
2. **One app on every device.** The same components, words and order. Only the frame changes: bar, sidebar or remote.
3. **Plain wins.** One way to do a thing. No setting where the app can decide itself. No text that explains.
4. **Instant.** A press answers at once. Nothing makes the person wait for an animation.
5. **Never empty, never crowded.** Every page has something to say when there is nothing to show, and nothing on it that nobody misses.

When you are unsure, open the closest page that already exists and do what it does.

## 2. Before you draw

Follow this order. Most ideas end at step 2.

1. **Find the neighbour.** Which page today is most like yours? Open it on every system you can run. Copy its frame and order.
2. **Find the components.** Search [COMPONENTS.md](COMPONENTS.md) by what you need ("a row with a switch").
3. **Almost fits?** Add a mode or a parameter to the component, on Apple, Android and desktop, so everyone gets it.
4. **Really missing?** Make it a shared component from the start, and say in the pull request why no existing one works.
5. **Check it** with `./dev check`.

Never build a second version of something inside a page.

## 3. Color

Swiftly is dark, always. There is no light mode. Colors are named by their job; the names are the same on every system (`surfaceBase` in Swift and Kotlin, `SURFACE_BASE` in Rust).

| Name | Value | For |
|---|---|---|
| `surfaceBase` | `#0A0A0B` | the page |
| `surfaceGroup` | `#131314` | a group of rows, a card |
| `surfaceControl` | `#1A1A1C` | a field, a grey button |
| `surfaceRaised` | `#232326` | something above a group |
| `surfacePressed` | `#2C2C30` | the step under the finger |
| `textPrimary` | `#F5F5F7` | titles, row titles |
| `textSecondary` | `#B4B4B9` | values, second lines |
| `textTertiary` | `#9A9A9C` | group headings, hints |
| `textOnGlass` | `#FFFFFF` | text and icons on glass |
| `accentSelection` | `#50D5DA` | what is on, chosen or running |
| `textOnAccent` | `#061212` | text on the accent and on white buttons |
| `borderHairline` | white 10 % | the line between two rows |
| `stateWarning` | `#E8833A` | what needs attention, or cannot be taken back |
| `stateError` | `#EF6567` | something failed |

Rules:

- **Higher means lighter.** Depth comes from these steps, not from borders or shadows.
- **The accent shows a state**, never decoration: a switch that is on, the open tab, progress, the chosen entry. The main button is white, not accent.
- **The accent belongs to the person.** They can pick a look with another accent, so never write the turquoise value. Take the app's accent: `Theme.accent` on Apple and Android, the theme's selection color on desktop.
- **Success has no green.** The thing itself shows that it worked.
- Text on a picture stands on a soft dark fade that is part of the page backdrop, never on a box of its own.

## 4. Type

One typeface, **Onest**, shipped with the app. No system font, no second typeface. Pick a style by its job:

| Style | Size, weight | For |
|---|---|---|
| `titleTab` | 33 bold | the title of a main page |
| `titleLarge`, `titleSubpage` | 28 bold | the title of a page one level deeper |
| `headingRail` | 20 semibold | the title over a row of tiles |
| `headingCategory` | 17 semibold | a small heading |
| `labelRowTitle` | 15 semibold | the title of a row |
| `labelRow` | 17 regular | the value at the end of a row, on phone and tablet |
| `labelButton` | 15 semibold | a button |
| `bodyDefault` | 15 regular | running text |
| `labelTile` | 13 regular | the title under a tile |
| `labelGroup` | 13 semibold | the heading over a group of rows |
| `captionDefault` | 13 regular | the second line |
| `labelTab` | 10 medium | the tab bar |

- Desktop is one step smaller, the TV about twice as large. The sets are in the token files; the components pick the right one.
- Everything is left-aligned. Only a status page (empty, error) is centered.
- A heading is never smaller or lighter than the text below it. In a row the title (15 semibold) leads by weight, the value beside it (17 regular) is grey.
- Numbers that change (time, progress) use digits of equal width, so nothing jumps.
- Text grows with the system's text size. Rows grow in height, they do not cut the title.

## 5. Space and corners

**Distances:** `xs` 4, `sm` 8, `md` 12, `lg` 16, `xl` 24. Side of the page: 20 on a phone, 28 on a tablet and on desktop, 80 on a TV. Between tiles 12 (desktop 16, TV 40), between rows of tiles 36 (TV 72).

**Corners: three steps**, on every phone, tablet and desktop:

| Corner | For |
|---|---|
| 8 | a small picture, and whatever stands inside a 16 |
| 16 | a picture, a card, a row, a button with text |
| 24 | a surface: a group of rows, a menu, a side column, a floating bar |

- **Inside is 8 less**, with 8 between: a row (16) in a menu (24).
- Corners are always the soft kind: `.continuous` in SwiftUI, `smoothRoundedShape` in Compose, the shape of the UI kit on desktop.
- Fully round is only what is round today: icon buttons, chips, the tab bar, switches, people.
- Search fields (22) and sheets (38) have their own names. The TV has its own larger set.
- In code: `SwiftlyCorner` (Swift), `swiftly_ui::corner` (Rust), `SwiftlyTokens.Radius` (Kotlin). Some Android names still hold older numbers; use the name of the neighbour you follow, never a number.

**Sizes:** a touch target is at least 44. A settings row is 52 high, the main button 52, a menu row 44.

## 6. Glass

The bar and the mini player that float over the page, menus, sheets and buttons over pictures are glass. Ours is **flat**: a blur of what is behind, a dark tint, a hairline. No bulge, no shine, no light edge, no shadow under a button.

- Use `swiftlyGlass` (Swift), the glass parts in `Android/design/src/main/java/de/paulherter/swiftly/design/parts/Glass.kt` (Kotlin), `shared_glass` (Rust). Never a system material or the system's liquid glass.
- Glass only stands on something worth seeing through: content that scrolls, the color of a cover. A row or a group on the plain page is `surfaceGroup`, not glass.
- **The player bar of tablet and desktop is neutral.** It does not take the color of the cover; the cover in it is the color.
- Text and icons on glass are pure white.
- Without blur (reduced transparency, low power) the tint alone still has to be readable. The component does that.

## 7. Icons, covers and people

- Icons are [Lucide](https://lucide.dev) outlines from the app's own set. Do not draw one, do not mix in another set, do not use the system's. The open tab has the filled version of its icon.
- Names: `Sources/iOS/IconMap.swift`, `Android/shared/src/main/java/de/paulherter/swiftly/shared/Glyphs.kt` with `Android/music/src/main/java/de/paulherter/swiftly/music/MusicSymbol.kt`, `crates/swiftly-ui/src/icons.rs`. The same thing has the same icon everywhere.
- Marks of a server (Jellyfin, Navidrome, Swiftly Engine) are the official ones, unchanged: `Sources/Music/Shared/ServiceMark.swift`, `crates/swiftly-music-desktop/src/view/marks.rs`.
- **Covers are square and whole.** Never cropped, stretched or tilted, and no text, badge or button on them in a list. The title stands below.
- **People are round:** artists, and the person who listens.
- A playlist without a picture shows four covers of its songs. The favorites have their own cover: a white heart on turquoise.
- A genre has a card in a fixed color that comes from its name, so it is the same on every device.
- A missing cover is a quiet surface with an icon, never a broken image. It has the size of the cover from the first moment.

**The color of a cover** may leave the cover in two places: behind the head of a page (album, playlist, mix) and behind the player page. It is calculated once per cover, softened and darkened until white text is readable on it. Take the shared ground ([COMPONENTS.md](COMPONENTS.md#color-from-the-cover), "Color from the cover"); do not write a second calculation. Everything else stays neutral.

## 8. Looks

A look is a set of colors a person can choose: an accent with its tones, a soft glow at the top of the main pages, an app icon. Some belong to a season, some thank supporters. They change colors, never the layout.

- Test your page with at least one other look (Profile, Looks). If something stays turquoise, it has a typed-in color.
- The glow belongs to the page frame. A page does not paint a background of its own.
- New looks are made by the maintainers.

## 9. Motion

Short springs without bounce, always interruptible. The full rules and every value are in the motion skill. The core of it:

- What people do a hundred times a day does not animate. Keys and the remote never wait.
- Name the motion (`quick`, `standard`, `sheet`, `menu`), never type a duration.
- Leaving is faster than arriving. Only position, scale and opacity move.
- A press shows at once: 0.97 of the size, a wide row a little less. With a mouse nothing grows or shrinks, it gets lighter or darker.
- With "reduce motion", travel becomes a short fade.

## 10. Words

- **Short, plain, friendly.** Say what it is and what one can do. German says "du".
- **No explaining line** under a switch, a field, a button or a title. A second line in a row carries a fact (a server version, "2 of 5"), not help.
- An error says what happened and offers one way on ("The server does not answer." "Try again"). No apology, no joke, no code.
- An empty page: one sentence on what is missing, one button if there is something to do.
- Buttons are verbs or names, without a full stop. No exclamation marks, no emoji.
- English and German are written like a normal sentence, not Every Word Big.
- Every text goes into `translations/`. Leave room: other languages are up to half again as long. Never cut a word to make it fit.

## 11. Four layouts

There are four layouts, not eight. Each covers all systems of its kind.

| | Phone | Tablet | Desktop | TV |
|---|---|---|---|---|
| Systems | iPhone, Android | iPad, Android tablet | Mac, Windows, Linux | Apple TV, Android TV |
| Input | thumb | finger, sometimes a pointer | pointer and keyboard | remote with focus |
| Main navigation | tab bar at the bottom: Home, Library, Search | sidebar with the library in it | sidebar with the library in it | bar at the top |
| Search | a tab | field at the top | field at the top | in the bar |
| Now playing | mini player above the tab bar, opens the player page | bar at the bottom, side column, big player | bar at the bottom, side column | player page |
| Lyrics, queue | on the player page | side column | side column | beside the player |
| Settings | pages one after another | two columns | a window over the app with sections on the left | two columns |
| A choice | sheet from below | menu at the button | menu at the button | panel |
| Side margin | 20 | 28 | 28 | 80 |

**What differs per system**

- **iPhone, iPad:** swipe from the left edge goes back. Respect the safe areas. Text size follows the system.
- **Mac:** the iPad layout with a pointer. Hover makes lighter, scrolling has the system's momentum, Esc closes, Cmd+comma opens settings.
- **Android:** the system's back gesture works everywhere, on sheets and menus too. No Material look: no ripple, no floating action button, no Material switch. From 700 dp of width it is the tablet.
- **Windows, Linux:** the same as the Mac. The app draws its own title bar buttons. No rubber band at the end of a list.
- **Apple TV, Android TV:** no pointer, no touch. Focus is always visible and never lost; see below. Android TV uses half of every Apple TV number, in dp.

**The window on tablet and desktop**

- Three parts that keep their place: the sidebar (292 on desktop, 280 on the iPad), the page, and on the right one column (352 and 328) that shows the song, the lyrics **or** the queue. The player bar (72 high) floats below, over the whole width.
- The bar: left cover, title, artist and the plus; in the middle shuffle, back, play, next, repeat, with the time below; right lyrics, queue, device, volume. What is open in the column has the accent in the bar.
- When it gets narrow, things leave in this order: the column lies over the page (below 1040), shuffle and repeat move into the "…" menu (880), the volume becomes a button (860), the sidebar folds (760). Test your page at 790 × 540, the smallest window.

**TV focus**

- The focused thing is unmistakable from three metres: a cover grows a little (1.1 on Apple TV, 1.06 on Android TV), a row, button or tab turns white with dark text and keeps its size.
- Focus moves at once, without overshoot. Holding a direction never falls behind.
- Every control can be reached with the four directions, and going back returns to where you were.
- Nothing important within 80 of the screen's side edge.

## 12. Page frames

A page is content inside a frame. The frame owns the title, the way back, the fade under the header, the glow, the margins and the scroll to the top.

| Page | iPhone | iPad, Mac | Android | Windows, Linux |
|---|---|---|---|---|
| Main page of a tab | `pinnedHeader` in `Sources/Music/iOS/PageFrames.swift` | `Sources/Music/Wide/WideListPage.swift` | `TabPage` in `Android/music/src/main/java/de/paulherter/swiftly/music/PageFrames.kt`, `Android/music/src/main/java/de/paulherter/swiftly/music/WideFrame.kt` | `crates/swiftly-music-desktop/src/view/lists.rs` |
| One level deeper | `musicSubpage`, same file | the same frame | `SubPage`, same file | the same file |
| Album, playlist, mix | `Sources/Music/iOS/Album/ContentPage.swift` | `Sources/Music/Wide/WideDetailPage.swift` | `Android/music/src/main/java/de/paulherter/swiftly/music/ContentPage.kt`, `Android/music/src/main/java/de/paulherter/swiftly/music/WideDetail.kt` | `crates/swiftly-music-desktop/src/view/detail.rs` |
| Settings | `Sources/Music/iOS/Settings/MusicSettingsScreen.swift` | `Sources/Music/Wide/Settings/WideSettings.swift`, `Sources/Music/Wide/Settings/WindowSettings.swift` | `Android/music/src/main/java/de/paulherter/swiftly/music/SettingsPages.kt` | `crates/swiftly-music-desktop/src/view/settings.rs` |

On the TV: `Sources/Music/TV/MusicTVParts.swift` and `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvParts.kt`.

**Every page has five states**, and the core tells you which one: loading (quiet placeholders in the shape of the content, never a spinner in the middle of a page), content, empty, error, offline. Content that is there stays while it refreshes. Offline is not an error in a music app: what is downloaded stays playable, and the page says so once.

**Home.** First "Keep listening", small tiles of what this person played last. Then rows of tiles from personal to general, at most eight, each with at least three tiles. The core decides which.

**An album, a playlist, a mix.** Cover, title, artist, one line of facts (year, number of songs, length). One white Play button, the other actions as icons beside it. Then the songs, 56 high on a wide window: number or cover, title, artist, plus, length. An album shows numbers, a playlist covers. The song that plays has the accent and moving bars instead of its number. On tablet and desktop the actions of a row appear under the pointer; on a phone they are in its menu, never only behind a swipe.

**The player page.** The cover is the largest thing on it. Below it title and artist, the time, the three big controls, and one line with lyrics, device and queue. On the phone the cover has a soft shadow; it is the only one in the app. Nothing else is added to this page: a new action belongs in its "…" menu.

**Lyrics.** Large, left-aligned lines on the ground of the cover. The line that is sung is white, the others step back; the list follows by itself and pauses while the person scrolls. Tapping a line jumps there. Lyrics without times are simply text.

**The queue.** What plays, then what the person put in, then what comes from the album or playlist. Rows can be moved and removed; nothing in it changes without the person doing it.

**The mini player** on the phone is a capsule of its own above the tab bar, 48 high: cover, title and artist, play, next. It is there on every page while something is loaded, so leave room for it at the end of every list.

## 13. Right and wrong

![A settings group done right, and the same group with the usual mistakes](.github/images/design/right-and-wrong.webp)

| Not like this | Like this |
|---|---|
| a sentence under the switch that explains it | a title that needs no sentence |
| the system's switch, menu, alert or spinner | `SwiftlyRow` with a switch, the shared menu, sheet and status page |
| a border or shadow around a card | the next lighter surface |
| a button in the accent color | the white main button, grey for the second action |
| a thin pill as the main button, a progress bar beside it | the filled standard button (corner 16, 52 high), progress inside it |
| a page that paints its own fade under the header | the shared page header, it fades by itself while scrolling |
| a corner of 10 because it looked good | 8, 16 or 24 |
| turquoise typed in | the accent of the person's look |
| glass with shine or a drop shadow | the flat glass of the component |
| a new tile, "only for this page" | the shared tile with a mode |
| centered text in a group | left, on the same line as its neighbours |
| a list that fades in one by one on every visit | content that is simply there |
| two words cut with "…" | a shorter word, or a second line |
| a phone page stretched on the TV | the TV layout with its own sizes and focus |

## 14. If a value is missing

Names are generated from one source that the maintainers keep. Use the nearest name, and write in the pull request which one you miss and where. If a raw number is truly right (a drawing, a mask), say why on the same line: `// design: allow <reason>`.

## 15. License

The Swiftly design files are licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/): you may use, change and share them, also commercially, if you credit "Swiftly" with a link to https://swiftlyplayer.com and say what you changed. This covers `DESIGN.md`, its pictures and the design files published with the project.

**Not included** are the Swiftly name, the logo, the app icons and the looks; they stay protected ([TRADEMARKS.md](TRADEMARKS.md)). The code, including the components and tokens, stays under the Mozilla Public License 2.0. The typeface and the icons keep their own licenses.
