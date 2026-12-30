package de.paulherter.swiftly.music

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyChip
import de.paulherter.swiftly.design.parts.SwiftlyGlyphSlot
import de.paulherter.swiftly.design.parts.SwiftlyRefreshable
import de.paulherter.swiftly.design.parts.SwiftlyStatusAction
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.parts.SwiftlyStatusPage
import de.paulherter.swiftly.design.parts.SwiftlyStatusPlacement
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.music.core.LibraryCapsule
import de.paulherter.swiftly.music.core.LibraryChoice
import de.paulherter.swiftly.music.core.LibraryIntent
import de.paulherter.swiftly.music.core.LibraryScreen
import de.paulherter.swiftly.music.core.LibraryView
import de.paulherter.swiftly.music.core.ListEnd
import de.paulherter.swiftly.music.core.PinnedKind
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull

/** **The library** (iOS `MusicLibraryScreen`): the capsules under the title, the tools, Lieblingssongs and Geladen, then everything in the chosen order. */
@Composable
fun LibraryPage(shell: Shell) {
    FollowLibrary(shell.session)
    if (shell.wide) WideLibraryPage(shell) else PhoneLibraryPage(shell)
}

/** The library asks again once the server is back. */
@Composable
internal fun FollowLibrary(session: MusicSession, front: Boolean = true) {
    val model = session.library
    val screen = model.view.screen
    val failed = screen is LibraryScreen.Offline || screen is LibraryScreen.Failed
    FollowServer(session, model.view.outage, screen is LibraryScreen.Loaded || screen is LibraryScreen.Empty, failed, front) {
        model.send(if (failed) LibraryIntent.Retry else LibraryIntent.Refresh)
    }
}

/** The kind a proof run opens the library on. */
internal val proofCapsule: LibraryCapsule? get() = MusicProof["MusicProofCapsule"]?.let { want -> LibraryCapsule.entries.firstOrNull { it.name.equals(want, ignoreCase = true) } }

@Composable
private fun PhoneLibraryPage(shell: Shell) {
    val model = shell.session.library
    val view = model.view
    val screen = view.screen
    // Songs stay rows; everything with a page of its own stands as covers, two in a row.
    val songs = view.selected == LibraryCapsule.SONGS
    val list = rememberLazyListState()
    val grid = rememberLazyGridState()
    LaunchedEffect(Unit) { proofCapsule?.let { if (model.view.selected != it) model.send(LibraryIntent.ToggleCapsule(it)) } }
    LaunchedEffect(view.selected) { shell.navigation.capsules.seen(view.selected) }
    NewListAtTop(view) { list.scrollToItem(0); grid.scrollToItem(0) }
    val outage = rememberOutage(view.outage, wide = false)
    OutageInSight(list, outage?.text)
    OutageInSight(grid, outage?.text)
    TopAgain(shell.navigation) { if (songs) list.animateScrollToItem(0) else grid.animateScrollToItem(0) }
    // The whole library is empty, not just one capsule: no capsules and no empty Lieblingssongs.
    val nothing = view.selected == null && screen is LibraryScreen.Empty
    val rows = (screen as? LibraryScreen.Loaded)?.rows.orEmpty()
    val end = (screen as? LibraryScreen.Loaded)?.end ?: ListEnd.Complete
    Box(Modifier.fillMaxSize()) {
        TabPage(translated("Bibliothek"), if (songs) list.travel() else grid.travel(), trailing = { ProfileButton(shell) }, below = {
            if (!nothing) ChipLine(Modifier.padding(top = TabHead.chips).pastEdge(Theme.edgeSpacing)) {
                for (chip in view.capsules) SwiftlyChip(chip.label, { model.send(LibraryIntent.ToggleCapsule(chip.capsule)) }, selected = chip.selected)
            }
        }) { head ->
            val top = head + SwiftlyTokens.Spacing.xs.dp
            // The light over the page has the colour of the first cover.
            val covers = remember(rows) { listOfNotNull(rows.firstOrNull { it.images != null }?.let { glowCover(it.tintKey, it.images) }) }
            CoverGlow(shell.session, covers, if (songs) list.travel(GLOW_END) else grid.travel(GLOW_END)) {
                SwiftlyRefreshable(onRefresh = { refreshLibrary(model) }, top = top) {
                    if (songs) {
                        MoreNear(list, end) { model.send(LibraryIntent.LoadMore) }
                        LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(top = top, bottom = shell.clearance)) {
                            outage?.let { item("outage") { OutageHint(shell.session, it, Modifier.outageRoom(wide = false)) { model.send(LibraryIntent.Refresh) } } }
                            item("tools") { Box(Modifier.trimmed(ChipReach, ChipReach).padding(bottom = SwiftlyTokens.Spacing.md.dp)) { LibraryTools(shell, view) } }
                            view.note?.let { item("note") { LibraryNote(it, Modifier.padding(horizontal = Theme.edgeSpacing)) } }
                            when (screen) {
                                is LibraryScreen.Loading -> item("loading") { RowsSkeleton(song = true) }
                                is LibraryScreen.Loaded -> {
                                    entityRows(shell, rows, "library", own = true, deeds = { libraryDeeds(shell, it) }) { model.send(LibraryIntent.PlaySong(it.id)) }
                                    item("end") { EndLine(end) { model.send(LibraryIntent.RetryMore) } }
                                }
                                else -> item("state") { PhoneLibraryState(shell, view) }
                            }
                        }
                    } else {
                        MoreNear(grid, end, margin = 30) { model.send(LibraryIntent.LoadMore) }
                        TileGrid(shell, grid, top) { side ->
                            outage?.let { whole("outage") { OutageHint(shell.session, it, Modifier) { model.send(LibraryIntent.Refresh) } } }
                            whole("tools") { Box(Modifier.pastEdge(Theme.edgeSpacing).trimmed(ChipReach, ChipReach)) { LibraryTools(shell, view) } }
                            view.note?.let { whole("note") { LibraryNote(it) } }
                            items(view.pinned.filter { !nothing || it.kind != PinnedKind.FAVOURITES }, key = { "pinned-${it.kind}" }) { PinnedTile(shell, it, side) }
                            when (screen) {
                                is LibraryScreen.Loading -> libraryShapes(side, view.selected == LibraryCapsule.ARTISTS)
                                is LibraryScreen.Loaded -> {
                                    items(rows, key = { "library-${it.key}" }, contentType = { it.kind }) { LibraryTile(shell, it, side) }
                                    whole("end") { EndLine(end) { model.send(LibraryIntent.RetryMore) } }
                                }
                                else -> whole("state") { PhoneLibraryState(shell, view) }
                            }
                        }
                    }
                }
            }
        }
        NoticeToast(view.notice) { model.send(LibraryIntent.DismissNotice) }
    }
}

/** One quiet line that says why the lists are short. */
@Composable
private fun LibraryNote(note: String, modifier: Modifier = Modifier) =
    BasicText(note, modifier.padding(vertical = SwiftlyTokens.Spacing.sm.dp), swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet))

/** An empty library offers a calm way to ask again; the rest is the state every device has. */
@Composable
private fun PhoneLibraryState(shell: Shell, view: LibraryView) {
    val screen = view.screen
    if (screen is LibraryScreen.Empty) SwiftlyStatusPage(
        SwiftlyStatusMode.Empty, Modifier.fillMaxWidth().padding(vertical = SwiftlyTokens.Spacing.xl.dp), SwiftlyStatusPlacement.Inline, symbol = slot(MusicGlyph.Library), title = screen.title,
        quiet = SwiftlyStatusAction(translated("Aktualisieren")) { shell.session.library.send(LibraryIntent.Refresh) })
    else LibraryState(shell, view)
}

/** A glyph's touch field reaches this far past the chips beside it, above and below. */
private val ChipReach = ((SwiftlyTokens.Size.controlHeight - SwiftlyTokens.Size.chipHeight) / 2).dp

/** Counts less height than it draws. */
private fun Modifier.trimmed(top: Dp, bottom: Dp): Modifier = layout { measurable, constraints ->
    val placed = measurable.measure(constraints)
    layout(placed.width, (placed.height - top.roundToPx() - bottom.roundToPx()).coerceAtLeast(0)) { placed.place(0, -top.roundToPx()) }
}

/** Another list or order starts at its top; coming back to the page keeps the place. */
@Composable
internal fun NewListAtTop(view: LibraryView, toTop: suspend () -> Unit) {
    val now = "${view.selected} ${view.sort}"
    var shown by rememberSaveable { mutableStateOf(now) }
    LaunchedEffect(now) {
        if (shown == now) return@LaunchedEffect
        shown = now
        toTop()
    }
}

/** Pulled down: until the list came again. */
internal suspend fun refreshLibrary(model: PageModel<LibraryView, LibraryIntent>) {
    model.send(LibraryIntent.Refresh)
    delay(REFRESH_START_MS)
    withTimeoutOrNull(REFRESH_LONGEST_MS) { snapshotFlow { model.view.screen }.first { it !is LibraryScreen.Loading && (it as? LibraryScreen.Loaded)?.refreshing != true } }
}

private const val REFRESH_START_MS = 300L
private const val REFRESH_LONGEST_MS = 20_000L

/** What the library does with one of its songs; Start and the search have the same by id. */
internal fun libraryDeeds(shell: Shell, row: EntityRow): SongDeeds {
    val model = shell.session.library
    return SongDeeds(next = { model.send(LibraryIntent.SongPlayNext(row.id)) }, last = { model.send(LibraryIntent.SongAddToQueue(row.id)) }, mix = { model.send(LibraryIntent.SongMix(row.id)) },
        heart = { model.send(LibraryIntent.ToggleFavourite(row.id)) }, load = { model.send(LibraryIntent.DownloadSong(row.id)) }, unload = { model.send(LibraryIntent.RemoveSongDownload(row.id)) })
}

/** The order, which library, a new playlist, everything shuffled. */
@Composable
internal fun LibraryTools(shell: Shell, view: LibraryView) {
    val model = shell.session.library
    val pick = LocalPick.current
    val bare = view.screen is LibraryScreen.Empty
    // On the tablet the playlists stand alone: which music, and everything shuffled, belong to the others.
    val lists = shell.wide && (view.selected == null || view.selected == LibraryCapsule.PLAYLISTS)
    val adds = !view.deviceOnly && (view.selected == null || view.selected == LibraryCapsule.PLAYLISTS)
    if (bare && view.libraries.isEmpty() && !adds) return
    Row(Modifier.fillMaxWidth().padding(end = Theme.edgeSpacing - Overhang), verticalAlignment = Alignment.CenterVertically) {
        ChipLine(Modifier.weight(1f)) {
            if (!bare && view.sortChoices.size > 1) SwiftlyChip(view.sortLabel, {
                pick(Pick(translated("Sortieren"), view.sortChoices.map { choice -> PickEntry(choice.label, choice.selected) { model.send(LibraryIntent.SetSort(choice.sort)) } }))
            }, Modifier.menuSpot().semantics { contentDescription = translated("Sortieren") + ": " + view.sortLabel }, icon = slot(Glyph.Sort, 16f), trailing = chipCaret(shell.wide))
            if (view.libraries.isNotEmpty() && !lists) SwiftlyChip(view.libraries.firstOrNull { it.selected }?.word ?: translated("Alle Musik"), {
                pick(Pick(translated("Welche Musik?"), view.libraries.map { library -> PickEntry(library.word, library.selected) { model.send(LibraryIntent.SelectLibrary(library.id)) } }))
            }, Modifier.menuSpot(), icon = slot(Glyph.Filter, 16f), trailing = chipCaret(shell.wide))
        }
        if (adds) GlyphButton(Glyph.Plus, translated("Neue Playlist")) { shell.session.newPlaylist() }
        if (!bare && !view.deviceOnly && !lists) GlyphButton(Glyph.Shuffle, view.shuffleLabel, busy = view.shuffling) { model.send(LibraryIntent.ShuffleAll) }
    }
}

/** On the tablet a chip that opens a choice shows it with a small arrow. */
internal fun chipCaret(wide: Boolean): SwiftlyGlyphSlot? = if (wide) ({ Symbol(Glyph.AngleDown, 12.dp, color = Theme.fontQuiet) }) else null

/** A glyph's touch field reaches this far past its ink. */
private val Overhang = 11.dp

internal val LibraryChoice.word: String get() = if (id == null) translated("Alle Musik") else name

/** Chips side by side that scroll from edge to edge. */
@Composable
fun ChipLine(modifier: Modifier = Modifier, chips: @Composable () -> Unit) =
    Row(modifier.horizontalScroll(rememberScrollState()).padding(horizontal = Theme.edgeSpacing), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), Alignment.CenterVertically) { chips() }

/** Out of the margins of what it stands in, on both sides. */
fun Modifier.pastEdge(margin: Dp): Modifier = layout { measurable, constraints ->
    val past = margin.roundToPx()
    val placed = measurable.measure(constraints.copy(minWidth = 0, maxWidth = constraints.maxWidth + 2 * past))
    layout(constraints.maxWidth, placed.height) { placed.place(-past, 0) }
}

/** A tap on the open tab brings the page back to its top. */
@Composable
fun TopAgain(navigation: Navigation, scroll: suspend () -> Unit) {
    val seen = remember { intArrayOf(navigation.again) }
    LaunchedEffect(navigation.again) { if (seen[0] != navigation.again) { seen[0] = navigation.again; scroll() } }
}
