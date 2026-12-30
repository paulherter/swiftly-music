package de.paulherter.swiftly.music.tv

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import de.paulherter.swiftly.music.FollowServer
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.artistAlbums
import de.paulherter.swiftly.music.core.CollectionKind
import de.paulherter.swiftly.music.core.GenreIntent
import de.paulherter.swiftly.music.core.GenreScreen
import de.paulherter.swiftly.music.core.ListEnd
import de.paulherter.swiftly.music.core.RailListIntent
import de.paulherter.swiftly.music.core.RailListScreen
import de.paulherter.swiftly.music.core.Tile
import de.paulherter.swiftly.music.core.TileTarget
import de.paulherter.swiftly.music.genre
import de.paulherter.swiftly.music.glowCover
import de.paulherter.swiftly.music.kept
import de.paulherter.swiftly.music.offlineGlyph
import de.paulherter.swiftly.music.offlineTitle
import de.paulherter.swiftly.music.railList
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.translated

private data object MixPlace
private const val ROW = "grid"

/** **A genre** (`MusicTVGenre`): its name, "Genre-Mix", and its albums from edge to edge. */
@Composable
internal fun TvGenre(shell: Shell, name: String) {
    val model = kept("model") { shell.session.genre(name) }
    val places = kept("places") { TvPlaces() }
    LaunchedEffect(model) { model.keepCurrent() }
    val view = model.view
    val screen = view.screen
    val head = (screen as? GenreScreen.Loaded)?.head ?: (screen as? GenreScreen.Empty)?.head
    FollowServer(shell.session, view.outage, head != null, screen is GenreScreen.Error, LocalTvFront.current) { model.send(GenreIntent.RETRY) }
    TvGlowOf(shell.session, glowCover(head?.tintKey, head?.image))
    val play = LocalTvPlay.current
    LaunchedEffect(view.notice) { view.notice?.let { play.problem = it; model.send(GenreIntent.DISMISS_NOTICE) } }
    // Pressed before the albums were there: it plays as soon as they are.
    var waits by remember { mutableStateOf(false) }
    LaunchedEffect(screen is GenreScreen.Loading) { if (screen !is GenreScreen.Loading && waits) { waits = false; if (screen is GenreScreen.Loaded) model.send(GenreIntent.PLAY_MIX) } }
    // Nothing to play, only a page with one button.
    val bare = screen is GenreScreen.Empty || screen is GenreScreen.Error
    TvHolds(places, if (bare) TvRetry else MixPlace, again = bare)

    when (screen) {
        is GenreScreen.Loading -> TvGridPlaceholder(TvSpec.gridTop)
        is GenreScreen.Loaded -> TvGrid(shell, places, ROW, remember(screen.albums) { screen.albums.map(::TvEntry) }, screen.end, TvSpec.gridTop, { MixPlace }, { model.send(GenreIntent.LOAD_MORE) }) { model.send(GenreIntent.RETRY_MORE) }
        is GenreScreen.Empty -> TvStatus(places, Glyph.Waveform, screen.title, null, translated("Neu laden")) { model.send(GenreIntent.LOAD) }
        is GenreScreen.Error -> TvStatus(places, Glyph.WlanDisruption, translated("Server ist abgetaucht"), screen.message, screen.retryLabel) { model.send(GenreIntent.RETRY) }
    }
    TvPageHead(head?.name ?: name, view.outage ?: head?.facts)
    // It stands from the first frame, so the focus is there before the albums come.
    if (!bare) Box(Modifier.padding(start = TvSpec.edge, top = TvSpec.headButtonTop).upTo(places) { shell.session.corner }) {
        TvButton(places, MixPlace, head?.mixLabel ?: translated("Genre-Mix"), loading = waits, glyph = Glyph.Play, low = true) { if (screen is GenreScreen.Loading) waits = true else model.send(GenreIntent.PLAY_MIX) }
    }
    TvCorner(shell, places)
}

/** How many albums there are, once all of them are here; the core counts only what it has loaded. */
internal fun albumsCounted(tiles: List<Tile>, end: ListEnd): Int? =
    tiles.size.takeIf { it > 0 && end is ListEnd.Complete && tiles.all { tile -> (tile.target as? TileTarget.Collection)?.collection?.kind == CollectionKind.ALBUM } }

/** **The longer list behind a row** (`MusicTVRailAll`): its name and one grid. */
@Composable
internal fun TvRailAll(shell: Shell, route: MusicRoute) {
    val model = kept("model") { if (route is MusicRoute.ArtistAlbums) shell.session.artistAlbums(route.id) else shell.session.railList((route as MusicRoute.Rail).kind) }
    val places = kept("places") { TvPlaces() }
    LaunchedEffect(model) { model.keepCurrent() }
    val view = model.view
    val screen = view.screen
    val tiles = (screen as? RailListScreen.Loaded)?.tiles.orEmpty()
    FollowServer(shell.session, null, screen is RailListScreen.Loaded, screen is RailListScreen.Offline || screen is RailListScreen.Failed, LocalTvFront.current) { model.send(RailListIntent.RETRY) }
    val entries = remember(tiles) { tiles.map(::TvEntry) }
    TvGlowOf(shell.session, tiles.firstNotNullOfOrNull { glowCover(it.tintKey, it.images) })
    // Nothing here can hold the focus while it loads; then the first tile takes it, unless the pill or the avatar was chosen meanwhile.
    TvHolds(places, entries.firstOrNull()?.let { TvMark(ROW, it.id) } ?: TvRetry, again = screen::class)

    val up = { shell.session.corner }
    val more = { model.send(RailListIntent.LOAD_MORE) }
    val again = { model.send(RailListIntent.RETRY_MORE) }
    when (screen) {
        is RailListScreen.Loading -> TvGridPlaceholder(TvSpec.plainGridTop)
        is RailListScreen.Loaded -> if (tiles.isNotEmpty() && tiles.all { it.target is TileTarget.Genre }) TvGenres(shell, places, ROW, entries, screen.end, TvSpec.plainGridTop, up, more, again)
                                    else TvGrid(shell, places, ROW, entries, screen.end, TvSpec.plainGridTop, up, more, retry = again)
        is RailListScreen.Empty -> TvStatus(places, Glyph.Waveform, screen.title, null, translated("Neu laden")) { model.send(RailListIntent.LOAD) }
        is RailListScreen.Offline -> TvStatus(places, offlineGlyph(shell.session.online), offlineTitle(shell.session.online, screen.title), null, screen.retryLabel) { model.send(RailListIntent.RETRY) }
        is RailListScreen.Failed -> TvStatus(places, Glyph.WlanDisruption, translated("Server ist abgetaucht"), screen.message, screen.retryLabel) { model.send(RailListIntent.RETRY) }
    }
    TvPageHead(view.title, (screen as? RailListScreen.Loaded)?.let { albumsCounted(it.tiles, it.end) }?.let { translated("%d Alben", it) })
    TvCorner(shell, places)
}
