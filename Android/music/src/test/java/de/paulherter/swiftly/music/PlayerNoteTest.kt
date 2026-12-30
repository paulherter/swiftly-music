package de.paulherter.swiftly.music

import android.app.Application
import android.content.pm.ProviderInfo
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** Whom Music believes when it asks for the support of the player. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class PlayerNoteTest {
    private val ours = PlayerNote.bytes(PlayerNote.KEYS.first())

    @Test fun theKeysAreFingerprints() {
        for (key in PlayerNote.KEYS) assertTrue(key, Regex("[0-9a-f]{64}").matches(key))
        assertEquals(32, ours.size)
        assertArrayEquals(byteArrayOf(0xdf.toByte(), 0x79, 0x87.toByte()), ours.copyOf(3))
    }

    @Test fun onlyAKnownKeyCounts() {
        assertTrue(PlayerNote.known({ it.contentEquals(ours) }, { false }, debug = false))
        val play = PlayerNote.bytes("726193bbab2c6fedccb14058a341b2c5e7df0d1a6b47ce7c87eff29eced4478f")
        assertTrue("the player from Google Play", PlayerNote.known({ it.contentEquals(play) }, { false }, debug = false))
        assertFalse(PlayerNote.known({ false }, { false }, debug = false))
        assertFalse("the same key as this app is enough in debug builds only", PlayerNote.known({ false }, { true }, debug = false))
        assertTrue(PlayerNote.known({ false }, { true }, debug = true))
    }

    @Test fun aStrangerIsNotAsked() {
        var asked = false
        assertNull(PlayerNote.answer({ false }) { asked = true; "{}" })
        assertFalse(asked)
        assertEquals("{}", PlayerNote.answer({ true }) { "{}" })
    }

    @Test fun aScannedCodeOpensInThePlayerOnly() {
        val intent = PlayerNote.connects("ABCD2345")
        assertEquals("swiftly://t#ABCD2345", intent.dataString)
        assertEquals("de.paulherter.swiftly", intent.`package`)
        assertFalse("no player here", PlayerNote.trusted(RuntimeEnvironment.getApplication()))
    }

    @Test fun whateverGoesWrongIsNoNote() {
        assertNull(PlayerNote.answer({ error("no such package") }) { "{}" })
        assertNull(PlayerNote.answer({ true }) { throw SecurityException() })
        assertNull(PlayerNote.answer({ true }) { throw IllegalArgumentException("Unknown authority") })
        assertNull(PlayerNote.answer({ true }) { null })
    }

    @Test fun withoutThePlayerThereIsNone() = assertNull(PlayerNote.read(RuntimeEnvironment.getApplication()))

    @Test fun anotherAppUnderThePlayersNameIsNone() {
        val app = RuntimeEnvironment.getApplication()
        shadowOf(app.packageManager).addOrUpdateProvider(ProviderInfo().apply { packageName = "com.example.other"; name = "com.example.other.Notes"; authority = "de.paulherter.swiftly.passedon" })
        assertNull(PlayerNote.read(app))
    }
}
