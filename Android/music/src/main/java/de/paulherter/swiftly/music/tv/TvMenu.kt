package de.paulherter.swiftly.music.tv

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyGlass
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.parts.swiftlyGlass
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.Act
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.glyph
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.motionReduced
import kotlin.math.roundToInt

// What stands over a page (`MusicTVPanel.swift`): a menu above its button, a panel or a question in the middle. All of them are one carrier
// in the root: the remote cannot leave it, back closes it and nothing else, and the focus goes back to what it came from.

internal sealed interface TvPlace {
    /** In the middle of the dimmed page. */
    data object Middle : TvPlace
    /** Beside "Mehr" under a cover. */
    data object Record : TvPlace
    /** Over the player's glass group, and over the song at its left. */
    data object Group : TvPlace
    data object Song : TvPlace
    /** Next to the tile or row it belongs to, in the root's pixels. */
    data class Beside(val thing: Rect) : TvPlace
}

/** [width]: null where the content has its own. [back]: one level inside it goes back, true if there was one. [closed]: it went away. */
internal class TvPanel(val place: TvPlace, val width: Dp?, val back: () -> Boolean = { false }, val closed: () -> Unit = {}, val content: @Composable (TvPlaces) -> Unit)

/** The one thing that is open over the pages, or nothing. */
@Stable
internal class TvOver {
    var open: TvPanel? by mutableStateOf(null)
        private set

    /** What opened it may still be held: the rest of that press is not for the panel. */
    fun show(panel: TvPanel) { KeysLock.afterLongPress(); open = panel }
    fun close() { val panel = open ?: return; open = null; panel.closed() }
    /** One level: inside the panel, else the panel itself. */
    fun back() { val panel = open ?: return; if (!panel.back()) close() }

    /** A chosen row closes the menu first and then acts, so what it opens finds the page free. */
    fun menu(place: TvPlace, title: String? = null, width: Dp = TvSpec.menuWidth, rows: @Composable () -> List<TvMenuRow>) =
        show(TvPanel(place, width) { places -> TvMenuList(places, title, rows()) { row -> if (!row.stays) close(); row.run() } })
}

internal val LocalTvOver = compositionLocalOf { TvOver() }

/** One line of a menu. [stays]: the menu does not close. [warns]: something is lost by it. [detail]: a second line. [enabled]: false for a line that only says something. */
internal class TvMenuRow(val title: String, val glyph: Glyph? = null, val value: String? = null, val detail: String? = null, val selected: Boolean = false, val warns: Boolean = false, val busy: Boolean = false, val stays: Boolean = false, val enabled: Boolean = true, val run: () -> Unit)

internal fun List<Act>.tvRows(): List<TvMenuRow> = map { TvMenuRow(it.title, glyph(it.symbol), warns = it.destructive, run = it.run) }

/** **What else can be done with a thing**: holding OK on it, or the remote's menu key, calls [open] with its place on the screen. */
@Composable
internal fun Modifier.opensMenu(open: ((Rect) -> Unit)?): Modifier {
    if (open == null) return this
    val at = remember { arrayOf(Rect.Zero) }
    return onGloballyPositioned { at[0] = it.boundsInRoot() }.heldKey(menuKey = true) { open(at[0]) }
}

/** The menu next to its thing; null without rows. */
internal fun TvOver.beside(rows: (() -> List<TvMenuRow>)?): ((Rect) -> Unit)? {
    if (rows == null) return null
    return { thing: Rect ->
        val list = rows()
        if (list.isNotEmpty()) menu(TvPlace.Beside(thing)) { list }
    }
}

/** Draws what is open. It comes at once, so the focus is in it, and fades away. */
@Composable
internal fun TvOverLayer(over: TvOver) {
    var last by remember { mutableStateOf<TvPanel?>(null) }
    over.open?.let { last = it }
    BackHandler(over.open != null) { over.back() }
    val share by animateFloatAsState(if (over.open != null) 1f else 0f, Motion.change(), label = "over")
    val panel = last ?: return
    if (over.open == null && share == 0f) return
    key(panel) {
        TvFront(over.open === panel) {
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = share }) {
                Box(Modifier.fillMaxSize().background(if (panel.place == TvPlace.Middle) SwiftlyTokens.Colors.surfaceOverlay.color else Color.Black.copy(alpha = SwiftlyTvLook.menuVeil)))
                Surface(panel)
            }
        }
    }
}

/** Flat: no shadow, no edge. It only grows into its size, from the corner next to its button. */
@Composable
private fun Surface(panel: TvPanel) {
    val still = motionReduced()
    val size = remember { Animatable(if (still) 1f else TvSpec.menuEnter) }
    LaunchedEffect(Unit) { size.animateTo(1f, Motion.change()) }
    val places = remember { TvPlaces() }
    val place = panel.place
    val shape = smoothRoundedShape(if (place == TvPlace.Middle) TvSpec.panelCorner else TvSpec.menuCorner)
    Box(Modifier.fillMaxSize().panelAt(place).graphicsLayer {
        scaleX = size.value; scaleY = size.value
        transformOrigin = when (place) {
            TvPlace.Middle -> TransformOrigin.Center
            TvPlace.Record, TvPlace.Song -> TransformOrigin(0f, 1f)
            TvPlace.Group -> TransformOrigin(1f, 1f)
            is TvPlace.Beside -> TransformOrigin(0f, 0f)
        }
    }.then(if (panel.width != null) Modifier.width(panel.width) else Modifier).clip(shape).background(Theme.reason.copy(alpha = MENU_GROUND)).swiftlyGlass(SwiftlyGlass.Level.Menue, shape)) { panel.content(places) }
}

/** A menu lies over sharp pictures and words, which no blur softens on the TV: a nearly closed ground under the glass, as `tvMenuGlass` in the Player. */
private const val MENU_GROUND = 0.9f

/** Puts the panel at its place, all of it on the screen. */
private fun Modifier.panelAt(place: TvPlace): Modifier = layout { measurable, constraints ->
    val panel = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
    val wide = constraints.maxWidth
    val high = constraints.maxHeight
    val edge = TvSpec.edge.roundToPx()
    val gap = TvSpec.buttonGap.roundToPx()
    val (x, y) = when (place) {
        TvPlace.Middle -> (wide - panel.width) / 2 to (high - panel.height) / 2
        TvPlace.Record -> TvSpec.menuRecordLeft.roundToPx() to TvSpec.menuRecordBottom.roundToPx() - panel.height
        TvPlace.Song -> edge to TvSpec.menuPlayerBottom.roundToPx() - panel.height
        TvPlace.Group -> wide - edge - panel.width to TvSpec.menuPlayerBottom.roundToPx() - panel.height
        is TvPlace.Beside -> besideX(place.thing.left.roundToInt(), place.thing.right.roundToInt(), panel.width, wide, edge, gap) to
            place.thing.top.roundToInt().coerceAtMost(high - gap * 2 - panel.height).coerceAtLeast(gap * 2)
    }
    layout(wide, high) { panel.place(x, y) }
}

/** Right of the thing, else left of it, else over its right end: a row can be as wide as the page. */
internal fun besideX(left: Int, right: Int, width: Int, screen: Int, edge: Int, gap: Int): Int = when {
    right + gap + width <= screen - edge / 2 -> right + gap
    left - gap - width >= edge / 2 -> left - gap - width
    else -> minOf(right, screen - edge) - width
}

/** The places of the rows. */
private data class MenuPlace(val at: Int)

/** The rows of a menu: glyph or check, words, value. The focus begins on the chosen row, else on the first. [note]: a quiet line under them. */
@Composable
internal fun TvMenuList(places: TvPlaces, title: String?, rows: List<TvMenuRow>, note: String? = null, choose: (TvMenuRow) -> Unit) = Column(Modifier.padding(TvSpec.menuPad)) {
    // A row that went away under the focus: the last one takes it.
    val last = (places.last as? MenuPlace)?.at
    val start = if (last != null && last >= rows.size) rows.lastIndex else rows.indexOfFirst { it.selected }
    TvHolds(places, MenuPlace(start.coerceAtLeast(0)))
    if (title != null) Box(Modifier.height(TvSpec.menuTitle).padding(horizontal = TvSpec.menuInset), contentAlignment = Alignment.CenterStart) {
        BasicText(title, Modifier.asHeading(), TvType.menuValue.copy(color = Theme.fontQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
    Column(Modifier.heightIn(max = TvSpec.menuMax).verticalScroll(rememberScrollState())) {
        rows.forEachIndexed { at, row -> if (!row.enabled) Line(row, White, false, Modifier.spokenOnly(row)) else TvRow(places, MenuPlace(at), { choose(row) }, on = row.selected.takeIf { rows.any { it.selected } }, corner = SwiftlyTvLook.menuRow.dp) { ink, focused -> Line(row, if (row.warns && !focused) Theme.warning else ink, focused) } }
    }
    if (note != null) BasicText(note, Modifier.padding(start = TvSpec.menuInset, end = TvSpec.menuInset, top = SwiftlyTokens.TV.Spacing.sm.dp, bottom = SwiftlyTokens.TV.Spacing.md.dp), TvType.menuValue.copy(color = Theme.fontQuiet))
}

/** A row that cannot be pressed is read in one piece, like the others: its words, that it is chosen, that it does nothing. */
private fun Modifier.spokenOnly(row: TvMenuRow) = semantics(mergeDescendants = true) { disabled(); if (row.selected) selected = true }

@Composable
private fun Line(row: TvMenuRow, ink: Color, focused: Boolean, modifier: Modifier = Modifier) =
    Row(modifier.fillMaxWidth().height(if (row.detail == null) TvSpec.menuRow else TvSpec.menuRowTwo).padding(horizontal = TvSpec.menuInset), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.md.dp), Alignment.CenterVertically) {
        val quiet = if (focused) ink else Theme.fontQuiet
        if (row.glyph != null) Slot(row.glyph, ink)
        Column(Modifier.weight(1f)) {
            BasicText(row.title, style = TvType.menuTitle.copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (row.detail != null) BasicText(row.detail, style = TvType.menuValue.copy(color = quiet), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (row.busy) SwiftlySpinner(color = ink, diameter = TvSpec.menuGlyph.value)
        else {
            if (row.value != null) BasicText(row.value, style = TvType.menuValue.digits().copy(color = quiet), maxLines = 1)
            if (row.selected) Slot(Glyph.Checkmark, ink)
        }
    }

@Composable
private fun Slot(glyph: Glyph, ink: Color) = Box(Modifier.size(TvSpec.menuGlyphSlot), contentAlignment = Alignment.Center) { Symbol(glyph, TvSpec.menuGlyph / GLYPH_BOX, color = ink) }

/** A symbol's drawing fills a box this much larger than its size. */
private const val GLYPH_BOX = 1.2f
