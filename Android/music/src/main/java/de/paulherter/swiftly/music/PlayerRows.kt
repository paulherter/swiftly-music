package de.paulherter.swiftly.music

import android.text.format.DateUtils
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.SwiftlyVisibility
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.parts.SwiftlyDevice
import de.paulherter.swiftly.design.parts.SwiftlyPartsTheme
import de.paulherter.swiftly.design.parts.SwiftlyPlayerPiece
import de.paulherter.swiftly.design.parts.SwiftlyPlayerScrubber
import de.paulherter.swiftly.design.parts.SwiftlyPlayerTheme
import de.paulherter.swiftly.design.parts.SwiftlyPlayerTransportButton
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.SwiftlyToast
import de.paulherter.swiftly.design.parts.SwiftlyToastPlacement
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.NowPart
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.Repeat
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay

/** The measures of the phone's rows (iOS `SheetContent`, `SeekRow`). */
private object Spot {
    /** Back and forward stand 83 from the middle. */
    val gap = 21.dp
    val glyph = 22.dp
    /** The glyphs of shuffle and repeat stand on the column's edges. */
    val reach = 11.dp
    /** Middle to middle in the bottom row, as a share of the column. */
    const val PLACE = 112f / 346f
    val placeMiddle = 16.dp
    val nameMiddle = 40.dp
    val name = 120.dp
    val timesTop = 32.dp
    const val RING = 1.4f
    val toastGap = 11.dp
    val toastRise = 6.dp
}

/** Where the finger holds the time bar, in seconds; null while it does not. The lyrics run along with it. */
internal object SeekHold { var at by mutableStateOf<Double?>(null) }

/**
 * Where the song stands, second by second, and its bar. A drag shows where it would go; the song jumps when the finger lets go. A length
 * nobody told yet is an empty bar that takes no touch ([duration] 0).
 */
@Composable
internal fun Seeking(session: MusicSession, now: NowPart, content: @Composable (at: Double, duration: Double, bar: @Composable (Modifier) -> Unit) -> Unit) {
    val duration = now.duration?.takeIf { it > 0 } ?: 0.0
    val haptics = LocalSwiftlyHaptics.current
    var at by remember(now.trackId) { mutableDoubleStateOf(session.position(now)) }
    val held = SeekHold.at != null
    /** The song that was playing when the finger took the bar. */
    var grabbed by remember { mutableStateOf<String?>(null) }
    val song by rememberUpdatedState(now.trackId)
    LaunchedEffect(now, held) {
        while (!held) {
            at = session.position(now)
            if (now.anchor.rate == 0.0) break
            delay(TICK_MS)
        }
    }
    // The bar can go away under the finger; the drag's end never comes then.
    DisposableEffect(Unit) { onDispose { if (grabbed != null) SeekHold.at = null } }
    val shown = SeekHold.at ?: at
    content(shown, duration) { modifier ->
        Box(modifier) {
            SwiftlyPlayerScrubber(
                position = if (duration > 0) shown else 0.0,
                onPosition = { next ->
                    val before = SeekHold.at ?: at
                    // The start and the end of the song are felt once each time they are reached.
                    if (SeekHold.at != null && (next <= 0 || next >= duration) && before > 0 && before < duration) haptics.tap(SwiftlyHaptics.Weight.Light)
                    if (SeekHold.at != null) SeekHold.at = next
                    at = next
                },
                duration = if (duration > 0) duration else 1.0, notches = emptyList(), hitTop = 0f, label = translated("Abspielstelle"),
                spokenValue = translated("%1\$s von %2\$s", clock(shown), clock(duration)), pieces = { listOf(SwiftlyPlayerPiece(0.0, 1.0)) }, snap = { _, _ -> null },
                onActive = { active ->
                    if (active) { grabbed = song; SeekHold.at = at; haptics.tap(SwiftlyHaptics.Weight.Light) }
                    else {
                        val to = SeekHold.at ?: at
                        if (grabbed != null) haptics.tap(SwiftlyHaptics.Weight.Medium)
                        // The next song began under the finger: its place meant the old one.
                        if (grabbed == null || grabbed == song) session.control(PlayerIntent.Seek(to))
                        grabbed = null
                        SeekHold.at = null
                    }
                },
                accent = PlayerInk.white,
            )
            if (duration <= 0) Box(Modifier.matchParentSize().pointerInput(Unit) { detectTapGestures { } })
        }
    }
}

private const val TICK_MS = 250L

internal fun clock(seconds: Double): String = DateUtils.formatElapsedTime(seconds.toLong()).removePrefix("0")

/** The bar and the times under it. */
@Composable
internal fun SeekRow(session: MusicSession, now: NowPart, modifier: Modifier) {
    val times = fixed(13f, TypeWeight.Semibold).copy(color = PlayerInk.quiet, fontFeatureSettings = "tnum")
    Seeking(session, now) { at, duration, bar ->
        Box(modifier.fillMaxWidth().height(SheetSize.SEEK.dp)) {
            bar(Modifier)
            // The bar speaks both times already.
            BasicText(clock(at), Modifier.padding(top = Spot.timesTop).clearAndSetSemantics { }, times)
            if (duration > 0) BasicText("\u2212" + clock((duration - at).coerceAtLeast(0.0)), Modifier.align(Alignment.TopEnd).padding(top = Spot.timesTop).clearAndSetSemantics { }, times)
        }
    }
}

/** Back, play or pause, forward. While a song starts the app's ring stands in the middle. */
@Composable
internal fun PlayButtons(session: MusicSession, now: NowPart, skip: Float, play: Float, skipBox: Float, playBox: Float, gap: Dp, modifier: Modifier = Modifier) =
    Row(modifier, Arrangement.spacedBy(gap), Alignment.CenterVertically) {
        val waiting = now.loadingVisible
        SwiftlyPlayerTransportButton("backward.end.fill", skip, skipBox, translated("Zurück"), PlayerIcon, { session.control(PlayerIntent.Previous) }, pointer = true)
        Box(contentAlignment = Alignment.Center) {
            SwiftlyPlayerTransportButton(if (now.playing) "pause.fill" else "play.fill", play, playBox, translated(if (waiting) "Lädt" else if (now.playing) "Pause" else "Abspielen (Musik)"),
                                         PlayerIcon, { session.control(PlayerIntent.Toggle) }, swapQuickly = true, pointer = true, seeThrough = waiting)
            if (waiting) SwiftlySpinner(Modifier.scale(Spot.RING), color = PlayerInk.white)
        }
        SwiftlyPlayerTransportButton("forward.end.fill", skip, skipBox, translated("Weiter"), PlayerIcon, { session.control(PlayerIntent.Next) }, pointer = true)
    }

/** Shuffle, back, play or pause, forward, repeat. */
@Composable
internal fun TransportLine(session: MusicSession, now: NowPart, modifier: Modifier) = Box(modifier.fillMaxWidth().height(SheetSize.TRANSPORT.dp), contentAlignment = Alignment.Center) {
    val size = SwiftlyPlayerTheme.transport(SwiftlyDevice.Phone, compact = false)
    val queue = session.shownQueue
    ModeButton("shuffle", translated("Zufall"), queue.shuffle, translated(if (queue.shuffle) "An" else "Aus"), Modifier.align(Alignment.CenterStart).offset(x = -Spot.reach)) {
        session.control(PlayerIntent.SetShuffle(!queue.shuffle))
    }
    PlayButtons(session, now, size.skipIcon, size.playIcon, size.skipBox, size.playBox, Spot.gap)
    ModeButton(if (queue.repeat == Repeat.ONE) "repeat.1" else "repeat", translated("Wiederholen"), queue.repeat != Repeat.OFF,
               translated(when (queue.repeat) { Repeat.OFF -> "Aus"; Repeat.ALL -> "Alle"; Repeat.ONE -> "Eins" }), Modifier.align(Alignment.CenterEnd).offset(x = Spot.reach)) {
        session.control(PlayerIntent.CycleRepeat)
    }
}

/** Shuffle or repeat: in the accent while it is on. */
@Composable
internal fun ModeButton(symbol: String, label: String, on: Boolean, state: String, modifier: Modifier = Modifier, drawn: Dp = Spot.glyph, box: Dp = SwiftlyTokens.Size.controlHeight.dp, off: Color = PlayerInk.quiet, action: () -> Unit) {
    val ink by animateColorAsState(if (on) Theme.accent else off, motion(SwiftlyMotion.Role.Toggle), label = "mode")
    Box(modifier.size(box, SwiftlyTokens.Size.controlHeight.dp).semantics { contentDescription = label; stateDescription = state; selected = on }.tap(action = action), contentAlignment = Alignment.Center) {
        Symbol(glyph(symbol), drawn, color = ink)
    }
}

/** Lyrics, device, queue (iOS `bottomRow`). A second tap on an open pane leads back to the cover. */
@Composable
internal fun PlacesRow(session: MusicSession, pane: Pane?, toggle: (Pane) -> Unit, column: Dp, modifier: Modifier) {
    val open = LocalPlayerMenu.current
    val away = session.playsOn
    Row(modifier.fillMaxWidth(), Arrangement.Center) {
        val step = column * Spot.PLACE
        Place(Glyph.Mic, translated("Songtext"), pane == Pane.Lyrics, step) { toggle(Pane.Lyrics) }
        Place(session.playsOnGlyph ?: thisDevice(), (away ?: thisDeviceName()) + ", " + session.devicesTitle, away != null, step, away) { open(PlayerSheet.Devices, MenuLead.None, WideMenuEdge.Trailing) }
        Place(Glyph.Queue, translated("Warteschlange"), pane == Pane.Queue, step) { toggle(Pane.Queue) }
    }
}

/** What this device is called where the music can play; the server and the other devices see the app's own name. */
internal fun thisDeviceName(): String = translated(if (Theme.windowWide.value) "Dieses Tablet" else "Dieses Handy")

/** This device's own picture. */
@Composable
internal fun thisDevice(): Glyph = if (Theme.windowWide.value) Glyph.Tablet else Glyph.Phone

/** One of the three: white, in the accent while it is on. The room for the name [under] it is always free, so nothing moves. */
@Composable
private fun Place(symbol: Glyph, label: String, on: Boolean, width: Dp, under: String? = null, action: () -> Unit) {
    val ink by animateColorAsState(if (on) Theme.accent else PlayerInk.white, motion(SwiftlyMotion.Role.Toggle), label = "place")
    Box(Modifier.size(width, SheetSize.ACTIONS.dp).semantics(mergeDescendants = true) { contentDescription = label; selected = on }.tap(action = action), contentAlignment = Alignment.TopCenter) {
        Box(Modifier.offset(y = Spot.placeMiddle - Spot.glyph / 2).size(Spot.glyph), contentAlignment = Alignment.Center) { Symbol(symbol, Spot.glyph, color = ink) }
        val room = (SheetSize.ACTIONS.dp - Spot.nameMiddle) * 2
        val last = remember { arrayOfNulls<String>(1) }
        if (under != null) last[0] = under
        SwiftlyVisibility(under != null, Modifier.offset(y = Spot.nameMiddle - room / 2).clearAndSetSemantics { }, fadeIn(motion(SwiftlyMotion.Role.Toggle)), fadeOut(motion(SwiftlyMotion.Role.Toggle))) {
            Box(Modifier.requiredWidth(Spot.name).height(room), contentAlignment = Alignment.Center) {
                BasicText(last[0].orEmpty(), style = fixed(12f, TypeWeight.Medium).copy(color = ink, textAlign = TextAlign.Center), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** **The core's sentence when a song does not play**, over the title: a failure stays until something plays again, a notice goes by itself. */
@Composable
internal fun ProblemLine(session: MusicSession, now: NowPart, bottom: Dp) {
    KnockAtServer(session, session.awaitsServer)
    val failure = session.problem(now)
    val line = failure ?: now.notice
    val last = remember { arrayOfNulls<String>(1) }
    if (line != null) last[0] = line
    val rise = with(LocalDensity.current) { Spot.toastRise.roundToPx() }
    Box(Modifier.fillMaxWidth().height((bottom - Spot.toastGap + SwiftlyPartsTheme.toastBottom.dp).coerceAtLeast(0.dp))) {
        SwiftlyVisibility(line != null, Modifier.fillMaxSize(), fadeIn(motion(SwiftlyMotion.Role.Standard)) + slideInVertically(motion(SwiftlyMotion.Role.Standard)) { rise }, fadeOut(motion(SwiftlyMotion.Role.Standard))) {
            SwiftlyToast(last[0].orEmpty(), placement = SwiftlyToastPlacement.Bottom, close = if (failure != null) null else ({ session.send(PlayerIntent.DismissNotice) }))
        }
    }
}

/** The same sentence as a line of its own, where no title stands under it. */
@Composable
internal fun ProblemWords(session: MusicSession, now: NowPart, modifier: Modifier = Modifier) {
    KnockAtServer(session, session.awaitsServer)
    val line = session.problem(now) ?: now.notice ?: return
    BasicText(line, modifier.fillMaxWidth().padding(horizontal = SwiftlyTokens.Spacing.page.dp), swiftlyText(SwiftlyTokens.TypeScale.captionDefault, fixed = true).copy(color = PlayerInk.white, textAlign = TextAlign.Center))
    if (now.notice != null) LaunchedEffect(now.notice) { delay(NOTICE_MS); session.send(PlayerIntent.DismissNotice) }
}

internal const val NOTICE_MS = 4000L
