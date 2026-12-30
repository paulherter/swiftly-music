package de.paulherter.swiftly.music

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.LocalSwiftlyGlyphSize
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlySkeletonBar
import de.paulherter.swiftly.design.parts.SwiftlyStatusAction
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.parts.SwiftlyStatusPage
import de.paulherter.swiftly.design.parts.SwiftlyTitleActionField
import de.paulherter.swiftly.design.parts.SwiftlyTitleActionRow
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.DownloadState
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

// What the pages of an album, a playlist, a mix and an artist have in common (iOS `MusicContentPage`): the head with its ground, play and
// the row of actions, what stands there while it loads or when it did not come.

/** The sizes of the cover on top of a content page (iOS `SleeveMetric`). */
object Sleeve {
    val cover = 264.dp
    val corner = SwiftlyTokens.Radius.tile.dp
    /** The back button with its margin and a gap, kept free on both sides of the cover on a narrow phone. */
    val besideBack = 69.dp
    /** The sound glyph's share of a missing cover. */
    const val GLYPH_SHARE = 1f / 3
    val coverGap = 20.dp
    val lineGap = 3.dp
    val factGap = 4.dp
    val buttonGap = 17.dp
    val under = 6.dp
    /** The small line over a name stands a little nearer to the cover. */
    val overRise = 2.dp
    val ground = 640.dp
    val shadow = 24.dp
    val shadowDrop = 12.dp
    const val SHADOW_ALPHA = 0.45f
    /** The fine edge that keeps a dark cover from melting into the page (iOS `musicCoverEdge`). */
    val edge = 0.5.dp
    const val EDGE_ALPHA = 0.08f

    /** The cover's side on the phone. */
    @Composable fun side(): Dp = minOf(cover, LocalConfiguration.current.screenWidthDp.dp - besideBack * 2)
    /** The glyph of a missing cover: in proportion on the phone, one size on the tablet. */
    @Composable fun glyph(): Dp = if (Theme.windowWide.value) 72.dp else side() * GLYPH_SHARE
}

/** The shadow the cover on top of a page throws (iOS `AlbumSleeve`): drawn once, behind the picture. */
private fun Modifier.sleeveShadow(round: Boolean) = drawWithCache {
    val inset = 1.dp.toPx()   // the caster hides under the cover
    val corner = if (round) size.minDimension / 2 else Sleeve.corner.toPx()
    val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
        color = SwiftlyTokens.Colors.baseBlack.color.toArgb()
        // A shadow layer's radius is wider than the soft edge it draws: edge = 0.57735 x radius + 0.5.
        setShadowLayer((Sleeve.shadow.toPx() - 0.5f) / 0.57735f, 0f, Sleeve.shadowDrop.toPx(), SwiftlyTokens.Colors.baseBlack.color.copy(alpha = Sleeve.SHADOW_ALPHA).toArgb())
    }
    onDrawBehind { drawIntoCanvas { it.nativeCanvas.drawRoundRect(inset, inset, size.width - inset, size.height - inset, corner, corner, paint) } }
}

/** One action under the white button of a sleeve; fewer than four stand in the middle in this width (iOS `PageMetric.action`). */
private val ActionWidth = 91.5.dp
private val LocalSleeve = compositionLocalOf { false }

/** The cover in the middle ([round]: an artist's picture), [over], title, line and facts under it, then play and the actions: the head of every page on the phone. [names]: the artists in [line], each of whom opens their own page. */
@Composable
fun SleeveHead(title: String, line: String?, facts: String, actions: @Composable () -> Unit, onLine: (() -> Unit)? = null, over: String? = null, round: Boolean = false, names: List<SleeveName> = emptyList(), cover: @Composable (Modifier) -> Unit) {
    val centred = TextAlign.Center
    Column(Modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing), horizontalAlignment = Alignment.CenterHorizontally) {
        val shape = if (round) CircleShape else smoothRoundedShape(Sleeve.corner)
        cover(Modifier.size(Sleeve.side()).sleeveShadow(round).clip(shape).border(Sleeve.edge, Color.White.copy(alpha = Sleeve.EDGE_ALPHA), shape))
        over?.let {
            BasicText(it, Modifier.padding(top = Sleeve.coverGap - Sleeve.overRise), swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet, textAlign = centred), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        BasicText(title, Modifier.padding(top = if (over == null) Sleeve.coverGap else Sleeve.lineGap).titleFoot().asHeading(), swiftlyText(SwiftlyTokens.TypeScale.titleSubpage).copy(color = Theme.font, textAlign = centred),
                  maxLines = 2, overflow = TextOverflow.Ellipsis)
        line?.takeIf { it.isNotEmpty() }?.let { SleeveNames(it, names, onLine, swiftlyText(SwiftlyTokens.TypeScale.labelRow).copy(color = Theme.font), Modifier.padding(top = Sleeve.lineGap)) }
        // The line keeps its room without facts, so the button stands at one height.
        BasicText(facts.ifEmpty { " " }, Modifier.then(if (facts.isEmpty()) Modifier.clearAndSetSemantics { } else Modifier).padding(top = if (line.isNullOrEmpty()) Sleeve.lineGap else Sleeve.factGap), swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet, textAlign = centred), maxLines = 2, overflow = TextOverflow.Ellipsis)
        Box(Modifier.padding(top = Sleeve.buttonGap)) { CompositionLocalProvider(LocalSleeve provides true, content = actions) }
    }
}

/** Play over the row of actions. */
@Composable
fun PageActions(playLabel: String, play: () -> Unit, fields: List<SwiftlyTitleActionField>) =
    Column(Modifier.widthIn(max = Theme.formWidth).fillMaxWidth().padding(bottom = (if (LocalSleeve.current) SwiftlyTokens.Spacing.sm else SwiftlyTokens.Spacing.md).dp)) {
        SwiftlyButton(playLabel, SwiftlyButtonStyle(SwiftlyButtonMode.Play, look = ButtonLook), play, Modifier.fillMaxWidth(), glyph = slot(Glyph.Play))
        // At large text sizes they need the whole width; three stay in one row there, the third would stand alone.
        val middle = LocalSleeve.current && fields.size < 4 && LocalDensity.current.fontScale < 1.5f
        val look = ButtonLook
        SwiftlyTitleActionRow(fields, { on, open -> SwiftlyButtonStyle(SwiftlyButtonMode.IconColumn, tinted = on, open = open, look = look) },
                              Modifier.padding(top = (if (LocalSleeve.current) SwiftlyTokens.Spacing.actionGap else SwiftlyTokens.Spacing.sm).dp).then(if (middle) Modifier.align(Alignment.CenterHorizontally).width(ActionWidth * fields.size) else Modifier),
                              across = if (fields.size == 3) 3 else 2)
    }

fun shuffleField(label: String, run: () -> Unit) = SwiftlyTitleActionField(slot(Glyph.Shuffle), label, translated("Zufall"), action = run)
/** Into the library and out again: a plus that becomes a tick ("Merken"). */
fun heartField(on: Boolean, run: () -> Unit) =
    SwiftlyTitleActionField(slot(if (on) Glyph.Checkmark else Glyph.Plus), translated("Merken (Musik)"), translated("Merken (Musik)"), selected = on, action = run)
fun moreField(run: () -> Unit) = SwiftlyTitleActionField(slot(Glyph.More), translated("Mehr"), translated("Mehr"), action = run)

/** Loads at once; what is there or on its way is given up only after a question. */
fun MusicSession.downloadField(state: DownloadState, loadLabel: String, removeLabel: String, load: () -> Unit, unload: () -> Unit): SwiftlyTitleActionField {
    val loaded = state is DownloadState.Loaded
    val loads = state is DownloadState.Loading || state is DownloadState.Waiting
    return SwiftlyTitleActionField(if (loads) ({ LoadingGlyph(state) }) else slot(if (loaded) Glyph.LoadCircleFilled else Glyph.TrayArrowDown), if (loaded || loads) removeLabel else loadLabel, state.buttonWord, selected = loaded) {
        // The phone's sheet also says what stays; the tablet's window has only the question.
        val note = if (loaded && !Theme.windowWide.value) translated("Die Songs verschwinden von diesem Gerät. Auf dem Server bleibt alles.") else null
        if (loaded || loads) question = Question(translated(if (loaded) "Download entfernen?" else "Download stoppen?"), note, translated(if (loaded) "Entfernen" else "Stoppen"),
                                                 if (loaded) "trash" else "stop.circle", warns = loaded, run = unload) else load()
    }
}

/** How far it is; on the tablet around the cross that stops it (iOS `PageActions.ring`). */
@Composable
private fun LoadingGlyph(state: DownloadState) = Box(Modifier.size(LocalSwiftlyGlyphSize.current.dp), contentAlignment = Alignment.Center) {
    if (Theme.windowWide.value) { DownloadRing(state, 32.dp); Symbol(Glyph.Cross, 12.dp) }
    else DownloadRing(state, LocalSwiftlyGlyphSize.current.dp)
}

private val DownloadState.buttonWord: String
    get() = when (this) {
        is DownloadState.Loaded -> translated("Geladen")
        is DownloadState.Loading -> translated("%d von %d", done.toLong(), total.toLong())
        else -> translated("Laden")
    }

/** The cover's own ground behind the top of the page; with [list] it goes up with the content and runs out into the page's ground. */
@Composable
fun CoverPageGround(covers: Covers, cover: String?, list: LazyListState?, near: List<String> = emptyList()) {
    val ground = rememberCoverGround(covers, cover, near) ?: return
    Box(Modifier.underColumn().fillMaxWidth().height(Sleeve.ground).goesWith(list)) {
        Image(ground, null, Modifier.fillMaxSize(), contentScale = ContentScale.FillBounds)
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(
            0f to Theme.reason.copy(alpha = 0.10f), 0.35f to Theme.reason.copy(alpha = 0.25f), 0.75f to Theme.reason.copy(alpha = 0.82f), 1f to Theme.reason)))
    }
}

/** A ground that goes up with the content of [list]. */
private fun Modifier.goesWith(list: LazyListState?) = graphicsLayer {
    if (list == null) return@graphicsLayer
    val first = list.layoutInfo.visibleItemsInfo.firstOrNull()
    // Past the head only songs follow, all of one height; by then hardly anything of the ground is left.
    val gone = if (list.firstVisibleItemIndex == 0) 0f else HEAD_SHARE * size.height + (list.firstVisibleItemIndex - 1) * (first?.size ?: 0)
    translationY = -(gone + list.firstVisibleItemScrollOffset)
}

/** The ground of Lieblingssongs on the phone (iOS `PageMetric.heartStops`). */
@Composable
fun HeartSleeveGround(list: LazyListState) = Box(Modifier.fillMaxWidth().height(Sleeve.ground).goesWith(list).background(
    Brush.verticalGradient(0f to HeartColors[0], 0.35f to Color(0xFF174B50), 1f to Theme.reason)))

/** The ground of Lieblingssongs on the tablet, behind the whole page (iOS `WideGround` `.heart`). */
@Composable
internal fun HeartPageGround() = Box(Modifier.underColumn().fillMaxSize().background(Brush.verticalGradient(
    *listOf(0f to 0.18f, 0.2f to 0.42f, 0.48f to 0.9f, 0.62f to 1f, 1f to 1f).map { (at, dark) -> at to lerp(HeartColors[0], Theme.reason, dark) }.toTypedArray())))

/** The head takes about this share of the ground's height. */
private const val HEAD_SHARE = 0.75f

/** The way back over a page without a header of its own, and what stands at its right. */
@Composable
fun BoxScope.PageCorner(shell: Shell, trailing: @Composable () -> Unit = {}) =
    Row(Modifier.align(Alignment.TopStart).fillMaxWidth().padding(top = if (shell.wide) Wide.topRoom() else statusBar()).padding(horizontal = Theme.backInset)) {
        if (!shell.wide) BackButton { shell.back() }
        Box(Modifier.weight(1f))
        trailing()
    }

@Composable
fun PageFailed(title: String, message: String, retryLabel: String, retry: () -> Unit) = SwiftlyStatusPage(
    SwiftlyStatusMode.Error, symbol = slot(Glyph.WlanFrom), title = title, text = message, primary = SwiftlyStatusAction(retryLabel, perform = retry))

/** The page before its content came. [round]: an artist's; [over]: a mix has a small line over its name; [fields]: how many actions will stand under the button; [rows]: what the phone's list will look like. */
@Composable
fun ContentSkeleton(wide: Boolean, round: Boolean = false, over: Boolean = false, line: Boolean = true, fields: Int = 4, rows: @Composable () -> Unit = { RowsSkeleton(count = 5, song = true) }) =
    if (wide) WideDetailSkeleton(round) else PhoneSkeleton(round, over, line, fields, rows)

@Composable
private fun PhoneSkeleton(round: Boolean, over: Boolean, line: Boolean, fields: Int, rows: @Composable () -> Unit) {
    val said = translated("Lädt")
    val side = Sleeve.side()
    Column(Modifier.fillMaxSize().clearAndSetSemantics { contentDescription = said }, horizontalAlignment = Alignment.CenterHorizontally) {
        SwiftlySkeleton(Modifier.padding(top = statusBar() + Sleeve.under).size(side), if (round) side.value / 2 else Sleeve.corner.value, Theme.area)
        Column(Modifier.padding(top = Sleeve.coverGap), horizontalAlignment = Alignment.CenterHorizontally) {
            // Every line in the height its text will have.
            if (over) LineShape(80f, 12f, 16.dp)
            LineShape(190f, 26f, 32.dp)
            if (line) LineShape(110f, 16f, 21.dp)
            LineShape(160f, 12f, 16.dp)
        }
        SwiftlySkeleton(Modifier.padding(horizontal = Theme.edgeSpacing).widthIn(max = Theme.formWidth).fillMaxWidth().padding(top = Sleeve.buttonGap).height(Theme.primaryHeight), SwiftlyTokens.Radius.button, Theme.area)
        Row(Modifier.padding(vertical = SwiftlyTokens.Spacing.sm.dp).then(if (fields < 4) Modifier.width(ActionWidth * fields) else Modifier.padding(horizontal = Theme.edgeSpacing).fillMaxWidth()).height(Theme.primaryHeight),
            verticalAlignment = Alignment.CenterVertically) {
            repeat(fields) {
                Column(Modifier.weight(1f), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), Alignment.CenterHorizontally) {
                    SwiftlySkeleton(Modifier.size(ActionGlyph), ActionGlyph.value / 2, Theme.area)
                    SwiftlySkeletonBar(46f, 10f, Theme.area)
                }
            }
        }
        rows()
    }
}

private val ActionGlyph = 20.dp

@Composable
private fun LineShape(width: Float, height: Float, room: Dp) = Box(Modifier.padding(bottom = Sleeve.lineGap).height(room), contentAlignment = Alignment.Center) { SwiftlySkeletonBar(width, height, Theme.area) }

/** An album's songs before they came. */
@Composable
internal fun TracksSkeleton() = Column(Modifier.fillMaxWidth()) {
    for (width in listOf(150f, 180f, 210f, 150f)) Row(Modifier.fillMaxWidth().height(TrackMetric.row).padding(start = Theme.edgeSpacing + TrackMetric.number + TrackMetric.gap, end = SwiftlyTokens.Size.controlHeight.dp + SwiftlyTokens.Spacing.md.dp),
                                                      Arrangement.SpaceBetween, Alignment.CenterVertically) {
        SwiftlySkeletonBar(width, 18f, Theme.area)
        SwiftlySkeletonBar(28f, 14f, Theme.area)
    }
}
