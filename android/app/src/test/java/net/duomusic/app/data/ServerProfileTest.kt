package net.duomusic.app.data

import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.Assert.*
import org.junit.Test

class ServerProfileTest {
    @Test fun directLocalAndRelayAreExplicitAndHostBound(){
        val zone="a".repeat(32)+".play.duomusic.net:32443"
        val local="https://lan-0123456789abcdef."+zone
        val node=DirectoryServer("id","Casa","https://relay.example",relayed=true,
             directOrigin="https://88-15-5-51."+zone,lanOrigin=local)
        val choices=node.choices()
        assertEquals(3,choices.size)
        assertFalse(choices.first().relayed)
        assertEquals(local,choices.first().origin)
        assertNull(choices.last().directOrigin)
        assertEquals(2,node.copy(lanOrigin="https://127.0.0.1").choices().size)
        assertEquals(2,node.copy(lanOrigin=local.replace("32443","32442")).choices().size)
    }
    @Test fun normalizesHttpsOrigins() {
        assertEquals("https://casa.test:8443", musicOrigin(" Casa.test:8443/api/v1/ "))
        assertEquals("https://[::1]", musicOrigin("https://[::1]:443/"))
        listOf("", "http://casa", "https://a:b@casa", "https://casa/foo", "https://casa?x=1",
            "https://casa/#file", "file:///tmp").forEach {
            assertTrue(it, runCatching { musicOrigin(it) }.isFailure)
        }
    }

    @Test fun bearerScopedBySchemeHostPortAndApiPath() {
        val profile = ServerProfile(origin = "https://casa.test:8443", standalone = true)
        assertTrue(profile.accepts("https://casa.test:8443/api/v1/audio/local%3A1".toHttpUrl()))
        for (u in listOf("https://casa.test/api/v1/x", "https://casa.test:8443/foo",
            "https://casa.test:8443/api/v10/test", "http://casa.test:8443/api/v1/x",
            "https://casa.test.otra.test:8443/api/v1/x", "https://a@casa.test:8443/api/v1/x",
            "https://legacy.duomusic.net/api/v1/audio/x")) {
            assertFalse(u, profile.accepts(u.toHttpUrl()))
        }
        assertEquals(profile.origin, profile.media)
        val hosted = ServerProfile()
        assertEquals(HOSTED_SERVER,hosted.copy(online=true).media)
        assertTrue(hosted.accepts("${hosted.media}/api/v1/audio/x".toHttpUrl()))
        assertFalse(hosted.accepts("${hosted.media}/api/v1/library".toHttpUrl()))
    }

    @Test fun isolateServerAccountModeAndSourcesEvenWithIdenticalIds() {
        val profile = ServerProfile(origin = "https://a.test", serverId = "one", standalone = true)
        val keys = listOf(profile.key("u"), profile.key("other"), profile.copy(serverId = "two").key("u"),
            profile.copy(online = true).key("u"), profile.copy(origin = "https://b.test").key("u"),
            profile.key("u",listOf("local")), profile.key("u",listOf("local","usb")))
        assertEquals(keys.size, keys.toSet().size)
        assertEquals(keys.last(), profile.key("u",listOf("usb","local")))
        assertEquals("existing", ServerProfile().key("existing"))
    }

    @Test fun accessDefaultsToLegacyOnlyWhenAbsent() {
        val reply = json.decodeFromString<AuthReply>("""{"serverId":"one","access":{"connect":false,"sources":["local"],"transcode":false,"download":false}}""")
        assertFalse(reply.access.connect)
        assertFalse(reply.access.transcode)
        assertFalse(reply.access.download)
        assertEquals(listOf("local"), reply.access.sources)
        assertTrue(json.decodeFromString<AuthReply>("{}").access.connect)
    }

    @Test fun playbackScopeIsExplicitAndBackwardsCompatible() {
        val old = json.decodeFromString<AuthReply>("""{"playbackMode":"single"}""")
        assertFalse(old.playbackResume)
        val modern = json.decodeFromString<AuthReply>("""{"playbackMode":"single","playbackResume":true}""")
        assertTrue(modern.playbackResume)
        assertEquals("single", modern.playbackMode)
    }

    @Test fun neverSubmitLocalPasswordAtRelay() {
        ServerProfile().requireDirect()
        val remote = json.decodeFromString<ServerProfile>("""{"origin":"https://gate.test","relayed":true}""")
        assertTrue(runCatching { remote.requireDirect() }.isFailure)
        val listed = json.decodeFromString<DirectoryServer>("""{"name":"Casa","origin":"https://gate.test","serverId":"one","relayed":true}""")
        assertTrue(listed.relayed)
        assertEquals("Usar pasarela de DuoMusic", listed.label)
        val waiting = json.decodeFromString<DirectoryServer>("""{"name":"Casa","origin":"http://127.0.0.1:3000","serverId":"one","relayRequired":true}""")
        assertTrue(waiting.relayRequired)
        assertEquals("Pasarela desconectada", waiting.label)
    }
}
