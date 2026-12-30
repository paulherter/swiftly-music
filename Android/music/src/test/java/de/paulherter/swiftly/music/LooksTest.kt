package de.paulherter.swiftly.music

import android.app.Application
import de.paulherter.swiftly.music.core.LookAccentInfo
import de.paulherter.swiftly.music.core.LookInfo
import de.paulherter.swiftly.music.core.LookModelInterface
import de.paulherter.swiftly.music.core.LookPaletteInfo
import de.paulherter.swiftly.music.core.LookSelectionInfo
import de.paulherter.swiftly.shared.Theme
import java.lang.reflect.Proxy
import java.time.Instant
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What Music makes of the core's looks. The rules themselves are tested over the real core (`tests/surface.rs`, `a_seasons_look_...`). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class LooksTest {
    private val before = Theme.Tones(Theme.accent, Theme.accentLight, Theme.accentQuiet, Theme.onAccent, Theme.warning)
    /** What the device keeps over a restart. */
    private var saved = "original"
    private val owned = mutableSetOf<String>()
    private var today = "2026-11-20"

    @After fun back() = Theme.applyTones(before)

    private fun accent(id: String) = if (id == "winter") LookAccentInfo("frost", 0xA9DCFFu, 0xCBEBFFu, 0x1A2B3Au, 0x06121Cu, null, "Türkis")
                                     else LookAccentInfo("teal", 0x50D5DAu, 0x7AE6EAu, 0x113435u, 0x061212u, null, "Türkis")

    private fun look(id: String) = LookInfo(id = id, nameKey = if (id == "winter") "Winter" else "Original", accent = accent(id), glowColor = 0x8FCBFFu, defaultGlow = "off", background = 0x0A0A0Bu,
        logoGradient = emptyList(), iconName = null, isGift = id == "winter", seasonId = null)

    private fun palette(selection: LookSelectionInfo) = selection.lookId.let { LookPaletteInfo(look = look(it), accent = accent(it), glow = "off", iconName = null, glowColor = 0x8FCBFFu, glowTint = null, markColor = 0u) }

    private fun inSeason(now: Double) = Instant.ofEpochSecond(now.toLong()) in Instant.parse("2026-12-20T00:00:00Z")..Instant.parse("2027-01-15T23:59:59Z")

    /** The app just started, and nobody supports. Only the calls Music may make here are answered: a preview would fail. */
    private fun started(): Looks {
        val model = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(LookModelInterface::class.java)) { _, method, given ->
            when (method.name) {
                "followPlayer", "isSupporter", "isPreviewing" -> false
                "effectsOn" -> true
                "mayWear" -> (given[0] as LookSelectionInfo).lookId.let { it == "original" || it in owned }
                "saved", "selection" -> LookSelectionInfo(saved, null, null, null)
                "owned" -> owned.toList()
                "freeLooks", "pickerLooks" -> listOfNotNull("original", "winter".takeIf { inSeason(given[0] as Double) || saved == it })
                "claim" -> { saved = given[0] as String; owned += saved; LookSelectionInfo(saved, null, null, null) }
                "choose" -> { saved = (given[0] as LookSelectionInfo).lookId; true }
                "endSeason" -> (saved == "winter" && !inSeason(given[0] as Double)).also { if (it) saved = "original" }
                else -> error("Music does not ask for ${method.name}")
            }
        } as LookModelInterface
        return Looks(model, ::look, ::palette) { Instant.parse("${today}T12:00:00Z").toEpochMilli() }
    }

    @Test fun outOfSeasonThereIsNothingToChoose() {
        val looks = started()
        assertFalse(looks.offered())
        assertEquals(listOf("original"), looks.free().map { it.id })
    }

    @Test fun aLookIsWornAndStaysAfterARestart() {
        today = "2026-12-27"
        val looks = started()
        assertTrue(looks.offered())
        looks.wear(looks.free().last())
        assertEquals("winter", looks.worn.id)
        assertEquals("picked up with the first choice", setOf("winter"), owned)

        Theme.applyTones(before)
        val again = started()
        again.endSeasonIfOver()
        assertEquals("winter", again.worn.id)
        assertEquals(accent("winter").tones.main, Theme.accent)
        assertEquals("the app's own warning", before.warning, Theme.warning)
    }

    @Test fun afterTheSeasonTheLookBeforeComesBack() {
        today = "2026-12-27"
        started().run { wear(free().last()) }
        today = "2027-01-16"
        val looks = started()
        assertTrue("worn, it can still be put away", looks.offered())
        looks.endSeasonIfOver()
        assertEquals("original", looks.worn.id)
        assertEquals(accent("original").tones.main, Theme.accent)
        assertFalse(looks.offered())
    }
}
