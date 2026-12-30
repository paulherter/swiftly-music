package de.paulherter.swiftly.music

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonSize
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.parts.SwiftlyStatusPage
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPage
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPlayer
import de.paulherter.swiftly.music.core.AddSubject
import de.paulherter.swiftly.music.core.DownloadState
import de.paulherter.swiftly.music.core.EditState
import de.paulherter.swiftly.music.core.MusicService
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.music.core.SongRow
import de.paulherter.swiftly.music.core.TrackListHead
import de.paulherter.swiftly.music.core.TrackListIntent
import de.paulherter.swiftly.music.core.TrackListKind
import de.paulherter.swiftly.music.core.TrackListScreen
import de.paulherter.swiftly.music.core.TrackListView
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** **A list of songs** (iOS `TrackListScreen`): a playlist, Lieblingssongs, a mix, or everything an artist is heard for. */
@Composable
fun TrackListPage(shell: Shell, route: MusicRoute) {
    val session = shell.session
    val model = keptModel {
        when (route) {
            is MusicRoute.Playlist -> session.playlist(route.id)
            is MusicRoute.Mix -> session.mix(route.target)
            is MusicRoute.ArtistTop -> session.artistTop(route.id, route.name)
            else -> session.playlist(null)
        }
    }
    val playing = session.now.trackId
    LaunchedEffect(model, playing) { model.send(TrackListIntent.SetPlaying(playing)) }
    val view = model.view
    FollowServer(session, view.outage, view.screen is TrackListScreen.Loaded || view.screen is TrackListScreen.Empty, view.screen is TrackListScreen.Error) { model.send(TrackListIntent.Retry) }
    LaunchedEffect(view.edit) { if (view.edit == EditState.DELETED) shell.back() }
    var editing by rememberSaveable { mutableStateOf(false) }
    val menu = LocalMenu.current
    val page = TrackPage(shell, route, view, model::send, remember(model) { SongRemovals() }, edit = { editing = true })
    val list = rememberLazyListState()
    val state = view.screen
    // On the phone the editing and an empty list are pages with a header of their own.
    if (state is TrackListScreen.Loaded && editing && view.controls != null) EditPage(page, state) { editing = false }
    else if (state is TrackListScreen.Empty && !shell.wide) EmptyList(page, state)
    else SleevePage(shell, (state as? TrackListScreen.Loaded)?.head?.title.orEmpty(), list, trailing = {
        // An own playlist without songs can still be renamed or deleted.
        if (state is TrackListScreen.Empty && view.controls != null) GlyphButton(Glyph.More, translated("Mehr")) { menu(Menu(state.head.title, page.acts(emptyList()))) }
    }) {
        when (val screen = view.screen) {
            is TrackListScreen.Loading -> ContentSkeleton(shell.wide, over = route is MusicRoute.Mix || route is MusicRoute.ArtistTop, line = false, fields = page.fields)
            is TrackListScreen.Error -> PageFailed(translated(if (route is MusicRoute.Playlist) "Playlist nicht geladen" else "Songs nicht geladen"), screen.message, screen.retryLabel) { model.send(TrackListIntent.Retry) }
            is TrackListScreen.Empty -> SwiftlyStatusPage(SwiftlyStatusMode.Empty, symbol = slot(if (screen.head.kind == TrackListKind.FAVOURITES) Glyph.Heart else Glyph.Queue), title = screen.title)
            is TrackListScreen.Loaded -> Songs(page, screen, list)
        }
    }
    NoticeToast(view.notice) { model.send(TrackListIntent.DismissNotice) }
}

/** A list without songs on the phone (iOS `PageEmpty`): its title, what is missing, and how songs get here. */
@Composable
private fun EmptyList(page: TrackPage, screen: TrackListScreen.Empty) {
    val menu = LocalMenu.current
    val kind = screen.head.kind
    val own = page.view.controls != null
    val how = when {
        kind == TrackListKind.FAVOURITES -> translated("Tipp bei einem Song auf das Plus.")
        kind == TrackListKind.PLAYLIST && own -> translated("Leg Songs über ihr Menü hinein.")
        else -> null
    }
    SubPage(screen.head.title, { 0f }, page.shell::back, trailing = {
        if (own) GlyphButton(Glyph.More, translated("Mehr"), 20.dp) { menu(Menu(screen.head.title, page.acts(emptyList()))) }
    }) { SwiftlyStatusPage(SwiftlyStatusMode.Empty, symbol = slot(if (kind == TrackListKind.FAVOURITES) Glyph.Heart else Glyph.Queue), title = screen.title, text = how) }
}

/** What the pieces of the page share. */
private class TrackPage(val shell: Shell, val route: MusicRoute, val view: TrackListView, val send: (TrackListIntent) -> Unit, val removals: SongRemovals, val edit: () -> Unit) {
    val top = route is MusicRoute.ArtistTop

    /** How many actions the page will have: shuffle, download (not for a mix), and for a playlist the plus and "…". */
    val fields: Int get() = if (route is MusicRoute.Mix) 1 else if (route !is MusicRoute.Playlist) 2 else if (shell.session.active?.service == MusicService.NAVIDROME) 3 else 4

    /** An artist's songs have no download of their own: it is that of all of them. */
    fun download(head: TrackListHead, rows: List<SongRow>): DownloadState? {
        if (!top || rows.isEmpty()) return head.download
        val loaded = rows.count { it.download is DownloadState.Loaded }
        return when {
            loaded == rows.size -> DownloadState.Loaded
            rows.any { it.download is DownloadState.Loading || it.download is DownloadState.Waiting } -> DownloadState.Loading(loaded.toULong(), rows.size.toULong())
            rows.any { it.download is DownloadState.Failed } -> DownloadState.Failed
            else -> DownloadState.NotLoaded
        }
    }

    fun load(rows: List<SongRow>) { if (top) rows.forEach { if (it.download !is DownloadState.Loaded) send(TrackListIntent.DownloadSong(it.index)) } else send(TrackListIntent.Download) }
    fun unload(rows: List<SongRow>) { if (top) rows.forEach { if (it.download !is DownloadState.NotLoaded) send(TrackListIntent.RemoveSongDownload(it.index)) } else send(TrackListIntent.RemoveDownload) }

    fun deeds(row: SongRow) = SongDeeds(next = { send(TrackListIntent.PlayNext(row.index)) }, last = { send(TrackListIntent.AddToQueue(row.index)) }, mix = { send(TrackListIntent.SongMix(row.index)) },
        heart = { send(TrackListIntent.ToggleSongHeart(row.index)) }, load = { send(TrackListIntent.DownloadSong(row.index)) }, unload = { send(TrackListIntent.RemoveSongDownload(row.index)) })

    /** The page's "…": only a playlist has one. */
    fun acts(rows: List<SongRow>): List<Act> = buildList {
        val id = (route as? MusicRoute.Playlist)?.id ?: return@buildList
        val session = shell.session
        if (rows.isNotEmpty()) {
            add(Act("plus", translated("Zu Playlist hinzufügen")) { session.edit.send(PlaylistEditIntent.OpenAdd(AddSubject.Playlist(id))) })
            add(Act("forward.end", translated("Als Nächstes")) { send(TrackListIntent.PlayAllNext) })
            add(Act("music.note.list", translated("Ans Ende der Warteschlange")) { send(TrackListIntent.AddAllToQueue) })
            if (view.controls != null) add(Act("pencil", translated("Bearbeiten"), group = 2, run = edit))
        }
        view.controls?.let { controls ->
            add(Act("textformat", translated("Umbenennen"), group = 2) { session.naming = Naming(controls.renameTitle, controls.renameButton, controls.name) { send(TrackListIntent.RenamePlaylist(it)) } })
            add(Act("trash", controls.deleteLabel, true, 2) { session.question = Question(controls.deleteTitle, controls.deleteMessage, controls.deleteLabel) { send(TrackListIntent.DeletePlaylist) } })
        }
    }

    fun remove(row: SongRow) {
        send(TrackListIntent.RemoveSong(row.index))
        removals.removed(shell.session, SongRemovals.Song(row.index, row.id, row.title)) { send(TrackListIntent.RestoreSong(it.index, it.id)) }
    }
}

@Composable
private fun Songs(page: TrackPage, screen: TrackListScreen.Loaded, list: LazyListState) {
    val shell = page.shell
    val view = page.view
    val head = screen.head
    val rows = screen.rows
    val outage = rememberOutage(view.outage, shell.wide)
    OutageInSight(list, outage?.text)
    val menu = LocalMenu.current
    val cover = head.cover ?: head.mosaic.firstOrNull()
    val heart = head.kind == TrackListKind.FAVOURITES
    if (!heart) CoverPageGround(shell.session.covers, cover?.large, list.takeIf { !shell.wide }, cover?.near.orEmpty()) else if (shell.wide) HeartPageGround() else HeartSleeveGround(list)
    val picture: @Composable (Modifier) -> Unit = { if (heart) HeartCover(it, HEART_SHARE_HEAD) else CoverArt(head.cover, head.mosaic, it, large = true) }
    val actions: @Composable () -> Unit = {
        PageActions(view.playLabel, { page.send(TrackListIntent.PlayAll) }, listOfNotNull(
            shuffleField(view.shuffleLabel) { page.send(TrackListIntent.Shuffle) },
            head.favourite?.let { on -> heartField(on) { page.send(TrackListIntent.TogglePlaylistHeart) } },
            page.download(head, rows)?.let { state -> shell.session.downloadField(state, view.downloadLabel, view.removeDownloadLabel, { page.load(rows) }, { page.unload(rows) }) },
            if (page.route is MusicRoute.Playlist) moreField { menu(Menu(head.title, page.acts(rows), edge = WideMenuEdge.Leading)) } else null))
    }
    val body: LazyListScope.() -> Unit = {
        outage?.let { item("outage") { OutageHint(shell.session, it, Modifier.outageRoom(shell.wide)) { page.send(TrackListIntent.Retry) } } }
        songs(page, rows)
    }
    if (shell.wide) {
        WideDetail(shell, WideHead(head.title, null, head.facts, over = head.caption, actions = actions, picture = picture), list, body)
    } else LazyColumn(Modifier.fillMaxSize().swiftlyRecedesForPlayer().swiftlyRecedesForPage(), list, PaddingValues(top = statusBar() + Sleeve.under, bottom = shell.clearance)) {
        item("head") { Box(Modifier.padding(bottom = SwiftlyTokens.Spacing.xs.dp)) { SleeveHead(head.title, null, head.facts, actions, over = head.caption, cover = picture) } }
        body()
    }
}

private fun LazyListScope.songs(page: TrackPage, rows: List<SongRow>) = items(rows, key = { it.rowKey }) { row ->
    val controls = page.view.controls
    val remove = if (controls != null && page.route is MusicRoute.Playlist) Swipe(Glyph.MinusCircle, controls.removeLabel, Theme.error) { page.remove(row) } else null
    SongLine(page.shell, row, page.deeds(row), here = (page.route as? MusicRoute.ArtistTop)?.let { MusicRoute.Artist(it.id) }, remove = remove,
             number = SongNumber(row.index.toInt() + 1, WideSong.numberColumn(rows.size))) { page.send(TrackListIntent.PlayFrom(row.index)) }
}

/** **The playlist while it is edited**: every song with its minus in front and its handle behind. */
@Composable
private fun EditPage(page: TrackPage, screen: TrackListScreen.Loaded, done: () -> Unit) {
    val list = rememberLazyListState()
    val rows = screen.rows
    val drag = rememberRowDrag(list, rows.map { it.rowKey }) { from, to -> page.send(TrackListIntent.MoveSong(rows[from].index, rows[to].index)) }
    BackHandler(onBack = done)
    SubPage(screen.head.title, list.travel(), done, trailing = {
        SwiftlyButton(translated("Fertig"), SwiftlyButtonStyle(SwiftlyButtonMode.Secondary, SwiftlyButtonSize.Compact, stretches = false), done)
    }) { top ->
        LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(top = top, bottom = page.shell.clearance)) {
            itemsIndexed(rows, key = { _, row -> row.rowKey }) { at, row ->
                Row(drag.shift(row.rowKey).fillMaxWidth().padding(start = SwiftlyTokens.Spacing.sm.dp), verticalAlignment = Alignment.CenterVertically) {
                    GlyphButton(Glyph.MinusCircle, row.title + ", " + translated("Aus Playlist entfernen"), 20.dp, Theme.fontQuiet) { page.remove(row) }
                    Box(Modifier.weight(1f)) {
                        EntityLine(row.title, row.line, song = true, end = { DragHandle(drag, at, row.rowKey, row.title) }) { Cover(row.images?.small, it, SwiftlyTokens.Radius.thumb.dp, 20.dp) }
                    }
                }
            }
        }
    }
}

/**
 * **Moving a row by its handle.** The held row follows the finger, the others stand still, and where it is let go decides: the row under its
 * middle is its new place. [keys]: the rows that may be moved, in their order in the list; [move] gets places among them.
 */
class RowDrag(private val list: LazyListState, private val feel: () -> Unit) {
    var held by mutableStateOf<String?>(null)
        private set
    private var by by mutableFloatStateOf(0f)
    internal var keys: List<String> = emptyList()
    internal var move: (Int, Int) -> Unit = { _, _ -> }

    fun shift(key: String): Modifier = if (held == key) Modifier.zIndex(1f).graphicsLayer { translationY = by } else Modifier

    internal fun start(key: String) { held = key; by = 0f; feel() }
    internal fun drag(delta: Float) { by += delta }
    internal fun end(drop: Boolean) {
        val key = held ?: return
        val shown = list.layoutInfo.visibleItemsInfo
        val own = shown.firstOrNull { it.key == key }
        val from = keys.indexOf(key)
        if (drop && own != null && from >= 0) {
            val middle = own.offset + own.size / 2 + by
            // Past the last movable row it is the last, before the first the first.
            val movable = shown.filter { it.key in keys }
            val target = movable.firstOrNull { middle >= it.offset && middle < it.offset + it.size } ?: if (by > 0) movable.lastOrNull() else movable.firstOrNull()
            val to = target?.let { keys.indexOf(it.key) } ?: from
            if (to != from) move(from, to)
        }
        held = null
        by = 0f
    }
}

@Composable
fun rememberRowDrag(list: LazyListState, keys: List<String>, move: (Int, Int) -> Unit): RowDrag {
    val haptics = LocalSwiftlyHaptics.current
    return remember(list) { RowDrag(list) { haptics.select() } }.also { it.keys = keys; it.move = move }
}

/** The handle at a row's end; without a finger the row moves one place at a time through its spoken actions. */
@Composable
fun DragHandle(drag: RowDrag, at: Int, key: String, title: String, color: Color = Theme.fontQuiet) {
    val current by rememberUpdatedState(key)
    val place by rememberUpdatedState(at)
    Box(Modifier.size(SwiftlyTokens.Size.controlHeight.dp).semantics {
        contentDescription = title + ", " + translated("Verschieben")
        customActions = listOf(
            CustomAccessibilityAction(translated("Nach oben")) { if (place > 0) drag.move(place, place - 1); place > 0 },
            CustomAccessibilityAction(translated("Nach unten")) { (place < drag.keys.lastIndex).also { if (it) drag.move(place, place + 1) } })
    }.pointerInput(drag) {
        detectVerticalDragGestures(onDragStart = { drag.start(current) }, onDragEnd = { drag.end(true) }, onDragCancel = { drag.end(false) }) { change, delta -> change.consume(); drag.drag(delta) }
    }, contentAlignment = Alignment.Center) { Symbol(Glyph.Handle, 20.dp, color = color) }
}
