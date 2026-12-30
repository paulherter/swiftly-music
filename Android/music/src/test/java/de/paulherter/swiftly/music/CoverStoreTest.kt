package de.paulherter.swiftly.music

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The same cases as Apple's `ImageStoreKeyTests`: after a restart a cover is found again, and nothing of the sign-in is in its name. */
class CoverStoreTest {
    private val cover = "al-0T2ybWQjvdxqwNOncne6N6_374cf57867b98a5b"
    private fun navidrome(base: String, id: String, salt: String, size: String = "&size=600") =
        storeName("$base/rest/getCoverArt.view?id=$id$size&u=made-up&t=token$salt&s=$salt&v=1.16.1&c=Swiftly")

    @Test fun aNavidromeCoverKeepsItsNameOverRestarts() {
        val name = navidrome("http://192.168.1.5:4533", cover, "one")!!
        assertFalse("the sign-in is no part of it", listOf("made-up", "token", "one").any { it in name })
        assertEquals("the next start finds it", name, navidrome("https://music.example/navidrome", cover, "two"))
        assertNotEquals("a new picture", name, navidrome("http://192.168.1.5:4533", cover.dropLast(1) + "c", "one"))
        assertNotEquals("another size", name, navidrome("http://192.168.1.5:4533", cover, "one", "&size=300"))
    }

    @Test fun aCoverThatWouldStayTheOldOneIsNotKept() {
        for (id in listOf("al-12", "my_album", "al-12_abc", "al-12_0123456z")) assertNull(id, navidrome("https://music.example", id, "one"))
        assertNull(storeName("https://s/Items/abc/Images/Primary?fillHeight=600"))
        assertNull(storeName("https://s/Items/abc/Images/Primary?tag="))
        assertNull(storeName("not an address"))
    }

    @Test fun aJellyfinPictureGoesByItsTag() {
        val home = storeName("http://192.168.1.5:8096/Items/abc/Images/Primary?fillHeight=600&tag=f00&ApiKey=secret")
        assertEquals("/Items/abc/Images/Primary?fillHeight=600&tag=f00", home)
        assertEquals(home, storeName("https://tv.example.org/Items/abc/Images/Primary?fillHeight=600&tag=f00&api_key=other"))
        assertNotEquals(home, storeName("https://tv.example.org/Items/abc/Images/Primary?fillHeight=600&tag=f01"))
    }
}
