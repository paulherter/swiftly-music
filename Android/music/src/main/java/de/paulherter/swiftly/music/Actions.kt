package de.paulherter.swiftly.music

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.parts.SwiftlyMenuEntry
import de.paulherter.swiftly.design.parts.SwiftlyMenuItem
import de.paulherter.swiftly.design.parts.SwiftlyMenuLine
import de.paulherter.swiftly.design.parts.SwiftlyPressMenu
import de.paulherter.swiftly.design.parts.SwiftlyPressMenuShape
import de.paulherter.swiftly.design.parts.SwiftlySheetAction
import de.paulherter.swiftly.music.core.AddSubject
import de.paulherter.swiftly.music.core.AlbumCard
import de.paulherter.swiftly.music.core.ArtistRef
import de.paulherter.swiftly.music.core.CollectionAction
import de.paulherter.swiftly.music.core.CollectionIntent
import de.paulherter.swiftly.music.core.CollectionKind
import de.paulherter.swiftly.music.core.CollectionRef
import de.paulherter.swiftly.music.core.DownloadState
import de.paulherter.swiftly.music.core.EntityKind
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.music.core.SongRow
import de.paulherter.swiftly.music.core.Tile
import de.paulherter.swiftly.music.core.TileTarget
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlin.math.abs
import kotlin.math.sign
import kotlinx.coroutines.launch

// What can be done with a song, an album, a playlist or an artist (iOS `SongActions`, `ActionSheet`): one list, shown by "…" as a sheet and
// by holding as a menu.

/** [group]: a line stands between two groups where the menu is at its button. */
class Act(val symbol: String, val title: String, val destructive: Boolean = false, val group: Int = 0, val run: () -> Unit)

fun List<Act>.sheet(): List<SwiftlySheetAction> = map { SwiftlySheetAction(it.symbol, it.title, it.destructive, it.run) }
/** On the tablet a line stands between two groups, as in the menu at a button. */
private fun List<Act>.entries(): List<SwiftlyMenuItem> = flatMapIndexed { index, act ->
    val line = Theme.windowWide.value && index > 0 && act.group != this[index - 1].group
    listOfNotNull(SwiftlyMenuLine.takeIf { line }, SwiftlyMenuEntry(act.title, act.symbol, act.destructive, action = act.run))
}

fun pressMenu(shape: SwiftlyPressMenuShape = SwiftlyPressMenuShape.Tile, acts: () -> List<Act>) = SwiftlyPressMenu(shape) { acts().entries() }

/** What a page's own view model does with one of its songs. */
class SongDeeds(val next: () -> Unit, val last: () -> Unit, val mix: () -> Unit, val heart: () -> Unit, val load: () -> Unit, val unload: () -> Unit)

/** A song's menu, in the one order the app has. Lieblingssongs has no entry: the row's plus stands beside it. [here]: the page it opens from, which it does not lead to again. */
fun Shell.songActs(id: String, download: DownloadState?, albumId: String?, artists: List<ArtistRef>, artistId: String?, deeds: SongDeeds,
                   here: MusicRoute? = null): List<Act> = buildList {
    add(Act("plus", translated("Zu Playlist hinzufügen")) { addSong(id) })
    add(Act("forward.end", translated("Als Nächstes"), run = deeds.next))
    add(Act("music.note.list", translated("Ans Ende der Warteschlange"), run = deeds.last))
    add(Act("shuffle", translated("Mix zu diesem Song"), run = deeds.mix))
    downloadAct(download, deeds.load, deeds.unload)?.let(::add)
    if (albumId != null && here != MusicRoute.Album(albumId)) add(Act("square.stack", translated("Zum Album"), group = 2) { go(MusicRoute.Album(albumId)) })
    addAll(artistActs(artists, artistId, here))
}

/** The list of playlists for one song. */
internal fun Shell.addSong(id: String) = session.edit.send(PlaylistEditIntent.OpenAdd(AddSubject.Songs(listOf(id))))

private fun Shell.go(route: MusicRoute) = navigation.leave(route)
private fun Navigation.leave(route: MusicRoute) { playerOpen = false; open(route) }

/** A way to every artist of the song. */
fun Shell.artistActs(artists: List<ArtistRef>, artistId: String?, here: MusicRoute? = null): List<Act> {
    val known = artists.mapNotNull { artist -> artist.id?.let { it to artist.name } }.distinctBy { it.first }
    if (known.isEmpty() && artistId != null) return listOfNotNull(if (here == MusicRoute.Artist(artistId)) null else Act("person", translated("Zum Künstler"), group = 2) { go(MusicRoute.Artist(artistId)) })
    return known.filter { here != MusicRoute.Artist(it.first) }.map { (id, name) -> Act("person", translated("Zu %s", name), group = 2) { go(MusicRoute.Artist(id)) } }
}

/** Every artist of a line who has a page, by name. */
internal fun Shell.sleeveNames(artists: List<ArtistRef>): List<SleeveName> =
    artists.mapNotNull { artist -> artist.id?.let { id -> SleeveName(artist.name) { go(MusicRoute.Artist(id)) } } }

/** The line of artists: one opens at once, several ask which. */
fun Navigation.artistPick(artists: List<ArtistRef>, artistId: String?, menu: (Menu) -> Unit): (() -> Unit)? {
    val known = artists.mapNotNull { artist -> artist.id?.let { it to artist.name } }.distinctBy { it.first }
    val one = known.singleOrNull()?.first ?: artistId.takeIf { known.isEmpty() }
    return if (one != null) ({ leave(MusicRoute.Artist(one)) }) else if (known.isEmpty()) null
    else ({ menu(Menu(translated("Künstler"), known.map { (id, name) -> Act("person", name) { leave(MusicRoute.Artist(id)) } }, edge = WideMenuEdge.Leading, narrow = true)) })
}

fun downloadAct(state: DownloadState?, load: () -> Unit, unload: () -> Unit): Act? = when (state) {
    null -> null
    is DownloadState.Loaded -> Act("trash", translated("Download entfernen"), true, 1, unload)
    is DownloadState.Waiting, is DownloadState.Loading -> Act("stop.circle", translated("Download stoppen"), group = 1, run = unload)
    is DownloadState.NotLoaded, is DownloadState.Failed -> Act("tray.and.arrow.down", translated("Laden"), group = 1, run = load)
}

fun Shell.songActs(row: SongRow, deeds: SongDeeds, here: MusicRoute? = null): List<Act> =
    songActs(row.id, row.download, row.albumId, row.artists, row.artistId, deeds, here)

fun Shell.songActs(row: EntityRow, deeds: SongDeeds): List<Act> =
    songActs(row.id, row.download, row.albumId, row.artists, row.artistId, deeds)

fun collectionRef(kind: CollectionKind, id: String, title: String) = CollectionRef(kind, id, title, null, null, null, emptyList())

fun Shell.run(ref: CollectionRef, action: CollectionAction) = session.collection.send(CollectionIntent.Run(ref, action))

/**
 * Holding an album, a playlist or an artist. [own]: a playlist of the library, which can be renamed and deleted there. [favourite] and
 * [artistId]: what the tile knows of an album, which only the tablet's menu shows (iOS `wideRows`).
 */
fun Shell.collectionActs(ref: CollectionRef, downloaded: Boolean? = null, own: Boolean = false, favourite: Boolean? = null, artistId: String? = null): List<Act> =
    if (wide) wideCollectionActs(ref, downloaded, own, favourite, artistId) else phoneCollectionActs(ref, downloaded, own)

/** What plays it, then what is kept of it and what changes it. */
private fun Shell.wideCollectionActs(ref: CollectionRef, downloaded: Boolean?, own: Boolean, favourite: Boolean?, artistId: String?): List<Act> = buildList {
    val album = ref.kind == CollectionKind.ALBUM
    add(Act("play.fill", translated("Abspielen")) { run(ref, CollectionAction.PLAY) })
    add(Act("shuffle", translated("Zufall")) { run(ref, CollectionAction.SHUFFLE) })
    if (ref.kind == CollectionKind.ARTIST) return@buildList
    val subject = if (album) AddSubject.Album(ref.id) else AddSubject.Playlist(ref.id)
    add(Act("forward.end", translated("Als Nächstes")) { run(ref, CollectionAction.PLAY_NEXT) })
    add(Act("music.note.list", translated("Ans Ende der Warteschlange")) { run(ref, CollectionAction.ADD_TO_QUEUE) })
    add(Act("plus", translated("Zu Playlist hinzufügen"), group = 1) { session.edit.send(PlaylistEditIntent.OpenAdd(subject)) })
    if (album && favourite != null) add(Act(if (favourite) "checkmark" else "plus", translated("Merken (Musik)"), group = 1) {
        run(ref, if (favourite) CollectionAction.UNFAVOURITE else CollectionAction.FAVOURITE)
    })
    loadAct(ref, downloaded, 1)?.let(::add)
    if (album && artistId != null) add(Act("person", translated("Zum Künstler"), group = 1) { go(MusicRoute.Artist(artistId)) })
    // A single's cover plays it: only here is the way to its page.
    if (album) add(Act("chevron.right", translated("Album öffnen"), group = 1) { go(MusicRoute.Album(ref.id)) })
    addAll(ownActs(ref, own, 1))
}

private fun Shell.loadAct(ref: CollectionRef, downloaded: Boolean?, group: Int = 0): Act? = when (downloaded) {
    null -> null
    true -> Act("trash", translated("Download entfernen"), true, group) { run(ref, CollectionAction.REMOVE_DOWNLOAD) }
    false -> Act("tray.and.arrow.down", translated("Laden"), group = group) { run(ref, CollectionAction.DOWNLOAD) }
}

private fun Shell.ownActs(ref: CollectionRef, own: Boolean, group: Int = 0): List<Act> = if (!own || ref.kind != CollectionKind.PLAYLIST) emptyList() else listOf(
    Act("pencil", translated("Umbenennen"), group = group) { session.renamePlaylist(ref.id, ref.title) },
    Act("trash", translated("Playlist löschen"), true, group) { session.edit.send(PlaylistEditIntent.AskDelete(ref.id, ref.title)) })

private fun Shell.phoneCollectionActs(ref: CollectionRef, downloaded: Boolean?, own: Boolean): List<Act> = buildList {
    if (ref.kind == CollectionKind.ALBUM) add(Act("chevron.right", translated("Album öffnen")) { go(MusicRoute.Album(ref.id)) })
    add(Act("play.fill", translated("Abspielen")) { run(ref, CollectionAction.PLAY) })
    add(Act("shuffle", translated("Zufällig")) { run(ref, CollectionAction.SHUFFLE) })
    if (ref.kind != CollectionKind.ARTIST) {
        val subject = if (ref.kind == CollectionKind.ALBUM) AddSubject.Album(ref.id) else AddSubject.Playlist(ref.id)
        add(Act("plus", translated("Zu Playlist hinzufügen")) { session.edit.send(PlaylistEditIntent.OpenAdd(subject)) })
        add(Act("forward.end", translated("Als Nächstes")) { run(ref, CollectionAction.PLAY_NEXT) })
        add(Act("music.note.list", translated("Ans Ende der Warteschlange")) { run(ref, CollectionAction.ADD_TO_QUEUE) })
    }
    loadAct(ref, downloaded)?.let(::add)
    addAll(ownActs(ref, own))
}

fun Shell.albumActs(card: AlbumCard): List<Act> = 
    collectionActs(collectionRef(CollectionKind.ALBUM, card.id, card.title), favourite = card.favourite, artistId = card.artistId)

/** Null: a song, which has its own menu. */
val EntityRow.ref: CollectionRef?
    get() = when (kind) {
        EntityKind.ALBUM -> collectionRef(CollectionKind.ALBUM, id, title)
        EntityKind.ARTIST -> collectionRef(CollectionKind.ARTIST, id, title)
        EntityKind.PLAYLIST -> collectionRef(CollectionKind.PLAYLIST, id, title)
        EntityKind.SONG -> null
    }

/** Only collections have a menu on Start and in the lists of tiles. */
fun Shell.tileMenu(tile: Tile): SwiftlyPressMenu? {
    val ref = (tile.target as? TileTarget.Collection)?.collection?.takeIf { it.kind != CollectionKind.AUDIOBOOK } ?: return null
    return pressMenu(if (ref.kind == CollectionKind.ARTIST) SwiftlyPressMenuShape.Round else SwiftlyPressMenuShape.Tile) { collectionActs(ref, tile.downloaded.takeIf { ref.kind != CollectionKind.ARTIST }) }
}

/** A single plays at once, everything else opens. */
fun Shell.openOrPlay(route: MusicRoute?, trackCount: UInt?, title: String) {
    if (route is MusicRoute.Album && trackCount == 1u) run(collectionRef(CollectionKind.ALBUM, route.id, title), CollectionAction.PLAY) else open(route)
}

/** One side of a row that can be pulled. */
class Swipe(val glyph: Glyph, val label: String, val tone: Color, val run: () -> Unit)

/** **A row that can be pulled** (iOS `SongSwipe`), on its [ground] while it is: past the threshold the action happens on release, and the row comes back. */
@Composable
fun SwipeRow(right: Swipe?, left: Swipe?, modifier: Modifier = Modifier, ground: Color = Theme.reason, content: @Composable () -> Unit) {
    val scope = rememberCoroutineScope()
    val haptics = LocalSwiftlyHaptics.current
    val far = with(LocalDensity.current) { SwipeFar.dp.toPx() }
    val at = remember { Animatable(0f) }
    val sides = listOfNotNull(right, left)
    Box(modifier.semantics { customActions = sides.map { side -> CustomAccessibilityAction(side.label) { side.run(); true } } }.draggable(
        rememberDraggableState { delta ->
            val before = at.value
            val raw = (before + delta).coerceIn(if (left == null) 0f else -2 * far, if (right == null) 0f else 2 * far)
            scope.launch { at.snapTo(raw) }
            if (abs(before) < far && abs(raw) >= far) haptics.select()
        }, Orientation.Horizontal, enabled = sides.isNotEmpty(),
        onDragStopped = {
            val end = at.value
            if (abs(end) >= far) (if (end.sign > 0) right else left)?.run?.invoke()
            scope.launch { at.animateTo(0f, Motion.toss()) }
        })) {
        val side = if (at.value > 0f) right else if (at.value < 0f) left else null
        if (side != null) Box(Modifier.matchParentSize().background(side.tone.copy(alpha = if (abs(at.value) >= far) 1f else 0.45f)),
                              contentAlignment = if (at.value > 0f) Alignment.CenterStart else Alignment.CenterEnd) {
            Symbol(side.glyph, 22.dp, Modifier.padding(horizontal = Theme.edgeSpacing), color = Theme.font)
        }
        Box(Modifier.graphicsLayer { translationX = at.value }.then(if (side != null) Modifier.background(ground) else Modifier)) { content() }
    }
}

private const val SwipeFar = 96

/** Right: next; left: into Lieblingssongs and out again. */
fun nextSwipe(run: () -> Unit) = Swipe(Glyph.SkipOutline, translated("Als Nächstes"), Theme.pressedArea, run)
fun heartSwipe(favourite: Boolean, run: () -> Unit) =
    Swipe(if (favourite) Glyph.Minus else Glyph.Plus, translated(if (favourite) "Aus Lieblingssongs entfernen" else "Zu Lieblingssongs hinzufügen"), Theme.accent, run)
