package de.paulherter.swiftly.music

import android.system.Os
import android.util.Log
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import de.paulherter.swiftly.design.parts.SwiftlyRow
import de.paulherter.swiftly.design.parts.SwiftlyRowMode
import de.paulherter.swiftly.design.parts.SwiftlySettingGroup
import de.paulherter.swiftly.music.core.receivedSupportHeld
import de.paulherter.swiftly.music.host.AndroidKeyValueStore
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.translated
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay

/**
 * **One support on all of a person's own devices** (the player's `share` package, `Sources/Shared/ShareRun.swift`). Only in builds made with
 * `-Pshare=true`; `src/noshare` stands in otherwise. Whoever bought in the store of this device connects others ("Verbundene Geräte"); whoever
 * has the support on another device gets it here ("Ich bin schon Unterstützer"). Rules, states and problem texts are the core's; [give] and
 * [receive] hold them, the pages are in `SharePages.kt`. No price, no link, no other way to buy.
 */
class Share(internal val session: MusicSession) {
    init {
        // Debug proof runs: the service on this device, with a purchase of its test chain.
        if (BuildConfig.DEBUG) MusicProof["MusicProofPassService"]?.let { runCatching { Os.setenv("SWIFTLY_PASS_SERVICE", it, true) } }
    }

    private val support get() = session.support
    private val store = AndroidKeyValueStore.of(session.app)
    internal val give = GiveRun(this)
    internal val receive = ReceiveRun(this)
    /** A support from another device ended: the line that says so. */
    internal val ended: String? get() = receive.ended

    /** The app came to the front, also at its start: a received support may have ended. Nothing is asked on a device that was never connected. */
    fun inFront() = receive.check()

    /** The store has named the purchases: connected devices keep theirs. A purchase of this device may have ended; a received support stands behind it. */
    fun storeAnswered() {
        give.renew()
        receive.check()
    }

    /** Where the support of this device comes from and since when its licence is missing: the core's own word (`hold.rs`), only kept here. */
    internal var held: String
        get() = store.get(HELD)?.decodeToString().orEmpty()
        set(value) { if (value != held) store.set(HELD, value.encodeToByteArray()) }
    internal val holds: Boolean get() = receivedSupportHeld(held)

    /** The link of a scanned code and when it came, until "Gerät verbinden" takes it. */
    private var link by mutableStateOf<Pair<String, Long>?>(null)
    /** "Gerät verbinden" is on screen and takes a link itself. */
    private var connecting = false
    /** Scanned by someone who has nothing to share yet: the code waits at the service while they buy. */
    private var buying by mutableStateOf<String?>(null)

    internal fun linkCame(text: String) { link = text to System.currentTimeMillis() }

    private fun toPlayer(code: String): Boolean = PlayerNote.trusted(session.app) && runCatching {
        session.app.startActivity(PlayerNote.connects(code))
    }.onFailure { log("player ${it.javaClass.simpleName}") }.isSuccess

    /** Hands the link out once. A code lives five minutes, so an older one (the app asked for a sign-in first) is dropped. */
    private fun takeLink(): String? = link?.let { (text, at) -> link = null; text.takeIf { fresh(at) } }
    private fun fresh(at: Long): Boolean = System.currentTimeMillis() - at in 0 until LINK_LIFE

    /**
     * Opens "Gerät verbinden" for a link. The page only looks at the code; connecting stays the person's own tap. Without the support the
     * support page comes first, whatever the service says to the code; after a purchase the question about the scanned device follows, without scanning again.
     */
    @Composable
    internal fun LinkWatcher(navigation: Navigation) {
        val came = link
        LaunchedEffect(came) {
            when {
                came == null || connecting -> Unit
                !fresh(came.second) -> link = null
                else -> {
                    buying = null
                    val code = typedCode(came.first)
                    if (!support.isSupporter) give.storeNamed()
                    // The purchase is in Swiftly Player on this device: it connects the one with the code.
                    if (support.ofPlayer && toPlayer(code)) { link = null; return@LaunchedEffect }
                    // Held or not: a code the service did not take is told after the purchase, by the page that looks at it.
                    if (support.channel.available && !support.isSupporter && give.boughtNothing()) { link = null; support.open(); buying = code; give.hold(code) }
                    else { support.close(); navigation.leavePlayer(MusicRoute.Settings(SettingsPage.ConnectDevice)) }
                }
            }
        }
        val waits = buying
        val calm = !support.pageOpen && !support.thanksDue
        LaunchedEffect(waits, calm) {
            if (waits == null || !calm) return@LaunchedEffect
            // The thanks may follow the support page by themselves.
            delay(THANKS_AFTER)
            buying = null
            if (support.isSupporter) link = waits to System.currentTimeMillis()
        }
    }

    /** On the page: [took] gets the link that led here, or one that comes while it is open. */
    @Composable
    internal fun LinkTaker(took: (String) -> Unit) {
        DisposableEffect(Unit) { connecting = true; onDispose { connecting = false } }
        val came = link
        LaunchedEffect(came) { takeLink()?.let(took) }
    }

    @Composable
    internal fun Page(shell: Shell, page: SettingsPage) = when (page) {
        SettingsPage.Devices -> DevicesPage(shell, give)
        SettingsPage.ConnectDevice -> ConnectDevicePage(shell, this)
        SettingsPage.Receive -> ReceivePage(shell, receive)
        else -> Unit
    }

    /** The profile's row under the look. Without a store that sells there is no "Swiftly unterstützen", and the way to the support of another device needs none. */
    @Composable
    internal fun ProfileRows(open: (SettingsPage) -> Unit, mark: (SettingsPage) -> Modifier) {
        if (support.bought) SwiftlySettingGroup { Leads(Glyph.Laptop, translated("Verbundene Geräte"), modifier = mark(SettingsPage.Devices)) { open(SettingsPage.Devices) } }
        else if (!support.channel.available && !support.byCode && !support.isSupporter) SwiftlySettingGroup { ReceiveRow(mark(SettingsPage.Receive)) { open(SettingsPage.Receive) } }
    }

    /** In the support page: the way for someone who has the support on another device. */
    @Composable
    internal fun SheetRow() = SwiftlySettingGroup(margin = 0.dp) { ReceiveRow { support.leadTo(SettingsPage.Receive) } }

    @Composable
    private fun ReceiveRow(modifier: Modifier = Modifier, open: () -> Unit) =
        SwiftlyRow(SwiftlyRowMode.Navigation, translated("Ich bin schon Unterstützer"), modifier, icon = slot(Glyph.Heart),
                   under = receive.ended ?: translated("Hol dir deine Looks und Icons von einem Gerät, auf dem du sie schon hast."), look = RowLook, action = open)

    internal companion object {
        const val BUILT = true
        private const val HELD = "support.received"
        private const val LINK_LIFE = 5 * 60_000L
        private const val THANKS_AFTER = 800L

        fun log(what: String) { Log.i(LogTag, "share: $what") }
    }
}
