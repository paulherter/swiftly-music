package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyNoticeCard
import de.paulherter.swiftly.design.parts.SwiftlyPartsTheme
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** What a page says over its content while the server is away; [close] is null where it stays until the server is back. */
internal class Outage(val text: String, val close: (() -> Unit)?)

/** On the phone the words can be closed until the next outage; on the tablet they stay. */
@Composable
internal fun rememberOutage(text: String?, wide: Boolean): Outage? {
    var closed by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(text == null) { if (text == null) closed = false }
    return if (text == null || (closed && !wide)) null else Outage(text, if (wide) null else ({ closed = true }))
}

/**
 * **The page shows what was stored; its last refresh did not reach the server** (iOS `OutageNotice`): on the phone a card with the way to
 * try again and a cross, on the tablet a filled row with the same way (iOS `WideOutage`).
 */
@Composable
internal fun OutageHint(session: MusicSession, outage: Outage, modifier: Modifier = Modifier, retry: () -> Unit) {
    val scope = rememberCoroutineScope()
    val haptics = LocalSwiftlyHaptics.current
    val attempt = remember { Attempt() }
    val again: () -> Unit = {
        haptics.tap(SwiftlyHaptics.Weight.Light)
        scope.launch { attempt.run(retry) { session.checkConnection() } }
    }
    val close = outage.close
    if (close == null) OutageRow(outage.text, attempt.runs, modifier, again)
    else SwiftlyNoticeCard(translated("Server ist abgetaucht"), translated("Erneut versuchen"), again, translated("Schließen"), close, slot(Glyph.Cross, 12f), modifier, caption = outage.text,
        actionGlyph = if (attempt.runs) ({ SwiftlySpinner(diameter = SwiftlyPartsTheme.spinnerSmall) }) else null)
}

/** The row keeps its width while it tries: the ring stands where the words were. */
@Composable
private fun OutageRow(text: String, runs: Boolean, modifier: Modifier, again: () -> Unit) =
    Row(modifier.fillMaxWidth().heightIn(min = SwiftlyTokens.Size.controlHeight.dp).clip(smoothRoundedShape(SwiftlyTokens.Radius.menuRow.dp)).background(Theme.area).padding(horizontal = SwiftlyTokens.Spacing.lg.dp),
        Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
        Symbol(Glyph.WlanFrom, 17.dp, color = Theme.fontQuiet)
        BasicText(firstSentence(text), Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite }, swiftlyText(SwiftlyTokens.TypeScale.bodyDefault).copy(color = Theme.font),
                  maxLines = 1, overflow = TextOverflow.Ellipsis)
        Box(Modifier.tap(enabled = !runs, action = again).heightIn(min = SwiftlyTokens.Size.controlHeight.dp), contentAlignment = Alignment.Center) {
            BasicText(translated("Erneut versuchen"), Modifier.alpha(if (runs) 0f else 1f), swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = Theme.accent), maxLines = 1)
            if (runs) SwiftlySpinner(diameter = SwiftlyPartsTheme.spinnerSmall)
        }
    }

/** The row has one line: what is wrong, without the core's question after it. */
internal fun firstSentence(text: String): String = text.indexOf(". ").let { if (it < 0) text else text.substring(0, it + 1) }

/** "Erneut versuchen" runs. Without a sign of it a tap at a dead server looks as if nobody had heard it. */
internal class Attempt {
    var runs by mutableStateOf(false)
        private set

    /** One at a time; it shows for as long as [check] takes, and long enough to be seen when the server refuses at once. */
    suspend fun run(retry: () -> Unit, check: suspend () -> Unit) {
        if (runs) return
        runs = true
        try {
            retry()
            coroutineScope { launch { delay(SEEN_MS) }; check() }
        } finally { runs = false }
    }

    private companion object { const val SEEN_MS = 700L }
}

/** The margins of the hint in a list, with its room to what comes after it. */
internal fun Modifier.outageRoom(wide: Boolean, top: Dp = 0.dp): Modifier =
    padding(horizontal = Theme.edgeSpacing).then(if (wide) Modifier.padding(bottom = SwiftlyTokens.Spacing.xl.dp) else Modifier.padding(top = top, bottom = SwiftlyTokens.Spacing.lg.dp))

/** Takes a list's own [gap] back from below: the room under the hint is the hint's. */
internal fun Modifier.closerBelow(gap: Dp): Modifier = layout { measurable, constraints ->
    val placed = measurable.measure(constraints)
    layout(placed.width, (placed.height - gap.roundToPx()).coerceAtLeast(0)) { placed.place(0, 0) }
}
