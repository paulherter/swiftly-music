package de.paulherter.swiftly.music

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.createComposeRule
import de.paulherter.swiftly.music.core.DeviceKind
import de.paulherter.swiftly.music.core.DownloadState
import de.paulherter.swiftly.shared.Glyph
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The icons are those of iPhone, iPad and Apple TV. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class IconsTest {
    @get:Rule val rule = createComposeRule()

    @Test fun aGenreHasTheIconOfItsName() {
        val icons = mapOf(
            "Weihnachten" to MusicGlyph.Gift, "Electronic" to Glyph.Waveform, "House" to Glyph.Waveform, "Party" to MusicGlyph.Confetti, "Hits" to MusicGlyph.Confetti,
            "Pop" to Glyph.Funkeln, "Kinder" to Glyph.Funkeln, "K-Pop" to Glyph.Globe, "Hip-Hop" to Glyph.Mic, "Sonstiges" to Glyph.Queue,
        )
        for ((name, icon) in icons) assertEquals(name, icon, GenreLook.icon(name))
    }

    @Test fun theCoresNamesLeadToTheirIcons() {
        assertEquals(MusicGlyph.Stop, glyph("stop.circle"))
        assertEquals(Glyph.TextOutline, glyph("textformat"))
        assertEquals(Glyph.AngleRight, glyph("chevron.right"))
    }

    /** Two drawings on one borrowed name would show one of them twice. */
    @Test fun everyOwnDrawingHasItsOwnName() {
        val own = listOf(MusicGlyph.Library, MusicGlyph.Stop, MusicGlyph.Arrows, MusicGlyph.Volume, MusicGlyph.Gift, MusicGlyph.Confetti, MusicGlyph.CircleUser, Glyph.Mic, Glyph.Queue)
        assertEquals(own.size, own.toSet().size)
        assertEquals(MusicGlyph.Library, Region.Library.glyph)
    }

    /** Pulled left: into Lieblingssongs, or out again. */
    @Test fun thePulledHeartShowsWhatItBecomes() {
        assertEquals(Glyph.Plus, heartSwipe(false) {}.glyph)
        assertEquals(Glyph.Minus, heartSwipe(true) {}.glyph)
    }

    @Test fun aServerThatIsAwayHasTheIconOfTheWindow() {
        assertEquals(Glyph.WlanDisruption, serverAway(wide = false))
        assertEquals(Glyph.WlanFrom, serverAway(wide = true))
    }

    /** The core says "Kein Netz" for both; only the device knows which it is. */
    @Test fun withoutANetworkTheWavesAreCrossedEverywhere() {
        assertEquals(listOf(Glyph.WlanFrom, Glyph.WlanFrom), listOf(false, true).map { offlineGlyph(online = false, wide = it) })
        assertEquals(listOf(Glyph.WlanDisruption, Glyph.WlanFrom), listOf(false, true).map { offlineGlyph(online = true, wide = it) })
        assertEquals("Kein Netz", offlineTitle(online = false, core = "Kein Netz"))
    }

    @Test fun aDownloadsRingShowsWhatIsThere() {
        assertEquals(0f, downloadShare(DownloadState.Waiting))
        assertEquals("never a bare 0", 0.02f, downloadShare(DownloadState.Loading(0uL, 0uL)))
        assertEquals("never a bare 0", 0.02f, downloadShare(DownloadState.Loading(0uL, 12uL)))
        assertEquals(0.25f, downloadShare(DownloadState.Loading(3uL, 12uL)))
    }

    @Test fun theOtherDeviceHasTheIconOfItsKind() {
        assertEquals(listOf(Glyph.Phone, Glyph.Tablet, Glyph.Tv, Glyph.Computer, Glyph.Computer),
                     listOf(DeviceKind.PHONE, DeviceKind.TABLET, DeviceKind.TV, DeviceKind.COMPUTER, DeviceKind.UNKNOWN).map { it.glyph })
    }

    @Test fun aClosedOutageComesBackWithTheNextOne() {
        var text by mutableStateOf<String?>("Kein Server")
        var phone: Outage? = null
        var tablet: Outage? = null
        rule.setContent { phone = rememberOutage(text, wide = false); tablet = rememberOutage(text, wide = true) }
        rule.runOnIdle { assertEquals("Kein Server", phone?.text); assertNull("the tablet's stays", tablet?.close); phone?.close?.invoke() }
        rule.runOnIdle { assertNull(phone); assertNotNull(tablet); text = null }
        rule.runOnIdle { assertNull(tablet); text = "Kein Server" }
        rule.runOnIdle { assertNotNull(phone) }
    }
}
