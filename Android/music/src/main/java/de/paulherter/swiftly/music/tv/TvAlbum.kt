@file:OptIn(ExperimentalFoundationApi::class)

package de.paulherter.swiftly.music.tv

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.music.FollowServer
import de.paulherter.swiftly.music.MusicProof
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.PlayingWaves
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.artistActs
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.core.AddSubject
import de.paulherter.swiftly.music.core.AlbumHead
import de.paulherter.swiftly.music.core.AlbumIntent
import de.paulherter.swiftly.music.core.AlbumScreen
import de.paulherter.swiftly.music.core.Heart
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.music.core.TrackRow
import de.paulherter.swiftly.music.full
import de.paulherter.swiftly.music.kept
import de.paulherter.swiftly.music.spoken
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

private enum class AlbumPlace { Play, Shuffle, Heart, More }
private data class SongPlace(val index: UInt)

/**
 * **An album: a record in the hand** (`MusicTVAlbum`). The sleeve large at the left with its name and buttons under it, all songs beside it;
 * only they scroll. "Mehr von" comes after the last song.
 */
@Composable
internal fun TvAlbum(shell: Shell, id: String) {
    val session = shell.session
    val model = kept("model") { session.album(id) }
    val places = kept("places") { TvPlaces() }
    val art = kept("art") { TvArt() }
    LaunchedEffect(model) { model.keepCurrent() }
    LaunchedEffect(model, session.now.trackId) { model.send(AlbumIntent.SetPlaying(session.now.trackId)) }
    val view = model.view
    val screen = view.screen
    val head = (screen as? AlbumScreen.Loaded)?.head ?: (screen as? AlbumScreen.Empty)?.head
    val rows = (screen as? AlbumScreen.Loaded)?.rows.orEmpty()
    val failed = screen as? AlbumScreen.Error
    FollowServer(session, view.outage, head != null, failed != null, LocalTvFront.current) { model.send(AlbumIntent.Retry) }
    val cover = head?.cover?.full
    LaunchedEffect(head != null, cover) { if (head != null) art.load(session.covers, cover) }
    TvSays(art.look)
    val play = LocalTvPlay.current
    LaunchedEffect(view.notice) { view.notice?.let { play.problem = it; model.send(AlbumIntent.DismissNotice) } }

    // Play was pressed before the songs were there: it starts as soon as they are.
    var waits by remember { mutableStateOf(false) }
    LaunchedEffect(head != null) { if (head != null && waits) { waits = false; if (rows.isNotEmpty()) model.send(AlbumIntent.PlayAll) } }
    TvHolds(places, if (failed != null) TvRetry else AlbumPlace.Play, again = failed != null)

    val over = LocalTvOver.current
    val more = {
        if (head != null) over.menu(TvPlace.Record) {
            listOf(TvMenuRow(translated("Als Nächstes"), Glyph.SkipOutline) { model.send(AlbumIntent.PlayNext) },
                   TvMenuRow(translated("Ans Ende der Warteschlange"), Glyph.Queue) { model.send(AlbumIntent.AddToQueue) },
                   TvMenuRow(translated("Zu Playlist hinzufügen"), Glyph.Plus) { session.edit.send(PlaylistEditIntent.OpenAdd(AddSubject.Album(id))) }) + shell.artistActs(head.artists, head.artistId).tvRows()
        }
    }
    if (failed != null) TvStatus(places, Glyph.WlanDisruption, translated("Album nicht geladen"), failed.message, failed.retryLabel) { model.send(AlbumIntent.Retry) }
    else {
        TvRecord(places, art, head?.title, head?.artistLine, view.outage ?: head?.facts, menu = more, above = { session.corner }, play = {
            TvButton(places, AlbumPlace.Play, view.playLabel, Modifier.fillMaxWidth(), loading = waits, glyph = Glyph.Play, ground = true) { if (head == null) waits = true else if (rows.isNotEmpty()) model.send(AlbumIntent.PlayAll) }
        }) {
            TvWordButton(places, AlbumPlace.Shuffle, Glyph.Shuffle, translated("Zufall")) { if (rows.isNotEmpty()) model.send(AlbumIntent.Shuffle) }
            // The core knows the heart only from the server.
            if (head?.favouriteKnown == true) TvWordButton(places, AlbumPlace.Heart, Glyph.Plus, translated("Merken (Musik)"), head.favourite, Glyph.Checkmark) { model.send(AlbumIntent.ToggleFavourite(Heart.Album)) }
            TvWordButton(places, AlbumPlace.More, Glyph.More, translated("Mehr"), action = more)
        }
        if (head != null) Songs(shell, places, head, rows, acts = { row ->
            val at = row.index
            shell.songRows(TvSong(row), TvDeeds({ model.send(AlbumIntent.SongPlayNext(at)) }, { model.send(AlbumIntent.SongAddToQueue(at)) }, { model.send(AlbumIntent.SongMix(at)) }, if (head.favouriteKnown) ({ model.send(AlbumIntent.ToggleFavourite(Heart.Track(at))) }) else null), MusicRoute.Album(id))
        }) { model.send(AlbumIntent.PlayFrom(it.index)) } else TvAlbumSongsPlaceholder()
    }
    TvCorner(shell, places)
}

/** Whether a disc begins at [at], and what stands over it. */
internal fun discHeading(rows: List<TrackRow>, at: Int): String? {
    val row = rows[at]
    if (row.disc == null || row.disc == rows.getOrNull(at - 1)?.disc) return null
    return row.discTitle ?: translated("CD %s", row.disc.toString())
}

/** What the headings add to the height of a list that begins with one: the first stands over the place of the first row. */
internal fun discRoom(count: Int): Float = if (count == 0) 0f else count * (TvSpec.discHeight + TvSpec.discGap).value - (TvSpec.discGap + TvSpec.listFadeTop).value

/**
 * **The soft end of a list that runs on under the screen.** Shorter lists have none. The last two whole rows run out in it, and a focused
 * row comes to rest above it.
 */
internal class TvListFade(top: Dp, val row: Dp, count: Int, extra: Float = 0f) {
    private val room = TvSpec.screenHeight - top
    val runsOn = count * row.value + extra > room.value
    val bottom: Dp = room - row * ((room / row).toInt() - 2)
}

/** The mask of a list: [top] fades in, [fade] fades out as drawn for the middle of the last two rows. */
internal fun Modifier.listEdges(top: Dp, fade: TvListFade): Modifier = graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
    drawContent()
    val head = top.toPx()
    if (head > 0) drawRect(Brush.verticalGradient(listOf(Color.Transparent, Color.Black), 0f, head), size = Size(size.width, head), blendMode = BlendMode.DstIn)
    if (fade.runsOn) {
        val foot = fade.bottom.toPx()
        val step = fade.row / fade.bottom
        drawRect(Brush.verticalGradient(0f to Color.Black, 0.5f * step to Color.Black.copy(alpha = 0.5f), 1.5f * step to Color.Black.copy(alpha = 0.16f), 2f * step to Color.Transparent, startY = size.height - foot, endY = size.height),
                 Offset(0f, size.height - foot), Size(size.width, foot), blendMode = BlendMode.DstIn)
    }
}

@Composable
private fun Songs(shell: Shell, places: TvPlaces, head: AlbumHead, rows: List<TrackRow>, acts: (TrackRow) -> List<TvMenuRow>, play: (TrackRow) -> Unit) {
    val over = LocalTvOver.current
    val headings = remember(rows) { rows.indices.map { discHeading(rows, it) } }
    val fade = TvListFade(TvSpec.songTop, TvSpec.songPitch, rows.size, discRoom(headings.count { it != null }))
    // The tiles below the songs rest with twice the air, as the focus on Apple TV leaves them.
    val end = if (fade.runsOn) fade.bottom else SwiftlyTokens.TV.Spacing.xl.dp * (if (head.moreBy?.albums.isNullOrEmpty()) 1 else 2)
    val list = rememberLazyListState()
    LaunchedEffect(Unit) { MusicProof["MusicProofScroll"]?.toIntOrNull()?.let { list.scrollToItem(it) } }
    // Back on the first song its heading comes back too.
    val first = headings.firstOrNull() != null && places.at == SongPlace(rows.first().index)
    LaunchedEffect(first) { if (first) { withFrameNanos { }; list.animateScrollToItem(0) } }
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(TvSpec.listFadeTop, end)) {
        LazyColumn(Modifier.padding(start = TvSpec.columnLeft, top = TvSpec.songTop - TvSpec.listFadeTop).width(TvSpec.columnWidth).fillMaxHeight().listEdges(TvSpec.listFadeTop, fade), list,
                   PaddingValues(top = if (headings.firstOrNull() != null) 0.dp else TvSpec.listFadeTop, bottom = end)) {
            itemsIndexed(rows, key = { _, row -> "${row.index}-${row.id}" }) { at, row ->
                Column {
                    headings[at]?.let { title ->
                        Box(Modifier.padding(top = if (at == 0) 0.dp else TvSpec.discGap, start = TvSpec.columnInset).height(TvSpec.discHeight), contentAlignment = Alignment.CenterStart) {
                            BasicText(title, Modifier.asHeading(), TvType.disc.copy(color = White.copy(alpha = TvSpec.quiet)), maxLines = 1)
                        }
                    }
                    Box(Modifier.height(TvSpec.songPitch)) { TvRow(places, SongPlace(row.index), { play(row) }, Modifier.fillMaxWidth(), label = spoken(row.title, row.extraArtists, row.favourite, null, row.duration), value = if (row.playing) translated("Läuft gerade") else null, menu = over.beside { acts(row) }) { ink, focused ->
                        TvSongLine(row.number.toString(), row.title, row.extraArtists, row.duration, row.playing, ink, focused)
                    } }
                }
            }
            head.moreBy?.takeIf { it.albums.isNotEmpty() }?.let { more ->
                item("more") {
                    Box(Modifier.padding(top = SwiftlyTokens.TV.Spacing.railGap.dp).height(TvSpec.railBlock)) {
                        TvRail(shell, places, "more", more.title, remember(more) { more.albums.map(::TvEntry) }, TvSpec.columnInset, leftOut = true)
                    }
                }
            }
        }
    }
}

/** One song: number (the bars while it plays), title, guests in a second line, time. */
@Composable
internal fun TvSongLine(number: String, title: String, guests: String?, time: String?, playing: Boolean, ink: Color, focused: Boolean) {
    // The running song in the accent; on the white focus surface every row is dark.
    val tone = if (playing && !focused) Theme.accent else ink
    Row(Modifier.fillMaxWidth().height(TvSpec.songRow).padding(horizontal = TvSpec.columnInset), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.width(TvSpec.songNumber), contentAlignment = Alignment.CenterStart) {
            if (playing) PlayingWaves(ROW_WAVES, color = tone) else BasicText(number, Modifier.alpha(TvSpec.numberQuiet), TvType.rowNumber.digits().copy(color = ink), maxLines = 1, softWrap = false)
        }
        Column(Modifier.weight(1f)) {
            BasicText(title, style = TvType.rowTitle.copy(color = tone), maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (!guests.isNullOrEmpty()) BasicText(guests, Modifier.alpha(TvSpec.quiet), TvType.rowSecond.copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (time != null) BasicText(time, Modifier.padding(start = SwiftlyTokens.TV.Spacing.md.dp).alpha(TvSpec.numberQuiet), TvType.rowNumber.digits().copy(color = ink), maxLines = 1)
    }
}

/** The songs on their way, in the places they will have. */
@Composable
internal fun TvAlbumSongsPlaceholder() = TvLate {
    Column(Modifier.padding(start = TvSpec.columnLeft, top = TvSpec.songTop).width(TvSpec.columnWidth), Arrangement.spacedBy(TvSpec.songPitch - TvSpec.songRow)) {
        repeat(TvSpec.songBars) { at ->
            Row(Modifier.fillMaxWidth().height(TvSpec.songRow).padding(horizontal = TvSpec.columnInset), Arrangement.Start, Alignment.CenterVertically) {
                Box(Modifier.width(TvSpec.songNumber), contentAlignment = Alignment.CenterStart) { TvBar(24.dp, 24.dp) }
                TvBar(listOf(260, 380, 210, 320)[at % 4].dp, 24.dp)
                Box(Modifier.weight(1f))
                TvBar(60.dp, 20.dp)
            }
        }
    }
}
