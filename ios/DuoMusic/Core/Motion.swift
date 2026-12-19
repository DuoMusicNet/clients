import AVFoundation
import CryptoKit
import MediaPlayer
import SwiftUI

/// Descarga y cachea en local el bucle de vídeo de una carátula animada para la pantalla de bloqueo (HLS de Apple Music,
/// del propio servidor o MP4 directo).
/// El HLS es un único `.mp4` fMP4 con segmentos por rango de bytes: bajándolo entero se obtiene un archivo local válido,
/// que es lo que exige `MPMediaItemAnimatedArtwork` (pantalla de bloqueo).
actor MotionCache {
    static let shared = MotionCache()
    private let dir: URL = {
        let fm = FileManager.default
        let d = fm.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("motion", isDirectory: true)
        // v2: los bucles se guardan reempaquetados (MP4 normal). Los de versiones anteriores eran fMP4 tal cual del HLS: fuera.
        let mark = d.appendingPathComponent(".v2")
        if !fm.fileExists(atPath: mark.path) { try? fm.removeItem(at: d) }
        try? fm.createDirectory(at: d, withIntermediateDirectories: true)
        fm.createFile(atPath: mark.path, contents: nil)
        return d
    }()
    private var inflight: [String: Task<URL?, Never>] = [:]

    private static func key(_ s: String) -> String { SHA256.hash(data: Data(s.utf8)).map { String(format: "%02x", $0) }.joined().prefix(32).description }
    private static func fileName(hls: String, width: Int) -> String {
        let bucket = width <= 500 ? 480 : (width <= 800 ? 800 : 1080)
        return key("\(hls)|\(bucket)") + ".mp4"
    }

    /// Archivo local del bucle: elige la variante H.264 más cercana (≥) al ancho pedido, en píxeles.
    func localVideo(hls: String, width: Int) async -> URL? {
        let file = dir.appendingPathComponent(Self.fileName(hls: hls, width: width))
        let id = file.lastPathComponent
        if FileManager.default.fileExists(atPath: file.path) {
            try? FileManager.default.setAttributes([.modificationDate: Date()], ofItemAtPath: file.path)      // el más reciente se queda al limpiar
            return file
        }
        if let t = inflight[id] { return await t.value }
        let task = Task<URL?, Never> { await self.download(hls: hls, width: width, to: file) }
        inflight[id] = task
        let r = await task.value
        inflight[id] = nil
        return r
    }

    /// Sesión para descargar un recurso del bucle: con el token solo si es del propio servidor; los bucles públicos
    /// externos (p. ej. Apple Music) van sin credenciales.
    private func session(for url: URL) -> URLSession {
        if API.shared.profile.accepts(url), let s = try? API.shared.protectedSession(for: url) { return s }
        return URLSession.shared
    }

    private func download(hls: String, width: Int, to file: URL) async -> URL? {
        guard let master = API.shared.profile.mediaURL(hls) else { return nil }
        var source: URL?
        let ext = master.pathExtension.lowercased()
        if ["mp4", "m4v", "mov"].contains(ext) {
            source = master
        } else {
            guard let text = await fetchText(master) else { return nil }
            let lines = text.split(whereSeparator: \.isNewline).map(String.init)
            var variants: [(w: Int, url: URL)] = []
            for (i, l) in lines.enumerated() where l.hasPrefix("#EXT-X-STREAM-INF") && l.contains("avc1") && i + 1 < lines.count {
                guard let next = lines[(i + 1)...].first(where: { !$0.isEmpty && !$0.hasPrefix("#") }),
                      let r = l.range(of: #"RESOLUTION=(\d+)x\d+"#, options: .regularExpression),
                      let w = Int(l[r].dropFirst("RESOLUTION=".count).split(separator: "x")[0]),
                      let u = URL(string: next, relativeTo: master) else { continue }
                variants.append((w, u))
            }
            // Lista maestra: la variante H.264 más cercana (≥) al ancho pedido o la mayor. Lista de medios: ella misma.
            let media: URL
            let mtext: String
            if let pick = variants.filter({ $0.w >= width }).min(by: { $0.w < $1.w }) ?? variants.max(by: { $0.w < $1.w }) {
                guard let t = await fetchText(pick.url) else { return nil }
                media = pick.url; mtext = t
            } else if variants.isEmpty {
                media = master; mtext = text
            } else { return nil }
            let segs = mtext.split(whereSeparator: \.isNewline).map(String.init).filter { !$0.hasPrefix("#") && !$0.isEmpty }
            guard let first = segs.first, let src = URL(string: first, relativeTo: media), Set(segs).count == 1 else { return nil }   // un único .mp4
            source = src
        }
        guard let source else { return nil }
        guard let (tmp, resp) = try? await session(for: source).download(from: source),
              let http = resp as? HTTPURLResponse, (200..<300).contains(http.statusCode) else { return nil }
        let frag = dir.appendingPathComponent(UUID().uuidString + ".frag.mp4")
        do { try FileManager.default.moveItem(at: tmp, to: frag) } catch { return nil }
        defer { try? FileManager.default.removeItem(at: frag) }
        // El HLS trae un MP4 FRAGMENTADO (moof/mdat). La pantalla de bloqueo pide un archivo de vídeo normal y AVPlayerLooper
        // también va mejor con él: se reempaqueta sin recodificar y se comprueba que se puede reproducir antes de usarlo.
        #if DEBUG
        let t0 = Date()
        defer { print("[motion] reempaquetado \(file.lastPathComponent): \(FileManager.default.fileExists(atPath: file.path) ? "ok" : "FALLO") en \(Int(Date().timeIntervalSince(t0) * 1000)) ms") }
        #endif
        guard let out = await Self.repackage(frag, to: file) else { return nil }
        prune()
        return out
    }

    private static func repackage(_ src: URL, to dst: URL) async -> URL? {
        let fm = FileManager.default
        let asset = AVURLAsset(url: src)
        guard let session = AVAssetExportSession(asset: asset, presetName: AVAssetExportPresetPassthrough) else { return nil }
        let tmp = dst.deletingLastPathComponent().appendingPathComponent(UUID().uuidString + ".mp4")
        do { try await session.export(to: tmp, as: .mp4) } catch { try? fm.removeItem(at: tmp); return nil }
        let check = AVURLAsset(url: tmp)
        guard let (playable, duration) = try? await check.load(.isPlayable, .duration), playable, duration.seconds.isFinite, duration.seconds > 0.5 else {
            try? fm.removeItem(at: tmp); return nil
        }
        try? fm.removeItem(at: dst)
        do { try fm.moveItem(at: tmp, to: dst) } catch { try? fm.removeItem(at: tmp); return nil }
        return dst
    }

    /// Los bucles pesan unos MB cada uno: se conservan los últimos usados hasta `maxBytes`.
    private static let maxBytes: Int64 = 300 << 20
    private nonisolated static var folder: URL {
        FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("motion", isDirectory: true)
    }

    /// Tamaño en disco de los bucles (Ajustes → Almacenamiento).
    nonisolated static func sizeMB() -> Int {
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.fileSizeKey])) ?? []
        return Int(files.reduce(Int64(0)) { $0 + Int64((try? $1.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0) } >> 20)
    }
    /// Borra los bucles guardados (se vuelven a bajar al verlos). Conserva la marca de versión de la carpeta.
    nonisolated static func clearFiles() {
        for f in (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? [] where !f.lastPathComponent.hasPrefix(".") {
            try? FileManager.default.removeItem(at: f)
        }
    }
    func prune() {
        let keys: [URLResourceKey] = [.fileSizeKey, .contentModificationDateKey]
        var all = ((try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: keys)) ?? []).filter { !$0.lastPathComponent.hasPrefix(".") }.map { u -> (URL, Int64, Date) in
            let v = try? u.resourceValues(forKeys: Set(keys)); return (u, Int64(v?.fileSize ?? 0), v?.contentModificationDate ?? .distantPast)
        }.sorted { $0.2 < $1.2 }
        var total = all.reduce(0) { $0 + $1.1 }
        while total > Self.maxBytes, let f = all.first { try? FileManager.default.removeItem(at: f.0); total -= f.1; all.removeFirst() }
    }

    /// Baja pósters y bucles (cuadrado y alto) de una carátula animada, de uno en uno y sin repetir lo que ya está en disco.
    @discardableResult
    func download(_ m: Motion) async -> (square: URL?, tall: URL?) {
        for u in Set([m.squarePoster.isEmpty ? m.tallPoster : m.squarePoster, m.tallPoster]) where !u.isEmpty { await poster(u) }
        let sq = m.square.isEmpty ? nil : await localVideo(hls: m.square, width: 960)
        let tall = m.tall.isEmpty ? nil : await localVideo(hls: m.tall, width: 1080)
        return (sq, tall)
    }

    private func fetchText(_ url: URL) async -> String? {
        guard let (d, r) = try? await session(for: url).data(from: url), let h = r as? HTTPURLResponse,
              (200..<300).contains(h.statusCode) else { return nil }
        return String(data: d, encoding: .utf8)
    }

    /// Póster (frame fijo del loop): se guarda en memoria para que el sistema lo reciba al instante (ver `PosterCache`).
    @discardableResult
    func poster(_ url: String) async -> UIImage? {
        if let img = PosterCache.image(url) { return img }
        guard let u = API.shared.profile.mediaURL(url), let (d, r) = try? await session(for: u).data(from: u),
              let h = r as? HTTPURLResponse, (200..<300).contains(h.statusCode), let img = UIImage(data: d) else { return nil }
        PosterCache.store(img, url)
        return img
    }
}

/// Carátula animada por ÁLBUM: todas las pistas de un disco comparten bucle, así que se pregunta al servidor una vez por álbum
/// (también «este álbum no tiene») y se recuerda entre aperturas. Los vídeos se comparten por URL en `MotionCache`.
final class MotionIndex: @unchecked Sendable {
    static let shared = MotionIndex()
    private struct Entry: Codable { var motion: Motion?; var date: Date }
    private var map: [String: Entry] = [:]
    private let lock = NSLock()
    /// v2: hasta la 2.3.0 se preguntaba por pista y el servidor a veces decía «no tiene» aunque el álbum sí: esas ausencias fuera.
    /// v3: el servidor devolvía `{}` en `/catalog/tracks/{id}/motion` aunque el
    /// álbum tuviera loop (bug corregido el 08/12), así que las ausencias
    /// guardadas en v2 son falsos negativos. Se descarta esa caché.
    private let file: URL = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("motion-index-v3.json")
    private static let withMotion: TimeInterval = 14 * 86_400, without: TimeInterval = 24 * 3600

    private init() { map = (try? JSONDecoder().decode([String: Entry].self, from: Data(contentsOf: file))) ?? [:] }

    /// `nil` = no se sabe; `.some(nil)` = se sabe que no tiene; `.some(m)` = la tiene.
    func lookup(_ key: String) -> Motion?? {
        lock.withLock {
            guard let e = map[key], Date().timeIntervalSince(e.date) < (e.motion == nil ? Self.without : Self.withMotion) else { return nil }
            return .some(e.motion)
        }
    }
    func store(_ key: String, _ m: Motion?) {
        let data: Data? = lock.withLock {
            map[key] = Entry(motion: m, date: Date())
            if map.count > 400 { for k in map.sorted(by: { $0.value.date < $1.value.date }).prefix(100).map(\.key) { map[k] = nil } }
            return try? JSONEncoder().encode(map)
        }
        if let data { try? data.write(to: file, options: .atomic) }
    }

    /// Identifica el álbum de una pista: su id, o (los resultados de búsqueda no lo traen) la carátula sin el tamaño, que es la misma en todo el disco.
    static func albumKey(_ t: Track) -> String {
        if !t.albumId.isEmpty { return t.albumId }
        if let r = t.coverUrl.range(of: #"/\d+x\d+[a-z]{2}(-\d+)?\.\w+$"#, options: .regularExpression) { return "c:" + t.coverUrl[..<r.lowerBound] }
        return t.coverUrl.isEmpty ? "t:" + t.id : "c:" + t.coverUrl
    }

    /// Carátula animada de una pista: de su álbum (memoria/disco), de la propia pista o preguntando al servidor una sola vez por álbum.
    /// Con `albumId` se pregunta por el álbum (`/catalog/albums`, casi siempre ya en caché): `/catalog/tracks/{id}/motion` busca el
    /// loop por el título del álbum de la pista y a veces no lo encuentra aunque el álbum lo tenga. Si el álbum no tiene
    /// loop (típico en un single suelto), se prueba la pista antes de darla por sin carátula animada.
    func resolve(_ t: Track) async -> Motion? {
        let key = Self.albumKey(t)
        let trackKey = "t:" + t.id
        if let m = t.motion { store(key, m); return m }
        if let hit = lookup(key) {
            if let m = hit { return m }
            // El álbum se sabe sin loop: se intenta la pista (y se recuerda por pista).
            if let tm = await Self.trackFallback(t, trackKey, store) { return tm }
            return nil
        }
        #if DEBUG
        print("[motion] pregunta al servidor por", key)
        #endif
        var m: Motion?
        if !t.albumId.isEmpty {
            var a = API.shared.albumStale(t.albumId)
            if a == nil { a = try? await API.shared.album(t.albumId) }
            m = a?.motion
            if m?.isEmpty != false {
                if let tm = await Self.trackFallback(t, trackKey, store) { return tm }
            }
        } else {
            m = await API.shared.trackMotion(t.id)
        }
        store(key, m)
        return m
    }

    /// Loop de la pista cuando el álbum no lo tiene; se guarda aparte para no dárselo a las demás pistas del álbum.
    private static func trackFallback(_ t: Track, _ trackKey: String, _ store: (String, Motion?) -> Void) async -> Motion? {
        if let hit = MotionIndex.shared.lookup(trackKey) { return hit }
        let m = await API.shared.trackMotion(t.id)
        store(trackKey, m?.isEmpty == true ? nil : m)
        return m?.isEmpty == true ? nil : m
    }
}

/// Pósters de las carátulas animadas, accesibles sin esperar (los handlers de `MPMediaItemAnimatedArtwork` los piden
/// «relativamente rápido» y la imagen de vista previa debe estar lista).
enum PosterCache {
    private static let mem: NSCache<NSString, UIImage> = { let c = NSCache<NSString, UIImage>(); c.totalCostLimit = 48 << 20; return c }()
    static func image(_ url: String) -> UIImage? { mem.object(forKey: url as NSString) }
    static func store(_ img: UIImage, _ url: String) {
        mem.setObject(img, forKey: url as NSString, cost: Int(img.size.width * img.size.height * img.scale * img.scale * 4))
    }
}

/// Artwork animado para la pantalla de bloqueo (iOS 26: `MPMediaItemAnimatedArtwork`).
/// Solo se crea con los archivos YA preparados (póster en memoria y vídeo reempaquetado en disco): el sistema llama a los
/// handlers desde otra hebra y cada `completion` se invoca exactamente una vez, al momento, sin descargas ni tareas pendientes.
enum LockScreenMotion {
    static func make(_ m: Motion, square: URL?, tall: URL?) -> (square: MPMediaItemAnimatedArtwork?, tall: MPMediaItemAnimatedArtwork?) {
        func art(_ file: URL?, _ poster: String, _ tag: String) -> MPMediaItemAnimatedArtwork? {
            guard let file, let img = PosterCache.image(poster) else { return nil }
            return MPMediaItemAnimatedArtwork(
                // Versión en el id: fuerza al sistema a olvidar un artwork estático cacheado de versiones anteriores.
                artworkID: "v3:\(tag):\(file.lastPathComponent)",
                previewImageRequestHandler: { _, done in done(img) },
                videoAssetFileURLRequestHandler: { _, done in done(FileManager.default.fileExists(atPath: file.path) ? file : nil) })
        }
        return (art(square, m.squarePoster.isEmpty ? m.tallPoster : m.squarePoster, "sq"), art(tall, m.tallPoster, "tall"))
    }
}

/// Bucle de vídeo, mudo, que aparece con un fundido cuando tiene el primer fotograma. En la app se reproduce directamente
/// el HLS nativo de la carátula animada (`coverMotionUrl` / `coverMotionTallUrl`, o el MP4 directo) con
/// `AVPlayerLooper`/`AVPlayerLayer`, sin bajar ni reempaquetar nada; la pantalla de bloqueo sigue usando `MotionCache`.
/// Respeta «Reducir movimiento», los ajustes de red y la prioridad del audio, y sigue la intención de reproducción.
struct MotionVideoView: View {
    let url: String
    var playing = true
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var ready = false
    /// Se monta el vídeo cuando empieza a reproducirse y se queda montado (en pausa) mientras siga en pantalla: abrir el
    /// reproductor en pausa no gasta red en el bucle y pausar/reanudar no lo recarga.
    @State private var engaged = false
    /// La vista está en pantalla. SwiftUI no avisa (`onDisappear`) cuando otra pantalla se apila encima: la página tapada
    /// sigue viva y su vídeo se seguía decodificando. Se recuerda en qué pestaña y a qué profundidad apareció y se pausa si
    /// encima hay otra pantalla o se cambia de pestaña.
    @State private var visible = false
    @State private var place: (tab: AppTab, depth: Int)?
    private var covered: Bool {
        guard let place else { return false }
        let r = Router.shared
        return r.tab != place.tab || r.depth(place.tab) > place.depth
    }
    private var link: URL? { API.shared.profile.mediaURL(url) }
    private var authenticated: Bool { link.map { API.shared.profile.accepts($0) } ?? false }

    /// El audio tiene prioridad sobre el vídeo en la red: el bucle HLS nativo espera mientras el audio arranca o sigue
    /// descargándose (ver `audioNeedsNetwork`).
    private var disabled: Bool {
        reduceMotion || Settings.shared.motionBlockedReason != nil || PlayerModel.shared.audioNeedsNetwork
    }
    private var active: Bool { playing && visible && !covered }

    var body: some View {

        let _ = BodyCount.hit("MotionVideoView")
        // Siempre hay una vista (Color.clear) para que los cambios de estado se apliquen: un Group vacío nunca «aparece».
        ZStack {
            Color.clear
            if !disabled, active || engaged, let link {
                LoopingPlayer(url: link, authenticated: authenticated, playing: active, ready: $ready)
                    .opacity(ready ? 1 : 0)
                    .animation(.easeIn(duration: 0.4), value: ready)
            }
        }
        .onAppear {
            visible = true
            if active { engaged = true }
            if place == nil { let r = Router.shared; place = (r.tab, r.depth(r.tab)) }
        }
        .onDisappear { visible = false }
        .onChange(of: active) { _, on in if on { engaged = true } }
        .onChange(of: disabled) { _, off in
            if off { ready = false } else if active { engaged = true }
        }
        .onChange(of: url) { _, _ in ready = false; engaged = active }
    }
}

private struct LoopingPlayer: UIViewRepresentable {
    let url: URL
    let authenticated: Bool
    let playing: Bool
    @Binding var ready: Bool

    private var options: [String: Any] { authenticated ? API.shared.playerOptions : [:] }

    func makeUIView(context: Context) -> LoopView {
        let v = LoopView()
        v.onReady = { r in DispatchQueue.main.async { ready = r } }
        v.load(url, options: options, authenticated: authenticated, playing: playing)
        return v
    }
    func updateUIView(_ v: LoopView, context: Context) {
        if v.url != url || v.authenticated != authenticated {
            v.load(url, options: options, authenticated: authenticated, playing: playing)
        } else {
            #if DEBUG
            if v.playingRequested != playing { print("[vídeo] \(playing ? "reanuda" : "pausa") \(url.lastPathComponent)") }
            #endif
            v.setPlaying(playing)
        }
    }
    static func dismantleUIView(_ v: LoopView, coordinator: ()) { v.tearDown() }

    final class LoopView: UIView {
        override class var layerClass: AnyClass { AVPlayerLayer.self }
        var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }
        var player: AVQueuePlayer?
        var looper: AVPlayerLooper?
        var url: URL?
        var authenticated = false
        var playingRequested = false
        var onReady: ((Bool) -> Void)?
        private var obs: NSKeyValueObservation?
        #if DEBUG
        private var itemObs: NSKeyValueObservation?
        #endif

        func tearDown() {
            obs = nil
            #if DEBUG
            itemObs = nil
            #endif
            looper?.disableLooping(); looper = nil
            player?.pause(); player?.removeAllItems(); player = nil
            playerLayer.player = nil
            playingRequested = false
        }

        func load(_ url: URL, options: [String: Any], authenticated: Bool, playing: Bool) {
            tearDown()
            self.url = url
            self.authenticated = authenticated
            self.playingRequested = playing
            onReady?(false)
            let asset: AVURLAsset
            if options.isEmpty { asset = AVURLAsset(url: url) }
            else { asset = AVURLAsset(url: url, options: options) }
            let item = AVPlayerItem(asset: asset)
            let p = AVQueuePlayer()
            p.isMuted = true
            p.allowsExternalPlayback = false
            p.audiovisualBackgroundPlaybackPolicy = .pauses
            looper = AVPlayerLooper(player: p, templateItem: item)
            player = p
            playerLayer.player = p
            playerLayer.videoGravity = .resizeAspectFill
            obs = playerLayer.observe(\.isReadyForDisplay, options: [.new]) { [weak self] l, _ in
                #if DEBUG
                print("[vídeo] listo para mostrar=\(l.isReadyForDisplay) \(url.lastPathComponent)")
                #endif
                self?.onReady?(l.isReadyForDisplay)
            }
            #if DEBUG
            itemObs = item.observe(\.status, options: [.new]) { i, _ in
                if i.status == .failed { print("[vídeo] error \(url.lastPathComponent): \(String(describing: i.error))") }
            }
            print("[vídeo] carga \(url.lastPathComponent) looper=\(looper?.status.rawValue ?? -1)")
            DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in
                print("[vídeo] a los 3 s: looper=\(self?.looper?.status.rawValue ?? -1) error=\(String(describing: self?.looper?.error)) rate=\(self?.player?.rate ?? -1) item=\(String(describing: self?.player?.currentItem?.error))")
            }
            #endif
            if playing { p.play() }
        }

        func setPlaying(_ flag: Bool) {
            playingRequested = flag
            if flag { player?.play() } else { player?.pause() }
        }
    }
}
