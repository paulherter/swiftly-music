package de.paulherter.swiftly.music.tv

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.parts.SwiftlyAvatar
import de.paulherter.swiftly.design.parts.SwiftlyGlass
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.parts.swiftlyGlass
import de.paulherter.swiftly.music.LocalPage
import de.paulherter.swiftly.music.LocalRootSeen
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.MusicStack
import de.paulherter.swiftly.music.Navigation
import de.paulherter.swiftly.music.OpenPage
import de.paulherter.swiftly.music.route
import de.paulherter.swiftly.music.Region
import de.paulherter.swiftly.music.SettingsPage
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.SnowBehind
import de.paulherter.swiftly.music.SnowFront
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.core.CollectionIntent
import de.paulherter.swiftly.music.core.ConnectIntent
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.RequestsIntent
import de.paulherter.swiftly.music.rootSeen
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** The places of the bar that have a page on the TV, and the profile. */
private val TvRegions = listOf(Region.Start, Region.Library, Region.Search)

/** The avatar among the places of the bar. */
internal data object TvAvatarPlace

/** What a press on the avatar does; null: it is only a picture. */
private val LocalTvProfile = compositionLocalOf<(() -> Unit)?> { null }

/** Whether the focus stood in the bar or on the page below when something covered both. */
@Stable
internal class TvBarFocus {
    val places = TvPlaces()
    var here = false
    /** The bar holds the focus because the user went there, not because there was nothing else to stand on yet. */
    fun wanted(open: Region): Boolean = here && places.at != null && places.at != open
}

/**
 * **The app after the sign-in** (`MusicTVHome`): the bar with its places, the pages that open on top, the big player over all of it. Back
 * closes one layer at a time: player, page, then a place back to Start, and from Start the app. [settings] draws the pages of the profile and
 * the settings; with it the avatar opens the first of them.
 */
@Composable
internal fun TvHome(session: MusicSession, navigation: Navigation, settings: (@Composable (Shell, SettingsPage) -> Unit)? = null, signInAgain: () -> Unit) {
    val shell = remember(session, navigation) { Shell(session, navigation, 0.dp, false, signInAgain, { }) }
    val scope = rememberCoroutineScope()
    val stage = remember { TvStage() }
    val bar = remember { TvBarFocus() }
    val stack = navigation.stack.also { it.reduce = true }
    val over = remember { TvOver() }
    val play = remember(session) { TvPlay(session, scope, over) }
    val door = remember(navigation) { TvDoor(navigation) }
    TvDoorMoves(door, navigation)
    val covered = navigation.playerOpen
    val free = over.open == null
    BackHandler(covered || stack.pages.isNotEmpty() || navigation.region != Region.Start) {
        if (navigation.playerOpen) navigation.playerOpen = false else if (stack.pages.isNotEmpty()) stack.back() else navigation.select(Region.Start)
    }
    LaunchedEffect(session.plays) { if (!session.plays) navigation.playerOpen = false }
    val profile = remember(shell, settings == null) { if (settings == null) null else ({ shell.open(MusicRoute.Settings(SettingsPage.Profile)) }) }
    CompositionLocalProvider(LocalTvProfile provides profile, LocalTvStage provides stage, LocalTvPlay provides play, LocalTvOver provides over, LocalTvDoor provides door, LocalRootSeen provides (navigation.rootSeen && stack.pages.isEmpty())) {
        Box(Modifier.fillMaxSize()) {
            Box(Modifier.fillMaxSize().then(if (covered || !free) Modifier.clearAndSetSemantics { } else Modifier)) {
                TvGround(stage)
                Layer(stack, stack.root, free && !covered && stack.pages.isEmpty()) { TvPlacesPage(shell, bar) }
                for (page in stack.pages + stack.leaving) key(page.number) { Layer(stack, page, free && !covered && page === stack.pages.lastOrNull()) { TvPage(shell, page.route, settings) } }
            }
            // It comes out of the pill, and the pages are out of the remote's reach meanwhile.
            if (door.stands) TvFront(covered && free) { TvPlayer(session, navigation, door) }
            TvArrival(session, !covered, Modifier.align(Alignment.BottomEnd))
            TvEdits(session, over)
            TvOverLayer(over)
            Notices(session, play, if (covered) SwiftlyTokens.TV.Spacing.sm.dp else if (stack.pages.isEmpty()) TvSpec.placeNoticeTop else TvSpec.pageNoticeTop, Modifier.align(Alignment.TopCenter))
        }
    }
}

/**
 * One page of the stack. The one that comes is there at once, and the one left behind fades off it: opened, the page below goes; closed,
 * the top one. A page underneath stays as it is, with its rows and its focus.
 */
@Composable
private fun Layer(stack: MusicStack, page: OpenPage, front: Boolean, content: @Composable () -> Unit) =
    Box(Modifier.fillMaxSize().graphicsLayer {
        alpha = if (page in stack.leaving) 1f - page.slide.value else stack.pages.minOfOrNull { if (it.number > page.number) it.slide.value else 1f } ?: 1f
    }.then(if (front) Modifier else Modifier.clearAndSetSemantics { })) {
        CompositionLocalProvider(LocalPage provides page) { TvFront(front, content) }
    }

/** The pages on the stack; a page that comes also gets its line in [onTv]. */
@Composable
private fun TvPage(shell: Shell, route: MusicRoute?, settings: (@Composable (Shell, SettingsPage) -> Unit)?) = when (route) {
    is MusicRoute.Album -> TvAlbum(shell, route.id)
    is MusicRoute.Playlist, is MusicRoute.Favourites, is MusicRoute.Mix, is MusicRoute.ArtistTop -> TvTracks(shell, route)
    is MusicRoute.Artist -> TvArtist(shell, route.id)
    is MusicRoute.Genre -> TvGenre(shell, route.name)
    is MusicRoute.Rail, is MusicRoute.ArtistAlbums -> TvRailAll(shell, route)
    is MusicRoute.OutsideAlbum -> TvOutsideAlbum(shell, route.key)
    is MusicRoute.OutsideArtist -> TvOutsideArtist(shell, route.key)
    is MusicRoute.Fetching, is MusicRoute.Approvals -> TvRequests(shell, waits = route is MusicRoute.Approvals)
    is MusicRoute.Settings -> settings?.invoke(shell, route.page) ?: Unit
    else -> Unit
}

/** The bar's places. Start stays alive behind the others, so its rows and its focus are where they were; the others are made when
 * they open, and their models keep place, order and word. */
@Composable
private fun TvPlacesPage(shell: Shell, bar: TvBarFocus) {
    val front = LocalTvFront.current
    val region = shell.navigation.region
    val start = remember { TvPlaces() }
    val shown by animateFloatAsState(if (region == Region.Start) 1f else 0f, Motion.change(), label = "place")
    // Winter's snow over the three places, held while the player or a page covers them.
    SnowBehind()
    Box(Modifier.fillMaxSize().onFocusChanged { if (it.hasFocus) bar.here = false }.graphicsLayer { alpha = shown }) {
        // Before the first tile was ever reached the focus can only stand in the bar: then it goes to the rows as soon as they are there.
        TvFront(front && region == Region.Start) { TvStart(shell, start) { !bar.here || (start.last == null && !bar.wanted(region)) } }
    }
    PlacePage(bar, front, region == Region.Library) { TvLibrary(shell) { !bar.here } }
    PlacePage(bar, front, region == Region.Search) { TvSearch(shell) { !bar.here } }
    SnowFront()
    TvTopBar(shell, bar, region)
}

/** A place beside Start: there while it is open and on its way out. */
@Composable
private fun PlacePage(bar: TvBarFocus, front: Boolean, open: Boolean, content: @Composable () -> Unit) {
    val shown by animateFloatAsState(if (open) 1f else 0f, Motion.change(), label = "place")
    if (open || shown > 0f) Box(Modifier.fillMaxSize().onFocusChanged { if (it.hasFocus) bar.here = false }.graphicsLayer { alpha = shown }) { TvFront(front && open, content) }
}

/** **The bar on top**: the places at the left in one glass, what plays and who listens at the right. The click switches, not the focus. */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
private fun TvTopBar(shell: Shell, bar: TvBarFocus, open: Region) {
    val front = LocalTvFront.current
    val places = bar.places
    // Back from the player the focus is on the pill again; from a tile's page the tile takes it.
    LaunchedEffect(front) { if (front && bar.here) places.last?.let { places.take(it, open) } }
    Row(Modifier.padding(start = TvSpec.edge, end = TvSpec.edge, top = TvSpec.barTop).fillMaxWidth().height(TvSpec.barHeight).onFocusChanged { if (it.hasFocus) bar.here = true }, Arrangement.SpaceBetween, Alignment.CenterVertically) {
        // From below the focus lands on the open place.
        Row(Modifier.focusProperties { onEnter = { if (requestedFocusDirection == FocusDirection.Up) runCatching { places.door(open).requestFocus() } } }.focusGroup().swiftlyGlass(SwiftlyGlass.Level.Knopf, CircleShape).padding(SwiftlyTvLook.barInset.dp)) {
            for (region in TvRegions) Tab(places, region, region == open) { if (region != open) shell.navigation.select(region) }
        }
        TvBarEnd(shell, places)
    }
}

/** **What plays and who listens**, the right end of the bar. */
@Composable
private fun TvBarEnd(shell: Shell, places: TvPlaces) {
    val profile = LocalTvProfile.current
    Row(Modifier.height(TvSpec.barHeight).focusGroup(), Arrangement.spacedBy(TvSpec.pillGap), Alignment.CenterVertically) {
        TvPillPlace(shell.session, places) { shell.navigation.openPlayer() }
        shell.session.active?.let { account ->
            if (profile == null) TvBarAvatar(account.userName, account.imageUrl, false)
            else TvPress(places, TvAvatarPlace, profile, label = translated("Profil") + ", " + account.userName, scale = TvSpec.avatarScale) { TvBarAvatar(account.userName, account.imageUrl, it) }
        }
    }
}

/** The same end on a page without the bar, where the bar has it: nothing of it moves on the way in or back. */
@Composable
internal fun TvCorner(shell: Shell, places: TvPlaces) = Box(Modifier.fillMaxWidth().padding(top = TvSpec.barTop, end = TvSpec.edge), contentAlignment = Alignment.TopEnd) { TvBarEnd(shell, places) }

/** Where up leads from the top of such a page. */
internal val MusicSession.corner: Any get() = if (plays) TvNowPill else TvAvatarPlace

/** The profile picture: a light veil at rest, clear in focus. */
@Composable
private fun TvBarAvatar(name: String, image: String?, focused: Boolean) {
    val veil by animateFloatAsState(if (focused) 0f else TvSpec.avatarRest, motion(SwiftlyMotion.Role.Focus), label = "veil")
    SwiftlyAvatar(name, TvSpec.avatar, Modifier.drawWithContent { drawContent(); drawCircle(Theme.reason, alpha = veil) }, image = image, ring = Theme.margin)
}

/** One place: the open one light with its sign filled in the accent, the focus white with dark words. */
@Composable
private fun Tab(places: TvPlaces, region: Region, open: Boolean, action: () -> Unit) = TvPress(places, region, action, on = open) { focused ->
    Row(Modifier.height(TvSpec.tabHeight).then(if (focused) Modifier.background(FocusWhite, CircleShape) else if (open) Modifier.background(White.copy(alpha = SwiftlyTvLook.tabOpen), CircleShape) else Modifier)
            .padding(start = SwiftlyTvLook.tabLeading.dp, end = SwiftlyTvLook.tabTrailing.dp), Arrangement.spacedBy(SwiftlyTvLook.tabGap.dp), Alignment.CenterVertically) {
        val ink = if (focused) Theme.reason else if (open) White else White.copy(alpha = SwiftlyTvLook.tabRest)
        Symbol(region.glyph, SwiftlyTvLook.tabGlyph.dp, color = if (open && !focused) Theme.accent else ink, filled = open)
        BasicText(region.word, style = TvType.tab.copy(color = ink), maxLines = 1, softWrap = false)
    }
}

/**
 * **A sentence that stands until something changes is told once.** The core keeps why a song does not play until something plays; told every
 * time it would hide each notice behind it. New words, or the same ones after they were gone, are told again.
 */
internal class ToldOnce {
    private var told by mutableStateOf<String?>(null)

    /** The sentence as it stands now, null: there is none. */
    fun follow(words: String?) { if (words != told) told = null }
    fun due(words: String?): String? = words?.takeIf { it != told }
    fun said(words: String) { told = words }
}

/** **The one place for short notices**, one at a time and in the core's words: why nothing plays, what a device says, a request that did not go through. */
@Composable
private fun Notices(session: MusicSession, play: TvPlay, top: Dp, modifier: Modifier) {
    val now = session.now
    val connect = session.connect.notice
    val once = remember { ToldOnce() }
    val error = session.problem(now)
    LaunchedEffect(error) { once.follow(error) }
    val (words, seen) = play.problem?.let { it to { play.problem = null } }
        ?: once.due(error)?.let { line -> line to { once.said(line) } }
        ?: now.notice?.let { it to { session.send(PlayerIntent.DismissNotice) } }
        ?: connect?.let { session.words(it) to { session.connect.send(ConnectIntent.DismissNotice) } }
        ?: session.collection.view.notice?.let { it to { session.collection.send(CollectionIntent.DismissNotice) } }
        ?: session.requests.view.notice?.let { it to { session.requests.send(RequestsIntent.DismissNotice) } }
        ?: (session.note?.text to { session.note = null })
    TvNotice(words, top, modifier, seen)
}
