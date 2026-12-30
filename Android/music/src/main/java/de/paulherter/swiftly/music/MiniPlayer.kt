package de.paulherter.swiftly.music

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalReduceMotion
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyHaptics
import de.paulherter.swiftly.design.parts.SwiftlyMiniApp
import de.paulherter.swiftly.design.parts.SwiftlyMiniPlayer
import de.paulherter.swiftly.design.parts.SwiftlyMiniState
import de.paulherter.swiftly.design.parts.swiftlyZoomSource
import de.paulherter.swiftly.design.withReducedFadeSeen
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.launch

/** A pull this far, or a fling this fast (dp a second), means it. */
private const val AWAY = 44f
internal const val FLING = 500f
/** How far the pill leaves downwards. */
private const val OUT = 140f
/** The rubber band while there is nothing to end here. */
private const val STRETCH = 36f

/** What of a pull that may not end anything the pill gives way. */
internal fun stretched(pull: Float): Float = STRETCH * (1 - 1 / (pull / STRETCH + 1))

/**
 * **The mini player** over the tab bar (iOS `MiniPlayer`): a tap opens the player, a pull up opens it at once, and pulled down the pill
 * goes with the finger and ends the music. While another device plays there is nothing to end here: the pill only gives way a little.
 */
@Composable
fun MiniPlayer(session: MusicSession, open: () -> Unit, modifier: Modifier) {
    val now = session.shown
    if (now.trackId == null) return
    val density = LocalDensity.current.density
    val scope = rememberCoroutineScope()
    val haptics = LocalSwiftlyHaptics.current
    val still = LocalReduceMotion.current
    val mayLeave by rememberUpdatedState(session.remote == null)
    /** Where the pill stands, in dp under its place. */
    val away = remember { Animatable(0f) }
    /** Reduced motion: it fades where it stands. */
    val seen = remember { Animatable(1f) }
    var pull by remember { mutableStateOf(0f) }
    /** This pull went up and has opened the player: the rest of it moves nothing here. */
    var spent by remember { mutableStateOf(false) }
    val leave = { speed: Float ->
        haptics.tap(SwiftlyHaptics.Weight.Medium)
        scope.launch {
            if (still) withReducedFadeSeen(true) { seen.animateTo(0f, SwiftlyMotion.reducedFade()) }
            else away.animateTo(OUT, SwiftlyMotion.spec(SwiftlyMotion.Role.EmphasizedLand), speed)
            session.control(PlayerIntent.Stop)
            away.snapTo(0f)
            seen.snapTo(1f)
        }
    }
    SwiftlyMiniPlayer(
        SwiftlyMiniApp.Music,
        if (now.loadingVisible) SwiftlyMiniState.Loading else if (now.playing) SwiftlyMiniState.Playing else SwiftlyMiniState.Paused,
        now.title, session.playsOn ?: now.artist.orEmpty(), toggle = { session.control(PlayerIntent.Toggle) },
        cover = { Cover(now.cover?.small, Modifier.size(SwiftlyTokens.Size.miniCover.dp), SwiftlyTokens.Radius.small.dp, 14.dp) },
        modifier = modifier.graphicsLayer { translationY = away.value * density; alpha = seen.value * (1f - minOf(away.value / 260f, 0.7f)) }
            // The swipe has a way without a finger, too.
            .semantics { if (session.remote == null) customActions = listOf(CustomAccessibilityAction(translated("Wiedergabe beenden")) { leave(0f); true }) }
            .draggable(
                rememberDraggableState { delta ->
                    if (spent) return@rememberDraggableState
                    pull += delta / density
                    if (pull < 0f && away.value == 0f) { spent = true; open() }
                    else scope.launch { away.snapTo(pull.coerceAtLeast(0f).let { if (mayLeave) it else stretched(it) }) }
                },
                Orientation.Vertical, onDragStarted = { pull = away.value; spent = false },
                onDragStopped = { velocity ->
                    val speed = velocity / density
                    if (spent) return@draggable
                    if (mayLeave && (away.value > AWAY || speed > FLING)) leave(speed)
                    else scope.launch { away.animateTo(0f, SwiftlyMotion.spec(SwiftlyMotion.Role.Standard), if (mayLeave) speed else 0f) }
                },
            ).swiftlyZoomSource(PlayerSlot.id, PlayerSlot.row),
        deviceGlyph = session.playsOnGlyph?.let { slot(it) }, open = open, next = { session.control(PlayerIntent.Next) }, previous = { session.control(PlayerIntent.Previous) },
    )
}
