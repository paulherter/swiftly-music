package de.paulherter.swiftly.music

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.traversalIndex
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalReduceMotion
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyCrossfade
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.animateAlphaAsState
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.core.NowPart
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.translated

/** The measures of the page itself (iOS `PlayerHeader`, `PaneRun`, `HeadChoreo`). */
private object Page {
    val headerTop = 4.dp
    val headerSide = 17.dp
    val headerGlyph = 22.dp
    /** Lines run out from here on to the time bar's top. */
    val runOut = 76.dp
    /** Full-screen lyrics end this far over the screen's edge. */
    val fullBottom = 24.dp
    /** A pane shows while the head is this far on its way. */
    const val PANE_FROM = 0.4f
    const val PANE_TO = 0.95f
    val sideMargin = 48.dp
    val sideGap = 56.dp
    val sideCover = 560.dp
}

/**
 * **The phone's player** (iOS `SheetContent`): the cover and its title, the time bar, the transport, and lyrics, device and queue under it.
 * An open pane sends cover and title to a small row on top; its lines go on behind the controls and run out softly over them.
 */
@Composable
internal fun PhonePlayer(session: MusicSession, navigation: Navigation, now: NowPart, pane: Pane?, toggle: (Pane) -> Unit, full: Boolean, setFull: (Boolean) -> Unit) = BoxWithConstraints(Modifier.fillMaxSize().semantics { isTraversalGroup = true }) {
    val clock = systemTop()
    val bottom = navigationBar()
    val frame = remember(maxWidth, maxHeight, clock, bottom) { SheetFrame(maxWidth, maxHeight, clock, bottom) }
    val still = LocalReduceMotion.current
    val share = animateAlphaAsState(if (pane != null) 1f else 0f, if (still) SwiftlyMotion.reducedFade() else PlayerStage.swap.spec(visibilityThreshold = SwiftlyMotion.TravelThreshold), still, "head")
    val head = remember(share, still) { HeadFlight(share, still) }
    val open = animateAlphaAsState(if (full) 1f else 0f, SwiftlyMotion.spec(SwiftlyMotion.Role.Standard, reduceMotion = still, visibilityThreshold = SwiftlyMotion.TravelThreshold), still, "full")
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val press = animateFloatAsState(if (pressed) SwiftlyTokens.State.pressedScale else 1f, motion(SwiftlyMotion.Role.Press), label = "small cover")

    PaneLayer(session, frame, share, head, open, pane, full, Modifier.semantics { traversalIndex = 2f })
    val controls by remember(open) { derivedStateOf { open.value < 1f } }
    if (controls) Box(Modifier.fillMaxSize().graphicsLayer { alpha = 1f - open.value }) {
        // Nothing of the pane behind the controls takes a touch.
        if (pane != null) Box(Modifier.offset(y = frame.seekTop).fillMaxWidth().height((frame.height - frame.seekTop).coerceAtLeast(0.dp)).pointerInput(Unit) { detectTapGestures { } })
        val row = Modifier.width(frame.column)
        SeekRow(session, now, Modifier.offset(frame.left, frame.seekTop).then(row).semantics { traversalIndex = 4f })
        TransportLine(session, now, Modifier.offset(frame.left, frame.transportTop).then(row).semantics { isTraversalGroup = true; traversalIndex = 5f })
        PlacesRow(session, pane, toggle, frame.column, Modifier.offset(frame.left, frame.actionsTop).then(row).semantics { isTraversalGroup = true; traversalIndex = 6f })
    }
    FlyingCover(now, frame, head, press)
    ProblemLine(session, now, frame.infoTop)
    if (pane != null) CoverBack(frame, source) { toggle(pane) }
    Box(Modifier.fillMaxSize().semantics { isTraversalGroup = true; traversalIndex = 1f }) {
        PlayerHead(session, navigation, now, frame, head, lyrics = pane == Pane.Lyrics, full) { setFull(!full) }
    }
    SheetHeader(navigation, Modifier.offset(y = frame.top).semantics { isTraversalGroup = true; traversalIndex = 0f })
}

/** Lyrics or queue under the head row. It is laid out once in its full height; only its mask moves. */
@Composable
private fun PaneLayer(session: MusicSession, frame: SheetFrame, share: State<Float>, head: HeadFlight, open: State<Float>, pane: Pane?, full: Boolean, modifier: Modifier) {
    // The last pane stays while it fades.
    var last by remember { mutableStateOf(pane ?: Pane.Lyrics) }
    if (pane != null && pane != last) last = pane
    val there by remember(share) { derivedStateOf { share.value > 0f } }
    if (pane == null && !there) return
    val density = LocalDensity.current
    val tall = (frame.height - frame.paneTop).coerceAtLeast(0.dp)
    val seek = frame.seekTop - frame.paneTop
    val under = with(density) { (frame.infoTop + SheetSize.INFO.dp - frame.paneTop).toPx() }
    val end = with(density) { seek.toPx() }
    val fullEnd = with(density) { (tall - Page.fullBottom).toPx() }
    val rising = if (last == Pane.Lyrics) PaneEdge.top else 0.dp
    Box(modifier.offset(y = frame.paneTop).fillMaxWidth().height(tall), contentAlignment = Alignment.TopCenter) {
        // The head uncovers the lines as it rises and covers them again on the way back.
        Box(Modifier.width(frame.column + SheetSize.inset * 2).fillMaxHeight().graphicsLayer { alpha = ramp(share.value, Page.PANE_FROM, Page.PANE_TO) }
            .softEdges(rising, Page.runOut, from = { mix(under, 0f, head.at) }, until = { mix(end, fullEnd, open.value) })) {
            SwiftlyCrossfade(last, label = "pane") { shown ->
                when (shown) {
                    Pane.Queue -> QueuePane(session, QueueForm.Phone, below = tall - seek)
                    Pane.Lyrics -> LyricsPane(session, PhoneLyrics, seen = if (full) tall - Page.fullBottom else seek)
                }
            }
        }
    }
}

private val PhoneLyrics = LyricsLook(runs = true)

/** Close and "…", nothing else: what plays stands under them. */
@Composable
private fun SheetHeader(navigation: Navigation, modifier: Modifier) {
    val open = LocalPlayerMenu.current
    Row(modifier.fillMaxWidth().padding(top = Page.headerTop).padding(horizontal = Page.headerSide), Arrangement.SpaceBetween) {
        HeaderGlyph(Glyph.AngleDown, translated("Schließen")) { navigation.playerOpen = false }
        HeaderGlyph(Glyph.More, translated("Mehr")) { open(PlayerSheet.More, MenuLead.Modes, WideMenuEdge.Trailing) }
    }
}

@Composable
private fun HeaderGlyph(glyph: Glyph, label: String, action: () -> Unit) =
    Box(Modifier.size(SwiftlyTokens.Size.controlHeight.dp).semantics { contentDescription = label }.tap(action = action), contentAlignment = Alignment.Center) { Symbol(glyph, Page.headerGlyph, color = PlayerInk.white) }

/** A phone on its side: cover and controls next to each other. The iPhone has no such page; it is made of the same rows. */
@Composable
internal fun SidePlayer(session: MusicSession, navigation: Navigation, now: NowPart, pane: Pane?, toggle: (Pane) -> Unit) =
    Column(Modifier.fillMaxSize().padding(top = systemTop()).navigationBarsPadding()) {
        SheetHeader(navigation, Modifier)
        Row(Modifier.weight(1f).fillMaxWidth().padding(horizontal = Page.sideMargin), Arrangement.spacedBy(Page.sideGap), Alignment.CenterVertically) {
            BoxWithConstraints(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.Center) {
                SongPicture(now.cover?.full, Modifier.size(minOf(maxWidth, maxHeight, Page.sideCover)).resting(now).clip(smoothRoundedShape(SwiftlyCorner.tileWide.dp)))
            }
            BoxWithConstraints(Modifier.weight(1f).fillMaxHeight()) {
                val column = minOf(maxWidth, SheetSize.columnMost)
                val low = maxHeight
                Column(Modifier.width(column).fillMaxHeight(), Arrangement.Center) {
                    val room = low - (SheetSize.SEEK + SheetSize.TRANSPORT + SheetSize.ACTIONS).dp
                    if (pane == null || room < SideHead) SideHeadRow(session, navigation, now)
                    else Box(Modifier.weight(1f).fillMaxWidth()) { SidePane(session, pane, room) }
                    SeekRow(session, now, Modifier)
                    TransportLine(session, now, Modifier)
                    PlacesRow(session, pane, toggle, column, Modifier)
                }
            }
        }
        ProblemWords(session, now)
    }

/** Under this room there is no pane beside the controls. */
private val SideHead = 60.dp

@Composable
private fun SidePane(session: MusicSession, pane: Pane, room: Dp) = when (pane) {
    Pane.Queue -> QueuePane(session, QueueForm.Phone)
    Pane.Lyrics -> Box(Modifier.fillMaxSize().softEdges(PaneEdge.top, PaneEdge.top)) { LyricsPane(session, SideLyrics, seen = room) }
}

private val SideLyrics = LyricsLook(wide = true, runs = true)

@Composable
private fun SideHeadRow(session: MusicSession, navigation: Navigation, now: NowPart) = Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
    Names(navigation, now, 24f, 17f, Modifier.weight(1f))
    NowPlus(session, now)
}

/** The song's title over its artists; each leads to its page. */
@Composable
internal fun Names(navigation: Navigation, now: NowPart, title: Float, under: Float, modifier: Modifier, weight: TypeWeight = TypeWeight.Bold, gap: Dp = 2.dp) = Column(modifier) {
    val album = albumWay(navigation, now)
    BasicText(now.title, Modifier.semantics { heading() }.then(if (album != null) Modifier.tap(translated("Öffnet das Album"), action = album) else Modifier), fixed(title, weight).copy(color = PlayerInk.white), maxLines = 1, overflow = TextOverflow.Ellipsis)
    val artist = artistWay(navigation, now)
    now.artist?.let {
        Spacer(Modifier.height(gap))
        BasicText(it, if (artist != null) Modifier.tap(translated("Öffnet den Künstler"), action = artist) else Modifier, fixed(under, TypeWeight.Regular).copy(color = PlayerInk.quiet), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
