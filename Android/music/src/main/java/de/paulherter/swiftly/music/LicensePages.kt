package de.paulherter.swiftly.music

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyRow
import de.paulherter.swiftly.design.parts.SwiftlyRowMode
import de.paulherter.swiftly.design.parts.SwiftlySettingGroup
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.LicenseComponent
import de.paulherter.swiftly.shared.LicenseState
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.licenseParagraphs
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

// "Open-Source-Lizenzen" (iOS `WideLicensesPage`, `LicenseView`): what the app carries, and each part with its whole text. The pages fit the
// phone and the tablet's column; a row that opens [SettingsPage.Licenses] is all a place needs.

/** What Swiftly Music ships of the shared list: neither the video player nor what only the Player's app has. */
internal fun musicLicenses(all: List<LicenseComponent>): List<LicenseComponent> = all.filter { it.group != "player" && it.id !in NOT_IN_MUSIC }

/** In the shared list for Android, but only in the Player's package; `LicensesTest` holds the rest against what Music is built with. */
private val NOT_IN_MUSIC = setOf("androidx-player", "inter", "lottie-android", "play-review", "swift-java", "swift-runtime")

/** The parts in this build; empty when the list is missing. */
internal suspend fun licensesHere(context: Context): List<LicenseComponent> =
    withContext(Dispatchers.IO) { LicenseState.load(context)?.let { musicLicenses(it.components) }.orEmpty() }

/** The wording of a licence reads best in a narrow column; the list is as wide as every other page. */
private val Read = Modifier.widthIn(max = Theme.readWidth)

@Composable
internal fun LicensesPage(shell: Shell) {
    val context = LocalContext.current
    // null while the list is read.
    val parts by produceState<List<LicenseComponent>?>(null) { value = licensesHere(context) }
    SettingsFrame(shell, translated("Open-Source-Lizenzen"), flush = true) {
        val list = parts ?: return@SettingsFrame
        if (list.isEmpty()) BasicText(translated("Die Lizenzliste fehlt in dieser Fassung. Du findest sie auf GitHub in THIRD-PARTY-NOTICES.md."), Read.padding(horizontal = Theme.edgeSpacing).padding(top = Theme.groupTop),
                                      swiftlyText(SwiftlyTokens.TypeScale.labelLink).copy(color = Theme.fontQuiet))
        else SwiftlySettingGroup {
            for (part in list) SwiftlyRow(SwiftlyRowMode.Navigation, part.name, under = "${part.licenseShown} · ${part.version}", look = RowLook, action = { shell.open(MusicRoute.License(part.id, part.name)) })
        }
    }
}

/** A part and its texts, each in paragraphs; a text that is not in the app is null. */
private class LicenseRead(val part: LicenseComponent, val texts: List<List<String>?>)

/** One part: what it is, where it comes from, and the wording of its licence, which stays as it is written. */
@Composable
internal fun LicensePage(shell: Shell, id: String, name: String) {
    val context = LocalContext.current
    val read by produceState<LicenseRead?>(null, id) {
        value = withContext(Dispatchers.IO) {
            LicenseState.load(context)?.components?.firstOrNull { it.id == id }?.let { part -> LicenseRead(part, part.texts.map { file -> LicenseState.text(context, file)?.let(::licenseParagraphs) }) }
        }
    }
    val list = rememberLazyListState()
    val first = LocalColumnFirst.current
    val content: @Composable (Dp) -> Unit = { top ->
        // The list of the Rust libraries alone has thousands of paragraphs: only the ones in sight are laid out.
        LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(top = top, bottom = if (first != null) columnEnd() else shell.clearance + SwiftlyTokens.Spacing.xl.dp),
                   horizontalAlignment = if (first != null) Alignment.Start else Alignment.CenterHorizontally) {
            read?.let { here ->
                item("part") { SwiftlySettingGroup(Read, top = 0.dp) { Details(here.part) } }
                here.texts.forEachIndexed { at, text -> licenseText(at, text ?: listOf(translated("Der Text fehlt in dieser Fassung."))) }
            }
        }
    }
    if (first != null) ColumnPage(name, first, list.travel(), shell::back, content) else SubPage(name, list.travel(), shell::back, content = content)
}

@Composable
private fun Details(part: LicenseComponent) {
    val links = LocalUriHandler.current
    Column(Modifier.fillMaxWidth().padding(horizontal = SwiftlyTokens.Spacing.rowPadH.dp, vertical = Theme.rowPadV), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp)) {
        Detail(translated("Fassung"), part.version)
        Detail(translated("Lizenz"), part.licenseShown)
        Detail(translated("Urheber"), part.author)
        Detail(translated("Quelle"), part.source, Modifier.tap { links.openUri(part.source) }, leadsOut = true)
        part.note?.let { BasicText(it, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet)) }
    }
}

@Composable
private fun Detail(name: String, value: String, modifier: Modifier = Modifier, leadsOut: Boolean = false) = Column(modifier.fillMaxWidth().semantics(mergeDescendants = true) { }) {
    BasicText(name, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontVeryQuiet))
    Row(horizontalArrangement = Arrangement.spacedBy(SwiftlyTokens.Spacing.xs.dp), verticalAlignment = Alignment.CenterVertically) {
        BasicText(value, Modifier.weight(1f, fill = false), swiftlyText(SwiftlyTokens.TypeScale.labelLink).copy(color = Theme.font))
        if (leadsOut) Symbol(Glyph.External, 13.dp, color = Theme.font)
    }
}

/** A text in a card of its own, cut into its paragraphs. */
private fun LazyListScope.licenseText(at: Int, paragraphs: List<String>) {
    item("title$at") {
        BasicText(translated("Lizenztext"), Read.fillMaxWidth().padding(horizontal = Theme.edgeSpacing + (SwiftlyTokens.Spacing.rowPadH + SwiftlyTokens.Spacing.xs).dp)
            .padding(top = Theme.groupTop, bottom = SwiftlyTokens.Spacing.md.dp).semantics { heading() }, swiftlyText(SwiftlyTokens.TypeScale.labelTile).copy(color = Theme.fontQuiet))
    }
    itemsIndexed(paragraphs, key = { line, _ -> "$at-$line" }, contentType = { _, _ -> "paragraph" }) { line, paragraph ->
        val above = if (line == 0) SwiftlyTokens.Radius.group.dp else 0.dp
        val below = if (line == paragraphs.lastIndex) SwiftlyTokens.Radius.group.dp else 0.dp
        SelectionContainer(Read.fillMaxWidth().padding(horizontal = Theme.edgeSpacing).background(Theme.groupsArea, smoothRoundedShape(topStart = above, topEnd = above, bottomEnd = below, bottomStart = below))
            .padding(horizontal = SwiftlyTokens.Spacing.rowPadH.dp).padding(top = if (line == 0) Theme.rowPadV else 0.dp, bottom = if (line == paragraphs.lastIndex) Theme.rowPadV else SwiftlyTokens.Spacing.sm.dp)) {
            BasicText(paragraph, Modifier.fillMaxWidth(), swiftlyText(SwiftlyTokens.TypeScale.captionSmall).copy(color = Theme.fontQuiet))
        }
    }
}
