package de.paulherter.swiftly.music

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LocalPinnableContainer
import androidx.compose.ui.layout.PinnableContainer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import de.paulherter.swiftly.design.LocalReduceMotion
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.SwiftlyVisibility
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.QueueRow
import de.paulherter.swiftly.music.core.Repeat
import de.paulherter.swiftly.music.core.RowPlace
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay

/** The measures of the queue (iOS `QueueMetric`). */
private object Queue {
    val row = 58.dp
    val side = 28.dp
    /** The handle's middle stands 38 from the edge. */
    val trail = 16.dp
    val coverGap = 12.dp
    val handle = SwiftlyTokens.Size.controlHeight.dp
    val handleGlyph = 20.dp
    val barTop = 8.dp
    val barHeight = SwiftlyTokens.Size.playerGlass.dp
    val headTop = 14.dp
    val headBottom = 12.dp
    /** The first title comes up under the heading's own air. */
    val columnRise = 15.5.dp
    val emptyTop = 168.dp
    /** The rows run out under the bar over this stretch. */
    val edge = 14.dp
    /** Room for the undo notice under the last row. */
    val foot = 72.dp
    val noticeFoot = 12.dp
    /** A row in the hand. */
    val card = Color(0xFF3A3A3E)
    val cardInset = side / 2
    val cardInsetWide = side - 10.dp
    const val CARD_SCALE = 1.02f
    val edgeZone = 40.dp
    val edgeSpeed = 600.dp
    const val UNDO_MS = 5000L
    /** The core answered long ago; then its order is the truth. */
    const val ORDER_MS = 600L
}

/** Where the queue stands: on the phone's page, in the tablet's big player, or in the column beside the page. */
internal enum class QueueForm { Phone, Big, Column }

/**
 * **What comes** (iOS `QueuePane`): a tap plays from there, pulled left a song goes, the handle moves it. [below]: how much of the list
 * lies behind the phone's controls. [head] stands over the heading and scrolls with it.
 */
@Composable
internal fun QueuePane(session: MusicSession, form: QueueForm, modifier: Modifier = Modifier, below: Dp = 0.dp, head: (@Composable () -> Unit)? = null) {
    val queue = session.shownQueue
    val here = session.remote == null
    val first = queue.rows.indexOfFirst { it.place == RowPlace.UPCOMING }.let { if (it < 0) queue.rows.size else it }
    // The order the finger left stays until the core has it: nothing jumps back in between.
    var moved by remember(queue.rows) { mutableStateOf<List<QueueRow>?>(null) }
    LaunchedEffect(moved) { if (moved != null) { delay(Queue.ORDER_MS); moved = null } }
    val rows = moved ?: queue.rows.drop(first)
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val haptics = LocalSwiftlyHaptics.current
    val still = LocalReduceMotion.current
    val density = LocalDensity.current
    val lift = remember(list) { QueueLift(list, scope) }
    lift.keys = rows.map { it.entry.toString() }
    lift.row = with(density) { Queue.row.toPx() }
    lift.below = with(density) { below.toPx() }
    lift.zone = with(density) { Queue.edgeZone.toPx() }
    lift.speed = with(density) { Queue.edgeSpeed.toPx() }
    lift.feel = { haptics.select() }
    lift.settle = if (still) null else SwiftlyMotion.spec(SwiftlyMotion.Role.Standard)
    lift.move = { from, to ->
        moved = rows.toMutableList().apply { add(to, removeAt(from)) }
        session.send(PlayerIntent.MoveInQueue((first + from).toUInt(), (first + to).toUInt()))
    }
    DisposableEffect(lift) { onDispose { lift.cancel() } }
    val clear = { haptics.tap(SwiftlyHaptics.Weight.Medium); session.send(PlayerIntent.ClearUpcoming) }

    Box(modifier.fillMaxSize()) {
        val bar = Queue.barTop + Queue.barHeight
        if (rows.isEmpty()) Column(Modifier.fillMaxSize()) {
            head?.invoke()
            QueueBar(form, false, clear)
            Box(Modifier.weight(1f).fillMaxWidth()) {
                if (form != QueueForm.Phone) PaneLine(translated(if (here) "Danach kommt nichts mehr" else "Was danach kommt, zeigt das Gerät, auf dem der Song läuft."))
                else PaneStatus(translated(if (here) "Danach kommt nichts mehr" else "Keine Warteschlange"),
                                if (here) null else translated("Was danach kommt, zeigt das Gerät, auf dem der Song läuft."), above = Queue.emptyTop - bar)
            }
        } else {
            LazyColumn(
                // The rows run out inside the heading's own air.
                Modifier.fillMaxSize().padding(top = if (head != null) 0.dp else bar - Queue.columnRise).softEdges(rise = if (head == null) Queue.edge else 0.dp, fall = 0.dp),
                list, PaddingValues(bottom = maxOf(below, Queue.foot)), userScrollEnabled = lift.held == null,
            ) {
                item("heading") {
                    when {
                        head != null -> Column { head(); QueueBar(form, true, clear) }
                        else -> Spacer(Modifier.height(Queue.edge))
                    }
                }
                val split = similarFrom(rows)
                itemsIndexed(rows, key = { _, row -> row.entry.toString() }) { at, row ->
                    // Rows make room and close up by themselves; the one in the hand and those it passed stand where they are.
                    Column((if (lift.held == row.entry.toString()) Modifier.zIndex(1f) else Modifier)
                        .then(if (lift.calm && !still) Modifier.animateItem(motion(SwiftlyMotion.Role.Select), motion(SwiftlyMotion.Role.Standard), motion(SwiftlyMotion.Role.Select)) else Modifier)) {
                        if (at == split) QueueHeading(QueueForm.Big, Modifier.padding(horizontal = Queue.side).padding(top = Queue.headTop, bottom = Queue.headBottom), translated("Ähnliche Musik"))
                        QueueLine(session, row, at, rows.lastIndex, lift, form)
                    }
                }
            }
            if (head == null) QueueBar(form, true, clear)
        }
        UndoNotice(session, Modifier.align(Alignment.BottomCenter).padding(bottom = below + Queue.noticeFoot))
    }
}

@Composable
private fun QueueHeading(form: QueueForm, modifier: Modifier = Modifier, title: String = translated("Als Nächstes (Warteschlange)")) =
    BasicText(title, modifier.asHeading(), fixed(if (form == QueueForm.Column) 14f else 17f, TypeWeight.Semibold).copy(color = if (form == QueueForm.Column) PlayerInk.quiet else PlayerInk.white), maxLines = 1, overflow = TextOverflow.Ellipsis)

/** The heading with "Leeren". Shuffle and repeat stand beside the transport, the sleep timer in the player's menu. */
@Composable
private fun QueueBar(form: QueueForm, clears: Boolean, clear: () -> Unit) =
    Row(Modifier.fillMaxWidth().padding(top = Queue.barTop).height(Queue.barHeight).padding(horizontal = Queue.side), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), Alignment.CenterVertically) {
        QueueHeading(form, Modifier.weight(1f))
        if (clears) Box(Modifier.height(Queue.barHeight).widthIn(min = SwiftlyTokens.Size.controlHeight.dp).tap(action = clear), contentAlignment = Alignment.CenterEnd) {
            BasicText(translated("Leeren"), style = fixed(if (form == QueueForm.Column) 14f else 15f, TypeWeight.Regular).copy(color = PlayerInk.quiet))
        }
    }

@Composable
private fun QueueLine(session: MusicSession, row: QueueRow, at: Int, last: Int, lift: QueueLift, form: QueueForm) {
    val key = row.entry.toString()
    val mine = lift.held == key
    val away = lift.shift(at)
    val room by animateFloatAsState(away, motion(SwiftlyMotion.Role.Standard), label = "room")
    val lifted by animateFloatAsState(if (mine) 1f else 0f, motion(SwiftlyMotion.Role.Standard), label = "lifted")
    val still = LocalReduceMotion.current
    val phone = form == QueueForm.Phone
    val remove = Swipe(Glyph.MinusCircle, translated("Entfernen"), Theme.error) { session.send(PlayerIntent.RemoveFromQueue(row.entry)) }
    Box(Modifier.height(Queue.row).graphicsLayer {
        translationY = if (mine) lift.way else if (lift.held == null) 0f else room
        if (phone && !still) (mix(1f, Queue.CARD_SCALE, lifted)).let { scaleX = it; scaleY = it }
    }) {
        Box(Modifier.matchParentSize().padding(horizontal = if (phone) Queue.cardInset else Queue.cardInsetWide).graphicsLayer { alpha = lifted }
            .background(Queue.card, smoothRoundedShape(SwiftlyCorner.control.dp)))
        SwipeRow(right = null, left = remove, ground = Queue.card) {
            Row(Modifier.fillMaxWidth().height(Queue.row).semantics(mergeDescendants = true) {
                customActions = listOfNotNull(
                    CustomAccessibilityAction(translated("Entfernen")) { remove.run(); true },
                    CustomAccessibilityAction(translated("Nach oben")) { lift.move(at, at - 1); true }.takeIf { at > 0 },
                    CustomAccessibilityAction(translated("Nach unten")) { lift.move(at, at + 1); true }.takeIf { at < last })
            }.rowTap { session.send(PlayerIntent.PlayFromQueue(row.entry)) }.padding(start = Queue.side, end = Queue.trail), Arrangement.spacedBy(Queue.coverGap), Alignment.CenterVertically) {
                Cover(row.cover?.small, Modifier.size(SwiftlyTokens.Size.controlHeight.dp), SwiftlyCorner.coverMini.dp, 16.dp)
                Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
                    BasicText(row.title, style = fixed(15f, TypeWeight.Semibold).copy(color = PlayerInk.white), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    row.artist?.let { BasicText(it, style = fixed(13f, TypeWeight.Regular).copy(color = PlayerInk.white.copy(alpha = 0.7f)), maxLines = 1, overflow = TextOverflow.Ellipsis) }
                }
                QueueHandle(lift, key)
            }
        }
    }
}

/** The handle at the row's end. A tap on it plays nothing. */
@Composable
private fun QueueHandle(lift: QueueLift, key: String) {
    val current by rememberUpdatedState(key)
    // The list keeps the row while it is held, however far it scrolls.
    val place by rememberUpdatedState(LocalPinnableContainer.current)
    val pinned = remember { arrayOfNulls<PinnableContainer.PinnedHandle>(1) }
    val release = { pinned[0]?.release(); pinned[0] = null }
    DisposableEffect(Unit) { onDispose { release() } }
    Box(Modifier.size(Queue.handle, Queue.row).clearAndSetSemantics { }
        .pointerInput(Unit) { detectTapGestures { } }
        .pointerInput(lift) { liftByHandle(lift, { current }, { release(); pinned[0] = place?.pin() }, { release() }) }, contentAlignment = Alignment.Center) {
        Symbol(Glyph.Handle, Queue.handleGlyph, color = PlayerInk.white.copy(alpha = 0.6f))
    }
}

/** What went out of the queue, with the way back; it stands over the controls for a few seconds. */
@Composable
private fun UndoNotice(session: MusicSession, modifier: Modifier) {
    val queue = session.shownQueue
    val title = queue.undoTitle
    // Several, or cleared: the core names only the first song, all of them come back.
    val text = title?.let { if (queue.undoCount > 1u) translated("%d Songs entfernt", queue.undoCount.toLong()) else if (it.isEmpty()) translated("Aus der Warteschlange entfernt") else translated("„%s“ entfernt", it) }
    if (text != null) LaunchedEffect(text) { delay(Queue.UNDO_MS); session.send(PlayerIntent.DismissUndo) }
    val words = remember { arrayOfNulls<String>(1) }
    if (text != null) words[0] = text
    SwiftlyVisibility(text != null, modifier, fadeIn(motion(SwiftlyMotion.Role.Select)), fadeOut(motion(SwiftlyMotion.Role.Select))) {
        Row(Modifier.padding(horizontal = Theme.edgeSpacing).fillMaxWidth().background(Theme.raised, CircleShape).border(1.dp, Theme.margin, CircleShape)
            .padding(horizontal = SwiftlyTokens.Spacing.lg.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
            BasicText(words[0].orEmpty(), Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite }, fixed(15f, TypeWeight.Regular).copy(color = PlayerInk.quiet), maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
            Box(Modifier.height(SwiftlyTokens.Size.controlHeight.dp).tap { session.send(PlayerIntent.RestoreRemoved) }, contentAlignment = Alignment.Center) {
                BasicText(translated("Rückgängig"), style = fixed(15f, TypeWeight.Semibold).copy(color = PlayerInk.white))
            }
        }
    }
}

internal fun repeatLabel(repeat: Repeat): String = translated("Wiederholen") + ", " + translated(when (repeat) { Repeat.OFF -> "Aus"; Repeat.ALL -> "Alle"; Repeat.ONE -> "Eins" })

/** The first of the songs at the end that nobody chose. Off by default, as on the iPhone (`QueueSplit`). */
private fun similarFrom(rows: List<QueueRow>): Int? =
    if (MusicProof["MusicSimilarHeading"] == null) null else (rows.indexOfLast { !it.byItself } + 1).takeIf { it < rows.size }
