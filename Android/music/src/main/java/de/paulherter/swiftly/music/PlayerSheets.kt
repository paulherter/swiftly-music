package de.paulherter.swiftly.music

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.LocalSwiftlySheetLook
import de.paulherter.swiftly.design.parts.SwiftlyGlyphSlot
import de.paulherter.swiftly.design.parts.SwiftlyRow
import de.paulherter.swiftly.design.parts.SwiftlyRowMode
import de.paulherter.swiftly.design.parts.SwiftlySheet
import de.paulherter.swiftly.design.parts.SwiftlySheetCancel
import de.paulherter.swiftly.design.parts.SwiftlySheetLine
import de.paulherter.swiftly.design.parts.SwiftlySheetTitle
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.AddSubject
import de.paulherter.swiftly.music.core.ConnectIntent
import de.paulherter.swiftly.music.core.ControlKind
import de.paulherter.swiftly.music.core.DeviceKind
import de.paulherter.swiftly.music.core.DeviceRole
import de.paulherter.swiftly.music.core.DeviceRow
import de.paulherter.swiftly.music.core.NowPart
import de.paulherter.swiftly.music.core.OutputState
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.music.core.SleepChoice
import de.paulherter.swiftly.music.core.SleepOption
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlin.math.ceil
import kotlinx.coroutines.delay

/** What the big player opens from below (iOS `PlayerMoreMenu`, `DeviceSheet`). */
enum class PlayerSheet { More, Sleep, Devices }

@Composable
fun PlayerSheets(shell: Shell) {
    val navigation = shell.navigation
    val close = { navigation.playerSheet = null }
    // The next step waits until the sheet is gone: two sheets never stand over each other.
    var next by remember { mutableStateOf<(() -> Unit)?>(null) }
    val choose = { action: () -> Unit -> next = action; close() }
    @Composable
    fun sheet(one: PlayerSheet, content: @Composable () -> Unit) =
        SwiftlySheet(navigation.playerSheet == one, { if (!it && navigation.playerSheet == one) close() }, onGone = { next.also { next = null }?.invoke() }) {
            content()
            SwiftlySheetLine()
            SwiftlySheetCancel(perform = close)
        }
    sheet(PlayerSheet.More) { MoreList(shell, choose) }
    sheet(PlayerSheet.Sleep) { SleepList(shell.session, close) }
    sheet(PlayerSheet.Devices) { DeviceList(shell.session, close) }
    val devices = navigation.playerSheet == PlayerSheet.Devices
    val told = remember { booleanArrayOf(false) }
    LaunchedEffect(devices) { if (told[0] != devices) { told[0] = devices; shell.session.connect.send(ConnectIntent.SheetOpen(devices)) } }
}

@Composable
private fun SheetRow(title: String, icon: SwiftlyGlyphSlot? = null, under: String? = null, value: String? = null, chosen: Boolean = false, entry: Boolean = false, busy: Boolean = false, action: (() -> Unit)?) =
    SwiftlyRow(if (entry) SwiftlyRowMode.ListEntry else SwiftlyRowMode.Action, title, icon = icon, under = under, value = value, selected = chosen, look = LocalSwiftlySheetLook.current.rowLook.let { if (chosen) it.copy(title = Theme.accent) else it }, action = action,
               custom = { if (busy) SwiftlySpinner(color = Theme.fontQuiet) })

@Composable
private fun MoreList(shell: Shell, choose: (() -> Unit) -> Unit) {
    val session = shell.session
    val now = session.shown
    val here = session.remote == null
    val leave = { route: MusicRoute -> choose { shell.navigation.leavePlayer(route) } }
    Row(Modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing).padding(top = SwiftlyTokens.Spacing.xs.dp, bottom = SwiftlyTokens.Spacing.md.dp),
        Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
        Cover(now.cover?.small, Modifier.size(SwiftlyTokens.Size.rowCover.dp), SwiftlyCorner.coverMini.dp, 20.dp)
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
            @Composable fun line(text: String, style: TextStyle) = BasicText(text, style = style, maxLines = 1, overflow = TextOverflow.Ellipsis)
            line(now.title, swiftlyText(SwiftlyTokens.TypeScale.headingCategory).copy(color = Theme.font))
            val small = swiftlyText(SwiftlyTokens.TypeScale.captionDefault)
            now.artist?.let { line(it, small.copy(color = Theme.fontQuiet)) }
            now.quality?.let { line(it, small.copy(color = Theme.fontVeryQuiet)) }
        }
    }
    now.trackId?.let { id -> SheetRow(translated("Zu Playlist hinzufügen"), slot(Glyph.Plus)) { choose { session.edit.send(PlaylistEditIntent.OpenAdd(AddSubject.Songs(listOf(id)))) } } }
    if (here) {
        SwiftlySheetLine()
        SheetRow(translated("Mix zu diesem Song"), slot(Glyph.Shuffle)) { choose { session.send(PlayerIntent.SongMix) } }
        downloadAct(now.download, { session.send(PlayerIntent.Download) }, { session.send(PlayerIntent.RemoveDownload) })?.let { act ->
            SwiftlySheetLine()
            SheetRow(act.title, LocalSwiftlySheetLook.current.icon(act.symbol, null)) { choose(act.run) }
        }
    }
    now.albumId?.let { id -> SwiftlySheetLine(); SheetRow(translated("Zum Album"), slot(Glyph.Pile)) { leave(MusicRoute.Album(id)) } }
    for ((id, name) in now.known) { SwiftlySheetLine(); SheetRow(translated("Zu %s", name), slot(Glyph.Person)) { leave(MusicRoute.Artist(id)) } }
    if (here) {
        SwiftlySheetLine()
        SheetRow(translated("Einschlaf-Timer"), slot(Glyph.Moon), value = sleepLeft(session) ?: session.sleepMenu().options.firstOrNull { it.selected }?.label) {
            choose { shell.navigation.playerSheet = PlayerSheet.Sleep }
        }
    }
    SwiftlySheetLine()
    SheetRow(translated("Equalizer"), slot(Glyph.SliderControl), value = session.settings.eqPreset.word) { leave(MusicRoute.Settings(SettingsPage.Equalizer)) }
}

internal val NowPart.known: List<Pair<String, String>>
    get() = artists.mapNotNull { artist -> artist.id?.let { it to artist.name } }.distinctBy { it.first }.ifEmpty {
        val id = artistId
        val name = artist
        if (id != null && !name.isNullOrEmpty()) listOf(id to name) else emptyList()
    }

/** "noch 12:30" while the timer runs; it ticks only where it is shown. */
@Composable
fun sleepLeft(session: MusicSession): String? {
    val end = session.sleep.endsAt ?: return null
    fun left() = ceil(end - session.player.monoNow()).coerceAtLeast(0.0)
    val seconds by produceState(left(), end) { while (true) { value = left(); delay(1000) } }
    return translated("noch %s", clock(seconds))
}

@Composable
private fun SleepList(session: MusicSession, close: () -> Unit) {
    SwiftlySheetTitle(translated("Einschlaf-Timer"))
    SleepEntries(session.sleepMenu().options, sleepLeft(session)) { session.send(PlayerIntent.SetSleepTimer(it)); close() }
}

@Composable
internal fun SleepEntries(options: List<SleepOption>, left: String?, choose: (SleepChoice) -> Unit) {
    // The sheet itself scrolls.
    Column {
        options.forEachIndexed { at, option ->
            if (at > 0) SwiftlySheetLine()
            SheetRow(option.label, value = left.takeIf { option.selected }, chosen = option.selected, entry = true) { choose(option.choice) }
        }
    }
}

// MARK: The device list

/** Swiftly Connect is on and the server lets devices find each other. Without it the list only has this device and Sonos. */
internal val MusicSession.connects: Boolean get() = settings.swiftlyConnect && connect.devices.control != ControlKind.NONE

/** What the list of devices is called. */
internal val MusicSession.devicesTitle: String get() = if (connects) "Swiftly Connect" else translated("Abspielen auf")

private val DeviceRow.symbol: String
    get() = if (role == DeviceRole.SONOS) "hifispeaker" else when (kind) {
        DeviceKind.PHONE -> "iphone"
        DeviceKind.TABLET -> "ipad"
        DeviceKind.TV -> "tv"
        DeviceKind.COMPUTER, DeviceKind.UNKNOWN -> if (role == DeviceRole.SWIFTLY_MUSIC) "laptopcomputer" else "desktopcomputer"
    }

private val OutputState.moves: Boolean get() = this is OutputState.Switching || this is OutputState.TakingBack

/** A line of the device list. Without [run] it only says something. */
class DeviceEntry(val id: String, val title: String, val symbol: String, val under: String? = null, val kind: String? = null, val chosen: Boolean = false, val busy: Boolean = false, val run: (() -> Unit)?)

/** Where the music can play, and what stops other devices from showing. */
class DeviceRows(val rows: List<DeviceEntry>, val searching: Boolean, val note: String?, val retry: (() -> Unit)?)

@Composable
fun deviceRows(session: MusicSession, close: () -> Unit): DeviceRows {
    val connect = session.connect
    val part = connect.devices
    val state = connect.output.state
    // Quiet at first, then a spinner, and after a moment the word that there are no others.
    var spins by remember { mutableStateOf(false) }
    var gaveUp by remember { mutableStateOf(false) }
    LaunchedEffect(session.online) { spins = false; gaveUp = false; delay(400); spins = true; delay(2100); gaveUp = true }
    // The switch is through: seen for a moment, then the list goes.
    val moved = remember { booleanArrayOf(false) }
    LaunchedEffect(state.moves) { if (moved[0] && !state.moves) { delay(450); close() }; moved[0] = state.moves }

    val others = part.devices.filter { it.role != DeviceRole.THIS_DEVICE }
    val sonos = others.filter { it.role == DeviceRole.SONOS }
    // Switched off, the server has no part in the list: nothing of it is missing.
    val on = session.connects
    val offline = on && !session.online
    val lost = on && !offline && part.unreachable
    val full = on && !offline && !lost && part.control == ControlKind.FULL
    val shared = on && !offline && !lost && part.control == ControlKind.SHARED_QUEUE
    val searching = full && others.isEmpty() && connect.answers == 0 && !gaveUp
    val rows = buildList {
        val back = state is OutputState.TakingBack
        val own = part.devices.firstOrNull { it.role == DeviceRole.THIS_DEVICE }
        val active = own?.active ?: (state is OutputState.ThisDevice)
        add(DeviceEntry("this", thisDeviceName(), if (own?.kind == DeviceKind.TABLET) "ipad" else "iphone", chosen = active && !back, busy = back) {
            // Nothing to take back while no other device is listed: the row only closes the list.
            if (active || others.isEmpty()) close() else connect.send(ConnectIntent.PlayHere)
        })
        if (!offline && !lost) for (device in if (full) sonos + (others - sonos.toSet()) else sonos) {
            val busy = (state as? OutputState.Switching)?.name == device.label
            val kind = when (device.role) { DeviceRole.SONOS -> "Sonos"; DeviceRole.SWIFTLY_MUSIC -> "Swiftly Music"; else -> null }
            val plays = if (busy || !device.playing || device.role == DeviceRole.SONOS) null else device.song?.let { translated("Spielt gerade · %s", it) } ?: translated("Spielt gerade")
            add(DeviceEntry(device.session, device.label, device.symbol, plays, kind, device.active && !busy, busy) {
                if (device.active) close() else connect.send(ConnectIntent.PlayOn(device.session))
            })
        }
        if (shared) {
            for (other in part.playingElsewhere) add(DeviceEntry("elsewhere:${other.client}:${other.song}", other.client.ifEmpty { translated("Ein anderes Gerät") }, "desktopcomputer",
                                                                 translated("Spielt gerade · %s", other.song), run = null))
            part.savedQueue?.let { offer ->
                add(DeviceEntry("saved", translated("Hier weiterhören"), "music.note.list", offer.song + " · " + translated("%d Lieder", offer.count.toLong())) { connect.send(ConnectIntent.TakeOverSavedQueue); close() })
            }
        }
    }
    val note = when {
        offline -> translated("Du bist offline.")
        lost -> translated("Der Server antwortet nicht.")
        sonos.isNotEmpty() || searching || shared -> null
        on && others.isEmpty() -> translated("Keine anderen Geräte gefunden.")
        else -> null
    }
    val retry = {
        if (lost) connect.send(ConnectIntent.RetryDevices) else { connect.send(ConnectIntent.SheetOpen(false)); connect.send(ConnectIntent.SheetOpen(true)) }
    }
    return DeviceRows(rows, searching && spins, note, retry.takeIf { offline || lost })
}

/** **Where the music plays** (iOS `DeviceSheet`): this device, the others the server knows, and what stops them from showing. */
@Composable
private fun DeviceList(session: MusicSession, close: () -> Unit) {
    SwiftlySheetTitle(session.devicesTitle)
    DeviceEntries(deviceRows(session, close)) { DeviceVolume(session) }
}

@Composable
internal fun DeviceEntries(list: DeviceRows, volume: @Composable () -> Unit) {
    val look = LocalSwiftlySheetLook.current
    // The sheet itself scrolls.
    Column {
        list.rows.forEachIndexed { at, row ->
            if (at > 0) SwiftlySheetLine()
            SheetRow(row.title, look.icon(row.symbol, null).takeIf { !row.chosen }, row.under, row.kind.takeIf { !row.busy }, row.chosen, row.chosen, row.busy, row.run)
        }
        volume()
        if (list.searching) { SwiftlySheetLine(); SheetRow(translated("Sucht weitere Geräte …"), busy = true, action = null) }
        if (list.note != null) Column(Modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing, vertical = SwiftlyTokens.Spacing.md.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp)) {
            BasicText(list.note, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet))
            list.retry?.let { BasicText(translated("Erneut versuchen"), Modifier.tap(action = it), swiftlyText(SwiftlyTokens.TypeScale.labelRow).copy(color = Theme.accent)) }
        }
    }
}

@Composable
fun DeviceVolume(session: MusicSession) {
    session.volumeThere?.let { VolumeBar(it, session::setVolumeThere) }
}

/** The other device's volume. */
@Composable
private fun VolumeBar(level: Double, set: (Double) -> Unit) = Row(Modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
    // The finger's value until the device has it.
    var held by remember { mutableStateOf<Float?>(null) }
    LaunchedEffect(level) { held = null }
    val value = held ?: level.toFloat().coerceIn(0f, 1f)
    val current by rememberUpdatedState(set)
    val accent = Theme.accent
    val track = Theme.area
    val knob = Theme.font
    Symbol(MusicGlyph.Volume, 13.dp, color = Theme.fontQuiet)
    Canvas(Modifier.weight(1f).height(SwiftlyTokens.Size.rowPick.dp).semantics {
        contentDescription = translated("Lautstärke")
        progressBarRangeInfo = ProgressBarRangeInfo(value, 0f..1f)
        setProgress { current(it.coerceIn(0f, 1f).toDouble()); true }
    }.pointerInput(Unit) {
        awaitEachGesture {
            val down = awaitFirstDown()
            down.consume()
            val take = { x: Float -> held = ((x - KNOB.toPx()) / (size.width - 2 * KNOB.toPx())).coerceIn(0f, 1f) }
            take(down.position.x)
            horizontalDrag(down.id) { change -> change.consume(); take(change.position.x) }
            held?.let { current(it.toDouble()) }
        }
    }) {
        val radius = KNOB.toPx()
        val line = 4.dp.toPx()
        val x = radius + value * (size.width - 2 * radius)
        val top = (size.height - line) / 2
        drawRoundRect(track, Offset(0f, top), Size(size.width, line), CornerRadius(line / 2))
        drawRoundRect(accent, Offset(0f, top), Size(x, line), CornerRadius(line / 2))
        drawCircle(knob, radius, Offset(x, size.height / 2))
    }
}

private val KNOB = 9.dp
