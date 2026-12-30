package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.LocalSwiftlyHaze
import de.paulherter.swiftly.design.parts.LocalSwiftlyTopVeilReach
import de.paulherter.swiftly.design.parts.SwiftlyBackButton
import de.paulherter.swiftly.design.parts.SwiftlyBackdropMode
import de.paulherter.swiftly.design.parts.SwiftlyHeaderCompact
import de.paulherter.swiftly.design.parts.SwiftlyHeaderMode
import de.paulherter.swiftly.design.parts.SwiftlyHeaderSurface
import de.paulherter.swiftly.design.parts.SwiftlyHeaderTitle
import de.paulherter.swiftly.design.parts.SwiftlyHeaderTitleStyle
import de.paulherter.swiftly.design.parts.SwiftlyPageBackdrop
import de.paulherter.swiftly.design.parts.SwiftlyPageHeader
import de.paulherter.swiftly.design.parts.rememberSwiftlyFling
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPage
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPlayer
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import dev.chrisbanes.haze.hazeSource
import dev.chrisbanes.haze.rememberHazeState

// The page frames of the Music app, as those of the player (`Android/phone` PageFrames.kt): the header and how content runs under its
// glass, the margins, the dock of a form.

/** How far a list has been pulled up, in dp and up to [far]. The header needs only the first of it. */
@Composable
fun LazyListState.travel(far: Float = de.paulherter.swiftly.music.far): () -> Float {
    val density = LocalDensity.current.density
    // The first item stays known until it has left the screen, also under the header.
    return { layoutInfo.visibleItemsInfo.firstOrNull()?.takeIf { it.index == 0 }?.let { (-it.offset / density).coerceIn(0f, far) } ?: if (firstVisibleItemIndex > 0) far else 0f }
}

private const val FAR = 120f
/** The tablet's title goes up as a whole, with what stands under it. */
private const val FAR_WIDE = 400f
internal val far: Float get() = if (Theme.windowWide.value) FAR_WIDE else FAR

/** The room around the head of a place's first page (iOS `PageHeader`). */
internal object TabHead {
    /** Under the title or the chips, before the content. */
    val contentGap = SwiftlyTokens.Spacing.sm.dp
    /** From the title's row to the chips under it. */
    val chips = (SwiftlyTokens.Spacing.sm + SwiftlyTokens.Spacing.md).dp
}

/** The page is the first of its place: its light and the snow follow the look. */
internal val LocalRootPage = compositionLocalOf { false }

/** **The first page of a place.** [content] gets the header's height as its top room and runs under the header, which blurs it. */
@Composable
fun TabPage(title: String, offset: () -> Float, trailing: @Composable () -> Unit = {}, below: @Composable () -> Unit = {},
            wideTitle: Boolean = true, content: @Composable (top: Dp) -> Unit) = Box(Modifier.fillMaxSize()) {
    val page = @Composable { top: Dp -> SnowBehind(); CompositionLocalProvider(LocalRootPage provides true) { content(top) } }
    // The tablet's row on top has the profile and the search already.
    if (Theme.windowWide.value) WideFrame(title.takeIf { wideTitle }, offset, below = below, content = page)
    else HeadedPage(page) { modifier ->
        // The veil hangs down over the chips by their height (iOS `PinnedHeader`): without it the rows of the list read through between them.
        val density = LocalDensity.current
        var chips by remember { mutableStateOf(0.dp) }
        CompositionLocalProvider(LocalSwiftlyTopVeilReach provides chips) {
        SwiftlyPageHeader(SwiftlyHeaderMode.Tab, leadingInset = Theme.edgeSpacing, trailingInset = Theme.edgeSpacing, modifier = modifier,
                          scrolled = offset(), compact = SwiftlyHeaderCompact(title), top = headerRoom(), trail = trailing, below = { Column(Modifier.onSizeChanged { size -> chips = with(density) { size.height.toDp() } }) { below() } }) { Box(Modifier.heightIn(min = SwiftlyTokens.Size.controlHeight.dp), contentAlignment = Alignment.CenterStart) { SwiftlyHeaderTitle(title) } }
        }
    }
    SnowFront()
}

/** **A page above a place**: the way back stays, the big title travels up with the content. [whole]: it covers the whole window, the tablet's row too. [wideBelow]: under the tablet's title. */
@Composable
fun SubPage(title: String, offset: () -> Float, back: () -> Unit, trailing: @Composable () -> Unit = {}, wideBelow: @Composable () -> Unit = {}, content: @Composable (top: Dp) -> Unit) {
    val place = LocalPlaceFrame.current
    if (place != null) PlacePage(place, title, offset, back, content)
    else if (Theme.windowWide.value) WideFrame(title, offset, trailing, below = wideBelow, content = content)
    else HeadedPage(content, travels = true) { modifier ->
        SwiftlyPageHeader(SwiftlyHeaderMode.Pushed, leadingInset = Theme.backInset, trailingInset = Theme.backInset, modifier = modifier, scrolled = offset(), stacked = true,
                          compact = SwiftlyHeaderCompact(title), top = headerRoom(), lead = { BackButton(back = back) }, trail = trailing) { SwiftlyHeaderTitle(title, SwiftlyHeaderTitleStyle.Subpage) }
    }
}

/** **A page of the tablet's profile**, in one of its two columns: a column's first page has its big title on the line of the X, one behind it the way back. */
@Composable
internal fun ColumnPage(title: String, first: Boolean, offset: () -> Float, back: () -> Unit, content: @Composable (top: Dp) -> Unit) = HeadedPage(content, travels = !first) { modifier ->
    if (first) SwiftlyPageHeader(SwiftlyHeaderMode.Tab, leadingInset = Theme.edgeSpacing, trailingInset = Theme.edgeSpacing, modifier = modifier, scrolled = offset(),
                                 compact = SwiftlyHeaderCompact(title), top = Theme.headerTop, bottom = SwiftlyTokens.Spacing.md.dp) { SwiftlyHeaderTitle(title) }
    else ColumnBack(title, offset, back, modifier)
}

/** The header of a page behind a column's first one; the X stands over its right end. */
@Composable
private fun ColumnBack(title: String, offset: () -> Float, back: () -> Unit, modifier: Modifier = Modifier) =
    SwiftlyPageHeader(SwiftlyHeaderMode.Pushed, leadingInset = Theme.backInset, trailingInset = Theme.backInset, modifier = modifier, scrolled = offset(), stacked = true,
                      compact = SwiftlyHeaderCompact(title), top = Theme.headerTop, lead = { BackButton(back = back) },
                      trail = { Box(Modifier.size(SwiftlyTokens.Size.controlHeight.dp)) }) { SwiftlyHeaderTitle(title, SwiftlyHeaderTitleStyle.Subpage) }

/** [travels]: the title goes up with the finger; the room it takes at rest stays the content's top. */
@Composable
internal fun HeadedPage(content: @Composable (top: Dp) -> Unit, travels: Boolean = false, header: @Composable (Modifier) -> Unit) {
    val haze = rememberHazeState()
    val density = LocalDensity.current
    var top by remember { mutableStateOf(0.dp) }
    Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().hazeSource(haze).background(Theme.reason)) { RecedingContent { if (top > 0.dp) content(top) } }
        CompositionLocalProvider(LocalSwiftlyHaze provides haze) {
            header(Modifier.onSizeChanged { size -> with(density) { size.height.toDp().let { top = if (travels) maxOf(top, it) else it } } })
        }
    }
}

/** Counts the parts of a page that step back by themselves. */
internal class Receding { var inner by mutableIntStateOf(0) }
internal val LocalReceding = compositionLocalOf<Receding?> { null }

/**
 * **What steps back while the big player opens**: the page's content, never its header, its picture of the profile or its ground. A page
 * with a light of its own ([CoverGlow]) lets that stand still too and sends only what lies on it back.
 */
@Composable
internal fun RecedingContent(content: @Composable () -> Unit) {
    val page = remember { Receding() }
    Box(Modifier.fillMaxSize().then(if (page.inner == 0) Modifier.swiftlyRecedesForPlayer().swiftlyRecedesForPage() else Modifier)) {
        CompositionLocalProvider(LocalReceding provides page, content = content)
    }
}

/** What the tablet's page gives the column at its right; 0 without one. Its ground goes on behind the column ([underColumn]). */
internal val LocalColumnRoom = compositionLocalOf { 0.dp }

/** As wide as the whole page, the room of the column too: for grounds and lights. */
@Composable
internal fun Modifier.underColumn(): Modifier {
    val room = LocalColumnRoom.current
    return if (room == 0.dp) this else layout { measurable, constraints ->
        val placed = measurable.measure(constraints.copy(maxWidth = constraints.maxWidth + room.roundToPx()))
        layout(constraints.maxWidth, placed.height) { placed.place(0, 0) }
    }
}

/** The way back in its round button. */
@Composable
fun BackButton(modifier: Modifier = Modifier, surface: SwiftlyHeaderSurface = SwiftlyHeaderSurface.Glass, back: () -> Unit) =
    SwiftlyBackButton(slot(Glyph.AngleLeft, 20f), translated("Zurück"), modifier, surface, back)

/** How wide the room of a wide form is; null on the phone. */
internal val LocalFormRoom = compositionLocalOf<Dp?> { null }

/** The title of a form that stands in the tablet's profile instead of over the whole window. */
internal val LocalFormTitle = compositionLocalOf<String?> { null }

/** **A form**: the glow on top, the block at one height on every page, the buttons in [dock] at the bottom, above the keyboard. */
@Composable
fun FormPage(back: (() -> Unit)?, dock: @Composable ColumnScope.() -> Unit = {}, content: @Composable ColumnScope.() -> Unit) {
    val spacing = SwiftlyTokens.Spacing
    val block = Modifier.padding(horizontal = Theme.edgeSpacing).widthIn(max = Theme.formWidth).fillMaxWidth()
    // The form is a whole screen: it takes every touch itself.
    BoxWithConstraints(Modifier.fillMaxSize().background(Theme.reason).pointerInput(Unit) { detectTapGestures { } }) {
        val title = LocalFormTitle.current
        val wide = title != null || maxWidth >= SwiftlyTokens.Size.readWidth.dp
        val room = maxWidth.takeIf { wide }
        SwiftlyPageBackdrop(SwiftlyBackdropMode.Home, Modifier.align(Alignment.TopCenter), glow = formGlow(SignInGlow))
        Column(Modifier.fillMaxSize().imePadding(), horizontalAlignment = Alignment.CenterHorizontally) {
            if (title != null && back != null) ColumnBack(title, { 0f }, back)
            else Box(Modifier.fillMaxWidth().padding(top = statusBar()).padding(horizontal = Theme.backInset)) {
                if (back != null) BackButton(surface = SwiftlyHeaderSurface.Bare, back = back) else Box(Modifier.size(SwiftlyTokens.Size.controlHeight.dp))
            }
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                val height = maxHeight
                Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState(), flingBehavior = rememberSwiftlyFling()), contentAlignment = Alignment.TopCenter) {
                    Column(
                        block.heightIn(min = height).padding(top = if (title != null) ColumnFormTop else if (wide) WideFormTop else spacing.sm.dp, bottom = spacing.xl.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        CompositionLocalProvider(LocalFormRoom provides room, content = { content() })
                        // Wide: the buttons belong to the block, right under it.
                        if (wide) Column(Modifier.fillMaxWidth().padding(top = spacing.xl.dp), Arrangement.spacedBy(spacing.xs.dp)) { dock() }
                    }
                }
            }
            if (!wide) Column(block.navigationBarsPadding().padding(bottom = spacing.md.dp), Arrangement.spacedBy(spacing.xs.dp)) { dock() }
        }
    }
}

/** The sign-in's stronger glow, as on the player's welcome. */
internal const val SignInGlow = 0.32f
private val WideFormTop = 96.dp
/** Under the profile's own title: the form's title stands 339 from the window's top (iOS `SignInWide.columnTop`). */
private val ColumnFormTop = 44.dp
