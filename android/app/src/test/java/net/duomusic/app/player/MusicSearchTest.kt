package net.duomusic.app.player

import org.junit.Assert.*
import org.junit.Test

class MusicSearchTest {
    @Test fun handlesAssistantMetadataWithinTheMusicCatalog(){
        assertEquals("Sol",spokenSearch(" Sol ","Luna","Mar"))
        assertEquals("Luna Mar",spokenSearch(null,"Luna","Mar"))
        assertEquals("",spokenSearch("",null,null))
        assertNull(spokenSearch("https://example.test/track",null,null))
        assertNull(spokenSearch("two\nlines",null,null))
        assertNull(spokenSearch("a".repeat(201),null,null))
    }
}
