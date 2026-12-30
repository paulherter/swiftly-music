package de.paulherter.swiftly.music

import android.os.Build
import android.util.Base64
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import de.paulherter.swiftly.music.core.ReceiveStep
import de.paulherter.swiftly.music.core.ReceivedNow
import de.paulherter.swiftly.music.core.ReceivedSupport
import de.paulherter.swiftly.music.core.ReceiveModel
import de.paulherter.swiftly.music.core.ShareAgain
import de.paulherter.swiftly.music.core.ShareDevice
import de.paulherter.swiftly.music.core.ShareModel
import de.paulherter.swiftly.music.core.SharePurchase
import de.paulherter.swiftly.music.core.ShareStep
import de.paulherter.swiftly.music.core.ShareText
import de.paulherter.swiftly.music.core.SharedDevice
import de.paulherter.swiftly.music.core.SharedDevices
import de.paulherter.swiftly.music.tv.isTv
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Texts
import de.paulherter.swiftly.shared.translated
import java.text.DateFormat
import java.util.Date
import java.util.Locale
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** Letters and digits of a code. */
internal const val SHARE_CODE = 8
private const val STORE_MS = 5_000L

/** The app's one holder over the core's `ShareModel`: connecting, listing, removing. It lives as long as the app, so "connected" arrives also when the page is gone. */
@Stable
internal class GiveRun(private val share: Share) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    var step by mutableStateOf(ShareProof.step ?: ShareStep.Idle)
        private set
    /** The core's list, read again after every call: which of two answers counts is its business. */
    var devices by mutableStateOf(ShareProof.devices ?: SharedDevices.Loading)
        private set
    /** Raised when the page closes: a late answer does not come back onto it. */
    private var turn = 0
    private val session get() = share.session
    private val model: ShareModel by lazy { session.core.shareModel(session.locale) }
    /** The store has named its purchases once since the start. */
    private val named = CompletableDeferred<Unit>()

    private fun purchases(): List<SharePurchase> =
        (ShareProof.purchase?.let(::listOf) ?: session.support.channel.purchases).map { SharePurchase.Play(it.json, it.signature) }

    /** Right after a cold start (a scanned link) the store may still be asked. One that never answers is waited for once. */
    suspend fun storeNamed() {
        if (session.support.channel === NoStore || purchases().isNotEmpty()) return
        withTimeoutOrNull(STORE_MS) { named.await() }
        named.complete(Unit)
    }

    /** The purchases for a step someone waits for. Without any, the core says that this device has no purchase of its own. */
    private suspend fun bought(): List<SharePurchase> {
        storeNamed()
        return purchases().also { check(it.isNotEmpty() || !session.support.bought) { "the store named no purchase" } }
    }

    private suspend fun <T> ask(call: suspend (ShareModel) -> T): Result<T> = withContext(Dispatchers.IO) {
        runCatching { call(model) }.onFailure { Share.log("give ${it.javaClass.simpleName}") }
    }

    /** A running subscription or a second purchase reaches the connected devices. The core sends nothing when there are none, and at most once a day. */
    fun renew() {
        named.complete(Unit)
        val bought = purchases()
        if (bought.isEmpty() || bought.size == 1 && session.support.plan == "lifetime") return
        scope.launch { ask { it.renew(bought) } }
    }

    /** Looks at a typed or scanned code; also "Erneut versuchen". A device being connected right now is not left for another one. */
    fun look(code: String) {
        if (step is ShareStep.Connecting) return
        val mine = ++turn
        step = ShareStep.Looking
        scope.launch {
            val answer = ask { it.look(code, bought()) }.getOrNull()
            if (mine == turn) step = answer ?: broken()
        }
    }

    /** [replace]: the id of the device that leaves, chosen by the owner where the question names some. */
    fun confirm(replace: String?) {
        val now = step as? ShareStep.Confirm ?: return
        if (now.replaces.isNotEmpty() && replace == null) return
        val mine = turn
        step = ShareStep.Connecting(now.device, now.name)
        scope.launch {
            val answer = ask { it.confirm(replace) }.getOrNull()
            if (mine == turn) step = answer ?: broken()
            // Connected is connected, also when the page was closed meanwhile: the list shows it.
            if (answer is ShareStep.Done || mine != turn) load()
        }
    }

    fun close() {
        if (ShareProof.step != null) return
        turn++
        if (step !is ShareStep.Idle) runCatching { model.closePage() }
        step = ShareStep.Idle
    }

    fun load() {
        if (ShareProof.devices != null) return
        // "Erneut versuchen" shows at once that something happens; a list on screen stays.
        if (devices is SharedDevices.Failed) devices = SharedDevices.Loading
        scope.launch {
            val answer = ask { it.loading(); it.load(bought()); it.devices() }.getOrNull()
            if (answer != null) devices = answer else if (devices !is SharedDevices.Found) devices = SharedDevices.Failed(failure())
        }
    }

    /** This device's store has named no purchase. */
    suspend fun boughtNothing(): Boolean = runCatching { bought() }.getOrNull()?.isEmpty() == true

    /** The device with this code waits half an hour while its owner buys. Nobody waits for the answer. */
    fun hold(code: String) { scope.launch { ask { it.hold(code) } } }

    /** [failed] gets what went wrong. One device at a time. */
    fun remove(device: SharedDevice, failed: (String) -> Unit) {
        scope.launch {
            val bought = runCatching { bought() }.getOrElse { failed(failure().shown()); return@launch }
            if (ask { it.removing(device.id) }.getOrDefault(false) != true) return@launch
            devices = model.devices()
            ask { it.remove(device.id, bought) }.getOrElse { failure() }?.let { failed(it.shown()) }
            devices = model.devices()
        }
    }

    private fun broken(): ShareStep = ShareStep.Failed(failure(), ShareAgain.SAME_CODE)
}

/** The app's one holder over the core's `ReceiveModel`: the code on screen, and the support that came with it. */
@Stable
internal class ReceiveRun(private val share: Share) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    var step by mutableStateOf(ShareProof.receiving ?: ReceiveStep.Idle)
        private set
    /** Why a support this device had by being connected ended. */
    var ended by mutableStateOf<String?>(null)
        private set
    private var turn = 0
    private var checking = false
    private val session get() = share.session
    private val model: ReceiveModel by lazy { session.core.receiveModel(if (session.app.isTv) ShareDevice.ANDROID_TV else ShareDevice.ANDROID, Build.MODEL.orEmpty(), session.locale) }

    private suspend fun <T> ask(call: suspend (ReceiveModel) -> T): Result<T> = withContext(Dispatchers.IO) {
        runCatching { call(model) }.onFailure { Share.log("receive ${it.javaClass.simpleName}") }
    }

    /** Whether the service is asked decides the core. */
    fun check() {
        if (checking) return
        checking = true
        scope.launch {
            try {
                val stored = ask { it.received(share.held) }.getOrNull() ?: return@launch
                follow(stored)
                if (stored.support is ReceivedSupport.Active || stored.support is ReceivedSupport.Ended) ask { it.check(share.held) }.getOrNull()?.let(::follow)
            } finally { checking = false }
        }
    }

    /** Asks for a code and waits for the other device; the code before is void, and one that ran out is replaced by itself. */
    fun open() {
        if (ShareProof.receiving != null) return
        val mine = ++turn
        step = ReceiveStep.Opening
        scope.launch {
            var now = ask { it.open() }.getOrNull()
            while (mine == turn && now is ReceiveStep.Showing) {
                step = now
                now = ask { it.wait() }.getOrNull()
            }
            // The page went while the code was on its way: nobody will see it, so nobody waits for it.
            if (mine != turn && step is ReceiveStep.Idle) runCatching { model.closePage() }
            // The status follows the licence even when the page was left in the last second.
            ask { it.received(share.held) }.getOrNull()?.let(::follow)
            if (mine == turn) step = now ?: ReceiveStep.Failed(failure())
        }
    }

    fun close() {
        if (ShareProof.receiving != null) return
        turn++
        runCatching { model.closePage() }
        step = ReceiveStep.Idle
    }

    /** Seconds left for the code on screen. */
    fun left(): Int = if (ShareProof.receiving != null) 272 else runCatching { model.left()?.toInt() }.getOrNull() ?: 0

    /** Brings the support the app reads in line with the licence. A purchase in this device's own store stays above it. */
    private fun follow(now: ReceivedNow) {
        val held = share.holds
        share.held = now.hold
        when (val support = now.support) {
            is ReceivedSupport.Active -> {
                ended = null
                session.support.received((support.since * 1000).toLong(), fresh = !held, if (support.monthly) "monthly" else if (support.yearly) "yearly" else "lifetime")
            }
            is ReceivedSupport.Ended -> {
                ended = support.why.shown()
                if (held) session.support.receivedEnded()
            }
            ReceivedSupport.None, ReceivedSupport.Unreadable -> Unit
        }
    }
}

private fun failure() = ShareText(translated("Das hat nicht geklappt."), null)

/** The sentence with its day written the way the app's language writes days. */
internal fun ShareText.shown(): String = date?.let { text.replace("%@", day(it)) } ?: text

internal fun day(seconds: Double): String = DateFormat.getDateInstance(DateFormat.LONG, Locale.forLanguageTag(Texts.language)).format(Date((seconds * 1000).toLong()))

/** What a field for the code keeps of the typed text. A pasted link carries the code behind its "#". */
internal fun typedCode(text: String): String = text.substringAfterLast('#').uppercase(Locale.ROOT).filter { it in 'A'..'Z' || it in '0'..'9' }.take(SHARE_CODE)

/** "Warte auf Freigabe · noch 4:32". */
internal fun waitLine(left: Int): String = translated("Warte auf Freigabe · noch %lld:%@", left / 60, (left % 60).toString().padStart(2, '0'))

internal val ShareDevice.glyph: Glyph
    get() = when (this) {
        ShareDevice.IPHONE, ShareDevice.ANDROID -> Glyph.Phone
        ShareDevice.IPAD -> Glyph.Tablet
        ShareDevice.APPLE_TV, ShareDevice.ANDROID_TV -> Glyph.Tv
        ShareDevice.MAC, ShareDevice.LINUX, ShareDevice.WINDOWS -> Glyph.Laptop
        ShareDevice.ENGINE -> Glyph.Server
    }

/** Debug only: made-up states for pictures (`MusicProofShare` `devices`, `empty`, `confirm`, `replace`, `done`, `code`), and a purchase of the test service's chain. */
private object ShareProof {
    private val scene: String? = if (BuildConfig.DEBUG) MusicProof["MusicProofShare"] else null
    private val two = listOf(SharedDevice("a", ShareDevice.ANDROID_TV, "Wohnzimmer · Swiftly Music", 1_796_000_000.0), SharedDevice("b", ShareDevice.WINDOWS, "PC · Swiftly Music", 1_797_000_000.0))

    val devices: SharedDevices? = when (scene) {
        "devices" -> SharedDevices.Found(two, null)
        "empty" -> SharedDevices.Found(emptyList(), null)
        else -> null
    }
    val step: ShareStep? = when (scene) {
        "confirm" -> ShareStep.Confirm(ShareDevice.WINDOWS, "Computer · PC", emptyList())
        "replace" -> ShareStep.Confirm(ShareDevice.WINDOWS, "Computer · PC", two)
        "done" -> ShareStep.Done(ShareDevice.WINDOWS, "PC")
        else -> null
    }
    val receiving: ReceiveStep? = if (scene == "code") ReceiveStep.Showing("ABCD-2345", "https://swiftlyplayer.com/t/music#ABCD2345") else null

    /** Base64 of the purchase JSON, a dot, its signature. */
    val purchase: StorePurchase? = (if (BuildConfig.DEBUG) MusicProof["MusicProofPassProof"] else null)?.let { proof ->
        runCatching { StorePurchase(String(Base64.decode(proof.substringBefore('.'), Base64.DEFAULT)), proof.substringAfter('.')) }.getOrNull()
    }
}
