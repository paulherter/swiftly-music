package de.paulherter.swiftly.music

import androidx.compose.animation.Crossfade
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.LocalSwiftlyHaze
import de.paulherter.swiftly.design.parts.SwiftlyCloseButton
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.motionReduced
import de.paulherter.swiftly.shared.translated
import dev.chrisbanes.haze.hazeSource
import dev.chrisbanes.haze.rememberHazeState
import kotlinx.coroutines.CoroutineScope

// The profile on the tablet (iOS `WideSettings` in the player's `ProfileSplit`): it covers the whole window, the list on the left, the
// page of the chosen row on the right with a stack of its own.

/** The measures of the right column (iOS `WideMetric`). */
internal object ColumnSetting {
    val width = 854.dp
    val button = 364.dp
    val equalizer = 328.dp
    val band = 30.dp
    val bandInset = 17.dp
    val newsGlyph = 26.dp
    val newsRow = 42.dp
    val headerWindow = 290.dp
}

/** Inside one of the profile's columns: is it the column's first page? null everywhere else. */
internal val LocalColumnFirst = compositionLocalOf<Boolean?> { null }
internal val inColumn: Boolean @Composable get() = LocalColumnFirst.current != null

/** What stays free under a column's last group. */
@Composable
internal fun columnEnd(): Dp = navigationBar() + (SwiftlyTokens.Spacing.xl + SwiftlyTokens.Spacing.lg).dp

/** One visit of a row's page, with what was opened from it. */
@Stable
internal class ProfilePlace(val page: SettingsPage, val stack: MusicStack)

@Stable
internal class WideProfile(private val scope: CoroutineScope, first: SettingsPage) {
    private var visits = 0
    var place by mutableStateOf(place(first.row))
        private set
    /** The header that is typed in or changed. */
    var header by mutableStateOf<HeaderEdit?>(null)
    /** The question before something is lost. */
    var confirm by mutableStateOf<Question?>(null)

    init { if (first != SettingsPage.Profile) show(first) }

    private fun place(row: SettingsPage) = ProfilePlace(row, MusicStack("profile${visits++}", scope))

    /** A row's own page fades in, also when it is chosen already and something stands on it; a page behind it slides over it. */
    fun show(page: SettingsPage) {
        val row = page.row
        if (row != place.page || (row == page && place.stack.pages.isNotEmpty())) place = place(row)
        if (row != page && page != SettingsPage.Profile) place.stack.push(MusicRoute.Settings(page))
    }
}

/** The row of the list a page belongs to. */
private val SettingsPage.row: SettingsPage
    get() = when (this) {
        SettingsPage.Profile, SettingsPage.Account, SettingsPage.QuickConnect, SettingsPage.AddAccount, SettingsPage.AddServer -> SettingsPage.Account
        SettingsPage.Playback, SettingsPage.Equalizer, SettingsPage.QualityWifi, SettingsPage.QualityCellular, SettingsPage.Crossfade -> SettingsPage.Playback
        SettingsPage.Downloads, SettingsPage.SmartDownloads, SettingsPage.QualityDownload, SettingsPage.SmartBudget -> SettingsPage.Downloads
        SettingsPage.Look, SettingsPage.LookChoice -> SettingsPage.Look
        SettingsPage.Server, SettingsPage.OwnHeaders -> SettingsPage.Server
        SettingsPage.Report, SettingsPage.Fault, SettingsPage.News, SettingsPage.Licenses -> SettingsPage.Report
        SettingsPage.Devices, SettingsPage.ConnectDevice -> SettingsPage.Devices
        SettingsPage.Receive -> SettingsPage.Receive
    }

private val ListMost = 420.dp
private val ListLeast = 340.dp
private const val ListShare = 0.45f

@Composable
internal fun WideProfilePage(shell: Shell, profile: WideProfile) {
    val haze = rememberHazeState()
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val list = minOf(ListMost, maxOf(ListLeast, maxWidth * ListShare))
        Row(Modifier.fillMaxSize().hazeSource(haze).background(Theme.reason)) {
            Box(Modifier.width(list).fillMaxHeight()) { CompositionLocalProvider(LocalColumnFirst provides true) { ProfileList(shell, profile.place.page) } }
            Box(Modifier.width(1.dp).fillMaxHeight().background(Theme.line))
            // A page that slides out stays in its column.
            Box(Modifier.weight(1f).fillMaxHeight().clipToBounds()) {
                Crossfade(profile.place, animationSpec = Motion.toggle(), label = "profile") { place -> Pages(shell, place) }
            }
        }
        CompositionLocalProvider(LocalSwiftlyHaze provides haze) {
            Box(Modifier.align(Alignment.TopEnd).padding(top = statusBar() + Theme.headerTop, end = Theme.edgeSpacing).size(SwiftlyTokens.Size.controlHeight.dp), contentAlignment = Alignment.Center) {
                SwiftlyCloseButton(translated("Schließen"), PlayerIcon, { shell.navigation.profile = null })
            }
        }
        val answered = { profile.confirm = null }
        WideWindow(profile.confirm, null, answered) { question -> ConfirmWindow(question, answered) }
        val close = { profile.header = null }
        WideWindow(profile.header, Window.nameDrop, close) { edit -> HeaderWindow(edit, close) }
    }
}

@Composable
private fun Pages(shell: Shell, place: ProfilePlace) {
    place.stack.holder = rememberSaveableStateHolder()
    place.stack.reduce = motionReduced()
    MusicStackView(place.stack) { page ->
        CompositionLocalProvider(LocalColumnFirst provides (page.route == null)) {
            when (val route = page.route) {
                is MusicRoute.License -> LicensePage(shell, route.id, route.name)
                else -> SettingsRoute(shell, (route as? MusicRoute.Settings)?.page ?: place.page)
            }
        }
    }
}

@Composable
private fun ProfileList(shell: Shell, shown: SettingsPage) {
    val scroll = rememberScrollState()
    val density = LocalDensity.current.density
    ColumnPage(translated("Profil"), first = true, { (scroll.value / density).coerceAtMost(far) }, shell::back) { top ->
        Column(Modifier.fillMaxSize().verticalScroll(scroll).padding(top = top + SwiftlyTokens.Spacing.sm.dp, bottom = columnEnd())) { ProfileGroups(shell, shown) }
    }
}
