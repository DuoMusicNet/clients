// Foundation-only checks. Run with bash Tests/test-profile.sh, even without the iOS simulator.
import Foundation

@main
struct ServerProfileTests {
    static func main() throws {
        precondition(MusicProfile.normalize(" CASA.test:8443/api/v1/ ") == "https://casa.test:8443")
        precondition(MusicProfile.normalize("https://casa.test:443") == "https://casa.test")
        for bad in ["", "http://home", "file:///tmp", "https://a:b@host", "host/other", "host?token=bad",
                    "https://host/#bad", "host:0", "host:65536"] {
            precondition(MusicProfile.normalize(bad) == nil, bad)
        }
        let zone=String(repeating:"a",count:32)+".play.duomusic.net:32443"
        let host="https://lan-0123456789abcdef."+zone
        let server=DirectoryServer(serverId:"id",name:"Casa",origin:"https://relay.test",relayed:true,relayRequired:false,
            directOrigin:"https://88-15-5-51."+zone,lanOrigin:host)
        precondition(server.choices.count==3 && server.choices[0].origin==host && server.choices[2].directOrigin==nil)
        precondition(Set(server.choices.map(\.id)).count==3)
        let profile = MusicProfile(origin: "https://casa.test:8443", serverId: "1", standalone: true)
        try profile.requireDirect()
        var shared = profile
        shared.playbackResume = true
        shared.playbackMode = "single"
        precondition(shared.sharedPlayback)
        shared.playbackMode = "multiple"
        precondition(!shared.sharedPlayback)
        let dataPoint = Data(#"{"playbackMode":"single","snapshot":{"queue":[{"id":"local:t_1"},{"id":"local:t_1"}],"index":1,"position":37.5,"shuffle":true,"repeat":"all","playing":false}}"#.utf8)
        let restored = try JSONDecoder().decode(PlaybackResumeReply.self, from: dataPoint)
        precondition(restored.snapshot?.valid == true && restored.snapshot?.index == 1)
        precondition(restored.snapshot?.position == 37.5 && restored.snapshot?.shuffle == true)
        let invalid = Data(#"{"playbackMode":"single","snapshot":{"queue":[],"index":0,"position":0,"shuffle":false,"repeat":"off"}}"#.utf8)
        let rejected = try JSONDecoder().decode(PlaybackResumeReply.self, from: invalid)
        precondition(rejected.snapshot?.valid == false)
        var onlineProfile = profile
        onlineProfile.issuer = "https://cuentas.test"
        onlineProfile.queueScope = String(repeating:"a",count:64)
        var secondRoute = onlineProfile
        secondRoute.origin = "https://gate.test"
        precondition(onlineProfile.playbackKey(for:"alex") == secondRoute.playbackKey(for:"alex"))
        precondition(onlineProfile.key(for:"alex") != secondRoute.key(for:"alex"))
        precondition(onlineProfile.playbackKey(for:"alex") != secondRoute.playbackKey(for:"pablo"))
        secondRoute.access.sources = ["personal"]
        precondition(onlineProfile.playbackKey(for:"alex") != secondRoute.playbackKey(for:"alex"))
        let waiting = try JSONDecoder().decode(DirectoryServer.self,
            from: Data(#"{"name":"Casa","origin":"http://127.0.0.1:3000","serverId":"one","relayRequired":true}"#.utf8))
        precondition(waiting.relayRequired == true && waiting.label == "Pasarela desconectada")
        let connected = try JSONDecoder().decode(DirectoryServer.self,
            from: Data(#"{"name":"Casa","origin":"https://gate.test","serverId":"one","relayed":true}"#.utf8))
        precondition(connected.relayRequired == nil && connected.label == "Usar pasarela de DuoMusic")
        var relay = profile
        relay.relayed = true
        do {
            try relay.requireDirect()
            preconditionFailure("A relay cannot collect a local password")
        } catch DirectoryError.relay {}
        precondition(profile.origin == profile.media)
        precondition(profile.accepts(URL(string: "https://casa.test:8443/api/v1/audio/local%3Asong")!))
        for bad in ["https://casa.test/api/v1/audio/a", "https://other.test:8443/api/v1/x",
                    "https://casa.test:8443/api/v11/x", "https://a@casa.test:8443/api/v1/x",
                    "https://legacy.duomusic.net/api/v1/audio/x"] {
            precondition(!profile.accepts(URL(string: bad)!))
        }
        precondition(profile.artwork("/api/v1/catalog/artwork/local%3Asong")?.host == "casa.test")
        precondition(profile.artwork("https://other.test/image") == nil)
        precondition(profile.artwork("/api/v1/library") == nil)
        precondition(profile.mediaURL("/api/v1/catalog/artwork/local%3Asong")?.absoluteString == "https://casa.test:8443/api/v1/catalog/artwork/local%3Asong")
        precondition(profile.mediaURL("https://mvod.itunes.apple.com/itunes-assets/loop.m3u8")?.host == "mvod.itunes.apple.com")
        for bad in ["", "http://insecure.test/loop.m3u8", "file:///tmp/loop.mp4", "/catalog/artwork/x",
                    "/api/v1/../secret", "https://user:pass@host/loop.m3u8", "https://host/with space.mp4",
                    "/api/v1/" + String(repeating: "a", count: 2048)] {
            precondition(profile.mediaURL(bad) == nil, bad)
        }
        let hosted=MusicProfile()
        precondition(hosted.accepts(URL(string: hosted.media+"/api/v1/audio/song")!))
        precondition(!hosted.accepts(URL(string: hosted.media+"/api/v1/library")!))
        precondition(hosted.mediaURL("/api/v1/catalog/artwork/x")?.absoluteString == hosted.origin + "/api/v1/catalog/artwork/x")
        precondition(hosted.key(for: "legacy") == "legacy")
        var copy = profile
        copy.origin = "https://otra.test"
        let one = profile.key(for: "u")
        precondition(one != copy.key(for: "u") && one != profile.key(for: "v"))
        copy = profile; copy.issuer = "https://accounts.test"
        precondition(one != copy.key(for: "u"))
        copy = profile; copy.access.sources = ["local"]
        precondition(one != copy.key(for: "u"))
        let data = Data(#"{"serverId":"1","user":{"id":"a","username":"u","role":"user"},"session":{"token":"t"},"access":{"connect":false,"sources":["local"],"download":false,"transcode":false}}"#.utf8)
        let reply = try JSONDecoder().decode(AuthReply.self, from: data)
        precondition(reply.access?.transcode == false && reply.access?.sources == ["local"] && reply.access?.connect == false)
        let response = HTTPURLResponse(url: URL(string: "https://casa.test")!, statusCode: 200, httpVersion: nil,
                                       headerFields: ["X-Audio-Codec": "AAC", "X-Audio-Bitrate": "192"])!
        precondition(StreamInfo(headers: response)?.codec == "aac" && StreamInfo(headers: response)?.bitrate == 192)
        print("OK · Server origin, credential scope, account caches, permissions and audio headers")
    }
}
