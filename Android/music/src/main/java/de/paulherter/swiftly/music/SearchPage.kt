package de.paulherter.swiftly.music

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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyChip
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.EntityKind
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.music.core.OutsideItem
import de.paulherter.swiftly.music.core.OutsideKind
import de.paulherter.swiftly.music.core.RequestsIntent
import de.paulherter.swiftly.music.core.ResultsView
import de.paulherter.swiftly.music.core.SearchIntent
import de.paulherter.swiftly.music.core.SearchKind
import de.paulherter.swiftly.music.core.SearchScreen
import de.paulherter.swiftly.music.core.SearchView
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay

private val GenreGap = 13.dp
/** The column of the glyphs in front of the last searches. */
private val RecentGlyphs = 20.dp
/** The cross's touch field reaches this far past its ink. */
private val CrossReach = 15.dp

/** What the page asks for once the server answers; null: there is nothing to wait for. */
internal fun asksFor(view: SearchView): SearchIntent? = when (val screen = view.screen) {
    is SearchScreen.Failed, is SearchScreen.Offline -> SearchIntent.Retry
    is SearchScreen.Idle -> SearchIntent.Load.takeIf { screen.genres.isEmpty() && view.outage != null }
    else -> null
}

/** The search asks again once the server is back. */
@Composable
internal fun FollowSearch(session: MusicSession, front: Boolean = true) {
    val model = session.search
    val screen = model.view.screen
    val loaded = screen is SearchScreen.Results || screen is SearchScreen.NoResults || screen is SearchScreen.Idle && screen.genres.isNotEmpty()
    FollowServer(session, null, loaded, asksFor(model.view) != null, front) { asksFor(model.view)?.let(model::send) }
}

/** **The search** (iOS `MusicSearchScreen`): what was searched last and the genres; while typing the hits, by kind. The field floats over the bar ([SearchFieldHost]). */
@Composable
fun SearchPage(shell: Shell) {
    val model = shell.session.search
    val view = model.view
    val screen = view.screen
    val list = rememberLazyListState()
    val focus = LocalFocusManager.current
    val outage = rememberOutage(view.outage.takeIf { screen is SearchScreen.Idle }, shell.wide)
    OutageInSight(list, outage?.text)
    FollowSearch(shell.session)
    TopAgain(shell.navigation) { list.animateScrollToItem(0) }
    LaunchedEffect(Unit) { MusicProof["MusicProofSearch"]?.let(shell::search) }
    LaunchedEffect(list.isScrollInProgress) { if (list.isScrollInProgress) focus.clearFocus() }
    // Old hits stay while new ones are fetched, and step back only when that takes a moment.
    var waits by remember { mutableStateOf(false) }
    LaunchedEffect(screen is SearchScreen.Searching) { waits = false; if (screen is SearchScreen.Searching) { delay(DIM_AFTER_MS); waits = true } }
    // Nothing found: nothing to filter either. A chosen capsule stays all the same, it is the way back to the other hits.
    val chips = view.chips.isNotEmpty() && !(screen is SearchScreen.NoResults && view.selected == null) && (screen !is SearchScreen.Idle || shell.navigation.searchText.isNotEmpty())
    // The phone's light has the colour of the first genre, the tablet's that of the hits, before them Start's.
    var genre by remember { mutableStateOf<Color?>(null) }
    LaunchedEffect(screen) { (screen as? SearchScreen.Idle)?.genres?.firstOrNull()?.let { genre = GenreLook.color(it.name) } }
    val tone = genre.takeIf { !shell.wide }
    val hits = (screen as? SearchScreen.Results)?.results ?: (screen as? SearchScreen.Searching)?.previous
    val covers = if (!shell.wide) emptyList() else if (hits == null) glowCovers(shell.session.rails)
        else listOfNotNull(hits.top?.row?.let { glowCover(it.tintKey, it.images) }) + hits.albums.take(4).mapNotNull { glowCover(it.tintKey, it.images) }
    Box(Modifier.fillMaxSize()) {
        TabPage(translated("Suche"), list.travel(), wideTitle = false, trailing = { ProfileButton(shell) }, below = {
            if (chips) ChipLine(Modifier.padding(top = TabHead.chips).pastEdge(Theme.edgeSpacing)) {
                for (chip in view.chips) SwiftlyChip(chip.label, { model.send(chip.kind?.let { SearchIntent.ToggleKind(it) } ?: SearchIntent.ClearKind) }, selected = chip.selected)
            }
        }) { top -> CoverGlow(shell.session, covers, list.travel(GLOW_END), tone) {
            val room = if (shell.wide) shell.clearance else shell.clearance + SwiftlyTokens.Size.controlHeight.dp + SwiftlyTokens.Spacing.md.dp
            LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(top = if (shell.wide) top else top + TabHead.contentGap, bottom = room)) {
                view.note?.let { note ->
                    item("note") { BasicText(note, Modifier.padding(horizontal = Theme.edgeSpacing, vertical = SwiftlyTokens.Spacing.sm.dp), swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet)) }
                }
                // The tablet's page has no title: its chips go up with the hits.
                if (shell.wide && chips) item("chips") {
                    Row(Modifier.padding(horizontal = Theme.edgeSpacing).padding(bottom = SwiftlyTokens.Spacing.xl.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) {
                        for (chip in view.chips) SwiftlyChip(chip.label, { model.send(chip.kind?.let { SearchIntent.ToggleKind(it) } ?: SearchIntent.ClearKind) }, selected = chip.selected)
                    }
                }
                outage?.let { item("outage") { OutageHint(shell.session, it, Modifier.outageRoom(shell.wide)) { model.send(SearchIntent.Load) } } }
                when (screen) {
                    is SearchScreen.Idle -> idle(shell, screen) { term -> shell.navigation.searchText = term; model.send(SearchIntent.TapRecent(term)); focus.clearFocus() }
                    is SearchScreen.Searching -> screen.previous.let { if (it != null) results(shell, it, view, if (waits) DIMMED else 1f, focus::clearFocus) else item("loading") { RowsSkeleton() } }
                    is SearchScreen.Results -> results(shell, screen.results, view, 1f, focus::clearFocus)
                    is SearchScreen.NoResults -> item("none") { InlineStatus(SwiftlyStatusMode.Empty, screen.title, translated("Zu „%s“ gibt es hier nichts.", screen.term), Glyph.Magnifier) }
                    is SearchScreen.Failed -> item("failed") { ServerStatus(shell, screen.message, screen.retryLabel) { model.send(SearchIntent.Retry) } }
                    is SearchScreen.Offline -> item("offline") {
                        InlineStatus(SwiftlyStatusMode.Offline, offlineTitle(shell.session.online, screen.title), symbol = offlineGlyph(shell.session.online, shell.wide), action = screen.retryLabel) { model.send(SearchIntent.Retry) }
                    }
                }
            }
        } }
        NoticeToast(view.notice) { model.send(SearchIntent.DismissNotice) }
    }
}

private const val DIM_AFTER_MS = 200L
private const val DIMMED = 0.5f

private fun LazyListScope.idle(shell: Shell, screen: SearchScreen.Idle, again: (String) -> Unit) {
    val model = shell.session.search
    if (screen.recents.isNotEmpty()) {
        item("recents-title") {
            Row(Modifier.fillMaxWidth().padding(start = Theme.edgeSpacing), verticalAlignment = Alignment.CenterVertically) {
                Heading(screen.recentsTitle, Modifier.weight(1f))
                Box(Modifier.tap { model.send(SearchIntent.ClearRecents) }.heightIn(min = SwiftlyTokens.Size.controlHeight.dp).padding(horizontal = Theme.edgeSpacing), contentAlignment = Alignment.Center) {
                    BasicText(screen.clearLabel, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet))
                }
            }
        }
        if (shell.wide) item("recents") { WideRecents(screen.recents, again) { model.send(SearchIntent.RemoveRecent(it)) } }
        else items(screen.recents, key = { "recent-$it" }) { term ->
            val forget = { model.send(SearchIntent.RemoveRecent(term)) }
            SwipeRow(right = null, left = Swipe(Glyph.MinusCircle, translated("Entfernen"), Theme.error, forget)) {
                Row(Modifier.fillMaxWidth().rowTap { again(term) }.heightIn(min = SwiftlyTokens.Size.controlHeight.dp).padding(start = Theme.edgeSpacing, end = Theme.edgeSpacing - CrossReach), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
                    Box(Modifier.width(RecentGlyphs), contentAlignment = Alignment.Center) { Symbol(Glyph.History, 17.dp, color = Theme.fontQuiet) }
                    BasicText(term, Modifier.weight(1f), swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    GlyphButton(Glyph.Cross, translated("Entfernen"), 14.dp, Theme.fontVeryQuiet, action = forget)
                }
            }
        }
    }
    item("asked") { RecentlyAsked(shell) }
    if (screen.genres.isNotEmpty() || screen.genresLoading) {
        val columns = if (shell.wide) WIDE_COLUMNS else 2
        item("genres-title") { Heading(screen.genresTitle, Modifier.padding(horizontal = Theme.edgeSpacing).padding(top = if (screen.recents.isEmpty()) 0.dp else SwiftlyTokens.Spacing.lg.dp, bottom = SwiftlyTokens.Spacing.md.dp)) }
        if (screen.genres.isEmpty()) item("genres-loading") {
            GridRows(List(6) { it }, columns, GenreGap) { SwiftlySkeleton(Modifier.fillMaxWidth().height(GenreHeight), SwiftlyCorner.card, Theme.groupsArea) }
        }
        items(screen.genres.chunked(columns), key = { "genres-${it.first().name}" }) { row ->
            GridRow(row, columns, GenreGap) { genre -> GenreCard(genre.name, genre.images) { shell.open(MusicRoute.Genre(genre.name)) } }
        }
    } else if (screen.recents.isEmpty()) item("hint") {
        Column(Modifier.fillMaxWidth().padding(top = (SwiftlyTokens.Spacing.xl * 3).dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), Alignment.CenterHorizontally) {
            Symbol(Glyph.Magnifier, 44.dp, color = Theme.font)
            BasicText(translated("Künstler, Alben und Songs durchsuchen"), Modifier.padding(horizontal = Theme.edgeSpacing),
                      swiftlyText(SwiftlyTokens.TypeScale.bodyDefault).copy(color = Theme.fontQuiet, textAlign = TextAlign.Center))
        }
    }
}

private const val WIDE_COLUMNS = 4

@Composable
fun Heading(title: String, modifier: Modifier = Modifier) =
    BasicText(title, modifier.asHeading(), swiftlyText(SwiftlyTokens.TypeScale.headingRail).copy(color = Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)

@Composable
private fun <T> GridRows(items: List<T>, columns: Int, gap: Dp, cell: @Composable (T) -> Unit) = Column { for (row in items.chunked(columns)) GridRow(row, columns, gap, cell) }

/** One line of a grid inside a list. */
@Composable
fun <T> GridRow(row: List<T>, columns: Int, gap: Dp, cell: @Composable (T) -> Unit) =
    Row(Modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing).padding(bottom = gap), Arrangement.spacedBy(gap)) {
        for (item in row) Box(Modifier.weight(1f)) { cell(item) }
        repeat(columns - row.size) { Box(Modifier.weight(1f)) }
    }

private fun LazyListScope.results(shell: Shell, hits: ResultsView, view: SearchView, alpha: Float, leave: () -> Unit) {
    val model = shell.session.search
    val open = { row: EntityRow ->
        leave()
        model.send(SearchIntent.Submit)
        if (row.kind == EntityKind.SONG) model.send(SearchIntent.PlaySong(row.id)) else shell.openOrPlay(row.route, row.trackCount, row.title)
    }
    val deeds = { row: EntityRow ->
        SongDeeds(next = { model.send(SearchIntent.SongPlayNext(row.id)) }, last = { model.send(SearchIntent.SongAddToQueue(row.id)) }, mix = { model.send(SearchIntent.SongMix(row.id)) },
            heart = { model.send(SearchIntent.ToggleFavourite(row.id)) }, load = { model.send(SearchIntent.DownloadSong(row.id)) }, unload = { model.send(SearchIntent.RemoveSongDownload(row.id)) })
    }
    fun section(place: String, title: String, rows: List<EntityRow>) {
        if (rows.isEmpty()) return
        if (title.isNotEmpty()) item("$place-title") {
            Heading(title, Modifier.alpha(alpha).padding(horizontal = Theme.edgeSpacing).padding(top = SwiftlyTokens.Spacing.lg.dp, bottom = SwiftlyTokens.Spacing.xs.dp))
        }
        items(rows, key = { "$place-${it.key}" }) { row ->
            Box(Modifier.alpha(alpha)) { if (row.kind == EntityKind.SONG) SongLine(shell, row, deeds(row)) { open(row) } else CompositionLocalProvider(LocalZoomRow provides place) { EntityListRow(shell, row) { open(row) } } }
        }
    }
    fun label(kind: SearchKind) = view.chips.firstOrNull { it.kind == kind }?.label.orEmpty()
    if (shell.wide) wideHits(shell, hits, ::label, alpha, deeds, open)
    else {
        hits.top?.let { top -> section("top", top.title, listOf(if (top.row.kind == EntityKind.ARTIST) top.row.copy(line = translated("Künstler")) else top.row)) }
        section("songs", label(SearchKind.SONGS), hits.songs)
        section("albums", label(SearchKind.ALBUMS), hits.albums)
        section("artists", label(SearchKind.ARTISTS), hits.artists)
        section("playlists", label(SearchKind.PLAYLISTS), hits.playlists)
    }
    // What the library lacks, only where the server takes requests.
    val outside = if (shell.session.requestsOn) RequestsProof.outside(hits.outside) else emptyList()
    val (artists, titles) = outside.partition { it.kind == OutsideKind.ARTIST }
    if (titles.isNotEmpty()) item("outside") { OutsideRail(shell, hits.outsideTitle.ifEmpty { translated("Nicht in deiner Bibliothek") }, titles, alpha, leave) }
    if (artists.isNotEmpty()) item("outside-artists") { OutsideRail(shell, translated("Künstler, die noch fehlen"), artists, alpha, leave) }
    // The chosen capsule has no hits, the other kinds do.
    if (hits.top == null && hits.songs.isEmpty() && hits.albums.isEmpty() && hits.artists.isEmpty() && hits.playlists.isEmpty() && outside.isEmpty())
        item("nothing") { InlineStatus(SwiftlyStatusMode.Empty, translated("Nichts gefunden"), symbol = Glyph.Magnifier) }
}

@Composable
private fun OutsideRail(shell: Shell, title: String, items: List<OutsideItem>, alpha: Float, leave: () -> Unit) = Box(Modifier.alpha(alpha).padding(top = SwiftlyTokens.Spacing.lg.dp)) {
    ContentRail(title) {
        items(items, key = { it.key }) { item ->
            OutsideTile(shell, item.key, item.title, item.line, item.imageUrl, round = item.kind == OutsideKind.ARTIST) {
                leave()
                shell.session.search.send(SearchIntent.Submit)
                // A song has no page of its own: a tap asks for it.
                val page = outsideRoute(item.key)
                if (page != null) shell.open(page) else if (shell.session.asked(item.key)?.canRequest != false) shell.session.requests.send(RequestsIntent.Request(item.key))
            }
        }
    }
}
