@file:OptIn(ExperimentalFoundationApi::class, ExperimentalComposeUiApi::class)

package de.paulherter.swiftly.music.tv

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.Cover
import de.paulherter.swiftly.music.GenreLook
import de.paulherter.swiftly.music.GlowCover
import de.paulherter.swiftly.music.MoreNear
import de.paulherter.swiftly.music.MusicProof
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.PlayingWaves
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.color
import de.paulherter.swiftly.music.core.ArtistRef
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.music.core.ImageUrls
import de.paulherter.swiftly.music.core.ListEnd
import de.paulherter.swiftly.music.core.SongRow
import de.paulherter.swiftly.music.core.TrackRow
import de.paulherter.swiftly.music.glowCovers
import de.paulherter.swiftly.music.small
import de.paulherter.swiftly.music.spoken
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlin.math.abs
import kotlin.math.roundToInt

// What the pages with lists share (`MusicTVLists.swift`): the grid of tiles, song rows with their covers, the column of blocks, genres.

/** The glow of a list page in the tone of its first cover; without one it is Start's. The old one stays until the new one is known. */
@Composable
internal fun TvGlowOf(session: MusicSession, cover: GlowCover?) {
    var tone by remember { mutableStateOf<Color?>(null) }
    val wanted = cover ?: remember(session.rails) { glowCovers(session.rails).firstOrNull() }
    LaunchedEffect(wanted) { if (wanted != null) session.tint(wanted)?.let { tone = darkTone(it.mini.color, TvSpec.glowValue) } }
    TvSays(tone?.let { TvLook.Glow(it) })
}

/** The name of a list page and the quiet line under it, at the top left. */
@Composable
internal fun TvPageHead(title: String, facts: String?) = Box(Modifier.padding(start = TvSpec.edge).width(TvSpec.headWidth)) {
    BasicText(title, Modifier.offset(y = TvSpec.headTop).asHeading(), TvType.pageTitle, maxLines = 1, overflow = TextOverflow.Ellipsis)
    if (!facts.isNullOrEmpty()) BasicText(facts, Modifier.offset(y = TvSpec.headMetaTop), TvType.meta.copy(color = Theme.fontQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis)
}

// The end of a list

/** The button under a list whose next part did not come. */
internal data object TvMoreRetry

/** [last]: the last row or tile. The button goes while the list tries again, so the focus moves there first. */
@Composable
internal fun TvEnd(places: TvPlaces, end: ListEnd, last: Any?, retry: () -> Unit) = when (end) {
    is ListEnd.Loading -> Box(Modifier.fillMaxWidth().padding(SwiftlyTokens.TV.Spacing.lg.dp), contentAlignment = Alignment.Center) { SwiftlySpinner(color = Theme.fontQuiet, diameter = TvSpec.glyph.value) }
    is ListEnd.Failed -> Column(Modifier.fillMaxWidth().padding(vertical = SwiftlyTokens.TV.Spacing.xl.dp), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.md.dp), Alignment.CenterHorizontally) {
        BasicText(end.message, style = TvType.meta.copy(color = Theme.fontQuiet), maxLines = 2, overflow = TextOverflow.Ellipsis)
        TvButton(places, TvMoreRetry, end.retryLabel) { last?.let(places::ask); retry() }
    }
    else -> Unit
}

/**
 * A list as a group: up out of it leads to [up], or nowhere without a target there; right leads nowhere, and left neither unless something
 * stands beside it ([leftOut]). From the end of a short row the focus would jump into the bar.
 */
private fun Modifier.listGroup(places: TvPlaces, leftOut: Boolean, up: (() -> Any?)?): Modifier = focusProperties {
    onExit = {
        when (requestedFocusDirection) {
            FocusDirection.Up -> if (up != null) { val key = up(); if (key == null) cancelFocusChange() else runCatching { places.door(key).requestFocus() } }
            FocusDirection.Right -> cancelFocusChange()
            FocusDirection.Left -> if (!leftOut) cancelFocusChange()
        }
    }
}.focusGroup()

/** No second list end to fade: only the top is soft. */
private val NoFade = TvListFade(0.dp, 1.dp, 0)

// Tiles from edge to edge

/** **Six tiles in a row** ([columns] from [left]), the gaps the same everywhere, the rows at one pitch so nothing moves while more arrive. [up]: where the way up out of the grid leads. */
@Composable
internal fun TvGrid(shell: Shell, places: TvPlaces, row: String, entries: List<TvEntry>, end: ListEnd, top: Dp, up: () -> Any?, more: () -> Unit, columns: Int = TvSpec.gridColumns, left: Dp = TvSpec.edge, retry: () -> Unit) {
    val grid = rememberLazyGridState()
    val pitch = if (entries.all { it.isArtist }) TvSpec.artistPitch else TvSpec.gridPitch
    val trail = TvSpec.screenWidth - left - TvSpec.tile.dp * columns - TvSpec.gridGap * (columns - 1)
    val air = SwiftlyTokens.TV.Spacing.tileGap.dp
    LaunchedEffect(Unit) { MusicProof["MusicProofScroll"]?.toIntOrNull()?.let { grid.scrollToItem(it) } }
    MoreNear(grid, end, margin = MORE_FROM, more = more)
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(air, SwiftlyTokens.TV.Spacing.md.dp)) {
        LazyVerticalGrid(GridCells.Fixed(columns), Modifier.padding(top = top - air).fillMaxSize().listEdges(air, NoFade).listGroup(places, left > TvSpec.edge, up), grid,
                         PaddingValues(start = left, end = trail, top = air, bottom = SwiftlyTokens.TV.Spacing.headerTop.dp), horizontalArrangement = Arrangement.spacedBy(TvSpec.gridGap)) {
            items(entries, key = { it.id }) { entry -> Box(Modifier.height(pitch), contentAlignment = Alignment.TopCenter) { TvTile(shell, places, TvMark(row, entry.id), entry) } }
            item("end", { GridItemSpan(maxLineSpan) }) { TvEnd(places, end, entries.lastOrNull()?.let { TvMark(row, it.id) }, retry) }
        }
    }
}

/** The core hands out a hundred at a time; the next part is asked for five rows before the end. */
private const val MORE_FROM = 30

/** The shape of a grid while its first part loads; nothing to focus. */
@Composable
internal fun TvGridPlaceholder(top: Dp, round: Boolean = false) = TvLate {
    Column(Modifier.padding(start = TvSpec.edge, top = top), Arrangement.spacedBy((if (round) TvSpec.artistPitch else TvSpec.gridPitch) - TvSpec.tile.dp)) {
        repeat(2) {
            Row(horizontalArrangement = Arrangement.spacedBy(TvSpec.gridGap)) {
                repeat(TvSpec.gridColumns) { SwiftlySkeleton(Modifier.size(TvSpec.tile.dp), if (round) TvSpec.tile / 2 else SwiftlyTvLook.tile) }
            }
        }
    }
}

// Songs with a cover

/** One song of any list; [place] is its key among the places of the page, [track] its id. */
internal data class TvSong(val place: Any, val title: String, val line: String?, val album: String?, val time: String?, val images: ImageUrls?, val playing: Boolean, val favourite: Boolean,
                           val track: String = "", val albumId: String? = null, val artists: List<ArtistRef> = emptyList(), val artistId: String? = null) {
    constructor(row: SongRow) : this(TvSongAt(row.index), row.title, row.line, row.album, row.duration, row.images, row.playing, row.favourite, row.id, row.albumId, row.artists, row.artistId)
    constructor(row: TrackRow) : this(TvSongAt(row.index), row.title, row.extraArtists, null, row.duration, null, row.playing, row.favourite, row.id, null, row.artists, row.artistId)
    constructor(row: EntityRow) : this(TvSongOf(row.key, row.id), row.title, row.line, row.album, row.duration, row.images, row.playing, row.favourite, row.id, row.albumId, row.artists, row.artistId)
}

/** A song of a list by its number, and one of a mixed list by its id. */
internal data class TvSongAt(val index: UInt)
internal data class TvSongOf(val key: String, val id: String)

/** Room for the digits of the longest number. */
internal fun numberWidth(count: Int): Dp = if (count > 999) TvSpec.coverRowNumberWide else TvSpec.songNumber

/** The ends of a numbered row. */
private val ROW_INSET = 28.dp
/** The bars of the song that plays, in every row; drawn as wide as the Apple TV's of 30. */
internal val ROW_WAVES = TvSpec.glyph * 0.9f

/** One song as a row: its number (the bars while it plays), cover, title, artist, time. [wide]: the album stands in its second half. [acts]: its menu. */
@Composable
internal fun TvCoverRow(places: TvPlaces, song: TvSong, number: Int?, numberWidth: Dp = TvSpec.songNumber, wide: Boolean = false, acts: (() -> List<TvMenuRow>)? = null, play: () -> Unit) =
    TvRow(places, song.place, play, menu = LocalTvOver.current.beside(acts), label = spoken(song.title, song.line, song.favourite, null, song.time), value = if (song.playing) translated("Läuft gerade") else null) { ink, focused ->
        // The running song in the accent; on the white focus surface every row is dark.
        val tone = if (song.playing && !focused) Theme.accent else ink
        val gap = SwiftlyTokens.TV.Spacing.md.dp
        Row(Modifier.fillMaxWidth().height(TvSpec.coverRow).padding(start = if (number == null) TvSpec.coverRowInset else ROW_INSET, end = ROW_INSET), verticalAlignment = Alignment.CenterVertically) {
            if (number != null) Box(Modifier.width(numberWidth), contentAlignment = Alignment.CenterStart) {
                if (song.playing) PlayingWaves(ROW_WAVES, color = tone)
                else BasicText(number.toString(), Modifier.alpha(TvSpec.numberQuiet), TvType.rowNumber.digits().copy(color = ink), maxLines = 1, softWrap = false)
            }
            Cover(song.images?.small, Modifier.size(TvSpec.coverRowCover), SwiftlyTvLook.rowCover.dp, 28.dp)
            Column(Modifier.weight(1f).padding(start = gap)) {
                BasicText(song.title, style = TvType.coverRowTitle.copy(color = tone), maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (!song.line.isNullOrEmpty()) BasicText(song.line, Modifier.alpha(TvSpec.quiet), TvType.rowSecond.copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (wide) BasicText(song.album.orEmpty(), Modifier.weight(1f).padding(start = gap).alpha(TvSpec.quiet), TvType.meta.copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (number == null && song.playing) PlayingWaves(ROW_WAVES, Modifier.padding(start = gap), tone)
            if (song.time != null) BasicText(song.time, Modifier.padding(start = gap).alpha(TvSpec.numberQuiet), TvType.rowNumber.digits().copy(color = ink), maxLines = 1)
        }
    }

/**
 * **A list of songs with covers**, beside a sleeve or ([wide]) from edge to edge. Beside a sleeve a list that runs on fades out over its
 * last two rows; a page of its own runs over the edge of the screen like the grids, unless it [fades] too. [left], [width]: beside the keyboard. [acts]: the menu of a song.
 */
@Composable
internal fun TvSongList(places: TvPlaces, songs: List<TvSong>, end: ListEnd = ListEnd.Complete, wide: Boolean = false, up: (() -> Any?)? = null, more: () -> Unit = {}, retry: () -> Unit = {},
                        left: Dp = if (wide) TvSpec.edge else TvSpec.columnLeft, width: Dp = if (wide) TvSpec.contentWidth else TvSpec.columnWidth, album: Boolean = wide,
                        top: Dp = if (wide) TvSpec.songsTop else TvSpec.songTop, fades: Boolean = !wide, acts: ((TvSong) -> List<TvMenuRow>)? = null, play: (TvSong) -> Unit) {
    val pitch = if (wide) TvSpec.coverRowPitchWide else TvSpec.coverRowPitch
    val fade = TvListFade(top, pitch, if (fades) songs.size else 0)
    val foot = if (fade.runsOn) fade.bottom else SwiftlyTokens.TV.Spacing.xl.dp
    val digits = numberWidth(songs.size)
    val list = rememberLazyListState()
    LaunchedEffect(Unit) { MusicProof["MusicProofScroll"]?.toIntOrNull()?.let { list.scrollToItem(it) } }
    MoreNear(list, end, more = more)
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(TvSpec.listFadeTop, foot)) {
        LazyColumn(Modifier.padding(start = left, top = top - TvSpec.listFadeTop).width(width).fillMaxHeight()
                       .listEdges(TvSpec.listFadeTop, fade).listGroup(places, left > TvSpec.edge, up),
                   list, PaddingValues(top = TvSpec.listFadeTop, bottom = foot)) {
            itemsIndexed(songs, key = { _, song -> song.place.toString() }) { at, song ->
                Box(Modifier.height(pitch)) { TvCoverRow(places, song, if (wide) null else at + 1, digits, album, acts?.let { all -> { all(song) } }) { play(song) } }
            }
            item("end") { TvEnd(places, end, songs.lastOrNull()?.place, retry) }
        }
    }
}

/** Rows on their way; nothing to focus. */
@Composable
internal fun TvSongsPlaceholder(top: Dp, wide: Boolean = false) = TvLate {
    val width = if (wide) TvSpec.contentWidth else TvSpec.columnWidth
    Column(Modifier.padding(start = if (wide) TvSpec.edge else TvSpec.columnLeft, top = top).width(width), Arrangement.spacedBy((if (wide) TvSpec.coverRowPitchWide else TvSpec.coverRowPitch) - TvSpec.coverRow)) {
        repeat(6) {
            Row(Modifier.fillMaxWidth().height(TvSpec.coverRow).padding(horizontal = TvSpec.coverRowInset), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.md.dp), Alignment.CenterVertically) {
                SwiftlySkeleton(Modifier.size(TvSpec.coverRowCover), SwiftlyTvLook.rowCover)
                Column(verticalArrangement = Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.xs.dp)) {
                    TvBar(width * 0.3f, SwiftlyTokens.TV.Spacing.md.dp)
                    TvBar(width * 0.2f, SwiftlyTokens.TV.Spacing.sm.dp)
                }
            }
        }
    }
}

// A column of blocks

/** One block of a shelf: [height] to the next heading. */
internal class TvBlock(val height: Dp)

/**
 * Where the column rests for every block: its heading at the top, but never further than the last block needs to stand whole, so the row above
 * it stays in sight. Two blocks that fit the [window] but for a few points ([near]) share the beginning of the first. The block alone
 * decides: a step sideways never moves the column.
 */
internal fun shelfPlaces(heights: List<Float>, window: Float, near: Float): List<Float> {
    val starts = heights.runningFold(0f, Float::plus).dropLast(1)
    val end = maxOf(heights.sum() - window, 0f)
    val last = starts.firstOrNull { abs(it - end) <= near } ?: end
    return starts.map { minOf(it, last) }
}

/** What the content lacks below for the last of its [places]. */
internal fun shelfAir(heights: List<Float>, places: List<Float>, window: Float): Float = maxOf((places.lastOrNull() ?: 0f) + window - heights.sum(), 0f)

@Stable
internal class TvShelfState(val scroll: ScrollState) {
    var block by mutableIntStateOf(0)
    var rest by mutableStateOf(0f)
    /** The column has left its beginning. */
    val scrolled: Boolean get() = rest > 0f
}

@Composable
internal fun rememberShelf(): TvShelfState { val scroll = rememberScrollState(); return remember(scroll) { TvShelfState(scroll) } }

/** **A column of blocks, each with one place of rest** ([shelfPlaces]), never half way between two rows. [top]: where the first heading stands. */
@Composable
internal fun TvShelf(state: TvShelfState, blocks: List<TvBlock>, top: Dp, modifier: Modifier = Modifier, block: @Composable (Int) -> Unit) {
    val density = LocalDensity.current
    val window = TvSpec.screenHeight - top
    val heights = blocks.map { it.height.value }
    val rests = shelfPlaces(heights, window.value, SwiftlyTokens.TV.Spacing.sm)
    LaunchedEffect(state.block, rests) {
        state.rest = with(density) { (rests.getOrNull(state.block) ?: 0f).dp.toPx() }
        state.scroll.animateScrollTo(state.rest.roundToInt(), Motion.change())
    }
    CompositionLocalProvider(LocalBringIntoViewSpec provides Still) {
        Column(modifier.padding(top = top - TvSpec.listFadeTop).fillMaxHeight().listEdges(TvSpec.listFadeTop, NoFade).verticalScroll(state.scroll)) {
            Box(Modifier.height(TvSpec.listFadeTop))
            blocks.forEachIndexed { at, one -> Box(Modifier.fillMaxWidth().height(one.height).onFocusChanged { if (it.hasFocus) state.block = at }) { block(at) } }
            Box(Modifier.height(shelfAir(heights, rests, window.value).dp))
        }
    }
}

/** The heading over rows and tiles in a column. */
@Composable
internal fun TvBlockTitle(title: String, modifier: Modifier = Modifier) = BasicText(title, modifier.asHeading(), TvType.blockTitle, maxLines = 1, overflow = TextOverflow.Ellipsis)

/** One heading with its tiles beside a sleeve or ([leftOut]) the keyboard. [lead]: the room at the left a focused tile needs. */
@Composable
internal fun TvRail(shell: Shell, places: TvPlaces, row: String, title: String, entries: List<TvEntry>, lead: Dp = TvSpec.railGrowth, gap: Dp = TvSpec.railGap, leftOut: Boolean = false) = Box(Modifier.fillMaxSize()) {
    TvBlockTitle(title, Modifier.padding(start = lead))
    TvTiles(shell, places, row, entries, lead, TvSpec.edge, gap, Modifier.padding(top = TvSpec.railTitle), leftOut)
}

internal val TvRailBlock = TvBlock(TvSpec.railBlock)

// Genres

/** Three in a row, for the whole page. */
@Composable
internal fun TvGenres(shell: Shell, places: TvPlaces, row: String, genres: List<TvEntry>, end: ListEnd, top: Dp, up: () -> Any?, more: () -> Unit, retry: () -> Unit) {
    val grid = rememberLazyGridState()
    val air = SwiftlyTokens.TV.Spacing.tileGap.dp
    MoreNear(grid, end, margin = MORE_FROM, more = more)
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(air, TvSpec.genreGap)) {
        LazyVerticalGrid(GridCells.Fixed(TvSpec.genreColumns), Modifier.padding(top = top - air).fillMaxSize().listEdges(air, NoFade).listGroup(places, leftOut = false, up), grid,
                         PaddingValues(start = TvSpec.edge, end = TvSpec.edge, top = air, bottom = SwiftlyTokens.TV.Spacing.headerTop.dp),
                         verticalArrangement = Arrangement.spacedBy(TvSpec.genreGap), horizontalArrangement = Arrangement.spacedBy(TvSpec.genreGap)) {
            items(genres, key = { it.id }) { TvGenreTile(shell, places, TvMark(row, it.id), it) }
            item("end", { GridItemSpan(maxLineSpan) }) { TvEnd(places, end, genres.lastOrNull()?.let { TvMark(row, it.id) }, retry) }
        }
    }
}

/** A genre: its name on its own colour, a cover of it at the right (`GenreCard`), without one its sign. White under the focus. */
@Composable
internal fun TvGenreTile(shell: Shell, places: TvPlaces, key: Any, genre: TvEntry, modifier: Modifier = Modifier) {
    val play = LocalTvPlay.current
    TvPress(places, key, { play.press(shell, genre) }, modifier, label = genre.title, play = { play.play(genre.target) }) { focused ->
        Row(Modifier.fillMaxWidth().height(TvSpec.genreHeight).background(if (focused) FocusWhite else GenreLook.color(genre.title), smoothRoundedShape(SwiftlyTvLook.card.dp))
                .padding(start = TvSpec.genreInset, end = (TvSpec.genreHeight - TvSpec.genreGlyph) / 2), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp), Alignment.CenterVertically) {
            BasicText(genre.title, Modifier.weight(1f), TvType.genre.copy(color = tvInk(focused)), maxLines = 2, overflow = TextOverflow.Ellipsis,
                      autoSize = TextAutoSize.StepBased(minFontSize = TvType.genre.fontSize * 0.8f, maxFontSize = TvType.genre.fontSize))
            val cover = genre.picture?.small
            if (cover != null) Cover(cover, Modifier.size(TvSpec.genreGlyph), SwiftlyTvLook.genreCover.dp)
            else Box(Modifier.size(TvSpec.genreGlyph), contentAlignment = Alignment.Center) {
                // Speech has the plain microphone, in outline like the others (`GenreGround`).
                val sign = GenreLook.icon(genre.title)
                Symbol(sign, TvSpec.genreSign, color = tvInk(focused).copy(alpha = TvSpec.genreSignRest), filled = sign.filled && sign != Glyph.MicFilled)
            }
        }
    }
}
