import Foundation
import UIKit

/// Publica el receptor mientras la aplicación está abierta o suena música.
@MainActor
final class ConnectRemote {
    static let shared = ConnectRemote()
    private let output = ConnectOutput.shared
    private var selfID = ""
    private var focus: String?
    private var outstanding: String?
    private var moving = false
    private var destination: String?

    private func resetOutput() {
        selfID = ""
        focus = nil
        outstanding = nil
        moving = false
        destination = nil
        output.clear()
    }

    private func failedControl() {
        Toast.shared.show("No se pudo completar la orden. Comprueba el dispositivo de salida.", symbol: "exclamationmark.triangle")
    }

    @discardableResult
    private func dispatch(_ action: String, to id: String, fields: [String: Any]) -> Bool {
        guard outstanding == nil, API.shared.profile.standalone, ready, let ws = socket,
              credential == API.shared.connectRequest()?.value(forHTTPHeaderField: "Authorization") else { return false }
        let messageID = UUID().uuidString
        var body = fields
        body["type"] = "command"; body["id"] = messageID; body["action"] = action; body["deviceId"] = id
        guard let data = try? JSONSerialization.data(withJSONObject: body), data.count <= 2 * 1024 * 1024 - 1024 else { return false }
        outstanding = messageID; output.busy = true
        Task { [weak self] in
            guard let self, self.socket === ws, self.outstanding == messageID else { return }
            do {
                try await ws.send(.string(String(decoding: data, as: UTF8.self)))
                try await Task.sleep(for: .seconds(7))
            } catch {}
            guard self.outstanding == messageID else { return }
            self.outstanding = nil; self.moving = false; self.destination = nil; self.output.busy = false
            self.failedControl()
        }
        return true
    }

    func control(_ action: String, position: Double? = nil) {
        guard let current = output.current else { return }
        var fields: [String: Any] = ["trackId": current.track]
        if let position { fields["position"] = min(current.duration, max(0, position)) }
        if !dispatch(action, to: current.device.id, fields: fields) { failedControl() }
    }

    func routeQueue(_ tracks: [Track], at index: Int, shuffled: Bool) -> Bool {
        if JamSession.shared.select(tracks, index, shuffled) { return true }
        guard let current = output.current else { return false }
        guard tracks.indices.contains(index) else { return true }
        let start = max(0, index - 999)
        let list = tracks.dropFirst(start).prefix(1000).map { track($0) }
        if !dispatch("playQueue", to: current.device.id, fields: ["queue": list, "index": index - start, "shuffle": shuffled]) {
            failedControl()
        }
        return true
    }

    func choose(_ id: String?) {
        guard JamSession.shared.room == nil, id != output.current?.device.id, outstanding == nil, ready, let ws = socket,
              credential == API.shared.connectRequest()?.value(forHTTPHeaderField: "Authorization") else { return }
        output.visible = false
        if let current = output.current {
            if dispatch("transfer", to: current.device.id, fields: ["trackId": current.track]) {
                moving = true; destination = id
            } else { failedControl() }
            return
        }
        let p = PlayerModel.shared
        guard let id, (1...1000).contains(p.order.count), p.order.indices.contains(p.pos) else { return }
        let fields: [String: Any] = ["queue": p.order.map { track(p.queue[$0]) }, "index": p.pos,
            "position": max(0, p.livePosition), "playing": p.isPlaying, "repeat": p.repeatMode.rawValue,
            "shuffle": p.shuffle, "handoff": true]
        p.pause()
        Task {
            do {
                try await send(["type": "state", "state": NSNull()], on: ws)
                guard socket === ws else { return }
                sentQueueRevision = ""
                if !dispatch("playQueue", to: id, fields: fields) { failedControl() }
            } catch { failedControl() }
        }
    }

    private func handleResult(_ m: [String: Any]) async {
        guard let id = m["id"] as? String, outstanding == id else { return }
        let transfer = moving, next = destination
        moving = false; destination = nil; outstanding = nil; output.busy = false
        guard m["ok"] as? Bool == true else { failedControl(); return }
        guard transfer else { return }
        guard var snapshot = m["snapshot"] as? [String: Any],
              let raw = snapshot["queue"] as? [[String: Any]], (1...1000).contains(raw.count),
              let index = snapshot["index"] as? Int, raw.indices.contains(index),
              let position = snapshot["position"] as? Double, position.isFinite, (0...86400).contains(position),
              let name = snapshot["repeat"] as? String, let mode = RepeatMode(rawValue: name) else { failedControl(); return }
        let shuffle = snapshot["shuffle"] as? Bool ?? false
        let playing = snapshot["playing"] as? Bool ?? true
        if let next {
            snapshot["handoff"] = true; snapshot["shuffle"] = shuffle; snapshot["playing"] = playing
            if !dispatch("playQueue", to: next, fields: snapshot) { failedControl() }
        } else {
            let tracks = raw.compactMap { decodeTrack($0) }
            guard tracks.count == raw.count else { failedControl(); return }
            output.receiving()
            PlayerModel.shared.playRemoteQueue(tracks, at: index, shuffled: shuffle, handoff: (position, playing, mode))
            await publish()
        }
    }

    private var socket: URLSessionWebSocketTask?
    private var receiveTask: Task<Void, Never>?
    private var inventoryTask: Task<Void, Never>?
    private var monitor: Task<Void, Never>?
    private var credential: String?
    private var ready = false
    private var busy = false
    private var retryAt = Date.distantPast
    private var backoff: Double = 2
    private var clockOffset: Double = 0
    private var lastPublish = Date.distantPast
    private var lastSignature = ""
    private var queueSignature = Data()
    private var queueRevision = ""
    private var sentQueueRevision = ""
    private var unmutedVolume: Double = 1
    private let session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.httpCookieStorage = nil; c.httpShouldSetCookies = false
        c.timeoutIntervalForRequest = 10
        return URLSession(configuration: c, delegate: NoServerRedirect(), delegateQueue: nil)
    }()

    func start() {
        guard monitor == nil else { return }
        monitor = Task { [weak self] in
            while !Task.isCancelled {
                await self?.update()
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }
    private func update() async {
        let p = PlayerModel.shared
        let request = API.shared.connectRequest()
        let allowed = (p.current != nil || API.shared.profile.standalone) && request != nil && (UIApplication.shared.applicationState == .active || p.isPlaying || busy)
        if !allowed || credential != request?.value(forHTTPHeaderField: "Authorization") { disconnect() }
        guard allowed, let request else { return }
        if socket == nil && Date() >= retryAt { connect(request) }
        let signature = "\(p.current?.id ?? ""):\(p.isPlaying):\(p.isBuffering):\(Int(p.duration))"
        // Queue edits made locally must reach the controller too.
        let q = output.current == nil && !p.pausedBookmark ? queueState() : nil
        if ready && (q != nil && queueRevision != sentQueueRevision || signature != lastSignature || Date().timeIntervalSince(lastPublish) >= 5) {
            lastSignature = signature
            await publish()
        }
    }
    private func connect(_ request: URLRequest) {
        let ws = session.webSocketTask(with: request)
        ws.maximumMessageSize = 2 * 1024 * 1024
        socket = ws; credential = request.value(forHTTPHeaderField: "Authorization")
        ws.resume()
        receiveTask = Task { [weak self] in
            guard let self else { return }
            do {
                var hello: [String: Any] = ["type": "hello", "version": 1, "role": "player", "platform": "ios", "deviceKey": DeviceId.value, "name": UIDevice.current.name, "capabilities": ["playQueue", "queueControl"]]
                if API.shared.profile.standalone {
                    hello["watchSources"] = true
                    hello["role"] = "both"
                    hello["includeIdle"] = true
                    hello["capabilities"] = ["playQueue", "queueControl", "idle", "handoff", "jam"]
                }
                try await send(hello, on: ws)
                while !Task.isCancelled && socket === ws {
                    let message = try await ws.receive()
                    guard socket === ws, credential == API.shared.connectRequest()?.value(forHTTPHeaderField: "Authorization") else { disconnect(); return }
                    let data: Data
                    switch message {
                    case .string(let s): data = Data(s.utf8)
                    case .data(let d): data = d
                    @unknown default: continue
                    }
                    guard let m = try JSONSerialization.jsonObject(with: data) as? [String: Any] else { continue }
                    if m["type"] as? String == "ready" {
                        clockOffset = (m["serverTime"] as? Double ?? Date().timeIntervalSince1970 * 1000) - Date().timeIntervalSince1970 * 1000
                        selfID = m["deviceId"] as? String ?? ""
                        ready = true; backoff = 2; sentQueueRevision = ""
                        JamSession.shared.attach(delta: clockOffset, supported: m["jam"] as? Bool == true)
                        await publish()
                    } else if m["type"] as? String == "jam" {
                        JamSession.shared.receive(m)
                    } else if m["type"] as? String == "devices", API.shared.profile.standalone, JamSession.shared.room == nil {
                        let local = output.current == nil
                        let wasShared = API.shared.profile.sharedPlayback
                        if let mode = m["playbackMode"] as? String { API.shared.updatePlaybackMode(mode) }
                        output.apply(m, selfID: selfID)
                        if API.shared.profile.sharedPlayback {
                            let next = m["activeDeviceId"] as? String ?? ""
                            if !wasShared { PlayerModel.shared.forgetDeviceQueue() }
                            if focus != next || !wasShared {
                                focus = next
                                if next.isEmpty && !moving && !busy { PlayerModel.shared.restoreSharedPlayback() }
                                else { PlayerModel.shared.cancelPlaybackRestore() }
                            }
                        } else { focus = nil }
                        if local && output.current != nil {
                            PlayerModel.shared.pause()
                            if API.shared.profile.sharedPlayback { PlayerModel.shared.stop() }
                            await publish()
                        }
                    } else if m["type"] as? String == "result" {
                        await handleResult(m)
                    } else if m["type"] as? String == "sourcesChanged", API.shared.profile.standalone {
                        refreshSources(on: ws)
                    } else if m["type"] as? String == "command" { await command(m, on: ws) }
                }
            } catch {
                if socket === ws {
                    JamSession.shared.detach(retry: ws.closeCode.rawValue != 4001)
                    resetOutput()
                    socket = nil; ready = false
                    retryAt = Date().addingTimeInterval(backoff + Double.random(in: 0...1))
                    backoff = min(backoff * 2, 30)
                    ws.cancel(with: .goingAway, reason: nil)
                    // Sesión caducada o revocada (el servidor cierra con 4001): se pide entrar otra vez y se deja de reconectar. Otros cortes (1012…) reintentan con espera progresiva
                    if await API.shared.checkSession() == .invalid { Router.shared.sessionExpired = true }
                }
            }
        }
    }
    private func refreshSources(on ws: URLSessionWebSocketTask) {
        inventoryTask?.cancel()
        inventoryTask = Task { [weak self] in
            guard let inventory = try? await API.shared.sources(), !Task.isCancelled,
                  let self, self.socket === ws,
                  self.credential == API.shared.connectRequest()?.value(forHTTPHeaderField: "Authorization") else { return }
            OfflineCopies.shared.inventory(inventory, account: Settings.shared.profileKey)
            if !API.shared.source.isEmpty && inventory.items[API.shared.source] == nil { API.shared.source = "" }
            API.shared.invalidateSources()
            Settings.shared.catalogRevision += 1
        }
    }
    func sendJam(_ body:[String:Any]) {
        guard ready, let ws=socket,credential==API.shared.connectRequest()?.value(forHTTPHeaderField:"Authorization") else {return}
        Task {
            guard socket===ws else {return}
            do {try await send(body,on:ws)}
            catch {if socket===ws {JamSession.shared.failure("Se ha perdido la conexión de la sala.")}}
        }
    }
    func track(_ t: Track) -> [String: Any] {
        ["id": t.id, "title": t.title, "artist": t.artist, "album": t.album, "artistId": t.artistId, "explicit":t.explicit,
         "albumId": t.albumId, "coverUrl": t.coverUrl, "duration": t.duration.isFinite ? max(0, t.duration) : 0]
    }
    private func queueState() -> [String: Any]? {
        let p = PlayerModel.shared
        guard (1...1000).contains(p.order.count), p.order.indices.contains(p.pos) else { return nil }
        let tracks = p.order.map { track(p.queue[$0]) }
        let signature: [String: Any] = ["queue": tracks, "index": p.pos, "shuffle": p.shuffle, "repeat": p.repeatMode.rawValue]
        guard let bytes = try? JSONSerialization.data(withJSONObject: signature, options: [.sortedKeys]) else { return nil }
        if bytes != queueSignature { queueSignature = bytes; queueRevision = UUID().uuidString }
        return ["queue": tracks, "queueRevision": queueRevision, "queueIndex": p.pos, "shuffle": p.shuffle,
                "repeat": p.repeatMode.rawValue, "volume": p.remoteVolume, "muted": p.remoteVolume == 0]
    }
    func decodeTrack(_ t: [String: Any]) -> Track? {
        guard let id = t["id"] as? String, id.range(of: "^[a-z][a-z0-9_-]{0,31}:[A-Za-z0-9_-]{1,128}$", options: .regularExpression) != nil else { return nil }
        let duration = t["duration"] as? Double ?? 0
        guard duration.isFinite, duration >= 0, duration <= 86400 else { return nil }
        var result=Track(id: id, title: t["title"] as? String ?? "", duration: duration,
            artist: t["artist"] as? String ?? "", artistId: t["artistId"] as? String ?? "",
            albumId: t["albumId"] as? String ?? "", album: t["album"] as? String ?? "", coverUrl: t["coverUrl"] as? String ?? "")
        result.explicit=t["explicit"] as? Bool == true
        return result
    }
    private func editQueue(_ m: [String: Any]) async -> Bool {
        let p = PlayerModel.shared
        guard queueState() != nil, m["queueRevision"] as? String == queueRevision else { return false }
        switch m["operation"] as? String {
        case "append", "next":
            guard p.order.count < 1000, let raw = m["track"] as? [String: Any], let t = decodeTrack(raw) else { return false }
            if m["operation"] as? String == "next" { p.addNext(t) } else { p.addToQueue(t) }
        case "remove":
            guard let from = m["from"] as? Int, from > p.pos, p.order.indices.contains(from) else { return false }
            p.removeUpcoming(at: from)
        case "move":
            guard let from = m["from"] as? Int, let to = m["to"] as? Int, from > p.pos, to > p.pos,
                  p.order.indices.contains(from), p.order.indices.contains(to) else { return false }
            let a = from - p.pos - 1, b = to - p.pos - 1
            p.moveUpcoming(from: IndexSet(integer: a), to: b > a ? b + 1 : b)
        case "clear": p.clearUpcoming()
        case "jump":
            guard let from = m["from"] as? Int, p.order.indices.contains(from) else { return false }
            p.jump(to: from)
            await settle { p.pos == from }
            guard p.pos == from else { return false }
        case "shuffle":
            guard let value = m["value"] as? Bool else { return false }
            if p.shuffle != value { p.toggleShuffle() }
        case "repeat":
            guard let value = m["value"] as? String, RepeatMode(rawValue: value) != nil else { return false }
            for _ in 0..<3 where p.repeatMode.rawValue != value { p.cycleRepeat() }
        case "volume":
            guard let value = m["value"] as? Double, value.isFinite, (0...1).contains(value) else { return false }
            if value > 0 { unmutedVolume = value } else if p.remoteVolume > 0 { unmutedVolume = p.remoteVolume }
            p.setRemoteVolume(value)
        case "mute":
            guard let value = m["value"] as? Bool else { return false }
            if value { if p.remoteVolume > 0 { unmutedVolume = p.remoteVolume }; p.setRemoteVolume(0) }
            else { p.setRemoteVolume(unmutedVolume) }
        default: return false
        }
        return true
    }
    private func publish() async {
        guard ready, let ws = socket, credential == API.shared.connectRequest()?.value(forHTTPHeaderField: "Authorization") else { return }
        let p = PlayerModel.shared
        var state: Any
        if output.current == nil, !p.pausedBookmark, let t = p.current {
            state = ["track": track(t), "position": max(0, p.livePosition), "duration": max(0, p.duration > 0 ? p.duration : t.duration),
                     "playing": p.isPlaying, "buffering": p.isBuffering, "canNext": !p.upcoming.isEmpty]
        } else { state = NSNull() }
        let q = output.current == nil && !p.pausedBookmark ? queueState() : nil
        if var fields = state as? [String: Any], let q {
            for (key, value) in q where key != "queue" || sentQueueRevision != queueRevision { fields[key] = value }
            state = fields
        }
        do {
            try await send(["type": "state", "state": state], on: ws)
            if socket === ws { sentQueueRevision = q?["queueRevision"] as? String ?? "" }
            lastPublish = Date()
        } catch { /* The receive loop reconnects; a new socket republishes the full queue. */ }
    }
    private func command(_ m: [String: Any], on ws: URLSessionWebSocketTask) async {
        guard let id = m["id"] as? String else { return }
        let p = PlayerModel.shared
        var ack: [String: Any] = ["type": "ack", "id": id, "ok": false]
        let action = m["action"] as? String
        guard JamSession.shared.room == nil, let expires = m["expiresAt"] as? Double, expires > Date().timeIntervalSince1970 * 1000 + clockOffset else { try? await send(ack, on: ws); return }
        if action != "playQueue" {
            guard let trackId = m["trackId"] as? String, trackId == p.current?.id else { try? await send(ack, on: ws); return }
        }
        busy = true
        defer { busy = false }
        PlaybackLog.shared.log("control remoto: \(action ?? "?")")
        switch action {
        case "queueEdit":
            guard await editQueue(m) else { await publish(); try? await send(ack, on: ws); return }
        case "playQueue":
            guard let raw = m["queue"] as? [[String: Any]], (1...1000).contains(raw.count),
                  let index = m["index"] as? Int, raw.indices.contains(index), let shuffle = m["shuffle"] as? Bool else { try? await send(ack, on: ws); return }
            var tracks: [Track] = []
            for t in raw {
                guard let id = t["id"] as? String, id.range(of: "^[a-z][a-z0-9_-]{0,31}:[A-Za-z0-9_-]{1,128}$", options: .regularExpression) != nil else { try? await send(ack, on: ws); return }
                let duration = t["duration"] as? Double ?? 0
                guard duration.isFinite, duration >= 0, duration <= 86400 else { try? await send(ack, on: ws); return }
                tracks.append(Track(id: id, title: t["title"] as? String ?? "", duration: duration,
                    artist: t["artist"] as? String ?? "", artistId: t["artistId"] as? String ?? "",
                    albumId: t["albumId"] as? String ?? "", album: t["album"] as? String ?? "", coverUrl: t["coverUrl"] as? String ?? ""))
            }
            output.receiving()
            if API.shared.profile.standalone, m["handoff"] as? Bool == true {
                guard let position = m["position"] as? Double, position.isFinite, (0...86400).contains(position),
                      let playing = m["playing"] as? Bool, let value = m["repeat"] as? String,
                      let mode = RepeatMode(rawValue: value) else { try? await send(ack, on: ws); return }
                p.playRemoteQueue(tracks, at: index, shuffled: shuffle, handoff: (position, playing, mode))
                if playing { await settle { p.isPlaying } }
            } else {
                p.playRemoteQueue(tracks, at: index, shuffled: shuffle)
            }
        case "play":
            p.resume()
            await settle { p.isPlaying }
        case "pause": p.pause()
        case "next":
            guard !p.upcoming.isEmpty else { try? await send(ack, on: ws); return }
            let before = p.current?.id
            p.next(cause: "control remoto: siguiente")
            await settle { p.current?.id != before }
        case "previous":
            let before = p.current?.id, restart = p.position > 3 || p.pos <= 0
            p.previous(cause: "control remoto: anterior")
            if !restart { await settle { p.current?.id != before } }
        case "seek":
            guard let position = m["position"] as? Double, position.isFinite, position >= 0, position <= max(p.duration, p.current?.duration ?? 0) else { try? await send(ack, on: ws); return }
            await p.seekSettled(to: position)
        case "transfer":
            guard p.order.count <= 1000, p.order.indices.contains(p.pos) else { try? await send(ack, on: ws); return }
            let position = max(0, p.livePosition)
            let playing = p.isPlaying
            p.pause()
            var snapshot: [String: Any] = ["queue": p.order.map { track(p.queue[$0]) }, "index": p.pos,
                                           "position": position, "repeat": p.repeatMode.rawValue]
            if API.shared.profile.standalone {
                snapshot["playing"] = playing
                snapshot["shuffle"] = p.shuffle
            }
            ack["snapshot"] = snapshot
        default: try? await send(ack, on: ws); return
        }
        guard socket === ws, credential == API.shared.connectRequest()?.value(forHTTPHeaderField: "Authorization"),
              expires > Date().timeIntervalSince1970 * 1000 + clockOffset else { return }
        await publish()
        ack["ok"] = true
        try? await send(ack, on: ws)
    }
    /// El reproductor aplica algunos cambios un instante después (avance al siguiente item, estado de reproducción por KVO):
    /// se espera hasta 1 s a que se vean para publicar el estado nuevo antes de confirmar, como pide el contrato.
    private func settle(_ done: () -> Bool) async {
        for _ in 0..<20 where !done() { try? await Task.sleep(for: .milliseconds(50)) }
    }
    private func send(_ data: [String: Any], on ws: URLSessionWebSocketTask) async throws {
        let bytes = try JSONSerialization.data(withJSONObject: data)
        try await ws.send(.string(String(decoding: bytes, as: UTF8.self)))
    }
    private func disconnect() {
        if JamSession.shared.online || credential != nil { JamSession.shared.detach() }
        if socket != nil || credential != nil { resetOutput() }
        inventoryTask?.cancel()
        inventoryTask = nil
        let ws = socket; socket = nil; ready = false; credential = nil
        receiveTask?.cancel(); receiveTask = nil
        ws?.cancel(with: .normalClosure, reason: nil)
    }
}
