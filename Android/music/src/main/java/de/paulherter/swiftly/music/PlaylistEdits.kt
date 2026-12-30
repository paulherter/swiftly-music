package de.paulherter.swiftly.music

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalSwiftlyHaptics
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyAskDialog
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.parts.SwiftlyField
import de.paulherter.swiftly.design.parts.SwiftlyFieldCapitalization
import de.paulherter.swiftly.design.parts.SwiftlyToastAction
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.music.core.PlaylistEditScreen
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay

/** A name to type in: for a new playlist or one that is renamed. [optional]: also without one. */
class Naming(val title: String, val button: String, val initial: String = "", val hint: String = translated("Name"), val optional: Boolean = false, val submit: (String) -> Unit)

/** A question; [run] happens on its button. */
class Question(val title: String, val text: String?, val label: String, val symbol: String? = null, val warns: Boolean = true, val run: () -> Unit) {
    /** With a [symbol] the phone asks from below, the icon at its answer; every other question stands in the middle, without one. */
    fun fromBelow(wide: Boolean): Boolean = !wide && symbol != null
}

/** A short word at the top, with a way to take it back. */
class Note(val text: String, val actionLabel: String? = null, val run: () -> Unit = {})

/**
 * **Songs taken out of a playlist one after another, and one way back for all of them** (iOS `SongRemovals`): while the note with
 * "Rückgängig" stands, each further removal joins it; once it has gone, the next one begins anew.
 */
class SongRemovals {
    /** [index]: the row it stood on when it was removed. */
    data class Song(val index: UInt, val id: String, val title: String)

    private var songs = emptyList<Song>()
    private var note: Note? = null

    /** After the song has left the list. */
    fun removed(session: MusicSession, song: Song, restore: (Song) -> Unit) { session.note = joined(session.note, song, restore) }

    internal fun joined(standing: Note?, song: Song, restore: (Song) -> Unit): Note {
        songs = ((if (standing != null && standing === note) songs else emptyList()) + song).takeLast(MOST)
        val text = if (songs.size == 1) translated("„%s“ entfernt", song.title) else translated("%d Songs entfernt", songs.size.toLong())
        // The last one first: every index counts from the list its song left.
        return Note(text, translated("Rückgängig")) { val back = songs.reversed(); songs = emptyList(); back.forEach(restore) }.also { note = it }
    }

    private companion object {
        /** The core remembers this many removed songs (`REMOVED_KEPT`). */
        const val MOST = 200
    }
}

fun MusicSession.newPlaylist() { naming = Naming(translated("Neue Playlist"), translated("Anlegen")) { edit.send(PlaylistEditIntent.Create(it)) } }

fun MusicSession.renamePlaylist(id: String, name: String) {
    naming = Naming(translated("Umbenennen"), translated("Sichern"), name) { edit.send(PlaylistEditIntent.Rename(id, it)) }
}

/** **Everything that changes playlists, over all pages** (iOS `PlaylistEditHost`): where to, the name, the questions, and how it went. */
@Composable
fun PlaylistEdits(session: MusicSession) {
    val screen = session.edit.view.screen
    val close = { session.edit.send(PlaylistEditIntent.Close) }
    val haptics = LocalSwiftlyHaptics.current
    LaunchedEffect(screen) {
        // The list a tick opened has closed.
        if (screen !is PlaylistEditScreen.Loading && screen !is PlaylistEditScreen.Picker) PlusPick.over()
        val said = when (screen) {
            is PlaylistEditScreen.Done -> screen.message.also { haptics.success() }
            is PlaylistEditScreen.Offline -> screen.message
            is PlaylistEditScreen.Failed -> screen.message
            else -> null
        }
        if (said != null) { session.note = Note(said); close() }
    }
    val wide = Theme.windowWide.value
    val picks = screen.takeIf { it is PlaylistEditScreen.Loading || it is PlaylistEditScreen.Picker }
    if (wide) WideWindow(picks, Window.pickerDrop, close) { shown -> WidePicker(session, shown as? PlaylistEditScreen.Picker, close) }
    // Naming a new playlist comes out of the picker: back leads there.
    val named = { session.naming = null }
    if (wide) WideWindow(session.naming, Window.nameDrop, named) { naming -> NameWindow(naming, named) } else EditSheet(session, picks, close, named)
    val question = session.question
    val again = remember(screen) {
        (screen as? PlaylistEditScreen.AlreadyIn)?.let { Question(it.message, null, it.addLabel, "plus", warns = false) { session.edit.send(PlaylistEditIntent.AddAnyway(it.playlistId)) } }
    }
    val below = (again ?: question)?.takeIf { it.fromBelow(wide) }
    AskBelow(below, cancel = { if (below === again) close() else session.question = null }) { if (it !== again) session.question = null; it.run() }
    when {
        below != null -> Unit
        screen is PlaylistEditScreen.AlreadyIn -> Ask(screen.title, screen.message, screen.addLabel, close) { session.edit.send(PlaylistEditIntent.AddAnyway(screen.playlistId)) }
        screen is PlaylistEditScreen.ConfirmDelete -> Ask(screen.title, screen.message, screen.actionLabel, close) { session.edit.send(PlaylistEditIntent.ConfirmDelete) }
        question != null -> Ask(question.title, question.text, question.label, { session.question = null }) { session.question = null; question.run() }
    }
    val note = session.note
    NoticeToast(note?.text, note?.actionLabel?.let { label -> SwiftlyToastAction(label) { session.note = null; note.run() } }) { if (session.note === note) session.note = null }
}

@Composable
private fun Ask(title: String, text: String?, label: String, cancel: () -> Unit, run: () -> Unit) {
    BackHandler(onBack = cancel)
    SwiftlyAskDialog(title, translated("Abbrechen"), label, cancel, run, text = text?.takeIf { it.isNotEmpty() })
}

/** A page of its own that comes from below and goes there again; [value] is what it shows, null while it is closed. [arrived]: whether it stands over everything. */
@Composable
fun <T : Any> RisingPage(value: T?, close: () -> Unit, arrived: (Boolean) -> Unit = {}, content: @Composable (T) -> Unit) {
    // The last value stays drawn on the way down.
    val last = remember { arrayOfNulls<Any>(1) }
    if (value != null) last[0] = value
    AnimatedVisibility(value != null, enter = slideInVertically(Motion.sheet()) { it }, exit = slideOutVertically(Motion.sheet()) { it }) {
        if (value != null) BackHandler(onBack = close)
        val there = transition.currentState == EnterExitState.Visible && transition.targetState == EnterExitState.Visible
        DisposableEffect(there) { arrived(there); onDispose { arrived(false) } }
        @Suppress("UNCHECKED_CAST")
        val shown = (value ?: last[0]) as T?
        Box(Modifier.fillMaxSize().background(Theme.reason).pointerInput(Unit) { detectTapGestures { } }) { if (shown != null) content(shown) }
    }
}

/**
 * **The phone's sheet for both** (iOS `PlaylistEditHost`): the playlists to pick from, or the name to type in. Named out of the list,
 * back leads to the list; the X and a pull down close the sheet.
 */
@Composable
private fun EditSheet(session: MusicSession, picks: PlaylistEditScreen?, close: () -> Unit, named: () -> Unit) {
    val naming = session.naming
    // The last page stays drawn on the way down.
    val last = remember { arrayOfNulls<Any>(1) }
    (naming ?: picks)?.let { last[0] = it }
    val shut = { if (naming != null) named(); if (picks != null) close() }
    val rows = rememberLazyListState()
    PlaceSheet(naming != null || picks != null, shut, onGone = { last[0] = null }) {
        CompositionLocalProvider(LocalPlaceFrame provides PlaceFrame(false, shut)) {
            // One page for the list, whatever it holds: its rows come into the page that stands.
            Crossfade(last[0] as? Naming, animationSpec = SwiftlyMotion.reducedFade()) { name ->
                if (name != null) {
                    BackHandler(naming != null && picks != null, named)
                    NamePage(name, named)
                } else Picker(session, last[0] as? PlaylistEditScreen.Picker, rows, close)
            }
        }
    }
}

@Composable
private fun Picker(session: MusicSession, list: PlaylistEditScreen.Picker?, rows: LazyListState, close: () -> Unit) {
    SubPage(list?.title ?: translated("Zu Playlist hinzufügen"), rows.travel(), close) { top ->
        if (list == null) RowsSkeleton(Modifier.padding(top = top))
        else LazyColumn(Modifier.fillMaxSize(), rows, PaddingValues(top = top, bottom = navigationBar() + SwiftlyTokens.Spacing.xl.dp)) { picks(session, list) }
    }
}

/** The same as a window over the page (iOS `WidePlaylistPicker`). */
@Composable
private fun WidePicker(session: MusicSession, list: PlaylistEditScreen.Picker?, close: () -> Unit) = BoxWithConstraints {
    Column(Modifier.width(Window.picker).height(minOf(Window.pickerHeight, maxHeight - Window.pickerAir))) {
        Row(Modifier.fillMaxWidth().padding(start = Theme.edgeSpacing, end = SwiftlyTokens.Spacing.md.dp, top = SwiftlyTokens.Spacing.md.dp, bottom = SwiftlyTokens.Spacing.sm.dp), verticalAlignment = Alignment.CenterVertically) {
            BasicText(list?.title ?: translated("Zu Playlist hinzufügen"), Modifier.weight(1f).semantics { heading() }, swiftlyText(SwiftlyTokens.TypeScale.headingState).copy(color = Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
            GlyphButton(Glyph.Cross, translated("Schließen"), 18.dp, action = close)
        }
        if (list == null) RowsSkeleton() else LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(bottom = SwiftlyTokens.Spacing.lg.dp)) { picks(session, list) }
    }
}

private fun LazyListScope.picks(session: MusicSession, list: PlaylistEditScreen.Picker) {
    // Opened by the tick of a song that is in Lieblingssongs: they stand first and let it go again.
    PlusPick.remove?.let { remove ->
        item("favourites") {
            val out = translated("Aus Lieblingssongs entfernen")
            EntityLine(translated("Lieblingssongs"), null, Modifier.semantics { onClick(out, null) }.rowTap { session.edit.send(PlaylistEditIntent.Close); remove() }) { modifier ->
                Box(modifier.clip(smoothRoundedShape(SwiftlyTokens.Radius.thumb.dp)).background(Theme.area), contentAlignment = Alignment.Center) { Symbol(Glyph.Checkmark, 24.dp, color = Theme.accent) }
            }
        }
    }
    item("new") {
        EntityLine(list.newLabel, null, Modifier.rowTap { session.naming = Naming(list.newLabel, translated("Anlegen")) { session.edit.send(PlaylistEditIntent.Create(it)) } }) { modifier ->
            Box(modifier.clip(smoothRoundedShape(SwiftlyTokens.Radius.thumb.dp)).background(Theme.area), contentAlignment = Alignment.Center) { Symbol(Glyph.Plus, 24.dp, color = Theme.font) }
        }
    }
    items(list.rows, key = { it.id }) { row ->
        EntityLine(row.name, row.line, Modifier.rowTap { session.edit.send(PlaylistEditIntent.AddTo(row.id)) }) { Cover(row.cover?.small, it, SwiftlyTokens.Radius.thumb.dp) }
    }
}

@Composable
private fun NamePage(naming: Naming, close: () -> Unit) {
    var name by remember(naming) { mutableStateOf(naming.initial) }
    var focus by remember(naming) { mutableIntStateOf(0) }
    // The keyboard comes once the page stands, not while it is still rising.
    LaunchedEffect(naming) { delay(STANDS_MS); focus++ }
    val full = name.isNotBlank() || naming.optional
    val send = { if (full) { close(); naming.submit(name.trim()) } }
    SubPage(naming.title, { 0f }, close) { top ->
        Box(Modifier.fillMaxSize().imePadding().padding(top = top), contentAlignment = Alignment.TopCenter) {
            Column(Modifier.padding(horizontal = Theme.edgeSpacing).padding(top = SwiftlyTokens.Spacing.sm.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.page.dp)) {
                SwiftlyField(name, { name = it }, naming.hint, Modifier.fillMaxWidth(), focusRequest = focus, capitalization = SwiftlyFieldCapitalization.Sentences,
                             imeAction = ImeAction.Done, onSubmit = send)
                SwiftlyButton(naming.button, SwiftlyButtonStyle(SwiftlyButtonMode.Primary, look = ButtonLook), send, Modifier.fillMaxWidth(), enabled = full)
            }
        }
    }
}

private const val STANDS_MS = 350L

/** The same as a small window (iOS `WideNameWindow`). */
@Composable
private fun NameWindow(naming: Naming, close: () -> Unit) {
    var name by remember(naming) { mutableStateOf(naming.initial) }
    val full = name.isNotBlank() || naming.optional
    val send = { if (full) { close(); naming.submit(name.trim()) } }
    Column(Modifier.width(Window.name).heightIn(min = Window.nameHeight).padding(SwiftlyTokens.Spacing.xl.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.page.dp)) {
        BasicText(naming.title, Modifier.semantics { heading() }, style = swiftlyText(SwiftlyTokens.TypeScale.headingState).copy(color = Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
        SwiftlyField(name, { name = it }, naming.hint, Modifier.fillMaxWidth(), focusRequest = 1, capitalization = SwiftlyFieldCapitalization.Sentences, imeAction = ImeAction.Done, onSubmit = send)
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp)) {
            SwiftlyButton(translated("Abbrechen"), SwiftlyButtonStyle(SwiftlyButtonMode.Secondary), close, Modifier.weight(1f))
            SwiftlyButton(naming.button, SwiftlyButtonStyle(SwiftlyButtonMode.Primary, look = ButtonLook), send, Modifier.weight(1f), enabled = full)
        }
    }
}
