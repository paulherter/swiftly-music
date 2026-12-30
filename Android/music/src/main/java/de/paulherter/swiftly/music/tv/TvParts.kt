package de.paulherter.swiftly.music.tv

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.parts.SwiftlyGlass
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.parts.swiftlyCoverGlass
import de.paulherter.swiftly.design.parts.swiftlyGlass
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.Cover
import de.paulherter.swiftly.music.CoverArt
import de.paulherter.swiftly.music.HeartCover
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.PlayingWaves
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.core.ImageUrls
import de.paulherter.swiftly.music.shown
import de.paulherter.swiftly.music.small
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.motionReduced
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay

// The small parts the TV pages share (`MusicTVParts.swift`): what can be pressed, the sleeve with its name, the pill, the waiting bars.

// Pressing

/**
 * **A thing the remote can stand on and press.** A white surface does not grow under the focus; a picture does, with [scale]. What it looks
 * like is [content]'s, which is told whether the focus is here. [on]: null for a button without a state. [raised]: grown without the focus
 * too. [gives]: it gives way under the press. [origin]: from where it grows. [menu]: what holding OK or the menu key opens, with the thing's place on the screen.
 */
@Composable
internal fun TvPress(places: TvPlaces, key: Any, action: () -> Unit, modifier: Modifier = Modifier, label: String? = null, value: String? = null, on: Boolean? = null,
                     scale: Float = TvSpec.focusScale, raised: Boolean = false, gives: Boolean = scale != 1f, origin: TransformOrigin = TransformOrigin.Center, play: (() -> Unit)? = null, menu: ((Rect) -> Unit)? = null, content: @Composable BoxScope.(focused: Boolean) -> Unit) {
    val source = remember { MutableInteractionSource() }
    // From the focus itself: a thing that gets it in the frame it is made in has it before anyone listens to [source], and would stand there unlit.
    var focused by remember { mutableStateOf(false) }
    val pressed by source.collectIsPressedAsState()
    val size by animateFloatAsState((if (focused || raised) scale else 1f) * (if (pressed && gives) TvSpec.pressedScale else 1f), motion(SwiftlyMotion.Role.Focus), SwiftlyMotion.ScaleThreshold, label = "focus")
    Box(modifier.onFocusChanged { focused = it.isFocused }.place(places, key).playKey(play).opensMenu(menu).graphicsLayer { scaleX = size; scaleY = size; transformOrigin = origin }
            .semantics(mergeDescendants = true) { label?.let { contentDescription = it }; value?.let { stateDescription = it }; on?.let { selected = it } }
            .clickable(source, indication = null, role = Role.Button, onClick = action), contentAlignment = Alignment.Center) {
        if (label == null) content(focused) else Box(Modifier.clearAndSetSemantics { }, contentAlignment = Alignment.Center) { content(focused) }
    }
}

/** Glass at rest, a light surface for what is on or open, white under the focus. */
internal fun Modifier.tvSurface(focused: Boolean, on: Boolean, shape: Shape, level: SwiftlyGlass.Level = SwiftlyGlass.Level.Knopf): Modifier =
    if (focused) background(FocusWhite, shape) else if (on) background(White.copy(alpha = TvSpec.on), shape) else swiftlyGlass(level, shape)

internal fun tvInk(focused: Boolean): Color = if (focused) Theme.reason else White

/** A round button with a glyph; the word is for TalkBack. */
@Composable
internal fun TvRound(places: TvPlaces, key: Any, glyph: Glyph, label: String, on: Boolean? = null, value: String? = null, mirrored: Boolean = false, action: () -> Unit) =
    TvPress(places, key, action, label = label, value = value, on = on) { focused ->
        Box(Modifier.size(TvSpec.button).tvSurface(focused, on == true, CircleShape), contentAlignment = Alignment.Center) {
            Symbol(glyph, TvSpec.glyph, if (mirrored) Modifier.graphicsLayer { scaleX = -1f } else Modifier, color = tvInk(focused))
        }
    }

/** **The heart**: outline and filled heart stand at one place and pass over into each other. */
@Composable
internal fun TvHeart(places: TvPlaces, key: Any, on: Boolean, action: () -> Unit) = TvPress(places, key, action, label = translated("Favorit"), on = on) { focused ->
    val share by animateFloatAsState(if (on) 1f else 0f, motion(SwiftlyMotion.Role.Toggle), label = "heart")
    Box(Modifier.size(TvSpec.button).tvSurface(focused, false, CircleShape), contentAlignment = Alignment.Center) {
        Symbol(Glyph.Heart, TvSpec.glyph, Modifier.graphicsLayer { alpha = 1 - share }, color = tvInk(focused))
        Symbol(Glyph.HeartFilled, TvSpec.glyph, Modifier.graphicsLayer { alpha = share }, color = tvInk(focused))
    }
}

/** Play and pause at one place: the one that goes shrinks a little while it fades, the other grows out of it. */
@Composable
internal fun TvPlayPause(places: TvPlaces, key: Any, playing: Boolean, loading: Boolean, action: () -> Unit) =
    TvPress(places, key, action, label = translated(if (loading) "Lädt" else if (playing) "Pause" else "Abspielen")) { focused ->
        val share by animateFloatAsState(if (playing) 1f else 0f, motion(SwiftlyMotion.Role.Select), label = "play")
        val still = motionReduced()
        Box(Modifier.size(TvSpec.button).tvSurface(focused, false, CircleShape), contentAlignment = Alignment.Center) {
            if (loading) SwiftlySpinner(color = tvInk(focused), diameter = TvSpec.glyph.value)
            else for ((glyph, part) in listOf(Glyph.Play to { 1 - share }, Glyph.Pause to { share })) {
                Symbol(glyph, TvSpec.glyph, Modifier.graphicsLayer {
                    alpha = part()
                    val size = if (still) 1f else TvSpec.glyphSwap + (1 - TvSpec.glyphSwap) * part()
                    scaleX = size; scaleY = size
                }, color = tvInk(focused))
            }
        }
    }

/** A pill with glyph and word; [on]: its content stands beside the sleeve. */
@Composable
internal fun TvPill(places: TvPlaces, key: Any, glyph: Glyph, title: String, on: Boolean, action: () -> Unit) = TvPress(places, key, action, on = on) { focused ->
    Row(Modifier.height(TvSpec.button).tvSurface(focused, on, CircleShape).padding(horizontal = SwiftlyTokens.TV.Spacing.rowPadH.dp), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.xs.dp), Alignment.CenterVertically) {
        Symbol(glyph, TvSpec.glyph, color = tvInk(focused))
        BasicText(title, style = TvType.meta.copy(color = tvInk(focused)), maxLines = 1, softWrap = false)
    }
}

/**
 * A button with a word: "Abspielen", "Erneut versuchen". [low]: the smaller one over a list ("Genre-Mix"). [ground]: it lies on a cover's colours,
 * where the lighter glass lifts them instead of turning grey.
 */
@Composable
internal fun TvButton(places: TvPlaces, key: Any, title: String, modifier: Modifier = Modifier, loading: Boolean = false, glyph: Glyph? = null, low: Boolean = false, ground: Boolean = false, action: () -> Unit) =
    TvPress(places, key, action, modifier, label = if (loading) "$title, ${translated("Lädt")}" else title) { focused -> TvButtonFace(title, focused, loading, glyph, low, ground, modifier = if (modifier === Modifier) Modifier else Modifier.fillMaxWidth()) }

/** How a button with a word looks. */
@Composable
internal fun TvButtonFace(title: String, focused: Boolean, loading: Boolean = false, glyph: Glyph? = null, low: Boolean = false, ground: Boolean = false, modifier: Modifier = Modifier) {
    val shape = smoothRoundedShape((if (low) SwiftlyTvLook.button else SwiftlyTvLook.playWide).dp)
    Box(modifier.height(if (low) TvSpec.lowHeight else TvSpec.playHeight).widthIn(min = if (low) 0.dp else TvSpec.playButton)
            .then(if (ground && !focused) Modifier.swiftlyCoverGlass(shape) else Modifier.tvSurface(focused, false, shape)).padding(horizontal = SwiftlyTokens.TV.Spacing.lg.dp), contentAlignment = Alignment.Center) {
        Row(Modifier.alpha(if (loading) 0f else 1f), Arrangement.spacedBy(TvSpec.buttonGap), Alignment.CenterVertically) {
            if (glyph != null) Symbol(glyph, PLAY_GLYPH, color = tvInk(focused))
            BasicText(title, style = TvType.play.copy(color = tvInk(focused)), maxLines = 1, softWrap = false)
        }
        if (loading) SwiftlySpinner(color = tvInk(focused), diameter = TvSpec.glyph.value)
    }
}

private val PLAY_GLYPH = 26.dp

/**
 * **A small button with its word under it** (Zufall, Merken, Mehr): the glyph alone at rest, the white surface in focus. [onGlyph] is drawn
 * instead of [glyph] while it is [on], in the accent.
 */
@Composable
internal fun TvWordButton(places: TvPlaces, key: Any, glyph: Glyph, title: String, on: Boolean? = null, onGlyph: Glyph? = null, action: () -> Unit) = TvPress(places, key, action, label = title, on = on) { focused ->
    val share by animateFloatAsState(if (on == true && onGlyph != null) 1f else 0f, motion(SwiftlyMotion.Role.Toggle), label = "word")
    Column(Modifier.size(TvSpec.wordWidth, TvSpec.wordHeight).then(if (focused) Modifier.background(FocusWhite, smoothRoundedShape(SwiftlyTvLook.row.dp)) else Modifier).padding(horizontal = SwiftlyTokens.TV.Spacing.xs.dp),
           Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.xs.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        Box(Modifier.size(TvSpec.wordGlyph), contentAlignment = Alignment.Center) {
            Symbol(glyph, WORD_GLYPH, Modifier.graphicsLayer { alpha = 1 - share }, color = tvInk(focused))
            if (onGlyph != null) Symbol(onGlyph, WORD_GLYPH, Modifier.graphicsLayer { alpha = share }, color = if (focused) Theme.reason else Theme.accent)
        }
        // A longer word in Russian gets smaller before it is cut.
        BasicText(title, style = TvType.word.copy(color = tvInk(focused)), maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis,
                  autoSize = TextAutoSize.StepBased(minFontSize = TvType.word.fontSize * 0.8f, maxFontSize = TvType.word.fontSize))
    }
}

/** The drawing is a little smaller than the size a symbol is set in. */
private val WORD_GLYPH = TvSpec.wordGlyph * 0.913f

/** One line of a list: white with dark ink under the focus, at once and without growing. [still]: nothing can be pressed, so nothing is lit. */
@Composable
internal fun TvRow(places: TvPlaces, key: Any, action: () -> Unit, modifier: Modifier = Modifier, label: String? = null, value: String? = null, still: Boolean = false, on: Boolean? = null, menu: ((Rect) -> Unit)? = null, corner: Dp = SwiftlyTvLook.row.dp,
                   content: @Composable BoxScope.(ink: Color, focused: Boolean) -> Unit) = TvPress(places, key, action, modifier, label, value, on, scale = 1f, menu = menu) { here ->
    val focused = here && !still
    Box(Modifier.fillMaxWidth().then(if (focused) Modifier.background(FocusWhite, smoothRoundedShape(corner)) else Modifier)) { content(tvInk(focused), focused) }
}

// Covers

/** The surface where a cover is missing: the raised grey with the bars. */
@Composable
internal fun TvNoCover(modifier: Modifier, side: Dp, glyph: Glyph = Glyph.Waveform) =
    Box(modifier.background(Theme.raised), contentAlignment = Alignment.Center) { Symbol(glyph, side * NO_COVER_GLYPH, color = Theme.fontQuiet) }

private const val NO_COVER_GLYPH = 0.3f

/** What stands on the sleeve: a cover, an artist's photo, the heart, four covers of a list without one of its own. */
internal sealed interface TvSleeveKind {
    data object Cover : TvSleeveKind
    data object Person : TvSleeveKind
    data object Heart : TvSleeveKind
    data class Four(val images: List<ImageUrls>) : TvSleeveKind
}

/** The soft shadow of a large cover (`softShadow`): black at 40 percent, 16 wide, 12 lower. */
internal fun Modifier.softShadow(corner: Dp): Modifier = drawBehind {
    val round = corner.toPx()
    drawIntoCanvas { canvas ->
        val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
        paint.color = android.graphics.Color.TRANSPARENT
        paint.setShadowLayer(13.dp.toPx(), 0f, 12.dp.toPx(), android.graphics.Color.argb(102, 0, 0, 0))
        canvas.nativeCanvas.drawRoundRect(0f, 0f, size.width, size.height, round, round, paint)
    }
}

/**
 * **The one large picture**, on every detail page and in the player: always square, always with the same corner, an artist's photo too.
 * [small]: its small version from the pill, which stands there until the large one is ready.
 */
@Composable
internal fun TvBigCover(art: TvArt, modifier: Modifier, kind: TvSleeveKind = TvSleeveKind.Cover, corner: Dp = TvSpec.sleeveCorner, small: String? = null) = Box(modifier.softShadow(corner).clip(smoothRoundedShape(corner)).background(Theme.raised)) {
    if (kind == TvSleeveKind.Heart) HeartCover(Modifier.fillMaxSize(), TvSpec.sleeveHeart)
    else if (kind is TvSleeveKind.Four) CoverArt(null, kind.images, Modifier.fillMaxSize(), large = true)
    else {
        // Under the large one, not instead of it: that one fades in over it, and no grey shows between the two.
        if (small != null && !art.missing) AsyncImage(small, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        Crossfade(if (art.missing) null else art.image, animationSpec = Motion.change(), label = "sleeve") { picture ->
            if (picture != null) Image(picture, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            else if (art.missing) BoxWithConstraints { TvNoCover(Modifier.fillMaxSize(), maxWidth, if (kind == TvSleeveKind.Person) Glyph.Person else Glyph.Waveform) }
        }
    }
}

/**
 * **The cover with its name under it**, the same on every detail page, all of it on one middle line. The block has one height: a name of two
 * lines takes the second one from the cover, so the lines below never move. [over]: the quiet word above the name ("Künstler-Mix").
 */
@Composable
internal fun TvSleeve(art: TvArt, title: String, artist: String?, modifier: Modifier = Modifier, kind: TvSleeveKind = TvSleeveKind.Cover, over: String? = null) = Box(modifier.width(TvSpec.sleeve)) {
    Column(Modifier.fillMaxWidth().height(TvSpec.sleeveBlock), horizontalAlignment = Alignment.CenterHorizontally) {
        TvBigCover(art, Modifier.weight(1f, fill = false).aspectRatio(1f, matchHeightConstraintsFirst = true), kind)
        if (!over.isNullOrEmpty()) BasicText(over, Modifier.padding(top = TvSpec.sleeveToTitle).height(TvSpec.overTitle), TvType.meta.copy(color = White.copy(alpha = TvSpec.quiet), textAlign = TextAlign.Center), maxLines = 1, overflow = TextOverflow.Ellipsis)
        BasicText(title, Modifier.padding(top = if (over.isNullOrEmpty()) TvSpec.sleeveToTitle else 0.dp).asHeading(), TvType.sleeveTitle.copy(textAlign = TextAlign.Center), maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
    if (!artist.isNullOrEmpty()) BasicText(artist, Modifier.offset(y = TvSpec.artistTop - TvSpec.sleeveTop).fillMaxWidth(), TvType.sleeveArtist.copy(textAlign = TextAlign.Center), maxLines = 1, overflow = TextOverflow.Ellipsis)
}

/**
 * **The left column of every detail page**: cover, name, line, facts, [play] as wide as the cover, up to three [words] ([TvWordButton]) under it.
 * It stands still while the column beside it scrolls. [menu]: what the menu key opens there.
 */
@Composable
internal fun TvRecord(places: TvPlaces, art: TvArt, title: String?, line: String?, facts: String?, kind: TvSleeveKind = TvSleeveKind.Cover, over: String? = null, menu: (() -> Unit)? = null, above: () -> Any?,
                      play: @Composable () -> Unit, words: @Composable () -> Unit = { }) =
    Box(Modifier.offset(x = TvSpec.edge)) {
        TvSleeve(art, title.orEmpty(), line, Modifier.offset(y = TvSpec.sleeveTop), kind, over = over)
        if (!facts.isNullOrEmpty()) BasicText(facts, Modifier.offset(y = if (line.isNullOrEmpty()) TvSpec.artistTop else TvSpec.metaLineTop).width(TvSpec.sleeve), TvType.meta.copy(color = White.copy(alpha = TvSpec.quiet), textAlign = TextAlign.Center), maxLines = 1, overflow = TextOverflow.Ellipsis)
        // Name, artist and facts on their way; the buttons stand already.
        if (title == null) TvLate {
            Box(Modifier.width(TvSpec.sleeve), contentAlignment = Alignment.TopCenter) {
                TvBar(380.dp, 42.dp, Modifier.offset(y = 598.dp))
                TvBar(220.dp, 28.dp, Modifier.offset(y = 660.dp))
                TvBar(320.dp, 20.dp, Modifier.offset(y = 704.dp))
            }
        }
        Box(Modifier.offset(y = TvSpec.playTop).then(if (menu != null) Modifier.menuKey(menu) else Modifier).upTo(places, above)) {
            Box(Modifier.width(TvSpec.sleeve)) { play() }
            Row(Modifier.padding(top = TvSpec.wordTop - TvSpec.playTop).width(TvSpec.sleeve), Arrangement.SpaceAround, Alignment.CenterVertically) { words() }
        }
    }

// Waiting

@Composable
internal fun TvBar(width: Dp, height: Dp, modifier: Modifier = Modifier) = SwiftlySkeleton(modifier.size(width, height), TvSpec.placeholderCorner)

/** Shows its content only when the wait is worth telling: a quick answer never flashes a placeholder. */
@Composable
internal fun TvLate(content: @Composable BoxScope.() -> Unit) {
    var shows by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { delay(TvSpec.PLACEHOLDER_AFTER_MS); shows = true }
    val share by animateFloatAsState(if (shows) 1f else 0f, Motion.change(), label = "late")
    Box(Modifier.graphicsLayer { alpha = share }.clearAndSetSemantics { contentDescription = translated("Lädt") }, content = content)
}

// What plays

internal val MusicSession.plays: Boolean get() = shown.trackId != null

/** The key of the pill among the places of its page. */
internal data object TvNowPill

/**
 * **"Läuft gerade", at the top right**: cover, song and the moving bars, as tall as the top bar, while something plays. A press opens the
 * player, whose large cover comes out of the small one here.
 */
@Composable
internal fun TvPillPlace(session: MusicSession, places: TvPlaces, modifier: Modifier = Modifier, open: () -> Unit) {
    val now = session.shown
    if (!session.plays) return
    val door = LocalTvDoor.current
    val me = remember { arrayOfNulls<Rect>(1) }
    DisposableEffect(door) { door.own(me, null); onDispose { door.gone(me) } }
    TvPress(places, TvNowPill, { door.own(me, me[0]); open() }, modifier, label = listOfNotNull(translated("Läuft gerade"), now.title, now.artist).joinToString()) { focused ->
        Row(Modifier.widthIn(max = TvSpec.pillMost).height(TvSpec.pillHeight).tvSurface(focused, false, CircleShape).padding(start = TvSpec.pillInset, end = TvSpec.pillTrailing),
            Arrangement.spacedBy(TvSpec.pillGap), Alignment.CenterVertically) {
            Cover(now.cover?.small, Modifier.size(TvSpec.pillCover).onGloballyPositioned { val at = it.boundsInRoot(); me[0] = at; door.moved(me, at) }
                .graphicsLayer { alpha = if (door.owner === me && door.takesCover) 0f else 1f }, TvSpec.pillCoverCorner, 20.dp)
            BasicText(now.title, Modifier.weight(1f, fill = false), TvType.pillTitle.copy(color = tvInk(focused)), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Box(Modifier.size(SwiftlyTvLook.tabGlyph.dp), contentAlignment = Alignment.Center) { PlayingWaves(SwiftlyTvLook.tabGlyph.dp * 0.9f, color = if (focused) Theme.reason else Theme.accent) }
        }
    }
}

// Empty, offline, failed

/** The button of a status page among the places. */
internal data object TvRetry

/** [waits]: the button turns while the same thing is asked again. */
@Composable
internal fun TvStatus(places: TvPlaces, glyph: Glyph, title: String, text: String?, button: String?, waits: Boolean = false, action: () -> Unit) =
    Column(Modifier.fillMaxSize(), Arrangement.Center, Alignment.CenterHorizontally) {
        Symbol(glyph, 96.dp, color = Theme.fontQuiet)
        BasicText(title, Modifier.padding(top = SwiftlyTokens.TV.Spacing.lg.dp).asHeading(), TvType.statusTitle)
        if (!text.isNullOrEmpty()) BasicText(text, Modifier.padding(top = SwiftlyTokens.TV.Spacing.sm.dp).widthIn(max = 900.dp), TvType.meta.copy(color = Theme.fontQuiet, textAlign = TextAlign.Center))
        // The distance stands around the button: with a modifier of its own it would fill the page.
        if (button != null) Box(Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp)) { TvButton(places, TvRetry, button, loading = waits, action = action) }
    }

/** **A short notice at the top**, for a moment, in the core's words. Nothing in it takes the focus. */
@Composable
internal fun TvNotice(words: String?, top: Dp, modifier: Modifier = Modifier, seen: () -> Unit) {
    var kept by remember { mutableStateOf("") }
    if (words != null && words != kept) kept = words
    // What the core keeps saying (a song that cannot play) goes too, and comes again only with new words.
    var past by remember(words) { mutableStateOf(false) }
    val done by rememberUpdatedState(seen)
    LaunchedEffect(words) { if (words != null) { delay(TvSpec.NOTICE_MS); past = true; done() } }
    val stands = words != null && !past
    val share by animateFloatAsState(if (stands) 1f else 0f, Motion.change(), label = "notice")
    if (share == 0f && !stands) return
    BasicText(kept, modifier.padding(top = top).graphicsLayer { alpha = share }.semantics { liveRegion = LiveRegionMode.Polite }.widthIn(max = 1200.dp)
        .background(Theme.raised, smoothRoundedShape(SwiftlyTokens.TV.Radius.toast.dp)).padding(horizontal = SwiftlyTokens.TV.Spacing.lg.dp, vertical = 20.dp), TvType.meta, maxLines = 2, overflow = TextOverflow.Ellipsis)
}
