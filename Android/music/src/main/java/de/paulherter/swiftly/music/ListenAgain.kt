package de.paulherter.swiftly.music

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyPressMenuShape
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlySkeletonBar
import de.paulherter.swiftly.design.parts.swiftlyPressMenu
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.GridKind
import de.paulherter.swiftly.music.core.ImageUrls
import de.paulherter.swiftly.music.core.RailKind
import de.paulherter.swiftly.music.core.RailsPart
import de.paulherter.swiftly.music.core.TileTarget
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

// "Weiterhören" on the tablet (iOS `WideListenAgain`): bare rows of cover and words, no boxes.

/** One title of it. */
internal data class Again(val target: TileTarget, val title: String, val line: String?, val images: ImageUrls?, val trackCount: UInt?, val person: Boolean = false)

/** Always nine: what was heard last, then what is heard often and what came last into the library. */
internal fun listenAgain(rails: RailsPart): List<Again> {
    val all = rails.grid.map { Again(it.target, it.title, it.line, it.image, it.trackCount, it.kind == GridKind.ARTIST) }.toMutableList()
    val more = rails.rails.filter { it.kind is RailKind.Frequent } + rails.rails.filter { it.kind is RailKind.Added }
    for (tile in more.flatMap { it.tiles }) if (all.size < NINE && all.none { it.target.route == tile.target.route }) all += Again(tile.target, tile.title, tile.line, tile.images, tile.trackCount)
    return all.take(NINE)
}

/** Two columns where three would cut the names; then eight fill the rows. */
internal fun againColumns(room: Dp): Int = if (room < Least * 3 + Between * 2) 2 else 3

private const val NINE = 9
private val Least = 236.dp
private val Between = SwiftlyTokens.Spacing.sm.dp
private val Lines = SwiftlyTokens.Spacing.xs.dp
private val RowHeight = 72.dp
private val RowCover = 56.dp
private val HeartGlyph = 22.dp
private val WordLines = 2.dp

@Composable
internal fun ListenAgain(shell: Shell, rails: RailsPart) = BoxWithConstraints(Modifier.fillMaxWidth()) {
    val items = remember(rails) { listenAgain(rails) }
    val columns = againColumns(maxWidth - Theme.edgeSpacing * 2)
    Column {
        RailTitle(translated("Weiterhören"), null, Modifier.padding(horizontal = Theme.edgeSpacing).padding(bottom = SwiftlyTokens.Spacing.railTitle.dp))
        AgainRows(if (columns == 3) items else items.take(8), columns) { item, modifier -> AgainRow(shell, item, modifier) }
    }
}

/** The covers begin on the heading's line, the pressed row [Between] before it. */
@Composable
private fun <T> AgainRows(items: List<T>, columns: Int, cell: @Composable (T, Modifier) -> Unit) = Column(Modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing - Between), Arrangement.spacedBy(Lines)) {
    for (row in items.chunked(columns)) Row(horizontalArrangement = Arrangement.spacedBy(Between)) {
        for (item in row) cell(item, Modifier.weight(1f))
        repeat(columns - row.size) { Box(Modifier.weight(1f)) }
    }
}

@Composable
private fun AgainRow(shell: Shell, item: Again, modifier: Modifier) {
    val route = item.target.route
    val playing = route is MusicRoute.Album && route.id == shell.session.shown.albumId
    val open = { shell.openOrPlay(route, item.trackCount, item.title) }
    val ref = (item.target as? TileTarget.Collection)?.collection
    val touch = if (ref != null) Modifier.swiftlyPressMenu(pressMenu(SwiftlyPressMenuShape.Small) { shell.collectionActs(ref) }, open) else Modifier.tap(action = open)
    Row(modifier.semantics(mergeDescendants = true) { contentDescription = listOfNotNull(item.title, item.line).joinToString(); if (playing) stateDescription = translated("Läuft gerade") }.then(touch)
        .heightIn(min = RowHeight).clip(smoothRoundedShape(SwiftlyTokens.Radius.tile.dp)).padding(Between), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
        val cover = Modifier.size(RowCover).clip(smoothRoundedShape(SwiftlyTokens.Radius.thumb.dp))
        if (item.target is TileTarget.Favourites) HeartCover(cover, glyph = HeartGlyph)
        else Cover(item.images?.small, cover, glyphSize = 20.dp, glyph = if (item.person) Glyph.Person else Glyph.Waveform)
        Column(Modifier.weight(1f).clearAndSetSemantics { }, Arrangement.spacedBy(WordLines)) {
            BasicText(item.title, style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = if (playing) Theme.accent else Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
            item.line?.let { BasicText(it, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
        if (playing) PlayingWaves(16.dp, Modifier.padding(end = Between))
    }
}

/** The rows before they came. */
@Composable
internal fun ListenAgainShapes() = BoxWithConstraints(Modifier.fillMaxWidth()) {
    val columns = againColumns(maxWidth - Theme.edgeSpacing * 2)
    Column {
        TitleShape(150f, Modifier.padding(horizontal = Theme.edgeSpacing).padding(bottom = SwiftlyTokens.Spacing.railTitle.dp))
        AgainRows(List(if (columns == 3) NINE else 8) { it }, columns) { _, modifier ->
            Row(modifier.height(RowHeight).padding(Between), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
                SwiftlySkeleton(Modifier.size(RowCover), SwiftlyCorner.tileSmall, Theme.groupsArea)
                SwiftlySkeletonBar(110f, 14f, Theme.groupsArea)
            }
        }
    }
}
