package de.paulherter.swiftly.music

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.ImageUrls
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme

/** The room of a genre's card (iOS `GenreGridTile`). */
val GenreHeight = 72.dp
private val GenreCover = GenreHeight - (SwiftlyTokens.Spacing.sm * 2).dp
/** From this text size on the name may take a second line. */
private const val TWO_LINES_FROM = 1.15f

/** **What a genre looks like** (iOS `GenreLook`): a fixed colour and an icon, both from its name alone, so every device shows the same. */
object GenreLook {
    /** Ten calm tones that carry white text: brick, rust, ochre, moss, teal, sea, indigo, violet, plum, slate. */
    private val tones = listOf(0xFF9B3333, 0xFFBD5021, 0xFF8C6410, 0xFF2E753B, 0xFF177275, 0xFF2266A2, 0xFF3F43A6, 0xFF6D3C9D, 0xFFA23374, 0xFF545358).map { Color(it) }

    fun color(name: String): Color = tones[toneIndex(name, tones.size)]

    /** FNV-1a over the lowercased name: the same on every device and at every launch. */
    fun toneIndex(name: String, count: Int): Int {
        var hash = 2_166_136_261u
        for (byte in name.lowercase().encodeToByteArray()) hash = (hash xor byte.toUByte().toUInt()) * 16_777_619u
        return (hash % count.coerceAtLeast(1).toUInt()).toInt()
    }

    /** By keywords in the name, German and English; the first that fits. */
    private val icons = listOf(
        Glyph.Book to listOf("hörbuch", "hoerbuch", "audiobook", "audio book", "lesung"),
        Glyph.MicFilled to listOf("podcast", "talk", "comedy", "spoken"),
        Glyph.Funkeln to listOf("kinder", "kids", "children", "disney"),
        Glyph.Film to listOf("soundtrack", "score", "film", "movie", "musical", "anime", "game"),
        MusicGlyph.Gift to listOf("weihnacht", "christmas", "holiday", "xmas"),
        Glyph.Mic to listOf("hip hop", "hip-hop", "hiphop", "rap", "trap", "grime", "drill"),
        Glyph.Waveform to listOf("electro", "elektro", "dance", "edm", "house", "techno", "trance", "dubstep", "drum and bass", "dnb", "synth"),
        Glyph.Moon to listOf("lo-fi", "lofi", "chill", "ambient", "sleep", "schlaf", "relax", "meditation", "entspann"),
        Glyph.HeartFilled to listOf("r&b", "rnb", "soul", "funk", "disco", "love", "liebe", "romantic"),
        Glyph.Cup to listOf("jazz", "blues", "swing", "bossa", "lounge", "café", "cafe", "coffee"),
        Glyph.Queue to listOf("klassik", "classic", "orchest", "opera", "oper", "baroque", "barock", "symphon", "piano", "klavier"),
        Glyph.Globe to listOf("reggae", "latin", "latino", "salsa", "afro", "world", "welt", "k-pop", "kpop", "j-pop", "schlager", "volks"),
        MusicGlyph.Confetti to listOf("party", "feier", "fiesta", "celebration", "hits"),
        Glyph.Funkeln to listOf("pop"),
        Glyph.Speaker to listOf("metal", "rock", "punk", "grunge", "hardcore", "emo"),
        Glyph.Star to listOf("indie", "alternative", "alt ", "folk", "country", "singer", "acoustic", "akustik"),
        Glyph.MicFilled to listOf("live", "konzert", "concert"),
    )

    fun icon(name: String): Glyph = name.lowercase().let { key -> icons.firstOrNull { (_, words) -> words.any { it in key } }?.first ?: Glyph.Queue }
}

/** A genre (iOS `GenreGridTile`): its name on its own colour, with its cover whole at the right; without one its icon, large and quiet. */
@Composable
fun GenreCard(name: String, images: ImageUrls?, modifier: Modifier = Modifier, open: () -> Unit) {
    val cover = images?.small
    val route = MusicRoute.Genre(name)
    Box(modifier.tap(action = outOf(route, open)).fillMaxWidth().height(GenreHeight).opensInto(route, SwiftlyCorner.card).clip(smoothRoundedShape(SwiftlyCorner.card.dp)).background(GenreLook.color(name))) {
        if (cover == null) GenreGround(name, GenreHeight)
        else Cover(cover, Modifier.align(Alignment.CenterEnd).padding(end = SwiftlyTokens.Spacing.sm.dp).size(GenreCover), corner = SwiftlyCorner.tileSmall.dp)
        BasicText(name, Modifier.align(Alignment.CenterStart).padding(start = SwiftlyTokens.Spacing.lg.dp, end = if (cover == null) SwiftlyTokens.Spacing.lg.dp else GenreHeight),
                  swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle, fixed = true).copy(color = Theme.font),
                  maxLines = if (LocalDensity.current.fontScale > TWO_LINES_FROM) 2 else 1, overflow = TextOverflow.Ellipsis)
    }
}

/** The ground of a genre. */
@Composable
internal fun GenreGround(name: String, glyph: Dp) = Box(Modifier.fillMaxSize().background(GenreLook.color(name))) {
    // Speech has the plain microphone, in outline like the others; the singer's is `Glyph.Mic`.
    val icon = GenreLook.icon(name)
    Symbol(icon, glyph, Modifier.align(Alignment.TopEnd).offset(10.dp, (-4).dp), color = Color.White.copy(alpha = 0.22f), filled = icon.filled && icon != Glyph.MicFilled)
}
