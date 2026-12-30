package de.paulherter.swiftly.music

import android.content.Intent
import android.os.Build
import android.text.format.Formatter
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyAvatar
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonSize
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.parts.SwiftlyField
import de.paulherter.swiftly.design.parts.SwiftlyProgress
import de.paulherter.swiftly.design.parts.SwiftlyProgressMode
import de.paulherter.swiftly.design.parts.SwiftlyRow
import de.paulherter.swiftly.design.parts.SwiftlyRowLook
import de.paulherter.swiftly.design.parts.SwiftlyRowMode
import de.paulherter.swiftly.design.parts.SwiftlySettingGroup
import de.paulherter.swiftly.design.parts.SwiftlySwitcher
import de.paulherter.swiftly.design.parts.SwiftlySwitcherMode
import de.paulherter.swiftly.design.parts.SwiftlySwitcherPerson
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.AccountRow
import de.paulherter.swiftly.music.core.ConnectionCheck
import de.paulherter.swiftly.music.core.DeviceApprovalIntent
import de.paulherter.swiftly.music.core.DeviceApprovalStep
import de.paulherter.swiftly.music.core.DownloadedIntent
import de.paulherter.swiftly.music.core.EqPreset
import de.paulherter.swiftly.music.core.MusicSettingsIntent
import de.paulherter.swiftly.music.core.OwnHeader
import de.paulherter.swiftly.music.core.RequestsAvailability
import de.paulherter.swiftly.music.core.SmartBudget
import de.paulherter.swiftly.music.core.SmartDownloadsIntent
import de.paulherter.swiftly.music.core.SmartDownloadsState
import de.paulherter.swiftly.music.core.SmartKind
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import java.io.IOException
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

// The profile and what stands behind it (iOS `MusicSettingsScreen`): one page of groups each, on the stack of the shown place.

@Composable
fun SettingsRoute(shell: Shell, page: SettingsPage) = when (page) {
    SettingsPage.Profile -> ProfilePage(shell)
    SettingsPage.Account -> AccountPage(shell)
    SettingsPage.QuickConnect -> QuickConnectPage(shell)
    SettingsPage.Playback -> PlaybackPage(shell)
    SettingsPage.Equalizer -> EqualizerPage(shell)
    SettingsPage.Downloads -> DownloadsPage(shell)
    SettingsPage.SmartDownloads -> SmartDownloadsPage(shell)
    SettingsPage.Look, SettingsPage.LookChoice -> LooksPage(shell)
    SettingsPage.Server -> ServerPage(shell)
    SettingsPage.OwnHeaders -> OwnHeadersPage(shell)
    SettingsPage.Report -> HelpPages(shell)
    SettingsPage.AddAccount -> AddAccountPage(shell, known = true)
    SettingsPage.AddServer -> AddAccountPage(shell, known = false)
    SettingsPage.QualityWifi, SettingsPage.QualityCellular, SettingsPage.QualityDownload -> QualityPage(shell, page)
    SettingsPage.Crossfade -> CrossfadePage(shell)
    SettingsPage.SmartBudget -> SmartBudgetPage(shell)
    SettingsPage.Fault -> FaultPage(shell)
    SettingsPage.News -> NewsPage(shell)
    SettingsPage.Licenses -> LicensesPage(shell)
    SettingsPage.Devices, SettingsPage.ConnectDevice, SettingsPage.Receive -> shell.session.share.Page(shell, page)
}

/** A page of groups. [flush]: in the tablet's column its first group has no heading and starts right under the title. */
@Composable
fun SettingsFrame(shell: Shell, title: String, flush: Boolean = false, content: @Composable ColumnScope.() -> Unit) {
    val scroll = rememberScrollState()
    val density = LocalDensity.current.density
    val first = LocalColumnFirst.current
    // The first group of a page in the phone's sheet stands closer to its row; the profile's card has no heading above it.
    val trim = LocalPlaceFrame.current.let { if (it == null) 0.dp else if (it.first) -SwiftlyTokens.Spacing.sm.dp else if (flush) Theme.groupTop else Theme.firstGroupTrim }
    if (first != null) ColumnPage(title, first, { (scroll.value / density).coerceAtMost(far) }, shell::back) { top ->
        Box(Modifier.fillMaxSize().verticalScroll(scroll).imePadding().padding(top = top - if (flush) Theme.groupTop else Theme.firstGroupTrim, bottom = columnEnd())) {
            Column(Modifier.widthIn(max = ColumnSetting.width + Theme.edgeSpacing * 2).fillMaxWidth(), content = content)
        }
    }
    else SubPage(title, { (scroll.value / density).coerceAtMost(far) }, shell::back) { top ->
        Box(Modifier.fillMaxSize().verticalScroll(scroll).imePadding().padding(top = top - trim, bottom = shell.clearance + SwiftlyTokens.Spacing.xl.dp), contentAlignment = Alignment.TopCenter) {
            Column(Modifier.widthIn(max = Theme.readWidth).fillMaxWidth(), content = content)
        }
    }
}

/** The rows with the app's own arrow at their end. */
internal val RowLook: SwiftlyRowLook
    @Composable get() = SwiftlyRowLook(accent = Theme.accent, warning = Theme.warning, glyph = { slot(glyph(it)) })

/** The one line of a setting that leads on. */
@Composable
internal fun Leads(glyph: Glyph, title: String, value: String? = null, dimmed: Boolean = false, modifier: Modifier = Modifier, action: (() -> Unit)?) =
    SwiftlyRow(SwiftlyRowMode.Navigation, title, modifier, icon = slot(glyph), value = value, dimmed = dimmed, look = RowLook, action = action)

@Composable
internal fun Switches(glyph: Glyph, title: String, on: Boolean, enabled: Boolean = true, set: (Boolean) -> Unit) =
    SwiftlyRow(SwiftlyRowMode.Toggle, title, icon = slot(glyph), isOn = on, onIsOnChange = set, enabled = enabled, look = RowLook)

internal fun kbps(value: UInt): String = if (value == 0u) translated("Original") else translated("%s kbit/s", value.toString())
private fun fade(seconds: UInt): String = if (seconds == 0u) translated("Aus") else translated("%d Sek.", seconds.toLong())

@Composable
fun bytes(count: ULong): String = Formatter.formatShortFileSize(LocalContext.current, count.toLong())

internal fun Shell.page(page: SettingsPage) = open(MusicRoute.Settings(page))

internal const val VERSION = "Swiftly Music ${BuildConfig.VERSION_NAME}"

@Composable
private fun ProfilePage(shell: Shell) = SettingsFrame(shell, translated("Profil")) { ProfileGroups(shell) }

/** What the profile lists. [shown]: on the tablet the page beside the list, whose row is marked; null on the phone. */
@Composable
internal fun ProfileGroups(shell: Shell, shown: SettingsPage? = null) {
    val session = shell.session
    val settings = session.settings
    val smart = session.smart
    val pick = LocalPick.current
    val selected = SwiftlyTokens.Colors.surfaceSelected.color
    fun mark(page: SettingsPage): Modifier = if (page == shown) Modifier.background(selected).semantics { this.selected = true } else Modifier
    AccountCard(session.active, shown == null && session.accounts.size > 1, mark(SettingsPage.Account), open = { shell.page(SettingsPage.Account) }) {
        pick(Pick(translated("Konto wechseln"), session.accounts.map { row -> PickEntry(row.userName, row.active) { if (!row.active) session.switchTo(row.key) } }))
    }
    SupportOrLookEntry(shell) { shell.page(SettingsPage.Look) }
    session.share.ProfileRows(open = { shell.page(it) }, mark = ::mark)
    SwiftlySettingGroup { Leads(Glyph.LoadCircle, translated("Downloads"), bytes(if (shown != null) smart.usedBytes else smart.autoBytes + smart.manualBytes), modifier = mark(SettingsPage.Downloads)) { shell.page(SettingsPage.Downloads) } }
    SwiftlySettingGroup(title = translated("Funktionen")) {
        Switches(Glyph.LoadCircle, translated("Smart Downloads"), smart.settings.budget != SmartBudget.OFF) { on ->
            session.send(MusicSettingsIntent.SetSmartBudget(if (on) SmartBudget.GB10 else SmartBudget.OFF))
        }
        // Only where the server takes requests at all.
        if (session.requests.view.availability is RequestsAvailability.On)
            Switches(Glyph.SparkleSearch, translated("Anfragen (Bereich)"), settings.requests) { session.send(MusicSettingsIntent.SetRequests(it)) }
        Switches(Glyph.Laptop, "Swiftly Connect", settings.swiftlyConnect) { session.send(MusicSettingsIntent.SetSwiftlyConnect(it)) }
    }
    if (shown == null && session.requestsOn) SwiftlySettingGroup {
        Leads(Glyph.SparkleSearch, translated("Anfragen (Bereich)")) { shell.open(MusicRoute.Fetching) }
    }
    SwiftlySettingGroup(title = translated("Einstellungen")) {
        Leads(Glyph.PlayOutline, translated("Wiedergabe"), kbps(settings.qualityWifiKbps), modifier = mark(SettingsPage.Playback)) { shell.page(SettingsPage.Playback) }
        Leads(Glyph.Palette, translated("Aussehen"), modifier = mark(SettingsPage.Look)) { shell.page(SettingsPage.Look) }
        Leads(Glyph.Server, translated("Server"), session.active?.serverName, modifier = mark(SettingsPage.Server)) { shell.page(SettingsPage.Server) }
    }
    SwiftlySettingGroup { Leads(Glyph.LifeBuoy, translated("Hilfe"), modifier = mark(SettingsPage.Report)) { shell.page(SettingsPage.Report) } }
    BasicText(VERSION, Modifier.fillMaxWidth().padding(top = SwiftlyTokens.Spacing.pageWide.dp),
              swiftlyText(SwiftlyTokens.TypeScale.captionSmall).copy(color = Theme.fontVeryQuiet, textAlign = TextAlign.Center))
}

private val CardAvatar = 56.dp

@Composable
private fun AccountCard(account: AccountRow?, many: Boolean, ground: Modifier, open: () -> Unit, pick: () -> Unit) = Row(
    Modifier.padding(horizontal = Theme.edgeSpacing).fillMaxWidth().clip(smoothRoundedShape(SwiftlyCorner.card.dp)).background(Theme.groupsArea).then(ground).tap(action = open)
        .padding(horizontal = if (inColumn) Theme.edgePageWide else SwiftlyTokens.Spacing.rowPadH.dp, vertical = SwiftlyTokens.Spacing.rowPadV.dp),
    Arrangement.spacedBy((if (inColumn) SwiftlyTokens.Spacing.rowPadV else SwiftlyTokens.Spacing.md).dp), Alignment.CenterVertically,
) {
    val column = inColumn
    SwiftlyAvatar(account?.userName ?: "?", CardAvatar, image = account?.imageUrl)
    Column(Modifier.weight(1f)) {
        val quiet = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontVeryQuiet)
        BasicText(account?.userName ?: translated("Angemeldet"), style = swiftlyText(SwiftlyTokens.TypeScale.headingCategory).copy(color = Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
        BasicText(account?.serverName.orEmpty(), style = quiet, maxLines = if (column) 3 else 2, overflow = TextOverflow.Ellipsis)
        account?.run { if (column) serverDescription.ifEmpty { service.brandName } else serverDescription }?.takeIf { it.isNotEmpty() }?.let { BasicText(it, style = quiet, maxLines = 2, overflow = TextOverflow.Ellipsis) }
    }
    if (many) SwiftlyButton(translated("Wechseln"), SwiftlyButtonStyle(SwiftlyButtonMode.Secondary, SwiftlyButtonSize.Compact, stretches = false), pick)
    else Symbol(Glyph.AngleRight, if (column) 13.dp else 16.dp, color = Theme.font)
}

@Composable
private fun AccountPage(shell: Shell) {
    val session = shell.session
    val active = session.active
    val menu = LocalMenu.current
    val haptics = LocalSwiftlyHaptics.current
    val approval = keptModel("approval ${active?.key}") { session.deviceApproval() }
    val column = inColumn
    SettingsFrame(shell, translated("Konto")) {
        SwiftlySettingGroup(title = translated("Konten")) {
            SwiftlySwitcher(SwiftlySwitcherMode.List, session.accounts.map { SwiftlySwitcherPerson(it.key, it.userName, if (column) it.service.brandName + " · " + it.serverName else it.serverName, it.imageUrl, active = it.active) },
                            checkGlyph = slot(Glyph.Checkmark, if (column) 20f else 16f), accent = Theme.accent, line = Theme.line, pick = { key -> if (key != active?.key) { haptics.select(); session.switchTo(key) } })
            if (!column && session.accounts.size > 1) Switches(Glyph.Cluster, translated("Beim Start fragen"), session.settings.askWho) { session.send(MusicSettingsIntent.SetAskWho(it)) }
        }
        if (column && session.accounts.size > 1) SwiftlySettingGroup {
            Switches(Glyph.Cluster, translated("Beim Start fragen, wer hört"), session.settings.askWho) { session.send(MusicSettingsIntent.SetAskWho(it)) }
        }
        SwiftlySettingGroup(title = translated("Hinzufügen")) {
            // On the same server: its address is known already.
            Leads(Glyph.Plus, translated("Konto hinzufügen")) { if (column) shell.page(SettingsPage.AddAccount) else shell.addAccount(active?.key?.substringBefore("|")) }
            Leads(Glyph.ServerRoute, translated("Server hinzufügen")) { if (column) shell.page(SettingsPage.AddServer) else shell.addAccount(null) }
            if (approval.view.offered) Leads(if (column) Glyph.Keys else Glyph.TextSearch, approval.view.title) { shell.page(SettingsPage.QuickConnect) }
        }
        SwiftlySettingGroup {
            Leads(Glyph.SignOut, translated("Abmelden")) {
                if (active != null && column) shell.navigation.profile?.confirm = Question(translated("Von %s abmelden?", active.serverName), translated("Geladene Musik bleibt auf dem Gerät. Die Warteschlange geht verloren."),
                                                                         translated("Abmelden")) { session.signOut(active.key) }
                else if (active != null) menu(Menu(translated("Von %s abmelden?", active.userName), listOf(Act("rectangle.portrait.and.arrow.right", translated("Abmelden"), true) { session.signOut(active.key) }),
                                              translated("Du kannst dich jederzeit wieder anmelden.")))
            }
        }
    }
}

internal const val CODE_LENGTH = 6
internal const val APPROVED_MS = 2000L

/** Lets another device in by the code it shows. */
@Composable
private fun QuickConnectPage(shell: Shell) {
    if (inColumn) return ColumnQuickConnectPage(shell)
    val model = keptModel { shell.session.deviceApproval() }
    val view = model.view
    val haptics = LocalSwiftlyHaptics.current
    var code by remember { mutableStateOf("") }
    val send = { if (code.length == CODE_LENGTH && view.step != DeviceApprovalStep.SENDING) model.send(DeviceApprovalIntent.Submit(code)) }
    LaunchedEffect(view.step) { if (view.step == DeviceApprovalStep.APPROVED) { haptics.success(); delay(APPROVED_MS); shell.back() } }
    SettingsFrame(shell, view.title) {
        Column(Modifier.padding(horizontal = Theme.edgeSpacing), Arrangement.spacedBy(SwiftlyTokens.Spacing.lg.dp)) {
            BasicText(view.hint, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet))
            SwiftlyField(code, { next -> code = next.filter(Char::isDigit).take(CODE_LENGTH) }, view.codeLabel, Modifier.fillMaxWidth(), focusRequest = 1, imeAction = ImeAction.Done, onSubmit = send)
            (view.done ?: view.error)?.let { BasicText(it, style = swiftlyText(SwiftlyTokens.TypeScale.labelTile).copy(color = if (view.done != null) Theme.accent else Theme.error)) }
            SwiftlyButton(view.buttonLabel, SwiftlyButtonStyle(SwiftlyButtonMode.Primary, loading = view.step == DeviceApprovalStep.SENDING, look = ButtonLook), send, Modifier.fillMaxWidth(), enabled = code.length == CODE_LENGTH)
        }
    }
}

@Composable
private fun PlaybackPage(shell: Shell) {
    val session = shell.session
    val settings = session.settings
    val pick = LocalPick.current
    val quality = { title: String, now: UInt, set: (UInt) -> MusicSettingsIntent -> pick(Pick(title, session.qualityLevels.map { PickEntry(kbps(it), it == now) { session.send(set(it)) } })) }
    val column = inColumn
    SettingsFrame(shell, translated("Wiedergabe")) {
        SwiftlySettingGroup(title = translated("Qualität")) {
            Leads(Glyph.Wlan, translated("Im WLAN"), kbps(settings.qualityWifiKbps)) { if (column) shell.page(SettingsPage.QualityWifi) else quality(translated("Im WLAN"), settings.qualityWifiKbps) { MusicSettingsIntent.SetQualityWifi(it) } }
            Leads(Glyph.BarReception, translated("Mobil"), kbps(settings.qualityCellularKbps)) { if (column) shell.page(SettingsPage.QualityCellular) else quality(translated("Mobil"), settings.qualityCellularKbps) { MusicSettingsIntent.SetQualityCellular(it) } }
        }
        SwiftlySettingGroup(title = translated("Ablauf")) {
            Switches(Glyph.Queue, translated("Ähnliche Musik weiterspielen"), settings.autoplaySimilar) { session.send(MusicSettingsIntent.SetAutoplaySimilar(it)) }
            Switches(Glyph.Speaker, translated("Lautstärke angleichen"), settings.loudnessLevelling) { session.send(MusicSettingsIntent.SetLoudnessLevelling(it)) }
            Leads(MusicGlyph.Arrows, translated("Überblenden"), if (column) seconds(settings.crossfadeS) else fade(settings.crossfadeS)) {
                if (column) shell.page(SettingsPage.Crossfade) else pick(Pick(translated("Überblenden"), session.crossfadeLevels.map { PickEntry(fade(it), it == settings.crossfadeS) { session.send(MusicSettingsIntent.SetCrossfade(it)) } }))
            }
            Leads(Glyph.SliderControl, translated("Equalizer"), settings.eqPreset.word) { shell.page(SettingsPage.Equalizer) }
        }
        SwiftlySettingGroup(title = translated("Songtext")) {
            Switches(Glyph.Globe, translated("Songtexte aus dem Netz"), settings.lyricsOnline) { session.send(MusicSettingsIntent.SetLyricsOnline(it)) }
        }
        SwiftlySettingGroup(title = translated("Server")) { Switches(Glyph.Bar, translated("Wiedergaben melden"), settings.scrobble) { session.send(MusicSettingsIntent.SetScrobble(it)) } }
    }
}

val EqPreset.word: String
    get() = translated(when (this) {
        EqPreset.OFF -> "Aus"
        EqPreset.BASS -> "Bass"
        EqPreset.TREBLE -> "Höhen"
        EqPreset.VOCAL -> "Stimme"
        EqPreset.ACOUSTIC -> "Akustisch"
        EqPreset.ELECTRONIC -> "Elektronisch"
        EqPreset.HEADPHONES -> "Kopfhörer"
        EqPreset.CUSTOM -> "Eigene"
    })

@Composable
private fun DownloadsPage(shell: Shell) {
    val session = shell.session
    val settings = session.settings
    val smart = session.smart
    val pick = LocalPick.current
    val menu = LocalMenu.current
    DisposableEffect(Unit) { onDispose { if (session.smart.notice != null) session.downloads.send(SmartDownloadsIntent.DismissNotice) } }
    val column = inColumn
    // Counts the songs on the device, again whenever something finished or went away.
    val songs = if (!column) "" else {
        val downloaded = keptModel("downloaded") { session.downloaded() }
        LaunchedEffect(smart.usedBytes) { downloaded.send(DownloadedIntent.Load) }
        downloaded.view.songs
    }
    val used = bytes(smart.usedBytes)
    SettingsFrame(shell, translated("Downloads")) {
        SwiftlySettingGroup(title = translated("Laden")) {
            Leads(Glyph.TrayArrowDown, translated("Qualität"), kbps(settings.qualityDownloadKbps)) {
                if (column) shell.page(SettingsPage.QualityDownload) else pick(Pick(translated("Qualität"), session.qualityLevels.map { PickEntry(kbps(it), it == settings.qualityDownloadKbps) { session.send(MusicSettingsIntent.SetQualityDownload(it)) } }))
            }
            Switches(Glyph.Wlan, translated("Nur über WLAN"), settings.wifiOnlyDownloads) { session.send(MusicSettingsIntent.SetWifiOnlyDownloads(it)) }
            Leads(Glyph.LoadCircle, translated("Smart Downloads"), smart.budgetChoices.firstOrNull { it.selected }?.label) { shell.page(SettingsPage.SmartDownloads) }
        }
        SwiftlySettingGroup(title = translated("Wiedergabe")) {
            Switches(Glyph.CloudSlash, translated("Nur Heruntergeladenes"), settings.downloadedOnly) { session.send(MusicSettingsIntent.SetDownloadedOnly(it)) }
        }
        // The core's word ("Nicht genug Speicherplatz.") stands here once and goes with the page.
        SwiftlySettingGroup(title = translated("Speicher"), footer = smart.notice) {
            if (column) SwiftlyRow(SwiftlyRowMode.Value, translated("Geladen"), icon = slot(Glyph.Drive), under = songs.takeIf { it.isNotEmpty() }, value = used)
            Leads(Glyph.Papierkorb, translated("Alles Geladene entfernen"), used.takeIf { !column }, dimmed = smart.usedBytes == 0uL, action = if (smart.usedBytes == 0uL) null else ({
                if (column) shell.navigation.profile?.confirm = Question(translated("Alles Geladene entfernen?"), translated("%s. Auf dem Server bleibt alles.", listOf(songs, used).filter { it.isNotEmpty() }.joinToString(", ")),
                                                        translated("Entfernen")) { session.downloads.send(SmartDownloadsIntent.RemoveAll) }
                else menu(Menu(translated("Alles Geladene entfernen?"), listOf(Act("trash", translated("Entfernen"), true) { session.downloads.send(SmartDownloadsIntent.RemoveAll) }),
                    note = translated("Die Songs verschwinden von diesem Gerät. Auf dem Server bleibt alles.")))
            }))
        }
    }
}

@Composable
private fun SmartDownloadsPage(shell: Shell) {
    val session = shell.session
    val view = session.smart
    val pick = LocalPick.current
    val on = view.settings.budget != SmartBudget.OFF
    LaunchedEffect(Unit) { session.downloads.freeSpace(); session.downloads.send(SmartDownloadsIntent.Refresh) }
    val column = inColumn
    SettingsFrame(shell, view.title, flush = true) {
        SwiftlySettingGroup(title = translated("Speicher").takeIf { !column }) {
            Leads(Glyph.Drive, translated("Höchstens"), view.budgetChoices.firstOrNull { it.selected }?.label) {
                if (column) shell.page(SettingsPage.SmartBudget) else pick(Pick(translated("Höchstens"), view.budgetChoices.map { choice -> PickEntry(choice.label, choice.selected) { session.send(MusicSettingsIntent.SetSmartBudget(choice.budget)) } }))
            }
        }
        SwiftlySettingGroup(title = translated("Automatisch laden")) {
            for (choice in view.kindChoices) Switches(when (choice.kind) {
                SmartKind.FAVOURITES -> Glyph.Heart
                SmartKind.RECENT -> Glyph.History
                SmartKind.FREQUENT -> Glyph.Bar
                SmartKind.NEW -> Glyph.Funkeln
            }, choice.label, on && choice.on, enabled = on) { session.send(MusicSettingsIntent.SetSmartKind(choice.kind, it)) }
        }
        if (on) Column(Modifier.padding(horizontal = Theme.edgeSpacing + SwiftlyTokens.Spacing.rowPadH.dp).padding(top = SwiftlyTokens.Spacing.lg.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) {
            val quiet = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet)
            Row(horizontalArrangement = Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) {
                BasicText(view.status, Modifier.weight(1f), quiet)
                if (view.state is SmartDownloadsState.Error) BasicText(translated("Erneut versuchen"), Modifier.tap { session.downloads.send(SmartDownloadsIntent.Refresh) }, quiet.copy(color = Theme.accent))
                else BasicText(bytes(view.autoBytes), style = quiet.copy(fontFeatureSettings = "tnum"))
            }
            SwiftlyProgress(view.fraction.toFloat(), mode = SwiftlyProgressMode.Row)
        }
    }
}

@Composable
private fun ServerPage(shell: Shell) {
    if (inColumn) return ColumnServerPage(shell)
    val session = shell.session
    val active = session.active
    val scope = rememberCoroutineScope()
    var checking by remember { mutableStateOf(false) }
    var said by remember { mutableStateOf<String?>(null) }
    SettingsFrame(shell, translated("Server")) {
        SwiftlySettingGroup(title = active?.serverName ?: translated("Server")) {
            // The answer stands under the title: beside it an error has no room.
            SwiftlyRow(SwiftlyRowMode.Action, translated("Verbindung prüfen"), icon = slot(Glyph.Plug), under = if (checking) translated("Moment…") else said ?: active?.serverDescription.orEmpty(),
                       trailingIcon = slot(Glyph.Reload), action = {
                if (!checking) {
                    checking = true
                    scope.launch { said = session.said(session.checkConnection()); checking = false }
                }
            })
            if (active?.expired == true) Leads(Glyph.Person, translated("Neu anmelden"), action = shell.signInAgain)
        }
        SwiftlySettingGroup(title = translated("Erweitert")) { Leads(Glyph.Keys, translated("Eigene Header")) { shell.page(SettingsPage.OwnHeaders) } }
    }
}

internal suspend fun MusicSession.checkConnection(): ConnectionCheck = try {
    core.checkConnection()
} catch (e: CancellationException) {
    throw e
} catch (e: Exception) {
    ConnectionCheck.Unreachable
}

private fun MusicSession.said(check: ConnectionCheck): String = when (check) {
    is ConnectionCheck.Ok -> "${check.ms} ms"
    is ConnectionCheck.Unauthorized -> translated("Nicht angemeldet")
    is ConnectionCheck.Unreachable -> translated(if (online) "Der Server antwortet nicht." else "Kein Netz")
    is ConnectionCheck.Error -> translated("Der Server antwortet nicht.")
}

/** Headers of a gateway in front of the server, sent with every request. */
@Composable
private fun OwnHeadersPage(shell: Shell) {
    if (inColumn) return ColumnHeadersPage(shell)
    val session = shell.session
    val key = session.active?.key ?: return
    var saved by remember(key) { mutableStateOf(session.core.ownHeaders(key)) }
    val rows = remember(key) { mutableStateListOf<OwnHeader>().apply { addAll(saved.ifEmpty { listOf(OwnHeader("", "")) }) } }
    val wanted = rows.filter { it.name.isNotBlank() }.map { OwnHeader(it.name.trim(), it.value.trim()) }
    SettingsFrame(shell, translated("Eigene Header")) {
        Column(Modifier.padding(horizontal = Theme.edgeSpacing), Arrangement.spacedBy(SwiftlyTokens.Spacing.lg.dp)) {
            for ((at, row) in rows.withIndex()) Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) {
                    SwiftlyField(row.name, { rows[at] = row.copy(name = it) }, translated("Name"), Modifier.fillMaxWidth(), address = true, imeAction = ImeAction.Next)
                    SwiftlyField(row.value, { rows[at] = row.copy(value = it) }, translated("Wert"), Modifier.fillMaxWidth(), address = true, imeAction = ImeAction.Done)
                }
                GlyphButton(Glyph.Cross, translated("Entfernen"), 18.dp, Theme.fontVeryQuiet) { rows.removeAt(at) }
            }
            SwiftlyButton(translated("Header hinzufügen"), SwiftlyButtonStyle(SwiftlyButtonMode.Quiet), { rows.add(OwnHeader("", "")) }, glyph = slot(Glyph.Plus))
            if (wanted != saved) SwiftlyButton(translated("Sichern"), SwiftlyButtonStyle(SwiftlyButtonMode.Primary, look = ButtonLook), {
                session.core.setOwnHeaders(key, wanted)
                saved = session.core.ownHeaders(key)
            }, Modifier.fillMaxWidth())
        }
    }
}

internal const val DISCORD = "https://discord.gg/MeGwfv3UwN"

/** Only the version and the system, as on the iPhone (`Community.errorReport`): nothing a person would not write into a public report. */
internal fun reportAddress(): String =
    "https://github.com/paulherter/swiftly-player/issues/new?body=" + android.net.Uri.encode("\n\n---\nSwiftly $VERSION · Android ${Build.VERSION.RELEASE}")

@Composable
private fun HelpPages(shell: Shell) {
    val column = inColumn
    SettingsFrame(shell, translated("Hilfe")) {
        SwiftlySettingGroup(title = translated("Problem")) {
            Leads(Glyph.Beetle, translated("Fehler melden")) { shell.page(SettingsPage.Fault) }
            val links = LocalUriHandler.current
            SwiftlyRow(SwiftlyRowMode.Navigation, translated("Discord beitreten"), icon = slot(Glyph.Conversation), look = RowLook, action = { links.openUri(DISCORD) })
        }
        SwiftlySettingGroup(title = "Swiftly") {
            if (column) Leads(Glyph.Funkeln, translated("Was ist neu"), BuildConfig.VERSION_NAME) { shell.page(SettingsPage.News) }
            Leads(Glyph.Book, translated("Open-Source-Lizenzen")) { shell.page(SettingsPage.Licenses) }
        }
    }
}

/** The report on GitHub, or only the app's own lines. */
@Composable
internal fun ReportRows() {
    val links = LocalUriHandler.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    SwiftlyRow(SwiftlyRowMode.Navigation, translated("Auf GitHub melden"), icon = slot(Glyph.Beetle), under = translated("Mit deiner App-Version"), look = RowLook, action = { links.openUri(reportAddress()) })
    SwiftlyRow(SwiftlyRowMode.Navigation, translated("Protokoll teilen"), icon = slot(if (inColumn) Glyph.Share else Glyph.Document), under = translated("Die letzte Stunde, ohne Zugangsdaten"), look = RowLook, action = {
        scope.launch {
            val text = withContext(Dispatchers.IO) { lastHour() }
            context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text), null))
        }
    })
}

private const val HOUR_MS = 3_600_000L
/** What an intent carries safely; the end is what counts. */
private const val MOST_CHARS = 200_000

/** The app's own lines of the last hour; the core writes them without addresses and sign-ins. */
internal fun lastHour(): String = VERSION + "\n" + try {
    val since = SimpleDateFormat("MM-dd HH:mm:ss.000", Locale.US).format(Date(System.currentTimeMillis() - HOUR_MS))
    ProcessBuilder("logcat", "-d", "-v", "time", "-T", since, "$LogTag:*", "*:S").redirectErrorStream(true).start().inputStream.bufferedReader().use { it.readText() }.takeLast(MOST_CHARS)
} catch (e: IOException) {
    e.toString()
}
