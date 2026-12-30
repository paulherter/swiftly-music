package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyChip
import de.paulherter.swiftly.design.parts.SwiftlyRefreshable
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlySkeletonBar
import de.paulherter.swiftly.design.parts.SwiftlyStatusAction
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.parts.SwiftlyStatusPage
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.OutsideKind
import de.paulherter.swiftly.music.core.RequestLists
import de.paulherter.swiftly.music.core.RequestRow
import de.paulherter.swiftly.music.core.RequestStatus
import de.paulherter.swiftly.music.core.RequestsAvailability
import de.paulherter.swiftly.music.core.RequestsIntent
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.motionReduced
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull

/** The measures of a request (iOS `WideRequestMetric`). */
private object Request {
    val row = 76.dp
    val cover = 60.dp
    val corner = 10.dp
    val gap = 16.dp
    val dot = 7.dp
    const val shapes = 8
    const val busy = 0.5f
}

/** **"Anfragen" on the tablet** (iOS `WideRequestsPage`): the account's own requests; who may decide has what waits for a yes behind a second chip. The phone has a page for each. */
@Composable
fun WideRequestsPage(shell: Shell, waits: Boolean) {
    val requests = shell.session.requests
    val part = requests.view
    val haptics = LocalSwiftlyHaptics.current
    val list = rememberLazyListState()
    var decides by rememberSaveable { mutableStateOf(waits) }
    val manages = (part.availability as? RequestsAvailability.On)?.manage == true
    val deciding = decides && manages
    val lists = part.shown
    val still = motionReduced()
    FollowRequests(shell)
    val choose = { next: Boolean -> if (decides != next) { haptics.select(); decides = next } }
    Box(Modifier.fillMaxSize()) {
        SubPage(translated("Anfragen (Bereich)"), list.travel(), shell::back, wideBelow = {
            if (manages) Row(Modifier.padding(bottom = SwiftlyTokens.Spacing.md.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) {
                val waiting = (lists as? RequestLists.Loaded)?.waiting?.size ?: 0
                SwiftlyChip(translated("Meine"), { choose(false) }, selected = !deciding)
                SwiftlyChip(if (waiting > 0) "${part.approveLabel} $waiting" else part.approveLabel, { choose(true) }, selected = deciding)
            }
        }) { top -> CoverGlow(shell.session, remember(shell.session.rails) { glowCovers(shell.session.rails) }, list.travel(GLOW_END)) {
            SwiftlyRefreshable(onRefresh = { refreshRequests(shell.session) }, top = top) { LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(top = top, bottom = shell.clearance)) {
                when (lists) {
                    is RequestLists.Loading -> item("loading") { Shapes() }
                    is RequestLists.Error -> item("error") { Failed(shell, lists, top) }
                    is RequestLists.Loaded -> {
                        val rows = if (deciding) lists.waiting else lists.mine
                        if (rows.isEmpty()) item("empty") {
                            WideStatus(if (deciding) Glyph.Checkmark else Glyph.Magnifier, translated(if (deciding) "Alles erledigt" else "Hier ist noch nichts"), top)
                        }
                        // An answered one goes and the others close the gap in one move.
                        items(rows, key = { it.id }) { Line(shell, it, deciding, if (still) Modifier else Modifier.animateItem(Motion.change(), Motion.change(), Motion.change())) }
                    }
                }
            } }
        } }
        NoticeToast(part.notice) { requests.send(RequestsIntent.DismissNotice) }
    }
}

private const val REFRESH_START_MS = 300L
private const val REFRESH_LONGEST_MS = 20_000L

/** Asks the server again; the wheel stays until the lists are there. */
private suspend fun refreshRequests(session: MusicSession) {
    session.requests.send(RequestsIntent.Refresh)
    delay(REFRESH_START_MS)
    withTimeoutOrNull(REFRESH_LONGEST_MS) { snapshotFlow { session.requests.view.shown }.first { it !is RequestLists.Loading } }
}

/** The lists did not come (iOS `WideFailed`): again, or on to the music on the device; an expired sign-in leads to signing in. */
@Composable
private fun Failed(shell: Shell, lists: RequestLists.Error, top: Dp) {
    val smart = shell.session.smart
    val stored = if (smart.autoBytes + smart.manualBytes > 0uL) SwiftlyStatusAction(translated("Geladene Musik")) { shell.open(MusicRoute.Downloaded) } else null
    if (shell.session.active?.expired == true)
        WideStatus(Glyph.Person, translated("Die Anmeldung ist abgelaufen"), top, primary = SwiftlyStatusAction(translated("Neu anmelden"), perform = shell.signInAgain), second = stored)
    else WideStatus(serverAway(wide = true), translated("Server ist abgetaucht"), top, lists.message,
                    SwiftlyStatusAction(lists.retryLabel) { shell.session.requests.send(RequestsIntent.Refresh) }, stored)
}

/** Where the disc's upper edge stands, as a share of the window's height. */
private const val STATUS_SHARE = 0.38f

/** **A page of the tablet that has nothing to show** (iOS `WideStatus`): it stands at one height of the window, whatever lies over it. [top]: where the page's content starts. */
@Composable
internal fun WideStatus(symbol: Glyph, title: String, top: Dp, line: String? = null, primary: SwiftlyStatusAction? = null, second: SwiftlyStatusAction? = null) {
    val window = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() }
    // With a way on it rests on the page's own ground, without the red of an error.
    SwiftlyStatusPage(if (primary == null) SwiftlyStatusMode.Empty else SwiftlyStatusMode.Offline,
                      Modifier.fillMaxWidth().padding(top = (window * STATUS_SHARE - top).coerceAtLeast(SwiftlyTokens.Spacing.xl.dp)).wrapContentHeight(Alignment.Top, unbounded = true),
                      symbol = slot(symbol), title = title, text = line, primary = primary, secondary = second)
}

/** Picture and words, from the middle on where it stands, at the right what can be done. */
@Composable
private fun Line(shell: Shell, row: RequestRow, decides: Boolean, modifier: Modifier) = Box(modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing).alpha(if (row.busy) Request.busy else 1f)) {
    val page = outsideRoute(row.key)
    Row(Modifier.fillMaxWidth().heightIn(min = Request.row), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
        Words(shell, row, decides, Modifier.weight(1f).then(if (page != null) Modifier.tap(enabled = !row.busy) { shell.open(page) } else Modifier))
        if (decides) Answers(shell, row) else State(shell, row, Modifier.weight(1f))
    }
    Box(Modifier.align(Alignment.BottomEnd).padding(start = Request.cover + Request.gap).fillMaxWidth().height(1.dp).background(Theme.line))
}

@Composable
private fun Words(shell: Shell, row: RequestRow, decides: Boolean, modifier: Modifier) = Row(modifier, Arrangement.spacedBy(Request.gap), Alignment.CenterVertically) {
    shell.session.lendsAccess(row.imageUrl)
    val artist = row.kind == OutsideKind.ARTIST
    Cover(row.imageUrl, Modifier.size(Request.cover).clip(if (artist) CircleShape else smoothRoundedShape(Request.corner)), glyph = if (artist) Glyph.Person else Glyph.Waveform)
    Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
        val line = listOfNotNull(row.line, row.kind.word, row.person?.takeIf { decides }?.let { translated("von %s", it) }).filter { it.isNotEmpty() }.joinToString(" · ")
        BasicText(row.title, style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (line.isNotEmpty()) BasicText(line, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

internal val OutsideKind.word: String
    get() = when (this) {
        OutsideKind.ARTIST -> translated("Künstler")
        OutsideKind.ALBUM -> translated("Album")
        OutsideKind.SINGLE -> translated("Single")
        // The same word in every language, as on the iPhone.
        OutsideKind.SONG -> "Song"
    }

/** A no or a failure also says why, where the server gives a reason. */
private val RequestRow.said: String
    get() = if (status is RequestStatus.Declined || status is RequestStatus.Failed) listOfNotNull(label, detail).joinToString(" · ") else label

@Composable
private fun State(shell: Shell, row: RequestRow, modifier: Modifier) = Row(modifier, Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), Alignment.CenterVertically) {
    val requests = shell.session.requests
    val haptics = LocalSwiftlyHaptics.current
    Box(Modifier.size(Request.dot).background(row.status.tone, CircleShape))
    BasicText(row.said, Modifier.weight(1f), swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis)
    if (row.canWithdraw) SwiftlyChip(requests.view.withdrawLabel, { if (!row.busy) { haptics.tap(SwiftlyHaptics.Weight.Light); requests.send(RequestsIntent.Withdraw(row.id)) } })
    else if (row.canRetry) SwiftlyChip(translated("Nochmal anfragen"), { if (!row.busy) { haptics.tap(SwiftlyHaptics.Weight.Light); requests.send(RequestsIntent.Request(row.key)) } })
}

@Composable
private fun Answers(shell: Shell, row: RequestRow) {
    if (!row.canDecide) return
    val requests = shell.session.requests
    val part = requests.view
    val haptics = LocalSwiftlyHaptics.current
    Row(horizontalArrangement = Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) {
        SwiftlyChip(part.approveLabel, { if (!row.busy) { haptics.tap(SwiftlyHaptics.Weight.Light); requests.send(RequestsIntent.Approve(row.id)) } }, Modifier.semantics { contentDescription = part.approveLabel + ", " + row.title },
                    icon = slot(Glyph.Checkmark, 16f))
        // A no cannot be taken back: the window asks, and takes the reason if there is one.
        SwiftlyChip(part.declineLabel, {
            if (!row.busy) shell.session.naming = Naming(translated("„%s“ ablehnen?", row.title), part.declineLabel, hint = translated("Grund"), optional = true) { reason ->
                requests.send(RequestsIntent.Decline(row.id, reason.ifEmpty { null }))
            }
        }, Modifier.semantics { contentDescription = part.declineLabel + ", " + row.title }, icon = slot(Glyph.Cross, 16f))
    }
}

/** A screen of requests on their way. */
@Composable
private fun Shapes() = Column(Modifier.clearAndSetSemantics { contentDescription = translated("Lädt") }) { repeat(Request.shapes) { Shape() } }

@Composable
private fun Shape() = Row(Modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing).height(Request.row), Arrangement.spacedBy(Request.gap), Alignment.CenterVertically) {
    SwiftlySkeleton(Modifier.size(Request.cover), Request.corner.value, Theme.area)
    Column(verticalArrangement = Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) { SwiftlySkeletonBar(160f, 14f, Theme.area); SwiftlySkeletonBar(100f, 11f, Theme.area) }
}
