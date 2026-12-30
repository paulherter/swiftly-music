package de.paulherter.swiftly.music

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.LocalSwiftlyGlyphSize
import de.paulherter.swiftly.design.parts.SwiftlyGlyphSlot
import de.paulherter.swiftly.design.parts.SwiftlyLookCard
import de.paulherter.swiftly.design.parts.SwiftlyLookDivider
import de.paulherter.swiftly.design.parts.SwiftlyLookMetric
import de.paulherter.swiftly.design.parts.SwiftlyLookRow
import de.paulherter.swiftly.design.parts.SwiftlyLookToggleRow
import de.paulherter.swiftly.design.parts.SwiftlySegmented
import de.paulherter.swiftly.design.parts.SwiftlySegmentedItem
import de.paulherter.swiftly.design.parts.SwiftlySettingGroup
import de.paulherter.swiftly.design.parts.swiftlyLookGroup
import de.paulherter.swiftly.music.core.LookAccentInfo
import de.paulherter.swiftly.music.core.LookInfo
import de.paulherter.swiftly.music.core.MusicSettingsIntent
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Symbol
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.flow.first

/**
 * **"Aussehen"** (iOS `MusicLookPage` with `MusicLooks`): the player's looks panel with Music's icons, the way to the support page, and the
 * colour from the cover. Who does not support may try every look while the page is open.
 */
@Composable
internal fun LooksPage(shell: Shell) = SettingsFrame(shell, translated("Aussehen")) {
    val session = shell.session
    val looks = session.looks
    val support = session.support
    DisposableEffect(looks) {
        support.looksPages++
        onDispose { support.looksPages--; if (support.looksPages == 0) looks.closed() }
    }
    LaunchedEffect(Unit) { support.looksShown() }
    LookStrip(looks)
    LookPanel(looks, support, shell::toSupport)
    SupportEntry(shell)
    SwiftlySettingGroup(title = translated("Farben")) {
        Switches(Glyph.Pile, translated("Farbe aus dem Cover"), session.settings.coverTint) { session.send(MusicSettingsIntent.SetCoverTint(it)) }
    }
}

/** The strip runs to the page's edges; its first look starts on the margin, and the chosen one is in view. */
@Composable
private fun LookStrip(looks: Looks) {
    val list = rememberLazyListState()
    val density = LocalDensity.current
    val haptics = LocalSwiftlyHaptics.current
    LaunchedEffect(Unit) {
        val index = looks.all.indexOfFirst { it.id == looks.look.id }.coerceAtLeast(0)
        val width = snapshotFlow { list.layoutInfo.viewportSize.width }.first { it > 0 }
        with(density) {
            val middle = Theme.edgeSpacing.toPx() + (index * (SwiftlyLookMetric.choiceColumn + SwiftlyLookMetric.stripGap) + SwiftlyLookMetric.choiceColumn / 2f).dp.toPx()
            list.scrollBy(middle - width / 2f)
        }
    }
    LazyRow(Modifier.fillMaxWidth().padding(top = Theme.firstGroupTrim + SwiftlyTokens.Spacing.sm.dp), list,
            // Room for the ring and the lock, which reach past the tile.
            PaddingValues(start = Theme.edgeSpacing, end = Theme.edgeSpacing, top = SwiftlyLookMetric.stripTop.dp, bottom = SwiftlyLookMetric.stripBottom.dp),
            horizontalArrangement = Arrangement.spacedBy(SwiftlyLookMetric.stripGap.dp)) {
        items(looks.all, key = { it.id }) { look ->
            val chosen = look.id == looks.look.id
            SwiftlyLookCard.Choice(look.word, { SwiftlyLookCard.Tile(lookPicture(look), SwiftlyLookMetric.choiceIcon, LookColors) }, chosen, looks.locked(look),
                                   translated("Nur für Unterstützer"), Padlock, LookColors, { if (!chosen) { haptics.select(); looks.pick(look) } })
        }
    }
}

/** What can be changed on the look, always usable: whatever may not be kept is tried on. */
@Composable
private fun LookPanel(looks: Looks, support: Support, toSupport: () -> Unit) {
    val colors = LookColors
    val look = looks.look
    Column(Modifier.padding(horizontal = Theme.edgeSpacing).padding(top = SwiftlyLookMetric.panelGroupTop.dp).fillMaxWidth().swiftlyLookGroup(colors, wearable = true)) {
        if (looks.snowy) {
            SwiftlyLookToggleRow(translated("Schneefall"), looks.snowOn, looks::setSnow, colors)
            SwiftlyLookDivider(colors)
        }
        SwiftlyLookRow(translated("Startseiten-Schein"), colors) {
            val glow = looks.palette.glow
            // "Dynamisch" is stored as `off`, "Farbe" as `soft`; an old `bright` reads as the colour too.
            SwiftlySegmented(listOf(SwiftlySegmentedItem("none", translated("Aus")), SwiftlySegmentedItem("off", translated("Dynamisch")), SwiftlySegmentedItem("soft", translated("Farbe"))),
                             if (glow == "bright") "soft" else glow, looks::setGlow, group = translated("Startseiten-Schein"), fit = true)
        }
        SwiftlyLookDivider(colors)
        val hasIcon = look.iconName != null
        SwiftlyLookToggleRow(translated("App-Icon zum Look"), hasIcon && looks.iconFollows, looks::setIcon, colors, enabled = hasIcon)
        // The accent is for supporters; else its row is the way to the support.
        if (support.isSupporter || support.asks) {
            SwiftlyLookDivider(colors)
            SwiftlyLookRow(translated("Akzentfarbe"), colors) {
                if (support.isSupporter) AccentDots(looks.accents, looks.palette.accent.id, looks::setAccent)
                else SwiftlyLookCard.Pill(translated("Unterstützer werden"), colors, toSupport, fill = Theme.raised)
            }
        }
    }
}

private val DotRing = (22f + 2 * SwiftlyTokens.Spacing.xs).dp

/** The accent colours: 22 each with a ring when chosen, overlapping by 10, 44 to hit. */
@Composable
private fun AccentDots(accents: List<LookAccentInfo>, chosen: String, choose: (String) -> Unit) = Row(Modifier.selectableGroup(), Arrangement.spacedBy((-10).dp)) {
    val haptics = LocalSwiftlyHaptics.current
    for (accent in accents) {
        val on = accent.id == chosen
        val ring by animateFloatAsState(if (on) 1f else 0f, Motion.select(), label = "ring")
        val name = accentName(accent.id)
        val white = Theme.font
        Box(Modifier.size(SwiftlyTokens.Size.controlHeight.dp).selectable(on, interactionSource = null, indication = null, role = Role.RadioButton) { if (!on) { haptics.select(); choose(accent.id) } }
                .semantics { contentDescription = name }, contentAlignment = Alignment.Center) {
            Box(Modifier.size(DotRing).drawBehind {
                val line = 1.5.dp.toPx()
                drawCircle(accent.main.colour(), 11.dp.toPx())
                if (ring > 0f) drawCircle(white.copy(alpha = ring), size.minDimension / 2 - line / 2, style = Stroke(line))
            })
        }
    }
}

private fun accentName(id: String): String = translated(when (id) { "violet" -> "Violett"; "coral" -> "Koralle"; "gold" -> "Gold"; "emerald" -> "Smaragd"; else -> "Türkis" })

/** The solid lock on its disc. */
private val Padlock: SwiftlyGlyphSlot = { Symbol(Glyph.Padlock, LocalSwiftlyGlyphSize.current.dp, color = LocalContentColor.current, filled = true) }
