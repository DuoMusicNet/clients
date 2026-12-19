import Foundation
import Observation
import SwiftUI

/// Ajustes de la app (UserDefaults).
@Observable
final class Settings {
    static let shared = Settings()
    private let d = UserDefaults.standard

    var qualityWifi: String { didSet { d.set(qualityWifi, forKey: "qualityWifi"); Settings.audioChanged() } }
    var qualityMobile: String { didSet { d.set(qualityMobile, forKey: "qualityMobile"); Settings.audioChanged() } }
    /// Dolby Atmos activado: el nivel lo decide la calidad de la red activa (ver `currentSpatial`).
    var spatial: Bool { didSet { d.set(spatial, forKey: "spatial"); Settings.audioChanged() } }
    /// Carátulas animadas (solo con Wi‑Fi, sin ahorro de energía ni «Reducir movimiento»).
    var animatedCovers: Bool { didSet { d.set(animatedCovers, forKey: "animatedCovers") } }
    /// Carátula animada también en la pantalla de bloqueo (se apaga sola si la app se cerró de golpe con ella activa).
    var lockScreenMotion: Bool { didSet { d.set(lockScreenMotion, forKey: "lockScreenMotion") } }
    /// Carátulas animadas también con datos móviles (cada álbum son unos 10–25 MB la primera vez; luego quedan en caché).
    var motionOnCellular: Bool { didSet { d.set(motionOnCellular, forKey: "motionOnCellular") } }
    /// Aviso al abrir la app cuando hay una versión nueva (OTA). Desactivado, solo se ve en Ajustes → Aplicación.
    var updateAlerts: Bool { didSet { d.set(updateAlerts, forKey: "updateAlerts") } }
    /// Etiqueta de calidad (códec y bitrate) bajo la barra de progreso del reproductor.
    var showQualityLabel: Bool { didSet { d.set(showQualityLabel, forKey: "showQualityLabel") } }
    var autoplay: Bool { didSet { d.set(autoplay, forKey: "autoplay") } }

    /// ¿Se pueden mostrar carátulas animadas ahora mismo? `nil` = sí; si no, el motivo (para el registro).
    var motionBlockedReason: String? {
        let n = NetworkMonitor.shared
        if !animatedCovers { return "desactivadas en Ajustes" }
        if n.isConstrained { return "modo de datos reducidos" }
        if n.isExpensive && !motionOnCellular { return "datos móviles (desactivado en Ajustes)" }
        if ProcessInfo.processInfo.isLowPowerModeEnabled { return "modo de ahorro de energía" }
        return nil
    }
    /// Nombre de usuario de la sesión (se rellena al comprobarla).
    var username: String { didSet { d.set(username, forKey: "username") } }
    /// Id estable de la cuenta (`user.id` de `/auth/me`): propietario del espejo de la biblioteca.
    var userId: String { didSet { d.set(userId, forKey: "userId") } }

    var profileKey: String { API.shared.profile.key(for: userId) }
    var catalogRevision = 0
    var historyEnabled: Bool {
        get { API.shared.profile.history && !d.bool(forKey: "historyDisabled." + profileKey) }
        set { d.set(!newValue, forKey: "historyDisabled." + profileKey) }
    }

    /// Sesión confirmada por el servidor (login o `/auth/me`).
    func signedIn(_ u: CoreUser) { if username != u.username { username = u.username }; if userId != u.id { userId = u.id } }

    init() {
        username = d.string(forKey: "username") ?? ""
        userId = d.string(forKey: "userId") ?? ""
        // Por defecto, Alta (320 kbps): sin pérdida solo para quien lo elija en Ajustes (ahorra ancho de banda).
        qualityWifi = d.string(forKey: "qualityWifi") ?? "320"
        qualityMobile = d.string(forKey: "qualityMobile") ?? "192"
        animatedCovers = d.object(forKey: "animatedCovers") == nil ? true : d.bool(forKey: "animatedCovers")
        motionOnCellular = d.object(forKey: "motionOnCellular") == nil ? true : d.bool(forKey: "motionOnCellular")
        lockScreenMotion = d.object(forKey: "lockScreenMotion") == nil ? true : d.bool(forKey: "lockScreenMotion")
        // Hasta la 2.0.17 `CrashWatch` lo apagaba solo tras cualquier cierre «anómalo» (actualizar, cerrar desde el multitarea):
        // se vuelve a encender una vez
        if !d.bool(forKey: "lockScreenMotionReset2") { d.set(true, forKey: "lockScreenMotionReset2"); lockScreenMotion = true; d.set(true, forKey: "lockScreenMotion") }      // en init no salta didSet
        updateAlerts = d.object(forKey: "updateAlerts") == nil ? true : d.bool(forKey: "updateAlerts")
        showQualityLabel = d.object(forKey: "showQualityLabel") == nil ? false : d.bool(forKey: "showQualityLabel")
        autoplay = d.object(forKey: "autoplay") == nil ? true : d.bool(forKey: "autoplay")
        spatial = d.object(forKey: "spatial") == nil ? true : d.bool(forKey: "spatial")   // Dolby Atmos activado por defecto
        // La 2.0.10 tuvo un selector de nivel por red: si se había dejado en «Desactivado» con Wi‑Fi, se respeta
        if d.string(forKey: "spatialWifi") == "off" { spatial = false; d.removeObject(forKey: "spatialWifi"); d.removeObject(forKey: "spatialMobile") }
        #if DEBUG
        print("[ajustes] bloqueo animado=\(lockScreenMotion) guardado=\(String(describing: d.object(forKey: "lockScreenMotion"))) reset=\(d.bool(forKey: "lockScreenMotionReset2"))")
        #endif
    }

    /// Aviso de que cambió algo que decide qué variante de audio se pide (calidad, espacial o la red activa).
    static let audioDidChange = Notification.Name("duomusic.audioSettingsChanged")
    /// `network`: lo cambió la red (Wi‑Fi ↔ datos móviles), no el usuario (solo para el registro). En ambos casos la canción que
    /// suena sigue con su variante y la nueva calidad se pide desde la siguiente.
    static func audioChanged(network: Bool = false) {
        NotificationCenter.default.post(name: audioDidChange, object: nil, userInfo: ["network": network])
    }

    /// Calidad según la red activa en este momento (se evalúa al abrir cada pista).
    func currentQuality() -> String { NetworkMonitor.shared.isCellular ? qualityMobile : qualityWifi }
    /// Nivel de Dolby Atmos según la calidad elegida para la red activa (`nil` = sin espacial). Si la pista no tiene ese nivel,
    /// el servidor da el más cercano y, a igual distancia, el superior (medio → alto; bajo → medio → alto).
    func currentSpatial() -> String? {
        guard spatial else { return nil }
        return ["original": "high", "320": "medium", "192": "low", "128": "low"][currentQuality()] ?? "1"
    }
    /// Resumen para el registro: «320», «original + Atmos alto»…
    func audioSummary() -> String {
        let net = NetworkMonitor.shared.isCellular ? "datos móviles" : "Wi‑Fi"
        return "\(net): \(currentQuality())" + (currentSpatial().map { " + Atmos \(Self.spatialName($0))" } ?? "")
    }
    static func spatialName(_ v: String) -> String { ["1": "máximo", "high": "alto", "medium": "medio", "low": "bajo"][v] ?? v }


    static let qualities: [(id: String, label: String)] = [
        ("original", "Original"), ("320", "Alta (320 kbps)"), ("192", "Media (192 kbps)"), ("128", "Ahorro (128 kbps)"),
    ]
}

/// Biblioteca: «me gusta», playlists propias y artistas seguidos viven en el servidor (por cuenta, `/library`) y aquí hay un
/// espejo de esa cuenta (`owner` = `user.id`) para arrancar sin red y pintar sin esperas. Álbumes guardados, reproducidos e
/// historial de búsqueda siguen siendo locales, también de esa cuenta: al entrar otra se vacían.
/// Las escrituras se aplican al momento en el espejo, se mandan al servidor y se deshacen si falla; una respuesta que llega
/// cuando ya es otra cuenta (o otra sesión) se descarta.
/// La biblioteca solo local de instalaciones anteriores a la 2.0.22 se guarda aparte (`legacyLibrary`) y se sube con
/// `/library/import` cuando el usuario lo confirma para la cuenta que ha entrado.
@MainActor @Observable
final class LibraryStore {
    static let shared = LibraryStore()
    private let d = UserDefaults.standard

    var liked: [Track] { didSet { likedIds = Set(liked.map(\.id)); save(liked, "liked") } }
    /// Ids de `liked`, para saber en O(1) si una canción es favorita (lo pregunta cada fila de las listas).
    private(set) var likedIds: Set<String> = []
    var playlists: [LocalPlaylist] { didSet { save(playlists, "playlists") } }
    var recents: [String] { didSet { d.set(recents, forKey: "recents") } }
    /// Álbumes guardados en la biblioteca: con cuenta, espejo de `/library.savedAlbums` (antes de la 2.5.5 solo locales; se
    /// suben una vez por cuenta, ver `uploadLocalAlbums`).
    var albums: [Album] { didSet { save(albums, "albums") } }
    /// Playlists del catálogo guardadas en la cuenta (`/library.savedPlaylists`): referencias, se abren con su detalle actual.
    private(set) var savedPlaylists: [PlaylistInfo] { didSet { save(savedPlaylists, "savedPlaylists") } }
    /// Álbumes escuchados hace poco (más reciente primero), para «Reproducido recientemente».
    var played: [Album] { didSet { save(played, "played") } }
    /// La última sincronización con el servidor falló (sin red): se muestra el espejo con el aviso «Sin sincronizar».
    private(set) var unsynced = false
    private(set) var syncing = false
    /// Artistas seguidos (de `/library.following`), el más reciente primero.
    private(set) var following: [FollowedEntry] { didSet { save(following, "following") } }
    /// Biblioteca local anterior sin importar: se pregunta si subirla a la cuenta actual (`nil` = nada que ofrecer).
    private(set) var importOffer: (favorites: Int, playlists: Int)?

    /// Cuenta del espejo (`user.id`; «» = sin cuenta) y último `rev` del servidor.
    private var owner: String { didSet { d.set(owner, forKey: "libraryOwner") } }
    private var rev: Int? { didSet { d.set(rev, forKey: "libraryRev") } }
    /// Última `catalogRev` del servidor: va con `rev` en la lectura condicional.
    private var catalogRev: String? { didSet { d.set(catalogRev, forKey: "libraryCatalogRev") } }
    private var inflight = 0
    private var resyncAfterWrites = false
    /// Última escritura encolada: las escrituras van al servidor de una en una y en orden (un «me gusta» y su «ya no» rápidos
    /// llegaban a la vez y el servidor podía aplicarlos al revés).
    private var lastWrite: Task<Void, Never>?
    /// Sube al cerrar sesión o cambiar de cuenta: lo que estaba en vuelo de la anterior ya no se aplica.
    private var generation = 0
    private var serverMode: Bool { !owner.isEmpty }

    private struct Legacy: Codable { var liked: [Track]; var playlists: [LocalPlaylist] }

    init() {
        liked = Self.load("liked") ?? []
        playlists = Self.load("playlists") ?? []
        following = Self.load("following") ?? []
        recents = d.stringArray(forKey: "recents") ?? []
        albums = Self.load("albums") ?? []
        savedPlaylists = Self.load("savedPlaylists") ?? []
        played = Self.load("played") ?? []
        owner = d.string(forKey: "libraryOwner") ?? ""
        rev = d.object(forKey: "libraryRev") as? Int
        catalogRev = d.string(forKey: "libraryCatalogRev")
        likedIds = Set(liked.map(\.id))      // en init no salta el didSet
        // Biblioteca de antes de la 2.0.22 (sin propietario, nunca importada): se aparta como respaldo antes de que el espejo
        // del servidor la sustituya
        if owner.isEmpty, !d.bool(forKey: "libraryImported"), d.data(forKey: "legacyLibrary") == nil {
            let legacy = Legacy(liked: liked, playlists: playlists.filter { !$0.id.hasPrefix("u") })
            if !legacy.liked.isEmpty || !legacy.playlists.isEmpty, let data = try? JSONEncoder().encode(legacy) { d.set(data, forKey: "legacyLibrary") }
        }
    }

    func hasAlbum(_ id: String) -> Bool { albums.contains { $0.id == id } }
    /// Con cuenta se guarda en el servidor (`saved-albums`, idempotente); si falla se deshace.
    @MainActor
    func toggleAlbum(_ a: Album) {
        if let i = albums.firstIndex(where: { $0.id == a.id }) {
            let old = albums.remove(at: i)
            if serverMode { write({ try await API.shared.unsaveAlbum(a.id).rev }, undo: { [self] in if !hasAlbum(old.id) { albums.insert(old, at: min(i, albums.count)) } }) }
        } else {
            albums.insert(a, at: 0)
            if serverMode { write({ try await API.shared.saveAlbum(a.id).rev }, undo: { [self] in albums.removeAll { $0.id == a.id } }) }
        }
    }

    func isSaved(playlist id: String) -> Bool { savedPlaylists.contains { $0.id == id } }
    /// Guarda o quita una playlist del catálogo de la cuenta (solo la referencia: no crea una playlist propia).
    @MainActor
    func toggleSaved(_ p: PlaylistInfo) {
        guard serverMode else { return }
        if let i = savedPlaylists.firstIndex(where: { $0.id == p.id }) {
            let old = savedPlaylists.remove(at: i)
            write({ try await API.shared.unsavePlaylist(p.id).rev }, undo: { [self] in if !isSaved(playlist: old.id) { savedPlaylists.insert(old, at: min(i, savedPlaylists.count)) } })
            Toast.shared.show("Quitada de tu música", symbol: "checkmark")
        } else {
            savedPlaylists.insert(p, at: 0)
            write({ try await API.shared.savePlaylist(p.id).rev }, undo: { [self] in savedPlaylists.removeAll { $0.id == p.id } })
            Toast.shared.show("Playlist guardada en tu música", symbol: "checkmark")
        }
    }
    /// Anota el álbum de una pista que empieza a sonar (sin duplicados, máx. 24).
    func recordPlayed(_ t: Track) {
        guard !t.albumId.isEmpty else { return }
        if played.first?.id == t.albumId { return }
        let a = Album(id: t.albumId, title: t.album, artist: t.artist, artistId: t.artistId, coverUrl: t.coverUrl, coverUrlHi: t.coverUrlHi, year: 0)
        played = Array(([a] + played.filter { $0.id != t.albumId }).prefix(24))
    }

    private static func load<T: Decodable>(_ key: String) -> T? { LibraryDisk.shared.load(key) }
    private func save<T: Encodable>(_ v: T, _ key: String) { LibraryDisk.shared.save(v, key) }

    // MARK: Sincronización

    /// Trae el índice del servidor (`?rev=` → 304 si no cambió, sin tocar el espejo). Si el espejo es de otra cuenta se vacía
    /// antes (también lo local: recientes, álbumes, historial); una cuenta que entró con el `user` antiguo (nombre) se
    /// conserva.
    @MainActor
    func sync(force: Bool = false) async {
        let user = Settings.shared.profileKey
        guard !user.isEmpty, !syncing else { return }
        if inflight > 0 { resyncAfterWrites = true; return }      // no pisar lo que aún se está guardando
        if owner != user { switchOwner(to: user) }
        syncing = true; defer { syncing = false }
        let gen = generation
        do {
            // Sin la subida única de álbumes hecha, lectura completa: con un 304 `apply` no llegaría a compararlos
            let doc = try await API.shared.library(rev: force || !albumsUploaded ? nil : rev, catalogRev: catalogRev)
            guard gen == generation, owner == user else { return }      // cambió la cuenta mientras tanto
            if let doc, inflight == 0, doc.rev >= (rev ?? 0) || force { apply(doc) }
            if inflight==0 { refreshCopies() }
            unsynced = false
        } catch APIError.unauthenticated {
            Router.shared.sessionExpired = true
        } catch {
            if gen == generation { unsynced = true }
        }
        refreshImportOffer()
    }

    @MainActor
    func refreshCopies(manual:Bool=false) {
        let saved=OfflineCopies.shared
        guard saved.enabled,!saved.lists.isEmpty,owner==Settings.shared.profileKey,
              manual || (!NetworkMonitor.shared.isCellular && !NetworkMonitor.shared.isExpensive) else{return}
        let gen=generation
        copyTask?.cancel()
        copyTask=Task{
            guard let inventory=try? await API.shared.sources(),gen==generation,!Task.isCancelled else{return}
            saved.inventory(inventory,account:owner)
            for item in saved.lists {
                guard !Task.isCancelled,gen==generation,saved.enabled else{return}
                if item.id=="liked" {
                    saved.pin(item.id,title:item.title,tracks:liked,manual:manual)
                }else if item.id.hasPrefix("u"), let detail=try? await API.shared.libraryPlaylist(item.id),
                          !Task.isCancelled,gen==generation,saved.lists.contains(item),owner==Settings.shared.profileKey {
                    saved.pin(item.id,title:detail.playlist.name,tracks:detail.playlist.tracks.map(\.track),manual:manual)
                }else if !item.id.hasPrefix("u"), let detail=try? await API.shared.playlist(item.id, force: manual),
                          !Task.isCancelled,gen==generation,saved.lists.contains(item),owner==Settings.shared.profileKey {
                    // Playlist del catálogo (p. ej. «This Is …»): su contenido se actualiza desde el catálogo
                    saved.pin(item.id,title:detail.title,tracks:detail.tracks,manual:manual,cover:detail.coverUrl)
                }
            }
        }
    }
    @ObservationIgnored private var copyTask:Task<Void,Never>?
    @MainActor
    private func switchOwner(to user: String) {
        let sameAccount = API.shared.profile.hosted && owner == Settings.shared.username        // espejo de la 2.0.22 (por nombre) de esta misma cuenta
        generation += 1; inflight = 0; resyncAfterWrites = false; lastWrite = nil
        if !sameAccount { liked = []; playlists = []; following = []; albums = []; savedPlaylists = []; played = []; recents = [] }
        owner = user; rev = nil; catalogRev = nil; unsynced = false
    }

    /// Hay respaldo local sin importar → se ofrece subirlo (una vez por cuenta, salvo que se acepte).
    private func refreshImportOffer() {
        guard API.shared.profile.hosted, serverMode, let data = d.data(forKey: "legacyLibrary"), let l = try? JSONDecoder().decode(Legacy.self, from: data),
              !(d.stringArray(forKey: "legacyDeclined") ?? []).contains(owner) else { importOffer = nil; return }
        importOffer = (l.liked.count, l.playlists.count)
    }

    /// Sube la biblioteca local anterior a la cuenta actual. Solo cuando el servidor lo confirma (`alreadyImported` también
    /// cuenta) se da por terminada; el respaldo se conserva. 413 = no cabe: no se marca y se avisa.
    @MainActor
    func acceptImport() async {
        guard API.shared.profile.hosted, serverMode, let data = d.data(forKey: "legacyLibrary"), let l = try? JSONDecoder().decode(Legacy.self, from: data) else { return }
        importOffer = nil
        do {
            let r = try await API.shared.importLibrary(deviceId: DeviceId.value, favorites: l.liked, playlists: l.playlists)
            PlaybackLog.shared.log("Biblioteca importada: \(r.favoritesAdded) favoritos, \(r.playlistsCreated) playlists\(r.alreadyImported ? " (ya estaba)" : "")")
            d.set(true, forKey: "libraryImported")
            d.set(data, forKey: "legacyLibraryImported"); d.removeObject(forKey: "legacyLibrary")      // respaldo, ya sin ofrecerlo
            Toast.shared.show(r.alreadyImported ? "Tu biblioteca ya estaba en la cuenta" : "Biblioteca subida a tu cuenta", symbol: "checkmark")
            await sync(force: true)
        } catch APIError.unauthenticated {
            Router.shared.sessionExpired = true
        } catch {
            refreshImportOffer()
            let full = (error as? APIError)?.code == "LIMIT_REACHED"
            Toast.shared.show(full ? "No cabe en tu cuenta (límite de favoritos o playlists)" : "No se pudo subir la biblioteca", symbol: "exclamationmark.triangle")
        }
    }
    /// «No importar» en esta cuenta: no se vuelve a preguntar en ella (el respaldo se queda en el dispositivo).
    func declineImport() {
        importOffer = nil
        d.set((d.stringArray(forKey: "legacyDeclined") ?? []) + [owner], forKey: "legacyDeclined")
    }

    #if DEBUG
    /// Simula una instalación anterior a la 2.0.22 (biblioteca solo local, sin importar).
    func debugSeedLegacy(liked: [Track], playlists: [LocalPlaylist]) {
        owner = ""; rev = nil; d.set(false, forKey: "libraryImported"); d.removeObject(forKey: "legacyDeclined")
        d.set(try? JSONEncoder().encode(Legacy(liked: liked, playlists: playlists)), forKey: "legacyLibrary")
    }
    var debugRev: Int? { rev }
    var debugInflight: Int { inflight }
    #endif

    /// Al cerrar sesión: el espejo y lo local eran de esa cuenta. (El respaldo de la biblioteca anterior se conserva.)
    func signedOut() {
        generation += 1; inflight = 0; resyncAfterWrites = false; lastWrite = nil
        syncing = false
        owner = ""; rev = nil; catalogRev = nil; liked = []; playlists = []; following = []; albums = []; savedPlaylists = []; played = []; recents = []
        unsynced = false; importOffer = nil
    }

    private func apply(_ doc: LibraryDoc) {
        rev = doc.rev; catalogRev = doc.catalogRev
        let favs = doc.favorites.map(\.track)
        if favs != liked { liked = favs }
        if doc.following != following { following = doc.following }
        if doc.savedPlaylists != savedPlaylists { savedPlaylists = doc.savedPlaylists }
        // Álbumes: los que solo estaban en el iPhone se conservan (delante) hasta que se suban a la cuenta
        let pending = albumsUploaded ? [] : albums.filter { a in !doc.savedAlbums.contains { $0.id == a.id } }
        let nextAlbums = pending + doc.savedAlbums
        if nextAlbums != albums { albums = nextAlbums }
        if !albumsUploaded { uploadLocalAlbums(pending) }
        let old = Dictionary(playlists.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        let next = doc.playlists.map { r in
            var p = old[r.id] ?? LocalPlaylist(id: r.id, name: r.name, tracks: [])
            p.name = r.name; p.count = r.trackCount; p.cover = r.coverUrl
            if p.updatedAt != r.updatedAt { p.loaded = nil }      // las pistas del espejo pueden estar viejas
            p.updatedAt = r.updatedAt
            return p
        }
        if next != playlists { playlists = next }
    }

    /// Los álbumes guardados antes de la 2.5.5 vivían solo en el iPhone: se suben una vez por cuenta (`saved-albums` es
    /// idempotente; límite de 200). Hasta que todos llegan no se marca, y `apply` los sigue conservando.
    private var albumsUploaded: Bool { d.bool(forKey: "albumsUploaded." + owner) }
    private var uploadingAlbums = false
    private func uploadLocalAlbums(_ pending: [Album]) {
        let key = "albumsUploaded." + owner
        guard serverMode, !uploadingAlbums else { return }
        if pending.isEmpty { d.set(true, forKey: key); return }
        uploadingAlbums = true
        let gen = generation
        Task { @MainActor in
            defer { uploadingAlbums = false }
            var ok = true
            for a in pending.prefix(200) {
                guard gen == generation else { return }
                do { _ = try await API.shared.saveAlbum(a.id) } catch { ok = false; break }
            }
            guard gen == generation, ok else { return }
            d.set(true, forKey: key)
            PlaybackLog.shared.log("Biblioteca: \(min(pending.count, 200)) álbumes del iPhone guardados en la cuenta")
            await sync(force: true)
        }
    }

    /// Pistas de una playlist del servidor (el índice no las trae). 404 = ya no existe (borrada desde otro dispositivo).
    @MainActor
    func loadPlaylist(_ id: String) async {
        guard serverMode, id.hasPrefix("u") else { return }
        let gen = generation
        do {
            let r = try await API.shared.libraryPlaylist(id)
            guard gen == generation else { return }
            setDetail(r.playlist)
        } catch APIError.http(404, _) {
            if gen == generation { playlists.removeAll { $0.id == id } }
        } catch APIError.unauthenticated { Router.shared.sessionExpired = true } catch { if gen == generation { unsynced = true } }
    }

    private func setDetail(_ p: LibraryPlaylist) {
        guard let i = playlists.firstIndex(where: { $0.id == p.id }) else { return }
        playlists[i].name = p.name; playlists[i].tracks = p.tracks.map(\.track)
        playlists[i].updatedAt = p.updatedAt; playlists[i].loaded = p.updatedAt
        playlists[i].count = p.tracks.count
    }

    /// Escritura en el servidor: si falla se deshace el cambio local. El `rev` devuelto, si es el siguiente al conocido,
    /// evita volver a pedir el índice; si no (otro dispositivo cambió algo), se resincroniza al terminar las escrituras.
    @MainActor
    private func write(_ op: @escaping () async throws -> Int, undo: @escaping () -> Void) {
        inflight += 1
        let gen = generation
        let previous = lastWrite
        lastWrite = Task { @MainActor in
            await previous?.value      // en orden: la anterior ya llegó al servidor
            guard gen == generation else { return }
            do {
                let r = try await op()
                guard gen == generation else { return }      // la cuenta cambió: ni se aplica ni se resincroniza aquí
                if let cur = rev, r == cur + 1 { rev = r } else if r != rev { resyncAfterWrites = true }
            } catch {
                guard gen == generation else { return }
                undo()
                PlaybackLog.shared.log("Biblioteca: escritura fallida (\(error.localizedDescription)); deshecha")
                #if DEBUG
                print("[biblio] escritura fallida:", error)
                #endif
                switch error {
                case APIError.unauthenticated: Router.shared.sessionExpired = true
                case APIError.http(413, _): Toast.shared.show(error.localizedDescription, symbol: "exclamationmark.triangle")
                case APIError.http(404, _): Toast.shared.show("Esa playlist ya no existe", symbol: "exclamationmark.triangle"); resyncAfterWrites = true
                case APIError.http(409, _): Toast.shared.show("La playlist cambió en otro dispositivo; se ha recargado", symbol: "arrow.clockwise"); resyncAfterWrites = true
                case APIError.retired: Toast.shared.show(error.localizedDescription, symbol: "exclamationmark.triangle")
                default: Toast.shared.show("No se pudo guardar en tu biblioteca", symbol: "wifi.exclamationmark"); resyncAfterWrites = true
                }
            }
            inflight -= 1
            if inflight == 0, resyncAfterWrites { resyncAfterWrites = false; await sync() }
            else if inflight==0 {refreshCopies()}
        }
    }

    // MARK: Favoritos y playlists

    func isLiked(_ id: String) -> Bool { likedIds.contains(id) }
    @MainActor
    func toggleLike(_ t: Track) {
        if let i = liked.firstIndex(where: { $0.id == t.id }) {
            liked.remove(at: i)
            if serverMode { write({ try await API.shared.unlike(t.id).rev }, undo: { [self] in if !isLiked(t.id) { liked.insert(t, at: min(i, liked.count)) } }) }
        } else {
            liked.insert(t, at: 0)
            if serverMode { write({ try await API.shared.like(t).rev }, undo: { [self] in liked.removeAll { $0.id == t.id } }) }
        }
    }

    /// Crea la playlist (con pistas iniciales, opcional). En el servidor espera a su id (`u…`) antes de mostrarla.
    @MainActor
    func createPlaylist(_ name: String, with tracks: [Track] = []) {
        let name = name.trimmingCharacters(in: .whitespaces)
        guard serverMode else {
            playlists.append(LocalPlaylist(id: "p" + String(Int(Date().timeIntervalSince1970 * 1000), radix: 36), name: name, tracks: tracks))
            return
        }
        let gen = generation
        write({ [self] in
            let r = try await API.shared.createPlaylist(name, tracks: tracks)
            guard gen == generation else { return r.rev }
            let p = r.playlist
            playlists.append(LocalPlaylist(id: p.id, name: p.name, tracks: p.tracks.map(\.track), count: p.tracks.count,
                                           cover: p.tracks.first?.track.coverUrl, updatedAt: p.updatedAt, loaded: p.updatedAt))
            return r.rev
        }, undo: {})
    }
    @MainActor
    /// Sin las pistas cargadas (solo el índice) no se puede saber si ya estaba: decide el servidor (`added`).
    func add(_ t: Track, to playlistId: String) {
        guard let i = playlists.firstIndex(where: { $0.id == playlistId }), !playlists[i].tracks.contains(where: { $0.id == t.id }) else { return }
        let loaded = !serverMode || playlists[i].loaded != nil
        if loaded { playlists[i].tracks.append(t) }
        playlists[i].count = (playlists[i].count ?? 0) + 1
        guard serverMode else { return }
        write({ [self] in
            let r = try await API.shared.addTracks([t], to: playlistId)
            if r.added == 0, let i = playlists.firstIndex(where: { $0.id == playlistId }) { playlists[i].count = max((playlists[i].count ?? 1) - 1, 0) }
            return r.rev
        }, undo: { [self] in
            if let i = playlists.firstIndex(where: { $0.id == playlistId }) { playlists[i].tracks.removeAll { $0.id == t.id }; playlists[i].count = max((playlists[i].count ?? 1) - 1, 0) }
        })
    }
    @MainActor
    func remove(_ t: Track, from playlistId: String) {
        if playlistId == "liked" { if isLiked(t.id) { toggleLike(t) }; return }
        guard let i = playlists.firstIndex(where: { $0.id == playlistId }) else { return }
        let j = playlists[i].tracks.firstIndex { $0.id == t.id }
        if let j { playlists[i].tracks.remove(at: j) }
        if j != nil || playlists[i].loaded == nil { playlists[i].count = max((playlists[i].count ?? 1) - 1, 0) }
        guard serverMode else { return }
        write({ try await API.shared.removeTrack(t.id, from: playlistId).rev }, undo: { [self] in
            guard let i = playlists.firstIndex(where: { $0.id == playlistId }) else { return }
            if let j { playlists[i].tracks.insert(t, at: min(j, playlists[i].tracks.count)) }
            playlists[i].count = (playlists[i].count ?? 0) + 1
        })
    }
    @MainActor
    func rename(_ playlistId: String, to name: String) {
        guard let i = playlists.firstIndex(where: { $0.id == playlistId }) else { return }
        let old = playlists[i].name
        playlists[i].name = name
        if serverMode {
            write({ try await API.shared.renamePlaylist(playlistId, name: name).rev }, undo: { [self] in
                if let i = playlists.firstIndex(where: { $0.id == playlistId }) { playlists[i].name = old }
            })
        }
    }
    @MainActor
    func deletePlaylist(_ id: String) {
        guard let i = playlists.firstIndex(where: { $0.id == id }) else { return }
        let p = playlists.remove(at: i)
        if serverMode { write({ try await API.shared.deletePlaylist(id).rev }, undo: { [self] in playlists.insert(p, at: min(i, playlists.count)) }) }
    }
    /// Reordena una playlist del servidor con sus pistas cargadas: se envía la permutación completa con el `rev` conocido;
    /// si otro dispositivo la cambió entretanto (409) se recarga su detalle en vez de forzar el orden.
    @MainActor
    func move(in playlistId: String, from: IndexSet, to: Int) {
        guard let i = playlists.firstIndex(where: { $0.id == playlistId }) else { return }
        let before = playlists[i].tracks
        playlists[i].tracks.move(fromOffsets: from, toOffset: to)
        guard serverMode, playlists[i].loaded != nil, playlists[i].tracks != before else { return }
        let ids = playlists[i].tracks.map(\.id), known = rev
        write({ [self] in
            do { return try await API.shared.reorder(playlistId, trackIds: ids, expectedRev: known).rev }
            catch APIError.http(409, let body) {
                // El error trae la playlist actual: se muestra esa
                if let d = body.data(using: .utf8), let r = try? JSONDecoder().decode(LibraryDetail.self, from: d) { setDetail(r.playlist) }
                throw APIError.http(409, body)
            }
        }, undo: { [self] in
            if let i = playlists.firstIndex(where: { $0.id == playlistId }), playlists[i].tracks.map(\.id) == ids { playlists[i].tracks = before }
        })
    }

    // MARK: Artistas seguidos

    func isFollowing(_ id: String) -> Bool { following.contains { $0.id == id } }
    @MainActor
    func toggleFollow(_ a: ArtistInfo) {
        guard serverMode, !a.id.isEmpty else { return }
        if let i = following.firstIndex(where: { $0.id == a.id }) {
            let e = following.remove(at: i)
            write({ try await API.shared.unfollow(a.id).rev }, undo: { [self] in if !isFollowing(e.id) { following.insert(e, at: min(i, following.count)) } })
            Toast.shared.show("Dejaste de seguir a \(a.name)", symbol: "person.badge.minus")
        } else {
            let e = FollowedEntry(id: a.id, name: a.name.isEmpty ? "Artista" : a.name, imageUrl: a.imageUrl)
            following.insert(e, at: 0)
            write({ try await API.shared.follow(e).rev }, undo: { [self] in following.removeAll { $0.id == e.id } })
            Toast.shared.show("Sigues a \(e.name)", symbol: "checkmark")
        }
        API.shared.invalidate("/catalog/featured")      // cambian las novedades de Inicio
    }

    /// Historial de búsquedas, como Spotify: más reciente primero, sin repetir, máx. 20.
    func addRecent(_ q: String) {
        let t = q.trimmingCharacters(in: .whitespaces)
        guard t.count >= 2 else { return }
        recents = ([t] + recents.filter { $0.caseInsensitiveCompare(t) != .orderedSame }).prefix(20).map { $0 }
    }
    func removeRecent(_ q: String) { recents.removeAll { $0 == q } }
    func clearRecents() { recents = [] }
}

/// Persistencia de la biblioteca en `Application Support/library/<clave>.json`. Hasta la 2.4 iba en UserDefaults: cada cambio
/// codificaba la lista entera en el hilo principal y la plist (con miles de favoritos, MB) se cargaba al arrancar. Ahora los
/// cambios se agrupan (0,5 s), se codifican y escriben en segundo plano, y se vuelcan de inmediato al pasar a segundo plano.
@MainActor
final class LibraryDisk {
    static let shared = LibraryDisk()
    private let io = DispatchQueue(label: "library.disk", qos: .utility)
    private var pending: [String: () -> Void] = [:]
    private var scheduled = false
    private let dir: URL = {
        let d = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("library", isDirectory: true)
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        return d
    }()

    private init() {
        for n in [UIApplication.didEnterBackgroundNotification, UIApplication.willTerminateNotification] {
            NotificationCenter.default.addObserver(forName: n, object: nil, queue: .main) { _ in MainActor.assumeIsolated { LibraryDisk.shared.flush(wait: true) } }
        }
    }

    private func url(_ key: String) -> URL { dir.appendingPathComponent(key + ".json") }

    func load<T: Decodable>(_ key: String) -> T? {
        if let data = try? Data(contentsOf: url(key)) { return try? JSONDecoder().decode(T.self, from: data) }
        // Migración desde UserDefaults (una vez por clave)
        guard let data = UserDefaults.standard.data(forKey: key) else { return nil }
        try? data.write(to: url(key), options: .atomic)
        UserDefaults.standard.removeObject(forKey: key)
        return try? JSONDecoder().decode(T.self, from: data)
    }

    func save<T: Encodable>(_ value: T, _ key: String) {
        let file = url(key)
        pending[key] = { if let data = try? JSONEncoder().encode(value) { try? data.write(to: file, options: .atomic) } }
        guard !scheduled else { return }
        scheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { MainActor.assumeIsolated { LibraryDisk.shared.flush(wait: false) } }
    }

    /// Escribe lo pendiente. `wait`: espera a que esté en disco (al pasar a segundo plano la app puede suspenderse).
    func flush(wait: Bool) {
        scheduled = false
        let jobs = Array(pending.values); pending.removeAll()
        guard !jobs.isEmpty else { return }
        if wait { io.sync { jobs.forEach { $0() } } } else { io.async { jobs.forEach { $0() } } }
    }
}
