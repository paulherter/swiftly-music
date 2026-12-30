package de.paulherter.swiftly.music.tv

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.music.Cover
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.Navigation
import de.paulherter.swiftly.music.PlayerSheet
import de.paulherter.swiftly.music.core.AddSubject
import de.paulherter.swiftly.music.core.ConnectIntent
import de.paulherter.swiftly.music.core.EqPreset
import de.paulherter.swiftly.music.core.MusicSettingsIntent
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.music.deviceRows
import de.paulherter.swiftly.music.devicesTitle
import de.paulherter.swiftly.music.glyph
import de.paulherter.swiftly.music.known
import de.paulherter.swiftly.music.remote
import de.paulherter.swiftly.music.shown
import de.paulherter.swiftly.music.sleepLeft
import de.paulherter.swiftly.music.small
import de.paulherter.swiftly.music.word
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

private enum class PlayerLevel { More, Devices, Sleep, Sound }

/**
 * **The two menus of the player**: over the song at the left what can be done with it, with a level each for the timer and the sound, and over the
 * glass group the devices. Back leads to the first list, there it closes.
 */
internal fun TvOver.player(session: MusicSession, navigation: Navigation, first: PlayerSheet = PlayerSheet.More) {
    val root = if (first == PlayerSheet.Devices) PlayerLevel.Devices else PlayerLevel.More
    val level = mutableStateOf(if (first == PlayerSheet.Sleep) PlayerLevel.Sleep else root)
    show(TvPanel(if (root == PlayerLevel.Devices) TvPlace.Group else TvPlace.Song, TvSpec.menuWidth, back = { (level.value != root).also { if (it) level.value = root } }) { places ->
        val front = LocalTvFront.current
        key(level.value) {
            TvFront(front) {
                when (level.value) {
                    // Its places outlive the other levels: back lands on the row that led there.
                    PlayerLevel.More -> TvMenuList(places, null, moreRows(session, navigation) { level.value = it }) { row -> if (!row.stays) close(); row.run() }
                    PlayerLevel.Devices -> Devices(session, { close(); takeOver(session) }, this::close)
                    PlayerLevel.Sleep -> TvMenuList(remember { TvPlaces() }, null, sleepRows(session)) { row -> close(); row.run() }
                    PlayerLevel.Sound -> TvMenuList(remember { TvPlaces() }, null, soundRows(session)) { row -> close(); row.run() }
                }
            }
        }
    })
}

/** **What plays on another device**: its song, and the way to carry on here. */
private fun TvOver.takeOver(session: MusicSession) = show(TvPanel(TvPlace.Middle, TvSpec.panelWidth) { places ->
    val now = session.remote
    // Stays while the panel leaves and the device is already gone.
    val kept = remember { arrayOf(now) }
    if (now != null) kept[0] = now
    LaunchedEffect(now == null) { if (now == null) close() }
    TvHolds(places, Answer.Cancel)
    Column(Modifier.fillMaxWidth().padding(TvSpec.panelInset), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.xl.dp)) {
        Row(Modifier.semantics(mergeDescendants = true) { }, Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.lg.dp), Alignment.CenterVertically) {
            Cover(kept[0]?.song?.cover?.small, Modifier.size(TvSpec.panelCover), TvSpec.panelCoverCorner, TvSpec.panelCover * 0.3f)
            Column(Modifier.weight(1f), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.xs.dp / 2)) {
                BasicText(kept[0]?.song?.title.orEmpty(), style = TvType.panelTitle, maxLines = 1, overflow = TextOverflow.Ellipsis)
                kept[0]?.song?.artist?.let { BasicText(it, style = TvType.rowNumber.copy(color = Theme.fontQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis) }
                kept[0]?.let { BasicText(translated("Läuft auf „%s“", it.device), style = TvType.meta.copy(color = Theme.accent), maxLines = 1, overflow = TextOverflow.Ellipsis) }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp)) {
            TvButton(places, Answer.Here, translated("Hier weiterhören"), Modifier.weight(1f)) { session.connect.send(ConnectIntent.PlayHere); close() }
            TvButton(places, Answer.Cancel, translated("Abbrechen"), Modifier.width(TvSpec.panelSafeButton)) { close() }
        }
    }
})

private enum class Answer { Here, Cancel }

@Composable
private fun moreRows(session: MusicSession, navigation: Navigation, go: (PlayerLevel) -> Unit): List<TvMenuRow> {
    val now = session.shown
    // Another device plays: what only this one can do is not there.
    val here = session.remote == null
    val timer = if (here) sleepLeft(session) ?: session.sleepMenu().options.firstOrNull { it.selected }?.label else null
    val leave = { route: MusicRoute -> navigation.playerOpen = false; navigation.open(route) }
    val track = now.trackId
    val album = now.albumId
    return buildList {
        if (track != null) add(TvMenuRow(translated("Zu Playlist hinzufügen"), Glyph.Plus) { session.edit.send(PlaylistEditIntent.OpenAdd(AddSubject.Songs(listOf(track)))) })
        if (here) add(TvMenuRow(translated("Mix zu diesem Song"), Glyph.Shuffle) { session.send(PlayerIntent.SongMix) })
        if (album != null) add(TvMenuRow(translated("Zum Album"), Glyph.Pile) { leave(MusicRoute.Album(album)) })
        for ((id, name) in now.known) add(TvMenuRow(translated("Zu %s", name), Glyph.Person) { leave(MusicRoute.Artist(id)) })
        if (here) add(TvMenuRow(translated("Einschlaf-Timer"), Glyph.Moon, value = timer, stays = true) { go(PlayerLevel.Sleep) })
        add(TvMenuRow(translated("Equalizer"), Glyph.SliderControl, value = session.settings.eqPreset.word, stays = true) { go(PlayerLevel.Sound) })
    }
}

/** Where the music plays: this TV, the speakers, the other players. */
@Composable
private fun Devices(session: MusicSession, takeOver: () -> Unit, close: () -> Unit) {
    DisposableEffect(Unit) { session.connect.send(ConnectIntent.SheetOpen(true)); onDispose { session.connect.send(ConnectIntent.SheetOpen(false)) } }
    val list = deviceRows(session, close)
    val retry = list.retry
    val rows = buildList {
        for (device in list.rows) {
            val own = device.id == "this"
            val run = if (device.chosen && device.id == session.remote?.session) takeOver else device.run
            add(TvMenuRow(if (own) translated("Dieser Fernseher") else device.title, if (own) Glyph.Tv else glyph(device.symbol), detail = device.kind ?: device.under, selected = device.chosen, busy = device.busy, stays = true, enabled = run != null) { run?.invoke() })
        }
        if (list.searching) add(TvMenuRow(translated("Sucht weitere Geräte …"), busy = true, enabled = false) { })
        if (retry != null) add(TvMenuRow(translated("Erneut versuchen"), Glyph.Reload, stays = true, run = retry))
    }
    TvMenuList(remember { TvPlaces() }, session.devicesTitle, rows, list.note) { row -> row.run() }
}

@Composable
private fun sleepRows(session: MusicSession): List<TvMenuRow> {
    val left = sleepLeft(session)
    return session.sleepMenu().options.map { option -> TvMenuRow(option.label, value = left.takeIf { option.selected }, selected = option.selected) { session.send(PlayerIntent.SetSleepTimer(option.choice)) } }
}

/** The presets; the sliders of one's own are nothing for a remote. */
private fun soundRows(session: MusicSession): List<TvMenuRow> {
    val chosen = session.settings.eqPreset
    return session.eqPresets.filter { it != EqPreset.CUSTOM || it == chosen }.map { preset -> TvMenuRow(preset.word, selected = preset == chosen) { session.send(MusicSettingsIntent.SetEqPreset(preset)) } }
}
