package de.paulherter.swiftly.music.tv

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import de.paulherter.swiftly.music.FollowServer
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.artistTop
import de.paulherter.swiftly.music.core.AddSubject
import de.paulherter.swiftly.music.core.ImageUrls
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.music.core.TrackListIntent
import de.paulherter.swiftly.music.core.TrackListKind
import de.paulherter.swiftly.music.core.TrackListScreen
import de.paulherter.swiftly.music.full
import de.paulherter.swiftly.music.kept
import de.paulherter.swiftly.music.mix
import de.paulherter.swiftly.music.playlist
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.translated

/** The buttons under a sleeve. */
internal enum class RecordPlace { Play, Shuffle, Heart, More }

/**
 * **A playlist, Lieblingssongs, a mix, an artist's top songs** (`MusicTVTracks`): built as the album, the songs with their covers. The left
 * column stands from the first frame, so the focus is on "Abspielen" before the songs arrive.
 */
@Composable
internal fun TvTracks(shell: Shell, route: MusicRoute) {
    val session = shell.session
    val model = kept("model") {
        when (route) {
            is MusicRoute.Playlist -> session.playlist(route.id)
            is MusicRoute.Mix -> session.mix(route.target)
            is MusicRoute.ArtistTop -> session.artistTop(route.id, route.name)
            else -> session.playlist(null)
        }
    }
    val places = kept("places") { TvPlaces() }
    val art = kept("art") { TvArt() }
    LaunchedEffect(model) { model.keepCurrent() }
    LaunchedEffect(model, session.now.trackId) { model.send(TrackListIntent.SetPlaying(session.now.trackId)) }
    val view = model.view
    val screen = view.screen
    val head = (screen as? TrackListScreen.Loaded)?.head ?: (screen as? TrackListScreen.Empty)?.head
    val rows = (screen as? TrackListScreen.Loaded)?.rows.orEmpty()
    val failed = screen as? TrackListScreen.Error
    FollowServer(session, view.outage, head != null, failed != null, LocalTvFront.current) { model.send(TrackListIntent.Retry) }
    val empty = screen as? TrackListScreen.Empty
    val heart = route is MusicRoute.Favourites || head?.kind == TrackListKind.FAVOURITES
    val cover = (head?.cover ?: head?.mosaic?.firstOrNull())?.full
    LaunchedEffect(head != null, cover) { if (head != null && !heart) art.load(session.covers, cover) }
    TvSays(if (heart) TvLook.Heart else art.look)
    val play = LocalTvPlay.current
    LaunchedEffect(view.notice) { view.notice?.let { play.problem = it; model.send(TrackListIntent.DismissNotice) } }

    // Play was pressed before the songs were there: it starts as soon as they are.
    var waits by remember { mutableStateOf(false) }
    LaunchedEffect(screen is TrackListScreen.Loading) { if (screen !is TrackListScreen.Loading && waits) { waits = false; if (rows.isNotEmpty()) model.send(TrackListIntent.PlayAll) } }
    TvHolds(places, if (failed != null) TvRetry else RecordPlace.Play, again = failed != null)

    // A mix and Lieblingssongs are no playlists one could add.
    val over = LocalTvOver.current
    val more: (() -> Unit)? = if (route !is MusicRoute.Playlist || heart || empty != null) null else ({
        if (head != null) over.menu(TvPlace.Record) {
            listOf(TvMenuRow(translated("Als Nächstes"), Glyph.SkipOutline) { model.send(TrackListIntent.PlayAllNext) },
                   TvMenuRow(translated("Ans Ende der Warteschlange"), Glyph.Queue) { model.send(TrackListIntent.AddAllToQueue) },
                   TvMenuRow(translated("Zu Playlist hinzufügen"), Glyph.Plus) { session.edit.send(PlaylistEditIntent.OpenAdd(AddSubject.Playlist(route.id))) })
        }
    })
    if (failed != null) TvStatus(places, Glyph.WlanDisruption, translated(if (route is MusicRoute.Playlist) "Playlist nicht geladen" else "Songs nicht geladen"), failed.message, failed.retryLabel) { model.send(TrackListIntent.Retry) }
    else {
        val kind = if (heart) TvSleeveKind.Heart else if (head != null && head.cover == null && showsFour(head.mosaic)) TvSleeveKind.Four(head.mosaic) else TvSleeveKind.Cover
        TvRecord(places, art, head?.title, null, view.outage ?: head?.facts, kind, over = head?.caption, menu = more, above = { session.corner }, play = {
            // In an empty list it is quiet and without effect, yet it holds the focus: without any the remote would do nothing here.
            Box(if (empty != null) Modifier.alpha(TvSpec.idleButton) else Modifier) {
                TvButton(places, RecordPlace.Play, view.playLabel, Modifier.fillMaxWidth(), loading = waits, glyph = Glyph.Play, ground = true) { if (screen is TrackListScreen.Loading) waits = true else if (rows.isNotEmpty()) model.send(TrackListIntent.PlayAll) }
            }
        }) {
            if (empty == null) {
                TvWordButton(places, RecordPlace.Shuffle, Glyph.Shuffle, translated("Zufall")) { if (rows.isNotEmpty()) model.send(TrackListIntent.Shuffle) }
                head?.favourite?.let { on -> TvWordButton(places, RecordPlace.Heart, Glyph.Plus, translated("Merken (Musik)"), on, Glyph.Checkmark) { model.send(TrackListIntent.TogglePlaylistHeart) } }
                if (more != null) TvWordButton(places, RecordPlace.More, Glyph.More, translated("Mehr"), action = more)
            }
        }
        if (empty != null) Box(Modifier.padding(start = TvSpec.columnLeft).width(TvSpec.columnWidth).fillMaxHeight()) {
            val own = route is MusicRoute.Playlist || route is MusicRoute.Favourites
            TvStatus(places, if (heart) Glyph.Heart else Glyph.Queue, if (own) translated("Hier ist noch nichts") else empty.title, null, null) { }
        } else if (screen is TrackListScreen.Loaded) TvSongList(places, remember(rows) { rows.map(::TvSong) }, acts = { song ->
            val at = (song.place as TvSongAt).index
            shell.songRows(song, TvDeeds({ model.send(TrackListIntent.PlayNext(at)) }, { model.send(TrackListIntent.AddToQueue(at)) }, { model.send(TrackListIntent.SongMix(at)) }) { model.send(TrackListIntent.ToggleSongHeart(at)) })
        }) { song -> model.send(TrackListIntent.PlayFrom((song.place as TvSongAt).index)) }
        else TvSongsPlaceholder(TvSpec.songTop)
    }
    TvCorner(shell, places)
}

/** Four different covers make a picture; fewer do not. */
internal fun showsFour(covers: List<ImageUrls>): Boolean = covers.size >= 4 && covers.take(4).toSet().size == 4
