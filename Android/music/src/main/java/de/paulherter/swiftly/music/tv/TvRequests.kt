package de.paulherter.swiftly.music.tv

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.Cover
import de.paulherter.swiftly.music.FollowRequests
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.Naming
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.core.OutsideKind
import de.paulherter.swiftly.music.core.RequestArrival
import de.paulherter.swiftly.music.core.RequestLists
import de.paulherter.swiftly.music.core.RequestRow
import de.paulherter.swiftly.music.core.RequestStatus
import de.paulherter.swiftly.music.core.RequestsAvailability
import de.paulherter.swiftly.music.core.RequestsIntent
import de.paulherter.swiftly.music.kept
import de.paulherter.swiftly.music.mine
import de.paulherter.swiftly.music.outsideRoute
import de.paulherter.swiftly.music.shown
import de.paulherter.swiftly.music.small
import de.paulherter.swiftly.music.tone
import de.paulherter.swiftly.music.word
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay

/** [Hold]: nothing to choose, yet something has to have the focus, or it would jump away and back could not close the page. */
private enum class RequestPlace { Hold, Mine, Waiting }
private data class AskedPlace(val id: String)

/** Which row takes the focus when the one it stands on goes: the next one that stays, else the one before it. */
internal fun nextRow(old: List<String>, new: List<String>, gone: String): String? {
    val at = old.indexOf(gone)
    return old.drop(at + 1).firstOrNull { it in new } ?: old.take(at.coerceAtLeast(0)).lastOrNull { it in new }
}

/**
 * **"Anfragen"** (`MusicTVRequests`): what the account asked for; who may decide has what waits for a yes behind a second capsule. A press does
 * what stands at the end of the row, and where nothing stands there it opens the page of the thing. [waits]: begins with what waits.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun TvRequests(shell: Shell, waits: Boolean) {
    val session = shell.session
    val requests = session.requests
    val part = requests.view
    val front = LocalTvFront.current
    val places = kept("places") { TvPlaces() }
    var decides by remember { mutableStateOf(waits) }
    val manages = (part.availability as? RequestsAvailability.On)?.manage == true
    val deciding = decides && manages
    val lists = part.shown
    val failed = lists as? RequestLists.Error
    val coming = (lists as? RequestLists.Loaded)?.let { if (deciding) it.waiting else it.mine }
    FollowRequests(shell)
    TvGlowOf(session, null)

    // What is drawn is one step behind the core: a row that goes hands the focus on first.
    var rows by remember { mutableStateOf(coming) }
    var empties by remember { mutableStateOf(false) }
    val rest: RequestPlace = if (!manages) RequestPlace.Hold else if (deciding) RequestPlace.Waiting else RequestPlace.Mine
    LaunchedEffect(coming) {
        val at = places.at as? AskedPlace
        if (at != null && coming?.any { it.id == at.id } != true) {
            val next = nextRow(rows.orEmpty().map { it.id }, coming.orEmpty().map { it.id }, at.id)
            if (next == null || !places.ask(AskedPlace(next))) { empties = true; withFrameNanos { }; withFrameNanos { }; places.ask(rest) }
        }
        rows = coming
        empties = false
    }
    val none = rows.isNullOrEmpty()
    // It goes only once the focus has left it.
    val holds = !manages && failed == null && (none || empties || places.at == RequestPlace.Hold)
    LaunchedEffect(none, front) { if (front && !none && places.at == RequestPlace.Hold) rows?.firstOrNull()?.let { places.take(AskedPlace(it.id)) } }
    TvHolds(places, if (failed != null) TvRetry else rows?.firstOrNull()?.let { AskedPlace(it.id) } ?: rest, again = failed != null)

    Box(Modifier.fillMaxSize().then(if (holds) Modifier.place(places, RequestPlace.Hold).focusable() else Modifier)) {
        val shown = rows
        when {
            failed != null -> TvStatus(places, Glyph.WlanDisruption, translated("Server ist abgetaucht"), failed.message, failed.retryLabel) { requests.send(RequestsIntent.Refresh) }
            shown == null -> Placeholder(manages)
            shown.isEmpty() -> TvStatus(places, if (deciding) Glyph.Checkmark else Glyph.Magnifier, translated(if (deciding) "Alles erledigt" else "Hier ist noch nichts"), null, null) {}
            else -> key(deciding) { Rows(shell, places, shown, deciding, if (manages) TvSpec.requestTopUnder else TvSpec.requestTop) { if (manages) rest else session.corner } }
        }
    }
    BasicText(translated("Anfragen (Bereich)"), Modifier.offset(TvSpec.requestLeft, TvSpec.requestTitleTop).asHeading(), TvType.pageTitle, maxLines = 1)
    if (manages) Row(Modifier.offset(TvSpec.requestLeft, TvSpec.requestCapsules).focusGroup(), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp)) {
        val waiting = (lists as? RequestLists.Loaded)?.waiting?.size ?: 0
        TvCapsule(places, RequestPlace.Mine, translated("Meine"), lit = !deciding, on = !deciding) { decides = false }
        TvCapsule(places, RequestPlace.Waiting, if (waiting > 0) "${part.approveLabel} $waiting" else part.approveLabel, lit = deciding, on = deciding) { decides = true }
    }
    TvCorner(shell, places)
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Rows(shell: Shell, places: TvPlaces, rows: List<RequestRow>, deciding: Boolean, top: Dp, up: () -> Any?) {
    val over = LocalTvOver.current
    val air = SwiftlyTokens.TV.Spacing.tileGap.dp
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(air, SwiftlyTokens.TV.Spacing.headerTop.dp)) {
        LazyColumn(Modifier.padding(start = TvSpec.requestLeft, top = top - air).width(TvSpec.requestWidth).fillMaxHeight().listEdges(air, TvListFade(0.dp, 1.dp, 0)).upTo(places, up), rememberLazyListState(),
                   PaddingValues(top = air, bottom = SwiftlyTokens.TV.Spacing.headerTop.dp), verticalArrangement = Arrangement.spacedBy(TvSpec.requestGap)) {
            items(rows, key = { it.id }) { row ->
                val acts = { requestRows(shell, row, deciding) }
                TvRow(places, AskedPlace(row.id), {
                    val first = acts().firstOrNull()
                    // A yes and a no stand close together: both are asked for in a menu.
                    if (row.busy || first == null) Unit else if (deciding) over.menu(TvPlace.Middle, row.title) { acts() } else first.run()
                }, menu = if (row.busy) null else over.beside(acts)) { ink, focused -> Line(shell.session, row, deciding, if (deciding) null else acts().firstOrNull { it.glyph != Glyph.AngleRight }?.title, ink, focused) }
            }
        }
    }
}

/** What can be done with a request, the most fitting first; its page always comes last. */
private fun requestRows(shell: Shell, row: RequestRow, deciding: Boolean): List<TvMenuRow> = buildList {
    val session = shell.session
    val requests = session.requests
    val part = requests.view
    val search = row.albumSearch
    if (deciding && row.canDecide) {
        add(TvMenuRow(part.approveLabel, Glyph.Checkmark) { requests.send(RequestsIntent.Approve(row.id)) })
        // A no cannot be taken back: the panel asks, and takes the reason if there is one.
        add(TvMenuRow(part.declineLabel, Glyph.Cross, warns = true) {
            session.naming = Naming(translated("„%s“ ablehnen?", row.title), part.declineLabel, hint = translated("Grund"), optional = true) { reason ->
                requests.send(RequestsIntent.Decline(row.id, reason.ifEmpty { null }))
            }
        })
    }
    if (!deciding) {
        if (row.canWithdraw) add(TvMenuRow(part.withdrawLabel, Glyph.Undo) { session.askWithdraw(row.id, row.title) })
        if (search != null) add(TvMenuRow(search.label, Glyph.Magnifier) { shell.searchFor(search) })
        if (row.canRetry) add(TvMenuRow(translated("Nochmal anfragen"), Glyph.Reload) { requests.send(RequestsIntent.Request(row.key)) })
    }
    outsideRoute(row.key)?.let { page -> add(TvMenuRow(translated("Anzeigen"), Glyph.AngleRight) { shell.open(page) }) }
}

/** A no or a failure also says why, in the core's words; what loads says how far it is. */
internal fun requestWords(row: RequestRow): String = listOfNotNull(row.label, row.percent?.let { "$it %" }, row.detail.takeIf { row.status is RequestStatus.Declined || row.status is RequestStatus.Failed }).joinToString(" · ")

/** One request: cover, name, from the same place in every row where it stands, and what a press does. */
@Composable
private fun Line(session: MusicSession, row: RequestRow, deciding: Boolean, action: String?, ink: Color, focused: Boolean) {
    val line = listOfNotNull(row.line, row.kind.word, row.person?.takeIf { deciding }?.let { translated("von %s", it) }).filter { it.isNotEmpty() }.joinToString(" · ")
    Row(Modifier.fillMaxWidth().height(TvSpec.requestRow).then(if (focused) Modifier else Modifier.background(Theme.area, smoothRoundedShape(TvSpec.requestCorner))).alpha(if (row.busy) TvSpec.busy else 1f),
        verticalAlignment = Alignment.CenterVertically) {
        Row(Modifier.width(TvSpec.requestState).padding(start = TvSpec.requestInset, end = TvSpec.requestWords), Arrangement.spacedBy(TvSpec.requestWords), Alignment.CenterVertically) {
            Picture(session, row.imageUrl, row.kind, TvSpec.requestCover)
            Column {
                BasicText(row.title, style = TvType.requestTitle.copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (line.isNotEmpty()) BasicText(line, Modifier.alpha(TvSpec.quiet), TvType.meta.copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Row(Modifier.weight(1f).padding(end = TvSpec.requestTrailing), Arrangement.spacedBy(TvSpec.requestDotGap), Alignment.CenterVertically) {
            Box(Modifier.size(TvSpec.markDot).background(if (focused && row.status is RequestStatus.Available) ink else row.status.tone, CircleShape))
            BasicText(requestWords(row), Modifier.weight(1f), TvType.meta.digits().copy(color = ink), maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (row.busy) SwiftlySpinner(color = ink, diameter = TvSpec.menuGlyph.value)
            else if (action != null) BasicText(action, style = TvType.capsule.copy(color = ink), maxLines = 1, softWrap = false)
        }
    }
}

@Composable
private fun Picture(session: MusicSession, url: String?, kind: OutsideKind, side: Dp) {
    val artist = kind == OutsideKind.ARTIST
    Cover(session.lent(url)?.small, Modifier.size(side).clip(if (artist) CircleShape else smoothRoundedShape(TvSpec.requestCoverCorner)), glyph = if (artist) Glyph.Person else Glyph.Waveform)
}

@Composable
private fun Placeholder(under: Boolean) = TvLate {
    Column(Modifier.offset(TvSpec.requestLeft, if (under) TvSpec.requestTopUnder else TvSpec.requestTop), Arrangement.spacedBy(TvSpec.requestGap)) {
        repeat(TvSpec.requestShapes) { SwiftlySkeleton(Modifier.size(TvSpec.requestWidth, TvSpec.requestRow), TvSpec.requestCorner.value) }
    }
}

// It has arrived

/**
 * **"Falter ist da"**: for a moment at the bottom right, one after the other. It takes no focus and never stands over the player; what arrives
 * meanwhile waits for it to close.
 */
@Composable
internal fun TvArrival(session: MusicSession, front: Boolean, modifier: Modifier) {
    val arrival = if (front && session.requestsOn) session.requests.view.arrivals.firstOrNull() else null
    // The last one stays drawn on its way out.
    var last by remember { mutableStateOf<RequestArrival?>(null) }
    LaunchedEffect(arrival) {
        if (arrival == null) return@LaunchedEffect
        last = arrival
        delay(TvSpec.ARRIVAL_MS)
        session.requests.send(RequestsIntent.DismissArrival(arrival.key))
    }
    val share by animateFloatAsState(if (arrival != null) 1f else 0f, Motion.change(), label = "arrival")
    val card = arrival ?: last ?: return
    if (arrival == null && share == 0f) return
    Row(modifier.padding(end = TvSpec.edge, bottom = TvSpec.arrivalBottom).graphicsLayer { alpha = share }.size(TvSpec.arrivalWidth, TvSpec.arrivalHeight).background(Theme.area, smoothRoundedShape(TvSpec.arrivalCorner))
            .padding(horizontal = TvSpec.arrivalInset).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }, Arrangement.spacedBy(TvSpec.arrivalWords), Alignment.CenterVertically) {
        Picture(session, card.imageUrl ?: session.mine().firstOrNull { it.key == card.key }?.imageUrl, card.kind, TvSpec.arrivalCover)
        Column {
            BasicText(translated("%s ist da", card.title), style = TvType.disc, maxLines = 1, overflow = TextOverflow.Ellipsis)
            BasicText(translated("Deine Anfrage"), style = TvType.time.copy(color = Theme.fontQuiet), maxLines = 1)
        }
    }
}
