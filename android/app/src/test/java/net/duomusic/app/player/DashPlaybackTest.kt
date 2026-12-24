package net.duomusic.app.player

import javax.xml.parsers.DocumentBuilderFactory
import kotlinx.serialization.json.Json
import net.duomusic.app.data.PlaybackDescriptor
import org.junit.Assert.*
import org.junit.Test

class DashPlaybackTest {
    private val kid = "00112233445566778899aabbccddeeff"
    private val key = "ffeeddccbbaa99887766554433221100"
    private val base = "https://music.example/api/v1/"

    @Test fun jwks() {
        assertEquals("""{"keys":[{"kty":"oct","k":"_-7dzLuqmYh3ZlVEMyIRAA","kid":"ABEiM0RVZneImaq7zN3u_w","alg":"A128CTR"}]}""",
            clearKeyResponse(mapOf(kid to key)))
        assertThrows(IllegalArgumentException::class.java) { clearKeyResponse(mapOf(kid to "00")) }
    }

    @Test fun mpd() {
        fun urls(body: String): List<String> {
            val xml = normalizeMpd("""<MPD xmlns="urn:mpeg:dash:schema:mpd:2011">$body</MPD>""", base)
            val doc = DocumentBuilderFactory.newInstance().apply { isNamespaceAware = true }
                .newDocumentBuilder().parse(xml.byteInputStream())
            val nodes = doc.getElementsByTagNameNS("*", "BaseURL")
            return List(nodes.length) { nodes.item(it).textContent }
        }
        assertEquals(listOf(base), urls("<Period/>"))
        assertEquals(listOf("${base}audio/a%3Ab?x=1&y=2", "${base}audio/b"),
            urls("<BaseURL>audio/a%3Ab?x=1&amp;y=2</BaseURL><Period><BaseURL>/api/v1/audio/b</BaseURL></Period>"))
        assertThrows(IllegalArgumentException::class.java) { normalizeMpd("<!DOCTYPE MPD><MPD/>", base) }
    }

    @Test fun quality() {
        assertEquals(PlaybackOptions("original", "original", null, null), playbackOptions("320", false, true))
        assertEquals(PlaybackOptions("original", "original", null, true), playbackOptions("original", true, true))
        for (q in listOf("320", "192", "128")) {
            assertEquals(PlaybackOptions(q, null, "2", null), playbackOptions(q, true, false))
            assertEquals(PlaybackOptions(q, null, "2", true), playbackOptions(q, true, true))
        }
    }

    @Test fun selection() {
        val dash = Json.decodeFromString<PlaybackDescriptor>(
            """{"kind":"dash","drm":"clearkey","manifest":"<MPD/>","keys":{"$kid":"$key"},"info":{"codec":"aac","replayPeak":null}}""")
        assertTrue(dash.useDash())
        assertFalse(dash.useDash(failed = true))
        assertFalse(dash.copy(keys = emptyMap()).useDash())
        assertFalse(dash.copy(drm = "other").useDash())
        assertFalse(PlaybackDescriptor().useDash())
        assertFalse(null.useDash())
    }
}
