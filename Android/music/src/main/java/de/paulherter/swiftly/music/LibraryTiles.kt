package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyPressMenuShape
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlySkeletonBar
import de.paulherter.swiftly.music.core.EntityKind
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.music.core.PinnedKind
import de.paulherter.swiftly.music.core.PinnedView
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** Lieblingssongs or Geladen, first in the library. */
@Composable
internal fun PinnedTile(shell: Shell, pinned: PinnedView, side: Dp) {
    val heart = pinned.kind == PinnedKind.FAVOURITES
    AlbumTile(pinned.title, pinned.line, shell.wide, side = side, into = MusicRoute.Favourites.takeIf { heart }, open = { shell.open(if (heart) MusicRoute.Favourites else MusicRoute.Downloaded) }) {
        if (heart) HeartCover(Modifier.fillMaxSize())
        else Box(Modifier.fillMaxSize().background(Theme.area), contentAlignment = Alignment.Center) { Symbol(Glyph.ArrowDown, side * GLYPH_SHARE, color = Theme.font) }
    }
}

/** The glyph of a tile without a cover. */
private const val GLYPH_SHARE = 0.3f

/** An album, a playlist or an artist in the phone's library. */
@Composable
internal fun LibraryTile(shell: Shell, row: EntityRow, side: Dp) {
    val artist = row.kind == EntityKind.ARTIST
    val menu = row.ref?.let { ref ->
        pressMenu(if (artist) SwiftlyPressMenuShape.Round else SwiftlyPressMenuShape.Tile) { shell.collectionActs(ref, row.downloaded.takeIf { !artist }, own = true) }
    }
    AlbumTile(row.title, row.line, false, menu = menu, round = artist, side = side, downloaded = row.downloaded, into = row.route, open = { shell.openOrPlay(row.route, row.trackCount, row.title) }) {
        Cover(row.images?.small, Modifier.fillMaxSize(), glyph = if (artist) Glyph.Person else Glyph.Waveform)
    }
}

/** Tiles that are on their way: the cover and its two lines, quiet. */
internal fun LazyGridScope.libraryShapes(side: Dp, round: Boolean) = items(SHAPES) {
    Column(Modifier.clearAndSetSemantics { contentDescription = translated("Lädt") }, Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) {
        SwiftlySkeleton(Modifier.size(side), if (round) side.value / 2 else SwiftlyCorner.tileSmall, Theme.area)
        SwiftlySkeletonBar(side.value * 0.7f, 12f, Theme.area)
        SwiftlySkeletonBar(side.value * 0.4f, 10f, Theme.area)
    }
}

private const val SHAPES = 6
