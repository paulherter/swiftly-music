package de.paulherter.swiftly.music.tv

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.parts.SwiftlyAvatar
import de.paulherter.swiftly.design.parts.SwiftlyBackdropMode
import de.paulherter.swiftly.design.parts.SwiftlyDevice
import de.paulherter.swiftly.design.parts.SwiftlyPageBackdrop
import de.paulherter.swiftly.music.Region
import de.paulherter.swiftly.music.SettingsPage
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.VERSION
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.brandName
import de.paulherter.swiftly.music.core.AccountRow
import de.paulherter.swiftly.music.core.MusicSettingsIntent
import de.paulherter.swiftly.music.core.RequestsAvailability
import de.paulherter.swiftly.music.deviceApproval
import de.paulherter.swiftly.music.kbps
import de.paulherter.swiftly.music.kept
import de.paulherter.swiftly.music.keptModel
import de.paulherter.swiftly.music.light
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The areas of the left column; each has its page on the right. */
internal enum class TvSettingsArea { Account, Playback, Look, Server, Help }

/** Every row of the right column by its own name; an account's row is a [TvSettingsAccount]. */
internal enum class TvSettingsSpot {
    AddAccount, AddServer, Approve, AskAtLaunch, SignOut,
    Quality, Similar, Loudness, Crossfade, Equalizer, LyricsOnline, Scrobble,
    Look, CoverTint, Check, SignInAgain, Headers,
    Report, Log, Discord, Licenses,
}

internal data class TvSettingsAccount(val key: String)

/** The rows of the left column that are no area. */
internal enum class TvSettingsLeft { Support, Devices, Receive, Connect, Requests }

/** The rows of a page that can hold the focus, from top to bottom. */
internal fun tvSettingsSpots(area: TvSettingsArea, accounts: List<String>, approves: Boolean): List<Any> = when (area) {
    TvSettingsArea.Account -> accounts.map(::TvSettingsAccount) + listOfNotNull(TvSettingsSpot.AddAccount, TvSettingsSpot.AddServer, TvSettingsSpot.Approve.takeIf { approves },
                                                                               TvSettingsSpot.AskAtLaunch.takeIf { accounts.size > 1 }, TvSettingsSpot.SignOut)
    TvSettingsArea.Playback -> listOf(TvSettingsSpot.Quality, TvSettingsSpot.Similar, TvSettingsSpot.Loudness, TvSettingsSpot.Crossfade, TvSettingsSpot.Equalizer, TvSettingsSpot.LyricsOnline, TvSettingsSpot.Scrobble)
    TvSettingsArea.Look -> listOf(TvSettingsSpot.Look, TvSettingsSpot.CoverTint)
    TvSettingsArea.Server -> listOf(TvSettingsSpot.Check, TvSettingsSpot.SignInAgain, TvSettingsSpot.Headers)
    TvSettingsArea.Help -> listOf(TvSettingsSpot.Report, TvSettingsSpot.Log, TvSettingsSpot.Discord, TvSettingsSpot.Licenses)
}

/** What takes the place of the row [last] that went away: the one that stands there now. Null: it is still there, or never was. */
internal fun tvTookItsPlace(before: List<Any>, now: List<Any>, last: Any?): Any? {
    val at = before.indexOf(last)
    return if (at < 0 || last in now || now.isEmpty()) null else now[minOf(at, now.lastIndex)]
}

/** The area a page of the phone's settings belongs to. */
internal fun tvAreaOf(page: SettingsPage): TvSettingsArea = when (page) {
    SettingsPage.Playback, SettingsPage.Equalizer, SettingsPage.QualityWifi, SettingsPage.Crossfade -> TvSettingsArea.Playback
    SettingsPage.Look, SettingsPage.LookChoice -> TvSettingsArea.Look
    SettingsPage.Server, SettingsPage.OwnHeaders -> TvSettingsArea.Server
    SettingsPage.Report, SettingsPage.Fault, SettingsPage.News, SettingsPage.Licenses -> TvSettingsArea.Help
    else -> TvSettingsArea.Account
}

/** "Zuhause · Swiftly Engine 1.0" */
internal val AccountRow.tvLine: String get() = "$serverName · $tvKind"
/** The server's product and version, else its brand. */
internal val AccountRow.tvKind: String get() = serverDescription.ifEmpty { service.brandName }

/** What the page holds while it is open: where the remote is, and what lies over it. */
@Stable
internal class TvSettingsDesk(start: TvSettingsArea) {
    val left = TvPlaces()
    val right = TvPlaces()
    var section by mutableStateOf(start)
    /** The right column is the one in use. Kept while something lies over the page, so nothing changes its brightness then. */
    var entered by mutableStateOf(false)
    var cover: TvSettingsCover? by mutableStateOf(null)
    var choice: TvSettingsChoice? by mutableStateOf(null)
    /** The account that is about to be signed out. */
    var goes: AccountRow? by mutableStateOf(null)
    /** Where the rows with a list stand on the screen, in pixels. */
    val tops = HashMap<Any, Float>()
    val free: Boolean get() = cover == null && choice == null && goes == null
    private var step: Job? = null

    /** The area whose page the remote is in. In the left column the focus says it itself, and a second, grey row beside it would read as one not left yet. */
    fun marks(area: TvSettingsArea): Boolean = entered && section == area

    /** Into the page of an area, on its first row. The page may only just have changed, so the focus is asked for until it is there. */
    fun enter(scope: CoroutineScope, area: TvSettingsArea, first: Any) {
        section = area
        step?.cancel()
        step = scope.launch { right.take(first) }
    }

    fun back(scope: CoroutineScope) {
        step?.cancel()
        step = scope.launch { left.take(section) }
    }
}

/**
 * **"Profil"** (`MusicTVSettings`): the areas at the left, the rows of the focused one at the right. Moving through the areas shows their page
 * after a short rest, dimmed; right or OK goes in, to the first row. Back goes to the area, and from there out.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun TvProfile(shell: Shell, page: SettingsPage) {
    val session = shell.session
    val desk = kept("desk") { TvSettingsDesk(tvAreaOf(page)).apply { cover = tvShareCover(page) } }
    val approval = keptModel("approval ${session.active?.key}") { session.deviceApproval() }
    val scope = rememberCoroutineScope()
    val front = LocalTvFront.current
    val spots = { area: TvSettingsArea -> tvSettingsSpots(area, session.accounts.map { it.key }, approval.view.offered) }
    val enter = { area: TvSettingsArea -> desk.enter(scope, area, spots(area).first()) }
    val reach = front && desk.free

    // The page follows the focus of the left column after a rest.
    LaunchedEffect(desk.left.at) {
        val area = desk.left.at as? TvSettingsArea ?: return@LaunchedEffect
        if (area != desk.section) { delay(TvSettingsSpec.REST_MS); desk.section = area }
    }
    // A row went away with the focus on it: the row that took its place gets it.
    val now = spots(desk.section)
    var before by remember { mutableStateOf(desk.section to now) }
    LaunchedEffect(desk.section, now) {
        val next = if (before.first == desk.section) tvTookItsPlace(before.second, now, desk.right.last) else null
        before = desk.section to now
        if (next != null && desk.entered) desk.right.take(next)
    }

    // The same in the left column: the requests hand on to the row over them.
    val requests = session.requests.view.availability is RequestsAvailability.On
    LaunchedEffect(requests) { if (!requests && !desk.entered && desk.free && desk.left.last == TvSettingsLeft.Requests) desk.left.take(TvSettingsLeft.Connect) }
    // So does the way to the connected devices, once the support behind it ended or came.
    val shares = tvShareSpot(session)
    LaunchedEffect(shares) {
        val last = desk.left.last
        if ((last == TvSettingsLeft.Devices || last == TvSettingsLeft.Receive) && last != shares && !desk.entered && desk.free) desk.left.take(TvSettingsLeft.Support, TvSettingsLeft.Connect)
    }

    BackHandler(front && desk.free && desk.entered) { desk.back(scope) }
    Box(Modifier.fillMaxSize().background(Theme.reason)) {
        // The look's own light; the original look has none.
        session.looks.palette.light?.let { SwiftlyPageBackdrop(SwiftlyBackdropMode.Home, Modifier.align(Alignment.TopCenter), SwiftlyDevice.Tv, glow = it) }
        TvFront(reach) {
            Box(Modifier.fillMaxSize().then(if (desk.free) Modifier else Modifier.clearAndSetSemantics { })) {
                CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(TvSettingsSpec.scrollTop, TvSpec.edge)) {
                    TvHolds(desk.left, desk.section, mayTake = { !desk.entered })
                    TvHolds(desk.right, now.first(), mayTake = { desk.entered })
                    val inUse by animateFloatAsState(if (desk.entered) 1f else 0f, motion(SwiftlyMotion.Role.Select), label = "column")
                    Column(Modifier.padding(start = TvSpec.edge).width(TvSettingsSpec.left).fillMaxHeight()
                               .graphicsLayer { alpha = 1f - (1f - TvSettingsSpec.resting) * inUse }
                               .onFocusChanged { if (it.hasFocus) desk.entered = false }
                               .sideKey(Key.DirectionRight) { enter(desk.left.at as? TvSettingsArea ?: desk.section) }
                               .verticalScroll(rememberScrollState()).padding(vertical = TvSpec.barTop)) { Areas(shell, desk, enter) }
                    key(desk.section) {
                        Column(Modifier.padding(start = TvSettingsSpec.rightStart).width(TvSettingsSpec.right).fillMaxHeight()
                                   .graphicsLayer { alpha = TvSettingsSpec.resting + (1f - TvSettingsSpec.resting) * inUse }
                                   .onFocusChanged { if (it.hasFocus) desk.entered = true }
                                   .sideKey(Key.DirectionLeft) { desk.back(scope) }
                                   .verticalScroll(rememberScrollState()).padding(vertical = TvSpec.barTop), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.groupTop.dp)) {
                            when (desk.section) {
                                TvSettingsArea.Account -> TvAccountPage(session, desk, approval)
                                TvSettingsArea.Playback -> TvPlaybackPage(session, desk)
                                TvSettingsArea.Look -> TvLookPage(session, desk)
                                TvSettingsArea.Server -> TvServerPage(session, desk)
                                TvSettingsArea.Help -> TvHelpPage(desk)
                            }
                        }
                    }
                }
            }
        }
        TvSettingsChoiceLayer(desk, front)
        TvSettingsQuestionLayer(desk.goes, front, { desk.goes = null }) { account -> desk.goes = null; session.signOut(account.key) }
        TvSettingsCoverLayer(session, desk, approval, front) {
            // Start may not be the place these settings lie on.
            shell.navigation.stack.popToRoot()
            shell.navigation.root(Region.Start)
        }
    }
}

/** The key that changes the column, wherever in the column the focus is: the way over never depends on what stands opposite. */
private fun Modifier.sideKey(side: Key, go: () -> Unit): Modifier = onPreviewKeyEvent { event ->
    if (event.key != side) return@onPreviewKeyEvent false
    if (event.type == KeyEventType.KeyDown) go()
    true
}

@Composable
private fun Areas(shell: Shell, desk: TvSettingsDesk, enter: (TvSettingsArea) -> Unit) {
    val session = shell.session
    val settings = session.settings
    val places = desk.left
    val account = session.active
    @Composable
    fun area(area: TvSettingsArea, glyph: Glyph, title: String, value: String? = null, first: Boolean = false) =
        TvSetRow(places, area, title, glyph = glyph, value = value, end = Glyph.AngleRight, marked = desk.marks(area), first = first) { enter(area) }

    BasicText(translated("Profil"), Modifier.padding(bottom = SwiftlyTokens.TV.Spacing.titleGap.dp).asHeading(), TvType.pageTitle)
    Column(verticalArrangement = Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.groupTop.dp)) {
        TvSetGroup {
            TvSetRow(places, TvSettingsArea.Account, account?.userName ?: translated("Angemeldet"), under = account?.tvLine, end = Glyph.AngleRight, marked = desk.marks(TvSettingsArea.Account), first = true,
                     face = { SwiftlyAvatar(account?.userName ?: "?", TvSettingsSpec.face, image = account?.imageUrl) }) { enter(TvSettingsArea.Account) }
        }
        TvSupportGroup(session, places) { desk.cover = if (session.support.isSupporter) TvSettingsCover.Looks else if (session.support.byCode) TvSettingsCover.Receive else TvSettingsCover.Support }
        TvShareRows(session, places) { desk.cover = it }
        TvSetGroup(translated("Funktionen")) {
            TvSetRow(places, TvSettingsLeft.Connect, "Swiftly Connect", glyph = Glyph.Laptop, isOn = settings.swiftlyConnect, first = true) { session.send(MusicSettingsIntent.SetSwiftlyConnect(!settings.swiftlyConnect)) }
            // Only where the server takes requests at all.
            if (session.requests.view.availability is RequestsAvailability.On)
                TvSetRow(places, TvSettingsLeft.Requests, translated("Anfragen (Bereich)"), glyph = Glyph.SparkleSearch, isOn = settings.requests) { session.send(MusicSettingsIntent.SetRequests(!settings.requests)) }
        }
        TvSetGroup(translated("Einstellungen")) {
            area(TvSettingsArea.Playback, Glyph.PlayOutline, translated("Wiedergabe"), kbps(settings.qualityWifiKbps), first = true)
            area(TvSettingsArea.Look, Glyph.Palette, translated("Aussehen"))
            area(TvSettingsArea.Server, Glyph.Server, translated("Server"), account?.serverName)
        }
        TvSetGroup { area(TvSettingsArea.Help, Glyph.LifeBuoy, translated("Hilfe"), first = true) }
    }
    BasicText(VERSION, Modifier.fillMaxWidth().padding(top = SwiftlyTokens.TV.Spacing.lg.dp), tvText(VERSION_SIZE).copy(color = Theme.fontVeryQuiet, textAlign = TextAlign.Center))
}

private const val VERSION_SIZE = 24f
