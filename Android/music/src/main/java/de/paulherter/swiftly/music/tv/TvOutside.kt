package de.paulherter.swiftly.music.tv

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlySkeleton
import de.paulherter.swiftly.design.parts.SwiftlyTileTheme
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.FollowRequests
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.PictureAccess
import de.paulherter.swiftly.music.Question
import de.paulherter.swiftly.music.Region
import de.paulherter.swiftly.music.Shell
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.asked
import de.paulherter.swiftly.music.core.AlbumSearch
import de.paulherter.swiftly.music.core.ImageUrls
import de.paulherter.swiftly.music.core.MissingRelease
import de.paulherter.swiftly.music.words
import de.paulherter.swiftly.music.core.OutsideAlbumScreen
import de.paulherter.swiftly.music.core.OutsideArtistScreen
import de.paulherter.swiftly.music.core.OutsideItem
import de.paulherter.swiftly.music.core.OutsideTrack
import de.paulherter.swiftly.music.core.RequestItemState
import de.paulherter.swiftly.music.core.RequestStatus
import de.paulherter.swiftly.music.core.RequestsIntent
import de.paulherter.swiftly.music.core.TileTarget
import de.paulherter.swiftly.music.facts
import de.paulherter.swiftly.music.full
import de.paulherter.swiftly.music.kept
import de.paulherter.swiftly.music.mine
import de.paulherter.swiftly.music.tone
import de.paulherter.swiftly.music.word
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

// What the library lacks (`MusicTVOutside.swift`): its tiles, and the pages of an album and an artist, built as the ones of the library with
// the button that asks for them where Play stands. Everything they say comes from the core's requests.

/** A picture of the requests service; the loader gets the sign-in it wants. */
internal fun MusicSession.lent(url: String?): ImageUrls? {
    if (url == null) return null
    val part = requests.view
    PictureAccess.lend(url, part.imageAuth.takeIf { part.imageBase?.let { base -> url.startsWith(base) } == true })
    return ImageUrls(null, null, url, null, null)
}

internal fun MusicSession.outsideEntry(item: OutsideItem) = TvEntry(item.key, TileTarget.Outside(item.key), item.title, item.line, lent(item.imageUrl), emptyList(), null, null)

/** A record of an artist of the library, which the library lacks. */
internal fun missingEntry(release: MissingRelease): TvEntry {
    PictureAccess.lend(release.imageUrl, release.imageAuth)
    return TvEntry(release.key, TileTarget.Outside(release.key), release.title, release.words, release.imageUrl?.let { ImageUrls(null, null, it, null, null) }, emptyList(), null, null)
}

/**
 * How a request stands, on the plate every mark of a tile has: a dot in its tone and the word, a plus for what can be asked for. [words]: the
 * core's own for it. [focused]: where it stands instead of a button and holds the focus.
 */
@Composable
internal fun TvRequestMark(status: RequestStatus, words: String? = status.word, focused: Boolean = false) =
    Row(Modifier.height(MARK_HEIGHT).widthIn(min = MARK_HEIGHT).background(if (focused) FocusWhite else SwiftlyTokens.Colors.badgeTileSurface.color, smoothRoundedShape((SwiftlyTokens.Radius.small * SwiftlyTokens.TV.factor).dp)).padding(horizontal = MARK_PAD),
        Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.xs.dp, Alignment.CenterHorizontally), Alignment.CenterVertically) {
        if (words == null) Symbol(Glyph.Plus, MARK_PLUS, color = tvInk(focused))
        else {
            Box(Modifier.size(TvSpec.markDot).background(status.tone, CircleShape))
            // A long word gets smaller before it is cut.
            BasicText(words, Modifier.weight(1f, fill = false), TvType.capsule.copy(color = tvInk(focused)), maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis,
                      autoSize = TextAutoSize.StepBased(minFontSize = TvType.capsule.fontSize * SwiftlyTileTheme.badgeWordMinScale, maxFontSize = TvType.capsule.fontSize))
        }
    }

private val MARK_HEIGHT = (SwiftlyTileTheme.badgeHeight * SwiftlyTokens.TV.factor).dp
private val MARK_PAD = 12.dp
private val MARK_PLUS = 24.dp

// A song without a page

/** What heads the menu of a song: its name, and how its request stands. */
internal fun askTitle(session: MusicSession, entry: TvEntry): String {
    val state = entry.outside?.let { session.asked(it) }
    return if (state == null || state.status is RequestStatus.Idle) entry.title else entry.title + " · " + state.label
}

/** Asking for it, where that is possible; else only the way out. */
internal fun askRows(session: MusicSession, entry: TvEntry): List<TvMenuRow> {
    val key = entry.outside ?: return emptyList()
    val state = session.asked(key)
    if (state?.canRequest == false) return listOf(TvMenuRow(translated("Schließen"), Glyph.Cross) {})
    val again = state?.status is RequestStatus.Declined || state?.status is RequestStatus.Failed
    return listOf(TvMenuRow(if (again) translated("Nochmal anfragen") else session.requests.view.requestLabel, Glyph.Plus) { session.requests.send(RequestsIntent.Request(key)) })
}

/** The core's words for "only as a whole album": the search with the album's name. */
internal fun Shell.searchFor(search: AlbumSearch) {
    navigation.select(Region.Search)
    this.search(search.term)
}

/** Taking a request back cannot be undone: asked first. */
internal fun MusicSession.askWithdraw(id: String, title: String) {
    question = Question(translated("„%s“ zurückziehen?", title), null, requests.view.withdrawLabel) { requests.send(RequestsIntent.Withdraw(id)) }
}

// The button

/** The one button of these pages. */
internal data object TvAskPlace

internal enum class AskAct { Library, Ask, Limit, Again, Withdraw, None }

/** What the button does. [own]: the account has a request it can take back. */
internal fun askAct(state: RequestItemState?, own: Boolean, library: Boolean): AskAct = when {
    library -> AskAct.Library
    state == null -> AskAct.Ask
    else -> when (state.status) {
        is RequestStatus.Idle, is RequestStatus.Sending -> AskAct.Ask
        is RequestStatus.QuotaReached -> AskAct.Limit
        is RequestStatus.Declined, is RequestStatus.Failed -> if (state.canRequest) AskAct.Again else AskAct.None
        else -> if (own) AskAct.Withdraw else AskAct.None
    }
}

/**
 * **Ask, take back, ask again, or only the state while it comes in**; once the library has it, the way there. As wide as the cover, the state
 * or why not in the core's words under it. One and the same place in every state, so the focus stays where it is. [title]: null while the page
 * loads, then the button stands already and waits.
 */
@Composable
private fun AskFor(shell: Shell, places: TvPlaces, key: String, title: String?, ask: String, open: String, library: MusicRoute?) {
    val session = shell.session
    val requests = session.requests
    val state = session.asked(key)
    // Only the account's own request can be taken back.
    val own = session.mine().firstOrNull { it.key == key && it.canWithdraw }
    val act = askAct(state, own != null, library != null)
    val busy = state?.status is RequestStatus.Sending || act == AskAct.Withdraw && own?.busy == true
    val word = when (act) {
        AskAct.Library -> open
        AskAct.Ask, AskAct.Limit -> ask
        AskAct.Again -> translated("Nochmal anfragen")
        AskAct.Withdraw -> requests.view.withdrawLabel
        AskAct.None -> state?.label.orEmpty()
    }
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.md.dp), Alignment.CenterHorizontally) {
        TvPress(places, TvAskPlace, {
            if (title != null && !busy) when (act) {
                AskAct.Library -> shell.open(library)
                AskAct.Ask, AskAct.Again -> requests.send(RequestsIntent.Request(key))
                AskAct.Withdraw -> if (own != null) session.askWithdraw(own.id, title)
                AskAct.Limit, AskAct.None -> Unit
            }
        }, Modifier.fillMaxWidth().alpha(if (act == AskAct.Limit) TvSpec.idleButton else 1f), label = if (busy) "$word, ${translated("Lädt")}" else word) { focused ->
            if (act == AskAct.None && state != null) Box(Modifier.height(TvSpec.playHeight), contentAlignment = Alignment.Center) { TvRequestMark(state.status, state.label, focused) }
            else TvButtonFace(word, focused, busy, ground = true, modifier = Modifier.fillMaxWidth())
        }
        if (state != null) when (act) {
            AskAct.Again, AskAct.Withdraw -> TvRequestMark(state.status, state.label)
            AskAct.Limit -> BasicText(state.detail ?: state.label, Modifier.fillMaxWidth(), TvType.meta.copy(color = Theme.warning, textAlign = TextAlign.Center), maxLines = 2, overflow = TextOverflow.Ellipsis)
            else -> Unit
        }
    }
}

// An album

/** **An album the library lacks**: its songs to read, and the way to get it. */
@Composable
internal fun TvOutsideAlbum(shell: Shell, key: String) {
    val session = shell.session
    val requests = session.requests
    val places = kept("places") { TvPlaces() }
    val art = kept("art") { TvArt() }
    FollowRequests(shell)
    DisposableEffect(key) { requests.send(RequestsIntent.OpenAlbum(key)); onDispose { requests.send(RequestsIntent.CloseAlbum(key)) } }
    val screen = requests.view.albums.firstOrNull { it.key == key }?.screen
    val album = (screen as? OutsideAlbumScreen.Loaded)?.album
    val failed = screen as? OutsideAlbumScreen.Error
    LaunchedEffect(album != null, album?.imageUrl) { if (album != null) art.load(session.covers, session.lent(album.imageUrl)?.full) }
    TvSays(art.look)
    TvHolds(places, if (failed != null) TvRetry else TvAskPlace, again = failed != null)
    if (failed != null) TvStatus(places, Glyph.WlanDisruption, translated("Album nicht geladen"), failed.message, failed.retryLabel) { requests.send(RequestsIntent.RetryPage(key)) }
    else {
        TvRecord(places, art, album?.title, album?.artist, album?.facts, above = { session.corner }, play = {
            AskFor(shell, places, key, album?.title, translated("Album holen"), translated("Zum Album"), album?.libraryId?.let { MusicRoute.Album(it) })
        })
        if (album != null) Songs(places, album.tracks) else TvAlbumSongsPlaceholder()
    }
    TvCorner(shell, places)
}

private data class TrackPlace(val at: Int)

/** Nothing of them can play. Only a list that runs on takes the focus, or its end could not be reached. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Songs(places: TvPlaces, tracks: List<OutsideTrack>) {
    val discs = tracks.map { it.disc }.distinct().size
    val fade = TvListFade(TvSpec.songTop, TvSpec.songPitch, tracks.size, discRoom(if (discs > 1) discs else 0))
    val end = if (fade.runsOn) fade.bottom else SwiftlyTokens.TV.Spacing.xl.dp
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(TvSpec.listFadeTop, end)) {
        LazyColumn(Modifier.padding(start = TvSpec.columnLeft, top = TvSpec.songTop - TvSpec.listFadeTop).width(TvSpec.columnWidth).fillMaxHeight().listEdges(TvSpec.listFadeTop, fade),
                   contentPadding = PaddingValues(top = if (discs > 1) 0.dp else TvSpec.listFadeTop, bottom = end)) {
            itemsIndexed(tracks) { at, track ->
                Column {
                    if (discs > 1 && track.disc != tracks.getOrNull(at - 1)?.disc) Box(Modifier.padding(top = if (at == 0) 0.dp else TvSpec.discGap, start = TvSpec.columnInset).height(TvSpec.discHeight), contentAlignment = Alignment.CenterStart) {
                        BasicText(translated("CD %s", track.disc.toString()), Modifier.asHeading(), TvType.disc.copy(color = White.copy(alpha = TvSpec.quiet)), maxLines = 1)
                    }
                    val place = TrackPlace(at)
                    val lit = if (places.at == place) Modifier.background(White.copy(alpha = SwiftlyTvLook.tabOpen), smoothRoundedShape(SwiftlyTvLook.row.dp)) else Modifier
                    Box(Modifier.height(TvSpec.songPitch)) {
                        Box(if (fade.runsOn) Modifier.place(places, place).then(lit).focusable() else Modifier) { TvSongLine(track.index.toString(), track.title, null, track.duration, false, White, false) }
                    }
                }
            }
        }
    }
}

// An artist

/** **An artist the library lacks**: everything there is of them, one row for each kind of record. */
@Composable
internal fun TvOutsideArtist(shell: Shell, key: String) {
    val session = shell.session
    val requests = session.requests
    val places = kept("places") { TvPlaces() }
    val art = kept("art") { TvArt() }
    FollowRequests(shell)
    DisposableEffect(key) { requests.send(RequestsIntent.OpenArtist(key)); onDispose { requests.send(RequestsIntent.CloseArtist(key)) } }
    val screen = requests.view.artists.firstOrNull { it.key == key }?.screen
    val artist = (screen as? OutsideArtistScreen.Loaded)?.artist
    val failed = screen as? OutsideArtistScreen.Error
    LaunchedEffect(artist != null, artist?.imageUrl) { if (artist != null) art.load(session.covers, session.lent(artist.imageUrl)?.full) }
    TvSays(art.look)
    TvHolds(places, if (failed != null) TvRetry else TvAskPlace, again = failed != null)
    val shelf = rememberShelf()
    if (failed != null) TvStatus(places, Glyph.WlanDisruption, translated("Künstler nicht geladen"), failed.message, failed.retryLabel) { requests.send(RequestsIntent.RetryPage(key)) }
    else {
        val facts = artist?.let { if (it.libraryId == null) translated("Noch nicht in deiner Bibliothek") else it.line }
        TvRecord(places, art, artist?.name, null, facts, TvSleeveKind.Person, above = { session.corner.takeIf { !shelf.scrolled } }, play = {
            AskFor(shell, places, key, artist?.name, translated("Alle holen"), translated("Zum Künstler"), artist?.libraryId?.let { MusicRoute.Artist(it) })
        })
        if (artist == null) RailsPlaceholder()
        else {
            val rows = remember(artist) {
                artist.sections.filter { it.items.isNotEmpty() }.map { section -> ArtistRail(section.title, section.title, section.items.map { session.outsideEntry(it).copy(line = it.year?.toString() ?: it.line) }) }
            }
            TvShelf(shelf, rows.map { TvRailBlock }, TvSpec.artistShelfTop, Modifier.padding(start = TvSpec.columnLeft - TvSpec.railGrowth)) { at -> rows[at].let { TvRail(shell, places, it.id, it.title, it.entries, TvSpec.railGrowth + TvSpec.columnHead, leftOut = true) } }
        }
    }
    // The rows that left their beginning stand where the pill is.
    val pill by animateFloatAsState(if (shelf.scrolled) 0f else 1f, Motion.change(), label = "pill")
    if (!shelf.scrolled || pill > 0f) Box(Modifier.graphicsLayer { alpha = pill }) { TvCorner(shell, places) }
}

/** Two rows of tiles on their way beside a photo. */
@Composable
private fun RailsPlaceholder() = TvLate {
    Column(Modifier.padding(start = TvSpec.columnLeft + TvSpec.columnHead, top = TvSpec.artistShelfTop)) {
        repeat(2) {
            Column(Modifier.height(TvSpec.railBlock)) {
                Box(Modifier.height(TvSpec.railTitle)) { TvBar(240.dp, 32.dp) }
                Row(horizontalArrangement = Arrangement.spacedBy(TvSpec.railGap)) { repeat(4) { SwiftlySkeleton(Modifier.size(TvSpec.tile.dp), SwiftlyTvLook.tile) } }
            }
        }
    }
}
