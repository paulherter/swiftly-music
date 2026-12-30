package de.paulherter.swiftly.music

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.parts.SwiftlyField
import de.paulherter.swiftly.design.parts.SwiftlyPartsTheme
import de.paulherter.swiftly.design.parts.SwiftlyRow
import de.paulherter.swiftly.design.parts.SwiftlyRowMode
import de.paulherter.swiftly.design.parts.SwiftlySettingGroup
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.ConnectionCheck
import de.paulherter.swiftly.music.core.DeviceApprovalIntent
import de.paulherter.swiftly.music.core.DeviceApprovalStep
import de.paulherter.swiftly.music.core.MusicSettingsIntent
import de.paulherter.swiftly.music.core.OwnHeader
import de.paulherter.swiftly.music.core.SignInIntent
import de.paulherter.swiftly.music.core.SignInStep
import de.paulherter.swiftly.music.core.ownHeaderLocked
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

// The pages only the tablet's profile has (iOS `Sources/Music/Wide/Settings`): the choices as pages, the server with its answer, the
// headers with their values as dots, the report and what is new.

/** A glyph of its own in the column: the check of a choice, a line of what is new (iOS `Theme.rowSymbolSize`). */
private val ColumnGlyph = 20.dp

// MARK: Choices

/** Every value a row, the chosen one with its check. A tap chooses and stays. */
@Composable
private fun <T> ChoicePage(shell: Shell, title: String, choices: List<T>, label: (T) -> String, chosen: (T) -> Boolean, choose: (T) -> Unit) = SettingsFrame(shell, title, flush = true) {
    val haptics = LocalSwiftlyHaptics.current
    SwiftlySettingGroup {
        for (choice in choices) {
            val on = chosen(choice)
            SwiftlyRow(SwiftlyRowMode.Action, label(choice), Modifier.semantics { selected = on }, action = { if (!on) { haptics.select(); choose(choice) } }) {
                if (on) Symbol(Glyph.Checkmark, ColumnGlyph, color = Theme.accent)
            }
        }
    }
}

@Composable
internal fun QualityPage(shell: Shell, page: SettingsPage) {
    val settings = shell.session.settings
    val now = when (page) { SettingsPage.QualityWifi -> settings.qualityWifiKbps; SettingsPage.QualityCellular -> settings.qualityCellularKbps; else -> settings.qualityDownloadKbps }
    val title = when (page) { SettingsPage.QualityWifi -> "Im WLAN"; SettingsPage.QualityCellular -> "Mobil"; else -> "Qualität" }
    ChoicePage(shell, translated(title), shell.session.qualityLevels, ::kbps, { it == now }) {
        shell.session.send(when (page) {
            SettingsPage.QualityWifi -> MusicSettingsIntent.SetQualityWifi(it)
            SettingsPage.QualityCellular -> MusicSettingsIntent.SetQualityCellular(it)
            else -> MusicSettingsIntent.SetQualityDownload(it)
        })
    }
}

@Composable
internal fun SmartBudgetPage(shell: Shell) =
    ChoicePage(shell, translated("Höchstens"), shell.session.smart.budgetChoices, { it.label }, { it.selected }) { shell.session.send(MusicSettingsIntent.SetSmartBudget(it.budget)) }

internal fun seconds(count: UInt): String = if (count == 0u) translated("Aus") else translated("%d Sekunden", count.toLong())

/** Whole seconds from "Aus" to the longest. */
@Composable
internal fun CrossfadePage(shell: Shell) {
    val session = shell.session
    val now = session.settings.crossfadeS
    val most = session.crossfadeLevels.maxOrNull() ?: return
    SettingsFrame(shell, translated("Überblenden")) {
        Column(Modifier.padding(top = Theme.firstGroupTrim).padding(horizontal = Theme.edgeSpacing).fillMaxWidth().clip(smoothRoundedShape(SwiftlyTokens.Radius.card.dp)).background(Theme.groupsArea)
                   .padding(horizontal = SwiftlyTokens.Spacing.page.dp).padding(top = SwiftlyTokens.Spacing.page.dp, bottom = SwiftlyTokens.Spacing.md.dp)) {
            BasicText(seconds(now), Modifier.clearAndSetSemantics { }, swiftlyText(SwiftlyTokens.TypeScale.headingCategory).copy(color = Theme.font, fontFeatureSettings = "tnum"))
            Slider(now.toInt(), most.toInt()) { session.send(MusicSettingsIntent.SetCrossfade(it.toUInt())) }
            Row(Modifier.fillMaxWidth().clearAndSetSemantics { }, Arrangement.SpaceBetween) {
                val quiet = swiftlyText(SwiftlyTokens.TypeScale.captionSmall).copy(color = Theme.fontVeryQuiet)
                BasicText(translated("Aus"), style = quiet)
                BasicText(seconds(most), style = quiet)
            }
        }
    }
}

private val Knob = 11.dp

/** Steps from 0 to [most]; a finger that only scrolls the page leaves it alone. */
@Composable
private fun Slider(value: Int, most: Int, set: (Int) -> Unit) {
    val haptics = LocalSwiftlyHaptics.current
    // The finger's value until the core has it.
    var held by remember { mutableStateOf<Int?>(null) }
    val shown = held ?: value
    val current by rememberUpdatedState(set)
    val accent = Theme.accent
    val track = Theme.area
    val knob = Theme.font
    Canvas(Modifier.fillMaxWidth().height(SwiftlyTokens.Size.controlHeight.dp).semantics {
        contentDescription = translated("Überblenden")
        stateDescription = seconds(shown.toUInt())
        progressBarRangeInfo = ProgressBarRangeInfo(shown.toFloat(), 0f..most.toFloat(), most - 1)
        setProgress { current(it.roundToInt().coerceIn(0, most)); true }
    }.pointerInput(most) {
        val take = { x: Float ->
            val next = ((x - Knob.toPx()) / (size.width - 2 * Knob.toPx()) * most).roundToInt().coerceIn(0, most)
            if (next != held) { if (held != null) haptics.select(); held = next; current(next) }
        }
        awaitEachGesture {
            val down = awaitFirstDown()
            val drag = awaitHorizontalTouchSlopOrCancellation(down.id) { change, _ -> change.consume(); take(change.position.x) }
            if (drag != null) horizontalDrag(drag.id) { change -> change.consume(); take(change.position.x) }
            else currentEvent.changes.firstOrNull { it.id == down.id }?.let { up -> if (!up.pressed && !up.isConsumed) take(up.position.x) }
            held = null
        }
    }) {
        val thick = 4.dp.toPx()
        val radius = Knob.toPx()
        val x = radius + shown / most.toFloat() * (size.width - 2 * radius)
        drawRoundRect(track, Offset(0f, (size.height - thick) / 2), Size(size.width, thick), CornerRadius(thick / 2))
        drawRoundRect(accent, Offset(0f, (size.height - thick) / 2), Size(x, thick), CornerRadius(thick / 2))
        drawCircle(knob, radius, Offset(x, size.height / 2))
    }
}

// MARK: Account

/** Another person for the server in use, or another server: the sign-in's own pages inside the column. */
@Composable
internal fun AddAccountPage(shell: Shell, known: Boolean) {
    val session = shell.session
    // The account whose server is asked; it stays the same when the new one becomes active.
    val asked = remember { session.active?.takeIf { known } }
    // The step of an earlier sign-in says nothing here.
    var fresh by remember { mutableStateOf(false) }
    val step = session.signIn.step
    DisposableEffect(Unit) {
        session.send(SignInIntent.Reset)
        // Its address with the headers it needs: the page starts at its people.
        if (asked != null) session.send(SignInIntent.SubmitAddress(asked.key.substringBefore("|"), session.core.ownHeaders(asked.key)))
        // Left on the way: nothing goes on waiting for a code or a server.
        onDispose { if (session.signIn.step != SignInStep.SIGNED_IN) session.send(SignInIntent.Reset) }
    }
    LaunchedEffect(step) { if (step != SignInStep.SIGNED_IN) fresh = true else if (fresh) shell.back() }
    CompositionLocalProvider(LocalFormTitle provides translated(if (known) "Konto hinzufügen" else "Server hinzufügen")) { SignInPage(session, leave = shell::back, known = asked != null) }
}

private const val CODE_LEAST = 4
/** The keyboard comes once the page has slid in. */
private const val CODE_FOCUS_MS = 420L

/** Lets another device in by the code it shows: the lines over the middle of a large field (iOS `QuickConnectEntry`, centred). */
@Composable
internal fun ColumnQuickConnectPage(shell: Shell) {
    val model = keptModel { shell.session.deviceApproval() }
    val view = model.view
    val haptics = LocalSwiftlyHaptics.current
    var code by remember { mutableStateOf("") }
    val ready = code.length >= CODE_LEAST && view.step != DeviceApprovalStep.SENDING && view.step != DeviceApprovalStep.APPROVED
    val send = { if (ready) model.send(DeviceApprovalIntent.Submit(code)) }
    LaunchedEffect(view.step) { if (view.step == DeviceApprovalStep.APPROVED) { haptics.success(); delay(APPROVED_MS); shell.back() } }
    CompositionLocalProvider(LocalFormTitle provides view.title) {
        FormPage(shell::back) {
            BasicText(view.hint, Modifier.fillMaxWidth().padding(top = SwiftlyTokens.Spacing.sm.dp), swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet, textAlign = TextAlign.Center))
            CodeField(code, view.codeLabel, { next -> code = next.filter(Char::isDigit).take(CODE_LENGTH) }, send)
            (view.done ?: view.error)?.let {
                BasicText(it, Modifier.padding(top = SwiftlyTokens.Spacing.md.dp).semantics { liveRegion = LiveRegionMode.Polite },
                          swiftlyText(SwiftlyTokens.TypeScale.labelTile).copy(color = if (view.done != null) Theme.accent else Theme.error, textAlign = TextAlign.Center))
            }
            SwiftlyButton(view.buttonLabel, SwiftlyButtonStyle(SwiftlyButtonMode.Primary, loading = view.step == DeviceApprovalStep.SENDING, look = ButtonLook), send,
                          Modifier.padding(top = SwiftlyTokens.Spacing.xl.dp).fillMaxWidth(), enabled = ready)
        }
    }
}

@Composable
private fun CodeField(code: String, label: String, change: (String) -> Unit, submit: () -> Unit) {
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { delay(CODE_FOCUS_MS); focus.requestFocus() }
    val style = swiftlyText(SwiftlyTokens.TypeScale.titleLarge).copy(color = Theme.font, textAlign = TextAlign.Center, fontFeatureSettings = "tnum")
    BasicTextField(
        code, change, Modifier.padding(top = SwiftlyTokens.Spacing.xl.dp).fillMaxWidth().focusRequester(focus).semantics { contentDescription = label },
        textStyle = style, singleLine = true, cursorBrush = SolidColor(Theme.accent),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { submit() }),
        decorationBox = { inner ->
            Box(Modifier.fillMaxWidth().clip(smoothRoundedShape(SwiftlyTokens.Radius.field.dp)).background(Theme.area).padding(vertical = SwiftlyTokens.Spacing.lg.dp), Alignment.Center, propagateMinConstraints = true) {
                if (code.isEmpty()) BasicText("0".repeat(CODE_LENGTH), Modifier.clearAndSetSemantics { }, style.copy(color = Theme.fontVeryQuiet))
                inner()
            }
        },
    )
}

// MARK: Server

/** The server in use, how it answers, signing in again, and the headers of a gateway in front of it. */
@Composable
internal fun ColumnServerPage(shell: Shell) {
    val session = shell.session
    val active = session.active ?: return
    var checks by remember { mutableIntStateOf(0) }
    // null while the server is asked.
    var answer by remember { mutableStateOf<String?>(null) }
    // Asked as the page opens, for another account, and on the reload mark.
    LaunchedEffect(active.key, checks) {
        answer = null
        answer = when (val check = session.checkConnection()) {
            is ConnectionCheck.Ok -> "${check.ms} ms"
            is ConnectionCheck.Unauthorized -> translated("Nicht angemeldet")
            is ConnectionCheck.Unreachable, is ConnectionCheck.Error -> translated("Nicht erreichbar")
        }
    }
    // Counted again when the page behind the row closes: this one is built anew then.
    val headers = remember(active.key) { session.core.ownHeaders(active.key).size }
    val check = translated("Verbindung prüfen")
    SettingsFrame(shell, translated("Server")) {
        SwiftlySettingGroup(title = translated("Server")) {
            SwiftlyRow(SwiftlyRowMode.Action, active.serverName, Modifier.semantics { onClick(check, null) }, icon = slot(Glyph.Server), under = active.serverDescription.ifEmpty { active.service.brandName },
                       trailingIcon = slot(Glyph.Reload), action = { if (answer != null) checks++ })
            SwiftlyRow(SwiftlyRowMode.Value, translated("Verbindung"), icon = slot(Glyph.Plug), value = answer) { if (answer == null) SwiftlySpinner(diameter = SwiftlyPartsTheme.spinnerSmall) }
            Leads(Glyph.Keys, translated("Neu anmelden"), action = shell.signInAgain)
        }
        SwiftlySettingGroup(title = translated("Erweitert")) {
            Leads(Glyph.Keys, translated("Eigene Header"), if (headers == 0) translated("Keine") else headers.toString()) { shell.page(SettingsPage.OwnHeaders) }
        }
    }
}

private const val DOTS = "••••••••"

/** A header that is typed in, or with a [name] one that is changed. [save] gets no value where the stored one stays. */
internal class HeaderEdit(val name: String?, val remove: (() -> Unit)?, val save: (name: String, value: String?) -> Unit)

/** The names, every value as dots only. A tap replaces or removes one. */
@Composable
internal fun ColumnHeadersPage(shell: Shell) {
    val core = shell.session.core
    val key = shell.session.active?.key ?: return
    val profile = shell.navigation.profile ?: return
    var headers by remember(key) { mutableStateOf(core.ownHeaders(key)) }
    // The core keeps only what may go out.
    fun store(next: List<OwnHeader>) { core.setOwnHeaders(key, next); headers = core.ownHeaders(key) }
    fun ask(header: OwnHeader?) {
        val remove = header?.let { gone -> { store(core.ownHeaders(key).filter { it.name != gone.name }) } }
        profile.header = HeaderEdit(header?.name, remove) { name, typed ->
            val value = typed ?: header?.value
            if (value != null) {
                val all = core.ownHeaders(key)
                val old = header?.name ?: name
                // The same name twice never goes out: the new value takes the old one's place.
                val place = all.indexOfFirst { it.name.equals(old, ignoreCase = true) }
                val rest = all.filterNot { it.name.equals(name, ignoreCase = true) || it.name.equals(old, ignoreCase = true) }
                val at = if (place < 0) rest.size else minOf(place, rest.size)
                store(rest.take(at) + OwnHeader(name, value) + rest.drop(at))
            }
        }
    }
    SettingsFrame(shell, translated("Eigene Header"), flush = true) {
        if (headers.isNotEmpty()) SwiftlySettingGroup {
            for (header in headers) SwiftlyRow(SwiftlyRowMode.Value, header.name, Modifier.semantics { contentDescription = header.name }, icon = slot(Glyph.Keys), value = DOTS, action = { ask(header) })
        }
        SwiftlyButton(translated("Header hinzufügen"), SwiftlyButtonStyle(SwiftlyButtonMode.Secondary), { ask(null) },
                      Modifier.padding(horizontal = Theme.edgeSpacing).padding(top = Theme.groupTop).widthIn(max = ColumnSetting.button).fillMaxWidth(), glyph = slot(Glyph.Plus))
    }
}

/** Name and value of one header. A stored value is never shown again: it can only be replaced or removed. */
@Composable
internal fun HeaderWindow(edit: HeaderEdit, close: () -> Unit) {
    var name by remember(edit) { mutableStateOf(edit.name.orEmpty()) }
    var value by remember(edit) { mutableStateOf("") }
    var toValue by remember(edit) { mutableIntStateOf(if (edit.name == null) 0 else 1) }
    val locked = ownHeaderLocked(name)
    val nameLabel = translated("Header-Name")
    val valueLabel = translated("Header-Wert")
    val ready = name.isNotBlank() && !locked && (edit.name != null || value.isNotBlank())
    val save = { if (ready) { close(); edit.save(name.trim(), value.trim().ifEmpty { null }) } }
    Column(Modifier.width(Window.name).heightIn(min = ColumnSetting.headerWindow).padding(SwiftlyTokens.Spacing.xl.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.page.dp)) {
        BasicText(translated(if (edit.name == null) "Header hinzufügen" else "Eigene Header"), Modifier.semantics { heading() }, swiftlyText(SwiftlyTokens.TypeScale.headingState).copy(color = Theme.font),
                  maxLines = 1, overflow = TextOverflow.Ellipsis)
        Column(verticalArrangement = Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp)) {
            SwiftlyField(name, { name = it }, translated("Name"), Modifier.fillMaxWidth(), address = true, focusRequest = if (edit.name == null) 1 else 0, imeAction = ImeAction.Next,
                         entryModifier = Modifier.semantics { contentDescription = nameLabel }, onSubmit = { toValue++ })
            SwiftlyField(value, { value = it }, if (edit.name == null) translated("Wert") else DOTS, Modifier.fillMaxWidth(), secret = true, reveal = false, focusRequest = toValue, imeAction = ImeAction.Done,
                         entryModifier = Modifier.semantics { contentDescription = valueLabel }, onSubmit = save)
            // The app sets this one itself.
            if (locked) BasicText(translated("Den setzt Swiftly selbst."), style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.warning))
        }
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp)) {
            SwiftlyButton(translated("Abbrechen"), SwiftlyButtonStyle(SwiftlyButtonMode.Secondary), close, Modifier.weight(1f))
            SwiftlyButton(translated("Sichern"), SwiftlyButtonStyle(SwiftlyButtonMode.Primary, look = ButtonLook), save, Modifier.weight(1f), enabled = ready)
        }
        edit.remove?.let { remove ->
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                SwiftlyButton(translated("Header entfernen"), SwiftlyButtonStyle(SwiftlyButtonMode.Quiet, stretches = false), { close(); remove() })
            }
        }
    }
}

// MARK: Help

@Composable
internal fun FaultPage(shell: Shell) = SettingsFrame(shell, translated("Fehler melden"), flush = true) { SwiftlySettingGroup { ReportRows() } }

/** What the app can do, a line each. */
@Composable
internal fun NewsPage(shell: Shell) = SettingsFrame(shell, translated("Was ist neu")) {
    Column(Modifier.padding(horizontal = Theme.edgeSpacing).padding(top = Theme.firstGroupTrim)) {
        BasicText(BuildConfig.VERSION_NAME, Modifier.padding(bottom = SwiftlyTokens.Spacing.sm.dp).semantics { heading() }, swiftlyText(SwiftlyTokens.TypeScale.headingState).copy(color = Theme.font))
        for ((glyph, text) in listOf(Glyph.Waveform to "Deine Musik vom eigenen Server", Glyph.Mic to "Songtexte, die mitlaufen", Glyph.LoadCircle to "Smart Downloads", Glyph.SliderControl to "Equalizer und Überblenden"))
            Row(Modifier.heightIn(min = ColumnSetting.newsRow), Arrangement.spacedBy(SwiftlyTokens.Spacing.lg.dp), Alignment.CenterVertically) {
                Box(Modifier.width(ColumnSetting.newsGlyph), contentAlignment = Alignment.Center) { Symbol(glyph, ColumnGlyph, color = Theme.accent) }
                BasicText(translated(text), style = swiftlyText(SwiftlyTokens.TypeScale.labelLink).copy(color = Theme.font))
            }
    }
}
