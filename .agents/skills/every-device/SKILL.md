---
name: every-device
description: Take a change to all systems of Swiftly Music. Shows which file is the same page on iPhone, iPad, Mac, Apple TV, Android, Android TV, Windows and Linux, what can be built on which computer, when a difference is allowed, and how to report what could not be tested. Use when a page or behavior exists on more than one system.
---

# Every device

The same words, the same behavior, the same look everywhere. The core gives you most of it. What is left is what each system draws itself.

## What your computer can build

| Computer | Desktop app | Android, Android TV | iPhone, iPad, Apple TV |
|---|---|---|---|
| Windows | yes | yes | no |
| Linux | yes | yes | no |
| Mac | no | yes | yes |

You do not need all of them. **Change what you can run; for the rest you have two honest ways:**

- write the other systems too, following the neighbour code exactly, and say in the pull request "written, not built". GitHub does not build the Apple and Android apps for you, a maintainer will;
- or leave them and write "still missing on …". A maintainer adds it.

Never write "works on" for something you did not see.

## The same page on every system

| Page | Core | iPhone | iPad, Mac | Apple TV |
|---|---|---|---|---|
| Home | `crates/swiftly-music-vm/src/start.rs` | `Sources/Music/iOS/Start/StartScreen.swift` | `Sources/Music/Wide/WideStartPage.swift` | `Sources/Music/TV/MusicTVStart.swift` |
| Library | `crates/swiftly-music-vm/src/library_page.rs` | `Sources/Music/iOS/Library/MusicLibraryScreen.swift` | `Sources/Music/Wide/WideLibraryPage.swift` | `Sources/Music/TV/MusicTVLibrary.swift` |
| Search | `crates/swiftly-music-vm/src/search.rs` | `Sources/Music/iOS/Search/MusicSearchScreen.swift` | `Sources/Music/Wide/WideSearchPage.swift` | `Sources/Music/TV/MusicTVSearch.swift` |
| Album | `crates/swiftly-music-vm/src/album.rs` | `Sources/Music/iOS/Album/AlbumScreen.swift` | `Sources/Music/Wide/WideAlbumPage.swift` | `Sources/Music/TV/MusicTVAlbum.swift` |
| Artist | `crates/swiftly-music-vm/src/artist.rs` | `Sources/Music/iOS/Pages/ArtistScreen.swift` | `Sources/Music/Wide/WideArtistPage.swift` | `Sources/Music/TV/MusicTVArtist.swift` |
| Playlist, favorites, mix | `crates/swiftly-music-vm/src/tracklist.rs` `crates/swiftly-music-vm/src/playlist_edit.rs` | `Sources/Music/iOS/Pages/TrackListScreen.swift` | `Sources/Music/Wide/WideTrackListPage.swift` | `Sources/Music/TV/MusicTVTracks.swift` |
| Genre | `crates/swiftly-music-vm/src/genre.rs` | `Sources/Music/iOS/Pages/GenreScreen.swift` | `Sources/Music/Wide/WideGenrePage.swift` | `Sources/Music/TV/MusicTVGenre.swift` |
| The list behind "All" | `crates/swiftly-music-vm/src/rail_list.rs` | `Sources/Music/iOS/Album/RailAllScreen.swift` | `Sources/Music/Wide/WideGenrePage.swift` | `Sources/Music/TV/MusicTVGenre.swift` |
| Downloaded | `crates/swiftly-music-vm/src/downloaded.rs` | `Sources/Music/iOS/Library/DownloadedScreen.swift` | `Sources/Music/Wide/WideDownloadedPage.swift` | – |
| Requested music | `crates/swiftly-music-vm/src/requests.rs` | `Sources/Music/iOS/Holen/FetchingScreen.swift` | `Sources/Music/Wide/WideRequestsPage.swift` | `Sources/Music/TV/MusicTVRequests.swift` |
| Music that is not in the library | `crates/swiftly-music-vm/src/outside.rs` | `Sources/Music/iOS/Holen/OutsideAlbumScreen.swift` `Sources/Music/iOS/Holen/OutsideArtistScreen.swift` | `Sources/Music/Wide/WideMissingPages.swift` | `Sources/Music/TV/MusicTVOutside.swift` |
| Player page | `crates/swiftly-music-vm/src/player.rs` | `Sources/Music/iOS/NowPlaying/NowPlayingSheet.swift` | `Sources/Music/Wide/WideBigPlayer.swift` | `Sources/Music/TV/MusicTVPlayer.swift` |
| Mini player, player bar | `crates/swiftly-music-vm/src/player.rs` | `Sources/Music/iOS/NowPlaying/MiniPlayer.swift` | `Sources/Music/Wide/WidePlayerBar.swift` | – |
| Lyrics | `crates/swiftly-music-vm/src/lyrics_part.rs` | `Sources/Music/iOS/NowPlaying/LyricsPane.swift` | `Sources/Music/Wide/WideSideColumn.swift` | `Sources/Music/TV/MusicTVBeside.swift` |
| Queue | `crates/swiftly-music-vm/src/player.rs` | `Sources/Music/iOS/NowPlaying/QueuePane.swift` | `Sources/Music/Wide/WideSideColumn.swift` | `Sources/Music/TV/MusicTVBeside.swift` |
| Devices | `crates/swiftly-music-vm/src/connect.rs` | `Sources/Music/iOS/Connect/DeviceSheet.swift` | `Sources/Music/Wide/WideMenus.swift` | `Sources/Music/TV/MusicTVDevices.swift` |
| Song menu | `crates/swiftly-music-vm/src/play.rs` | `Sources/Music/iOS/Pages/SongActions.swift` | `Sources/Music/Wide/WideMenus.swift` | `Sources/Music/TV/MusicTVSongMenu.swift` |
| Settings | `crates/swiftly-music-vm/src/settings.rs` | `Sources/Music/iOS/Settings/MusicSettingsScreen.swift` | `Sources/Music/Wide/Settings/WideSettings.swift` `Sources/Music/Wide/Settings/WindowSettings.swift` `Sources/Music/Wide/Settings/WindowPages.swift` | `Sources/Music/TV/MusicTVSettings.swift` `Sources/Music/TV/MusicTVSettingsPages.swift` |
| Equalizer | `crates/swiftly-music-vm/src/settings.rs` | `Sources/Music/iOS/Settings/EqualizerScreen.swift` | `Sources/Music/Wide/Settings/WidePlaybackPages.swift` | `Sources/Music/TV/MusicTVSettingsPages.swift` |
| Smart downloads | `crates/swiftly-music-vm/src/smart_downloads.rs` | `Sources/Music/iOS/Settings/SmartDownloadsScreen.swift` | `Sources/Music/Wide/Settings/WideDownloadPages.swift` | – |
| Sign-in | `crates/swiftly-music-vm/src/sign_in.rs` | `Sources/Music/iOS/SignInScreen.swift` | as iPhone | `Sources/Music/TV/MusicTVSignIn.swift` |
| Who's listening | `crates/swiftly-music-vm/src/account.rs` | `Sources/Music/iOS/WhoListens.swift` | as iPhone | `Sources/Music/TV/MusicTVWho.swift` |
| Navigation | `crates/swiftly-music-vm/src/core.rs` | `Sources/Music/iOS/MusicRoot.swift` | `Sources/Music/Wide/WideShell.swift` `Sources/Music/Wide/WideSidebar.swift` | `Sources/Music/TV/MusicTVHome.swift` |

| Page | Android phone, tablet | Android TV | Windows, Linux |
|---|---|---|---|
| Home | `Android/music/src/main/java/de/paulherter/swiftly/music/StartPage.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvStart.kt` | `crates/swiftly-music-desktop/src/view/start.rs` |
| Library | `Android/music/src/main/java/de/paulherter/swiftly/music/LibraryPage.kt` `Android/music/src/main/java/de/paulherter/swiftly/music/WideLibraryPage.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvLibrary.kt` | `crates/swiftly-music-desktop/src/view/lists.rs` |
| Search | `Android/music/src/main/java/de/paulherter/swiftly/music/SearchPage.kt` `Android/music/src/main/java/de/paulherter/swiftly/music/WideSearch.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvSearch.kt` | `crates/swiftly-music-desktop/src/view/search.rs` |
| Album | `Android/music/src/main/java/de/paulherter/swiftly/music/AlbumPage.kt` `Android/music/src/main/java/de/paulherter/swiftly/music/WideDetail.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvAlbum.kt` | `crates/swiftly-music-desktop/src/view/album.rs` |
| Artist | `Android/music/src/main/java/de/paulherter/swiftly/music/ArtistPage.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvArtist.kt` | `crates/swiftly-music-desktop/src/view/artist.rs` |
| Playlist, favorites, mix | `Android/music/src/main/java/de/paulherter/swiftly/music/TrackListPage.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvTracks.kt` | `crates/swiftly-music-desktop/src/view/tracks.rs` |
| Genre | `Android/music/src/main/java/de/paulherter/swiftly/music/GridPages.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvGenre.kt` | `crates/swiftly-music-desktop/src/view/lists.rs` |
| The list behind "All" | `Android/music/src/main/java/de/paulherter/swiftly/music/GridPages.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvGenre.kt` | `crates/swiftly-music-desktop/src/view/lists.rs` |
| Downloaded | `Android/music/src/main/java/de/paulherter/swiftly/music/DownloadedPage.kt` | – | `crates/swiftly-music-desktop/src/view/downloaded.rs` |
| Requested music | `Android/music/src/main/java/de/paulherter/swiftly/music/RequestPages.kt` `Android/music/src/main/java/de/paulherter/swiftly/music/WideRequests.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvRequests.kt` | `crates/swiftly-music-desktop/src/view/requests.rs` |
| Music that is not in the library | `Android/music/src/main/java/de/paulherter/swiftly/music/RequestPages.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvOutside.kt` | `crates/swiftly-music-desktop/src/view/outside.rs` |
| Player page | `Android/music/src/main/java/de/paulherter/swiftly/music/NowPlaying.kt` `Android/music/src/main/java/de/paulherter/swiftly/music/WideBigPlayer.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvPlayer.kt` | `crates/swiftly-music-desktop/src/view/side.rs` |
| Mini player, player bar | `Android/music/src/main/java/de/paulherter/swiftly/music/NowPlaying.kt` `Android/music/src/main/java/de/paulherter/swiftly/music/WidePlayerBar.kt` | – | `crates/swiftly-music-desktop/src/view/player_bar.rs` |
| Lyrics | `Android/music/src/main/java/de/paulherter/swiftly/music/NowPlaying.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvBeside.kt` | `crates/swiftly-music-desktop/src/view/side.rs` |
| Queue | `Android/music/src/main/java/de/paulherter/swiftly/music/NowPlaying.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvBeside.kt` | `crates/swiftly-music-desktop/src/view/side.rs` |
| Devices | `Android/music/src/main/java/de/paulherter/swiftly/music/PlayerSheets.kt` `Android/music/src/main/java/de/paulherter/swiftly/music/WideMenus.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvPlayerMenu.kt` | `crates/swiftly-music-desktop/src/view/menu.rs` |
| Song menu | `Android/music/src/main/java/de/paulherter/swiftly/music/Actions.kt` `Android/music/src/main/java/de/paulherter/swiftly/music/WideMenus.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvSongMenu.kt` | `crates/swiftly-music-desktop/src/view/menu.rs` |
| Settings | `Android/music/src/main/java/de/paulherter/swiftly/music/SettingsPages.kt` `Android/music/src/main/java/de/paulherter/swiftly/music/WideSettings.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvProfile.kt` `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvSettingsPages.kt` | `crates/swiftly-music-desktop/src/view/settings.rs` `crates/swiftly-music-desktop/src/view/settings/pages.rs` |
| Equalizer | `Android/music/src/main/java/de/paulherter/swiftly/music/EqualizerPage.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvSettingsPages.kt` | `crates/swiftly-music-desktop/src/view/settings/sliders.rs` |
| Smart downloads | `Android/music/src/main/java/de/paulherter/swiftly/music/SettingsPages.kt` | – | `crates/swiftly-music-desktop/src/view/settings/pages.rs` |
| Sign-in | `Android/music/src/main/java/de/paulherter/swiftly/music/SignInPage.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvSignIn.kt` | `crates/swiftly-music-desktop/src/view/sign_in.rs` |
| Who's listening | `Android/music/src/main/java/de/paulherter/swiftly/music/WhoListens.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvWho.kt` | `crates/swiftly-music-desktop/src/view/people.rs` |
| Navigation | `Android/music/src/main/java/de/paulherter/swiftly/music/MusicRoot.kt` `Android/music/src/main/java/de/paulherter/swiftly/music/WideFrame.kt` `Android/music/src/main/java/de/paulherter/swiftly/music/WideSidebar.kt` | `Android/music/src/main/java/de/paulherter/swiftly/music/tv/TvHome.kt` | `crates/swiftly-music-desktop/src/view/mod.rs` `crates/swiftly-music-desktop/src/view/sidebar.rs` `crates/swiftly-music-desktop/src/view/top_row.rs` |

On Android, phone and tablet are one app; from 700 dp of width it takes the files that begin with `Wide`. The iPad and the Mac share `Sources/Music/Wide`; only the settings differ: `Sources/Music/Wide/Settings/WideSettings.swift` on the iPad, `Sources/Music/Wide/Settings/WindowSettings.swift` on the Mac. On the desktop the side column is the player page. Apple TV and Android TV have no downloads. Audiobooks (`Sources/Music/iOS/Audiobooks/AudiobooksScreen.swift`) are not on Android yet.

## When systems may differ

Only for one of three reasons: **input** (thumb, pointer, remote), **distance** (hand, desk, sofa), **window size**. "It was easier" is not one. Which layout has what is in [DESIGN.md](../../../DESIGN.md), section 11.

## Take a change over

1. Finish it on one system, the one from the issue or the one you can run. Do not carry over something unproven.
2. Is part of it a rule, a text or a condition? Move that into the core first.
3. Find the same page in the table. Search for what the old code did: the key, the text, the name of the component.
4. Build it with that system's own components from [COMPONENTS.md](../../../COMPONENTS.md). Do not copy numbers from another system.
5. Compare the pictures side by side: same order, same words, same states, same result of every press. On the TV also: can the remote reach everything, and does "back" return to the same place?
6. Is it about sound? Listen on each system you name: every system has its own output below the shared engine.
7. List in the pull request: seen on, built only, not touched.
