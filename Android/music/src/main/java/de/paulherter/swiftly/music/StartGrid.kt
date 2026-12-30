package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyPressMenuShape
import de.paulherter.swiftly.design.parts.SwiftlyRailTheme
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlySkeletonBar
import de.paulherter.swiftly.design.parts.swiftlyPressMenu
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.GridKind
import de.paulherter.swiftly.music.core.StartGridItem
import de.paulherter.swiftly.music.core.TileTarget
import de.paulherter.swiftly.shared.DesignTokens
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** A tile of "Weiterhören" (iOS `StartGridTile.height`); it grows with the text. */
private val TileHeight = 64.dp
private val TileCover = TileHeight - (SwiftlyTokens.Spacing.sm * 2).dp
private val HeartGlyph = 22.dp
private val CoverToTitle = 10.dp
/** Three rows on the phone. */
private const val MOST = 6
private val Gap = DesignTokens.Touch.MUSIC_START_GRID_GAP.dp

@Composable
private fun columns(): Int = if (largeText()) 1 else 2

/** **"Weiterhören"** (iOS `StartGrid`): what was heard last, the newest first as the core orders it. The tablet has [ListenAgain]. */
@Composable
internal fun StartGrid(shell: Shell, items: List<StartGridItem>) = Column(Modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing).padding(bottom = Gap)) {
    RailTitle(translated("Weiterhören"), null, Modifier.padding(bottom = SwiftlyTokens.Spacing.railTitle.dp))
    val columns = columns()
    CompositionLocalProvider(LocalZoomRow provides "again") { Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(Gap)) {
        for (row in items.take(MOST).chunked(columns)) Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), Arrangement.spacedBy(Gap)) {
            for (item in row) GridTile(shell, item, Modifier.weight(1f).fillMaxHeight())
            repeat(columns - row.size) { Box(Modifier.weight(1f)) }
        }
    } }
}

@Composable
private fun GridTile(shell: Shell, item: StartGridItem, modifier: Modifier) {
    val ref = (item.target as? TileTarget.Collection)?.collection
    val route = item.target.route
    val open = outOf(route) { shell.openOrPlay(route, item.trackCount, item.title) }
    val touch = if (ref != null) Modifier.swiftlyPressMenu(pressMenu(SwiftlyPressMenuShape.Small) { shell.collectionActs(ref) }, open) else Modifier.tap(action = open)
    Row(modifier.semantics { contentDescription = item.title }.then(touch).heightIn(min = TileHeight).clip(smoothRoundedShape(SwiftlyCorner.tileSmall.dp)).background(SwiftlyTokens.Colors.surfaceTranslucent.color),
        verticalAlignment = Alignment.CenterVertically) {
        val cover = Modifier.padding(start = SwiftlyTokens.Spacing.sm.dp).size(TileCover).opensInto(route, SwiftlyTokens.Radius.thumb).clip(smoothRoundedShape(SwiftlyTokens.Radius.thumb.dp))
        if (item.kind == GridKind.FAVOURITES) HeartCover(cover, glyph = HeartGlyph)
        else Cover(item.image?.small, cover, glyphSize = 20.dp, glyph = if (item.kind == GridKind.ARTIST) Glyph.Person else Glyph.Waveform)
        WordSafeTitle(item.title, Modifier.weight(1f).padding(horizontal = CoverToTitle), swiftlyText(SwiftlyTokens.TypeScale.labelGroup).copy(color = Theme.font))
    }
}

/** **A title that wraps only between words** (iOS `WordSafeTitle`): two lines, or one with an ellipsis where the longest word is wider than the line. */
@Composable
private fun WordSafeTitle(text: String, modifier: Modifier, style: TextStyle) {
    val measurer = rememberTextMeasurer()
    val longest = remember(text, style, measurer) { unbreakable(text).maxOfOrNull { measurer.measure(it, style, softWrap = false, maxLines = 1).size.width } ?: 0 }
    var width by remember { mutableIntStateOf(0) }
    // The tile speaks the title itself.
    BasicText(text, modifier.onSizeChanged { width = it.width }.clearAndSetSemantics { }, style, overflow = TextOverflow.Ellipsis, maxLines = if (width in 1..<longest) 1 else 2)
}

/** The two longest words that cannot break inside themselves; Chinese, Japanese and Korean wrap anywhere. */
internal fun unbreakable(text: String): List<String> =
    text.split(Regex("\\s+")).filter { word -> word.isNotEmpty() && word.none(::wrapsAnywhere) }.sortedByDescending { it.length }.take(2)

private fun wrapsAnywhere(char: Char): Boolean = when (char.code) {
    in 0x3040..0x30FF, in 0x3400..0x4DBF, in 0x4E00..0x9FFF, in 0xAC00..0xD7AF, in 0xF900..0xFAFF, in 0xFF00..0xFFEF -> true
    else -> false
}

/** The tiles before they came, in the same columns. */
@Composable
internal fun StartGridShapes() = Column(Modifier.padding(horizontal = Theme.edgeSpacing).padding(bottom = Gap)) {
    TitleShape(130f, Modifier.padding(bottom = SwiftlyTokens.Spacing.railTitle.dp))
    val columns = columns()
    Column(verticalArrangement = Arrangement.spacedBy(Gap)) {
        for (row in List(MOST) { it }.chunked(columns)) Row(horizontalArrangement = Arrangement.spacedBy(Gap)) {
            for (tile in row) SwiftlySkeleton(Modifier.weight(1f).height(TileHeight), SwiftlyCorner.tileSmall, Theme.groupsArea)
            repeat(columns - row.size) { Box(Modifier.weight(1f)) }
        }
    }
}

/** A heading before it came, in the heading's room. */
@Composable
internal fun TitleShape(width: Float, modifier: Modifier = Modifier) = Box(modifier.height(SwiftlyRailTheme.linkRowHeight.dp), contentAlignment = Alignment.CenterStart) {
    SwiftlySkeletonBar(width, 18f, Theme.groupsArea)
}
