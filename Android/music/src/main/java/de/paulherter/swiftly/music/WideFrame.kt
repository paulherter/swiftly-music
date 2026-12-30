package de.paulherter.swiftly.music

import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.parts.LocalSwiftlyTopDisc
import de.paulherter.swiftly.design.parts.SwiftlyAvatar
import de.paulherter.swiftly.design.parts.SwiftlyHeaderGlyph
import de.paulherter.swiftly.design.parts.SwiftlyHeaderSurface
import de.paulherter.swiftly.design.parts.SwiftlySearchField
import de.paulherter.swiftly.design.parts.SwiftlySearchFieldMode
import de.paulherter.swiftly.design.parts.SwiftlyTopBackRest
import de.paulherter.swiftly.design.parts.SwiftlyTopRow
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPage
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPlayer
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.SearchIntent
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

// The frame of every page of the tablet (iOS `WideTopRow`, `WideListPage`): one row on top with the way back, the search field and the
// profile, the page's own title under it.

/** The measures of the tablet (iOS `WideMetric`). */
internal object Wide {
    /** Column, player and top row stand this far from the window's edge. */
    val margin = SwiftlyTokens.Spacing.lg.dp
    val sidebar = 280.dp
    val column = 328.dp
    /** What the page gives the column: the column, its margin and the air before it. */
    val columnRoom = column + margin + SwiftlyTokens.Spacing.sm.dp
    /** From the last line of a page to the player. */
    val clearance = SwiftlyTokens.Spacing.xl.dp
    private val rowTop = 30.dp
    val rowHeight = SwiftlyTokens.Size.searchField.dp
    private val rowBottom = SwiftlyTokens.Spacing.lg.dp
    val startTop = 11.5.dp
    val titleRise = 3.dp
    val titleRow = 46.dp
    /** A title without tools under it. */
    val titleBottom = SwiftlyTokens.Spacing.sm.dp
    val toolRow = 52.dp
    val topFade = 118.dp
    val bottomFade = 132.dp
    /** The page is all dark where the player begins to lie on it. */
    val bottomSolid = (SwiftlyTokens.Spacing.lg + SwiftlyTokens.Spacing.sm) / 132f

    /** The search row's upper edge: clear of the status bar. */
    @Composable
    fun rowTop(): Dp = maxOf(rowTop, statusBar() + SwiftlyTokens.Spacing.sm.dp)

    /** Where a page begins under the search row. */
    @Composable
    fun topRoom(): Dp = rowTop() + rowHeight + rowBottom
}

/** **The row on top of the page**: the field is the search's own, wherever it stands; with the cursor in it the search comes to the front. [sidebar] opens the folded sidebar. */
@Composable
internal fun WideTopRow(shell: Shell, modifier: Modifier = Modifier, sidebar: (() -> Unit)? = null) {
    val navigation = shell.navigation
    val searching = navigation.region == Region.Search
    val deep = navigation.stack.pages.isNotEmpty()
    val focus = LocalFocusManager.current
    val system = LocalOnBackPressedDispatcherOwner.current?.onBackPressedDispatcher
    BackHandler(searching && !deep) { navigation.leaveSearch() }
    // Another place was chosen: the field is empty again.
    LaunchedEffect(searching) { if (!searching) { navigation.searchFocused = false; if (navigation.searchText.isNotEmpty()) shell.search("") } }
    Row(modifier.fillMaxWidth().padding(top = Wide.rowTop()).height(Wide.rowHeight).padding(start = Theme.edgePageWide, end = Wide.margin),
        Arrangement.spacedBy(SwiftlyTopRow.gap), Alignment.CenterVertically) {
        CompositionLocalProvider(LocalSwiftlyTopDisc provides true) {
            if (sidebar != null) SwiftlyHeaderGlyph(slot(Glyph.HandleLines, 20f), Modifier.semantics { contentDescription = translated("Seitenleiste einblenden") }.tap(action = sidebar), SwiftlyHeaderSurface.Glass)
            // Through the system's back: what a page closes first (a playlist being edited) closes here too. Where there is no way back its
            // disc keeps the place, so the field never moves.
            if (deep || searching) BackButton { system?.onBackPressed() } else SwiftlyTopBackRest(slot(Glyph.AngleLeft, 20f))
        }
        SwiftlySearchField(navigation.searchText, shell::search, translated("Songs, Alben und Künstler"), translated("Eingabe löschen"), slot(Glyph.Magnifier, 17f), slot(Glyph.CrossCircleFilled, 17f),
                           Modifier.weight(1f), SwiftlySearchFieldMode.Floating, navigation.searchFocused, { if (it) navigation.search() else navigation.searchFocused = false },
                           { shell.session.search.send(SearchIntent.Submit); focus.clearFocus() })
        Profile(shell)
    }
}

/** The profile picture, as tall as the field; it opens the settings. */
@Composable
private fun Profile(shell: Shell) {
    val account = shell.session.active ?: return
    Box(Modifier.semantics { contentDescription = translated("Profil") }.tap { shell.open(MusicRoute.Settings(SettingsPage.Profile)) }) {
        SwiftlyAvatar(account.userName, SwiftlyTopRow.height, image = account.imageUrl)
    }
}

/** A page under the search row. [title] travels up with the content; without one the content starts right under the row. */
@Composable
internal fun WideFrame(title: String?, offset: () -> Float, trailing: @Composable () -> Unit = {}, below: @Composable () -> Unit = {},
                       content: @Composable (top: Dp) -> Unit) {
    val room = Wide.topRoom()
    val density = LocalDensity.current
    val scale = density.density
    var head by remember { mutableStateOf<Dp?>(null) }
    Box(Modifier.fillMaxSize()) {
        // Its light and its ground stand still while the big player opens; the title goes with the content it scrolls with.
        RecedingContent { if (title == null) content(room + Wide.startTop) else head?.let { content(room + it) } }
        if (title != null) {
            // As large as the content, so both shrink towards the same middle.
            Box(Modifier.fillMaxSize().swiftlyRecedesForPlayer().swiftlyRecedesForPage()) { Column(Modifier.fillMaxWidth().graphicsLayer { translationY = -offset() * scale }.padding(top = room).onSizeChanged { head = with(density) { it.height.toDp() } }
                       .padding(horizontal = Theme.edgeSpacing).padding(top = Wide.titleRise, bottom = Wide.titleBottom)) {
                Row(Modifier.fillMaxWidth().heightIn(min = Wide.titleRow), verticalAlignment = Alignment.CenterVertically) {
                    BasicText(title, Modifier.weight(1f).asHeading(), swiftlyText(SwiftlyTokens.TypeScale.titleTab).copy(color = Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    trailing()
                }
                below()
            } }
        }
        WideTopFade(offset)
    }
}

/** The page runs out into the dark under the search row, once it has scrolled. */
@Composable
internal fun BoxScope.WideTopFade(offset: () -> Float) {
    val current by rememberUpdatedState(offset)
    val scrolled by remember { derivedStateOf { current() > 4f } }
    val shown by animateFloatAsState(if (scrolled) 1f else 0f, motion(SwiftlyMotion.Role.Standard), label = "topFade")
    Box(Modifier.align(Alignment.TopCenter).underColumn().fillMaxWidth().height(Wide.topFade).graphicsLayer { alpha = shown }.background(runOut(up = false)))
}

/** The page runs out into the dark behind the floating player. */
@Composable
internal fun WideBottomFade(modifier: Modifier) = Box(modifier.fillMaxWidth().height(Wide.bottomFade).background(runOut(up = true)))

private fun runOut(up: Boolean): Brush {
    val ground = Theme.reason
    return if (up) Brush.verticalGradient(0f to ground.copy(alpha = 0f), 0.55f to ground.copy(alpha = 0.8f), 1f - Wide.bottomSolid to ground, 1f to ground)
    else Brush.verticalGradient(0f to ground, 0.45f to ground.copy(alpha = 0.8f), 1f to ground.copy(alpha = 0f))
}
