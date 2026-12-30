package de.paulherter.swiftly.music

import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.PointerInputModifierNode
import androidx.compose.ui.node.requireDensity
import androidx.compose.ui.node.requireLayoutCoordinates
import androidx.compose.ui.platform.InspectorInfo
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.animateAlphaAsState
import de.paulherter.swiftly.design.parts.LocalSwiftlyMenuLit
import de.paulherter.swiftly.design.parts.LocalSwiftlyMenuMaxHeight
import de.paulherter.swiftly.design.parts.LocalSwiftlyMenuSymbols
import de.paulherter.swiftly.design.parts.SwiftlyMenuAction
import de.paulherter.swiftly.design.parts.SwiftlyMenuBox
import de.paulherter.swiftly.design.parts.SwiftlyMenuLevelSpec
import de.paulherter.swiftly.design.parts.SwiftlyMenuLevelView
import de.paulherter.swiftly.design.parts.SwiftlyMenuMetric
import de.paulherter.swiftly.design.parts.SwiftlyMenuMotion
import de.paulherter.swiftly.design.parts.SwiftlyMenuNavigator
import de.paulherter.swiftly.design.parts.SwiftlyMenuRowSpec
import de.paulherter.swiftly.design.parts.SwiftlyMenuSizing
import de.paulherter.swiftly.shared.motionReduced
import de.paulherter.swiftly.shared.translated

// The tablet's menus stand at their button (iOS `WideMenu.swift`); the phone's come from below.

/** One level of a wide menu, read afresh whenever something it shows changes. */
class WideMenuLevel(
    val rows: List<SwiftlyMenuRowSpec>, val title: String? = null,
    /** Rows in the accent: what is on or chosen. */
    val lit: Set<String> = emptySet(),
    /** Glyphs of the rows that lead to a level. */
    val symbols: Map<String, String> = emptyMap(),
    /** What stands under the rows and never scrolls. */
    val foot: (@Composable () -> Unit)? = null,
    /** A row was chosen. It closes the menu itself ([WideMenuState.leave]) or opens the next level. */
    val choose: (String) -> Unit,
)

/** Which edge of the button the menu keeps to. */
enum class WideMenuEdge { Leading, Middle, Trailing }

/** The menu that stands at a button now; one for the whole app. */
@Stable
class WideMenuState {
    class Request(val anchor: Rect, val edge: WideMenuEdge, val width: Float, val closed: () -> Unit, /** "" is the first level. */ val level: @Composable (String) -> WideMenuLevel)

    /** Kept while the menu goes, so its rows do not vanish on the way. */
    var request by mutableStateOf<Request?>(null)
        private set
    var opened by mutableStateOf(false)
        private set
    val navigator = SwiftlyMenuNavigator()

    fun open(anchor: Rect, edge: WideMenuEdge = WideMenuEdge.Trailing, width: Float = SwiftlyMenuMetric.width, closed: () -> Unit = {}, level: @Composable (String) -> WideMenuLevel) {
        if (opened) request?.closed?.invoke()
        navigator.reset()
        request = Request(anchor, edge, width, closed, level)
        opened = true
    }

    fun close() {
        if (!opened) return
        opened = false
        request?.closed?.invoke()
    }

    /** Closes, then does what the row says. */
    fun leave(run: () -> Unit) { close(); run() }

    internal fun gone(done: Request) { if (!opened && request === done) request = null }
}

/** Draws the menu over everything: under the button, over it where there is no room below. A tap beside it or the way back closes it. */
@Composable
fun WideMenuHost(state: WideMenuState) {
    val request = state.request ?: return
    key(request) { Stage(state, request) }
}

@Composable
private fun Stage(state: WideMenuState, request: WideMenuState.Request) {
    val reduce = motionReduced()
    // The menu appears one frame after it is there, so opening animates as closing does.
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(state.opened) { shown = state.opened }
    val progress by animateAlphaAsState(if (shown) 1f else 0f, if (shown) SwiftlyMenuMotion.open() else SwiftlyMenuMotion.close(), reduce, "wideMenu")
    val away = !state.opened && !shown && progress < 0.01f
    LaunchedEffect(away) { if (away) state.gone(request) }
    BackHandler(state.opened) { if (state.navigator.current != null) state.navigator.pop() else state.close() }
    var origin by remember { mutableStateOf(Offset.Zero) }
    val density = LocalDensity.current
    val closeWord = translated("Schließen")
    Box(if (!state.opened) Modifier else Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { state.close() } }
        .semantics { contentDescription = closeWord; role = Role.Button; onClick { state.close(); true } })
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().onGloballyPositioned { origin = it.positionInWindow() }) {
        val wide = maxWidth.value
        val high = maxHeight.value
        // The window changed: the button has moved.
        val first = remember { wide to high }
        LaunchedEffect(wide, high) { if (first != wide to high) state.close() }
        val at = with(density) { Rect((request.anchor.left - origin.x).toDp().value, (request.anchor.top - origin.y).toDp().value,
                                      (request.anchor.right - origin.x).toDp().value, (request.anchor.bottom - origin.y).toDp().value) }
        val margin = SwiftlyMenuMetric.margin
        val gap = SwiftlyMenuMetric.gap
        val width = SwiftlyMenuSizing.boxWidth(wide, request.width)
        val wanted = when (request.edge) {
            WideMenuEdge.Leading -> at.left
            WideMenuEdge.Middle -> at.center.x - width / 2
            WideMenuEdge.Trailing -> at.right - width
        }
        val x = wanted.coerceIn(margin, maxOf(margin, wide - margin - width))
        val below = high - margin - at.bottom - gap
        val above = at.top - gap - margin
        val up = above > below && request.level("").height > below
        val most = maxOf(if (up) above else below, SwiftlyMenuMetric.row * 3 + 2 * SwiftlyMenuMetric.boxPad)
        val from = TransformOrigin(((at.center.x - x) / width).coerceIn(0f, 1f), if (up) 1f else 0f)
        Box(if (up) Modifier.offset(x.dp).height((at.top - gap).coerceAtLeast(0f).dp) else Modifier.offset(x.dp, (at.bottom + gap).dp), contentAlignment = Alignment.BottomStart) {
            SwiftlyMenuBox(state.navigator, width, most, Modifier.graphicsLayer {
                alpha = progress.coerceIn(0f, 1f)
                if (!reduce) {
                    val small = SwiftlyTokens.Motion.menu.scale ?: 1f
                    transformOrigin = from
                    scaleX = small + (1f - small) * progress
                    scaleY = scaleX
                    translationY = (if (up) 1 else -1) * SwiftlyMenuMetric.enterOffset.dp.toPx() * (1f - progress)
                }
            }, root = { Level(state, request, "") }, pushed = { Level(state, request, it) })
        }
    }
}

/** What a level needs, from its rows; only to choose between down and up. */
private val WideMenuLevel.height: Float
    get() = rows.sumOf { (if (it is SwiftlyMenuRowSpec.Divider) SwiftlyTokens.Spacing.lg else SwiftlyMenuMetric.row).toDouble() }.toFloat() +
        (if (foot == null) 0f else 2 * SwiftlyMenuMetric.row) + 2 * SwiftlyMenuMetric.boxPad

@Composable
private fun Level(state: WideMenuState, request: WideMenuState.Request, id: String) {
    val level = request.level(id)
    val most = LocalSwiftlyMenuMaxHeight.current
    val density = LocalDensity.current
    var foot by remember { mutableFloatStateOf(0f) }
    Column(Modifier.fillMaxWidth()) {
        CompositionLocalProvider(
            LocalSwiftlyMenuLit provides level.lit, LocalSwiftlyMenuSymbols provides level.symbols,
            LocalSwiftlyMenuMaxHeight provides maxOf(most - foot, SwiftlyMenuMetric.row),
        ) {
            // What is going takes no more taps.
            SwiftlyMenuLevelView(SwiftlyMenuLevelSpec(id, level.title, rows = (if (level.title == null) emptyList() else listOf(SwiftlyMenuRowSpec.Divider)) + level.rows), { action ->
                if (state.opened) when (action) {
                    SwiftlyMenuAction.Back -> state.navigator.pop()
                    is SwiftlyMenuAction.Select -> level.choose(action.id)
                    else -> {}
                }
            })
        }
        level.foot?.let { under -> Box(Modifier.fillMaxWidth().onSizeChanged { foot = with(density) { it.height.toDp().value } }) { under() } }
    }
}

// MARK: Where the finger went down

/**
 * The button a menu opens at: what was touched last. Without a touch (a screen reader, a keyboard) there is none, and the entries come
 * from below as on the phone.
 */
object MenuSpot {
    private const val FRESH_MS = 1000L
    private var place = Rect.Zero
    private var since = 0L
    /** The floating surface the button lies on: its menu stands clear of all of it. */
    private var surface: Rect? = null

    internal fun mark(at: Rect, how: MenuPlace) {
        when (how) {
            // The root hears every touch first.
            MenuPlace.Finger -> { surface = null; place = at }
            MenuPlace.Surface -> { surface = at; return }
            MenuPlace.Button -> place = surface?.takeIf { it.overlaps(at) }?.let { Rect(at.left, it.top, at.right, it.bottom) } ?: at
        }
        since = SystemClock.uptimeMillis()
    }
    fun take(): Rect? = place.takeIf { SystemClock.uptimeMillis() - since < FRESH_MS }.also { since = 0L }
}

/** What a menu stands at: this button, the finger (for what has no place of its own), or clear of the surface the buttons lie on. */
enum class MenuPlace { Button, Finger, Surface }

/** A menu opened from here stands at this [place]. */
fun Modifier.menuSpot(place: MenuPlace = MenuPlace.Button): Modifier = this then SpotElement(place)

private data class SpotElement(val place: MenuPlace) : ModifierNodeElement<SpotNode>() {
    override fun create() = SpotNode(place)
    override fun update(node: SpotNode) { node.place = place }
    override fun InspectorInfo.inspectableProperties() { name = "menuSpot" }
}

private class SpotNode(var place: MenuPlace) : Modifier.Node(), PointerInputModifierNode {
    override fun onPointerEvent(pointerEvent: PointerEvent, pass: PointerEventPass, bounds: IntSize) {
        // The outer one hears it first, so the button itself has the last word.
        if (pass != PointerEventPass.Initial || pointerEvent.type != PointerEventType.Press) return
        val here = requireLayoutCoordinates()
        val touch = pointerEvent.changes.firstOrNull()?.position ?: return
        MenuSpot.mark(if (place == MenuPlace.Finger) Rect(here.localToWindow(touch), with(requireDensity()) { (SwiftlyTokens.Size.controlHeight / 2).dp.toPx() }) else here.boundsInWindow(), place)
    }

    override fun onCancelPointerInput() {}
}
