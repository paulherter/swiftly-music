package de.paulherter.swiftly.music

import android.app.Activity
import android.util.Log
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import de.paulherter.swiftly.music.core.SupportModelInterface
import de.paulherter.swiftly.music.core.SupportPlatformKind
import de.paulherter.swiftly.music.core.SupportStatusInfo
import java.util.TimeZone
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first

/** A plan the store has: `monthly`, `yearly` or `lifetime`, with the store's own price. */
data class PlanOffer(val productId: String, val plan: String, val price: String)

/** One purchase as the store signed it, for the devices this one shares its support with. */
class StorePurchase(val json: String, val signature: String)

/** **Where a plan is bought.** Each build brings its own (`src/play`, `src/direct`: `storeChannel`); the answers are Compose state. */
interface SupportChannel {
    /** Something can be bought here. Without it no hint, no row and no page show. */
    val available: Boolean
    /** Empty until the store has answered. */
    val plans: List<PlanOffer>
    /** The store answered and has no price: the page says so and asks again on a tap. */
    val pricesUnavailable: Boolean
    /** The plans that are owned, as signed. */
    val purchases: List<StorePurchase> get() = emptyList()
    fun connect()
    /** The app came back, or the user asks for what they bought. */
    fun refresh()
    /** "Wiederherstellen" on the TV: what comes back says thanks, as on Apple TV. */
    fun restore() = refresh()
    /** "Google Play erneut fragen". */
    fun askAgain()
    /** The page with the plans stands: missing prices are asked for more often. */
    fun areaShown(open: Boolean)
    fun buy(activity: Activity, productId: String)
}

/** What a channel hands back. */
interface SupportBuyer {
    /** The [plan] is owned since [since] (ms). [fresh]: bought just now, so it says thanks; a restore at the start does not. */
    fun owns(since: Long, fresh: Boolean, plan: String? = null)
    /** The store answered: no plan is owned any more (refunded, lapsed). Never after an error. */
    fun ownsNothing()
    /** The store has said everything that is owned. */
    fun answered() = Unit
}

/** A build that sells nothing. */
object NoStore : SupportChannel {
    override val available = false
    override val plans = emptyList<PlanOffer>()
    override val pricesUnavailable = false
    override fun connect() = Unit
    override fun refresh() = Unit
    override fun askAgain() = Unit
    override fun areaShown(open: Boolean) = Unit
    override fun buy(activity: Activity, productId: String) = Unit
}

/** Debug only (`MusicProofSupport`): made-up prices and a purchase without a store, so the pages can be walked through. */
internal class MadeUpStore(private val buyer: SupportBuyer) : SupportChannel {
    override val available = true
    override val plans = listOf(PlanOffer(PlayPurchases.MONTHLY, "monthly", "2,99 €"), PlanOffer(PlayPurchases.YEARLY, "yearly", "19,99 €"), PlanOffer(PlayPurchases.LIFETIME, "lifetime", "49,99 €"))
    override val pricesUnavailable = false
    override fun connect() = Unit
    override fun refresh() = Unit
    override fun askAgain() = Unit
    override fun areaShown(open: Boolean) = Unit
    override fun buy(activity: Activity, productId: String) = buyer.owns(System.currentTimeMillis(), fresh = true, plans.firstOrNull { it.productId == productId }?.plan)
}

/**
 * **"Swiftly unterstützen"** (iOS `SupportModel` with `MusicSupport`): the status, when the hint may come, the page, and the way from there to
 * the looks and back. The rules are the core's; the purchase is the [channel]'s. Main thread only.
 */
@Stable
class Support(private val model: SupportModelInterface, private val looks: Looks, private val clock: () -> Long = System::currentTimeMillis,
              /** Nothing is sold here, and the page with the code is the way to the support ([Way]). */
              val byCode: Boolean = false, channel: (SupportBuyer) -> SupportChannel) : SupportBuyer {
    private val launched = clock()
    private var own by mutableStateOf(model.status().supporter)
    /** A plan was bought in this device's store: only that can be shared with other devices. */
    var bought by mutableStateOf(model.status().run { supporter && source == STORE })
        private set
    internal var onAnswered: () -> Unit = {}
    /** What the ticket of the thank-you page says: the store tells it anew with every start. */
    var plan by mutableStateOf<String?>(null)
        private set
    var sinceMillis by mutableStateOf<Long?>(null)
        private set
    val channel: SupportChannel = channel(this)

    /** Bought here, or in Swiftly Player on this device. */
    val isSupporter: Boolean get() = own || looks.supporter
    /** The rows "Swiftly unterstützen": gone for whoever supports, and where they would lead nowhere. */
    val asks: Boolean get() = (channel.available || byCode) && !isSupporter
    /** The support comes only from Swiftly Player on this device, so a scanned code is the player's to answer. */
    val ofPlayer: Boolean get() = !own && looks.supporter

    /** The hint on Start. */
    var hint by mutableStateOf(false)
        private set
    var pageOpen by mutableStateOf(false)
        private set
    /** Counts the visits of the page: each one begins anew. */
    var visits by mutableIntStateOf(0)
        private set
    /** The page says thanks for a purchase. */
    var thanks by mutableStateOf(false)
        private set
    /** A purchase went through while the page was away: its thanks still have to come. */
    var thanksDue by mutableStateOf(false)
        private set
    /** The look the last purchase switched on; the thanks stand on it. */
    var kept by mutableStateOf<String?>(null)
        private set
    /** "Look ausprobieren": this look is wanted, the page with the looks comes next. */
    var wanted by mutableStateOf<String?>(null)
        private set
    /** The page of the settings that comes once this one is gone. */
    var next by mutableStateOf<SettingsPage?>(null)
        private set
    /** Pages with the looks that stand. */
    var looksPages by mutableIntStateOf(0)

    private var begun = false

    /** Once per launch: the store, then the hint by the core's rules a minute later. */
    suspend fun run(playerOpen: () -> Boolean) {
        if (!begun) {
            begun = true
            keep { model.recordLaunch(seconds()) }
            channel.connect()
        }
        delay(QUIET_MS)
        snapshotFlow { channel.available }.first { it }
        evaluate(playerOpen())
    }

    /** The app is in front again. */
    fun returned() { if (begun) channel.refresh() }

    fun evaluate(playerOpen: Boolean) {
        if (!channel.available || !asks || hint || pageOpen) return
        val now = clock()
        val decision = model.decide(seconds(), playerOpen, (now - launched) / 1000.0, SupportPlatformKind.ANDROID, TimeZone.getDefault().getOffset(now) / 1000L)
        if (!decision.showsCard) return
        // Recorded the moment it appears: closing it needs no answer, the next one is 60 days away.
        keep { model.recordNoticeShown(seconds()) }
        hint = true
    }

    fun closeHint() { hint = false }

    /** Opens the page. A look being tried on waits for the purchase. */
    fun open() {
        looks.waitForSupport()
        kept = null
        thanks = false
        thanksDue = false
        show()
    }

    /** The thanks as a page of their own: the store confirmed later. */
    fun showThanks() {
        thanksDue = false
        thanks = true
        if (!pageOpen) show()
    }

    fun close() {
        pageOpen = false
        looks.supportClosed()
    }

    /** The page goes first, then the looks open (`SupportHost`). */
    fun tryLook(id: String) { close(); wanted = id }

    /** From the support page to one of the settings; it goes first, too. */
    internal fun leadTo(page: SettingsPage) { close(); next = page }
    internal fun led(): SettingsPage? = next.also { next = null }

    /** A page with the looks stands: it takes the wish. */
    fun looksShown() {
        val id = wanted ?: return
        wanted = null
        looks.pick(looks.named(id))
    }

    override fun owns(since: Long, fresh: Boolean, plan: String?) {
        bought = true
        supports(STORE, since, fresh, plan)
    }

    /** Another device of this person shared its support. What was bought here stays above it. */
    internal fun received(since: Long, fresh: Boolean, plan: String?) { if (!bought) supports(KEY, since, fresh, plan) }

    private fun supports(source: String, since: Long, fresh: Boolean, plan: String?) {
        this.plan = plan
        sinceMillis = since
        keep { model.setStatus(SupportStatusInfo(true, source, since / 1000.0)) }
        own = true
        hint = false
        if (!fresh) return looks.follow(null)
        kept = looks.purchased()
        if (pageOpen) thanks = true else thanksDue = true
    }

    /** Only a status from the store goes with it. */
    override fun ownsNothing() {
        bought = false
        end(STORE)
    }

    override fun answered() = onAnswered()

    /** The support from another device ended. A purchase here that still counts gives it back. */
    internal fun receivedEnded() { if (end(KEY)) channel.refresh() }

    private fun end(from: String): Boolean {
        if (model.status().run { !supporter || source != from }) return false
        keep { model.setStatus(SupportStatusInfo(false, null, null)) }
        own = false
        plan = null
        sinceMillis = null
        looks.supportEnded()
        return true
    }

    /** `MusicProofSupport`: `hint`, `thanks`, `store` (only the made-up prices), else the page. */
    internal fun prove(scene: String) {
        when (scene) {
            "hint" -> hint = true
            "store" -> Unit
            "thanks" -> { open(); owns(clock(), fresh = true, "yearly") }
            else -> open()
        }
    }

    private fun show() { visits++; pageOpen = true }
    private fun seconds() = clock() / 1000.0
    private fun keep(act: () -> Unit) { runCatching(act).onFailure { Log.w("SwiftlyMusic", "support: $it") } }

    private companion object {
        /** The core's quiet first minute and a little. */
        const val QUIET_MS = 61_000L
        /** Where the support comes from, in the core's words: this device's store, or another device. */
        const val STORE = "store"
        const val KEY = "key"
    }
}

/**
 * **What Google Play's purchase list means**, without its types, so a JVM test can check it. Only the plans count; a pending purchase owns
 * nothing yet. The store's status goes when no plan is purchased any more, never on an error.
 */
internal object PlayPurchases {
    /**
     * Play Console, for Swiftly Music's own package: subscriptions `supporter` (base plan `monthly`) and `supporter_yearly` (base plan `yearly`),
     * in-app product `supporter_lifetime`. Named as the player's; the App Store's names are longer than the 40 characters Play allows.
     */
    const val MONTHLY = "supporter"
    const val YEARLY = "supporter_yearly"
    const val LIFETIME = "supporter_lifetime"
    val ALL = setOf(MONTHLY, YEARLY, LIFETIME)

    /** Without the page with the plans on screen, Play is asked for missing prices once in this time at most (ms). */
    const val PRICES_PAUSE = 60_000L

    /**
     * The products to ask Play for once more, only ever those without a price. "Google Play erneut fragen" ([pressed]) always asks. The return
     * to the app asks while the page is open, else once in [PRICES_PAUSE], and never while an answer is still on its way. [now] and [askedAt]
     * are times of the clock that only runs forward.
     */
    fun pricesToAsk(priced: Set<String>, asking: Boolean, pressed: Boolean, areaOpen: Boolean, now: Long, askedAt: Long?): Set<String> {
        val due = areaOpen || askedAt == null || now - askedAt >= PRICES_PAUSE
        return if (pressed || !asking && due) ALL - priced else emptySet()
    }

    /** `lifetime`, `yearly`, `monthly`; null for a product that is no plan. */
    fun plan(products: List<String>): String? = when {
        LIFETIME in products -> "lifetime"
        YEARLY in products -> "yearly"
        MONTHLY in products -> "monthly"
        else -> null
    }

    class Seen(val products: List<String>, val purchased: Boolean)

    /** No plan is owned any more. */
    fun nothingOwned(seen: List<Seen>): Boolean = seen.none { it.purchased && plan(it.products) != null }
}
