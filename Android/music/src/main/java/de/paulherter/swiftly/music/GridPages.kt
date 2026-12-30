package de.paulherter.swiftly.music

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyChip
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlySkeletonBar
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.CollectionKind
import de.paulherter.swiftly.music.core.GenreHead
import de.paulherter.swiftly.music.core.GenreIntent
import de.paulherter.swiftly.music.core.GenreScreen
import de.paulherter.swiftly.music.core.RailKind
import de.paulherter.swiftly.music.core.RailListIntent
import de.paulherter.swiftly.music.core.RailListScreen
import de.paulherter.swiftly.music.core.TileTarget
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme

// The pages that are a grid of tiles: a genre, and everything of one row of Start.

private val GridGap = SwiftlyTokens.Spacing.md.dp
private val LineGap = 15.dp
/** From a genre's button to its albums. */
private val HeadToTiles = 22.dp
/** Two in a row on a phone; on a wide window as many as fit at this width. */
private val WideTile = 172.dp
/** A genre is a wide low tile on the tablet. */
private val WideGenre = 230.dp

/** **A genre** (iOS `GenreScreen`): the mix of it and its albums. */
@Composable
fun GenrePage(shell: Shell, name: String) {
    val model = keptModel { shell.session.genre(name) }
    val view = model.view
    val grid = rememberLazyGridState()
    val head = when (val screen = view.screen) { is GenreScreen.Loaded -> screen.head; is GenreScreen.Empty -> screen.head; else -> null }
    val play = { model.send(GenreIntent.PLAY_MIX) }
    val outage = rememberOutage(view.outage, shell.wide)
    OutageInSight(grid, outage?.text)
    FollowServer(shell.session, view.outage, head != null, view.screen is GenreScreen.Error) { model.send(GenreIntent.RETRY) }
    Box(Modifier.fillMaxSize()) {
        // On the tablet the facts and the mix belong to the title.
        SubPage(name, grid.travel(), shell::back, wideBelow = { WideGenreHead(head, play) }) { top -> CoverGlow(
            shell.session, listOfNotNull(glowCover(head?.tintKey, head?.image)), grid.travel(GLOW_END), GenreLook.color(name).takeIf { head != null && head.tintKey == null },
        ) {
            when (val screen = view.screen) {
                is GenreScreen.Loading -> TileGrid(shell, rememberLazyGridState(), top) { side ->
                    if (!shell.wide) whole("head") { GenreTopShape() }
                    gridShapes(side)
                }
                is GenreScreen.Error -> ServerStatus(shell, screen.message, screen.retryLabel, inline = false) { model.send(GenreIntent.RETRY) }
                is GenreScreen.Empty -> Column(Modifier.padding(top = top)) {
                    if (!shell.wide) GenreTop(screen.head, play)
                    InlineStatus(SwiftlyStatusMode.Empty, screen.title, symbol = MusicGlyph.Library.takeIf { shell.wide })
                }
                is GenreScreen.Loaded -> {
                    MoreNear(grid, screen.end) { model.send(GenreIntent.LOAD_MORE) }
                    TileGrid(shell, grid, top) { side ->
                        // The grid has its own margins and gaps.
                        val room = if (shell.wide) Modifier.closerBelow(SwiftlyTokens.Spacing.lg.dp).padding(bottom = SwiftlyTokens.Spacing.xl.dp) else Modifier
                        outage?.let { whole("outage") { OutageHint(shell.session, it, room) { model.send(GenreIntent.RETRY) } } }
                        if (!shell.wide) whole("head") { GenreTop(screen.head, play) }
                        items(screen.albums, key = { it.rowKey }) { AlbumCardTile(shell, it, side) }
                        whole("end") { EndLine(screen.end) { model.send(GenreIntent.RETRY_MORE) } }
                    }
                }
            }
        } }
        NoticeToast(view.notice) { model.send(GenreIntent.DISMISS_NOTICE) }
    }
}

@Composable
private fun GenreTop(head: GenreHead, play: () -> Unit) = Column(Modifier.padding(bottom = HeadToTiles - LineGap), verticalArrangement = Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp)) {
    if (head.facts.isNotEmpty()) BasicText(head.facts, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet))
    SwiftlyChip(head.mixLabel, play, icon = slot(Glyph.Play, 14f))
}

/** The facts and the mix before they came. */
@Composable
private fun GenreTopShape() = Column(Modifier.padding(bottom = HeadToTiles - LineGap), verticalArrangement = Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp)) {
    SwiftlySkeletonBar(120f, 12f, Theme.area)
    SwiftlySkeleton(Modifier.size(120.dp, SwiftlyTokens.Size.chipHeight.dp), SwiftlyTokens.Size.chipHeight / 2, Theme.area)
}

/** Its lines keep their height while they load, so the tiles stand still. */
@Composable
private fun WideGenreHead(head: GenreHead?, play: () -> Unit) = WideListHead(head?.facts) { if (head != null) SwiftlyChip(head.mixLabel, play, icon = slot(Glyph.Play, 14f)) }

/** Under the tablet's title: how much there is, and a chip. */
@Composable
internal fun WideListHead(facts: String?, chip: @Composable () -> Unit) = Column(Modifier.fillMaxWidth()) {
    Box(Modifier.heightIn(min = SwiftlyTokens.Spacing.xl.dp)) {
        if (facts != null) BasicText(facts, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet, fontFeatureSettings = "tnum"), maxLines = 1)
    }
    Box(Modifier.heightIn(min = ToolRow - SwiftlyTokens.Spacing.sm.dp)) { chip() }
}

/** The chips to the content on the tablet, the frame's own gap included. */
private val ToolRow = 52.dp

/** A grid before its tiles came: its own shape, quiet. */
@Composable
fun GridSkeleton(shell: Shell, top: Dp, round: Boolean = false) = TileGrid(shell, rememberLazyGridState(), top) { side -> gridShapes(side, round) }

/** The same for the genres. */
@Composable
private fun GenreSkeleton(shell: Shell, top: Dp) = TileGrid(shell, rememberLazyGridState(), top, WideGenre, Theme.tileSpacing, GridGap) {
    items(PHONE_SHAPES) { SwiftlySkeleton(Modifier.fillMaxWidth().height(GenreHeight), SwiftlyCorner.card, Theme.groupsArea) }
}

fun LazyGridScope.gridShapes(side: Dp, round: Boolean = false) = items(if (Theme.windowWide.value) SHAPES else PHONE_SHAPES) {
    SwiftlySkeleton(Modifier.fillMaxWidth().aspectRatio(1f), if (round) side.value / 2 else SwiftlyCorner.tileSmall)
}

private const val SHAPES = 12
private const val PHONE_SHAPES = 8

/** **"Alle ›"** (iOS `RailAllScreen`): everything of one row of Start, or all albums of an artist. */
@Composable
fun RailAllPage(shell: Shell, route: MusicRoute) {
    val model = keptModel { if (route is MusicRoute.ArtistAlbums) shell.session.artistAlbums(route.id) else shell.session.railList((route as MusicRoute.Rail).kind) }
    val view = model.view
    val grid = rememberLazyGridState()
    FollowServer(shell.session, null, view.screen is RailListScreen.Loaded, view.screen is RailListScreen.Offline || view.screen is RailListScreen.Failed) { model.send(RailListIntent.RETRY) }
    val genres = (route as? MusicRoute.Rail)?.kind == RailKind.Genres
    val covers = (view.screen as? RailListScreen.Loaded)?.tiles.orEmpty().take(8).mapNotNull { glowCover(it.tintKey, it.images) }.takeIf { shell.wide }.orEmpty()
    SubPage(view.title, grid.travel(), shell::back) { top -> CoverGlow(shell.session, covers, grid.travel(GLOW_END)) {
        when (val screen = view.screen) {
            is RailListScreen.Loading -> if (genres) GenreSkeleton(shell, top) else GridSkeleton(shell, top)
            is RailListScreen.Empty -> Box(Modifier.padding(top = top)) { InlineStatus(SwiftlyStatusMode.Empty, screen.title, symbol = MusicGlyph.Library) }
            is RailListScreen.Offline -> Box(Modifier.padding(top = top)) {
                InlineStatus(SwiftlyStatusMode.Offline, offlineTitle(shell.session.online, screen.title), symbol = offlineGlyph(shell.session.online, shell.wide), action = screen.retryLabel) { model.send(RailListIntent.RETRY) }
            }
            is RailListScreen.Failed -> ServerStatus(shell, screen.message, screen.retryLabel, inline = false) { model.send(RailListIntent.RETRY) }
            is RailListScreen.Loaded -> {
                MoreNear(grid, screen.end) { model.send(RailListIntent.LOAD_MORE) }
                TileGrid(shell, grid, top, if (genres) WideGenre else WideTile, if (genres) Theme.tileSpacing else SwiftlyTokens.Spacing.lg.dp, if (genres) GridGap else LineGap) { side ->
                    items(screen.tiles, key = { it.rowKey }) { tile ->
                        val target = tile.target
                        if (target is TileTarget.Genre) GenreCard(tile.title, tile.images) { shell.open(target.route) }
                        else AlbumTile(tile.title, tile.line, shell.wide, tile.badge?.text, shell.tileMenu(tile), round = (target as? TileTarget.Collection)?.collection?.kind == CollectionKind.ARTIST, side = side, downloaded = tile.downloaded, into = target.route,
                                       open = { shell.openOrPlay(target.route, tile.trackCount, tile.title) }) { TilePicture(tile) }
                    }
                    whole("end") { EndLine(screen.end) { model.send(RailListIntent.RETRY_MORE) } }
                }
            }
        }
    } }
}

@Composable
fun LazyGridState.travel(far: Float = de.paulherter.swiftly.music.far): () -> Float {
    val density = LocalDensity.current.density
    return { layoutInfo.visibleItemsInfo.firstOrNull()?.takeIf { it.index == 0 }?.let { (-it.offset.y / density).coerceIn(0f, far) } ?: if (firstVisibleItemIndex > 0) far else 0f }
}

/** Tiles over the whole width; [tiles] gets the side of one. [least] and [rows]: the narrowest tile and the gap between two rows on the tablet; [lines]: that gap on the phone. */
@Composable
fun TileGrid(shell: Shell, grid: LazyGridState, top: Dp, least: Dp = WideTile, rows: Dp = SwiftlyTokens.Spacing.lg.dp, lines: Dp = LineGap, tiles: LazyGridScope.(side: Dp) -> Unit) = BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
    val room = maxWidth - Theme.edgeSpacing * 2
    val gap = if (shell.wide) Theme.tileSpacing else GridGap
    val columns = if (shell.wide) ((room + gap) / (least + gap)).toInt().coerceAtLeast(2) else 2
    val side = (room - gap * (columns - 1)) / columns
    LazyVerticalGrid(GridCells.Fixed(columns), Modifier.fillMaxWidth(), grid, PaddingValues(start = Theme.edgeSpacing, end = Theme.edgeSpacing, top = top, bottom = shell.clearance),
                     verticalArrangement = Arrangement.spacedBy(if (shell.wide) rows else lines), horizontalArrangement = Arrangement.spacedBy(gap)) { tiles(side) }
}

fun LazyGridScope.whole(key: String, content: @Composable () -> Unit) = item(key, { GridItemSpan(maxLineSpan) }) { content() }
