import Foundation
import Observation

/// An authenticated node's current remote output. An empty or multiple-mode
/// list never starts local audio and is never persisted between accounts.
@MainActor @Observable
final class ConnectOutput {
    static let shared = ConnectOutput()

    struct Target: Identifiable, Equatable {
        let id: String
        let name: String
    }
    struct Sample {
        let device: Target
        let track: String
        let title: String
        let artist: String
        let position: Double
        let duration: Double
        let playing: Bool
        let buffering: Bool
        let canNext: Bool
        let sampledAt: TimeInterval
        func progress(at time: TimeInterval = ProcessInfo.processInfo.systemUptime) -> Double {
            let elapsed = playing && !buffering ? max(0, min(20, time - sampledAt)) : 0
            return duration > 0 ? min(duration, position + elapsed) : position + elapsed
        }
    }

    private(set) var current: Sample?
    private(set) var targets = [Target]()
    var busy = false
    var visible = false

    func clear() {
        current = nil
        targets = []
        busy = false
        visible = false
    }
    func receiving() { current = nil }

    func apply(_ message: [String: Any], selfID: String, uptime: Double = ProcessInfo.processInfo.systemUptime) {
        guard message["playbackMode"] as? String == "single",
              let items = message["items"] as? [[String: Any]] else { clear(); return }
        let active = message["activeDeviceId"] as? String
        var sample: Sample?
        var outputs = [Target]()
        for item in items {
            guard let id = item["id"] as? String, id != selfID, !id.isEmpty else { continue }
            let target = Target(id: id, name: item["name"] as? String ?? "DuoMusic")
            if (item["capabilities"] as? [String])?.contains("handoff") == true { outputs.append(target) }
            guard active == id, let state = item["state"] as? [String: Any],
                  let song = state["track"] as? [String: Any], let track = song["id"] as? String,
                  let position = state["position"] as? Double, position.isFinite, position >= 0,
                  let duration = state["duration"] as? Double, duration.isFinite, duration >= 0 else { continue }
            let timestamp = message["serverTime"] as? Double ?? 0
            let age = max(0, min(20, (timestamp - (state["updatedAt"] as? Double ?? timestamp)) / 1000))
            sample = Sample(device: target, track: track, title: song["title"] as? String ?? "",
                artist: song["artist"] as? String ?? "", position: position, duration: duration,
                playing: state["playing"] as? Bool == true, buffering: state["buffering"] as? Bool == true,
                canNext: state["canNext"] as? Bool == true, sampledAt: uptime - age)
        }
        if targets != outputs { targets = outputs }
        if current != nil || sample != nil { current = sample }
        if current == nil && targets.isEmpty && !busy { visible = false }
    }
}
