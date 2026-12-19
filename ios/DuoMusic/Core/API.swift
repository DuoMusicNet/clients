import Foundation
import Network
import Security

enum APIError: Error, LocalizedError {
    case unauthenticated
    case http(Int, String)
    case invalid
    /// 410 `API_VERSION_RETIRED`: el servidor ya no habla esta versión de la API; hay que actualizar la app.
    case retired
    var errorDescription: String? {
        switch self {
        case .unauthenticated: return "La sesión ha caducado"
        case .retired: return "Esta versión de la app ya no es compatible con el servidor. Actualízala desde la página de descargas."
        case .http(let code, let body):
            // El servidor responde {"error":…,"message":"…"}: se muestra el mensaje, no el JSON
            if let d = body.data(using: .utf8), let o = try? JSONSerialization.jsonObject(with: d) as? [String: Any], let m = o["message"] as? String { return m }
            // Sin JSON (p. ej. la página de error de un proxy): no se enseña el cuerpo
            return code >= 500 ? "El servidor no responde ahora (error \(code))" : "Error \(code)"
        case .invalid: return "Respuesta no válida"
        }
    }
    /// Código `error` del cuerpo (`ORDER_MISMATCH`, `LIMIT_REACHED`…).
    var code: String? {
        guard case .http(_, let body) = self, let d = body.data(using: .utf8),
              let o = try? JSONSerialization.jsonObject(with: d) as? [String: Any] else { return nil }
        return o["error"] as? String
    }
}

/// Estado de la sesión al arrancar: válida (con su cuenta), caducada, o sin red (se conserva la sesión guardada).
enum SessionState: Equatable { case valid(CoreUser), invalid, offline }

/// Id de este dispositivo para `/library/import` (no de la cuenta). En el Llavero para que sobreviva a borrar la app;
/// sin Llavero (builds sin entitlements), en UserDefaults.
enum DeviceId {
    private static let q: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "net.duomusic.app.community.device", kSecAttrAccount as String: "device-id"]
    static let value: String = {
        var out: AnyObject?
        if SecItemCopyMatching(q.merging([kSecReturnData as String: true]) { $1 } as CFDictionary, &out) == errSecSuccess,
           let d = out as? Data, let s = String(data: d, encoding: .utf8), !s.isEmpty { return s }
        if let s = UserDefaults.standard.string(forKey: "deviceId") { return s }
        let id = "ios-" + UUID().uuidString.lowercased()
        UserDefaults.standard.set(id, forKey: "deviceId")
        SecItemAdd(q.merging([kSecValueData as String: Data(id.utf8), kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlock]) { $1 } as CFDictionary, nil)
        return id
    }()
}

/// Token de sesión (Bearer) en el Llavero; sin Llavero (builds sin entitlements), en un archivo con protección de datos.
/// Hasta la 2.3.0 se guardaba la cookie `duomusic_session`, cuyo valor es el mismo token: se migra sin pedir login.
enum SessionKeychain {
    private static let service = "net.duomusic.app.community.session"      // identificador interno (no es un dominio): se conserva
    private static let base: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service]

    static func saveToken(_ token: String) {
        let data = Data(token.utf8)
        let q = base.merging([kSecAttrAccount as String: "token"]) { $1 }
        let attrs: [String: Any] = [kSecValueData as String: data, kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlock]
        var status = SecItemUpdate(q as CFDictionary, attrs as CFDictionary)
        if status == errSecItemNotFound { status = SecItemAdd(q.merging(attrs) { $1 } as CFDictionary, nil) }
        #if DEBUG
        print("[sesión] llavero guardar:", status)
        #endif
        if status != errSecSuccess { try? data.write(to: fileURL("token.bin"), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication]) }
    }

    static func loadToken() -> String? {
        if let d = read("token") ?? (try? Data(contentsOf: fileURL("token.bin"))), let t = String(data: d, encoding: .utf8), !t.isEmpty { return t }
        // 2.2.x–2.3.0: lista de cookies en JSON; el valor de `duomusic_session` es el token
        struct Stored: Decodable { var name: String; var value: String; var expires: Date? }
        guard let d = read("cookies") ?? (try? Data(contentsOf: fileURL("session.bin"))),
              let c = (try? JSONDecoder().decode([Stored].self, from: d))?.first(where: { $0.name == "duomusic_session" && ($0.expires ?? .distantFuture) > Date() }),
              c.value.count == 43 else { return nil }
        saveToken(c.value)
        SecItemDelete(base.merging([kSecAttrAccount as String: "cookies"]) { $1 } as CFDictionary)
        try? FileManager.default.removeItem(at: fileURL("session.bin"))
        return c.value
    }

    private static func read(_ account: String) -> Data? {
        var out: AnyObject?
        let q = base.merging([kSecAttrAccount as String: account, kSecReturnData as String: true, kSecMatchLimit as String: kSecMatchLimitOne]) { $1 }
        return SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess ? out as? Data : nil
    }

    private static func fileURL(_ name: String) -> URL {
        let d = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        var u = d.appendingPathComponent(name)
        var rv = URLResourceValues(); rv.isExcludedFromBackup = true; try? u.setResourceValues(rv)
        return u
    }

    static func clear() {
        for f in ["token.bin", "session.bin"] { try? FileManager.default.removeItem(at: fileURL(f)) }
        SecItemDelete(base as CFDictionary)
    }
}

/// Cliente de DuoMusic Core (contrato HTTP v1). Catálogo, cuenta, biblioteca y Connect en `duomusic.net` (responde el core, sin redirecciones; las sesiones valen en todos sus dominios); el audio en el dominio
/// multimedia `legacy.duomusic.net`, que solo publica `/audio` y `/playback`. Las cookies no pasan de un dominio a otro, así que
/// la sesión es un token Bearer (30 días fijos, sin renovación) que va en todas las peticiones: las de `session`, las de la caché
/// de audio y las de AVPlayer (`playerOptions`).
final class API: @unchecked Sendable {
    static let shared = API()

    static let defaultOrigin = MusicProfile.hostedOrigin
    private var _profile = MusicProfile.load()
    var profile: MusicProfile { lock.withLock { _profile } }
    static var apiOrigin: String { shared.profile.origin }
    static var mediaOrigin: String { shared.profile.media }
    static func normalizeOrigin(_ raw: String) -> String? { MusicProfile.normalize(raw) }

    func sources() async throws -> MusicSources { try await get("/sources") }
    /// Retire pending catalog responses while keeping the player and user session.
    func invalidateSources() {
        lock.withLock {
            generation += 1
            inflight.removeAll()
            cache.removeAll()
            staleMem.removeAll()
            albumPreviews.removeAll()
            artistPreviews.removeAll()
            playlistPreviews.removeAll()
            resolvedIds.removeAll()
            warmed.removeAll()
        }
    }

    func protectedSession(for url: URL) throws -> URLSession {
        try lock.withLock {
            guard token != nil, _profile.accepts(url) else { throw APIError.invalid }
            return _session
        }
    }

    var base: String { Self.apiOrigin + "/api/v1" }
    /// Sesión HTTP con el token en `Authorization` (se rehace al entrar o salir). Sin cookies.
    var session: URLSession { lock.withLock { _session } }
    private var _session: URLSession
    private var token: String?
    /// Sesión sin credenciales para APIs públicas de terceros (Deezer): el token no sale de DuoMusic.
    private let plain: URLSession

    private let lock = NSLock()
    // Cachés en memoria con tope (se descartan las entradas más antiguas): en sesiones largas no crecen sin límite
    private var cache = Bounded<String, (Date, Any)>(limit: 150)
    private var lyricsCache = Bounded<String, Lyrics>(limit: 100)
    private var noLyricsAt = Bounded<String, Date>(limit: 300)
    private var staleMem = Bounded<String, Any>(limit: 150)
    private var albumPreviews = Bounded<String, Album>(limit: 1500)
    private var artistPreviews = Bounded<String, ArtistInfo>(limit: 1000)
    private var playlistPreviews = Bounded<String, PlaylistInfo>(limit: 500)
    private var resolvedIds = Bounded<String, (album: String, artist: String)>(limit: 500)
    /// Peticiones de catálogo en curso: dos pantallas que piden lo mismo a la vez comparten una sola.
    private var inflight: [String: Task<Any, Error>] = [:]
    /// Sube al cerrar sesión: lo que llegue de una petición de la sesión anterior no se guarda.
    private var generation = 0
    private static let diskLimit: Int64 = 60 << 20
    private let diskDir: URL = {
        let d = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("api", isDirectory: true)
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        return d
    }()

    init() {
        let p = URLSessionConfiguration.ephemeral
        p.httpShouldSetCookies = false; p.httpCookieStorage = nil; p.timeoutIntervalForRequest = 12
        plain = URLSession(configuration: p)
        // La cookie de la API anterior a la v1 (JSON firmado) no vale: se descarta para ir directo al login
        let d = UserDefaults.standard
        if d.integer(forKey: "apiVersion") < 1 { SessionKeychain.clear(); d.set(1, forKey: "apiVersion") }
        // Cambio de dominio (2.4): la caché del catálogo guardaba URLs del servidor anterior; las cookies ya no se usan
        if d.integer(forKey: "apiOriginVersion") < 2 {
            try? FileManager.default.removeItem(at: diskDir); try? FileManager.default.createDirectory(at: diskDir, withIntermediateDirectories: true)
            HTTPCookieStorage.shared.removeCookies(since: .distantPast)
            d.set(2, forKey: "apiOriginVersion")
        }
        // 2.5: la caché propia de audio desapareció (AVPlayer directo / HLS): su carpeta, fuera
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
        if d.integer(forKey: "audioCacheRemoved") < 1 {
            try? FileManager.default.removeItem(at: caches.appendingPathComponent("audiohead", isDirectory: true))
            d.set(1, forKey: "audioCacheRemoved")
        }
        let stored = SessionKeychain.loadToken()
        // Credentials from previous builds are only valid at their original stored origin.
        if let stored, stored.hasPrefix("{") {
            let item = try? JSONDecoder().decode(MusicCredential.self, from: Data(stored.utf8))
            token = item?.origin == _profile.origin && item?.serverId == _profile.serverId ? item?.token : nil
        } else {
            let old = d.string(forKey: "serverOrigin") ?? Self.defaultOrigin
            token = Self.normalizeOrigin(old) == _profile.origin && d.data(forKey: "musicProfile") == nil ? stored : nil
        }
        _session = Self.makeSession(token)
        let dir = diskDir
        Task.detached(priority: .background) { Self.pruneDisk(dir) }
    }

    /// Caché del catálogo en disco: como mucho `diskLimit`, se van las más antiguas.
    private static func pruneDisk(_ dir: URL) {
        let keys: [URLResourceKey] = [.fileSizeKey, .contentModificationDateKey]
        var files = ((try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: keys)) ?? []).map { u -> (URL, Int64, Date) in
            let v = try? u.resourceValues(forKeys: Set(keys)); return (u, Int64(v?.fileSize ?? 0), v?.contentModificationDate ?? .distantPast)
        }.sorted { $0.2 < $1.2 }
        var total = files.reduce(0) { $0 + $1.1 }
        while total > diskLimit, let f = files.first { try? FileManager.default.removeItem(at: f.0); total -= f.1; files.removeFirst() }
    }

    /// Tamaño de la caché del catálogo en disco (Ajustes → Almacenamiento).
    func diskCacheMB() -> Int {
        let files = (try? FileManager.default.contentsOfDirectory(at: diskDir, includingPropertiesForKeys: [.fileSizeKey])) ?? []
        return Int(files.reduce(Int64(0)) { $0 + Int64((try? $1.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0) } >> 20)
    }
    /// Borra la copia del catálogo en disco y en memoria (no la sesión ni la biblioteca): se vuelve a pedir al abrir cada página.
    func clearCatalogCache() {
        lock.withLock { cache.removeAll(); staleMem.removeAll(); lyricsCache.removeAll(); noLyricsAt.removeAll() }
        try? FileManager.default.removeItem(at: diskDir); try? FileManager.default.createDirectory(at: diskDir, withIntermediateDirectories: true)
    }

    private static func makeSession(_ token: String?) -> URLSession {
        let cfg = URLSessionConfiguration.ephemeral
        cfg.urlCache = nil
        cfg.httpCookieStorage = nil; cfg.httpShouldSetCookies = false
        cfg.timeoutIntervalForRequest = 30
        if let token { cfg.httpAdditionalHeaders = ["Authorization": "Bearer " + token] }
        return URLSession(configuration: cfg, delegate: NoServerRedirect(), delegateQueue: nil)
    }

    private struct MusicCredential: Codable {
        let token: String
        let origin: String
        let serverId: String
    }

    private func setToken(_ t: String?, target: MusicProfile? = nil) {
        let old = lock.withLock { () -> URLSession in
            if let target { _profile = target }
            let o = _session; token = t; _session = Self.makeSession(t); return o
        }
        old.invalidateAndCancel()
        if let t {
            let item = MusicCredential(token: t, origin: profile.origin, serverId: profile.serverId)
            if let data = try? JSONEncoder().encode(item) { SessionKeychain.saveToken(String(decoding: data, as: UTF8.self)) }
        } else { SessionKeychain.clear() }
    }

    /// Opciones de `AVURLAsset` para el audio del dominio multimedia (segmentos HLS y progresiva directa): el token en
    /// `Authorization` (clave admitida por AVFoundation aunque no esté en la documentación pública).
    var playerOptions: [String: Any] {
        guard let t = lock.withLock({ token }) else { return [:] }
        return ["AVURLAssetHTTPHeaderFieldsKey": ["Authorization": "Bearer " + t]]
    }

    // MARK: - Base

    private func enc(_ s: String) -> String {
        var allowed = CharacterSet.alphanumerics; allowed.insert(charactersIn: "-._~")
        return s.addingPercentEncoding(withAllowedCharacters: allowed) ?? s
    }

    /// ¿Hay sesión guardada? (permite entrar sin esperar a la red)
    var hasSession: Bool { lock.withLock { token != nil } }

    /// WebSocket del core, autenticado igual que la API. Nunca usa el origen multimedia.
    func connectRequest() -> URLRequest? {
        guard profile.access.connect != false, let t = lock.withLock({ token }), var c = URLComponents(string: base + "/connect") else { return nil }
        c.scheme = c.scheme == "https" ? "wss" : "ws"
        guard let url = c.url else { return nil }
        var request = URLRequest(url: url)
        request.setValue("Bearer " + t, forHTTPHeaderField: "Authorization")
        return request
    }

    /// Segmento de ruta con un id completo (`amazon:B0…` → `amazon%3AB0…`).
    func seg(_ id: String) -> String { enc(id) }

    func request(_ path: String) async throws -> (Data, HTTPURLResponse) {
        guard let url = URL(string: base + path) else { throw APIError.invalid }
        var r = URLRequest(url: url); r.cachePolicy = .reloadIgnoringLocalCacheData
        let (data, resp) = try await protectedSession(for: url).data(for: r)
        guard let http = resp as? HTTPURLResponse else { throw APIError.invalid }
        try Self.check(http)
        return (data, http)
    }

    /// 401 → sesión caducada; 410 → API retirada (actualizar la app). El resto lo decide quien llama.
    private static func check(_ http: HTTPURLResponse) throws {
        if http.statusCode == 401 { throw APIError.unauthenticated }
        if http.statusCode == 410 { throw APIError.retired }
    }

    func get<T: Decodable>(_ path: String) async throws -> T {
        let (data, http) = try await request(path)
        guard (200..<300).contains(http.statusCode) else {
            throw APIError.http(http.statusCode, String(decoding: data.prefix(400), as: UTF8.self))
        }
        return try JSONDecoder().decode(T.self, from: data)
    }

    func uploadListens(account: String, events: [[String: Any]]) async throws {
        struct Reply: Decodable { let accepted: Int }
        let _: Reply = try await send("POST", "/history/listens", ["accountId": account, "events": events])
    }
    func personalDaily() async throws -> PersonalDaily {
        guard profile.personalization else { throw APIError.invalid }
        return try await get("/recommendations/daily")
    }

    // MARK: - Personalización (privacidad)

    /// `GET /personalization`: si la cuenta usa el perfil y si el proveedor de IA está disponible ahora.
    func personalization() async throws -> PersonalizationState { try await get("/personalization") }

    /// `PUT /personalization`: desactivar borra el perfil y las selecciones generadas; reactivar solo afecta a lo nuevo.
    func setPersonalization(enabled: Bool) async throws {
        let owner = Settings.shared.profileKey
        try await sendVoid("PUT", "/personalization", ["accountId": Settings.shared.userId, "enabled": enabled])
        if owner == Settings.shared.profileKey { Settings.shared.historyEnabled = enabled }
    }

    /// Borra el historial sin modificar la preferencia de personalización.
    func deleteHistory() async throws {
        try await sendVoid("DELETE", "/history/listens", ["accountId": Settings.shared.userId])
    }

    // MARK: - DJ Lua nuevo (servidor Rust)

    /// `GET /dj`: perfil del DJ Lua del nodo (`enabled`, `profile`, modelo y proveedor). No expone credenciales.
    func djSettings() async throws -> DJSettings {
        do { return try await get("/dj") } catch { throw Self.djError(error) }
    }

    /// `POST /dj` con `{profile, prompt}` (máx. 200 caracteres): hasta 5 búsquedas que resolver en el catálogo autorizado.
    func djSuggestions(profile: String, prompt: String) async throws -> [String] {
        do {
            let reply: DJReply = try await send("POST", "/dj", ["profile": profile, "prompt": prompt])
            return reply.queries
        } catch { throw Self.djError(error) }
    }

    /// Traduce los códigos del DJ a mensajes que se puedan enseñar al usuario.
    private static func djError(_ error: Error) -> Error {
        guard case APIError.http(let code, let body) = error,
              let data = body.data(using: .utf8),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let kind = object["error"] as? String else { return error }
        let message: String
        switch kind {
        case "DJ_DISABLED": message = "DJ Lua no está activado en este servidor."
        case "DJ_CHANGED": message = "El administrador ha cambiado el modelo de DJ Lua. Inténtalo de nuevo."
        case "DJ_BUSY": message = "Lua está ocupado ahora mismo. Espera un momento."
        case "DJ_UNAVAILABLE": message = "El proveedor de IA de este servidor no está disponible."
        case "DJ_INVALID_RESPONSE": message = "Lua devolvió una respuesta no válida. Inténtalo de nuevo."
        case "SOURCE_NOT_FOUND": message = "No tienes acceso a ninguna fuente de música en este servidor."
        default: return error
        }
        let payload = try? JSONSerialization.data(withJSONObject: ["error": kind, "message": message])
        return APIError.http(code, payload.flatMap { String(data: $0, encoding: .utf8) } ?? body)
    }

    // MARK: - Historial de escucha del nodo

    /// `GET /library/listening?period=week|month|year|all|YYYY`: totales, top y recientes registrados por el servidor.
    func listening(period: String = "all") async throws -> ListeningSummary {
        try await get("/library/listening?period=" + enc(period))
    }
    /// `PUT /library/listening`: activar/desactivar el registro y si se comparte el resumen con el propietario.
    func setListening(enabled: Bool, shareOwner: Bool) async throws {
        try await sendVoid("PUT", "/library/listening", ["enabled": enabled, "shareOwner": enabled && shareOwner])
    }
    /// `DELETE /library/listening`: borrar el historial sin cambiar la preferencia.
    func clearListening() async throws {
        try await sendVoid("DELETE", "/library/listening", nil)
    }

    // MARK: - Radios y DJ Lua (servicio alojado anterior)

    func startRadio(seed: Track, requestId: String) async throws -> AICollection {
        let first: AICollection = try await send("POST", "/radios", ["accountId": Settings.shared.userId, "requestId": requestId, "seed": Self.snapshot(seed)])
        return try await awaitCollection(id: first.id, batch: 0, kind: .radio)
    }
    func nextRadio(id: String, batch: Int, exclude: [String]) async throws -> AICollection {
        let _: AICollection = try await send("POST", "/radios/\(seg(id))/next", ["accountId": Settings.shared.userId, "batch": batch, "exclude": Array(exclude.suffix(500))])
        return try await awaitCollection(id: id, batch: batch, kind: .radio)
    }

    /// `POST /dj`: petición en texto libre (1–500 caracteres). `requestId` estable para reintentar sin duplicar.
    /// Devuelve la colección creada (200 ya lista / 202 preparándose); el llamador puede mostrarla y sondear después.
    func createDJ(message: String, seed: Track?, exclude: [String], requestId: String) async throws -> AICollection {
        var body: [String: Any] = ["accountId": Settings.shared.userId, "requestId": requestId, "message": message]
        if let seed { body["seed"] = Self.snapshot(seed) }
        if !exclude.isEmpty { body["exclude"] = Array(exclude.suffix(200)) }
        let (data, http) = try await sendData("POST", "/dj", body)
        try Self.check(http)
        guard (200..<300).contains(http.statusCode) else { throw APIError.http(http.statusCode, String(decoding: data.prefix(400), as: UTF8.self)) }
        guard let created = try? JSONDecoder().decode(AICollection.self, from: data), !created.id.isEmpty else { throw APIError.invalid }
        if created.status == "limited" { throw APIError.http(429, "Has alcanzado el límite de Lua por hoy. Inténtalo mañana.") }
        if created.status == "failed" { throw APIError.http(503, created.error ?? "Lua no pudo preparar la selección. Inténtalo más tarde.") }
        return created
    }
    /// `GET /dj/{id}`: espera a tener al menos la tanda indicada.
    func dj(id: String, batch: Int) async throws -> AICollection {
        try await awaitCollection(id: id, batch: batch, kind: .dj)
    }
    /// Pide la tanda siguiente. Si el servidor ya la estaba preparando (`409 RADIO_BATCH_CONFLICT`), espera esa misma.
    func nextDJ(id: String, batch: Int, exclude: [String]) async throws -> AICollection {
        do {
            let _: AICollection = try await send("POST", "/dj/\(seg(id))/next", ["accountId": Settings.shared.userId, "batch": batch, "exclude": Array(exclude.suffix(500))])
        } catch APIError.http(409, _) {
            // ya había una ampliación en curso: se consulta la colección
        }
        return try await awaitCollection(id: id, batch: batch, kind: .dj)
    }
    /// Una sola consulta del estado, sin esperar (panel de Lua).
    func djSnapshot(id: String) async -> AICollection? { try? await get("/dj/" + seg(id)) }

    enum CollectionKind { case radio, dj }

    /// Sondeo acotado hasta que la colección trae una tanda utilizable.
    /// Mismo ritmo que la web (400 ms los primeros 5 s, 750 ms hasta 20 s, luego 1,5 s): la primera tanda corta
    /// (≈8 pistas) llega cuanto antes y la ampliación se pide luego al reproductor.
    private func awaitCollection(id: String, batch: Int, kind: CollectionKind) async throws -> AICollection {
        let account = Settings.shared.userId
        let path = kind == .radio ? "/radios/" : "/dj/"
        let started = Date()
        while Date().timeIntervalSince(started) < 240 {
            try Task.checkCancellation()
            guard Settings.shared.userId == account else { throw CancellationError() }
            let result: AICollection = try await get(path + seg(id))
            // Con pistas ya se puede reproducir: no se espera a que `status` pase a `ready`
            // (el servidor sigue ampliando la colección en segundo plano).
            if result.batch >= batch, !result.tracks.isEmpty { return result }
            if result.status == "ready", result.batch >= batch, (result.nextStatus ?? "").isEmpty { return result }
            if result.status == "limited" || result.nextStatus == "limited" {
                throw APIError.http(429, kind == .radio ? "Has alcanzado el límite de generación de hoy. Inténtalo mañana."
                                                       : "Has alcanzado el límite de Lua por hoy. Inténtalo mañana.")
            }
            if result.status == "failed" || result.nextStatus == "failed" {
                throw APIError.http(503, result.error ?? result.nextError ?? (kind == .radio ? "No se pudo preparar la radio. Inténtalo más tarde."
                                                                                         : "Lua no pudo preparar la selección. Inténtalo más tarde."))
            }
            let elapsed = Date().timeIntervalSince(started)
            let delay: Double = elapsed < 5 ? 0.4 : (elapsed < 20 ? 0.75 : 1.5)
            try await Task.sleep(for: .milliseconds(Int(delay * 1000)))
        }
        throw APIError.http(503, "Sigue preparándose. Vuelve a intentarlo en unos momentos.")
    }

    func autoplay(seeds: [Track], exclude: [String]) async throws -> [Track] {
        struct Response: Decodable { let tracks: [Track] }
        guard let url = URL(string: base + "/catalog/autoplay") else { throw APIError.invalid }
        var request = URLRequest(url: url); request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: [
            "seeds": seeds.map { ["id": $0.id, "title": $0.title, "artist": $0.artist] }, "exclude": exclude,
        ])
        let (data, response) = try await protectedSession(for: url).data(for: request)
        guard let http = response as? HTTPURLResponse else { throw APIError.invalid }
        try Self.check(http)
        guard (200..<300).contains(http.statusCode) else { throw APIError.http(http.statusCode, "Autoplay unavailable") }
        return try JSONDecoder().decode(Response.self, from: data).tracks
    }

    private func diskURL(_ path: String) -> URL {
        let name = Data(path.utf8).base64EncodedString().replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "+", with: "-")
        return diskDir.appendingPathComponent(String(name.prefix(150)) + ".json")
    }

    /// Respuesta con caché en memoria (ttl) y copia en disco para la próxima apertura.
    /// `query` va en la petición pero no en la clave de caché.
    private func cached<T: Decodable>(_ path: String, query: String = "", ttl: TimeInterval = 300, force: Bool = false) async throws -> T {
        let hit = lock.withLock { cache[path] }
        if !force, let (t, v) = hit, Date().timeIntervalSince(t) < ttl, let typed = v as? T { return typed }
        // Si ya hay una petición igual en curso (p. ej. la precarga del arranque y la pantalla), se espera a esa
        let task: Task<Any, Error> = lock.withLock {
            if let t = inflight[path] {
                #if DEBUG
                print("[api] se une a la petición en curso:", path)
                #endif
                return t
            }
            let gen = generation
            let t = Task<Any, Error> { [self] in
                defer { lock.withLock { if generation == gen { _ = inflight.removeValue(forKey: path) } } }
                let (data, http) = try await request(path + query)
                guard (200..<300).contains(http.statusCode) else {
                    throw APIError.http(http.statusCode, String(decoding: data.prefix(400), as: UTF8.self))
                }
                let v = try JSONDecoder().decode(T.self, from: data)
                let live = lock.withLock { () -> Bool in
                    guard generation == gen else { return false }
                    cache[path] = (Date(), v); staleMem[path] = v
                    return true
                }
                guard live else { throw CancellationError() }      // la sesión cambió mientras llegaba
                try? data.write(to: diskURL(path), options: .atomic)
                remember(v)
                return v
            }
            inflight[path] = t
            return t
        }
        guard let v = try await task.value as? T else { throw APIError.invalid }
        return v
    }

    /// Último valor conocido (memoria o disco), aunque esté caducado: se muestra al instante y luego se refresca.
    private func stale<T: Decodable>(_ path: String) -> T? {
        if let v = lock.withLock({ staleMem[path] }) as? T { return v }
        #if DEBUG
        let t0 = CFAbsoluteTimeGetCurrent()
        defer {
            let ms = (CFAbsoluteTimeGetCurrent() - t0) * 1000
            if ms > 1 { DebugHarness.fileLog("[copia] \(path) leída y decodificada en \(String(format: "%.1f", ms)) ms (hilo principal: \(Thread.isMainThread))") }
        }
        #endif
        guard let d = try? Data(contentsOf: diskURL(path)), let v = try? JSONDecoder().decode(T.self, from: d) else { return nil }
        lock.withLock { staleMem[path] = v }
        remember(v)
        return v
    }

    /// Guarda resúmenes de álbumes/artistas/playlists vistos, para pintar la cabecera de su página sin esperar.
    private func remember(_ v: Any) {
        lock.withLock {
            switch v {
            case let f as Featured:
                f.albums.items.forEach { albumPreviews[$0.id] = $0 }; f.followed?.items.forEach { albumPreviews[$0.id] = $0 }
                f.artists.items.forEach { if !$0.id.isEmpty { artistPreviews[$0.id] = $0 } }
                f.pools?.items.forEach { playlistPreviews[$0.id] = $0 }
                f.playlists?.items.forEach { playlistPreviews[$0.id] = $0 }
            case let d as DailyPools: d.shelves.forEach { $0.items.forEach { playlistPreviews[$0.id] = $0 } }      // diarias y Descubrimiento
            case let r as SearchResp:
                r.albums.forEach { albumPreviews[$0.id] = $0 }; r.playlists.forEach { playlistPreviews[$0.id] = $0 }
                r.artists.forEach { if !$0.id.isEmpty { artistPreviews[$0.id] = $0 } }
            case let a as ArtistResp: (a.albums + a.singles).forEach { albumPreviews[$0.id] = $0 }; artistPreviews[a.artist.id] = a.artist
                a.playlists.forEach { playlistPreviews[$0.id] = $0 }
            default: break
            }
        }
    }
    func albumPreview(_ id: String) -> Album? { lock.withLock { albumPreviews[id] } }
    /// Ficha de artista ya cargada (memoria o disco), sin pedirla.
    func artistCached(_ id: String) -> ArtistResp? {
        if let (_, v) = lock.withLock({ cache["/catalog/artists/" + seg(id)] }), let a = v as? ArtistResp { return a }
        return artistStale(id)
    }
    func artistPreview(_ id: String) -> ArtistInfo? { lock.withLock { artistPreviews[id] } }
    func playlistPreview(_ id: String) -> PlaylistInfo? { lock.withLock { playlistPreviews[id] } }

    /// Lee en segundo plano las copias de las pantallas principales: leerlas al abrirlas costaba hasta 5 ms en el hilo
    /// principal (Descubrimiento, 63 KB, medido al entrar en Buscar).
    func prewarmStale() {
        Task.detached(priority: .utility) { [self] in _ = featuredStale(); _ = dailyPoolsStale(); _ = discoveryStale() }
    }
    func featuredStale() -> Featured? { stale("/catalog/featured") }
    func dailyPoolsStale() -> DailyPools? { stale("/catalog/daily") }
    func discoveryStale() -> DailyPools? { stale("/catalog/discovery") }
    func albumStale(_ id: String) -> AlbumResp? { stale("/catalog/albums/" + seg(id)) }
    func artistStale(_ id: String) -> ArtistResp? { stale("/catalog/artists/" + seg(id)) }
    func playlistStale(_ id: String) -> PlaylistResp? { stale("/catalog/playlists/" + seg(id)) }

    func invalidate(_ path: String) { lock.withLock { cache[path] = nil } }

    // MARK: - Cuenta

    /// `POST /auth/login` con transporte Bearer. Errores: 401 credenciales, 429 demasiados intentos (`message` del servidor).
    func login(username: String, password: String, origin: String = API.apiOrigin) async throws -> CoreUser {
        guard !hasSession else { throw APIError.invalid }
        var target = try await MusicDirectory.discover(origin)
        try target.requireDirect()
        target.issuer = nil
        var r = URLRequest(url: URL(string: target.origin + "/api/v1/auth/login")!)
        r.httpMethod = "POST"
        r.setValue("application/json", forHTTPHeaderField: "Content-Type")
        r.httpBody = try JSONSerialization.data(withJSONObject: ["username": username, "password": password, "transport": "bearer"])
        let (data, resp) = try await session.data(for: r)
        guard let http = resp as? HTTPURLResponse else { throw APIError.invalid }
        if http.statusCode == 410 { throw APIError.retired }
        guard http.statusCode == 200 else { throw APIError.http(http.statusCode, String(decoding: data.prefix(400), as: UTF8.self)) }
        let reply = try JSONDecoder().decode(AuthReply.self, from: data)
        return try enter(target, reply)
    }

    func open(_ item: DirectoryServer) async throws -> CoreUser {
        guard !hasSession else { throw APIError.invalid }
        let (target, reply) = try await MusicDirectory.open(item)
        return try enter(target, reply)
    }

    /// Discover and authorize first. A failed destination leaves the current session untouched.
    @MainActor
    func switchServer(_ item: DirectoryServer, beforeCommit: () -> Void) async throws -> CoreUser {
        let previous = profile
        let live = session
        guard let issuer = previous.issuer, DirectorySession.load()?.issuer == issuer,
              let oldToken = lock.withLock({ token }) else {
            throw DirectoryError.identity
        }
        let (target, reply) = try await MusicDirectory.open(item)
        try Task.checkCancellation()
        guard live === session, let token = reply.session.token, !token.isEmpty, !reply.user.id.isEmpty,
              target.issuer == issuer, reply.serverId == target.serverId else { throw DirectoryError.identity }
        var selected = target
        selected.access = reply.access ?? MusicAccess()
        selected.playbackMode = reply.playbackMode
        selected.playbackResume = reply.playbackResume
        beforeCommit()
        forgetSession()
        selected.save()
        setToken(token, target: selected)
        Task { await MusicDirectory.retire(previous, credential: oldToken) }
        return reply.user
    }

    private func enter(_ target: MusicProfile, _ reply: AuthReply) throws -> CoreUser {
        try Task.checkCancellation()
        guard !hasSession, let t = reply.session.token, !t.isEmpty, !reply.user.id.isEmpty,
              (reply.serverId ?? "") == target.serverId else { throw APIError.invalid }
        var selected = target
        selected.access = reply.access ?? MusicAccess()
        selected.playbackMode = reply.playbackMode
        selected.playbackResume = reply.playbackResume
        clearCatalogCache()
        selected.save()
        setToken(t, target: selected)
        return reply.user
    }

    /// `POST /auth/logout`: revoca la sesión en el servidor. Si no hay red lanza el error y no toca nada (se ofrece reintentar);
    /// solo tras confirmarse (o si ya no era válida) se borran el token y los datos de la cuenta.
    func logout() async throws {
        var r = URLRequest(url: URL(string: base + "/auth/logout")!)
        r.httpMethod = "POST"
        let (_, resp) = try await session.data(for: r)
        guard let code = (resp as? HTTPURLResponse)?.statusCode, (200..<300).contains(code) || code == 401 else { throw APIError.invalid }
        forgetSession()
    }

    /// Borra la credencial local y todo lo cacheado de la cuenta (portada personalizada, letras, vistas previas).
    func forgetSession() {
        setToken(nil)
        lock.withLock {
            generation += 1; inflight.removeAll()
            cache.removeAll(); lyricsCache.removeAll(); noLyricsAt.removeAll(); staleMem.removeAll(); albumPreviews.removeAll(); artistPreviews.removeAll(); playlistPreviews.removeAll(); resolvedIds.removeAll(); warmed.removeAll()
        }
        try? FileManager.default.removeItem(at: diskDir); try? FileManager.default.createDirectory(at: diskDir, withIntermediateDirectories: true)
        SongCache.shared.clear()
        ImageStore.shared.clearMemory()
    }

    /// `GET /auth/me`: confirma la cuenta real de la sesión (el nombre guardado no prueba nada).
    func updatePlaybackMode(_ mode: String) {
        guard mode == "single" || mode == "multiple" else { return }
        let changed = lock.withLock {
            guard _profile.playbackResume == true, _profile.playbackMode != mode else { return false }
            _profile.playbackMode = mode
            return true
        }
        if changed { profile.save() }
    }

    func checkSession() async -> SessionState {
        do {
            let live = session
            let (data, http) = try await request("/auth/me")
            guard http.statusCode == 200, let r = try? JSONDecoder().decode(AuthReply.self, from: data) else { return .offline }
            guard live === session else { return .offline }
            guard (r.serverId ?? "") == profile.serverId, !r.user.id.isEmpty,
                  Settings.shared.userId.isEmpty || r.user.id == Settings.shared.userId else { return .invalid }
            if r.playbackResume != profile.playbackResume || r.playbackMode != profile.playbackMode {
                lock.withLock {
                    _profile.playbackMode = r.playbackMode
                    _profile.playbackResume = r.playbackResume
                }
                profile.save()
            }
            if let access = r.access, access != profile.access {
                lock.withLock { _profile.access = access }
                clearCatalogCache()
                profile.save()
            }
            return .valid(r.user)
        } catch APIError.unauthenticated { return .invalid }
        catch APIError.retired { return .offline }     // 410: la app debe actualizarse; la sesión sigue siendo válida
        catch is URLError { return hasSession ? .offline : .invalid }
        catch { return .offline }      // 5xx, respuesta ilegible…: no es una sesión caducada, no se expulsa al login
    }

    // MARK: - Catálogo

    /// Portada; incluye las novedades de los artistas seguidos (personalizada: la caché se borra al cambiar de cuenta).
    /// La fuente/módulo la decide el servidor (`defaultSource`); el cliente nunca envía `source=`.
    func featured(force: Bool = false) async throws -> Featured { try await cached("/catalog/featured", ttl: 120, force: force) }
    /// Listas diarias editoriales de Amazon.
    func dailyPools(force: Bool = false) async throws -> DailyPools { try await cached("/catalog/daily", ttl: 600, force: force) }
    /// Descubrimiento: playlists editoriales (las de la web en /descubrimiento). Misma forma que las listas diarias.
    func discovery(force: Bool = false) async throws -> DailyPools { try await cached("/catalog/discovery", ttl: 1800, force: force) }
    /// Descubrimiento del nodo (`GET /library/discovery`): mezclas diaria y semanal, radar, novedades y tendencias.
    func libraryDiscovery(force: Bool = false) async throws -> LibraryDiscovery { try await cached("/library/discovery", ttl: 600, force: force) }
    func libraryDiscoveryStale() -> LibraryDiscovery? { stale("/library/discovery") }
    func search(_ q: String) async throws -> SearchResp {
        #if DEBUG
        if let d = DebugHarness.arg("-DebugSearchDelay").flatMap(Int.init) { try? await Task.sleep(for: .milliseconds(d)) }
        #endif
        var r: SearchResp = try await get("/catalog/search?q=" + enc(q)); r.fillIds(); remember(r); return r }
    func album(_ id: String, force: Bool = false) async throws -> AlbumResp { try await cached("/catalog/albums/" + seg(id), force: force) }
    func artist(_ id: String, force: Bool = false) async throws -> ArtistResp { try await cached("/catalog/artists/" + seg(id), force: force) }
    /// Con el título conocido (`?title=`): las playlists del diario no pasan por la búsqueda y el servidor no lo recuerda.
    func playlist(_ id: String, force: Bool = false) async throws -> PlaylistResp {
        let title = playlistPreview(id)?.title ?? ""
        return try await cached("/catalog/playlists/" + seg(id), query: title.isEmpty ? "" : "?title=" + enc(title), force: force)
    }
    /// Amazon tiene a muchos artistas en dos fichas con el mismo nombre, y los `artistId` de canciones y álbumes apuntan a
    /// menudo a la casi vacía (Karol G: una con 7 álbumes y otra con 0). Si la ficha pedida está casi vacía y se conoce otra
    /// con el mismo nombre (de la búsqueda o de otras fichas), se devuelve la más completa.
    func artistBest(_ id: String, force: Bool = false) async throws -> ArtistResp {
        let r = try await artist(id, force: force)
        func size(_ a: ArtistResp) -> Int { a.albums.count * 10 + a.singles.count * 2 + a.tracks.count }
        guard r.albums.isEmpty, r.tracks.count < 5 else { return r }
        let name = (r.artist.name.isEmpty ? artistPreview(id)?.name ?? "" : r.artist.name).lowercased()
        guard !name.isEmpty else { return r }
        func twins() -> [String] { lock.withLock { artistPreviews.values.filter { $0.id != id && $0.name.lowercased() == name }.map(\.id) } }
        var ids = twins()
        if ids.isEmpty { _ = try? await search(r.artist.name.isEmpty ? name : r.artist.name); ids = twins() }      // la búsqueda las da a conocer
        // Las gemelas, a la vez (antes de una en una)
        let others = await withTaskGroup(of: ArtistResp?.self) { g in
            for t in ids { g.addTask { try? await self.artist(t) } }
            return await g.reduce(into: [ArtistResp]()) { if let a = $1 { $0.append(a) } }
        }
        return others.reduce(r) { size($1) > size($0) ? $1 : $0 }
    }

    /// Álbum y artista de una pista que llega sin ellos (filas de playlists, colas antiguas): se buscan por
    /// «título artista» y se toma la misma pista (o una con igual título y artista principal); el artista sale
    /// también del álbum o de la ficha con su nombre. Se recuerda por pista.
    func resolveIds(_ t: Track) async -> (album: String, artist: String) {
        if let hit = lock.withLock({ resolvedIds[t.id] }) { return hit }
        var album = t.albumId, artist = t.artistId
        func norm(_ s: String) -> String { s.lowercased().folding(options: .diacriticInsensitive, locale: nil).trimmingCharacters(in: .whitespaces) }
        func main(_ s: String) -> String {
            var n = norm(s)
            for sep in [",", " & ", " feat", " ft.", " x ", " y "] { if let r = n.range(of: sep) { n = String(n[..<r.lowerBound]) } }
            return n.trimmingCharacters(in: .whitespaces)
        }
        if album.isEmpty || artist.isEmpty, let r = try? await search(t.title + " " + t.artist) {
            let same = r.tracks.first { $0.id == t.id }
                ?? r.tracks.first { norm($0.title) == norm(t.title) && main($0.artist) == main(t.artist) }
            if album.isEmpty { album = same?.albumId ?? "" }
            if artist.isEmpty { artist = same?.artistId ?? r.artists.first { main($0.name) == main(t.artist) }?.id ?? "" }
        }
        if artist.isEmpty, !album.isEmpty, let a = try? await self.album(album) { artist = a.resolvedArtistId }
        if artist.isEmpty, let r = try? await search(main(t.artist)) { artist = r.artists.first { main($0.name) == main(t.artist) }?.id ?? "" }
        let v = (album, artist)
        if !album.isEmpty || !artist.isEmpty { lock.withLock { resolvedIds[t.id] = v } }
        return v
    }

    /// Estado de las playlists del artista, sin caché: un `preparing` guardado no debe ocultar que ya terminó.
    func artistPlaylists(_ id: String) async throws -> ArtistPlaylistsResp { try await get("/catalog/artists/" + seg(id) + "/playlists") }

    /// Todas las canciones del artista (4–9 s la primera vez; el servidor la precalienta al pedir la ficha y la guarda 15 min).
    func artistTracks(_ id: String) async throws -> [Track] { (try await cached("/catalog/artists/" + seg(id) + "/tracks?limit=200", ttl: 900) as ArtistTracksResp).tracks }

    /// Loop animado de una pista (`/catalog/tracks/{id}/motion`): también en servidores propios desde 1.14.1; la pista o el
    /// álbum suelen traerlo ya inline (`Track.motion` / `AlbumResp.motion`). El servidor devuelve `200 {}` si no hay.
    func trackMotion(_ id: String) async -> Motion? {
        guard let r: TrackMotionResp = try? await get("/catalog/tracks/" + seg(id) + "/motion") else { return nil }
        let m = Motion(square: r.square, tall: r.tall, squarePoster: r.squarePoster, tallPoster: r.tallPoster)
        return m.isEmpty ? nil : m
    }

    /// Seguir (`PUT`, idempotente) o dejar de seguir (`DELETE`). La lista vive en `/library.following`.
    func follow(_ a: FollowedEntry) async throws -> LibraryWrite {
        var body: [String: Any] = ["name": a.name]
        if let image = Self.catalogArtworkPath(a.imageUrl) {
            body["imageUrl"] = image
        } else if API.shared.profile.hosted && a.imageUrl.hasPrefix("https://") {
            body["imageUrl"] = a.imageUrl
        }
        return try await send("PUT", "/following/" + seg(a.id), body)
    }
    /// El servidor Rust espera la ruta relativa `/api/v1/catalog/artwork/…` (no la URL absoluta), tanto si el
    /// artista llega con URL absoluta como si ya viene relativa.
    private static func catalogArtworkPath(_ raw: String) -> String? {
        if raw.hasPrefix("/api/v1/catalog/artwork/") { return raw }
        guard let c = URLComponents(string: raw), c.scheme == "https",
              c.percentEncodedPath.hasPrefix("/api/v1/catalog/artwork/") else { return nil }
        return c.percentEncodedPath
    }
    func unfollow(_ id: String) async throws -> LibraryWrite { try await send("DELETE", "/following/" + seg(id)) }

    // MARK: - Biblioteca (multiusuario: favoritos y playlists propias en el servidor)

    /// Escritura JSON (`Content-Type: application/json` si hay cuerpo). 401 → sesión caducada; otro no-2xx → `.http`.
    func resolveMusic(_ songs: [CommunitySong], modules: Bool) async throws -> [Track?] {
        let start = lock.withLock { generation }
        let current = profile
        guard current.issuer != nil, songs.count <= 1000 else { throw APIError.invalid }
        var result: [Track?] = []
        let batch = modules ? 16 : 80
        for offset in stride(from:0, to:songs.count, by:batch) {
            try Task.checkCancellation()
            guard lock.withLock({ generation == start }), profile == current else { throw CancellationError() }
            let items = songs[offset..<min(offset+batch, songs.count)]
            let payload = try CommunityResolveBatch(items, modules: modules).json()
            let reply: CommunityMatches = try await send("POST", "/catalog/resolve", payload)
            guard lock.withLock({ generation == start }), profile == current else { throw CancellationError() }
            result += try reply.ordered(count: items.count, access: current.access)
        }
        return result
    }
    private func send<T: Decodable>(_ method: String, _ path: String, _ body: Any? = nil) async throws -> T {
        guard let url = URL(string: base + path) else { throw APIError.invalid }
        var r = URLRequest(url: url)
        r.httpMethod = method
        if let body {
            r.setValue("application/json", forHTTPHeaderField: "Content-Type")
            r.httpBody = try JSONSerialization.data(withJSONObject: body)
        }
        let (data, resp) = try await protectedSession(for: url).data(for: r)
        guard let http = resp as? HTTPURLResponse else { throw APIError.invalid }
        try Self.check(http)
        guard (200..<300).contains(http.statusCode) else { throw APIError.http(http.statusCode, String(decoding: data.prefix(1 << 20), as: UTF8.self)) }
        return try JSONDecoder().decode(T.self, from: data)
    }

    /// Respuesta sin cuerpo que decodificar (204/`{}`): solo importa el código.
    private func sendVoid(_ method: String, _ path: String, _ body: Any?) async throws {
        guard let url = URL(string: base + path) else { throw APIError.invalid }
        var r = URLRequest(url: url)
        r.httpMethod = method
        if let body {
            r.setValue("application/json", forHTTPHeaderField: "Content-Type")
            r.httpBody = try JSONSerialization.data(withJSONObject: body)
        }
        let (data, resp) = try await protectedSession(for: url).data(for: r)
        guard let http = resp as? HTTPURLResponse else { throw APIError.invalid }
        try Self.check(http)
        guard (200..<300).contains(http.statusCode) else { throw APIError.http(http.statusCode, String(decoding: data.prefix(400), as: UTF8.self)) }
    }

    /// Respuesta cruda (código + cuerpo) para los POST que pueden contestar 200 o 202 con la colección ya creada.
    private func sendData(_ method: String, _ path: String, _ body: Any?) async throws -> (Data, HTTPURLResponse) {
        guard let url = URL(string: base + path) else { throw APIError.invalid }
        var r = URLRequest(url: url)
        r.httpMethod = method
        if let body {
            r.setValue("application/json", forHTTPHeaderField: "Content-Type")
            r.httpBody = try JSONSerialization.data(withJSONObject: body)
        }
        let (data, resp) = try await protectedSession(for: url).data(for: r)
        guard let http = resp as? HTTPURLResponse else { throw APIError.invalid }
        return (data, http)
    }

    /// Instantánea de pista que guarda el servidor (sin campos vacíos; ids con proveedor; carátulas solo https; textos
    /// hasta 300). Un `artistId`/`albumId` que el servidor no aceptaría se omite en vez de hacer fallar toda la escritura.
    static func snapshot(_ t: Track) -> [String: Any] {
        var o: [String: Any] = ["id": t.id, "title": String(t.title.prefix(300))]
        if !t.artist.isEmpty { o["artist"] = String(t.artist.prefix(300)) }
        if !t.album.isEmpty { o["album"] = String(t.album.prefix(300)) }
        if t.duration > 0, t.duration.isFinite { o["duration"] = t.duration }
        for (k, v) in [("artistId", t.artistId), ("albumId", t.albumId)] where CatalogId.isValid(v) { o[k] = v }
        for (k, v) in [("coverUrl", t.coverUrl), ("coverUrlHi", t.coverUrlHi)] where v.hasPrefix("https://") && v.count <= 2048 { o[k] = v }
        return o
    }
    /// ¿La admite el servidor? (id con proveedor y título): las que no, se dejan fuera del import en vez de rechazarlo entero.
    static func storable(_ t: Track) -> Bool { CatalogId.isValid(t.id) && !t.title.trimmingCharacters(in: .whitespaces).isEmpty }

    /// Índice de la biblioteca. Con `rev` y `catalogRev` iguales a los del servidor responde 304 → nil (sin cambios); van
    /// los dos: una actualización del catálogo cambia solo `catalogRev`.
    func library(rev: Int?, catalogRev: String? = nil) async throws -> LibraryDoc? {
        var q = rev.map { "?rev=\($0)" } ?? ""
        if rev != nil, let catalogRev, !catalogRev.isEmpty { q += "&catalogRev=" + enc(catalogRev) }
        guard let url = URL(string: base + "/library" + q) else { throw APIError.invalid }
        var r = URLRequest(url: url); r.cachePolicy = .reloadIgnoringLocalCacheData
        let (data, resp) = try await protectedSession(for: url).data(for: r)
        guard let http = resp as? HTTPURLResponse else { throw APIError.invalid }
        if http.statusCode == 304 { return nil }
        try Self.check(http)
        guard (200..<300).contains(http.statusCode) else { throw APIError.http(http.statusCode, String(decoding: data.prefix(400), as: UTF8.self)) }
        return try JSONDecoder().decode(LibraryDoc.self, from: data)
    }
    /// Referencias del catálogo en la cuenta (idempotentes; el core pone los metadatos). Responden `{rev}`.
    func savePlaylist(_ id: String) async throws -> LibraryWrite { try await send("PUT", "/library/saved-playlists/" + enc(id), [String: Any]()) }
    func unsavePlaylist(_ id: String) async throws -> LibraryWrite { try await send("DELETE", "/library/saved-playlists/" + enc(id)) }
    func saveAlbum(_ id: String) async throws -> LibraryWrite { try await send("PUT", "/library/saved-albums/" + enc(id), [String: Any]()) }
    func unsaveAlbum(_ id: String) async throws -> LibraryWrite { try await send("DELETE", "/library/saved-albums/" + enc(id)) }
    func like(_ t: Track) async throws -> LibraryWrite { try await send("PUT", "/library/favorites/" + enc(t.id), ["track": Self.snapshot(t)]) }
    func unlike(_ id: String) async throws -> LibraryWrite { try await send("DELETE", "/library/favorites/" + enc(id)) }
    func createPlaylist(_ name: String, tracks: [Track] = []) async throws -> LibraryDetail {
        try await send("POST", "/library/playlists", ["name": name, "tracks": tracks.map(Self.snapshot)])
    }
    func libraryPlaylist(_ id: String) async throws -> LibraryDetail { try await get("/library/playlists/" + enc(id)) }
    /// Nuevo orden (permutación completa de las pistas actuales). 409 `ORDER_MISMATCH`/`REVISION_CONFLICT` si cambió algo.
    func reorder(_ id: String, trackIds: [String], expectedRev: Int?) async throws -> LibraryWrite {
        var body: [String: Any] = ["trackIds": trackIds]
        if let expectedRev { body["expectedRev"] = expectedRev }
        return try await send("PUT", "/library/playlists/" + enc(id) + "/order", body)
    }
    func renamePlaylist(_ id: String, name: String) async throws -> LibraryWrite { try await send("PATCH", "/library/playlists/" + enc(id), ["name": name]) }
    func deletePlaylist(_ id: String) async throws -> LibraryWrite { try await send("DELETE", "/library/playlists/" + enc(id)) }
    func addTracks(_ tracks: [Track], to id: String) async throws -> LibraryWrite {
        try await send("POST", "/library/playlists/" + enc(id) + "/tracks", ["tracks": tracks.map(Self.snapshot)])
    }
    func removeTrack(_ trackId: String, from id: String) async throws -> LibraryWrite {
        try await send("DELETE", "/library/playlists/" + enc(id) + "/tracks/" + enc(trackId))
    }
    /// Import único de la biblioteca local anterior (idempotente por cuenta + `ios` + `deviceId` en el servidor). Atómico:
    /// 413 no guarda nada. Los nombres vacíos o de más de 100 caracteres se ajustan para que no lo rechacen.
    func importLibrary(deviceId: String, favorites: [Track], playlists: [LocalPlaylist]) async throws -> LibraryWrite {
        try await send("POST", "/library/import", [
            "source": "ios", "deviceId": deviceId,
            "favorites": favorites.filter(Self.storable).map(Self.snapshot),
            "playlists": playlists.map { p -> [String: Any] in
                let n = p.name.trimmingCharacters(in: .whitespaces)
                return ["id": p.id, "name": n.isEmpty ? "Playlist" : String(n.prefix(100)), "tracks": p.tracks.filter(Self.storable).map(Self.snapshot)]
            },
        ] as [String: Any])
    }

    // MARK: - Audio

    /// URL de `/audio/{id}` (id completo codificado): fMP4 ya descifrado por el servidor. AVPlayer lo reproduce directamente
    /// (FLAC, Opus, E-AC-3). `spatial`: nil (sin espacial), "1" (mejor nivel) o "high" | "medium" | "low" (nivel concreto;
    /// el servidor reserva al vecino).
    /// `layout=2`: con el índice `sidx` tras el init. Con él `HLSLoader` genera la lista HLS y, por la vía directa, AVFoundation
    /// conoce la duración sin recorrer el fichero.
    func audioURL(id: String, quality: String, spatial: String?) -> URL {
        if profile.access.transcode == false {
            return URL(string: "\(Self.mediaOrigin)/api/v1/audio/\(seg(id))?format=original&quality=original")!
        }
        if profile.standalone && quality == "original" {
            // Original sin transcode; si se pide espacial se pasa como opción de presentación (los módulos que lo soportan lo entregan).
            return URL(string: "\(Self.mediaOrigin)/api/v1/audio/\(seg(id))?format=original&quality=original" + (spatial.map { "&spatial=\($0)" } ?? ""))!
        }
        return URL(string: "\(Self.mediaOrigin)/api/v1/audio/\(seg(id))?quality=\(quality)" + (spatial.map { "&spatial=\($0)" } ?? "") + "&layout=2")!
    }

    /// URL de la lista HLS VOD nativa del servidor (`layout=hls`): mismos parámetros que `audioURL()` y los
    /// segmentos apuntan al mismo `/audio/{id}` con `layout=2`. AVFoundation la reproduce sin loader en el dispositivo.
    func hlsURL(from url: URL) -> URL {
        guard var c = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return url }
        var items = (c.queryItems ?? []).filter { $0.name != "layout" }
        items.append(URLQueryItem(name: "layout", value: "hls"))
        c.queryItems = items
        return c.url ?? url
    }
    func hlsURL(id: String, quality: String, spatial: String?) -> URL {
        hlsURL(from: audioURL(id: id, quality: quality, spatial: spatial))
    }

    /// Resultado de pedir la lista HLS nativa (`layout=hls`) al servidor. Distingue el nodo sin soporte (400/404 o lista
    /// que no es M3U8), la pista sin índice (`422 AUDIO_NOT_SUPPORTED`), la falta de sesión/permiso y los fallos pasajeros.
    enum HLSPlaylistStatus: Sendable, Equatable {
        case ready
        case unsupportedTrack(Int)
        case unsupportedServer(Int)
        case unauthorized(Int)
        case unavailable(Int)
    }

    /// Comprueba la lista HLS nativa con la sesión de la API (mismo `Authorization` que usará AVPlayer). El cuerpo es pequeño:
    /// un 200 que no declare `#EXTM3U` (portada HTML de otro nodo) tampoco sirve como lista.
    func probeHLS(_ url: URL, timeout: TimeInterval = 10) async -> HLSPlaylistStatus {
        guard let session = try? protectedSession(for: url) else { return .unauthorized(0) }
        var r = URLRequest(url: url)
        r.timeoutInterval = timeout
        r.cachePolicy = .reloadIgnoringLocalCacheData
        r.setValue("application/vnd.apple.mpegurl, application/x-mpegURL, */*;q=0.1", forHTTPHeaderField: "Accept")
        do {
            let (data, resp) = try await session.data(for: r)
            guard let http = resp as? HTTPURLResponse else { return .unavailable(0) }
            switch http.statusCode {
            case 200..<300:
                let text = String(decoding: data.prefix(4096), as: UTF8.self)
                let type = http.value(forHTTPHeaderField: "Content-Type")?.lowercased() ?? ""
                let isPlaylist = text.hasPrefix("#EXTM3U")
                let isM3U8 = type.contains("mpegurl") || type.isEmpty
                return isPlaylist && isM3U8 ? .ready : .unsupportedServer(http.statusCode)
            case 422: return .unsupportedTrack(422)
            case 400, 404, 405, 410, 415, 501: return .unsupportedServer(http.statusCode)
            case 401, 403: return .unauthorized(http.statusCode)
            default: return .unavailable(http.statusCode)
            }
        } catch {
            return .unavailable(0)
        }
    }

    private var warmed = Set<String>()

    /// «Calienta» el servidor para una pista: pedir la lista HLS nativa ya prepara el audio (el nodo la genera leyendo el
    /// índice). Una vez por pista y variante. En nodos sin `layout=hls` (400/404) se calienta la ruta HLS de siempre.
    func warm(_ id: String, quality: String, spatial: String?) {
        let audio = audioURL(id: id, quality: quality, spatial: spatial)
        let url = hlsURL(from: audio)
        let hosted = profile.hosted
        guard lock.withLock({ () -> Bool in
            if warmed.count > 2000 { warmed.removeAll() }
            return warmed.insert(url.absoluteString).inserted
        }), (try? protectedSession(for: url)) != nil else { return }
        Task.detached(priority: .utility) { [self] in
            let status = await probeHLS(url, timeout: 15)
            if case .unsupportedServer = status, hosted { HLSLoader.shared.warm(audio) }
        }
    }

    /// Códec y bitrate reales de la variante servida (cabeceras de un HEAD).
    func streamInfo(_ url: URL) async -> StreamInfo? {
        var r = URLRequest(url: url); r.httpMethod = "HEAD"
        guard let (_, resp) = try? await protectedSession(for: url).data(for: r), let h = resp as? HTTPURLResponse else { return nil }
        return StreamInfo(headers: h)
    }

    // MARK: - Letras

    /// El servidor resuelve bien las letras por id de Deezer (`amazon:<número>`) pero no siempre traduce ASIN→Deezer; si el ASIN no da
    /// letra se busca la pista en Deezer (título+artista) y se prueban los mejores candidatos.
    func lyrics(for t: Track, durationSec: Int) async throws -> Lyrics? {
        let hit = lock.withLock { lyricsCache[t.id] }
        if let hit { return hit }
        // Caché negativa (10 min): no se repite toda la cascada de red por una pista sin letra
        if let when = lock.withLock({ noLyricsAt[t.id] }), Date().timeIntervalSince(when) < 600 { return nil }
        let gen = lock.withLock { generation }
        var found = try await fetchLyrics(id: t.id, duration: durationSec, albumId: t.albumId)
        if profile.hosted && found == nil {
            for (id, dur) in await deezerCandidates(t, durationSec: durationSec) {
                found = try await fetchLyrics(id: CatalogId.full(id), duration: dur, albumId: "")
                if found != nil { break }
            }
        }
        guard lock.withLock({ generation == gen }) else { throw CancellationError() }
        lock.withLock { if let found { lyricsCache[t.id] = found } else { noLyricsAt[t.id] = Date() } }
        return found
    }

    private func fetchLyrics(id: String, duration: Int, albumId: String) async throws -> Lyrics? {
        var path = "/lyrics/\(seg(id))?duration=\(duration)"
        if !albumId.isEmpty { path += "&albumId=" + enc(albumId) }
        let (data, http) = try await request(path)
        guard http.statusCode == 200 else { return nil }
        return TTML.parse(data, source: http.value(forHTTPHeaderField: "X-Lyrics-Source") ?? "")
    }

    private func words(_ s: String) -> Set<String> {
        let folded = s.lowercased().folding(options: .diacriticInsensitive, locale: .current)
        let cleaned = folded.unicodeScalars.map { CharacterSet.alphanumerics.contains($0) ? Character($0) : " " }
        return Set(String(cleaned).split(separator: " ").map(String.init))
    }

    private func deezerCandidates(_ t: Track, durationSec: Int) async -> [(String, Int)] {
        let title = t.title
            .replacingOccurrences(of: #"\s*[\(\[][^\)\]]*(remaster|feat|with|version|edit|live|deluxe|mono|stereo)[^\)\]]*[\)\]]"#, with: "", options: [.regularExpression, .caseInsensitive])
            .replacingOccurrences(of: #"\s+-\s+(remaster|\d{4}|single|live|mono|stereo).*$"#, with: "", options: [.regularExpression, .caseInsensitive])
            .trimmingCharacters(in: .whitespaces)
        let artist = (t.artist.components(separatedBy: CharacterSet(charactersIn: ",;&")).first ?? t.artist)
            .replacingOccurrences(of: #"\s+(feat\.?|con|x)\s+.*$"#, with: "", options: [.regularExpression, .caseInsensitive])
            .trimmingCharacters(in: .whitespaces)
        let tw = words(title), aw = words(artist)
        guard !tw.isEmpty else { return [] }
        for q in ["artist:\"\(artist)\" track:\"\(title)\"", "\(artist) \(title)"] {
            guard let url = URL(string: "https://api.deezer.com/search?limit=8&q=" + enc(q)),
                  let (data, _) = try? await plain.data(from: url),
                  let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let list = root["data"] as? [[String: Any]] else { continue }
            var scored: [(Double, String, Int)] = []
            for d in list {
                let dt = words(d["title"] as? String ?? ""), da = words((d["artist"] as? [String: Any])?["name"] as? String ?? "")
                if tw.intersection(dt).isEmpty || aw.intersection(da).isEmpty { continue }
                let dur = d["duration"] as? Int ?? 0
                let score = Double(tw.intersection(dt).count) / Double(tw.union(dt).count) - (durationSec > 0 ? abs(Double(dur - durationSec)) / 100 : 0)
                if let id = d["id"] as? Int { scored.append((score, String(id), dur)) }
            }
            if !scored.isEmpty { return scored.sorted { $0.0 > $1.0 }.prefix(3).map { ($0.1, $0.2) } }
        }
        return []
    }
}

/// Parser del TTML de letras (un `<p begin="1.000s">` por línea).
/// Parser del TTML de letras. Dos perfiles: el de Amazon (un `<p begin end>` por línea) y el de Apple Music, con un `<span>`
/// por palabra o sílaba (tiempos absolutos), espacios como texto entre spans y coros en `<span ttm:role="x-bg">` con sus propios
/// spans. Los prefijos de namespace pueden cambiar: los atributos se buscan por nombre local.
enum TTML {
    static func parse(_ data: Data, source: String) -> Lyrics? {
        let p = Parser(); let xml = XMLParser(data: data); xml.delegate = p
        xml.shouldProcessNamespaces = true
        guard xml.parse(), !p.lines.isEmpty else { return nil }
        var lines = p.lines
        // ¿Tiempos fiables? Deben crecer y ser mayormente distintos; si no (p. ej. tiempos truncados al minuto) se muestra
        // la letra sin sincronizar en lugar de saltar a líneas equivocadas.
        let t = lines.compactMap { $0.time }
        let synced = t.count == lines.count && zip(t, t.dropFirst()).allSatisfy { $1 >= $0 } && Double(Set(t).count) >= Double(lines.count) * 0.6
        if !synced { lines = lines.map { LyricLine(time: nil, text: $0.text) } }
        return Lyrics(lines: lines, source: source, synced: synced)
    }

    /// `159.203`, `159.203s`, `2:39.203` o `00:02:39.203`, en segundos.
    static func time(_ s: String) -> Double? {
        let v = s.trimmingCharacters(in: .whitespaces)
        if v.isEmpty { return nil }
        if v.hasSuffix("s") { return Double(v.dropLast()) }
        let parts = v.split(separator: ":").map { Double($0) }
        if parts.contains(where: { $0 == nil }) { return nil }
        return parts.reduce(0) { $0 * 60 + $1! }
    }

    /// Atributo por nombre local, con o sin prefijo (`role`, `ttm:role`…).
    static func attr(_ a: [String: String], _ local: String) -> String? {
        a[local] ?? a.first { $0.key.hasSuffix(":" + local) }?.value
    }

    /// Une fragmentos en texto y deja los espacios en blanco simples.
    static func plain(_ w: [LyricWord]) -> String {
        w.map(\.text).joined().split(whereSeparator: { $0.isWhitespace || $0.isNewline }).joined(separator: " ")
    }

    private final class Parser: NSObject, XMLParserDelegate {
        var lines: [LyricLine] = []
        private struct Span { var begin: Double?; var end: Double?; var bg: Bool; var text = "" }
        private var inP = false, begin: Double?, end: Double?
        private var stack: [Span] = []
        private var main: [LyricWord] = [], back: [LyricWord] = []

        private var inBackground: Bool { stack.contains { $0.bg } }
        private func add(_ w: LyricWord) {
            guard !w.text.isEmpty else { return }
            if inBackground { back.append(w) } else { main.append(w) }
        }

        func parser(_ parser: XMLParser, didStartElement name: String, namespaceURI: String?, qualifiedName: String?, attributes a: [String: String]) {
            if name == "p" {
                inP = true; main = []; back = []; stack = []
                begin = TTML.time(TTML.attr(a, "begin") ?? ""); end = TTML.time(TTML.attr(a, "end") ?? "")
            } else if inP, name == "span" {
                // El texto suelto que había antes de este span (espacios entre palabras) se queda como enlace sin tiempo
                if var top = stack.last, top.begin == nil, !top.text.isEmpty { add(LyricWord(text: top.text)); top.text = ""; stack[stack.count - 1] = top }
                stack.append(Span(begin: TTML.time(TTML.attr(a, "begin") ?? ""), end: TTML.time(TTML.attr(a, "end") ?? ""),
                                  bg: TTML.attr(a, "role") == "x-bg"))
            }
        }

        func parser(_ parser: XMLParser, foundCharacters string: String) {
            guard inP else { return }
            if stack.isEmpty { add(LyricWord(text: string)) } else { stack[stack.count - 1].text += string }
        }

        func parser(_ parser: XMLParser, didEndElement name: String, namespaceURI: String?, qualifiedName: String?) {
            if name == "span", inP, let s = stack.popLast() {
                if s.bg {
                    if !s.text.isEmpty { back.append(LyricWord(text: s.text)) }
                } else if !s.text.isEmpty {
                    let bgNow = s.bg || inBackground
                    let w = LyricWord(text: s.text, begin: s.begin, end: s.end ?? s.begin)
                    if bgNow { back.append(w) } else { main.append(w) }
                }
                return
            }
            guard name == "p", inP else { return }
            inP = false
            let timed = main.contains { $0.begin != nil } || back.contains { $0.begin != nil }
            // Los paréntesis del coro van pegados a su primera y última palabra: fuera (se pinta como coro)
            var bg = back
            if let i = bg.firstIndex(where: { $0.begin != nil }), bg[i].text.hasPrefix("(") { bg[i].text.removeFirst() }
            if let i = bg.lastIndex(where: { $0.begin != nil }), bg[i].text.hasSuffix(")") { bg[i].text.removeLast() }
            let text = TTML.plain(main), bgText = TTML.plain(bg)
            guard !text.isEmpty || !bgText.isEmpty else { return }
            if timed {
                // El texto de la línea lleva el coro entre paréntesis al final, como en el perfil por línea (lo separa `LyricItem.split`)
                let full = bgText.isEmpty ? text : (text.isEmpty ? "(\(bgText))" : "\(text) (\(bgText))")
                lines.append(LyricLine(time: begin, text: full, end: end, words: main, backing: bg))
            } else {
                let all = TTML.plain(main + back)
                lines.append(LyricLine(time: begin, text: all, end: end))
            }
        }
    }
}

/// ¿La red actual es «cara» (datos móviles o punto de acceso)? Decide la calidad de audio.
final class NetworkMonitor: @unchecked Sendable {
    static let shared = NetworkMonitor()
    private let monitor = NWPathMonitor()
    // Se escriben en la cola del monitor y se leen desde la interfaz: con lock
    private let lock = NSLock()
    private var _expensive = false, _constrained = false, _cellular = false
    var isExpensive: Bool { lock.withLock { _expensive } }
    /// Modo de datos reducidos activado por el usuario: ahí no se bajan vídeos de carátulas.
    var isConstrained: Bool { lock.withLock { _constrained } }
    /// Conectado por datos móviles (o punto de acceso): decide qué ajustes de calidad se usan. No basta con `isExpensive`:
    /// con 5G y «Permitir más datos» iOS puede marcar la red como no costosa aunque sean datos móviles.
    var isCellular: Bool { lock.withLock { _cellular } }
    var permitsOfflineSync:Bool {
        let path=monitor.currentPath
        return path.status == .satisfied && !path.isExpensive && !path.isConstrained &&
            !path.usesInterfaceType(.cellular)
    }
    #if DEBUG
    /// Simula un cambio de red en caliente (Wi‑Fi ↔ datos móviles).
    func debugSetCellular(_ on: Bool) {
        lock.withLock { _cellular = on }
        Settings.audioChanged(network: true)
    }
    #endif
    init() {
        monitor.pathUpdateHandler = { [weak self] path in
            guard let self else { return }
            var cell = path.isExpensive || (path.usesInterfaceType(.cellular) && !path.usesInterfaceType(.wifi) && !path.usesInterfaceType(.wiredEthernet))
            #if DEBUG
            if ProcessInfo.processInfo.arguments.contains("-DebugCellular") { cell = true }      // simula datos móviles en el simulador
            #endif
            let changed: Bool = self.lock.withLock {
                self._constrained = path.isConstrained
                self._expensive = path.isExpensive || path.isConstrained
                defer { self._cellular = cell }
                return cell != self._cellular
            }
            guard changed else { return }
            Task { @MainActor in PlaybackLog.shared.log("red: \(cell ? "datos móviles" : "Wi‑Fi")") }
            Settings.audioChanged(network: true)      // Wi‑Fi ↔ datos móviles: la calidad nueva, desde la siguiente canción
        }
        monitor.start(queue: DispatchQueue(label: "net.monitor"))
    }
}

/// Diccionario con tope: al superarlo se descartan las entradas más antiguas (por orden de inserción).
struct Bounded<K: Hashable, V> {
    private var dict: [K: V] = [:]
    private var order: [K] = []
    let limit: Int
    init(limit: Int) { self.limit = limit }
    subscript(_ k: K) -> V? {
        get { dict[k] }
        set {
            if let v = newValue {
                if dict.updateValue(v, forKey: k) == nil {
                    order.append(k)
                    if order.count > limit {
                        let drop = order.count - limit * 3 / 4      // de golpe, para no mover el array en cada inserción
                        for old in order.prefix(drop) { dict[old] = nil }
                        order.removeFirst(drop)
                    }
                }
            } else if dict.removeValue(forKey: k) != nil { order.removeAll { $0 == k } }
        }
    }
    var values: Dictionary<K, V>.Values { dict.values }
    mutating func removeAll() { dict.removeAll(); order.removeAll() }
}
