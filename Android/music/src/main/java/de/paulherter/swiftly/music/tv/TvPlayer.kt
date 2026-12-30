package de.paulherter.swiftly.music.tv

import android.accessibilityservice.AccessibilityServiceInfo
import android.content.Context
import android.view.KeyEvent
import android.view.accessibility.AccessibilityManager
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.Crossfade
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.layout.LastBaseline
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.lerp
import androidx.compose.ui.util.lerp
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.swiftlyCoverGlass
import de.paulherter.swiftly.music.MusicProof
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.Navigation
import de.paulherter.swiftly.music.Pane
import de.paulherter.swiftly.music.PlayerSheet
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.control
import de.paulherter.swiftly.music.core.LyricsState
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.Repeat
import de.paulherter.swiftly.music.core.RowPlace
import de.paulherter.swiftly.music.full
import de.paulherter.swiftly.music.known
import de.paulherter.swiftly.music.playsOn
import de.paulherter.swiftly.music.playsOnGlyph
import de.paulherter.swiftly.music.repeatLabel
import de.paulherter.swiftly.music.shown
import de.paulherter.swiftly.music.small
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.motionReduced
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay

private enum class PlayerPlace { Bar, Shuffle, Previous, Play, Next, Again, Title, Artist, Plus, Lyrics, Device, Queue }

private val InSong = setOf<Any>(PlayerPlace.Title, PlayerPlace.Artist, PlayerPlace.Plus)
private val InTransport = setOf<Any>(PlayerPlace.Shuffle, PlayerPlace.Previous, PlayerPlace.Play, PlayerPlace.Next, PlayerPlace.Again)
private val InGroup = setOf<Any>(PlayerPlace.Lyrics, PlayerPlace.Device, PlayerPlace.Queue)

/** Whether the song has lyrics; a song whose answer is still out keeps the last one's, so nothing flickers. */
internal enum class TvWords { None, Some, Failed }

/** The state of the lyrics as the player takes it in: a request on its way changes nothing. */
internal fun wordsAfter(before: TvWords, state: LyricsState): TvWords = when (state) {
    LyricsState.LOADING -> before
    LyricsState.SYNCED, LyricsState.PLAIN -> TvWords.Some
    LyricsState.FAILED -> TvWords.Failed
    LyricsState.DISABLED, LyricsState.MISSING -> TvWords.None
}

/** What Back does in the player. */
internal enum class TvBackStep { Marker, Beside, Hide, Leave }

/** **Back closes one thing at a time**: the marker, lyrics or queue, the buttons, the player. With TalkBack the buttons never go, so there is no step for them. */
internal fun backStep(marker: Boolean, beside: Boolean, resting: Boolean, spoken: Boolean): TvBackStep = when {
    marker -> TvBackStep.Marker
    beside -> TvBackStep.Beside
    !resting && !spoken -> TvBackStep.Hide
    else -> TvBackStep.Leave
}

private enum class Words { Lyrics, AtRest, Waits, Failed, None }

/**
 * **The big player** (`MusicTVPlayer`): the cover in the middle, below it the time bar and one row, the song with its plus, the free glyphs, the
 * glass group. Lyrics or queue move only the cover to the left; a second press brings it back. After a while without the remote the buttons go and
 * only cover, name and words stay; the next key brings them back and does nothing else.
 *
 * It opens out of the pill: the small cover there is the big one here, and what stands around it comes once it is there.
 */
@Composable
internal fun TvPlayer(session: MusicSession, navigation: Navigation, door: TvDoor) {
    val now = session.shown
    val front = LocalTvFront.current
    val over = LocalTvOver.current
    val places = remember { TvPlaces() }
    val art = remember { TvArt() }
    val seek = rememberTvSeek(session)
    val still = motionReduced()
    LaunchedEffect(now.trackId, now.cover?.full) { if (now.trackId != null) art.load(session.covers, now.cover?.full) }

    /** What the person chose to stand beside the cover; null: the cover alone, in the middle. */
    var side by remember { mutableStateOf(navigation.playerPane ?: when (MusicProof["MusicProofSheet"]) { "queue" -> Pane.Queue; "lyrics" -> Pane.Lyrics; else -> null }) }
    var words by remember { mutableStateOf(wordsAfter(TvWords.Some, session.lyrics.state)) }
    var waits by remember { mutableStateOf(false) }
    val lyrics = session.lyrics.state
    LaunchedEffect(lyrics) { words = wordsAfter(words, lyrics) }
    // A quick answer shows no bars; bars that are there stay long enough to be seen.
    LaunchedEffect(now.trackId, lyrics == LyricsState.LOADING) {
        if (lyrics == LyricsState.LOADING) { if (!waits && words == TvWords.Some) { delay(TvSpec.PLACEHOLDER_AFTER_MS); waits = true } }
        else if (waits) { if (words == TvWords.Some) delay(TvSpec.PLACEHOLDER_LEAST_MS); waits = false }
    }

    var resting by remember { mutableStateOf(false) }
    /** Counts what the person does; each one starts the waiting time anew. */
    var touches by remember { mutableIntStateOf(0) }
    val context = LocalContext.current
    LaunchedEffect(touches, now.playing, seek.marker != null, resting, front) {
        // A scripted run may look at the player with its buttons.
        if (!front || !now.playing || seek.marker != null || resting || MusicProof["MusicProofKeys"] != null || spokenAloud(context)) return@LaunchedEffect
        delay(TvSpec.REST_MS)
        resting = true
    }
    // Paused or going on, from wherever it came: the buttons say so. Opened again while it was still on its way out: with them, as every time.
    val ran = remember { booleanArrayOf(now.playing) }
    LaunchedEffect(now.playing) { if (ran[0] != now.playing) { ran[0] = now.playing; resting = false; touches++ } }
    LaunchedEffect(door.isOpen) { if (door.isOpen) { resting = false; touches++ } }

    BackHandler(front) {
        when (backStep(seek.marker != null, side != null, resting, spokenAloud(context))) {
            TvBackStep.Marker -> seek.discard()
            TvBackStep.Beside -> { side = null; touches++ }
            TvBackStep.Hide -> resting = true
            TvBackStep.Leave -> navigation.playerOpen = false
        }
    }
    // The row or line the focus stood on can go with the song, the pane or the lyrics: then the sign that leads there takes it.
    val home = remember { arrayOf(PlayerPlace.Play) }
    if (side != null) home[0] = if (side == Pane.Queue) PlayerPlace.Queue else PlayerPlace.Lyrics
    val beside = places.last is QueuePlace || places.last is LinePlace || places.last == TvRetry
    TvHolds(places, if (beside) home[0] else PlayerPlace.Play)
    // At rest the lines cannot be focused and the sign holds the focus; awake again, the reader is back on the line, as long as the text is the same.
    val read = remember { arrayOfNulls<Pair<String?, LinePlace>>(1) }
    val line = { last: Any? -> ((last as? LinePlace) ?: read[0]?.takeIf { it.first == now.trackId }?.second)?.index }
    LaunchedEffect(resting) {
        if (resting) { read[0] = (places.last as? LinePlace)?.let { now.trackId to it }; return@LaunchedEffect }
        val back = read[0]?.takeIf { it.first == now.trackId && side == Pane.Lyrics }?.second
        if (back != null) places.take(back, PlayerPlace.Lyrics)
        read[0] = null
    }
    val failed = side == Pane.Lyrics && words == TvWords.Failed
    LaunchedEffect(failed) { if (failed && front && places.at == PlayerPlace.Lyrics) places.take(TvRetry, PlayerPlace.Lyrics) }
    // A scripted run opens it from outside.
    LaunchedEffect(navigation.playerSheet, front) { navigation.playerSheet?.let { if (front) { navigation.playerSheet = null; over.player(session, navigation, it) } } }

    val act: (() -> Unit) -> Unit = { run -> touches++; run() }
    val more = { if (now.trackId != null) act { over.player(session, navigation) } }
    /** The key that woke the buttons belongs to that until it is released. */
    val waking = remember { intArrayOf(0) }
    // What stands around the cover comes once the cover is nearly there. It is never out of the tree, so the focus can stand on it at once.
    val around = remember { Animatable(0f) }
    LaunchedEffect(door.isOpen) { if (door.isOpen) { if (!still) delay(TvSpec.CONTENT_AFTER_MS); around.animateTo(1f, Motion.change()) } else around.animateTo(0f, Motion.select()) }
    Box(Modifier.fillMaxSize().menuKey(more).onPreviewKeyEvent { event ->
        val key = event.nativeKeyEvent
        val down = key.action == KeyEvent.ACTION_DOWN
        when {
            !touchesScreen(key.keyCode) -> false
            resting && down -> { resting = false; touches++; waking[0] = key.keyCode; true }
            waking[0] == key.keyCode && (!down || key.repeatCount > 0) -> { if (!down) waking[0] = 0; true }
            else -> { waking[0] = 0; if (down) touches++; false }
        }
    }) {
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = door.travel.value }.background(Theme.reason)) {
            Crossfade(art.ground, animationSpec = Motion.change(), label = "ground") { CoverWash(it, art.missing, TvSpec.playerShade) }
        }
        PlayerCover(art, session.shown.cover?.small, door, side != null, still)
        val rest by animateFloatAsState(if (resting) 1f else 0f, motion(SwiftlyMotion.Role.Standard), label = "rest")
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = around.value }) {
            val travel = with(LocalDensity.current) { if (still) 0 else TvSpec.besideTravel.roundToPx() }
            // It comes once the cover has made room, and goes before the cover comes back.
            AnimatedContent(side, transitionSpec = {
                val comes = tween<Float>(BESIDE_MS, TvSpec.BESIDE_AFTER_MS.toInt(), Motion.soft)
                (fadeIn(comes) + slideInHorizontally(tween(BESIDE_MS, TvSpec.BESIDE_AFTER_MS.toInt(), Motion.soft)) { travel }) togetherWith fadeOut(Motion.select()) using SizeTransform(clip = false)
            }, label = "beside") { pane ->
                TvFront(front && pane == side) {
                    Box(Modifier.fillMaxSize()) {
                        if (pane == Pane.Queue) TvQueue(session, resting, places)
                        else if (pane == Pane.Lyrics) LyricsSide(session, places, words, waits, resting, line(places.last) ?: 0)
                    }
                }
            }
            Song(session, places, rest, more) { id -> act { navigation.playerOpen = false; navigation.open(MusicRoute.Artist(id)) } }
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = 1 - rest }) {
                TvTimeBar(session, seek, places, PlayerPlace.Bar, Modifier.offset(TvSpec.edge, TvSpec.barLineTop - (TvSpec.barField - SwiftlyTokens.TV.Size.trackTv.dp) / 2).width(TvSpec.contentWidth))
                Transport(session, places, act)
                Row(Modifier.align(Alignment.TopEnd).padding(top = TvSpec.groupTop, end = TvSpec.edge).swiftlyCoverGlass(CircleShape)) {
                    val near = places.at in InGroup
                    TvSign(places, PlayerPlace.Lyrics, Glyph.Mic, translated("Songtext"), TvSpec.groupGlyph, near, side == Pane.Lyrics, TvSpec.groupStep, TvSpec.groupHeight) {
                        act {
                            side = if (side == Pane.Lyrics) null else Pane.Lyrics
                            // Without a text the song is asked again: one may have come since.
                            if (side != null && words != TvWords.Some) session.send(PlayerIntent.RetryLyrics)
                        }
                    }
                    TvSign(places, PlayerPlace.Device, session.playsOnGlyph ?: Glyph.Tv, (session.playsOn ?: translated("Dieser Fernseher")) + ", " + translated("Abspielen auf"), TvSpec.groupGlyph, near, session.playsOn != null, TvSpec.groupStep, TvSpec.groupHeight) {
                        act { over.player(session, navigation, PlayerSheet.Devices) }
                    }
                    TvSign(places, PlayerPlace.Queue, Glyph.Queue, translated("Warteschlange"), TvSpec.groupGlyph, near, side == Pane.Queue, TvSpec.groupStep, TvSpec.groupHeight) { act { side = if (side == Pane.Queue) null else Pane.Queue } }
                }
            }
            // Beside the open queue the line would say the same twice.
            val next = session.queue.rows.firstOrNull { it.place == RowPlace.UPCOMING }.takeIf { side != Pane.Queue }
            if (next != null && rest > 0f) Row(Modifier.offset(TvSpec.besideLeft, TvSpec.songNameTop).width(TvSpec.besideWidth).graphicsLayer { alpha = rest }) {
                // On one line with the artist at the left: the same two lines stand here unseen and give the height.
                Column(Modifier.alignBy(LastBaseline)) { BasicText(" ", style = TvType.playerTitle); BasicText(" ", style = TvType.playerArtist) }
                BasicText(listOfNotNull(translated("Als Nächstes (Warteschlange)"), next.title, next.artist).joinToString(" · "), Modifier.weight(1f).alignBy(LastBaseline),
                          TvType.meta.copy(color = White.copy(alpha = TvSpec.quiet), textAlign = TextAlign.End), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

private const val BESIDE_MS = 240

/** **The cover**: large in the middle, or a little smaller at the left with something beside it; before and after that the small one of the pill. With less motion it only fades. */
@Composable
private fun PlayerCover(art: TvArt, small: String?, door: TvDoor, aside: Boolean, still: Boolean) {
    val moved by animateFloatAsState(if (aside) 1f else 0f, door.motion(still), label = "cover")
    val share = door.travel.value
    val pill = if (still) null else door.pill
    val edge = lerp(TvSpec.cover, TvSpec.coverBeside, moved)
    // Drawn at one size and scaled, so nothing is laid out again on the way.
    val corner = if (pill == null) TvSpec.sleeveCorner else lerp(TvSpec.pillCoverCorner, TvSpec.sleeveCorner, share)
    val shrunk = if (pill == null) 1f else with(LocalDensity.current) { lerp(pill.width / TvSpec.cover.toPx(), edge / TvSpec.cover, share) }
    Box(Modifier.size(TvSpec.cover).graphicsLayer {
        val left = lerp(((TvSpec.screenWidth - TvSpec.cover) / 2).toPx(), TvSpec.edge.toPx(), moved)
        val top = lerp(TvSpec.coverTop.toPx(), TvSpec.coverBesideTop.toPx(), moved)
        val scale = if (pill == null) edge / TvSpec.cover else shrunk
        transformOrigin = TransformOrigin(0f, 0f)
        scaleX = scale; scaleY = scale
        translationX = if (pill == null) left else lerp(pill.left, left, share)
        translationY = if (pill == null) top else lerp(pill.top, top, share)
        // Without a pill it has nowhere to come from.
        alpha = if (pill == null) share else 1f
    }) { TvBigCover(art, Modifier.fillMaxSize(), corner = corner / (if (pill == null) edge / TvSpec.cover else shrunk), small = small) }
}

/** The words of the song, or why there are none. */
@Composable
private fun LyricsSide(session: MusicSession, places: TvPlaces, words: TvWords, waits: Boolean, resting: Boolean, from: Int) {
    val front = LocalTvFront.current
    val state = session.lyrics.state
    val face = when {
        words == TvWords.None -> Words.None
        words == TvWords.Failed -> Words.Failed
        waits -> Words.Waits
        else -> if (resting) Words.AtRest else Words.Lyrics
    }
    // Two sizes, two layouts: they pass over instead of growing line by line. Only what stands can be focused.
    Crossfade(face, animationSpec = Motion.change(), label = "lyrics") { one ->
        TvFront(front && one == face) {
            when (one) {
                Words.Lyrics, Words.AtRest -> TvLyrics(session.lyrics, one == Words.AtRest, places, from)
                Words.Waits -> TvLyricsPlaceholder()
                Words.None -> TvBesideLine(translated("Kein Songtext"), TvSpec.noWordsTop, translated(if (state == LyricsState.DISABLED) "Songtexte sind in den Einstellungen ausgeschaltet." else "Zu diesem Song gibt es keinen Text."))
                Words.Failed -> Column(Modifier.fillMaxSize()) {
                    TvBesideLine(translated("Text nicht geladen"), TvSpec.noWordsTop)
                    Box(Modifier.offset(TvSpec.besideLeft, SwiftlyTokens.TV.Spacing.lg.dp).width(TvSpec.besideWidth), contentAlignment = Alignment.Center) {
                        TvButton(places, TvRetry, translated("Erneut versuchen"), Modifier.width(TvSpec.noWordsButton), loading = state == LyricsState.LOADING) { session.send(PlayerIntent.RetryLyrics) }
                    }
                }
            }
        }
    }
}

/**
 * The song at the bottom left with its plus. The title opens what can be done with it, the artist opens the artist. The words stay while the
 * buttons are gone.
 */
@Composable
private fun Song(session: MusicSession, places: TvPlaces, rest: Float, more: () -> Unit, artist: (String) -> Unit) = Row(Modifier.offset(TvSpec.edge, TvSpec.songNameTop), Arrangement.spacedBy(TvSpec.songNameToPlus), Alignment.CenterVertically) {
    val now = session.shown
    val near = places.at in InSong && rest == 0f
    val known = now.known.firstOrNull()?.first
    Column(Modifier.widthIn(max = TvSpec.songNameWidth)) {
        Name(places, PlayerPlace.Title, now.title, TvType.playerTitle, near, 1f, rest > 0f, translated("Mehr"), more)
        val line = now.artist
        if (line != null) {
            if (known != null) Name(places, PlayerPlace.Artist, line, TvType.playerArtist, near, TvSpec.quiet, rest > 0f, translated("Zum Künstler")) { artist(known) }
            else BasicText(line, Modifier.alpha(TvSpec.quiet), TvType.playerArtist, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
    Box(Modifier.graphicsLayer { alpha = 1 - rest }) {
        TvPress(places, PlayerPlace.Plus, { session.control(PlayerIntent.ToggleFavourite) }, Modifier.focusProperties { left = places.door(PlayerPlace.Title) }, label = translated(if (now.favourite) "In Lieblingssongs" else "Zu Lieblingssongs hinzufügen"), on = now.favourite, scale = TvSpec.signFocus) { focused ->
            val light by animateFloatAsState(if (focused || !near) 1f else TvSpec.signBeside, motion(SwiftlyMotion.Role.Focus), label = "plus light")
            val on by animateFloatAsState(if (now.favourite) 1f else 0f, motion(SwiftlyMotion.Role.Toggle), label = "plus")
            Box(Modifier.size(TvSpec.signPlus, TvSpec.signBox).graphicsLayer { alpha = light }, contentAlignment = Alignment.Center) {
                Symbol(Glyph.Plus, TvSpec.signPlus, Modifier.graphicsLayer { alpha = 1 - on }, color = White)
                // The iPhone's tick inside its disc.
                Box(Modifier.size(TvSpec.signPlus).graphicsLayer { alpha = on }.background(Theme.accent, CircleShape), contentAlignment = Alignment.Center) {
                    Symbol(Glyph.Checkmark, TvSpec.signPlus * TICK, color = SwiftlyTokens.Colors.textOnAccent.color)
                }
            }
        }
    }
}

private const val TICK = 0.6f

/** The song's words as a button: the focused one grows a little and stands at full strength while the rest of its row steps back. */
@Composable
private fun Name(places: TvPlaces, key: Any, text: String, style: TextStyle, near: Boolean, quiet: Float, resting: Boolean, hint: String, action: () -> Unit) =
    TvPress(places, key, action, label = "$text, $hint", scale = if (resting) 1f else TvSpec.songGrow, origin = TransformOrigin(0f, 0.5f)) { here ->
        val light by animateFloatAsState(if (resting) quiet else if (here) 1f else if (near) TvSpec.signBeside else quiet, motion(SwiftlyMotion.Role.Focus), label = "name")
        BasicText(text, Modifier.graphicsLayer { alpha = light }, style, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }

/** The free glyphs, each at its drawn distance from the middle. */
@Composable
private fun Transport(session: MusicSession, places: TvPlaces, act: (() -> Unit) -> Unit) = Box(Modifier.offset(y = TvSpec.signMiddle - TvSpec.signBox / 2)) {
    val now = session.shown
    val near = places.at in InTransport
    fun at(off: Dp) = Modifier.offset(x = TvSpec.screenWidth / 2 + off - TvSpec.signBox / 2)
    Box(at(-TvSpec.signModeOff)) { TvSign(places, PlayerPlace.Shuffle, Glyph.Shuffle, translated("Zufall"), TvSpec.signMode, near, now.shuffle, rest = TvSpec.signModeRest) { act { session.control(PlayerIntent.SetShuffle(!now.shuffle)) } } }
    Box(at(-TvSpec.signSkipOff)) { TvSign(places, PlayerPlace.Previous, Glyph.Skip, translated("Vorheriger Titel"), TvSpec.signSkip, near, mirrored = true) { act { session.control(PlayerIntent.Previous) } } }
    Box(at(0.dp)) {
        TvPress(places, PlayerPlace.Play, { act { session.control(PlayerIntent.Toggle) } }, label = translated(if (now.playing) "Pause" else "Abspielen"), scale = TvSpec.signFocus) { focused ->
            val light by animateFloatAsState(if (focused || !near) 1f else TvSpec.signBeside, motion(SwiftlyMotion.Role.Focus), label = "play light")
            val plays by animateFloatAsState(if (now.playing) 1f else 0f, motion(SwiftlyMotion.Role.Select), label = "play")
            val still = motionReduced()
            fun swap(share: Float): Float = if (still) 1f else TvSpec.glyphSwap + (1 - TvSpec.glyphSwap) * share
            Box(Modifier.size(TvSpec.signBox).graphicsLayer { alpha = light }, contentAlignment = Alignment.Center) {
                if (now.loadingVisible) SwiftlySpinner(color = White, diameter = TvSpec.signSkip.value)
                else {
                    Symbol(Glyph.Play, TvSpec.signPlay, Modifier.graphicsLayer { alpha = 1 - plays; val size = swap(1 - plays); scaleX = size; scaleY = size }, color = White)
                    Symbol(Glyph.Pause, TvSpec.signPlay, Modifier.graphicsLayer { alpha = plays; val size = swap(plays); scaleX = size; scaleY = size }, color = White)
                }
            }
        }
    }
    Box(at(TvSpec.signSkipOff)) { TvSign(places, PlayerPlace.Next, Glyph.Skip, translated("Nächster Titel"), TvSpec.signSkip, near) { act { session.control(PlayerIntent.Next) } } }
    Box(at(TvSpec.signModeOff)) { TvSign(places, PlayerPlace.Again, if (now.repeat == Repeat.ONE) Glyph.RepeatOne else Glyph.Repeat, repeatLabel(now.repeat), TvSpec.signMode, near, now.repeat != Repeat.OFF, rest = TvSpec.signModeRest) { act { session.control(PlayerIntent.CycleRepeat) } } }
}

/**
 * **A free glyph**: white, or the accent while it is [on]; no disc and no glass of its own. Its focus is the glyph itself, larger and at full strength
 * while the others of its row step back ([near]: the focus is somewhere in this row).
 */
@Composable
private fun TvSign(places: TvPlaces, key: Any, glyph: Glyph, label: String, size: Dp, near: Boolean, on: Boolean? = null, width: Dp = TvSpec.signBox, height: Dp = TvSpec.signBox, rest: Float = 1f, mirrored: Boolean = false, action: () -> Unit) =
    TvPress(places, key, action, label = label, on = on, scale = TvSpec.signFocus) { focused ->
        val light by animateFloatAsState(if (focused) 1f else (if (on == true) 1f else rest) * (if (near) TvSpec.signBeside else 1f), motion(SwiftlyMotion.Role.Focus), label = "sign")
        Box(Modifier.size(width, height).graphicsLayer { alpha = light }, contentAlignment = Alignment.Center) {
            Symbol(glyph, size, if (mirrored) Modifier.graphicsLayer { scaleX = -1f } else Modifier, color = if (on == true) Theme.accent else White)
        }
    }

/** TalkBack reads what stands there: then nothing may go away by itself. */
private fun spokenAloud(context: Context): Boolean =
    context.getSystemService(AccessibilityManager::class.java)?.getEnabledAccessibilityServiceList(AccessibilityServiceInfo.FEEDBACK_SPOKEN)?.isNotEmpty() == true
