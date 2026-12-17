// Foundation-only checks for the Rust server 1.14 additions: capabilities, DJ Lua, discovery and listening.
import Foundation

@main
struct NewServerTests {
    static func main() throws {
        let discoveryJSON = """
        {"name":"DuoMusic","apiVersion":1,"version":"1.14.0","serverId":"srv-1","serverName":"Casa",
         "capabilities":{"serverSideAudio":true,"downloads":true,"preferDirect":true,"relayed":false,
         "privateArtwork":true,"history":false,"personalization":false,"djLua":true,
         "listeningHistory":true,"discovery":true},
         "accounts":{"origin":"https://duomusic.net","linked":false}}
        """
        let discovery = try JSONDecoder().decode(MusicDiscovery.self, from: Data(discoveryJSON.utf8))
        precondition(discovery.capabilities?.djLua == true && discovery.capabilities?.listeningHistory == true)
        let profile = try MusicDirectory.profile(from: discovery, origin: "https://music.example")
        precondition(profile.standalone && !profile.hosted && profile.media == "https://music.example")
        precondition(profile.djLua == true && profile.listeningHistory == true && profile.discovery == true)
        precondition(profile.history == false && profile.personalization == false)
        precondition(profile.serverId == "srv-1" && profile.name == "Casa")

        let settings = try JSONDecoder().decode(DJSettings.self, from: Data(#"{"enabled":true,"model":"qwen","profile":"abc","provider":"Ollama","local":true}"#.utf8))
        precondition(settings.enabled && settings.model == "qwen" && settings.profile == "abc" && settings.local)
        let off = try JSONDecoder().decode(DJSettings.self, from: Data(#"{"enabled":false}"#.utf8))
        precondition(!off.enabled && off.profile == "")
        let reply = try JSONDecoder().decode(DJReply.self, from: Data(#"{"queries":["Rosalía","Bad Bunny"]}"#.utf8))
        precondition(reply.queries == ["Rosalía", "Bad Bunny"])

        let track1 = #"{"id":"local:t_1","title":"Song One","duration":180,"artist":"Artist","artistId":"local:r_1","album":"Album","albumId":"local:a_1","track":1,"disc":1,"coverUrl":"/api/v1/catalog/artwork/local%3At_1","codec":"flac","bitrate":850,"sampleRate":44100}"#
        let track2 = #"{"id":"local:t_2","title":"Song Two","duration":200,"artist":"Other","artistId":"local:r_2","album":"Album 2","albumId":"local:a_2","coverUrl":"/api/v1/catalog/artwork/local%3At_2"}"#
        let discoveryBody = """
        {"daily":[\(track1)],"weekly":[\(track2)],"recent":[\(track1)],"radar":[],"personalized":true,
         "trends":[{"track":\(track2),"listeners":4}],"genres":[{"name":"Pop","count":12}],"moods":[],"decades":[{"name":"2000","count":3}]}
        """
        let lib = try JSONDecoder().decode(LibraryDiscovery.self, from: Data(discoveryBody.utf8))
        precondition(lib.daily.count == 1 && lib.daily[0].id == "local:t_1" && lib.daily[0].title == "Song One")
        precondition(lib.weekly.count == 1 && lib.weekly[0].id == "local:t_2")
        precondition(lib.personalized && lib.trends.first?.listeners == 4 && lib.trends.first?.track.id == "local:t_2")
        precondition(lib.genres.first?.name == "Pop" && lib.decades.first?.count == 3)
        let emptyDisc = try JSONDecoder().decode(LibraryDiscovery.self, from: Data("{}".utf8))
        precondition(emptyDisc.daily.isEmpty && !emptyDisc.personalized && emptyDisc.trends.isEmpty)

        let listeningBody = """
        {"enabled":true,"shareOwner":false,"period":"week",
         "totals":{"plays":7,"tracks":5,"artists":3,"playedMs":1234500},
         "recent":[{"id":"local:t_1","count":2,"last":1700000000000,"playedMs":360000,"track":\(track1)}],
         "top":[{"id":"local:t_2","count":4,"last":1700000001000,"playedMs":720000,"track":\(track2)}],
         "artists":[{"artist":"Artist","plays":5,"playedMs":900000}],
         "albums":[{"album":"Album","artist":"Artist","plays":5,"playedMs":900000}],
         "days":[{"date":"2026-12-17","plays":7,"playedMs":1234500}],
         "years":[{"year":"2026"}]}
        """
        let summary = try JSONDecoder().decode(ListeningSummary.self, from: Data(listeningBody.utf8))
        precondition(summary.enabled && !summary.shareOwner && summary.period == "week")
        precondition(summary.totals.plays == 7 && summary.totals.tracks == 5 && summary.totals.artists == 3)
        precondition(summary.totals.playedMs == 1234500)
        precondition(summary.top.first?.title == "Song Two" && summary.top.first?.count == 4)
        precondition(summary.recent.first?.track?.id == "local:t_1" && summary.artists.first?.artist == "Artist")
        precondition(summary.albums.first?.album == "Album" && summary.days.first?.date == "2026-12-17" && summary.years.first?.year == "2026")
        let emptySummary = try JSONDecoder().decode(ListeningSummary.self, from: Data("{}".utf8))
        precondition(!emptySummary.enabled && emptySummary.totals.plays == 0 && emptySummary.top.isEmpty)

        let seed = Track(id: "local:t_1", title: "Song One", duration: 180, artist: "Artist", artistId: "local:r_1", albumId: "local:a_1", album: "Album")
        let prompted = LuaMixBuilder.prompt("Parecido a esta canción", seed: seed)
        precondition(prompted == "Música parecida a «Song One» de Artist")
        let combined = LuaMixBuilder.prompt("Para una fiesta\ncon amigos", seed: seed)
        precondition(combined == "Para una fiesta con amigos. Toma como referencia «Song One» de Artist")
        precondition(LuaMixBuilder.prompt("", seed: nil).isEmpty)
        let long = String(repeating: "a", count: 300)
        precondition(LuaMixBuilder.prompt(long, seed: nil).count == LuaMixBuilder.maxPrompt)
        precondition(LuaMixBuilder.title("").isEmpty == false && LuaMixBuilder.title("Una petición muy larga para probar el título recortado").count <= 48)

        let a = [Track(id: "local:t_1", title: "One"), Track(id: "local:t_2", title: "Two"), Track(id: "local:t_1", title: "One")]
        let b = [Track(id: "local:t_2", title: "Two"), Track(id: "local:t_3", title: "Three")]
        let mixed = LuaMixBuilder.interleave([a, b], perQuery: 2, limit: 10)
        precondition(mixed.map(\.id) == ["local:t_1", "local:t_2", "local:t_3"])
        let limited = LuaMixBuilder.interleave([a, b], perQuery: 2, limit: 2)
        precondition(limited.map(\.id) == ["local:t_1", "local:t_2"])

        let servers = try JSONDecoder().decode([DirectoryServer].self, from: Data(#"[{"serverId":"a","name":"Casa","origin":"https://a.test","relayRequired":true},{"serverId":"b","name":"Otra","origin":"https://b.test","relayRequired":false}]"#.utf8))
        precondition(servers.count == 2 && servers[0].relayRequired == true)
        precondition(MusicDirectory.preferredServer(from: servers)?.serverId == "b")
        precondition(MusicDirectory.officialIssuer == "https://api.duomusic.net")

        let mix = LuaMix(id: "m1", prompt: prompted, title: LuaMixBuilder.title(prompted), queries: ["Song One"], tracks: a)
        let round = try JSONDecoder().decode(LuaMix.self, from: JSONEncoder().encode(mix))
        precondition(round == mix)

        print("OK · capacidades Rust 1.14, DJ Lua, descubrimiento, historial y mezclas locales")
    }
}
