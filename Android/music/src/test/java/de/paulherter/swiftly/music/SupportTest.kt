package de.paulherter.swiftly.music

import android.app.Activity
import android.app.Application
import de.paulherter.swiftly.music.core.LookAccentInfo
import de.paulherter.swiftly.music.core.LookInfo
import de.paulherter.swiftly.music.core.LookKeep
import de.paulherter.swiftly.music.core.LookModelInterface
import de.paulherter.swiftly.music.core.LookPaletteInfo
import de.paulherter.swiftly.music.core.LookSelectionInfo
import de.paulherter.swiftly.music.core.SupportDecision
import de.paulherter.swiftly.music.core.SupportModelInterface
import de.paulherter.swiftly.music.core.SupportStatusInfo
import de.paulherter.swiftly.shared.Theme
import java.lang.reflect.Proxy
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** "Swiftly unterstützen" and the looks: who is asked, what a try-on leaves behind, and what a purchase does. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class SupportTest {
    private val before = Theme.run { Theme.Tones(accent, accentLight, accentQuiet, onAccent, warning) }

    // What the device keeps.
    private var saved = plain("original")
    private var status = SupportStatusInfo(false, null, null)
    private var playerSupports = false
    private var due = true
    private var shownAt = 0

    // The running app.
    private lateinit var looks: Looks
    private lateinit var support: Support
    private val store = Store()

    @Before fun start() { looks = looks(); support = Support(supportModel(), looks) { store } }
    @After fun back() = Theme.applyTones(before)

    private class Store : SupportChannel {
        override var available = true
        override val plans = emptyList<PlanOffer>()
        override val pricesUnavailable = false
        override fun connect() = Unit
        override fun refresh() = Unit
        override fun askAgain() = Unit
        override fun areaShown(open: Boolean) = Unit
        override fun buy(activity: Activity, productId: String) = Unit
    }

    private fun plain(id: String) = LookSelectionInfo(id, null, null, null)
    private fun look(id: String) = LookInfo(id = id, nameKey = id, accent = LookAccentInfo("teal", 0x50D5DAu, 0x7AE6EAu, 0x113435u, 0x061212u, null, "Türkis"), glowColor = 0x8FCBFFu,
        defaultGlow = "off", background = 0x0A0A0Bu, logoGradient = emptyList(), iconName = if (id == "original") null else "AppIcon-$id", isGift = false, seasonId = null)
    private fun palette(it: LookSelectionInfo) = look(it.lookId).run { LookPaletteInfo(look = this, accent = accent, glow = it.glow ?: "off", iconName = iconName, glowColor = glowColor, glowTint = null, markColor = 0u) }

    /** The core's rules, as far as these tests need them. */
    private fun looks(): Looks {
        var supporter = false
        var tried: LookSelectionInfo? = null
        var waits: LookSelectionInfo? = null
        fun may(it: LookSelectionInfo) = supporter || it.lookId == "original" && it.accentId == null && it.glow != "soft"
        val model = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(LookModelInterface::class.java)) { _, method, given ->
            when (method.name) {
                "saved" -> saved
                "selection", "shown" -> tried ?: saved.takeIf(::may) ?: plain("original")
                "mayWear" -> may(given[0] as LookSelectionInfo)
                "owned" -> emptyList<String>()
                "isSupporter" -> supporter
                "setSupporter" -> { supporter = given[0] as Boolean; Unit }
                "followPlayer" -> { supporter = playerSupports; supporter }
                "effectsOn" -> true
                "pickerLooks" -> listOf("original", "gold", "ember")
                "isPreviewing" -> tried != null
                "beginPreview" -> { tried = saved; Unit }
                "tryOn" -> { tried = given[0] as LookSelectionInfo; Unit }
                "endPreview" -> { tried = null; waits = null; Unit }
                "keep" -> { waits = tried; LookKeep.NEEDS_SUPPORT }
                "supportSheetClosed" -> { waits = null; Unit }
                "purchaseCompleted" -> { supporter = true; waits?.also { saved = it; tried = null; waits = null } }
                "choose" -> { saved = given[0] as LookSelectionInfo; true }
                "endSeason" -> false
                else -> error("not asked for: ${method.name}")
            }
        } as LookModelInterface
        return Looks(model, ::look, ::palette, own = { status.supporter })
    }

    private fun supportModel() = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(SupportModelInterface::class.java)) { _, method, given ->
        when (method.name) {
            "status" -> status
            "setStatus" -> { status = given[0] as SupportStatusInfo; Unit }
            "decide" -> SupportDecision(true, due && !(given[1] as Boolean))
            "recordNoticeShown" -> { shownAt++; Unit }
            else -> error("not asked for: ${method.name}")
        }
    } as SupportModelInterface

    private fun pick(id: String) = looks.pick(looks.all.first { it.id == id })

    @Test fun theRowIsGoneForSupporters() {
        assertTrue(support.asks)
        support.owns(1_000, fresh = false)
        assertFalse(support.asks)
        assertTrue("every look is open", looks.all.none(looks::locked))
    }

    @Test fun theRowIsGoneForWhoeverSupportsThePlayer() {
        playerSupports = true
        looks.follow("a note")
        assertFalse(support.asks)
        assertTrue(support.isSupporter)
        assertTrue("the player answers a scanned code", support.ofPlayer)
        support.owns(1_000, fresh = false)
        assertFalse("bought here, so this app answers", support.ofPlayer)
    }

    @Test fun whereNothingIsSoldTheRowLeadsToTheCode() {
        store.available = false
        support = Support(supportModel(), looks, byCode = true) { store }
        assertTrue(support.asks)
        support.evaluate(playerOpen = false)
        assertFalse("the hint on Start is for a store", support.hint)
        support.received(1_000, fresh = false, plan = "yearly")
        assertFalse(support.asks)
    }

    @Test fun whereNothingIsSoldNothingAsks() {
        store.available = false
        support.evaluate(playerOpen = false)
        assertFalse(support.asks)
        assertFalse(support.hint)
        assertEquals("and nothing is noted as shown", 0, shownAt)
    }

    @Test fun theHintIsNotedOnceAndNeverComesForSupporters() {
        support.evaluate(playerOpen = true)
        assertFalse("not over the player", support.hint)
        support.evaluate(playerOpen = false)
        support.evaluate(playerOpen = false)
        assertTrue(support.hint)
        assertEquals(1, shownAt)
        support.owns(1_000, fresh = false)
        assertFalse(support.hint)
        support.evaluate(playerOpen = false)
        assertFalse(support.hint)
    }

    @Test fun aTryOnEndsWhenThePageCloses() {
        assertTrue(looks.locked(look("gold")))
        pick("gold")
        assertEquals("gold", looks.look.id)
        assertEquals("in its own colour", "soft", looks.palette.glow)
        assertTrue(looks.trying)
        assertNull("the icon waits for what is worn", looks.wornIcon)
        looks.closed()
        assertEquals("original", looks.look.id)
        assertFalse(looks.trying)
        assertEquals("nothing was kept", "original", saved.lookId)
    }

    @Test fun aPurchaseKeepsTheLookThatWasTriedOn() {
        pick("gold")
        support.open()
        support.owns(1_000, fresh = true)
        assertTrue(support.thanks)
        assertEquals("gold", support.kept)
        support.close()
        looks.closed()
        assertEquals("gold", looks.worn.id)
        assertEquals("gold", saved.lookId)
        assertEquals("AppIcon-gold", looks.wornIcon)
    }

    @Test fun aLookIsNotSwitchedByALaterPurchase() {
        pick("gold")
        support.open()
        support.close()
        looks.closed()
        support.owns(1_000, fresh = true)
        assertNull(support.kept)
        assertEquals("original", looks.look.id)
        assertTrue("the thanks still come", support.thanksDue)
        support.showThanks()
        assertTrue(support.pageOpen && support.thanks)
    }

    @Test fun aRestoreSaysNoThanks() {
        support.open()
        support.owns(1_000, fresh = false)
        assertFalse(support.thanks || support.thanksDue)
        assertTrue(support.isSupporter)
    }

    @Test fun onlyTheStoresOwnStatusEndsWithIt() {
        status = SupportStatusInfo(true, "key", 1.0)
        support.ownsNothing()
        assertTrue(status.supporter)
        support.owns(1_000, fresh = false, "yearly")
        assertEquals("the ticket's words", "yearly" to 1_000L, support.plan to support.sinceMillis)
        pick("gold")
        support.ownsNothing()
        assertNull(support.plan ?: support.sinceMillis)
        assertFalse(status.supporter)
        assertFalse(support.isSupporter)
        assertEquals("the app's own look again", "original", looks.look.id)
        assertEquals("the choice stays for the next time", "gold", saved.lookId)
    }

    @Test fun aSupportFromAnotherDeviceOpensTheLooksAndSaysThanks() {
        support.received(2_000, fresh = true, "lifetime")
        assertEquals(SupportStatusInfo(true, "key", 2.0), status)
        assertTrue(support.isSupporter && support.thanksDue)
        assertFalse("only a purchase of this device can be shared", support.bought)
        support.ownsNothing()
        assertTrue("the store has no say in it", support.isSupporter)
        support.receivedEnded()
        assertFalse(support.isSupporter || status.supporter)
    }

    @Test fun aPurchaseHereStaysAboveAReceivedSupport() {
        support.owns(1_000, fresh = false, "yearly")
        assertTrue(support.bought)
        support.received(2_000, fresh = true, "lifetime")
        support.receivedEnded()
        assertEquals(SupportStatusInfo(true, "store", 1.0), status)
        assertEquals("yearly", support.plan)
        assertFalse(support.thanksDue)
        support.ownsNothing()
        assertFalse(support.bought || support.isSupporter)
    }

    @Test fun thePageLeadsOnOnlyOnce() {
        support.open()
        support.leadTo(SettingsPage.Receive)
        assertFalse(support.pageOpen)
        assertEquals(SettingsPage.Receive, support.led())
        assertNull(support.led())
    }

    @Test fun aLookChosenBeforeIsStillWorn() {
        saved = plain("gold")
        status = SupportStatusInfo(true, "store", 1.0)
        val again = looks()
        assertEquals("gold", again.worn.id)
        assertEquals("gold", again.look.id)
    }

    @Test fun theWishLeadsToTheLooks() {
        support.open()
        support.tryLook("ember")
        assertFalse(support.pageOpen)
        support.looksShown()
        assertEquals("ember", looks.look.id)
        assertNull(support.wanted)
    }

    @Test fun theBestPlanCountsAndAPendingOneDoesNot() {
        assertEquals("lifetime", PlayPurchases.plan(listOf(PlayPurchases.MONTHLY, PlayPurchases.LIFETIME)))
        assertEquals("yearly", PlayPurchases.plan(listOf(PlayPurchases.YEARLY)))
        assertNull(PlayPurchases.plan(listOf("something else")))
        assertTrue(PlayPurchases.nothingOwned(listOf(PlayPurchases.Seen(listOf(PlayPurchases.YEARLY), purchased = false))))
        assertFalse(PlayPurchases.nothingOwned(listOf(PlayPurchases.Seen(listOf(PlayPurchases.YEARLY), purchased = true))))
        assertTrue("Play allows 40 characters", PlayPurchases.ALL.all { it.length <= 40 })
    }

    @Test fun onlyMissingPricesAreAskedForAndNotTooOften() {
        fun ask(asking: Boolean = false, pressed: Boolean = false, open: Boolean = false, now: Long = 10_000) =
            PlayPurchases.pricesToAsk(setOf(PlayPurchases.MONTHLY), asking, pressed, open, now, askedAt = 0)
        val missing = setOf(PlayPurchases.YEARLY, PlayPurchases.LIFETIME)
        assertEquals(emptySet<String>(), ask())
        assertEquals(missing, ask(now = PlayPurchases.PRICES_PAUSE))
        assertEquals(missing, ask(open = true))
        assertEquals(emptySet<String>(), ask(open = true, asking = true))
        assertEquals(missing, ask(pressed = true, asking = true))
    }
}
