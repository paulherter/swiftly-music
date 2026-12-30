package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.parts.SwiftlyChip
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.parts.SwiftlyStatusPage
import de.paulherter.swiftly.design.parts.SwiftlyTileBadgePlate
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPage
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPlayer
import de.paulherter.swiftly.music.core.OutsideAlbum
import de.paulherter.swiftly.music.core.OutsideAlbumScreen
import de.paulherter.swiftly.music.core.OutsideArtistScreen
import de.paulherter.swiftly.music.core.OutsideKind
import de.paulherter.swiftly.music.core.OutsideTrack
import de.paulherter.swiftly.music.core.RequestItemState
import de.paulherter.swiftly.music.core.RequestLists
import de.paulherter.swiftly.music.core.RequestRow
import de.paulherter.swiftly.music.core.RequestStatus
import de.paulherter.swiftly.music.core.RequestsAvailability
import de.paulherter.swiftly.music.core.RequestsIntent
import de.paulherter.swiftly.music.core.RequestsPart
import de.paulherter.swiftly.music.core.SearchIntent
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

// Asking the server for music it does not have (iOS `Holen`): what was asked for, what waits for a yes, and the pages of an album or an
// artist from outside. The core knows every state by its key; without a server that takes requests none of this shows.

fun MusicSession.asked(key: String): RequestItemState? = requests.view.states.firstOrNull { it.key == key }

/** The lists; a server that takes no requests has none, and is not waited for. */
internal val RequestsPart.shown: RequestLists
    get() = lists.takeIf { it !is RequestLists.Loading || availability !is RequestsAvailability.Off } ?: RequestLists.Loaded(emptyList(), emptyList())

internal fun MusicSession.mine(): List<RequestRow> = (requests.view.lists as? RequestLists.Loaded)?.mine.orEmpty()

/** The sign-in a picture of the requests service needs. */
@Composable
internal fun MusicSession.lendsAccess(url: String?, auth: String? = null) {
    val part = requests.view
    val own = auth ?: part.imageAuth.takeIf { part.imageBase?.let { base -> url?.startsWith(base) } == true }
    remember(url, own) { PictureAccess.lend(url, own) }
}

internal val RequestStatus.tone: Color
    get() = when (this) {
        is RequestStatus.Idle, is RequestStatus.Available -> Theme.font
        is RequestStatus.Pending, is RequestStatus.Sending, is RequestStatus.Approved, is RequestStatus.AskedByOther, is RequestStatus.QuotaReached -> Theme.warning
        is RequestStatus.Processing, is RequestStatus.PartiallyAvailable -> Theme.accent
        is RequestStatus.Declined, is RequestStatus.Failed -> Theme.error
    }

/** The one short word on a tile. */
internal val RequestStatus.word: String?
    get() = when (this) {
        is RequestStatus.Idle, is RequestStatus.QuotaReached -> null
        is RequestStatus.Sending, is RequestStatus.Approved, is RequestStatus.AskedByOther -> translated("angefragt")
        is RequestStatus.Pending -> translated("wartet")
        is RequestStatus.Processing, is RequestStatus.PartiallyAvailable -> translated("lädt")
        is RequestStatus.Available -> translated("fertig")
        is RequestStatus.Declined -> translated("abgelehnt")
        is RequestStatus.Failed -> translated("fehlgeschlagen")
    }

/** Something that is not in the library: a tile like the others, with the state of its request on it. [known]: the state where the caller has it already. */
@Composable
fun OutsideTile(shell: Shell, key: String, title: String, line: String?, imageUrl: String?, round: Boolean = false, auth: String? = null, side: Dp = tileSide(shell.wide), known: RequestStatus? = null, open: () -> Unit) {
    shell.session.lendsAccess(imageUrl, auth)
    val requests = shell.session.requests
    val haptics = LocalSwiftlyHaptics.current
    val status = known ?: shell.session.asked(key)?.status
    val page = outsideRoute(key)
    Box {
        AlbumTile(title, line, shell.wide, round = round, side = side, said = status?.word, into = page, open = open) {
            Cover(imageUrl, Modifier.fillMaxSize(), glyph = if (round) Glyph.Person else Glyph.Waveform)
        }
        // An artist has no mark. A second tap asks nothing: the core has it as sent at once.
        if (!round && plusAsks(shell.wide, status)) Box(Modifier.semantics { contentDescription = requests.view.requestLabel + ", " + title }
            .tap { haptics.tap(SwiftlyHaptics.Weight.Light); requests.send(RequestsIntent.Request(key)) }
            .sizeIn(minWidth = SwiftlyTokens.Size.controlHeight.dp, minHeight = SwiftlyTokens.Size.controlHeight.dp)) { RequestMark(status) }
        else if (!round) Box(Modifier.goesWith(page)) { RequestMark(status) }
    }
}

/** On the tablet the plus itself asks, without the page; on the phone it only says that one can (iOS `OutsideTile`). */
internal fun plusAsks(wide: Boolean, status: RequestStatus?): Boolean = wide && (status == null || status is RequestStatus.Idle)

/** Where the request stands, in the tile's upper corner; a plus while nothing was asked for. */
@Composable
private fun RequestMark(status: RequestStatus?) = SwiftlyTileBadgePlate(1f, Modifier.padding(6.dp)) {
    val word = status?.word
    if (word == null) Symbol(Glyph.Plus, 13.dp, color = Theme.font) else RequestTag(status, word)
}

/** A dot, the word, how far it is. */
@Composable
private fun RequestTag(status: RequestStatus, word: String, percent: Int? = null) =
    Row(horizontalArrangement = Arrangement.spacedBy(SwiftlyTokens.Spacing.xs.dp), verticalAlignment = Alignment.CenterVertically) {
        val style = swiftlyText(SwiftlyTokens.TypeScale.captionStrong)
        Box(Modifier.size(6.dp).background(status.tone, CircleShape))
        BasicText(word, style = style.copy(color = Theme.font), maxLines = 1)
        percent?.let { BasicText("$it %", style = style.copy(color = Theme.fontQuiet, fontFeatureSettings = "tnum"), maxLines = 1) }
    }

@Composable
private fun RequestLine(shell: Shell, row: RequestRow, modifier: Modifier = Modifier, tag: Boolean = true) {
    shell.session.lendsAccess(row.imageUrl)
    val artist = row.kind == OutsideKind.ARTIST
    EntityLine(row.title, row.line, modifier.alpha(if (row.busy) BUSY else 1f), end = {
        if (tag) Box(Modifier.padding(end = Theme.edgeSpacing)) { RequestTag(row.status, row.label, row.percent?.toInt()) }
    }) { Cover(row.imageUrl, it.opensInto(outsideRoute(row.key), if (artist) Rows.entityCover.value / 2 else SwiftlyTokens.Radius.thumb).clip(if (artist) CircleShape else smoothRoundedShape(SwiftlyTokens.Radius.thumb.dp)), glyph = if (artist) Glyph.Person else Glyph.Waveform) }
}

private const val BUSY = 0.5f

private fun LazyListScope.lists(shell: Shell, lists: RequestLists, loaded: LazyListScope.(RequestLists.Loaded) -> Unit) = when (lists) {
    is RequestLists.Loading -> item("loading") { RowsSkeleton() }
    is RequestLists.Error -> item("error") { ServerStatus(shell, lists.message, lists.retryLabel) { shell.session.requests.send(RequestsIntent.Refresh) } }
    is RequestLists.Loaded -> loaded(lists)
}

/** A page with nothing on it says so in its middle, as "Geladen" does. [top], [bottom]: what the list keeps free over and under its rows. */
@Composable
private fun LazyItemScope.NothingAsked(title: String, symbol: Glyph, top: Dp, bottom: Dp, text: String? = null) =
    Box(Modifier.fillParentMaxHeight().fillMaxWidth().padding(top = (bottom - top).coerceAtLeast(0.dp), bottom = (top - bottom).coerceAtLeast(0.dp))) { SwiftlyStatusPage(SwiftlyStatusMode.Empty, symbol = slot(symbol), title = title, text = text) }

/** **Anfragen**: what this account asked for; who may decide finds what waits on top. */
@Composable
fun FetchingPage(shell: Shell) {
    if (shell.wide) return WideRequestsPage(shell, waits = false)
    val requests = shell.session.requests
    val part = requests.view
    val list = rememberLazyListState()
    FollowRequests(shell)
    Box(Modifier.fillMaxSize()) {
        SubPage(translated("Anfragen (Bereich)"), list.travel(), shell::back) { top ->
            LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(top = top, bottom = shell.clearance)) {
                lists(shell, part.shown) { (mine, waiting) ->
                    if (waiting.isNotEmpty()) item("approvals") {
                        EntityLine(translated("Verwaltung"), translated("%d wartet auf Freigabe", waiting.size.toLong()), Modifier.rowTap { shell.open(MusicRoute.Approvals) }) { modifier ->
                            Box(modifier.clip(smoothRoundedShape(SwiftlyTokens.Radius.thumb.dp)).background(Theme.area), contentAlignment = Alignment.Center) { Symbol(Glyph.Checkmark, 24.dp, color = Theme.font) }
                        }
                    }
                    if (mine.isEmpty() && waiting.isEmpty()) item("empty") { NothingAsked(translated("Hier ist noch nichts"), Glyph.Magnifier, top, shell.clearance) }
                    items(mine, key = { it.id }) { MineRow(shell, it) }
                }
            }
        }
        NoticeToast(part.notice) { requests.send(RequestsIntent.DismissNotice) }
    }
}

@Composable
private fun MineRow(shell: Shell, row: RequestRow) {
    val requests = shell.session.requests
    val page = outsideRoute(row.key)
    val run: (() -> Unit)? = if (page != null) outOf(page) { shell.open(page) } else if (row.canRetry) ({ requests.send(RequestsIntent.Request(row.key)) }) else null
    val withdraw = if (row.canWithdraw && !row.busy) Swipe(Glyph.Undo, requests.view.withdrawLabel, Theme.error) { requests.send(RequestsIntent.Withdraw(row.id)) } else null
    Column {
        SwipeRow(right = null, left = withdraw) { RequestLine(shell, row, if (run != null) Modifier.rowTap(enabled = !row.busy, action = run) else Modifier) }
        // A song whose server gives whole albums: the way to look for its album.
        val album = row.albumSearch
        if (album != null) Box(Modifier.alpha(if (row.busy) BUSY else 1f).underWords()) {
            SwiftlyChip(album.label, { if (!row.busy) shell.searchFor(album.term) }, icon = slot(Glyph.Magnifier, 16f))
        }
    }
}

/** Under the words of a request: margin, cover, gap. */
private fun Modifier.underWords() = padding(start = Theme.edgeSpacing + Rows.entityCover + SwiftlyTokens.Spacing.md.dp, bottom = SwiftlyTokens.Spacing.lg.dp)

/** The search with a term typed in, over all kinds and without the keyboard: the hits are what one wants to see. */
private fun Shell.searchFor(term: String) {
    session.search.send(SearchIntent.ClearKind)
    navigation.root(Region.Search)
    search(term)
}

/** **Verwaltung**: what others asked for and waits for a yes or a no. */
@Composable
fun ApprovalsPage(shell: Shell) {
    if (shell.wide) return WideRequestsPage(shell, waits = true)
    val session = shell.session
    val requests = session.requests
    val part = requests.view
    val list = rememberLazyListState()
    FollowRequests(shell)
    Box(Modifier.fillMaxSize()) {
        SubPage(translated("Verwaltung"), list.travel(), shell::back) { top ->
            LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(top = top, bottom = shell.clearance)) {
                lists(shell, part.shown) { (_, waiting) ->
                    if (waiting.isEmpty()) item("empty") { NothingAsked(translated("Alles erledigt"), Glyph.Checkmark, top, shell.clearance, translated("Gerade wartet keine Anfrage.")) }
                    items(waiting, key = { it.id }) { row ->
                        Column {
                            RequestLine(shell, row, tag = false)
                            if (row.canDecide) Row(Modifier.alpha(if (row.busy) BUSY else 1f).underWords(),
                                                   Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) {
                                SwiftlyChip(part.approveLabel, { if (!row.busy) requests.send(RequestsIntent.Approve(row.id)) }, icon = slot(Glyph.Checkmark, 16f))
                                // A no cannot be taken back, and the two stand close together: asked first.
                                SwiftlyChip(part.declineLabel, {
                                    if (!row.busy) session.question = Question(translated("Anfrage ablehnen?"), translated("Wer sie gestellt hat, sieht nur „Abgelehnt“."), part.declineLabel, "xmark") {
                                        requests.send(RequestsIntent.Decline(row.id, null))
                                    }
                                }, icon = slot(Glyph.Cross, 16f))
                            }
                        }
                    }
                }
            }
        }
        NoticeToast(part.notice) { requests.send(RequestsIntent.DismissNotice) }
    }
}

/** What was asked for last, on the search before anything is typed. */
@Composable
fun RecentlyAsked(shell: Shell) {
    val session = shell.session
    if (!session.requestsOn) return
    val lists = session.requests.view.lists as? RequestLists.Loaded ?: return
    if (lists.mine.isEmpty() && lists.waiting.isEmpty()) return
    Box(Modifier.padding(top = SwiftlyTokens.Spacing.lg.dp, bottom = SwiftlyTokens.Spacing.sm.dp)) {
        ContentRail(translated("Zuletzt angefragt"), { shell.open(MusicRoute.Fetching) }) {
            items(lists.mine.take(RECENT), key = { it.id }) { row ->
                OutsideTile(shell, row.key, row.title, row.line, row.imageUrl, round = row.kind == OutsideKind.ARTIST, side = if (shell.wide) tileSide(true) else RecentTile, known = row.status) {
                    shell.open(outsideRoute(row.key) ?: MusicRoute.Fetching)
                }
            }
        }
    }
}

/** A glance; the page behind "Alle" has the rest. */
private const val RECENT = 12
private val RecentTile = 104.dp

/** An album that is not in the library: its songs, and the way to get it. */
@Composable
fun OutsideAlbumPage(shell: Shell, key: String) {
    val session = shell.session
    val requests = session.requests
    FollowRequests(shell)
    DisposableEffect(key) { requests.send(RequestsIntent.OpenAlbum(key)); onDispose { requests.send(RequestsIntent.CloseAlbum(key)) } }
    val list = rememberLazyListState()
    val now = requests.view.albums.firstOrNull { it.key == key }?.screen ?: OutsideAlbumScreen.Loading
    SleevePage(shell, (now as? OutsideAlbumScreen.Loaded)?.album?.title.orEmpty(), list) {
        when (val screen = now) {
            is OutsideAlbumScreen.Loading -> ContentSkeleton(shell.wide)
            is OutsideAlbumScreen.Error -> PageFailed(translated("Album nicht geladen"), screen.message, screen.retryLabel) { requests.send(RequestsIntent.RetryPage(key)) }
            is OutsideAlbumScreen.Loaded -> {
                val album = screen.album
                session.lendsAccess(album.imageUrl)
                val state = session.asked(album.key)
                // With the whole album on its way a single song is no question.
                val open = album.libraryId == null && state?.canRequest != false && state?.status !is RequestStatus.Sending
                val discs = album.tracks.map { it.disc }.distinct().size > 1
                val artist = album.artistKey?.let(::outsideRoute)
                val ask: @Composable () -> Unit = { AskFor(shell, album.key, translated("Album holen"), translated("Zum Album"), album.libraryId?.let { MusicRoute.Album(it) }) }
                val songs: LazyListScope.() -> Unit = {
                    itemsIndexed(album.tracks) { at, track ->
                        Column {
                            if (discs && track.disc != album.tracks.getOrNull(at - 1)?.disc) DiscHeading(translated("CD %s", track.disc.toString()), first = at == 0)
                            OutsideSong(shell, track, open)
                        }
                    }
                }
                CoverPageGround(session.covers, album.imageUrl, list.takeIf { !shell.wide })
                if (shell.wide) WideDetail(shell, WideHead(album.title, album.artist, album.facts, onLine = artist?.let { { shell.open(it) } }, actions = ask,
                                                           picture = { Cover(album.imageUrl, it, glyphSize = 72.dp) }), list, songs)
                else LazyColumn(Modifier.fillMaxSize().swiftlyRecedesForPlayer().swiftlyRecedesForPage(), list, PaddingValues(top = statusBar() + Sleeve.under, bottom = shell.clearance)) {
                    item("head") {
                        SleeveHead(album.title, album.artist, album.facts, ask, artist?.let { { shell.open(it) } }) { Cover(album.imageUrl, it, glyphSize = Sleeve.glyph()) }
                    }
                    songs()
                }
            }
        }
    }
    NoticeToast(requests.view.notice) { requests.send(RequestsIntent.DismissNotice) }
}

internal val OutsideAlbum.facts: String
    get() = listOfNotNull(kindLabel, year?.toString(), if (tracks.isEmpty()) null else translated("%d Songs", tracks.size.toLong())).joinToString(" · ")

@Composable
private fun OutsideSong(shell: Shell, track: OutsideTrack, albumOpen: Boolean) {
    val quiet = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontVeryQuiet, fontFeatureSettings = "tnum")
    Row(Modifier.fillMaxWidth().heightIn(min = TrackMetric.row).padding(start = Theme.edgeSpacing), Arrangement.spacedBy(TrackMetric.gap), Alignment.CenterVertically) {
        Box(Modifier.width(TrackMetric.number), contentAlignment = Alignment.Center) { BasicText(track.index.toString(), style = quiet, maxLines = 1, softWrap = false) }
        BasicText(track.title, Modifier.weight(1f), swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
        track.duration?.let { BasicText(it, style = quiet, maxLines = 1) }
        val key = track.key
        val state = key?.let { shell.session.asked(it) }
        val status = state?.status
        when {
            track.inLibrary -> Box(Modifier.size(SwiftlyTokens.Size.controlHeight.dp).semantics { contentDescription = translated("In deiner Bibliothek") }, contentAlignment = Alignment.Center) {
                Symbol(Glyph.Checkmark, 13.dp, color = Theme.fontVeryQuiet)
            }
            key == null -> Box(Modifier.size(SwiftlyTokens.Size.controlHeight.dp))
            status != null && status !is RequestStatus.Idle -> Box(Modifier.heightIn(min = SwiftlyTokens.Size.controlHeight.dp).padding(end = Theme.edgeSpacing).then(
                if (state.canRequest) Modifier.tap { shell.session.requests.send(RequestsIntent.Request(key)) } else Modifier), contentAlignment = Alignment.Center) { RequestTag(status, status.word ?: state.label) }
            albumOpen -> GlyphButton(Glyph.Plus, track.title + ", " + shell.session.requests.view.requestLabel, 18.dp, Theme.fontQuiet) { shell.session.requests.send(RequestsIntent.Request(key)) }
            else -> Box(Modifier.size(SwiftlyTokens.Size.controlHeight.dp))
        }
    }
}

/** An artist who is not in the library: everything there is of them. */
@Composable
fun OutsideArtistPage(shell: Shell, key: String) {
    val session = shell.session
    val requests = session.requests
    FollowRequests(shell)
    DisposableEffect(key) { requests.send(RequestsIntent.OpenArtist(key)); onDispose { requests.send(RequestsIntent.CloseArtist(key)) } }
    val list = rememberLazyListState()
    val now = requests.view.artists.firstOrNull { it.key == key }?.screen ?: OutsideArtistScreen.Loading
    SleevePage(shell, (now as? OutsideArtistScreen.Loaded)?.artist?.name.orEmpty(), list) {
        when (val screen = now) {
            is OutsideArtistScreen.Loading -> ContentSkeleton(shell.wide, round = true, line = false)
            is OutsideArtistScreen.Error -> PageFailed(translated("Künstler nicht geladen"), screen.message, screen.retryLabel) { requests.send(RequestsIntent.RetryPage(key)) }
            is OutsideArtistScreen.Loaded -> {
                val artist = screen.artist
                session.lendsAccess(artist.imageUrl)
                val facts = if (artist.libraryId == null) translated("Noch nicht in deiner Bibliothek") else artist.line.orEmpty()
                val ask: @Composable () -> Unit = { AskFor(shell, artist.key, translated("Alle holen"), translated("Zum Künstler"), artist.libraryId?.let { MusicRoute.Artist(it) }) }
                val works: LazyListScope.() -> Unit = {
                    items(artist.sections, key = { it.title }) { section ->
                        Box(Modifier.padding(bottom = if (shell.wide) Theme.railsSpacing else 0.dp)) { ContentRail(section.title) {
                            items(section.items, key = { it.key }) { item ->
                                OutsideTile(shell, item.key, item.title, if (shell.wide) item.year?.toString() ?: item.line else item.line, item.imageUrl, round = item.kind == OutsideKind.ARTIST) { shell.open(outsideRoute(item.key)) }
                            }
                        } }
                    }
                }
                CoverPageGround(session.covers, artist.imageUrl, list.takeIf { !shell.wide })
                if (shell.wide) WideDetail(shell, WideHead(artist.name, null, facts, round = true, actions = ask,
                                                           picture = { Cover(artist.imageUrl, it, glyphSize = 72.dp, glyph = Glyph.Person) }), list, works)
                else LazyColumn(Modifier.fillMaxSize().swiftlyRecedesForPlayer().swiftlyRecedesForPage(), list, PaddingValues(top = statusBar() + Sleeve.under, bottom = shell.clearance), verticalArrangement = Arrangement.spacedBy(Theme.railsSpacing)) {
                    item("head") { SleeveHead(artist.name, null, facts, ask, round = true) { Cover(artist.imageUrl, it, glyphSize = Sleeve.glyph(), glyph = Glyph.Person) } }
                    works()
                }
            }
        }
    }
    NoticeToast(requests.view.notice) { requests.send(RequestsIntent.DismissNotice) }
}

/** The one big button for what is not there yet, and how its request stands; once it is there the way to it. */
@Composable
private fun AskFor(shell: Shell, key: String, ask: String, open: String, library: MusicRoute?) = Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp)) {
    val session = shell.session
    val requests = session.requests
    val state = session.asked(key)
    val status = state?.status ?: RequestStatus.Idle
    val primary = SwiftlyButtonStyle(SwiftlyButtonMode.Primary, loading = status is RequestStatus.Sending, look = ButtonLook)
    val send = { requests.send(RequestsIntent.Request(key)) }
    if (library != null) { SwiftlyButton(open, primary, { shell.open(library) }, Modifier.fillMaxWidth()); return@Column }
    when (status) {
        is RequestStatus.Idle, is RequestStatus.Sending -> SwiftlyButton(ask, primary, send, Modifier.fillMaxWidth(), enabled = status is RequestStatus.Idle)
        is RequestStatus.QuotaReached -> SwiftlyButton(ask, primary, {}, Modifier.fillMaxWidth(), enabled = false)
        is RequestStatus.Declined, is RequestStatus.Failed -> if (state?.canRequest != false) SwiftlyButton(translated("Nochmal anfragen"), primary, send, Modifier.fillMaxWidth())
        else -> session.mine().firstOrNull { it.key == key && it.canWithdraw }?.let { row ->
            SwiftlyButton(requests.view.withdrawLabel, SwiftlyButtonStyle(SwiftlyButtonMode.Secondary), { requests.send(RequestsIntent.Withdraw(row.id)) }, Modifier.fillMaxWidth(), enabled = !row.busy)
        }
    }
    if (state == null || status is RequestStatus.Idle || status is RequestStatus.Sending) return@Column
    val quiet = swiftlyText(SwiftlyTokens.TypeScale.captionDefault)
    if (status is RequestStatus.QuotaReached) BasicText(state.detail ?: state.label, style = quiet.copy(color = Theme.warning))
    else {
        RequestTag(status, state.label)
        state.detail?.let { BasicText(it, style = quiet.copy(color = Theme.fontQuiet)) }
    }
}
