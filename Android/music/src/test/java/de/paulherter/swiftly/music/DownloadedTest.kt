package de.paulherter.swiftly.music

import android.app.Application
import de.paulherter.swiftly.music.core.DownloadState
import de.paulherter.swiftly.music.core.EntityKind
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.shared.translated
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The tablet's tiles of Geladen (iOS `WideDownloadedPage`). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class DownloadedTest {
    private fun row(id: String, download: DownloadState, kind: EntityKind = EntityKind.PLAYLIST) = EntityRow(
        key = "playlist:$id", kind = kind, id = id, title = id, line = "3 von 12 Songs", images = null, tintKey = null, favourite = false, trackCount = null, albumId = null,
        artistId = null, downloaded = download is DownloadState.Loaded, artists = emptyList(), download = download, playing = false)

    @Test fun whatStillLoadsStandsFirstAndTheSingleSongsLast() {
        val rows = listOf(row("swiftly-songs", DownloadState.Waiting), row("a", DownloadState.Loaded), row("b", DownloadState.Failed), row("c", DownloadState.Loaded), row("d", DownloadState.Loading(1uL, 4uL)))
        assertEquals(listOf("b", "d", "a", "c", "swiftly-songs"), downloadedOrder(rows).map { it.id })
    }

    @Test fun theLineSaysWhatTheDownloadDoes() {
        assertEquals("3 von 12 Songs", downloadedLine(row("a", DownloadState.Loading(3uL, 12uL))))
        assertEquals(translated("Wartet"), downloadedLine(row("a", DownloadState.Waiting)))
        assertEquals(translated("Playlist nicht geladen"), downloadedLine(row("a", DownloadState.Failed)))
        assertEquals(translated("Album nicht geladen"), downloadedLine(row("a", DownloadState.Failed, EntityKind.ALBUM)))
    }

    @Test fun theMenuEndsWithTheWayOutOfTheDownload() {
        val all = listOf(Act("play.fill", "play") { }, Act("plus", "add") { })
        fun symbols(row: EntityRow) = downloadedActs(row, all, stop = { }, remove = { }).map { it.symbol }
        assertEquals(listOf("play.fill", "plus", "trash"), symbols(row("a", DownloadState.Loaded)))
        assertEquals(listOf("play.fill", "plus", "stop.circle"), symbols(row("a", DownloadState.Loading(0uL, 0uL))))
        assertEquals("a failed one can go too", "trash", symbols(row("a", DownloadState.Failed)).last())
        for (id in listOf(FAVOURITES, "swiftly-songs")) assertEquals(listOf("play.fill", "trash"), symbols(row(id, DownloadState.Loaded)))
    }
}
