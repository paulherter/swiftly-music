@file:OptIn(ExperimentalComposeUiApi::class, ExperimentalFoundationApi::class)

package de.paulherter.swiftly.music.tv

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.music.FollowRequests
import de.paulherter.swiftly.music.FollowSearch
import de.paulherter.swiftly.music.MusicProof
import de.paulherter.swiftly.music.RequestsProof
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.core.EntityKind
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.music.core.GenreTile
import de.paulherter.swiftly.music.core.ListEnd
import de.paulherter.swiftly.music.core.OutsideItem
import de.paulherter.swiftly.music.core.OutsideKind
import de.paulherter.swiftly.music.core.ResultsView
import de.paulherter.swiftly.music.core.SearchIntent
import de.paulherter.swiftly.music.core.SearchKind
import de.paulherter.swiftly.music.core.SearchScreen
import de.paulherter.swiftly.music.core.SearchView
import de.paulherter.swiftly.music.core.TileTarget
import de.paulherter.swiftly.music.glowCover
import de.paulherter.swiftly.music.offlineGlyph
import de.paulherter.swiftly.music.offlineTitle
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Texts
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

// The places of the search beside the keys: a kind of hits, an earlier word, the way to forget them, the best hit.
private data class KindPlace(val kind: SearchKind?)
private data class RecentPlace(val word: String)
private data object ForgetPlace
private data class BestPlace(val key: String)

private const val GENRES = "genres"
private const val HITS = "hits"

/** One row of tiles among the hits; [title] null: the word of its capsule. */
internal class TvHitRow(val id: String, val title: String?, val entries: List<TvEntry>)

/** What the search shows, and which of it the focus can stand on. */
internal class TvSearchFace(val view: SearchView, asks: Boolean, entry: (OutsideItem) -> TvEntry) {
    /** The found hits, or the last ones while the next search runs. What the library lacks only where the server takes requests. */
    val hits: ResultsView? = when (val screen = view.screen) {
        is SearchScreen.Searching -> screen.previous
        is SearchScreen.Results -> screen.results
        else -> null
    }?.let { it.copy(outside = if (asks) RequestsProof.outside(it.outside) else emptyList()) }

    val songs: List<TvSong> = hits?.songs.orEmpty().map(::TvSong)
    val idle: SearchScreen.Idle? get() = view.screen as? SearchScreen.Idle
    val genres: List<TvEntry> = idle?.genres.orEmpty().map(::genreEntry)
    private val outside = hits?.outside.orEmpty().map { it.kind to entry(it) }

    /** Every kind, one row each. */
    val rows: List<TvHitRow> = if (hits == null) emptyList() else listOf(
        TvHitRow("albums", null, hits.albums.mapNotNull(::entityEntry)),
        TvHitRow("artists", null, hits.artists.mapNotNull(::entityEntry)),
        TvHitRow("playlists", null, hits.playlists.mapNotNull(::entityEntry)),
        TvHitRow("outside", hits.outsideTitle.ifEmpty { translated("Nicht in deiner Bibliothek") }, outside.filter { it.first != OutsideKind.ARTIST }.map { it.second }),
        TvHitRow("outside-artists", translated("Künstler, die noch fehlen"), outside.filter { it.first == OutsideKind.ARTIST }.map { it.second }),
    ).filter { it.entries.isNotEmpty() }

    /** Everything of the chosen kind in one grid; what the library lacks comes last and says so. */
    val tiles: List<TvEntry> = if (hits == null) emptyList() else (hits.albums + hits.artists + hits.playlists).mapNotNull(::entityEntry) + outside.map { it.second }

    val chips: Boolean get() = view.screen is SearchScreen.Searching || view.screen is SearchScreen.Results || view.screen is SearchScreen.NoResults && view.selected != null
    /** The button of a message. */
    val fails: Boolean get() = view.screen is SearchScreen.Failed || view.screen is SearchScreen.Offline || idle?.let { it.recents.isEmpty() && it.genres.isEmpty() && view.outage != null } == true

    /** Where right from the keyboard leads; null: there is nothing. */
    val first: Any?
        get() = when {
            fails -> TvRetry
            idle != null -> idle?.recents?.firstOrNull()?.let(::RecentPlace) ?: genres.firstOrNull()?.let { TvMark(GENRES, it.id) }
            hits == null -> null
            view.selected == null -> hits.top?.let { BestPlace(it.row.key) } ?: songs.firstOrNull()?.place ?: rows.firstOrNull()?.let { TvMark(it.id, it.entries.first().id) }
            view.selected == SearchKind.SONGS -> songs.firstOrNull()?.place
            else -> tiles.firstOrNull()?.let { TvMark(HITS, it.id) }
        } ?: KindPlace(view.selected).takeIf { chips }

    /** Everything beside the keys the focus can stand on. */
    val places: Set<Any> = buildSet {
        if (fails) add(TvRetry)
        idle?.recents?.forEach { add(RecentPlace(it)) }
        if (idle?.recents?.isNotEmpty() == true) add(ForgetPlace)
        genres.forEach { add(TvMark(GENRES, it.id)) }
        if (chips) view.chips.forEach { add(KindPlace(it.kind)) }
        when {
            hits == null -> Unit
            view.selected == null -> {
                hits.top?.let { add(BestPlace(it.row.key)) }
                songs.take(TvSpec.topHitSongs).forEach { add(it.place) }
                rows.forEach { row -> row.entries.forEach { add(TvMark(row.id, it.id)) } }
            }
            view.selected == SearchKind.SONGS -> songs.forEach { add(it.place) }
            else -> tiles.forEach { add(TvMark(HITS, it.id)) }
        }
    }

    /** The word on the capsule of a kind heads its row too. */
    fun label(kind: SearchKind): String = view.chips.firstOrNull { it.kind == kind }?.label.orEmpty()
    fun title(row: TvHitRow): String = row.title ?: label(if (row.id == "albums") SearchKind.ALBUMS else if (row.id == "artists") SearchKind.ARTISTS else SearchKind.PLAYLISTS)
}

private fun genreEntry(genre: GenreTile) = TvEntry(genre.name, TileTarget.Genre(genre.name), genre.name, null, genre.images, emptyList(), genre.tintKey, null)

/** Only the same message again and nothing found yet: the message stays, so its button keeps the focus and turns. */
internal fun asksAgain(shown: SearchView, next: SearchView): Boolean {
    val screen = next.screen as? SearchScreen.Searching ?: return false
    val term = (shown.screen as? SearchScreen.Failed)?.term ?: (shown.screen as? SearchScreen.Offline)?.term
    return screen.previous == null && screen.term == term
}

/**
 * **The search** (`MusicTVSearch`): the keyboard stands at the left, the hits beside it. Every letter searches, and the old hits stay until the
 * new ones are there. Right from the keyboard leads to the hit the focus was on, else to the first; left and back lead to the last key, and
 * back from there out. [mayTake]: false while the focus stands in the bar.
 */
@Composable
internal fun TvSearch(shell: Shell, mayTake: () -> Boolean) {
    val session = shell.session
    val model = session.search
    val front = LocalTvFront.current
    val play = LocalTvPlay.current
    var lastKey by remember { mutableStateOf(TvKeys.start(Texts.language)) }
    var lastHit by remember { mutableStateOf<Any?>(null) }
    val places = remember { TvPlaces { if (it is TvKeyPlace) lastKey = it else lastHit = it } }
    // What is drawn is one step behind the core: a hit that goes hands the focus to the keys first, or it would jump into the bar.
    var view by remember { mutableStateOf(model.view) }
    val asks = session.requestsOn
    val face = remember(view, asks) { TvSearchFace(view, asks, session::outsideEntry) }
    val shelf = rememberShelf()
    // Other hits begin at their top.
    var turn by remember { mutableIntStateOf(0) }
    LaunchedEffect(model.view, asks) {
        val next = model.view
        if (next == view || asksAgain(view, next)) return@LaunchedEffect
        val coming = TvSearchFace(next, asks, session::outsideEntry)
        val at = places.at
        if (at != null && at !is TvKeyPlace && at !in coming.places) places.ask(lastKey)
        if (at is TvKeyPlace && coming.places != face.places) { lastHit = null; shelf.block = 0; turn++ }
        view = next
    }
    FollowSearch(session, front)
    LaunchedEffect(view.notice) { view.notice?.let { play.problem = it; model.send(SearchIntent.DismissNotice) } }
    LaunchedEffect(Unit) { MusicProof["MusicProofSearch"]?.let(shell::search) }
    FollowRequests(shell, face.hits?.outside?.isNotEmpty() == true)
    TvHolds(places, lastKey, mayTake = mayTake)
    BackHandler(front && places.at.let { it != null && it !is TvKeyPlace }) { places.ask(lastKey); shelf.block = 0 }
    val best = face.hits?.let { hits -> listOfNotNull(hits.top?.row) + hits.songs + hits.albums + hits.artists + hits.playlists }.orEmpty().firstOrNull { it.tintKey != null }
    val genre = face.genres.firstOrNull { it.tintKey != null }
    TvGlowOf(session, best?.let { glowCover(it.tintKey, it.images) } ?: genre?.let { glowCover(it.tintKey, it.images) })

    Box(Modifier.fillMaxSize().focusProperties {
        // From the bar the way leads to the keys: whoever comes here wants to type.
        onEnter = { if (requestedFocusDirection == FocusDirection.Down) runCatching { places.door(lastKey).requestFocus() } }
        onExit = {
            if (requestedFocusDirection == FocusDirection.Left) runCatching { places.door(lastKey).requestFocus() } else if (requestedFocusDirection == FocusDirection.Right) cancelFocusChange()
        }
    }.focusGroup()) { Answers(shell, places, face, shelf, turn, waits = model.view.screen is SearchScreen.Searching) }
    TvKeyboard(places, shell.navigation.searchText, listOf("Songs", "Alben", "Künstler").joinToString { translated(it) }, Modifier.offset(TvSpec.edge, TvSpec.filterTop).focusProperties {
        onEnter = { if (requestedFocusDirection.moves) runCatching { places.door(lastKey).requestFocus() } }
        onExit = {
            if (requestedFocusDirection == FocusDirection.Right) {
                val goal = lastHit?.takeIf { it in face.places } ?: face.first
                if (goal == null) cancelFocusChange() else runCatching { places.door(goal).requestFocus() }
            } else if (requestedFocusDirection == FocusDirection.Left || requestedFocusDirection == FocusDirection.Down) cancelFocusChange()
        }
    }.focusGroup()) { edit -> shell.search(edit(shell.navigation.searchText)) }
}

/** The remote's cross, not a page that puts the focus somewhere. */
private val FocusDirection.moves: Boolean get() = this == FocusDirection.Up || this == FocusDirection.Down || this == FocusDirection.Left || this == FocusDirection.Right

@Composable
private fun Answers(shell: Shell, places: TvPlaces, face: TvSearchFace, shelf: TvShelfState, turn: Int, waits: Boolean) {
    val model = shell.session.search
    val view = face.view
    val again = { model.send(SearchIntent.Retry) }
    if (face.chips) Kinds(shell, places, view)
    when (val screen = view.screen) {
        is SearchScreen.Idle ->
            if (face.fails) Message(places, Glyph.WlanDisruption, translated("Server ist abgetaucht"), view.outage, translated("Erneut versuchen"), screen.genresLoading) { model.send(SearchIntent.Load) }
            else if (screen.recents.isEmpty() && screen.genres.isEmpty()) { if (!screen.genresLoading) Message(places, Glyph.Magnifier, translated("Künstler, Alben und Songs durchsuchen")) }
            else Idle(shell, places, screen, face.genres)
        // One branch for the old hits and the new ones: a tile stays the same tile while a word is typed.
        is SearchScreen.Searching, is SearchScreen.Results -> if (face.hits != null) key(view.selected, turn) { Hits(shell, places, face, face.hits, shelf) }
        is SearchScreen.NoResults -> Message(places, Glyph.Magnifier, screen.title)
        is SearchScreen.Failed ->
            if (shell.session.active?.expired == true) Message(places, Glyph.Padlock, translated("Die Anmeldung ist abgelaufen"), translated("Melde dich neu an."), translated("Neu anmelden"), run = shell.signInAgain)
            else Message(places, Glyph.WlanDisruption, translated("Server ist abgetaucht"), screen.message, screen.retryLabel, waits, again)
        is SearchScreen.Offline -> Message(places, offlineGlyph(shell.session.online), offlineTitle(shell.session.online, screen.title), null, screen.retryLabel, waits, again)
    }
}

/** A message where the hits belong; the keyboard keeps the focus. */
@Composable
private fun Message(places: TvPlaces, glyph: Glyph, title: String, text: String? = null, button: String? = null, waits: Boolean = false, run: () -> Unit = {}) =
    Box(Modifier.padding(start = TvSpec.hitsLeft, end = TvSpec.edge)) { TvStatus(places, glyph, title, text, button, waits, run) }

/** The kinds of hits over them. */
@Composable
private fun Kinds(shell: Shell, places: TvPlaces, view: SearchView) = Row(Modifier.padding(start = TvSpec.hitsLeft, end = TvSpec.edge, top = TvSpec.filterTop).fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
    val chosen = KindPlace(view.selected)
    Row(Modifier.focusProperties {
        onEnter = { if (requestedFocusDirection == FocusDirection.Up || requestedFocusDirection == FocusDirection.Down) runCatching { places.door(chosen).requestFocus() } }
        // Right of the last one there is nothing; without this the focus would fall into a tile below.
        onExit = { if (requestedFocusDirection == FocusDirection.Right) cancelFocusChange() }
    }.focusGroup(),
        Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp)) {
        for (chip in view.chips) TvCapsule(places, KindPlace(chip.kind), chip.label, lit = chip.selected, on = chip.selected) {
            if (!chip.selected) shell.session.search.send(chip.kind?.let { SearchIntent.ToggleKind(it) } ?: SearchIntent.ClearKind)
        }
    }
    BasicText(view.note.orEmpty(), Modifier.weight(1f).padding(start = SwiftlyTokens.TV.Spacing.md.dp), TvType.meta.copy(color = Theme.fontQuiet, textAlign = TextAlign.End), maxLines = 1, overflow = TextOverflow.Ellipsis)
}

// Nothing typed

/** What was searched for last, and the genres under it. */
@Composable
private fun Idle(shell: Shell, places: TvPlaces, screen: SearchScreen.Idle, genres: List<TvEntry>) {
    val model = shell.session.search
    val lead = Modifier.padding(start = TvSpec.hitsGrowth)
    // The heading over a row comes back with it.
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(TvSpec.listFadeTop + TvSpec.recentsTitle, TvSpec.genreGap)) {
        LazyColumn(Modifier.padding(start = TvSpec.hitsLeft - TvSpec.hitsGrowth, top = TvSpec.filterTop - TvSpec.listFadeTop).fillMaxSize().listEdges(TvSpec.listFadeTop, TvListFade(0.dp, 1.dp, 0)),
                   contentPadding = PaddingValues(top = TvSpec.listFadeTop, bottom = SwiftlyTokens.TV.Spacing.headerTop.dp)) {
            if (screen.recents.isNotEmpty()) {
                item("recents-title") { Box(Modifier.height(TvSpec.recentsTitle)) { TvBlockTitle(screen.recentsTitle, lead) } }
                item("recents") {
                    Recents(places, screen.recents, screen.clearLabel, { word -> shell.navigation.searchText = word; model.send(SearchIntent.TapRecent(word)) }) { model.send(SearchIntent.ClearRecents) }
                }
            }
            if (genres.isNotEmpty()) item("genres-title") { Box(Modifier.height(TvSpec.recentsTitle)) { TvBlockTitle(screen.genresTitle, lead) } }
            items(genres.chunked(TvSpec.genreColumns), key = { "genres-${it.first().id}" }) { row ->
                Row(Modifier.padding(start = TvSpec.hitsGrowth, end = TvSpec.edge, bottom = TvSpec.genreGap), Arrangement.spacedBy(TvSpec.genreGap)) {
                    for (genre in row) TvGenreTile(shell, places, TvMark(GENRES, genre.id), genre, Modifier.weight(1f))
                    repeat(TvSpec.genreColumns - row.size) { Box(Modifier.weight(1f)) }
                }
            }
        }
    }
}

@Composable
private fun Recents(places: TvPlaces, words: List<String>, clear: String, again: (String) -> Unit, forget: () -> Unit) {
    val list = rememberLazyListState()
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(TvSpec.hitsGrowth, TvSpec.edge)) {
        LazyRow(Modifier.tileRow(places, leftOut = true) { RecentPlace(words.first()) }.fillMaxWidth().height(TvSpec.recentsRow), list, PaddingValues(start = TvSpec.hitsGrowth, end = TvSpec.edge),
                horizontalArrangement = Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp)) {
            items(words, key = { "word-$it" }) { word -> TvCapsule(places, RecentPlace(word), word) { again(word) } }
            item("forget") { TvCapsule(places, ForgetPlace, translated("Verlauf löschen"), leading = Glyph.Papierkorb, label = clear, action = forget) }
        }
    }
}

// Hits

@Composable
private fun Hits(shell: Shell, places: TvPlaces, face: TvSearchFace, hits: ResultsView, shelf: TvShelfState) {
    val model = shell.session.search
    val view = face.view
    // What is opened or played is what was searched for: the core remembers the word.
    val chosen = { model.send(SearchIntent.Submit) }
    val start = { song: TvSong -> chosen(); model.send(SearchIntent.PlaySong(song.track)) }
    val acts = { song: TvSong ->
        val id = song.track
        shell.songRows(song, TvDeeds({ model.send(SearchIntent.SongPlayNext(id)) }, { model.send(SearchIntent.SongAddToQueue(id)) }, { model.send(SearchIntent.SongMix(id)) }) { model.send(SearchIntent.ToggleFavourite(id)) })
    }
    val up = { KindPlace(view.selected) }
    CompositionLocalProvider(LocalTvChosen provides chosen) {
        when {
            view.selected == SearchKind.SONGS && face.songs.isNotEmpty() ->
                TvSongList(places, face.songs, wide = true, top = TvSpec.hitsTop, fades = true, up = up, left = TvSpec.hitsLeft - TvSpec.coverRowInset, width = TvSpec.hitsWidth + TvSpec.coverRowInset * 2, album = false, acts = acts, play = start)
            view.selected != null ->
                if (face.tiles.isEmpty()) NoHits(places)
                else TvGrid(shell, places, HITS, face.tiles, ListEnd.Complete, TvSpec.hitsTop, up, {}, TvSpec.hitsColumns, TvSpec.hitsLeft) {}
            else -> {
                val leads = hits.top != null || face.songs.isNotEmpty()
                if (!leads && face.rows.isEmpty()) NoHits(places)
                else TvShelf(shelf, List(face.rows.size + if (leads) 1 else 0) { TvBlock(TvSpec.hitsBlock) }, TvSpec.hitsTop, Modifier.padding(start = TvSpec.hitsLeft - TvSpec.hitsGrowth)) { at ->
                    val row = face.rows.getOrNull(at - if (leads) 1 else 0)
                    if (row == null) Best(shell, places, hits, face.songs.take(TvSpec.topHitSongs), face.label(SearchKind.SONGS), acts, start)
                    else TvRail(shell, places, row.id, face.title(row), row.entries, TvSpec.hitsGrowth, TvSpec.gridGap, leftOut = true)
                }
            }
        }
    }
}

@Composable
private fun NoHits(places: TvPlaces) = Message(places, Glyph.Magnifier, translated("Nichts gefunden"))

/** The best hit as a tile, the first songs beside it. */
@Composable
private fun Best(shell: Shell, places: TvPlaces, hits: ResultsView, songs: List<TvSong>, songsTitle: String, acts: (TvSong) -> List<TvMenuRow>, play: (TvSong) -> Unit) =
    Row(Modifier.padding(start = if (hits.top == null) TvSpec.hitsGrowth - TvSpec.coverRowInset else TvSpec.hitsGrowth, end = TvSpec.edge)) {
        hits.top?.let { top ->
            Column(Modifier.width(TvSpec.topHitWidth)) {
                Box(Modifier.height(TvSpec.railTitle)) { TvBlockTitle(top.title) }
                BestTile(shell, places, top.row, acts, play)
            }
        }
        if (songs.isNotEmpty()) Column(Modifier.weight(1f)) {
            Box(Modifier.height(TvSpec.topSongsTitle)) { TvBlockTitle(songsTitle, Modifier.padding(start = TvSpec.hitsSongsLead)) }
            for (song in songs) Box(Modifier.height(TvSpec.hitsSongPitch)) { TvCoverRow(places, song, null, acts = { acts(song) }) { play(song) } }
        }
    }

@Composable
private fun BestTile(shell: Shell, places: TvPlaces, row: EntityRow, acts: (TvSong) -> List<TvMenuRow>, play: (TvSong) -> Unit) {
    val place = BestPlace(row.key)
    if (row.kind == EntityKind.SONG) { val song = TvSong(row); TvSongTile(places, place, song, { acts(song) }) { play(song) } }
    // Among mixed hits an artist says what they are.
    else entityEntry(row)?.let { TvTile(shell, places, place, if (it.isArtist) it.copy(line = translated("Künstler")) else it) }
}
