package de.paulherter.swiftly.music.tv

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.parts.SwiftlyCode
import de.paulherter.swiftly.design.parts.SwiftlyDevice
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.SwiftlyTvPress
import de.paulherter.swiftly.music.GiveRun
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.Note
import de.paulherter.swiftly.music.QrCode
import de.paulherter.swiftly.music.ReceiveRun
import de.paulherter.swiftly.music.SHARE_CODE
import de.paulherter.swiftly.music.SettingsPage
import de.paulherter.swiftly.music.Way
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.core.ReceiveStep
import de.paulherter.swiftly.music.core.ShareAgain
import de.paulherter.swiftly.music.core.ShareStep
import de.paulherter.swiftly.music.core.SharedDevice
import de.paulherter.swiftly.music.core.SharedDevices
import de.paulherter.swiftly.music.day
import de.paulherter.swiftly.music.glyph
import de.paulherter.swiftly.music.shown
import de.paulherter.swiftly.music.typedCode
import de.paulherter.swiftly.music.waitLine
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// **"Verbundene Geräte" on the TV** (`TVConnectedDevicesView`): the list, and "Gerät verbinden" with the code of the other device typed, since a TV has
// no camera. "Ich bin schon Unterstützer" is the other way round: this TV shows the code. Rules, states and problem texts are the core's.

/** Eight cells of a code stand in one line. */
private val PageWidth = 1200.dp
private val StatusGlyph = 96.dp
private val CodeSize = 280.dp
private val WordHeight = 60.dp
private val WordPad = 24.dp
private const val WORD_SIZE = 28f
private const val WORD_WHITE = 0.9f
private const val TICK_MS = 500L

private enum class SharePlace { Connect, Retry, Code, Yes, No, Done, Fresh, Back }
private data class DevicePlace(val id: String)

internal fun tvShareCover(page: SettingsPage): TvSettingsCover? = when (page) {
    SettingsPage.Devices, SettingsPage.ConnectDevice -> TvSettingsCover.Devices
    SettingsPage.Receive -> TvSettingsCover.Receive
    else -> null
}

/** The row that stands in the profile: connecting others for whoever bought here, getting the support where nothing is sold. */
internal fun tvShareSpot(session: MusicSession): TvSettingsLeft? = when {
    session.support.bought -> TvSettingsLeft.Devices
    !session.support.channel.available && !session.support.byCode && !session.support.isSupporter -> TvSettingsLeft.Receive
    else -> null
}

@Composable
internal fun TvShareRows(session: MusicSession, places: TvPlaces, open: (TvSettingsCover) -> Unit) = when (val spot = tvShareSpot(session)) {
    TvSettingsLeft.Devices -> TvSetGroup { TvSetRow(places, spot, translated("Verbundene Geräte"), glyph = Glyph.Laptop, end = Glyph.AngleRight, first = true) { open(TvSettingsCover.Devices) } }
    TvSettingsLeft.Receive -> TvSetGroup {
        TvSetRow(places, spot, translated("Ich bin schon Unterstützer"), glyph = Glyph.Heart, end = Glyph.AngleRight, first = true,
                 under = session.share.receive.ended) { open(TvSettingsCover.Receive) }
    }
    else -> Unit
}

/** Beside "Wiederherstellen" of the support page, drawn like it: the word alone, a white capsule in focus. */
@Composable
internal fun TvShareExtra(press: SwiftlyTvPress, open: () -> Unit) = press(Modifier, open) { focused ->
    Box(Modifier.height(WordHeight).then(if (focused) Modifier.background(Color.White.copy(alpha = WORD_WHITE), CircleShape) else Modifier).padding(horizontal = WordPad), contentAlignment = Alignment.Center) {
        BasicText(translated("Ich bin schon Unterstützer"), style = tvText(WORD_SIZE, TypeWeight.Semibold).copy(color = tvInk(focused)), maxLines = 1, softWrap = false)
    }
}

@Composable
private fun SharePage(title: String, content: @Composable ColumnScope.() -> Unit) = Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
    Column(Modifier.verticalScroll(rememberScrollState()).padding(vertical = TvSpec.barTop).width(PageWidth), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.lg.dp)) {
        BasicText(title, Modifier.padding(bottom = SwiftlyTokens.TV.Spacing.sm.dp).asHeading(), TvType.pageTitle)
        content()
    }
}

/** A sign, a line, what it means: between the title and the buttons. */
@Composable
private fun Said(glyph: Glyph, title: String, text: String? = null) = Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
    Symbol(glyph, StatusGlyph, color = Theme.fontQuiet)
    BasicText(title, Modifier.padding(top = SwiftlyTokens.TV.Spacing.lg.dp), TvType.statusTitle.copy(textAlign = TextAlign.Center))
    if (text != null) BasicText(text, Modifier.padding(top = SwiftlyTokens.TV.Spacing.sm.dp).widthIn(max = TvFormSpec.message), TvType.meta.copy(color = Theme.fontQuiet, textAlign = TextAlign.Center))
}

@Composable
private fun Waits() = Box(Modifier.fillMaxWidth().height(CodeSize), contentAlignment = Alignment.Center) { SwiftlySpinner(diameter = StatusGlyph.value / 2) }

@Composable
private fun Buttons(content: @Composable () -> Unit) = Row(Modifier.fillMaxWidth().padding(top = SwiftlyTokens.TV.Spacing.sm.dp), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.md.dp, Alignment.CenterHorizontally)) { content() }

@Composable
internal fun TvDevicesPage(session: MusicSession, close: () -> Unit) {
    val run = session.share.give
    val front = LocalTvFront.current
    var connecting by remember { mutableStateOf(run.step !is ShareStep.Idle) }
    var asked by remember { mutableStateOf<SharedDevice?>(null) }
    val leave = { run.close(); connecting = false }
    LaunchedEffect(run) { run.load() }
    DisposableEffect(run) { onDispose(run::close) }
    BackHandler(front && asked == null) { if (connecting) leave() else close() }
    TvFront(front && asked == null) {
        if (connecting) SharePage(translated("Gerät verbinden")) { Connect(run, leave) }
        else SharePage(translated("Verbundene Geräte")) { Devices(run, { asked = it }) { connecting = true } }
    }
    TvSettingsLayer(asked, front, { asked = null }) { device ->
        TvQuestionCard(device.name, translated("Das Gerät verliert dann seine Looks und Icons. Das kann bis zu 30 Tage dauern. Du kannst es jederzeit neu verbinden."), translated("Entfernen"), { asked = null }) {
            asked = null
            run.remove(device) { session.note = Note(it) }
        }
    }
}

@Composable
private fun Devices(run: GiveRun, ask: (SharedDevice) -> Unit, connect: () -> Unit) {
    val places = remember { TvPlaces() }
    when (val found = run.devices) {
        SharedDevices.Loading -> Waits()
        is SharedDevices.Failed -> {
            TvHolds(places, SharePlace.Retry)
            Said(Glyph.CircleAlert, found.why.shown())
            Buttons { TvPlainButton(places, SharePlace.Retry, translated("Erneut versuchen"), action = run::load) }
        }
        is SharedDevices.Found -> {
            TvHolds(places, SharePlace.Connect)
            // The row leaves with its focus; that goes on to its neighbour.
            val now = found.devices.map { DevicePlace(it.id) } + SharePlace.Connect
            var before by remember { mutableStateOf(now) }
            LaunchedEffect(now) { val next = tvTookItsPlace(before, now, places.last); before = now; if (next != null) places.take(next) }
            if (found.devices.isEmpty()) Said(Glyph.Laptop, translated("Noch kein Gerät verbunden"), translated("Hol dir deine Looks und Icons auch auf deinen anderen Geräten."))
            else TvSetGroup {
                found.devices.forEachIndexed { at, device ->
                    val goes = found.leaving == device.id
                    // One at a time; the row that goes says so and keeps the focus until it is gone.
                    Device(places, device, at == 0, value = if (goes) translated("Moment…") else null, end = if (goes) null else Glyph.More) { if (found.leaving == null) ask(device) }
                }
            }
            TvSetGroup { TvSetRow(places, SharePlace.Connect, translated("Gerät verbinden"), glyph = Glyph.Plus, end = Glyph.AngleRight, first = true, action = connect) }
        }
    }
}

@Composable
private fun Device(places: TvPlaces, device: SharedDevice, first: Boolean, value: String? = null, end: Glyph? = null, selected: Boolean? = null, action: () -> Unit) =
    TvSetRow(places, DevicePlace(device.id), device.name, glyph = device.device.glyph, under = translated("Verbunden am %@", day(device.since)), value = value, end = end, selected = selected, first = first, action = action)

@Composable
private fun Connect(run: GiveRun, leave: () -> Unit) = when (val step = run.step) {
    is ShareStep.Confirm -> {
        val places = remember(step) { TvPlaces() }
        val scope = rememberCoroutineScope()
        // The id of the device that leaves for the new one. Nobody is chosen beforehand.
        var leaves by remember(step) { mutableStateOf<String?>(null) }
        val chooses = step.replaces.firstOrNull()?.let { DevicePlace(it.id) }
        TvHolds(places, chooses ?: SharePlace.Yes)
        Said(step.device.glyph, translated("Dieses Gerät verbinden?"), if (chooses == null) step.name else translated("%@. Zwei solche Geräte sind schon verbunden. Welches soll es ersetzen?", step.name))
        if (chooses != null) TvSetGroup {
            step.replaces.forEachIndexed { at, device ->
                Device(places, device, at == 0, end = Glyph.Checkmark.takeIf { leaves == device.id }, selected = leaves == device.id) { leaves = device.id; scope.launch { places.take(SharePlace.Yes) } }
            }
        }
        val missing = chooses != null && leaves == null
        Buttons {
            TvFormButton(places, SharePlace.Yes, translated("Verbinden"), dim = missing, width = null) { if (missing) scope.launch { places.take(chooses!!) } else run.confirm(leaves) }
            TvFormButton(places, SharePlace.No, translated("Abbrechen"), width = null, action = leave)
        }
    }
    is ShareStep.Connecting -> { Said(step.device.glyph, translated("Dieses Gerät verbinden?"), step.name); Waits() }
    is ShareStep.Done -> {
        val places = remember { TvPlaces() }
        TvHolds(places, SharePlace.Done)
        Said(step.device.glyph, translated("Verbunden"), translated("%@ hat jetzt deine Looks und Icons.", step.name))
        Buttons { TvFormButton(places, SharePlace.Done, translated("Fertig"), width = null, action = leave) }
    }
    ShareStep.Idle, ShareStep.Looking, is ShareStep.Failed -> Entry(run, step)
}

/** The code of the other device, typed. With its last sign it is looked at. */
@Composable
private fun Entry(run: GiveRun, step: ShareStep) {
    val places = remember { TvPlaces() }
    var code by remember { mutableStateOf("") }
    val failed = step as? ShareStep.Failed
    val busy = step is ShareStep.Looking
    TvHolds(places, SharePlace.Code)
    LaunchedEffect(failed) {
        if (failed == null) return@LaunchedEffect
        // A code that cannot be used any more makes room for the next one.
        if (failed.again == ShareAgain.NEW_CODE) code = ""
        places.take(SharePlace.Code)
    }
    BasicText(translated("Tipp den Code ein, den dein anderes Gerät zeigt."), style = tvText(30f).copy(color = Theme.fontQuiet))
    SwiftlyCode(code.toList(), slots = SHARE_CODE, split = SHARE_CODE / 2, dimmed = busy, device = SwiftlyDevice.Tv)
    TvFormField(places, SharePlace.Code, code, { new ->
        val typed = typedCode(new)
        if (typed != code && !busy) {
            code = typed
            if (run.step is ShareStep.Failed) run.close()
            if (typed.length == SHARE_CODE) run.look(typed)
        }
    }, translated("Code"), Modifier.width(TvFormSpec.column), type = KeyboardType.Ascii, busy = busy)
    TvFormError(failed?.why?.shown())
    if (failed?.again == ShareAgain.SAME_CODE && code.length == SHARE_CODE) TvPlainButton(places, SharePlace.Retry, translated("Erneut versuchen")) { run.look(code) }
}

/** "Ich bin schon Unterstützer", or "Swiftly unterstützen" where nothing is sold ([Way]): the code to scan and to type, and the time left for it. [received]: the support is here. */
@Composable
internal fun TvReceivePage(session: MusicSession, received: () -> Unit, close: () -> Unit) {
    val run = session.share.receive
    val places = remember { TvPlaces() }
    BackHandler(LocalTvFront.current, close)
    LaunchedEffect(run) { run.open() }
    LaunchedEffect(run.step) { if (run.step is ReceiveStep.Done) received() }
    DisposableEffect(run) { onDispose(run::close) }
    TvHolds(places, SharePlace.Back)
    Column(Modifier.fillMaxSize(), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.lg.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        when (val step = run.step) {
            ReceiveStep.Idle, ReceiveStep.Opening, ReceiveStep.Done -> TvFormTitle(translated(Way.TITLE), translated("Code wird geholt"))
            is ReceiveStep.Showing -> {
                TvFormTitle(translated(Way.TITLE), translated(Way.TV_LINE))
                QrCode(step.link, CodeSize, TvSettingsSpec.codeInset, TvSettingsSpec.codeCorner)
                Box(Modifier.width(PageWidth), contentAlignment = Alignment.Center) { SwiftlyCode(step.code.filter { it != '-' }.toList(), slots = SHARE_CODE, split = SHARE_CODE / 2, device = SwiftlyDevice.Tv) }
                BasicText(waitLine(secondsLeft(run)), style = TvType.meta.copy(color = Theme.fontQuiet))
            }
            is ReceiveStep.Failed -> {
                TvFormTitle(translated(Way.TITLE))
                TvFormError(step.why.shown())
                // The button goes with the message, the focus stays on the page.
                val scope = rememberCoroutineScope()
                TvPlainButton(places, SharePlace.Fresh, translated("Neuen Code holen")) { scope.launch { places.take(SharePlace.Back) }; run.open() }
            }
        }
        TvPlainButton(places, SharePlace.Back, translated("Abbrechen"), action = close)
    }
}

/** The time left for the code, read from the core while the line is on screen. */
@Composable
private fun secondsLeft(run: ReceiveRun): Int {
    var left by remember { mutableIntStateOf(run.left()) }
    LaunchedEffect(run) { while (true) { left = run.left(); delay(TICK_MS) } }
    return left
}
