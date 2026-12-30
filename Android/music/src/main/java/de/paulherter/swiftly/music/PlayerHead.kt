package de.paulherter.swiftly.music

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.lerp
import de.paulherter.swiftly.design.SwiftlyCrossfade
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.music.core.AddSubject
import de.paulherter.swiftly.music.core.NowPart
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.shared.translated

/** The measures of title, artist and plus at their two places (iOS `PlayerHead`). */
private object Head {
    /** The lines keep clear of the plus. */
    val trail = 56.dp
    val coverGap = 14.dp
    val titleHeight = 30.dp
    val artistHeight = 22.dp
    const val TITLE = 24f
    const val ARTIST = 17f
    /** Beside the small cover the title is 17 and the artist 15. */
    const val TITLE_SHARE = 17f / 24f
    const val ARTIST_SHARE = 15f / 17f
    val artistDrop = 32.dp
    val artistDropSmall = 23.dp
    val titleSmall = 8.dp
    /** A title without an artist stands in the middle. */
    val aloneBig = 14.dp
    val aloneSmall = 19.dp
    /** Middle of the plus: from the column's right edge, and in the row of the title. */
    val plusEdge = 11.dp
    val plusBig = 29.dp
}

/** Where a tap on the artist leads: to the one there is, to a choice of several, or nowhere. The page opens once the player is down. */
@Composable
internal fun artistWay(navigation: Navigation, now: NowPart): (() -> Unit)? {
    val menu = LocalMenu.current
    val known = now.known
    return when {
        known.isEmpty() -> now.artistId?.let { id -> { navigation.leavePlayer(MusicRoute.Artist(id)) } }
        known.size == 1 -> ({ navigation.leavePlayer(MusicRoute.Artist(known.first().first)) })
        else -> ({ menu(Menu(translated("Künstler"), known.map { (id, name) -> Act("person", name) { navigation.leavePlayer(MusicRoute.Artist(id)) } }, edge = WideMenuEdge.Leading, narrow = true)) })
    }
}

internal fun albumWay(navigation: Navigation, now: NowPart): (() -> Unit)? = now.albumId?.let { id -> { navigation.leavePlayer(MusicRoute.Album(id)) } }

/** The plus of the song that plays, with the tick in its disc. */
@Composable
internal fun NowPlus(session: MusicSession, now: NowPart, modifier: Modifier = Modifier, glyph: Dp = 22.dp, width: Dp = SwiftlyTokens.Size.controlHeight.dp) {
    val id = now.trackId ?: return
    PlusButton(now.favourite, modifier, glyph, width, PlayerInk.white, disc = true, add = { session.edit.send(PlaylistEditIntent.OpenAdd(AddSubject.Songs(listOf(id)))) }) { session.control(PlayerIntent.ToggleFavourite) }
}

/**
 * **Title, artist and plus** (iOS `PlayerHead`): one set for the whole page, under the big cover or beside the small one. The title opens
 * the album, an artist their page; while the lyrics show, a tap on the lines gives the text the whole height ([full]).
 */
@Composable
internal fun PlayerHead(session: MusicSession, navigation: Navigation, now: NowPart, frame: SheetFrame, head: HeadFlight, lyrics: Boolean, full: Boolean, toggleFull: () -> Unit) {
    val alone = now.artist.isNullOrEmpty()
    val width = (frame.column - Head.trail).coerceAtLeast(0.dp)
    val small = frame.left + SheetSize.headCover + Head.coverGap
    val grow = translated(if (full) "Songtext verkleinern" else "Songtext vergrößern")

    @Composable
    fun line(text: String, style: TextStyle, height: Dp, share: Float, big: Dp, beside: Dp, hint: String, title: Boolean, open: (() -> Unit)?) {
        val act = if (lyrics) toggleFull else open
        Box(Modifier.size(width, height).graphicsLayer {
            val at = head.at
            transformOrigin = TransformOrigin(0f, 0f)
            translationX = lerp(frame.left, small, at).toPx()
            translationY = lerp(big, beside, at).toPx()
            scaleX = mix(1f, share, at)
            scaleY = scaleX
            alpha = head.alpha
        }.semantics(mergeDescendants = true) { contentDescription = text; if (title) heading() }
            .then(if (act != null) Modifier.tap(if (lyrics) grow else hint, action = act) else Modifier), contentAlignment = Alignment.CenterStart) {
            SwiftlyCrossfade(text, label = "songLine") { BasicText(it, style = style, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
    }

    line(now.title, fixed(Head.TITLE, TypeWeight.Bold).copy(color = PlayerInk.white), Head.titleHeight, Head.TITLE_SHARE,
         frame.infoTop + if (alone) Head.aloneBig else 0.dp, frame.headTop + if (alone) Head.aloneSmall else Head.titleSmall,
         translated("Öffnet das Album"), title = true, albumWay(navigation, now))
    if (!alone) line(now.artist.orEmpty(), fixed(Head.ARTIST, TypeWeight.Regular).copy(color = PlayerInk.quiet), Head.artistHeight, Head.ARTIST_SHARE,
         frame.infoTop + Head.artistDrop, frame.headTop + Head.titleSmall + Head.artistDropSmall,
         translated("Öffnet den Künstler"), title = false, artistWay(navigation, now))
    val target = SwiftlyTokens.Size.controlHeight.dp
    NowPlus(session, now, Modifier.graphicsLayer {
        translationX = (frame.left + frame.column - Head.plusEdge - target / 2).toPx()
        translationY = (lerp(frame.infoTop + Head.plusBig, frame.headTop + SheetSize.headCover / 2, head.at) - target / 2).toPx()
        alpha = head.alpha
    })
}

/** What takes the tap on the small cover; the flying one gives way under the finger ([source]). */
@Composable
internal fun CoverBack(frame: SheetFrame, source: MutableInteractionSource, back: () -> Unit) =
    Box(Modifier.offset(frame.left, frame.headTop).width(SheetSize.headCover).height(SheetSize.headCover)
        .semantics { contentDescription = translated("Cover zeigen") }.clickable(source, indication = null, role = Role.Button, onClick = back))
