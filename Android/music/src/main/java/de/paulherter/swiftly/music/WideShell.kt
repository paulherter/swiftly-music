package de.paulherter.swiftly.music

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.SwiftlyVisibility
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.parts.LocalSwiftlyHaze
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.hazeSource
import dev.chrisbanes.haze.rememberHazeState

/** **What stands where in a window** (iOS `WideLayout`). */
internal class WideLayout(width: Dp, height: Dp, plays: Boolean) {
    /** The sidebar is not beside the page; a button in the top row lays it over the page. */
    val folded = width < 760.dp
    /** A window as low as a phone on its side has no room for a column: there, and in a narrow window, the big player shows lyrics and queue. */
    private val high = height >= WideBigFrom
    /** The column stands beside the page. */
    val columnBeside = plays && high && width >= 1160.dp
}

/** What the player takes at the window's lower edge, its margin included. */
internal fun wideBarRoom(system: Dp): Dp = WideBar.height + maxOf(WideBar.bottom, system)

/** What the tablet's frame remembers: the column's page over every start of the app, what lies over the page only until it is closed. */
@Stable
internal class WideState(context: Context) {
    private val store = context.getSharedPreferences("musik", Context.MODE_PRIVATE)
    private var chosen by mutableStateOf(WidePane.entries.firstOrNull { it.name == store.getString(PANE, null) } ?: WidePane.Song)
    var pane: WidePane
        get() = chosen
        set(next) { chosen = next; store.edit().putString(PANE, next.name).apply() }
    var sidebarUp by mutableStateOf(false)

    /** Lyrics or queue in the player. Again on it: the column shows the song. Without a column the big player opens. */
    fun choose(wanted: WidePane, layout: WideLayout, navigation: Navigation) {
        if (layout.columnBeside) pane = if (pane == wanted) WidePane.Song else wanted
        else navigation.openPlayer(if (wanted == WidePane.Lyrics) Pane.Lyrics else Pane.Queue)
    }

    private companion object { const val PANE = "wideColumnPane" }
}

/**
 * **The frame of the tablet** (iOS `WideShell`): the sidebar, the page with its top row, the column of the song at the right, and the player
 * over the whole width under them. [haze] is everything the player lies on.
 */
@Composable
internal fun WideShell(shell: Shell, layout: WideLayout, haze: HazeState, modifier: Modifier, pages: @Composable () -> Unit) = Box(modifier.fillMaxSize()) {
    val session = shell.session
    val navigation = shell.navigation
    val context = LocalContext.current
    val state = remember { WideState(context.applicationContext) }
    val library = rememberSideLibrary(session)
    val plays = session.shown.trackId != null
    val system = navigationBar()
    val barRoom = if (plays) wideBarRoom(system) else 0.dp
    val under = remember { SeenPage() }
    LaunchedEffect(layout.folded) { if (!layout.folded) state.sidebarUp = false }
    // A page that opens is meant to be seen.
    LaunchedEffect(navigation.region, navigation.stack.top) { if (under.changed(navigation.stack.top)) state.sidebarUp = false }

    val sidebar: @Composable () -> Unit = { WideSidebar(shell, library, barRoom, close = { state.sidebarUp = false }) }
    val column: @Composable () -> Unit = {
        WideSideColumn(session, navigation, state.pane, { state.pane = it },
                       Modifier.padding(top = Wide.topRoom(), bottom = wideBarRoom(system) + Wide.margin, end = Wide.margin))
    }
    val covered = state.sidebarUp
    Box(Modifier.fillMaxSize().hazeSource(haze).background(Theme.reason)) {
        Row(Modifier.fillMaxSize().then(if (covered) Modifier.clearAndSetSemantics { } else Modifier)) {
            if (!layout.folded) sidebar()
            Box(Modifier.weight(1f).fillMaxHeight()) {
                val page = rememberHazeState()
                Box(Modifier.fillMaxSize().hazeSource(page)) {
                    CompositionLocalProvider(LocalColumnRoom provides if (layout.columnBeside) Wide.columnRoom else 0.dp, content = pages)
                }
                if (plays) WideBottomFade(Modifier.align(Alignment.BottomCenter))
                CompositionLocalProvider(LocalSwiftlyHaze provides page) {
                    WideTopRow(shell, Modifier.align(Alignment.TopCenter), if (layout.folded) ({ navigation.searchFocused = false; state.sidebarUp = true }) else null)
                }
            }
        }
        SwiftlyVisibility(layout.columnBeside, Modifier.align(Alignment.CenterEnd), fadeIn(motion(SwiftlyMotion.Role.Standard)), fadeOut(motion(SwiftlyMotion.Role.Standard))) { column() }
        Over(layout.folded && state.sidebarUp, close = { state.sidebarUp = false }, content = sidebar)
    }
    CompositionLocalProvider(LocalSwiftlyHaze provides haze) {
        Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(horizontal = Wide.margin).padding(bottom = maxOf(WideBar.bottom, system)),
               Arrangement.spacedBy(SwiftlyTokens.Spacing.lg.dp), Alignment.CenterHorizontally) {
            Arrival(shell, Modifier)
            SwiftlyVisibility(plays, Modifier, fadeIn(motion(SwiftlyMotion.Role.Standard)) + slideInVertically(motion(SwiftlyMotion.Role.Standard)) { it },
                              fadeOut(motion(SwiftlyMotion.Role.Standard)) + slideOutVertically(motion(SwiftlyMotion.Role.Standard)) { it }) {
                WidePlayerBar(session, navigation, state.pane.takeIf { layout.columnBeside }, { state.choose(it, layout, navigation) }, Modifier)
            }
        }
    }
}

/** Tells a page that opened from the one the frame began with. */
private class SeenPage {
    private var last: OpenPage? = null
    fun changed(now: OpenPage): Boolean = (last != null && last !== now).also { last = now }
}

/** The sidebar over the page: a tap beside it or the way back closes it. With reduced motion it fades. */
@Composable
private fun BoxScope.Over(up: Boolean, close: () -> Unit, content: @Composable () -> Unit) {
    if (up) BackHandler(onBack = close)
    SwiftlyVisibility(up, Modifier.fillMaxSize(), fadeIn(motion(SwiftlyMotion.Role.Standard)), fadeOut(motion(SwiftlyMotion.Role.Standard))) {
        val word = translated("Schließen")
        Box(Modifier.fillMaxSize().background(SwiftlyTokens.Colors.surfaceOverlay.color).pointerInput(Unit) { detectTapGestures { close() } }
            .semantics { contentDescription = word; role = Role.Button; onClick { close(); true } })
    }
    SwiftlyVisibility(up, Modifier.align(Alignment.CenterStart),
                      slideInHorizontally(motion(SwiftlyMotion.Role.Standard)) { -it }, slideOutHorizontally(motion(SwiftlyMotion.Role.Standard)) { -it }) { content() }
}
