package de.paulherter.swiftly.music

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** The measures of the tablet's windows (iOS `WideMetric`). */
internal object Window {
    val name = 400.dp
    val nameHeight = 224.dp
    const val nameDrop = 0.24f
    val picker = 420.dp
    val pickerHeight = 560.dp
    const val pickerDrop = 0.12f
    /** Over and under the picker together. */
    val pickerAir = 80.dp
    val corner = 28.dp
    /** A question before something is lost. */
    val confirm = 320.dp
    val confirmHeight = 196.dp
}

/** **A small window over the darkened app** (iOS `WideWindowLayer`): in the upper part, so the keyboard never covers it; a tap beside it closes it. Without a [drop] it stands in the middle. [value] is what it shows, null while it is closed. */
@Composable
fun <T : Any> WideWindow(value: T?, drop: Float?, close: () -> Unit, content: @Composable (T) -> Unit) {
    // The last value stays drawn on the way out.
    val last = remember { arrayOfNulls<Any>(1) }
    if (value != null) last[0] = value
    AnimatedVisibility(value != null, enter = fadeIn(Motion.change()), exit = fadeOut(Motion.change())) {
        if (value != null) BackHandler(onBack = close)
        @Suppress("UNCHECKED_CAST")
        val shown = (value ?: last[0]) as T?
        BoxWithConstraints(Modifier.fillMaxSize().background(SwiftlyTokens.Colors.surfaceOverlay.color).pointerInput(Unit) { detectTapGestures { close() } }) {
            Box((if (drop == null) Modifier.align(Alignment.Center) else Modifier.align(Alignment.TopCenter).offset(y = maxHeight * drop)).clip(smoothRoundedShape(Window.corner)).background(SwiftlyTokens.Colors.surfaceControl.color)
                .pointerInput(Unit) { detectTapGestures { } }) { if (shown != null) content(shown) }
        }
    }
}

/** **A question before something is lost**, over the tablet's profile (iOS `WideConfirmWindow`). */
@Composable
internal fun ConfirmWindow(question: Question, close: () -> Unit) =
    Column(Modifier.width(Window.confirm).heightIn(min = Window.confirmHeight).padding(SwiftlyTokens.Spacing.xl.dp), Arrangement.SpaceBetween, Alignment.CenterHorizontally) {
        Column(Modifier.padding(bottom = (SwiftlyTokens.Spacing.lg + 2 * SwiftlyTokens.Spacing.sm).dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), Alignment.CenterHorizontally) {
            BasicText(question.title, Modifier.semantics { heading() }, swiftlyText(SwiftlyTokens.TypeScale.headingCategory).copy(color = Theme.font, textAlign = TextAlign.Center))
            question.text?.let { BasicText(it, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet, textAlign = TextAlign.Center)) }
        }
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp)) {
            SwiftlyButton(translated("Abbrechen"), SwiftlyButtonStyle(SwiftlyButtonMode.Secondary), close, Modifier.weight(1f))
            SwiftlyButton(question.label, SwiftlyButtonStyle(SwiftlyButtonMode.Primary, look = ButtonLook), { close(); question.run() }, Modifier.weight(1f))
        }
    }
