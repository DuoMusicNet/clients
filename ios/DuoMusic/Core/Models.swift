import Foundation

extension KeyedDecodingContainer {
    /// Decodifica tolerando campos ausentes, nulos o de tipo inesperado (el servidor puede omitirlos).
    func v<T: Decodable>(_ key: Key, _ def: T) -> T {
        (try? decodeIfPresent(T.self, forKey: key)) ?? def
    }
}

/// Ids del catálogo con proveedor (`amazon:B0…`, contrato v1): opacos, se guardan y reenvían enteros. Los guardados por
/// versiones anteriores (sin proveedor, o numéricos de Deezer) se completan con `amazon:` al leerlos.
enum CatalogId {
    static let provider = "amazon"
    static func full(_ s: String) -> String { s.isEmpty || s.contains(":") ? s : provider + ":" + s }
    /// Forma que acepta el servidor: `proveedor:` + 1–120 de `A-Za-z0-9_-`.
    static func isValid(_ s: String) -> Bool { s.range(of: #"^[a-z][a-z0-9-]{0,31}:[A-Za-z0-9_-]{1,120}$"#, options: .regularExpression) != nil }
}

struct Track: Codable, Identifiable, Hashable {
    var id: String
    var title: String
    var duration: Double
    var artist: String
    var artistId: String
    var albumId: String
    var album: String
    var coverUrl: String
    var coverUrlHi: String   // carátula ~2000 px de Apple Music (opcional)
    // Carátula animada (loop editorial de Apple Music, solo ciertos álbumes): HLS 1:1 y 3:4 + frames fijos
    var coverMotionUrl: String
    var coverMotionTallUrl: String
    var coverMotionPoster: String
    var coverMotionTallPoster: String

    var explicit = false
    var recordingId: String?
    var releaseId: String?
    var isrc: String?
    var artistMbid: String?
    var genre: String?
    var year: Int?
    enum CodingKeys: String, CodingKey { case id, explicit, title, duration, artist, artistId, albumId, album, coverUrl, coverUrlHi, coverMotionUrl, coverMotionTallUrl, coverMotionPoster, coverMotionTallPoster, recordingId, releaseId, isrc, artistMbid, genre, year }

    init(id: String = "", title: String = "", duration: Double = 0, artist: String = "", artistId: String = "",
         albumId: String = "", album: String = "", coverUrl: String = "", coverUrlHi: String = "") {
        self.id = id; self.title = title; self.duration = duration; self.artist = artist; self.artistId = artistId
        self.albumId = albumId; self.album = album; self.coverUrl = coverUrl; self.coverUrlHi = coverUrlHi
        coverMotionUrl = ""; coverMotionTallUrl = ""; coverMotionPoster = ""; coverMotionTallPoster = ""
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        explicit = c.v(.explicit, false)
        recordingId = try? c.decodeIfPresent(String.self, forKey: .recordingId)
        releaseId = try? c.decodeIfPresent(String.self, forKey: .releaseId)
        isrc = try? c.decodeIfPresent(String.self, forKey: .isrc)
        artistMbid = try? c.decodeIfPresent(String.self, forKey: .artistMbid)
        genre = try? c.decodeIfPresent(String.self, forKey: .genre)
        year = try? c.decodeIfPresent(Int.self, forKey: .year)
        id = CatalogId.full(c.v(.id, "")); title = c.v(.title, ""); duration = c.v(.duration, 0); artist = c.v(.artist, "")
        artistId = CatalogId.full(c.v(.artistId, "")); albumId = CatalogId.full(c.v(.albumId, "")); album = c.v(.album, "")
        coverUrl = c.v(.coverUrl, ""); coverUrlHi = c.v(.coverUrlHi, "")
        coverMotionUrl = c.v(.coverMotionUrl, ""); coverMotionTallUrl = c.v(.coverMotionTallUrl, "")
        coverMotionPoster = c.v(.coverMotionPoster, ""); coverMotionTallPoster = c.v(.coverMotionTallPoster, "")
    }

    var motion: Motion? {
        let m = Motion(square: coverMotionUrl, tall: coverMotionTallUrl, squarePoster: coverMotionPoster, tallPoster: coverMotionTallPoster)
        return m.isEmpty ? nil : m
    }
    mutating func inherit(_ m: Motion?) {
        guard let m else { return }
        if coverMotionUrl.isEmpty { coverMotionUrl = m.square }
        if coverMotionTallUrl.isEmpty { coverMotionTallUrl = m.tall }
        if coverMotionPoster.isEmpty { coverMotionPoster = m.squarePoster }
        if coverMotionTallPoster.isEmpty { coverMotionTallPoster = m.tallPoster }
    }
}

/// Carátula animada de un álbum (HLS cuadrado 1:1 y alto 3:4, con su frame fijo).
struct Motion: Equatable, Codable {
    var square: String, tall: String, squarePoster: String, tallPoster: String
    var isEmpty: Bool { square.isEmpty && tall.isEmpty }
}

struct Album: Codable, Identifiable, Hashable {
    var id: String
    var title: String
    var artist: String
    var artistId: String
    var coverUrl: String
    var coverUrlHi: String
    var year: Int
    /// Tipo de lanzamiento en la ficha de artista: `album`, `ep`, `compilation` o `single` (vacío en el resto de listas).
    var type = ""

    enum CodingKeys: String, CodingKey { case id, title, artist, artistId, coverUrl, coverUrlHi, year, type }

    init(id: String, title: String, artist: String, artistId: String, coverUrl: String, coverUrlHi: String, year: Int) {
        self.id = id; self.title = title; self.artist = artist; self.artistId = artistId
        self.coverUrl = coverUrl; self.coverUrlHi = coverUrlHi; self.year = year
    }

    /// Año y tipo, como en la discografía de Apple Music: «2024», «2023 · EP», «Recopilatorio».
    var releaseLine: String {
        let kind = ["ep": "EP", "compilation": "Recopilatorio", "single": "Sencillo"][type.lowercased()]
        return [year > 0 ? String(year) : nil, kind].compactMap { $0 }.joined(separator: " · ")
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = CatalogId.full(c.v(.id, "")); title = c.v(.title, ""); artist = c.v(.artist, ""); artistId = CatalogId.full(c.v(.artistId, ""))
        coverUrl = c.v(.coverUrl, ""); coverUrlHi = c.v(.coverUrlHi, ""); year = c.v(.year, 0); type = c.v(.type, "")
    }
}

struct ArtistInfo: Codable, Identifiable, Hashable {
    var id: String
    var name: String
    var imageUrl: String
    var bannerUrl: String

    enum CodingKeys: String, CodingKey { case id, name, imageUrl, bannerUrl }

    init(id: String = "", name: String = "", imageUrl: String = "", bannerUrl: String = "") {
        self.id = id; self.name = name; self.imageUrl = imageUrl; self.bannerUrl = bannerUrl
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = CatalogId.full(c.v(.id, "")); name = c.v(.name, ""); imageUrl = c.v(.imageUrl, ""); bannerUrl = c.v(.bannerUrl, "")
    }
}

struct PlaylistInfo: Codable, Identifiable, Hashable {
    var id: String
    var title: String
    var trackCount: Int
    var coverUrl: String
    /// Solo en las guardadas (`/library.savedPlaylists`): `false` si la fuente no está disponible ahora (se conserva la referencia).
    var available = true
    var addedAt: Double = 0

    enum CodingKeys: String, CodingKey { case id, title, trackCount, coverUrl, available, addedAt }

    init(id: String, title: String, trackCount: Int, coverUrl: String, addedAt: Double = Date().timeIntervalSince1970 * 1000) {
        self.id = id; self.title = title; self.trackCount = trackCount; self.coverUrl = coverUrl; self.addedAt = addedAt
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = CatalogId.full(c.v(.id, "")); title = c.v(.title, ""); trackCount = c.v(.trackCount, 0); coverUrl = c.v(.coverUrl, "")
        available = c.v(.available, true); addedAt = c.v(.addedAt, 0)
    }
}

struct Shelf<T: Codable & Hashable>: Codable, Hashable {
    var title: String
    var items: [T]

    enum CodingKeys: String, CodingKey { case title, items }

    init(title: String = "", items: [T] = []) { self.title = title; self.items = items }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        title = c.v(.title, ""); items = c.v(.items, [])
    }
}

struct SearchResp: Codable {
    var tracks: [Track]; var albums: [Album]; var artists: [ArtistInfo]; var playlists: [PlaylistInfo]
    enum CodingKeys: String, CodingKey { case tracks, albums, artists, playlists }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        tracks = c.v(.tracks, []); albums = c.v(.albums, []); artists = c.v(.artists, []); playlists = c.v(.playlists, [])
    }
    var isEmpty: Bool { tracks.isEmpty && albums.isEmpty && artists.isEmpty && playlists.isEmpty }

    /// La búsqueda nativa de Amazon entrega las canciones sin `albumId` y a menudo sin `artistId` (sin ellos no hay «Ir al
    /// álbum / al artista» ni historial). Se completan con la misma respuesta: la carátula identifica el álbum (es la del
    /// lanzamiento) y el nombre del artista principal, su id (de los artistas, álbumes u otras canciones de la respuesta).
    mutating func fillIds() {
        func coverKey(_ u: String) -> String { URL(string: u)?.lastPathComponent.split(separator: ".").first.map(String.init) ?? u }
        func main(_ artist: String) -> String {
            var n = artist.lowercased()
            for sep in [",", " & ", " feat", " ft.", " x ", " y "] { if let r = n.range(of: sep) { n = String(n[..<r.lowerBound]) } }
            return n.trimmingCharacters(in: .whitespaces)
        }
        var albumByCover: [String: Album] = [:]
        for a in albums where !a.coverUrl.isEmpty { albumByCover[coverKey(a.coverUrl)] = albumByCover[coverKey(a.coverUrl)] ?? a }
        // Id por nombre: el más citado por canciones y álbumes gana
        var votes: [String: [String: Int]] = [:]
        for t in tracks where !t.artistId.isEmpty { votes[main(t.artist), default: [:]][t.artistId, default: 0] += 2 }
        for a in albums where !a.artistId.isEmpty { votes[main(a.artist), default: [:]][a.artistId, default: 0] += 2 }
        for a in artists where !a.id.isEmpty { votes[a.name.lowercased(), default: [:]][a.id, default: 0] += 1 }
        let idByName = votes.compactMapValues { $0.max { $0.value < $1.value }?.key }
        for i in tracks.indices {
            if tracks[i].albumId.isEmpty, let a = albumByCover[coverKey(tracks[i].coverUrl)], main(a.artist) == main(tracks[i].artist) {
                tracks[i].albumId = a.id
                if tracks[i].album.isEmpty { tracks[i].album = a.title }
                if tracks[i].artistId.isEmpty { tracks[i].artistId = a.artistId }
            }
            if tracks[i].artistId.isEmpty, let id = idByName[main(tracks[i].artist)] { tracks[i].artistId = id }
        }
        for i in albums.indices where albums[i].artistId.isEmpty {
            if let id = idByName[main(albums[i].artist)] { albums[i].artistId = id }
        }
    }
}

struct Featured: Codable {
    var albums: Shelf<Album>; var artists: Shelf<ArtistInfo>; var followed: Shelf<Album>?
    /// Estante «Diario Amazon» (playlists editoriales del día); solo llega cuando la recolección diaria tiene datos.
    var pools: Shelf<PlaylistInfo>?
    /// Playlists editoriales de la portada del servidor (`/catalog/featured`).
    var playlists: Shelf<PlaylistInfo>?
    enum CodingKeys: String, CodingKey { case albums, artists, followed, pools, playlists }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        albums = c.v(.albums, Shelf()); artists = c.v(.artists, Shelf()); followed = try? c.decodeIfPresent(Shelf<Album>.self, forKey: .followed)
        pools = try? c.decodeIfPresent(Shelf<PlaylistInfo>.self, forKey: .pools)
        playlists = try? c.decodeIfPresent(Shelf<PlaylistInfo>.self, forKey: .playlists)
    }
}

/// `/pools/daily`: todas las estanterías de playlists editoriales del día. Sin datos aún: `shelves` vacío y `note`.
struct DailyPools: Codable {
    var generatedAt: Date?; var shelves: [Shelf<PlaylistInfo>]; var note: String
    enum CodingKeys: String, CodingKey { case generatedAt, shelves, note }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        shelves = c.v(.shelves, [Shelf<PlaylistInfo>]()).filter { !$0.items.isEmpty }; note = c.v(.note, "")
        // Epoch en ms (o s) o fecha ISO
        if let n = try? c.decodeIfPresent(Double.self, forKey: .generatedAt) {
            generatedAt = Date(timeIntervalSince1970: n > 1e12 ? n / 1000 : n)
        } else if let s = try? c.decodeIfPresent(String.self, forKey: .generatedAt) {
            generatedAt = ISO8601DateFormatter().date(from: s)
        }
    }
    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encodeIfPresent(generatedAt.map { $0.timeIntervalSince1970 * 1000 }, forKey: .generatedAt)
        try c.encode(shelves, forKey: .shelves); try c.encode(note, forKey: .note)
    }
}

// MARK: - Servidor Rust 1.14: DJ Lua, descubrimiento e historial

/// `GET /dj`: ajustes del DJ Lua del nodo. `profile` identifica la configuración del modelo y se envía al pedir sugerencias.
struct DJSettings: Equatable {
    var enabled = false
    var model = ""
    var profile = ""
    var provider = ""
    var local = false
}
extension DJSettings: Decodable {
    enum CodingKeys: String, CodingKey { case enabled, model, profile, provider, local }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = c.v(.enabled, false); model = c.v(.model, ""); profile = c.v(.profile, "")
        provider = c.v(.provider, ""); local = c.v(.local, false)
    }
}

/// `POST /dj` con `{profile, prompt}`: hasta 5 búsquedas que el cliente resuelve en su catálogo autorizado.
struct DJReply: Decodable {
    var queries: [String]
    enum CodingKeys: String, CodingKey { case queries }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        queries = c.v(.queries, [String]())
    }
}

struct MusicFacet: Decodable, Hashable {
    var name: String; var count: Int
    enum CodingKeys: String, CodingKey { case name, count }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = c.v(.name, ""); count = c.v(.count, 0)
    }
}

struct DiscoveryTrend: Decodable {
    var track: Track; var listeners: Int
    enum CodingKeys: String, CodingKey { case track, listeners }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        track = c.v(.track, Track()); listeners = c.v(.listeners, 0)
    }
}

/// `GET /library/discovery`: mezclas diaria/semanal, radar de artistas, novedades y tendencias calculadas en el nodo.
struct LibraryDiscovery: Decodable {
    var daily: [Track]; var weekly: [Track]; var recent: [Track]; var radar: [Track]
    var personalized: Bool
    var trends: [DiscoveryTrend]
    var genres: [MusicFacet]; var moods: [MusicFacet]; var decades: [MusicFacet]
    enum CodingKeys: String, CodingKey { case daily, weekly, recent, radar, personalized, trends, genres, moods, decades }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        daily = c.v(.daily, []); weekly = c.v(.weekly, []); recent = c.v(.recent, []); radar = c.v(.radar, [])
        personalized = c.v(.personalized, false); trends = c.v(.trends, [])
        genres = c.v(.genres, []); moods = c.v(.moods, []); decades = c.v(.decades, [])
    }
}

/// Fila de `top`/`recent` de `GET /library/listening`: la pista puede faltar si ya no está en las fuentes accesibles.
struct ListeningRank: Decodable, Identifiable, Hashable {
    var id: String
    var count: Int
    var last: Double
    var playedMs: Double
    var track: Track?
    enum CodingKeys: String, CodingKey { case id, count, last, playedMs, track }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = c.v(.id, ""); count = c.v(.count, 0); last = c.v(.last, 0); playedMs = c.v(.playedMs, 0)
        track = try? c.decodeIfPresent(Track.self, forKey: .track)
    }
    var title: String { track?.title ?? id }
    var artist: String { track?.artist ?? "" }
}

/// `GET /library/listening?period=week|month|year|all|YYYY` (el servidor registra las escuchas al reproducir).
struct ListeningSummary: Decodable {
    struct Totals: Decodable {
        var plays: Int; var tracks: Int; var artists: Int; var playedMs: Double
        enum CodingKeys: String, CodingKey { case plays, tracks, artists, playedMs }
        init() { plays = 0; tracks = 0; artists = 0; playedMs = 0 }
        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            plays = c.v(.plays, 0); tracks = c.v(.tracks, 0); artists = c.v(.artists, 0); playedMs = c.v(.playedMs, 0)
        }
    }
    struct Artist: Decodable, Identifiable {
        var artist: String; var plays: Int; var playedMs: Double
        var id: String { artist }
        enum CodingKeys: String, CodingKey { case artist, plays, playedMs }
        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            artist = c.v(.artist, ""); plays = c.v(.plays, 0); playedMs = c.v(.playedMs, 0)
        }
    }
    struct Album: Decodable, Identifiable {
        var album: String; var artist: String; var plays: Int; var playedMs: Double
        var id: String { album + "\u{0}" + artist }
        enum CodingKeys: String, CodingKey { case album, artist, plays, playedMs }
        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            album = c.v(.album, ""); artist = c.v(.artist, ""); plays = c.v(.plays, 0); playedMs = c.v(.playedMs, 0)
        }
    }
    struct Day: Decodable, Identifiable {
        var date: String; var plays: Int; var playedMs: Double
        var id: String { date }
        enum CodingKeys: String, CodingKey { case date, plays, playedMs }
        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            date = c.v(.date, ""); plays = c.v(.plays, 0); playedMs = c.v(.playedMs, 0)
        }
    }
    struct Year: Decodable { var year: String }

    var enabled: Bool; var shareOwner: Bool; var period: String
    var totals: Totals
    var recent: [ListeningRank]; var top: [ListeningRank]
    var artists: [Artist]; var albums: [Album]; var days: [Day]; var years: [Year]

    enum CodingKeys: String, CodingKey { case enabled, shareOwner, period, totals, recent, top, artists, albums, days, years }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = c.v(.enabled, false); shareOwner = c.v(.shareOwner, false); period = c.v(.period, "all")
        totals = c.v(.totals, Totals())
        recent = c.v(.recent, []); top = c.v(.top, [])
        artists = c.v(.artists, []); albums = c.v(.albums, []); days = c.v(.days, []); years = c.v(.years, [])
    }
}
extension ListeningSummary {
    init() {
        enabled = false; shareOwner = false; period = "all"; totals = .init()
        recent = []; top = []; artists = []; albums = []; days = []; years = []
    }
}

struct AlbumResp: Codable {
    var id: String; var title: String; var artist: String; var artistId: String
    var coverUrl: String; var coverUrlHi: String; var year: Int; var tracks: [Track]
    var coverMotionUrl: String; var coverMotionTallUrl: String; var coverMotionPoster: String; var coverMotionTallPoster: String
    enum CodingKeys: String, CodingKey { case id, title, artist, artistId, coverUrl, coverUrlHi, year, tracks, coverMotionUrl, coverMotionTallUrl, coverMotionPoster, coverMotionTallPoster }
    var motion: Motion? {
        let m = Motion(square: coverMotionUrl, tall: coverMotionTallUrl, squarePoster: coverMotionPoster, tallPoster: coverMotionTallPoster)
        return m.isEmpty ? nil : m
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = CatalogId.full(c.v(.id, "")); title = c.v(.title, ""); artist = c.v(.artist, ""); artistId = CatalogId.full(c.v(.artistId, ""))
        coverUrl = c.v(.coverUrl, ""); coverUrlHi = c.v(.coverUrlHi, ""); year = c.v(.year, 0); tracks = c.v(.tracks, [])
        coverMotionUrl = c.v(.coverMotionUrl, ""); coverMotionTallUrl = c.v(.coverMotionTallUrl, "")
        coverMotionPoster = c.v(.coverMotionPoster, ""); coverMotionTallPoster = c.v(.coverMotionTallPoster, "")
    }
}

struct TrackMotionResp: Decodable {
    var square: String, tall: String, squarePoster: String, tallPoster: String
    enum CodingKeys: String, CodingKey { case coverMotionUrl, coverMotionTallUrl, coverMotionPoster, coverMotionTallPoster }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        square = c.v(.coverMotionUrl, ""); tall = c.v(.coverMotionTallUrl, "")
        squarePoster = c.v(.coverMotionPoster, ""); tallPoster = c.v(.coverMotionTallPoster, "")
    }
}

struct ArtistResp: Codable {
    /// `albums` son los lanzamientos de varias pistas (álbum, EP, recopilatorio); los sencillos llegan aparte en `singles`.
    /// `playlists`: su «This Is» (copia de Spotify mapeada a Amazon) cuando `playlistsStatus` es `ready`.
    var artist: ArtistInfo; var albums: [Album]; var singles: [Album]; var tracks: [Track]
    var playlists: [PlaylistInfo]; var playlistsStatus: String
    enum CodingKeys: String, CodingKey { case artist, albums, singles, tracks, playlists, playlistsStatus }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        artist = c.v(.artist, ArtistInfo()); albums = c.v(.albums, []); singles = c.v(.singles, []); tracks = c.v(.tracks, [])
        playlists = c.v(.playlists, []); playlistsStatus = c.v(.playlistsStatus, "")
    }
}

/// `GET /catalog/artists/{id}/playlists`: estado actual (`ready` | `preparing` | `empty` | `unavailable`), sin caché.
struct ArtistPlaylistsResp: Decodable {
    var status: String; var playlists: [PlaylistInfo]; var retryAfter: Double?
    enum CodingKeys: String, CodingKey { case status, playlists, retryAfter }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        status = c.v(.status, ""); playlists = c.v(.playlists, []); retryAfter = c.v(.retryAfter, nil as Double?)
    }
}

/// «Ver todas las canciones» de un artista (`/artist/:id/tracks`): populares y colaboraciones, sin duración ni álbum.
struct ArtistTracksResp: Codable {
    var tracks: [Track]
    enum CodingKeys: String, CodingKey { case tracks }
    init(from decoder: Decoder) throws { tracks = (try? decoder.container(keyedBy: CodingKeys.self))?.v(.tracks, []) ?? [] }
}

struct PlaylistResp: Codable {
    var id: String; var title: String; var coverUrl: String; var tracks: [Track]
    enum CodingKeys: String, CodingKey { case id, title, coverUrl, tracks }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = CatalogId.full(c.v(.id, "")); title = c.v(.title, ""); coverUrl = c.v(.coverUrl, ""); tracks = c.v(.tracks, [])
    }
}

/// Artista seguido (`/library.following`; las escrituras van a `/following/{id}`).
struct FollowedEntry: Codable, Identifiable, Hashable {
    var id: String; var name: String; var imageUrl: String; var addedAt: Double
    enum CodingKeys: String, CodingKey { case id, name, imageUrl, addedAt }
    init(id: String, name: String, imageUrl: String, addedAt: Double = Date().timeIntervalSince1970 * 1000) {
        self.id = id; self.name = name; self.imageUrl = imageUrl; self.addedAt = addedAt
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = CatalogId.full(c.v(.id, "")); name = c.v(.name, ""); imageUrl = c.v(.imageUrl, ""); addedAt = c.v(.addedAt, 0)
    }
}

/// Cuenta de la sesión (`/auth/login` y `/auth/me`). `id` es estable: separa el espejo local de cada cuenta.
struct CoreUser: Codable, Equatable { var id: String; var username: String; var role: String }
struct CoreSession: Codable { var token: String?; var queueScope: String? }
struct AuthReply: Codable {
    var user: CoreUser
    var session: CoreSession
    var serverId: String?
    var access: MusicAccess?
    var playbackMode: String?
    var playbackResume: Bool?
}

struct PlaybackResumeReply: Decodable {
    let playbackMode: String
    let snapshot: Snapshot?
    struct Snapshot: Decodable {
        let queue: [Track]
        let index: Int
        let position: Double
        let shuffle: Bool
        let `repeat`: String

        var valid: Bool {
            queue.indices.contains(index) && queue.count <= 1000 && position.isFinite &&
            (0...86400).contains(position) && queue.allSatisfy {
                CatalogId.isValid($0.id)
                && $0.duration.isFinite && (0...86400).contains($0.duration)
            }
        }
    }
}

/// Playlist propia. Desde la 2.0.22 es el espejo de una del servidor (id `u…`, sin proveedor): el índice trae `count`/`cover`/`updatedAt`
/// sin pistas, y `tracks` se rellena al abrir el detalle (`loaded` = tracks corresponde a ese `updatedAt`).
/// Las de ids `p…` son las antiguas, solo locales, hasta el import.
struct LocalPlaylist: Codable, Identifiable, Hashable {
    var id: String
    var name: String
    var tracks: [Track]
    var count: Int?
    var cover: String?
    var updatedAt: Double?
    var loaded: Double?

    var trackCount: Int { loaded == nil ? (count ?? tracks.count) : tracks.count }
    var coverUrl: String { tracks.first?.coverUrl ?? cover ?? "" }
}

// MARK: - Biblioteca del servidor (/library, multiusuario)

/// Favorito o pista de playlist tal como la guarda el servidor.
struct SavedTrack: Codable {
    var track: Track; var addedAt: Double
    enum CodingKeys: String, CodingKey { case track, addedAt }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self); track = c.v(.track, Track()); addedAt = c.v(.addedAt, 0)
    }
}

/// Fila del índice (`GET /library`): sin pistas; `coverUrl` = portada de la 1.ª pista.
struct LibraryPlaylistRow: Codable {
    var id: String; var name: String; var updatedAt: Double; var trackCount: Int; var coverUrl: String
    enum CodingKeys: String, CodingKey { case id, name, updatedAt, trackCount, coverUrl }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = c.v(.id, ""); name = c.v(.name, ""); updatedAt = c.v(.updatedAt, 0); trackCount = c.v(.trackCount, 0); coverUrl = c.v(.coverUrl, "")
    }
}

/// `savedPlaylists`/`savedAlbums`: referencias al catálogo guardadas en la cuenta. `catalogRev` cambia cuando el catálogo
/// actualiza una lista guardada aunque `rev` (lo del usuario) siga igual.
struct LibraryDoc: Codable {
    var rev: Int; var favorites: [SavedTrack]; var playlists: [LibraryPlaylistRow]; var following: [FollowedEntry]
    var savedPlaylists: [PlaylistInfo]; var savedAlbums: [Album]; var catalogRev: String?
    enum CodingKeys: String, CodingKey { case rev, favorites, playlists, following, savedPlaylists, savedAlbums, catalogRev }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        rev = c.v(.rev, 0); favorites = c.v(.favorites, []); playlists = c.v(.playlists, []); following = c.v(.following, [])
        savedPlaylists = c.v(.savedPlaylists, []); savedAlbums = c.v(.savedAlbums, []); catalogRev = c.v(.catalogRev, nil as String?)
    }
}

/// Detalle (`GET /library/playlists/:id`, y respuesta de `POST /library/playlists`).
struct LibraryPlaylist: Codable {
    var id: String; var name: String; var updatedAt: Double; var tracks: [SavedTrack]
    enum CodingKeys: String, CodingKey { case id, name, updatedAt, tracks }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = c.v(.id, ""); name = c.v(.name, ""); updatedAt = c.v(.updatedAt, 0); tracks = c.v(.tracks, [])
    }
}
struct LibraryDetail: Codable { var rev: Int; var playlist: LibraryPlaylist }

/// Respuesta de las escrituras: siempre `rev`; según la ruta, `added` o el resumen del import.
struct LibraryWrite: Codable {
    var rev: Int; var added: Int; var favoritesAdded: Int; var playlistsCreated: Int; var alreadyImported: Bool
    enum CodingKeys: String, CodingKey { case rev, added, favoritesAdded, playlistsCreated, alreadyImported }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        rev = c.v(.rev, 0); added = c.v(.added, 0); favoritesAdded = c.v(.favoritesAdded, 0)
        playlistsCreated = c.v(.playlistsCreated, 0); alreadyImported = c.v(.alreadyImported, false)
    }
}

/// Fragmento de una línea con tiempo por palabra o sílaba (Apple Music). `begin`/`end` en segundos absolutos de la canción;
/// sin tiempo, es texto de enlace (normalmente el espacio entre palabras: hay que conservarlo tal cual, porque unos fragmentos
/// son sílabas de la misma palabra y otros, palabras distintas).
struct LyricWord: Hashable {
    var text: String
    var begin: Double?
    var end: Double?
}

struct LyricLine: Hashable {
    var time: Double?; var text: String; var end: Double? = nil
    /// Con tiempo por palabra: los fragmentos de la voz principal y los del coro (`ttm:role="x-bg"`). Vacíos si solo hay línea.
    var words: [LyricWord] = []
    var backing: [LyricWord] = []
}

/// Letra + fuente (`amazon`/`apple`) + si los tiempos son fiables para sincronizar.
struct Lyrics {
    var lines: [LyricLine]; var source: String; var synced: Bool
    /// Hay tiempos por palabra (`X-Lyrics-Timing: word`): barrido progresivo de cada palabra.
    var wordTimed: Bool { synced && lines.contains { !$0.words.isEmpty } }
}

/// Datos de la variante servida (cabeceras X-Amazon-Codec / X-Amazon-Bitrate de /audio).
struct StreamInfo: Equatable {
    var codec: String; var bitrate: Int; var atmos: Bool; var decrypted = true
    /// Dolby Atmos: nivel entregado, nivel pedido y niveles que ofrece la pista (alto → bajo), si el servidor los indica.
    var level: String? = nil
    var requested: String? = nil
    var available: [String] = []
    /// El nivel entregado es el mejor que tiene la pista.
    var isBestAtmos: Bool { level != nil && level == available.first }
    /// Se pidió un nivel que la pista no tiene y el servidor dio otro.
    var isAtmosFallback: Bool { level != nil && requested != nil && requested != level }
}

extension StreamInfo {
    /// De las cabeceras de `/audio` (HEAD o la petición del índice HLS). `nil` si no traen el códec.
    init?(headers h: HTTPURLResponse) {
        let codec = ((h.value(forHTTPHeaderField: "X-Audio-Codec") ?? h.value(forHTTPHeaderField: "X-Amazon-Codec")) ?? "").lowercased()
        guard !codec.isEmpty else { return nil }
        let kbps = Int((h.value(forHTTPHeaderField: "X-Audio-Bitrate") ?? h.value(forHTTPHeaderField: "X-Amazon-Bitrate")) ?? "") ?? 0
        // «0» = el servidor no tenía la clave y sirve los bytes cifrados (suena solo el tramo inicial en claro)
        let decrypted = h.value(forHTTPHeaderField: "X-Content-Decrypted") != "0"
        // X-Amazon-Spatial: SPATIAL_ATMOS_HIGH | MEDIUM | LOW (solo si se entregó audio espacial)
        let level = (h.value(forHTTPHeaderField: "X-Audio-Spatial") ?? h.value(forHTTPHeaderField: "X-Amazon-Spatial")).flatMap { $0.split(separator: "_").last }.map { $0.lowercased() }
        let requested = h.value(forHTTPHeaderField: "X-Amazon-Atmos-Requested").map { $0.lowercased() }.flatMap { $0.isEmpty ? nil : $0 }
        let available = (h.value(forHTTPHeaderField: "X-Amazon-Atmos-Available") ?? "").lowercased()
            .split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        self.init(codec: codec, bitrate: kbps, atmos: codec == "ec-3", decrypted: decrypted, level: level, requested: requested, available: available)
    }
}
