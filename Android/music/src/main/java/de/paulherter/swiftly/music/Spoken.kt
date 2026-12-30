package de.paulherter.swiftly.music

import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import de.paulherter.swiftly.music.core.DownloadState
import de.paulherter.swiftly.shared.translated

// What TalkBack says where the picture alone tells it (iOS `accessibilityLabel` of the rows).

/** A row in one sentence: its words, then what its marks mean. */
internal fun spoken(title: String, line: String? = null, favourite: Boolean = false, loaded: String? = null, duration: String? = null, song: Boolean = true): String =
    listOfNotNull(title, line, if (favourite) translated(if (song) "In Lieblingssongs" else "Gemerkt (Musik)") else null, loaded, duration).filter { it.isNotEmpty() }.joinToString(", ")

/** What a song's download mark says; nothing while there is none. */
internal val DownloadState.word: String?
    get() = when (this) {
        is DownloadState.NotLoaded -> null
        is DownloadState.Waiting, is DownloadState.Loading -> translated("Lädt")
        is DownloadState.Loaded -> translated("Geladen")
        is DownloadState.Failed -> translated("Laden fehlgeschlagen, erneut versuchen")
    }

/** One stop for the whole row; the song that plays is the selected one. The buttons in it stay stops of their own. */
internal fun Modifier.speaks(words: String, playing: Boolean = false): Modifier = semantics(mergeDescendants = true) {
    contentDescription = words
    if (playing) selected = true
}

/** TalkBack jumps from heading to heading. */
internal fun Modifier.asHeading(): Modifier = semantics { heading() }
