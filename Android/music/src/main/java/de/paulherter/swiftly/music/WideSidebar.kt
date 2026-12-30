package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyPressMenuShape
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlySkeletonBar
import de.paulherter.swiftly.design.parts.SwiftlyTabBar
import de.paulherter.swiftly.design.parts.SwiftlyTabBarMode
import de.paulherter.swiftly.design.parts.SwiftlyTabItem
import de.paulherter.swiftly.design.parts.SwiftlyTabLook
import de.paulherter.swiftly.design.parts.SwiftlyTabSection
import de.paulherter.swiftly.design.parts.swiftlyPressMenu
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.CollectionKind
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

/** The measures of the sidebar (iOS `WideSidebar`). */
private object Rail {
    /** The first row stands this far under the window's top edge. */
    val firstRow = 64.dp
    /** The chosen row is as wide as the chosen place above it. */
    val side = SwiftlyTokens.Spacing.md.dp
    val inner = SwiftlyTokens.Spacing.sm.dp
    val row = 56.dp
    val cover = SwiftlyTokens.Size.controlHeight.dp
    val tool = 18.dp
    val mark = 16.dp
    val foot = SwiftlyTokens.Spacing.xl.dp
    const val shapes = 6
}

/** The id the core gives Lieblingssongs as what is played from. */
internal const val FAVOURITES = "favourites"

/**
 * **The sidebar of the tablet** (iOS `WideSidebar`): Start, then the library itself: playlists, albums and artists in one list. [bottom]:
 * what the player covers of it. [close]: it lies over the page and has done its work.
 */
@Composable
internal fun WideSidebar(shell: Shell, model: PageModel<LibraryView, LibraryIntent>, bottom: Dp, close: () -> Unit, modifier: Modifier = Modifier) {
    val navigation = shell.navigation
    val bare = navigation.stack.pages.isEmpty()
    val starts = navigation.region == Region.Start && bare
    val start = SwiftlyTabItem(Region.Start, Region.Start.word, { Symbol(Region.Start.glyph, 22.dp, color = LocalContentColor.current, filled = starts) }, identifier = "sidebar-start")
    SwiftlyTabBar(SwiftlyTabBarMode.Sidebar, listOf(SwiftlyTabSection(items = listOf(start))), Region.Start.takeIf { starts }, modifier.fillMaxHeight(),
        look = SwiftlyTabLook(accent = Theme.accent, idle = Theme.fontQuiet, ground = Theme.reason, line = Theme.line), topInset = maxOf(Rail.firstRow, statusBar()), width = Wide.sidebar,
        below = { SideList(shell, model, bottom, overview = bare && navigation.region == Region.Library, close) },
        // Again on the row of the page that stands: it goes to its top.
        select = { close(); if (starts) navigation.select(Region.Start) else navigation.root(Region.Start) })
}

/** **The library**: its order in the heading, the filters, then one list that Lieblingssongs and Geladen lead. */
@Composable
private fun SideList(shell: Shell, model: PageModel<LibraryView, LibraryIntent>, bottom: Dp, overview: Boolean, close: () -> Unit) {
    val session = shell.session
    val navigation = shell.navigation
    val view = model.view
    val screen = view.screen
    // The whole library is empty, not just one filter: neither filters nor empty Lieblingssongs.
    val nothing = view.selected == null && screen is LibraryScreen.Empty
    val shown = navigation.stack.pages.lastOrNull()?.route
    val open = { route: MusicRoute -> close(); navigation.instead(route) }
    val source = session.shown.context?.reference
    fun plays(kind: CollectionKind, id: String) = source != null && source.kind == kind && source.id == id
    Column(Modifier.fillMaxSize()) {
        SideHeading(shell, model, overview) { close(); if (overview) navigation.select(Region.Library) else navigation.root(Region.Library) }
        if (!nothing) WideCapsules(view.capsules.filter { it.capsule != LibraryCapsule.SONGS }, Rail.side + Rail.inner, Modifier.padding(bottom = SwiftlyTokens.Spacing.xs.dp)) { model.send(LibraryIntent.ToggleCapsule(it)) }
        // Another list or order starts at its top.
        key(view.selected, view.sort) {
            val list = rememberLazyListState()
            MoreNear(list, (screen as? LibraryScreen.Loaded)?.end ?: ListEnd.Complete) { model.send(LibraryIntent.LoadMore) }
            val run = if (bottom > 0.dp) Rail.foot else 0.dp
            // The rows run out above the player that lies over the sidebar's foot.
            LazyColumn(Modifier.weight(1f).fillMaxWidth().then(if (bottom > 0.dp) Modifier.padding(bottom = (bottom - SwiftlyTokens.Spacing.sm.dp).coerceAtLeast(0.dp)).softEdges(rise = 0.dp, fall = run) else Modifier), list,
                       PaddingValues(start = Rail.side, end = Rail.side, bottom = if (bottom > 0.dp) Rail.foot + SwiftlyTokens.Spacing.sm.dp else maxOf(Rail.foot, navigationBar()))) {
                view.note?.let { item("note") { SideWords(it) } }
                items(view.pinned.filter { !nothing || it.kind != PinnedKind.FAVOURITES }, key = { "pinned-${it.kind}" }) { pinned ->
                    val heart = pinned.kind == PinnedKind.FAVOURITES
                    val route = if (heart) MusicRoute.Favourites else MusicRoute.Downloaded
                    SideRow(pinned.title, pinned.line, null, heart && plays(CollectionKind.PLAYLIST, FAVOURITES), shown == route, true, false, Modifier.tap { open(route) }) {
                        if (heart) HeartCover(it) else Box(it.background(Theme.area), contentAlignment = Alignment.Center) { Symbol(Glyph.ArrowDown, Rail.tool, color = Theme.font) }
                    }
                }
                when (screen) {
                    is LibraryScreen.Loading -> item("loading") { SideShapes(round = view.selected == LibraryCapsule.ARTISTS) }
                    is LibraryScreen.Loaded -> {
                        items(screen.rows, key = { "row-${it.key}" }, contentType = { it.kind }) { row ->
                            val marked = when (row.kind) {
                                EntityKind.ALBUM -> plays(CollectionKind.ALBUM, row.id)
                                EntityKind.ARTIST -> plays(CollectionKind.ARTIST, row.id)
                                EntityKind.PLAYLIST -> plays(CollectionKind.PLAYLIST, row.id)
                                EntityKind.SONG -> session.shown.trackId == row.id
                            }
                            SideEntity(shell, model, row, marked, row.route != null && row.route == shown, session.online || row.downloaded || view.deviceOnly, open)
                        }
                        item("end") { EndLine(screen.end) { model.send(LibraryIntent.RetryMore) } }
                    }
                    is LibraryScreen.Empty -> item("empty") { SideWords(screen.title) }
                    is LibraryScreen.Offline -> item("offline") { SideWords(offlineTitle(session.online, screen.title)); SideRetry(screen.retryLabel) { model.send(LibraryIntent.Retry) } }
                    is LibraryScreen.Failed -> item("failed") { SideWords(translated("Server ist abgetaucht")); SideRetry(screen.retryLabel) { model.send(LibraryIntent.Retry) } }
                }
            }
        }
    }
}

/** "Bibliothek" opens the whole library; the order and a new playlist stand beside it. */
@Composable
private fun SideHeading(shell: Shell, model: PageModel<LibraryView, LibraryIntent>, overview: Boolean, openAll: () -> Unit) =
    Row(Modifier.fillMaxWidth().padding(horizontal = Rail.side).padding(top = SwiftlyTokens.Spacing.md.dp), verticalAlignment = Alignment.CenterVertically) {
        val view = model.view
        val pick = LocalPick.current
        Box(Modifier.weight(1f).heightIn(min = SwiftlyTokens.Size.controlHeight.dp).asHeading().semantics { selected = overview }.tap(action = openAll).padding(horizontal = Rail.inner), contentAlignment = Alignment.CenterStart) {
            BasicText(translated("Bibliothek"), style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = if (overview) Theme.font else Theme.fontQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (view.sortChoices.size > 1 && view.screen !is LibraryScreen.Empty) GlyphButton(Glyph.Sort, translated("Sortieren") + ": " + view.sortLabel, Rail.tool, Theme.fontQuiet) {
            pick(Pick(translated("Sortieren"), view.sortChoices.map { choice -> PickEntry(choice.label, choice.selected) { model.send(LibraryIntent.SetSort(choice.sort)) } }))
        }
        if (!view.deviceOnly) GlyphButton(Glyph.Plus, translated("Neue Playlist"), Rail.tool, Theme.fontQuiet) { shell.session.newPlaylist() }
    }

@Composable
private fun SideEntity(shell: Shell, model: PageModel<LibraryView, LibraryIntent>, row: EntityRow, marked: Boolean, stands: Boolean, reachable: Boolean, open: (MusicRoute) -> Unit) {
    val route = row.route
    val ref = row.ref
    val round = row.kind == EntityKind.ARTIST
    val tap = { if (route != null) open(route) else model.send(LibraryIntent.PlaySong(row.id)) }
    val menu = pressMenu(SwiftlyPressMenuShape.Small) { ref?.let { shell.collectionActs(it, row.downloaded.takeIf { !round }, own = true, favourite = row.favourite, artistId = row.artistId) }.orEmpty() }
    SideRow(row.title, row.line, spoken(row.title, row.line, row.favourite, if (row.downloaded) translated("Geladen") else null, song = ref == null), marked, stands, reachable, round, if (ref == null) Modifier.tap(action = tap) else Modifier.swiftlyPressMenu(menu, tap)) { EntityCover(row, it) }
}

/** One row: cover, name and quiet line; the one that plays in the accent with the running mark, the one whose page stands on a surface. */
@Composable
private fun SideRow(title: String, line: String?, spoken: String?, marked: Boolean, stands: Boolean, reachable: Boolean, round: Boolean, modifier: Modifier, picture: @Composable (Modifier) -> Unit) =
    Row(modifier.fillMaxWidth().heightIn(min = Rail.row).alpha(if (reachable) 1f else SwiftlyTokens.State.disabledOpacity)
            .clip(smoothRoundedShape(SwiftlyCorner.sideRow.dp)).background(if (stands) SwiftlyTokens.Colors.surfaceSelected.color else Color.Transparent)
            .semantics(mergeDescendants = true) { contentDescription = spoken ?: listOfNotNull(title, line).joinToString(); selected = stands; if (marked) stateDescription = translated("Läuft gerade") }.padding(horizontal = Rail.inner),
        Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
        picture(Modifier.size(Rail.cover).clip(if (round) CircleShape else smoothRoundedShape(SwiftlyTokens.Radius.small.dp)))
        // The air keeps two names apart once large text fills the row.
        Column(Modifier.weight(1f).padding(vertical = SwiftlyTokens.Spacing.xs.dp).clearAndSetSemantics { }) {
            BasicText(title, style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = if (marked) Theme.accent else Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
            line?.let { BasicText(it, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
        if (marked) PlayingWaves(Rail.mark)
    }

@Composable
private fun SideWords(text: String) = BasicText(text, Modifier.padding(Rail.inner), swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet))

@Composable
private fun SideRetry(label: String, retry: () -> Unit) = Box(Modifier.heightIn(min = SwiftlyTokens.Size.controlHeight.dp).tap(action = retry).padding(horizontal = Rail.inner), contentAlignment = Alignment.CenterStart) {
    BasicText(label, style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = Theme.font))
}

/** Rows in the shape of the list while it loads. */
@Composable
private fun SideShapes(round: Boolean) = Column(Modifier.clearAndSetSemantics { contentDescription = translated("Lädt") }) {
    repeat(Rail.shapes) {
        Row(Modifier.height(Rail.row).padding(horizontal = Rail.inner), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
            SwiftlySkeleton(Modifier.size(Rail.cover), if (round) Rail.cover.value / 2 else SwiftlyTokens.Radius.small, Theme.area)
            SwiftlySkeletonBar(110f, 12f, Theme.area)
        }
    }
}
