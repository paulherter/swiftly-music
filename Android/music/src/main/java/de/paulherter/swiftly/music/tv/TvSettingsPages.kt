package de.paulherter.swiftly.music.tv

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import de.paulherter.swiftly.design.parts.SwiftlyAvatar
import de.paulherter.swiftly.music.MusicGlyph
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.PageModel
import de.paulherter.swiftly.music.checkConnection
import de.paulherter.swiftly.music.core.ConnectionCheck
import de.paulherter.swiftly.music.core.DeviceApprovalIntent
import de.paulherter.swiftly.music.core.DeviceApprovalView
import de.paulherter.swiftly.music.core.EqPreset
import de.paulherter.swiftly.music.core.MusicSettingsIntent
import de.paulherter.swiftly.music.kbps
import de.paulherter.swiftly.music.seconds
import de.paulherter.swiftly.music.word
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.translated

// The right column of the settings on the TV (`MusicTVSettingsPages.swift`), a page for each area.

// Konto

@Composable
internal fun TvAccountPage(session: MusicSession, desk: TvSettingsDesk, approval: PageModel<DeviceApprovalView, DeviceApprovalIntent>) {
    val places = desk.right
    val active = session.active
    val accounts = session.accounts
    TvSetGroup(translated("Konten")) {
        accounts.forEachIndexed { at, row ->
            TvSetRow(places, TvSettingsAccount(row.key), row.userName, under = row.tvLine, end = Glyph.Checkmark.takeIf { row.active }, selected = row.active, first = at == 0,
                     face = { SwiftlyAvatar(row.userName, TvSettingsSpec.face, image = row.imageUrl) }) { if (!row.active) session.switchTo(row.key) }
        }
    }
    TvSetGroup(translated("Hinzufügen")) {
        // On the same server: its address is known already.
        TvSetRow(places, TvSettingsSpot.AddAccount, translated("Konto hinzufügen"), glyph = Glyph.Plus, end = Glyph.AngleRight, first = true) { desk.cover = TvSettingsCover.Add(active?.key?.substringBefore("|").orEmpty()) }
        TvSetRow(places, TvSettingsSpot.AddServer, translated("Server hinzufügen"), glyph = Glyph.Server, end = Glyph.AngleRight) { desk.cover = TvSettingsCover.Add("") }
        if (approval.view.offered) TvSetRow(places, TvSettingsSpot.Approve, approval.view.title, glyph = Glyph.TextSearch, end = Glyph.AngleRight) { desk.cover = TvSettingsCover.Approve }
    }
    if (accounts.size > 1) TvSetGroup {
        val asks = session.settings.askWho
        TvSetRow(places, TvSettingsSpot.AskAtLaunch, translated("Beim Start fragen, wer hört"), glyph = Glyph.Cluster, isOn = asks, first = true) { session.send(MusicSettingsIntent.SetAskWho(!asks)) }
    }
    TvSetGroup {
        TvSetRow(places, TvSettingsSpot.SignOut, translated("Abmelden"), glyph = Glyph.SignOut, held = desk.goes != null, first = true) { desk.goes = active }
    }
}

// Wiedergabe

/** Every two seconds; an odd value set on another device stays in the list as long as it counts. */
internal fun tvFades(levels: List<UInt>, now: UInt): List<UInt> = levels.filter { it % 2u == 0u || it == now }

/** The bands are not set on the TV: "Eigene" stands here only for who made them elsewhere. */
internal fun tvPresets(presets: List<EqPreset>, now: EqPreset, bands: List<Int>): List<EqPreset> =
    presets.filter { it != EqPreset.CUSTOM || now == EqPreset.CUSTOM || bands.any { band -> band != 0 } }

@Composable
internal fun TvPlaybackPage(session: MusicSession, desk: TvSettingsDesk) {
    val places = desk.right
    val settings = session.settings

    /** A row whose list unfolds over it. */
    @Composable
    fun <T> Chooses(spot: TvSettingsSpot, glyph: Glyph, title: String, values: List<T>, now: T, first: Boolean = false, name: (T) -> String, set: (T) -> Unit) =
        TvSetRow(places, spot, title, Modifier.onGloballyPositioned { desk.tops[spot] = it.positionInRoot().y }, glyph, value = name(now), end = Glyph.AngleDown, held = desk.choice?.spot == spot, first = first) {
            desk.choice = TvSettingsChoice(spot, values.map(name), values.indexOf(now).coerceAtLeast(0)) { set(values[it]) }
        }

    TvSetGroup(translated("Klang")) {
        Chooses(TvSettingsSpot.Quality, Glyph.Wlan, translated("Qualität"), session.qualityLevels, settings.qualityWifiKbps, first = true, name = ::kbps) { session.send(MusicSettingsIntent.SetQualityWifi(it)) }
    }
    TvSetGroup(translated("Ablauf")) {
        TvSetRow(places, TvSettingsSpot.Similar, translated("Ähnliche Musik weiterspielen"), glyph = Glyph.Queue, isOn = settings.autoplaySimilar, first = true) { session.send(MusicSettingsIntent.SetAutoplaySimilar(!settings.autoplaySimilar)) }
        TvSetRow(places, TvSettingsSpot.Loudness, translated("Lautstärke angleichen"), glyph = Glyph.Speaker, isOn = settings.loudnessLevelling) { session.send(MusicSettingsIntent.SetLoudnessLevelling(!settings.loudnessLevelling)) }
        Chooses(TvSettingsSpot.Crossfade, MusicGlyph.Arrows, translated("Überblenden"), tvFades(session.crossfadeLevels, settings.crossfadeS), settings.crossfadeS, name = ::seconds) { session.send(MusicSettingsIntent.SetCrossfade(it)) }
        Chooses(TvSettingsSpot.Equalizer, Glyph.SliderControl, translated("Equalizer"), tvPresets(session.eqPresets, settings.eqPreset, settings.eqCustom), settings.eqPreset, name = { it.word }) { session.send(MusicSettingsIntent.SetEqPreset(it)) }
    }
    TvSetGroup(translated("Songtext")) {
        TvSetRow(places, TvSettingsSpot.LyricsOnline, translated("Songtexte aus dem Netz"), glyph = Glyph.Globe, isOn = settings.lyricsOnline, first = true) { session.send(MusicSettingsIntent.SetLyricsOnline(!settings.lyricsOnline)) }
    }
    TvSetGroup(translated("Server")) {
        TvSetRow(places, TvSettingsSpot.Scrobble, translated("Wiedergaben melden"), glyph = Glyph.Bar, isOn = settings.scrobble, first = true) { session.send(MusicSettingsIntent.SetScrobble(!settings.scrobble)) }
    }
}

// Aussehen

@Composable
internal fun TvLookPage(session: MusicSession, desk: TvSettingsDesk) = TvSetGroup(translated("Farben")) {
    // The look that is kept, not one that is being tried on.
    TvSetRow(desk.right, TvSettingsSpot.Look, translated("Look"), glyph = Glyph.Palette, value = session.looks.worn.word, end = Glyph.AngleRight, first = true) { desk.cover = TvSettingsCover.Looks }
    val on = session.settings.coverTint
    TvSetRow(desk.right, TvSettingsSpot.CoverTint, translated("Farbe aus dem Cover"), glyph = Glyph.Pile, isOn = on) { session.send(MusicSettingsIntent.SetCoverTint(!on)) }
}

// Server

internal fun tvConnection(check: ConnectionCheck): String = when (check) {
    is ConnectionCheck.Ok -> "${check.ms} ms"
    is ConnectionCheck.Unauthorized -> translated("Nicht angemeldet")
    is ConnectionCheck.Unreachable, is ConnectionCheck.Error -> translated("Nicht erreichbar")
}

@Composable
internal fun TvServerPage(session: MusicSession, desk: TvSettingsDesk) {
    val places = desk.right
    val active = session.active
    // Counts the presses; each starts one check.
    var asked by remember(active?.key) { mutableIntStateOf(0) }
    var checking by remember(active?.key) { mutableStateOf(false) }
    var result by remember(active?.key) { mutableStateOf<String?>(null) }
    LaunchedEffect(active?.key, asked) {
        if (asked == 0) return@LaunchedEffect
        checking = true
        result = tvConnection(session.checkConnection())
        checking = false
    }
    // How many, never which: the values are credentials.
    val headers = remember(active?.key, desk.cover == null) { active?.let { session.core.ownHeaders(it.key).size } ?: 0 }
    TvSetGroup(translated("Server")) {
        // Nothing to press: it only says which server this is.
        TvFront(false) { TvSetRow(places, TvServerName, active?.serverName.orEmpty(), glyph = Glyph.Server, value = active?.tvKind, first = true) { } }
        TvSetRow(places, TvSettingsSpot.Check, translated("Verbindung prüfen"), glyph = Glyph.Plug, value = result, busy = checking) { if (!checking) asked++ }
        TvSetRow(places, TvSettingsSpot.SignInAgain, translated("Neu anmelden"), glyph = Glyph.Keys, end = Glyph.AngleRight) { active?.let { desk.cover = TvSettingsCover.SignInAgain(it) } }
    }
    TvSetGroup(translated("Erweitert")) {
        TvSetRow(places, TvSettingsSpot.Headers, translated("Eigene Header"), glyph = Glyph.Keys, value = if (headers == 0) translated("Keine") else "$headers", end = Glyph.AngleRight, first = true) { active?.let { desk.cover = TvSettingsCover.Headers(it.key) } }
    }
}

private data object TvServerName

// Hilfe

@Composable
internal fun TvHelpPage(desk: TvSettingsDesk) {
    val places = desk.right
    TvSetGroup(translated("Problem")) {
        TvSetRow(places, TvSettingsSpot.Report, translated("Fehler melden"), glyph = Glyph.Beetle, end = Glyph.AngleRight, first = true) { desk.cover = TvSettingsCover.Report }
        TvSetRow(places, TvSettingsSpot.Log, translated("Protokoll teilen"), glyph = Glyph.Share, end = Glyph.AngleRight) { desk.cover = TvSettingsCover.Log }
        TvSetRow(places, TvSettingsSpot.Discord, translated("Discord beitreten"), glyph = Glyph.Conversation, end = Glyph.AngleRight) { desk.cover = TvSettingsCover.Discord }
    }
    TvSetGroup("Swiftly") {
        TvSetRow(places, TvSettingsSpot.Licenses, translated("Open-Source-Lizenzen"), glyph = Glyph.Book, end = Glyph.AngleRight, first = true) { desk.cover = TvSettingsCover.Licenses }
    }
}
