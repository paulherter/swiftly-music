package de.paulherter.swiftly.music

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyCrossfade
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.SwiftlyVisibility
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.core.NowPart
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** Under this height there is no room for the tablet's player: a phone on its side. */
internal val WideBigFrom = 560.dp

/**
 * **Where everything stands in the tablet's big player** (iOS `WideBigLayout`). On its side: the cover on the left, the open pane on the
 * right, both shrinking together on a smaller tablet; without a pane the cover stands in the middle. Upright: a large cover, and with a
 * pane a small one over it beside the name, as on the phone.
 */
private class BigLayout(val width: Dp, val height: Dp, split: Boolean, top: Dp) {
    private val upright = height > width
    /** The small cover with the name beside it. */
    val small = upright && split
    private val share = (inner / (CoverMost + Gap + PaneMost)).coerceIn(0f, 1f)
    private val inner: Dp get() = (width - LineSide * 2).coerceAtLeast(0.dp)
    private val column = min(SmallColumn, inner)

    val title = if (small) 24f else if (upright) 34f else 30f
    val artist = if (small) 18f else if (upright) 22f else 20f
    val plus = if (upright && !small) 28f else 26f
    val corner = if (small) 14.dp else if (upright) 30.dp else SwiftlyCorner.card.dp
    /** A line of the lyrics, smaller where the whole player is. */
    val lyrics = maxOf(40f * if (upright) minOf(1f, width / UprightPage) else share, 26f)

    val coverX: Dp
    val coverY: Dp
    val side: Dp
    val nameX: Dp
    val nameY: Dp
    val nameWidth: Dp
    val nameHeight: Dp
    val paneX: Dp
    val paneY: Dp
    val paneWidth: Dp
    val paneHeight: Dp

    init {
        val roomTop = top + SwiftlyTokens.Size.playerGlass.dp + SwiftlyTokens.Spacing.lg.dp
        val room = (height - LineBottom - SwiftlyTokens.Spacing.xl.dp - roomTop).coerceAtLeast(0.dp)
        if (small) {
            coverX = (width - column) / 2
            coverY = maxOf(SmallTop, roomTop)
            side = SmallCover
            nameX = coverX + SmallWords
            nameY = coverY
            nameWidth = column - SmallWords
            nameHeight = side
            paneX = coverX
            paneY = coverY + PaneTop
            paneWidth = column
            paneHeight = (roomTop + room - paneY).coerceAtLeast(0.dp)
        } else {
            nameHeight = if (upright) 76.dp else 68.dp
            val wide = if (upright) UprightCover * minOf(1f, width / UprightPage) else if (split) CoverMost * share else min(CoverMost, inner)
            side = min(wide, room - TitleTop - nameHeight).coerceAtLeast(0.dp)
            coverX = (width - side - if (split) (Gap + PaneMost) * share else 0.dp) / 2
            coverY = roomTop + (room - side - TitleTop - nameHeight) / 2
            nameX = coverX
            nameY = coverY + side + TitleTop
            nameWidth = side
            paneX = coverX + side + Gap * share
            paneY = coverY
            paneWidth = PaneMost * share
            paneHeight = nameY + nameHeight - coverY
        }
    }

    companion object {
        val Top = 40.dp
        val Edge = 20.dp
        val LineSide = 96.dp
        val LineBottom = 112.dp
        val RowBottom = 52.dp
        val DiscStep = 8.dp
        /** The first line of the lyrics stands this far under the pane's edge and comes in over it. */
        val LyricsEdge = 48.dp
        private val Gap = 80.dp
        private val PaneMost = 584.dp
        private val TitleTop = 32.dp
        private val CoverMost = 520.dp
        private val UprightCover = 800.dp
        private val UprightPage = 1032.dp
        private val SmallCover = 96.dp
        private val SmallTop = 124.dp
        private val SmallColumn = 760.dp
        private val SmallWords = 116.dp
        private val PaneTop = 128.dp
    }
}

/** Bare glyphs, as on the phone. */
private val GLYPH = 22.dp
private const val SKIP = 30f
private const val PLAY = 46f
private const val BOX = 64f
private val Step = 88.dp
/** Previous to shuffle and next to repeat, middle to middle. */
private val Outer = 76.dp
/** From this width shuffle and repeat stand beside the transport; under it they lead the menu. */
private val ExtrasFrom = 600.dp
/** The room of a time beside the line. */
private val Times = BigLayout.LineSide - BigLayout.Edge - SwiftlyTokens.Spacing.md.dp

/** **The tablet's big player** (iOS `WideBigPlayer`): cover and pane side by side, the time line over the whole width, the transport in the middle under it. */
@Composable
internal fun WideBigPlayer(session: MusicSession, navigation: Navigation, now: NowPart, pane: Pane?, toggle: (Pane) -> Unit) {
    // The buttons of the system lie lower than the row; where they are high the page ends above them.
    val lift = (navigationBar() - BigLayout.Edge).coerceAtLeast(0.dp)
    BoxWithConstraints(Modifier.fillMaxSize().padding(bottom = lift)) {
        val extras = maxWidth >= ExtrasFrom
        val top = maxOf(BigLayout.Top, statusBar() + SwiftlyTokens.Spacing.sm.dp)
        val at = BigLayout(maxWidth, maxHeight, pane != null, top)
        Song(session, navigation, now, at, rests = pane == null)
        // The place beside the cover also while the pane goes.
        val beside = if (pane != null) at else BigLayout(maxWidth, maxHeight, true, top)
        SwiftlyCrossfade(pane, Modifier.offset(beside.paneX, beside.paneY).size(beside.paneWidth, beside.paneHeight), "pane") { shown ->
            val fall = if (shown == Pane.Lyrics && session.lyrics.credited) 0.dp else PaneEdge.bottom
            when (shown) {
                null -> Unit
                // One large line comes in over its own height.
                Pane.Lyrics -> WideLyrics(session, LyricsLook(size = beside.lyrics, wide = true, edge = BigLayout.LyricsEdge), Modifier.softEdges(rise = BigLayout.LyricsEdge, fall = fall))
                Pane.Queue -> QueuePane(session, QueueForm.Big, Modifier.softEdges(rise = 0.dp, fall = fall))
            }
        }
        TopRow(navigation, extras, Modifier.padding(top = top))
        Foot(session, now, extras, pane, toggle, Modifier.align(Alignment.BottomCenter))
        ProblemLine(session, now, maxHeight - BigLayout.LineBottom - SwiftlyTokens.Spacing.xl.dp)
    }
}

/** Cover and name glide to their place when a pane opens. */
@Composable
private fun Song(session: MusicSession, navigation: Navigation, now: NowPart, at: BigLayout, rests: Boolean) {
    val x by animateDpAsState(at.coverX, motion(SwiftlyMotion.Role.Standard), label = "coverX")
    val y by animateDpAsState(at.coverY, motion(SwiftlyMotion.Role.Standard), label = "coverY")
    val side by animateDpAsState(at.side, motion(SwiftlyMotion.Role.Standard), label = "cover")
    val nameX by animateDpAsState(at.nameX, motion(SwiftlyMotion.Role.Standard), label = "nameX")
    val nameY by animateDpAsState(at.nameY, motion(SwiftlyMotion.Role.Standard), label = "nameY")
    SongPicture(now.cover?.full, Modifier.offset(x, y).size(side).resting(now, rests).clip(smoothRoundedShape(at.corner)), 72.dp)
    Row(Modifier.offset(nameX, nameY).size(at.nameWidth, at.nameHeight), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), Alignment.CenterVertically) {
        Names(navigation, now, at.title, at.artist, Modifier.weight(1f), gap = SwiftlyTokens.Spacing.xs.dp)
        // The plus ends where the cover ends.
        NowPlus(session, now, Modifier.offset(x = (SwiftlyTokens.Size.playerGlass.dp - at.plus.dp) / 2), at.plus.dp, SwiftlyTokens.Size.playerGlass.dp)
    }
}

/** As on the phone: close on the left, the menu on the right, bare glyphs. */
@Composable
private fun TopRow(navigation: Navigation, extras: Boolean, modifier: Modifier) =
    Row(modifier.fillMaxWidth().padding(horizontal = BigLayout.Edge).height(SwiftlyTokens.Size.playerGlass.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        BarGlyph(Glyph.AngleDown, translated("Schließen"), GLYPH) { navigation.playerOpen = false }
        val open = LocalPlayerMenu.current
        BarGlyph(Glyph.More, translated("Mehr"), GLYPH) { open(PlayerSheet.More, if (extras) MenuLead.None else MenuLead.Modes, WideMenuEdge.Trailing) }
    }

/** The time line with its times at both ends, under it the glyphs and the transport. */
@Composable
private fun Foot(session: MusicSession, now: NowPart, extras: Boolean, pane: Pane?, toggle: (Pane) -> Unit, modifier: Modifier) = Box(modifier.fillMaxWidth().padding(horizontal = BigLayout.Edge), contentAlignment = Alignment.BottomCenter) {
    val touch = SwiftlyTokens.Size.controlHeight.dp
    Seeking(session, now) { at, duration, bar ->
        Row(Modifier.fillMaxWidth().padding(bottom = BigLayout.LineBottom - touch / 2).height(touch), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
            SongTime(clock(at), Times, TextAlign.Start)
            bar(Modifier.weight(1f))
            SongTime(if (duration > 0) "\u2212" + clock((duration - at).coerceAtLeast(0.0)) else "", Times, TextAlign.End)
        }
    }
    Box(Modifier.fillMaxWidth().padding(bottom = BigLayout.RowBottom - BOX.dp / 2).height(BOX.dp), contentAlignment = Alignment.Center) {
        Row(Modifier.align(Alignment.CenterStart), Arrangement.spacedBy(BigLayout.DiscStep)) {
            BarGlyph(Glyph.Mic, translated("Songtext"), GLYPH, pane == Pane.Lyrics) { toggle(Pane.Lyrics) }
            BarGlyph(Glyph.Queue, translated("Warteschlange"), GLYPH, pane == Pane.Queue) { toggle(Pane.Queue) }
        }
        TransportRow(session, now, SKIP, PLAY, BOX, Step - BOX.dp)
        if (extras) {
            Box(Modifier.offset(x = -Step - Outer)) { ShuffleGlyph(session, GLYPH) }
            Box(Modifier.offset(x = Step + Outer)) { RepeatGlyph(session, GLYPH) }
        }
        val open = LocalPlayerMenu.current
        val away = session.playsOn
        Box(Modifier.align(Alignment.CenterEnd)) {
            BarGlyph(session.playsOnGlyph ?: thisDevice(), listOfNotNull(away, session.devicesTitle).joinToString(), GLYPH, away != null) { open(PlayerSheet.Devices, MenuLead.None, WideMenuEdge.Trailing) }
            // From the glyph's own edge inwards, so a long name stays on the screen.
            SwiftlyVisibility(away != null, Modifier.align(Alignment.TopEnd).offset(y = SwiftlyTokens.Size.playerGlass.dp).clearAndSetSemantics { }, fadeIn(motion(SwiftlyMotion.Role.Toggle)), fadeOut(motion(SwiftlyMotion.Role.Toggle))) {
                BasicText(away.orEmpty(), Modifier.requiredWidth(SwiftlyTokens.Size.playerGlass.dp).wrapContentWidth(Alignment.End, unbounded = true).widthIn(max = WideBar.nameMost),
                          fixed(12f, TypeWeight.Medium).copy(color = Theme.accent), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}
