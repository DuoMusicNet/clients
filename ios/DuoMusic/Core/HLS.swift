import AVFoundation
import Foundation

/// Reproducción por HLS generado en el dispositivo.
///
/// `/audio/{id}?layout=2` es un fMP4 con el índice original de Amazon (`sidx`) entre el init y el primer fragmento. Sin lista,
/// AVFoundation recorre la cabecera de cada fragmento antes de empezar: con 16 Mbps una pista a 320 tardaba 4,2 s en sonar y una
/// en FLAC 10,6 s con la antigua caché propia (cada salto le costaba un trozo de 1 MB). Con el índice se genera una lista HLS VOD con un
/// segmento por fragmento (rangos de bytes del mismo fichero): AVPlayer pide el init y el primer fragmento y empieza
/// (0,46 s y 0,67 s en la misma red).
///
/// La lista va por un esquema propio (`duohls://`) servido aquí; los segmentos van directos al dominio multimedia con el token
/// (`API.playerOptions`): AVFoundation no acepta segmentos HLS servidos por un `AVAssetResourceLoaderDelegate`
/// (error -12881 «custom url not redirect»). Sin índice, o si la lista falla, el reproductor vuelve a la ruta progresiva.
final class HLSLoader: NSObject, AVAssetResourceLoaderDelegate, @unchecked Sendable {
    static let shared = HLSLoader()
    static let scheme = "duohls"
    private static let playlistName = "playlist.m3u8"
    /// Init (~1–2 KB) + `sidx` (12 B por fragmento de ~10 s): 64 KB alcanzan para pistas de horas. Si no, se pide el resto.
    private static let prefixBytes = 64 << 10

    /// Interruptor: se puede apagar (UserDefaults `hlsDisabled`) para volver a la reproducción progresiva de antes.
    static var enabled: Bool {
        #if DEBUG
        if DebugHarness.flag("-DebugNoHLS") { return false }
        #endif
        return !UserDefaults.standard.bool(forKey: "hlsDisabled")
    }

    struct Segment: Sendable { var offset: Int64; var size: Int64; var duration: Double }
    struct Index: Sendable { var initLength: Int; var segments: [Segment] }

    /// La lista de una pista no se pudo servir (`object`: su URL del servidor). AVFoundation reintenta la lista sin dar el item
    /// por fallido, así que el reproductor lo escucha para pasar esa pista a progresiva.
    static let unavailable = Notification.Name("duomusic.hlsUnavailable")

    let queue = DispatchQueue(label: "hls.loader")
    private let lock = NSLock()
    private var indexes: [String: Index] = [:]
    /// Códec, bitrate y descifrado de cada variante (cabeceras de la petición del índice): evitan un HEAD por pista.
    private var infos: [String: StreamInfo] = [:]
    private static let maxEntries = 300
    /// Pistas cuyo fichero no trae `sidx` (no es un fallo de red): siempre progresiva.
    private var unindexed: Set<String> = []
    private var inflight: [String: Task<Index?, Never>] = [:]

    // MARK: - URLs

    /// URL del asset HLS para una URL de audio del servidor (misma ruta y consulta, con la lista al final).
    func assetURL(for url: URL) -> URL {
        var c = URLComponents(url: url, resolvingAgainstBaseURL: false)
        c?.scheme = Self.scheme
        c?.percentEncodedPath += "/" + Self.playlistName      // `path` decodificaría `amazon%3AB0…` y la URL ya no casaría
        return c?.url ?? url
    }

    private func sourceURL(_ asset: URL) -> URL? {
        guard var c = URLComponents(url: asset, resolvingAgainstBaseURL: false), c.percentEncodedPath.hasSuffix("/" + Self.playlistName) else { return nil }
        c.scheme = "https"
        c.percentEncodedPath = String(c.percentEncodedPath.dropLast(Self.playlistName.count + 1))
        return c.url
    }

    static func isHLS(_ item: AVPlayerItem) -> Bool { (item.asset as? AVURLAsset)?.url.scheme == scheme }
    /// ¿Se sabe ya que el fichero no trae índice?
    func isUnindexed(_ url: URL) -> Bool { lock.withLock { unindexed.contains(url.absoluteString) } }

    // MARK: - Índice

    /// Índice de la pista: de memoria o pidiendo los primeros 64 KB (que además preparan la pista en el servidor). `nil` si el
    /// fichero no trae `sidx` (o no se pudo leer): entonces, AVPlayer directo.
    func index(for url: URL) async -> Index? {
        let k = url.absoluteString
        let task: Task<Index?, Never> = lock.withLock {
            if let hit = indexes[k] { return Task { hit } }
            if let t = inflight[k] { return t }
            let t = Task.detached(priority: .userInitiated) { [self] () -> Index? in
                var idx: Index?, read = false
                if let head = await fetchPrefix(url, bytes: Self.prefixBytes) {
                    idx = Self.parse(head); read = true
                    // `sidx` más largo que lo pedido (pista de muchas horas): se pide entero
                    if idx == nil, let need = Self.prefixNeeded(head), need > head.count {
                        if let more = await fetchPrefix(url, bytes: need) { idx = Self.parse(more) } else { read = false }
                    }
                }
                let noIndex = idx == nil && read
                lock.withLock {
                    inflight[k] = nil
                    if indexes.count >= Self.maxEntries { indexes.removeAll(); infos.removeAll() }      // basta con las de la sesión reciente
                    if let idx { indexes[k] = idx }; if noIndex { unindexed.insert(k) }
                }
                return idx
            }
            inflight[k] = t
            return t
        }
        return await task.value
    }

    /// Precarga el índice sin esperar (pistas siguientes de la cola): también deja la pista preparada en el servidor.
    func warm(_ url: URL) { Task.detached(priority: .utility) { [self] in _ = await index(for: url) } }

    /// Calidad real de la variante, si ya se pidió su índice.
    func streamInfo(for url: URL) -> StreamInfo? { lock.withLock { infos[url.absoluteString] } }

    private func fetchPrefix(_ url: URL, bytes: Int) async -> Data? {
        var r = URLRequest(url: url)
        r.setValue("bytes=0-\(bytes - 1)", forHTTPHeaderField: "Range")
        guard let (data, resp) = try? await API.shared.protectedSession(for: url).data(for: r), let h = resp as? HTTPURLResponse,
              h.statusCode == 206 || h.statusCode == 200, h.value(forHTTPHeaderField: "X-Content-Decrypted") != "0" else { return nil }
        if let info = StreamInfo(headers: h) { lock.withLock { infos[url.absoluteString] = info } }
        return data
    }

    /// Cajas de primer nivel: (tipo, inicio, tamaño). Se para en la primera que no cabe entera en `d`.
    private static func boxes(_ d: Data) -> [(type: String, start: Int, size: Int)] {
        var out: [(String, Int, Int)] = [], i = 0
        while i + 8 <= d.count {
            var size = Int(d.u32(i))
            let type = String(decoding: d[d.startIndex + i + 4 ..< d.startIndex + i + 8], as: UTF8.self)
            if size == 1, i + 16 <= d.count { size = Int(d.u64(i + 8)) }
            guard size >= 8 else { break }
            out.append((type, i, size))
            i += size
        }
        return out
    }

    /// Bytes necesarios para tener el `sidx` entero (si el prefijo lo corta).
    private static func prefixNeeded(_ d: Data) -> Int? {
        boxes(d).first { $0.type == "sidx" }.map { $0.start + $0.size }
    }

    /// Init = todo lo anterior al `sidx` (ftyp + moov); segmentos a partir de `fin del sidx + first_offset`. Solo índices de un
    /// nivel (referencias a fragmentos, no a otros `sidx`).
    static func parse(_ d: Data) -> Index? {
        guard let s = boxes(d).first(where: { $0.type == "sidx" }), s.start > 0, s.start + s.size <= d.count else { return nil }
        let b = s.start + 8, version = d.u8(b)
        var p = b + 4 + 4                                         // versión+flags, reference_ID
        let timescale = Double(d.u32(p)); p += 4
        guard timescale > 0 else { return nil }
        let firstOffset: Int64
        if version == 0 { firstOffset = Int64(d.u32(p + 4)); p += 8 } else { firstOffset = Int64(d.u64(p + 8)); p += 16 }
        let count = Int(d.u32(p) & 0xffff); p += 4              // reserved (16) + reference_count (16)
        guard count > 0, p + count * 12 <= s.start + s.size else { return nil }
        var offset = Int64(s.start + s.size) + firstOffset
        var segments: [Segment] = []
        segments.reserveCapacity(count)
        for _ in 0..<count {
            let word = d.u32(p)
            guard word & 0x8000_0000 == 0 else { return nil }      // referencia a otro sidx: no se admite
            let size = Int64(word & 0x7fff_ffff), dur = Double(d.u32(p + 4)) / timescale
            guard size > 0, dur > 0 else { return nil }
            segments.append(Segment(offset: offset, size: size, duration: dur))
            offset += size; p += 12
        }
        return Index(initLength: s.start, segments: segments)
    }

    /// Lista HLS VOD: init con `EXT-X-MAP` y un segmento por fragmento, todos rangos de la misma URL del servidor.
    static func playlist(_ idx: Index, url: URL) -> String {
        let u = url.absoluteString
        let target = Int((idx.segments.map(\.duration).max() ?? 10).rounded(.up))
        var lines = ["#EXTM3U", "#EXT-X-VERSION:7", "#EXT-X-TARGETDURATION:\(target)", "#EXT-X-PLAYLIST-TYPE:VOD",
                     "#EXT-X-INDEPENDENT-SEGMENTS", "#EXT-X-MAP:URI=\"\(u)\",BYTERANGE=\"\(idx.initLength)@0\""]
        lines.reserveCapacity(lines.count + idx.segments.count * 3 + 1)
        for s in idx.segments {
            lines.append(String(format: "#EXTINF:%.5f,", s.duration))
            lines.append("#EXT-X-BYTERANGE:\(s.size)@\(s.offset)")
            lines.append(u)
        }
        lines.append("#EXT-X-ENDLIST")
        return lines.joined(separator: "\n") + "\n"
    }

    // MARK: - AVAssetResourceLoaderDelegate

    func resourceLoader(_ loader: AVAssetResourceLoader, shouldWaitForLoadingOfRequestedResource req: AVAssetResourceLoadingRequest) -> Bool {
        guard let u = req.request.url, u.scheme == Self.scheme, let src = sourceURL(u) else { return false }
        Task {
            #if DEBUG
            let fail = DebugHarness.flag("-DebugHLSFail")
            #else
            let fail = false
            #endif
            guard !fail, let idx = await index(for: src) else {
                queue.async { if !req.isCancelled, !req.isFinished { req.finishLoading(with: NSError(domain: "DuoHLS", code: 1, userInfo: [NSLocalizedDescriptionKey: "La pista no trae índice (sidx)"])) } }
                DispatchQueue.main.async { NotificationCenter.default.post(name: Self.unavailable, object: src) }
                return
            }
            let data = Data(Self.playlist(idx, url: src).utf8)
            queue.async {      // la respuesta, en la cola del delegado (la que AVFoundation le asignó)
                guard !req.isCancelled, !req.isFinished else { return }
                if let ci = req.contentInformationRequest {
                    ci.contentType = "public.m3u-playlist"
                    ci.contentLength = Int64(data.count)
                    ci.isByteRangeAccessSupported = false
                }
                if let dr = req.dataRequest {
                    let from = min(Int(dr.requestedOffset), data.count)
                    let to = dr.requestsAllDataToEndOfResource ? data.count : min(from + dr.requestedLength, data.count)
                    dr.respond(with: data.subdata(in: from..<to))
                }
                req.finishLoading()
            }
        }
        return true
    }
}

private extension Data {
    func u8(_ o: Int) -> UInt8 { o < count ? self[startIndex + o] : 0 }
    func u32(_ o: Int) -> UInt32 {
        guard o + 4 <= count else { return 0 }
        return (0..<4).reduce(0) { $0 << 8 | UInt32(self[startIndex + o + $1]) }
    }
    func u64(_ o: Int) -> UInt64 { UInt64(u32(o)) << 32 | UInt64(u32(o + 4)) }
}
