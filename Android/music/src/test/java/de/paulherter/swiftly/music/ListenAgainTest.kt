package de.paulherter.swiftly.music

import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.music.core.CollectionKind
import de.paulherter.swiftly.music.core.CollectionRef
import de.paulherter.swiftly.music.core.GridKind
import de.paulherter.swiftly.music.core.Rail
import de.paulherter.swiftly.music.core.RailKind
import de.paulherter.swiftly.music.core.RailsPart
import de.paulherter.swiftly.music.core.StartGridItem
import de.paulherter.swiftly.music.core.Tile
import de.paulherter.swiftly.music.core.TileTarget
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

class ListenAgainTest {
    private fun album(id: String) = TileTarget.Collection(CollectionRef(CollectionKind.ALBUM, id, id, null, null, null))
    private fun heard(id: String) = StartGridItem(id = "album:$id", target = album(id), kind = GridKind.ALBUM, title = id, image = null, tintKey = null, trackCount = null)
    private fun tile(id: String) = Tile(id, id, album(id), id, null, null, emptyList(), null, null, null, false)

    @Test fun `what is heard often and what came last fill the nine, nothing twice`() {
        val often = Rail(RailKind.Frequent, "Often", (1..4).map { tile("o$it") } + tile("h1"))
        val added = Rail(RailKind.Added, "Added", (1..9).map { tile("a$it") } + tile("o1"))
        // The order of the rails on the page does not matter.
        val again = listenAgain(RailsPart(listOf(heard("h1"), heard("h2")), listOf(added, often), null))
        assertEquals(listOf("h1", "h2", "o1", "o2", "o3", "o4", "a1", "a2", "a3"), again.map { it.title })
    }

    @Test fun `two columns where three would cut the names`() {
        assertEquals(2, againColumns(723.dp))
        assertEquals(3, againColumns(724.dp))
    }

    /** The last parameter of `SwiftlyRow` draws: a lambda behind the call would run whenever the row shows, not on a tap. */
    @Test fun `no row does its deed by standing there`() {
        val calls = File("src/main/java").walk().filter { it.extension == "kt" }.flatMap { file ->
            Regex("""SwiftlyRow\(SwiftlyRowMode\.Navigation""").findAll(file.readText()).map { file.name to call(file.readText(), it.range.first + "SwiftlyRow".length) }
        }.toList()
        check(calls.isNotEmpty())
        assertEquals(emptyList<Pair<String, String>>(), calls.filter { (_, call) -> "action = " !in call })
    }

    private fun call(text: String, from: Int): String {
        var depth = 0
        for (i in from until text.length) when (text[i]) { '(' -> depth++; ')' -> if (--depth == 0) return text.substring(from, i + 1) }
        error("no end")
    }
}
