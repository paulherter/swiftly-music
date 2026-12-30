package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.parts.SwiftlyFlowLayout
import de.paulherter.swiftly.design.parts.SwiftlyPressMenuShape
import de.paulherter.swiftly.design.parts.swiftlyPressMenu
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.CollectionAction
import de.paulherter.swiftly.music.core.EntityKind
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.music.core.ResultsView
import de.paulherter.swiftly.music.core.SearchKind
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** The measures of the tablet's hits (iOS `WideHits`, `WideTopHit`, `WideRecentChip`). */
private object Hits {
    val gap = 40.dp
    const val songs = 4
    /** The narrowest list beside the best hit. */
    val songsLeast = 340.dp
    val width = 340.dp
    val height = 224.dp
    val picture = 110.dp
    const val name = 24f
    val play = 18.dp
    val chip = 40.dp
    val clock = 17.dp
    val cross = 13.dp
}

/** **What the search found, on the tablet** (iOS `WideHits`): the best hit as a card beside the songs, then a rail for each other kind. */
internal fun LazyListScope.wideHits(shell: Shell, hits: ResultsView, label: (SearchKind) -> String, alpha: Float, deeds: (EntityRow) -> SongDeeds, open: (EntityRow) -> Unit) {
    val top = hits.top
    if (top != null || hits.songs.isNotEmpty()) item("best") {
        BoxWithConstraints(Modifier.alpha(alpha).fillMaxWidth().padding(bottom = Theme.railsSpacing)) {
            val best: @Composable () -> Unit = {
                if (top != null) Column(Modifier.padding(start = Theme.edgeSpacing), Arrangement.spacedBy(SwiftlyTokens.Spacing.railTitle.dp)) { Heading(top.title); TopHit(shell, top.row, open) }
            }
            val songs: @Composable (List<EntityRow>, Modifier) -> Unit = { rows, modifier ->
                Column(modifier) {
                    Heading(label(SearchKind.SONGS), Modifier.padding(horizontal = Theme.edgeSpacing).padding(bottom = SwiftlyTokens.Spacing.railTitle.dp))
                    for (row in rows) SongLine(shell, row, deeds(row)) { open(row) }
                }
            }
            // The rows of the list bring one page margin themselves.
            if (top != null && hits.songs.isNotEmpty() && maxWidth - Theme.edgeSpacing * 2 >= Hits.width + Hits.gap + Hits.songsLeast)
                Row(horizontalArrangement = Arrangement.spacedBy(Hits.gap - Theme.edgeSpacing)) { best(); songs(hits.songs.take(Hits.songs), Modifier.weight(1f)) }
            else Column(verticalArrangement = Arrangement.spacedBy(Theme.railsSpacing)) { best(); if (hits.songs.isNotEmpty()) songs(hits.songs, Modifier) }
        }
    }
    fun rail(kind: SearchKind, rows: List<EntityRow>) {
        if (rows.isNotEmpty()) item("rail-$kind") {
            Box(Modifier.alpha(alpha).padding(bottom = Theme.railsSpacing)) {
                ContentRail(label(kind)) { items(rows, key = { it.key }) { row -> EntityTile(shell, row, tileSide(true)) { open(row) } } }
            }
        }
    }
    rail(SearchKind.ALBUMS, hits.albums)
    rail(SearchKind.ARTISTS, hits.artists)
    rail(SearchKind.PLAYLISTS, hits.playlists)
}

/** The best hit: a tap opens it, the round button plays it at once; an artist has nothing to start without the page. */
@Composable
private fun TopHit(shell: Shell, row: EntityRow, open: (EntityRow) -> Unit) {
    val artist = row.kind == EntityKind.ARTIST
    val ref = row.ref
    val play: (() -> Unit)? = if (row.kind == EntityKind.SONG) ({ open(row) }) else if (artist || ref == null) null else ({ shell.run(ref, CollectionAction.PLAY) })
    // The card says what it is; an artist's own line only counts the albums.
    val line = when (row.kind) {
        EntityKind.ARTIST -> translated("Künstler")
        EntityKind.ALBUM -> listOfNotNull(translated("Album"), row.line).joinToString(" · ")
        else -> row.line.orEmpty()
    }
    val touch = if (ref == null) Modifier.tap { open(row) }
        else Modifier.swiftlyPressMenu(pressMenu(SwiftlyPressMenuShape.Small) { shell.collectionActs(ref, row.downloaded.takeIf { !artist }, favourite = row.favourite, artistId = row.artistId) }, { open(row) })
    Box(Modifier.widthIn(max = Hits.width).fillMaxWidth().height(Hits.height)) {
        Column(touch.fillMaxWidth().fillMaxHeight().clip(smoothRoundedShape(SwiftlyTokens.Radius.tileWide.dp)).background(Theme.area).padding(SwiftlyTokens.Spacing.page.dp)) {
            Cover(row.images?.small, Modifier.size(Hits.picture).clip(if (artist) CircleShape else smoothRoundedShape(SwiftlyTokens.Radius.thumb.dp)), glyph = if (artist) Glyph.Person else Glyph.Waveform)
            Spacer(Modifier.weight(1f))
            // Both lines end before the button.
            Column(Modifier.padding(end = if (play == null) 0.dp else (SwiftlyTokens.Size.controlHeight + SwiftlyTokens.Spacing.md).dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.xs.dp)) {
                BasicText(row.title, style = fixed(Hits.name, TypeWeight.Bold).copy(color = Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (line.isNotEmpty()) BasicText(line, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault, fixed = true).copy(color = Theme.fontQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (play != null) Box(Modifier.align(Alignment.BottomEnd).padding(SwiftlyTokens.Spacing.page.dp).size(SwiftlyTokens.Size.controlHeight.dp).semantics { contentDescription = translated("Abspielen") }
            .tap(action = play).background(SwiftlyTokens.Colors.baseWhite.color, CircleShape), contentAlignment = Alignment.Center) {
            Symbol(Glyph.Play, Hits.play, color = Theme.reason)
        }
    }
}

/** The words searched before, as chips; the cross forgets one. */
@Composable
internal fun WideRecents(terms: List<String>, again: (String) -> Unit, forget: (String) -> Unit) =
    SwiftlyFlowLayout(Modifier.padding(horizontal = Theme.edgeSpacing).padding(bottom = SwiftlyTokens.Spacing.md.dp)) {
        for (term in terms) Row(Modifier.height(Hits.chip).clip(CircleShape).background(Theme.area), verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1f, fill = false).tap { again(term) }.fillMaxHeight().padding(start = SwiftlyTokens.Spacing.md.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), Alignment.CenterVertically) {
                Symbol(Glyph.History, Hits.clock, color = Theme.fontQuiet)
                BasicText(term, style = swiftlyText(SwiftlyTokens.TypeScale.bodyDefault, fixed = true).copy(color = Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Box(Modifier.width(Hits.chip).fillMaxHeight().semantics { contentDescription = term + ", " + translated("Entfernen") }.tap { forget(term) }, contentAlignment = Alignment.Center) {
                Symbol(Glyph.Cross, Hits.cross, color = Theme.fontVeryQuiet)
            }
        }
    }
