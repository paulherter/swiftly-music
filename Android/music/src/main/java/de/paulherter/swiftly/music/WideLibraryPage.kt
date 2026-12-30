package de.paulherter.swiftly.music

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyChip
import de.paulherter.swiftly.design.parts.SwiftlyGlass
import de.paulherter.swiftly.design.parts.SwiftlyPressMenuShape
import de.paulherter.swiftly.design.parts.SwiftlyRefreshable
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.parts.swiftlyGlass
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.EntityKind
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.music.core.LibraryCapsule
import de.paulherter.swiftly.music.core.LibraryIntent
import de.paulherter.swiftly.music.core.LibraryScreen
import de.paulherter.swiftly.music.core.LibraryView
import de.paulherter.swiftly.music.core.ListEnd
import de.paulherter.swiftly.music.core.PinnedKind
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** **The library of the tablet** (iOS `WideLibraryPage`): everything mixed; the capsules are filters that go on and off, songs stay rows. */
@Composable
fun WideLibraryPage(shell: Shell) {
    val model = shell.session.library
    val view = model.view
    val screen = view.screen
    val rows = (screen as? LibraryScreen.Loaded)?.rows.orEmpty()
    val end = (screen as? LibraryScreen.Loaded)?.end ?: ListEnd.Complete
    val songs = view.selected == LibraryCapsule.SONGS
    val list = rememberLazyListState()
    val grid = rememberLazyGridState()
    LaunchedEffect(Unit) { proofCapsule?.let { if (model.view.selected != it) model.send(LibraryIntent.ToggleCapsule(it)) } }
    LaunchedEffect(view.selected) { shell.navigation.capsules.seen(view.selected) }
    NewListAtTop(view) { list.scrollToItem(0); grid.scrollToItem(0) }
    TopAgain(shell.navigation) { if (songs) list.animateScrollToItem(0) else grid.animateScrollToItem(0) }
    // The whole library is empty, not just one filter: neither filters nor empty Lieblingssongs.
    val nothing = view.selected == null && screen is LibraryScreen.Empty
    // Lieblingssongs lead the playlists too, also before the first one exists; Geladen the whole library.
    val pinned = view.pinned.filter { if (it.kind == PinnedKind.FAVOURITES) !nothing && (view.selected == null || view.selected == LibraryCapsule.PLAYLISTS) else view.selected == null }
    val heart = pinned.any { it.kind == PinnedKind.FAVOURITES && it.line != null }
    val outage = rememberOutage(view.outage, wide = true)
    val covers = glowCovers(rows)
    TabPage(translated("Bibliothek"), if (songs) list.travel() else grid.travel(), below = { WideLibraryTools(shell, view, nothing) }) { top ->
        CoverGlow(shell.session, covers, if (songs) list.travel(GLOW_END) else grid.travel(GLOW_END)) {
            SwiftlyRefreshable(onRefresh = { refreshLibrary(model) }, top = top) {
                if (songs) {
                    MoreNear(list, end) { model.send(LibraryIntent.LoadMore) }
                    LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(top = top, bottom = shell.clearance)) {
                        outage?.let { item("outage") { OutageHint(shell.session, it, Modifier.outageRoom(wide = true)) { model.send(LibraryIntent.Refresh) } } }
                        view.note?.let { item("note") { Note(it, Modifier.padding(horizontal = Theme.edgeSpacing)) } }
                        when (screen) {
                            is LibraryScreen.Loading -> item("loading") { RowsSkeleton(song = true) }
                            is LibraryScreen.Loaded -> {
                                entityRows(shell, rows, "library", own = true, deeds = { libraryDeeds(shell, it) }) { model.send(LibraryIntent.PlaySong(it.id)) }
                                item("end") { EndLine(end) { model.send(LibraryIntent.RetryMore) } }
                            }
                            else -> item("state") { LibraryState(shell, view) }
                        }
                    }
                } else {
                    MoreNear(grid, end) { model.send(LibraryIntent.LoadMore) }
                    TileGrid(shell, grid, top) { side ->
                        outage?.let { whole("outage") { OutageHint(shell.session, it, Modifier) { model.send(LibraryIntent.Refresh) } } }
                        view.note?.let { whole("note") { Note(it) } }
                        if (screen is LibraryScreen.Loaded || screen is LibraryScreen.Empty && heart) items(pinned, key = { "pinned-${it.kind}" }) { PinnedTile(shell, it, side) }
                        when (screen) {
                            is LibraryScreen.Loading -> gridShapes(side, view.selected == LibraryCapsule.ARTISTS)
                            is LibraryScreen.Loaded -> {
                                items(rows, key = { "library-${it.key}" }, contentType = { it.kind }) { EntityTile(shell, it, side) }
                                whole("end") { EndLine(end) { model.send(LibraryIntent.RetryMore) } }
                            }
                            else -> if (screen !is LibraryScreen.Empty || !heart) whole("state") { LibraryState(shell, view) }
                        }
                    }
                }
            }
        }
    }
    NoticeToast(view.notice) { model.send(LibraryIntent.DismissNotice) }
}

/** The filters, the order, which music, a new playlist, everything shuffled. An empty list has nothing to sort or shuffle. */
@Composable
private fun WideLibraryTools(shell: Shell, view: LibraryView, nothing: Boolean) {
    val model = shell.session.library
    val pick = LocalPick.current
    val bare = view.screen is LibraryScreen.Empty
    val playlists = view.selected == LibraryCapsule.PLAYLISTS
    Row(Modifier.fillMaxWidth().height(Wide.toolRow - Wide.titleBottom), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), Alignment.CenterVertically) {
        // They take the room the other tools leave, which stand at the right end, and scroll in a narrow window.
        if (!nothing) WideCapsules(view.capsules, 0.dp, Modifier.weight(1f)) { model.send(LibraryIntent.ToggleCapsule(it)) } else Spacer(Modifier.weight(1f))
        if (!bare && view.sortChoices.isNotEmpty()) SwiftlyChip(view.sortLabel, {
            pick(Pick(translated("Sortieren"), view.sortChoices.map { choice -> PickEntry(choice.label, choice.selected) { model.send(LibraryIntent.SetSort(choice.sort)) } }))
        }, Modifier.menuSpot().semantics { contentDescription = translated("Sortieren") + ": " + view.sortLabel }, icon = slot(Glyph.Sort, 16f), trailing = chipCaret(true))
        if (view.libraries.isNotEmpty() && !playlists) {
            val music = view.libraries.firstOrNull { it.selected }?.word ?: translated("Alle Musik")
            SwiftlyChip(music, {
                pick(Pick(translated("Welche Musik?"), view.libraries.map { library -> PickEntry(library.word, library.selected) { model.send(LibraryIntent.SelectLibrary(library.id)) } }))
            }, Modifier.menuSpot().semantics { contentDescription = translated("Welche Musik?") + ": " + music }, icon = slot(Glyph.Filter, 16f), trailing = chipCaret(true))
        }
        if ((playlists || view.selected == null) && !view.deviceOnly) ToolDisc(Glyph.Plus, translated("Neue Playlist")) { shell.session.newPlaylist() }
        if (!playlists && !bare && !view.deviceOnly) ToolDisc(Glyph.Shuffle, view.shuffleLabel, view.shuffling) { model.send(LibraryIntent.ShuffleAll) }
    }
}

/** A round glass button as high as the chips beside it (iOS `WideTool`). */
@Composable
private fun ToolDisc(glyph: Glyph, label: String, busy: Boolean = false, action: () -> Unit) =
    Box(Modifier.width(SwiftlyTokens.Size.chipHeight.dp).height(SwiftlyTokens.Size.controlHeight.dp).semantics { contentDescription = label }.tap(enabled = !busy, action = action), contentAlignment = Alignment.Center) {
        Box(Modifier.size(SwiftlyTokens.Size.chipHeight.dp).swiftlyGlass(SwiftlyGlass.Level.Knopf, CircleShape, rim = false), contentAlignment = Alignment.Center) {
            val ink = SwiftlyTokens.Colors.textOnGlass.color
            if (busy) SwiftlySpinner(color = ink) else Symbol(glyph, 17.dp, color = ink)
        }
    }

/** One quiet line that says why the lists are short. */
@Composable
private fun Note(text: String, modifier: Modifier = Modifier) =
    BasicText(text, modifier.padding(bottom = SwiftlyTokens.Spacing.md.dp), swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet))

@Composable
internal fun EntityTile(shell: Shell, row: EntityRow, side: Dp, open: () -> Unit = { shell.openOrPlay(row.route, row.trackCount, row.title) }) {
    val artist = row.kind == EntityKind.ARTIST
    val menu = row.ref?.let { ref ->
        pressMenu(if (artist) SwiftlyPressMenuShape.Round else SwiftlyPressMenuShape.Tile) { shell.collectionActs(ref, row.downloaded.takeIf { !artist }, own = true, favourite = row.favourite, artistId = row.artistId) }
    }
    AlbumTile(row.title, row.line.takeIf { !artist }, true, menu = menu, round = artist, side = side, downloaded = row.downloaded, open = open) {
        Cover(row.images?.small, Modifier.fillMaxSize(), glyph = if (artist) Glyph.Person else Glyph.Waveform)
    }
}

/** Nothing there, no network, or the server did not answer. */
@Composable
internal fun LibraryState(shell: Shell, view: LibraryView) {
    val model = shell.session.library
    when (val screen = view.screen) {
        is LibraryScreen.Empty -> InlineStatus(SwiftlyStatusMode.Empty, screen.title, symbol = MusicGlyph.Library, action = translated("Neu laden")) { model.send(LibraryIntent.Refresh) }
        is LibraryScreen.Offline -> InlineStatus(SwiftlyStatusMode.Offline, offlineTitle(shell.session.online, screen.title), symbol = offlineGlyph(shell.session.online, shell.wide), action = screen.retryLabel) { model.send(LibraryIntent.Retry) }
        is LibraryScreen.Failed -> ServerStatus(shell, screen.message, screen.retryLabel) { model.send(LibraryIntent.Retry) }
        else -> Unit
    }
}
