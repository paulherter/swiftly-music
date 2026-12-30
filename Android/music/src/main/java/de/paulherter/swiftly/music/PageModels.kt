package de.paulherter.swiftly.music

import android.util.Log
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import de.paulherter.swiftly.music.core.ArtistIntent
import de.paulherter.swiftly.music.core.ArtistView
import de.paulherter.swiftly.music.core.Change
import de.paulherter.swiftly.music.core.DeviceApprovalIntent
import de.paulherter.swiftly.music.core.DeviceApprovalView
import de.paulherter.swiftly.music.core.DownloadedIntent
import de.paulherter.swiftly.music.core.DownloadedView
import de.paulherter.swiftly.music.core.GenreIntent
import de.paulherter.swiftly.music.core.GenreView
import de.paulherter.swiftly.music.core.MixSuggestionTarget
import de.paulherter.swiftly.music.core.RailKind
import de.paulherter.swiftly.music.core.RailListIntent
import de.paulherter.swiftly.music.core.RailListView
import de.paulherter.swiftly.music.core.RailListVm
import de.paulherter.swiftly.music.core.TrackListIntent
import de.paulherter.swiftly.music.core.TrackListView
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/**
 * A page's view model as the page reads it: what to show ([view]) and where the intents go. It belongs to the opened page, so a page that
 * comes back into view shows what it showed and loads nothing again.
 */
@Stable
class PageModel<V, I>(private val read: () -> V, private val deliver: (I) -> Unit, private val changed: suspend (ULong) -> Change, private val load: I? = null) {
    var view: V by mutableStateOf(read())
        private set
    private var loaded = false

    fun send(intent: I) = deliver(intent)

    /** Loads once, then keeps [view] current until the caller's scope ends. */
    suspend fun keepCurrent() {
        if (!loaded) { loaded = true; load?.let(deliver) }
        follow(changed) { view = off(read) }
    }
}

/** The model [name] of the opened page, kept current while the page is on screen. */
@Composable
fun <V, I> keptModel(name: String = "model", make: () -> PageModel<V, I>): PageModel<V, I> =
    kept(name, make).also { model -> LaunchedEffect(model) { model.keepCurrent() } }

fun MusicSession.artist(id: String): PageModel<ArtistView, ArtistIntent> =
    core.artistVm(locale, id, player).let { vm ->
        vm.setMissingReleases(requestsVm)
        PageModel(vm::view, vm::send, vm::changed, ArtistIntent.Load)
    }

/** A playlist; without an id Lieblingssongs. */
fun MusicSession.playlist(id: String?): PageModel<TrackListView, TrackListIntent> =
    core.playlistVm(locale, id, player).let { PageModel(it::view, it::send, it::changed, TrackListIntent.Load) }

fun MusicSession.artistTop(id: String, name: String): PageModel<TrackListView, TrackListIntent> =
    core.artistTopVm(locale, id, name, player).let { PageModel(it::view, it::send, it::changed, TrackListIntent.Load) }

fun MusicSession.mix(target: MixSuggestionTarget): PageModel<TrackListView, TrackListIntent> =
    core.mixVm(locale, target, player).let { PageModel(it::view, it::send, it::changed, TrackListIntent.Load) }

fun MusicSession.genre(name: String): PageModel<GenreView, GenreIntent> =
    core.genreVm(locale, name, player).let { PageModel(it::view, it::send, it::changed, GenreIntent.LOAD) }

fun MusicSession.railList(kind: RailKind): PageModel<RailListView, RailListIntent> = railList(core.railListVm(locale, kind))
fun MusicSession.artistAlbums(id: String): PageModel<RailListView, RailListIntent> = railList(core.artistAlbumsVm(locale, id))
private fun railList(vm: RailListVm): PageModel<RailListView, RailListIntent> = PageModel(vm::view, vm::send, vm::changed, RailListIntent.LOAD)

fun MusicSession.downloaded(): PageModel<DownloadedView, DownloadedIntent> =
    core.downloadedVm(locale).let { PageModel(it::view, it::send, it::changed, DownloadedIntent.Load) }

fun MusicSession.deviceApproval(): PageModel<DeviceApprovalView, DeviceApprovalIntent> =
    core.deviceApprovalVm(locale).let { PageModel(it::view, it::send, it::changed, DeviceApprovalIntent.Load) }

internal infix fun UInt.has(part: UInt): Boolean = (this and part) != 0u

internal suspend fun <T> off(read: () -> T): T = withContext(Dispatchers.Default) { read() }

/**
 * Waits for the core and has [read] fetch the parts that moved, until the caller's scope ends. It starts at version 0, so whatever
 * changed before the first wait is read too. A failed wait is logged and tried again.
 */
internal suspend fun follow(changed: suspend (ULong) -> Change, read: suspend (UInt) -> Unit) {
    var seen = 0uL
    while (true) {
        val change = try {
            changed(seen)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(LogTag, "waiting for a change failed", e)
            delay(RETRY_MS)
            continue
        }
        seen = change.version
        read(change.parts)
    }
}

private const val RETRY_MS = 1000L
