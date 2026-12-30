@file:OptIn(ExperimentalFoundationApi::class, ExperimentalComposeUiApi::class)

package de.paulherter.swiftly.music.tv

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.music.Cover
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.clock
import de.paulherter.swiftly.music.core.LyricsOrigin
import de.paulherter.swiftly.music.core.LyricsPart
import de.paulherter.swiftly.music.core.LyricsState
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.QueueRow
import de.paulherter.swiftly.music.core.RowPlace
import de.paulherter.swiftly.music.remote
import de.paulherter.swiftly.music.small
import de.paulherter.swiftly.music.spoken
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.translated
import kotlin.math.roundToInt

// What stands beside the sleeve of the big player (`MusicTVBeside.swift`): the lyrics, or what comes next.

internal data class LinePlace(val index: Int)
internal data class QueuePlace(val entry: ULong)

/** A mask from top to bottom, by shares of the height. */
private fun Modifier.fadesDown(vararg stops: Pair<Float, Float>): Modifier = graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
    drawContent()
    drawRect(Brush.verticalGradient(*Array(stops.size) { stops[it].first to Color.Black.copy(alpha = stops[it].second) }), blendMode = BlendMode.DstIn)
}

/** How bright a line is: the sung one, those before and after it. */
internal fun lyricLight(at: Int, current: Int?): Float = if (at == current) 1f else if (current != null && at < current) TvSpec.lyricsSung else TvSpec.lyricsComing

/**
 * **The words, large and calm.** Synced lines follow the song by themselves: the lit one rests at two fifths of the height, both ends fade.
 * Lines without times cannot follow: they are all equally bright and the remote walks through them. [from]: the line it stood on before.
 */
@Composable
internal fun TvLyrics(part: LyricsPart, resting: Boolean, places: TvPlaces, from: Int = 0) = key(part.trackId) {
    val synced = part.state == LyricsState.SYNCED
    val size = if (resting) TvSpec.lyricsSizeRest else TvSpec.lyricsSize
    val height = (if (resting) TvSpec.lyricsBottomRest else TvSpec.lyricsBottom) - TvSpec.lyricsTop
    val current = part.current?.toInt()
    val list = rememberLazyListState(if (synced) current ?: 0 else from)
    LaunchedEffect(current) { if (synced) list.animateScrollToItem(current ?: 0) }
    val style = TvType.lyrics(size)
    // Room so the first and the last line can stand at the lit place too.
    val room = if (synced) PaddingValues(top = height * TvSpec.lyricsAnchor, bottom = height * (1 - TvSpec.lyricsAnchor)) else PaddingValues(bottom = height * TvSpec.plainFade)
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(0.dp, height * TvSpec.plainFade)) {
        LazyColumn(Modifier.offset(TvSpec.lyricsLeft, TvSpec.lyricsTop).size(TvSpec.lyricsWidth, height)
                       .then(if (synced) Modifier.fadesDown(0f to 0f, 0.18f to 1f, 0.72f to 1f, 1f to 0f) else Modifier.inColumn().fadesDown(0f to 1f, 1 - TvSpec.plainFade to 1f, 1f to 0f)),
                   list, room, verticalArrangement = Arrangement.spacedBy((size * LINE_GAP).roundToInt().dp), userScrollEnabled = !synced) {
            itemsIndexed(part.lines) { at, line ->
                val place = LinePlace(at)
                val lit by animateFloatAsState(if (synced) lyricLight(at, current) else if (places.at == place && !resting) 1f else TvSpec.lyricsPlain, Motion.change(), label = "line")
                if (line.text.isBlank()) Box(Modifier.height((size * PAUSE).roundToInt().dp))
                else BasicText(line.text, Modifier.fillMaxWidth().then(if (synced || resting) Modifier else Modifier.place(places, place).focusable()).graphicsLayer { alpha = lit }, style)
            }
            if (part.source == LyricsOrigin.LRC_LIB) item("source") { BasicText(translated("Text von LrcLib"), Modifier.alpha(TvSpec.lyricsSung), TvType.meta) }
        }
    }
}

/** The gap between two lines and the pause between two verses, in proportion to the type. */
private const val LINE_GAP = 0.32f
private const val PAUSE = 0.6f

/** Lyrics on their way: bars where the lines will stand. Nothing to focus. */
@Composable
internal fun TvLyricsPlaceholder() = Column(Modifier.offset(TvSpec.lyricsLeft, TvSpec.lyricsBarTop).width(TvSpec.lyricsWidth).clearAndSetSemantics { contentDescription = translated("Lädt") }) {
    TvSpec.lyricsBars.forEachIndexed { at, share ->
        if (share == 0f) Box(Modifier.height(TvSpec.lyricsBarPause))
        else Box(Modifier.height(TvSpec.lyricsBarPitch)) {
            SwiftlySkeleton(Modifier.size(TvSpec.lyricsWidth * share, TvSpec.lyricsBarHeight), TvSpec.lyricsBarCorner, White.copy(alpha = BAR_FILL * (1 - at * BAR_FADE)))
        }
    }
}

private const val BAR_FILL = 0.14f
private const val BAR_FADE = 0.07f

/** One line in the middle of the player's right half, where there is nothing else to show. [line]: why, in quiet words under it. */
@Composable
internal fun TvBesideLine(text: String, top: Dp, line: String? = null) = Column(Modifier.padding(start = TvSpec.besideLeft, top = top).width(TvSpec.besideWidth), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.xs.dp), Alignment.CenterHorizontally) {
    BasicText(text, style = TvType.notice.copy(textAlign = TextAlign.Center))
    if (line != null) BasicText(line, style = TvType.meta.copy(color = White.copy(alpha = TvSpec.quiet), textAlign = TextAlign.Center))
}

/** **What comes next**: the heading and the coming songs; a press plays one now. The last row before the time bar fades out. */
@Composable
internal fun TvQueue(session: MusicSession, resting: Boolean, places: TvPlaces) {
    val coming = session.queue.rows.filter { it.place == RowPlace.UPCOMING }
    val remote = session.remote
    // The queue over there is not known here.
    if (remote != null) return TvBesideLine(translated("Läuft auf „%s“", remote.device), TvSpec.noQueueTop)
    if (coming.isEmpty()) return TvBesideLine(translated("Danach kommt nichts mehr"), TvSpec.noQueueTop)
    BasicText(translated("Als Nächstes (Warteschlange)"), Modifier.offset(TvSpec.queueLeft + TvSpec.columnHead, TvSpec.queueTop).asHeading(), TvType.blockTitle, maxLines = 1)
    val height = TvSpec.queueBottom - TvSpec.queueRowsTop
    val fade = TvSpec.queueFade / height
    // A focused row comes to rest above the fade.
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(0.dp, TvSpec.queueFade)) {
        LazyColumn(Modifier.offset(TvSpec.queueLeft, TvSpec.queueRowsTop).inColumn().size(TvSpec.queueWidth, height).fadesDown(0f to 1f, 1 - fade * 0.55f to 1f, 1 - fade * 0.25f to 0.3f, 1f to 0f),
                   contentPadding = PaddingValues(bottom = TvSpec.queueFade), verticalArrangement = Arrangement.spacedBy(TvSpec.queueGap)) {
            items(coming, key = { it.entry.toString() }) { song ->
                TvRow(places, QueuePlace(song.entry), { session.send(PlayerIntent.PlayFromQueue(song.entry)) }, Modifier.fillMaxWidth(), label = spoken(song.title, song.artist), still = resting) { ink, _ -> QueueLine(song, ink) }
            }
        }
    }
}

/** Left and right never leave a column of the player: the song's name stands further left. */
private fun Modifier.inColumn(): Modifier = focusProperties { onExit = { if (requestedFocusDirection == FocusDirection.Left || requestedFocusDirection == FocusDirection.Right) cancelFocusChange() } }.focusGroup()

@Composable
private fun QueueLine(song: QueueRow, ink: Color) = Row(Modifier.fillMaxWidth().height(TvSpec.queueRow).padding(start = TvSpec.columnHead, end = TvSpec.cardTrailing), Arrangement.spacedBy(TvSpec.cardWords), Alignment.CenterVertically) {
    Cover(song.cover?.small, Modifier.size(TvSpec.queueCover), SwiftlyTvLook.rowCover.dp, 24.dp)
    Column(Modifier.weight(1f)) {
        BasicText(song.title, style = TvType.coverRowTitle.copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
        song.artist?.takeIf { it.isNotEmpty() }?.let { BasicText(it, Modifier.alpha(TvSpec.quiet), TvType.queueSecond.copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis) }
    }
    song.duration?.takeIf { it > 0 }?.let { BasicText(clock(it), Modifier.alpha(TvSpec.quiet), TvType.rowNumber.digits().copy(color = ink), maxLines = 1) }
}
