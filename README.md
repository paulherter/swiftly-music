<a href="https://swiftlyplayer.com/music/"><picture><source media="(max-width: 600px)" srcset=".github/images/header-narrow.webp"><img src=".github/images/header.webp" alt="Swiftly Music, the player for your own music, in beta" width="100%"></picture></a>

<div align="center">

<br>

**A free, native music player for your own server: Swiftly Engine, Jellyfin and Navidrome.**<br>
iPhone, iPad, Apple TV, Mac, Android, Android TV, Windows and Linux. In beta.

**[Get the beta](#download)**

[Website](https://swiftlyplayer.com/music/) · [Download](#download) · [Roadmap](https://swiftlyplayer.com/music/roadmap/) · [Discord](https://discord.gg/MeGwfv3UwN)

</div>

**Want to help build it?** Any AI tool will do: give it [docs/contributing/START.md](docs/contributing/START.md) as the first thing to read, then say what you want to build.

<br>

## Download

<img src=".github/images/devices.webp" alt="Swiftly Music on a television, a Mac and an iPhone" width="100%">

<br>

<!-- store note -->
> **The first beta is out.** TestFlight opens as soon as Apple approves it. Until then, take the .dmg for the Mac from [GitHub](https://github.com/paulherter/swiftly-music/releases).
<!-- store note end -->

| Platform | Get it | Needs |
|---|---|---|
| iPhone, iPad, Apple TV | [TestFlight](https://testflight.apple.com/join/Ws5snXzX) | iOS 18, tvOS 18 |
| Mac | [TestFlight](https://testflight.apple.com/join/Ws5snXzX) or [.dmg](https://github.com/paulherter/swiftly-music/releases) | macOS 15, Apple silicon |
| Android phone, tablet | [Google Play beta, in three steps](https://swiftlyplayer.com/music/#m-android), or [.apk](https://github.com/paulherter/swiftly-music/releases) without Google Play | Android 9 |
| Android TV | [.apk](https://github.com/paulherter/swiftly-music/releases) for now | Android 9 |
| Windows | [Installer or .zip](https://github.com/paulherter/swiftly-music/releases) | Windows 10, 64-bit |
| Linux | [.deb, .rpm or .tar.gz](https://github.com/paulherter/swiftly-music/releases) | glibc 2.35 |

This is a beta and can still have bugs.

<br>

## What it can do

<table>
<tr>
<td width="50%" valign="top"><img src=".github/images/library.webp" alt="The library on a Mac" width="100%"><br><b>Library</b><br>Albums, artists, playlists, songs and genres.</td>
<td width="50%" valign="top"><img src=".github/images/player.webp" alt="The player on an iPhone" width="100%"><br><b>Player</b><br>It takes its color from the cover. The queue is one tap away.</td>
</tr>
<tr>
<td width="50%" valign="top"><img src=".github/images/lyrics.webp" alt="Lyrics on a television" width="100%"><br><b>Lyrics</b><br>To read along. If your server has none, the app looks them up online. You can turn that off.</td>
<td width="50%" valign="top"><img src=".github/images/downloads.webp" alt="An album on an iPhone" width="100%"><br><b>Downloads</b><br>Albums and playlists play without a connection. Not on Apple TV and Android TV.</td>
</tr>
</table>

| Feature | |
|---|---|
| **Home** | What you played last, what is new and what you play often |
| **Mixes** | Made from the music you own |
| **Playlists and favorites** | They live on your server |
| **Search** | Songs, albums, artists and playlists at once |
| **Several accounts** | Several servers and accounts side by side |
| **Privacy** | No ads, no tracking, no account with us |
| **Free** | Everything for listening is free. Supporters get looks and app icons. |

<br>

## Set up

1. Install the beta and open it.
2. Type the address of your server and sign in with your name and password. With Jellyfin and Swiftly Engine a Quick Connect code works too.

You need your own server with music on it. Swiftly Music brings none.

<br>

## Works with

- **[Swiftly Engine](https://github.com/paulherter/swiftly-engine)**, our own server, in beta
- **Jellyfin**
- **Navidrome**

<br>

## Contribute

You do not have to be a programmer.

- **Something is broken?** Open an [issue](https://github.com/paulherter/swiftly-music/issues/new/choose) or tell us on [Discord](https://discord.gg/MeGwfv3UwN). Name the server and, if a song does not play, its file format.
- **You want to build something?** [CONTRIBUTING.md](CONTRIBUTING.md) has the way from the first start to the pull request, [DESIGN.md](DESIGN.md) the look.
- **You work with an AI tool?** Give it [docs/contributing/START.md](docs/contributing/START.md) first, then say what you want. Tools that read [AGENTS.md](AGENTS.md) or [CLAUDE.md](CLAUDE.md) find it on their own. The guides are in [.agents/skills](.agents/skills).
- **No idea yet?** Say "I want to help" to your tool, or pick a [starter issue](https://github.com/paulherter/swiftly-music/issues?q=is%3Aopen+label%3A%22good+first+issue%22).

<br>

## More from Swiftly

<table>
<tr>
<td width="50%" valign="top"><a href="https://github.com/paulherter/swiftly-player"><img src=".github/images/swiftly-player.webp" alt="Swiftly Player" width="100%"></a><br><b><a href="https://github.com/paulherter/swiftly-player">Swiftly Player</a></b><br>The player for your home cinema. iPhone, iPad, Apple TV, Mac, Android, Android TV, Windows and Linux.</td>
<td width="50%" valign="top"><a href="https://github.com/paulherter/swiftly-engine"><img src=".github/images/swiftly-engine.webp" alt="Swiftly Engine" width="100%"></a><br><b><a href="https://github.com/paulherter/swiftly-engine">Swiftly Engine</a></b><br>A light media server for both apps. In beta.</td>
</tr>
</table>

<br>

## License

The code is licensed under the **Mozilla Public License 2.0**, see [LICENSE](LICENSE). In short: you may use, change and redistribute it, and if you change these files you publish your changes too. A version you change and ship needs its own name, icon and look.

The Swiftly design files are licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/): you may use, change and share them, also commercially, if you credit "Swiftly" with a link to https://swiftlyplayer.com and say what you changed. This covers `DESIGN.md`, its pictures and the design files published with the project.

**Not included** are the Swiftly name, the logo, the app icons and the looks; they stay protected ([TRADEMARKS.md](TRADEMARKS.md)). The code, including the components and tokens, stays under the Mozilla Public License 2.0. The typeface and the icons keep their own licenses.

The bundled libraries keep their own licenses, see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and [LICENSES/](LICENSES/).

The covers in the pictures are artworks from the open collection of the [Cleveland Museum of Art](https://www.clevelandart.org/open-access) (CC0). Albums, artists and lyrics are made up.

Swiftly Music is an independent project and not affiliated with Jellyfin or Navidrome.
