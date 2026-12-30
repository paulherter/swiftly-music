package de.paulherter.swiftly.music.tv

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import de.paulherter.swiftly.music.FollowRequests
import de.paulherter.swiftly.music.FollowServer
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.PictureAccess
import de.paulherter.swiftly.music.RequestsProof
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.artist
import de.paulherter.swiftly.music.core.AlbumCard
import de.paulherter.swiftly.music.core.ArtistIntent
import de.paulherter.swiftly.music.core.ArtistScreen
import de.paulherter.swiftly.music.core.ArtistView
import de.paulherter.swiftly.music.full
import de.paulherter.swiftly.music.kept
import de.paulherter.swiftly.music.small
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.translated

/** One row of tiles on an artist's page. */
internal class ArtistRail(val id: String, val title: String, val entries: List<TvEntry>)

/** What there is of them, in the order of the page; empty rows are not there. */
internal fun artistRails(view: ArtistView, screen: ArtistScreen.Loaded, lacks: List<TvEntry> = emptyList()): List<ArtistRail> = listOf(
    ArtistRail("albums", view.albumsTitle, screen.albums.map(::TvEntry)),
    // What the library lacks stands beside the albums.
    ArtistRail("missing", view.missingTitle, lacks),
    ArtistRail("singles", view.singlesTitle, screen.singles.map(::TvEntry)),
    ArtistRail("similar", view.similarTitle, screen.similar.mapNotNull(::entityEntry)),
    ArtistRail("appears", view.appearsTitle, screen.appearsOn.map(::TvEntry)),
).filter { it.entries.isNotEmpty() }

/**
 * **An artist** (`MusicTVArtist`): the photo, in the form of a cover, with name and buttons stands at the left, beside it the top songs and then one row of tiles
 * after the other. Only that column scrolls, and it rests with a heading at its top.
 */
@Composable
internal fun TvArtist(shell: Shell, id: String) {
    val session = shell.session
    val model = kept("model") { session.artist(id) }
    val places = kept("places") { TvPlaces() }
    val art = kept("art") { TvArt() }
    LaunchedEffect(model) { model.keepCurrent() }
    LaunchedEffect(model, session.now.trackId) { model.send(ArtistIntent.SetPlaying(session.now.trackId)) }
    val view = model.view
    val loaded = view.screen as? ArtistScreen.Loaded
    val failed = view.screen as? ArtistScreen.Error
    FollowServer(session, view.outage, loaded != null, failed != null, LocalTvFront.current) { model.send(ArtistIntent.Retry) }
    val head = loaded?.head
    // Without a photo a cover of theirs.
    val photo = (head?.photo ?: head?.hero ?: head?.standIn)?.full
    // The picture may lie on a server that wants to know who asks.
    remember(photo, head?.imageAuth) { PictureAccess.lend(photo, head?.imageAuth) }
    LaunchedEffect(head != null, photo) { if (head != null) art.load(session.covers, photo) }
    TvSays(art.look)
    val notes = LocalTvPlay.current
    LaunchedEffect(view.notice) { view.notice?.let { notes.problem = it; model.send(ArtistIntent.DismissNotice) } }

    // Without top songs "play top" has nothing to start; the shuffle takes everything there is.
    val play = { model.send(if (loaded?.topSongs?.isEmpty() == true) ArtistIntent.Shuffle else ArtistIntent.PlayTop) }
    var waits by remember { mutableStateOf(false) }
    LaunchedEffect(loaded != null) { if (loaded != null && waits) { waits = false; play() } }
    // Albums, singles or songs of their own: only then there is something to play.
    val own = loaded == null || loaded.topSongs.isNotEmpty() || loaded.albums.isNotEmpty() || loaded.singles.isNotEmpty()
    val lacks = remember(loaded, session.requestsOn) { if (session.requestsOn) RequestsProof.missing(loaded?.missing.orEmpty()).map(::missingEntry) else emptyList() }
    // The state on a tile follows its request.
    FollowRequests(shell, lacks.isNotEmpty())
    val rails = remember(loaded, lacks, view.albumsTitle) { loaded?.let { artistRails(view, it, lacks) }.orEmpty() }
    val songs = remember(loaded) { loaded?.topSongs.orEmpty().take(TvSpec.topSongs).map(::TvSong) }
    val shelf = rememberShelf()
    val acts = { song: TvSong ->
        val at = (song.place as TvSongAt).index
        shell.songRows(song, TvDeeds({ model.send(ArtistIntent.SongPlayNext(at)) }, { model.send(ArtistIntent.SongAddToQueue(at)) }, { model.send(ArtistIntent.SongMix(at)) }) { model.send(ArtistIntent.ToggleSongHeart(at)) }, MusicRoute.Artist(id))
    }
    val nothing = loaded != null && songs.isEmpty() && rails.isEmpty()
    val start: Any = when {
        failed != null || nothing -> TvRetry
        own -> RecordPlace.Play
        head?.favourite != null -> RecordPlace.Heart
        else -> rails.firstOrNull()?.let { TvMark(it.id, it.entries.first().id) } ?: RecordPlace.Play
    }
    TvHolds(places, start, again = failed != null)

    if (failed != null) TvStatus(places, Glyph.WlanDisruption, translated("Künstler nicht geladen"), failed.message, failed.retryLabel) { model.send(ArtistIntent.Retry) }
    else {
        TvRecord(places, art, head?.name, null, view.outage ?: head?.facts, TvSleeveKind.Person, above = { session.corner.takeIf { !shelf.scrolled } }, play = {
            if (own) TvButton(places, RecordPlace.Play, view.playLabel, Modifier.fillMaxWidth(), loading = waits, glyph = Glyph.Play, ground = true) { if (loaded == null) waits = true else play() }
        }) {
            if (own) TvWordButton(places, RecordPlace.Shuffle, Glyph.Shuffle, translated("Zufall")) { if (loaded != null) model.send(ArtistIntent.Shuffle) }
            head?.favourite?.let { on -> TvWordButton(places, RecordPlace.Heart, Glyph.Plus, translated("Merken (Musik)"), on, Glyph.Checkmark) { model.send(ArtistIntent.ToggleArtistHeart) } }
        }
        when {
            loaded == null -> TvSongsPlaceholder(TvSpec.artistShelfTop + TvSpec.topSongsTitle)
            nothing -> Box(Modifier.padding(start = TvSpec.columnLeft).width(TvSpec.columnWidth).fillMaxHeight()) {
                TvStatus(places, Glyph.Person, translated("Noch keine Musik von diesem Künstler"), null, translated("Neu laden")) { model.send(ArtistIntent.Load) }
            }
            else -> {
                remember(loaded) { for (card in loaded.albums + loaded.singles + loaded.appearsOn) lend(card) }
                val top = if (songs.isEmpty()) emptyList() else listOf(TvBlock(TvSpec.topSongsTitle + TvSpec.artistSongPitch * songs.size + TvSpec.topSongsAfter))
                TvShelf(shelf, top + rails.map { TvRailBlock }, TvSpec.artistShelfTop, Modifier.padding(start = TvSpec.columnLeft - TvSpec.railGrowth)) { at ->
                    val rail = rails.getOrNull(at - top.size)
                    if (rail != null) TvRail(shell, places, rail.id, rail.title, rail.entries, TvSpec.railGrowth + TvSpec.columnHead, leftOut = true)
                    else Column(Modifier.padding(start = TvSpec.railGrowth).width(TvSpec.columnWidth)) {
                        Box(Modifier.fillMaxWidth().height(TvSpec.topSongsTitle)) { TvBlockTitle(view.topSongsTitle, Modifier.padding(start = TvSpec.columnHead)) }
                        songs.forEachIndexed { number, song -> Box(Modifier.height(TvSpec.artistSongPitch)) { TvCoverRow(places, song, number + 1, acts = { acts(song) }) { model.send(ArtistIntent.PlayFrom((song.place as TvSongAt).index)) } } }
                    }
                }
            }
        }
    }
    // The rows that left their beginning stand where the pill and the avatar are.
    val pill by animateFloatAsState(if (shelf.scrolled) 0f else 1f, Motion.change(), label = "pill")
    if (!shelf.scrolled || pill > 0f) Box(Modifier.graphicsLayer { alpha = pill }) { TvCorner(shell, places) }
}

private fun lend(card: AlbumCard) = PictureAccess.lend(card.images?.small, card.imageAuth)
