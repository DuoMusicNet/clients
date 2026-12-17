import MetricKit
import UIKit

/// Detecta y deja anotado en el registro (Ajustes → Registro de reproducción → Enviar) por qué se cerró la app:
/// - al abrir, si la sesión anterior terminó en primer plano (o sonando en segundo) sin un cierre normal: se anota la última
///   instantánea (memoria, pista, calidad, posición), tomada cada 5 s;
/// - ya NO apaga nada por su cuenta: un «cierre anómalo» también es instalar una versión nueva o cerrar la app desde el
///   multitarea mientras suena, y apagaba la carátula animada de la pantalla de bloqueo sin motivo;
/// - MetricKit entrega, al día siguiente como mucho, los informes de crash (excepción, señal, motivo y pila de la hebra) y de bloqueos.
final class CrashWatch: NSObject, MXMetricManagerSubscriber, @unchecked Sendable {
    static let shared = CrashWatch()
    private let d = UserDefaults.standard
    private var timer: Timer?
    private let key = "cw.last"

    @MainActor func start() {
        if let s = d.dictionary(forKey: key) {
            let phase = s["phase"] as? String ?? "?"
            let playing = s["playing"] as? Bool ?? false
            if phase == "active" || (phase == "background" && playing) {
                let ago = Int(Date().timeIntervalSince1970 - (s["t"] as? Double ?? 0))
                log("⚠︎ la sesión anterior terminó sin cierre normal (\(phase == "active" ? "en primer plano" : "sonando en segundo plano")): "
                    + "memoria \(s["mb"] as? Int ?? 0) MB, «\(s["title"] as? String ?? "—")» a los \(s["pos"] as? Int ?? 0) s, \(s["stream"] as? String ?? "?"), "
                    + "ajuste \(s["quality"] as? String ?? "?"), carátula animada \((s["motion"] as? Bool) == true ? "sí" : "no")"
                    + "\((s["lockAnim"] as? Bool) == true ? " (también en bloqueo)" : ""), última señal hace \(ago) s")
            }
        }
        MXMetricManager.shared.add(self)
        let nc = NotificationCenter.default
        nc.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.snapshot("active"); self?.startTimer() }
        }
        nc.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.timer?.invalidate(); self?.snapshot("background") }
        }
        nc.addObserver(forName: UIApplication.didReceiveMemoryWarningNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.log("⚠︎ aviso de memoria del sistema (\(Self.footprintMB()) MB)"); self?.snapshot("active") }
        }
        snapshot("active"); startTimer()
    }

    @MainActor private func startTimer() {
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 5, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.snapshot("active") } }
    }

    /// Escribir el diccionario en UserDefaults costaba 0,4–4,5 ms en el hilo principal cada 5 s (mediana 2,6 ms, medido):
    /// los datos se toman aquí y la escritura va en una cola aparte, en orden.
    private let io = DispatchQueue(label: "crashwatch.io", qos: .utility)

    @MainActor private func snapshot(_ phase: String) {
        let p = PlayerModel.shared, s = Settings.shared
        let snap: [String: Any] = [
            "phase": phase, "t": Date().timeIntervalSince1970, "mb": Self.footprintMB(), "playing": p.isPlaying,
            "title": p.current?.title ?? "", "pos": Int(p.position),
            "stream": p.streamInfo.map { "\($0.codec) \($0.bitrate) kbps" } ?? "?",
            "quality": s.audioSummary(),
            "motion": p.motion != nil, "lockAnim": p.lockScreenMotionActive,
        ]
        let d = d, key = key, plist = snap as NSDictionary
        io.async { d.set(plist, forKey: key) }
    }

    static func footprintMB() -> Int {
        var info = task_vm_info_data_t(); var n = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
        let r = withUnsafeMutablePointer(to: &info) { $0.withMemoryRebound(to: integer_t.self, capacity: 1) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &n) } }
        return r == KERN_SUCCESS ? Int(info.phys_footprint >> 20) : 0
    }

    private func log(_ s: String) { Task { @MainActor in PlaybackLog.shared.log(s) } }

    // MARK: - MetricKit

    func didReceive(_ payloads: [MXDiagnosticPayload]) {
        for p in payloads {
            for c in p.crashDiagnostics ?? [] {
                log("💥 CRASH (\(c.applicationVersion)): excepción \(c.exceptionType?.intValue ?? 0)/\(c.exceptionCode?.intValue ?? 0), señal \(c.signal?.intValue ?? 0), motivo «\(c.terminationReason ?? "—")»")
                log("   pila: " + Self.frames(c.callStackTree).joined(separator: " ← "))
            }
            for h in p.hangDiagnostics ?? [] { log("🐢 BLOQUEO de \(Int(h.hangDuration.converted(to: .seconds).value)) s (\(h.applicationVersion)): " + Self.frames(h.callStackTree).prefix(6).joined(separator: " ← ")) }
            for c in p.cpuExceptionDiagnostics ?? [] { log("🔥 CPU excesiva: \(Int(c.totalCPUTime.converted(to: .seconds).value)) s de CPU en \(Int(c.totalSampledTime.converted(to: .seconds).value)) s") }
        }
    }

    func didReceive(_ payloads: [MXMetricPayload]) {
        for p in payloads {
            if let m = p.memoryMetrics { log("memoria (día): pico \(Int(m.peakMemoryUsage.converted(to: .megabytes).value)) MB, media suspendida \(Int(m.averageSuspendedMemory.averageMeasurement.converted(to: .megabytes).value)) MB") }
            if let e = p.applicationExitMetrics {
                let bg = e.backgroundExitData, fg = e.foregroundExitData
                log("cierres (día): primer plano — normal \(fg.cumulativeNormalAppExitCount), memoria \(fg.cumulativeMemoryResourceLimitExitCount), bloqueo \(fg.cumulativeAppWatchdogExitCount), fallo \(fg.cumulativeAbnormalExitCount) · segundo plano — memoria \(bg.cumulativeMemoryPressureExitCount + bg.cumulativeMemoryResourceLimitExitCount), watchdog \(bg.cumulativeAppWatchdogExitCount), fallo \(bg.cumulativeAbnormalExitCount), CPU \(bg.cumulativeCPUResourceLimitExitCount)")
            }
        }
    }

    /// Cadena principal de la hebra que falló (binario + desplazamiento, sin símbolos: se simbolizan con el dSYM de esa compilación).
    private static func frames(_ tree: MXCallStackTree) -> [String] {
        guard let root = (try? JSONSerialization.jsonObject(with: tree.jsonRepresentation())) as? [String: Any],
              let stacks = root["callStacks"] as? [[String: Any]],
              let stack = stacks.first(where: { ($0["threadAttributed"] as? Bool) == true }) ?? stacks.first,
              var node = (stack["callStackRootFrames"] as? [[String: Any]])?.first else { return [] }
        var out: [String] = []
        for _ in 0..<40 {
            out.append("\(node["binaryName"] as? String ?? "?")+\(node["offsetIntoBinaryTextSegment"] as? Int ?? 0)")
            guard let next = (node["subFrames"] as? [[String: Any]])?.first else { break }
            node = next
        }
        return out.reversed().prefix(14).map { $0 }
    }
}
