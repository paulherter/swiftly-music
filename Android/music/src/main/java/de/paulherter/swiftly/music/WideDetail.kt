package de.paulherter.swiftly.music

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlySkeletonBar
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPage
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPlayer
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** The measures of a page with a head on the tablet (iOS `WideMetric`). */
private object Detail {
    val top = SwiftlyTokens.Spacing.xl.dp
    val coverMost = 340.dp
    const val COVER_SHARE = 0.27f
    val headCover = 232.dp
    const val HEAD_SHARE = 0.3f
    /** Name, facts and buttons beside the picture need as much. */
    val headLeast = 200.dp
    val headGap = SwiftlyTokens.Spacing.gridRow.dp
    val headTitle = 30.sp
    val headLine = 34.sp

    /** Cover column to songs: 56, of which the rows bring one page margin themselves. */
    val columnGap = 56.dp - SwiftlyTokens.Spacing.pageWide.dp

    fun coverSide(page: Dp): Dp = minOf(coverMost, page * COVER_SHARE)
    fun headSide(page: Dp): Dp = minOf(headCover, maxOf(page * HEAD_SHARE, headLeast))

    @Composable fun room(): Dp = Wide.topRoom() + top
}

/** What stands at the head of such a page. [over]: a small line over the name. [names]: who each stand as a button in [line]. An artist's picture is [round]. */
class WideHead(val title: String, val line: String?, val facts: String, val over: String? = null, val round: Boolean = false, val onLine: (() -> Unit)? = null,
               val names: List<SleeveName> = emptyList(), val actions: @Composable () -> Unit, val picture: @Composable (Modifier) -> Unit)

/**
 * **A page with a head on the tablet** (iOS `WideDetailPage`): wider than high, picture, name and buttons stand still in a column on the
 * left while the list scrolls beside them; else they stand side by side over the list. Its ground stands still while the big player opens.
 */
@Composable
fun WideDetail(shell: Shell, head: WideHead, list: LazyListState, rows: LazyListScope.() -> Unit) = BoxWithConstraints(Modifier.fillMaxSize()) {
    val page = maxWidth - Theme.edgeSpacing * 2
    val room = Detail.room()
    val recedes = Modifier.fillMaxSize().swiftlyRecedesForPlayer().swiftlyRecedesForPage()
    val beside = maxWidth > maxHeight
    // The song's pane takes room from the page: a list at its top then keeps its first song there and pushes the head out of sight.
    FirstInSight(list, beside)
    if (beside) Row(recedes) {
        // A window too low for the column lets it scroll by itself.
        Column(Modifier.fillMaxHeight().verticalScroll(rememberScrollState()).padding(top = room, bottom = shell.clearance).padding(start = Theme.edgeSpacing).width(Detail.coverSide(page)),
               horizontalAlignment = Alignment.CenterHorizontally) {
            Picture(head, Detail.coverSide(page))
            Words(head, centred = true, Modifier.padding(top = Sleeve.coverGap))
        }
        LazyColumn(Modifier.weight(1f).fillMaxHeight().padding(start = Detail.columnGap), list, PaddingValues(top = room, bottom = shell.clearance), content = rows)
    } else LazyColumn(recedes, list, PaddingValues(top = room, bottom = shell.clearance)) {
        item("wide-head") {
            // Name and buttons end where the picture ends. The picture stays at the top: a long name lets them grow on below it.
            Row(Modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing).padding(bottom = Detail.headGap), Arrangement.spacedBy(Detail.headGap), Alignment.Top) {
                Picture(head, Detail.headSide(page))
                Words(head, centred = false, Modifier.weight(1f).heightIn(min = Detail.headSide(page)))
            }
        }
        rows()
    }
    WideTopFade(list.travel())
}

/** The picture with its corner and its fine edge; it lies in the page and throws no shadow. */
@Composable
private fun Picture(head: WideHead, side: Dp) {
    val shape = if (head.round) CircleShape else smoothRoundedShape(Sleeve.corner)
    head.picture(Modifier.size(side).clip(shape).border(Sleeve.edge, Color.White.copy(alpha = Sleeve.EDGE_ALPHA), shape))
}

/** [centred]: under the picture, else at the left beside it. */
@Composable
private fun Words(head: WideHead, centred: Boolean, modifier: Modifier) = Column(modifier.fillMaxWidth(), if (centred) Arrangement.Top else Arrangement.Bottom, if (centred) Alignment.CenterHorizontally else Alignment.Start) {
    val align = if (centred) TextAlign.Center else TextAlign.Start
    val quiet = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet, textAlign = align)
    val name = swiftlyText(SwiftlyTokens.TypeScale.titleSubpage).copy(color = Theme.font, textAlign = align)
    head.over?.takeIf { it.isNotEmpty() }?.let { BasicText(it, Modifier.padding(bottom = Sleeve.factGap), quiet, maxLines = 1, overflow = TextOverflow.Ellipsis) }
    BasicText(head.title, Modifier.asHeading(), if (centred) name else name.copy(fontSize = Detail.headTitle, lineHeight = Detail.headLine), maxLines = 2, overflow = TextOverflow.Ellipsis)
    head.line?.takeIf { it.isNotEmpty() }?.let { SleeveNames(it, head.names, head.onLine, swiftlyText(SwiftlyTokens.TypeScale.labelRow).copy(color = Theme.font), Modifier.padding(top = Sleeve.lineGap), centred) }
    if (head.facts.isNotEmpty()) BasicText(head.facts, Modifier.padding(top = Sleeve.factGap), quiet, maxLines = 2, overflow = TextOverflow.Ellipsis)
    Box(Modifier.padding(top = Sleeve.buttonGap)) { head.actions() }
}

/** The same page before its content came. */
@Composable
internal fun WideDetailSkeleton(round: Boolean) = BoxWithConstraints(Modifier.fillMaxSize().clearAndSetSemantics { contentDescription = translated("Lädt") }) {
    val page = maxWidth - Theme.edgeSpacing * 2
    val beside = maxWidth > maxHeight
    val side = if (beside) Detail.coverSide(page) else Detail.headSide(page)
    val room = Detail.room()
    val picture: @Composable () -> Unit = { SwiftlySkeleton(Modifier.size(side), if (round) side.value / 2 else Sleeve.corner.value) }
    val words: @Composable (Modifier) -> Unit = { modifier ->
        Column(modifier, Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), if (beside) Alignment.CenterHorizontally else Alignment.Start) {
            SwiftlySkeletonBar(minOf(190f, side.value), SwiftlyTokens.TypeScale.titleSubpage.size)
            SwiftlySkeletonBar(minOf(120f, side.value), SwiftlyTokens.TypeScale.captionDefault.size)
            SwiftlySkeleton(Modifier.padding(top = SwiftlyTokens.Spacing.sm.dp).fillMaxWidth().height(Theme.primaryHeight), SwiftlyTokens.Radius.button)
        }
    }
    if (beside) Row(Modifier.fillMaxSize().padding(top = room)) {
        Column(Modifier.padding(start = Theme.edgeSpacing).width(side)) { picture(); words(Modifier.padding(top = Sleeve.coverGap)) }
        RowsSkeleton(Modifier.weight(1f).padding(start = Detail.columnGap), song = true)
    } else Column(Modifier.fillMaxSize().padding(top = room)) {
        Row(Modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing).padding(bottom = Detail.headGap), Arrangement.spacedBy(Detail.headGap), Alignment.Bottom) { picture(); words(Modifier.weight(1f)) }
        RowsSkeleton(count = 5, song = true)
    }
}
