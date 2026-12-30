package de.paulherter.swiftly.music

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import de.paulherter.swiftly.design.parts.SwiftlySheet
import de.paulherter.swiftly.design.parts.SwiftlySheetAction

/** The question as the sheet from below (iOS `ConfirmSheet`). It closes before its answer runs, so [cancel] waits until it is gone without one. */
@Composable
internal fun AskBelow(asked: Question?, cancel: () -> Unit, answer: (Question) -> Unit) {
    var open by remember { mutableStateOf(false) }
    // The last one stays drawn on its way down.
    var shown by remember { mutableStateOf<Question?>(null) }
    var answered by remember { mutableStateOf(false) }
    LaunchedEffect(asked) { open = asked != null; if (asked != null) { shown = asked; answered = false } }
    val current by rememberUpdatedState(asked)
    val dropped by rememberUpdatedState(cancel)
    val question = shown
    SwiftlySheet(open, { open = it }, question?.title.orEmpty(),
        listOfNotNull(question?.let { SwiftlySheetAction(it.symbol.orEmpty(), it.label, it.warns) { answered = true; answer(it) } }),
        note = question?.text?.takeIf { it.isNotEmpty() }, onGone = { if (!answered && current != null) dropped() })
}
