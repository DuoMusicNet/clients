import Foundation

/// Canciones ya escuchadas guardadas enteras en disco, hasta 1 GB (se borra primero lo que lleva más tiempo sin sonar).
/// Con HLS los segmentos van directos del servidor a AVPlayer y la app no puede quedarse con esos bytes: la copia se descarga
/// aparte, en segundo plano, cuando la pista lleva 30 s sonando y el audio ya no necesita la red (Wi‑Fi y datos móviles).
/// Al volver a sonar, si hay copia con el mismo audio espacial (o estéreo) y calidad igual o mejor que la pedida, AVPlayer lee
/// el fichero local: arranque y saltos al momento, sin red. Solo se guardan copias completas y descifradas.
final class SongCache: @unchecked Sendable {
    static let shared = SongCache()
    static let limit: Int64 = 1 << 30

    struct Stored: Codable { var codec: String; var bitrate: Int; var level: String? }
    private struct Entry: Codable {
        var id: String; var quality: String; var spatial: String?
        var file: String; var bytes: Int64; var lastUsed: Double; var info: Stored
    }

    private let lock = NSLock()
    private var index: [String: Entry] = [:]       // clave: id|calidad|espacial
    private var downloading = Set<String>()
    private let io = DispatchQueue(label: "song.cache", qos: .utility)
    private let dir: URL = {
        let d = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("songs", isDirectory: true)
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        return d
    }()
    private var indexURL: URL { dir.appendingPathComponent("index.json") }

    private init() {
        if let d = try? Data(contentsOf: indexURL), let i = try? JSONDecoder().decode([String: Entry].self, from: d) {
            index = i.filter { FileManager.default.fileExists(atPath: dir.appendingPathComponent($0.value.file).path) }
        }
    }

    private static let rank = ["128": 1, "192": 2, "320": 3, "original": 4]
    private static func key(_ id: String, _ q: String, _ s: String?) -> String { "\(id)|\(q)|\(s ?? "-")" }

    /// Calidad y audio espacial de una URL de `/audio` (los de `API.audioURL`).
    private static func variant(_ url: URL) -> (quality: String, spatial: String?)? {
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        guard let q = items.first(where: { $0.name == "quality" })?.value else { return nil }
        return (q, items.first(where: { $0.name == "spatial" })?.value)
    }

    /// Copia local para reproducir `id` con esta calidad y audio espacial, y lo que se sabe de ella (códec, bitrate, nivel).
    func lookup(id: String, quality: String, spatial: String?) -> (file: URL, info: StreamInfo)? {
        let want = Self.rank[quality] ?? 0
        let hit: Entry? = lock.withLock {
            let e = index.values.filter { $0.id == id && $0.spatial == spatial && (Self.rank[$0.quality] ?? 0) >= want }
                .max { (Self.rank[$0.quality] ?? 0) < (Self.rank[$1.quality] ?? 0) }
            if let e { index[Self.key(e.id, e.quality, e.spatial)]?.lastUsed = Date().timeIntervalSince1970 }
            return e
        }
        guard let hit else { return nil }
        let file = dir.appendingPathComponent(hit.file)
        guard FileManager.default.fileExists(atPath: file.path) else { remove(id: id); return nil }
        save()
        let i = hit.info
        return (file, StreamInfo(codec: i.codec, bitrate: i.bitrate, atmos: i.codec == "ec-3", decrypted: true, level: i.level, requested: nil, available: []))
    }

    func has(id: String, url: URL) -> Bool {
        guard let v = Self.variant(url) else { return false }
        return lookup(id: id, quality: v.quality, spatial: v.spatial) != nil
    }

    /// Descarga y guarda la pista que se ha escuchado (si no hay ya una copia igual o mejor). En segundo plano.
    func store(id: String, url: URL, title: String) {
        // Avoid downloading a self-hosted stream twice. Use AVPlayer's current buffer.
        guard API.shared.profile.hosted else { return }
        guard let v = Self.variant(url), !has(id: id, url: url) else { return }
        let k = Self.key(id, v.quality, v.spatial)
        guard lock.withLock({ downloading.insert(k).inserted }) else { return }
        Task.detached(priority: .background) { [self] in
            defer { lock.withLock { _ = downloading.remove(k) } }
            do {
                var r = URLRequest(url: url); r.cachePolicy = .reloadIgnoringLocalCacheData
                let active = try API.shared.protectedSession(for: url)
                let (tmp, resp) = try await active.download(for: r)
                guard active === API.shared.session else { try? FileManager.default.removeItem(at: tmp); return }
                guard let h = resp as? HTTPURLResponse, h.statusCode == 200, let info = StreamInfo(headers: h), info.decrypted else {
                    try? FileManager.default.removeItem(at: tmp)
                    PlaybackLog.logAsync("caché: «\(title)» no se guarda (respuesta no completa o cifrada)")
                    return
                }
                let bytes = (try? FileManager.default.attributesOfItem(atPath: tmp.path)[.size] as? Int64) ?? 0
                guard bytes > 64 << 10 else { try? FileManager.default.removeItem(at: tmp); return }
                let name = id.replacingOccurrences(of: ":", with: "_") + "-\(v.quality)-\(v.spatial ?? "st").mp4"
                let dest = dir.appendingPathComponent(name)
                // La carpeta puede no estar: «Borrar caché» y el cierre de sesión la quitan y la crean de nuevo en segundo plano
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                try? FileManager.default.removeItem(at: dest)
                try FileManager.default.moveItem(at: tmp, to: dest)
                let stale: [Entry] = lock.withLock {
                    // Las copias peores de la misma pista y variante espacial sobran
                    let worse = index.values.filter { $0.id == id && $0.spatial == v.spatial && (Self.rank[$0.quality] ?? 0) < (Self.rank[v.quality] ?? 0) }
                    for e in worse { index[Self.key(e.id, e.quality, e.spatial)] = nil }
                    index[k] = Entry(id: id, quality: v.quality, spatial: v.spatial, file: name, bytes: bytes,
                                     lastUsed: Date().timeIntervalSince1970, info: Stored(codec: info.codec, bitrate: info.bitrate, level: info.level))
                    return worse + evict()
                }
                for e in stale where e.file != name { try? FileManager.default.removeItem(at: dir.appendingPathComponent(e.file)) }
                save()
                PlaybackLog.logAsync("caché: «\(title)» guardada (\(bytes >> 20) MB, \(v.quality)\(v.spatial.map { " Atmos \($0)" } ?? "")); total \(totalBytes() >> 20) MB")
            } catch {
                PlaybackLog.logAsync("caché: «\(title)» no se pudo descargar (\(error.localizedDescription))")
            }
        }
    }

    /// Por encima del límite quita las menos usadas recientemente (con el candado tomado). Devuelve las quitadas.
    private func evict() -> [Entry] {
        var total = index.values.reduce(0) { $0 + $1.bytes }
        var out: [Entry] = []
        for e in index.values.sorted(by: { $0.lastUsed < $1.lastUsed }) where total > Self.limit {
            index[Self.key(e.id, e.quality, e.spatial)] = nil; total -= e.bytes; out.append(e)
        }
        return out
    }

    /// Una copia que no se puede reproducir (fichero dañado): fuera todas las de esa pista.
    func remove(id: String) {
        let gone: [Entry] = lock.withLock {
            let e = index.values.filter { $0.id == id }
            for x in e { index[Self.key(x.id, x.quality, x.spatial)] = nil }
            return e
        }
        for e in gone { try? FileManager.default.removeItem(at: dir.appendingPathComponent(e.file)) }
        save()
    }

    func totalBytes() -> Int64 { lock.withLock { index.values.reduce(0) { $0 + $1.bytes } } }
    func sizeMB() -> Int { Int(totalBytes() >> 20) }

    /// «Borrar caché» y cierre de sesión (lo escuchado es de esa cuenta).
    func clear() {
        lock.withLock { index.removeAll() }
        // Fichero a fichero (no la carpeta entera): una descarga que termine a la vez sigue teniendo dónde guardarse
        io.sync { [dir] in
            for f in (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? [] { try? FileManager.default.removeItem(at: f) }
        }
    }

    private func save() {
        let snapshot = lock.withLock { index }
        io.async { [indexURL] in if let d = try? JSONEncoder().encode(snapshot) { try? d.write(to: indexURL, options: .atomic) } }
    }
}
