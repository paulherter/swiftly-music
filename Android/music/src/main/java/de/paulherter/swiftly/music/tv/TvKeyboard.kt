package de.paulherter.swiftly.music.tv

import android.view.KeyEvent
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyGlass
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.parts.swiftlyGlass
import de.paulherter.swiftly.design.parts.swiftlyOnGlass
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Texts
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

// The keyboard on the screen: the letters and rules of the Player's (`SearchKeys` in JellyfinKit), so both apps type the same way.

/** What a key does. */
internal enum class TvKeyKind { Letter, Space, Delete }

/** One key; [span] is how many of the six columns it covers. */
internal data class TvKey(val kind: TvKeyKind, val character: String = "", val span: Int = 1) {
    val place: TvKeyPlace get() = TvKeyPlace(if (kind == TvKeyKind.Letter) character else kind.name)
}

/** A key among the places of a page. */
internal data class TvKeyPlace(val id: String)

/** **What is on the keyboard, and what a press does to the words.** Alphabetical: with a cross of keys one looks for a letter, one does not touch-type. */
internal object TvKeys {
    fun letters(language: String): List<String> = when (language.take(2)) {
        "de" -> "ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÜß"
        "ru" -> "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ"
        else -> "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
    }.plus("1234567890-").map { it.toString() }

    /** Six in a row; the space follows the last letter, delete takes the last row alone. */
    fun rows(language: String): List<List<TvKey>> =
        (letters(language).map { TvKey(TvKeyKind.Letter, it) } + TvKey(TvKeyKind.Space)).chunked(TvSpec.keyColumns) + listOf(listOf(TvKey(TvKeyKind.Delete, span = TvSpec.keyColumns)))

    /** The key the focus begins on. */
    fun start(language: String): TvKeyPlace = rows(language).first().first().place

    private fun startsWord(words: String): Boolean = words.isEmpty() || words.last() == ' ' || words.last() == '-'

    /** Capital at the start of a word, else small: "Tatort Münster". The sharp s stays small, its capital is two letters. */
    fun typed(character: String, words: String): String {
        val capital = character.uppercase()
        return words + if (startsWord(words) && capital.length == 1) capital else character.lowercase()
    }

    /** A space makes sense after a character that is none already. */
    fun spaceFits(words: String): Boolean = words.isNotEmpty() && words.last() != ' '
    fun withSpace(words: String): String = if (spaceFits(words)) "$words " else words

    fun withoutLast(words: String): String {
        if (words.isEmpty()) return words
        return words.substring(0, words.offsetByCodePoints(words.length, -1))
    }

    /** From a real keyboard: letters, digits and the hyphen as the keys here, a space as the space. Anything else is nothing. */
    fun hardware(text: String, words: String): String = text.fold(words) { now, one ->
        if (one == ' ') withSpace(now) else if (one.isLetterOrDigit() || one == '-') typed(one.toString(), now) else now
    }
}

/**
 * **The keyboard on the screen**: the field on top, the keys under it. The field never takes the focus. [change] gets the edit, not the
 * finished words: what is drawn can be a letter behind, and words built from it would lose that letter. [card]: with its own glass under it.
 */
@Composable
internal fun TvKeyboard(places: TvPlaces, words: String, hint: String, modifier: Modifier = Modifier, card: Boolean = true, change: ((String) -> String) -> Unit) {
    val rows = remember(Texts.language) { TvKeys.rows(Texts.language) }
    val surface = if (card) Modifier.width(TvSpec.keyboardWidth).swiftlyGlass(SwiftlyGlass.Level.Knopf, smoothRoundedShape(SwiftlyTvLook.keyboard.dp)).padding(TvSpec.keyboardInset) else Modifier.width(TvSpec.keysWidth)
    Column(modifier.then(surface).typesInto(change), Arrangement.spacedBy(TvSpec.fieldGap)) {
        Field(words, hint)
        Column(Modifier.focusGroup(), Arrangement.spacedBy(TvSpec.keyRowGap)) {
            for (row in rows) Row(Modifier.width(TvSpec.keysWidth), Arrangement.spacedBy(TvSpec.keyGap)) { for (key in row) KeyButton(places, key, words, change) }
        }
    }
}

/** A real keyboard on the TV types into the field too. The keys that press what is focused are none of its letters. */
private fun Modifier.typesInto(change: ((String) -> String) -> Unit): Modifier = onPreviewKeyEvent { event ->
    val key = event.nativeKeyEvent
    val delete = key.keyCode == KeyEvent.KEYCODE_DEL
    if (key.isCtrlPressed || key.isAltPressed || key.isMetaPressed) return@onPreviewKeyEvent false
    // The space bar would press the key under the focus, also with its release.
    if (key.action != KeyEvent.ACTION_DOWN) return@onPreviewKeyEvent delete || key.keyCode == KeyEvent.KEYCODE_SPACE
    if (delete) { change(TvKeys::withoutLast); return@onPreviewKeyEvent true }
    val typed = key.unicodeChar.takeIf { it > 0 }?.toChar() ?: return@onPreviewKeyEvent false
    if (typed != ' ' && typed != '-' && !typed.isLetterOrDigit()) return@onPreviewKeyEvent false
    change { TvKeys.hardware(typed.toString(), it) }
    true
}

@Composable
private fun Field(words: String, hint: String) =
    Row(Modifier.fillMaxWidth().height(TvSpec.fieldHeight).swiftlyOnGlass(CircleShape).padding(horizontal = TvSpec.fieldInset)
            .semantics(mergeDescendants = true) { contentDescription = if (words.isEmpty()) hint else "$hint, $words" },
        Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp), Alignment.CenterVertically) {
        Symbol(Glyph.Magnifier, FIELD_GLYPH, color = White)
        // Words and caret are one piece; too long, its beginning is cut and never the caret. The hint keeps its beginning.
        Box(Modifier.weight(1f).clipToBounds()) {
            Row(Modifier.layout { measurable, room ->
                val line = measurable.measure(if (words.isEmpty()) Constraints(maxWidth = room.maxWidth, maxHeight = room.maxHeight) else Constraints(maxHeight = room.maxHeight))
                layout(minOf(line.width, room.maxWidth), line.height) { line.place(minOf(0, room.maxWidth - line.width), 0) }
            }, verticalAlignment = Alignment.CenterVertically) {
                // A space at the end is only measured when it cannot break.
                if (words.isNotEmpty()) BasicText(words.replace(' ', '\u00A0'), style = TvType.field, maxLines = 1, softWrap = false)
                Spacer(Modifier.size(TvSpec.caretWidth, TvSpec.caretHeight).background(Theme.accent))
                if (words.isEmpty()) BasicText(hint, Modifier.padding(start = SwiftlyTokens.TV.Spacing.xs.dp), TvType.field.copy(color = Theme.fontQuiet), maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis)
            }
        }
    }

private val FIELD_GLYPH = 28.dp
private val DELETE_GLYPH = 36.dp
/** The calm surface of a key that has nothing to do now. */
private const val MUTED = 0.12f

/** Bare quiet characters, dark on the light surface under the focus. */
@Composable
private fun KeyButton(places: TvPlaces, key: TvKey, words: String, change: ((String) -> String) -> Unit) {
    val delete = key.kind == TvKeyKind.Delete
    val muted = key.kind == TvKeyKind.Space && !TvKeys.spaceFits(words)
    val label = when (key.kind) {
        TvKeyKind.Letter -> key.character
        TvKeyKind.Space -> translated("Leerzeichen")
        TvKeyKind.Delete -> translated("Löschen") + ", " + translated("Halten löscht alles")
    }
    TvPress(places, key.place, {
        when (key.kind) {
            TvKeyKind.Letter -> change { TvKeys.typed(key.character, it) }
            TvKeyKind.Space -> change(TvKeys::withSpace)
            TvKeyKind.Delete -> change(TvKeys::withoutLast)
        }
    }, if (delete) Modifier.heldKey { change { "" } } else Modifier, label = label, scale = TvSpec.keyFocus) { focused ->
        val lit = focused && !muted
        val shape = smoothRoundedShape(SwiftlyTvLook.key.dp)
        val ink = if (muted && !focused) Theme.fontVeryQuiet else if (muted || !focused) Theme.fontQuiet else Theme.reason
        Box(Modifier.size(TvSpec.keySide * key.span + TvSpec.keyGap * (key.span - 1), if (delete) TvSpec.fieldHeight else TvSpec.keySide)
                .background(if (lit) FocusWhite else if (focused) White.copy(alpha = MUTED) else Color.Transparent, shape), contentAlignment = Alignment.Center) {
            when (key.kind) {
                TvKeyKind.Letter -> BasicText(key.character, style = TvType.key.copy(color = ink), maxLines = 1)
                TvKeyKind.Space -> Symbol(Glyph.SpaceBar, TvSpec.glyph, color = ink)
                TvKeyKind.Delete -> Symbol(Glyph.Backspace, DELETE_GLYPH, color = ink)
            }
        }
    }
}
