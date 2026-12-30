package de.paulherter.swiftly.music

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.parts.SwiftlyFixedHeightType
import de.paulherter.swiftly.design.parts.SwiftlyPlayerTransportButton
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.swiftlyMiniGlass
import de.paulherter.swiftly.design.parts.swiftlyZoomSource
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.NowPart
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.Repeat
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** The measures of the floating player (iOS `WideBarMetric`). */
internal object WideBar {
    val height = SwiftlyTokens.Size.playerBar.dp
    /** From the window's lower edge. */
    val bottom = SwiftlyTokens.Spacing.lg.dp
    /** From this width the plus is there. */
    val heartFrom = 680.dp
    /** From this width shuffle and repeat are there too. */
    val extrasFrom = 800.dp
    /** From this width another device stands there with its name. */
    val namedFrom = 980.dp
    val cover = 56.dp
    /** The cover's corner follows the bar's. */
    val coverLead = SwiftlyTokens.Spacing.sm.dp
    val middleMost = 480.dp
    const val middleShare = 0.4f
    const val middleShareNarrow = 0.34f
    val buttonsMiddle = 25.dp
    val timeMiddle = 51.dp
    val timeSlot = 36.dp
    val touch = SwiftlyTokens.Size.controlHeight.dp
    val box = SwiftlyTokens.Size.playerGlass
    val small = 18.dp
    const val skip = 22f
    const val play = 26f
    val right = 20.dp
    val step = 54.dp - box.dp
    val outerGap = 50.dp - box.dp
    val trail = SwiftlyTokens.Spacing.lg.dp
    val nameMost = 120.dp
    /** The tint under another device's name. */
    const val wash = 0.16f
}

/**
 * **The floating player of the tablet** (iOS `WidePlayerBar`), under the whole window: the song on the left, transport and time in the
 * middle, lyrics, queue and devices on the right. What a narrow window leaves out stands in "…". [shown]: what the column shows.
 */
@Composable
internal fun WidePlayerBar(session: MusicSession, navigation: Navigation, shown: WidePane?, choose: (WidePane) -> Unit, modifier: Modifier) {
    val now = session.shown
    if (now.trackId == null) return
    // The bar's height is fixed: its type grows only as far as its two lines have room.
    SwiftlyFixedHeightType {
        BoxWithConstraints(modifier.fillMaxWidth().height(WideBar.height).swiftlyZoomSource(PlayerSlot.id, PlayerSlot.row).menuSpot(MenuPlace.Surface).swiftlyMiniGlass(smoothRoundedShape(SwiftlyCorner.area.dp))
            // What lies under the bar takes no tap through it.
            .pointerInput(Unit) { detectTapGestures { } }) {
            val extras = maxWidth >= WideBar.extrasFrom
            val named = maxWidth >= WideBar.namedFrom
            val middle = minOf(WideBar.middleMost, maxWidth * (if (extras) WideBar.middleShare else WideBar.middleShareNarrow))
            val side = (maxWidth - middle) / 2
            val plus = maxWidth >= WideBar.heartFrom
            CompositionLocalProvider(LocalContentColor provides PlayerInk.white) {
                Song(session, navigation, now, plus, extras, named, Modifier.align(Alignment.CenterStart).width(side))
                Middle(session, now, extras, Modifier.align(Alignment.Center).width(middle))
                Right(session, shown, choose, named, Modifier.align(Alignment.CenterEnd).width(side))
            }
        }
    }
}

@Composable
private fun Song(session: MusicSession, navigation: Navigation, now: NowPart, plus: Boolean, extras: Boolean, named: Boolean, modifier: Modifier) = Row(modifier.padding(start = WideBar.coverLead), verticalAlignment = Alignment.CenterVertically) {
    Row(Modifier.weight(1f).fillMaxHeight().tap(translated("Wiedergabe öffnen")) { navigation.openPlayer() }, Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
        SongPicture(now.cover?.small, Modifier.size(WideBar.cover).clip(smoothRoundedShape(SwiftlyTokens.Radius.tile.dp)), 20.dp)
        Column(Modifier.weight(1f)) {
            BasicText(now.title, style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = PlayerInk.white), maxLines = 1, overflow = TextOverflow.Ellipsis)
            // With room the device's name stands on the right.
            (if (named) now.artist else session.playsOn ?: now.artist)?.let {
                BasicText(it, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = PlayerInk.quiet), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
    if (plus) NowPlus(session, now, glyph = WideBar.small)
    val open = LocalPlayerMenu.current
    BarGlyph(Glyph.More, translated("Mehr"), WideBar.right) { open(PlayerSheet.More, if (extras) MenuLead.None else if (plus) MenuLead.Modes else MenuLead.PlusAndModes, WideMenuEdge.Middle) }
}

@Composable
private fun Middle(session: MusicSession, now: NowPart, extras: Boolean, modifier: Modifier) = Box(modifier.fillMaxHeight()) {
    Seeking(session, now) { at, duration, bar ->
        Row(Modifier.fillMaxWidth().offset(y = WideBar.timeMiddle - WideBar.touch / 2).height(WideBar.touch), Arrangement.spacedBy(SwiftlyTokens.Spacing.xs.dp), Alignment.CenterVertically) {
            SongTime(clock(at), WideBar.timeSlot, TextAlign.Start)
            bar(Modifier.weight(1f))
            SongTime(if (duration > 0) "\u2212" + clock((duration - at).coerceAtLeast(0.0)) else "", WideBar.timeSlot, TextAlign.End)
        }
    }
    // Over the line's touch area: where both reach, the buttons win.
    Row(Modifier.align(Alignment.TopCenter).offset(y = WideBar.buttonsMiddle - WideBar.box.dp / 2).height(WideBar.box.dp), verticalAlignment = Alignment.CenterVertically) {
        if (extras) ShuffleGlyph(session, WideBar.small)
        TransportRow(session, now, WideBar.skip, WideBar.play, WideBar.box, WideBar.step, Modifier.padding(horizontal = if (extras) WideBar.outerGap else 0.dp))
        if (extras) RepeatGlyph(session, WideBar.small)
    }
}

/** Previous, play or pause, next: one size in the bar, another in the big player. */
@Composable
internal fun TransportRow(session: MusicSession, now: NowPart, skip: Float, play: Float, box: Float, gap: Dp, modifier: Modifier = Modifier) = Row(modifier, Arrangement.spacedBy(gap), Alignment.CenterVertically) {
    val waiting = now.loadingVisible
    Transport("backward.end.fill", skip, box, translated("Vorheriger Titel")) { session.control(PlayerIntent.Previous) }
    Box(contentAlignment = Alignment.Center) {
        Transport(if (now.playing) "pause.fill" else "play.fill", play, box, translated(if (waiting) "Lädt" else if (now.playing) "Pause" else "Abspielen"), waiting) { session.control(PlayerIntent.Toggle) }
        if (waiting) SwiftlySpinner(color = PlayerInk.white)
    }
    Transport("forward.end.fill", skip, box, translated("Nächster Titel")) { session.control(PlayerIntent.Next) }
}

@Composable
private fun Transport(symbol: String, size: Float, box: Float, label: String, waiting: Boolean = false, action: () -> Unit) =
    SwiftlyPlayerTransportButton(symbol, size, box, label, PlayerIcon, action, swapQuickly = true, seeThrough = waiting)

/** One of the two times beside the line, which speaks both already. */
@Composable
internal fun SongTime(text: String, width: Dp, align: TextAlign) = BasicText(text, Modifier.width(width).wrapContentWidth(if (align == TextAlign.End) Alignment.End else Alignment.Start, unbounded = true).clearAndSetSemantics { },
    fixed(SwiftlyTokens.TypeScale.captionDefault.size, TypeWeight.Semibold).copy(color = PlayerInk.white, textAlign = align, fontFeatureSettings = "tnum"), maxLines = 1, softWrap = false)

@Composable
internal fun ShuffleGlyph(session: MusicSession, drawn: Dp) {
    val on = session.shownQueue.shuffle
    BarGlyph(Glyph.Shuffle, translated("Zufall"), drawn, on, translated(if (on) "An" else "Aus")) { session.control(PlayerIntent.SetShuffle(!on)) }
}

@Composable
internal fun RepeatGlyph(session: MusicSession, drawn: Dp) {
    val repeat = session.shownQueue.repeat
    BarGlyph(if (repeat == Repeat.ONE) Glyph.RepeatOne else Glyph.Repeat, translated("Wiederholen"), drawn, repeat != Repeat.OFF,
             translated(when (repeat) { Repeat.OFF -> "Aus"; Repeat.ALL -> "Alle"; Repeat.ONE -> "Eins" })) { session.control(PlayerIntent.CycleRepeat) }
}

/** A bare glyph of the players, in the accent while what it stands for is on. */
@Composable
internal fun BarGlyph(symbol: Glyph, label: String, drawn: Dp, on: Boolean = false, state: String? = null, enabled: Boolean = true, rest: Color = PlayerInk.white, action: () -> Unit) {
    val ink by animateColorAsState(if (on) Theme.accent else rest, motion(SwiftlyMotion.Role.Toggle), label = "bar")
    Box(Modifier.size(WideBar.box.dp).alpha(if (enabled) 1f else SwiftlyTokens.State.disabledOpacity).semantics { contentDescription = label; if (state != null) stateDescription = state; if (on) selected = true }.tap(enabled = enabled, action = action), contentAlignment = Alignment.Center) {
        Symbol(symbol, drawn, color = ink)
    }
}

@Composable
private fun Right(session: MusicSession, shown: WidePane?, choose: (WidePane) -> Unit, named: Boolean, modifier: Modifier) =
    Row(modifier.padding(end = WideBar.trail), Arrangement.spacedBy(SwiftlyTokens.Spacing.xs.dp, Alignment.End), Alignment.CenterVertically) {
        BarGlyph(Glyph.Mic, translated("Songtext"), WideBar.right, shown == WidePane.Lyrics) { choose(WidePane.Lyrics) }
        BarGlyph(Glyph.Queue, translated("Warteschlange"), WideBar.right, shown == WidePane.Queue) { choose(WidePane.Queue) }
        val menus = LocalPlayerMenu.current
        val away = session.playsOn
        val said = listOfNotNull(away, session.devicesTitle).joinToString()
        val open = { menus(PlayerSheet.Devices, MenuLead.None, WideMenuEdge.Trailing) }
        if (away == null || !named) BarGlyph(session.playsOnGlyph ?: thisDevice(), said, WideBar.right, away != null, rest = PlayerInk.quiet) { open() }
        else Row(Modifier.height(WideBar.touch).semantics(mergeDescendants = true) { contentDescription = said }.tap(action = open), verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.height(SwiftlyTokens.Size.chipHeight.dp).background(Theme.accent.copy(alpha = WideBar.wash), CircleShape).padding(horizontal = SwiftlyTokens.Spacing.md.dp),
                Arrangement.spacedBy(SwiftlyTokens.Spacing.xs.dp), Alignment.CenterVertically) {
                Symbol(session.playsOnGlyph ?: thisDevice(), WideBar.small, color = Theme.accent)
                BasicText(away, Modifier.widthIn(max = WideBar.nameMost).clearAndSetSemantics { }, swiftlyText(SwiftlyTokens.TypeScale.captionStrong).copy(color = Theme.accent), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
