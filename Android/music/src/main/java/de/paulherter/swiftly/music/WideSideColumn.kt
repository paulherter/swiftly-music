package de.paulherter.swiftly.music

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyCrossfade
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.parts.SwiftlyFixedHeightType
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.LyricsState
import de.paulherter.swiftly.music.core.NowPart
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.translated

/** What the column on the right shows; the big player knows the last two. */
internal enum class WidePane { Song, Lyrics, Queue }

/** The measures of the column (iOS `WideSideColumn`, `WideSongPane`, `LyricsCard`). */
private object Side {
    const val fill = 0.06f
    const val edge = 0.14f
    /** From the column's edge to the cover and the cards. */
    val inset = SwiftlyTokens.Spacing.sm.dp
    /** The panes keep the phone's margin of 28; in here a line begins 16 from the column's edge. */
    val pull = Lyrics.side - SwiftlyTokens.Spacing.lg.dp
    /** The small song stands as far from the upper edge as from the sides; the lines run out in that strip. */
    val top = SwiftlyTokens.Spacing.lg.dp
    val cover = 56.dp
    val headHeight = cover + SwiftlyTokens.Spacing.sm.dp
    const val title = 21f
    const val heading = 15f
    val row = 58.dp
    val rowCover = SwiftlyTokens.Size.controlHeight.dp
    val plus = 20.dp
    val chevron = 13.dp
    val picture = smoothRoundedShape(SwiftlyTokens.Radius.tile.dp)
    const val cardLines = 4
    const val cardLine = 17f
    const val cardFill = 0.07f
    const val cardAhead = 0.4f
    val cardGap = 6.dp
}

/**
 * **The column at the right edge** (iOS `WideSideColumn`): the song, its lyrics or the queue, as the two glyphs in the floating player say.
 * It has no switch of its own.
 */
@Composable
internal fun WideSideColumn(session: MusicSession, navigation: Navigation, pane: WidePane, choose: (WidePane) -> Unit, modifier: Modifier) {
    val now = session.shown
    val shape = smoothRoundedShape(SwiftlyCorner.area.dp)
    // The head and the rows have fixed heights: their type grows only as far as it has room.
    SwiftlyFixedHeightType {
        Box(modifier.width(Wide.column).fillMaxHeight().clip(shape).background(PlayerInk.white.copy(alpha = Side.fill))
            .border(SwiftlyTokens.Size.edgeHairline.dp, PlayerInk.white.copy(alpha = Side.edge), shape)
            .pointerInput(Unit) { detectTapGestures { } }) {
            SwiftlyCrossfade(pane, Modifier.fillMaxSize(), "column") { shown ->
                val head: @Composable () -> Unit = { SmallSong(session, navigation, now) }
                // The lines come in under the head's strip and run out at the lower edge; a credit line stands there by itself.
                val lines = Modifier.requiredWidth(Wide.column + Side.pull * 2).softEdges(rise = Side.top, fall = if (shown == WidePane.Lyrics && session.lyrics.credited) 0.dp else PaneEdge.bottom)
                when (shown) {
                    WidePane.Song -> SongPane(session, navigation, now) { choose(WidePane.Lyrics) }
                    WidePane.Lyrics -> WideLyrics(session, LyricsLook(quiet = true, wide = true, edge = Side.top), lines, head)
                    WidePane.Queue -> QueuePane(session, QueueForm.Column, lines, head = head)
                }
            }
        }
    }
}

/** The lyrics beside something else, as tall as their place. */
@Composable
internal fun WideLyrics(session: MusicSession, look: LyricsLook, modifier: Modifier, head: (@Composable () -> Unit)? = null) = BoxWithConstraints(modifier.fillMaxSize()) {
    LyricsPane(session, look, maxHeight, head = head)
}

/** The running song over lyrics and queue: its small cover, its words and the plus. */
@Composable
private fun SmallSong(session: MusicSession, navigation: Navigation, now: NowPart) =
    Row(Modifier.fillMaxWidth().padding(top = Side.top).height(Side.headHeight).padding(start = Lyrics.side, end = Lyrics.side - Side.inset), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp)) {
        SongPicture(now.cover?.small, Modifier.size(Side.cover).clip(Side.picture), 20.dp)
        Words(session, navigation, now, SwiftlyTokens.TypeScale.labelRowTitle.size, TypeWeight.Semibold, Modifier.weight(1f).height(Side.cover))
    }

/** Title and artist, each a way of its own, with the plus beside them. */
@Composable
private fun Words(session: MusicSession, navigation: Navigation, now: NowPart, title: Float, weight: TypeWeight, modifier: Modifier) = Row(modifier, verticalAlignment = Alignment.CenterVertically) {
    Names(navigation, now, title, SwiftlyTokens.TypeScale.captionDefault.size, Modifier.weight(1f), weight)
    NowPlus(session, now, glyph = Side.plus, width = SwiftlyTokens.Size.playerGlass.dp)
}

/** **"Song"**: the cover as wide as the column, its words, a look into the lyrics, its album and who plays. */
@Composable
private fun SongPane(session: MusicSession, navigation: Navigation, now: NowPart, lyrics: () -> Unit) =
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = Side.inset).padding(top = Side.inset, bottom = SwiftlyTokens.Spacing.lg.dp)) {
        SongPicture(now.cover?.full, Modifier.fillMaxWidth().aspectRatio(1f).clip(Side.picture))
        Words(session, navigation, now, Side.title, TypeWeight.Bold, Modifier.padding(start = SwiftlyTokens.Spacing.sm.dp).padding(vertical = SwiftlyTokens.Spacing.md.dp))
        LyricsCard(session, lyrics)
        val album = now.albumId?.let { id -> now.album?.takeIf { it.isNotEmpty() }?.let { id to it } }
        val artists = now.known
        if (album != null || artists.isNotEmpty()) BasicText(translated("Über den Song"),
            Modifier.fillMaxWidth().padding(horizontal = SwiftlyTokens.Spacing.sm.dp).padding(top = SwiftlyTokens.Spacing.xl.dp, bottom = SwiftlyTokens.Spacing.xs.dp).asHeading(), fixed(Side.heading, TypeWeight.Bold).copy(color = PlayerInk.white))
        album?.let { (id, name) ->
            Way(name, translated("Album"), { SongPicture(now.cover?.small, Modifier.size(Side.rowCover).clip(smoothRoundedShape(SwiftlyTokens.Radius.thumb.dp)), 20.dp) }) { navigation.leavePlayer(MusicRoute.Album(id)) }
        }
        for ((id, name) in artists) Way(name, translated("Künstler"), { Cover(null, Modifier.size(Side.rowCover).clip(CircleShape), glyphSize = 20.dp, glyph = Glyph.Person) }) { navigation.leavePlayer(MusicRoute.Artist(id)) }
    }

/** A row that leads somewhere: a picture, a name, a quiet line. */
@Composable
private fun Way(title: String, line: String, picture: @Composable () -> Unit, open: () -> Unit) {
    val source = remember { MutableInteractionSource() }
    Row(Modifier.fillMaxWidth().height(Side.row).rowWash(source, inset = 0.dp).clickable(source, indication = null, role = Role.Button, onClick = open).padding(horizontal = SwiftlyTokens.Spacing.sm.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
        picture()
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
            BasicText(title, style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = PlayerInk.white), maxLines = 1, overflow = TextOverflow.Ellipsis)
            BasicText(line, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = PlayerInk.quiet), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Symbol(Glyph.AngleRight, Side.chevron, color = PlayerInk.quiet)
    }
}

/** **A look into the lyrics** (iOS `LyricsCard`): the line that is sung and the next ones; a tap opens them. Without a text there is no card. */
@Composable
private fun LyricsCard(session: MusicSession, open: () -> Unit) {
    val part = session.lyrics
    if ((part.state != LyricsState.SYNCED && part.state != LyricsState.PLAIN) || part.lines.isEmpty()) return
    val current = part.current?.toInt()
    val first = minOf(current ?: 0, maxOf(part.lines.size - Side.cardLines, 0))
    Column(Modifier.fillMaxWidth().clearAndSetSemantics { contentDescription = translated("Songtext"); role = Role.Button; onClick { open(); true } }.tap(action = open)
        .clip(Side.picture).background(PlayerInk.white.copy(alpha = Side.cardFill)).padding(SwiftlyTokens.Spacing.lg.dp), Arrangement.spacedBy(Side.cardGap)) {
        Row(Modifier.fillMaxWidth().padding(bottom = SwiftlyTokens.Spacing.xs.dp), verticalAlignment = Alignment.CenterVertically) {
            BasicText(translated("Songtext"), Modifier.weight(1f), swiftlyText(SwiftlyTokens.TypeScale.captionStrong).copy(color = PlayerInk.quiet))
            Symbol(Glyph.AngleRight, Side.chevron, color = PlayerInk.quiet)
        }
        for (at in first until minOf(first + Side.cardLines, part.lines.size)) {
            val lit = at == current || part.state == LyricsState.PLAIN
            val ink by animateColorAsState(PlayerInk.white.copy(alpha = if (lit) 1f else Side.cardAhead), motion(SwiftlyMotion.Role.Standard), label = "cardLine")
            BasicText(part.lines[at].text.ifEmpty { "♪" }, style = fixed(Side.cardLine, TypeWeight.Semibold).copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}
