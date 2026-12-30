@file:OptIn(ExperimentalComposeUiApi::class)

package de.paulherter.swiftly.music.tv

import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyChipDividerTV
import de.paulherter.swiftly.design.parts.SwiftlyChipTheme
import de.paulherter.swiftly.design.parts.SwiftlyGlass
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.music.FollowLibrary
import de.paulherter.swiftly.music.MusicGlyph
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.core.LibraryCapsule
import de.paulherter.swiftly.music.core.LibraryChoice
import de.paulherter.swiftly.music.core.LibraryIntent
import de.paulherter.swiftly.music.core.LibraryScreen
import de.paulherter.swiftly.music.core.LibraryView
import de.paulherter.swiftly.music.core.ListEnd
import de.paulherter.swiftly.music.core.PinnedKind
import de.paulherter.swiftly.music.glowCovers
import de.paulherter.swiftly.music.offlineGlyph
import de.paulherter.swiftly.music.offlineTitle
import de.paulherter.swiftly.music.proofCapsule
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

private data class CapsulePlace(val capsule: LibraryCapsule)
private enum class LibraryPlace { Sort, Source, Requests }

/** The list among the places. */
private const val LIST = "library"

/**
 * **The library** (`MusicTVLibrary`): the four kinds as capsules, the order beside them, and one list from edge to edge. The focus moves over
 * the capsules, only the press changes the list, and it stands still under it. The capsules are filters: none is on at first and the list is
 * everything mixed; the same capsule again takes its filter away. [mayTake]: false while the focus stands in the bar.
 */
@Composable
internal fun TvLibrary(shell: Shell, mayTake: () -> Boolean) {
    val model = shell.session.library
    val view = model.view
    val screen = view.screen
    val places = remember { TvPlaces() }
    FollowLibrary(shell.session, LocalTvFront.current)
    LaunchedEffect(Unit) { proofCapsule?.let { if (model.view.selected != it) model.send(LibraryIntent.ToggleCapsule(it)) } }
    TvGlowOf(shell.session, glowCovers((screen as? LibraryScreen.Loaded)?.rows.orEmpty()).firstOrNull())
    val play = LocalTvPlay.current
    LaunchedEffect(view.notice) { view.notice?.let { play.problem = it; model.send(LibraryIntent.DismissNotice) } }
    val start = CapsulePlace(firstCapsule(view))
    TvHolds(places, start, again = screen is LibraryScreen.Offline || screen is LibraryScreen.Failed, mayTake = mayTake)

    val up = { start }
    val more = { model.send(LibraryIntent.LoadMore) }
    val again = { model.send(LibraryIntent.RetryMore) }
    // Lieblingssongs stand before everything else, also before the first playlist exists.
    val heart = view.pinned.firstOrNull { it.kind == PinnedKind.FAVOURITES }?.let(::TvEntry)
    val songs = view.selected == LibraryCapsule.SONGS
    // Another kind or order starts at its top.
    key(view.selected, view.sort) {
        when (screen) {
            is LibraryScreen.Loading -> if (songs) TvSongsPlaceholder(TvSpec.songsTop, wide = true) else TvGridPlaceholder(TvSpec.gridTop, round = view.selected == LibraryCapsule.ARTISTS)
            is LibraryScreen.Loaded ->
                if (songs) TvSongList(places, remember(screen.rows) { screen.rows.map(::TvSong) }, screen.end, wide = true, up = up, more = more, retry = again, acts = { song ->
                    val id = song.track
                    shell.songRows(song, TvDeeds({ model.send(LibraryIntent.SongPlayNext(id)) }, { model.send(LibraryIntent.SongAddToQueue(id)) }, { model.send(LibraryIntent.SongMix(id)) }) { model.send(LibraryIntent.ToggleFavourite(id)) })
                }) { song -> model.send(LibraryIntent.PlaySong((song.place as TvSongOf).id)) }
                else TvGrid(shell, places, LIST, remember(screen.rows, heart) { listOfNotNull(heart) + screen.rows.mapNotNull(::entityEntry) }, screen.end, TvSpec.gridTop, up, more, retry = again)
            is LibraryScreen.Empty ->
                if (heart != null) TvGrid(shell, places, LIST, listOf(heart), ListEnd.Complete, TvSpec.gridTop, up, more, retry = again)
                else TvStatus(places, MusicGlyph.Library, screen.title, null, translated("Aktualisieren")) { model.send(LibraryIntent.Refresh) }
            is LibraryScreen.Offline -> TvStatus(places, offlineGlyph(shell.session.online), offlineTitle(shell.session.online, screen.title), null, screen.retryLabel) { model.send(LibraryIntent.Retry) }
            is LibraryScreen.Failed -> TvStatus(places, Glyph.WlanDisruption, translated("Server ist abgetaucht"), screen.message, screen.retryLabel) { model.send(LibraryIntent.Retry) }
        }
    }
    Capsules(shell, places, view, start, countWords(view, heart != null && view.selected == LibraryCapsule.PLAYLISTS))
}

/** Where the focus stands at first: on the filter that is on, else on the first one. */
internal fun firstCapsule(view: LibraryView): LibraryCapsule = view.selected ?: view.capsules.firstOrNull()?.capsule ?: LibraryCapsule.PLAYLISTS

/** How many there are. Lieblingssongs stands among the playlists, so it counts as one: the number is that of the tiles. */
internal fun libraryCount(count: UInt?, heart: Boolean): Int? = count?.let { it.toInt() + if (heart) 1 else 0 }?.takeIf { it > 0 }

private fun countWords(view: LibraryView, heart: Boolean): String? = libraryCount(view.count, heart)?.let { count ->
    when (view.selected) {
        LibraryCapsule.ALBUMS -> translated("%d Alben", count)
        LibraryCapsule.SONGS -> translated("%d Songs", count)
        LibraryCapsule.ARTISTS -> translated("%d Künstler", count)
        LibraryCapsule.PLAYLISTS -> translated("%d Playlists", count)
        null -> null
    }
}

@Composable
private fun Capsules(shell: Shell, places: TvPlaces, view: LibraryView, start: CapsulePlace, count: String?) {
    val model = shell.session.library
    val over = LocalTvOver.current
    // While its menu is open a capsule stays white.
    val asks = if (over.open != null) places.last else null
    Row(Modifier.padding(start = TvSpec.edge, end = TvSpec.edge, top = TvSpec.filterTop).fillMaxWidth().focusProperties {
        // From the bar and from the list the focus lands on the filter that is on, and the ends of the row lead nowhere.
        onEnter = { if (requestedFocusDirection == FocusDirection.Up || requestedFocusDirection == FocusDirection.Down) runCatching { places.door(start).requestFocus() } }
        onExit = { if (requestedFocusDirection == FocusDirection.Left || requestedFocusDirection == FocusDirection.Right) cancelFocusChange() }
    }.focusGroup(), verticalAlignment = Alignment.CenterVertically) {
        Row(horizontalArrangement = Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp), verticalAlignment = Alignment.CenterVertically) {
            for (chip in view.capsules) TvCapsule(places, CapsulePlace(chip.capsule), chip.label, lit = chip.selected, on = chip.selected) { model.send(LibraryIntent.ToggleCapsule(chip.capsule)) }
        }
        val sorts = view.sortChoices.isNotEmpty()
        val sources = view.libraries.size > 1
        val requests = shell.session.requestsOn
        if (sorts || sources || requests) SwiftlyChipDividerTV(Modifier.padding(start = SwiftlyTokens.TV.Spacing.sm.dp))
        if (sorts) TvCapsule(places, LibraryPlace.Sort, view.sortLabel, Modifier.padding(start = SwiftlyTokens.TV.Spacing.sm.dp), leading = Glyph.Sort, opens = true, active = asks == LibraryPlace.Sort, label = translated("Sortieren") + ": " + view.sortLabel) {
            over.menu(TvPlace.Middle, translated("Sortieren")) { model.view.sortChoices.map { choice -> TvMenuRow(choice.label, selected = choice.selected) { model.send(LibraryIntent.SetSort(choice.sort)) } } }
        }
        if (sources) TvCapsule(places, LibraryPlace.Source, view.libraries.firstOrNull { it.selected }?.word ?: translated("Alle Musik"), Modifier.padding(start = SwiftlyTokens.TV.Spacing.sm.dp), leading = Glyph.Filter, active = asks == LibraryPlace.Source) {
            over.menu(TvPlace.Middle, translated("Welche Musik?")) { model.view.libraries.map { library -> TvMenuRow(library.word, selected = library.selected) { model.send(LibraryIntent.SelectLibrary(library.id)) } } }
        }
        if (requests) TvCapsule(places, LibraryPlace.Requests, translated("Anfragen (Bereich)"), Modifier.padding(start = SwiftlyTokens.TV.Spacing.sm.dp), leading = Glyph.LoadCircle) { shell.open(MusicRoute.Fetching) }
        BasicText(view.outage ?: view.note ?: count.orEmpty(), Modifier.weight(1f).padding(start = SwiftlyTokens.TV.Spacing.md.dp), TvType.meta.copy(color = Theme.fontQuiet, textAlign = TextAlign.End), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

private val LibraryChoice.word: String get() = if (id == null) translated("Alle Musik") else name

/** A capsule of a row over a list. [lit]: chosen, the same glass a little lighter. [opens]: an arrow behind the word. [active]: what it opens stands there, so it stays white. */
@Composable
internal fun TvCapsule(places: TvPlaces, key: Any, title: String, modifier: Modifier = Modifier, leading: Glyph? = null, opens: Boolean = false, lit: Boolean = false, on: Boolean? = null, label: String? = null, active: Boolean = false, action: () -> Unit) =
    TvPress(places, key, action, modifier, label = label, on = on) { focused ->
        val light = focused || active
        Row(Modifier.height(SwiftlyChipTheme.tvHeight.dp).tvSurface(light, false, CircleShape, SwiftlyGlass.Level.Chip).then(if (lit && !light) Modifier.background(White.copy(alpha = SwiftlyTvLook.chipChosen), CircleShape) else Modifier)
                .padding(horizontal = SwiftlyChipTheme.tvPadding.dp), Arrangement.spacedBy(SwiftlyChipTheme.tvGap.dp), Alignment.CenterVertically) {
            if (leading != null) Symbol(leading, CAPSULE_GLYPH, color = tvInk(light))
            Row(horizontalArrangement = Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.xs.dp), verticalAlignment = Alignment.CenterVertically) {
                BasicText(title, style = TvType.capsule.copy(color = tvInk(light)), maxLines = 1, softWrap = false)
                if (opens) Symbol(Glyph.AngleDown, TvSpec.capsuleArrow, color = tvInk(light))
            }
        }
    }

private val CAPSULE_GLYPH = 22.dp
