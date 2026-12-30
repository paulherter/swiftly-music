@file:OptIn(ExperimentalFoundationApi::class)

package de.paulherter.swiftly.music.tv

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.parts.SwiftlyTileCaption
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.Cover
import de.paulherter.swiftly.music.CoverArt
import de.paulherter.swiftly.music.HeartCover
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.asked
import de.paulherter.swiftly.music.core.RequestStatus
import de.paulherter.swiftly.music.small
import de.paulherter.swiftly.music.word
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** A tile's place in a row of tiles; the same album stands in several rows. */
internal data class TvMark(val row: String, val tile: String) {
    companion object { const val ALL = "row-all" }
}

/**
 * **The tile of the TV pages**: a square picture (round for an artist) with its name and one line under it. In focus the picture grows and gets
 * a light rim, and the words make room for it. [corner]: a mark at the picture's top left. [value]: said with the name.
 */
@Composable
internal fun TvTileFace(places: TvPlaces, key: Any, title: String, line: String?, action: () -> Unit, modifier: Modifier = Modifier, round: Boolean = false, width: Float = TvSpec.tile,
                        value: String? = null, corner: (@Composable () -> Unit)? = null, play: (() -> Unit)? = null, menu: ((Rect) -> Unit)? = null, picture: @Composable () -> Unit) {
    val source = remember { MutableInteractionSource() }
    // From the focus itself, as in [TvPress].
    var focused by remember { mutableStateOf(false) }
    val pressed by source.collectIsPressedAsState()
    val size by animateFloatAsState((if (focused) TvSpec.tileScale else 1f) * (if (pressed) TvSpec.pressedScale else 1f), motion(SwiftlyMotion.Role.Focus), SwiftlyMotion.ScaleThreshold, label = "tile")
    val light by animateFloatAsState(if (focused) 1f else 0f, motion(SwiftlyMotion.Role.Focus), label = "tile light")
    val shape = if (round) CircleShape else smoothRoundedShape(SwiftlyTvLook.tile.dp)
    Column(modifier.width(width.dp).onFocusChanged { focused = it.isFocused }.place(places, key).playKey(play).opensMenu(menu)
               .semantics(mergeDescendants = true) { contentDescription = listOfNotNull(title, line).filter { it.isNotEmpty() }.joinToString(); value?.let { stateDescription = it } }
               .clickable(source, indication = null, role = Role.Button, onClick = action)) {
        Box(Modifier.size(width.dp).graphicsLayer { scaleX = size; scaleY = size }.clip(shape).background(Theme.raised).drawWithContent {
            drawContent()
            if (light > 0f) drawOutline(shape.createOutline(this.size, layoutDirection, this), Brush.verticalGradient(listOf(White.copy(alpha = TvSpec.tileRimTop), White.copy(alpha = TvSpec.tileRimBottom))), light, Stroke(TvSpec.tileRim.toPx() * 2))
        }) {
            picture()
            if (corner != null) Box(Modifier.padding(TvSpec.markInset)) { corner() }
        }
        SwiftlyTileCaption(title, line, White.copy(alpha = TILE_TITLE + (1f - TILE_TITLE) * light), White.copy(alpha = TILE_LINE), Modifier.padding(top = TILE_WORDS).graphicsLayer { translationY = TvSpec.tileCaptionDrop.toPx() * light }.clearAndSetSemantics { },
                           fixedLines = true, factor = SwiftlyTokens.TV.factor, centered = round)
    }
}

private const val TILE_TITLE = 0.78f
private const val TILE_LINE = 0.66f
/** From the picture to its name. */
private val TILE_WORDS = 16.dp

/** What happens first when a tile is pressed: the search notes down what was searched for. */
internal val LocalTvChosen = compositionLocalOf<() -> Unit> { { } }

/** Anything as a tile; what the library lacks also says how its request stands. */
@Composable
internal fun TvTile(shell: Shell, places: TvPlaces, key: Any, entry: TvEntry, width: Float = TvSpec.tile) {
    val play = LocalTvPlay.current
    val chosen = LocalTvChosen.current
    val over = LocalTvOver.current
    val status = entry.outside?.let { shell.session.asked(it)?.status ?: RequestStatus.Idle }
    // A round picture has no corner for it.
    val corner: (@Composable () -> Unit)? = if (status == null || entry.isArtist) null else ({ TvRequestMark(status) })
    TvTileFace(places, key, entry.title, entry.line, { chosen(); play.press(shell, entry) }, round = entry.isArtist, width = width, value = status?.word, corner = corner,
               play = { if (entry.outside == null) play.play(entry.target) }, menu = over.beside(entry.collection?.let { { shell.tileRows(entry) } })) { TvPicture(entry) }
}

/** A song as a tile: the best hit of the search. A press plays it. */
@Composable
internal fun TvSongTile(places: TvPlaces, key: Any, song: TvSong, rows: () -> List<TvMenuRow>, play: () -> Unit) =
    TvTileFace(places, key, song.title, song.line, play, play = play, menu = LocalTvOver.current.beside(rows)) { CoverArt(song.images, emptyList(), Modifier.fillMaxSize()) }

/** The square picture of anything: a cover, four covers, the heart of Lieblingssongs. */
@Composable
internal fun TvPicture(entry: TvEntry, modifier: Modifier = Modifier.fillMaxSize(), large: Boolean = false) =
    if (entry.isFavourites) HeartCover(modifier)
    else if (entry.isArtist) Cover(entry.images?.small, modifier, glyphSize = 76.dp, glyph = Glyph.Person)
    else CoverArt(entry.images, entry.mosaic, modifier, large)

/** **A row of tiles.** [all]: its last tile opens the longer list behind it. [lead], [trail]: what stays free at its ends. [leftOut]: left of it stands the keyboard. */
@Composable
internal fun TvTiles(shell: Shell, places: TvPlaces, row: String, entries: List<TvEntry>, lead: Dp, trail: Dp, gap: Dp, modifier: Modifier = Modifier, leftOut: Boolean = false, tile: Float = TvSpec.tile, all: (() -> Unit)? = null) {
    val list = rememberLazyListState()
    // The first one that is not cut off at the left.
    val front = { (list.layoutInfo.visibleItemsInfo.firstOrNull { it.offset >= -1 }?.key as? String ?: entries.firstOrNull()?.id)?.let { TvMark(row, it) } }
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(lead, trail)) {
        LazyRow(modifier.tileRow(places, leftOut, front).fillMaxWidth(), list, PaddingValues(start = lead, end = trail), horizontalArrangement = Arrangement.spacedBy(gap)) {
            items(entries, key = { it.id }) { TvTile(shell, places, TvMark(row, it.id), it, tile) }
            if (all != null) item(TvMark.ALL) {
                TvTileFace(places, TvMark(row, TvMark.ALL), translated("Alle"), null, all, width = tile) { TvNoCover(Modifier.fillMaxSize(), tile.dp, Glyph.AngleRight) }
            }
        }
    }
}
