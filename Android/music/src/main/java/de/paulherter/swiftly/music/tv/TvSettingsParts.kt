package de.paulherter.swiftly.music.tv

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.parts.SwiftlyDevice
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.SwiftlySwitchGlyph
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.core.AccountRow
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

// The parts of the settings on the TV (`MusicTVSettingsParts.swift`): the group, its rows, the list over a row, the question.

/** The measures of the settings, the numbers of `MusicTVSettingsSpec` and of the Player's columns. */
internal object TvSettingsSpec {
    /** The page follows the focus of the left column after this rest. */
    const val REST_MS = 200L
    val left = 560.dp
    val rightStart = TvSpec.edge + left + SwiftlyTokens.TV.Spacing.settingsColumns.dp
    val right = TvSpec.screenWidth - TvSpec.edge - rightStart
    const val resting = 0.5f
    /** So much stays free over the focused row that the title of the first group comes back with it. */
    val scrollTop = 180.dp

    val row = SwiftlyTokens.TV.Size.rowHeight.dp
    val rowInset = 26.dp
    val rowMark = 52.dp
    val rowGap = 28.dp
    val rowPadV = SwiftlyTokens.Spacing.rowPadV.dp
    /** A glyph is as large as the title beside it, in its wider column. */
    val rowGlyph = 30.dp
    val rowUnder = 8.dp
    val rowValueGap = 12.dp
    val rowEnd = 24.dp
    val rowArrow = 16.dp
    val rowRing = 28.dp
    val face = 60.dp
    val groupTitleGap = 20.dp
    val hairline = 1.dp
    /** The rows lie this far inside their box, so their round focus surface follows the box's corner. */
    val groupEdge = SwiftlyTvLook.groupEdge.dp

    // The list over its row
    val listWidth = 420.dp
    val listInset = 12.dp
    val listMargin = 40.dp
    val listCheck = SwiftlyTokens.TypeScale.headingCategory.size.dp

    // The question
    val questionWidth = 800.dp
    val questionHeight = 252.dp
    val questionLift = 18.dp
    val answer = 340.dp
    const val scrim = 0.6f

    // Eigene Header
    val formTop = 120.dp
    val pairGap = 52.dp
    val buttonGap = 44.dp
    val halfGap = 20.dp
    val half = (TvFormSpec.column - halfGap) / 2
    val removeReach = 90.dp

    // The page with a code
    val code = 360.dp
    val codeInset = 12.dp
    val codeCorner = 20.dp
    val codeText = 1100.dp
}

private val rowShape = smoothRoundedShape(SwiftlyTvLook.row.dp)
private val groupShape = smoothRoundedShape(SwiftlyTvLook.group.dp)
private val cardShape = smoothRoundedShape(SwiftlyTvLook.card.dp)

/** A block of rows, with its title over it. */
@Composable
internal fun TvSetGroup(title: String? = null, rows: @Composable ColumnScope.() -> Unit) = Column(Modifier.fillMaxWidth()) {
    if (title != null) BasicText(title, Modifier.padding(bottom = TvSettingsSpec.groupTitleGap).asHeading(), tvText(GROUP_SIZE, TypeWeight.Bold).copy(letterSpacing = GROUP_TRACKING.sp), maxLines = 1, overflow = TextOverflow.Ellipsis)
    Column(Modifier.fillMaxWidth().background(Theme.groupsArea, groupShape).padding(TvSettingsSpec.groupEdge), content = rows)
}

private const val GROUP_SIZE = 44f
private const val GROUP_TRACKING = -0.4f
private const val ROW_SIZE = 30f
private const val UNDER_SIZE = 24f
private const val LINE_SIZE = 28f
private const val BUTTON_SIZE = 30f

/** The words of a row, of its value and of the entries of a list: one weight in every state. */
internal val tvRowText: TextStyle @Composable get() = tvText(ROW_SIZE, TypeWeight.Medium)

/**
 * **One line of the settings**: picture or glyph, words, and at the end a value, a switch ([isOn]) or a glyph. White under the focus, and then
 * everything on it is dark. [held]: its list or question is open, so it stays white. [marked]: the remote is in its page beside it.
 */
@Composable
internal fun TvSetRow(places: TvPlaces, key: Any, title: String, modifier: Modifier = Modifier, glyph: Glyph? = null, under: String? = null, value: String? = null, end: Glyph? = null, isOn: Boolean? = null, selected: Boolean? = null,
                      marked: Boolean = false, held: Boolean = false, busy: Boolean = false, first: Boolean = false, lines: Int = 2, face: (@Composable () -> Unit)? = null, action: () -> Unit) =
    TvPress(places, key, action, modifier.fillMaxWidth(), value = isOn?.let { translated(if (it) "An" else "Aus") }, on = selected, scale = 1f) { focused ->
        val lit = focused || held
        val ink = if (lit) Theme.reason else Theme.fontText
        val quiet = if (lit) Theme.reason else Theme.fontQuiet
        val lead = if (face != null) TvSettingsSpec.face + TvSettingsSpec.rowGap else if (glyph != null) TvSettingsSpec.rowMark + TvSettingsSpec.rowGap else 0.dp
        Row(Modifier.fillMaxWidth().heightIn(min = TvSettingsSpec.row)
                .then(if (lit) Modifier.background(FocusWhite, rowShape) else if (marked) Modifier.background(White.copy(alpha = SwiftlyTvLook.coverGlass), rowShape) else Modifier.hairline(!first, lead))
                .padding(horizontal = TvSettingsSpec.rowInset, vertical = TvSettingsSpec.rowPadV),
            Arrangement.spacedBy(TvSettingsSpec.rowGap), Alignment.CenterVertically) {
            if (face != null) face() else if (glyph != null) Box(Modifier.width(TvSettingsSpec.rowMark), contentAlignment = Alignment.Center) { Symbol(glyph, TvSettingsSpec.rowGlyph, color = ink) }
            TvRowEnds(Modifier.weight(1f), words = {
                Column(verticalArrangement = Arrangement.spacedBy(TvSettingsSpec.rowUnder)) {
                    BasicText(title, style = tvRowText.copy(color = ink), maxLines = lines, overflow = TextOverflow.Ellipsis)
                    if (!under.isNullOrEmpty()) BasicText(under, style = tvText(UNDER_SIZE).copy(color = if (lit) Theme.reason else Theme.fontVeryQuiet), maxLines = lines, overflow = TextOverflow.Ellipsis)
                }
            }, value = { if (!busy && !value.isNullOrEmpty()) BasicText(value, style = tvRowText.copy(color = quiet), maxLines = 1, softWrap = false) }) {
                if (busy) SwiftlySpinner(color = quiet, diameter = TvSettingsSpec.rowRing.value)
                if (isOn != null) SwiftlySwitchGlyph(isOn, Theme.accent, size = SwiftlyDevice.Tv, focused = lit)
                // The arrow is half as wide as the room of a glyph; the words get the rest.
                if (end == Glyph.AngleRight) Box(Modifier.width(TvSettingsSpec.rowArrow), contentAlignment = Alignment.Center) { Symbol(end, TvSettingsSpec.rowEnd, color = quiet) }
                else if (end != null) Symbol(end, TvSettingsSpec.rowEnd, color = quiet)
            }
        }
    }

/** Words at the start, value and [mark] at the end. **A value that does not fit beside the whole title is left out**: the page behind the row shows it. */
@Composable
private fun TvRowEnds(modifier: Modifier, words: @Composable () -> Unit, value: @Composable () -> Unit, mark: @Composable () -> Unit) = Layout(listOf(words, value, mark), modifier) { parts, room ->
    val loose = Constraints(maxWidth = room.maxWidth)
    val near = TvSettingsSpec.rowValueGap.roundToPx()
    val apart = TvSettingsSpec.rowGap.roundToPx()
    val marks = parts[2].map { it.measure(loose) }
    val marksWidth = marks.sumOf { it.width }
    val title = parts[0].single()
    val shown = parts[1].firstOrNull()?.takeIf { text ->
        val end = text.maxIntrinsicWidth(Constraints.Infinity) + if (marks.isEmpty()) 0 else near + marksWidth
        title.maxIntrinsicWidth(Constraints.Infinity) + apart + end <= room.maxWidth
    }?.measure(loose)
    val end = marksWidth + (shown?.width ?: 0) + if (marks.isNotEmpty() && shown != null) near else 0
    val lines = title.measure(Constraints(maxWidth = (room.maxWidth - end - if (end > 0) apart else 0).coerceAtLeast(0)))
    val height = maxOf(lines.height, shown?.height ?: 0, marks.maxOfOrNull { it.height } ?: 0)
    layout(room.maxWidth, height) {
        lines.placeRelative(0, (height - lines.height) / 2)
        var x = room.maxWidth - end
        shown?.let { it.placeRelative(x, (height - it.height) / 2); x += it.width + near }
        for (one in marks) { one.placeRelative(x, (height - one.height) / 2); x += one.width }
    }
}

/** The line between two rows, from where the words begin to the end of the row. */
private fun Modifier.hairline(shows: Boolean, lead: Dp): Modifier = if (!shows) this else drawBehind {
    val from = (TvSettingsSpec.rowInset + lead).toPx()
    drawRect(Theme.line, Offset(from, 0f), Size(size.width - from, TvSettingsSpec.hairline.toPx()))
}

/** The grey button of a full page, as wide as its word (`.tv()`). */
@Composable
internal fun TvPlainButton(places: TvPlaces, key: Any, title: String, modifier: Modifier = Modifier, action: () -> Unit) = TvPress(places, key, action, modifier, label = title, gives = true) { focused ->
    Box(Modifier.height(TvSpec.lowHeight).tvSurface(focused, false, smoothRoundedShape(SwiftlyTvLook.button.dp)).padding(horizontal = SwiftlyTokens.TV.Spacing.rowPadH.dp), contentAlignment = Alignment.Center) {
        BasicText(title, style = tvText(BUTTON_SIZE, TypeWeight.Semibold).copy(color = tvInk(focused)), maxLines = 1, softWrap = false)
    }
}

// The list over its row

/** The values of a row. [spot] is the row that opened it, [chosen] the value it has. */
internal class TvSettingsChoice(val spot: Any, val names: List<String>, val chosen: Int, val pick: (Int) -> Unit)

/** Where the list begins, so that the chosen value lies on its row; near the edge of the screen it moves in. All in one unit. */
internal fun tvListTop(rowTop: Float, chosen: Int, count: Int, row: Float, inset: Float, margin: Float, screen: Float): Float =
    (rowTop - inset - chosen * row).coerceAtMost(screen - margin - count * row - 2 * inset).coerceAtLeast(margin)

private data class TvChoicePlace(val at: Int)

/** **A list unfolds over the row that opened it**: the chosen value lies on the row and holds the focus. Back closes it without a change. */
@Composable
internal fun TvSettingsChoiceLayer(desk: TvSettingsDesk, front: Boolean) = TvSettingsLayer(desk.choice, front, { desk.choice = null }) { choice ->
    val density = LocalDensity.current.density
    val top = tvListTop((desk.tops[choice.spot] ?: 0f) / density, choice.chosen, choice.names.size, TvSettingsSpec.row.value, TvSettingsSpec.listInset.value, TvSettingsSpec.listMargin.value, TvSpec.screenHeight.value)
    val places = remember { TvPlaces() }
    TvHolds(places, TvChoicePlace(choice.chosen))
    Column(Modifier.offset(x = TvSpec.screenWidth - TvSpec.edge - TvSettingsSpec.listWidth, y = top.dp).width(TvSettingsSpec.listWidth).heightIn(max = TvSpec.screenHeight - TvSettingsSpec.listMargin * 2)
               .background(Theme.area, cardShape).padding(TvSettingsSpec.listInset).verticalScroll(rememberScrollState())) {
        choice.names.forEachIndexed { at, name -> ChoiceRow(places, at, name, at == choice.chosen) { desk.choice = null; if (at != choice.chosen) choice.pick(at) } }
    }
}

/** One value: the place of the check is always kept, so no word moves. What is not chosen steps back. */
@Composable
private fun ChoiceRow(places: TvPlaces, at: Int, name: String, chosen: Boolean, action: () -> Unit) = TvPress(places, TvChoicePlace(at), action, Modifier.fillMaxWidth(), on = chosen, scale = 1f) { focused ->
    val ink = if (focused) Theme.reason else if (chosen) Theme.fontText else Theme.fontQuiet
    Row(Modifier.fillMaxWidth().height(TvSettingsSpec.row).then(if (focused) Modifier.background(FocusWhite, rowShape) else Modifier.hairline(at > 0, TvSettingsSpec.rowMark + TvSettingsSpec.rowGap)).padding(horizontal = TvSettingsSpec.rowInset),
        Arrangement.spacedBy(TvSettingsSpec.rowGap), Alignment.CenterVertically) {
        Box(Modifier.width(TvSettingsSpec.rowMark), contentAlignment = Alignment.Center) { if (chosen) Symbol(Glyph.Checkmark, TvSettingsSpec.listCheck, color = ink) }
        BasicText(name, Modifier.weight(1f), tvRowText.copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** What lies over the page: it comes at once, so the focus is in it, and fades away. [thing] null: nothing. */
@Composable
internal fun <T : Any> TvSettingsLayer(thing: T?, front: Boolean, close: (() -> Unit)?, content: @Composable (T) -> Unit) {
    var last by remember { mutableStateOf<T?>(null) }
    if (thing != null) last = thing
    val share by animateFloatAsState(if (thing != null) 1f else 0f, Motion.change(), label = "layer")
    val shown = last ?: return
    if (thing == null && share == 0f) return
    key(shown) {
        if (close != null) BackHandler(front && thing != null, close)
        TvFront(front && thing == shown) { Box(Modifier.fillMaxSize().graphicsLayer { alpha = share }) { content(shown) } }
    }
}

// The question

private enum class TvSettingsAnswer { No, Yes }

/** "Von „Zuhause“ abmelden?" over the page. */
@Composable
internal fun TvSettingsQuestionLayer(account: AccountRow?, front: Boolean, no: () -> Unit, yes: (AccountRow) -> Unit) = TvSettingsLayer(account, front, no) { goes ->
    TvQuestionCard(translated("Von „%s“ abmelden?", goes.serverName), translated("Die Warteschlange geht dabei verloren."), translated("Abmelden"), no) { yes(goes) }
}

/** A question with two answers over the dimmed page. The focus begins on "Abbrechen"; back means the same. */
@Composable
internal fun TvQuestionCard(title: String, text: String, answer: String, no: () -> Unit, yes: () -> Unit) {
    val places = remember { TvPlaces() }
    TvHolds(places, TvSettingsAnswer.No)
    Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = TvSettingsSpec.scrim)), contentAlignment = Alignment.Center) {
        Column(Modifier.offset(y = -TvSettingsSpec.questionLift).width(TvSettingsSpec.questionWidth).heightIn(min = TvSettingsSpec.questionHeight).background(Theme.area, cardShape).padding(SwiftlyTokens.TV.Spacing.xl.dp),
               horizontalAlignment = Alignment.CenterHorizontally) {
            BasicText(title, Modifier.asHeading(), TvType.statusTitle.copy(textAlign = TextAlign.Center))
            BasicText(text, Modifier.padding(top = SwiftlyTokens.TV.Spacing.sm.dp), tvText(LINE_SIZE).copy(color = Theme.fontQuiet, textAlign = TextAlign.Center))
            Spacer(Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.md.dp)) {
                TvFormButton(places, TvSettingsAnswer.No, translated("Abbrechen"), width = TvSettingsSpec.answer, action = no)
                TvFormButton(places, TvSettingsAnswer.Yes, answer, width = TvSettingsSpec.answer, action = yes)
            }
        }
    }
}
