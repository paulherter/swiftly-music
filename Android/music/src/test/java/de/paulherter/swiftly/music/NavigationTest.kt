package de.paulherter.swiftly.music

import androidx.compose.runtime.BroadcastFrameClock
import de.paulherter.swiftly.music.core.LibraryCapsule
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = android.app.Application::class)
class NavigationTest {
    private val scope = CoroutineScope(Dispatchers.Unconfined + BroadcastFrameClock())
    private val navigation = Navigation(scope)
    @After fun end() = scope.cancel()

    /** On the tablet it slides over the list in the profile's column, on the phone over the settings. */
    @Test fun aLicenceOpensOverItsList() {
        val licence = MusicRoute.License("lucide", "Lucide")
        navigation.open(licence)
        assertEquals(licence, navigation.stack.pages.last().route)
        navigation.wide = true
        navigation.open(MusicRoute.Settings(SettingsPage.Licenses))
        navigation.open(licence)
        val column = navigation.profile!!.place
        assertEquals(SettingsPage.Report, column.page)
        assertEquals(listOf(MusicRoute.Settings(SettingsPage.Licenses), licence), column.stack.pages.map { it.route })
        assertEquals("nothing behind the profile", 1, navigation.stack.pages.size)
    }

    /** Winter's snow falls on under what opens and closes over the page, and stands only while the player covers all of it. */
    @Test fun theSnowStandsOnlyUnderAPlayerThatCoversThePage() {
        assertTrue(navigation.rootSeen)
        navigation.openPlayer()
        assertTrue("on its way up", navigation.rootSeen)
        navigation.playerArrived = true
        assertFalse(navigation.rootSeen)
        navigation.playerArrived = false
        assertTrue("pulled by a finger", navigation.rootSeen)
        navigation.playerArrived = true
        navigation.playerOpen = false
        assertTrue("from the first frame of closing", navigation.rootSeen)
        navigation.open(MusicRoute.License("lucide", "Lucide"))
        assertTrue("a page above, and the way back", navigation.rootSeen)
    }

    /** On the phone the profile is a sheet: its pages never land on the place under it. */
    @Test fun thePhonesProfileHasPagesOfItsOwn() {
        val phone = Navigation(scope, touch = true)
        phone.open(MusicRoute.Album("1"))
        phone.open(MusicRoute.Settings(SettingsPage.Profile))
        assertTrue(phone.placeOpen)
        phone.open(MusicRoute.Settings(SettingsPage.Profile))
        assertEquals("the page in front is not laid over itself", 0, phone.place.pages.size)
        phone.open(MusicRoute.Settings(SettingsPage.Licenses))
        phone.open(MusicRoute.License("lucide", "Lucide"))
        assertEquals(2, phone.place.pages.size)
        assertEquals(listOf<MusicRoute?>(MusicRoute.Album("1")), phone.stack.pages.map { it.route })
        phone.back()
        phone.back()
        assertTrue(phone.placeOpen)
        phone.back()
        assertFalse(phone.placeOpen)
        assertEquals("the album is still there", 1, phone.stack.pages.size)
    }

    /** Music asked for from the profile opens on the place, so the sheet goes. */
    @Test fun musicFromTheProfileClosesIt() {
        val phone = Navigation(scope, touch = true)
        phone.open(MusicRoute.Settings(SettingsPage.Equalizer))
        assertEquals(SettingsPage.Equalizer, phone.placeRoot)
        phone.open(MusicRoute.Fetching)
        assertFalse(phone.placeOpen)
        assertEquals(MusicRoute.Fetching, phone.stack.pages.last().route)
    }

    /** Unfolded or turned, the open profile goes on in the other form. */
    @Test fun aWindowThatTurnsKeepsTheProfile() {
        val phone = Navigation(scope, touch = true)
        phone.open(MusicRoute.Settings(SettingsPage.Profile))
        phone.open(MusicRoute.Settings(SettingsPage.Look))
        phone.wide = true
        phone.turned()
        assertFalse(phone.placeOpen)
        assertEquals(SettingsPage.Look, phone.profile!!.place.page)
        phone.wide = false
        phone.turned()
        assertNull(phone.profile)
        assertTrue(phone.placeOpen)
        assertEquals(MusicRoute.Settings(SettingsPage.Look), phone.place.pages.last().route)
    }

    /** Another account chosen in the profile: the profile stays and shows it. */
    @Test fun theProfileOutlivesAChangeOfAccount() {
        val phone = Navigation(scope, touch = true)
        phone.open(MusicRoute.Settings(SettingsPage.Profile))
        phone.reset(staysInProfile = true)
        assertTrue(phone.placeOpen)
        phone.reset()
        assertFalse(phone.placeOpen)
    }

    @Test fun whatOpensFromTheSearchTakesTheKeyboardAway() {
        val ways = mapOf<String, () -> Unit>(
            "a hit" to { navigation.open(MusicRoute.Album("1")) }, "a genre" to { navigation.open(MusicRoute.Genre("Jazz")) },
            "the sidebar" to { navigation.root(Region.Library) }, "a tab" to { navigation.select(Region.Start) }, "the player" to { navigation.openPlayer() },
        )
        for ((name, way) in ways) {
            navigation.reset()
            navigation.search()
            assertTrue("$name: the cursor stands in the field", navigation.searchFocused)
            assertEquals(Region.Search, navigation.region)
            way()
            assertFalse("$name: the keyboard stays", navigation.searchFocused)
        }
    }

    /** The root draws the phone's field over the bar, only while the search's own first page is in front. */
    @Test fun theFieldStandsOnlyOverTheSearchItself() {
        assertFalse(navigation.showsSearchField)
        navigation.search()
        assertTrue(navigation.showsSearchField)
        navigation.open(MusicRoute.Album("1"))
        assertFalse("an album lies on it", navigation.showsSearchField)
        navigation.select(Region.Library)
        assertFalse(navigation.showsSearchField)
    }

    /** The core as the page sees it: an intent toggles, the view follows later. */
    private class Library {
        var core: LibraryCapsule? = null
        var view: LibraryCapsule? = null
        fun send(capsule: LibraryCapsule?) { if (capsule != null) core = capsule.takeIf { it != core } }
    }

    @Test fun theVeryFirstTapOnAlbumsShowsAlbums() {
        val choice = CapsuleChoice()
        val library = Library()
        library.send(choice.choose(LibraryCapsule.ALBUMS, library.view))
        // The page comes up before the core's answer.
        library.send(choice.arrived(library.view, null))
        library.view = library.core
        library.send(choice.arrived(library.view, null))
        assertEquals(LibraryCapsule.ALBUMS, library.core)
    }

    @Test fun aSecondTapBeforeTheAnswerTakesNothingAway() {
        val choice = CapsuleChoice()
        val library = Library()
        repeat(2) { library.send(choice.choose(LibraryCapsule.ALBUMS, library.view)) }
        assertEquals(LibraryCapsule.ALBUMS, library.core)
        library.send(choice.choose(LibraryCapsule.SONGS, library.view))
        library.view = LibraryCapsule.ALBUMS
        assertNull(choice.arrived(library.view, null))
        library.view = library.core
        assertNull(choice.arrived(library.view, null))
        assertEquals(LibraryCapsule.ARTISTS, choice.choose(LibraryCapsule.ARTISTS, library.view))
    }

    @Test fun withoutAChoiceThePlaylistsCome() {
        assertEquals(LibraryCapsule.PLAYLISTS, CapsuleChoice().arrived(null, null))
        assertEquals(LibraryCapsule.SONGS, CapsuleChoice().arrived(null, LibraryCapsule.SONGS))
        assertNull(CapsuleChoice().arrived(LibraryCapsule.ALBUMS, null))
    }
}
