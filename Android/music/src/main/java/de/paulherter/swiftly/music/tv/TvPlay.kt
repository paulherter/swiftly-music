package de.paulherter.swiftly.music.tv

import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.PageModel
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.collectionRef
import de.paulherter.swiftly.music.core.AlbumCard
import de.paulherter.swiftly.music.core.ArtistRef
import de.paulherter.swiftly.music.core.CollectionAction
import de.paulherter.swiftly.music.core.CollectionIntent
import de.paulherter.swiftly.music.core.CollectionKind
import de.paulherter.swiftly.music.core.CollectionRef
import de.paulherter.swiftly.music.core.EntityKind
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.music.core.GenreIntent
import de.paulherter.swiftly.music.core.GenreScreen
import de.paulherter.swiftly.music.core.GridKind
import de.paulherter.swiftly.music.core.ImageUrls
import de.paulherter.swiftly.music.core.PinnedView
import de.paulherter.swiftly.music.core.StartGridItem
import de.paulherter.swiftly.music.core.Tile
import de.paulherter.swiftly.music.core.TileTarget
import de.paulherter.swiftly.music.core.TrackListIntent
import de.paulherter.swiftly.music.core.TrackListScreen
import de.paulherter.swiftly.music.core.TrackListView
import de.paulherter.swiftly.music.genre
import de.paulherter.swiftly.music.mix
import de.paulherter.swiftly.music.openOrPlay
import de.paulherter.swiftly.music.playlist
import de.paulherter.swiftly.music.ref
import de.paulherter.swiftly.music.route
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** One tile of the TV pages, whatever part of the core it comes from: the start grid, a rail, "Mehr von". */
internal data class TvEntry(val id: String, val target: TileTarget, val title: String, val line: String?, val images: ImageUrls?, val mosaic: List<ImageUrls>, val tintKey: String?, val trackCount: UInt?,
                            /** Null: not known, or it has no heart. */
                            val favourite: Boolean? = null, val artists: List<ArtistRef> = emptyList(), val artistId: String? = null) {
    constructor(tile: Tile) : this(tile.rowKey, tile.target, tile.title, tile.line, tile.images, tile.mosaic, tile.tintKey, tile.trackCount, tile.favourite, artistId = tile.artistId)
    constructor(item: StartGridItem) : this(item.id, item.target, item.title, item.line ?: songs(item.trackCount) ?: word(item.kind), item.image, emptyList(), item.tintKey, item.trackCount, item.favourite, artistId = item.artistId)
    constructor(card: AlbumCard) : this(card.rowKey, TileTarget.Collection(collectionRef(CollectionKind.ALBUM, card.id, card.title)), card.title, card.line, card.images, emptyList(), card.tintKey, card.trackCount, card.favourite, artistId = card.artistId)

    /** Lieblingssongs, the first of the playlists. */
    constructor(heart: PinnedView) : this("favourites", TileTarget.Favourites, heart.title, heart.line, null, emptyList(), null, null)

    val isArtist: Boolean get() = (target as? TileTarget.Collection)?.collection?.kind == CollectionKind.ARTIST || outside?.startsWith("artist:") == true
    /** What the core can play and queue as a whole; audiobooks are not Music's. */
    val collection: CollectionRef? get() = (target as? TileTarget.Collection)?.collection?.takeIf { it.kind != CollectionKind.AUDIOBOOK }
    /** The key of something the library lacks. */
    val outside: String? get() = (target as? TileTarget.Outside)?.key
    val isFavourites: Boolean get() = target is TileTarget.Favourites
    val picture: ImageUrls? get() = images ?: mosaic.firstOrNull()

    /** The line under the title on top of Start: the quiet line, and the songs where it does not say them already. */
    val facts: String get() = songs(trackCount).let { songs -> listOfNotNull(line, songs.takeIf { it != line }).filter { it.isNotEmpty() }.joinToString(" · ") }

    private companion object {
        fun songs(count: UInt?): String? = count?.let { translated("%d Songs", it.toInt()) }
        fun word(kind: GridKind): String? = when (kind) {
            GridKind.ALBUM -> translated("Album")
            GridKind.PLAYLIST -> translated("Playlist")
            else -> null
        }
    }
}

/** An album, a playlist or an artist of a mixed list; null for a song, which is a row. */
internal fun entityEntry(row: EntityRow): TvEntry? = row.ref?.let { TvEntry(row.key, TileTarget.Collection(it), row.title, if (it.kind == CollectionKind.ARTIST) null else row.line, row.images, emptyList(), row.tintKey, row.trackCount,
    if (row.kind == EntityKind.ALBUM) row.favourite else null, row.artists, row.artistId) }

/** The routes with a page on the TV ([TvPage]). */
internal val MusicRoute.onTv: Boolean
    get() = when (this) {
        is MusicRoute.Album, is MusicRoute.Playlist, is MusicRoute.Favourites, is MusicRoute.Mix, is MusicRoute.Artist, is MusicRoute.ArtistTop, is MusicRoute.ArtistAlbums, is MusicRoute.Genre, is MusicRoute.Rail,
        is MusicRoute.OutsideAlbum, is MusicRoute.OutsideArtist, is MusicRoute.Fetching, is MusicRoute.Approvals -> true
        else -> false
    }

internal val LocalTvPlay = compositionLocalOf<TvPlay> { error("outside of the TV app") }

/** **What a press on a tile does, and the remote's playback key on it** (`MusicTVPlay`): the press opens the page, the key plays at once. */
@Stable
internal class TvPlay(private val session: MusicSession, private val scope: CoroutineScope, private val over: TvOver) {
    /** Why nothing plays, in the core's words; the root shows it. */
    var problem: String? by mutableStateOf(null)
    private var running: Job? = null

    fun press(shell: Shell, entry: TvEntry) {
        running?.cancel()
        val route = entry.target.route
        // An album and an artist have a page with the button; a song is asked for in a menu.
        if (route == null && entry.outside != null) return over.menu(TvPlace.Middle, askTitle(session, entry)) { askRows(session, entry) }
        if (route != null && route.onTv) shell.openOrPlay(route, entry.trackCount, entry.title) else play(entry.target)
    }

    fun play(target: TileTarget) {
        running?.cancel()
        problem = null
        when (target) {
            is TileTarget.Collection -> session.collection.send(CollectionIntent.Run(target.collection, CollectionAction.PLAY))
            is TileTarget.Favourites -> start(session.playlist(null), ::answer, { it.notice }, TrackListIntent.PlayAll)
            is TileTarget.Mix -> start(session.mix(target.target), ::answer, { it.notice }, TrackListIntent.PlayAll)
            is TileTarget.Genre -> start(session.genre(target.name), { view ->
                when (val screen = view.screen) {
                    is GenreScreen.Loading -> null
                    is GenreScreen.Loaded -> READY
                    is GenreScreen.Empty -> screen.title
                    is GenreScreen.Error -> screen.message
                }
            }, { it.notice }, GenreIntent.PLAY_MIX)
            is TileTarget.Outside -> Unit
        }
    }

    /** Null: still loading; [READY]: it can play; else why not. */
    private fun answer(view: TrackListView): String? = when (val screen = view.screen) {
        is TrackListScreen.Loading -> null
        is TrackListScreen.Loaded -> READY
        is TrackListScreen.Empty -> screen.title
        is TrackListScreen.Error -> screen.message
    }

    /** Loads the thing as its page would, plays it, and stays until the music is there: a mix fetches its songs after the intent and says in its notice when that fails. */
    private fun <V, I> start(model: PageModel<V, I>, answer: (V) -> String?, notice: (V) -> String?, play: I) {
        val before = session.now.entry
        running = scope.launch {
            val watch = launch { model.keepCurrent() }
            withTimeoutOrNull(PATIENCE_MS) {
                val came = snapshotFlow { answer(model.view) }.first { it != null }
                if (came != READY) { problem = came; return@withTimeoutOrNull }
                model.send(play)
                val end = snapshotFlow { notice(model.view) ?: READY.takeIf { session.now.entry != before } }.first { it != null }
                if (end != READY) problem = end
            }
            watch.cancel()
        }
    }

    private companion object {
        const val READY = ""
        const val PATIENCE_MS = 25_000L
    }
}
