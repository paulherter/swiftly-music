package de.paulherter.swiftly.music

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyDevice
import de.paulherter.swiftly.design.parts.SwiftlyPressMenuShape
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlySkeletonBar
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.SwiftlyStatusAction
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.parts.SwiftlyStatusPage
import de.paulherter.swiftly.design.parts.SwiftlyStatusPlacement
import de.paulherter.swiftly.design.parts.SwiftlyToast
import de.paulherter.swiftly.design.parts.SwiftlyToastAction
import de.paulherter.swiftly.design.parts.SwiftlyToastRules
import de.paulherter.swiftly.design.parts.swiftlyPressMenu
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.DownloadState
import de.paulherter.swiftly.music.core.EntityKind
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.music.core.ImageUrls
import de.paulherter.swiftly.music.core.ListEnd
import de.paulherter.swiftly.music.core.SongRow
import de.paulherter.swiftly.music.tv.showsFour
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay

/** The rows of the lists (iOS `LibraryMetric`). */
object Rows {
    val entityCover = 56.dp
    val entityHeight = 72.dp
    val songCover = 48.dp
    val songHeight = 64.dp
}

/** A cover with a title and one line, as every list has them. [song]: the lower row of a song. */
@Composable
fun EntityLine(title: String, line: String?, modifier: Modifier = Modifier, song: Boolean = false, downloaded: Boolean = false, playing: Boolean = false,
               end: @Composable RowScope.() -> Unit = {}, cover: @Composable (Modifier) -> Unit) =
    Row(modifier.fillMaxWidth().heightIn(min = if (song) Rows.songHeight else Rows.entityHeight).padding(start = Theme.edgeSpacing), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp),
        Alignment.CenterVertically) {
        cover(Modifier.size(if (song) Rows.songCover else Rows.entityCover))
        Column(Modifier.weight(1f).padding(end = if (song) 0.dp else Theme.edgeSpacing), Arrangement.spacedBy(2.dp)) {
            BasicText(title, style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = if (playing) Theme.accent else Theme.font), maxLines = rowLines(), overflow = TextOverflow.Ellipsis)
            if (line != null || downloaded) Row(horizontalArrangement = Arrangement.spacedBy(SwiftlyTokens.Spacing.xs.dp), verticalAlignment = Alignment.CenterVertically) {
                if (downloaded) Symbol(Glyph.LoadCircleFilled, 13.dp, color = Theme.accent)
                line?.let { BasicText(it, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet), maxLines = rowLines(), overflow = TextOverflow.Ellipsis) }
            }
        }
        end()
    }

/** From here the system's text counts as large: titles take two lines, small tiles stand alone in their row (iOS accessibility sizes). */
private const val LARGE_TEXT = 1.5f

@Composable
internal fun largeText(): Boolean = LocalDensity.current.fontScale >= LARGE_TEXT

/** A row's title and line: one line each, two at large text. The tablet's rows keep one. */
@Composable
internal fun rowLines(): Int = if (largeText() && !Theme.windowWide.value) 2 else 1

/** The own picture, or the first four covers of what is in it. */
@Composable
fun CoverArt(images: ImageUrls?, mosaic: List<ImageUrls>, modifier: Modifier = Modifier, large: Boolean = false) {
    fun url(image: ImageUrls?) = if (large) image?.large else image?.small
    fun near(image: ImageUrls?) = if (large) image?.near.orEmpty() else emptyList()
    // Four different ones, or one whole picture.
    if (images != null || !showsFour(mosaic)) return (images ?: mosaic.firstOrNull()).let { Cover(url(it), modifier, glyphSize = if (large) 72.dp else 28.dp, near = near(it)) }
    Column(modifier) {
        for (row in mosaic.take(4).chunked(2)) Row(Modifier.weight(1f)) {
            for (image in row) Cover(url(image), Modifier.weight(1f).fillMaxHeight(), glyphSize = 16.dp, near = near(image))
        }
    }
}

private val EntityRow.shape get() = if (kind == EntityKind.ARTIST) CircleShape else smoothRoundedShape(SwiftlyTokens.Radius.thumb.dp)

/** The core's key of the songs loaded one by one. */
internal const val LOOSE_SONGS = "playlist:swiftly-songs"

/** What stands where a row has no picture. The tablet tells the list of single songs from a record (iOS `WideDownloadedTile`). */
internal fun coverGlyph(row: EntityRow, wide: Boolean): Glyph = if (row.kind == EntityKind.ARTIST) Glyph.Person else if (wide && row.key == LOOSE_SONGS) Glyph.Queue else Glyph.Waveform

@Composable
fun EntityCover(row: EntityRow, modifier: Modifier) =
    Cover(row.images?.small, modifier.opensInto(row.route, if (row.kind == EntityKind.ARTIST) Rows.entityCover.value / 2 else SwiftlyTokens.Radius.thumb).clip(row.shape), glyphSize = 22.dp, glyph = coverGlyph(row, Theme.windowWide.value))

/** An album, an artist or a playlist: a tap opens it, holding opens its menu. */
@Composable
fun EntityListRow(shell: Shell, row: EntityRow, own: Boolean = false, open: () -> Unit = { shell.openOrPlay(row.route, row.trackCount, row.title) }) {
    val ref = row.ref ?: return
    val menu = pressMenu(SwiftlyPressMenuShape.Small) { shell.collectionActs(ref, row.downloaded.takeIf { row.kind != EntityKind.ARTIST }, own, row.favourite, row.artistId) }
    val touch = remember { MutableInteractionSource() }
    EntityLine(row.title, row.line, Modifier.rowWash(touch).speaks(spoken(row.title, row.line, loaded = if (row.downloaded) translated("Geladen") else null)).swiftlyPressMenu(menu, outOf(row.route, open), interactionSource = touch), downloaded = row.downloaded) { EntityCover(row, it) }
}

/** A song: a tap plays it, holding and "…" open its menu, pulled right it comes next, pulled left it gets the heart (or [remove]). [add]: the list of playlists, which the plus of a marked song opens; without it there is none. */
@Composable
fun SongLine(title: String, line: String?, images: ImageUrls?, playing: Boolean, favourite: Boolean, download: DownloadState, duration: String?, acts: () -> List<Act>, deeds: SongDeeds,
             remove: Swipe? = null, album: String? = null, number: SongNumber? = null, add: (() -> Unit)? = null, play: () -> Unit) {
    val menu = LocalMenu.current
    SwipeRow(right = nextSwipe(deeds.next), left = remove ?: heartSwipe(favourite, deeds.heart)) {
        val finger = remember { MutableInteractionSource() }
        val touch = Modifier.rowWash(finger).speaks(spoken(title, line, favourite, download.word, duration), playing).swiftlyPressMenu(pressMenu(SwiftlyPressMenuShape.Small, acts), play, interactionSource = finger)
        val plus = add?.let { SongPlus(favourite, it, deeds.heart) }
        if (Theme.windowWide.value) WideSongLine(title, line, images, playing, download, duration, album, number, touch, plus) { menu(Menu(title, acts())) }
        else EntityLine(title, line, touch, song = true, playing = playing, end = {
            DownloadMark(download)
            TimeAndMore(duration, plus) { menu(Menu(title, acts())) }
        }) { Cover(images?.small, it, SwiftlyTokens.Radius.thumb.dp, 20.dp) }
    }
}

@Composable
fun SongLine(shell: Shell, row: SongRow, deeds: SongDeeds, here: MusicRoute? = null, remove: Swipe? = null, number: SongNumber? = null, play: () -> Unit) =
    SongLine(row.title, row.line, row.images, row.playing, row.favourite, row.download, row.duration,
             { shell.songActs(row, deeds, here) + listOfNotNull(remove?.let { Act("minus.circle", it.label, true, 3, it.run) }) }, deeds, remove, row.album, number, { shell.addSong(row.id) }, play)

@Composable
fun SongLine(shell: Shell, row: EntityRow, deeds: SongDeeds, play: () -> Unit) =
    SongLine(row.title, row.line, row.images, row.playing, row.favourite, row.download, row.duration, { shell.songActs(row, deeds) }, deeds, album = row.album, add = { shell.addSong(row.id) }, play = play)

/** The share a download's ring shows: nothing while it waits, never a bare 0 while it runs. */
internal fun downloadShare(state: DownloadState): Float =
    if (state !is DownloadState.Loading) 0f else if (state.total == 0uL) 0.02f else (state.done.toFloat() / state.total.toFloat()).coerceIn(0.02f, 1f)

/** **The ring of a running download** (iOS `DownloadRingMark`): the quiet track, and the accent's arc from twelve o'clock with the share that is there. */
@Composable
fun DownloadRing(state: DownloadState, size: Dp) {
    val share by animateFloatAsState(downloadShare(state), SwiftlyMotion.glide(), label = "download")
    val track = Theme.fontVeryQuiet.copy(alpha = 0.5f)
    val accent = Theme.accent
    Canvas(Modifier.requiredSize(size)) {
        val line = maxOf(1.5.dp.toPx(), this.size.width / 11)
        drawCircle(track, (this.size.width - line) / 2, style = Stroke(line))
        if (share > 0f) drawArc(accent, -90f, 360f * share, false, Offset(line / 2, line / 2), Size(this.size.width - line, this.size.height - line), style = Stroke(line, cap = StrokeCap.Round))
    }
}

/** What a song's download does right now; nothing while there is none. */
@Composable
fun DownloadMark(state: DownloadState) = when (state) {
    is DownloadState.Loaded -> Symbol(Glyph.LoadCircleFilled, 13.dp, color = Theme.accent)
    is DownloadState.Waiting, is DownloadState.Loading -> DownloadRing(state, 12.dp)
    is DownloadState.Failed -> Symbol(Glyph.CircleAlert, 14.dp, color = Theme.error)
    is DownloadState.NotLoaded -> Unit
}

@Composable
fun MoreButton(action: () -> Unit) = GlyphButton(Glyph.More, translated("Mehr"), if (Theme.windowWide.value) 17.dp else RowGlyph, Theme.fontQuiet, action = action)

/** The plus of a song's row, and the phone's dots. */
private val RowGlyph = 20.dp
/** The room of the plus in front of the dots; as tall as every touch field. */
private val PlusWidth = 36.dp

/** The plus of a song's row: whether the song is marked, the list of playlists, and the heart itself. */
class SongPlus(val on: Boolean, val add: () -> Unit, val toggle: () -> Unit)

/** The plus in front of a row's dots, on the phone and the tablet. */
@Composable
internal fun RowPlus(plus: SongPlus?) { if (plus != null) PlusButton(plus.on, glyph = RowGlyph, width = PlusWidth, ink = Theme.fontQuiet, add = plus.add, toggle = plus.toggle) }

/** The end of a song's row on the phone (iOS `SongRowEnd`, `SongMore`): the time, the plus, and the dots 31 dp from the screen's edge. */
@Composable
fun TimeAndMore(duration: String?, plus: SongPlus? = null, more: () -> Unit) = Row(Modifier.padding(end = 9.dp), verticalAlignment = Alignment.CenterVertically) {
    duration?.let {
        BasicText(it, Modifier.padding(end = 7.dp), swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontVeryQuiet, fontFeatureSettings = "tnum"), maxLines = 1)
    }
    RowPlus(plus)
    MoreButton(more)
}

/** A bare glyph with a whole finger's room. */
@Composable
fun GlyphButton(glyph: Glyph, label: String, size: Dp = 22.dp, color: Color = Theme.font, busy: Boolean = false, action: () -> Unit) =
    Box(Modifier.size(SwiftlyTokens.Size.controlHeight.dp).semantics { contentDescription = label }.tap(enabled = !busy, action = action), contentAlignment = Alignment.Center) {
        if (busy) SwiftlySpinner(color = color) else Symbol(glyph, size, color = color)
    }

/** Rows of all kinds in one list. */
fun LazyListScope.entityRows(shell: Shell, rows: List<EntityRow>, place: String, own: Boolean = false, deeds: (EntityRow) -> SongDeeds, play: (EntityRow) -> Unit) =
    items(rows, key = { "$place-${it.key}" }, contentType = { it.kind }) { row ->
        if (row.kind == EntityKind.SONG) SongLine(shell, row, deeds(row)) { play(row) }
        else CompositionLocalProvider(LocalZoomRow provides place) { EntityListRow(shell, row, own) }
    }

/** The rows while nothing has come yet. */
@Composable
fun RowsSkeleton(modifier: Modifier = Modifier, count: Int = 7, song: Boolean = false, round: Boolean = false) = Column(modifier.fillMaxWidth()) {
    val side = if (!song) Rows.entityCover else if (Theme.windowWide.value) WideSong.cover else Rows.songCover
    val height = if (!song) Rows.entityHeight else if (Theme.windowWide.value) WideSong.row else Rows.songHeight
    repeat(count) { at ->
        Row(Modifier.height(height).padding(horizontal = Theme.edgeSpacing), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
            SwiftlySkeleton(Modifier.size(side), if (round) side.value / 2 else SwiftlyTokens.Radius.thumb)
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                SwiftlySkeletonBar(if (at % 2 == 0) 180f else 140f, SwiftlyTokens.TypeScale.labelRowTitle.size)
                SwiftlySkeletonBar(if (at % 2 == 0) 110f else 130f, SwiftlyTokens.TypeScale.captionDefault.size)
            }
        }
    }
}

/** Asks for the next part of the list while its end is near. */
@Composable
fun MoreNear(list: LazyListState, end: ListEnd, margin: Int = 30, more: () -> Unit) {
    val near by remember(list) { derivedStateOf { list.layoutInfo.let { (it.visibleItemsInfo.lastOrNull()?.index ?: 0) >= it.totalItemsCount - margin } } }
    AskMore(near, end, more)
}

@Composable
fun MoreNear(grid: LazyGridState, end: ListEnd, margin: Int = 6, more: () -> Unit) {
    val near by remember(grid) { derivedStateOf { grid.layoutInfo.let { (it.visibleItemsInfo.lastOrNull()?.index ?: 0) >= it.totalItemsCount - margin } } }
    AskMore(near, end, more)
}

@Composable
private fun AskMore(near: Boolean, end: ListEnd, more: () -> Unit) {
    val ask by rememberUpdatedState(more)
    LaunchedEffect(near, end) { if (near && end is ListEnd.More) ask() }
}

/** Under a list: the next part is on its way, or it did not come. */
@Composable
fun EndLine(end: ListEnd, retry: () -> Unit) {
    if (end is ListEnd.Loading) Box(Modifier.fillMaxWidth().padding(SwiftlyTokens.Spacing.page.dp), contentAlignment = Alignment.Center) { SwiftlySpinner(color = Theme.fontQuiet) }
    if (end is ListEnd.Failed) InlineStatus(SwiftlyStatusMode.Error, end.message, action = end.retryLabel, perform = retry)
}

/** What a section says instead of its content. */
@Composable
fun InlineStatus(mode: SwiftlyStatusMode, title: String, text: String? = null, symbol: Glyph? = null, action: String? = null, perform: () -> Unit = {}) = SwiftlyStatusPage(
    mode, Modifier.fillMaxWidth().padding(vertical = SwiftlyTokens.Spacing.xl.dp), SwiftlyStatusPlacement.Inline, symbol = symbol?.let { slot(it) }, title = title, text = text,
    primary = action?.let { SwiftlyStatusAction(it, perform = perform) })

/** The server does not answer: the crossed waves on the tablet, the waves with their mark on the phone (iOS `wifi.slash`, `wifi.exclamationmark`). */
internal fun serverAway(wide: Boolean): Glyph = if (wide) Glyph.WlanFrom else Glyph.WlanDisruption

/** Nothing stored and nothing to be fetched. The core says "Kein Netz" also when only the server is away; the device knows better (iOS `OfflineWords`). */
internal fun offlineTitle(online: Boolean, core: String): String = if (online) translated("Server ist abgetaucht") else core
internal fun offlineGlyph(online: Boolean, wide: Boolean = false): Glyph = if (online) serverAway(wide) else Glyph.WlanFrom

/** The server did not answer, or it no longer takes the account. */
@Composable
fun ServerStatus(shell: Shell, message: String, retryLabel: String, inline: Boolean = true, retry: () -> Unit) {
    val expired = shell.session.active?.expired == true
    val title = translated(if (expired) "Die Anmeldung ist abgelaufen" else "Server ist abgetaucht")
    val text = if (expired) translated("Melde dich neu an.") else message
    val label = if (expired) translated("Neu anmelden") else retryLabel
    val action = if (expired) shell.signInAgain else retry
    val symbol = if (expired) Glyph.Person else serverAway(shell.wide)
    if (inline) InlineStatus(SwiftlyStatusMode.Error, title, text, symbol, label, action)
    else SwiftlyStatusPage(SwiftlyStatusMode.Error, symbol = slot(symbol), title = title, text = text, primary = SwiftlyStatusAction(label, perform = action))
}

/** A short word of the core at the top; it goes by itself. */
@Composable
fun NoticeToast(text: String?, action: SwiftlyToastAction? = null, dismiss: () -> Unit) {
    val gone by rememberUpdatedState(dismiss)
    if (text != null) LaunchedEffect(text) { delay((SwiftlyToastRules.seconds(text, SwiftlyDevice.Phone) * 1000).toLong()); gone() }
    // It fades out with its last words, and its button works until it is gone.
    val last = remember { arrayOfNulls<Pair<String, SwiftlyToastAction?>>(1) }
    if (text != null) last[0] = text to action
    AnimatedVisibility(text != null, enter = fadeIn(Motion.select()), exit = fadeOut(Motion.select())) {
        val (words, button) = last[0] ?: return@AnimatedVisibility
        // Clear of the tablet's row on top.
        Box(Modifier.fillMaxSize().padding(top = if (Theme.windowWide.value) Wide.rowTop() + Wide.rowHeight - statusBar() else 0.dp), contentAlignment = Alignment.TopCenter) {
            SwiftlyToast(words, action = button, close = dismiss)
        }
    }
}
