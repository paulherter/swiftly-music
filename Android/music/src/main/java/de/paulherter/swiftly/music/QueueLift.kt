package de.paulherter.swiftly.music

import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.animate
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.util.VelocityTracker
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** The place a row lifted at [from] stands over after [way] px; every row is [row] px tall. */
internal fun queuePlace(from: Int, way: Float, count: Int, row: Float): Int =
    if (count <= 0 || row <= 0f) from else (from + (way / row).roundToInt()).coerceIn(0, count - 1)

/**
 * **A row of the queue in the hand** (iOS `QueueDrag`): it goes with the finger, the rows it passes make room, and near the upper and
 * lower end the list scrolls under it. On release it glides into its place; only then the core is told.
 */
@Stable
internal class QueueLift(private val list: LazyListState, private val scope: CoroutineScope) {
    var held by mutableStateOf<String?>(null)
        private set
    /** How far the held row is from its own place, in px. */
    var way by mutableFloatStateOf(0f)
        private set
    private var from by mutableIntStateOf(0)
    private var to by mutableIntStateOf(0)
    /** Rows glide to a new place by themselves; not while one is held, nor in the moment it is dropped: there they stand already. */
    var calm by mutableStateOf(true)
        private set

    internal var keys: List<String> = emptyList()
    /** Height of a row, and how much at the list's lower end lies behind the controls. */
    internal var row = 0f
    internal var below = 0f
    internal var zone = 0f
    internal var speed = 0f
    internal var move: (Int, Int) -> Unit = { _, _ -> }
    internal var feel: () -> Unit = {}
    internal var settle: FiniteAnimationSpec<Float>? = null

    private var finger = 0f
    private var travelled = 0f
    private var scrolled = 0f
    private var edge: Job? = null
    private var landing: Job? = null

    /** What the row at [at] gives way for the held one. */
    fun shift(at: Int): Float = when {
        held == null -> 0f
        at in (from + 1)..to -> -row
        at in to..<from -> row
        else -> 0f
    }

    fun start(key: String, at: Float) {
        // The last one still glides into its place: it stands there now.
        if (landing != null) land()
        val index = keys.indexOf(key)
        val item = list.layoutInfo.visibleItemsInfo.firstOrNull { it.key == key } ?: return
        if (index < 0) return
        calm = false
        from = index
        to = index
        way = 0f
        travelled = 0f
        scrolled = 0f
        finger = item.offset + list.layoutInfo.beforeContentPadding + at
        held = key
        feel()
        edge = scope.launch { scrollAtEdge() }
    }

    fun drag(delta: Float) {
        if (held == null || landing != null) return
        travelled += delta
        finger += delta
        follow()
    }

    fun drop(velocity: Float) {
        if (held == null || landing != null) return
        edge?.cancel()
        val end = (to - from) * row
        val spec = settle
        if (end == way || spec == null) return land()
        landing = scope.launch { animate(way, end, velocity, spec) { value, _ -> way = value }; landing = null; land() }
    }

    /** The system took the touch: the row goes back. */
    fun cancel() {
        edge?.cancel()
        landing?.cancel()
        landing = null
        rest()
    }

    private fun follow() {
        way = travelled + scrolled
        val place = queuePlace(from, way, keys.size, row)
        if (place != to) { to = place; feel() }
    }

    private fun land() {
        landing?.cancel()
        landing = null
        val key = held ?: return
        // The queue may have moved on meanwhile: the place counts from where the row stands now.
        val now = keys.indexOf(key)
        val target = (to + now - from).coerceIn(0, maxOf(keys.lastIndex, 0))
        rest()
        if (now >= 0 && now != target) move(now, target)
    }

    private fun rest() {
        held = null
        way = 0f
        scope.launch { repeat(2) { withFrameNanos { } }; if (held == null) calm = true }
    }

    private suspend fun scrollAtEdge() {
        var last = withFrameNanos { it }
        while (true) {
            val now = withFrameNanos { it }
            val seconds = (now - last) / 1e9f
            last = now
            val end = list.layoutInfo.viewportSize.height - below
            val push = (1f - (end - finger) / zone).coerceIn(0f, 1f) - (1f - finger / zone).coerceIn(0f, 1f)
            if (push == 0f) continue
            val moved = list.scrollBy(push * speed * seconds)
            if (moved != 0f) { scrolled += moved; follow() }
        }
    }
}

/** The handle's touch: the row is lifted the moment the finger moves on it. */
internal suspend fun PointerInputScope.liftByHandle(lift: QueueLift, key: () -> String, hold: () -> Unit, release: () -> Unit) {
    val tracker = VelocityTracker()
    // The handle goes with the row, so its own coordinates stand still: the finger's way is summed up.
    var total = 0f
    detectVerticalDragGestures(
        onDragStart = { tracker.resetTracking(); total = 0f; hold(); lift.start(key(), it.y) },
        onDragEnd = { release(); lift.drop(tracker.calculateVelocity().y) },
        onDragCancel = { release(); lift.cancel() },
    ) { change, delta ->
        change.consume()
        total += delta
        tracker.addPosition(change.uptimeMillis, Offset(0f, total))
        lift.drag(delta)
    }
}
