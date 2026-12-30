package de.paulherter.swiftly.music

import android.os.SystemClock
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import de.paulherter.swiftly.music.core.ConnectionCheck
import de.paulherter.swiftly.music.core.FailKind
import de.paulherter.swiftly.music.core.FailReason
import de.paulherter.swiftly.music.core.PlayState
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.first

/** **The server is back**, told once for the whole app (iOS `ServerReturn`): pages, covers and the player listen. */
object ServerReturn {
    var round by mutableIntStateOf(0)
        private set

    fun happened() { round++ }

    /** Waits until the server has answered again after [seen]. */
    suspend fun after(seen: Int) { snapshotFlow { round }.first { it != seen } }
}

/** Short at first, then twice a minute. */
internal fun pauseBefore(turn: Int): Long = longArrayOf(3_000, 6_000, 12_000, 24_000).getOrElse(turn) { 30_000 }

/**
 * **Whether a page's outage is really over.** The sentence also goes while a list that never loaded shows its placeholders: the server is
 * back once the page stands on content without it.
 */
internal class OutageMemory {
    private var away = false

    fun returned(silent: Boolean, loaded: Boolean, online: Boolean): Boolean {
        if (silent) { away = true; return false }
        if (!away || !loaded) return false
        away = false
        // Without a network the core takes the sentence back as well: no return.
        return online
    }
}

/** **Start reads again after half a minute away** (iOS `StartModel.staleAfter`); a shorter look at another app asks nothing. */
internal class TimeAway {
    private var left: Long? = null

    fun left(now: Long) { left = now }

    /** Back in front: whether the page is stale. Counts once. */
    fun stale(now: Long): Boolean = (left?.let { now - it >= STALE_MS } ?: false).also { left = null }

    private companion object { const val STALE_MS = 30_000L }
}

/**
 * **Whether "the connection broke off" is still true.** The core's sentence stays until something plays; a server that has answered since
 * makes it wrong. The song stays stopped: music never starts by itself minutes later.
 */
internal class ServerLoss {
    private var song: String? = null
    /** [ServerReturn.round] when the song stopped. */
    private var since: Int? = null

    fun stands(now: String?, lost: Boolean, round: Int): Boolean {
        if (!lost) { since = null; return false }
        if (since == null || song != now) { since = round; song = now }
        return since == round
    }

    companion object {
        /** Stopped for want of the server or the network, not because of the song. */
        fun stopped(state: PlayState): Boolean {
            val reason = (state as? PlayState.Failed)?.reason ?: return false
            return reason is FailReason.Offline || reason is FailReason.Engine && reason.kind == FailKind.NETWORK
        }
    }
}

/**
 * **A server that comes back tells nobody**, so whoever [waits] for one asks now and then, while someone looks. One small call, not the
 * page's own: a page without content would swap its message for placeholders on every try. [tries] outlives a try that failed.
 */
@Composable
internal fun KnockAtServer(session: MusicSession, waits: Boolean, tries: IntArray = remember { intArrayOf(0) }) {
    val asks = waits && session.inFront && session.online
    LaunchedEffect(asks) {
        while (asks) {
            delay(pauseBefore(tries[0]++))
            if (session.checkConnection() is ConnectionCheck.Ok) session.serverReturned()
        }
    }
}

/**
 * The page asks again once the server is back, and tells the others when its own outage ended. [loaded]: it stands on content. [failed]: it
 * never got any and says so. [front]: false while another page covers it.
 */
@Composable
internal fun FollowServer(session: MusicSession, outage: String?, loaded: Boolean, failed: Boolean, front: Boolean = true, retry: () -> Unit) {
    val silent = outage != null || failed
    val memory = remember { OutageMemory() }
    val tries = remember { intArrayOf(0) }
    LaunchedEffect(silent, loaded) {
        if (loaded && !silent) tries[0] = 0
        if (memory.returned(silent, loaded, session.online)) session.serverReturned()
    }
    val waits by rememberUpdatedState(silent)
    val again by rememberUpdatedState(retry)
    LaunchedEffect(Unit) {
        // A server that breaks off some requests and answers others "returns" all the time.
        var asked: Long? = null
        snapshotFlow { ServerReturn.round }.drop(1).collect {
            val time = SystemClock.elapsedRealtime()
            if (waits && asked.let { it == null || time - it >= pauseBefore(0) }) { asked = time; again() }
        }
    }
    KnockAtServer(session, silent && front, tries)
}

/**
 * The sentence about an outage comes in above everything else. A list keeps the row it stood on, so at its very top the sentence would
 * hide behind the title: there the list stays at the top instead. Whoever has scrolled keeps the place.
 */
@Composable
internal fun OutageInSight(list: LazyListState, outage: String?) =
    InSight(list, outage, { list.firstVisibleItemIndex == 0 && list.firstVisibleItemScrollOffset == 0 }) { list.requestScrollToItem(0) }

/** The same for what stands [first] in the list: a part that loads later than the rest and belongs above it comes in in sight. */
@Composable
internal fun FirstInSight(list: LazyListState, first: Any?) {
    val shown = remember(list) { arrayOf(first) }
    SideEffect {
        if (first != shown[0] && list.firstVisibleItemIndex == 0 && list.firstVisibleItemScrollOffset == 0) list.requestScrollToItem(0)
        shown[0] = first
    }
}

/** The same over a grid. */
@Composable
internal fun OutageInSight(grid: LazyGridState, outage: String?) =
    InSight(grid, outage, { grid.firstVisibleItemIndex == 0 && grid.firstVisibleItemScrollOffset == 0 }) { grid.requestScrollToItem(0) }

@Composable
private fun InSight(state: Any, outage: String?, atTop: () -> Boolean, stay: () -> Unit) {
    val shown = remember(state) { booleanArrayOf(outage != null) }
    SideEffect {
        if (outage != null && !shown[0] && atTop()) stay()
        shown[0] = outage != null
    }
}
