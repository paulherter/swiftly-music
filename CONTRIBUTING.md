# Contributing to Swiftly Music

Thanks for helping. Swiftly Music plays the music from your own server on iPhone, iPad, Apple TV, Mac, Android, Android TV, Windows and Linux.

You do not have to be a programmer, and you need only one of these devices. This page leads you from nothing to your first pull request. One command does the work, on every system: `./dev`. Without anything after it, it lists what it can do.

**You work with an AI tool?** Welcome, see [AI tools](#ai-tools).

**You only want to fix a text, add a language or report a bug?** That needs no build: [Translations](#translations), [Reporting bugs](#reporting-bugs).

## From zero to your first pull request

### 1. Get the code

Open a terminal; on Windows that is PowerShell. Install the two programs that everything starts with:

| System | Copy this line |
|---|---|
| Fedora | `sudo dnf install -y git python3` |
| Ubuntu, Debian, Mint | `sudo apt update && sudo apt install -y git python3` |
| Arch | `sudo pacman -S --needed git python` |
| Mac | `xcode-select --install` |
| Windows | `winget install --id Git.Git -e; winget install --id Python.Python.3.13 -e`, then open a new PowerShell |

Then get the code and go into its folder. All commands on this page run there.

```bash
git clone https://github.com/paulherter/swiftly-music.git
cd swiftly-music
```

On Windows clone with `git clone -c core.autocrlf=false https://github.com/paulherter/swiftly-music.git`. Otherwise Git changes the line ends of every file, and some tests turn red.

### 2. See what is missing

```bash
./dev doctor
```

It looks at your computer and installs nothing. For each missing program it shows the line that installs it, for your system. Copy those lines, then run it again until it says "Everything is there".

### 3. Start the app

```bash
./dev demo
```

It starts a small server with invented albums and opens the app. Sign in once: choose Navidrome, address `http://127.0.0.1:47533`, user `fixture`, password `fixture`. **The first start takes long,** from a few minutes to half an hour, because every library is built once. Later starts take seconds. Close the window to come back to the terminal.

For your own music server: `./dev run`. Both keep their own settings in `build/profile`, apart from a Swiftly Music you have installed. The finished program is `target/debug/swiftly-music`.

This is the app for Windows and Linux. For the others: `./dev android`, and on a Mac `./dev iphone`, `./dev ipad`, `./dev appletv` and `./dev mac`. What they need says `./dev doctor android` and `./dev doctor apple`.

**On a Mac** the app for Windows and Linux cannot be built yet, so `demo`, `run` and `picture` do not work there. Use the iPhone app instead: start `./dev server` in one terminal and `./dev iphone` in a second one, then sign in as above.

### 4. Change something and see it

Make the covers bigger. First a branch, a place for your change:

```bash
git switch -c bigger-covers
```

Open the file `crates/swiftly-music-desktop/src/metric.rs` in any text editor and search for `A tile of a rail`. Below it you find this line:

```rust
pub const TILE: f32 = 172.0;
```

Change `172.0` to `240.0`, save the file and start the app again:

```bash
./dev demo
```

On a Mac it is the line `static let railTile: CGFloat = 148` in `Sources/Music/iOS/Start/StartRails.swift`: change `148` to `200` and run `./dev iphone` again.

The covers on Home are bigger. That is all there is to it: change a file, look at it, change it again. This one was only for practice, so put it back:

```bash
git restore .
```

Now do the same with a change you want to keep. [What is where](#what-is-where) helps you find the file, and [Pick a task](#pick-a-task) has ideas.

### 5. Check it

```bash
./dev check
./dev test
```

`check` takes seconds and looks at design, texts and the layout of the code. For everything it finds it says what to do. `test` runs only the tests that belong to your change; the first time it builds them, which takes from a few minutes to a quarter of an hour.

### 6. Open the pull request

Save your change with one line that says what it does:

```bash
git add -A
git commit -m "Home: bigger covers"
```

Then send it. The easiest way is the program [GitHub CLI](https://cli.github.com): `gh auth login` once, then

```bash
gh pr create --web
```

It makes your own copy of the project on GitHub ("fork"), uploads your branch and opens the form in the browser. Without it: press **Fork** on GitHub, upload your branch to your fork and open the pull request there.

Fill in the form. A picture before and after helps most; `./dev picture before.png` saves one in the folder `build`. "I could not test it on Apple TV" is a good answer. GitHub runs the same checks; for a first pull request a maintainer has to start them.

## What is where

| You want to change | Look here |
|---|---|
| a text | `translations/` |
| a page on Windows and Linux | `crates/swiftly-music-desktop/src/`, the pages in its folder `view` |
| a page on iPhone, iPad and Mac | `Sources/Music/` |
| a page on Apple TV | `Sources/Music/TV/` |
| a page on Android and Android TV | `Android/music/src/main/java/de/paulherter/swiftly/music/` |
| what happens on every device: order, rules, settings | `crates/swiftly-music-vm/src/` |
| buttons, rows, colors that all pages share | [COMPONENTS.md](COMPONENTS.md) lists them, [DESIGN.md](DESIGN.md) says how to use them |

The same page on every system, file by file: [every device](.agents/skills/every-device/SKILL.md).

## Pick a task

- **No idea yet?** [Small tasks for the start](https://github.com/paulherter/swiftly-music/issues?q=is%3Aopen+label%3A%22good+first+issue%22), each with its file, its goal and how to see that it works. Are there none left, take something that annoys you in the app, or ask on [Discord](https://discord.gg/MeGwfv3UwN).
- **Fix a bug:** [the bug guide](.agents/skills/fix-a-bug/SKILL.md).
- **Build something new:** for a new page or a new behavior open an issue first and wait for an answer; a small addition needs none. Then [the feature guide](.agents/skills/add-a-feature/SKILL.md). When it is finished, let someone else go through [the review list](.agents/skills/review-a-feature/SKILL.md).
- **Make something faster:** [the speed guide](.agents/skills/make-it-faster/SKILL.md).

A few rules cannot be seen in the code. They are in [the start page](docs/contributing/START.md#rules-the-code-does-not-show), one screen long.

## AI tools

AI tools are welcome here, and so is work done entirely by hand; both use the same commands and get the same review. Whoever sends a change has run and tested it and can explain what it does. Give your tool [docs/contributing/START.md](docs/contributing/START.md) first: it leads to the guides in [.agents/skills](.agents/skills) and to the design rules in [DESIGN.md](DESIGN.md).

## When something does not work

`./dev doctor` finds most of it. The messages you may see, word by word, with what to do: [If it does not start](Documentation/Building.md#if-it-does-not-start). Still stuck? Ask in an [issue](https://github.com/paulherter/swiftly-music/issues/new/choose) or on [Discord](https://discord.gg/MeGwfv3UwN), with the last twenty lines of the terminal and the name of your system.

## How pull requests are merged

1. **Open the pull request against `main`.** `main` always has the code of the newest
   beta: every beta is published here as one commit, tagged `vX.Y.Z-beta.N`.
   Releases are tagged `vX.Y.Z`.
2. **We reply within a few days.** A maintainer fetches your branch, applies it to the
   current development state, builds and tests it, and tells you what we found.
3. **Small fixes are made on your branch.** Please leave **"Allow edits by
   maintainers"** on. If a small change is needed, a maintainer adds it as one
   separate commit on top of yours; your own commits stay as they are. Without that
   setting we ask you for the change, or make it right after the merge.
4. **The merge happens on GitHub,** with a merge commit, so your commits keep your
   name and you show up as a contributor. You stay the author; nothing is copied by
   hand.
5. **It ships with the next beta,** and the pull request or issue gets a "Fixed in"
   note with the beta that has it.

If a pull request touches a path that is not part of the public repository (for
example internal tooling), we say so in the review and ask you to leave it out.

## Translations

All texts are in `translations/`, one folder per language, and need no build. **Fix a text:** change the value in `translations/<language>/app.json`, never the key before it, and open a pull request; on github.com the pencil above the file is enough. **Add a language:** copy `translations/en/` to a new folder and translate the values. Placeholders, plurals and the rest are in [Translations](Documentation/Translations.md).

Please also read the [Code of Conduct](CODE_OF_CONDUCT.md). Security problems go to
[SECURITY.md](SECURITY.md), not to a public issue.

## Reporting bugs

Open an issue (the form asks for the platform, app version and server type) with the platform, app version, what you did and what happened. For
playback problems, the shared log (Profile, then Share log) is the most useful
attachment.

## License

By contributing you agree that your contribution is licensed under the
Mozilla Public License 2.0, like the rest of the project, and you grant Paul
Herter a permanent, worldwide, free right to use, change and license your
contribution under other terms as well (for example a future license of the
project). You keep the copyright of your contribution.

### Design files

The Swiftly design files are licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/): you may use, change and share them, also commercially, if you credit "Swiftly" with a link to https://swiftlyplayer.com and say what you changed. This covers `DESIGN.md`, its pictures and the design files published with the project.

**Not included** are the Swiftly name, the logo, the app icons and the looks; they stay protected ([TRADEMARKS.md](TRADEMARKS.md)). The code, including the components and tokens, stays under the Mozilla Public License 2.0. The typeface and the icons keep their own licenses.

By contributing to the design files you agree that your contribution is
licensed under CC BY 4.0 too. The Swiftly name, the logo, the app icons and
the looks are not part of that license and stay protected, also where a
contribution shows or changes them.
