package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyChip
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.parts.SwiftlyStatusPage
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.CollectionAction
import de.paulherter.swiftly.music.core.DownloadState
import de.paulherter.swiftly.music.core.DownloadedIntent
import de.paulherter.swiftly.music.core.DownloadedScreen
import de.paulherter.swiftly.music.core.DownloadedView
import de.paulherter.swiftly.music.core.EntityKind
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.motionReduced
import de.paulherter.swiftly.shared.translated

/** **Geladen** (iOS `DownloadedScreen`, on the tablet `WideDownloadedPage`): what lies on the device. */
@Composable
fun DownloadedPage(shell: Shell) {
    val model = keptModel { shell.session.downloaded() }
    if (shell.wide) DownloadedGrid(shell, model) else DownloadedList(shell, model)
}

private typealias Downloads = PageModel<DownloadedView, DownloadedIntent>

private fun Downloads.askRemove(shell: Shell, row: EntityRow) {
    shell.session.question = Question(translated("Download entfernen?"), null, translated("Entfernen")) { send(DownloadedIntent.Remove(row.key)) }
}

/** The phone's rows; pulled left one goes, after a question. */
@Composable
private fun DownloadedList(shell: Shell, model: Downloads) {
    val view = model.view
    val list = rememberLazyListState()
    SubPage(view.title, list.travel(), shell::back) { top ->
        when (val screen = view.screen) {
            is DownloadedScreen.Loading -> RowsSkeleton(Modifier.padding(top = top))
            is DownloadedScreen.Empty -> NothingDownloaded(screen)
            is DownloadedScreen.Loaded -> LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(top = top, bottom = shell.clearance)) {
                item("facts") {
                    Column(Modifier.padding(horizontal = Theme.edgeSpacing).padding(bottom = SwiftlyTokens.Spacing.md.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp)) {
                        BasicText(view.facts(), style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet, fontFeatureSettings = "tnum"))
                        SortChip(model, wide = false)
                    }
                }
                items(screen.rows, key = { it.key }) { row ->
                    val remove = Swipe(Glyph.Papierkorb, translated("Entfernen"), Theme.error) { model.askRemove(shell, row) }
                    SwipeRow(right = null, left = remove) { EntityListRow(shell, row) }
                }
            }
        }
    }
}

/** The tablet's tiles: what still loads first with its ring, the songs loaded one by one last. */
@Composable
private fun DownloadedGrid(shell: Shell, model: Downloads) {
    val view = model.view
    val grid = rememberLazyGridState()
    val screen = view.screen
    val rows = (screen as? DownloadedScreen.Loaded)?.rows?.let(::downloadedOrder).orEmpty()
    // The first covers' light, before there are any that of Start.
    val covers = if (rows.isEmpty()) glowCovers(shell.session.rails) else glowCovers(rows)
    val loaded = screen is DownloadedScreen.Loaded
    // A removed tile's gap closes in one move; a new order stands at once.
    val keys = rows.map { it.key }
    val before = remember { arrayOf(keys) }
    val moves = remember(keys) { (keys.size != before[0].size).also { before[0] = keys } } && !motionReduced()
    SubPage(view.title, grid.travel(), shell::back, wideBelow = {
        // The lines keep their height while they load, so the tiles stand still.
        if (screen !is DownloadedScreen.Empty) WideListHead(if (loaded) view.facts() else null) { if (loaded) SortChip(model, wide = true) }
    }) { top -> CoverGlow(shell.session, covers, grid.travel(GLOW_END)) {
        when (screen) {
            is DownloadedScreen.Loading -> GridSkeleton(shell, top)
            is DownloadedScreen.Empty -> Box(Modifier.padding(top = top)) { WideStatus(Glyph.TrayArrowDown, screen.title, top) }
            is DownloadedScreen.Loaded -> TileGrid(shell, grid, top) { side -> items(rows, key = { it.key }) { row ->
                Box(if (moves) Modifier.animateItem(Motion.change(), Motion.change(), Motion.change()) else Modifier) { DownloadedTile(shell, model, row, side) }
            } }
        }
    } }
}

@Composable
private fun NothingDownloaded(screen: DownloadedScreen.Empty) = SwiftlyStatusPage(SwiftlyStatusMode.Empty, symbol = slot(Glyph.TrayArrowDown), title = screen.title)

@Composable
private fun DownloadedView.facts(): String = songs + " · " + bytes(usedBytes)

@Composable
private fun SortChip(model: Downloads, wide: Boolean) {
    val view = model.view
    if (view.sortChoices.size < 2) return
    val pick = LocalPick.current
    val now = view.sortChoices.firstOrNull { it.selected }?.label.orEmpty()
    SwiftlyChip(now, {
        pick(Pick(translated("Sortieren"), view.sortChoices.map { choice -> PickEntry(choice.label, choice.selected) { model.send(DownloadedIntent.SetSort(choice.sort)) } }))
    }, Modifier.menuSpot().semantics { contentDescription = translated("Sortieren") + ": " + now }, icon = slot(Glyph.Sort, 16f), trailing = chipCaret(wide))
}

private val EntityRow.underway get() = download is DownloadState.Waiting || download is DownloadState.Loading
private val EntityRow.failed get() = download is DownloadState.Failed
private val EntityRow.isHeart get() = kind == EntityKind.PLAYLIST && id == FAVOURITES

/** The core's order, but what still loads (or failed to) in front and the single songs at the end. */
internal fun downloadedOrder(rows: List<EntityRow>): List<EntityRow> =
    rows.sortedBy { row -> if (row.key == LOOSE_SONGS) 2 else if (row.downloaded || row.download is DownloadState.Loaded) 1 else 0 }

/** The line under a tile; while it loads the core's "3 von 12 Songs". */
internal fun downloadedLine(row: EntityRow): String? = when (row.download) {
    is DownloadState.Waiting -> translated("Wartet")
    is DownloadState.Failed -> translated(if (row.kind == EntityKind.ALBUM) "Album nicht geladen" else "Playlist nicht geladen")
    else -> row.line
}

/** Playing, adding to a playlist, and the way out for this download, no more (iOS `WideDownloadedTile`); Lieblingssongs and the single songs go into no other playlist. */
internal fun downloadedActs(row: EntityRow, all: List<Act>, stop: () -> Unit, remove: () -> Unit): List<Act> =
    all.filter { it.symbol == "play.fill" || it.symbol == "plus" && !row.isHeart && row.key != LOOSE_SONGS } +
        if (row.underway) Act("stop.circle", translated("Download stoppen"), group = 1, run = stop) else Act("trash", translated("Download entfernen"), true, 1, remove)

/** The ring or the mark of a failed one, on its disc. */
private object StateDisc {
    val size = 34.dp
    val glyph = 20.dp
    const val dark = 0.8f
}

/** The sound glyph's share of an empty cover. */
private const val GLYPH_SHARE = 1f / 3

/** One tile of Geladen. A failed one is asked for again, everything else opens. */
@Composable
private fun DownloadedTile(shell: Shell, model: Downloads, row: EntityRow, side: Dp) {
    val ref = row.ref ?: return
    val haptics = LocalSwiftlyHaptics.current
    val menu = pressMenu { downloadedActs(row, shell.collectionActs(ref), stop = { model.send(DownloadedIntent.Remove(row.key)) }, remove = { model.askRemove(shell, row) }) }
    val state: (@Composable () -> Unit)? = if (row.downloaded || !(row.failed || row.underway)) null else ({
        Box(Modifier.size(StateDisc.size).background(Theme.reason.copy(alpha = StateDisc.dark), CircleShape), contentAlignment = Alignment.Center) {
            if (row.failed) Symbol(Glyph.CircleAlert, StateDisc.glyph, color = Theme.error) else DownloadRing(row.download, StateDisc.glyph)
        }
    })
    AlbumTile(row.title, downloadedLine(row), true, menu = menu, side = side, downloaded = row.downloaded, corner = state, said = if (row.failed) row.download.word else null, open = {
        if (row.failed && row.key != LOOSE_SONGS) { haptics.tap(SwiftlyHaptics.Weight.Light); shell.run(ref, CollectionAction.DOWNLOAD) }
        else if (row.isHeart) shell.open(MusicRoute.Favourites)
        else shell.openOrPlay(row.route, row.trackCount, row.title)
    }) {
        if (row.isHeart) HeartCover(Modifier.fillMaxSize())
        else Cover(row.images?.small, Modifier.fillMaxSize(), glyphSize = side * GLYPH_SHARE, glyph = coverGlyph(row, wide = true))
    }
}
