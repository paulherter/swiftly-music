package de.paulherter.swiftly.music

import de.paulherter.swiftly.music.core.RequestStatus
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** What asks the server or the person, and how. */
class AsksTest {
    @Test fun onlyTheTabletsPlusAsksByItself() {
        assertTrue(plusAsks(wide = true, status = null))
        assertTrue(plusAsks(wide = true, status = RequestStatus.Idle))
        assertFalse("asked already", plusAsks(wide = true, status = RequestStatus.Sending))
        assertFalse("nothing left to ask with", plusAsks(wide = true, status = RequestStatus.QuotaReached))
        assertFalse("the phone opens the page", plusAsks(wide = false, status = null))
    }

    @Test fun onlyThePhoneAsksFromBelowAndOnlyWithAnIcon() {
        val delete = Question("Playlist löschen?", null, "Löschen") {}
        val decline = Question("Anfrage ablehnen?", null, "Ablehnen", "xmark") {}
        assertFalse(delete.fromBelow(wide = false))
        assertTrue(decline.fromBelow(wide = false))
        assertFalse(decline.fromBelow(wide = true))
    }

    @Test fun theTabletsRowSaysOnlyWhatIsWrong() {
        assertEquals("Der Server antwortet nicht.", firstSentence("Der Server antwortet nicht. Ist er eingeschaltet?"))
        assertEquals("Kein Server", firstSentence("Kein Server"))
    }

    @Test fun aSecondTapWhileItTriesAsksNothing() = runBlocking {
        val attempt = Attempt()
        val answer = CompletableDeferred<Unit>()
        var asked = 0
        val first = launch { attempt.run({ asked++ }) { answer.await() } }
        yield()
        assertTrue(attempt.runs)
        attempt.run({ asked++ }) {}
        assertEquals(1, asked)
        answer.complete(Unit)
        first.join()
        assertFalse(attempt.runs)
        attempt.run({ asked++ }) {}
        assertEquals(2, asked)
    }
}
