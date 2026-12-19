import Foundation
import Synchronization
import SwiftUI

/// Las carátulas llegan en resolución original (cientos de KB). Para miniaturas se pide a la CDN una versión del tamaño
/// necesario (Amazon: `._SL<px>_`, Deezer: `<px>x<px>`, Apple: `<px>x<px>bb`). px <= 0 = original.
func thumbURL(_ url: String, px: Int) -> String {
    let profile = API.shared.profile
    if profile.standalone {
        if let own = profile.artwork(url) { return own.absoluteString }
        // Póster de carátula animada u otro medio del nodo con ruta `/api/v1/`: al origen del servidor (lleva su sesión)
        if url.hasPrefix("/api/v1/"), let own = profile.mediaURL(url), profile.accepts(own) { return own.absoluteString }
        // Imágenes públicas externas (p. ej. retratos de artistas de Amazon guardados en una biblioteca antigua):
        // se cargan directamente, sin credenciales. El token solo se envía al servidor.
        if let link = URL(string: url), link.scheme == "https", let host = link.host,
           host != URL(string: profile.origin)?.host { return link.absoluteString }
        return ""
    }
    // Algunas portadas del catálogo (p. ej. playlists de artista) llegan como ruta del servidor, sin origen: la web las resuelve
    // contra el suyo; aquí, contra el multimedia (públicas, también se sirven en el de la API)
    if url.hasPrefix("/") { return thumbURL(API.mediaOrigin + url, px: px) }
    if px <= 0 { return url }
    // Cada imagen lo pide en cada render (y las expresiones regulares se compilan en cada llamada): se recuerda
    let key = "\(px)|\(url)"
    if let hit = thumbMemo.withLock({ $0[key] }) { return hit }
    let r = makeThumbURL(url, px: px)
    thumbMemo.withLock { if $0.count > 4000 { $0.removeAll() }; $0[key] = r }
    return r
}
private let thumbMemo = Mutex<[String: String]>([:])

private func makeThumbURL(_ url: String, px: Int) -> String {
    if let r = url.range(of: #"^(https://m\.media-amazon\.com/images/I/[^./]+)\.(jpg|png)$"#, options: .regularExpression) {
        let s = String(url[r]); let dot = s.lastIndex(of: ".")!
        return "\(s[..<dot])._SL\(px)_\(s[dot...])"
    }
    if url.contains("mzstatic.com"), let r = url.range(of: #"\d+x\d+(bb|ac|cc|sr)\.(jpg|png)$"#, options: .regularExpression) {
        let ext = url.hasSuffix(".png") ? "png" : "jpg"
        let kind = url[r].dropLast(ext.count + 1).suffix(2)
        return String(url[..<r.lowerBound]) + "\(px)x\(px)\(kind).\(ext)"
    }
    if url.contains("dzcdn.net"), url.contains("1000x1000") {
        let d = px <= 250 ? 250 : (px <= 500 ? 500 : 1000)
        return url.replacingOccurrences(of: "1000x1000", with: "\(d)x\(d)")
    }
    return url
}

func formatTime(_ s: Double) -> String {
    guard s.isFinite, s > 0 else { return "0:00" }
    let t = Int(s.rounded()); return "\(t / 60):" + String(format: "%02d", t % 60)
}

func seedGradient(_ seed: String) -> LinearGradient {
    var h = 0; for c in seed.unicodeScalars { h = (h &* 31 &+ Int(c.value)) % 360 }
    let a = Color(hue: Double(h) / 360, saturation: 0.45, brightness: 0.75)
    let b = Color(hue: Double((h + 40) % 360) / 360, saturation: 0.5, brightness: 0.5)
    return LinearGradient(colors: [a, b], startPoint: .topLeading, endPoint: .bottomTrailing)
}

/// Precarga las carátulas que se van a ver (quedan decodificadas en la caché de `ImageStore`).
enum ImageWarmer {
    static func warm(_ urls: [String], px: Int = 500, limit: Int = 14) { ImageStore.shared.prefetch(urls, px: px, limit: limit) }
}

/// Los títulos llegan con «[Explicit]» en el texto: se quita y se muestra la insignia de contenido explícito.
private let explicitRegex = try! NSRegularExpression(pattern: #"\s*[\[\(]\s*explicit(?:\s+version)?\s*[\]\)]"#, options: .caseInsensitive)

func splitExplicit(_ title: String) -> (clean: String, explicit: Bool) {
    let ns = title as NSString, all = NSRange(location: 0, length: ns.length)
    guard explicitRegex.firstMatch(in: title, range: all) != nil else { return (title, false) }
    let clean = explicitRegex.stringByReplacingMatches(in: title, range: all, withTemplate: "").trimmingCharacters(in: .whitespaces)
    return (clean, true)
}

/// Título con la insignia «E» (contenido explícito) en lugar del texto «[Explicit]».
func titleText(_ title: String) -> Text {
    let (clean, explicit) = splitExplicit(title)
    guard explicit else { return Text(clean) }
    return Text("\(clean) \(Text(Image(systemName: "e.square.fill")).font(.footnote).foregroundColor(.secondary))")
}

/// «1 h 12 min» / «48 minutos» a partir de segundos.
func formatTotal(_ seconds: Double) -> String {
    let m = Int((seconds / 60).rounded())
    if m >= 60 { return "\(m / 60) h \(m % 60) min" }
    return m == 1 ? "1 minuto" : "\(m) minutos"
}

/// Evaluaciones de `body` por vista (solo depuración, con -DebugBodies): cada 5 s imprime las que se recalcularon.
enum BodyCount {
    #if DEBUG
    nonisolated(unsafe) private static var counts: [String: Int] = [:]
    nonisolated(unsafe) private static var started = false
    @MainActor static func hit(_ name: String) {
        guard DebugHarness.flag("-DebugBodies") else { return }
        counts[name, default: 0] += 1
        if !started {
            started = true
            Task { @MainActor in
                while true {
                    try? await Task.sleep(for: .seconds(5))
                    let r = Router.shared
                    let place = r.showPlayer ? "reproductor" : "\(r.tab)/\(r.depth(r.tab))"
                    let line = counts.sorted { $0.value > $1.value }.map { "\($0.key) \($0.value)" }.joined(separator: ", ")
                    DebugHarness.fileLog("[cuerpos] 5 s en \(place): " + (line.isEmpty ? "ninguno" : line))
                    counts.removeAll()
                }
            }
        }
    }
    #else
    @inline(__always) static func hit(_ name: String) {}
    #endif
}
