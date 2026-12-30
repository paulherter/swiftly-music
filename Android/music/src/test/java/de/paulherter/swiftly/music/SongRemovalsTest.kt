package de.paulherter.swiftly.music

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

/** Several songs taken out of a playlist one after another come back with one "Rückgängig" (iOS `SongRemovalsTests`). */
class SongRemovalsTest {
    private val a = SongRemovals.Song(1u, "a", "Alpha")
    private val b = SongRemovals.Song(1u, "b", "Beta")
    private val back = mutableListOf<SongRemovals.Song>()

    @Test fun songsRemovedWhileTheNoteStandsComeBackTogetherTheLastOneFirst() {
        val removals = SongRemovals()
        val first = removals.joined(null, a, back::add)
        val second = removals.joined(first, b, back::add)
        assertNotEquals(first.text, second.text)
        second.run()
        assertEquals(listOf(b, a), back)
    }

    @Test fun onceTheNoteHasGoneTheNextRemovalBeginsAnew() {
        val removals = SongRemovals()
        removals.joined(null, a, back::add)
        removals.joined(null, b, back::add).run()
        assertEquals(listOf(b), back)
    }

    @Test fun anotherNoteInBetweenEndsTheRowToo() {
        val removals = SongRemovals()
        removals.joined(null, a, back::add)
        removals.joined(Note("Gespeichert"), b, back::add).run()
        assertEquals(listOf(b), back)
    }
}
