package de.paulherter.swiftly.music

import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyPressMenu
import de.paulherter.swiftly.design.parts.SwiftlyPressMenuShape
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.parts.swiftlyPressMenu
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPage
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPlayer
import de.paulherter.swiftly.music.core.AddSubject
import de.paulherter.swiftly.music.core.AlbumHead
import de.paulherter.swiftly.music.core.AlbumIntent
import de.paulherter.swiftly.music.core.AlbumScreen
import de.paulherter.swiftly.music.core.AlbumView
import de.paulherter.swiftly.music.core.Heart
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.music.core.TrackRow
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** A song of an album (iOS `PageMetric`): its row, the column of its number, the gap to its title. */
internal object TrackMetric {
    val row = 52.dp
    val number = 20.dp
    val gap = 14.dp
}
private val WideNumber = 56.dp

/** **An album** (iOS `AlbumScreen`): cover, title and artist in the middle on the cover's own ground, play, the row of actions, the songs. */
@Composable
fun AlbumPage(shell: Shell, id: String) {
    val session = shell.session
    val model = kept("model") { session.album(id) }
    LaunchedEffect(model) { model.keepCurrent() }
    LaunchedEffect(model, session.now.trackId) { model.send(AlbumIntent.SetPlaying(session.now.trackId)) }
    val list = rememberLazyListState()
    val view = model.view
    FollowServer(session, view.outage, view.screen is AlbumScreen.Loaded || view.screen is AlbumScreen.Empty, view.screen is AlbumScreen.Error) { model.send(AlbumIntent.Retry) }
    val head = when (val screen = view.screen) { is AlbumScreen.Loaded -> screen.head; is AlbumScreen.Empty -> screen.head; else -> null }
    SleevePage(shell, head?.title.orEmpty(), list) {
        when (val screen = view.screen) {
            is AlbumScreen.Loading -> ContentSkeleton(shell.wide) { TracksSkeleton() }
            is AlbumScreen.Error -> PageFailed(translated("Album nicht geladen"), screen.message, screen.retryLabel) { model.send(AlbumIntent.Retry) }
            is AlbumScreen.Empty -> AlbumList(shell, id, model, view, screen.head, emptyList(), screen.title, list)
            is AlbumScreen.Loaded -> AlbumList(shell, id, model, view, screen.head, screen.rows, null, list)
        }
    }
    NoticeToast(view.notice) { model.send(AlbumIntent.DismissNotice) }
}

@Composable
private fun AlbumList(shell: Shell, id: String, model: AlbumModel, view: AlbumView, head: AlbumHead, rows: List<TrackRow>, empty: String?, list: LazyListState) {
    val session = shell.session
    val cover = head.cover?.large
    LaunchedEffect(cover, head.tint == null) {
        if (cover != null && head.tint == null) session.covers.bitmap(cover)?.let { model.coverSeen(it) }
    }
    LaunchedEffect(Unit) { MusicProof["MusicProofScroll"]?.toIntOrNull()?.let { list.scrollToItem(it) } }
    val menu = LocalMenu.current
    CoverPageGround(session.covers, cover, list.takeIf { !shell.wide }, head.cover?.near.orEmpty())
    // Only the tablet says it over an album (iOS `WideAlbumPage`).
    val outage = rememberOutage(view.outage.takeIf { shell.wide }, wide = true)
    OutageInSight(list, outage?.text)
    val songs: LazyListScope.() -> Unit = {
        outage?.let { item("outage") { OutageHint(session, it, Modifier.outageRoom(wide = true)) { model.send(AlbumIntent.Retry) } } }
        if (empty != null) item("empty") {
            if (shell.wide) InlineStatus(SwiftlyStatusMode.Empty, empty, symbol = Glyph.Queue)
            else BasicText(empty, Modifier.fillMaxWidth().padding(Theme.edgeSpacing), swiftlyText(SwiftlyTokens.TypeScale.bodyDefault).copy(color = Theme.fontQuiet, textAlign = TextAlign.Center))
        }
        itemsIndexed(rows, key = { _, row -> "${row.index}-${row.id}" }) { at, row ->
            Column {
                // A set of several discs says where each begins.
                if (shell.wide) { if (row.disc != null && row.disc != rows.getOrNull(at - 1)?.disc) BasicText(
                    row.discTitle ?: translated("CD %s", row.disc.toString()),
                    Modifier.padding(horizontal = Theme.edgeSpacing).padding(top = SwiftlyTokens.Spacing.page.dp, bottom = SwiftlyTokens.Spacing.sm.dp).asHeading(),
                    swiftlyText(SwiftlyTokens.TypeScale.labelGroup).copy(color = Theme.fontQuiet)) }
                else row.discTitle?.let { DiscHeading(it, first = at == 0) }
                val deeds = songDeeds(row, model)
                // A page read from the device does not know the hearts: then nothing here shows or changes one.
                val marks = head.favouriteKnown
                val acts = { shell.songActs(row.id, row.download, null, row.artists, row.artistId, deeds) }
                SwipeRow(right = nextSwipe(deeds.next), left = if (marks) heartSwipe(row.favourite, deeds.heart) else null) {
                    Track(row, pressMenu(SwiftlyPressMenuShape.Small, acts), if (marks) SongPlus(row.favourite, { shell.addSong(row.id) }, deeds.heart) else null, play = { model.send(AlbumIntent.PlayFrom(row.index)) }, more = { menu(Menu(row.title, acts())) })
                }
            }
        }
        // On the tablet the head beside the songs says it all.
        if (!shell.wide) item("footer") {
            val lines = listOfNotNull(head.releaseDate, head.summary, head.label).filter { it.isNotEmpty() }
            if (lines.isNotEmpty()) Column(Modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing).padding(top = SwiftlyTokens.Spacing.page.dp), Arrangement.spacedBy(2.dp)) {
                for (line in lines) BasicText(line, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontVeryQuiet), maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        head.moreBy?.let { more ->
            item("more") {
                Box(Modifier.padding(top = Theme.railsSpacing)) {
                    ContentRail(more.title) {
                        items(more.albums, key = { it.rowKey }) { album ->
                            AlbumTile(album.title, album.line, shell.wide, menu = pressMenu { shell.albumActs(album) }, into = MusicRoute.Album(album.id), open = { shell.openOrPlay(MusicRoute.Album(album.id), album.trackCount, album.title) }) { Cover(album.images?.small, Modifier.fillMaxSize()) }
                        }
                    }
                }
            }
        }
    }
    val onLine = shell.navigation.artistPick(head.artists, head.artistId, menu)
    val actions: @Composable () -> Unit = {
        // On the phone an album without songs has nothing to play.
        if (empty == null || shell.wide) PageActions(view.playLabel, { model.send(AlbumIntent.PlayAll) }, listOfNotNull(
            shuffleField(view.shuffleLabel) { model.send(AlbumIntent.Shuffle) },
            if (head.favouriteKnown) heartField(head.favourite) { model.send(AlbumIntent.ToggleFavourite(Heart.Album)) } else null,
            shell.session.downloadField(head.download, view.downloadLabel, view.removeDownloadLabel, { model.send(AlbumIntent.Download) }, { model.send(AlbumIntent.RemoveDownload) }),
            moreField { menu(Menu(head.title, shell.albumActs(id, head, model), edge = WideMenuEdge.Leading)) }))
    }
    val picture: @Composable (Modifier) -> Unit = { Cover(head.cover?.large, it, glyphSize = Sleeve.glyph(), near = head.cover?.near.orEmpty()) }
    if (shell.wide) WideDetail(shell, WideHead(head.title, head.artistLine, head.facts, onLine = onLine, names = shell.sleeveNames(head.artists), actions = actions, picture = picture), list, songs)
    else LazyColumn(Modifier.fillMaxSize().swiftlyRecedesForPlayer().swiftlyRecedesForPage(), list, PaddingValues(top = statusBar() + Sleeve.under, bottom = shell.clearance)) {
        item("head") { SleeveHead(head.title, head.artistLine, head.facts, actions, onLine, names = shell.sleeveNames(head.artists), cover = picture) }
        songs()
    }
}

/** The line "CD 2" above a disc's first song. */
@Composable
internal fun DiscHeading(title: String, first: Boolean) = BasicText(
    title, Modifier.padding(horizontal = Theme.edgeSpacing).padding(top = if (first) 6.dp else 6.dp + SwiftlyTokens.Spacing.page.dp, bottom = 10.dp).asHeading(),
    swiftlyText(SwiftlyTokens.TypeScale.headingCategory).copy(color = Theme.font))

@Composable
private fun Track(row: TrackRow, menu: SwiftlyPressMenu, plus: SongPlus?, play: () -> Unit, more: () -> Unit) {
    if (Theme.windowWide.value) return WideTrack(row, menu, plus, play, more)
    val finger = remember { MutableInteractionSource() }
    Row(Modifier.fillMaxWidth().rowWash(finger).speaks(row.words, row.playing).swiftlyPressMenu(menu, play, interactionSource = finger).heightIn(min = TrackMetric.row).padding(start = Theme.edgeSpacing), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.width(TrackMetric.number), contentAlignment = Alignment.Center) { NumberMark(row.number.toInt(), row.playing) }
        Column(Modifier.weight(1f).padding(start = TrackMetric.gap, end = SwiftlyTokens.Spacing.sm.dp), Arrangement.spacedBy(2.dp)) {
            BasicText(row.title, style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = if (row.playing) Theme.accent else Theme.font), maxLines = rowLines(), overflow = TextOverflow.Ellipsis)
            row.extraArtists?.let { BasicText(translated("mit %s", it), style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet), maxLines = rowLines(), overflow = TextOverflow.Ellipsis) }
        }
        Row(Modifier.padding(end = SwiftlyTokens.Spacing.sm.dp)) { DownloadMark(row.download) }
        TimeAndMore(row.duration, plus, more)
    }
}

private val TrackRow.words: String get() = spoken(title, extraArtists, favourite, download.word, duration)

/** The same row on the tablet (iOS `WideTrackLine`): "…" ends with the page's margin. */
@Composable
private fun WideTrack(row: TrackRow, menu: SwiftlyPressMenu, plus: SongPlus?, play: () -> Unit, more: () -> Unit) =
    Row(Modifier.fillMaxWidth().speaks(row.words, row.playing).swiftlyPressMenu(menu, play).heightIn(min = TrackMetric.row).padding(horizontal = Theme.edgeSpacing), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.width(WideNumber), contentAlignment = Alignment.Center) { NumberMark(row.number.toInt(), row.playing) }
        Column(Modifier.weight(1f).padding(start = SwiftlyTokens.Spacing.xs.dp).padding(vertical = SwiftlyTokens.Spacing.sm.dp), Arrangement.spacedBy(2.dp)) {
            BasicText(row.title, style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = if (row.playing) Theme.accent else Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
            row.extraArtists?.let { BasicText(translated("mit %s", it), style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
        WideSongEnd(row.download, row.duration)
        RowPlus(plus)
        MoreButton(more)
    }

private fun Shell.albumActs(id: String, head: AlbumHead, model: AlbumModel): List<Act> = listOf(
    Act("plus", translated("Zu Playlist hinzufügen")) { session.edit.send(PlaylistEditIntent.OpenAdd(AddSubject.Album(id))) },
    Act("forward.end", translated("Als Nächstes")) { model.send(AlbumIntent.PlayNext) },
    Act("music.note.list", translated("Ans Ende der Warteschlange")) { model.send(AlbumIntent.AddToQueue) },
) + artistActs(head.artists, head.artistId)

private fun songDeeds(row: TrackRow, model: AlbumModel) = SongDeeds(
    next = { model.send(AlbumIntent.SongPlayNext(row.index)) }, last = { model.send(AlbumIntent.SongAddToQueue(row.index)) }, mix = { model.send(AlbumIntent.SongMix(row.index)) },
    heart = { model.send(AlbumIntent.ToggleFavourite(Heart.Track(row.index))) }, load = { model.send(AlbumIntent.DownloadSong(row.index)) },
    unload = { model.send(AlbumIntent.RemoveSongDownload(row.index)) })
