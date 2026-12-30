@file:OptIn(ExperimentalFoundationApi::class, ExperimentalComposeUiApi::class)

package de.paulherter.swiftly.music.tv

import android.view.KeyEvent
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp

/** Whether the page around a view is the one in front: only there can anything take the focus. */
internal val LocalTvFront = compositionLocalOf { true }

/**
 * Says to [content] that it is in [front], **one frame after what was in front let go of the focus**. When the focused thing goes, Android at
 * once focuses the first thing it can: the bar's tab, or a page's first button instead of its start. In that frame there must be nothing to focus.
 */
@Composable
internal fun TvFront(front: Boolean, content: @Composable () -> Unit) {
    var ready by remember { mutableStateOf(false) }
    LaunchedEffect(front) {
        if (front) withFrameNanos { }
        ready = front
    }
    val here = front && ready
    CompositionLocalProvider(LocalTvFront provides here, LocalTvReach provides rememberUpdatedState(here), content = content)
}

/**
 * The same as [LocalTvFront], for the places themselves: one value for all of them, so they are out of reach in the same moment. The tiles of a
 * lazy row are composed one after the other, and the focus would jump to the one whose turn has not come yet.
 */
private val LocalTvReach = compositionLocalOf<State<Boolean>> { mutableStateOf(true) }

/**
 * **The places of one page the focus can stand on**, by key. The page keeps them while it is open, so back lands on the tile that opened
 * the next page: [last] is where the focus was, [at] where it is (null: elsewhere). [seen]: hears of every place it comes to.
 */
@Stable
internal class TvPlaces(private val seen: (Any) -> Unit = {}) {
    private val doors = HashMap<Any, FocusRequester>()
    var at: Any? by mutableStateOf(null)
        private set
    var last: Any? = null
        private set

    fun door(key: Any): FocusRequester = doors.getOrPut(key) { FocusRequester() }

    fun stood(key: Any, here: Boolean) {
        if (here) { at = key; last = key; seen(key) } else if (at == key) at = null
    }

    /** What the focus stood on is gone for good. */
    fun forget(key: Any) { if (last == key) last = null }

    /** False: the place is not on the screen (yet). */
    fun ask(key: Any): Boolean {
        runCatching { door(key).requestFocus() }
        return at == key
    }

    /**
     * Puts the focus on [wanted]. A page that is still being built has no such place yet, so it is asked once a frame; is it not there after
     * a moment, [other] gets it. Stops as soon as it stands.
     */
    suspend fun take(wanted: Any, other: Any = wanted) {
        repeat(TRIES) { turn ->
            withFrameNanos { }
            if (at == wanted) return
            if (ask(if (turn < TRIES / 3) wanted else other)) return
            // The other one is not there either, but by now the wanted one may be.
            if (turn >= TRIES / 3 && other != wanted && ask(wanted)) return
        }
    }

    private companion object { const val TRIES = 45 }
}

/**
 * **The page holds the focus while it is in front**: on [start] when it opens, on what it stood on when it comes back, and again when the
 * thing it stood on goes away. [again]: with a new value it goes to [start] (an error page and its button, and back), unless it stands somewhere.
 * [mayTake]: false while the focus stands in the bar and belongs there.
 */
@Composable
internal fun TvHolds(places: TvPlaces, start: Any, again: Any? = null, mayTake: () -> Boolean = { true }) {
    val front = LocalTvFront.current
    val seen = remember { arrayOf(again) }
    LaunchedEffect(front, again) {
        if (!front) return@LaunchedEffect
        val fresh = seen[0] != again
        seen[0] = again
        if (!mayTake() || fresh && places.at != null) return@LaunchedEffect
        places.take(if (fresh) start else places.last ?: start, start)
    }
    LaunchedEffect(front, places.at == null) { if (front && places.at == null && places.last != null && mayTake()) places.take(places.last ?: start, start) }
}

/** Marks what follows (`clickable`, `focusable`) as the place [key]. */
@Composable
internal fun Modifier.place(places: TvPlaces, key: Any): Modifier {
    val reach = LocalTvReach.current
    DisposableEffect(places, key) { onDispose { places.stood(key, false) } }
    return focusRequester(places.door(key)).onFocusChanged { places.stood(key, it.isFocused) }.focusProperties { canFocus = reach.value }
}

/** The remote's playback key on a tile plays the tile; without [play] the key goes on to what is playing. */
internal fun Modifier.playKey(play: (() -> Unit)?): Modifier = if (play == null) this else onPreviewKeyEvent { event ->
    val key = event.nativeKeyEvent
    if (!isPlayKey(key.keyCode)) return@onPreviewKeyEvent false
    if (key.action == KeyEvent.ACTION_DOWN && key.repeatCount == 0) play()
    true
}

/**
 * **A row of tiles**: from above or below the focus lands on [first], the tile under the heading, and left and right never leave the row.
 * [leftOut]: something stands beside it, and left from the first tile leads there.
 */
internal fun Modifier.tileRow(places: TvPlaces, leftOut: Boolean = false, first: () -> Any?): Modifier = focusProperties {
    onEnter = { if (requestedFocusDirection == FocusDirection.Up || requestedFocusDirection == FocusDirection.Down) first()?.let { runCatching { places.door(it).requestFocus() } } }
    onExit = { if (requestedFocusDirection == FocusDirection.Left && !leftOut || requestedFocusDirection == FocusDirection.Right) cancelFocusChange() }
}.focusGroup()

/** The way up out of a group goes to [target], or nowhere without one. */
internal fun Modifier.upTo(places: TvPlaces, target: () -> Any?): Modifier = focusProperties {
    onExit = { if (requestedFocusDirection == FocusDirection.Up) { val key = target(); if (key == null) cancelFocusChange() else runCatching { places.door(key).requestFocus() } } }
}.focusGroup()

// Where a list comes to rest around the focused thing.

/** The row stands still at the top of its window: the focused thing always at [top]. */
internal fun pinned(offset: Float, top: Float): Float = offset - top

/** As little as possible: only until the thing keeps [before] and [after] free at the two ends. */
internal fun nudge(offset: Float, size: Float, container: Float, before: Float, after: Float): Float = when {
    offset < before -> offset - before
    offset + size > container - after -> minOf(offset + size - (container - after), offset - before)
    else -> 0f
}

@Composable
internal fun rememberPinned(top: Dp): BringIntoViewSpec {
    val px = with(LocalDensity.current) { top.toPx() }
    return remember(px) { object : BringIntoViewSpec { override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float) = pinned(offset, px) } }
}

@Composable
internal fun rememberKept(before: Dp, after: Dp): BringIntoViewSpec {
    val (start, end) = with(LocalDensity.current) { before.toPx() to after.toPx() }
    return remember(start, end) { object : BringIntoViewSpec { override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float) = nudge(offset, size, containerSize, start, end) } }
}
