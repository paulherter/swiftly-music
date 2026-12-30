# A row of tiles on Home, all files

Follow the row `Unheard` ("Never played": albums nobody has played yet). `grep -rniE "\bunheard\b" crates Sources/Music Android` shows every place; do the same for yours.

**Does it exist?** Read the list in `RailKind` first. "Rediscover" (not heard for a long time), "Favourite albums", "Never played" and the decades exist, but they are fillers: a full page does not show them.

**Is it a row at all?** Home shows at most eight rows, and a row needs three tiles. There are already that many fixed rows, so a new one is a **filler**: it shows when another row has nothing to say. As a fixed row it would push "Genres" off a full page; that needs an issue first. And one album stands in two rows at most. If the person chooses what is in it, it is a playlist, not a row.

## Core, once for all systems

| Step | File | What |
|---|---|---|
| 1 | `crates/swiftly-music-vm/src/start.rs` | a new entry in `RailKind` |
| 2 | same file | a `push(…)` with kind, title, tiles and how many at most, at the place where the row belongs. The last value says whether it is a filler: fillers go first when there are too many rows. The rules for the number of rows are in the same file; do not go around them |
| 3 | same file | which albums: a small function like `unheard`, from the albums that are already loaded. No new request if you can avoid it. If you need one: `crates/swiftly-music/src/home.rs` and `crates/swiftly-music/src/source.rs`, for Jellyfin **and** Subsonic |
| 4 | `crates/swiftly-music-vm/src/rail_list.rs` | the longer list behind "All": title, sort order, filter. No longer list? `Rediscover` shows the three places here that say so |
| 5 | `translations/de/app.json`, `translations/en/app.json` | the title of the row |
| 6 | `crates/swiftly-music-uniffi/src/records.rs` | the same entry in `RailKind`, in the same place. Then write the bindings again (`.agents/skills/build-and-run/SKILL.md`) |

Think of the server that knows less: Subsonic has no play counts for everything, a new library has none at all. A row that is empty or wrong there must stay away. `Unheard` does.

## Each system

Every screen draws the rows of the core by itself, in its order. Only the word "All" is decided per kind, and the compiler reminds you nowhere. No longer list behind your row? Then there is nothing to do in this table. Otherwise add your kind in each:

| System | File |
|---|---|
| iPhone | `Sources/Music/iOS/Start/StartRails.swift` |
| iPad, Mac | `Sources/Music/Wide/WideStartPage.swift` |
| Apple TV | `Sources/Music/TV/MusicTVStart.swift` |
| Android phone, tablet | `Android/music/src/main/java/de/paulherter/swiftly/music/StartPage.kt` `Rail.all`: add your kind if it has a longer list; without an entry it has no "All" |
| Android TV | `longer` in `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvStart.kt` |
| Windows, Linux | `crates/swiftly-music-desktop/src/view/start.rs` |


The tile is the shared one: square cover, two lines, people round. A row with a tile of its own needs a very good reason.

## Tests

- `crates/swiftly-music-vm/tests/start.rs`: the pattern is `a_rich_library_shows_at_most_eight_rails_and_the_derived_fillers_go_first`, with the helpers beside it (the test for the order of the page has too few albums for a filler). Write one test of your own: the row is there with the right albums, and it is away when the server does not know enough.
- `cargo test -p swiftly-music-vm`, then look at Home with the fixture server: once as it starts, once with `--more-songs 5000`, once after `/fixture/mode?state=heard`, once with `empty`. Its few albums are quickly used up by the first rows, and it knows no album that was never or long ago played: such a row needs `--more-songs`, or a state of its own in `Werkzeuge/music-fixture-server.py`, off by default.
