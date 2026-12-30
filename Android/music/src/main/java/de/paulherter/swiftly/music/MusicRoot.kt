package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.union
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.LocalSwiftlyHaze
import de.paulherter.swiftly.design.parts.SwiftlyMenuHost
import de.paulherter.swiftly.design.parts.SwiftlyMiniTheme
import de.paulherter.swiftly.design.parts.SwiftlyPlayerPresentationRoot
import de.paulherter.swiftly.design.parts.SwiftlyRegisterPageHaze
import de.paulherter.swiftly.design.parts.SwiftlySheet
import de.paulherter.swiftly.design.parts.SwiftlyTabBar
import de.paulherter.swiftly.design.parts.SwiftlyTabBarMode
import de.paulherter.swiftly.design.parts.SwiftlyTabBarStripHeight
import de.paulherter.swiftly.design.parts.SwiftlyTabItem
import de.paulherter.swiftly.design.parts.SwiftlyTabLook
import de.paulherter.swiftly.design.parts.SwiftlyTabTheme
import de.paulherter.swiftly.design.parts.SwiftlyZoomPick
import de.paulherter.swiftly.design.parts.SwiftlyZoomScope
import de.paulherter.swiftly.music.core.ConnectIntent
import de.paulherter.swiftly.music.core.SignInIntent
import de.paulherter.swiftly.music.core.SignInStep
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.motionReduced
import dev.chrisbanes.haze.hazeSource
import dev.chrisbanes.haze.rememberHazeState

/** From this width the tablet's frame stands. */
private val WideFrom = 700.dp

/**
 * **The root** (iOS `MusicRoot`): the sign-in until there is an account, then the places with their pages, the mini player and the
 * tab bar over them, and the big player over everything.
 */
@Composable
fun MusicRoot(session: MusicSession) {
    val scope = rememberCoroutineScope()
    val navigation = remember { Navigation(scope, touch = true) }
    val account = session.active
    var known by remember { mutableStateOf(account?.key) }
    LaunchedEffect(account?.key) {
        // The first account opens Start anyway; a change of account closes everything.
        if (known != null && known != account?.key) navigation.reset(staysInProfile = account != null)
        known = account?.key
    }
    LaunchedEffect(session.playerRequested) { if (session.playerRequested) { session.playerRequested = false; navigation.playerOpen = session.shown.trackId != null } }
    LaunchedEffect(Unit) { MusicProof.run(session, navigation) }
    // Signed in, or the server no longer takes the account: Start says so and leads here through its button.
    var again by remember { mutableStateOf(false) }
    LaunchedEffect(account?.key, account?.expired) { if (account?.expired == false) again = false }
    // The account that is in use already may be added once more.
    LaunchedEffect(session.signIn.step) { if (session.signIn.step == SignInStep.SIGNED_IN && account?.expired == false) again = false }
    Box(Modifier.fillMaxSize().background(Theme.reason)) {
        if (account == null || again) {
            SignInPage(session, leave = if (again) ({ again = false }) else null)
        } else {
            Places(session, navigation, signInAgain = { session.send(SignInIntent.Reset); again = true }, addAccount = { address ->
                session.send(SignInIntent.Reset)
                // Another person on the same server: its address, with the headers it needs, is given already.
                if (address != null) session.send(SignInIntent.SubmitAddress(address, session.active?.let { session.core.ownHeaders(it.key) }.orEmpty()))
                again = true
            })
            WhoListensAtLaunch(session)
        }
    }
}

/** Before the pages are made, not after their first frame: they would stand there with the phone's title under the tablet's row. */
internal fun tellWidth(wide: Boolean) { if (Snapshot.withoutReadObservation { Theme.windowWide.value } != wide) Theme.windowWide.value = wide }

@Composable
private fun Places(session: MusicSession, navigation: Navigation, signInAgain: () -> Unit, addAccount: (String?) -> Unit) = BoxWithConstraints(Modifier.fillMaxSize()) {
    val wide = maxWidth >= WideFrom
    tellWidth(wide)
    navigation.wide = wide
    LaunchedEffect(wide) { navigation.turned() }
    val haze = rememberHazeState()
    val bottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val plays = session.shown.trackId != null
    val layout = WideLayout(maxWidth, maxHeight, plays)
    val mini = if (plays) (SwiftlyMiniTheme.height + SwiftlyMiniTheme.aboveBar).dp else 0.dp
    // What a page keeps free at its end, so its last line stands above the bar and the mini player.
    val clearance = if (wide) (if (plays) wideBarRoom(bottom) else bottom) + Wide.clearance else SwiftlyTabTheme.scrollRoom(bottom.value, mini.value).dp
    var menu by remember { mutableStateOf<Menu?>(null) }
    var menuOpen by remember { mutableStateOf(false) }
    var pick by remember { mutableStateOf<Pick?>(null) }
    var pickOpen by remember { mutableStateOf(false) }
    val shell = Shell(session, navigation, clearance, wide, signInAgain, addAccount)
    val menus = remember { WideMenuState() }
    // At its button on the tablet; from below on the phone, and where no finger says which button it was.
    val spot = { MenuSpot.take().takeIf { wide } }
    val showMenu = { next: Menu -> spot()?.let { menus.acts(next, it) } ?: run { menu = next; menuOpen = true } }
    val showPick = { next: Pick -> spot()?.let { menus.choices(next, it) } ?: run { pick = next; pickOpen = true } }
    val showPlayer = { sheet: PlayerSheet, lead: MenuLead, edge: WideMenuEdge ->
        val at = spot()
        if (at == null) navigation.playerSheet = sheet else when (sheet) {
            PlayerSheet.More -> menus.player(shell, lead, at, edge)
            PlayerSheet.Sleep -> menus.sleepTimer(session, at)
            PlayerSheet.Devices -> menus.devices(session, at)
        }
    }
    MusicKeys(session, navigation)
    // Holding a tile lifts it over everything, the bar too. The pages step back while the big player opens.
    SwiftlyMenuHost(Modifier.fillMaxSize().menuSpot(MenuPlace.Finger)) { SwiftlyZoomScope(navigation.zoom ?: remember { SwiftlyZoomPick() }) { CompositionLocalProvider(LocalMenu provides showMenu, LocalPick provides showPick, LocalPlayerMenu provides showPlayer) { SwiftlyPlayerPresentationRoot {
        // What a sheet lies on, the open player and the profile too: its glass blurs all of it.
        val under = rememberHazeState()
        SwiftlyRegisterPageHaze(under)
        Box(Modifier.fillMaxSize().hazeSource(under)) {
            // Under the open player or profile nothing can be reached, by TalkBack neither.
            val covered = navigation.playerOpen || navigation.profile != null || navigation.placeOpen
            val reach = if (covered) Modifier.clearAndSetSemantics { } else Modifier
            if (wide) WideShell(shell, layout, haze, reach) { Pages(shell) }
            else Box(Modifier.fillMaxSize().then(reach)) {
                Box(Modifier.fillMaxSize().hazeSource(haze).background(Theme.reason)) { Pages(shell) }
                CompositionLocalProvider(LocalSwiftlyHaze provides haze) {
                    Bar(SwiftlyTabBarMode.Bottom, navigation, Modifier.align(Alignment.BottomCenter))
                    // Over the player.
                    Arrival(shell, Modifier.align(Alignment.BottomCenter).padding(bottom = bottom + mini + SwiftlyTabBarStripHeight + (if (navigation.showsSearchField) SearchFieldRoom else 0.dp) + SwiftlyTokens.Spacing.md.dp))
                    MiniPlayer(session, open = { navigation.searchFocused = false; navigation.playerOpen = true }, Modifier.align(Alignment.BottomCenter)
                        .padding(horizontal = SwiftlyMiniTheme.side.dp).padding(bottom = bottom + SwiftlyMiniTheme.aboveBar.dp + SwiftlyTabBarStripHeight))
                    SearchFieldHost(shell, mini)
                }
            }
            RisingPage(navigation.profile, navigation::back, { navigation.profileArrived = it }) { WideProfilePage(shell, it) }
            ProfileSheet(shell)
            NowPlayingSheet(session, navigation, wide)
        }
        SwiftlySheet(menuOpen, { menuOpen = it }, menu?.title.orEmpty(), menu?.actions.orEmpty().sheet(), note = menu?.note, onGone = { menu = null })
        SwiftlySheet(pickOpen, { pickOpen = it }, pick?.title.orEmpty(), pick?.entries.orEmpty(), { it.label }, { it.selected }, { it.run() }, onGone = { pick = null })
        PlayerSheets(shell)
        CompositionLocalProvider(LocalSwiftlyHaze provides haze.takeIf { !navigation.playerOpen }) { WideMenuHost(menus) }
        PlaylistEdits(session)
        SupportHost(session, navigation)
        NoticeToast(session.connect.notice?.let(session::words)) { session.connect.send(ConnectIntent.DismissNotice) }
    } } } }
}

@Composable
private fun Bar(mode: SwiftlyTabBarMode, navigation: Navigation, modifier: Modifier) {
    val items = Region.entries.map { region ->
        SwiftlyTabItem(region, region.word, { Symbol(region.glyph, 24.dp, color = LocalContentColor.current, filled = region == navigation.region) },
                       identifier = "tab-${region.name}")
    }
    SwiftlyTabBar(mode, items, navigation.region, modifier, look = SwiftlyTabLook(accent = Theme.accent, ground = Theme.reason), select = navigation::select)
}

/** The shown place and its pages; a change of place is a hard cut. Every page keeps its state while it is open. */
@Composable
private fun Pages(shell: Shell) {
    val stack = shell.navigation.stack
    stack.holder = rememberSaveableStateHolder()
    stack.reduce = motionReduced()
    CompositionLocalProvider(LocalRootSeen provides shell.navigation.rootSeen) { MusicStackView(stack) { page -> Page(shell, page.route) } }
}

@Composable
private fun Page(shell: Shell, route: MusicRoute?) = when (route) {
    null -> when (shell.navigation.region) {
        Region.Start -> StartPage(shell)
        Region.Library -> LibraryPage(shell)
        Region.Search -> SearchPage(shell)
    }
    is MusicRoute.Album -> AlbumPage(shell, route.id)
    is MusicRoute.Playlist -> TrackListPage(shell, route)
    is MusicRoute.Favourites -> TrackListPage(shell, route)
    is MusicRoute.Mix -> TrackListPage(shell, route)
    is MusicRoute.ArtistTop -> TrackListPage(shell, route)
    is MusicRoute.Artist -> ArtistPage(shell, route.id)
    is MusicRoute.ArtistAlbums -> RailAllPage(shell, route)
    is MusicRoute.Rail -> RailAllPage(shell, route)
    is MusicRoute.Genre -> GenrePage(shell, route.name)
    is MusicRoute.Downloaded -> DownloadedPage(shell)
    is MusicRoute.Settings -> SettingsRoute(shell, route.page)
    is MusicRoute.License -> LicensePage(shell, route.id, route.name)
    is MusicRoute.OutsideAlbum -> OutsideAlbumPage(shell, route.key)
    is MusicRoute.OutsideArtist -> OutsideArtistPage(shell, route.key)
    is MusicRoute.Fetching -> FetchingPage(shell)
    is MusicRoute.Approvals -> ApprovalsPage(shell)
}

/** Where a page may begin: under the status bar and the camera, on the phone with the iPhone's room under the clock. */
@Composable
fun statusBar(): Dp = systemTop().let { if (Theme.windowWide.value) it else it + clockRoom(it.value).dp }

/** What [statusBar] adds to the system's own bar; the shared header knows only that one. */
@Composable
internal fun headerRoom(): Dp = (statusBar() - WindowInsets.statusBars.asPaddingValues().calculateTopPadding()).coerceAtLeast(0.dp)

/** The system's own bar and the camera, without the room [statusBar] adds. */
@Composable
internal fun systemTop(): Dp = WindowInsets.statusBars.union(WindowInsets.displayCutout.only(WindowInsetsSides.Top)).asPaddingValues().calculateTopPadding()

/** The clock stands in the middle of its bar and is about 14 high. On the iPhone 21 stay free under it; a low bar leaves less by itself, a high one enough. */
internal fun clockRoom(bar: Float): Float = (ClockHalf + UnderClock - bar / 2).coerceIn(0f, SwiftlyTokens.Spacing.lg)

private const val ClockHalf = 7f
private const val UnderClock = 21f

/** The height of the system's gesture line or buttons. */
@Composable
fun navigationBar(): Dp = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
