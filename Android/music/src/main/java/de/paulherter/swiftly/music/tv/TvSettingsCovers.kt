@file:OptIn(ExperimentalFoundationApi::class)

package de.paulherter.swiftly.music.tv

import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.BuildConfig
import de.paulherter.swiftly.music.DISCORD
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.PageModel
import de.paulherter.swiftly.music.QrCode
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.core.AccountRow
import de.paulherter.swiftly.music.core.DeviceApprovalIntent
import de.paulherter.swiftly.music.core.DeviceApprovalStep
import de.paulherter.swiftly.music.core.DeviceApprovalView
import de.paulherter.swiftly.music.core.SignInIntent
import de.paulherter.swiftly.music.core.SignInStep
import de.paulherter.swiftly.music.core.logShareText
import de.paulherter.swiftly.music.core.ownHeaderLocked
import de.paulherter.swiftly.music.lastHour
import de.paulherter.swiftly.music.licensesHere
import de.paulherter.swiftly.music.reportAddress
import de.paulherter.swiftly.shared.LicenseComponent
import de.paulherter.swiftly.shared.LicenseState
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.licenseParagraphs
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The full pages that open from a row of the settings. */
internal sealed interface TvSettingsCover {
    /** "Konto hinzufügen" begins at the address of the server in use, "Server hinzufügen" (empty) at the choice of a service. */
    data class Add(val address: String) : TvSettingsCover
    data class SignInAgain(val account: AccountRow) : TvSettingsCover
    data object Approve : TvSettingsCover
    data class Headers(val account: String) : TvSettingsCover
    data object Report : TvSettingsCover
    data object Log : TvSettingsCover
    data object Discord : TvSettingsCover
    data object Licenses : TvSettingsCover
    data object Looks : TvSettingsCover
    data object Support : TvSettingsCover
    /** Only with `-Pshare=true` something leads to these two (`TvSharePages.kt`). */
    data object Devices : TvSettingsCover
    data object Receive : TvSettingsCover
}

/** The short form to type. */
private const val REPORT_SHORT = "github.com/paulherter/swiftly-player/issues"

/** Draws the open page over the settings. Each one takes back itself: where the sign-in goes back, only its page knows. [home] closes the settings and shows Start. */
@Composable
internal fun TvSettingsCoverLayer(session: MusicSession, desk: TvSettingsDesk, approval: PageModel<DeviceApprovalView, DeviceApprovalIntent>, front: Boolean, home: () -> Unit) = TvSettingsLayer(desk.cover, front, null) { cover ->
    val close: () -> Unit = { if (desk.cover == cover) desk.cover = null }
    Box(Modifier.fillMaxSize().background(Theme.reason)) {
        when (cover) {
            is TvSettingsCover.Add -> SignInCover(session, close) { TvSignInFlow(session, cover.address, close) }
            is TvSettingsCover.SignInAgain -> SignInCover(session, close) { TvSignInAgain(session, cover.account, translated("Abbrechen"), close, close) }
            is TvSettingsCover.Approve -> ApprovePage(approval, close)
            is TvSettingsCover.Headers -> HeadersPage(session, cover.account, close)
            is TvSettingsCover.Report -> CodePage(translated("Fehler melden"), reportAddress(), REPORT_SHORT, close = close)
            is TvSettingsCover.Discord -> CodePage(translated("Discord beitreten"), DISCORD, DISCORD.removePrefix("https://"), close = close)
            is TvSettingsCover.Log -> LogPage(close)
            is TvSettingsCover.Licenses -> LicensesPage(close)
            is TvSettingsCover.Looks -> TvLooksPage(session, home = home, close = close)
            is TvSettingsCover.Support -> TvSupportPage(session, home = home, close = close)
            is TvSettingsCover.Devices -> TvDevicesPage(session, close)
            // The support that came is said thanks for where a purchase is.
            is TvSettingsCover.Receive -> TvReceivePage(session, { desk.cover = TvSettingsCover.Support }, close)
        }
    }
}

/** A sign-in inside the settings: it begins anew, and goes away by itself once the account is there. */
@Composable
private fun SignInCover(session: MusicSession, close: () -> Unit, content: @Composable () -> Unit) {
    // The core still says "signed in" from the last time until it has begun again.
    var began by remember { mutableStateOf(false) }
    val step = session.signIn.step
    LaunchedEffect(Unit) { session.send(SignInIntent.Reset) }
    LaunchedEffect(step) { if (step != SignInStep.SIGNED_IN) began = true else if (began) close() }
    // Left on the way: nothing goes on waiting for a code or a server.
    DisposableEffect(Unit) { onDispose { if (session.signIn.step != SignInStep.SIGNED_IN) session.send(SignInIntent.Reset) } }
    if (!began) BackHandler(LocalTvFront.current, close)
    content()
}

// Quick Connect for another device

private enum class TvApproveSpot { Code, Send, Back }

private const val CODE_LENGTH = 6
private const val CODE_LEAST = 4
private const val APPROVED_MS = 2_000L

/** The digits another device shows, approved with this account. */
@Composable
private fun BoxScope.ApprovePage(model: PageModel<DeviceApprovalView, DeviceApprovalIntent>, close: () -> Unit) {
    val view = model.view
    val places = remember { TvPlaces() }
    val scope = rememberCoroutineScope()
    var code by remember { mutableStateOf("") }
    BackHandler(LocalTvFront.current, close)
    LaunchedEffect(Unit) { model.send(DeviceApprovalIntent.Load) }
    LaunchedEffect(view.error) { if (view.error != null && places.last != null) places.take(TvApproveSpot.Code) }
    LaunchedEffect(view.step) { if (view.step == DeviceApprovalStep.APPROVED) { delay(APPROVED_MS); close() } }
    // The button stays in reach while nothing can be sent, so the focus never loses its place.
    fun submit() {
        if (view.step == DeviceApprovalStep.SENDING || view.step == DeviceApprovalStep.APPROVED) return
        if (code.length < CODE_LEAST) scope.launch { places.take(TvApproveSpot.Code) } else model.send(DeviceApprovalIntent.Submit(code))
    }
    TvHolds(places, TvApproveSpot.Code)
    TvFormGlow()
    TvForm(view.title, view.hint, top = TvFormSpec.topCode) {
        TvFormField(places, TvApproveSpot.Code, code, { next -> code = next.filter(Char::isDigit).take(CODE_LENGTH) }, view.codeLabel, Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp).width(TvFormSpec.column),
                    type = KeyboardType.Number, busy = view.step == DeviceApprovalStep.SENDING) { submit() }
        TvFormError(view.error)
        view.done?.let { BasicText(it, Modifier.padding(top = SwiftlyTokens.TV.Spacing.sm.dp), tvText(FORM_SMALL).copy(color = Theme.accent)) }
        TvFormButton(places, TvApproveSpot.Send, view.buttonLabel, Modifier.padding(top = SwiftlyTokens.TV.Spacing.lg.dp), busy = view.step == DeviceApprovalStep.SENDING, dim = code.length < CODE_LEAST) { submit() }
        TvFormButton(places, TvApproveSpot.Back, translated("Zurück"), Modifier.padding(top = SwiftlyTokens.TV.Spacing.sm.dp), action = close)
    }
}

// Eigene Header

private enum class TvHeadersSpot { Save, Back }

/** Something changed, and no header is half written or one Swiftly sets itself. Empty pairs simply do not count. */
internal fun tvHeadersSavable(rows: List<TvHeaderRow>, kept: List<TvHeaderRow>, locked: (String) -> Boolean): Boolean =
    rows.sendable() != kept.sendable() && rows.all { !locked(it.name) && it.name.isBlank() == it.value.isBlank() }

/** The headers of one account's server. The values are credentials: shown as dots, given to the core and nowhere else. */
@Composable
private fun HeadersPage(session: MusicSession, account: String, close: () -> Unit) {
    val kept = remember { session.core.ownHeaders(account).mapIndexed { at, header -> TvHeaderRow(at + 1, header.name, header.value) } }
    val rows = remember { mutableStateListOf<TvHeaderRow>().apply { addAll(kept); add(TvHeaderRow(kept.size + 1)) } }
    val places = remember { TvPlaces() }
    val savable = tvHeadersSavable(rows, kept) { ownHeaderLocked(it) }
    BackHandler(LocalTvFront.current, close)
    TvHolds(places, TvHeaderPlace(kept.size + 1, TvHeaderPart.Name))
    TvForm(translated("Eigene Header"), top = TvSettingsSpec.formTop) {
        Column(Modifier.padding(top = SwiftlyTokens.TV.Spacing.railGap.dp), horizontalAlignment = Alignment.CenterHorizontally) { TvHeaderFields(places, rows) }
        Row(Modifier.padding(top = TvSettingsSpec.buttonGap), Arrangement.spacedBy(TvSettingsSpec.halfGap)) {
            TvFormButton(places, TvHeadersSpot.Save, translated("Sichern"), dim = !savable, width = TvSettingsSpec.half) { if (savable) { session.core.setOwnHeaders(account, rows.sendable()); close() } }
            TvFormButton(places, TvHeadersSpot.Back, translated("Zurück"), width = TvSettingsSpec.half, action = close)
        }
    }
}

// Pages with a code for the phone

private data object TvCodeBack

/** Title, the address as a code to scan, its short form to type, "Zurück". [address] null: not there yet, its place stays empty. [text]: why, or what to do. */
@Composable
private fun CodePage(title: String, address: String?, short: String?, text: String? = null, close: () -> Unit) {
    val places = remember { TvPlaces() }
    BackHandler(LocalTvFront.current, close)
    TvHolds(places, TvCodeBack)
    Column(Modifier.fillMaxSize(), Arrangement.Center, Alignment.CenterHorizontally) {
        TvFormTitle(title)
        if (text != null) BasicText(text, Modifier.padding(top = SwiftlyTokens.TV.Spacing.sm.dp).width(TvSettingsSpec.codeText), tvText(CODE_TEXT).copy(color = Theme.fontQuiet, textAlign = TextAlign.Center))
        Box(Modifier.padding(top = (SwiftlyTokens.TV.Spacing.xl + SwiftlyTokens.TV.Spacing.xs).dp).size(TvSettingsSpec.code + TvSettingsSpec.codeInset * 2)) { if (address != null) QrCode(address, TvSettingsSpec.code, TvSettingsSpec.codeInset, TvSettingsSpec.codeCorner) }
        if (short != null) BasicText(short, Modifier.padding(top = SwiftlyTokens.TV.Spacing.md.dp), tvText(CODE_TEXT).copy(color = Theme.fontText))
        TvPlainButton(places, TvCodeBack, translated("Zurück"), Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp), action = close)
    }
}

private const val CODE_TEXT = 30f

/** "Protokoll teilen": the TV has no share sheet, so it serves the last hour in the local network for as long as this page is open. */
@Composable
private fun LogPage(close: () -> Unit) {
    val server = remember { TvLogServer() }
    var address by remember { mutableStateOf<String?>(null) }
    var failed by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        address = withContext(Dispatchers.IO) {
            // The core blacks out what could be a credential; the first line is the version, which it writes itself.
            server.start(logShareText(BuildConfig.VERSION_NAME, "Android ${Build.VERSION.RELEASE}", System.currentTimeMillis() / 1000.0, lastHour().lines().drop(1)))
        }
        failed = address == null
    }
    DisposableEffect(Unit) { onDispose { server.stop() } }
    CodePage(translated("Protokoll teilen"), address, null,
             translated(if (failed) "Das Protokoll ließ sich nicht bereitstellen. Prüf, ob der Fernseher im WLAN ist." else "Scann den Code mit dem Handy, im selben WLAN wie der Fernseher. Er gilt nur, solange dieses Fenster offen ist."), close)
}

// Open-Source-Lizenzen

private data class TvLicensePlace(val id: String)
private data class TvParagraphPlace(val at: Int)
private class TvParagraph(val text: String, val title: Boolean = false)

/** The components at the left, the text of the focused one at the right. Back from the text goes to the list first. */
@Composable
private fun LicensesPage(close: () -> Unit) {
    val context = LocalContext.current
    val left = remember { TvPlaces() }
    val right = remember { TvPlaces() }
    val scope = rememberCoroutineScope()
    var chosen by remember { mutableStateOf<LicenseComponent?>(null) }
    var entered by remember { mutableStateOf(false) }
    var missing by remember { mutableStateOf(false) }
    val list by produceState(emptyList<LicenseComponent>()) {
        value = licensesHere(context)
        chosen = value.firstOrNull()
        missing = value.isEmpty()
    }
    val text by produceState(emptyList<TvParagraph>(), chosen) { value = chosen?.let { one -> withContext(Dispatchers.IO) { paragraphs(one) { LicenseState.text(context, it) } } }.orEmpty() }
    val toList: () -> Unit = { chosen?.let { one -> scope.launch { left.take(TvLicensePlace(one.id)) } } }
    // A new text begins at its top; so does the same one when it is entered again.
    val state = remember(chosen?.id) { LazyListState() }
    BackHandler(LocalTvFront.current) { if (entered) toList() else close() }
    if (missing) return CodePage(translated("Open-Source-Lizenzen"), null, null, translated("Die Lizenzliste fehlt in dieser Fassung. Du findest sie auf GitHub in THIRD-PARTY-NOTICES.md."), close)

    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(TvSettingsSpec.scrollTop, TvSpec.edge)) {
        list.firstOrNull()?.let { TvHolds(left, TvLicensePlace(it.id), mayTake = { !entered }) }
        TvHolds(right, TvParagraphPlace(0), mayTake = { entered })
        // The title stands; the rows go under it. They lie on the page without a box, as wide as their focus surface.
        Column(Modifier.padding(start = TvSpec.edge, top = TvSpec.barTop).width(TvSettingsSpec.left).fillMaxHeight().onFocusChanged { if (it.hasFocus) entered = false }) {
            BasicText(translated("Open-Source-Lizenzen"), Modifier.padding(start = SwiftlyTokens.TV.Spacing.md.dp).asHeading(), TvType.pageTitle)
            Column(Modifier.fillMaxWidth().weight(1f).verticalScroll(rememberScrollState()).padding(top = SwiftlyTokens.TV.Spacing.xs.dp, bottom = TvSpec.barTop)) {
                list.forEachIndexed { at, one ->
                    val place = TvLicensePlace(one.id)
                    val into: () -> Unit = { chosen = one; scope.launch { state.scrollToItem(0); right.take(TvParagraphPlace(0)) } }
                    // The text follows the focus at once.
                    LaunchedEffect(left.at == place) { if (left.at == place) chosen = one }
                    TvSetRow(left, place, one.name, Modifier.onPreviewKeyEvent { event -> (event.key == Key.DirectionRight).also { if (it && event.type == KeyEventType.KeyDown) into() } }, first = at == 0) { into() }
                }
            }
        }
        key(chosen?.id) {
            LazyColumn(Modifier.padding(start = TvSettingsSpec.rightStart).width(TvSettingsSpec.right).fillMaxHeight().onFocusChanged { if (it.hasFocus) entered = true }
                           .onPreviewKeyEvent { event -> (event.key == Key.DirectionLeft).also { if (it && event.type == KeyEventType.KeyDown) toList() } },
                       state, contentPadding = PaddingValues(vertical = TvSpec.barTop)) {
                itemsIndexed(text) { at, block -> Paragraph(right, TvParagraphPlace(at), block) }
            }
        }
    }
}

@Composable
private fun Paragraph(places: TvPlaces, place: TvParagraphPlace, block: TvParagraph) {
    val focused = places.at == place
    BasicText(block.text, Modifier.fillMaxWidth().place(places, place).focusable().background(if (focused) SwiftlyTokens.Colors.surfaceFocus.color else Color.Transparent, smoothRoundedShape(SwiftlyTokens.TV.Radius.control.dp))
                  .padding(horizontal = SwiftlyTokens.TV.Spacing.md.dp, vertical = SwiftlyTokens.TV.Spacing.sm.dp),
              if (block.title) TvType.blockTitle else TvType.meta.copy(color = if (focused) White else Theme.fontQuiet))
}

private fun paragraphs(one: LicenseComponent, read: (String) -> String?): List<TvParagraph> = buildList {
    add(TvParagraph(one.name, true))
    add(TvParagraph("${translated("Fassung")}: ${one.version}\n${translated("Lizenz")}: ${one.licenseShown}\n${translated("Urheber")}: ${one.author}\n${translated("Quelle")}: ${one.source}"))
    one.note?.let { add(TvParagraph(it)) }
    for (file in one.texts) {
        val text = read(file)
        if (text == null) { add(TvParagraph(translated("Der Text fehlt in dieser Fassung."))); continue }
        add(TvParagraph(translated("Lizenztext"), true))
        licenseParagraphs(text).forEach { add(TvParagraph(it)) }
    }
}
