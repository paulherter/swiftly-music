package de.paulherter.swiftly.design.parts

import androidx.activity.BackEventCompat
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.SaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import de.paulherter.swiftly.design.FullDuration
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

// **The one page stack of the apps** (iOS `NavigationStack` with the zoom covers): in the player the areas, the place sheet (Profil,
// Merkliste) and the titles over it, in Swiftly Music every place and the profile push, slide and swipe back through this file.
//
// The motion is `NavigationStack`'s, not Android's: the new page slides in from the right, the old one recedes to the left and
// darkens; a title opened from a tile grows out of it instead (`SwiftlyZoomFlight`). The back gesture drags the page with the finger.
//
// A page leaves the stack the moment back is asked for and is only drawn on until it is gone (`leaving`). So nothing waits for a motion
// to end: the next tap opens the next page at once, back turns a page round that is still coming in, and a tap on the tile a title
// flies home into opens it again.

/** One page on a stack. [target] is `null` for an area's own first page. */
@Stable
class SwiftlyStackPage<T : Any> internal constructor(
    val target: T?, val number: Int, internal val flight: SwiftlyZoomFlight?,
    /** Opened from the sidebar's bookmarks: it has no way back of its own (iOS `swiftlyBackHidden`). */ val fromSidebar: Boolean,
    out: Boolean,
) {
    /** How far the page is out to the right: 0 is at rest, 1 is gone. */
    val slide = Animatable(if (out) 1f else 0f)
    internal var motion: Job? = null
    /** Its place from the back to the front: what came last lies on top. */
    internal var rank = number
    /** It takes the place of the pages under it. */
    internal var alone = false
    /** What the page holds for as long as it is open, also while another one covers it. */
    val held = HashMap<String, Any>()
    /** On its way in, out or under the finger: the page below shows. */
    internal val moves: Boolean get() = slide.value > 0f || (flight != null && !flight.atRest)
}

/**
 * The pages of one place, and their motion. [pick]: the tiles a page can grow out of; `null`: pages only slide. [id] tells targets apart.
 * [rooted] = false: the stack stands over something else and shows nothing of its own while it is empty (the titles over the place sheet).
 */
@Stable
open class SwiftlyPageStack<T : Any>(
    private val name: String, private val scope: CoroutineScope, private val pick: SwiftlyZoomPick? = null,
    var holder: SaveableStateHolder? = null, reduce: Boolean = false, private val rooted: Boolean = true, private val id: (T) -> String = { it.toString() },
) {
    /** Reduce Motion as the system has it now; the pages fade instead of moving. */
    var reduce by mutableStateOf(reduce)
    private var count = 0
    private var ranks = 0
    /** The first page; it never leaves. */
    var root by mutableStateOf(SwiftlyStackPage<T>(null, 0, null, fromSidebar = false, out = false))
        private set
    /** What was opened on top of the first page. */
    val pages = mutableStateListOf<SwiftlyStackPage<T>>()
    /** Pages on their way out: drawn, but no longer part of the stack. */
    val leaving = mutableStateListOf<SwiftlyStackPage<T>>()
    /** A stack that stands over this one: the titles over the place sheet. What it opens moves this one's pages back. */
    var over: SwiftlyPageStack<*>? = null

    val top: SwiftlyStackPage<T> get() = pages.lastOrNull() ?: root
    /** Something of this stack is on screen or still on its way out. */
    val shows: Boolean get() = rooted || pages.isNotEmpty() || leaving.isNotEmpty()
    /** The place the tiles of [page] register under (`LocalSwiftlyZoomLevel`). */
    fun level(page: SwiftlyStackPage<T>) = "$name/${page.number}"
    internal fun key(page: SwiftlyStackPage<T>) = "$name/${page.number}/${page.target?.let(id).orEmpty()}"

    /** Opens [target]: out of the tile [from] when a tap on one opened it, else from the right. */
    open fun push(target: T, from: SwiftlyZoomSlot? = null, fromSidebar: Boolean = false) {
        // The tile it still flies home into: the same page turns round.
        if (from != null) leaving.lastOrNull { it.flight?.slot == from && it.target?.let(id) == id(target) }?.let { reopen(it); return }
        // The second tap of a double tap, while the page is still coming.
        if (pages.lastOrNull()?.let { it.target == target && it.moves } == true) return
        val flight = if (from != null && pick != null) SwiftlyZoomFlight(from, pick, scope, reduce) else null
        // A page that slides in starts out at the right, so its first frame never shows it in place.
        val page = SwiftlyStackPage(target, ++count, flight, fromSidebar, out = flight == null)
        page.rank = ++ranks
        pages += page
        if (flight != null) flight.open() else move(page, 0f, SwiftlyMotion.page())
    }

    /** [target] takes the place of the pages that stood here (a row of the sidebar). They go once it lies over them. */
    fun replace(target: T) {
        if (pages.singleOrNull()?.target == target) return
        push(target)
        top.alone = true
        if (!top.moves) dropUnder(top)
    }

    private fun dropUnder(page: SwiftlyStackPage<T>) {
        if (pages.lastOrNull() !== page) return
        page.alone = false
        keepTop()
    }

    /** Only the page in view stays; back from it leads to the place itself. */
    fun keepTop() { while (pages.size > 1) forget(pages.removeAt(0)) }

    /** Opens a title again that is flying home. */
    internal fun reopen(page: SwiftlyStackPage<T>) {
        if (!leaving.remove(page)) return
        page.rank = ++ranks
        pages += page
        page.flight?.open()
    }

    /** The top page goes back; after a gesture it goes on at the finger's [speed] (screen widths per second). */
    fun back(speed: Float? = null) {
        val page = pages.lastOrNull() ?: return
        pages.removeAt(pages.lastIndex)
        leave(page, speed)
    }

    /** The way back of one page: nothing happens once it is no longer the one in front. */
    fun back(from: SwiftlyStackPage<T>) { if (pages.lastOrNull() === from) back() }

    /** All pages go; the one in view leaves as with back (a second tap on the tab). */
    fun popToRoot() {
        if (pages.size <= 1) { back(); return }
        val page = pages.last()
        // Its tile stood on a page that goes with it, so it slides out instead of flying home.
        val between = pages.dropLast(1)
        pages.clear()
        between.forEach(::forget)
        leave(page, null, home = false)
    }

    /** Empties the stack at once, without a motion. */
    open fun clear() {
        val gone = pages + leaving
        pages.clear()
        leaving.clear()
        gone.forEach(::forget)
    }

    /** Puts [targets] on the stack at once, without a motion. */
    fun set(targets: List<T>) {
        clear()
        targets.forEach { pages += SwiftlyStackPage(it, ++count, null, fromSidebar = false, out = false).also { p -> p.rank = ++ranks } }
    }

    /** Starts over with [first] as the first page; it opens fresh, at its top. */
    fun begin(first: T) {
        clear()
        holder?.removeState(key(root))
        root = SwiftlyStackPage(first, ++count, null, fromSidebar = false, out = false)
        root.rank = ++ranks
    }

    private fun leave(page: SwiftlyStackPage<T>, speed: Float?, home: Boolean = true) {
        leaving += page
        if (home && page.flight != null) page.flight.close { drop(page) }
        else move(page, 1f, if (speed == null) SwiftlyMotion.back() else SwiftlyMotion.toss(SwiftlyMotion.TravelThreshold), speed ?: 0f, afterFrames = if (speed == null) 2 else 0) { drop(page) }
    }

    private fun drop(page: SwiftlyStackPage<T>) { leaving.remove(page); forget(page) }

    protected fun forget(page: SwiftlyStackPage<T>) {
        page.held.clear()
        page.motion?.cancel()
        page.flight?.end()
        holder?.removeState(key(page))
    }

    /**
     * Slides [page] from where it is. [afterFrames]: the page below is built first, then the motion starts; built in its first frame,
     * closing stalled right at the start.
     */
    private fun move(page: SwiftlyStackPage<T>, to: Float, spec: FiniteAnimationSpec<Float>, speed: Float = 0f, afterFrames: Int = 0, arrived: () -> Unit = {}) {
        page.motion?.cancel()
        page.motion = scope.launch {
            repeat(afterFrames) { withFrameNanos { } }
            // Reduce Motion: the page fades instead; the system's zero duration scale would cut it.
            if (reduce) withContext(FullDuration) { page.slide.animateTo(to, SwiftlyMotion.reducedFade()) }
            else page.slide.animateTo(to, spec, speed)
            if (to == 0f && page.alone) dropUnder(page)
            arrived()
        }
    }

    /** The back gesture: the page ([width] px wide) follows the finger, and its release carries on from there. */
    internal suspend fun follow(events: Flow<BackEventCompat>, width: Int) {
        val page = pages.lastOrNull()
        val flight = page?.flight
        var start: Offset? = null
        var from = 0f
        // The finger's velocity, so releasing flies on instead of starting over.
        var speed = 0f
        var recent = 0L
        try {
            events.collect { e ->
                if (page == null || page !in pages) return@collect
                val finger = Offset(e.touchX, e.touchY)
                val begin = start ?: finger.also {
                    start = it
                    if (flight != null) { if (!it.x.isNaN()) flight.dragBegin(it) }
                    else { page.motion?.cancel(); from = page.slide.value }
                }
                if (reduce) return@collect
                if (flight != null) { if (!finger.x.isNaN()) flight.dragTo(finger); return@collect }
                val share = pushedShare(begin.x, finger.x, e.swipeEdge == BackEventCompat.EDGE_RIGHT, width, e.progress)
                val value = from + (1f - from) * share
                val now = System.nanoTime()
                if (recent > 0 && now > recent) speed = (value - page.slide.value) / ((now - recent) / 1e9f)
                recent = now
                page.slide.snapTo(value)
            }
            // A little overshoot is fine, but a very fast fling shot far beyond.
            if (page != null && pages.lastOrNull() === page) back(if (start == null || reduce) null else speed.coerceIn(0f, 6f))
        } catch (e: CancellationException) {
            // Released before it was enough: the page glides back at its speed.
            if (page != null && start != null && page in pages) {
                if (flight != null) flight.letGo() else move(page, 0f, SwiftlyMotion.toss(SwiftlyMotion.TravelThreshold), speed.coerceIn(-6f, 0f))
            }
            throw e
        }
    }

    /** What is on screen, from the back to the front. */
    internal fun drawn(): List<SwiftlyStackPage<T>> {
        val all = listOf(root) + pages
        var first = all.lastIndex
        // The page below is drawn while the one over it moves. Under a title in front it stays: the title came out of a tile there.
        while (first > 0 && (all[first].moves || (first == all.lastIndex && all[first].flight != null))) first--
        return (all.subList(first, all.size) + leaving).filter { rooted || it !== root }.sortedBy { it.rank }
    }

    private inline fun eachOver(page: SwiftlyStackPage<T>, look: (SwiftlyStackPage<T>) -> Unit) {
        for (p in pages) if (p.rank > page.rank) look(p)
        for (p in leaving) if (p.rank > page.rank) look(p)
    }

    /** How far the pages that slide over [page] are out: 1 with none over it, 0 with one standing on it. */
    fun uncovered(page: SwiftlyStackPage<T>): Float {
        var least = 1f
        eachOver(page) { if (it.flight == null || it.slide.value > 0f) least = minOf(least, it.slide.value) }
        return least
    }

    /** How much of what stands on [page] and moves with it is still to be seen: 1 with nothing over it, 0 under a page. */
    fun seen(page: SwiftlyStackPage<T>): Float {
        var most = 0f
        eachOver(page) { most = maxOf(most, it.flight?.progress ?: 0f) }
        return minOf(uncovered(page), 1f - most)
    }

    /** How far a title has grown over [page]; its content steps back with it. */
    internal fun grownOver(page: SwiftlyStackPage<T>): Float {
        if (reduce) return 0f
        var most = over?.grownOverRoot() ?: 0f
        eachOver(page) { most = maxOf(most, it.flight?.progress ?: 0f) }
        return most
    }
}

private fun <T : Any> SwiftlyPageStack<T>.grownOverRoot(): Float = grownOver(root)

/**
 * How far the finger has pushed a page out, as a share of its [width]: one to one from where it touched down ([begin] to [x], px), from
 * the right edge leftwards. A back that no finger drives reports no place, only its [progress].
 */
fun pushedShare(begin: Float, x: Float, fromRight: Boolean, width: Int, progress: Float): Float =
    if (begin.isNaN() || x.isNaN() || width <= 0) progress.coerceIn(0f, 1f)
    else ((if (fromRight) begin - x else x - begin) / width).coerceIn(0f, 1f)

/** How far the page below moves along, and how dark it gets, while a page stands on it. */
private const val UnderShift = 0.25f
private const val UnderShade = 0.15f
/** How far the page under a zoomed title shrinks (iOS system zoom, measured on the recording: about 6 %). */
private const val ZoomRecede = 0.06f

/** How far a page's content has shrunk (0 = not at all): set around a page that lies under a zooming one, read where the content is drawn. */
val LocalPageRecede = compositionLocalOf<() -> Float> { { 0f } }

/** On a page's content container only, never on its header, glow or ground: the content steps back while a page grows over it. */
@Composable
fun Modifier.swiftlyRecedesForPage(): Modifier {
    val recede = LocalPageRecede.current
    return graphicsLayer { val s = 1f - recede(); scaleX = s; scaleY = s }
}

/**
 * Draws [state]: the top page and, during a motion, the ones below; they keep their identity when they swap places. [takesBack] = false
 * while something over the stack answers back first.
 */
@Composable
fun <T : Any> SwiftlyPageStackView(state: SwiftlyPageStack<T>, modifier: Modifier = Modifier, takesBack: Boolean = true, page: @Composable (SwiftlyStackPage<T>) -> Unit) {
    var width by remember { mutableIntStateOf(0) }
    PredictiveBackHandler(enabled = takesBack && state.pages.isNotEmpty()) { events -> state.follow(events, width) }
    val drawn by remember(state) { derivedStateOf { state.drawn() } }
    Box(modifier.fillMaxSize().onSizeChanged { width = it.width }) {
        for (p in drawn) key(state, p.number) { PageLayer(state, p) { page(p) } }
    }
}

@Composable
private fun <T : Any> PageLayer(state: SwiftlyPageStack<T>, page: SwiftlyStackPage<T>, content: @Composable () -> Unit) {
    val place = Modifier.fillMaxSize().graphicsLayer {
        if (state.reduce) alpha = 1f - page.slide.value
        else translationX = (page.slide.value - UnderShift * (1f - state.uncovered(page))) * size.width
    }
    // Under a zooming title only the content recedes with the flight, as under the system zoom (it settles at about 0.94 of its size and
    // grows back as the title flies home); ground, header, tab row and profile stay.
    val recede = remember(state, page) { { ZoomRecede * state.grownOver(page) } }
    val body: @Composable () -> Unit = {
        // The page below darkens while the one on top covers it.
        Box(Modifier.fillMaxSize().background(SwiftlyTokens.Colors.surfaceBase.color).drawWithContent {
            drawContent()
            val shade = if (state.reduce) 0f else UnderShade * (1f - state.uncovered(page))
            if (shade > 0f) drawRect(SwiftlyTokens.Colors.baseBlack.color, alpha = shade)
        }) {
            CompositionLocalProvider(LocalPageRecede provides recede, LocalSwiftlyZoomLevel provides state.level(page)) {
                state.holder?.SaveableStateProvider(state.key(page)) { content() }
            }
        }
    }
    val flight = page.flight
    if (flight != null) SwiftlyZoomDestination(flight, place, onPullDismiss = if (page === state.top) ({ state.back() }) else null,
                                               onReopen = { state.reopen(page) }, content = body)
    else Box(place) {
        body()
        // A page on its way out takes no tap any more.
        if (page in state.leaving) Box(Modifier.matchParentSize().pointerInput(Unit) { detectTapGestures { } })
    }
}
