package de.paulherter.swiftly.music

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.text.format.DateFormat
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalReduceMotion
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonSize
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.parts.SwiftlyIconPicture
import de.paulherter.swiftly.design.parts.SwiftlyLookCard
import de.paulherter.swiftly.design.parts.SwiftlyLookColors
import de.paulherter.swiftly.design.parts.SwiftlyLookType
import de.paulherter.swiftly.design.parts.SwiftlyLookWheelState
import de.paulherter.swiftly.design.parts.SwiftlySettingGroup
import de.paulherter.swiftly.design.parts.SwiftlySheetCarrier
import de.paulherter.swiftly.design.parts.SwiftlySupportActions
import de.paulherter.swiftly.design.parts.SwiftlySupportHint
import de.paulherter.swiftly.design.parts.SwiftlySupportLight
import de.paulherter.swiftly.design.parts.SwiftlySupportLook
import de.paulherter.swiftly.design.parts.SwiftlySupportOffer
import de.paulherter.swiftly.design.parts.SwiftlySupportOption
import de.paulherter.swiftly.design.parts.SwiftlySupportPageMetric
import de.paulherter.swiftly.design.parts.SwiftlySupportRow
import de.paulherter.swiftly.design.parts.SwiftlySupportStage
import de.paulherter.swiftly.design.parts.SwiftlySupportThanks
import de.paulherter.swiftly.design.parts.SwiftlySupportWords
import de.paulherter.swiftly.design.parts.SwiftlyTicket
import de.paulherter.swiftly.design.parts.SwiftlyTicketBrand
import de.paulherter.swiftly.design.parts.SwiftlyTicketState
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.LookInfo
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Symbol
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlinx.coroutines.delay

private const val TERMS_URL = "https://play.google.com/about/play-terms/"
private const val PRIVACY_URL = "https://swiftlyplayer.com/privacy.html"

/** The sheet's handle takes 13 dp; iOS lays its grabber over the content. */
private val Handle = 13.dp
/** The least page width for the hint's one line; an upright tablet is narrower and stacks it like the phone. */
private val HintLine = 700.dp
private const val ROW_CHEVRON = 13f
private const val CLOSE_GLYPH = 12f
/** The worn look in the profile, as in the player's. */
private const val LOOK_TILE = 44f
private const val HINT_CLOSE_GLYPH = 14f
/** The page is gone before the looks open. */
private const val GONE_MS = 450L
private const val GONE_REDUCED_MS = 100L
/** A thank-you that comes by itself lets the screen settle first. */
private const val THANKS_MS = 400L

/** **What the support parts show** (iOS `SupportLooks`): the looks in their order, the five of the fan, the words. */
internal object SupportLooks {
    val wheel = listOf("emerald", "gold", "ember", "sunset", "original", "neonNight", "aurora", "ice", "silver")
    private val five = listOf("ember", "sunset", "original", "neonNight", "aurora")

    /** The wheel from left to right, the app's own in the middle. Winter joins in its season. */
    fun page(looks: Looks): List<LookInfo> = (wheel + listOfNotNull("winter".takeIf(looks::inSeason))).map(looks::named)
    fun fan(looks: Looks): List<SwiftlyIconPicture> = five.map { lookPicture(looks.named(it)) }

    fun part(looks: Looks, look: LookInfo): SwiftlySupportLook {
        val palette = looks.plainPalette(look.id)
        val tone = palette.glowColor.colour()
        return SwiftlySupportLook(look.id, look.word, lookPicture(look), palette.accent.main.colour(), palette.accent.on.colour(), tone, palette.glowTint?.colour() ?: tone)
    }

    fun words() = SwiftlySupportWords(
        title = translated("Hilf Swiftly zu wachsen"), text = translated("Dein Beitrag hält Swiftly am Laufen."), tips = translated("Nur Danke sagen"),
        chooser = translated("Look"), kinds = translated("Arten zu unterstützen"), tryLook = translated("Look ausprobieren"),
        terms = translated("Abos verlängern sich, bis du sie bei Google Play kündigst"), restore = translated("Wiederherstellen"),
        legal = translated("Bedingungen"), legalLong = translated("Nutzungsbedingungen"), privacy = translated("Datenschutz"),
        problem = translated("Google Play antwortet nicht"), problemText = translated("Swiftly läuft wie immer."),
        retry = translated("Erneut"), retryLong = translated("Google Play erneut fragen"))
}

/** The look's icon with Music's own mark. */
internal fun lookPicture(look: LookInfo): SwiftlyIconPicture = { modifier -> Image(painterResource(AppIcons.of(look.iconName).tile), null, modifier, contentScale = ContentScale.Crop) }

/** The shared parts in the worn look's accent. */
internal val LookColors: SwiftlyLookColors
    @Composable get() = SwiftlyLookColors(accent = Theme.accent, onAccent = Theme.onAccent)

/** "Swiftly unterstützen" in the profile and under the looks, a card of its own; not there for somebody who supports already. */
@Composable
internal fun SupportEntry(shell: Shell) {
    val session = shell.session
    val support = session.support
    if (support.asks) SwiftlySettingGroup {
        SwiftlySupportRow(translated("Swiftly unterstützen"), session.share.ended ?: translated("Looks als Dankeschön"), remember { SupportLooks.fan(session.looks) }, slot(Glyph.AngleRight, ROW_CHEVRON),
                          ROW_CHEVRON, Modifier.tap { shell.toSupport() })
    }
}

/** The page with the plans; where nothing is sold, the one with the code. */
internal fun Shell.toSupport() { if (session.support.byCode) page(SettingsPage.Receive) else session.support.open() }

/** The profile's place for it: whoever supports sees the look that is worn there instead, on the way to the others. */
@Composable
internal fun SupportOrLookEntry(shell: Shell, openLooks: () -> Unit) {
    val session = shell.session
    if (!session.support.isSupporter) return SupportEntry(shell)
    val look = session.looks.look
    SwiftlySettingGroup {
        Row(Modifier.fillMaxWidth().tap(action = openLooks).heightIn(min = LookRow.height).padding(start = LookRow.start, end = LookRow.end, top = SwiftlyTokens.Spacing.md.dp, bottom = SwiftlyTokens.Spacing.md.dp),
            Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
            SwiftlyLookCard.Tile(lookPicture(look), LOOK_TILE, LookColors)
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
                BasicText(translated("Dein Look"), style = swiftlyText(SwiftlyLookType.caption).copy(color = Theme.fontVeryQuiet), maxLines = rowLines(), overflow = TextOverflow.Ellipsis)
                BasicText(look.word, style = swiftlyText(SwiftlyLookType.heading.copy(weight = TypeWeight.Medium)).copy(color = Theme.font), maxLines = rowLines(), overflow = TextOverflow.Ellipsis)
            }
            Symbol(Glyph.AngleRight, ROW_CHEVRON.dp)
        }
    }
}

/** iOS `SwiftlyYourLookRow`. */
private object LookRow { val height = 76.dp; val start = 16.dp; val end = 20.dp }

/** **The hint on Start**: free, supporting is a choice. When it may come is the core's rule (`Support.evaluate`). */
@Composable
internal fun SupportHint(session: MusicSession, modifier: Modifier = Modifier) = BoxWithConstraints(modifier.fillMaxWidth()) {
    val support = session.support
    SwiftlySupportHint(translated("Swiftly ist kostenlos"), translated("Wenn es dir gefällt, kannst du es freiwillig unterstützen."), translated("Unterstützen"),
                       remember { SupportLooks.fan(session.looks) }, slot(Glyph.Cross, HINT_CLOSE_GLYPH), translated("Ausblenden"), wide = maxWidth >= HintLine,
                       onOpen = support::open, onClose = support::closeHint, modifier = Modifier.padding(horizontal = Theme.edgeSpacing))
}

/** What a visit of the page keeps: the looks and where the wheel is. The light behind the sheet and the page both read it. */
private class SupportVisit(looks: Looks) {
    val looks = SupportLooks.page(looks).map { SupportLooks.part(looks, it) }
    /** The page opens on the app's own icon, or on the look being tried on. */
    val wheel = SwiftlyLookWheelState(this.looks.size, place(looks.look.id) ?: place("original") ?: 0)
    /** The thank-you page's ticket. It starts in the look the purchase switched on, else in the one in the middle. */
    private var made: SwiftlyTicketState? = null
    fun ticket(support: Support) = made ?: SwiftlyTicketState(place(support.kept) ?: wheel.chosen).also { made = it }
    fun place(id: String?): Int? = looks.indexOfFirst { it.id == id }.takeIf { it >= 0 }
}

/** **The support page over whatever is in front**: a sheet on the phone, a window on a wide tablet. One place in the root draws it, and leads on from it. */
@Composable
internal fun SupportHost(session: MusicSession, navigation: Navigation) {
    val support = session.support
    val reduced = LocalReduceMotion.current
    LaunchedEffect(support) { support.run { navigation.playerOpen } }
    LaunchedEffect(support.thanksDue, navigation.playerOpen) { if (support.thanksDue && !navigation.playerOpen) { delay(THANKS_MS); support.showThanks() } }
    LaunchedEffect(support.wanted) {
        if (support.wanted == null) return@LaunchedEffect
        delay(if (reduced) GONE_REDUCED_MS else GONE_MS)
        if (support.looksPages > 0) support.looksShown() else navigation.open(MusicRoute.Settings(SettingsPage.Look))
    }
    LaunchedEffect(support.next) {
        if (support.next == null) return@LaunchedEffect
        delay(if (reduced) GONE_REDUCED_MS else GONE_MS)
        support.led()?.let { navigation.leavePlayer(MusicRoute.Settings(it)) }
    }
    session.share.LinkWatcher(navigation)
    val visit = remember(support.visits) { if (support.visits > 0) SupportVisit(session.looks) else null } ?: return
    val room = LocalConfiguration.current
    val window = SwiftlySupportPageMetric.isWindow(room.screenWidthDp.toFloat(), room.screenHeightDp.toFloat())
    SwiftlySheetCarrier(support.pageOpen, { if (!it) support.close() }, light = { SwiftlySupportLight(window, support.done, visit.looks, visit.wheel) { visit.ticket(support) } },
                        large = true, scrollsContent = false, window = SwiftlySupportPageMetric.window) { SupportPage(session, navigation, visit, window) }
}

/** The page thanks: for a purchase, or because this person supports already. */
private val Support.done: Boolean get() = thanks || isSupporter

/** **"Hilf Swiftly zu wachsen"** and its thank-you. Nothing is preselected and closing is always there; the drawing is the package's. */
@Composable
private fun SupportPage(session: MusicSession, navigation: Navigation, visit: SupportVisit, window: Boolean) {
    val support = session.support
    val haptics = LocalSwiftlyHaptics.current
    DisposableEffect(support) { support.channel.areaShown(true); support.channel.refresh(); onDispose { support.channel.areaShown(false) } }
    LaunchedEffect(support.thanks) { if (support.thanks) haptics.tap(SwiftlyHaptics.Weight.Medium) }
    Box(Modifier.fillMaxSize()) {
        SwiftlySupportStage(support.done, offer = { Offer(session, visit, window) }, thanks = { Thanks(session, navigation, visit, window) })
        Box(Modifier.align(Alignment.TopEnd).offset(y = if (window) 8.dp else 4.dp - Handle).padding(end = 8.dp)) {
            // lint-components: allow the scrim of a button over the look's light
            SwiftlyButton(translated("Schließen"), SwiftlyButtonStyle(SwiftlyButtonMode.Icon, SwiftlyButtonSize.Compact, stretches = false, look = ButtonLook.copy(surface = Color.Black.copy(alpha = 0.4f))),
                          support::close, glyph = slot(Glyph.Cross, CLOSE_GLYPH))
        }
    }
}

@Composable
private fun Offer(session: MusicSession, visit: SupportVisit, window: Boolean) {
    val support = session.support
    val activity = LocalContext.current.activity
    val uri = LocalUriHandler.current
    val haptics = LocalSwiftlyHaptics.current
    val sold = support.channel.plans
    var chosen by remember { mutableStateOf<String?>(null) }
    // Until the store answers every plan keeps its place with a bar for its price; then only what the store has stands.
    val plans = listOf(Triple("monthly", "Monatlich", "im Monat"), Triple("yearly", "Jährlich", "im Jahr"), Triple("lifetime", "Für immer", "einmalig"))
        .filter { (plan) -> sold.isEmpty() || sold.any { it.plan == plan } }
        .map { (plan, title, detail) -> SwiftlySupportOption(plan, translated(title), translated(detail), sold.firstOrNull { it.plan == plan }?.price) }
    val offer = sold.firstOrNull { it.plan == chosen }
    SwiftlySupportOffer(
        window, visit.looks, visit.wheel, remember { SupportLooks.words() }, plans, tips = emptyList(), chosen = chosen, locked = false,
        failed = support.channel.pricesUnavailable, check = slot(Glyph.Checkmark), cloud = slot(Glyph.CloudSlash), colors = LookColors,
        act = SwiftlySupportActions(
            tryLook = support::tryLook, leafed = { haptics.tap(SwiftlyHaptics.Weight.Light) },
            pick = { plan -> if (sold.isNotEmpty()) { haptics.tap(SwiftlyHaptics.Weight.Light); chosen = plan } },
            retry = support.channel::askAgain, restore = support.channel::refresh, terms = { uri.openUri(TERMS_URL) }, privacy = { uri.openUri(PRIVACY_URL) }),
        extra = { session.share.SheetRow() },
    ) {
        val label = if (offer == null) translated("Wähl eine Option") else when (offer.plan) {
            "monthly" -> translated("Für %s im Monat unterstützen", offer.price)
            "yearly" -> translated("Für %s im Jahr unterstützen", offer.price)
            else -> translated("Mit %s unterstützen", offer.price)
        }
        // The page stays up; whoever cancels can choose again.
        SwiftlyButton(label, SwiftlyButtonStyle(SwiftlyButtonMode.Primary, look = ButtonLook.copy(lockedFill = Theme.raised)), {
            if (offer != null && activity != null) { haptics.tap(SwiftlyHaptics.Weight.Medium); support.channel.buy(activity, offer.productId) }
        }, Modifier.fillMaxWidth(), enabled = offer != null && activity != null)
    }
}

/** The names of the three plans. */
private fun planTitle(plan: String?): String? = when (plan) { "monthly" -> "Monatlich"; "yearly" -> "Jährlich"; "lifetime" -> "Für immer"; else -> null }?.let { translated(it) }

/** The cinema ticket of the thank-you page. Without a name "Danke" stands there. */
private fun supportTicket(support: Support, name: String): SwiftlyTicket {
    val order = DateFormat.getBestDateTimePattern(Locale.getDefault(), "yMd")
    return SwiftlyTicket(SwiftlyTicketBrand.Music, name.ifEmpty { translated("Danke") }, planTitle(support.plan),
                         SimpleDateFormat(order, Locale.getDefault()).format(Date(support.sinceMillis ?: System.currentTimeMillis())))
}

/** "Danke, Name" with the ticket. */
@Composable
private fun Thanks(session: MusicSession, navigation: Navigation, visit: SupportVisit, window: Boolean) {
    val support = session.support
    val name = session.active?.userName.orEmpty()
    val title = if (!support.thanks) translated("Du bist Unterstützer") else if (name.isEmpty()) translated("Danke") else translated("Danke, %s", name)
    SwiftlySupportThanks(window, visit.looks, visit.ticket(support), remember(name, support.plan, support.sinceMillis) { supportTicket(support, name) }, title, translated("Looks und Icons gehören jetzt dir.")) {
        SwiftlyButton(translated("Zeig mir meine Startseite"), SwiftlyButtonStyle(SwiftlyButtonMode.Primary, look = ButtonLook), { support.close(); navigation.home() }, Modifier.fillMaxWidth())
        SwiftlyButton(translated("Fertig"), SwiftlyButtonStyle(SwiftlyButtonMode.Secondary, look = ButtonLook), support::close, Modifier.fillMaxWidth())
    }
}

/** Everything over the places closes, and Start stands on its first page. */
private fun Navigation.home() {
    playerSheet = null
    playerOpen = false
    profile = null
    placeOpen = false
    root(Region.Start)
}

private val Context.activity: Activity?
    get() = generateSequence(this) { (it as? ContextWrapper)?.baseContext }.filterIsInstance<Activity>().firstOrNull()
