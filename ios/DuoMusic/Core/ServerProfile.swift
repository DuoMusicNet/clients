import Foundation
import Security
import CryptoKit

/// Discovery for an individual music server, independent of the accounts service.
struct MusicAccess: Codable, Equatable {
    var sources: [String]?
    var connect: Bool?
    var download: Bool?
    var transcode: Bool?
    var cleanOnly: Bool?
}

struct MusicDiscovery: Decodable {
    let apiVersion: Int
    let serverId: String?
    let serverName: String?
    let accounts: Accounts?
    let capabilities: Capabilities?

    struct Accounts: Decodable { let origin: String; let linked: Bool }
    struct Capabilities: Decodable {
        let serverSideAudio: Bool?
        let downloads: Bool?
        let preferDirect: Bool?
        let relayed: Bool?
        let privateArtwork: Bool?
        let history: Bool?
        let personalization: Bool?
        /// DJ Lua del servidor nuevo: `GET /dj` + `POST /dj` (sugerencias que el cliente busca en el catálogo).
        let djLua: Bool?
        /// Historial de escucha propio del nodo (`/library/listening`); el servidor lo registra al reproducir.
        let listeningHistory: Bool?
        /// Descubrimiento del nodo (`/library/discovery`): mezclas diaria/semanal, radar, novedades y tendencias.
        let discovery: Bool?
    }
}

struct MusicProfile: Codable, Equatable {
    static let hostedOrigin = "https://duomusic.net"
    var origin = hostedOrigin
    var serverId = ""
    var name = "DuoMusic"
    var issuer: String?
    var standalone = false
    var history = true
    var personalization = true
    var privateArtwork = false
    var relayed: Bool?
    var downloads: Bool?
    var preferDirect: Bool?
    /// Capacidades del servidor Rust: nil en perfiles guardados por versiones anteriores.
    var djLua: Bool?
    var listeningHistory: Bool?
    var discovery: Bool?
    var queueScope: String?
    var playbackMode: String?
    var playbackResume: Bool?
    var sharedPlayback: Bool { standalone && playbackResume == true && playbackMode == "single" }
    func playbackKey(for user: String) -> String {
        if !user.isEmpty, issuer != nil, let scope = queueScope, scope.utf8.count == 64,
           scope.allSatisfy({ $0.isHexDigit }) {
            var shared = self
            shared.origin = "queue:" + scope
            return shared.key(for: user)
        }
        return key(for: user)
    }
    func requireDirect() throws {
        guard relayed != true else { throw DirectoryError.relay }
    }
    var access = MusicAccess()
    var hosted: Bool { origin == Self.hostedOrigin && !standalone && issuer == nil }
    var media: String { hosted ? "https://legacy.duomusic.net" : origin }

    static func normalize(_ input: String) -> String? {
        var raw = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty, !raw.contains("\\"), raw.rangeOfCharacter(from: .whitespacesAndNewlines) == nil else { return nil }
        if !raw.contains("://") { raw = "https://" + raw }
        guard var c = URLComponents(string: raw), c.scheme?.lowercased() == "https",
              let host = c.host, !host.isEmpty, c.user == nil, c.password == nil, c.query == nil,
              c.fragment == nil, (1...65535).contains(c.port ?? 443),
              ["", "/", "/api/v1", "/api/v1/"].contains(c.percentEncodedPath) else { return nil }
        c.scheme = "https"; c.host = host.lowercased(); c.path = ""
        if c.port == 443 { c.port = nil }
        return c.url?.absoluteString
    }

    /// Keep the legacy owner's key only on the built-in server.
    func key(for user: String) -> String {
        if user.isEmpty || hosted { return user }
        var fields = [origin, serverId, issuer ?? "direct", user, access.sources?.sorted().joined(separator: ",") ?? "*"]
        if access.cleanOnly == true { fields.append("clean") }
        return SHA256.hash(data: Data(fields.joined(separator: "\u{0}").utf8)).map { String(format: "%02x", $0) }.joined()
    }

    func accepts(_ url: URL) -> Bool {
        guard var c = URLComponents(url: url, resolvingAgainstBaseURL: true),
              c.user == nil, c.password == nil, c.scheme == "https" else { return false }
        let path = c.percentEncodedPath
        c.path = ""; c.query = nil; c.fragment = nil
        guard let value = c.url?.absoluteString else { return false }
        return (value == origin && path.hasPrefix("/api/v1/")) ||
            (value == media && path.hasPrefix("/api/v1/audio/"))
    }

    func artwork(_ raw: String) -> URL? {
        guard standalone, let base = URL(string: origin), let url = URL(string: raw, relativeTo: base)?.absoluteURL,
              let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
              parts.percentEncodedPath.range(of: #"^/api/v1/catalog/artwork/[A-Za-z0-9_:%-]+$"#, options: .regularExpression) != nil
              else { return nil }
        return URL(string: origin + parts.percentEncodedPath)
    }

    /// URL de un medio del servidor (portada, carátula animada o póster): absoluta `https://` (p. ej. el bucle HLS público
    /// de Apple Music) o ruta `/api/v1/` relativa al origen del servidor. Nunca acepta `http://` ni credenciales en la URL.
    func mediaURL(_ raw: String) -> URL? {
        let s = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !s.isEmpty, s.utf8.count <= 2048,
              !s.unicodeScalars.contains(where: { $0.value < 0x20 || $0.value == 0x7f }), !s.contains(" ") else { return nil }
        if s.hasPrefix("/api/v1/") {
            guard !s.contains(".."), let u = URL(string: origin + s),
                  let c = URLComponents(url: u, resolvingAgainstBaseURL: false),
                  c.percentEncodedPath.hasPrefix("/api/v1/") else { return nil }
            return u
        }
        guard s.hasPrefix("https://"), let u = URL(string: s),
              let c = URLComponents(url: u, resolvingAgainstBaseURL: false),
              c.scheme?.lowercased() == "https", let host = c.host, !host.isEmpty,
              c.user == nil, c.password == nil else { return nil }
        return u
    }

    static func load() -> Self {
        let d = UserDefaults.standard
        if let blob = d.data(forKey: "musicProfile"), let p = try? JSONDecoder().decode(Self.self, from: blob),
           normalize(p.origin) == p.origin { return p }
        // Previous TestFlight builds stored the server separately.
        return Self(origin: normalize(d.string(forKey: "serverOrigin") ?? "") ?? hostedOrigin)
    }

    func save() {
        let d = UserDefaults.standard
        d.set(try? JSONEncoder().encode(self), forKey: "musicProfile")
        if issuer == nil { d.set(origin, forKey: "lastDirectServer") }
    }
}

struct MusicSources: Decodable {
    let defaultSource: String?
    let items: [String: Item]
    struct Item: Decodable, Identifiable {
        let id: String
        let name: String
        let available: Bool
        let capabilities: Capabilities?
        struct Capabilities: Decodable { let download: Bool? }
    }
    var downloadable: Set<String> {
        Set(items.compactMap { key, item in
            item.available && item.capabilities?.download == true ? key : nil
        })
    }
}

struct DirectoryServer: Decodable, Identifiable {
    let serverId: String
    let name: String
    let origin: String
    let relayed: Bool?
    let relayRequired: Bool?
    let directOrigin: String?
    let lanOrigin: String?
    /// Estado de la invitación (`pending`, `accepted`, `active`); las pendientes no se abren como servidor.
    var state: String? = nil
    var choices:[DirectoryServer]{
        var rows=[DirectoryServer]()
        if relayRequired != true,let lanOrigin,let directOrigin,MusicProfile.normalize(lanOrigin)==lanOrigin,
           MusicProfile.normalize(directOrigin)==directOrigin,let local=URL(string:lanOrigin),let main=URL(string:directOrigin),
           local.port==main.port,let name=local.host,let host=main.host,
           name.range(of:"^lan-[a-f0-9]{16}[.][a-f0-9]{32}[.][a-z0-9.-]+$",options:.regularExpression) != nil,
           name.split(separator:".").dropFirst().elementsEqual(host.split(separator:".").dropFirst()){
            rows.append(DirectoryServer(serverId:serverId,name:self.name,origin:lanOrigin,relayed:false,relayRequired:false,directOrigin:lanOrigin,lanOrigin:lanOrigin))
        }
        rows.append(self)
        if relayed==true && directOrigin != nil && relayRequired != true {
            rows.append(DirectoryServer(serverId:serverId,name:name,origin:origin,relayed:true,relayRequired:false,directOrigin:nil,lanOrigin:nil))
        }
        return rows
    }
    var label: String {
        if relayRequired == true { return "Pasarela desconectada" }
        if origin==lanOrigin && directOrigin==origin {return "Usar red local segura"}
        if directOrigin != nil {return "HTTPS directo"}
        return relayed == true ? "Usar pasarela de DuoMusic" : origin
    }
    var id: String { serverId+"|"+(directOrigin ?? origin) }
}

struct DeviceApproval: Decodable {
    let userCode: String
    let deviceCode: String
    let expiresAt: Int64
    let interval: Int
}

/// Separate service identifier so clearing a music session never clears the directory session.
struct DirectorySession: Codable {
    let issuer: String
    let token: String
    private static let key: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword, kSecAttrAccount as String: "device",
        kSecAttrService as String: "net.duomusic.app.community.accounts"
    ]
    static func load() -> Self? {
        var out: AnyObject?
        let q = key.merging([kSecReturnData as String: true, kSecMatchLimit as String: kSecMatchLimitOne]) { $1 }
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data,
              let stored = try? JSONDecoder().decode(Self.self, from: d),
              MusicProfile.normalize(stored.issuer) == stored.issuer else { return nil }
        return stored
    }
    func save() throws {
        let value: [String: Any] = [kSecValueData as String: try JSONEncoder().encode(self),
            kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly]
        var status = SecItemUpdate(Self.key as CFDictionary, value as CFDictionary)
        if status == errSecItemNotFound { status = SecItemAdd(Self.key.merging(value) { $1 } as CFDictionary, nil) }
        guard status == errSecSuccess else { throw DirectoryError.storage }
    }
    static func remove() { SecItemDelete(key as CFDictionary) }
}

enum DirectoryError: LocalizedError {
    case storage, identity, expired, access, unsupported, relay, relayOffline, directUnavailable
    case credentials, passkey, noServers, network, message(String)
    var errorDescription: String? {
        switch self {
        case .directUnavailable: "No se pudo conectar directamente. Puedes elegir Usar pasarela de DuoMusic."
        case .relay: "Esta dirección es de acceso remoto. Usa Cuenta general."
        case .relayOffline: "La pasarela está desconectada. Actualiza la lista de servidores."
        case .storage: "No se pudo guardar la cuenta en el llavero."
        case .identity: "Ha cambiado la identidad del servidor o del servicio de cuentas."
        case .expired: "El código o la sesión han caducado. Vuelve a autorizar DuoMusic."
        case .access: "Tu cuenta no tiene acceso a este servidor."
        case .unsupported: "El servicio no es compatible. Comprueba la dirección HTTPS."
        case .credentials: "Usuario o contraseña incorrectos"
        case .passkey: "Esta cuenta requiere una llave de acceso. Inicia sesión desde la web de DuoMusic."
        case .noServers: "Tu cuenta todavía no tiene acceso a ningún servidor. Acepta una invitación en Mis servidores."
        case .network: "No se pudo conectar con DuoMusic"
        case .message(let message): message
        }
    }
}

final class NoServerRedirect: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

/// Directory requests never share a cookie store or default Authorization header with the player.
enum MusicDirectory {
    /// Servicio oficial de cuentas de DuoMusic: fijo, no se escribe en el login.
    static let officialIssuer = "https://api.duomusic.net"
    static let officialWeb = "https://web.duomusic.net"

    private static let http: URLSession = {
        let cfg = URLSessionConfiguration.ephemeral
        cfg.httpCookieStorage = nil; cfg.httpShouldSetCookies = false; cfg.urlCache = nil
        cfg.timeoutIntervalForRequest = 20
        return URLSession(configuration: cfg, delegate: NoServerRedirect(), delegateQueue: nil)
    }()

    static func call<T: Decodable>(_ origin: String, _ path: String, _ body: [String: Any]? = nil,
                                            account: DirectorySession? = nil, probe: Bool = false) async throws -> T {
        guard MusicProfile.normalize(origin) == origin, let url = URL(string: origin + path) else { throw DirectoryError.unsupported }
        var r = URLRequest(url: url)
        if probe { r.timeoutInterval = 1.4 }
        if let account {
            guard origin == account.issuer, path.hasPrefix("/v1/") else { throw DirectoryError.identity }
            r.setValue("Bearer " + account.token, forHTTPHeaderField: "Authorization")
        }
        if let body {
            r.httpMethod = "POST"
            r.setValue("application/json", forHTTPHeaderField: "Content-Type")
            r.httpBody = try JSONSerialization.data(withJSONObject:body)
        }
        let (data, response) = try await http.data(for: r)
        guard let h = response as? HTTPURLResponse, data.count <= 1_048_576 else { throw DirectoryError.unsupported }
        switch h.statusCode {
        case 200...299: return try JSONDecoder().decode(T.self, from: data)
        case 401, 410:
            if let account, DirectorySession.load()?.token == account.token { DirectorySession.remove() }
            throw DirectoryError.expired
        case 403: throw DirectoryError.access
        default: throw DirectoryError.unsupported
        }
    }

    static func begin(_ issuer: String) async throws -> DeviceApproval {
        struct Service: Decodable { var service: String; var issuer: String }
        let hub: Service = try await call(issuer, "/v1")
        guard hub.service == "accounts", hub.issuer == issuer else { throw DirectoryError.identity }
        let code: DeviceApproval = try await call(issuer, "/v1/devices/start", ["platform": "ios"])
        guard code.userCode.range(of: #"^[A-Z0-9-]{6,18}$"#, options: .regularExpression) != nil else { throw DirectoryError.unsupported }
        return code
    }

    static func authorize(_ issuer: String, approval: DeviceApproval) async throws {
        struct Reply: Decodable {
            struct Credential: Decodable { let token: String }
            let state: String; let session: Credential?
        }
        while Int64(Date().timeIntervalSince1970 * 1000) < approval.expiresAt {
            try await Task.sleep(nanoseconds: UInt64(min(15, max(2, approval.interval))) * 1_000_000_000)
            let result: Reply = try await call(issuer, "/v1/devices/token", ["deviceCode": approval.deviceCode])
            try Task.checkCancellation()
            if result.state == "pending" { continue }
            guard result.state == "authorized", let token = result.session?.token, !token.isEmpty else { throw DirectoryError.access }
            try DirectorySession(issuer: issuer, token: token).save()
            return
        }
        throw DirectoryError.expired
    }

    /// Inicia sesión en el servicio oficial de cuentas con usuario y contraseña de la plataforma.
    /// Guarda la sesión del directorio en el llavero (separada de la sesión de música del servidor elegido).
    static func login(username: String, password: String) async throws {
        let issuer = officialIssuer
        struct Service: Decodable { var service: String; var issuer: String }
        let hub: Service
        do { hub = try await call(issuer, "/v1") } catch is URLError { throw DirectoryError.network }
        guard hub.service == "accounts", hub.issuer == issuer else { throw DirectoryError.identity }
        guard let url = URL(string: issuer + "/v1/auth/login") else { throw DirectoryError.unsupported }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: ["username": username, "password": password, "transport": "bearer"])
        let data: Data
        let response: URLResponse
        do { (data, response) = try await http.data(for: request) } catch is URLError { throw DirectoryError.network }
        guard let reply = response as? HTTPURLResponse, data.count <= 1_048_576 else { throw DirectoryError.unsupported }
        struct LoginReply: Decodable {
            struct Session: Decodable { let token: String }
            let session: Session
        }
        switch reply.statusCode {
        case 200...299:
            guard let decoded = try? JSONDecoder().decode(LoginReply.self, from: data), !decoded.session.token.isEmpty else { throw DirectoryError.identity }
            try DirectorySession(issuer: issuer, token: decoded.session.token).save()
        case 202:
            throw DirectoryError.passkey
        case 401, 403:
            throw DirectoryError.credentials
        case 429:
            throw DirectoryError.message(serverMessage(data) ?? "Demasiados intentos. Espera un momento e inténtalo de nuevo.")
        default:
            throw DirectoryError.message(serverMessage(data) ?? "No se pudo iniciar sesión en DuoMusic.")
        }
    }

    private static func serverMessage(_ data: Data) -> String? {
        guard let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let m = o["message"] as? String, !m.isEmpty else { return nil }
        return m
    }

    /// Servidores de la cuenta general (sin duplicar rutas del mismo servidor ni invitaciones pendientes).
    static func memberships() async throws -> [DirectoryServer] {
        struct Page: Decodable { let items: [DirectoryServer] }
        guard let account = DirectorySession.load() else { throw DirectoryError.expired }
        let list: Page = try await call(account.issuer, "/v1/me/servers", account: account)
        var seen = Set<String>()
        return list.items.filter { $0.state != "pending" && seen.insert($0.serverId).inserted }
    }

    /// Servidor con el que entrar desde el login: el último usado si sigue disponible, o el primero accesible.
    static func preferredServer(from list: [DirectoryServer]) -> DirectoryServer? {
        let saved = UserDefaults.standard.string(forKey: "lastDirectoryServerId") ?? ""
        let usable = list.filter { $0.relayRequired != true }
        return usable.first { $0.serverId == saved } ?? usable.first
    }

    static func servers() async throws -> [DirectoryServer] {
        struct Page: Decodable { let items: [DirectoryServer] }
        guard let account = DirectorySession.load() else { throw DirectoryError.expired }
        let list: Page = try await call(account.issuer, "/v1/me/servers", account: account)
        return list.items.flatMap{ $0.choices }
    }
    static func retire(_ profile: MusicProfile, credential: String) async {
        guard let url = URL(string: profile.origin + "/api/v1/auth/logout"), profile.accepts(url) else { return }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("Bearer " + credential, forHTTPHeaderField: "Authorization")
        _ = try? await http.data(for: request)
    }

    static func forget() async {
        struct Empty: Decodable {}
        guard let account = DirectorySession.load() else { return }
        let _: Empty? = try? await call(account.issuer, "/v1/auth/logout", [:], account: account)
        if DirectorySession.load()?.token == account.token { DirectorySession.remove() }
    }

    static func discover(_ origin: String, probe: Bool = false) async throws -> MusicProfile {
        let info: MusicDiscovery = try await call(origin, "/api/v1", probe: probe)
        return try profile(from: info, origin: origin)
    }

    /// Construye el perfil a partir del descubrimiento (`GET /api/v1`). Separado para poder probar el mapeo sin red.
    static func profile(from info: MusicDiscovery, origin: String) throws -> MusicProfile {
        guard info.apiVersion == 1 else { throw DirectoryError.unsupported }
        let caps = info.capabilities
        let own = caps?.serverSideAudio == true
        return MusicProfile(origin: origin, serverId: info.serverId ?? "", name: info.serverName ?? "DuoMusic",
            issuer: info.accounts?.linked == true ? info.accounts?.origin : nil,
            standalone: own, history: caps?.history ?? !own, personalization: caps?.personalization ?? !own,
            privateArtwork: caps?.privateArtwork ?? false, relayed: caps?.relayed, downloads: caps?.downloads, preferDirect: caps?.preferDirect,
            djLua: caps?.djLua, listeningHistory: caps?.listeningHistory, discovery: caps?.discovery)
    }

    static func open(_ item: DirectoryServer) async throws -> (MusicProfile, AuthReply) {
        guard let account = DirectorySession.load(),
              item.serverId.range(of: #"^[A-Za-z0-9_-]{1,80}$"#, options: .regularExpression) != nil else { throw DirectoryError.expired }
        guard item.relayRequired != true, !account.issuer.hasPrefix("https://") || item.origin.hasPrefix("https://")
        else { throw DirectoryError.relayOffline }
        var profile: MusicProfile
        if item.relayed == true, let local = item.directOrigin, local != account.issuer,
           let preferred = try? await discover(local, probe:true), preferred.serverId == item.serverId,
           preferred.preferDirect == true, preferred.relayed == false, account.issuer == preferred.issuer {
            profile = preferred
        } else {
            try Task.checkCancellation()
            if item.relayed==true && item.directOrigin != nil { throw DirectoryError.directUnavailable }
            profile = try await discover(item.origin)
            guard profile.serverId == item.serverId, account.issuer == profile.issuer,
                  (profile.relayed ?? false) == (item.relayed ?? false) else { throw DirectoryError.identity }
        }
        struct Ticket: Decodable { let serverId: String; let origin: String; let code: String }
        let ticket: Ticket = try await call(account.issuer, "/v1/servers/\(item.serverId)/authorizations", ["origin":profile.origin], account: account)
        guard ticket.origin == profile.origin, ticket.serverId == item.serverId else { throw DirectoryError.identity }
        let reply: AuthReply = try await call(profile.origin, "/api/v1/auth/exchange",
            ["code": ticket.code, "serverId": item.serverId, "transport": "bearer"])
        guard reply.serverId == item.serverId else { throw DirectoryError.identity }
        profile.queueScope = reply.session.queueScope
        return (profile, reply)
    }
}
