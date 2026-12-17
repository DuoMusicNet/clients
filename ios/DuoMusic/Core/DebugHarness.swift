#if DEBUG
import AVFoundation
import Foundation
import UIKit
import MediaPlayer

/// Banco de pruebas SOLO para builds Debug: permite verificar la app en el simulador por argumentos de lanzamiento.
///   -AutoLogin user:pass     inicia sesión sin teclado
///   -DebugTab home|search|library
///   -DebugPlay "consulta"    busca y reproduce el primer resultado, e imprime el estado del reproductor
///   -DebugOpenPlayer         abre el reproductor grande
enum DebugHarness {
    static func arg(_ name: String) -> String? {
        let a = ProcessInfo.processInfo.arguments
        guard let i = a.firstIndex(of: name), i + 1 < a.count else { return nil }
        return a[i + 1]
    }
    static var flag: (String) -> Bool = { ProcessInfo.processInfo.arguments.contains($0) }

    nonisolated(unsafe) static var t0 = CFAbsoluteTimeGetCurrent()
    nonisolated(unsafe) static var refreshes = 0
    static func start() {
        t0 = CFAbsoluteTimeGetCurrent(); if flag("-DebugHangs") { startHangWatch() }
        if flag("-DebugFrames") { Task { @MainActor in FrameWatch.shared.start() } }
    }
    /// Traza de tiempos de arranque (ms desde el inicio de la app).
    static func mark(_ what: String) { print("[tiempo] \(Int((CFAbsoluteTimeGetCurrent() - t0) * 1000)) ms · \(what)") }

    @MainActor static func autoLogin() async {
        if flag("-DebugLogout") { try? await API.shared.logout() }
        // -DebugResetAlbumUpload: vuelve a subir a la cuenta los álbumes guardados solo en el iPhone (subida única de la 2.5.5)
        if flag("-DebugResetAlbumUpload") {
            for k in UserDefaults.standard.dictionaryRepresentation().keys where k.hasPrefix("albumsUploaded.") { UserDefaults.standard.removeObject(forKey: k) }
            print("[debug] marca de subida de álbumes borrada")
        }
        #if TESTFLIGHT
        // -DebugServer «dirección»: el servidor que escribiría el usuario en el login
        if let raw = arg("-DebugServer") {
            let o = API.normalizeOrigin(raw); print("[debug] servidor «\(raw)» → \(o ?? "no válido")")
            if let o { API.shared.setOrigin(o) }
        }
        #endif
        guard let cred = arg("-AutoLogin") else { return }
        let p = cred.split(separator: ":", maxSplits: 1).map(String.init)
        guard p.count == 2 else { return }
        do { let u = try await API.shared.login(username: p[0], password: p[1]); Settings.shared.signedIn(u); print("[debug] auto-login: ok", u.username, u.role) }
        catch { print("[debug] auto-login ERROR:", error) }
    }

    @MainActor static func rotate(_ o: UIInterfaceOrientationMask) {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else { print("[debug] sin escena"); return }
        scene.windows.first?.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations()
        scene.requestGeometryUpdate(.iOS(interfaceOrientations: o)) { print("[debug] rotación falló:", $0) }
        print("[debug] rotación solicitada; tamaño ahora:", scene.screen.bounds.size)
    }

    /// Vigila el hilo principal: cada 16 ms le encola un ping desde otro hilo y, si tarda más de 50 ms en atenderlo, lo anota.
    /// Fotogramas perdidos (CADisplayLink): cada segundo con caídas imprime cuántos y el peor, con la última marca de pantalla.
    @MainActor final class FrameWatch: NSObject {
        static let shared = FrameWatch()
        private var link: CADisplayLink?
        private var last: CFTimeInterval = 0, windowStart: CFTimeInterval = 0
        private var frames = 0, dropped = 0, worst: Double = 0
        private(set) var totalDropped = 0, totalFrames = 0
        func start() {
            link = CADisplayLink(target: self, selector: #selector(tick(_:)))
            // Pide la máxima de la pantalla (120 en ProMotion) para medir si el hilo principal llega a ese ritmo
            link?.preferredFrameRateRange = CAFrameRateRange(minimum: 80, maximum: 120, preferred: 120)
            link?.add(to: .main, forMode: .common)
            DebugHarness.fileLog("[fps] pantalla: máximo \(UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.screen.maximumFramesPerSecond }.first ?? 0) Hz")
        }
        @objc private func tick(_ l: CADisplayLink) {
            let now = l.timestamp, budget = l.targetTimestamp - l.timestamp
            if last > 0 {
                let dt = now - last
                frames += 1; totalFrames += 1
                if budget > 0, dt > budget * 1.5 { let lost = Int((dt / budget).rounded()) - 1; dropped += lost; totalDropped += lost; worst = max(worst, dt * 1000) }
            } else { windowStart = now }
            last = now
            if now - windowStart >= 1 {
                let r = Router.shared
                let place = r.showPlayer ? "reproductor" : "\(r.tab) (profundidad \(r.depth(r.tab)))"
                DebugHarness.fileLog("[fps] \(frames) fps (objetivo \(budget > 0 ? Int((1 / budget).rounded()) : 0) Hz), \(dropped) perdidos (peor \(Int(worst)) ms) · \(place)")
                frames = 0; dropped = 0; worst = 0; windowStart = now
            }
        }
    }

    /// Huella de memoria del proceso (la que usa iOS para cerrar apps), en MB.
    nonisolated static func footprintMB() -> Double {
        var info = task_vm_info_data_t(); var n = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let r = withUnsafeMutablePointer(to: &info) { $0.withMemoryRebound(to: integer_t.self, capacity: Int(n)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &n) } }
        return r == KERN_SUCCESS ? Double(info.phys_footprint) / 1_048_576 : 0
    }

    /// Imprime y añade a Documents/debug.log (las pruebas de UI no recogen la salida de la app).
    nonisolated static func fileLog(_ s: String) {
        print(s)
        let url = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0].appendingPathComponent("debug.log")
        let line = Data((String(format: "%.1f ", CFAbsoluteTimeGetCurrent() - t0) + s + "\n").utf8)
        if let h = try? FileHandle(forWritingTo: url) { h.seekToEndOfFile(); h.write(line); try? h.close() } else { try? line.write(to: url) }
    }

    static func startHangWatch() {
        Thread.detachNewThread {
            while true {
                let sent = CFAbsoluteTimeGetCurrent()
                let sem = DispatchSemaphore(value: 0)
                DispatchQueue.main.async { sem.signal() }
                sem.wait()
                let ms = Int((CFAbsoluteTimeGetCurrent() - sent) * 1000)
                if ms >= 50 { fileLog("[bloqueo] hilo principal \(ms) ms (t=\(Int((CFAbsoluteTimeGetCurrent() - t0) * 1000)) ms)") }
                Thread.sleep(forTimeInterval: 0.016)
            }
        }
    }

    /// Recorrido de navegación: Inicio → álbum → artista → playlist → búsqueda → reproductor con letra, con pausas.
    @MainActor static func navTour() async {
        let router = Router.shared
        func step(_ s: String, _ secs: Double = 3) async { mark("paso: " + s); try? await Task.sleep(for: .seconds(secs)) }
        await step("inicio", 4)
        var fresh: Featured? = API.shared.featuredStale()
        if fresh == nil { fresh = try? await API.shared.featured() }
        guard let f = fresh else { print("[tour] sin portada"); return }
        if let a = f.albums.items.first { router.push(.album(a.id)); await step("álbum \(a.title)") }
        if let a = f.artists.items.first { router.push(.artist(a.id)); await step("artista \(a.name)", 4) }
        var daily = API.shared.dailyPoolsStale()
        if daily == nil { daily = try? await API.shared.dailyPools() }
        if let p = daily?.shelves.first?.items.first { router.push(.playlist(p.id)); await step("playlist \(p.title)") }
        router.resetNavigation(); await step("vuelta a inicio", 2)
        router.tab = .new; await step("novedades", 3)
        router.tab = .search; router.searchSeed = arg("-DebugTourQ") ?? "rosalia"; await step("búsqueda", 4)
        router.tab = .library; await step("biblioteca", 2)
        router.tab = .home
        if let a = f.albums.items.dropFirst().first, let d = try? await API.shared.album(a.id), !d.tracks.isEmpty {
            PlayerModel.shared.play(d.tracks, at: 0, from: d.title); await step("reproducir", 3)
            router.showPlayer = true; await step("reproductor", 4)
        }
        mark("fin del recorrido")
    }

    @MainActor static func run() async {
        let router = Router.shared
        if flag("-DebugTour") { await navTour(); return }
        // -DebugPlayURL url: AVPlayer sin caché ni cookies; mide cuándo está listo y cuándo empieza a sonar
        if let u = arg("-DebugPlayURL").flatMap(URL.init(string:)) {
            let item = AVPlayerItem(url: u), p = AVPlayer(playerItem: item)
            p.automaticallyWaitsToMinimizeStalling = false
            try? AVAudioSession.sharedInstance().setCategory(.playback); try? AVAudioSession.sharedInstance().setActive(true)
            let t0 = CFAbsoluteTimeGetCurrent(); func ms() -> Int { Int((CFAbsoluteTimeGetCurrent() - t0) * 1000) }
            p.play()
            var ready = false
            for _ in 0..<600 {
                if !ready, item.status == .readyToPlay { ready = true; print("[url] listo a los \(ms()) ms"); p.play() }      // HLS: el play() anterior a estar listo se pierde
                if item.status == .failed { print("[url] error:", item.error ?? "?"); return }
                if p.currentTime().seconds > 0.05 { print("[url] suena a los \(ms()) ms"); break }
                if ms() % 1000 < 20 {
                    let ev = item.errorLog()?.events.last
                    print("[url] t=\(ms()) reloj=\(item.timebase.map { CMTimebaseGetRate($0) } ?? -1) cargado=\(item.loadedTimeRanges.first?.timeRangeValue.duration.seconds ?? 0) estado=\(p.timeControlStatus.rawValue) espera=\(p.reasonForWaitingToPlay?.rawValue ?? "-") pos=\(p.currentTime().seconds) err=\(item.error?.localizedDescription ?? "-") log=\(ev.map { "\($0.errorStatusCode) \($0.errorDomain) \($0.errorComment ?? "")" } ?? "-")")
                }
                try? await Task.sleep(for: .milliseconds(20))
            }
            // -DebugURLWatch N: duración que cree AVFoundation y posición, cada 2 s durante N s (¿se rinde y toma una corta?)
            if let n = arg("-DebugURLWatch").flatMap(Int.init) {
                for _ in 0..<(n / 2) {
                    print("[url] t=\(ms()) duración=\(String(format: "%.1f", item.duration.seconds)) pos=\(String(format: "%.1f", p.currentTime().seconds)) cargado=\(String(format: "%.1f", item.loadedTimeRanges.last?.timeRangeValue.end.seconds ?? 0)) estado=\(item.status.rawValue)")
                    try? await Task.sleep(for: .seconds(2))
                }
                p.pause(); return
            }
            try? await Task.sleep(for: .seconds(2))
            let s0 = CFAbsoluteTimeGetCurrent()
            _ = await p.seek(to: CMTime(seconds: 150, preferredTimescale: 600))
            for _ in 0..<400 { if p.currentTime().seconds > 150.2 { print("[url] salto a 2:30 suena en \(Int((CFAbsoluteTimeGetCurrent() - s0) * 1000)) ms"); break }; try? await Task.sleep(for: .milliseconds(20)) }
            p.pause(); return
        }
        if arg("-DebugOrientation") == "landscape" { try? await Task.sleep(for: .seconds(2)); rotate(.landscapeRight) }
        // -DebugArtistQ "nombre": abre la ficha del primer artista de la búsqueda
        if let q = arg("-DebugArtistQ"), let a = (try? await API.shared.search(q))?.artists.first { print("[debug] artista:", a.id, a.name); router.push(.artist(a.id)) }
        if let p = arg("-DebugPush") {
            let parts = p.split(separator: ":", maxSplits: 1).map(String.init)
            if parts.count == 2 { switch parts[0] { case "album": router.push(.album(parts[1])); case "artist": router.push(.artist(parts[1])); case "artistsongs": router.push(.artistSongs(id: parts[1], name: "Canciones", top: [])); case "playlist": router.push(.playlist(parts[1])); case "settings": Task { @MainActor in try? await Task.sleep(for: .seconds(2)); router.showAccount = true }; default: break } }
            else if parts.first == "liked" { router.push(.librarySongs) }
        }
        // -DebugPushThen "artist:ID": a los 10 s apila otra pantalla encima de la de -DebugPush (¿se pausa el vídeo de debajo?)
        if let p = arg("-DebugPushThen") {
            let parts = p.split(separator: ":", maxSplits: 1).map(String.init)
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(10)); print("[debug] apila", p)
                if parts.count == 2 { router.push(parts[0] == "album" ? .album(parts[1]) : .artist(parts[1])) }
                try? await Task.sleep(for: .seconds(6)); print("[debug] vuelve atrás"); router.homePath.removeLast()
            }
        }
        // -DebugListening week|month|year|all: lee el historial del nodo y lo anota en debug.log (sin tocar privacidad).
        if let period = arg("-DebugListening") {
            Task { @MainActor in
                do {
                    let s = try await API.shared.listening(period: period.isEmpty ? "week" : period)
                    DebugHarness.fileLog("[historial] \(s.period) enabled=\(s.enabled) share=\(s.shareOwner) escuchas=\(s.totals.plays) canciones=\(s.totals.tracks) artistas=\(s.totals.artists) ms=\(Int(s.totals.playedMs)) top=\(s.top.count) recientes=\(s.recent.count)")
                } catch { DebugHarness.fileLog("[historial] ERROR \(error)") }
            }
        }
        if let qs = arg("-DebugSearchDump") {
            for q in qs.split(separator: "~").map(String.init) {
                let t0 = CFAbsoluteTimeGetCurrent()
                do {
                    let r = try await API.shared.search(q)
                    print("[búsqueda] «\(q)» \(Int((CFAbsoluteTimeGetCurrent() - t0) * 1000)) ms · \(r.tracks.count) canciones, \(r.albums.count) álbumes, \(r.artists.count) artistas, \(r.playlists.count) playlists")
                    for t in r.tracks.prefix(4) { print("   ♪", t.id, t.title, "—", t.artist, "· artistId:", t.artistId, "albumId:", t.albumId, "dur:", t.duration, "cover:", t.coverUrl.suffix(40)) }
                    for a in r.albums.prefix(3) { print("   💿", a.id, a.title, "—", a.artist, a.year, "artistId:", a.artistId, "cover:", a.coverUrl.suffix(40)) }
                    print("   completadas: \(r.tracks.filter { !$0.albumId.isEmpty }.count)/\(r.tracks.count) con álbum, \(r.tracks.filter { !$0.artistId.isEmpty }.count)/\(r.tracks.count) con artista")
                    for a in r.artists.prefix(3) { print("   👤", a.id, a.name, "img:", a.imageUrl.suffix(40)) }
                    for p in r.playlists.prefix(3) { print("   📃", p.id, p.title, p.trackCount, "cover:", p.coverUrl.suffix(40)) }
                    for a in r.artists.prefix(3) {
                        let t1 = CFAbsoluteTimeGetCurrent()
                        if let d = try? await API.shared.artistBest(a.id) {
                            print("   artista \(a.name) \(a.id): \(Int((CFAbsoluteTimeGetCurrent() - t1) * 1000)) ms · \(d.albums.count) álbumes \(d.albums.prefix(6).map { "\($0.title) [\($0.releaseLine)]" }), \(d.singles.count) sencillos, \(d.tracks.count) populares")
                            let t2 = CFAbsoluteTimeGetCurrent()
                            do { let all = try await API.shared.artistTracks(d.artist.id.isEmpty ? a.id : d.artist.id); print("   todas las canciones: \(all.count) en \(Int((CFAbsoluteTimeGetCurrent() - t2) * 1000)) ms") } catch { print("   todas las canciones: ERROR \(error)") }
                        } else { print("   artista \(a.name): ERROR") }
                    }
                    if let p = r.playlists.first {
                        let t1 = CFAbsoluteTimeGetCurrent()
                        do { let d = try await API.shared.playlist(p.id); print("   playlist \(p.title): \(Int((CFAbsoluteTimeGetCurrent() - t1) * 1000)) ms · \(d.tracks.count) pistas · primeras: \(d.tracks.prefix(3).map { "\($0.id) \($0.title)" })") }
                        catch { print("   playlist \(p.title): ERROR \(error)") }
                    }
                } catch { print("[búsqueda] «\(q)» ERROR \(error)") }
            }
            if flag("-DebugSearchPlay"), let r = try? await API.shared.search(qs.split(separator: "~").first.map(String.init) ?? ""), !r.tracks.isEmpty {
                PlayerModel.shared.play(r.tracks, at: 0)
                for i in 0..<12 { let p = PlayerModel.shared; print("[debug] t=\(i)s pos=\(String(format: "%.1f", p.position)) dur=\(p.duration) pista=\(p.current?.title ?? "-") err=\(p.lastError ?? "-")"); try? await Task.sleep(for: .seconds(1)) }
            }
            return
        }
        if let q = arg("-DebugSearch") { router.tab = .search; router.searchSeed = q }
        // -DebugPauseAfter N: pausa la reproducción a los N s (medir pantallas en pausa)
        if let n = arg("-DebugPauseAfter").flatMap(Double.init) {
            Task { @MainActor in try? await Task.sleep(for: .seconds(n)); PlayerModel.shared.pause(); fileLog("[debug] pausa") }
        }
        // -DebugPushLoop album:ID|artist:ID [veces]: abre y cierra esa página (mide el coste de entrar, sin XCUITest)
        if let spec = arg("-DebugPushLoop") {
            let parts = spec.split(separator: ":").map(String.init)
            let n = Int(arg("-DebugPushLoopN") ?? "") ?? 20
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(6))
                for i in 0..<n {
                    fileLog("[bucle] abre \(i + 1) · memoria \(Int(footprintMB())) MB")
                    router.push(parts.first == "artist" ? .artist(CatalogId.full(parts[1])) : parts.first == "lib" ? .libraryPlaylists : .album(CatalogId.full(parts[1])))
                    try? await Task.sleep(for: .milliseconds(1500))
                    router.homePath.removeAll()
                    try? await Task.sleep(for: .milliseconds(1000))
                }
                fileLog("[bucle] fin")
            }
        }
        // -DebugResumeLast: sin reproducir nada, informa de lo restaurado y a los 4 s pulsa reproducir (como el mini reproductor)
        if flag("-DebugResumeLast") {
            Task { @MainActor in
                let p = PlayerModel.shared
                print("[última] al abrir: «\(p.current?.title ?? "-")» sonando=\(p.isPlaying) pos=\(Int(p.position)) cola=\(p.upcoming.count + 1)")
                try? await Task.sleep(for: .seconds(4)); p.toggle()
                for _ in 0..<40 where p.livePosition < 1 || !p.isPlaying { try? await Task.sleep(for: .milliseconds(100)) }
                print("[última] al sonar: pos=\(String(format: "%.1f", p.livePosition))")
                try? await Task.sleep(for: .seconds(3))
                print("[última] tras pulsar: «\(p.current?.title ?? "-")» sonando=\(p.isPlaying) pos=\(Int(p.position))")
            }
        }
        if let r = arg("-DebugRecents") { r.split(separator: ",").reversed().forEach { LibraryStore.shared.addRecent(String($0)) } }
        if let t = arg("-DebugTab") { router.tab = ["search": AppTab.search, "library": .library, "new": .new][t] ?? .home }
        if let sp = arg("-DebugSpatial") { Settings.shared.spatial = sp == "1" }
        if flag("-DebugFollow") {
            await LibraryStore.shared.sync(); let f = LibraryStore.shared.following; print("[debug] following ok:", f.count, f.map { "\($0.name):\($0.id)" })
        }
        print("[motion] claves animadas admitidas:", MPNowPlayingInfoCenter.supportedAnimatedArtworkKeys)
        if flag("-DebugStress"), let a = try? await API.shared.album(CatalogId.full(arg("-DebugStressAlbum") ?? "B00CTFILBO")) {
            func mb() -> Double {
                var info = task_vm_info_data_t(); var n = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
                let r = withUnsafeMutablePointer(to: &info) { $0.withMemoryRebound(to: integer_t.self, capacity: 1) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &n) } }
                return r == KERN_SUCCESS ? Double(info.phys_footprint) / 1_048_576 : 0
            }
            let p = PlayerModel.shared
            let tracks = a.tracks.map { t -> Track in var t = t; t.inherit(a.motion); if t.coverUrlHi.isEmpty { t.coverUrlHi = a.coverUrlHi }; return t }
            p.play(tracks, at: 0)
            if flag("-DebugOpenPlayer") { try? await Task.sleep(for: .seconds(1)); router.showPlayer = true }
            var rng = SystemRandomNumberGenerator()
            let qs = ["original", "320", "192", "128"]
            for i in 0..<Int(arg("-DebugStressN") ?? "80")! {
                let op = Int.random(in: 0..<10, using: &rng)
                var what = ""
                switch op {
                case 0, 1: let q = qs.randomElement()!; Settings.shared.qualityWifi = q; what = "calidad \(q)"
                case 2: Settings.shared.spatial.toggle(); what = "espacial \(Settings.shared.spatial)"
                case 3, 4: p.next(); what = "siguiente"
                case 5: p.previous(); what = "anterior"
                case 6: p.seek(to: Double.random(in: 0...max(p.duration - 5, 1))); what = "seek"
                case 7: if let u = p.upcoming.randomElement() { p.jump(to: u.pos); what = "saltar" }
                case 8: p.toggleShuffle(); what = "aleatorio"
                default: p.toggle(); what = "play/pausa"
                }
                try? await Task.sleep(for: .milliseconds(Int.random(in: 200...2500)))
                if i % 5 == 0 { print("[estrés] #\(i) \(what) | \(p.current?.title ?? "-") pos=\(String(format: "%.0f", p.position)) \(p.streamInfo?.codec ?? "?")\(p.streamInfo?.bitrate ?? 0) | \(Int(mb())) MB | err=\(p.lastError ?? "-")") }
                if !p.isPlaying { p.resume() }
            }
            print("[estrés] FIN \(Int(mb())) MB")
            return
        }
        if flag("-DebugSwitch"), let t = (try? await API.shared.search(arg("-DebugAtmosQuery") ?? "Una noche en Medellín Remix"))?.tracks.first {
            let p = PlayerModel.shared
            Settings.shared.qualityWifi = "original"; Settings.shared.spatial = true
            p.play([t], at: 0)
            try? await Task.sleep(for: .seconds(8))
            print("[cambio] inicio original+espacial → \(p.streamInfo?.codec ?? "?") \(p.streamInfo?.bitrate ?? 0) pos=\(Int(p.position)) sonando=\(p.isPlaying)")
            for (q, sp) in [("320", true), ("original", false), ("192", true), ("original", true), ("128", false), ("original", true)] {
                Settings.shared.qualityWifi = q; Settings.shared.spatial = sp
                let before = p.position
                try? await Task.sleep(for: .seconds(9))
                print("[cambio] \(q) espacial=\(sp) → \(p.streamInfo?.codec ?? "?") \(p.streamInfo?.bitrate ?? 0) kbps | pos \(Int(before))→\(Int(p.position)) sonando=\(p.isPlaying) err=\(p.lastError ?? "-")")
            }
            return
        }
        if flag("-DebugSpatialMatrix"), let t = (try? await API.shared.search(arg("-DebugAtmosQuery") ?? "Una noche en Medellín Remix"))?.tracks.first {
            let p = PlayerModel.shared, s = Settings.shared
            s.qualityWifi = "original"; s.qualityMobile = "320"
            for (wq, mq, sp) in [("original", "320", false), ("original", "320", true), ("320", "320", true), ("192", "320", true), ("128", "320", true)] {
                s.qualityWifi = wq; s.qualityMobile = mq; s.spatial = sp
                p.play([t], at: 0)
                for _ in 0..<60 where p.streamInfo == nil { try? await Task.sleep(for: .milliseconds(300)) }
                print("[espacial] \(s.audioSummary()) → \(p.streamInfo?.codec ?? "?") \(p.streamInfo?.bitrate ?? 0) kbps nivel=\(p.streamInfo?.level ?? "-")")
            }
            return
        }
        if flag("-DebugMatrix") {
            func mb() -> Double {
                var info = task_vm_info_data_t(); var n = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
                let r = withUnsafeMutablePointer(to: &info) { $0.withMemoryRebound(to: integer_t.self, capacity: 1) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &n) } }
                return r == KERN_SUCCESS ? Double(info.phys_footprint) / 1_048_576 : 0
            }
            let atmos = (try? await API.shared.search(arg("-DebugAtmosQuery") ?? "Una noche en Medellín Remix"))?.tracks.first
            let plain = (try? await API.shared.search(arg("-DebugPlainQuery") ?? "BICHOTA KAROL G"))?.tracks.first
            let p = PlayerModel.shared
            print("[matriz] memoria inicial \(Int(mb())) MB")
            for (name, t) in [("atmos", atmos), ("plano", plain)] {
                guard let t else { print("[matriz] sin pista", name); continue }
                for q in (arg("-DebugQs") ?? "original,320,192,128").split(separator: ",").map(String.init) { for sp in [false] {
                    Settings.shared.qualityWifi = q; Settings.shared.spatial = sp
                    let t0 = Date(); p.play([t], at: 0)
                    var startMs = -1
                    for _ in 0..<60 { if p.position > 1.5 { startMs = Int(Date().timeIntervalSince(t0) * 1000); break }; try? await Task.sleep(for: .milliseconds(250)) }
                    for _ in 0..<40 where p.streamInfo == nil { try? await Task.sleep(for: .milliseconds(250)) }
                    try? await Task.sleep(for: .seconds(4))
                    let i = p.streamInfo
                    print("[matriz] \(name) calidad=\(q) espacial=\(sp) → \(i?.codec ?? "?") \(i?.bitrate ?? 0) kbps atmos=\(i?.atmos == true) | arranque \(startMs) ms | pos=\(String(format: "%.1f", p.position)) | \(Int(mb())) MB | err=\(p.lastError ?? "-")")
                } }
            }
            print("[matriz] FIN memoria \(Int(mb())) MB")
            p.stop(); try? await Task.sleep(for: .seconds(3)); print("[matriz] tras parar: \(Int(mb())) MB")
            URLCache.shared.removeAllCachedResponses(); ImageStore.shared.clearMemory(); try? await Task.sleep(for: .seconds(2)); print("[matriz] tras vaciar imágenes/URLCache: \(Int(mb())) MB")
            return
        }
        if flag("-DebugFindMotion"), let f = try? await API.shared.featured() {
            let all = (f.followed?.items ?? []) + f.albums.items
            for a in all.prefix(25) { if let r = try? await API.shared.album(a.id) { print("[motion?]", a.id, r.title, r.motion != nil ? "SÍ" : "no") } }
            return
        }
        if let q = arg("-DebugQuality") { Settings.shared.qualityWifi = q }
        if let q = arg("-DebugQualityMobile") { Settings.shared.qualityMobile = q }
        if let id = arg("-DebugAlbum"), let a = try? await API.shared.album(CatalogId.full(id)) {
            let tracks = a.tracks.map { t -> Track in var t = t; t.inherit(a.motion); if t.coverUrlHi.isEmpty { t.coverUrlHi = a.coverUrlHi }; return t }
            if flag("-DebugWarm"), let t = tracks[safe: min(2, max(tracks.count - 1, 0))] {
                warmFirst([t], 1); print("[debug] calentando", t.title); try? await Task.sleep(for: .seconds(4))
            }
            PlayerModel.shared.play(tracks, at: arg("-DebugAlbumIndex").flatMap(Int.init) ?? min(2, max(tracks.count - 1, 0)))
            print("[debug] álbum:", a.title, "· artistId:", a.resolvedArtistId, "· movimiento:", a.motion != nil)
            if let sk = arg("-DebugSeek").flatMap(Double.init) {
                Task { try? await Task.sleep(for: .seconds(4)); print("[debug] seek a", sk); PlayerModel.shared.seek(to: sk) }
            }
            // -DebugQueueOps: con la siguiente ya precargada, cambios en la cola que no la afectan (no debe rehacerse) y uno que sí
            if flag("-DebugQueueOps") {
                Task { @MainActor in
                    let p = PlayerModel.shared
                    try? await Task.sleep(for: .seconds(10))
                    print("[cola] añadir al final"); p.addToQueue(tracks[tracks.count - 1])
                    try? await Task.sleep(for: .seconds(1))
                    print("[cola] mover dos posteriores"); p.moveUpcoming(from: IndexSet(integer: 3), to: 6)
                    try? await Task.sleep(for: .seconds(1))
                    print("[cola] quitar una posterior"); if let u = p.upcoming.dropFirst(2).first { p.removeUpcoming(at: u.pos) }
                    try? await Task.sleep(for: .seconds(1))
                    print("[cola] repetir: todo"); p.cycleRepeat()
                    try? await Task.sleep(for: .seconds(1))
                    print("[cola] reproducir a continuación (sí cambia la siguiente)"); p.addNext(tracks[0])
                }
            }
            // -DebugNetFlip: a los 8 s pasa a datos móviles (la canción que suena no debe cambiar de variante)
            // -DebugQualityFlip: a los 8 s el usuario cambia la calidad con Wi‑Fi a 128 (la canción que suena no debe cambiar)
            if flag("-DebugQualityFlip") {
                Task { @MainActor in
                    try? await Task.sleep(for: .seconds(8)); print("[calidad] → 128"); Settings.shared.qualityWifi = "128"
                    try? await Task.sleep(for: .seconds(3))
                    print("[calidad] tras el cambio: suena \(PlayerModel.shared.streamInfo.map { "\($0.codec) \($0.bitrate)" } ?? "?")")
                    try? await Task.sleep(for: .seconds(15))
                    print("[calidad] en la siguiente canción («\(PlayerModel.shared.current?.title ?? "-")»): suena \(PlayerModel.shared.streamInfo.map { "\($0.codec) \($0.bitrate)" } ?? "?")")
                }
            }
            if flag("-DebugNetFlip") {
                Task { @MainActor in
                    try? await Task.sleep(for: .seconds(8)); print("[red] → datos móviles"); NetworkMonitor.shared.debugSetCellular(true)
                    try? await Task.sleep(for: .seconds(3))
                    print("[red] tras el cambio: suena \(PlayerModel.shared.streamInfo.map { "\($0.codec) \($0.bitrate)" } ?? "?")")
                    try? await Task.sleep(for: .seconds(15))
                    print("[red] en la siguiente canción («\(PlayerModel.shared.current?.title ?? "-")»): suena \(PlayerModel.shared.streamInfo.map { "\($0.codec) \($0.bitrate)" } ?? "?")")
                }
            }
            if flag("-DebugSleepEnd") { PlayerModel.shared.setSleepTimer(minutes: nil); print("[debug] temporizador: al terminar la canción") }
            if flag("-DebugSeekEnd") {
                Task { try? await Task.sleep(for: .seconds(6)); let d = PlayerModel.shared.duration; print("[debug] salto a 5 s del final de", d); PlayerModel.shared.seek(to: max(d - 5, 0)) }
            }
            if flag("-DebugOpenPlayer") { try? await Task.sleep(for: .seconds(1)); router.showPlayer = true }
            for i in 0..<(Int(arg("-DebugSecs") ?? "") ?? 40) {
                let p = PlayerModel.shared
                print("[debug] t=\(i)s playing=\(p.isPlaying) pos=\(String(format: "%.1f", p.position)) motion=\(p.motion != nil) pista=\(p.current?.title ?? "-")")
                try? await Task.sleep(for: .seconds(1))
            }
            return
        }
        if flag("-DebugLibTest") { await libraryTest() }
        // -DebugLyricsDump "q1~q2": TTML crudo de la 1.ª pista de cada búsqueda (¿tiempos por palabra? ¿coros?)
        if let qs = arg("-DebugLyricsDump") {
            for q in qs.split(separator: "~").map(String.init) {
                guard let t = (try? await API.shared.search(q))?.tracks.first,
                      let l = try? await API.shared.lyrics(for: t, durationSec: Int(t.duration)) else { print("[letra] sin letra:", q); continue }
                let timed = l.lines.reduce(0) { $0 + $1.words.filter { $0.begin != nil }.count + $1.backing.filter { $0.begin != nil }.count }
                print("[letra] «\(t.title)» fuente=\(l.source) sincronizada=\(l.synced) por palabra=\(l.wordTimed) líneas=\(l.lines.count) fragmentos con tiempo=\(timed)")
                for line in l.lines where !line.backing.isEmpty || line.words.count > 6 {
                    print("[letra] \(line.time.map { String(format: "%.3f", $0) } ?? "-") «\(line.text)» → " + line.words.map { $0.begin == nil ? "·" : $0.text }.joined(separator: "|")
                          + (line.backing.isEmpty ? "" : "  coro: " + line.backing.map { $0.begin == nil ? "·" : "\($0.text)@\(String(format: "%.2f", $0.begin!))" }.joined(separator: "|")))
                }
                let items = LyricItem.build(l)
                print("[letra] elementos: \(items.count) (pausas \(items.filter { $0.kind == .pause }.count))")
            }
        }
        // -DebugLibUI: playlist «Prueba UI» de 4 pistas (del servidor) y abre la biblioteca; -DebugLibClean la borra
        if flag("-DebugLibUI"), let r = try? await API.shared.search("KAROL G") {
            _ = try? await API.shared.createPlaylist("Prueba UI", tracks: Array(r.tracks.prefix(4)))
            await LibraryStore.shared.sync()
            router.tab = .library
            if let id = arg("-DebugLibOpen") == "1" ? LibraryStore.shared.playlists.first(where: { $0.name == "Prueba UI" })?.id : nil { router.push(.local(id)) }
            else { router.push(.libraryPlaylists) }
        }
        if flag("-DebugLibClean") {
            await LibraryStore.shared.sync(force: true)
            for p in LibraryStore.shared.playlists where p.name == "Prueba UI" { _ = try? await API.shared.deletePlaylist(p.id) }
            await LibraryStore.shared.sync(force: true)
            print("[biblio] limpieza:", LibraryStore.shared.playlists.map(\.name))
        }
        if let m = arg("-DebugLua") {
            // -DebugLua "petición": envía a DJ Lua y comprueba que la cola se sustituye sin cortar el audio previo.
            let t0 = CFAbsoluteTimeGetCurrent()
            PlayerModel.shared.startLua(message: m, seed: PlayerModel.shared.current)
            Task { @MainActor in
                // Tiempo hasta que la cola de Lua manda (djId distinto de nil)
                for _ in 0..<240 {
                    if PlayerModel.shared.djId != nil { break }
                    try? await Task.sleep(for: .milliseconds(100))
                }
                print(String(format: "[lua] cola aplicada a los %.1f s", CFAbsoluteTimeGetCurrent() - t0))
            }
            for _ in 0..<60 {
                try? await Task.sleep(for: .seconds(1))
                let sel = PlayerModel.shared.luaSelection
                print("[lua] batch=\(sel?.batch ?? -99) next=\(sel?.nextStatus ?? "-") tracks=\(sel?.trackCount ?? 0) cola=\(PlayerModel.shared.upcoming.count) suena=\(PlayerModel.shared.current?.title ?? "-")")
                if let sel, sel.batch >= 0, PlayerModel.shared.djId != nil { break }
            }
            if flag("-DebugOpenPlayer") { try? await Task.sleep(for: .seconds(1)); router.showPlayer = true }
            if arg("-DebugMode") == "lua" { try? await Task.sleep(for: .seconds(1)); router.luaSeed = Router.LuaSeed(track: nil) }
            // -DebugLuaPage: abre la playlist generada (como hace el panel) para probar que crece sola.
            if flag("-DebugLuaPage") {
                Task { @MainActor in
                    for _ in 0..<600 {
                        if PlayerModel.shared.djId != nil { break }
                        try? await Task.sleep(for: .milliseconds(100))
                    }
                    guard let id = PlayerModel.shared.djId else { return }
                    try? await Task.sleep(for: .seconds(1))
                    fileLog("[debug] abre la playlist de Lua: \(id)")
                    router.push(.playlist(id))
                }
            }
            // -DebugLuaWatch: recuento real de la colección cada 3 s (crece sin que la pida el reproductor).
            if flag("-DebugLuaWatch") {
                Task { @MainActor in
                    for _ in 0..<20 {
                        try? await Task.sleep(for: .seconds(3))
                        guard let id = PlayerModel.shared.djId, let s = await API.shared.djSnapshot(id: id) else { continue }
                        fileLog("[lua-watch] tanda \(s.batch) siguiente \(s.nextStatus ?? "-") total \(s.trackCount) cola \(PlayerModel.shared.queueRevision)")
                    }
                }
            }
            return
        }
        if flag("-DebugPlayLiked") {
            // Reproduce Favoritos con su ruta: sirve para comprobar que la página de origen se guarda y restaura.
            await LibraryStore.shared.sync()
            let liked = LibraryStore.shared.liked
            fileLog("[debug] favoritos: \(liked.count) pistas")
            if !liked.isEmpty {
                PlayerModel.shared.play(liked, at: 0, from: "Favoritos", route: .librarySongs)
                try? await Task.sleep(for: .seconds(2))
            }
            return
        }
        if let q = arg("-DebugRadio") {            // -DebugRadio "consulta": radio desde la primera canción del resultado, con trazas.
            guard let r = try? await API.shared.search(q), let t = r.tracks.first else { fileLog("[radio-test] sin resultados"); return }
            fileLog("[radio-test] semilla «\(t.title)» — \(t.artist)")
            PlayerModel.shared.startRadio(t)
            for _ in 0..<40 {
                try? await Task.sleep(for: .seconds(1))
                let p = PlayerModel.shared
                fileLog("[radio-test] radio=\(p.radioId ?? "-") cola=\(p.upcoming.count + 1) contexto=«\(p.context)» suena=«\(p.current?.title ?? "-")»")
                if p.radioId != nil { break }
            }
            return
        }
        if let q = arg("-DebugPlay") {
            guard let r = try? await API.shared.search(q), !r.tracks.isEmpty else { print("[debug] sin resultados para", q); return }
            var tracks = Array(r.tracks.prefix(8))
            if flag("-DebugLongTitle") { tracks[0].title = "UNA NOCHE EN MEDELLÍN (REMIX) [feat. Cris MJ & Ryan Castro]" }
            if flag("-DebugStripIds") { tracks[0].albumId = ""; tracks[0].artistId = "" }      // como una fila de playlist sin ids
            PlayerModel.shared.play(tracks, at: 0)
            print("[debug] reproduciendo:", tracks[0].title, "—", tracks[0].artist)
            if flag("-DebugOpenPlayer") { try? await Task.sleep(for: .seconds(1)); router.showPlayer = true }
            if flag("-DebugRadioCurrent") {
                Task { @MainActor in
                    try? await Task.sleep(for: .seconds(2))
                    if let t = PlayerModel.shared.current { PlayerModel.shared.startRadio(t) }
                }
            }
            // -DebugGoto album|artist: lo mismo que el menú del nombre del artista en el reproductor
            if let g = arg("-DebugGoto") {
                try? await Task.sleep(for: .seconds(3))
                let t0 = CFAbsoluteTimeGetCurrent()
                print("[debug] ids antes:", tracks[0].albumId, tracks[0].artistId, "→", await API.shared.resolveIds(tracks[0]), "\(Int((CFAbsoluteTimeGetCurrent() - t0) * 1000)) ms")
                g == "album" ? router.openAlbum(of: tracks[0], fromPlayer: true) : router.openArtist(of: tracks[0], fromPlayer: true)
            }
            if let s = arg("-DebugSeek"), let sec = Double(s) {
                try? await Task.sleep(for: .seconds(4)); print("[debug] seek a", sec); PlayerModel.shared.seek(to: sec)
            }
            for i in 0..<(Int(arg("-DebugSecs") ?? "") ?? 40) {
                let p = PlayerModel.shared
                print("[debug] t=\(i)s playing=\(p.isPlaying) buffering=\(p.isBuffering) motion=\(p.motion != nil) pos=\(String(format: "%.1f", p.position)) dur=\(String(format: "%.1f", p.duration)) info=\(String(describing: p.streamInfo)) pista=\(p.current?.title ?? "-") err=\(p.lastError ?? "-")")
                try? await Task.sleep(for: .seconds(1))
            }
        } else if flag("-DebugOpenPlayer") {
            router.showPlayer = true
        }
    }
}

extension DebugHarness {
    /// Recorre el contrato de /library contra la cuenta de la sesión y deja la biblioteca como estaba
    /// (solo borra lo que crea y solo quita favoritos que no existían).
    @MainActor static func libraryTest() async {
        let lib = LibraryStore.shared, api = API.shared
        func p(_ s: String) { print("[biblio] " + s) }
        func settle() async { for _ in 0..<40 where lib.debugInflight > 0 { try? await Task.sleep(for: .milliseconds(100)) }; try? await Task.sleep(for: .milliseconds(300)) }
        guard let before = try? await api.library(rev: nil),
              let r = try? await api.search(arg("-DebugLibQuery") ?? "KAROL G"), r.tracks.count >= 8 else { p("sin índice o sin búsqueda"); return }
        let favBefore = Set(before.favorites.map(\.track.id))
        let fresh = r.tracks.filter { !favBefore.contains($0.id) }
        guard fresh.count >= 8 else { p("pocas pistas nuevas"); return }
        let (t1, t2, t3) = (fresh[0], fresh[1], fresh[2])
        p("antes: rev \(before.rev) · \(before.favorites.count) favoritos · \(before.playlists.count) playlists")

        // 1. Import de la biblioteca local anterior
        lib.debugSeedLegacy(liked: [t1], playlists: [LocalPlaylist(id: "pdebug" + String(Int(Date().timeIntervalSince1970), radix: 36), name: "Prueba import iOS", tracks: [t2, t3])])
        await lib.sync()
        p("oferta de import: \(lib.importOffer.map { "\($0.favorites) favoritos, \($0.playlists) playlists" } ?? "ninguna")")
        await lib.acceptImport()
        let imported = lib.playlists.first { $0.name == "Prueba import iOS" }
        p("import: rev \(lib.debugRev ?? -1) · favorito importado \(lib.isLiked(t1.id)) · playlist \(imported?.id ?? "—") con \(imported?.trackCount ?? -1) pistas · sin sincronizar \(lib.unsynced)")
        let again = try? await api.importLibrary(deviceId: DeviceId.value, favorites: [t1], playlists: [])
        p("import repetido: alreadyImported \(again?.alreadyImported ?? false) · rev \(again?.rev ?? -1)")

        // 2. 304
        let same = try? await api.library(rev: lib.debugRev)
        p("?rev= igual → \(same == nil ? "304" : "200 (!)")")

        // 3. Favorito, ráfaga de 8 y vuelta atrás
        lib.toggleLike(t2); await settle()
        let afterLike = try? await api.library(rev: nil)
        p("like: en servidor \(afterLike?.favorites.first?.track.id == t2.id) (al frente) · rev local \(lib.debugRev ?? -1) = servidor \(afterLike?.rev ?? -1)")
        let burst = Array(fresh[3..<8])
        burst.forEach { lib.toggleLike($0) }; await settle()
        let afterBurst = try? await api.library(rev: nil)
        p("ráfaga de \(burst.count): todos en servidor \(burst.allSatisfy { b in afterBurst?.favorites.contains { $0.track.id == b.id } ?? false }) · rev local \(lib.debugRev ?? -1) = servidor \(afterBurst?.rev ?? -1)")

        // 4. Playlist: añadir, repetido, quitar, renombrar
        var pid = imported?.id
        if pid == nil, let c = try? await api.createPlaylist("Prueba import iOS", tracks: [t2, t3]) { pid = c.playlist.id; await lib.sync() }
        if let pid {
            lib.add(fresh[3], to: pid); await settle()
            let dup = try? await api.addTracks([fresh[3]], to: pid)
            p("añadir repetida: added \(dup?.added ?? -1)")
            let pre = try? await api.libraryPlaylist(pid)
            p("pistas en servidor: \(pre?.playlist.tracks.map { $0.track.id + " " + $0.track.title } ?? []) · t2 = \(t2.id) \(t2.title)")
            // Orden: la permutación invertida; luego un orden con rev viejo → 409 y recarga
            await lib.loadPlaylist(pid)
            if let pl = lib.playlists.first(where: { $0.id == pid }), pl.tracks.count >= 2 {
                let want = pl.tracks.map(\.id).reversed() as [String]
                lib.move(in: pid, from: IndexSet(integer: 0), to: pl.tracks.count); await settle()
                let o = try? await api.libraryPlaylist(pid)
                p("ordenar: servidor \(o?.playlist.tracks.map(\.track.id) == lib.playlists.first { $0.id == pid }?.tracks.map(\.id) ? "= espejo" : "≠ espejo (!)") · \(want.count) pistas")
                do { _ = try await api.reorder(pid, trackIds: want, expectedRev: 0); p("orden con rev viejo: aceptado (!)") }
                catch { p("orden con rev viejo: \((error as? APIError)?.code ?? "\(error)")") }
                do { _ = try await api.reorder(pid, trackIds: [want[0]], expectedRev: nil); p("orden incompleto: aceptado (!)") }
                catch { p("orden incompleto: \((error as? APIError)?.code ?? "\(error)")") }
            }
            lib.remove(t2, from: pid); lib.rename(pid, to: "Prueba iOS renombrada"); await settle()
            await lib.loadPlaylist(pid)
            let d = try? await api.libraryPlaylist(pid)
            p("detalle: «\(d?.playlist.name ?? "")» \(d?.playlist.tracks.map(\.track.title) ?? []) · espejo \(lib.playlists.first { $0.id == pid }?.tracks.map(\.title) ?? [])")
            lib.deletePlaylist(pid)
        }
        // 5. Crear con pista inicial y borrar
        lib.createPlaylist("Prueba iOS nueva", with: [t3]); await settle()
        let created = lib.playlists.first { $0.name == "Prueba iOS nueva" }
        p("crear: \(created?.id ?? "—") con \(created?.trackCount ?? -1) pista")
        if let c = created { lib.deletePlaylist(c.id) }
        // 6. Seguir / dejar de seguir (solo si no se seguía ya)
        if let a = r.artists.first(where: { !$0.id.isEmpty && !lib.isFollowing($0.id) }) {
            lib.toggleFollow(a); await settle()
            let f1 = try? await api.library(rev: nil)
            p("seguir \(a.name) (\(a.id)): en servidor \(f1?.following.contains { $0.id == a.id } ?? false) · rev local \(lib.debugRev ?? -1) = servidor \(f1?.rev ?? -1)")
            lib.toggleFollow(a); await settle()
            let f2 = try? await api.library(rev: nil)
            p("dejar de seguir: fuera \(!(f2?.following.contains { $0.id == a.id } ?? true))")
        }
        // 7. Limpieza: solo lo que no estaba antes
        for t in [t1, t2] + burst where lib.isLiked(t.id) { lib.toggleLike(t) }
        await settle()
        await lib.sync(force: true)
        let after = try? await api.library(rev: nil)
        p("después: rev \(after?.rev ?? -1) · \(after?.favorites.count ?? -1) favoritos (antes \(before.favorites.count)) · \(after?.playlists.count ?? -1) playlists (antes \(before.playlists.count)) · espejo \(lib.liked.count)/\(lib.playlists.count)")
    }
}
#endif

extension Array { subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil } }
