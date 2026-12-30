package de.paulherter.swiftly.music

import android.content.Intent
import android.util.Log
import androidx.compose.runtime.snapshotFlow
import de.paulherter.swiftly.music.core.AlbumIntent
import de.paulherter.swiftly.music.core.AlbumScreen
import de.paulherter.swiftly.music.core.EntityKind
import de.paulherter.swiftly.music.core.LibraryScreen
import de.paulherter.swiftly.music.core.RailKind
import de.paulherter.swiftly.music.core.SignInIntent
import de.paulherter.swiftly.music.core.SignInStep
import de.paulherter.swiftly.music.core.TileTarget
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * **Debug builds only: the app shows a page by itself**, for screenshots on the emulator without tapping (iOS `MusicProof`). A value
 * is an extra of the start intent; without one of them nothing here does anything. A run is silent, the time runs as usual.
 *
 * - `MusicProofAddress`: the sign-in's address page with this address in the field.
 * - `MusicProofSignIn` `address|name|password`: signs in to a test server, unless an account is there.
 * - `MusicProofTab` `start`, `library`, `search`.
 * - `MusicProofRoute` `album` (the first album on Start, with `MusicProofPick` the n-th) or `MusicProofAlbum` with an id.
 * - `MusicProofRoute` also `genre`, `mix` (the first on Start), `all`, `genres` (the longer list of a row), `artist`, `playlist` (the first of the library), `favourites`, `downloaded`, `requests`, `approvals`, or a page of the
 *   settings by its name (`Profile`, `Playback`, `Look` …). `MusicProofCapsule` `albums`, `artists`, `songs`, `playlists`: the library on it.
 *   `MusicProofSearch`: this text in the search.
 * - `MusicSimilarHeading` `1`: the queue has a heading over the songs that came by themselves.
 * - `MusicProofHolen` `album`, `artist`, `fetching`, `approvals`, `search`, `page`: made-up requests ([RequestsProof]); the first four open that page, `MusicProofHolenKey` picks the album.
 * - `MusicProofPlay` `play` or `shuffle`: plays that album. `MusicProofSheet` `open`, `lyrics`, `queue`, `more`, `sleep`, `devices`: the big player over it.
 * - `MusicProofScroll` n: Start or the album starts at its n-th row.
 *
 * - `MusicProofSupport` `hint`, `page`, `thanks`: the hint on Start, the support page, its thank-you, with made-up prices and purchases.
 * - `MusicProofShare` `devices`, `empty`, `confirm`, `replace`, `done`, `code`: made-up states of the pages `Devices`, `ConnectDevice`, `Receive` (`-Pshare=true`).
 *   `MusicProofPassService`, `MusicProofPassProof`: the test service on this device and a purchase of its chain.
 * - `MusicProofKeys` `1`: the TV's player keeps its buttons.
 * - `MusicProofTv` `who`: the TV asks "Wer hört?". `renew`: its page for a sign-in that ran out, for the account in use.
 *
 * Every step says in the log (`SwiftlyMusic`, `[proof]`) that it stands, or what did not come.
 */
object MusicProof {
    private var values: Map<String, String> = emptyMap()

    /** Read before the first use of the session. */
    fun read(intent: Intent?) {
        if (!BuildConfig.DEBUG) return
        val extras = intent?.extras ?: return
        val found = Keys.mapNotNull { key -> extras.getString(key)?.let { key to it } }.toMap()
        if (found.isNotEmpty()) values = found
    }

    operator fun get(key: String): String? = values[key]
    val runs: Boolean get() = values.isNotEmpty()
    val muted: Boolean get() = runs

    /** Goes where the values say, once. */
    suspend fun run(session: MusicSession, navigation: Navigation) {
        if (!runs || ran) return
        ran = true
        this["MusicProofSignIn"]?.split("|", limit = 3)?.takeIf { it.size == 3 && session.active == null }?.let { (address, name, password) ->
            session.send(SignInIntent.SubmitAddress(address, emptyList()))
            wait("the name and password page") { session.signIn.step == SignInStep.CREDENTIALS } ?: return
            session.send(SignInIntent.SubmitCredentials(name, password))
            wait("the account") { session.active != null } ?: return
        }
        this["MusicProofTab"]?.let { tab -> Region.entries.firstOrNull { it.name.equals(tab, ignoreCase = true) }?.let { if (it != navigation.region) navigation.select(it) } }
        if (session.active == null) return
        RequestsProof.route?.let(navigation::open)
        this["MusicProofRoute"]?.let { name ->
            val kind = when (name) { "artist" -> EntityKind.ARTIST; "playlist" -> EntityKind.PLAYLIST; else -> null }
            if (kind != null) {
                fun first() = (session.library.view.screen as? LibraryScreen.Loaded)?.rows?.firstOrNull { it.kind == kind }
                wait("the first $name") { first() != null } ?: return
                first()?.route?.let(navigation::open)
            }
            if (name == "genre" || name == "mix") {
                fun first() = session.rails.rails.flatMap { it.tiles }.map { it.target }.firstOrNull { if (name == "mix") it is TileTarget.Mix else it is TileTarget.Genre }
                wait("the first $name on Start") { first() != null } ?: return
                first()?.route?.let(navigation::open)
            }
            when (name) { "all" -> MusicRoute.Rail(RailKind.Added); "genres" -> MusicRoute.Rail(RailKind.Genres); "favourites" -> MusicRoute.Favourites; "downloaded" -> MusicRoute.Downloaded; "requests" -> MusicRoute.Fetching; "approvals" -> MusicRoute.Approvals
                else -> SettingsPage.entries.firstOrNull { it.name == name }?.let { MusicRoute.Settings(it) } }?.let(navigation::open)
        }
        val album = this["MusicProofAlbum"] ?: if (this["MusicProofRoute"] != "album" && this["MusicProofPlay"] == null) null else {
            val pick = this["MusicProofPick"]?.toIntOrNull() ?: 0
            wait("an album on Start") { albums(session).size > pick } ?: return
            albums(session)[pick]
        }
        if (album != null && this["MusicProofRoute"] != "start") navigation.open(MusicRoute.Album(album))
        val play = this["MusicProofPlay"]
        if (album != null && play != null) {
            coroutineScope {
                val model = session.album(album)
                val current = launch { model.keepCurrent() }
                val loaded = wait("the songs of the album") { model.view.screen is AlbumScreen.Loaded }
                if (loaded != null) model.send(if (play == "shuffle") AlbumIntent.Shuffle else AlbumIntent.PlayAll)
                current.cancel()
            }
            wait("a song that plays") { session.now.playing } ?: return
        }
        if (this["MusicProofSheet"] != null) {
            wait("a song for the player") { session.now.trackId != null } ?: return
            navigation.playerOpen = true
            navigation.playerSheet = PlayerSheet.entries.firstOrNull { it.name.equals(this["MusicProofSheet"], ignoreCase = true) }
        }
        this["MusicProofSupport"]?.let { scene -> delay(SUPPORT_MS); session.support.prove(scene) }
        Log.i(LogTag, "[proof] stands")
    }

    private var ran = false

    private fun albums(session: MusicSession): List<String> =
        session.rails.rails.flatMap { it.tiles }.mapNotNull { (it.target.route as? MusicRoute.Album)?.id }.distinct()

    /** Waits for the state; null and a line in the log when it does not come. */
    private suspend fun wait(what: String, holds: () -> Boolean): Unit? {
        val came = withTimeoutOrNull(LONGEST_MS) { snapshotFlow(holds).first { it } }
        Log.i(LogTag, if (came != null) "[proof] there: $what" else "[proof] did not come: $what")
        return if (came != null) Unit else null
    }

    private const val LONGEST_MS = 30_000L
    /** Start has settled by then. */
    private const val SUPPORT_MS = 3_000L

    private val Keys = listOf("MusicProofAddress", "MusicProofSignIn", "MusicProofTab", "MusicProofRoute", "MusicProofPick",
        "MusicProofAlbum", "MusicProofPlay", "MusicProofSheet", "MusicProofScroll", "MusicProofKeys", "MusicProofCapsule", "MusicProofSearch", "MusicProofHolen", "MusicProofHolenKey", "MusicSimilarHeading", "MusicProofTv", "MusicProofSupport",
        "MusicProofShare", "MusicProofPassService", "MusicProofPassProof")
}
