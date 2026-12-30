package de.paulherter.swiftly.music

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.Dp
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.Symbol as SharedSymbol

/** The three line weights of a drawing: at rest, large and small. */
private class Drawing(val normal: Int, val light: Int, val small: Int)

/**
 * **What only Music draws.** The shared list has no such icons, so each one borrows a shared name that Music uses nowhere else; `own` puts
 * Music's drawing in its place. They have one form only.
 */
internal object MusicGlyph {
    /** iOS `books.vertical`. */
    val Library = Glyph.Store
    /** iOS `stop.circle`. */
    val Stop = Glyph.CrossCircle
    /** iOS `arrow.left.arrow.right`. */
    val Arrows = Glyph.JumpArrows
    /** A filled loudspeaker without waves (iOS `speaker.fill`). */
    val Volume = Glyph.Pill
    /** iOS `gift`. */
    val Gift = Glyph.Tag
    /** iOS `party.popper`. */
    val Confetti = Glyph.Hourglass
    /** iOS `person.crop.circle`. */
    val CircleUser = Glyph.Ring
}

/** What means something else here than in the player: the lyrics' microphone is a singer's, the queue is a list of songs (iOS `music.mic`, `music.note.list`). */
private val own = mapOf(
    Glyph.Mic to Drawing(R.drawable.ic_music_lyrics, R.drawable.ic_music_lyrics_light, R.drawable.ic_music_lyrics_w28),
    Glyph.Queue to Drawing(R.drawable.ic_music_queue, R.drawable.ic_music_queue_light, R.drawable.ic_music_queue_w28),
    MusicGlyph.Library to Drawing(R.drawable.ic_music_library, R.drawable.ic_music_library_light, R.drawable.ic_music_library_w28),
    MusicGlyph.Stop to Drawing(R.drawable.ic_music_stop, R.drawable.ic_music_stop_light, R.drawable.ic_music_stop_w28),
    MusicGlyph.Arrows to Drawing(R.drawable.ic_music_arrows_left_right, R.drawable.ic_music_arrows_left_right_light, R.drawable.ic_music_arrows_left_right_w28),
    MusicGlyph.Volume to Drawing(R.drawable.ic_music_volume, R.drawable.ic_music_volume_light, R.drawable.ic_music_volume_w28),
    MusicGlyph.Gift to Drawing(R.drawable.ic_music_gift, R.drawable.ic_music_gift_light, R.drawable.ic_music_gift_w28),
    MusicGlyph.Confetti to Drawing(R.drawable.ic_music_confetti, R.drawable.ic_music_confetti_light, R.drawable.ic_music_confetti_w28),
    MusicGlyph.CircleUser to Drawing(R.drawable.ic_music_circle_user, R.drawable.ic_music_circle_user_light, R.drawable.ic_music_circle_user_w28),
)

/** The app's symbols: the shared ones, and Music's own drawing where it has one, at the same sizes and weights. */
@Composable
fun Symbol(glyph: Glyph, size: Dp, modifier: Modifier = Modifier, color: Color = Theme.font, filled: Boolean = glyph.filled, description: String? = null) {
    val drawing = own[glyph] ?: return SharedSymbol(glyph, size, modifier, color, filled = filled, description = description)
    Drawn(drawing, size, modifier, color, description)
}

@Composable
private fun Drawn(drawing: Drawing, size: Dp, modifier: Modifier, color: Color, description: String?) {
    val weight = if (size.value >= 34f) drawing.light else if (size.value <= 16f) drawing.small else drawing.normal
    Image(painterResource(weight), null, modifier.requiredSize(size * 1.2f).clearAndSetSemantics { if (description != null) contentDescription = description }, colorFilter = ColorFilter.tint(color))
}
