package de.paulherter.swiftly.music

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyPressMenuShape
import de.paulherter.swiftly.design.parts.SwiftlyRailTheme
import de.paulherter.swiftly.design.parts.SwiftlyStatusMode
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPage
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPlayer
import de.paulherter.swiftly.music.core.AlbumCard
import de.paulherter.swiftly.music.core.AlbumKind
import de.paulherter.swiftly.music.core.ArtistHead
import de.paulherter.swiftly.music.core.ArtistIntent
import de.paulherter.swiftly.music.core.ArtistScreen
import de.paulherter.swiftly.music.core.ArtistView
import de.paulherter.swiftly.music.core.CollectionKind
import de.paulherter.swiftly.music.core.MissingRelease
import de.paulherter.swiftly.music.core.RequestsIntent
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** **An artist** (iOS `ArtistScreen`): the picture over the whole width, the top songs, then a row for everything there is of them. */
@Composable
fun ArtistPage(shell: Shell, id: String) {
    val model = keptModel { shell.session.artist(id) }
    val playing = shell.session.now.trackId
    LaunchedEffect(model, playing) { model.send(ArtistIntent.SetPlaying(playing)) }
    val view = model.view
    FollowServer(shell.session, view.outage, view.screen is ArtistScreen.Loaded, view.screen is ArtistScreen.Error) { model.send(ArtistIntent.Retry) }
    val list = rememberLazyListState()
    val outage = rememberOutage(view.outage, shell.wide)
    OutageInSight(list, outage?.text)
    SleevePage(shell, (view.screen as? ArtistScreen.Loaded)?.head?.name.orEmpty(), list) {
        when (val screen = view.screen) {
            is ArtistScreen.Loading -> ContentSkeleton(shell.wide, round = true, line = false, fields = 2)
            is ArtistScreen.Error -> PageFailed(translated("Künstler nicht geladen"), screen.message, screen.retryLabel) { model.send(ArtistIntent.Retry) }
            is ArtistScreen.Loaded -> {
                val missing = if (shell.session.requestsOn) RequestsProof.missing(screen.missing) else emptyList()
                FollowRequests(shell, missing.isNotEmpty())
                val body: LazyListScope.() -> Unit = {
                    outage?.let { item("outage") { OutageHint(shell.session, it, Modifier.outageRoom(shell.wide, top = SwiftlyTokens.Spacing.xl.dp)) { model.send(ArtistIntent.Retry) } } }
                    sections(shell, id, view, screen, missing) { model.send(it) }
                }
                Songs(shell, view, screen, list, body) { model.send(it) }
            }
        }
    }
    NoticeToast(view.notice) { model.send(ArtistIntent.DismissNotice) }
}

/** While a page shows what can be asked for, the core keeps its states fresh. */
@Composable
fun FollowRequests(shell: Shell, active: Boolean = true) {
    if (!active) return
    val requests = shell.session.requests
    DisposableEffect(requests) { requests.send(RequestsIntent.PageOpened); onDispose { requests.send(RequestsIntent.PageClosed) } }
}

/** The head with [body] under it, on the tablet beside it. */
@Composable
private fun Songs(shell: Shell, view: ArtistView, screen: ArtistScreen.Loaded, list: LazyListState, body: LazyListScope.() -> Unit, send: (ArtistIntent) -> Unit) {
    val head = screen.head
    val photo = head.photo ?: head.hero
    val url = photo?.full
    // The picture may lie on a server that wants to know who asks.
    remember(url, head.imageAuth) { PictureAccess.lend(url, head.imageAuth); PictureAccess.lend(photo?.large, head.imageAuth) }
    val actions: @Composable () -> Unit = {
        if (screen.topSongs.isNotEmpty() || screen.albums.isNotEmpty() || screen.singles.isNotEmpty()) PageActions(view.playLabel, { send(ArtistIntent.PlayTop) }, listOfNotNull(
            shuffleField(view.shuffleLabel) { send(ArtistIntent.Shuffle) },
            head.favourite?.let { on -> heartField(on) { send(ArtistIntent.ToggleArtistHeart) } }))
    }
    val picture: @Composable (Modifier) -> Unit = { Cover(url, it, glyphSize = Sleeve.glyph(), glyph = Glyph.Person, near = photo?.near.orEmpty()) }
    CoverPageGround(shell.session.covers, photo?.large, list.takeIf { !shell.wide }, photo?.near.orEmpty())
    if (shell.wide) {
        WideDetail(shell, WideHead(head.name, null, head.facts, round = true, actions = actions, picture = picture), list, body)
    } else LazyColumn(Modifier.fillMaxSize().swiftlyRecedesForPlayer().swiftlyRecedesForPage(), list, PaddingValues(top = statusBar() + Sleeve.under, bottom = shell.clearance)) {
        item("head") { SleeveHead(head.name, null, head.facts, actions, round = true, cover = picture) }
        body()
    }
}

private const val LIST_FROM = 5
private const val ALBUMS_FROM = 4

private fun LazyListScope.sections(shell: Shell, id: String, view: ArtistView, screen: ArtistScreen.Loaded, missing: List<MissingRelease>, send: (ArtistIntent) -> Unit) {
    val head = screen.head
    val about = head.about.orEmpty()
    if (screen.topSongs.isEmpty() && screen.albums.isEmpty() && screen.singles.isEmpty() && screen.appearsOn.isEmpty() && screen.similar.isEmpty() && missing.isEmpty() && about.isEmpty())
        item("empty") { InlineStatus(SwiftlyStatusMode.Empty, translated("Noch keine Musik von diesem Künstler"), symbol = Glyph.Queue.takeIf { shell.wide }) }
    if (screen.topSongs.isNotEmpty()) {
        item("top-title") {
            RailTitle(view.topSongsTitle, if (screen.topSongs.size >= LIST_FROM) ({ shell.open(MusicRoute.ArtistTop(id, head.name)) }) else null,
                      Modifier.padding(horizontal = Theme.edgeSpacing).then(if (shell.wide) Modifier.padding(bottom = SwiftlyTokens.Spacing.sm.dp).heightIn(min = SwiftlyRailTheme.linkRowHeight.dp) else Modifier.padding(top = SwiftlyTokens.Spacing.xs.dp, bottom = SwiftlyTokens.Spacing.sm.dp)))
        }
        items(screen.topSongs, key = { "top-${it.rowKey}" }) { row ->
            val deeds = SongDeeds(next = { send(ArtistIntent.SongPlayNext(row.index)) }, last = { send(ArtistIntent.SongAddToQueue(row.index)) }, mix = { send(ArtistIntent.SongMix(row.index)) },
                heart = { send(ArtistIntent.ToggleSongHeart(row.index)) }, load = { send(ArtistIntent.DownloadSong(row.index)) }, unload = { send(ArtistIntent.RemoveSongDownload(row.index)) })
            SongLine(shell, row, deeds, here = MusicRoute.Artist(id), number = SongNumber(row.index.toInt() + 1, WideSong.numberColumn(screen.topSongs.size))) { send(ArtistIntent.PlayFrom(row.index)) }
        }
    }
    albums(shell, view.albumsTitle, screen.albums, if (screen.albums.size >= ALBUMS_FROM) ({ shell.open(MusicRoute.ArtistAlbums(id)) }) else null)
    albums(shell, view.singlesTitle, screen.singles)
    if (missing.isNotEmpty()) rail("missing") {
        ContentRail(view.missingTitle) {
            items(missing, key = { it.key }) { release ->
                OutsideTile(shell, release.key, release.title, release.words, release.imageUrl, auth = release.imageAuth) { shell.open(outsideRoute(release.key)) }
            }
        }
    }
    if (screen.similar.isNotEmpty()) rail("similar") {
        ContentRail(view.similarTitle) {
            items(screen.similar, key = { it.key }) { row ->
                val menu = pressMenu(SwiftlyPressMenuShape.Round) { shell.collectionActs(collectionRef(CollectionKind.ARTIST, row.id, row.title)) }
                AlbumTile(row.title, null, shell.wide, menu = menu, round = true, into = MusicRoute.Artist(row.id), open = { shell.open(MusicRoute.Artist(row.id)) }) { Cover(row.images?.small, Modifier.fillMaxSize(), glyph = Glyph.Person) }
            }
        }
    }
    albums(shell, view.appearsTitle, screen.appearsOn)
    if (about.isNotEmpty()) rail("about") { About(view.aboutTitle, about, head) }
}

private fun LazyListScope.rail(key: String, content: @Composable () -> Unit) = item(key) { Box(Modifier.padding(top = Theme.railsSpacing)) { content() } }

private fun LazyListScope.albums(shell: Shell, title: String, cards: List<AlbumCard>, all: (() -> Unit)? = null) {
    if (cards.isNotEmpty()) rail("albums-$title") { ContentRail(title, all) { items(cards, key = { it.rowKey }) { AlbumCardTile(shell, it) } } }
}

/** An album as a tile: a single plays at once, holding opens the menu. */
@Composable
fun AlbumCardTile(shell: Shell, card: AlbumCard, side: Dp = tileSide(shell.wide)) =
    AlbumTile(card.title, card.line, shell.wide, menu = pressMenu { shell.albumActs(card) }, side = side, into = MusicRoute.Album(card.id), open = { shell.openOrPlay(MusicRoute.Album(card.id), card.trackCount, card.title) }) {
        remember(card.images, card.imageAuth) { PictureAccess.lend(card.images?.small, card.imageAuth) }
        Cover(card.images?.small, Modifier.fillMaxSize())
    }

/** "Album · 2024". */
internal val MissingRelease.words: String?
    get() = listOfNotNull(when (kind) {
        AlbumKind.ALBUM -> translated("Album")
        AlbumKind.EP -> "EP"
        AlbumKind.SINGLE -> translated("Single")
        else -> null
    }, year?.toString()).joinToString(" · ").ifEmpty { null }

private const val ABOUT_LINES = 4

/** Who they are: four lines, the rest on demand, and where the words come from. */
@Composable
private fun About(title: String, text: String, head: ArtistHead) = Column(Modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing)) {
    var open by rememberSaveable { mutableStateOf(false) }
    var long by remember { mutableStateOf(false) }
    val links = LocalUriHandler.current
    RailTitle(title, null)
    BasicText(text, Modifier.padding(top = SwiftlyTokens.Spacing.sm.dp), swiftlyText(SwiftlyTokens.TypeScale.bodyDefault).copy(color = Theme.fontQuiet),
              onTextLayout = { if (!open) long = it.hasVisualOverflow }, maxLines = if (open) Int.MAX_VALUE else ABOUT_LINES, overflow = TextOverflow.Ellipsis)
    if (long || open) Box(Modifier.tap { open = !open }.heightIn(min = SwiftlyTokens.Size.controlHeight.dp), contentAlignment = Alignment.CenterStart) {
        BasicText(translated(if (open) "Weniger" else "Mehr"), style = swiftlyText(SwiftlyTokens.TypeScale.labelRow).copy(color = Theme.font))
    }
    head.credit?.takeIf { it.isNotEmpty() }?.let { credit ->
        val url = head.creditUrl
        Box((if (url != null) Modifier.clickable { links.openUri(url) } else Modifier).heightIn(min = SwiftlyTokens.Size.controlHeight.dp), contentAlignment = Alignment.CenterStart) {
            BasicText(credit, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontVeryQuiet))
        }
    }
}
