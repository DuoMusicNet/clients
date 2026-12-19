import SwiftUI
import Observation

/// Elemento de un estante (álbum, artista o playlist) para las pantallas «Ver todo».
enum ShelfItem: Hashable {
    case album(Album), artist(ArtistInfo), playlist(PlaylistInfo)
    var id: String {
        switch self { case .album(let a): "a" + a.id; case .artist(let a): "r" + (a.id.isEmpty ? a.name : a.id); case .playlist(let p): "p" + p.id }
    }
}
struct ShelfPayload: Hashable { var title: String; var items: [ShelfItem] }

enum Route: Hashable {
    case album(String), artist(String), playlist(String), local(String)
    case libraryPlaylists, libraryArtists, libraryAlbums, librarySongs, downloads
    case seeAll(ShelfPayload)
    case topSongs(String, [Track])
    case artistSongs(id: String, name: String, top: [Track])
    /// Selección local de DJ Lua en el servidor nuevo (sugerencias del modelo resueltas en el catálogo).
    case luaMix(LuaMix)
}
enum AppTab: Hashable { case home, new, library, search }

/// Navegación compartida: una pila por pestaña, el reproductor grande y la sesión caducada.
@MainActor @Observable
final class Router {
    static let shared = Router()
    var tab: AppTab = .home
    var homePath: [Route] = []
    var newPath: [Route] = []
    var libraryPath: [Route] = []
    var searchPath: [Route] = []
    /// Sube al volver a tocar la pestaña Buscar estando en ella: el buscador toma el foco (se abre el teclado).
    var searchFocusRequest = 0
    /// Selección de pestaña desde la barra: tocar la que ya está elegida (Buscar) pide el teclado.
    func select(_ t: AppTab) {
        if t == tab, t == .search { searchPath = []; searchFocusRequest += 1 }
        tab = t
    }
    /// Reproductor a pantalla completa (fullScreenCover con la transición de zoom desde el mini reproductor).
    var showPlayer = false { didSet { settle() } }
    /// El reproductor ya terminó de abrirse: solo entonces corre el vídeo del lienzo; al cerrar se apaga enseguida.
    private(set) var playerSettled = false
    private var settleTask: Task<Void, Never>?
    private func settle() {
        settleTask?.cancel()
        guard showPlayer else { playerSettled = false; return }
        settleTask = Task { try? await Task.sleep(for: .milliseconds(600)); if !Task.isCancelled { playerSettled = true } }
    }
    var showAccount = false
    var sessionExpired = false
    var searchSeed: String?       // consulta a lanzar al saltar a Buscar
    /// Resultado de Buscar que se acaba de abrir: su página entra con zoom desde la foto o carátula tocada (y vuelve a ella).
    @ObservationIgnored var zoomRoute: Route?
    /// Abre un resultado de Buscar con la transición de zoom.
    func openZoomed(_ r: Route) { zoomRoute = r; push(r) }
    /// Pista para la que se pide el nombre de una playlist nueva (un único diálogo en la raíz, no uno por fila).
    var newPlaylistFor: Track?
    /// Panel de DJ Lua: `nil` = cerrado; `.some(nil)` = abierto sin canción de referencia; `.some(t)` = abierto desde el menú de `t`.
    var luaSeed: LuaSeed?

    /// Abre el panel de Lua desde la cabecera de una pestaña, sin canción de referencia (como el botón de la web).
    /// La referencia solo se usa al abrirlo desde el menú de una canción («Pídeselo a DJ Lua»).
    func openLua() {
        luaSeed = LuaSeed(track: nil)
    }

    /// Envoltura para distinguir «cerrado» de «abierto sin semilla».
    struct LuaSeed: Equatable { var track: Track? }

    func push(_ r: Route) {
        switch tab {
        case .home: homePath.append(r)
        case .new: newPath.append(r)
        case .library: libraryPath.append(r)
        case .search: searchPath.append(r)
        }
    }
    /// Cierra el reproductor grande y navega (desde el menú del reproductor).
    func openFromPlayer(_ r: Route) {
        showPlayer = false
        // Si ya se está en esa página (se abrió el reproductor desde ella), solo se cierra.
        let path: [Route] = switch tab {
        case .home: homePath
        case .new: newPath
        case .library: libraryPath
        case .search: searchPath
        }
        if path.last == r { return }
        push(r)
    }
    /// Álbum o artista de una pista; si le faltan los ids se buscan antes (ver `API.resolveIds`).
    func openAlbum(of t: Track, fromPlayer: Bool) { open(t, fromPlayer: fromPlayer, album: true) }
    func openArtist(of t: Track, fromPlayer: Bool) { open(t, fromPlayer: fromPlayer, album: false) }
    private func open(_ t: Track, fromPlayer: Bool, album: Bool) {
        let go: (Route) -> Void = { [self] r in fromPlayer ? openFromPlayer(r) : push(r) }
        let known = album ? t.albumId : t.artistId
        if !known.isEmpty { go(album ? .album(known) : .artist(known)); return }
        Task {
            let ids = await API.shared.resolveIds(t)
            let id = album ? ids.album : ids.artist
            if id.isEmpty { Toast.shared.show(album ? "No se encontró el álbum" : "No se encontró el artista", symbol: "questionmark.circle"); return }
            go(album ? .album(id) : .artist(id))
        }
    }
    func searchFor(_ q: String) { searchSeed = q; tab = .search }
    /// Pantallas apiladas en la pila de una pestaña.
    func depth(_ t: AppTab) -> Int {
        switch t { case .home: homePath.count; case .new: newPath.count; case .library: libraryPath.count; case .search: searchPath.count }
    }
    func resetNavigation() { homePath = []; newPath = []; libraryPath = []; searchPath = []; tab = .home }
}

/// Avisos breves en pantalla (errores de reproducción, confirmaciones).
@MainActor @Observable
final class Toast {
    static let shared = Toast()
    var message: String?
    var symbol: String?
    private var task: Task<Void, Never>?
    func show(_ m: String, symbol: String? = nil) {
        message = m; self.symbol = symbol
        task?.cancel()
        task = Task { try? await Task.sleep(for: .seconds(2.6)); if !Task.isCancelled { message = nil } }
    }
}
