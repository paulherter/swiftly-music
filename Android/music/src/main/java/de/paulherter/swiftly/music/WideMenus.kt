package de.paulherter.swiftly.music

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyMenuMetric
import de.paulherter.swiftly.design.parts.SwiftlyMenuRowSpec
import de.paulherter.swiftly.design.parts.SwiftlySheetLine
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.AddSubject
import de.paulherter.swiftly.music.core.ConnectIntent
import de.paulherter.swiftly.music.core.MusicSettingsIntent
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.music.core.Repeat
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

// What the tablet's menus offer (iOS `WideMenus`), each opened at the button given.

/** Artists of a line, the order, the library. */
private const val NARROW = 260f
private const val DEVICES = 320f
private const val SLEEP = "sleep"
private const val SOUND = "sound"

/** The entries of a song or a page; a line where a new group begins. */
fun WideMenuState.acts(menu: Menu, at: Rect) {
    if (menu.actions.isEmpty()) return
    open(at, menu.edge, if (menu.narrow) NARROW else SwiftlyMenuMetric.width) { _ ->
        WideMenuLevel(grouped(menu.actions.mapIndexed { index, act -> act.group to SwiftlyMenuRowSpec.Action("$index", act.title, act.symbol, act.destructive) })) { id ->
            menu.actions.getOrNull(id.toInt())?.let { leave(it.run) }
        }
    }
}

private fun grouped(rows: List<Pair<Int, SwiftlyMenuRowSpec>>): List<SwiftlyMenuRowSpec> = buildList {
    rows.forEachIndexed { at, (group, row) ->
        if (at > 0 && rows[at - 1].first != group) add(SwiftlyMenuRowSpec.Divider)
        add(row)
    }
}

/** One of several, the chosen one ticked. */
fun WideMenuState.choices(pick: Pick, at: Rect) = open(at, WideMenuEdge.Leading, NARROW) { _ ->
    WideMenuLevel(pick.entries.mapIndexed { index, entry -> SwiftlyMenuRowSpec.Check("$index", entry.label, selected = entry.selected) },
                  lit = pick.entries.indices.filter { pick.entries[it].selected }.map(Int::toString).toSet()) { id ->
        pick.entries.getOrNull(id.toInt())?.let { entry -> leave { if (!entry.selected) entry.run() } }
    }
}

/** "…" of the player. [lead]: what the bar has no room for. */
fun WideMenuState.player(shell: Shell, lead: MenuLead, at: Rect, edge: WideMenuEdge) = open(at, edge) { level ->
    when (level) {
        SLEEP -> sleep(shell.session, translated("Einschlaf-Timer"))
        SOUND -> sound(shell.session)
        else -> more(shell, lead)
    }
}

/** The queue's moon: the sleep timer alone. */
fun WideMenuState.sleepTimer(session: MusicSession, at: Rect) = open(at, WideMenuEdge.Leading) { _ -> sleep(session, null) }

@Composable
private fun WideMenuState.more(shell: Shell, lead: MenuLead): WideMenuLevel {
    val session = shell.session
    val now = session.shown
    val here = session.remote == null
    val lit = mutableSetOf<String>()
    val runs = mutableMapOf<String, () -> Unit>()
    val rows = mutableListOf<Pair<Int, SwiftlyMenuRowSpec>>()
    fun row(group: Int, id: String, title: String, symbol: String, on: Boolean = false, destructive: Boolean = false, run: () -> Unit) {
        if (on) lit += id
        runs[id] = run
        rows += group to SwiftlyMenuRowSpec.Action(id, title, symbol, destructive)
    }
    val leaveFor = shell.navigation::leavePlayer
    if (lead == MenuLead.PlusAndModes) row(0, "heart", translated("Lieblingssongs"), if (now.favourite) "checkmark" else "plus", now.favourite) { session.control(PlayerIntent.ToggleFavourite) }
    if (lead != MenuLead.None) {
        val queue = session.shownQueue
        row(0, "shuffle", translated("Zufall"), "shuffle", queue.shuffle) { session.control(PlayerIntent.SetShuffle(!queue.shuffle)) }
        row(0, "repeat", translated("Wiederholen"), if (queue.repeat == Repeat.ONE) "repeat.1" else "repeat", queue.repeat != Repeat.OFF) { session.control(PlayerIntent.CycleRepeat) }
    }
    now.trackId?.let { id -> row(1, "playlist", translated("Zu Playlist hinzufügen"), "plus") { session.edit.send(PlaylistEditIntent.OpenAdd(AddSubject.Songs(listOf(id)))) } }
    if (here) {
        row(1, "mix", translated("Mix zu diesem Song"), "shuffle") { session.send(PlayerIntent.SongMix) }
        downloadAct(now.download, { session.send(PlayerIntent.Download) }, { session.send(PlayerIntent.RemoveDownload) })?.let { row(1, "download", it.title, it.symbol, run = it.run) }
    }
    now.albumId?.let { id -> row(2, "album", translated("Zum Album"), "square.stack") { leaveFor(MusicRoute.Album(id)) } }
    for ((id, name) in now.known) row(2, "artist:$id", translated("Zu %s", name), "person") { leaveFor(MusicRoute.Artist(id)) }
    if (here) rows += 3 to SwiftlyMenuRowSpec.Value(SLEEP, translated("Einschlaf-Timer"), sleepLeft(session) ?: session.sleepMenu().options.firstOrNull { it.selected }?.label)
    rows += 3 to SwiftlyMenuRowSpec.Value(SOUND, translated("Equalizer"), session.settings.eqPreset.word)
    return WideMenuLevel(grouped(rows), lit = lit, symbols = mapOf(SLEEP to "moon", SOUND to "slider.horizontal.3")) { id ->
        when (id) {
            SLEEP, SOUND -> navigator.push(id)
            // They only change their colour: the menu stays.
            "heart", "shuffle", "repeat" -> runs[id]?.invoke()
            else -> leave { runs[id]?.invoke() }
        }
    }
}

@Composable
private fun WideMenuState.sleep(session: MusicSession, title: String?): WideMenuLevel {
    val options = session.sleepMenu().options
    val left = sleepLeft(session)
    return WideMenuLevel(options.mapIndexed { at, option -> SwiftlyMenuRowSpec.Check("$at", option.label, left.takeIf { option.selected }, option.selected) }, title,
                         options.indices.filter { options[it].selected }.map(Int::toString).toSet()) { id ->
        options.getOrNull(id.toInt())?.let { leave { session.send(PlayerIntent.SetSleepTimer(it.choice)) } }
    }
}

/** The presets of the equalizer; its bands are in the settings. The menu stays: presets are compared by ear. */
private fun sound(session: MusicSession): WideMenuLevel {
    val presets = session.eqPresets
    val chosen = session.settings.eqPreset
    return WideMenuLevel(presets.mapIndexed { at, preset -> SwiftlyMenuRowSpec.Check("$at", preset.word, selected = preset == chosen) }, translated("Equalizer"),
                         setOf("${presets.indexOf(chosen)}")) { id ->
        presets.getOrNull(id.toInt())?.takeIf { it != chosen }?.let { session.send(MusicSettingsIntent.SetEqPreset(it)) }
    }
}

/** Swiftly Connect: this device, the speakers, the other players. */
fun WideMenuState.devices(session: MusicSession, at: Rect) {
    session.connect.send(ConnectIntent.SheetOpen(true))
    open(at, width = DEVICES, closed = { session.connect.send(ConnectIntent.SheetOpen(false)) }) { _ ->
        val list = deviceRows(session, ::close)
        WideMenuLevel(
            listOf(SwiftlyMenuRowSpec.Section(session.devicesTitle)) + list.rows.map { SwiftlyMenuRowSpec.Device(it.id, it.title, it.kind ?: it.under.orEmpty(), it.busy, it.run != null, it.symbol) },
            lit = list.rows.filter { it.chosen }.map { it.id }.toSet(), foot = { DeviceFoot(session, list) },
        ) { id -> list.rows.firstOrNull { it.id == id }?.run?.invoke() }
    }
}

@Composable
private fun DeviceFoot(session: MusicSession, list: DeviceRows) = Column(Modifier.fillMaxWidth()) {
    val words = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = SwiftlyTokens.Colors.textOnGlass.color)
    if (list.searching || list.note != null) Row(Modifier.fillMaxWidth().padding(horizontal = SwiftlyMenuMetric.pad.dp).heightIn(min = SwiftlyMenuMetric.row.dp),
                                                 Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), Alignment.CenterVertically) {
        if (list.searching) SwiftlySpinner(color = Theme.fontQuiet)
        BasicText(list.note ?: translated("Sucht weitere Geräte …"), Modifier.weight(1f), words)
        list.retry?.let { BasicText(translated("Erneut versuchen"), Modifier.tap(action = it), swiftlyText(SwiftlyTokens.TypeScale.labelButton).copy(color = SwiftlyTokens.Colors.textOnGlass.color)) }
    }
    if (session.volumeThere != null) {
        SwiftlySheetLine()
        DeviceVolume(session)
    }
}
