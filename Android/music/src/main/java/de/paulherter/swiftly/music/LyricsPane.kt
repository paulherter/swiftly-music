package de.paulherter.swiftly.music

import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.paulherter.swiftly.design.LocalReduceMotion
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.SwiftlyType
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.LyricsLine
import de.paulherter.swiftly.music.core.LyricsOrigin
import de.paulherter.swiftly.music.core.LyricsPart
import de.paulherter.swiftly.music.core.LyricsState
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.first

/** The measures of the lyrics (iOS `LyricsMetric`). */
internal object Lyrics {
    const val SIZE = 26f
    val side = 28.dp
    const val LINE = 1.28f
    /** A new line stands clearly further away than a wrapped one. */
    const val GAP = 0.86f
    /** An empty line, a pause between verses. */
    const val PAUSE = 0.75f
    const val SUNG = 0.5f
    const val COMING = 0.62f
    const val QUIET_SUNG = 0.4f
    const val QUIET_COMING = 0.5f
    const val QUIET_PLAIN = 0.9f
    /** Where the lit line rests: a share of what is seen of the pane. */
    const val REST = 0.33f
    /** A scroll of the finger stops the following for so long. */
    const val HOLD_MS = 4000L
    /** After this long without an answer the text counts as not loaded. */
    const val PATIENCE_MS = 12_000L
    /** Room under a text without times, over credit and soft edge. */
    val band = 84.dp
    val creditFade = 40.dp
}

/**
 * How the lyrics stand in one place. [quiet]: the column beside the page, whose lines stand further back. [wide]: the tablet, which says
 * an empty pane in one line. [runs]: the phone, whose lines go on behind the controls with the credit under the last one. [edge]: the
 * room over the first line.
 */
internal class LyricsLook(val size: Float = Lyrics.SIZE, val quiet: Boolean = false, val wide: Boolean = false, val runs: Boolean = false, val edge: Dp = PaneEdge.top)

/** What the pane shows: the core's state, and the pane's own patience. */
private enum class Shown { Loading, Synced, Plain, None, Off, Failed, Offline }

/**
 * **The words of the song** (iOS `LyricsPane`): the line that is sung is lit and stays in the upper third, a tap on a line goes there, and
 * after a scroll of the finger the text comes back by itself. [seen]: how much of the pane is not behind the controls. [head] stands over
 * the first line and scrolls with it.
 */
@Composable
internal fun LyricsPane(session: MusicSession, look: LyricsLook, seen: Dp, modifier: Modifier = Modifier, head: (@Composable () -> Unit)? = null) {
    val lyrics = session.lyrics
    var gaveUp by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    // Opened without a text: asked for once more. The core keeps saying "none" meanwhile and decides whether the server is asked.
    LaunchedEffect(Unit) { if (session.lyrics.state == LyricsState.MISSING) session.send(PlayerIntent.RetryLyrics) }
    LaunchedEffect(lyrics.trackId, lyrics.state == LyricsState.LOADING, attempt) {
        if (lyrics.state == LyricsState.LOADING) { delay(Lyrics.PATIENCE_MS); gaveUp = lyrics.trackId }
    }
    val lost = if (session.online) Shown.Failed else Shown.Offline
    val shown = when (lyrics.state) {
        LyricsState.SYNCED -> Shown.Synced
        LyricsState.PLAIN -> Shown.Plain
        LyricsState.MISSING -> Shown.None
        LyricsState.DISABLED -> Shown.Off
        LyricsState.FAILED -> lost
        LyricsState.LOADING -> if (gaveUp != null && gaveUp == lyrics.trackId) lost else Shown.Loading
    }
    val again = { gaveUp = null; attempt++; session.send(PlayerIntent.RetryLyrics) }
    if (shown == Shown.Synced || shown == Shown.Plain) return key(lyrics.trackId) { LyricsText(session, lyrics, look, seen, modifier, head) }
    Column(modifier.fillMaxSize()) {
        // Nothing to scroll: the head stands by itself.
        head?.invoke()
        Box(Modifier.fillMaxWidth().then(if (head == null) Modifier.height(seen) else Modifier.weight(1f))) {
            val none = shown == Shown.None || shown == Shown.Off
            when {
                shown == Shown.Loading -> LyricsSkeleton(look)
                look.wide && none -> PaneLine(translated("Kein Songtext"))
                look.wide -> PaneLine(translated("Text nicht geladen"), action = translated("Erneut versuchen"), perform = again)
                none -> PaneStatus(translated("Kein Songtext"), translated(if (shown == Shown.Off) "Songtexte sind in den Einstellungen ausgeschaltet." else "Zu diesem Song gibt es keinen Text."), Glyph.Mic)
                else -> PaneStatus(translated("Text nicht geladen"), translated(if (shown == Shown.Offline) "Du bist offline." else "Der Songtext ließ sich gerade nicht laden."), Glyph.Warning,
                                   action = translated("Erneut versuchen"), perform = again)
            }
        }
    }
}

internal val LyricsPart.credited: Boolean get() = source == LyricsOrigin.LRC_LIB && lines.isNotEmpty()

@Composable
private fun LyricsText(session: MusicSession, lyrics: LyricsPart, look: LyricsLook, seen: Dp, modifier: Modifier, head: (@Composable () -> Unit)?) {
    // Where the lines go on behind the controls the credit is their last line; else it stands still at the pane's lower end.
    if (look.runs || !lyrics.credited) return LyricsLines(session, lyrics, look, seen, modifier, head)
    Column(modifier.fillMaxSize()) {
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().softEdges(rise = 0.dp, fall = Lyrics.creditFade)) { LyricsLines(session, lyrics, look, minOf(seen, maxHeight), Modifier, head) }
        Credit(Modifier.padding(vertical = SwiftlyTokens.Spacing.sm.dp))
    }
}

@Composable
private fun Credit(modifier: Modifier = Modifier) =
    BasicText(translated("Text von LrcLib"), modifier.fillMaxWidth().padding(horizontal = Lyrics.side), swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = PlayerInk.white.copy(alpha = 0.6f)))

@Composable
private fun LyricsLines(session: MusicSession, lyrics: LyricsPart, look: LyricsLook, seen: Dp, modifier: Modifier, head: (@Composable () -> Unit)?) = BoxWithConstraints(modifier.fillMaxSize()) {
    val synced = lyrics.state == LyricsState.SYNCED
    val list = rememberLazyListState()
    // While a finger holds the time bar the text runs along with it.
    val part by rememberUpdatedState(lyrics)
    val current by remember(session) { derivedStateOf {
        val held = SeekHold.at
        if (held != null) session.player.lyricsLineAt((held.coerceAtLeast(0.0) * 1000).toULong())?.toInt() else part.current?.toInt()
    } }
    val under = if (synced) maxHeight - seen * Lyrics.REST else maxHeight - seen + Lyrics.band
    if (synced) Following(list, current, seen, headed = head != null)
    val style = SwiftlyType.plain(look.size, TypeWeight.Bold).copy(lineHeight = (look.size * Lyrics.LINE).sp, color = PlayerInk.white)
    LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(top = if (head == null) look.edge else 0.dp, bottom = under.coerceAtLeast(0.dp)), verticalArrangement = Arrangement.spacedBy((look.size * Lyrics.GAP).dp)) {
        if (head != null) item("head") { head() }
        itemsIndexed(lyrics.lines) { at, line -> SungLine(session, line, at, current, synced, look, style) }
        if (look.runs && lyrics.credited) item("credit") { Credit() }
    }
}

@Composable
private fun SungLine(session: MusicSession, line: LyricsLine, at: Int, current: Int?, synced: Boolean, look: LyricsLook, style: TextStyle) {
    if (line.text.isBlank()) return Spacer(Modifier.height((look.size * Lyrics.PAUSE).dp).clearAndSetSemantics { })
    val coming = if (look.quiet) Lyrics.QUIET_COMING else Lyrics.COMING
    val level = when {
        !synced -> if (look.quiet) Lyrics.QUIET_PLAIN else 1f
        at == current -> 1f
        current != null && at < current -> if (look.quiet) Lyrics.QUIET_SUNG else Lyrics.SUNG
        else -> coming
    }
    val light by animateFloatAsState(level, motion(SwiftlyMotion.Role.Select), label = "line")
    val haptics = LocalSwiftlyHaptics.current
    // The lit line changes by opacity alone.
    val words = Modifier.fillMaxWidth().padding(horizontal = Lyrics.side)
    BasicText(line.text, (if (synced) words.semantics { selected = at == current }.tap { haptics.tap(SwiftlyHaptics.Weight.Light); session.send(PlayerIntent.SeekToLyric(at.toUInt())) } else words)
        .graphicsLayer { alpha = light }, style)
}

/** The lit line glides to its resting place; a finger on the text stops that for a while. */
@Composable
private fun Following(list: LazyListState, current: Int?, seen: Dp, headed: Boolean) {
    var held by remember { mutableStateOf(false) }
    val placed = remember { booleanArrayOf(false) }
    val rest = with(LocalDensity.current) { (seen * Lyrics.REST).roundToPx() }
    val spec: FiniteAnimationSpec<Float>? = if (LocalReduceMotion.current) null else SwiftlyMotion.spec(SwiftlyMotion.Role.Emphasized)
    LaunchedEffect(list) {
        list.interactionSource.interactions.collectLatest { touch ->
            when (touch) {
                is DragInteraction.Start -> held = true
                // The pause counts from the end of the throw.
                is DragInteraction.Stop, is DragInteraction.Cancel -> { snapshotFlow { list.isScrollInProgress }.first { !it }; delay(Lyrics.HOLD_MS); held = false }
            }
        }
    }
    LaunchedEffect(current, held, rest) {
        if (held || current == null) return@LaunchedEffect
        list.bring(current + if (headed) 1 else 0, rest, spec.takeIf { placed[0] })
        placed[0] = true
    }
}

/** Puts the item's top [at] px under the list's top; without a [spec] at once. */
private suspend fun LazyListState.bring(index: Int, at: Int, spec: FiniteAnimationSpec<Float>?) {
    // Offsets count from under the list's own top room.
    val before = layoutInfo.beforeContentPadding
    val item = layoutInfo.visibleItemsInfo.firstOrNull { it.index == index }
    when {
        spec == null -> scrollToItem(index, before - at)
        item == null -> animateScrollToItem(index, before - at)
        else -> animateScrollBy((item.offset + before - at).toFloat(), spec)
    }
}

/** Quiet bars where the lines will stand; on the tablet two to a verse, and none for the first moment. */
@Composable
private fun LyricsSkeleton(look: LyricsLook) {
    var waited by remember { mutableStateOf(!look.wide) }
    LaunchedEffect(Unit) { delay(SKELETON_WAIT_MS); waited = true }
    val light by animateFloatAsState(if (waited) 1f else 0f, motion(SwiftlyMotion.Role.Standard), label = "skeleton")
    Column(Modifier.fillMaxSize().graphicsLayer { alpha = light }.padding(horizontal = Lyrics.side).padding(top = look.edge).semantics { contentDescription = translated("Lädt") },
           Arrangement.spacedBy((look.size * Lyrics.GAP).dp)) {
        if (look.wide) { for ((first, second) in Verses) Column { Bar(first, look.size, BAR); Bar(second, look.size, BAR) } }
        else { for (share in Bars) Bar(share, look.size, Lyrics.LINE) }
    }
}

/** One bar in the room of a line: [thick] is its height as a share of the type. */
@Composable
private fun Bar(share: Float, size: Float, thick: Float) = Box(Modifier.fillMaxWidth().height((size * Lyrics.LINE).dp), contentAlignment = Alignment.CenterStart) {
    Box(Modifier.fillMaxWidth(share).height((size * thick).dp).background(PlayerInk.white.copy(alpha = 0.12f), smoothRoundedShape(SwiftlyCorner.small.dp)))
}

private const val SKELETON_WAIT_MS = 300L
private const val BAR = 0.6f
private val Bars = listOf(0.7f, 0.5f, 0.78f, 0.4f)
private val Verses = listOf(0.78f to 0.92f, 0.67f to 0.97f, 0.86f to 0.6f)
