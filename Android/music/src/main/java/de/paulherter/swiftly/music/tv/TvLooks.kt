@file:OptIn(ExperimentalFoundationApi::class)

package de.paulherter.swiftly.music.tv

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyLookCard
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.LookColors
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.colour
import de.paulherter.swiftly.music.core.LookInfo
import de.paulherter.swiftly.music.lookPicture
import de.paulherter.swiftly.music.word
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

// **"Wähl deinen Look" on the TV** (`MusicTVLooks.swift`): a stand-in for Start, every look in one row, its settings, then the button. A look that
// may be worn is chosen at once; any other one is tried on while the page is open, and the button leads to the support page.

private data class TvLookPlace(val id: String)
private data class TvGlowPlace(val id: String)
private data class TvAccentPlace(val id: String)
private enum class TvLooksSpot { Snow, AccentRow, Use }

/** "Dynamisch" is stored as `off`, "Farbe" as `soft`. */
private val Glows = listOf("none" to "Aus", "off" to "Dynamisch", "soft" to "Farbe")

private object TvLooksSpec {
    /** The page's own edge inside the safe area of the television, as on the Apple TV. */
    val edge = 160.dp
    val top = 120.dp
    const val icon = 136f
    val column = 164.dp
    val ringGap = 8.dp
    val ringWidth = 4.dp
    /** The corner of an icon, as a share of its side. */
    const val iconCorner = 0.225f
    const val locked = 0.45f
    const val unusable = 0.5f
    val lock = 40.dp
    val lockGlyph = 20.dp
    /** What has no white surface under the focus grows by this much. */
    const val grows = 1.06f
    val card = 1300.dp
    val chooser = SwiftlyTokens.TV.Size.rowHeight.dp + 20.dp
    val pill = SwiftlyTokens.TV.Size.chipHeight.dp
    val dot = 44.dp
    val dotRing = 3.dp
    val line = 1.dp
    const val nameLeast = 0.7f
    const val valueInk = 0.7f

    // The stand-in for Start
    val mockCard = 270.dp
    val mockCover = 88.dp
    val mockLine = 120.dp
    val mockLineShort = 96.dp
    val mockLineSecond = 76.dp
}

private const val WORD_SIZE = 24f

/** [toSupport]: the support page opened this one, and this is the way back there; else the button opens that page over the looks. [home]: its "Zeig mir meine Startseite". */
@Composable
internal fun TvLooksPage(session: MusicSession, toSupport: (() -> Unit)? = null, home: () -> Unit = { }, close: () -> Unit) {
    val looks = session.looks
    val support = session.support
    val front = LocalTvFront.current
    val places = remember { TvPlaces() }
    val opened = remember { TvLookPlace(looks.look.id) }
    var supports by remember { mutableStateOf(false) }
    /** What opened the support page; the focus comes back to it. */
    var asked by remember { mutableStateOf<Any>(TvLooksSpot.Use) }
    var bought by remember { mutableStateOf(false) }

    val look = looks.look
    val wearable = !looks.trying
    val glow = looks.palette.glow.let { if (it == "bright") "soft" else it }
    val supporter = support.isSupporter
    val ask: (Any) -> Unit = { from -> if (toSupport != null) toSupport() else { asked = from; supports = true } }

    BackHandler(front && !supports, close)
    // From the support page the try-on goes on there; that page ends it.
    DisposableEffect(Unit) { onDispose { if (toSupport == null) looks.closed() } }

    // The ways up and down are named: the nearest target by distance would pass over the glow, whose pills stand far at the right.
    val accentWay: Any = if (supporter) { if (wearable) TvAccentPlace(looks.palette.accent.id) else TvLooksSpot.Use } else if (support.asks) TvLooksSpot.AccentRow else TvLooksSpot.Use
    val glowWay = TvGlowPlace(glow)
    val lookWay = TvLookPlace(look.id)
    fun ways(over: Any?, under: Any?, starts: Boolean = true, ends: Boolean = true) = Modifier.focusProperties {
        up = over?.let { places.door(it) } ?: FocusRequester.Cancel
        down = under?.let { places.door(it) } ?: FocusRequester.Cancel
        if (starts) left = FocusRequester.Cancel
        if (ends) right = FocusRequester.Cancel
    }

    Box(Modifier.fillMaxSize().background(Theme.reason)) {
        TvFormGlow()
        TvFront(front && !supports) {
            Box(Modifier.fillMaxSize().then(if (supports) Modifier.clearAndSetSemantics { } else Modifier)) {
                // Who supports by now goes on with the button; what asked may be gone.
                TvHolds(places, if (bought) TvLooksSpot.Use else opened)
                CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(TvLooksSpec.top, TvSpec.barTop)) {
                    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(start = TvLooksSpec.edge, end = TvLooksSpec.edge, top = TvLooksSpec.top, bottom = TvSpec.barTop), horizontalAlignment = Alignment.CenterHorizontally) {
                        BasicText(translated("Wähl deinen Look"), Modifier.asHeading(), TvType.pageTitle)
                        Mock(Modifier.padding(top = SwiftlyTokens.TV.Spacing.md.dp))
                        Row(Modifier.padding(top = SwiftlyTokens.TV.Spacing.lg.dp).fillMaxWidth(), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.md.dp, Alignment.CenterHorizontally), Alignment.Top) {
                            looks.all.forEachIndexed { at, item ->
                                Choice(places, item, item.id == look.id, looks.locked(item),
                                       ways(null, if (looks.snowy) TvLooksSpot.Snow else glowWay, at == 0, at == looks.all.lastIndex).weight(1f, fill = false).widthIn(max = TvLooksSpec.column)) { looks.pick(item) }
                            }
                        }
                        // Always the same rows, so the page does not jump between looks.
                        Column(Modifier.padding(top = SwiftlyTokens.TV.Spacing.md.dp).widthIn(max = TvLooksSpec.card).fillMaxWidth().background(Theme.area, smoothRoundedShape(SwiftlyTvLook.group.dp)).padding(SwiftlyTokens.TV.Spacing.xs.dp)) {
                            // The season's extra can be switched, as on the other devices.
                            if (looks.snowy) {
                                ValueRow(places, TvLooksSpot.Snow, translated("Schneefall"), translated(if (looks.snowOn) "Ein" else "Aus"), ways(lookWay, glowWay), states = true) { looks.setSnow(!looks.snowOn) }
                                Line()
                            }
                            Chooser(translated("Startseiten-Schein")) {
                                Glows.forEachIndexed { at, (id, name) ->
                                    Pill(places, TvGlowPlace(id), translated(name), id == glow, ways(if (looks.snowy) TvLooksSpot.Snow else lookWay, accentWay, at == 0, at == Glows.lastIndex)) { looks.setGlow(id) }
                                }
                            }
                            // The accent is a supporter's tool: the dots for them, the way to the support page for everyone else, where something is sold.
                            if (supporter) {
                                Line()
                                TvFront(front && !supports && wearable) {
                                    Chooser(translated("Akzentfarbe"), Modifier.alpha(if (wearable) 1f else TvLooksSpec.unusable)) {
                                        looks.accents.forEachIndexed { at, accent ->
                                            val chosen = accent.id == looks.palette.accent.id
                                            TvPress(places, TvAccentPlace(accent.id), { looks.setAccent(accent.id) }, ways(glowWay, TvLooksSpot.Use, at == 0, at == looks.accents.lastIndex), label = accentName(accent.id), on = chosen, scale = TvLooksSpec.grows) {
                                                Box(Modifier.then(if (chosen) Modifier.border(TvLooksSpec.dotRing, Theme.fontText, CircleShape) else Modifier).padding(SwiftlyTokens.TV.Spacing.xs.dp).size(TvLooksSpec.dot).background(accent.main.colour(), CircleShape))
                                            }
                                        }
                                    }
                                }
                            } else if (support.asks) {
                                Line()
                                ValueRow(places, TvLooksSpot.AccentRow, translated("Akzentfarbe"), translated("Unterstützer werden"), ways(glowWay, TvLooksSpot.Use)) { ask(TvLooksSpot.AccentRow) }
                            }
                        }
                        val leads = !wearable && support.asks
                        // Where nothing is sold a look that is only tried on cannot be used: the button just closes the page.
                        TvPlainButton(places, TvLooksSpot.Use, translated(if (wearable) "Verwenden" else if (leads) "Unterstützer werden" else "Fertig"),
                                      ways(accentWay.takeIf { it != TvLooksSpot.Use } ?: glowWay, null).padding(top = SwiftlyTokens.TV.Spacing.lg.dp)) { if (leads) ask(TvLooksSpot.Use) else close() }
                    }
                }
            }
        }
        TvSettingsLayer(if (supports) Unit else null, front, null) {
            val back = {
                supports = false
                if (support.isSupporter) { places.forget(asked); bought = true }
            }
            // The code brings the support, the page under it says thanks.
            if (support.byCode && !support.isSupporter) Box(Modifier.fillMaxSize().background(Theme.reason)) { TvReceivePage(session, { }, back) }
            else TvSupportPage(session, overLooks = true, home = home, close = back)
        }
    }
}

/** For TalkBack; the dots carry no text. */
private fun accentName(id: String): String = translated(when (id) { "violet" -> "Violett"; "coral" -> "Koralle"; "gold" -> "Gold"; "emerald" -> "Smaragd"; else -> "Türkis" })

@Composable
private fun Line() = Box(Modifier.fillMaxWidth().height(TvLooksSpec.line).background(Theme.line))

/** One look: the icon with its name. The ring stands around the chosen one, the lock on what a supporter may wear; the ring dims with its icon. */
@Composable
private fun Choice(places: TvPlaces, look: LookInfo, chosen: Boolean, locked: Boolean, modifier: Modifier, pick: () -> Unit) =
    TvPress(places, TvLookPlace(look.id), pick, modifier, label = look.word, value = if (locked) translated("Nur für Unterstützer") else null, on = chosen, scale = TvLooksSpec.grows) {
        val dim = if (locked) TvLooksSpec.locked else 1f
        Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp), Alignment.CenterHorizontally) {
            Box(contentAlignment = Alignment.Center) {
                SwiftlyLookCard.Tile(lookPicture(look), TvLooksSpec.icon, LookColors, Modifier.alpha(dim))
                if (chosen) Box(Modifier.matchParentSize().requiredSize(TvLooksSpec.icon.dp + TvLooksSpec.ringGap * 2)
                                    .border(TvLooksSpec.ringWidth, Theme.fontText.copy(alpha = dim), smoothRoundedShape((TvLooksSpec.icon * TvLooksSpec.iconCorner).dp + TvLooksSpec.ringGap)))
                if (locked) Box(Modifier.align(Alignment.BottomEnd).offset(TvLooksSpec.ringGap, TvLooksSpec.ringGap).size(TvLooksSpec.lock).background(Theme.raised, CircleShape), contentAlignment = Alignment.Center) {
                    Symbol(Glyph.Padlock, TvLooksSpec.lockGlyph, color = Theme.fontText, filled = true)
                }
            }
            val name = tvText(WORD_SIZE)
            BasicText(look.word, style = name.copy(color = if (chosen) Theme.fontText else Theme.fontQuiet), maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis,
                      autoSize = TextAutoSize.StepBased(minFontSize = name.fontSize * TvLooksSpec.nameLeast, maxFontSize = name.fontSize))
        }
    }

/** A row that is pressed as a whole: its name, and at the end what counts or where it leads. [states]: the value is its state. */
@Composable
private fun ValueRow(places: TvPlaces, key: Any, title: String, value: String, modifier: Modifier, states: Boolean = false, action: () -> Unit) =
    TvPress(places, key, action, modifier.fillMaxWidth(), label = if (states) title else "$title, $value", value = value.takeIf { states }, scale = 1f) { focused ->
        Row(Modifier.fillMaxWidth().height(TvSettingsSpec.row).then(if (focused) Modifier.background(FocusWhite, smoothRoundedShape(SwiftlyTvLook.row.dp)) else Modifier).padding(horizontal = TvSettingsSpec.rowInset),
            Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.md.dp), Alignment.CenterVertically) {
            BasicText(title, Modifier.weight(1f), tvRowText.copy(color = if (focused) Theme.reason else Theme.fontText), maxLines = 1, overflow = TextOverflow.Ellipsis)
            BasicText(value, style = tvRowText.copy(color = if (focused) Theme.reason.copy(alpha = TvLooksSpec.valueInk) else Theme.fontQuiet), maxLines = 1, softWrap = false)
        }
    }

/** A row that stands still, with things to choose from at its end. */
@Composable
private fun Chooser(title: String, modifier: Modifier = Modifier, choices: @Composable RowScope.() -> Unit) =
    Row(modifier.fillMaxWidth().height(TvLooksSpec.chooser).padding(horizontal = SwiftlyTokens.TV.Spacing.md.dp), verticalAlignment = Alignment.CenterVertically) {
        BasicText(title, Modifier.weight(1f), tvRowText.copy(color = Theme.fontText), maxLines = 1, overflow = TextOverflow.Ellipsis)
        Row(horizontalArrangement = Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp), verticalAlignment = Alignment.CenterVertically, content = choices)
    }

/** The chosen one is filled white, so the focus cannot be a white surface here: it is the growth. */
@Composable
private fun Pill(places: TvPlaces, key: Any, name: String, chosen: Boolean, modifier: Modifier, action: () -> Unit) = TvPress(places, key, action, modifier, on = chosen, scale = TvLooksSpec.grows) {
    Box(Modifier.height(TvLooksSpec.pill).background(if (chosen) Theme.fontText else Theme.raised, CircleShape).padding(horizontal = SwiftlyTokens.TV.Spacing.md.dp), contentAlignment = Alignment.Center) {
        BasicText(name, style = tvText(WORD_SIZE).copy(color = if (chosen) Theme.reason else Theme.fontText), maxLines = 1, softWrap = false)
    }
}

/** **Start is not under this page, so a stand-in is**: three cards of "Weiterhören" and its pill, in the colours of what is being tried. */
@Composable
private fun Mock(modifier: Modifier) =
    Row(modifier.clearAndSetSemantics { }.background(Theme.groupsArea.let { it.copy(alpha = it.alpha * 0.7f) }, smoothRoundedShape(SwiftlyTvLook.card.dp)).padding(SwiftlyTokens.TV.Spacing.md.dp),
        Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp), Alignment.CenterVertically) {
        repeat(3) { at ->
            Row(Modifier.width(TvLooksSpec.mockCard).background(Theme.area, smoothRoundedShape(SwiftlyTvLook.poster.dp)).padding(SwiftlyTokens.TV.Spacing.xs.dp), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp), Alignment.CenterVertically) {
                Box(Modifier.size(TvLooksSpec.mockCover).background(Brush.linearGradient(listOf(Theme.accent.copy(alpha = 0.55f), Theme.accent.copy(alpha = 0.15f))), smoothRoundedShape(SwiftlyTvLook.button.dp)))
                Column(Modifier.weight(1f), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.xs.dp)) {
                    Box(Modifier.size(if (at == 1) TvLooksSpec.mockLineShort else TvLooksSpec.mockLine, 8.dp).background(Theme.fontText.let { it.copy(alpha = it.alpha * 0.7f) }, CircleShape))
                    Box(Modifier.size(TvLooksSpec.mockLineSecond, 6.dp).background(Theme.fontQuiet.let { it.copy(alpha = it.alpha * 0.6f) }, CircleShape))
                }
            }
        }
        Box(Modifier.height(TvLooksSpec.pill).background(Theme.accent, CircleShape).padding(horizontal = SwiftlyTokens.TV.Spacing.md.dp), contentAlignment = Alignment.Center) {
            BasicText(translated("Weiterhören"), style = tvText(WORD_SIZE).copy(color = Theme.onAccent), maxLines = 1, softWrap = false)
        }
    }
