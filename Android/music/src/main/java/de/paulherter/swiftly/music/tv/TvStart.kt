@file:OptIn(ExperimentalFoundationApi::class)

package de.paulherter.swiftly.music.tv

import androidx.compose.animation.Crossfade
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.FollowStart
import de.paulherter.swiftly.music.HeartColors
import de.paulherter.swiftly.music.MusicProof
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.color
import de.paulherter.swiftly.music.core.RailKind
import de.paulherter.swiftly.music.core.RailsPart
import de.paulherter.swiftly.music.core.StartIntent
import de.paulherter.swiftly.music.core.StartStatus
import de.paulherter.swiftly.music.full
import de.paulherter.swiftly.music.glowCover
import de.paulherter.swiftly.music.large
import de.paulherter.swiftly.music.offlineGlyph
import de.paulherter.swiftly.music.offlineTitle
import de.paulherter.swiftly.music.small
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** One row of Start: "Weiterhören" (the core's start grid) or a rail of the core. [all]: the longer list behind it. */
internal class TvStartRow(val id: String, val title: String, val entries: List<TvEntry>, val all: MusicRoute?) {
    /** "Weiterhören" stands as cards, three in a row; every other row is a strip of tiles. */
    val cards: Boolean get() = id == GRID
    /** From its heading to the next one. */
    val height: Dp get() = if (!cards) TvSpec.railPitch else if (entries.size > TvSpec.cardColumns) TvSpec.cardsBlock else TvSpec.cardsBlock - TvSpec.cardHeight - TvSpec.cardRowGap

    companion object { const val GRID = "grid" }
}

/** "Weiterhören". The core's grid knows no picture of a mix, the rail "Deine Mixe" does. */
internal fun gridEntries(part: RailsPart): List<TvEntry> {
    val mixes = part.rails.firstOrNull { it.kind is RailKind.Mixes }?.tiles.orEmpty()
    return part.grid.take(TvSpec.cards).map { item ->
        val entry = TvEntry(item)
        val mix = if (entry.images != null) null else mixes.firstOrNull { it.target == item.target }
        if (mix == null) entry else entry.copy(images = mix.images, mosaic = mix.mosaic, tintKey = mix.tintKey)
    }
}

/** "Weiterhören" stands first, then the core's rails in the core's order. */
internal fun startRows(part: RailsPart): List<TvStartRow> = buildList {
    if (part.grid.isNotEmpty()) add(TvStartRow(TvStartRow.GRID, translated("Weiterhören"), gridEntries(part), null))
    for (rail in part.rails) if (rail.tiles.isNotEmpty()) add(TvStartRow(rail.kind.toString(), rail.title, rail.tiles.map(::TvEntry), if (rail.tiles.size > ALL_FROM) longer(rail.kind)?.takeIf { it.onTv } else null))
}

private const val ALL_FROM = 3

/** Which rails have a longer list: the iPhone's rule. */
private fun longer(kind: RailKind): MusicRoute? = when (kind) {
    is RailKind.Added, is RailKind.Frequent, is RailKind.Playlists, is RailKind.Genres, is RailKind.Mixes, is RailKind.FavouriteAlbums, is RailKind.Unheard -> MusicRoute.Rail(kind)
    is RailKind.GenreAlbums -> MusicRoute.Genre(kind.name)
    else -> null
}

/**
 * **Start** (`MusicTVStart`): a fixed zone with the focused thing's name and cover, below it the rows, one at a time.
 * [mayTake]: false while the focus stands in the bar and belongs there.
 */
@Composable
internal fun TvStart(shell: Shell, places: TvPlaces, mayTake: () -> Boolean) {
    val session = shell.session
    val front = LocalTvFront.current
    val known = remember(session.rails) { startRows(session.rails) }
    val status = session.startStatus
    val whole = startWhole(session, known, (status as? StartStatus.Content)?.refreshing == true)
    val rows = if (whole) known else emptyList()
    val account = session.active
    FollowStart(session, front)
    fun entry(key: Any?): TvEntry? = (key as? TvMark)?.let { mark -> rows.firstOrNull { it.id == mark.row }?.entries?.firstOrNull { it.id == mark.tile } }
    var shown by remember { mutableStateOf<TvEntry?>(null) }
    // Follows the focus once it rests.
    LaunchedEffect(places.at, rows) {
        val next = entry(places.at) ?: return@LaunchedEffect
        if (shown != null) delay(TvSpec.PICK_MS)
        shown = next
    }
    // What the focus rests on can get its picture later: a mix, with the rail of the mixes.
    LaunchedEffect(rows) { entry(places.last)?.let { if (it.id == shown?.id) shown = it } }
    // The focused tile is not among the new ones: the first of its row takes the focus, which Android would give to the bar.
    val stood = remember(rows) { places.at as? TvMark }
    LaunchedEffect(rows) {
        if (!front || stood == null || stood.tile == TvMark.ALL || entry(stood) != null) return@LaunchedEffect
        val row = rows.firstOrNull { it.id == stood.row } ?: rows.firstOrNull() ?: return@LaunchedEffect
        places.take(TvMark(row.id, row.entries.first().id))
    }
    // The rows stay when the server does not answer; a short notice says why they are old.
    val play = LocalTvPlay.current
    val outdated = (status as? StartStatus.Content)?.outdated == true
    LaunchedEffect(outdated) { if (outdated && front) play.problem = translated("Der Server antwortet nicht.") }

    val retry = { session.send(StartIntent.Retry) }
    // The rows are there, or a page with one button.
    val face = when {
        rows.isNotEmpty() -> StartFace.Rows
        known.isNotEmpty() -> StartFace.Waits
        account?.expired == true || status is StartStatus.Empty || status is StartStatus.Offline || status is StartStatus.Failed -> StartFace.Status
        else -> StartFace.Waits
    }
    LaunchedEffect(front, face) {
        if (!front || face == StartFace.Waits || !(mayTake() || places.last == TvRetry)) return@LaunchedEffect
        if (face == StartFace.Status) return@LaunchedEffect places.take(TvRetry)
        val first = rows.first().let { TvMark(it.id, it.entries.first().id) }
        val last = places.last as? TvMark
        places.take(last?.takeIf { entry(it) != null || it.tile == TvMark.ALL } ?: first, first)
    }
    when (face) {
        StartFace.Rows -> {
            Hero(session, shown ?: rows.first().entries.first())
            Rows(shell, places, rows)
        }
        StartFace.Waits -> Placeholder()
        StartFace.Status -> when {
            account?.expired == true -> TvStatus(places, Glyph.Padlock, translated("Die Anmeldung ist abgelaufen"), translated("Melde dich neu an."), translated("Neu anmelden"), action = shell.signInAgain)
            status is StartStatus.Offline -> TvStatus(places, offlineGlyph(session.online), offlineTitle(session.online, status.title), null, status.retryLabel, action = retry)
            status is StartStatus.Failed -> TvStatus(places, Glyph.WlanDisruption, translated("Server ist abgetaucht"), status.message, status.retryLabel, action = retry)
            status is StartStatus.Empty -> TvStatus(places, Glyph.Waveform, status.title, null, translated("Neu laden")) { session.send(StartIntent.Refresh) }
            else -> Unit
        }
    }
}

private enum class StartFace { Rows, Status, Waits }

/**
 * **After the launch the rows come once and complete**: with their covers, which otherwise arrived one after the other. When only what was
 * played on this TV is known, the few cards of that wait for the server's answer too, but not for long. Never taken back.
 */
@Composable
private fun startWhole(session: MusicSession, known: List<TvStartRow>, refreshing: Boolean): Boolean {
    var whole by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val few = known.size == 1 && known[0].cards && known[0].entries.size < TvSpec.cards
    LaunchedEffect(known.isEmpty(), few && refreshing) {
        if (whole || known.isEmpty()) return@LaunchedEffect
        if (few && refreshing) delay(TvSpec.START_WAITS_MS)
        val covers = known.take(2).flatMap { row -> row.entries.take(TvSpec.cards + 1).mapNotNull { it.picture?.small } }
        // They go on loading when the wait is over.
        val coming = (covers + listOfNotNull(known.first().entries.first().picture?.large)).distinct().map { url -> scope.launch { session.covers.bitmap(url) } }
        withTimeoutOrNull(TvSpec.START_COVERS_MS) { coming.joinAll() }
        whole = true
    }
    return whole
}

@Composable
private fun Rows(shell: Shell, places: TvPlaces, rows: List<TvStartRow>) {
    val list = rememberLazyListState()
    LaunchedEffect(Unit) { MusicProof["MusicProofScroll"]?.toIntOrNull()?.let { list.scrollToItem(it) } }
    // The row with the focus stands at the top of its window, the last one too; the next one's heading shows under it. The list follows the
    // row and not the focused thing: between the two rows of cards it stands still.
    val row = (places.at as? TvMark)?.row
    LaunchedEffect(row) {
        val index = rows.indexOfFirst { it.id == row }
        if (index >= 0) list.animateScrollToItem(index)
    }
    CompositionLocalProvider(LocalBringIntoViewSpec provides Still) {
        LazyColumn(Modifier.padding(top = TvSpec.rowsTop).fillMaxSize(), list, PaddingValues(bottom = TvSpec.screenHeight - TvSpec.rowsTop - rows.last().height)) {
            items(rows, key = { it.id }) { one ->
                Box(Modifier.height(one.height)) {
                    BasicText(one.title, Modifier.padding(start = TvSpec.edge, top = TvSpec.railHeading).asHeading(), TvType.railTitle, maxLines = 1)
                    if (one.cards) Cards(shell, places, one, Modifier.padding(start = TvSpec.edge, top = TvSpec.railPictures))
                    else TvTiles(shell, places, one.id, one.entries, TvSpec.edge, TvSpec.edge, TvSpec.startTileGap, Modifier.padding(top = TvSpec.railPictures), tile = TvSpec.startTile, all = one.all?.let { route -> { shell.open(route) } })
                }
            }
        }
    }
}

/** The focused thing never moves the list. */
internal object Still : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float) = 0f
}

/**
 * The cards, three in a row. Left and right never leave them: the bar's avatar stands further right. All of them have one parent: what was just
 * played moves to the front, also from the second line, and keeps the focus on the way.
 */
@Composable
private fun Cards(shell: Shell, places: TvPlaces, row: TvStartRow, modifier: Modifier) {
    val lines = (row.entries.size + TvSpec.cardColumns - 1) / TvSpec.cardColumns
    Box(modifier.focusProperties { onExit = { if (requestedFocusDirection == FocusDirection.Left || requestedFocusDirection == FocusDirection.Right) cancelFocusChange() } }.focusGroup()
            .size((TvSpec.cardWidth + TvSpec.cardGap) * TvSpec.cardColumns - TvSpec.cardGap, (TvSpec.cardHeight + TvSpec.cardRowGap) * lines - TvSpec.cardRowGap)) {
        row.entries.forEachIndexed { at, entry ->
            key(entry.id) {
                Box(Modifier.offset((TvSpec.cardWidth + TvSpec.cardGap) * (at % TvSpec.cardColumns), (TvSpec.cardHeight + TvSpec.cardRowGap) * (at / TvSpec.cardColumns))) { Card(shell, places, TvMark(row.id, entry.id), entry) }
            }
        }
    }
}

/** **A card of "Weiterhören"**: the cover at the left, name and line beside it. */
@Composable
private fun Card(shell: Shell, places: TvPlaces, key: TvMark, entry: TvEntry) {
    val play = LocalTvPlay.current
    TvPress(places, key, { play.press(shell, entry) }, label = listOfNotNull(entry.title, entry.line).filter { it.isNotEmpty() }.joinToString(), play = { play.play(entry.target) },
            menu = LocalTvOver.current.beside(entry.collection?.let { { shell.tileRows(entry) } })) { focused ->
        val shape = smoothRoundedShape(SwiftlyTvLook.card.dp)
        Row(Modifier.size(TvSpec.cardWidth, TvSpec.cardHeight).background(if (focused) FocusWhite else White.copy(alpha = SwiftlyTvLook.cardRest), shape).padding(start = TvSpec.cardInset, end = TvSpec.cardTrailing),
            Arrangement.spacedBy(TvSpec.cardWords), Alignment.CenterVertically) {
            TvPicture(entry, Modifier.size(TvSpec.cardCover).clip(if (entry.isArtist) CircleShape else smoothRoundedShape(SwiftlyTvLook.cardCover.dp)))
            Column(Modifier.weight(1f)) {
                BasicText(entry.title, style = TvType.cardTitle.copy(color = tvInk(focused)), maxLines = 1, overflow = TextOverflow.Ellipsis)
                entry.line?.takeIf { it.isNotEmpty() }?.let { BasicText(it, style = TvType.meta.copy(color = if (focused) Theme.reason.copy(alpha = TvSpec.cardLineFocused) else Theme.fontQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis) }
            }
        }
    }
}

/** **The focused thing, large**: its name and facts at the left, its cover at the right on its own soft colours. The tile says it all already. */
@Composable
private fun Hero(session: MusicSession, entry: TvEntry) = Box(Modifier.fillMaxSize().clearAndSetSemantics { }) {
    val art = remember { TvArt() }
    var tone by remember { mutableStateOf(Theme.reason) }
    LaunchedEffect(entry.target, entry.picture?.full) { art.load(session.covers, entry.picture?.full) }
    LaunchedEffect(entry.target, entry.tintKey, entry.picture) {
        tone = if (entry.isFavourites) darkTone(HeartColors[1], TvSpec.toneValue)
            else glowCover(entry.tintKey, entry.picture)?.let { session.tint(it) }?.let { darkTone(it.mini.color, TvSpec.toneValue) } ?: Theme.reason
    }
    TvSays(TvLook.Start(tone, art.ground.takeIf { !art.missing }))
    Crossfade(entry, animationSpec = Motion.change(), label = "hero") { one ->
        Box(Modifier.fillMaxSize()) {
            TvPicture(one, Modifier.offset(TvSpec.heroCoverLeft, TvSpec.heroCoverTop).size(TvSpec.heroCover).then(if (one.isArtist) Modifier.clip(CircleShape) else Modifier.softShadow(TvSpec.sleeveCorner).clip(smoothRoundedShape(TvSpec.sleeveCorner))), large = true)
            Box(Modifier.offset(TvSpec.edge, TvSpec.titleTop).size(TvSpec.wordsWidth, TvSpec.titleSlot), contentAlignment = Alignment.CenterStart) {
                BasicText(one.title, style = TvType.hero, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            BasicText(one.facts, Modifier.offset(TvSpec.edge, TvSpec.metaTop).width(TvSpec.wordsWidth), TvType.meta.copy(color = Theme.fontQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** Before the first answer: the shape of the zone and the first row, nothing to focus. */
@Composable
private fun Placeholder() = TvLate {
    TvBar(460.dp, 52.dp, Modifier.offset(TvSpec.edge, 232.dp))
    TvBar(260.dp, 26.dp, Modifier.offset(TvSpec.edge, 312.dp))
    SwiftlySkeleton(Modifier.offset(TvSpec.heroCoverLeft, TvSpec.heroCoverTop).size(TvSpec.heroCover), TvSpec.sleeveCorner.value)
    TvBar(240.dp, 32.dp, Modifier.offset(TvSpec.edge, 550.dp))
    Column(Modifier.offset(TvSpec.edge, TvSpec.rowsTop + TvSpec.railPictures), Arrangement.spacedBy(TvSpec.cardRowGap)) {
        repeat(TvSpec.cards / TvSpec.cardColumns) {
            Row(horizontalArrangement = Arrangement.spacedBy(TvSpec.cardGap)) { repeat(TvSpec.cardColumns) { SwiftlySkeleton(Modifier.size(TvSpec.cardWidth, TvSpec.cardHeight), SwiftlyTvLook.card) } }
        }
    }
    TvBar(240.dp, 32.dp, Modifier.offset(TvSpec.edge, 550.dp + TvSpec.cardsBlock))
}
