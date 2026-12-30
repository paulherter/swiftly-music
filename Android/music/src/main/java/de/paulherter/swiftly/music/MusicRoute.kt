package de.paulherter.swiftly.music

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.unit.Dp
import de.paulherter.swiftly.design.parts.SwiftlyZoomPick
import de.paulherter.swiftly.music.core.CollectionKind
import de.paulherter.swiftly.music.core.EntityKind
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.music.core.LibraryCapsule
import de.paulherter.swiftly.music.core.MixSuggestionTarget
import de.paulherter.swiftly.music.core.RailKind
import de.paulherter.swiftly.music.core.SearchIntent
import de.paulherter.swiftly.music.core.TileTarget
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.CoroutineScope

/** The places of the tab bar (iOS `Region`). */
enum class Region(val title: String, val glyph: Glyph) {
    Start("Start", Glyph.TabHome), Library("Bibliothek", MusicGlyph.Library), Search("Suche", Glyph.TabSearch);

    val word: String get() = translated(title)
}

/** A page above a place (iOS `MusicRoute`). A new page is one more case here and its line in `Page` (`MusicRoot.kt`). */
sealed interface MusicRoute {
    data class Album(val id: String) : MusicRoute
    data class Playlist(val id: String) : MusicRoute
    data object Favourites : MusicRoute
    data class Mix(val target: MixSuggestionTarget) : MusicRoute
    data class Artist(val id: String) : MusicRoute
    data class ArtistTop(val id: String, val name: String) : MusicRoute
    data class ArtistAlbums(val id: String) : MusicRoute
    data class Genre(val name: String) : MusicRoute
    data class Rail(val kind: RailKind) : MusicRoute
    data object Downloaded : MusicRoute
    data class Settings(val page: SettingsPage) : MusicRoute
    /** One part of "Open-Source-Lizenzen", with the name its page is headed by. */
    data class License(val id: String, val name: String) : MusicRoute
    data class OutsideAlbum(val key: String) : MusicRoute
    data class OutsideArtist(val key: String) : MusicRoute
    data object Fetching : MusicRoute
    data object Approvals : MusicRoute
}

/** Opens out of the tile it was tapped on and goes back into it; every other page slides in from the right (iOS `MusicRoute.zooms`). */
internal val MusicRoute.zooms: Boolean
    get() = when (this) {
        is MusicRoute.Album, is MusicRoute.Playlist, is MusicRoute.Artist, is MusicRoute.Favourites, is MusicRoute.Mix, is MusicRoute.Genre,
        is MusicRoute.OutsideAlbum, is MusicRoute.OutsideArtist -> true
        else -> false
    }

/** The pages of the profile and the settings. */
enum class SettingsPage { Profile, Account, QuickConnect, Playback, Equalizer, Downloads, SmartDownloads, Look, Server, OwnHeaders, Report,
    // The tablet's own: what is a choice from below on the phone is a page here.
    AddAccount, AddServer, QualityWifi, QualityCellular, QualityDownload, Crossfade, SmartBudget, LookChoice, Fault, News, Licenses,
    // Only with `-Pshare=true` something leads to these (`Share`).
    Devices, ConnectDevice, Receive }

/** Where a tile leads. Audiobooks have no page in this app. */
val TileTarget.route: MusicRoute?
    get() = when (this) {
        is TileTarget.Collection -> when (collection.kind) {
            CollectionKind.ALBUM -> MusicRoute.Album(collection.id)
            CollectionKind.ARTIST -> MusicRoute.Artist(collection.id)
            CollectionKind.PLAYLIST -> MusicRoute.Playlist(collection.id)
            CollectionKind.AUDIOBOOK -> null
        }
        is TileTarget.Favourites -> MusicRoute.Favourites
        is TileTarget.Genre -> MusicRoute.Genre(name)
        is TileTarget.Mix -> MusicRoute.Mix(target)
        is TileTarget.Outside -> outsideRoute(key)
    }

/** The page of something that is not in the library yet; a song has none. */
fun outsideRoute(key: String): MusicRoute? = when {
    key.startsWith("album:") -> MusicRoute.OutsideAlbum(key)
    key.startsWith("artist:") -> MusicRoute.OutsideArtist(key)
    else -> null
}

/** Where a row leads; a song plays instead. */
val EntityRow.route: MusicRoute?
    get() = when (kind) {
        EntityKind.ALBUM -> MusicRoute.Album(id)
        EntityKind.ARTIST -> MusicRoute.Artist(id)
        EntityKind.PLAYLIST -> MusicRoute.Playlist(id)
        EntityKind.SONG -> null
    }

/** Which place is shown and what stands on it; the player pushes its pages onto the shown place. */
@Stable
class Navigation(private val scope: CoroutineScope, private val touch: Boolean = false) {
    var region by mutableStateOf(Region.Start)
        private set
    /** Counts the taps on the open tab while its first page stood alone: that page scrolls to its top. */
    var again by mutableStateOf(0)
        private set
    var playerOpen by mutableStateOf(false)
    /** The open player stands over the whole window; false again as soon as a finger pulls it. */
    internal var playerArrived by mutableStateOf(false)
    /** The same for the tablet's profile. */
    internal var profileArrived by mutableStateOf(false)
    /** What the player opened from below. */
    var playerSheet by mutableStateOf<PlayerSheet?>(null)
    /** The panel that shows in the big player. */
    internal var playerPane by mutableStateOf<Pane?>(null)
    /** What stands in the search field; the tablet has it over every page. */
    var searchText by mutableStateOf("")
    /** The cursor stands in the search field; a page or place that opens takes the keyboard away. */
    var searchFocused by mutableStateOf(false)
    /** The window is a tablet's: the settings lie over all of it. */
    internal var wide = false
    /** The tablet's profile; null while it is closed. */
    internal var profile by mutableStateOf<WideProfile?>(null)
    /** The phone's profile: a sheet with pages of its own, the first one is [placeRoot]. */
    internal var placeOpen by mutableStateOf(false)
    internal var placeRoot by mutableStateOf(SettingsPage.Profile)
        private set
    internal val place = MusicStack("place", scope)
    internal val capsules = CapsuleChoice()
    /** Where the search was opened from. */
    private var beforeSearch = Region.Start
    /** The tiles the phone's pages grow out of; null where every page has its own way in (the TV). */
    internal val zoom: SwiftlyZoomPick? = if (touch) SwiftlyZoomPick() else null
    private val stacks = Region.entries.associateWith { MusicStack(it.name, scope, zoom) }
    val stack: MusicStack get() = stacks.getValue(region)

    fun select(next: Region) {
        if (next != region) go(next)
        else if (stack.pages.isNotEmpty()) stack.popToRoot()
        else again++
    }

    /** From the sidebar: the place's own first page, without what stood on it. */
    fun root(next: Region) { go(next); stack.popToRoot() }

    /** A row of the sidebar takes the place of the pages that stood on the shown place. */
    internal fun instead(route: MusicRoute) {
        searchFocused = false
        profile = null
        stack.replace(route)
    }

    /** The cursor went into the tablet's field: the search comes to the front. */
    fun search() {
        if (region != Region.Search || stack.pages.isNotEmpty()) root(Region.Search)
        searchFocused = true
    }
    fun leaveSearch() = go(beforeSearch)

    private fun go(next: Region) {
        if (next == Region.Search && region != Region.Search) beforeSearch = region
        region = next
        searchFocused = false
    }

    internal fun openPlayer(pane: Pane? = null) { searchFocused = false; playerPane = pane; playerOpen = true }

    fun open(route: MusicRoute) {
        searchFocused = false
        val settings = profile
        if (wide && route is MusicRoute.Settings) {
            settings?.show(route.page) ?: run { profile = WideProfile(scope, route.page) }
        } else if (settings != null && route is MusicRoute.License) {
            settings.place.stack.push(route)
        } else if (touch && !wide && route is MusicRoute.Settings) {
            if (!placeOpen) { place.clear(); placeRoot = route.page; placeOpen = true }
            else if (place.pages.isNotEmpty() || route.page != placeRoot) place.push(route)
        } else if (placeOpen && route is MusicRoute.License) {
            place.push(route)
        } else {
            profile = null
            placeOpen = false
            // Taken in any case: a tile that was noted never opens a later page.
            val tile = zoom?.take(stack.level(stack.top))
            stack.push(route, tile?.takeIf { !wide && route.zooms && it.id == route.toString() })
        }
    }

    /** A page asked for in the big player: it opens once the player is down, or the page would make the mini player jump. */
    internal fun leavePlayer(route: MusicRoute) {
        if (!playerOpen) return open(route)
        afterPlayer = route
        playerOpen = false
    }

    private var afterPlayer: MusicRoute? = null

    internal fun playerGone() { afterPlayer?.let { afterPlayer = null; open(it) } }

    fun back() {
        val open = profile
        if (open == null && placeOpen) { if (place.pages.isNotEmpty()) place.back() else placeOpen = false }
        else if (open == null) stack.back() else if (open.place.stack.pages.isNotEmpty()) open.place.stack.back() else profile = null
    }

    /** The window became wide or narrow: what stood open of the profile goes on in the other form. */
    internal fun turned() {
        val column = profile
        if (wide && placeOpen) {
            val page = (place.pages.lastOrNull { it.route is MusicRoute.Settings }?.route as? MusicRoute.Settings)?.page ?: placeRoot
            placeOpen = false
            profile = WideProfile(scope, page)
        } else if (!wide && column != null) {
            profile = null
            open(MusicRoute.Settings(SettingsPage.Profile))
            // The account stands beside the tablet's list from the start: nobody asked for it.
            if (column.place.page != SettingsPage.Account) place.push(MusicRoute.Settings(column.place.page))
        }
    }

    /** Another account: nothing of the old one stays open. [staysInProfile]: it was changed there, and the profile shows the new one. */
    fun reset(staysInProfile: Boolean = false) {
        stacks.values.forEach { it.clear() }
        capsules.seen(null, again = true)
        if (staysInProfile && (profile != null || placeOpen)) return
        profile = null
        placeOpen = false
        region = Region.Start
        beforeSearch = Region.Start
        searchText = ""
        searchFocused = false
        afterPlayer = null
        playerOpen = false
        playerSheet = null
    }
}

/**
 * **Which kind the tablet's library was told to show.** The core answers a moment later, and its intent toggles: asked by the old view, the very
 * first tap on "Alben" would be followed by the page's own "Playlists", and a second tap would take the choice away again.
 */
internal class CapsuleChoice {
    /** Sent, but not in the view yet. */
    private var sent: LibraryCapsule? = null

    /** The sidebar's choice: what to send, or null when it stands (or is on its way) already. */
    fun choose(capsule: LibraryCapsule, shown: LibraryCapsule?): LibraryCapsule? = capsule.takeIf { it != (sent ?: shown) }?.also { sent = it }

    fun seen(shown: LibraryCapsule?, again: Boolean = false) { if (again || shown == sent) sent = null }

    /** There is no mixed list on the tablet: without a choice it shows [first], else the playlists. */
    fun arrived(shown: LibraryCapsule?, first: LibraryCapsule?): LibraryCapsule? {
        seen(shown)
        return if (shown == null && sent == null) choose(first ?: LibraryCapsule.PLAYLISTS, null) else null
    }
}

/** What every page gets from the root: the app, the way on and back, and the window. */
class Shell(val session: MusicSession, val navigation: Navigation, val clearance: Dp, val wide: Boolean, val signInAgain: () -> Unit, val addAccount: (String?) -> Unit) {
    fun open(route: MusicRoute?) { if (route != null) navigation.open(route) }
    fun back() = navigation.back()
    fun search(text: String) { navigation.searchText = text; session.search.send(SearchIntent.SetText(text)) }
}
