package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.SingletonImageLoader
import coil3.compose.AsyncImage
import coil3.compose.AsyncImagePainter
import coil3.memory.MemoryCache
import coil3.request.ImageRequest
import de.paulherter.swiftly.design.parts.LocalSwiftlyBackHandler
import de.paulherter.swiftly.design.parts.LocalSwiftlyGlyphSize
import de.paulherter.swiftly.design.parts.LocalSwiftlyImageLoader
import de.paulherter.swiftly.design.parts.LocalSwiftlyMenuLook
import de.paulherter.swiftly.design.parts.LocalSwiftlyMiniLook
import de.paulherter.swiftly.design.parts.LocalSwiftlySheetLook
import de.paulherter.swiftly.design.parts.LocalSwiftlyToastLook
import de.paulherter.swiftly.design.parts.SwiftlyButtonLook
import de.paulherter.swiftly.design.parts.SwiftlyGlyphSlot
import de.paulherter.swiftly.design.parts.SwiftlyMenuLook
import de.paulherter.swiftly.design.parts.SwiftlyMiniLook
import de.paulherter.swiftly.design.parts.SwiftlyPlayerIcon
import de.paulherter.swiftly.design.parts.SwiftlySheetLook
import de.paulherter.swiftly.design.parts.SwiftlyToastLook
import de.paulherter.swiftly.design.parts.swiftlyPressFeedback
import de.paulherter.swiftly.design.parts.swiftlyZoomCompanion
import de.paulherter.swiftly.design.parts.swiftlyZoomPick
import de.paulherter.swiftly.design.parts.swiftlyZoomSource
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

// What the app hands to the shared parts once (icons, words, pictures), and the few small things every page uses.

/** The names the shared parts and the core ask for, as on the iPhone (`IconMap.swift`). */
internal fun glyph(name: String): Glyph = when (name) {
    "play.fill" -> Glyph.Play
    "pause.fill" -> Glyph.Pause
    "backward.end.fill", "forward.end.fill", "backward.fill", "forward.fill" -> Glyph.Skip
    "xmark" -> Glyph.Cross
    "checkmark" -> Glyph.Checkmark
    "chevron.left" -> Glyph.AngleLeft
    "chevron.right" -> Glyph.AngleRight
    "chevron.down" -> Glyph.AngleDown
    "ellipsis" -> Glyph.More
    "heart" -> Glyph.Heart
    "iphone" -> Glyph.Phone
    "ipad" -> Glyph.Tablet
    "tv" -> Glyph.Tv
    "laptopcomputer" -> Glyph.Laptop
    "desktopcomputer" -> Glyph.Computer
    "hifispeaker" -> Glyph.Speaker
    "heart.fill" -> Glyph.HeartFilled
    "shuffle" -> Glyph.Shuffle
    "plus" -> Glyph.Plus
    "person" -> Glyph.Person
    "music.mic" -> Glyph.Mic
    "music.note.list" -> Glyph.Queue
    "arrow.down" -> Glyph.ArrowDown
    "arrow.down.circle" -> Glyph.LoadCircle
    "arrow.clockwise" -> Glyph.Reload
    "trash" -> Glyph.Papierkorb
    "forward.end" -> Glyph.SkipOutline
    "magnifyingglass" -> Glyph.Magnifier
    "tray.and.arrow.down" -> Glyph.TrayArrowDown
    "stop.circle" -> MusicGlyph.Stop
    "square.stack" -> Glyph.Pile
    "textformat" -> Glyph.TextOutline
    "pencil" -> Glyph.Pencil
    "minus.circle" -> Glyph.MinusCircle
    "moon" -> Glyph.Moon
    "repeat" -> Glyph.Repeat
    "repeat.1" -> Glyph.RepeatOne
    "airplayvideo" -> Glyph.Airplay
    "rectangle.portrait.and.arrow.right" -> Glyph.SignOut
    "slider.horizontal.3" -> Glyph.SliderControl
    "arrow.uturn.backward" -> Glyph.Undo
    else -> Glyph.CircleAlert
}

/** An icon by name; the way back is the way on, mirrored. */
@Composable
private fun NamedIcon(name: String, size: Dp) = Symbol(
    glyph(name), size, if (name.startsWith("backward")) Modifier.graphicsLayer { scaleX = -1f } else Modifier, color = LocalContentColor.current)

val PlayerIcon: SwiftlyPlayerIcon = { name, size -> NamedIcon(name, size.dp) }

/** An icon at the size and in the tone of the place it stands in. */
fun slot(glyph: Glyph, size: Float? = null): SwiftlyGlyphSlot =
    { Symbol(glyph, (size ?: LocalSwiftlyGlyphSize.current).dp, color = LocalContentColor.current) }

/** What a "…" opens: from below on the phone, at its button on the tablet. One place in the root draws it, over everything. */
class Menu(val title: String, val actions: List<Act>, val note: String? = null, val edge: WideMenuEdge = WideMenuEdge.Trailing, val narrow: Boolean = false)
val LocalMenu = compositionLocalOf<(Menu) -> Unit> { {} }

/** One of several to choose, in the same place. */
class Pick(val title: String, val entries: List<PickEntry>)
class PickEntry(val label: String, val selected: Boolean, val run: () -> Unit)
val LocalPick = compositionLocalOf<(Pick) -> Unit> { {} }

/** What the player's menu has to lead with, because no button for it stands beside "…". */
enum class MenuLead { None, Modes, PlusAndModes }

/** What the player's buttons open. The bar without room for the plus, shuffle and repeat asks for them as its [lead]. */
val LocalPlayerMenu = compositionLocalOf<(sheet: PlayerSheet, lead: MenuLead, edge: WideMenuEdge) -> Unit> { { _, _, _ -> } }

/** The shared buttons in the accent and its ink (iOS `SwiftlyButtonLook.music`). */
internal val ButtonLook: SwiftlyButtonLook
    @Composable get() = SwiftlyButtonLook(labelOnFill = Theme.onAccent, accent = Theme.accent)

/** The app's icons, words and pictures for the shared parts. */
@Composable
fun MusicParts(content: @Composable () -> Unit) {
    val mini = remember {
        SwiftlyMiniLook(pause = translated("Pause"), play = translated("Abspielen"), next = translated("Nächster Titel"),
            previous = translated("Vorheriger Titel"), loading = translated("Lädt"), open = translated("Wiedergabe öffnen"),
            toggle = translated("Wiedergabe"), statePlaying = translated("Läuft"), statePaused = translated("Pause"),
            icon = { name -> { NamedIcon(name, LocalSwiftlyGlyphSize.current.dp) } })
    }
    val accent = Theme.accent
    val sheet = remember(accent) {
        SwiftlySheetLook(accent = accent, warning = { Theme.warning }, icon = { name, size -> { NamedIcon(name, (size ?: LocalSwiftlyGlyphSize.current).dp) } }, cancel = translated("Abbrechen"))
    }
    val toast = remember { SwiftlyToastLook(icon = { name, size -> NamedIcon(name, (size ?: LocalSwiftlyGlyphSize.current).dp) }) }
    val menu = remember(accent) {
        SwiftlyMenuLook(accent = accent, icon = { name, size -> { NamedIcon(name, (size ?: LocalSwiftlyGlyphSize.current).dp) } },
            on = translated("An"), off = translated("Aus"), backLabel = translated("Zurück"))
    }
    CompositionLocalProvider(
        LocalSwiftlyMenuLook provides menu,
        LocalSwiftlyMiniLook provides mini,
        LocalSwiftlySheetLook provides sheet,
        LocalSwiftlyToastLook provides toast,
        LocalSwiftlyBackHandler provides { enabled, onBack -> androidx.activity.compose.BackHandler(enabled, onBack) },
        LocalSwiftlyImageLoader provides { url, modifier -> AsyncImage(url, null, modifier, contentScale = ContentScale.Crop) },
        content = content,
    )
}

/** What stands where a cover is missing, when an app has its own way for it: the TV with its large tiles. */
internal val LocalNoCover = staticCompositionLocalOf<(@Composable (Glyph) -> Unit)?> { null }

/**
 * A cover: the picture fades in over the quiet surface; the glyph stands only where no picture comes, never under one. [near]: the same
 * picture in other sizes; one that is held already stands until the asked one is there, so a page growing out of a tile is never empty.
 */
@Composable
fun Cover(url: String?, modifier: Modifier = Modifier, corner: Dp? = null, glyphSize: Dp = 28.dp, glyph: Glyph = Glyph.Waveform, near: List<String> = emptyList()) {
    var missing by remember(url) { mutableStateOf(url == null) }
    var tries by remember(url) { mutableIntStateOf(0) }
    Box((if (corner != null) modifier.clip(smoothRoundedShape(corner)) else modifier).background(Theme.area), contentAlignment = Alignment.Center) {
        if (missing) {
            val own = LocalNoCover.current
            if (own != null) own(glyph) else Symbol(glyph, glyphSize, color = Theme.fontVeryQuiet)
            // It did not come: once more when the server is back.
            if (url != null) LaunchedEffect(url) { ServerReturn.after(ServerReturn.round); tries++ }
        }
        if (url != null) key(tries) { AsyncImage(if (near.isEmpty()) url else over(url, near), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, onState = { missing = it is AsyncImagePainter.State.Error }) }
    }
}

/** The request for [url] with the held one of [near] as its stand-in. */
@Composable
private fun over(url: String, near: List<String>): ImageRequest {
    val context = LocalContext.current
    return remember(url, near) {
        val held = SingletonImageLoader.get(context).memoryCache?.let { cache -> near.firstNotNullOfOrNull { MemoryCache.Key(it).takeIf { key -> cache[key] != null } } }
        ImageRequest.Builder(context).data(url).placeholderMemoryCacheKey(held).build()
    }
}

/** The heart in place of a cover for everything the user marked. */
@Composable
fun HeartCover(modifier: Modifier = Modifier, share: Float = HEART_SHARE, glyph: Dp? = null) {
    BoxWithConstraints(modifier.drawBehind { drawRect(Brush.linearGradient(HeartColors, Offset(size.width * 0.1f, 0f), Offset(size.width * 0.9f, size.height))) }, contentAlignment = Alignment.Center) {
        Symbol(Glyph.HeartFilled, glyph ?: (maxWidth * share), color = Theme.font)
    }
}

/** The ground of Lieblingssongs (iOS `LibraryMetric.heartColors`). */
internal val HeartColors = listOf(Color(0xFF2B8E93), Color(0xFF123B40))
/** The heart's share of its picture on a tile and in the head of the page. */
private const val HEART_SHARE = 0.35f
internal const val HEART_SHARE_HEAD = 0.44f

/** Which row of a page a tile stands in: the same album in two rows is two tiles to open out of. */
internal val LocalZoomRow = compositionLocalOf { "" }

/** On a tile's picture: the page [route] grows out of it and goes back into it. [corner]: the picture's own, in dp. */
@Composable
internal fun Modifier.opensInto(route: MusicRoute?, corner: Float? = null): Modifier =
    if (route?.zooms != true || Theme.windowWide.value) this else swiftlyZoomSource(route.toString(), LocalZoomRow.current, corner = corner)

/** On a mark that stands over such a picture. */
@Composable
internal fun Modifier.goesWith(route: MusicRoute?): Modifier =
    if (route?.zooms != true || Theme.windowWide.value) this else swiftlyZoomCompanion(route.toString(), LocalZoomRow.current)

/** The tap on such a tile: notes it, then opens. */
@Composable
internal fun outOf(route: MusicRoute?, open: () -> Unit): () -> Unit {
    val pick = swiftlyZoomPick()
    val row = LocalZoomRow.current
    if (pick == null || route?.zooms != true) return open
    // A tap that plays instead of opening leaves nothing noted.
    return { pick.note(row, route.toString()); open(); pick.take() }
}

/** A tap that gives way under the finger. */
fun Modifier.tap(label: String? = null, enabled: Boolean = true, action: () -> Unit): Modifier = composed {
    val source = remember { MutableInteractionSource() }
    menuSpot().swiftlyPressFeedback(source).clickable(source, indication = null, enabled = enabled, onClickLabel = label, role = Role.Button, onClick = action)
}
