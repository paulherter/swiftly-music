package de.paulherter.swiftly.music

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.LocalSwiftlyTileLineMark
import de.paulherter.swiftly.design.parts.SwiftlyAvatar
import de.paulherter.swiftly.design.parts.SwiftlyNoticeCard
import de.paulherter.swiftly.design.parts.SwiftlyPressMenu
import de.paulherter.swiftly.design.parts.SwiftlyRailHeader
import de.paulherter.swiftly.design.parts.SwiftlyRailTheme
import de.paulherter.swiftly.design.parts.SwiftlyRefreshable
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlyStatusAction
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.parts.SwiftlyStatusPage
import de.paulherter.swiftly.design.parts.SwiftlyTile
import de.paulherter.swiftly.design.parts.SwiftlyTileBadge
import de.paulherter.swiftly.design.parts.SwiftlyTileMode
import de.paulherter.swiftly.design.parts.SwiftlyTileSize
import de.paulherter.swiftly.music.core.CollectionKind
import de.paulherter.swiftly.music.core.Rail
import de.paulherter.swiftly.music.core.RailKind
import de.paulherter.swiftly.music.core.StartIntent
import de.paulherter.swiftly.music.core.StartStatus
import de.paulherter.swiftly.music.core.Tile
import de.paulherter.swiftly.music.core.TileTarget
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull

private val TileSide = 148.dp
private const val WideTile = 1.3f

fun tileSide(wide: Boolean): Dp = if (wide) TileSide * WideTile else TileSide

/** Start asks again once the server is back. */
@Composable
internal fun FollowStart(session: MusicSession, front: Boolean = true) {
    val status = session.startStatus
    FollowServer(session, session.rails.outage, status is StartStatus.Content, status is StartStatus.Offline || status is StartStatus.Failed, front) { session.send(StartIntent.Refresh) }
}

/** **Start** (iOS `StartScreen`): the quick grid on top, then the rails, both as the core orders them. */
@Composable
fun StartPage(shell: Shell) {
    val session = shell.session
    val navigation = shell.navigation
    val wide = shell.wide
    val list = rememberLazyListState()
    val travel = list.travel()
    val status = session.startStatus
    val account = session.active
    val rails = session.rails
    // New releases outside the library only while asking for music is on.
    val shown = if (session.requestsOn) rails.rails else rails.rails.filter { rail -> rail.tiles.none { it.target is TileTarget.Outside } }
    FollowStart(session)
    val outage = rememberOutage(rails.outage, wide)
    // What is stored still shows, but the server wants a new sign-in (iOS `expiredNotice`).
    var expiredClosed by remember(account?.key, account?.expired) { mutableStateOf(false) }
    val expired = account?.expired == true && !expiredClosed
    OutageInSight(list, if (expired) "expired" else outage?.text)
    // "Weiterhören" loads after the rails under it, and without it the support card is the first.
    FirstInSight(list, if (rails.grid.isNotEmpty()) "grid" else if (session.support.hint) "support" else shown.firstOrNull()?.kind)
    val seen = remember { intArrayOf(navigation.again) }
    LaunchedEffect(navigation.again) { if (seen[0] != navigation.again) { seen[0] = navigation.again; list.animateScrollToItem(0) } }
    LaunchedEffect(rails.rails.isEmpty()) { if (rails.rails.isNotEmpty()) MusicProof["MusicProofScroll"]?.toIntOrNull()?.let { list.scrollToItem(it) } }
    TabPage(translated("Start"), travel, trailing = { ProfileButton(shell) }, wideTitle = false) { head -> val top = if (wide) head else head + TabHead.contentGap; CoverGlow(session, remember(rails) { glowCovers(rails) }, list.travel(GLOW_END)) {
        val retry = { session.send(StartIntent.Retry) }
        val loaded = session.smart.autoBytes + session.smart.manualBytes > 0uL
        val downloads = { shell.open(MusicRoute.Downloaded) }
        when {
            account?.expired == true && rails.rails.isEmpty() -> SwiftlyStatusPage(
                SwiftlyStatusMode.Error, symbol = slot(Glyph.Person), title = translated("Die Anmeldung ist abgelaufen"),
                text = translated(if (loaded) "Melde dich neu an. Was du geladen hast, läuft trotzdem." else "Melde dich neu an."),
                primary = SwiftlyStatusAction(translated("Neu anmelden"), perform = shell.signInAgain),
                quiet = if (loaded) SwiftlyStatusAction(translated("Geladene Musik"), perform = downloads) else null)
            status is StartStatus.Empty -> SwiftlyStatusPage(SwiftlyStatusMode.Empty, symbol = slot(if (wide) Glyph.Waveform else MusicGlyph.Library), title = status.title, text = status.hint,
                                                             quiet = SwiftlyStatusAction(translated("Aktualisieren")) { session.send(StartIntent.Refresh) })
            status is StartStatus.Offline -> SwiftlyStatusPage(SwiftlyStatusMode.Offline, symbol = slot(offlineGlyph(session.online, wide)), title = offlineTitle(session.online, status.title),
                                                               text = if (status.downloadedLabel != null) translated("Was du geladen hast, läuft trotzdem.") else null,
                                                               primary = SwiftlyStatusAction(status.retryLabel, perform = retry),
                                                               quiet = status.downloadedLabel?.let { SwiftlyStatusAction(it, perform = downloads) })
            status is StartStatus.Failed -> SwiftlyStatusPage(SwiftlyStatusMode.Error, symbol = slot(serverAway(wide)), title = translated("Server ist abgetaucht"),
                                                              text = status.message, primary = SwiftlyStatusAction(status.retryLabel, perform = retry))
            status is StartStatus.Loading || status is StartStatus.SignedOut -> StartSkeleton(top, wide)
            else -> SwiftlyRefreshable(onRefresh = {
                session.send(StartIntent.Refresh)
                delay(REFRESH_START_MS)
                withTimeoutOrNull(REFRESH_LONGEST_MS) { snapshotFlow { session.startStatus }.first { it !is StartStatus.Content || !it.refreshing } }
            }, top = top) {
                LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(top = top, bottom = shell.clearance), verticalArrangement = Arrangement.spacedBy(Theme.railsSpacing)) {
                    if (expired) item("expired") {
                        SwiftlyNoticeCard(translated("Die Anmeldung ist abgelaufen"), translated("Neu anmelden"), shell.signInAgain, translated("Schließen"), { expiredClosed = true }, slot(Glyph.Cross, 12f),
                                          Modifier.closerBelow(Theme.railsSpacing).outageRoom(wide = false), caption = translated("Melde dich neu an."))
                    }
                    outage?.let { item("outage") { OutageHint(session, it, Modifier.closerBelow(Theme.railsSpacing).outageRoom(wide)) { session.send(StartIntent.Refresh) } } }
                    if (rails.grid.isNotEmpty()) item("grid") { if (wide) ListenAgain(shell, rails) else StartGrid(shell, rails.grid) }
                    if (session.support.hint) item("support") { SupportHint(session, Modifier.animateItem()) }
                    items(shown, key = { it.kind.toString() }) { rail -> RailRow(shell, rail) }
                }
            }
        }
    } }
}

private const val REFRESH_START_MS = 300L
private const val REFRESH_LONGEST_MS = 20_000L

/** A heading and its tiles, side by side. */
@Composable
fun ContentRail(title: String, all: (() -> Unit)? = null, tiles: LazyListScope.() -> Unit) = Column(Modifier.fillMaxWidth()) {
    RailTitle(title, all, Modifier.padding(horizontal = Theme.edgeSpacing).padding(bottom = SwiftlyTokens.Spacing.railTitle.dp))
    CompositionLocalProvider(LocalZoomRow provides title) {
        LazyRow(contentPadding = PaddingValues(horizontal = Theme.edgeSpacing), horizontalArrangement = Arrangement.spacedBy(Theme.tileSpacing), content = tiles)
    }
}

/** A heading; with [all] it leads to everything of its kind. One height with and without, so the tiles of every rail start level. */
@Composable
fun RailTitle(title: String, all: (() -> Unit)?, modifier: Modifier = Modifier) = SwiftlyRailHeader(
    title, Theme.font, Theme.fontVeryQuiet, (if (all != null) modifier.tap(action = all) else modifier).asHeading().heightIn(min = SwiftlyRailTheme.linkRowHeight.dp),
    link = if (all != null) translated("Alle ›") else null, linkLabel = translated("Alle %s", title))

/** Where a rail's "Alle" leads; null: the row already shows everything there is, or has no longer list behind it. */
private val Rail.all: MusicRoute?
    get() = if (tiles.size <= ROW_SHOWS) null else when (val kind = this.kind) {
        is RailKind.GenreAlbums -> MusicRoute.Genre(kind.name)
        RailKind.NewReleases, RailKind.Added, RailKind.Frequent, RailKind.Playlists, RailKind.Genres, RailKind.Mixes, RailKind.FavouriteAlbums, RailKind.Unheard -> MusicRoute.Rail(kind)
        else -> null
    }

private const val ROW_SHOWS = 3

@Composable
private fun RailRow(shell: Shell, rail: Rail) = ContentRail(rail.title, all = rail.all?.let { { shell.open(it) } }) {
    items(rail.tiles, key = { it.rowKey }) { tile ->
        when (val target = tile.target) {
            is TileTarget.Genre -> GenreCard(tile.title, tile.images, Modifier.width(if (shell.wide) GenreWidth * WideTile else GenreWidth)) { shell.open(target.route) }
            // The library lacks it: its cover is lent, and it carries the state of its request.
            is TileTarget.Outside -> OutsideTile(shell, target.key, tile.title, tile.line, tile.images?.large) { shell.open(target.route) }
            else -> AlbumTile(tile.title, tile.line, shell.wide, badge = tile.badge?.text, menu = shell.tileMenu(tile), round = tile.isArtist, downloaded = tile.downloaded, into = target.route,
                              open = { shell.openOrPlay(target.route, tile.trackCount, tile.title) }) { TilePicture(tile) }
        }
    }
}

private val Tile.isArtist: Boolean get() = (target as? TileTarget.Collection)?.collection?.kind == CollectionKind.ARTIST
private val GenreWidth = 160.dp

/** A square cover with its title and one line under it, at the rails' size. [downloaded]: the small mark in front of the line; [corner]: a mark in the picture's upper right corner; [said]: a word that is spoken with the tile, for a mark that stands over it; [into]: the page that opens out of the picture. */
@Composable
fun AlbumTile(title: String, line: String?, wide: Boolean, badge: String? = null, menu: SwiftlyPressMenu? = null, round: Boolean = false, side: Dp = tileSide(wide), downloaded: Boolean = false, corner: (@Composable () -> Unit)? = null, said: String? = null, into: MusicRoute? = null, open: () -> Unit,
              picture: @Composable () -> Unit) = CompositionLocalProvider(LocalSwiftlyTileLineMark provides if (downloaded) LoadedMark else null) {
    val zooms = into?.zooms == true && !Theme.windowWide.value
    SwiftlyTile(
        if (round) SwiftlyTileMode.Person else SwiftlyTileMode.Square, if (wide) SwiftlyTileSize.Pad else SwiftlyTileSize.Phone, title, subtitle = line, badge = badge?.let { SwiftlyTileBadge.Text(it) },
        width = side.value, corner = corner, accessibilityLabel = listOfNotNull(title, line, badge, said, if (downloaded) translated("Geladen") else null).joinToString(), onClick = outOf(into, open), menu = menu,
        zoomRow = if (zooms) LocalZoomRow.current else null, zoomId = into?.toString().orEmpty(), zoomCorner = if (round) side.value / 2 else null, picture = picture)
}

/** What lies whole on this device, as in the lists. */
private val LoadedMark: @Composable () -> Unit = { Symbol(Glyph.LoadCircleFilled, 13.dp, color = Theme.accent) }

/** The tile's own picture, the heart, or the first four covers of what is in it. */
@Composable
fun TilePicture(tile: Tile) =
    if (tile.target is TileTarget.Favourites) HeartCover(Modifier.fillMaxSize())
    else CoverArt(tile.images, tile.mosaic, Modifier.fillMaxSize())

/** The account's picture, the way to the profile. */
@Composable
fun ProfileButton(shell: Shell) {
    val account = shell.session.active ?: return
    Box(Modifier.semantics { contentDescription = translated("Profil") }.tap { shell.open(MusicRoute.Settings(SettingsPage.Profile)) }) {
        SwiftlyAvatar(account.userName, SwiftlyTokens.Size.playerGlass.dp, image = account.imageUrl)
    }
}

/** The page before it came, in its own shape. */
@Composable
private fun StartSkeleton(top: Dp, wide: Boolean) = Column(Modifier.fillMaxSize().padding(top = top).clearAndSetSemantics { contentDescription = translated("Lädt") }, Arrangement.spacedBy(Theme.railsSpacing)) {
    if (wide) ListenAgainShapes() else StartGridShapes()
    repeat(2) {
        Column(Modifier.padding(start = Theme.edgeSpacing), Arrangement.spacedBy(SwiftlyTokens.Spacing.railTitle.dp)) {
            TitleShape(150f)
            LazyRow(horizontalArrangement = Arrangement.spacedBy(Theme.tileSpacing), userScrollEnabled = false) {
                items(6) { SwiftlySkeleton(Modifier.size(tileSide(wide)), SwiftlyCorner.tileSmall, Theme.groupsArea) }
            }
            // The captions' room.
            Spacer(Modifier.height(SwiftlyTokens.Size.controlHeight.dp - SwiftlyTokens.Spacing.railTitle.dp))
        }
    }
}
