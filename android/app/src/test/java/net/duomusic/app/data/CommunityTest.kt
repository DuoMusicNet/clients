package net.duomusic.app.data

import org.junit.Assert.*
import org.junit.Test

class CommunityTest {
    @Test fun sharingDropsPrivateFields() {
        val song=Track(id="local:hidden",title="Luz",artist="Sol",duration=123.0,album="Luna",coverUrl="https://private.test",isrc="ESABC2512345")
        val encoded=json.encodeToString(MusicReference.serializer(),song.reference())
        assertFalse(encoded.contains("private")||encoded.contains("hidden")||encoded.contains("https"))
        assertTrue(encoded.contains("ESABC2512345"))
    }
    @Test fun resolverPreservesPositionsAndSkipsConflicts() {
        val track=Track(id="local:a",title="Luz",isrc="ESABC2512345")
        val exact=ResolvedChoice(track,100)
        val batch=ResolveResponse(listOf(
            ResolvedRow(3,"exact",listOf(exact.copy(track=track.copy(id="extra:c")))),
            ResolvedRow(0,"exact",listOf(exact)),
            ResolvedRow(2,"exact",listOf(exact)),
            ResolvedRow(1,"review",listOf(exact)),
            ResolvedRow(4,"likely",listOf(exact.copy(track=track.copy(explicit=true)))),
            ResolvedRow(5,"exact",listOf(exact,exact.copy(track=track.copy(isrc="ESABC2512346"))))))
        val result=batch.ordered(6,Access(sources=listOf("local"),cleanOnly=true))
        assertEquals(listOf(track,null,track,null,null,null),result)
        assertThrows(IllegalArgumentException::class.java){ batch.ordered(7,Access()) }
    }
}
