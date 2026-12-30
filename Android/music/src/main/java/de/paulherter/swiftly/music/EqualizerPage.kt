package de.paulherter.swiftly.music

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.verticalDrag
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyChip
import de.paulherter.swiftly.design.parts.SwiftlyFlowLayout
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.EqPreset
import de.paulherter.swiftly.music.core.MusicSettingsIntent
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlin.math.abs
import kotlin.math.roundToInt

private val BandHeight = 238.dp
private const val MOST = 12

/** **The equalizer** (iOS `EqualizerScreen`): the presets in two rows, one slider for every band. */
@Composable
fun EqualizerPage(shell: Shell) {
    val session = shell.session
    val settings = session.settings
    val presets = session.eqPresets
    val haptics = LocalSwiftlyHaptics.current
    val chip: @Composable (EqPreset) -> Unit = { preset -> SwiftlyChip(preset.word, { if (settings.eqPreset != preset) haptics.select(); session.send(MusicSettingsIntent.SetEqPreset(preset)) }, selected = settings.eqPreset == preset) }
    val column = inColumn
    SettingsFrame(shell, translated("Equalizer")) {
        if (column) SwiftlyFlowLayout(Modifier.padding(horizontal = Theme.edgeSpacing).padding(top = Theme.firstGroupTrim, bottom = SwiftlyTokens.Spacing.gridRow.dp)) { for (preset in presets) chip(preset) }
        else Column(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = Theme.edgeSpacing).padding(bottom = SwiftlyTokens.Spacing.xl.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) {
            for (row in presets.chunked((presets.size + 1) / 2)) Row(horizontalArrangement = Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) {
                for (preset in row) chip(preset)
            }
        }
        Row(Modifier.padding(horizontal = Theme.edgeSpacing).fillMaxWidth().clip(smoothRoundedShape(SwiftlyTokens.Radius.card.dp)).background(Theme.groupsArea)
                .then(if (column) Modifier.heightIn(min = ColumnSetting.equalizer).padding(horizontal = ColumnSetting.bandInset).padding(top = SwiftlyTokens.Spacing.page.dp)
                      else Modifier.padding(horizontal = Theme.tileSpacing / 2, vertical = SwiftlyTokens.Spacing.rowPadV.dp)),
            if (column) Arrangement.SpaceBetween else Arrangement.Start) {
            for ((band, hertz) in session.eqBandFrequencies.withIndex()) Band(hertz, settings.eqGains.getOrNull(band)?.roundToInt() ?: 0, column, if (column) Modifier.width(ColumnSetting.band) else Modifier.weight(1f)) {
                session.send(MusicSettingsIntent.SetEqBand(band.toUInt(), it))
            }
        }
    }
}

@Composable
private fun Band(hertz: Float, db: Int, wide: Boolean, modifier: Modifier, set: (Int) -> Unit) =
    Column(modifier, Arrangement.spacedBy(if (wide) SwiftlyTokens.Spacing.xs.dp else 6.dp), Alignment.CenterHorizontally) {
    val haptics = LocalSwiftlyHaptics.current
    // The finger's value until the core has it.
    var held by remember { mutableStateOf<Int?>(null) }
    val value = held ?: db
    val current by rememberUpdatedState(set)
    val style = swiftlyText(SwiftlyTokens.TypeScale.captionSmall, fixed = true)
    val gain = if (wide) swiftlyText(SwiftlyTokens.TypeScale.captionStrong, fixed = true) else style
    var focused by remember { mutableStateOf(false) }
    val sign = if (value > 0) "+$value" else if (value < 0) "\u2212${-value}" else "0"
    val spoken = if (hertz >= 1000) "${(hertz / 1000).toInt()} kHz" else "${hertz.toInt()} Hz"
    BasicText(sign, style = gain.copy(color = if (value != 0) Theme.font else if (wide) Theme.fontQuiet else Theme.fontVeryQuiet, fontFeatureSettings = "tnum"), maxLines = 1, softWrap = false)
    val accent = Theme.accent
    val track = Theme.area
    val knob = Theme.font
    Canvas(Modifier.fillMaxWidth().height(BandHeight).semantics {
        contentDescription = spoken
        stateDescription = translated("%s dB bei %s", sign, spoken)
        progressBarRangeInfo = ProgressBarRangeInfo(value.toFloat(), -MOST.toFloat()..MOST.toFloat(), 2 * MOST - 1)
        setProgress { current(it.roundToInt().coerceIn(-MOST, MOST)); true }
    }.onFocusChanged { focused = it.isFocused }.onKeyEvent { event ->
        // Up and down move the band; left and right go to the next one by themselves.
        val step = when (event.key) { Key.DirectionUp -> 1; Key.DirectionDown -> -1; else -> 0 }
        if (step != 0 && event.type == KeyEventType.KeyDown) current((value + step).coerceIn(-MOST, MOST))
        step != 0
    }.focusable().pointerInput(wide) {
        var lastTap = 0L
        fun at(y: Float): Int = ((0.5f - (y - KNOB.toPx()) / (size.height - 2 * KNOB.toPx())) * 2 * MOST).roundToInt().coerceIn(-MOST, MOST)
        awaitEachGesture {
            val down = awaitFirstDown()
            down.consume()
            val take = { y: Float -> at(y).let { next -> if (next != held) { if (held != null) haptics.select(); held = next; current(next) } } }
            take(down.position.y)
            var moved = false
            verticalDrag(down.id) { change -> moved = moved || abs(change.position.y - down.position.y) > viewConfiguration.touchSlop; change.consume(); take(change.position.y) }
            held = null
            // Two taps set the band back to 0, on the tablet as on the iPad.
            val again = wide && !moved && down.uptimeMillis - lastTap < viewConfiguration.doubleTapTimeoutMillis
            lastTap = if (moved || again) 0L else down.uptimeMillis
            if (again) { haptics.select(); current(0) }
        }
    }) {
        val width = 4.dp.toPx()
        val radius = KNOB.toPx()
        val middle = size.height / 2
        val y = middle - value / (2f * MOST) * (size.height - 2 * radius)
        drawRoundRect(track, Offset((size.width - width) / 2, 0f), Size(width, size.height), CornerRadius(width / 2))
        drawRoundRect(accent, Offset((size.width - width) / 2, minOf(y, middle)), Size(width, abs(y - middle)), CornerRadius(width / 2))
        drawCircle(knob, radius, Offset(size.width / 2, y))
    }
    BasicText(if (hertz >= 1000) "${(hertz / 1000).toInt()}k" else hertz.toInt().toString(), if (wide) Modifier.padding(top = SwiftlyTokens.Spacing.sm.dp) else Modifier,
        style = style.copy(color = if (focused) Theme.font else Theme.fontVeryQuiet), maxLines = 1, softWrap = false)
}

private val KNOB = 9.dp
