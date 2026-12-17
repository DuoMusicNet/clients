import Foundation
import Observation

/// Registro de eventos de reproducción (últimos 400), persistido en disco. Sirve para diagnosticar saltos de pista
/// inesperados: cada cambio de pista queda anotado con su causa (fin natural, usuario, mando remoto, error…).
@MainActor @Observable
final class PlaybackLog {
    static let shared = PlaybackLog()
    private(set) var lines: [String] = []
    private let url: URL = {
        let d = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        return d.appendingPathComponent("playback.log")
    }()
    private let fmt: DateFormatter = { let f = DateFormatter(); f.dateFormat = "dd/MM HH:mm:ss"; return f }()
    private let io = DispatchQueue(label: "playback.log.io")

    private init() {
        if let s = try? String(contentsOf: url, encoding: .utf8) { lines = s.split(separator: "\n").map(String.init).suffix(400).map { $0 }; if s.count > 200_000 { save() } }
    }

    /// Desde cualquier hebra (p. ej. la caché de canciones).
    nonisolated static func logAsync(_ msg: String) { Task { @MainActor in PlaybackLog.shared.log(msg) } }

    func log(_ msg: String) {
        let line = "\(fmt.string(from: Date()))  \(msg)"
        lines.append(line)
        if lines.count > 400 { lines.removeFirst(lines.count - 400) }
        #if DEBUG
        print("[registro]", msg)
        #endif
        // Se añade al disco al momento (no con retardo): si la app se cierra de golpe, las últimas líneas son justo las que importan
        let url = url, data = Data((line + "\n").utf8)
        io.async {
            if let h = try? FileHandle(forWritingTo: url) { defer { try? h.close() }; _ = try? h.seekToEnd(); try? h.write(contentsOf: data) }
            else { try? data.write(to: url) }
        }
    }

    func clear() { lines = []; save() }
    func save() { let text = lines.joined(separator: "\n") + (lines.isEmpty ? "" : "\n"), url = url; io.async { try? text.write(to: url, atomically: true, encoding: .utf8) } }
    var text: String { lines.joined(separator: "\n") }
}
