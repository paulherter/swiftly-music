package de.paulherter.swiftly.music.tv

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.Cover
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.Naming
import de.paulherter.swiftly.music.Note
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.core.PickerRow
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.music.core.PlaylistEditScreen
import de.paulherter.swiftly.music.small
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Texts
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

// "Zu Playlist hinzufügen" (`MusicTVPlaylistPick.swift`), the name of a new one, and every question: one panel in the middle of the page.

/** What the panel shows; [id] tells two of them apart. */
private sealed interface EditPage {
    val id: Any

    /** [rows] null: still loading. */
    class Picker(val title: String, val newLabel: String, val rows: List<PickerRow>?) : EditPage { override val id: Any get() = "picker" }
    class Ask(override val id: Any, val title: String, val text: String?, val label: String, val run: () -> Unit) : EditPage
    class Name(val naming: Naming) : EditPage { override val id: Any get() = naming }
}

/** The name lies over the picker it came out of, a question of a page over everything else. */
private fun MusicSession.editPage(): EditPage? {
    naming?.let { return EditPage.Name(it) }
    question?.let { asked -> return EditPage.Ask(asked, asked.title, asked.text, asked.label) { question = null; asked.run() } }
    return when (val screen = edit.view.screen) {
        is PlaylistEditScreen.Loading -> EditPage.Picker(translated("Zu Playlist hinzufügen"), translated("Neue Playlist"), null)
        is PlaylistEditScreen.Picker -> EditPage.Picker(screen.title, screen.newLabel, screen.rows)
        is PlaylistEditScreen.AlreadyIn -> EditPage.Ask(screen.playlistId, translated("Schon in der Playlist"), screen.message, screen.addLabel) { edit.send(PlaylistEditIntent.AddAnyway(screen.playlistId)) }
        is PlaylistEditScreen.ConfirmDelete -> EditPage.Ask(screen.playlistId, screen.title, screen.message, screen.actionLabel) { edit.send(PlaylistEditIntent.ConfirmDelete) }
        else -> null
    }
}

/** One step back: from the name to the picker, else the panel goes. */
private fun MusicSession.leaveEdit() {
    if (naming != null) naming = null else if (question != null) question = null else edit.send(PlaylistEditIntent.Close)
}

/** **Everything that changes playlists and every question, over all pages**: opens the panel, and says how it went. */
@Composable
internal fun TvEdits(session: MusicSession, over: TvOver) {
    val screen = session.edit.view.screen
    LaunchedEffect(screen) {
        val said = when (screen) {
            is PlaylistEditScreen.Done -> screen.message
            is PlaylistEditScreen.Offline -> screen.message
            is PlaylistEditScreen.Failed -> screen.message
            else -> null
        }
        if (said != null) { session.note = Note(said); session.edit.send(PlaylistEditIntent.Close) }
    }
    val panel = remember(session) {
        TvPanel(TvPlace.Middle, null, back = { session.leaveEdit(); true }, closed = { session.naming = null; session.question = null; session.edit.send(PlaylistEditIntent.Close) }) { Page(session) }
    }
    val opens = session.naming != null || session.question != null || screen !is PlaylistEditScreen.Closed && screen !is PlaylistEditScreen.Done && screen !is PlaylistEditScreen.Offline && screen !is PlaylistEditScreen.Failed
    LaunchedEffect(opens) { if (opens) over.show(panel) else if (over.open === panel) over.close() }
}

/** The page that stands, also while the core works on the choice and while the panel leaves. */
@Composable
private fun Page(session: MusicSession) {
    val front = LocalTvFront.current
    var last by remember { mutableStateOf<EditPage?>(null) }
    val page = session.editPage()
    LaunchedEffect(page?.id, session.edit.view.screen) { if (page != null) last = page }
    val saves = page == null
    val shown = page ?: last ?: return
    key(shown.id) {
        TvFront(front) {
            when (shown) {
                is EditPage.Picker -> Picker(session, shown, saves)
                is EditPage.Ask -> Ask(shown.title, shown.text, shown.label, session::leaveEdit) { if (!saves) shown.run() }
                is EditPage.Name -> Name(shown.naming, session::leaveEdit) { name -> session.naming = null; shown.naming.submit(name) }
            }
        }
    }
}

@Composable
private fun Title(title: String, modifier: Modifier = Modifier, lines: Int = 1) = BasicText(title, modifier.asHeading(), TvType.pickTitle, maxLines = lines, overflow = TextOverflow.Ellipsis)

// The playlists

private data object PickWaits
private data object PickNew
private data class PickPlace(val id: String)

/** One panel for both: the rows come into the panel that already stands. */
@Composable
private fun Picker(session: MusicSession, page: EditPage.Picker, saves: Boolean) = Column(Modifier.width(TvSpec.panelWidth).height(TvSpec.pickHeight)) {
    val front = LocalTvFront.current
    val rows = page.rows
    val places = remember { TvPlaces() }
    if (rows != null) places.forget(PickWaits)
    Box(Modifier.height(TvSpec.pickHead).padding(horizontal = TvSpec.panelInset), contentAlignment = Alignment.CenterStart) { Title(page.title) }
    key(rows == null) {
        TvFront(front) {
            // What waits holds the focus until the rows are there, so back still closes the panel.
            TvHolds(places, if (rows == null) PickWaits else rows.firstOrNull()?.let { PickPlace(it.id) } ?: PickNew)
            if (rows == null) Box(Modifier.fillMaxSize().place(places, PickWaits).focusable()) { PickShapes() }
            else Playlists(places, page.newLabel, rows, { session.naming = Naming(page.newLabel, translated("Anlegen")) { session.edit.send(PlaylistEditIntent.Create(it)) } }) { if (!saves) session.edit.send(PlaylistEditIntent.AddTo(it)) }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Playlists(places: TvPlaces, newLabel: String, rows: List<PickerRow>, new: () -> Unit, choose: (String) -> Unit) {
    val air = SwiftlyTokens.TV.Spacing.md.dp
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(air, air)) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = TvSpec.pickInset, end = TvSpec.pickInset, top = SwiftlyTokens.TV.Spacing.xs.dp, bottom = air), verticalArrangement = Arrangement.spacedBy(TvSpec.pickRowGap)) {
            item("new") {
                TvRow(places, PickNew, new) { ink, focused ->
                    PickLine({ Box(Modifier.size(TvSpec.pickCover).clip(smoothRoundedShape(SwiftlyTvLook.rowCover.dp)).background(if (focused) Theme.reason.copy(alpha = PLUS_GROUND) else Theme.raised), contentAlignment = Alignment.Center) { Symbol(Glyph.Plus, TvSpec.glyph, color = ink) } }, newLabel, null, ink)
                }
            }
            items(rows, key = { "list-${it.id}" }) { row ->
                TvRow(places, PickPlace(row.id), { choose(row.id) }) { ink, _ -> PickLine({ Cover(row.cover?.small, Modifier.size(TvSpec.pickCover), SwiftlyTvLook.rowCover.dp) }, row.name, row.line, ink) }
            }
        }
    }
}

private const val PLUS_GROUND = 0.1f

@Composable
private fun PickLine(picture: @Composable () -> Unit, name: String, line: String?, ink: Color) =
    Row(Modifier.fillMaxWidth().height(TvSpec.pickRow).padding(horizontal = TvSpec.pickInset), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.md.dp), Alignment.CenterVertically) {
        picture()
        Column(Modifier.weight(1f)) {
            BasicText(name, style = TvType.pickRow.copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (!line.isNullOrEmpty()) BasicText(line, Modifier.alpha(TvSpec.quiet), TvType.meta.copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }

@Composable
private fun PickShapes() = TvLate {
    Column(Modifier.padding(horizontal = TvSpec.pickInset, vertical = SwiftlyTokens.TV.Spacing.xs.dp), Arrangement.spacedBy(TvSpec.pickRowGap)) {
        repeat(TvSpec.pickShapes) {
            Row(Modifier.height(TvSpec.pickRow).padding(horizontal = TvSpec.pickInset), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.md.dp), Alignment.CenterVertically) {
                SwiftlySkeleton(Modifier.size(TvSpec.pickCover), SwiftlyTvLook.rowCover, Theme.raised)
                SwiftlySkeleton(Modifier.size(TvSpec.panelWidth / 3, SwiftlyTokens.TV.Spacing.md.dp), TvSpec.placeholderCorner, Theme.raised)
            }
        }
    }
}

// A question

private enum class AnswerPlace { Cancel, Confirm }

private val ANSWER_HEIGHT = 80.dp
private val ANSWERS_TOP = (SwiftlyTokens.TV.Spacing.md + SwiftlyTokens.TV.Spacing.sm).dp

/** An answer in a panel, as wide as its place; a longer word gets smaller before it is cut. */
@Composable
private fun Answer(places: TvPlaces, place: AnswerPlace, title: String, modifier: Modifier = Modifier, action: () -> Unit) = TvPress(places, place, action, modifier) { focused ->
    Box(Modifier.fillMaxWidth().height(ANSWER_HEIGHT).tvSurface(focused, false, smoothRoundedShape(SwiftlyTvLook.button.dp)).padding(horizontal = SwiftlyTokens.TV.Spacing.md.dp), contentAlignment = Alignment.Center) {
        BasicText(title, style = TvType.disc.copy(color = tvInk(focused)), maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis,
                  autoSize = TextAutoSize.StepBased(minFontSize = TvType.disc.fontSize * 0.8f, maxFontSize = TvType.disc.fontSize))
    }
}

/** The focus always begins on "Abbrechen". */
@Composable
private fun Ask(title: String, text: String?, label: String, cancel: () -> Unit, run: () -> Unit) = Column(Modifier.width(TvSpec.panelWidth).padding(TvSpec.panelInset)) {
    val places = remember { TvPlaces() }
    TvHolds(places, AnswerPlace.Cancel)
    Title(title, lines = 2)
    if (!text.isNullOrEmpty()) BasicText(text, Modifier.padding(top = SwiftlyTokens.TV.Spacing.xs.dp), TvType.meta.copy(color = Theme.fontQuiet), maxLines = 3, overflow = TextOverflow.Ellipsis)
    Row(Modifier.padding(top = ANSWERS_TOP), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp)) {
        Answer(places, AnswerPlace.Cancel, translated("Abbrechen"), Modifier.weight(1f), cancel)
        Answer(places, AnswerPlace.Confirm, label, Modifier.weight(1f), run)
    }
}

// A name

/** The keys of the search at the left, the two buttons beside them. */
@Composable
private fun Name(naming: Naming, cancel: () -> Unit, submit: (String) -> Unit) = Column(Modifier.width(TvSpec.nameWidth).padding(TvSpec.panelInset)) {
    val places = remember { TvPlaces() }
    var words by remember { mutableStateOf(naming.initial) }
    val full = naming.optional || words.isNotBlank()
    TvHolds(places, remember { TvKeys.start(Texts.language) })
    Title(naming.title, Modifier.padding(bottom = SwiftlyTokens.TV.Spacing.lg.dp))
    Row(horizontalArrangement = Arrangement.spacedBy(TvSpec.panelInset)) {
        TvKeyboard(places, words, naming.hint, card = false) { edit -> words = edit(words) }
        Column(Modifier.weight(1f), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp)) {
            Answer(places, AnswerPlace.Confirm, naming.button, Modifier.alpha(if (full) 1f else TvSpec.idleButton)) { if (full) submit(words.trim()) }
            Answer(places, AnswerPlace.Cancel, translated("Abbrechen"), action = cancel)
        }
    }
}
