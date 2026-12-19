import AVFoundation
import MediaPlayer
import Observation
import UIKit

enum RepeatMode: String, Codable { case off, all, one }

/// Lo que sonaba al cerrar la app: al abrirla, la canción aparece en pausa en el mini reproductor, en el mismo punto y con su cola.
private struct SavedPlayback: Codable {
    var queue: [Track]
    var order: [Int]
    var pos: Int
    var position: Double
    var shuffle: Bool
    var repeatMode: RepeatMode
    var context: String
    var radioId: String? = nil
    var radioBatch: Int? = nil
    /// Colección de DJ Lua que sigue la cola, si la selección nació de una petición a Lua.
    var djId: String? = nil
    var djBatch: Int? = nil
    /// Página de origen (playlist, álbum, artista…) para que el título del reproductor la abra tras reabrir la app.
    var contextRoute: String? = nil
    /// Selección local de DJ Lua (servidor nuevo): el cliente guarda el texto y las pistas para reabrir su página.
    var luaMix: LuaMix? = nil
}

/// Reproductor: cola propia (con aleatorio y repetición) sobre `AVQueuePlayer`, que precarga la pista siguiente.
/// El audio sale de `/audio/:id?layout=2`, que el servidor entrega ya descifrado y con su índice (`sidx`): primero se pide
/// la lista HLS VOD nativa del servidor (`layout=hls`, nodos ≥ 1.14.2) y AVPlayer la reproduce directamente; si el nodo o
/// la pista no la ofrecen (404/422), se cae a la ruta de siempre (`HLSLoader` en el dispositivo o fMP4 progresivo).
@MainActor @Observable
final class PlayerModel {
    static let shared = PlayerModel()

    private(set) var queue: [Track] = []
    private(set) var order: [Int] = []          // orden real de reproducción (índices de `queue`)
    private(set) var pos = -1                   // posición actual dentro de `order`
    private(set) var isPlaying = false
    private(set) var isBuffering = false
    private(set) var position: Double = 0
    private(set) var duration: Double = 0
    private(set) var shuffle = false
    private(set) var repeatMode: RepeatMode = .off
    private(set) var streamInfo: StreamInfo?
    /// Lo último que pidió el usuario: reproducir o pausar. Se usa al encadenar pistas y para la animación de fondo
    /// (que sigue a la intención del usuario aunque el audio esté bufferizando).
    private(set) var wantsPlayback = false
    /// De dónde sale la cola (álbum, playlist, artista…), para la cabecera del reproductor y de la cola.
    private(set) var context = ""
    /// Página desde la que se abrió la cola: el título del reproductor lleva a ella.
    @ObservationIgnored private(set) var contextRoute: Route?
    /// Temporizador: pausa a esta hora, o al terminar la canción actual.
    private(set) var sleepAt: Date?
    private(set) var sleepAfterTrack = false
    @ObservationIgnored private var sleepTask: Task<Void, Never>?
    @ObservationIgnored private var autoplayTask: Task<Void, Never>?
    @ObservationIgnored private var radioRequest: Task<Void, Never>?
    /// Mientras se prepara una radio no se pide autoplay: la cola la completará la radio, no una tanda genérica.
    @ObservationIgnored private var radioPending = false
    @ObservationIgnored private var radioToken = UUID()
    @ObservationIgnored private var selectionGeneration = 0
    private(set) var radioId: String?
    private(set) var radioBatch = 0
    /// Selección de DJ Lua en curso: su id `ai:…` y la última tanda aplicada (para pedir la siguiente).
    private(set) var djId: String?
    private(set) var djBatch = 0
    @ObservationIgnored private var autoplayRetryAt = Date.distantPast
    @ObservationIgnored private var autoplayRetrySeed = ""
    /// Cambia cada vez que la cola se sustituye o crece (las playlist de Lua se amplían en segundo plano).
    private(set) var queueRevision = 0
    /// Carátula animada de la pista actual (de su álbum), si la hay.
    private(set) var motion: Motion?
    /// Mientras es `true` el audio tiene la red para él: nada de vídeos de carátulas animadas ni de calentar otras pistas.
    /// Lo es al empezar (hasta que suena con colchón) y, con red lenta, hasta que la pista actual está descargada entera.
    private(set) var audioNeedsNetwork = false
    @ObservationIgnored private var startupDone = false
    @ObservationIgnored private var heavyDone = false          // ya se lanzó lo que gasta red (siguientes pistas, carátulas animadas)
    @ObservationIgnored private var currentComplete = false    // la pista actual está entera en el búfer
    @ObservationIgnored private var resumeTask: Task<Void, Never>?
    @ObservationIgnored private var lastNetCheck: Double = 0
    @ObservationIgnored private var animReady = false
    @ObservationIgnored private var gateTask: Task<Void, Never>?
    // Diagnóstico de saltos de pista: causa pendiente, último elemento terminado y última posición conocida
    @ObservationIgnored private var pendingCause: String?
    @ObservationIgnored private var endedItem: AVPlayerItem?
    @ObservationIgnored private var currentRef: AVPlayerItem?
    @ObservationIgnored private var lastPos: Double = 0
    @ObservationIgnored private var lastDur: Double = 0
    @ObservationIgnored private var lastTitle = ""
    @ObservationIgnored private var rawRetries: [String: Int] = [:]
    @ObservationIgnored private var prematureAt: [String: (n: Int, pos: Double)] = [:]      // reanudaciones tras un final anticipado
    /// Restaurada al abrir la app: la pista actual aún no tiene item; al darle a reproducir se crea y empieza en este punto.
    @ObservationIgnored private var restoredAt: Double?
    @ObservationIgnored private var restoreTask: Task<Void, Never>?
    var pausedBookmark: Bool { restoredAt != nil && player.currentItem == nil && API.shared.profile.sharedPlayback }
    @ObservationIgnored private var lastSave: CFAbsoluteTime = 0
    private var savedKey: String {
        let key = API.shared.profile.playbackKey(for: Settings.shared.userId)
        return key.isEmpty ? "" : "lastPlayback." + key
    }
    /// Codificar la cola y escribir en UserDefaults costaba 1–6 ms en el hilo principal (13 pistas, medido): va aparte.
    private static let saveQueue = DispatchQueue(label: "player.save", qos: .utility)
    var lastError: String?

    var current: Track? { order.indices.contains(pos) ? queue[order[pos]] : nil }
    /// «A continuación»: posición en el orden, entrada de la cola (índice en `queue`: identidad estable aunque se reordene) y pista.
    var upcoming: [(pos: Int, entry: Int, track: Track)] {
        guard pos >= 0, pos + 1 < order.count else { return [] }
        return (pos + 1..<order.count).map { ($0, order[$0], queue[order[$0]]) }
    }

    @ObservationIgnored private let player = AVQueuePlayer()
    @ObservationIgnored private var itemPos: [AVPlayerItem: Int] = [:]
    @ObservationIgnored private var itemURL: [AVPlayerItem: URL] = [:]
    @ObservationIgnored private var itemLocal: [AVPlayerItem: StreamInfo] = [:]      // items leídos de `SongCache`
    /// Pista cuya copia ya se pidió a `SongCache` (una vez por reproducción).
    @ObservationIgnored private var cacheRequested = ""
    @ObservationIgnored private var itemTrack: [AVPlayerItem: String] = [:]      // id de la pista de cada item (precarga reutilizable)
    @ObservationIgnored private var statusObs: [AVPlayerItem: NSKeyValueObservation] = [:]
    @ObservationIgnored private var retries: [String: Int] = [:]
    @ObservationIgnored private var tcObs: NSKeyValueObservation?
    @ObservationIgnored private var itemObs: NSKeyValueObservation?
    @ObservationIgnored private var timeObs: Any?
    @ObservationIgnored private var artwork: MPMediaItemArtwork?
    @ObservationIgnored private var artworkFor: String?
    @ObservationIgnored private var stallTask: Task<Void, Never>?
    @ObservationIgnored private var qualityTask: Task<Void, Never>?
    #if DEBUG
    @ObservationIgnored private var debugObs: [AVPlayerItem: [NSKeyValueObservation]] = [:]
    #endif
    @ObservationIgnored private var animSquare: MPMediaItemAnimatedArtwork?
    @ObservationIgnored private var animTall: MPMediaItemAnimatedArtwork?
    private(set) var isStalled = false
    #if DEBUG
    @ObservationIgnored var playStart: CFAbsoluteTime = 0
    @ObservationIgnored var playMarked = true
    @ObservationIgnored var preciseMarked = true
    #endif

    private init() {
        // Progresiva directa: con «false» empieza en cuanto hay datos y, si la red se corta, se recupera en `handleStall`.
        // HLS: «true» (ver `syncStallPolicy`).
        player.automaticallyWaitsToMinimizeStalling = false
        // AirPlay: el audio lo reproduce el iPhone y se envía al receptor. Con la reproducción externa (por defecto activada) iOS
        // le pasaba al Apple TV, tele o Mac la URL de la pista para que la pidiera él: `duohls://` solo existe en la app y la
        // sesión va en cabeceras que AirPlay no reenvía, así que el receptor no podía reproducir nada.
        player.allowsExternalPlayback = false
        tcObs = player.observe(\.timeControlStatus, options: [.initial, .new]) { [weak self] p, _ in
            let status = p.timeControlStatus
            Task { @MainActor in
                self?.isPlaying = status != .paused || self?.isStalled == true
                self?.isBuffering = status == .waitingToPlayAtSpecifiedRate || self?.isStalled == true
                self?.pushNowPlaying()
            }
        }
        itemObs = player.observe(\.currentItem, options: [.new]) { [weak self] _, _ in
            Task { @MainActor in self?.syncStallPolicy(); self?.currentItemChanged() }
        }
        timeObs = player.addPeriodicTimeObserver(forInterval: CMTime(seconds: 0.5, preferredTimescale: 600), queue: .main) { [weak self] t in
            MainActor.assumeIsolated { self?.tick(t) }
        }
        NotificationCenter.default.addObserver(forName: .AVPlayerItemDidPlayToEndTime, object: nil, queue: .main) { [weak self] n in
            MainActor.assumeIsolated { self?.itemEnded(n.object as? AVPlayerItem) }
        }
        NotificationCenter.default.addObserver(forName: .AVPlayerItemPlaybackStalled, object: nil, queue: .main) { [weak self] n in
            MainActor.assumeIsolated { self?.handleStall(n.object as? AVPlayerItem) }
        }
        NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] n in
            let type = (n.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init(rawValue:))
            let opts = (n.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt).map(AVAudioSession.InterruptionOptions.init(rawValue:))
            MainActor.assumeIsolated {
                PlaybackLog.shared.log("interrupción de audio: \(type == .began ? "empieza (llamada, otra app…)" : "termina, reanudar=\(opts?.contains(.shouldResume) == true)")")
                if type == .ended, opts?.contains(.shouldResume) == true { self?.resume() }      // reactiva la sesión antes de reanudar
            }
        }
        NotificationCenter.default.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { n in
            let r = (n.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt).flatMap(AVAudioSession.RouteChangeReason.init(rawValue:))
            let out = AVAudioSession.sharedInstance().currentRoute.outputs.map { "\($0.portName) [\($0.portType.rawValue)]" }.joined(separator: ", ")
            MainActor.assumeIsolated { PlaybackLog.shared.log("cambio de salida de audio (motivo \(r?.rawValue ?? 0)) → \(out)") }
        }
        NotificationCenter.default.addObserver(forName: HLSLoader.unavailable, object: nil, queue: .main) { [weak self] n in
            guard let url = n.object as? URL else { return }
            MainActor.assumeIsolated { self?.hlsUnavailable(url) }
        }
        NotificationCenter.default.addObserver(forName: Settings.audioDidChange, object: nil, queue: .main) { [weak self] n in
            let network = n.userInfo?["network"] as? Bool ?? false
            MainActor.assumeIsolated { self?.audioSettingsChanged(network: network) }
        }
        setupRemoteCommands()
        NotificationCenter.default.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.saveState() }
        }
        NotificationCenter.default.addObserver(forName: UIApplication.willTerminateNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.saveState(sync: true) }
        }
        // A stored standalone profile may predate the server policy.
        if !API.shared.profile.standalone { restoreState() }
    }

    // MARK: - Última reproducción

    /// Guarda la cola y el punto actual (al cambiar de pista, pausar, ir a segundo plano y, sonando, cada 5 s en primer plano
    /// y cada 30 s en segundo). Como mucho 300 pistas alrededor de la actual. Aquí solo se copian los datos; la codificación
    /// y la escritura van en una cola de baja prioridad (`sync`: al cerrarse la app, para que llegue a escribirse).
    /// Clave estable para guardar la página de origen en la reproducción guardada.
    private static func routeKey(_ route: Route?) -> String? {
        switch route {
        case .playlist(let id): "playlist:" + id
        case .album(let id): "album:" + id
        case .artist(let id): "artist:" + id
        case .local(let id): "local:" + id
        case .librarySongs: "liked"
        default: nil
        }
    }

    private static func route(from key: String?) -> Route? {
        guard let key else { return nil }
        let parts = key.split(separator: ":", maxSplits: 1, omittingEmptySubsequences: false)
        guard parts.count == 2 else { return key == "liked" ? .librarySongs : nil }
        let id = String(parts[1])
        return switch parts[0] {
        case "playlist": .playlist(id)
        case "album": .album(id)
        case "artist": .artist(id)
        case "local": .local(id)
        default: nil
        }
    }

    private func saveState(sync: Bool = false) {
        if JamSession.shared.room != nil { return }
        let key = savedKey
        guard !key.isEmpty else { return }
        lastSave = CFAbsoluteTimeGetCurrent()
        if API.shared.profile.sharedPlayback { return }
        guard order.indices.contains(pos) else { Self.saveQueue.async { UserDefaults.standard.removeObject(forKey: key) }; return }
        let lo = max(0, pos - 100), hi = min(order.count, lo + 300)
        let entries = Array(order[lo..<hi])
        let used = Array(Set(entries)).sorted()
        let remap = Dictionary(uniqueKeysWithValues: used.enumerated().map { ($1, $0) })
        let s = SavedPlayback(queue: used.map { queue[$0] }, order: entries.map { remap[$0]! }, pos: pos - lo,
                              position: restoredAt ?? position, shuffle: shuffle, repeatMode: repeatMode, context: context,
                              radioId: radioId, radioBatch: radioBatch, djId: djId, djBatch: djBatch,
                              contextRoute: Self.routeKey(contextRoute), luaMix: luaMix)
        let write = { if let d = try? JSONEncoder().encode(s) { UserDefaults.standard.set(d, forKey: key) } }
        if sync { Self.saveQueue.sync(execute: write) } else { Self.saveQueue.async(execute: write) }
    }

    func cancelPlaybackRestore() {
        restoreTask?.cancel()
        restoreTask = nil
    }

    func forgetDeviceQueue() {
        let key = savedKey
        if !key.isEmpty { Self.saveQueue.async { UserDefaults.standard.removeObject(forKey: key) } }
    }

    /// Fetch metadata only. The decoder and stream remain closed until the user presses play.
    func restoreSharedPlayback() {
        guard JamSession.shared.room == nil else { return }
        guard API.shared.profile.sharedPlayback, API.shared.hasSession,
              !isPlaying, !isBuffering, ConnectOutput.shared.current == nil, !savedKey.isEmpty else { return }
        cancelPlaybackRestore()
        let live = API.shared.session, version = selectionGeneration, key = savedKey
        restoreTask = Task { [weak self] in
            guard let (data, http) = try? await API.shared.request("/playback/resume"), http.statusCode == 200,
                  let reply = try? JSONDecoder().decode(PlaybackResumeReply.self, from: data),
                  let self, !Task.isCancelled, live === API.shared.session, key == savedKey,
                  version == selectionGeneration, !isPlaying, !isBuffering, ConnectOutput.shared.current == nil,
                  API.shared.profile.sharedPlayback, reply.playbackMode == "single" else { return }
            guard let snapshot = reply.snapshot else {
                if current != nil { stop() }
                return
            }
            guard snapshot.valid, let mode = RepeatMode(rawValue: snapshot.repeat) else { return }
            stop()
            queue = snapshot.queue
            order = Array(queue.indices)
            pos = snapshot.index
            shuffle = snapshot.shuffle
            repeatMode = mode
            context = ""
            duration = queue[pos].duration
            position = duration > 0 ? min(snapshot.position, duration) : snapshot.position
            restoredAt = position
        }
    }

    /// Vuelve a dejar la última canción en pausa, sin abrir el audio.
    func restoreState() {
        let key = savedKey
        guard API.shared.hasSession, !key.isEmpty else { return }
        if API.shared.profile.sharedPlayback {
            forgetDeviceQueue()
            if current == nil { restoreSharedPlayback() }
            return
        }
        guard current == nil else { return }
        let prefs = UserDefaults.standard
        if let legacy = prefs.data(forKey: "lastPlayback") {
            if API.shared.profile.hosted && prefs.data(forKey: key) == nil { prefs.set(legacy, forKey: key) }
            prefs.removeObject(forKey: "lastPlayback")
        }
        guard let d = prefs.data(forKey: key), let s = try? JSONDecoder().decode(SavedPlayback.self, from: d),
              s.order.indices.contains(s.pos), s.order.allSatisfy({ s.queue.indices.contains($0) }) else { return }
        queue = s.queue; order = s.order; pos = s.pos; shuffle = s.shuffle; repeatMode = s.repeatMode; context = s.context
        radioId = s.radioId; radioBatch = s.radioBatch ?? 0
        djId = s.djId; djBatch = s.djBatch ?? 0
        contextRoute = Self.route(from: s.contextRoute) ?? ((s.djId?.isEmpty == false) ? .playlist(s.djId!) : nil)
        luaMix = s.luaMix
        if let mix = s.luaMix {
            contextRoute = .luaMix(mix)
            luaSelection = LuaSelection(id: "lua:" + mix.id, title: mix.title, message: nil, request: mix.prompt,
                                        batch: 0, nextStatus: nil, trackCount: mix.tracks.count,
                                        queries: mix.queries, tracks: mix.tracks, local: true)
        }
        #if DEBUG
        DebugHarness.fileLog("[restore] página de origen: \(String(describing: contextRoute)) · contexto «\(context)»")
        #endif
        // La selección de Lua se recupera con su título: el panel la muestra al reabrir y la continuación
        // (al quedar tres pistas) sigue pidiéndose aunque la app se haya cerrado.
        if let dj = s.djId, !dj.isEmpty {
            luaSelection = LuaSelection(id: dj, title: s.context, message: nil, request: nil,
                                        batch: s.djBatch ?? 0, nextStatus: nil, trackCount: queue.count)
        }
        let t = queue[order[pos]]
        duration = t.duration
        position = t.duration > 0 ? min(s.position, max(t.duration - 1, 0)) : s.position
        restoredAt = position
        PlaybackLog.shared.log("restaurada «\(t.title)» en pausa a los \(Int(position)) s (cola de \(order.count))")
    }

    // MARK: - Control

    /// Posición al momento (para la letra), sin esperar al refresco de `position` cada 0,5 s.
    var livePosition: Double {
        let t = player.currentTime().seconds
        return t.isFinite ? t : position
    }

    func play(_ tracks: [Track], at index: Int, from context: String = "", route: Route? = nil) {
        if ConnectRemote.shared.routeQueue(tracks, at: index, shuffled: shuffle) { return }
        beginQueue(tracks, at: index, from: context, route: route)
    }

    private func beginQueue(_ tracks: [Track], at index: Int, from context: String, route: Route?,
                            handoff: (position: Double, playing: Bool, mode: RepeatMode)? = nil) {
        selectionGeneration += 1; radioRequest?.cancel(); radioPending = false; radioId = nil; radioBatch = 0; djId = nil; djBatch = 0
        luaSelection = nil; luaMix = nil
        #if DEBUG
        DebugHarness.fileLog("[cola] play \(tracks.count) pistas · desde «\(context)» · ruta \(String(describing: route))")
        #endif
        guard !tracks.isEmpty else { return }
        self.context = context
        contextRoute = route
        pendingCause = "usuario: reproducir lista (\(tracks.count) pistas)"; rawRetries.removeAll(); prematureAt.removeAll()
        let i = min(max(index, 0), tracks.count - 1)
        // Cola nueva: el punto guardado era de la pista restaurada. Sin esto, si la nueva caía en su misma posición (p. ej. la
        // primera de la lista) empezaba en ese segundo en vez de desde el principio.
        restoredAt = nil
        queue = tracks; retries.removeAll(); queueRevision &+= 1
        if let handoff {
            repeatMode = handoff.mode
            order = Array(queue.indices)
            start(at: i, handoff: (handoff.position, handoff.playing))
        } else if shuffle { order = [i] + queue.indices.filter { $0 != i }.shuffled(); start(at: 0) }
        else { order = Array(queue.indices); start(at: i) }
    }

    func startRadio(_ seed: Track, notify: Bool = true) {
        // El servidor Rust no tiene radios: sin personalización alojada, pulsar una canción solo la reproduce.
        guard API.shared.profile.personalization else {
            if current?.id != seed.id { play([seed], at: 0, from: seed.title) }
            return
        }
        radioRequest?.cancel()
        let account = Settings.shared.profileKey
        guard !account.isEmpty else { return }
        // Desde una fila suelta (búsqueda, historial…) la canción suena ya: la radio se añade detrás al llegar.
        let startsFresh = current?.id != seed.id
        if startsFresh {
            play([seed], at: 0, from: seed.title)
            shuffle = false; repeatMode = .off
        }
        // Desde ahora hasta que llegue (o falle), el autoplay no debe llenar la cola por su cuenta.
        let token = UUID(); radioToken = token; radioPending = true
        let generation = selectionGeneration
        if notify { Toast.shared.show("Preparando radio…", symbol: "dot.radiowaves.left.and.right") }
        radioRequest = Task {
            defer { if radioToken == token { radioPending = false } }
            do {
                let result = try await API.shared.startRadio(seed: seed, requestId: UUID().uuidString)
                guard !Task.isCancelled, Settings.shared.profileKey == account,
                      selectionGeneration == generation, current?.id == seed.id else { return }
                let related = result.tracks.filter { $0.id != seed.id }
                guard !related.isEmpty else { throw APIError.invalid }
                if startsFresh {
                    // La semilla ya suena: se añaden las similares al final sin cortar el audio.
                    let known = Set(queue.map(\.id))
                    let extra = related.filter { !known.contains($0.id) }
                    let first = queue.count
                    queue += extra
                    let added = Array(first..<queue.count)
                    order += shuffle ? added.shuffled() : added
                    queueRevision &+= 1
                    enqueueNext()
                } else {
                    queue = [seed] + related; order = Array(queue.indices); pos = 0
                    if let item = player.currentItem { itemPos[item] = 0 }
                    player.actionAtItemEnd = .advance
                    queueRevision &+= 1
                    enqueueNext()
                }
                context = "Radio de \(seed.title)"; contextRoute = nil
                radioId = result.id; radioBatch = result.batch
                if notify { Toast.shared.show("Radio de \(seed.title)", symbol: "dot.radiowaves.left.and.right") }
                saveState()
            } catch is CancellationError { }
            catch { if notify, Settings.shared.profileKey == account { Toast.shared.show(error.localizedDescription, symbol: "exclamationmark.triangle") } }
        }
    }

    func playShuffled(_ tracks: [Track], from context: String = "", route: Route? = nil) {
        guard !tracks.isEmpty else { return }
        if ConnectRemote.shared.routeQueue(tracks, at: Int.random(in: 0..<tracks.count), shuffled: true) { return }
        shuffle = true
        play(tracks, at: Int.random(in: 0..<tracks.count), from: context, route: route)
    }

    // MARK: - DJ Lua

    /// Guarda lo que hay que saber de la selección de Lua para seguir pidiendo tandas y para el panel.
    struct LuaSelection: Equatable {
        var id: String
        var title: String
        var message: String?
        var request: String?
        var batch: Int
        var nextStatus: String?
        var trackCount: Int
        /// Servidor nuevo (`djLua`): búsquedas devueltas por el modelo y pistas elegidas en el catálogo.
        var queries: [String] = []
        var tracks: [Track] = []
        /// `true` si la selección se resolvió en el cliente (contrato nuevo); `false` = colección `ai:` del servidor.
        var local: Bool = false
    }

    /// Última selección preparada (la muestra el panel de Lua aunque aún no se reproduzca).
    private(set) var luaSelection: LuaSelection?
    /// Selección local del contrato nuevo: se guarda para reabrir su página y restaurar la cola.
    private(set) var luaMix: LuaMix?
    /// Selección recién aplicada que el panel debe abrir como playlist (y cerrarse). El panel la consume.
    /// Solo se marca si la petición se hizo desde el panel: al reabrirlo con algo ya sonando no debe saltar.
    private(set) var luaOpen: String?
    func consumeLuaOpen() -> String? { defer { luaOpen = nil }; return luaOpen }

    /// Pide música a Lua. En servidores con `djLua` usa el contrato nuevo (sugerencias del modelo + búsqueda en el
    /// catálogo autorizado); en el servicio alojado anterior conserva el flujo de colecciones preparadas en servidor.
    func startLua(message raw: String, seed: Track?, requestId: String = UUID().uuidString,
                  attachedToPlayer: Bool = true, fromPanel: Bool = false) {
        if API.shared.profile.djLua == true {
            startServerLua(message: raw, seed: seed, attachedToPlayer: attachedToPlayer, fromPanel: fromPanel)
        } else {
            startLegacyLua(message: raw, seed: seed, requestId: requestId, attachedToPlayer: attachedToPlayer, fromPanel: fromPanel)
        }
    }

    /// `GET/POST /dj` del servidor Rust: el modelo devuelve hasta 5 búsquedas y cada una se resuelve en el catálogo
    /// por defecto del servidor (el cliente no elige fuente). La selección vive en el cliente y no corta el audio.
    private func startServerLua(message raw: String, seed: Track?, attachedToPlayer: Bool, fromPanel: Bool) {
        let prompt = LuaMixBuilder.prompt(raw, seed: seed)
        guard !prompt.isEmpty else { Toast.shared.show("Escribe qué quieres escuchar", symbol: "text.cursor"); return }
        let account = Settings.shared.profileKey
        guard !account.isEmpty else { return }
        radioRequest?.cancel()
        let generation = selectionGeneration
        luaSelection = LuaSelection(id: "", title: "Buscando canciones…", message: nil, request: prompt,
                                    batch: -1, nextStatus: "queued", trackCount: 0, local: true)
        Toast.shared.show("Lua está buscando canciones…", symbol: "sparkles")
        radioRequest = Task {
            do {
                let settings = try await API.shared.djSettings()
                guard settings.enabled, !settings.profile.isEmpty else {
                    throw APIError.http(409, "{\"message\":\"DJ Lua no está activado en este servidor.\"}")
                }
                let queries = try await API.shared.djSuggestions(profile: settings.profile, prompt: prompt)
                guard !Task.isCancelled, Settings.shared.profileKey == account else { return }
                var lists: [[Track]] = []
                for query in queries {
                    if Task.isCancelled { return }
                    lists.append(await Self.luaTracks(for: query))
                }
                guard !Task.isCancelled, Settings.shared.profileKey == account else { return }
                let tracks = LuaMixBuilder.interleave(lists)
                guard !tracks.isEmpty else {
                    throw APIError.http(422, "{\"message\":\"Lua no encontró canciones para esa petición.\"}")
                }
                let mix = LuaMix(id: UUID().uuidString.lowercased(), prompt: prompt, title: LuaMixBuilder.title(prompt),
                                 queries: queries, tracks: tracks)
                luaMix = mix
                luaSelection = LuaSelection(id: "lua:" + mix.id, title: mix.title, message: nil, request: prompt,
                                            batch: 0, nextStatus: nil, trackCount: tracks.count,
                                            queries: queries, tracks: tracks, local: true)
                guard attachedToPlayer, selectionGeneration == generation else { return }
                // La semilla que ya suena se queda como primera pista: solo se sustituye la continuación.
                let keep = (seed != nil && current?.id == seed?.id) ? current : nil
                let queueTracks = (keep.map { [$0] } ?? []) + tracks.filter { $0.id != keep?.id }
                guard !queueTracks.isEmpty else { return }
                let resumePoint = restoredAt
                selectionGeneration += 1; radioId = nil; radioBatch = 0; djId = nil; djBatch = 0
                shuffle = false; repeatMode = .off; restoredAt = nil
                queue = queueTracks; order = Array(queue.indices); queueRevision &+= 1
                context = mix.title
                contextRoute = .luaMix(mix)
                if keep != nil {
                    pos = 0
                    player.actionAtItemEnd = .advance
                    if player.currentItem != nil {
                        if let item = player.currentItem { itemPos[item] = 0 }
                        enqueueNext()
                        if !isPlaying { resume() }
                    } else {
                        restoredAt = resumePoint
                        start(at: 0)
                    }
                } else { start(at: 0) }
                saveState()
                if fromPanel { luaOpen = "lua:" + mix.id }
                Toast.shared.show("Lua ha preparado \(tracks.count) canciones", symbol: "sparkles")
            } catch is CancellationError {
                if luaSelection?.id == "" { luaSelection = nil }
            } catch {
                if luaSelection?.id == "" { luaSelection = nil }
                if Settings.shared.profileKey == account { Toast.shared.show(error.localizedDescription, symbol: "exclamationmark.triangle") }
            }
        }
    }

    /// Busca una sugerencia en todas las fuentes autorizadas. Si no hay pistas pero sí un artista o álbum, usa sus canciones.
    private static func luaTracks(for query: String) async -> [Track] {
        guard let r = try? await API.shared.search(query) else { return [] }
        if !r.tracks.isEmpty { return Array(r.tracks.prefix(8)) }
        if let artist = r.artists.first(where: { !$0.id.isEmpty }),
           let tracks = try? await API.shared.artistTracks(artist.id), !tracks.isEmpty {
            return Array(tracks.prefix(8))
        }
        if let album = r.albums.first(where: { !$0.id.isEmpty }),
           let detail = try? await API.shared.album(album.id), !detail.enriched.isEmpty {
            return Array(detail.enriched.prefix(8))
        }
        return []
    }

    /// `POST /dj` (servicio alojado anterior): pide una selección a Lua. `seed` es la canción de referencia.
    /// No corta el audio actual: publica la colección al crearse y sondea hasta la primera tanda.
    private func startLegacyLua(message raw: String, seed: Track?, requestId: String, attachedToPlayer: Bool, fromPanel: Bool) {
        let cleaned = raw.replacingOccurrences(of: "\n", with: " ").trimmingCharacters(in: .whitespacesAndNewlines)
        let message = String(cleaned.prefix(500))
        guard !message.isEmpty else { Toast.shared.show("Escribe qué quieres escuchar", symbol: "text.cursor"); return }
        let account = Settings.shared.profileKey
        guard !account.isEmpty else { return }
        radioRequest?.cancel()
        // Solo la generación de la selección decide si se aplica: que la canción que sonaba avance o cambie
        // mientras Lua prepara la lista no invalida la petición (es una acción explícita del usuario).
        let generation = selectionGeneration
        let exclude = Array(order.map { queue[$0].id }.suffix(200))
        luaMix = nil
        luaSelection = LuaSelection(id: "", title: "Preparando…", message: nil, request: message,
                                    batch: -1, nextStatus: "queued", trackCount: 0)
        Toast.shared.show("Lua está preparando la selección…", symbol: "sparkles")
        radioRequest = Task {
            do {
                let created = try await API.shared.createDJ(message: message, seed: seed, exclude: exclude, requestId: requestId)
                guard !Task.isCancelled, Settings.shared.profileKey == account else { return }
                luaSelection = LuaSelection(id: created.id, title: created.title, message: created.message, request: created.request,
                                            batch: created.batch, nextStatus: created.nextStatus, trackCount: created.trackCount)
                let result = (created.status == "ready" && !created.tracks.isEmpty)
                    ? created
                    : try await API.shared.dj(id: created.id, batch: 0)
                guard !Task.isCancelled, Settings.shared.profileKey == account else { return }
                luaSelection = LuaSelection(id: result.id, title: result.title, message: result.message, request: result.request,
                                            batch: result.batch, nextStatus: result.nextStatus, trackCount: result.trackCount)
                // Se aplica en cuanto hay pistas: la cola arranca ya y la ampliación sigue en el servidor
                // (`prepareAutoplay` la va pidiendo al quedar tres canciones).
                guard attachedToPlayer, !result.tracks.isEmpty, selectionGeneration == generation else { return }
                // La semilla que ya suena se queda como primera pista: solo se sustituye la continuación.
                // Si estaba en pausa (o restaurada del cierre anterior) se empieza a reproducir igualmente:
                // ha sido una petición explícita del usuario.
                let keep = (seed != nil && current?.id == seed?.id) ? current : nil
                let tracks = (keep.map { [$0] } ?? []) + result.tracks.filter { $0.id != keep?.id }
                let resumePoint = restoredAt          // punto guardado, si se conserva la pista restaurada
                selectionGeneration += 1; radioId = nil; radioBatch = 0
                djId = result.id; djBatch = result.batch
                luaMix = nil
                shuffle = false; repeatMode = .off; restoredAt = nil
                queue = tracks; order = Array(queue.indices); queueRevision &+= 1
                context = result.title.isEmpty ? "Lua" : result.title
                contextRoute = .playlist(result.id)
                if keep != nil {
                    pos = 0
                    player.actionAtItemEnd = .advance
                    if player.currentItem != nil {
                        if let item = player.currentItem { itemPos[item] = 0 }
                        enqueueNext()
                        if !isPlaying { resume() }
                    } else {
                        // Restaurada al abrir la app (aún sin item): se crea y empieza en el punto guardado.
                        restoredAt = resumePoint
                        start(at: 0)
                    }
                } else { start(at: 0) }
                saveState()
                // El panel se cierra y se abre la playlist generada (en móvil la hoja ocupa toda la pantalla).
                if fromPanel { luaOpen = result.id }
                if let m = result.message, !m.isEmpty { Toast.shared.show(m, symbol: "sparkles") }
            } catch is CancellationError {
                luaSelection = nil
            } catch {
                luaSelection = nil
                if Settings.shared.profileKey == account { Toast.shared.show(error.localizedDescription, symbol: "exclamationmark.triangle") }
            }
        }
    }

    /// Refresca el estado de la selección del panel (sin esperar a que haya pistas).
    func refreshLua() async {
        guard let id = luaSelection?.id, !id.isEmpty, !id.hasPrefix("lua:") else { return }
        guard let r = await API.shared.djSnapshot(id: id) else { return }
        luaSelection = LuaSelection(id: r.id, title: r.title, message: r.message, request: r.request,
                                    batch: r.batch, nextStatus: r.nextStatus, trackCount: r.trackCount)
    }

    /// Descarta el contexto de Lua (al cerrar la selección o cambiar de cola).
    func clearLua() { luaSelection = nil; luaMix = nil }

    /// Sustituye la cola desde el dispositivo controlador sin reutilizar las URLs de audio de ese dispositivo.
    func playRemoteQueue(_ tracks: [Track], at index: Int, shuffled: Bool,
                         handoff: (position: Double, playing: Bool, mode: RepeatMode)? = nil) {
        guard !tracks.isEmpty, tracks.indices.contains(index) else { return }
        luaSelection = nil      // una selección enviada desde la web abandona el contexto de Lua
        luaMix = nil
        shuffle = shuffled
        beginQueue(tracks, at: index, from: "DuoMusic Connect", route: nil, handoff: handoff)
        PlaybackLog.shared.log("cola enviada desde otro dispositivo (\(tracks.count) pistas)")
    }

    // MARK: - Temporizador

    /// Pausa dentro de `minutes` minutos; `nil` = al terminar la canción actual.
    func setSleepTimer(minutes: Int?) {
        sleepTask?.cancel(); sleepTask = nil
        if let minutes {
            let at = Date().addingTimeInterval(Double(minutes) * 60)
            sleepAt = at; sleepAfterTrack = false
            PlaybackLog.shared.log("temporizador: pausa en \(minutes) min")
            sleepTask = Task { [weak self] in
                try? await Task.sleep(for: .seconds(Double(minutes) * 60))
                guard !Task.isCancelled, let self else { return }
                PlaybackLog.shared.log("temporizador: pausa")
                self.sleepAt = nil; self.pause()
            }
        } else {
            sleepAt = nil; sleepAfterTrack = true
            PlaybackLog.shared.log("temporizador: pausa al terminar la canción")
        }
    }
    func cancelSleepTimer() { sleepTask?.cancel(); sleepTask = nil; sleepAt = nil; sleepAfterTrack = false }

    func correctJamRate(_ value:Double){
        guard player.rate > 0, player.timeControlStatus == .playing else {return}
        let speed=Float(value)
        if abs(player.rate-speed)>0.004 {player.rate=speed}
    }
    func toggle() {
        if let room=JamSession.shared.room {JamSession.shared.command(room.playing ? "pause":"play");return}
        guard current != nil else { return }
        // Se decide por lo que ve el usuario: durante un corte de red AVPlayer está en pausa aunque la app «siga sonando»
        PlaybackLog.shared.log("usuario: \(isPlaying ? "pausar" : "reproducir")")
        if isPlaying { pause() } else { resume() }
    }
    func resume() {
        // Restaurada al abrir la app: todavía no hay item; se crea ahora y empieza donde se quedó
        if player.currentItem == nil, restoredAt != nil, order.indices.contains(pos) { pendingCause = "usuario: reanudar la última reproducción"; start(at: pos); return }
        wantsPlayback = true
        activateSession(); player.play()
    }
    func pause() {
        wantsPlayback = false
        ListeningHistory.shared.sample(track: current, playing: false)
        stallTask?.cancel(); isStalled = false      // pausar a mano cancela la espera de un corte de red
        player.pause()
        isPlaying = false; isBuffering = false
        saveState()
    }

    func next(cause: String = "usuario: siguiente") {
        pendingCause = cause
        guard let np = nextPos() else { pendingCause = nil; player.pause(); seek(to: 0); return }
        let items = player.items()
        if items.count > 1, itemPos[items[1]] == np { player.advanceToNextItem() } else { start(at: np) }
    }

    func previous(cause: String = "usuario: anterior") {
        if position > 3 || pos <= 0 { seek(to: 0); return }
        pendingCause = cause
        start(at: pos - 1)
    }

    func seek(to seconds: Double) {
        position = seconds
        if restoredAt != nil, player.currentItem == nil { restoredAt = seconds; return }
        player.seek(to: CMTime(seconds: seconds, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
        pushNowPlaying()
    }

    /// Como `seek(to:)`, pero no vuelve hasta que AVPlayer ha terminado el salto: así la posición que se publica a Connect es la real.
    func seekSettled(to seconds: Double) async {
        position = seconds
        if restoredAt != nil, player.currentItem == nil { restoredAt = seconds; return }
        _ = await player.seek(to: CMTime(seconds: seconds, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
        pushNowPlaying()
    }

    /// Software gain of this player; never changes the iPhone system volume.
    var remoteVolume: Double { Double(player.volume) }
    func setRemoteVolume(_ value: Double) { player.volume = Float(min(1, max(0, value))) }

    func toggleShuffle() {
        shuffle.toggle()
        guard order.indices.contains(pos) else { return }
        let cur = order[pos]
        if shuffle { order = [cur] + queue.indices.filter { $0 != cur }.shuffled(); pos = 0 }
        else { order = Array(queue.indices); pos = cur }
        if let it = player.currentItem { itemPos[it] = pos }      // la posición del item actual cambia con el orden
        enqueueNext()
    }

    func cycleRepeat() {
        repeatMode = repeatMode == .off ? .all : (repeatMode == .all ? .one : .off)
        player.actionAtItemEnd = repeatMode == .one ? .none : .advance
        enqueueNext()
    }

    func addNext(_ t: Track) {
        if JamSession.shared.room != nil {JamSession.shared.add(t,next:true);return}
        guard current != nil else { play([t], at: 0); return }
        queue.append(t); order.insert(queue.count - 1, at: pos + 1); enqueueNext()
    }
    func addToQueue(_ t: Track) {
        if JamSession.shared.room != nil {JamSession.shared.add(t);return}
        guard current != nil else { play([t], at: 0); return }
        queue.append(t); order.append(queue.count - 1); enqueueNext()
    }
    /// Quita una pista de «a continuación» (`p` = posición en el orden de reproducción).
    func removeUpcoming(at p: Int) {
        guard p > pos, order.indices.contains(p) else { return }
        order.remove(at: p)
        pruneQueue()
        enqueueNext()
    }

    /// Reordena «a continuación» (desplazamientos relativos a la lista de `upcoming`).
    func moveUpcoming(from: IndexSet, to: Int) {
        guard pos >= 0, pos + 1 < order.count else { return }
        var up = Array(order[(pos + 1)...])
        up.move(fromOffsets: from, toOffset: to)
        order.replaceSubrange((pos + 1)..., with: up)
        enqueueNext()
    }

    func clearUpcoming() {
        guard pos >= 0, pos + 1 < order.count else { return }
        order.removeSubrange((pos + 1)...)
        pruneQueue()
        enqueueNext()
    }

    /// Deleted entries must not return when shuffle is turned on/off. Keep the
    /// original unshuffled order of retained entries, without replacing AVPlayer's item.
    private func pruneQueue() {
        let retained = Set(order)
        let oldIndices = queue.indices.filter { retained.contains($0) }
        let remap = Dictionary(uniqueKeysWithValues: oldIndices.enumerated().map { ($0.element, $0.offset) })
        queue = oldIndices.map { queue[$0] }
        order = order.compactMap { remap[$0] }
    }

    func jump(to p: Int) { if order.indices.contains(p) { pendingCause = "usuario: saltar en la cola"; start(at: p) } }

    func stop(keepQueue: Bool = false) {
        cancelPlaybackRestore()
        if keepQueue { saveState(sync: true) }
        selectionGeneration += 1; radioRequest?.cancel(); radioPending = false; radioId = nil; radioBatch = 0; djId = nil; djBatch = 0
        luaSelection = nil; luaMix = nil
        contextRoute = nil
        ListeningHistory.shared.finish()
        player.pause(); clearItems(); hlsOff.removeAll(); nativeOffTracks.removeAll(); nativeUnindexedTracks.removeAll()
        queue = []; order = []; pos = -1; position = 0; duration = 0; streamInfo = nil; restoredAt = nil
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        if !keepQueue { saveState() }
    }

    // MARK: - Cambios de calidad

    /// Calidad, audio espacial o red han cambiado: la canción que suena sigue con su variante (rehacerla a mitad produce un corte)
    /// y la nueva se pide desde la siguiente, que ya estaba precargada con el ajuste anterior y se rehace. Con un pequeño retardo
    /// para no rehacerla a cada toque del selector.
    private func audioSettingsChanged(network: Bool) {
        qualityTask?.cancel()
        qualityTask = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(700))
            guard !Task.isCancelled, current != nil, order.indices.contains(pos) else { return }
            PlaybackLog.shared.log("\(network ? "red cambiada" : "ajuste de audio cambiado"): pide \(Settings.shared.audioSummary()) desde la siguiente canción")
            enqueueNext()
        }
    }

    /// Calidad real de la variante que está sonando (cabeceras del servidor).
    private func fetchStreamInfo(for t: Track) {
        guard let it = player.currentItem, let url = itemURL[it] else { return }
        if let local = itemLocal[it] { streamInfo = local; return }      // copia guardada: se sabe sin red
        Task(priority: .utility) {
            // Las cabeceras ya llegaron con el índice HLS (64 KB): sin otra petición HEAD
            let known = HLSLoader.isHLS(it) ? HLSLoader.shared.streamInfo(for: url) : nil
            let info = known != nil ? known : await API.shared.streamInfo(url)
            guard self.current?.id == t.id, self.itemURL[self.player.currentItem ?? it] == url else { return }
            self.streamInfo = info
            if let i = info, i.isAtmosFallback {
                PlaybackLog.shared.log("Atmos: «\(t.title)» no tiene nivel \(Settings.spatialName(i.requested ?? "")); se entrega \(Settings.spatialName(i.level ?? "")) (disponibles: \(i.available.map(Settings.spatialName).joined(separator: ", ")))")
            }
            if info?.decrypted == false { self.rescueRaw(t) }
        }
    }

    // MARK: - Cola interna

    private func nextPos() -> Int? {
        let n = pos + 1
        if n < order.count { return n }
        return repeatMode == .all && !order.isEmpty ? 0 : nil
    }

    private func start(at p: Int, handoff: (position: Double, playing: Bool)? = nil) {
        guard order.indices.contains(p) else { return }
        resumeTask?.cancel()
        // Reanudar la pista restaurada: empieza en el punto guardado. Cualquier otra pista, desde el principio.
        let from = handoff?.position ?? (p == pos ? restoredAt : nil)
        restoredAt = nil
        pos = p
        clearItems()
        let first = makeItem(at: p)
        if let from, from > (handoff == nil ? 1 : 0) { first.seek(to: CMTime(seconds: from, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero, completionHandler: nil) }
        player.insert(first, after: nil)
        syncStallPolicy()
        player.actionAtItemEnd = repeatMode == .one ? .none : .advance
        activateSession()
        wantsPlayback = handoff?.playing ?? true
        if let it = player.currentItem { currentRef = it }
        PlaybackLog.shared.log("empieza «\(queue[order[p]].title)» — \(pendingCause ?? "automático") · \(Settings.shared.audioSummary())")
        pendingCause = nil; endedItem = nil      // la causa se consume aquí (cambio hecho por una acción directa)
        #if DEBUG
        playStart = CFAbsoluteTimeGetCurrent(); playMarked = false; preciseMarked = false
        // Marca exacta: cuando el reloj de la pista empieza a avanzar (timeControlStatus dice «reproduciendo» antes de tener datos)
        Task { @MainActor in
            let started = playStart
            for _ in 0..<1500 where !preciseMarked && playStart == started {
                if player.currentTime().seconds > 0.02 { preciseMarked = true; print("[tiempo] suena (exacto) a los \(Int((CFAbsoluteTimeGetCurrent() - started) * 1000)) ms de pulsar"); break }
                try? await Task.sleep(for: .milliseconds(10))
            }
        }
        #endif
        if wantsPlayback { player.play() } else { player.pause() }
        resetTrackState()
        enqueueNext()
        trackChanged()
        if let from, from > 1 { position = from }
    }

    /// Los items que AVQueuePlayer ya soltó (pistas terminadas) no deben seguir en los diccionarios ni con su observador.
    private func purgeFinishedItems() {
        let live = player.items()
        for it in Array(itemPos.keys) where !live.contains(where: { $0 === it }) {
            forget(it)
        }
    }

    /// Suelta todo lo asociado a un item (observadores y diccionarios): si no, el item y su audio en memoria no se liberan.
    private func forget(_ it: AVPlayerItem) {
        statusObs[it] = nil; itemPos[it] = nil; itemURL[it] = nil; itemTrack[it] = nil; itemLocal[it] = nil
        nativeItems.remove(it)
        #if DEBUG
        debugObs[it] = nil
        #endif
    }

    private func clearItems() {
        for it in player.items() { forget(it) }
        player.removeAllItems()
    }

    /// Mantiene en el reproductor la pista actual y la siguiente (precarga: empieza sin esperas). Si la precargada sigue siendo
    /// la que toca (misma posición, pista y variante), se conserva con lo que ya ha descargado: cambiar algo más adelante en la
    /// cola, añadir al final o pasar de «sin repetir» a «repetir todo» ya no la tira y la vuelve a pedir.
    private func enqueueNext() {
        guard let cur = player.currentItem else { return }
        let np = repeatMode == .one ? nil : nextPos()
        let next = np.map { queue[order[$0]] }
        let others = player.items().filter { $0 !== cur }
        if let np, let next, others.count == 1, let it = others.first, itemPos[it] == np, itemTrack[it] == next.id,
           itemURL[it] == audioURL(for: next),
           !(nativeItems.contains(it) && !canUseNative(next, safe: false)) {
            #if DEBUG
            print("[precarga] se conserva «\(next.title)»")
            #endif
            return
        }
        #if DEBUG
        if !others.isEmpty { print("[precarga] se rehace (era \(others.compactMap { itemTrack[$0] }), toca \(np.map { queue[order[$0]].id } ?? "nada"))") }
        #endif
        for it in others { forget(it); player.remove(it) }
        if let np, canPreloadNext() { player.insert(makeItem(at: np), after: cur) }      // si no, la añade `tick` cuando se pueda
    }

    private func audioURL(for t: Track, safe: Bool = false) -> URL {
        let s = Settings.shared
        return API.shared.audioURL(id: t.id, quality: safe ? "320" : s.currentQuality(), spatial: safe ? nil : s.currentSpatial())
    }

    /// ¿Se puede intentar la lista HLS nativa del servidor (`layout=hls`) para esta pista?
    private func canUseNative(_ t: Track, safe: Bool) -> Bool {
        HLSLoader.enabled && !safe && retries[t.id, default: 0] == 0
            && !nativeOffTracks.contains(t.id) && nativeOffProfile != Settings.shared.profileKey
    }

    /// La siguiente pista se precarga cuando no le quita red a la actual: si ya está entera en el búfer, hay medio minuto de
    /// colchón o queda menos de un minuto.
    private func canPreloadNext() -> Bool {
        currentComplete || networkFree() || (duration > 0 && duration - position < 60)
    }

    /// ¿Le sobra red a la pista actual? Con medio minuto en el búfer ya no hay prisa.
    private func networkFree() -> Bool { bufferedAhead() >= 30 }

    private func makeItem(at p: Int, safe: Bool = false) -> AVPlayerItem {
        let t = queue[order[p]]
        let url = audioURL(for: t, safe: safe)
        // Ruta anterior (HLS generado en el dispositivo / fMP4 directo). Se usa como red de seguridad cuando la lista
        // HLS nativa del servidor (`layout=hls`, nodo ≥ 1.14.2) no está disponible.
        let direct = !API.shared.profile.hosted || safe || retries[t.id, default: 0] > 0
        let asset: AVURLAsset
        let s = Settings.shared
        // Ya escuchada y guardada (`SongCache`) con calidad igual o mejor: se lee del disco. Tras un fallo, por la red.
        let downloaded = safe || retries[t.id, default: 0] > 0 ? nil : OfflineCopies.shared.local(t.id, account: s.profileKey)
        let local = downloaded ?? (direct ? nil : SongCache.shared.lookup(id: t.id, quality: s.currentQuality(), spatial: s.currentSpatial()))
        var native = false
        var nativePlaylist: URL?
        let canNative = canUseNative(t, safe: safe)
        if let local {
            asset = AVURLAsset(url: local.file)
            PlaybackLog.shared.log("«\(t.title)» desde la caché (\(local.info.codec) \(local.info.bitrate) kbps)")
        } else if canNative {
            // Lista HLS VOD del servidor: AVPlayer nativo (la lista y los segmentos con la misma sesión vía `playerOptions`).
            let playlist = API.shared.hlsURL(from: url)
            asset = AVURLAsset(url: playlist, options: API.shared.playerOptions)
            nativePlaylist = playlist
            native = true
        } else if !direct, HLSLoader.enabled, !hlsOff.contains(t.id), !nativeUnindexedTracks.contains(t.id),
                  !HLSLoader.shared.isUnindexed(url) {
            // Red de seguridad: HLS generado en el dispositivo con el índice de la pista.
            asset = AVURLAsset(url: HLSLoader.shared.assetURL(for: url), options: API.shared.playerOptions)
            asset.resourceLoader.setDelegate(HLSLoader.shared, queue: HLSLoader.shared.queue)
        } else {
            asset = AVURLAsset(url: url, options: API.shared.playerOptions)
        }
        let item = AVPlayerItem(asset: asset)
        if native { nativeItems.insert(item) }
        itemPos[item] = p; itemURL[item] = url; itemTrack[item] = t.id; itemLocal[item] = local?.info
        if let nativePlaylist { validateNative(item, playlist: nativePlaylist) }
        #if DEBUG
        // Fases del arranque (ms desde que se crea el item): estado listo, primeros datos, buffer suficiente
        let t0 = CFAbsoluteTimeGetCurrent(); var seen = Set<String>()
        func mark(_ n: String) { if seen.insert(n).inserted { print("[fase] \(n) a los \(Int((CFAbsoluteTimeGetCurrent() - t0) * 1000)) ms") } }
        // KVO avisa desde cualquier hebra: las marcas se apuntan en la principal
        debugObs[item] = [
            item.observe(\.status, options: [.new]) { i, _ in if i.status == .readyToPlay { Task { @MainActor in mark("item listo (readyToPlay)") } } },
            item.observe(\.loadedTimeRanges, options: [.new]) { i, _ in if let r = i.loadedTimeRanges.first?.timeRangeValue, r.duration.seconds > 0 { let d = r.duration.seconds; Task { @MainActor in mark("primeros datos cargados (\(String(format: "%.1f", d)) s)") } } },
            item.observe(\.isPlaybackLikelyToKeepUp, options: [.new]) { i, _ in if i.isPlaybackLikelyToKeepUp { Task { @MainActor in mark("buffer suficiente (likelyToKeepUp)") } } },
        ]
        #endif
        statusObs[item] = item.observe(\.status, options: [.new]) { [weak self] it, _ in
            let st = it.status
            Task { @MainActor in
                if st == .failed {
                    if self?.nativeItems.contains(it) == true { self?.nativeHLSFailed(it); return }
                    if self?.itemLocal[it] != nil, downloaded == nil { SongCache.shared.remove(id: t.id); PlaybackLog.shared.log("caché: «\(t.title)» dañada, se quita") }
                    self?.handleFailure(it)
                }
                else if st == .readyToPlay, let p = self?.itemPos[it], p == self?.pos, let id = self?.current?.id {
                    self?.retries[id] = nil
                    // HLS: un `play()` anterior a estar listo se pierde (timeControlStatus dice «reproduciendo» y el reloj sigue a 0).
                    // Se repite si no lo ha pausado el usuario.
                    if let self, HLSLoader.isHLS(it) || self.nativeItems.contains(it), self.player.currentItem === it, self.player.timeControlStatus != .paused { self.player.play() }
                }
            }
        }
        return item
    }

    // MARK: - Eventos

    /// HLS espera por segmentos (empieza en cuanto tiene el primero) y, si se queda sin datos tras un salto o un corte, solo
    /// reanuda sola con `automaticallyWaitsToMinimizeStalling`: con «false» se queda parada con el reloj a 0.
    /// Pistas que en esta sesión no se pudieron servir por HLS (lista fallida): van por progresiva.
    @ObservationIgnored private var hlsOff: Set<String> = []
    /// Items que están usando la lista HLS nativa del servidor (`layout=hls`), no el `HLSLoader` local.
    @ObservationIgnored private var nativeItems: Set<AVPlayerItem> = []
    /// Pistas donde la lista nativa (`layout=hls`) falló en esta sesión (422, error transitorio…): esa pista va por la ruta de siempre.
    @ObservationIgnored private var nativeOffTracks: Set<String> = []
    /// Pistas con 422 `AUDIO_NOT_SUPPORTED` (sin índice `sidx`): tampoco tiene sentido generar la lista HLS en el dispositivo.
    @ObservationIgnored private var nativeUnindexedTracks: Set<String> = []
    /// Perfil donde el servidor no soporta `layout=hls` (nodo antiguo, 404/400…): todo va por la ruta de siempre.
    @ObservationIgnored private var nativeOffProfile = ""

    /// `HLSLoader` no pudo servir la lista de `url`: esa pista pasa a progresiva (la actual se rehace donde iba; la precargada,
    /// se vuelve a preparar).
    private func hlsUnavailable(_ url: URL) {
        guard let it = player.items().first(where: { itemURL[$0] == url && HLSLoader.isHLS($0) }), let p = itemPos[it], order.indices.contains(p) else { return }
        let t = queue[order[p]]
        hlsOff.insert(t.id)
        PlaybackLog.shared.log("⚠︎ «\(t.title)»: sin lista HLS (sin índice o sin red); se reproduce de forma progresiva")
        guard it === player.currentItem else { enqueueNext(); return }
        let resume = position, wasPaused = player.timeControlStatus == .paused && !isPlaying
        clearItems()
        let n = makeItem(at: p)
        player.insert(n, after: nil); syncStallPolicy()
        if resume > 1 { n.seek(to: CMTime(seconds: resume, preferredTimescale: 600), completionHandler: nil) }
        currentRef = n
        if !wasPaused { player.play() }
        enqueueNext()
    }

    private func syncStallPolicy() {
        let wait = player.currentItem.map { nativeItems.contains($0) || HLSLoader.isHLS($0) } ?? false
        if player.automaticallyWaitsToMinimizeStalling != wait { player.automaticallyWaitsToMinimizeStalling = wait }
    }

    enum NativeFailure { case track, server, transient }

    /// Comprueba la lista HLS nativa en paralelo con AVPlayer: un nodo antiguo responde 400/404 y AVFoundation puede quedarse
    /// reintentando sin marcar el item como fallido; con el resultado se cae a la ruta de siempre sin esperar.
    private func validateNative(_ item: AVPlayerItem, playlist: URL) {
        Task(priority: .userInitiated) { [weak self] in
            let result = await API.shared.probeHLS(playlist)
            guard let self, self.nativeItems.contains(item) else { return }
            switch result {
            case .ready: break
            case .unsupportedTrack(let code): self.nativeHLSFailed(item, status: code, kind: .track)
            case .unsupportedServer(let code): self.nativeHLSFailed(item, status: code, kind: .server)
            case .unauthorized(let code), .unavailable(let code): self.nativeHLSFailed(item, status: code, kind: .transient)
            }
        }
    }

    /// La lista HLS nativa (`layout=hls`) del servidor no se pudo cargar (nodo antiguo 400/404, pista sin índice 422 o
    /// error): se cambia a la ruta de siempre (HLSLoader/progresiva) sin pasar por el reintento de errores.
    private func nativeHLSFailed(_ item: AVPlayerItem, status supplied: Int? = nil, kind: NativeFailure? = nil) {
        guard nativeItems.remove(item) != nil, let p = itemPos[item], order.indices.contains(p) else { return }
        let t = queue[order[p]]
        let status = supplied ?? Self.httpStatus(of: item)
        let failure: NativeFailure
        if let kind { failure = kind }
        else if status == 422 { failure = .track }
        else if [400, 404, 405, 410, 415, 501].contains(status) { failure = .server }
        else { failure = .transient }
        // 422 AUDIO_NOT_SUPPORTED es de esta pista (sin índice, también sin HLSLoader); 400/404… es del nodo y se deja de
        // intentar el HLS nativo en este perfil; un fallo transitorio desactiva el nativo solo para esta pista y cae a la ruta
        // de siempre sin repetir el bucle.
        let reason: String
        switch failure {
        case .track: nativeOffTracks.insert(t.id); nativeUnindexedTracks.insert(t.id); reason = "pista sin índice"
        case .server: nativeOffProfile = Settings.shared.profileKey; reason = "nodo sin layout=hls"
        case .transient: nativeOffTracks.insert(t.id); reason = "fallo de red o de la lista"
        }
        PlaybackLog.shared.log("«\(t.title)»: lista HLS nativa no disponible (HTTP \(status), \(reason)); se usa la ruta progresiva de siempre")
        guard item === player.currentItem else {
            forget(item); player.remove(item); enqueueNext(); return
        }
        let resume = position
        clearItems()
        let replacement = makeItem(at: p)
        player.insert(replacement, after: nil); syncStallPolicy()
        if resume > 1 { replacement.seek(to: CMTime(seconds: resume, preferredTimescale: 600), completionHandler: nil) }
        currentRef = replacement
        if wantsPlayback { player.play() }
        enqueueNext()
    }

    private static func httpStatus(of item: AVPlayerItem) -> Int {
        if let ev = item.errorLog()?.events.last, ev.errorStatusCode > 0 { return ev.errorStatusCode }
        if let err = item.error as NSError? {
            if let status = err.userInfo["HTTPStatus"] as? Int { return status }
            if let underlying = err.userInfo[NSUnderlyingErrorKey] as? NSError {
                if let status = underlying.userInfo["HTTPStatus"] as? Int { return status }
            }
        }
        return 0
    }

    private func currentItemChanged() {
        guard let it = player.currentItem, let p = itemPos[it], p != pos, order.indices.contains(p) else { return }
        // ¿Por qué ha cambiado la pista? Se anota siempre: es la clave para localizar saltos inesperados.
        let prev = lastTitle.isEmpty ? "—" : "«\(lastTitle)»"
        let next = "→ «\(queue[order[p]].title)»"
        let posTxt = "\(Int(lastPos)) s de \(Int(lastDur)) s"
        if pendingCause == nil, resumeAfterEarlyEnd() { return }       // final anticipado o salto inesperado: se reanuda en vez de saltar
        if let cause = pendingCause { PlaybackLog.shared.log("cambio de pista (\(cause)): \(prev) a los \(posTxt) \(next)") }
        else if let e = endedItem, e === currentRef { PlaybackLog.shared.log("cambio de pista (fin natural): \(prev) \(posTxt) \(next)\(lastDur - lastPos > 4 ? "  ⚠︎ TERMINÓ ANTES DE TIEMPO" : "")") }
        else {
            var extra = ""
            if let ev = currentRef?.errorLog()?.events.last { extra = " · errorLog: HTTP \(ev.errorStatusCode) \(ev.errorComment ?? "")" }
            if let err = currentRef?.error { extra += " · error: \(err.localizedDescription)" }
            PlaybackLog.shared.log("⚠︎ SALTO INESPERADO de pista: \(prev) a los \(posTxt) \(next)\(extra)")
        }
        let byUser = pendingCause?.hasPrefix("usuario") == true
        pendingCause = nil; endedItem = nil; currentRef = it
        // Temporizador «al terminar la canción»: la siguiente queda cargada y en pausa
        if sleepAfterTrack, !byUser {
            sleepAfterTrack = false; wantsPlayback = false      // el temporizador manda: no se reanuda sola
            player.pause(); isPlaying = false
            PlaybackLog.shared.log("temporizador: pausa al terminar la canción")
        }
        pos = p
        resetTrackState()      // antes de decidir la precarga: si no, se usaba el estado de la pista anterior (entera, final cerca)
        purgeFinishedItems()
        enqueueNext()
        trackChanged()
        if it.status == .failed { handleFailure(it) }      // falló mientras estaba precargado: nadie lo había tratado
        // Encadenado: AVQueuePlayer puede dejar la nueva pista en pausa (0:00) y la música no seguía.
        if wantsPlayback, player.timeControlStatus == .paused {
            PlaybackLog.shared.log("encadenado: la pista nueva estaba en pausa; se reanuda")
            player.play()
        }
    }

    /// Red de seguridad: si AVFoundation da la pista por terminada mucho antes de su duración (red lenta, fichero a medias), se
    /// rehace el item y se sigue desde donde iba, pero solo cuando ya están descargados los datos de ese punto: si no, el item
    /// nuevo vería la misma duración corta y volvería a terminar al instante. Devuelve `true` si se reanuda.
    private func resumeAfterEarlyEnd() -> Bool {
        guard order.indices.contains(pos), let ended = endedItem ?? currentRef else { return false }
        let t = queue[order[pos]]
        // Duración esperada: la que conocía el item (la de su índice) o la del catálogo
        let known = ended.duration.seconds
        let expected = known.isFinite && known > 0 ? max(known, t.duration) : t.duration
        let prev = prematureAt[t.id] ?? (0, -10)
        guard expected > 15, lastPos < expected - max(8, expected * 0.1), prev.n < 12 else { return false }
        prematureAt[t.id] = (prev.n + 1, lastPos)
        if prev.n >= 3 { retries[t.id] = max(retries[t.id, default: 0], 1) }      // a partir de la 4.ª, sin HLS: AVPlayer directo
        PlaybackLog.shared.log("⚠︎ «\(t.title)» terminó a los \(Int(lastPos)) s de unos \(Int(expected)) s (red lenta o fichero a medias): se reanuda desde ahí cuando haya datos (intento \(prev.n + 1))")
        let resume = lastPos, id = t.id
        clearItems()
        currentRef = nil; endedItem = nil
        isBuffering = true
        resumeTask?.cancel()
        resumeTask = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(500))
            guard !Task.isCancelled, current?.id == id, player.currentItem == nil else { return }
            let it = makeItem(at: pos)
            player.insert(it, after: nil); syncStallPolicy()
            it.seek(to: CMTime(seconds: resume, preferredTimescale: 600), completionHandler: nil)
            currentRef = it
            player.play(); enqueueNext()
        }
        return true
    }

    private func itemEnded(_ item: AVPlayerItem?) {
        guard let item else { return }
        if item === player.currentItem { endedItem = item; PlaybackLog.shared.log("fin del audio: «\(lastTitle)» \(Int(lastPos)) s de \(Int(lastDur)) s") }
        guard item === player.currentItem else { return }
        if JamSession.shared.room != nil {JamSession.shared.ended();return}
        if repeatMode == .one { seek(to: 0); player.play(); return }
        // Sin la siguiente precargada (se espera a que la actual esté descargada) el reproductor se queda vacío y no hay cambio
        // de pista que lo detecte: se decide aquí si era un final anticipado o se empieza la siguiente.
        guard player.items().count < 2 else { return }
        Task { @MainActor in
            guard self.player.currentItem == nil || self.player.currentItem === item, self.endedItem === item else { return }
            if self.resumeAfterEarlyEnd() { return }
            if let np = self.nextPos() { self.pendingCause = "fin natural (sin precarga)"; self.start(at: np) }
        }
    }

    private func resetTrackState() { position = 0; duration = 0; currentComplete = false }

    private func trackChanged() {
        ListeningHistory.shared.finish()
        position = 0; duration = 0; streamInfo = nil; lastError = nil; artwork = nil; artworkFor = nil
        // Pistas del mismo álbum comparten carátula animada: si ya se conoce, se queda (el vídeo sigue sin cortarse)
        let known = current.flatMap { MotionIndex.shared.lookup(MotionIndex.albumKey($0)) } ?? nil
        if motion != known { motion = known }
        animSquare = nil; animTall = nil; animReady = false
        startupDone = false; heavyDone = false; currentComplete = false
        guard let t = current else { audioNeedsNetwork = false; return }
        saveState()
        LibraryStore.shared.recordPlayed(t)
        loadArtwork(for: t, cachedOnly: true)      // si la portada ya está decodificada, la pantalla de bloqueo la tiene ya
        pushNowPlaying()
        beginStartup(for: t)
    }

    /// Orden de prioridades: 1) audio de la pista actual; 2) cuando suena con ~12 s de colchón (o pasan 10 s), lo ligero:
    /// carátula de bloqueo y calidad real; 3) cuando la pista está entera (o la red es rápida): siguiente pista, calentar las
    /// dos de después y carátulas animadas (ver `updateNetworkPriority`).
    private func beginStartup(for t: Track) {
        audioNeedsNetwork = true
        gateTask?.cancel()
        gateTask = Task { @MainActor in
            let deadline = Date().addingTimeInterval(10)
            while !Task.isCancelled, Date() < deadline {
                if position > 0.3, bufferedAhead() >= 12 { break }
                try? await Task.sleep(for: .milliseconds(250))
            }
            guard !Task.isCancelled, current?.id == t.id else { return }
            startupDone = true
            #if DEBUG
            print("[fase] audio sonando con colchón de \(Int(bufferedAhead())) s: carátula y calidad")
            #endif
            loadArtwork(for: t)
            fetchStreamInfo(for: t)
            loadMotion(for: t)      // con el audio ya sonando (12 s de colchón) el bucle HLS nativo arranca cuanto antes
            updateNetworkPriority()
        }
    }

    private func bufferedAhead() -> Double {
        guard let it = player.currentItem else { return 0 }
        let now = player.currentTime().seconds
        guard let r = it.loadedTimeRanges.map(\.timeRangeValue).first(where: { $0.start.seconds <= now + 0.5 && $0.end.seconds >= now }) else { return 0 }
        return r.end.seconds - now
    }

    /// Decide si la pista actual sigue necesitando toda la red y, en cuanto no, lanza lo que la gasta (una vez por pista).
    private func updateNetworkPriority() {
        guard let t = current else { return }
        if !currentComplete, let it = player.currentItem, duration > 0,
           (it.loadedTimeRanges.last?.timeRangeValue.end.seconds ?? 0) >= duration - 0.5 {
            currentComplete = true
            #if DEBUG
            print("[fase] «\(t.title)» descargada entera")
            #endif
        }
        let busy = !startupDone || (!currentComplete && !networkFree())
        if busy != audioNeedsNetwork { audioNeedsNetwork = busy }
        if player.items().count < 2, canPreloadNext() { enqueueNext() }
        guard !busy, !heavyDone else { return }
        heavyDone = true
        #if DEBUG
        print("[fase] red libre: siguientes pistas y carátula animada")
        #endif
        let s = Settings.shared
        for k in 1...2 where pos + k < order.count { API.shared.warm(queue[order[pos + k]].id, quality: s.currentQuality(), spatial: s.currentSpatial()) }
        prefetchNextMotion(after: t)
    }

    private func tick(_ t: CMTime) {
        ListeningHistory.shared.sample(track: current, playing: isPlaying && !isBuffering && player.rate > 0)
        prepareAutoplay()
        cacheIfListened()
        let s = t.seconds
        if s.isFinite, s >= 0 { position = s; lastPos = s; lastTitle = current?.title ?? lastTitle }
        if let d = player.currentItem?.duration.seconds, d.isFinite, d > 0, d != duration {
            lastDur = d; duration = d
            pushNowPlaying()      // la pantalla de bloqueo calcula sola la posición; solo hay que avisarla de los cambios
        }
        if startupDone, CFAbsoluteTimeGetCurrent() - lastNetCheck > 1 { lastNetCheck = CFAbsoluteTimeGetCurrent(); updateNetworkPriority() }
        #if DEBUG
        if !playMarked, s > 0.05 { playMarked = true; print("[tiempo] suena a los \(Int((CFAbsoluteTimeGetCurrent() - playStart) * 1000)) ms de pulsar") }
        #endif
        if isStalled, s > 0, player.timeControlStatus == .playing { isStalled = false; isBuffering = false }
        if isPlaying, CFAbsoluteTimeGetCurrent() - lastSave > (UIApplication.shared.applicationState == .background ? 30 : 5) { saveState() }
    }

    /// A los 30 s de escucha, y sin quitarle red al audio, se guarda la pista entera en `SongCache` (si no venía ya de ahí).
    private func cacheIfListened() {
        guard isPlaying, position >= 30, !audioNeedsNetwork, let t = current, cacheRequested != t.id,
              let it = player.currentItem, itemTrack[it] == t.id, itemLocal[it] == nil, let url = itemURL[it],
              streamInfo?.decrypted != false else { return }
        cacheRequested = t.id
        SongCache.shared.store(id: t.id, url: url, title: t.title)
    }

    private func prepareAutoplay() {
        guard !radioPending,
              API.shared.profile.personalization, (radioId != nil || djId != nil || Settings.shared.autoplay), isPlaying, repeatMode == .off, !sleepAfterTrack,
              order.indices.contains(pos), order.count - pos <= 3, autoplayTask == nil,
              Date() >= autoplayRetryAt || current?.id != autoplayRetrySeed else { return }
        let signature = order.map { queue[$0].id }
        let account = Settings.shared.profileKey
        let seeds = Array(order[max(0, pos - 4)...pos]).map { queue[$0] }
        let exclude = Array(signature.suffix(500))
        let seedId = seeds.last?.id ?? ""
        let radio = radioId, lua = djId
        if radio != nil && radioBatch >= 7 { return }
        if lua != nil && djBatch >= 7 { return }
        autoplayTask = Task { [weak self] in
            defer { self?.autoplayTask = nil }
            guard let self else { return }
            do {
                let reply: AICollection?
                if let lua { reply = try await API.shared.nextDJ(id: lua, batch: self.djBatch + 1, exclude: exclude) }
                else if let radio { reply = try await API.shared.nextRadio(id: radio, batch: self.radioBatch + 1, exclude: exclude) }
                else { reply = nil }
                let results: [Track]
                if let reply { results = reply.tracks } else { results = try await API.shared.autoplay(seeds: seeds, exclude: exclude) }
                guard (lua != nil || radio != nil || Settings.shared.autoplay), self.radioId == radio, self.djId == lua,
                      Settings.shared.profileKey == account, self.isPlaying, self.current?.id == seedId,
                      self.repeatMode == .off, !self.sleepAfterTrack,
                      self.order.map({ self.queue[$0].id }) == signature else { return }
                if let reply {
                    if lua != nil { self.djBatch = reply.batch } else { self.radioBatch = reply.batch }
                }
                let known = Set(signature)
                let tracks = results.filter { !known.contains($0.id) }
                guard !tracks.isEmpty else { self.autoplayRetryAt = Date().addingTimeInterval(60); self.autoplayRetrySeed = seedId; return }
                let trim = self.order.count > 500 ? max(0, self.pos - 100) : 0
                if trim > 0 {
                    let remaining = self.order.dropFirst(trim).map { self.queue[$0] }
                    self.queue = remaining; self.order = Array(remaining.indices); self.pos -= trim
                    for item in self.player.items() { if let old = self.itemPos[item] { self.itemPos[item] = old - trim } }
                }
                for track in tracks { self.queue.append(track); self.order.append(self.queue.count - 1) }
                self.queueRevision &+= 1
                self.enqueueNext()
                #if DEBUG
                print("[lua] tanda \(reply?.batch ?? -1): +\(tracks.count) pistas")
                #endif
            } catch { self.autoplayRetryAt = Date().addingTimeInterval(60); self.autoplayRetrySeed = seedId }
        }
    }

    /// Con la espera automática desactivada, un corte de red deja el reproductor parado: se reanuda en cuanto hay datos.
    private func handleStall(_ item: AVPlayerItem?) {
        guard let item, item === player.currentItem else { return }
        PlaybackLog.shared.log("corte de red: sin datos en «\(lastTitle)» a los \(Int(lastPos)) s; esperando")
        isStalled = true; isPlaying = true; isBuffering = true
        stallTask?.cancel()
        stallTask = Task { @MainActor in
            for _ in 0..<600 {
                if Task.isCancelled { return }
                // Con una red más lenta que la pista AVFoundation casi nunca predice «no se volverá a cortar»: con 15 s de colchón se sigue
                if item.isPlaybackLikelyToKeepUp || item.isPlaybackBufferFull || bufferedAhead() >= 15 { player.play(); return }
                try? await Task.sleep(for: .milliseconds(500))
            }
        }
    }

    /// Reintento escalonado: 1) misma calidad (corte de red); 2) Opus 320 sin espacial; 3) aviso y siguiente pista.
    /// Antes se confirma la sesión: con un 401 (sesión revocada o caducada) se pide entrar, sin saltar de canción.
    private func handleFailure(_ item: AVPlayerItem) {
        // La lista HLS nativa tiene su propia caída a la ruta progresiva (sin comprobar sesión ni contar reintentos).
        if nativeItems.contains(item) { nativeHLSFailed(item); return }
        guard item === player.currentItem, current != nil, !checkingSession else { return }
        checkingSession = true
        Task { @MainActor in
            let state = await API.shared.checkSession()
            checkingSession = false
            if state == .invalid { PlaybackLog.shared.log("⚠︎ audio sin sesión válida → iniciar sesión"); Router.shared.sessionExpired = true; return }
            // El item que falló, o el que ocupa ahora su sitio si también falló mientras se comprobaba la sesión
            if let cur = player.currentItem, cur.status == .failed { retryOrSkip(cur) }
        }
    }
    @ObservationIgnored private var checkingSession = false

    private func retryOrSkip(_ item: AVPlayerItem) {
        guard item === player.currentItem, let p = itemPos[item], let t = current else { return }
        let n = retries[t.id, default: 0]
        let resume = position
        var detail = item.error?.localizedDescription ?? "?"
        if let e = item.error as NSError? { detail += " [\(e.domain) \(e.code)\((e.userInfo[NSUnderlyingErrorKey] as? NSError).map { " ← \($0.domain) \($0.code)" } ?? "")]" }
        if let ev = item.errorLog()?.events.last { detail += " · HTTP \(ev.errorStatusCode) \(ev.errorComment ?? "")" }
        PlaybackLog.shared.log("⚠︎ error de reproducción en «\(t.title)» a los \(Int(resume)) s (intento \(n + 1)/3): \(detail)")
        if n < 2 {
            retries[t.id] = n + 1
            clearItems()
            let it = makeItem(at: p, safe: n == 1)
            player.insert(it, after: nil); syncStallPolicy()
            if resume > 1 { it.seek(to: CMTime(seconds: resume, preferredTimescale: 600), completionHandler: nil) }
            player.play(); enqueueNext()
            return
        }
        retries[t.id] = nil
        lastError = "No se puede reproducir «\(t.title)»: \(item.error?.localizedDescription ?? "error desconocido")"
        if let np = nextPos() { pendingCause = "error irrecuperable → siguiente"; start(at: np) } else { player.pause() }
    }

    // MARK: - Audio sin descifrar (el servidor no consiguió la clave)

    /// Si el servidor sirve la pista sin descifrar, solo suena el tramo inicial en claro (~30 s) y luego falla. Se detecta con la
    /// cabecera `X-Content-Decrypted: 0` y se reintenta (el servidor vuelve a pedir la clave) antes de rendirse.
    private func rescueRaw(_ t: Track) {
        let n = rawRetries[t.id, default: 0]
        PlaybackLog.shared.log("⚠︎ «\(t.title)»: el servidor sirve el audio SIN DESCIFRAR (falta la clave de contenido); intento \(n + 1)/3")
        guard n < 3 else {
            lastError = "«\(t.title)» no está disponible ahora (el servidor no tiene su clave). Se omite."
            if let np = nextPos() { pendingCause = "pista sin clave → siguiente"; start(at: np) }
            return
        }
        rawRetries[t.id] = n + 1
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(2.5))
            guard current?.id == t.id, let p = Optional(pos) else { return }
            let resume = position
            clearItems()
            let it = makeItem(at: p)
            player.insert(it, after: nil); syncStallPolicy()
            if resume > 1 { it.seek(to: CMTime(seconds: resume, preferredTimescale: 600), completionHandler: nil) }
            currentRef = it
            player.play(); enqueueNext()
            try? await Task.sleep(for: .seconds(3))
            guard current?.id == t.id, let cur = player.currentItem, let url = itemURL[cur] else { return }
            if let info = await API.shared.streamInfo(url), info.decrypted { streamInfo = info; PlaybackLog.shared.log("«\(t.title)»: recuperada, ya llega descifrada") }
            else { rescueRaw(t) }
        }
    }

    // MARK: - Sistema (sesión de audio, pantalla de bloqueo)

    @ObservationIgnored private var sessionConfigured = false
    private func activateSession() {
        let s = AVAudioSession.sharedInstance()
        if !sessionConfigured { sessionConfigured = (try? s.setCategory(.playback, mode: .default, policy: .longFormAudio)) != nil }
        try? s.setActive(true)
    }

    private func setupRemoteCommands() {
        let c = MPRemoteCommandCenter.shared()
        c.playCommand.addTarget { [weak self] _ in Task { @MainActor in PlaybackLog.shared.log("mando remoto: reproducir"); if !JamSession.shared.control("play"){ self?.resume() } }; return .success }
        c.pauseCommand.addTarget { [weak self] _ in Task { @MainActor in PlaybackLog.shared.log("mando remoto: pausa"); if !JamSession.shared.control("pause"){ self?.pause() } }; return .success }
        c.togglePlayPauseCommand.addTarget { [weak self] _ in Task { @MainActor in self?.toggle() }; return .success }
        c.nextTrackCommand.addTarget { [weak self] _ in Task { @MainActor in if !JamSession.shared.control("next"){self?.next(cause: "mando remoto / auriculares / coche: siguiente")} }; return .success }
        c.previousTrackCommand.addTarget { [weak self] _ in Task { @MainActor in if !JamSession.shared.control("previous"){self?.previous(cause: "mando remoto / auriculares / coche: anterior")} }; return .success }
        c.changePlaybackPositionCommand.addTarget { [weak self] e in
            guard let e = e as? MPChangePlaybackPositionCommandEvent else { return .commandFailed }
            let t = e.positionTime
            Task { @MainActor in if !JamSession.shared.control("seek",["position":t]){self?.seek(to:t)} }
            return .success
        }
    }

    /// Carátula animada: es del álbum, así que se resuelve una vez por álbum (`MotionIndex`). En la app el bucle va
    /// directo en HLS nativo (`MotionVideoView`); `setMotion` solo prepara en segundo plano los archivos de la pantalla de bloqueo.
    private func loadMotion(for t: Track) {
        Task { if let m = await MotionIndex.shared.resolve(t) { self.setMotion(m, for: t.id) } }
    }

    /// Con la pista actual ya sonando, deja lista la carátula animada del siguiente álbum (si cambia) para que el salto sea instantáneo.
    private func prefetchNextMotion(after t: Track) {
        guard Settings.shared.lockScreenMotion, Settings.shared.motionBlockedReason == nil, let np = nextPos(), np != pos else { return }
        let n = queue[order[np]]
        guard MotionIndex.albumKey(n) != MotionIndex.albumKey(t) else { return }
        Task(priority: .utility) { if let m = await MotionIndex.shared.resolve(n) { await MotionCache.shared.download(m) } }
    }

    private func setMotion(_ m: Motion, for id: String) {
        guard current?.id == id else { return }
        motion = m
        if let why = Settings.shared.motionBlockedReason { PlaybackLog.shared.log("carátula animada: no se muestra (\(why))"); return }
        // El vídeo de la app ya no necesita descarga (HLS nativo directo). Solo la pantalla de bloqueo exige un MP4 local.
        guard Settings.shared.lockScreenMotion else {
            PlaybackLog.shared.log("carátula animada: lista (en la app); pantalla de bloqueo desactivada")
            return
        }
        let keys = MPNowPlayingInfoCenter.supportedAnimatedArtworkKeys
        guard keys.contains(MPNowPlayingInfoProperty1x1AnimatedArtwork) || keys.contains(MPNowPlayingInfoProperty3x4AnimatedArtwork) else {
            PlaybackLog.shared.log("carátula animada: lista (en la app); el sistema no admite artwork animado en la pantalla de bloqueo")
            return
        }
        Task(priority: .utility) {
            // Pósters primero (la vista previa del sistema debe estar lista), luego los dos vídeos de uno en uno, reempaquetados
            let files = await MotionCache.shared.download(m)
            PlaybackLog.shared.log("carátula animada: cuadrada \(files.square == nil ? (m.square.isEmpty ? "no hay" : "NO SE PUDO PREPARAR") : "lista"), "
                + "fondo \(files.tall == nil ? (m.tall.isEmpty ? "no hay" : "NO SE PUDO PREPARAR") : "listo")")
            guard self.current?.id == id else { return }
            let art = LockScreenMotion.make(m, square: files.square, tall: files.tall)
            guard art.square != nil || art.tall != nil else {
                PlaybackLog.shared.log("carátula animada: no va a la pantalla de bloqueo (falta la imagen fija: cuadrada \(PosterCache.image(m.squarePoster.isEmpty ? m.tallPoster : m.squarePoster) != nil ? "sí" : "no"), fondo \(PosterCache.image(m.tallPoster) != nil ? "sí" : "no"))")
                return
            }
            self.animSquare = art.square; self.animTall = art.tall; self.animReady = true
            self.pushNowPlaying()
        }
    }

    /// ¿Hay ahora mismo carátula animada en la pantalla de bloqueo? (lo anota `CrashWatch` por si la app se cierra)
    var lockScreenMotionActive: Bool { animReady && (animSquare != nil || animTall != nil) }

    /// Carátula de la pantalla de bloqueo: la misma que pinta el reproductor (1400 px, compartida en `ImageStore`). `cachedOnly`:
    /// solo si ya está decodificada (al cambiar de pista, sin gastar red mientras arranca el audio).
    private func loadArtwork(for t: Track, cachedOnly: Bool = false) {
        guard artworkFor != t.id else { return }
        let raw = t.coverUrlHi.isEmpty ? t.coverUrl : t.coverUrlHi
        guard !raw.isEmpty, let url = URL(string: thumbURL(raw, px: 1400)) else { return }      // grande: la pantalla de bloqueo la amplía
        if let img = ImageStore.shared.cached(url, px: 1400) { setArtwork(img, for: t.id); return }
        guard !cachedOnly else { return }
        Task {
            guard let img = await ImageStore.shared.load(url, px: 1400) else { return }
            self.setArtwork(img, for: t.id)
        }
    }
    private func setArtwork(_ img: UIImage, for id: String) {
        guard current?.id == id else { return }
        artworkFor = id
        artwork = MPMediaItemArtwork(boundsSize: img.size) { _ in img }
        pushNowPlaying()
    }

    /// Información de la pantalla de bloqueo y del Centro de control. Se envía solo cuando cambia algo (pista, play/pausa, salto,
    /// duración, carátula): con la velocidad y la posición, el sistema avanza el tiempo por su cuenta.
    private func pushNowPlaying() {
        guard let t = current else { return }
        let (cleanTitle, explicit) = splitExplicit(t.title)
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: cleanTitle, MPMediaItemPropertyIsExplicit: explicit,
            MPMediaItemPropertyArtist: t.artist, MPMediaItemPropertyAlbumTitle: splitExplicit(t.album).clean,
            MPMediaItemPropertyPlaybackDuration: duration > 0 ? duration : t.duration,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: position,
            MPNowPlayingInfoPropertyPlaybackRate: isPlaying && !isBuffering ? 1.0 : 0.0,
        ]
        if let artwork { info[MPMediaItemPropertyArtwork] = artwork }
        // Artwork animado en la pantalla de bloqueo (iOS 26): 1:1 y 3:4, solo si el sistema admite esas claves
        let keys = MPNowPlayingInfoCenter.supportedAnimatedArtworkKeys
        if Settings.shared.animatedCovers, Settings.shared.lockScreenMotion, animReady {
            if let a = animSquare, keys.contains(MPNowPlayingInfoProperty1x1AnimatedArtwork) { info[MPNowPlayingInfoProperty1x1AnimatedArtwork] = a }
            if let a = animTall, keys.contains(MPNowPlayingInfoProperty3x4AnimatedArtwork) { info[MPNowPlayingInfoProperty3x4AnimatedArtwork] = a }
        }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
        // En el coche, la plantilla «Ahora suena» usa este estado además de la velocidad: sin él CarPlay se queda en pausa.
        MPNowPlayingInfoCenter.default().playbackState = isPlaying && !isBuffering && !isStalled ? .playing : .paused
    }
}
