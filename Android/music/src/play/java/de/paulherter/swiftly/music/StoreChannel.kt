package de.paulherter.swiftly.music

import android.app.Activity
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.android.billingclient.api.AcknowledgePurchaseParams
import com.android.billingclient.api.BillingClient
import com.android.billingclient.api.BillingClientStateListener
import com.android.billingclient.api.BillingFlowParams
import com.android.billingclient.api.BillingResult
import com.android.billingclient.api.PendingPurchasesParams
import com.android.billingclient.api.ProductDetails
import com.android.billingclient.api.Purchase
import com.android.billingclient.api.PurchasesUpdatedListener
import com.android.billingclient.api.QueryProductDetailsParams
import com.android.billingclient.api.QueryPurchasesParams

internal fun storeChannel(context: Context, buyer: SupportBuyer): SupportChannel = PlayChannel(context.applicationContext, buyer)

/** The page with the code, beside the plans: for whoever has the support on another device. */
internal object Way {
    const val BY_CODE = false
    const val TITLE = "Ich bin schon Unterstützer"
    const val LINE = "Scann den Code mit dem Handy, auf dem du Unterstützer bist. Oder tipp ihn dort im Profil unter „Verbundene Geräte“ ein."
    const val TV_LINE = LINE
}

/**
 * **Google Play Billing** (the player's `PlayChannel`, without tips). Every purchase is acknowledged and never consumed: Play then lists it on
 * every device of that Google account, the only way to get the status back after a reinstall without a server of our own. Without Play the
 * connection fails, [available] stays false and nothing asks for support. Every error ends in the log.
 */
private class PlayChannel(context: Context, private val buyer: SupportBuyer) : SupportChannel {
    override var available by mutableStateOf(false)
        private set
    override var plans by mutableStateOf<List<PlanOffer>>(emptyList())
        private set
    override var pricesUnavailable by mutableStateOf(false)
        private set

    override var purchases = emptyList<StorePurchase>()
        private set

    /** Billing answered; the entry stays even when Play delivers no prices. */
    private var connected = false
    /** Product queries on their way (two are sent); prices count as missing only once none is. */
    private var running = 0
    /** Every plan that has a price. The page gets them together: half the offer would be a trap. */
    private var priced: List<PlanOffer> = emptyList()
    private var askedAt: Long? = null
    private var areaOpen = false
    private var details: Map<String, ProductDetails> = emptyMap()
    /** Purchases this process started; only these say thanks. */
    private val started = mutableSetOf<String>()
    private val main = Handler(Looper.getMainLooper())

    private val listener = PurchasesUpdatedListener { result, purchases ->
        main.post {
            when (result.responseCode) {
                BillingClient.BillingResponseCode.OK -> purchases.orEmpty().forEach { handle(it, fresh = true) }
                BillingClient.BillingResponseCode.USER_CANCELED -> log("cancelled")
                BillingClient.BillingResponseCode.ITEM_ALREADY_OWNED -> refresh()
                else -> log("purchase", result)
            }
        }
    }

    private val client: BillingClient? = runCatching {
        BillingClient.newBuilder(context)
            .setListener(listener)
            .enablePendingPurchases(PendingPurchasesParams.newBuilder().enableOneTimeProducts().build())
            .enableAutoServiceReconnection()
            .build()
    }.onFailure { log("no client: $it") }.getOrNull()

    override fun connect() {
        val c = client ?: return
        // One attempt at a time; Billing reconnects by itself after that.
        if (c.connectionState == BillingClient.ConnectionState.CONNECTING || c.connectionState == BillingClient.ConnectionState.CONNECTED) return
        runCatching {
            c.startConnection(object : BillingClientStateListener {
                override fun onBillingSetupFinished(result: BillingResult) {
                    main.post {
                        when (result.responseCode) {
                            BillingClient.BillingResponseCode.OK -> {
                                connected = true
                                running = 0 // what the last connection still owed does not come any more
                                loadProducts(PlayPurchases.ALL)
                                refresh()
                            }
                            // "Already connecting": a second attempt overlapped; the first one answers.
                            BillingClient.BillingResponseCode.DEVELOPER_ERROR -> log("connection", result)
                            // No Play Store, no account, or not supported: nothing shows.
                            else -> { log("connection", result); available = false }
                        }
                    }
                }
                override fun onBillingServiceDisconnected() = log("disconnected")
            })
        }.onFailure { log("connection: $it"); available = false }
    }

    private fun loadProducts(wanted: Set<String>) {
        val c = client ?: return
        if (wanted.isNotEmpty()) askedAt = SystemClock.elapsedRealtime()
        fun query(ids: List<String>, type: String) {
            if (ids.isEmpty()) return
            running++
            val products = ids.map { QueryProductDetailsParams.Product.newBuilder().setProductId(it).setProductType(type).build() }
            runCatching {
                c.queryProductDetailsAsync(QueryProductDetailsParams.newBuilder().setProductList(products).build()) { result, found ->
                    main.post {
                        queryAnswered()
                        if (result.responseCode == BillingClient.BillingResponseCode.OK) details = details + found.productDetailsList.associateBy { it.productId }
                        else log("products", result)
                        publish()
                    }
                }
            }.onFailure { log("products: $it"); queryAnswered(); publish() }
        }
        query(listOf(PlayPurchases.LIFETIME).filter { it in wanted }, BillingClient.ProductType.INAPP)
        query(listOf(PlayPurchases.MONTHLY, PlayPurchases.YEARLY).filter { it in wanted }, BillingClient.ProductType.SUBS)
    }

    private fun queryAnswered() { running = (running - 1).coerceAtLeast(0) }

    /** The subscription's offer for its base plan (`monthly`, `yearly`). */
    private fun planOffer(d: ProductDetails): ProductDetails.SubscriptionOfferDetails? =
        d.subscriptionOfferDetails?.firstOrNull { it.basePlanId == PlayPurchases.plan(listOf(d.productId)) } ?: d.subscriptionOfferDetails?.firstOrNull()

    private fun price(d: ProductDetails): String? = if (d.productId == PlayPurchases.LIFETIME) d.oneTimePurchaseOfferDetails?.formattedPrice
        else planOffer(d)?.pricingPhases?.pricingPhaseList?.lastOrNull()?.formattedPrice

    private fun publish() {
        priced = PlayPurchases.ALL.mapNotNull { id -> details[id]?.let(::price)?.let { price -> PlayPurchases.plan(listOf(id))?.let { PlanOffer(id, it, price) } } }
        // A working connection keeps the entry; missing prices show the card that says so, never made-up ones.
        val whole = priced.any { it.productId == PlayPurchases.MONTHLY } && priced.any { it.productId == PlayPurchases.LIFETIME }
        if (whole) plans = priced
        pricesUnavailable = connected && plans.isEmpty() && (running == 0 || pricesUnavailable)
        available = plans.isNotEmpty() || connected
    }

    override fun areaShown(open: Boolean) { areaOpen = open }
    override fun askAgain() { connect(); ask(pressed = true) }
    override fun refresh() = ask(pressed = false)
    override fun restore() = ask(pressed = false, restores = true)

    /** What the account owns, every time; the missing prices as often as `pricesToAsk` allows. */
    private fun ask(pressed: Boolean, restores: Boolean = false) {
        val c = client ?: return
        if (!c.isReady) return
        loadProducts(PlayPurchases.pricesToAsk(priced.map { it.productId }.toSet(), asking = running > 0, pressed = pressed, areaOpen = areaOpen,
                                               now = SystemClock.elapsedRealtime(), askedAt = askedAt))
        // The page shows at once that it asks.
        if (pressed && running > 0) pricesUnavailable = false
        val found = mutableListOf<Purchase>()
        var failed = false
        var pending = 2
        fun done() {
            if (--pending > 0 || failed) return
            val owned = found.filter { PlayPurchases.plan(it.products) != null }
            purchases = owned.filter { it.purchaseState == Purchase.PurchaseState.PURCHASED }.map { StorePurchase(it.originalJson, it.signature) }
            owned.forEach { handle(it, fresh = restores) }
            if (PlayPurchases.nothingOwned(found.map { PlayPurchases.Seen(it.products, it.purchaseState == Purchase.PurchaseState.PURCHASED) })) buyer.ownsNothing()
            buyer.answered()
        }
        for (type in listOf(BillingClient.ProductType.INAPP, BillingClient.ProductType.SUBS)) {
            runCatching {
                c.queryPurchasesAsync(QueryPurchasesParams.newBuilder().setProductType(type).build()) { result, purchases ->
                    main.post {
                        if (result.responseCode == BillingClient.BillingResponseCode.OK) found += purchases else { log("purchases", result); failed = true }
                        done()
                    }
                }
            }.onFailure { log("purchases: $it"); failed = true; done() }
        }
    }

    /** A purchase: acknowledged within three days (never consumed), then the status. A pending one waits. */
    private fun handle(purchase: Purchase, fresh: Boolean) {
        if (purchase.purchaseState != Purchase.PurchaseState.PURCHASED) return log("pending")
        // Bought just now: it can be shared before the store is asked again.
        if (purchases.none { it.signature == purchase.signature } && PlayPurchases.plan(purchase.products) != null) purchases = purchases + StorePurchase(purchase.originalJson, purchase.signature)
        val confirmed: () -> Unit = {
            // Play may report one purchase twice: the thanks come once.
            val bought = purchase.products.count { started.remove(it) } > 0
            PlayPurchases.plan(purchase.products)?.let { buyer.owns(purchase.purchaseTime, fresh || bought, it) }
        }
        if (purchase.isAcknowledged) return confirmed()
        val c = client ?: return
        runCatching {
            c.acknowledgePurchase(AcknowledgePurchaseParams.newBuilder().setPurchaseToken(purchase.purchaseToken).build()) { result ->
                // Refused: tried again at the next start or return to the app, well within three days.
                main.post { if (result.responseCode == BillingClient.BillingResponseCode.OK) confirmed() else log("acknowledge", result) }
            }
        }.onFailure { log("acknowledge: $it") }
    }

    override fun buy(activity: Activity, productId: String) {
        val c = client ?: return
        val d = details[productId] ?: return
        runCatching {
            started += productId
            val params = BillingFlowParams.ProductDetailsParams.newBuilder().setProductDetails(d)
            if (productId != PlayPurchases.LIFETIME) params.setOfferToken(planOffer(d)?.offerToken ?: return)
            val result = c.launchBillingFlow(activity, BillingFlowParams.newBuilder().setProductDetailsParamsList(listOf(params.build())).build())
            if (result.responseCode != BillingClient.BillingResponseCode.OK) log("dialog", result)
        }.onFailure { log("dialog: $it") }
    }

    private fun log(what: String, result: BillingResult? = null) { Log.i("SwiftlyMusic", "store: $what" + result?.let { " ${it.responseCode} ${it.debugMessage}" }.orEmpty()) }
}
