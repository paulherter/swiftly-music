package de.paulherter.swiftly.music

import android.os.Build
import android.view.RoundedCorner
import androidx.activity.compose.BackHandler
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.gestures.rememberScrollableState
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import de.paulherter.swiftly.design.LocalReduceMotion
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyCrossfade
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.parts.SwiftlyMiniTheme
import de.paulherter.swiftly.design.parts.SwiftlyPlayerPresentation
import de.paulherter.swiftly.design.parts.SwiftlyZoomDestination
import de.paulherter.swiftly.design.parts.SwiftlyZoomFlight
import de.paulherter.swiftly.design.parts.SwiftlyZoomSlot
import de.paulherter.swiftly.design.parts.swiftlyZoomPick
import de.paulherter.swiftly.music.core.NowPart
import kotlinx.coroutines.CancellationException

/** What the big player shows instead of the cover. */
internal enum class Pane { Lyrics, Queue }

/** Reduced motion has no page that follows the finger: a pull this far down its height closes it. */
private const val CLOSE_SHARE = 0.2f
/** A pull this far on the full-screen lyrics brings the small head back; the player stays. */
private const val SHRINK = 40f
private val Fallback = listOf(Color(0xFF3A3A40), Color(0xFF121214))

/** The bar as the source the big player grows out of (iOS `matchedTransitionSource` on the mini player); one, whatever page stands under it. */
internal val PlayerSlot = SwiftlyZoomSlot("player", "now")
/** The card's corner where the screen has none of its own to tell. */
private const val CARD_CORNER = 36f

/** The radius of the screen's own corners in dp: the player keeps them on its whole way and is one with them when it stands. */
@Composable
private fun screenCorner(): Float {
    val density = LocalDensity.current.density
    val insets = LocalView.current.rootWindowInsets
    val own = if (Build.VERSION.SDK_INT >= 31) insets?.getRoundedCorner(RoundedCorner.POSITION_TOP_LEFT)?.radius ?: 0 else 0
    return maxOf(own / density, CARD_CORNER)
}

/**
 * **The big player** (iOS `NowPlayingSheet`): grows out of the bar over everything and goes back into it, by the button, the back gesture or
 * a pull down, and hangs on the finger meanwhile. It is the same flight the pages have (`SwiftlyZoomDestination`).
 */
@Composable
fun NowPlayingSheet(session: MusicSession, navigation: Navigation, wide: Boolean) {
    val now = session.shown
    LaunchedEffect(now.trackId == null) { if (now.trackId == null) navigation.playerOpen = false }
    // Ground and big cover are made when the song comes (iOS `CoverWash.prepare`): the player opens with both, not grey and empty.
    LaunchedEffect(now.cover?.large) { now.cover?.let { cover -> cover.large?.let { session.covers.ground(it, cover.near) } } }
    LaunchedEffect(now.cover?.full) { now.cover?.full?.let { session.covers.bitmap(it) } }
    // The page's content steps back while the player is open; its header and ground stand still.
    LaunchedEffect(navigation.playerOpen) { SwiftlyPlayerPresentation.shared.setOpen(navigation.playerOpen) }
    DisposableEffect(Unit) { onDispose { SwiftlyPlayerPresentation.shared.setOpen(false) } }
    val pick = swiftlyZoomPick() ?: return
    val still = LocalReduceMotion.current
    val flights = rememberCoroutineScope()
    var flight by remember { mutableStateOf<SwiftlyZoomFlight?>(null) }
    LaunchedEffect(navigation.playerOpen) {
        if (navigation.playerOpen) (flight ?: SwiftlyZoomFlight(PlayerSlot, pick, flights, still).also { flight = it }).open()
        else flight?.close { flight = null; navigation.playerGone() } ?: navigation.playerGone()
    }
    LaunchedEffect(Unit) { snapshotFlow { flight?.atRest == true }.collect { navigation.playerArrived = it } }
    DisposableEffect(Unit) { onDispose { flight?.end(); navigation.playerArrived = false } }
    val going = flight ?: return
    val close = { navigation.playerOpen = false }
    // Only once the player is there: the last handler to come answers first, before the pages under it.
    PredictiveBackHandler(navigation.playerOpen) { events ->
        var begun = false
        try {
            events.collect { event ->
                if (still || event.touchX.isNaN()) return@collect
                val finger = Offset(event.touchX, event.touchY)
                if (!begun) { begun = true; going.dragBegin(finger) }
                going.dragTo(finger)
            }
            close()
        } catch (gone: CancellationException) {
            if (begun) going.letGo()
            throw gone
        }
    }
    val density = LocalDensity.current.density
    /** The lyrics have the whole height; the controls are gone. */
    var full by remember { mutableStateOf(false) }
    var pulled by remember { mutableFloatStateOf(0f) }
    SwiftlyZoomDestination(going, Modifier.fillMaxSize(), onPullDismiss = close.takeIf { !full }, onReopen = { navigation.playerOpen = true }, bar = true,
                           sourceCorner = if (wide) SwiftlyCorner.area else SwiftlyMiniTheme.height / 2, pageCorner = screenCorner()) {
        // What nothing in the player scrolls is left over and pulls the page. On the full-screen lyrics a pull only brings the small head back.
        val pulls = if (!full && !still) Modifier.scrollable(rememberScrollableState { 0f }, Orientation.Vertical)
            else Modifier.draggable(rememberDraggableState { pulled += it }, Orientation.Vertical, onDragStarted = { pulled = 0f }, onDragStopped = { speed ->
                if (full) { if (pulled > SHRINK * density || speed > FLING * density) full = false }
                else if (pulled > going.height * CLOSE_SHARE || speed > FLING * density) close()
            })
        Box(Modifier.fillMaxSize().then(pulls)) {
            Ground(session, now)
            CompositionLocalProvider(LocalContentColor provides PlayerInk.white) { Player(session, navigation, now, wide, full) { full = it } }
        }
    }
}

/** The finished picture of the song's cover, edge to edge; the next one fades in once it is there. */
@Composable
private fun Ground(session: MusicSession, now: NowPart) {
    val ground = rememberCoverGround(session.covers, now.cover?.large, now.cover?.near.orEmpty())
    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(Fallback)))
    SwiftlyCrossfade(ground, label = "ground", role = SwiftlyMotion.Role.Standard) { picture ->
        if (picture != null) Image(picture, null, Modifier.fillMaxSize(), contentScale = ContentScale.FillBounds)
    }
}

@Composable
private fun Player(session: MusicSession, navigation: Navigation, now: NowPart, wide: Boolean, full: Boolean, setFull: (Boolean) -> Unit) {
    var pane by navigation::playerPane
    LaunchedEffect(Unit) { when (MusicProof["MusicProofSheet"]) { "lyrics" -> pane = Pane.Lyrics; "queue" -> pane = Pane.Queue } }
    // Opened again, the cover stands there again.
    DisposableEffect(Unit) { onDispose { pane = null } }
    LaunchedEffect(pane) { if (pane != Pane.Lyrics) setFull(false) }
    val toggle: (Pane) -> Unit = { pane = if (pane == it) null else it }
    BackHandler(pane != null) { pane = null }
    BackHandler(full) { setFull(false) }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val large = wide && maxHeight >= WideBigFrom
        when {
            large -> WideBigPlayer(session, navigation, now, pane, toggle)
            maxWidth > maxHeight -> SidePlayer(session, navigation, now, pane, toggle)
            else -> PhonePlayer(session, navigation, now, pane, toggle, full, setFull)
        }
    }
}
