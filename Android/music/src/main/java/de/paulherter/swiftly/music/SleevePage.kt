package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.LocalSwiftlyGlassVeil
import de.paulherter.swiftly.design.parts.LocalSwiftlyHaze
import de.paulherter.swiftly.design.parts.SwiftlyGlassVeil
import de.paulherter.swiftly.design.parts.SwiftlyHeaderCompact
import de.paulherter.swiftly.design.parts.SwiftlyHeaderCompactLabel
import de.paulherter.swiftly.design.parts.SwiftlyHeaderGlass
import de.paulherter.swiftly.shared.Theme
import dev.chrisbanes.haze.hazeSource
import dev.chrisbanes.haze.rememberHazeState

// The phone's frame of a page with a sleeve on top (iOS `SeriesPageFrame`, `DetailHeader`), and the line of artists in it.

/** Where the big title under the cover ends, in the window. */
internal class TitleFoot { var bottom by mutableFloatStateOf(Float.MAX_VALUE) }
internal val LocalTitleFoot = compositionLocalOf<TitleFoot?> { null }

/** The page's own title tells the bar where it is. */
@Composable
internal fun Modifier.titleFoot(): Modifier {
    val foot = LocalTitleFoot.current ?: return this
    return onGloballyPositioned { foot.bottom = it.positionInRoot().y + it.size.height }
}

/** The way over which the small title and the veil come. */
private const val COMES = 40f

/**
 * **A page with a sleeve on the phone**: the way back stays over it; once the big title has gone under the bar, the dark veil and the small
 * [title] come in. The tablet's page has its own head and gets the content alone.
 */
@Composable
fun SleevePage(shell: Shell, title: String, list: LazyListState, trailing: @Composable () -> Unit = {}, content: @Composable BoxScope.() -> Unit) {
    if (shell.wide) return Box(Modifier.fillMaxSize()) { content(); PageCorner(shell, trailing) }
    val haze = rememberHazeState()
    val density = LocalDensity.current
    val foot = remember { TitleFoot() }
    val bar = SwiftlyTokens.Size.controlHeight.dp
    var barFoot by remember { mutableFloatStateOf(0f) }
    val strength by remember(list, density) {
        derivedStateOf { if (list.firstVisibleItemIndex > 0) 1f else ((barFoot - foot.bottom) / with(density) { COMES.dp.toPx() }).coerceIn(0f, 1f) }
    }
    Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().hazeSource(haze).background(Theme.reason)) { CompositionLocalProvider(LocalTitleFoot provides foot) { content() } }
        CompositionLocalProvider(LocalSwiftlyHaze provides haze) {
            Box(Modifier.fillMaxWidth().onGloballyPositioned { barFoot = it.positionInRoot().y + it.size.height }) {
                if (strength > 0f) SwiftlyHeaderGlass(strength, Modifier.matchParentSize())
                // The button stands under the veil: its glass takes the veil's tone.
                val veil = remember { SwiftlyGlassVeil(strength = { strength }) }
                Row(Modifier.fillMaxWidth().padding(top = statusBar(), bottom = SwiftlyTokens.Spacing.xs.dp).padding(horizontal = Theme.backInset), Arrangement.SpaceBetween) {
                    CompositionLocalProvider(LocalSwiftlyGlassVeil provides veil) {
                        BackButton { shell.back() }
                        trailing()
                    }
                }
                Box(Modifier.fillMaxWidth().padding(top = statusBar()).height(bar).padding(horizontal = Theme.backInset + bar + SwiftlyTokens.Spacing.sm.dp).alpha(strength).clearAndSetSemantics { },
                    contentAlignment = Alignment.Center) { SwiftlyHeaderCompactLabel(SwiftlyHeaderCompact(title), enabled = false) }
            }
        }
    }
}

/** A name in the line of artists that opens something of its own. */
class SleeveName(val name: String, val open: () -> Unit)

/** A piece of that line; [name] is its place among the names, null for the words between. */
internal data class SleevePart(val text: String, val name: Int?)

/** "A, B und C" cut into its names and the words between; null when a name does not stand in the line. */
internal fun sleeveParts(line: String, names: List<String>): List<SleevePart>? {
    // Spaces keep their width at the end of a text of its own.
    fun solid(words: String) = words.replace(' ', '\u00A0')
    var rest = line
    val out = mutableListOf<SleevePart>()
    names.forEachIndexed { at, name ->
        val place = if (name.isEmpty()) -1 else rest.indexOf(name)
        if (place < 0) return null
        if (place > 0) out += SleevePart(solid(rest.take(place)), null)
        out += SleevePart(name, at)
        rest = rest.drop(place + name.length)
    }
    if (rest.isNotEmpty()) out += SleevePart(solid(rest), null)
    return out
}

/** The artists' line (iOS `SleeveNames`). While it fits in one line every name is a button of its own; else a tap on the line offers them all. */
@Composable
internal fun SleeveNames(line: String, names: List<SleeveName>, onLine: (() -> Unit)?, style: TextStyle, modifier: Modifier = Modifier, centred: Boolean = true) = BoxWithConstraints(modifier, if (centred) Alignment.Center else Alignment.CenterStart) {
    val parts = remember(line, names) { if (names.size > 1) sleeveParts(line, names.map { it.name }) else null }
    val measurer = rememberTextMeasurer()
    val room = constraints.maxWidth
    val fits = remember(parts, style, room, measurer) { parts != null && parts.sumOf { measurer.measure(it.text, style, softWrap = false, maxLines = 1).size.width + 1 } <= room }
    if (parts != null && fits) Row {
        for (part in parts) {
            val name = part.name
            BasicText(part.text, if (name != null) Modifier.tap(action = names[name].open) else Modifier.clearAndSetSemantics { }, style, maxLines = 1, softWrap = false)
        }
    } else BasicText(line, if (onLine != null) Modifier.tap(action = onLine) else Modifier, style.copy(textAlign = if (centred) TextAlign.Center else TextAlign.Start), maxLines = 1, overflow = TextOverflow.Ellipsis)
}
