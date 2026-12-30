@file:OptIn(ExperimentalTestApi::class)

package de.paulherter.swiftly.music.tv

import android.app.Application
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.music.SettingsPage
import de.paulherter.swiftly.music.core.EqPreset
import de.paulherter.swiftly.music.core.OwnHeader
import de.paulherter.swiftly.music.core.SignInStep
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The rules of the sign-in, the profile and the settings on the TV. */
class TvSettingsRulesTest {
    private fun stop(step: SignInStep, services: Boolean = true, people: Boolean = true, chosen: Boolean = false, typing: Boolean = false, other: Boolean = false) = tvSignInStop(step, services, people, chosen, typing, other)

    @Test fun signInShowsThePageOfItsStep() {
        assertEquals(TvSignInStop.Services, stop(SignInStep.ADDRESS))
        assertEquals(TvSignInStop.Address, stop(SignInStep.ADDRESS, typing = true))
        assertEquals(TvSignInStop.Address, stop(SignInStep.ADDRESS, services = false))
        assertEquals(TvSignInStop.Moved, stop(SignInStep.MOVED))
        assertEquals(TvSignInStop.Code, stop(SignInStep.QUICK_CONNECT))
        assertEquals(TvSignInStop.People, stop(SignInStep.CREDENTIALS))
        assertEquals(TvSignInStop.Password, stop(SignInStep.CREDENTIALS, chosen = true))
        assertEquals(TvSignInStop.Name, stop(SignInStep.CREDENTIALS, chosen = true, other = true))
        assertEquals(TvSignInStop.Name, stop(SignInStep.SIGNING_IN, people = false))
    }

    @Test fun thePasswordWaitsForTheServer() {
        assertEquals(TvAgainMove.Send, tvAgainPressed(SignInStep.CREDENTIALS))
        assertEquals(TvAgainMove.Wait, tvAgainPressed(SignInStep.DETECTING))
        assertEquals(TvAgainMove.Ask, tvAgainPressed(SignInStep.ADDRESS))
        assertEquals(TvAgainMove.Send, tvAgainMoved(SignInStep.CREDENTIALS, false))
        assertEquals(TvAgainMove.Stop, tvAgainMoved(SignInStep.ADDRESS, true))
        assertEquals(TvAgainMove.Wait, tvAgainMoved(SignInStep.ADDRESS, false))
        assertEquals(TvAgainMove.Stop, tvAgainMoved(SignInStep.MOVED, false))
    }

    @Test fun onlyWholeHeadersGoOut() {
        val rows = listOf(TvHeaderRow(1, " X-One ", " a "), TvHeaderRow(2, "X-Two"), TvHeaderRow(3))
        assertEquals(listOf(OwnHeader("X-One", "a")), rows.sendable())
        val kept = rows.take(1)
        assertFalse(tvHeadersSavable(kept + TvHeaderRow(4), kept) { false })
        assertFalse(tvHeadersSavable(kept + TvHeaderRow(4, "X-Two"), kept) { false })
        assertFalse(tvHeadersSavable(kept + TvHeaderRow(4, "Host", "b"), kept) { it == "Host" })
        assertTrue(tvHeadersSavable(kept + TvHeaderRow(4, "X-Two", "b"), kept) { false })
        assertTrue(tvHeadersSavable(emptyList(), kept) { false })
    }

    @Test fun aRemovedHeaderHandsTheFocusOn() {
        assertEquals(TvHeaderPlace(3, TvHeaderPart.Remove), afterRemoval(listOf(1, 2, 3), 1))
        assertEquals(TvHeaderPlace(2, TvHeaderPart.Remove), afterRemoval(listOf(1, 2, 3), 2))
        assertEquals(TvHeaderAdd, afterRemoval(listOf(1), 0))
    }

    @Test fun rowsThatDoNotCountAreNotReached() {
        val one = tvSettingsSpots(TvSettingsArea.Account, listOf("a"), approves = false)
        assertEquals(listOf(TvSettingsAccount("a"), TvSettingsSpot.AddAccount, TvSettingsSpot.AddServer, TvSettingsSpot.SignOut), one)
        assertTrue(TvSettingsSpot.AskAtLaunch in tvSettingsSpots(TvSettingsArea.Account, listOf("a", "b"), approves = true))
        assertTrue(TvSettingsSpot.Approve in tvSettingsSpots(TvSettingsArea.Account, listOf("a"), approves = true))
    }

    /** As on the Apple TV: the lyrics have no switch of their own any more, and "Look" leads to the page with all of them. */
    @Test fun theseRowsAreAlwaysThere() {
        fun rows(area: TvSettingsArea) = tvSettingsSpots(area, listOf("a"), approves = false)
        assertEquals(listOf(TvSettingsSpot.Quality, TvSettingsSpot.Similar, TvSettingsSpot.Loudness, TvSettingsSpot.Crossfade, TvSettingsSpot.Equalizer, TvSettingsSpot.LyricsOnline, TvSettingsSpot.Scrobble), rows(TvSettingsArea.Playback))
        assertEquals(listOf(TvSettingsSpot.Look, TvSettingsSpot.CoverTint), rows(TvSettingsArea.Look))
        assertEquals(TvSettingsArea.Look, tvAreaOf(SettingsPage.LookChoice))
    }

    @Test fun anAreaIsMarkedOnlyWhileTheRemoteIsInItsPage() {
        val desk = TvSettingsDesk(TvSettingsArea.Playback)
        assertFalse(desk.marks(TvSettingsArea.Playback))
        desk.entered = true
        assertTrue(desk.marks(TvSettingsArea.Playback))
        assertFalse(desk.marks(TvSettingsArea.Look))
    }

    @Test fun theNextRowTakesTheFocusOfOneThatWent() {
        assertEquals("c", tvTookItsPlace(listOf("a", "b", "c"), listOf("a", "c"), "b"))
        assertEquals("b", tvTookItsPlace(listOf("a", "b", "c"), listOf("a", "b"), "c"))
        assertNull(tvTookItsPlace(listOf("a", "b"), listOf("a"), "a"))
        assertNull(tvTookItsPlace(listOf("a", "b"), listOf("a"), null))
    }

    @Test fun pagesOfThePhoneHaveTheirArea() {
        assertEquals(TvSettingsArea.Playback, tvAreaOf(SettingsPage.Equalizer))
        assertEquals(TvSettingsArea.Server, tvAreaOf(SettingsPage.OwnHeaders))
        assertEquals(TvSettingsArea.Account, tvAreaOf(SettingsPage.Profile))
    }

    @Test fun theListLiesOnItsRow() {
        assertEquals(400f - 12f - 84f, tvListTop(400f, 1, 3, 84f, 12f, 40f, 1080f))
        assertEquals(40f, tvListTop(100f, 4, 6, 84f, 12f, 40f, 1080f))
        assertEquals(1080f - 40f - 6 * 84f - 24f, tvListTop(1000f, 0, 6, 84f, 12f, 40f, 1080f))
        assertEquals(84f, TvSettingsSpec.row.value)
        assertEquals(12f, TvSettingsSpec.listInset.value)
    }

    @Test fun valuesSetElsewhereStayInTheList() {
        assertEquals(listOf(0u, 2u, 4u), tvFades(listOf(0u, 1u, 2u, 3u, 4u), 2u))
        assertEquals(listOf(0u, 2u, 3u, 4u), tvFades(listOf(0u, 1u, 2u, 3u, 4u), 3u))
        val all = listOf(EqPreset.OFF, EqPreset.CUSTOM)
        assertEquals(listOf(EqPreset.OFF), tvPresets(all, EqPreset.OFF, listOf(0, 0)))
        assertEquals(all, tvPresets(all, EqPreset.OFF, listOf(0, 3)))
        assertEquals(all, tvPresets(all, EqPreset.CUSTOM, listOf(0)))
    }

    @Test fun theLogGoesOutOnlyToWhoKnowsTheAddress() {
        val link = TvLogLink(ByteArray(12) { it.toByte() }, "zeile")
        val path = link.url("192.168.1.5", 4711).removePrefix("http://192.168.1.5:4711")
        assertEquals("/23456789ABCD/Swiftly-Protokoll.txt", path)
        fun ask(line: String) = link.answer("$line\r\nHost: tv\r\n\r\n".toByteArray())
        assertFalse(ask("GET /anders/Swiftly-Protokoll.txt HTTP/1.1").served)
        assertTrue(ask("POST $path HTTP/1.1").bytes.decodeToString().startsWith("HTTP/1.1 405"))
        assertTrue(ask("Unsinn").bytes.decodeToString().startsWith("HTTP/1.1 400"))
        repeat(TvLogLink.MAX_SERVES) { assertTrue(ask("GET $path HTTP/1.1").bytes.decodeToString().endsWith("\r\n\r\nzeile")) }
        assertFalse(ask("GET $path HTTP/1.1").served)
    }
}

/** The way of the remote through what lies over the settings. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class, qualifiers = "w1920dp-h1080dp-television-mdpi")
class TvSettingsFocusTest {
    @get:Rule val rule = createComposeRule()

    private fun press(keys: List<Key>) = keys.forEach { key -> rule.onRoot().performKeyInput { pressKey(key) }; rule.waitForIdle() }

    @Test fun theListTakesTheFocusAndGivesItBack() {
        val desk = TvSettingsDesk(TvSettingsArea.Playback)
        val places = desk.right
        var picked = -1
        rule.setContent {
            Box(Modifier.fillMaxSize()) {
                TvFront(desk.free) {
                    Column {
                        TvHolds(places, "row")
                        TvSetRow(places, "other", "Eins") { }
                        TvSetRow(places, "row", "Zwei") { desk.choice = TvSettingsChoice("row", listOf("a", "b", "c"), 1) { picked = it } }
                    }
                }
                TvSettingsChoiceLayer(desk, true)
            }
        }
        rule.waitForIdle()
        assertEquals("row", places.at)
        press(listOf(Key.DirectionCenter))
        assertFalse(desk.free)
        assertNull(places.at)
        press(listOf(Key.DirectionDown, Key.DirectionCenter))
        assertEquals(2, picked)
        assertTrue(desk.free)
        assertEquals("row", places.at)
    }

    @Test fun arrowsLeaveAField() {
        val places = TvPlaces()
        var text by mutableStateOf("")
        rule.setContent {
            Column {
                TvHolds(places, "name")
                TvFormField(places, "name", text, { text = it }, "Name", Modifier.width(760.dp))
                TvFormButton(places, "go", "Weiter") { }
            }
        }
        rule.waitForIdle()
        assertEquals("name", places.at)
        press(listOf(Key.DirectionDown))
        assertEquals("go", places.at)
        press(listOf(Key.DirectionUp))
        assertEquals("name", places.at)
    }
}
