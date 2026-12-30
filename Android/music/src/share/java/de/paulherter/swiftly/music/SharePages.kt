package de.paulherter.swiftly.music

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.parts.SwiftlyCode
import de.paulherter.swiftly.design.parts.SwiftlyLoginLook
import de.paulherter.swiftly.design.parts.SwiftlyLoginText
import de.paulherter.swiftly.design.parts.SwiftlyLoginTextRole
import de.paulherter.swiftly.design.parts.SwiftlyLoginTitle
import de.paulherter.swiftly.design.parts.SwiftlyRow
import de.paulherter.swiftly.design.parts.SwiftlyRowMode
import de.paulherter.swiftly.design.parts.SwiftlySettingGroup
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.music.core.ReceiveStep
import de.paulherter.swiftly.music.core.ShareAgain
import de.paulherter.swiftly.music.core.ShareDevice
import de.paulherter.swiftly.music.core.ShareStep
import de.paulherter.swiftly.music.core.SharedDevice
import de.paulherter.swiftly.music.core.SharedDevices
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay

private val CodeLook: SwiftlyLoginLook
    @Composable get() = SwiftlyLoginLook(accent = Theme.accent)

/** The keyboard comes once the page has slid in. */
private const val KEYS_MS = 420L
private const val TICK_MS = 500L
private val QrSize = 200.dp

/** "Verbundene Geräte" (iOS `ConnectedDevicesView`): the list, the question before one goes, the way to connect another. */
@Composable
internal fun DevicesPage(shell: Shell, run: GiveRun) {
    val session = shell.session
    val menu = LocalMenu.current
    val column = inColumn
    LaunchedEffect(Unit) { run.load() }
    fun ask(device: SharedDevice) {
        val note = translated("Das Gerät verliert dann seine Looks und Icons. Das kann bis zu 30 Tage dauern. Du kannst es jederzeit neu verbinden.")
        val remove = { run.remove(device) { session.note = Note(it) } }
        if (column) shell.navigation.profile?.confirm = Question(device.name, note, translated("Entfernen"), run = remove)
        else menu(Menu(device.name, listOf(Act("trash", translated("Entfernen"), true, run = remove)), note))
    }
    SettingsFrame(shell, translated("Verbundene Geräte"), flush = true) {
        when (val found = run.devices) {
            SharedDevices.Loading -> Box(Modifier.fillMaxWidth().padding(top = SwiftlyTokens.Spacing.cardGap.dp), Alignment.Center) { SwiftlySpinner() }
            is SharedDevices.Failed -> InlineStatus(SwiftlyStatusMode.Error, found.why.shown(), symbol = Glyph.CircleAlert, action = translated("Erneut versuchen"), perform = run::load)
            is SharedDevices.Found -> {
                if (found.devices.isEmpty()) InlineStatus(SwiftlyStatusMode.Empty, translated("Noch kein Gerät verbunden"), translated("Hol dir deine Looks und Icons auch auf deinen anderen Geräten."), Glyph.Laptop)
                else SwiftlySettingGroup {
                    for (device in found.devices) {
                        val leaving = found.leaving == device.id
                        DeviceRow(device, if (leaving) translated("Moment…") else null, if (leaving) null else Glyph.More, enabled = found.leaving == null) { ask(device) }
                    }
                }
                SwiftlySettingGroup { Leads(Glyph.Plus, translated("Gerät verbinden")) { shell.page(SettingsPage.ConnectDevice) } }
            }
        }
    }
}

@Composable
private fun DeviceRow(device: SharedDevice, value: String? = null, trailing: Glyph?, modifier: Modifier = Modifier, enabled: Boolean = true, action: () -> Unit) =
    SwiftlyRow(SwiftlyRowMode.Action, device.name, modifier, icon = slot(device.device.glyph), under = translated("Verbunden am %@", day(device.since)), value = value,
               trailingIcon = trailing?.let { slot(it) }, look = RowLook, enabled = enabled, action = action)

/** A page about a code: its lines in the middle, over the profile's glow on the tablet. */
@Composable
private fun CodePage(shell: Shell, title: String, content: @Composable ColumnScope.() -> Unit) {
    val lines: @Composable () -> Unit = {
        Column(Modifier.fillMaxWidth().padding(top = SwiftlyTokens.Spacing.cardGap.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.blockGap.dp), Alignment.CenterHorizontally, content)
    }
    if (inColumn) CompositionLocalProvider(LocalFormTitle provides title) { FormPage(shell::back) { lines() } }
    else SettingsFrame(shell, title) { Box(Modifier.padding(horizontal = Theme.edgeSpacing)) { lines() } }
}

@Composable
private fun Answer(label: String, mode: SwiftlyButtonMode = SwiftlyButtonMode.Primary, busy: Boolean = false, enabled: Boolean = true, action: () -> Unit) =
    SwiftlyButton(label, SwiftlyButtonStyle(mode, loading = busy, look = ButtonLook), action, Modifier.fillMaxWidth(), enabled = enabled)

/** "Gerät verbinden" (iOS `ConnectDeviceView`): the code of the other device, the question, done. */
@Composable
internal fun ConnectDevicePage(shell: Shell, share: Share) {
    val run = share.give
    val haptics = LocalSwiftlyHaptics.current
    var code by remember { mutableStateOf("") }
    /** The id of the device that leaves for the new one. Nobody is chosen beforehand. */
    var leaves by remember { mutableStateOf<String?>(null) }
    val step = run.step
    DisposableEffect(run) { onDispose(run::close) }
    share.LinkTaker { link -> if (run.step !is ShareStep.Connecting) { code = typedCode(link); run.look(code) } }
    LaunchedEffect(step) {
        leaves = null
        // The code is worth nothing any more: the field is empty for the next one, the message stays until it is typed.
        if ((step as? ShareStep.Failed)?.again == ShareAgain.NEW_CODE) code = ""
        if (step is ShareStep.Done) haptics.success()
    }
    CodePage(shell, translated("Gerät verbinden")) {
        when (step) {
            is ShareStep.Confirm -> {
                Asked(step.device, if (step.replaces.isEmpty()) step.name else translated("%@. Zwei solche Geräte sind schon verbunden. Welches soll es ersetzen?", step.name))
                if (step.replaces.isNotEmpty()) SwiftlySettingGroup(margin = 0.dp) {
                    for (device in step.replaces) {
                        val chosen = leaves == device.id
                        DeviceRow(device, trailing = Glyph.Checkmark.takeIf { chosen }, modifier = Modifier.semantics { selected = chosen }) { haptics.select(); leaves = device.id }
                    }
                }
                Column(verticalArrangement = Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) {
                    Answer(translated("Verbinden"), enabled = step.replaces.isEmpty() || leaves != null) { run.confirm(leaves) }
                    Answer(translated("Abbrechen"), SwiftlyButtonMode.Secondary) { code = ""; run.close() }
                }
            }
            is ShareStep.Connecting -> { Asked(step.device, step.name); Answer(translated("Verbinden"), busy = true) {} }
            is ShareStep.Done -> {
                InlineStatus(SwiftlyStatusMode.Empty, translated("Verbunden"), translated("%@ hat jetzt deine Looks und Icons.", step.name), step.device.glyph)
                Answer(translated("Fertig"), action = shell::back)
            }
            ShareStep.Idle, ShareStep.Looking, is ShareStep.Failed -> {
                val failed = step as? ShareStep.Failed
                SwiftlyLoginTitle(null, line = translated("Tipp den Code ein, den dein anderes Gerät zeigt."), look = CodeLook)
                CodeEntry(code, busy = step is ShareStep.Looking) { typed ->
                    code = typed
                    if (run.step is ShareStep.Failed) run.close()
                    if (typed.length == SHARE_CODE) run.look(typed)
                }
                SwiftlyLoginText(failed?.why?.shown(), SwiftlyLoginTextRole.Error, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, CodeLook)
                if (failed?.again == ShareAgain.SAME_CODE && code.length == SHARE_CODE) Answer(translated("Erneut versuchen")) { run.look(code) }
            }
        }
    }
}

@Composable
private fun Asked(device: ShareDevice, text: String) = InlineStatus(SwiftlyStatusMode.Empty, translated("Dieses Gerät verbinden?"), text, device.glyph)

/** Eight cells under an unseen field. Which characters a code can have is the core's to judge. */
@Composable
private fun CodeEntry(code: String, busy: Boolean, change: (String) -> Unit) {
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val name = translated("Code")
    LaunchedEffect(Unit) { delay(KEYS_MS); focus.requestFocus(); keyboard?.show() }
    Box {
        SwiftlyCode(code.toList(), slots = SHARE_CODE, split = SHARE_CODE / 2, active = if (busy) null else code.length.coerceAtMost(SHARE_CODE - 1), dimmed = busy, look = CodeLook)
        BasicTextField(code, { new -> typedCode(new).let { if (it != code) change(it) } }, readOnly = busy, singleLine = true,
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.Characters, autoCorrectEnabled = false, keyboardType = KeyboardType.Ascii),
            cursorBrush = SolidColor(Color.Transparent), modifier = Modifier.matchParentSize().alpha(0.011f).focusRequester(focus).semantics { contentDescription = name })
    }
}

/** "Ich bin schon Unterstützer", or "Swiftly unterstützen" where nothing is sold ([Way]; desktop `connect_body`): the QR code, the short code, the time left. Connected, the thanks come and the page goes. */
@Composable
internal fun ReceivePage(shell: Shell, run: ReceiveRun) {
    val step = run.step
    LaunchedEffect(run) { run.open() }
    LaunchedEffect(step) { if (step is ReceiveStep.Done) shell.back() }
    DisposableEffect(run) { onDispose(run::close) }
    CodePage(shell, translated(Way.TITLE)) {
        when (step) {
            ReceiveStep.Idle, ReceiveStep.Opening, ReceiveStep.Done -> SwiftlyLoginText(translated("Code wird geholt"), SwiftlyLoginTextRole.Hint, look = CodeLook)
            is ReceiveStep.Showing -> {
                SwiftlyLoginTitle(null, line = translated(Way.LINE), look = CodeLook)
                QrCode(step.link, QrSize)
                SwiftlyCode(step.code.filter { it != '-' }.toList(), slots = SHARE_CODE, split = SHARE_CODE / 2, look = CodeLook)
                SwiftlyLoginText(waitLine(secondsLeft(run)), SwiftlyLoginTextRole.Hint, look = CodeLook)
            }
            is ReceiveStep.Failed -> {
                SwiftlyLoginText(step.why.shown(), SwiftlyLoginTextRole.Error, look = CodeLook)
                Answer(translated("Neuen Code holen"), action = run::open)
            }
        }
    }
}

/** The time left for the code, read from the core while the line is on screen. */
@Composable
private fun secondsLeft(run: ReceiveRun): Int {
    var left by remember { mutableIntStateOf(run.left()) }
    LaunchedEffect(run) { while (true) { left = run.left(); delay(TICK_MS) } }
    return left
}
