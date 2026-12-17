import Foundation

struct AICollection: Decodable {
    let id: String
    let title: String
    let status: String
    let batch: Int
    let tracks: [Track]
    let coverUrl: String
    let trackCount: Int
    let error: String?
    /// `kind`: `radio`, `daily_mix`, `daily_discovery`, `dj` o `dj_edit`.
    let kind: String?
    /// Solo en el DJ: presentación de Lua (≤240 caracteres) y petición original.
    let message: String?
    let request: String?
    /// Ampliación pendiente o fallida (`queued`, `ready`, `limited`, `failed`).
    let nextStatus: String?
    let nextError: String?

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = c.v(.id, "")
        title = c.v(.title, "")
        status = c.v(.status, "queued")
        batch = c.v(.batch, -1)
        tracks = c.v(.tracks, [])
        coverUrl = c.v(.coverUrl, "")
        trackCount = try c.decodeIfPresent(Int.self, forKey: .trackCount) ?? tracks.count
        error = try? c.decodeIfPresent(String.self, forKey: .error)
        kind = try? c.decodeIfPresent(String.self, forKey: .kind)
        message = try? c.decodeIfPresent(String.self, forKey: .message)
        request = try? c.decodeIfPresent(String.self, forKey: .request)
        nextStatus = try? c.decodeIfPresent(String.self, forKey: .nextStatus)
        nextError = try? c.decodeIfPresent(String.self, forKey: .nextError)
    }

    enum CodingKeys: String, CodingKey {
        case id, title, status, batch, tracks, coverUrl, trackCount, error, kind, message, request, nextStatus, nextError
    }
}

struct PersonalDaily: Decodable { let playlists: [AICollection]; let historyReady: Bool }

/// `GET /personalization`: preferencias de la cuenta y disponibilidad del proveedor de IA.
struct PersonalizationState: Decodable {
    struct Provider: Decodable {
        var available = false
        var enabled = false
        var keyConfigured = false
        var billingApproved = false
        var model = ""
        var provider = ""
        var userDailyLimit = 0
        var globalDailyLimit = 0

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            available = (try? c.decode(Bool.self, forKey: .available)) ?? false
            enabled = (try? c.decode(Bool.self, forKey: .enabled)) ?? false
            keyConfigured = (try? c.decode(Bool.self, forKey: .keyConfigured)) ?? false
            billingApproved = (try? c.decode(Bool.self, forKey: .billingApproved)) ?? false
            model = (try? c.decode(String.self, forKey: .model)) ?? ""
            provider = (try? c.decode(String.self, forKey: .provider)) ?? ""
            userDailyLimit = (try? c.decode(Int.self, forKey: .userDailyLimit)) ?? 0
            globalDailyLimit = (try? c.decode(Int.self, forKey: .globalDailyLimit)) ?? 0
        }
        enum CodingKeys: String, CodingKey { case available, enabled, keyConfigured, billingApproved, model, provider, userDailyLimit, globalDailyLimit }
    }
    var enabled = false
    var retentionDays = 0
    var provider = Provider()

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = (try? c.decode(Bool.self, forKey: .enabled)) ?? false
        retentionDays = (try? c.decode(Int.self, forKey: .retentionDays)) ?? 0
        provider = (try? c.decode(Provider.self, forKey: .provider)) ?? Provider.empty
    }
    enum CodingKeys: String, CodingKey { case enabled, retentionDays, provider }

    /// Estado conocido sin red (todo desactivado) para no bloquear la interfaz.
    static let unknown = PersonalizationState()
    init() {}
}

private extension PersonalizationState.Provider {
    static var empty: Self { PersonalizationState.Provider() }
    init() { self.init(available: false) }
    init(available: Bool) {
        self.available = available; enabled = false; keyConfigured = false; billingApproved = false
        model = ""; provider = ""; userDailyLimit = 0; globalDailyLimit = 0
    }
}

private struct ListenRecord: Codable {
    var eventId: String
    var deviceId: String
    var track: Track
    var listenedMs: Int
    var startedAt: Int64
    var source = "ios"
}

/// Accumulates actual playing wall time, never seek distance. Pending data belongs to one core account.
@MainActor final class ListeningHistory {
    static let shared = ListeningHistory()
    private var owner = ""
    private var current: ListenRecord?
    private var active = false
    private var last = ProcessInfo.processInfo.systemUptime
    private var lastUpload = Date.distantPast
    private var uploading = false
    private func key(_ account: String) -> String { "listening.pending.\(account)" }
    private func pending(_ account: String) -> [ListenRecord] {
        guard let data = UserDefaults.standard.data(forKey: key(account)), let rows = try? JSONDecoder().decode([ListenRecord].self, from: data) else { return [] }
        return Array(rows.filter { $0.startedAt > Int64(Date().timeIntervalSince1970 * 1000) - 30 * 86400000 }.suffix(100))
    }
    private func save() {
        guard let current, !owner.isEmpty, current.listenedMs >= 1000 else { return }
        var list = pending(owner).filter { $0.eventId != current.eventId }; list.append(current)
        if let data = try? JSONEncoder().encode(Array(list.suffix(100))) { UserDefaults.standard.set(data, forKey: key(owner)) }
    }
    func sample(track: Track?, playing: Bool) {
        guard Settings.shared.historyEnabled else { current = nil; active = false; return }
        let now = ProcessInfo.processInfo.systemUptime
        if active, current != nil { current!.listenedMs += Int(max(0, min(2, now - last)) * 1000) }
        last = now
        let account = Settings.shared.profileKey
        if account != owner || current?.track.id != track?.id { save(); current = nil; owner = account }
        if playing, current == nil, let track, !account.isEmpty {
            let safe = Track(id: track.id, title: track.title, duration: track.duration, artist: track.artist, artistId: track.artistId, albumId: track.albumId, album: track.album, coverUrl: track.coverUrl)
            current = ListenRecord(eventId: UUID().uuidString, deviceId: DeviceId.value, track: safe, listenedMs: 0, startedAt: Int64(Date().timeIntervalSince1970 * 1000))
        }
        if !playing && active { save(); upload() }
        active = playing && track != nil && !account.isEmpty
        if Date().timeIntervalSince(lastUpload) >= 30 { save(); upload() }
    }
    func finish() { sample(track: current?.track, playing: false); save(); current = nil; active = false }

    /// Se borró el historial o se desactivó el perfil: lo pendiente de esta cuenta ya no debe subirse.
    func discard(account: String) {
        if owner == account { current = nil; active = false }
        UserDefaults.standard.removeObject(forKey: key(account))
    }

    private func upload() {
        guard Settings.shared.historyEnabled else { return }
        let account = Settings.shared.profileKey
        guard !account.isEmpty, !uploading else { return }
        let sent = Array(pending(account).prefix(30)); guard !sent.isEmpty else { return }
        uploading = true; lastUpload = Date()
        Task {
            defer { uploading = false }
            do {
                guard Settings.shared.profileKey == account else { return }
                let events: [[String: Any]] = sent.map { ["eventId": $0.eventId, "deviceId": $0.deviceId, "track": API.snapshot($0.track), "listenedMs": $0.listenedMs, "startedAt": $0.startedAt, "source": $0.source] }
                try await API.shared.uploadListens(account: Settings.shared.userId, events: events)
                guard Settings.shared.profileKey == account else { return }
                let sentTimes = Dictionary(uniqueKeysWithValues: sent.map { ($0.eventId, $0.listenedMs) })
                let remaining = pending(account).filter { $0.listenedMs > (sentTimes[$0.eventId] ?? -1) }
                if let data = try? JSONEncoder().encode(remaining) { UserDefaults.standard.set(data, forKey: key(account)) }
            } catch APIError.http(409, _) {
                UserDefaults.standard.removeObject(forKey: key(account))
                if owner == account { current = nil; active = false }
            } catch { /* Preserve the bounded account queue for the next attempt. */ }
        }
    }
}
