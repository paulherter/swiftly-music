package de.paulherter.swiftly.music.tv

import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.artistActs
import de.paulherter.swiftly.music.core.AddSubject
import de.paulherter.swiftly.music.core.CollectionAction
import de.paulherter.swiftly.music.core.CollectionKind
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.music.run
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.translated

// What can be done with one song or one tile (`MusicTVSongMenu.swift`), on every page the same and in the same order.

/** What the page's own model does with one of its songs. [heart]: null where the server does not tell the heart. */
internal class TvDeeds(val next: () -> Unit, val last: () -> Unit, val mix: () -> Unit, val heart: (() -> Unit)?)

/** [here]: the page it opens from, which it does not lead to again. */
internal fun Shell.songRows(song: TvSong, deeds: TvDeeds, here: MusicRoute? = null): List<TvMenuRow> = buildList {
    add(TvMenuRow(translated("Als Nächstes"), Glyph.SkipOutline, run = deeds.next))
    add(TvMenuRow(translated("Ans Ende der Warteschlange"), Glyph.Queue, run = deeds.last))
    add(TvMenuRow(translated("Zu Playlist hinzufügen"), Glyph.Plus) { session.edit.send(PlaylistEditIntent.OpenAdd(AddSubject.Songs(listOf(song.track)))) })
    add(TvMenuRow(translated("Mix zu diesem Song"), Glyph.Shuffle, run = deeds.mix))
    deeds.heart?.let { add(heartRow(translated("Lieblingssongs"), song.favourite, it)) }
    val album = song.albumId?.let { MusicRoute.Album(it) }
    if (album != null && album != here) add(TvMenuRow(translated("Zum Album"), Glyph.Pile) { open(album) })
    addAll(artistActs(song.artists, song.artistId, here).tvRows())
}

/** An album, a playlist or an artist without its page: the core reads the songs itself. Nothing for anything else. */
internal fun Shell.tileRows(entry: TvEntry): List<TvMenuRow> {
    val ref = entry.collection ?: return emptyList()
    return buildList {
        add(TvMenuRow(translated("Abspielen"), Glyph.Play) { run(ref, CollectionAction.PLAY) })
        add(TvMenuRow(translated("Zufall"), Glyph.Shuffle) { run(ref, CollectionAction.SHUFFLE) })
        if (ref.kind == CollectionKind.ARTIST) return@buildList
        add(TvMenuRow(translated("Als Nächstes"), Glyph.SkipOutline) { run(ref, CollectionAction.PLAY_NEXT) })
        add(TvMenuRow(translated("Ans Ende der Warteschlange"), Glyph.Queue) { run(ref, CollectionAction.ADD_TO_QUEUE) })
        val subject = if (ref.kind == CollectionKind.ALBUM) AddSubject.Album(ref.id) else AddSubject.Playlist(ref.id)
        add(TvMenuRow(translated("Zu Playlist hinzufügen"), Glyph.Plus) { session.edit.send(PlaylistEditIntent.OpenAdd(subject)) })
        val heart = entry.favourite
        if (heart != null && ref.kind == CollectionKind.ALBUM) add(heartRow(translated("Merken (Musik)"), heart) { run(ref, if (heart) CollectionAction.UNFAVOURITE else CollectionAction.FAVOURITE) })
        addAll(artistActs(entry.artists, entry.artistId).tvRows())
    }
}

/** One word in both states, a check while it is on: as the button under a sleeve. */
private fun heartRow(title: String, on: Boolean, run: () -> Unit) = TvMenuRow(title, if (on) Glyph.Checkmark else Glyph.Plus, run = run)
