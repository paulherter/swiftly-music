package de.paulherter.swiftly.music.tv

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.text.format.DateFormat
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Density
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyIconFan
import de.paulherter.swiftly.design.parts.SwiftlyIconFanPlace
import de.paulherter.swiftly.design.parts.SwiftlyIconPicture
import de.paulherter.swiftly.design.parts.SwiftlySupportActions
import de.paulherter.swiftly.design.parts.SwiftlySupportLook
import de.paulherter.swiftly.design.parts.SwiftlySupportOption
import de.paulherter.swiftly.design.parts.SwiftlySupportTvButton
import de.paulherter.swiftly.design.parts.SwiftlySupportTvOffer
import de.paulherter.swiftly.design.parts.SwiftlySupportTvStage
import de.paulherter.swiftly.design.parts.SwiftlySupportTvThanks
import de.paulherter.swiftly.design.parts.SwiftlyTicket
import de.paulherter.swiftly.design.parts.SwiftlyTicketBrand
import de.paulherter.swiftly.design.parts.SwiftlyTicketState
import de.paulherter.swiftly.design.parts.SwiftlyTvPress
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.Support
import de.paulherter.swiftly.music.SupportLooks
import de.paulherter.swiftly.music.word
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

// **"Hilf Swiftly zu wachsen" on the TV** (`MusicTVSupport.swift`): the Player's page with Music's name, icons and plans, and its thank-you with the
// cinema ticket. Both are the shared drawing (`SupportPageTv.kt`); here are only what they show, the remote and the way back.

/** The row that leads there: the icons in a fan, the line, what one gets for it. For a supporter it is "Dein Look". Not there where nothing is sold. */
@Composable
internal fun TvSupportGroup(session: MusicSession, places: TvPlaces, open: () -> Unit) {
    val supporter = session.support.isSupporter
    if (!supporter && !session.support.asks) return
    TvSetGroup {
        TvSetRow(places, TvSettingsLeft.Support, translated(if (supporter) "Dein Look" else "Swiftly unterstützen"), under = if (supporter) session.looks.look.word else session.share.ended ?: translated("Looks als Dankeschön"),
                 end = Glyph.AngleRight, first = true, face = { SwiftlyIconFan(remember { SupportLooks.fan(session.looks) }, SwiftlyIconFanPlace.Centred) }, action = open)
    }
}

/**
 * A press on a plan asks the store, whose dialog is the confirmation. "Look ausprobieren" shows the looks over this page, back from there
 * returns to it. [overLooks]: the looks page opened this one and goes on with the look being tried on. [home] closes everything and shows Start.
 */
@Composable
internal fun TvSupportPage(session: MusicSession, overLooks: Boolean = false, home: () -> Unit, close: () -> Unit) {
    val support = session.support
    val looks = session.looks
    val front = LocalTvFront.current
    val density = LocalDensity.current
    var tries by remember { mutableStateOf(false) }
    var receives by remember { mutableStateOf(false) }
    val covered = tries || receives
    val page = remember { SupportLooks.page(looks) }
    val shown = remember { page.map { SupportLooks.part(looks, it) } }
    // The remote leafs through looks on the looks page; here the app's own stands still.
    val own = remember { page.indexOfFirst { it.id == "original" }.coerceAtLeast(0) }
    val done = support.thanks || support.isSupporter
    // The thank-you stands on the look the purchase switched on.
    val ticket = remember(done) { SwiftlyTicketState(page.indexOfFirst { it.id == support.kept }.takeIf { it >= 0 } ?: own) }

    // A purchase says thanks only on a page the model knows of.
    DisposableEffect(support) {
        // The support came from another device: its thanks still have to be said.
        if (support.thanksDue) support.showThanks() else support.open()
        support.channel.areaShown(true)
        support.channel.connect()
        support.channel.refresh()
        onDispose {
            support.channel.areaShown(false)
            support.close()
            if (!overLooks) looks.closed()
        }
    }
    BackHandler(front && !covered, close)

    Box(Modifier.fillMaxSize().background(Theme.reason)) {
        // The shared page counts two points to one dp, this app one.
        CompositionLocalProvider(LocalDensity provides Density(density.density * SwiftlyTokens.TV.factor, density.fontScale)) {
            SwiftlySupportTvStage(done, shown, own, ticket, if (covered) Modifier.clearAndSetSemantics { } else Modifier, offer = {
                TvFront(front && !covered && !done) { Offer(support, remember { SupportLooks.fan(looks) }, shown[own], { receives = true }) { tries = true } }
            }, thanks = {
                TvFront(front && !covered && done) {
                    val places = remember { TvPlaces() }
                    val first = remember { FocusRequester() }
                    val press = remember { tvSupportPress(places) }
                    val turns = remember { tvSupportPress(places, gives = false) }
                    val name = session.active?.userName.orEmpty()
                    val title = if (!support.thanks) translated("Du bist Unterstützer") else if (name.isEmpty()) translated("Danke") else translated("Danke, %s", name)
                    TvStartsAt(places, first)
                    SwiftlySupportTvThanks(shown, ticket, remember(name, support.plan, support.sinceMillis) { supportTicket(support, name) }, title, translated("Looks und Icons gehören jetzt dir."), turns) {
                        SwiftlySupportTvButton(translated("Zeig mir meine Startseite"), press, Modifier.focusRequester(first), home)
                        SwiftlySupportTvButton(translated("Fertig"), press, perform = close)
                    }
                }
            })
        }
        TvSettingsLayer(if (tries) Unit else null, front, null) {
            val back = {
                // The look being tried on waits for the purchase.
                looks.waitForSupport()
                tries = false
            }
            TvLooksPage(session, toSupport = back, close = back)
        }
        // Connected, the page underneath is the thank-you already.
        TvSettingsLayer(if (receives) Unit else null, front, null) {
            Box(Modifier.fillMaxSize().background(Theme.reason)) { TvReceivePage(session, { receives = false }) { receives = false } }
        }
    }
}

@Composable
private fun Offer(support: Support, icons: List<SwiftlyIconPicture>, look: SwiftlySupportLook, receive: () -> Unit, tryLook: () -> Unit) {
    val activity = LocalContext.current.activity
    val places = remember { TvPlaces() }
    val first = remember { FocusRequester() }
    val sold = support.channel.plans
    // Until the store answers every plan keeps its place; then only what the store has stands.
    val plans = Plans.filter { (plan) -> sold.isEmpty() || sold.any { it.plan == plan } }
        .map { (plan, title, detail) -> SwiftlySupportOption(plan, translated(title), translated(detail), sold.firstOrNull { it.plan == plan }?.price) }
    val press = remember { tvSupportPress(places) }
    TvStartsAt(places, first)
    SwiftlySupportTvOffer(icons, look, remember { SupportLooks.words() }, plans, emptyList(), support.channel.pricesUnavailable, SwiftlySupportActions(
        tryLook = { tryLook() }, leafed = { },
        pick = { plan -> sold.firstOrNull { it.plan == plan }?.let { offer -> if (activity != null) support.channel.buy(activity, offer.productId) } },
        retry = support.channel::askAgain, restore = support.channel::restore, terms = { }, privacy = { }), first, press) { TvShareExtra(press, receive) }
}

/** The plans, with the word for their period. */
private val Plans = listOf(Triple("monthly", "Monatlich", "im Monat"), Triple("yearly", "Jährlich", "im Jahr"), Triple("lifetime", "Für immer", "einmalig"))

/** The remote's surface under everything on the page: the drawing shows the focus itself. [gives]: it gives way under the press. */
private fun tvSupportPress(places: TvPlaces, gives: Boolean = true): SwiftlyTvPress = { modifier, perform, content ->
    val key = remember { Any() }
    val front = LocalTvFront.current
    // First in the chain, so it counts above what the page says of its own: nothing takes the focus behind another page.
    TvPress(places, key, perform, Modifier.focusProperties { if (!front) canFocus = false }.then(modifier), gives = gives) { focused -> content(focused) }
}

/** **The shared page names none of its places**, so the focus is given through its [door]: when it opens, and when what it stood on goes (the button that asks the store again). Back on the page it is where it was. */
@Composable
private fun TvStartsAt(places: TvPlaces, door: FocusRequester) {
    val front = LocalTvFront.current
    LaunchedEffect(front, places.at == null) {
        if (!front) return@LaunchedEffect
        repeat(TRIES) {
            withFrameNanos { }
            if (places.at != null) return@LaunchedEffect
            if (places.last?.let(places::ask) != true) runCatching { door.requestFocus() }
        }
    }
}

private const val TRIES = 45

/** The cinema ticket. Without a name "Danke" stands there. */
private fun supportTicket(support: Support, name: String): SwiftlyTicket {
    val order = DateFormat.getBestDateTimePattern(Locale.getDefault(), "yMd")
    return SwiftlyTicket(SwiftlyTicketBrand.Music, name.ifEmpty { translated("Danke") }, Plans.firstOrNull { it.first == support.plan }?.let { translated(it.second) },
                         SimpleDateFormat(order, Locale.getDefault()).format(Date(support.sinceMillis ?: System.currentTimeMillis())))
}

private val Context.activity: Activity?
    get() = generateSequence(this) { (it as? ContextWrapper)?.baseContext }.filterIsInstance<Activity>().firstOrNull()
