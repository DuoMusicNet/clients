import SwiftUI

/// Degradado con el color de la carátula en la parte alta de la página, como las fichas de Apple Music.
struct TintBackground: ViewModifier {
    let url: String?
    @State private var color: Color?
    func body(content: Content) -> some View {
        content
            .background(alignment: .top) {
                LinearGradient(colors: [(color ?? .clear).opacity(0.55), (color ?? .clear).opacity(0.14), .clear], startPoint: .top, endPoint: .bottom)
                    .frame(height: 520).ignoresSafeArea().opacity(color == nil ? 0 : 1)
            }
            .animation(.easeOut(duration: 0.6), value: color == nil)
            .task(id: url) {
                guard let c = await Palette.colors(for: url), c.count >= 2 else { color = nil; return }
                color = Color(c[0].mixed(c[1], 0.5))
            }
    }
}
extension View { func tinted(by url: String?) -> some View { modifier(TintBackground(url: url)) } }

/// Cabecera de álbum / playlist: carátula grande centrada, título, artista y datos.
struct DetailHeader<Art: View>: View {
    let title: String
    var artist: String = ""
    var artistRoute: Route? = nil
    let meta: String
    @ViewBuilder let art: Art

    var body: some View {
        VStack(spacing: 4) {
            art.frame(width: 262, height: 262)
                .shadow(color: .black.opacity(0.28), radius: 18, y: 10).padding(.top, 6).padding(.bottom, 14)
            titleText(title).font(.title2.bold()).multilineTextAlignment(.center).lineLimit(3).padding(.horizontal, 28)
            if !artist.isEmpty {
                if let artistRoute {
                    Button { Router.shared.push(artistRoute) } label: { Text(artist).font(.title3).foregroundStyle(Color.accentColor).lineLimit(1) }.buttonStyle(.plain)
                } else {
                    // Sin id de artista: el nombre lleva a la búsqueda
                    Button { Router.shared.searchFor(artist) } label: { Text(artist).font(.title3).foregroundStyle(Color.accentColor).lineLimit(1) }.buttonStyle(.plain)
                }
            }
            if !meta.isEmpty { Text(meta).font(.caption.weight(.semibold)).foregroundStyle(.secondary).textCase(.uppercase).padding(.top, 2) }
        }
        .frame(maxWidth: .infinity)
    }
}

private extension View {
    func headerRow() -> some View {
        self.listRowInsets(EdgeInsets()).listRowSeparator(.hidden).listRowBackground(Color.clear)
    }
}

private func footerText(_ count: Int, _ total: Double) -> String {
    let c = count == 1 ? "1 canción" : "\(count) canciones"
    return total > 60 ? "\(c) · \(formatTotal(total))" : c
}

// MARK: - Álbum

struct AlbumView: View {
    let id: String

    /// Cabecera con lo que ya sabemos del álbum (viene de una tarjeta o una búsqueda) mientras llegan las canciones.
    private var placeholder: AnyView? {
        guard let a = API.shared.albumPreview(id) else { return nil }
        return AnyView(
            VStack(spacing: 18) {
                DetailHeader(title: a.title, artist: a.artist, meta: a.year > 0 ? "Álbum · \(a.year)" : "Álbum") {
                    ArtworkView(url: a.coverUrlHi.isEmpty ? a.coverUrl : a.coverUrlHi, seed: a.id, px: 800, radius: 10)
                }
                ProgressView().padding(.top, 30)
                Spacer()
            }
            .padding(.top, 8).tinted(by: a.coverUrl)
        )
    }

    var body: some View {
        Remote(key: id, stale: { API.shared.albumStale(id) }, placeholder: placeholder, fetch: { try await API.shared.album(id, force: $0) }) { a in
            AlbumContent(a: a, listTitle: API.shared.albumPreview(id)?.title)
        }
        .navigationBarTitleDisplayMode(.inline)
    }
}

private struct AlbumContent: View {
    let a: AlbumResp
    let listTitle: String?
    @State private var more: [Album] = []
    private let lib = LibraryStore.shared

    var body: some View {

        let _ = BodyCount.hit("AlbumContent")
        let tracks = a.enriched
        let summary = Album(id: a.id, title: a.title, artist: a.artist, artistId: a.resolvedArtistId, coverUrl: a.coverUrl, coverUrlHi: a.coverUrlHi, year: a.year)
        // El detalle del álbum llega sin «[Explicit]»: se toma de la tarjeta/lista de la que se venía
        let title = splitExplicit(listTitle ?? "").explicit ? a.title + " [Explicit]" : a.title
        let motion = a.motion.map { $0.square.isEmpty ? $0.tall : $0.square }
        List {
            VStack(spacing: 18) {
                DetailHeader(title: title, artist: a.artist, artistRoute: a.resolvedArtistId.isEmpty ? nil : .artist(a.resolvedArtistId),
                             meta: a.year > 0 ? "Álbum · \(a.year)" : "Álbum") {
                    ArtworkView(url: a.coverUrlHi.isEmpty ? a.coverUrl : a.coverUrlHi, seed: a.id, px: 900, radius: 10)
                        .overlay { if let m = motion, !m.isEmpty, !Router.shared.showPlayer { MotionVideoView(url: m).clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous)) } }
                }
                PlayActions(tracks: tracks, from: a.title, route: .album(a.id))
            }
            .padding(.top, 8).padding(.bottom, 10).headerRow()
            ForEach(tracks.indexed) { it in
                TrackRow(track: it.track, number: it.index + 1, showCover: false, showArtist: it.track.artist != a.artist) { PlayerModel.shared.play(tracks, at: it.index, from: a.title, route: .album(a.id)) }
                    .songRow(it.track, separatorInset: 52)
            }
            Text(footerText(tracks.count, tracks.reduce(0) { $0 + $1.duration }))
                .font(.footnote).foregroundStyle(.secondary).padding(.horizontal, 20).padding(.vertical, 10).frame(maxWidth: .infinity, alignment: .leading).headerRow()
                .onAppear { loadMore() }      // la fila del pie solo se crea al llegar al final de la lista
            if !more.isEmpty {
                ShelfView(title: "Más de \(a.artist)", route: .artist(a.resolvedArtistId)) { ForEach(more) { AlbumCard(album: $0, size: 150) } }
                    .padding(.vertical, 12).headerRow()
            }
        }
        .listStyle(.plain).scrollContentBackground(.hidden)
        .tinted(by: a.coverUrl)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button { lib.toggleAlbum(summary); Toast.shared.show(lib.hasAlbum(a.id) ? "Añadido a la biblioteca" : "Quitado de la biblioteca", symbol: "checkmark") } label: {
                    Image(systemName: lib.hasAlbum(a.id) ? "checkmark" : "plus")
                }
                .accessibilityLabel(lib.hasAlbum(a.id) ? "Quitar de la biblioteca" : "Añadir a la biblioteca")
                Menu { AlbumMenu(album: summary) } label: { Image(systemName: "ellipsis") }
            }
        }
        .task(id: a.id) {
            warmFirst(tracks, 2)
            // «Más de…»: si la ficha del artista ya está cargada, al momento; si no, se pide al llegar al pie
            if !a.resolvedArtistId.isEmpty, let r = API.shared.artistCached(a.resolvedArtistId) { setMore(r) }
        }
    }

    /// Pedir la ficha completa del artista hace que el servidor prepare también sus 200 canciones (3,9 s de trabajo en frío):
    /// solo cuando alguien llega al final del álbum.
    private func loadMore() {
        guard more.isEmpty, !a.resolvedArtistId.isEmpty else { return }
        Task { if let r = try? await API.shared.artist(a.resolvedArtistId) { setMore(r) } }
    }
    private func setMore(_ r: ArtistResp) { more = r.albums.filter { $0.id != a.id }.prefix(10).map { $0 } }
}

// MARK: - Artista

struct ArtistView: View {
    let id: String

    var body: some View {
        Remote(key: id, stale: { API.shared.artistStale(id) }, placeholder: placeholder, refreshable: false, fetch: { try await API.shared.artistBest(id, force: $0) }) { d in
            ArtistContent(d: d, id: d.artist.id.isEmpty ? id : d.artist.id)      // puede ser la ficha «gemela» más completa
        }
        .navigationBarTitleDisplayMode(.inline)
    }

    private var placeholder: AnyView? {
        guard let a = API.shared.artistPreview(id) else { return nil }
        return AnyView(VStack(spacing: 0) {
            Color.clear.overlay { RemoteImage(url: a.bannerUrl.isEmpty ? a.imageUrl : a.bannerUrl, px: 1400) }.clipped()
                .mask(LinearGradient(stops: [.init(color: .black, location: 0), .init(color: .black, location: 0.54), .init(color: .clear, location: 1)], startPoint: .top, endPoint: .bottom))
                .frame(height: 420)
            Text(a.name).font(.system(size: 40, weight: .bold)).foregroundStyle(.white).multilineTextAlignment(.center).padding(.horizontal, 24).padding(.top, -128)
            ProgressView().padding(.top, 40)
            Spacer()
        }.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top).background(Color(white: 0.09)).ignoresSafeArea(edges: .top).environment(\.colorScheme, .dark))
    }
}

/// Ficha de artista con el diseño de Vitrine: la foto a todo el ancho se funde (46 % inferior) en el color de la propia
/// foto, que tiñe toda la página; el nombre va centrado al pie de la foto y debajo una fila de cristal: aleatorio ·
/// Reproducir · Seguir. Luego lo más escuchado, álbumes y sencillos sobre ese mismo color.
private struct ArtistContent: View {
    let d: ArtistResp
    let id: String
    @State private var scrolled = false
    @State private var playTaps = 0
    @State private var field: Color?
    @State private var width: CGFloat = 390
    /// Playlists del artista (su «This Is»): las del detalle o, si aún se preparaban, las que llegan al volver a consultar.
    @State private var lists: [PlaylistInfo]?
    @Environment(\.scenePhase) private var phase

    // Vitrine: el fundido cubre el 46 % inferior de la foto y un velo de 140 pt arriba deja leer la barra de estado
    private let dissolve: CGFloat = 0.46, topScrim: CGFloat = 140

    private var heroH: CGFloat { min(max(width * 1.08, 360), 520) }
    private var photo: String { d.artist.bannerUrl.isEmpty ? d.artist.imageUrl : d.artist.bannerUrl }
    private var page: Color { field ?? Color(white: 0.09) }

    var body: some View {

        let _ = BodyCount.hit("ArtistContent")
        let a = d.artist
        ScrollViewReader { proxy in
        ScrollView {
            // VStack (no LazyVStack): los estantes horizontales con LazyHStack dentro de un LazyVStack provocaban un bucle
            // de layout de SwiftUI al desplazar la ficha (hilo principal bloqueado / watchdog).
            VStack(alignment: .leading, spacing: 28) {
                VStack(spacing: 0) {
                    hero
                    header(a).padding(.top, -128)
                }
                if !d.tracks.isEmpty {
                    VStack(alignment: .leading, spacing: 0) {
                        SectionHeader(title: "Lo más escuchado", route: .artistSongs(id: id, name: a.name, top: d.tracks)).padding(.bottom, 6)
                        let top = Array(d.tracks.prefix(5))
                        ForEach(top.indexed) { it in
                            TrackRow(track: it.track, number: it.index + 1) { PlayerModel.shared.play(d.tracks, at: it.index, from: a.name, route: .artist(id)) }
                                .padding(.leading, 20).padding(.trailing, 8)
                            if it.index < top.count - 1 { Divider().padding(.leading, 118) }
                        }
                    }
                }
                if !d.albums.isEmpty {
                    ShelfView(title: "Álbumes", route: d.albums.count > 4 ? .seeAll(ShelfPayload(title: "Álbumes de \(a.name)", items: d.albums.map { .album($0) })) : nil) {
                        ForEach(d.albums) { AlbumCard(album: $0, showRelease: true) }
                    }
                    .id("albums")
                }
                if !d.singles.isEmpty {
                    ShelfView(title: "Sencillos", route: d.singles.count > 4 ? .seeAll(ShelfPayload(title: "Sencillos de \(a.name)", items: d.singles.map { .album($0) })) : nil) {
                        ForEach(d.singles) { AlbumCard(album: $0, size: 140, showRelease: true) }
                    }
                }
                let playlists = lists ?? d.playlists
                if !playlists.isEmpty {
                    ShelfView(title: "Playlists del artista") { ForEach(playlists) { PlaylistCard(playlist: $0, size: 140) } }
                        .transition(.opacity)
                }
                if API.shared.profile.issuer != nil {
                    NavigationLink { CommunityView(artist: a.name) } label: {
                        Label("Perfil de comunidad", systemImage: "person.2")
                    }
                    .buttonStyle(.bordered)
                    .padding(.horizontal, 20)
                    .frame(maxWidth: .infinity, alignment: .center)
                }
            }
            .padding(.bottom, 32)
        }
        #if DEBUG
        .task { if DebugHarness.flag("-DebugArtistScrolled") { try? await Task.sleep(for: .seconds(1.5)); proxy.scrollTo("albums", anchor: .top) } }
        #endif
        }
        .ignoresSafeArea(edges: .top)
        .background(page.ignoresSafeArea())
        .environment(\.colorScheme, .dark)          // todo va sobre el color (oscuro) de la foto
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { w in
            if abs(w - width) > 0.5 { width = w }      // sin umbral, cualquier fracción de punto re-layoutea la página
        }
        .toolbarColorScheme(.dark, for: .navigationBar)
        .toolbarBackground(page, for: .navigationBar)
        .onScrollGeometryChange(for: CGFloat.self) { $0.contentOffset.y } action: { _, y in
            let next = scrolled ? y > heroH - 170 : y > heroH - 110
            if next != scrolled { scrolled = next }
        }
        .toolbar {
            ToolbarItem(placement: .principal) { Text(a.name).font(.headline).foregroundStyle(.white).opacity(scrolled ? 1 : 0) }
        }
        .animation(.easeInOut(duration: 0.5), value: field)
        .task(id: id) { warmFirst(Array(d.tracks.prefix(2)), 2) }
        // Con el estado en el id: la ficha se pinta primero con la copia guardada (sin estado, o de antes) y luego llega la nueva
        .task(id: "\(id)|\(d.playlistsStatus)|\(phase == .active)") { await pollPlaylists() }
        .task(id: photo) { field = await Self.fieldColor(photo) }
    }

    /// Si la primera copia de su playlist aún se prepara (`preparing`, sin tarjetas) o hubo un fallo temporal (`unavailable`), se
    /// vuelve a consultar la ruta específica (sin caché) cada `retryAfter` s (5–30; 30 tras `unavailable`) mientras la ficha esté
    /// visible y la app en primer plano, 30 min como mucho. Con `ready` se muestra la sección; con `empty` se deja. Con `ready` o
    /// `empty` en el detalle no se consulta. Un fallo no afecta al resto de la ficha.
    private func pollPlaylists() async {
        guard phase == .active, lists == nil, ["preparing", "unavailable"].contains(d.playlistsStatus), d.playlists.isEmpty else { return }
        let end = Date().addingTimeInterval(30 * 60)
        var wait = d.playlistsStatus == "unavailable" ? 30.0 : 5.0
        while Date() < end {
            try? await Task.sleep(for: .seconds(wait))
            if Task.isCancelled { return }
            guard let r = try? await API.shared.artistPlaylists(id) else { wait = min(wait * 2, 30); continue }
            if Task.isCancelled { return }
            #if DEBUG
            print("[artista] playlists de \(id): \(r.status), \(r.playlists.count) tarjetas")
            #endif
            switch r.status {
            case "ready":
                if !r.playlists.isEmpty { withAnimation(.easeOut(duration: 0.3)) { lists = r.playlists } }
                API.shared.invalidate("/catalog/artists/" + API.shared.seg(id))      // la próxima apertura trae la ficha con ellas
                return
            case "preparing": wait = min(max(r.retryAfter ?? 5, 5), 30)
            case "unavailable": wait = 30
            default: return
            }
        }
    }

    /// Color de la página: el de la foto, oscurecido para que el texto blanco se lea siempre (como el «field» de Vitrine).
    static func fieldColor(_ url: String) async -> Color? {
        guard let c = await Palette.colors(for: url), c.count == 4 else { return nil }
        let mix = c[2].mixed(c[3], 0.5).mixed(c[0].mixed(c[1], 0.5), 0.35)
        var h: CGFloat = 0, s: CGFloat = 0, b: CGFloat = 0
        mix.getHue(&h, saturation: &s, brightness: &b, alpha: nil)
        return Color(UIColor(hue: h, saturation: min(s * 0.85, 0.75), brightness: min(max(b * 0.45, 0.10), 0.30), alpha: 1))
    }

    /// Foto a todo el ancho que se estira al tirar hacia abajo y se funde en el color de la página.
    private var hero: some View {
        GeometryReader { g in
            let pull = max(g.frame(in: .scrollView).minY, 0)
            ZStack(alignment: .top) {
                Color.clear.overlay { RemoteImage(url: photo, px: 1400) }
                    .frame(width: g.size.width, height: heroH + pull).clipped()
                    .mask(LinearGradient(stops: [.init(color: .black, location: 0), .init(color: .black, location: 1 - dissolve),
                                                 .init(color: .black.opacity(0.35), location: 1 - dissolve * 0.45), .init(color: .clear, location: 1)],
                                         startPoint: .top, endPoint: .bottom))
                LinearGradient(colors: [.black.opacity(0.28), .clear], startPoint: .top, endPoint: .bottom).frame(height: topScrim)
            }
            .frame(width: g.size.width, height: heroH + pull).offset(y: -pull)
        }
        .frame(height: heroH)
        .accessibilityHidden(true)
    }

    /// Nombre centrado y la fila de cristal: aleatorio · Reproducir · Seguir.
    private func header(_ a: ArtistInfo) -> some View {
        VStack(spacing: 8) {
            Text(a.name).font(.system(size: 40, weight: .bold)).tracking(-0.8).foregroundStyle(.white)
                .multilineTextAlignment(.center).lineLimit(2).minimumScaleFactor(0.6)
                .shadow(color: .black.opacity(0.35), radius: 10, y: 2)
                .padding(.horizontal, 24)
                .accessibilityAddTraits(.isHeader)
            if !summary.isEmpty { Text(summary).font(.subheadline).foregroundStyle(.white.opacity(0.7)) }
            HStack(spacing: 14) {
                circleButton("shuffle", label: "Aleatorio") { PlayerModel.shared.playShuffled(d.tracks, from: a.name, route: .artist(id)) }
                Button { playTaps += 1; PlayerModel.shared.play(d.tracks, at: 0, from: a.name, route: .artist(id)) } label: {
                    Label("Reproducir", systemImage: "play.fill").font(.headline)
                        .labelStyle(PlayLabel())
                        .frame(width: 168, height: 50)
                }
                .buttonStyle(.plain)
                // Fondo translúcido propio en vez de glassEffect interactivo: dentro de este ScrollView disparaba
                // un bucle de layout de SwiftUI con el hilo principal bloqueado.
                .background(Color.white.opacity(0.18), in: Capsule())
                .disabled(d.tracks.isEmpty)
                .sensoryFeedback(.impact(weight: .light), trigger: playTaps)      // al pulsar, no en cada cambio de canción
                let following = LibraryStore.shared.isFollowing(id)
                circleButton(following ? "checkmark" : "plus", label: following ? "Dejar de seguir" : "Seguir", on: following) {
                    LibraryStore.shared.toggleFollow(ArtistInfo(id: id, name: a.name, imageUrl: a.imageUrl))
                }
                .sensoryFeedback(.success, trigger: following)
            }
            .padding(.top, 10)
        }
        .frame(maxWidth: .infinity)
    }

    private var summary: String {
        var parts: [String] = []
        if !d.albums.isEmpty { parts.append(d.albums.count == 1 ? "1 álbum" : "\(d.albums.count) álbumes") }
        if !d.singles.isEmpty { parts.append(d.singles.count == 1 ? "1 sencillo" : "\(d.singles.count) sencillos") }
        return parts.joined(separator: " · ")
    }

    private func circleButton(_ icon: String, label: String, on: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon).font(.system(size: 19, weight: .semibold)).foregroundStyle(on ? Color.brand : .white)
                .frame(width: 50, height: 50).contentTransition(.symbolEffect(.replace))
        }
        .buttonStyle(.plain)
        .background(Color.white.opacity(0.18), in: Circle())
        .accessibilityLabel(label)
    }
}

/// «▶ Reproducir»: el icono en morado y el texto en blanco (la cápsula de Vitrine).
private struct PlayLabel: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 8) { configuration.icon.foregroundStyle(Color.brand); configuration.title.foregroundStyle(.white) }
    }
}

// MARK: - Playlists

struct PlaylistView: View {
    let id: String
    private let lib = LibraryStore.shared
    /// Cambia cuando la cola crece (la selección de Lua se amplía en segundo plano).
    @State private var refreshTick = 0
    @State private var askKeep = false
    /// Canciones que muestra la página, para saber si la colección del servidor ya tiene más.
    @State private var shownCount = 0
    /// ¿Es una selección de DJ Lua? Se amplía sola, así que la página se refresca sin tirar hacia abajo.
    private var isLua: Bool { id.hasPrefix("ai:") }

    private var placeholder: AnyView? {
        guard let p = API.shared.playlistPreview(id) else { return nil }
        return AnyView(VStack(spacing: 18) {
            DetailHeader(title: p.title, meta: "Playlist") { ArtworkView(url: p.coverUrl, seed: p.id, px: 800, radius: 10) }
            ProgressView().padding(.top, 30)
            Spacer()
        }.padding(.top, 8).tinted(by: p.coverUrl))
    }

    var body: some View {

        let _ = BodyCount.hit("PlaylistView")
        let tick = refreshTick
        Remote(key: "playlist-\(id)-\(tick)", stale: { API.shared.playlistStale(id) }, placeholder: placeholder,
               fetch: { force in try await API.shared.playlist(id, force: force || tick > 0) }) { p in
            let cover = p.coverUrl.isEmpty ? (p.tracks.first?.coverUrl ?? "") : p.coverUrl
            TrackListPage(title: p.title, meta: "Playlist", tracks: p.tracks, tintURL: cover, removeFrom: nil,
                          route: .playlist(id)) {
                ArtworkView(url: cover, seed: p.id, px: 900, radius: 10)
            }
            .onAppear { shownCount = p.tracks.count }
            .onChange(of: p.tracks.count) { _, count in shownCount = count }
            .confirmationDialog("Descargar playlist", isPresented: $askKeep, titleVisibility: .visible) {
                Button("Descargar") {
                    let allowed = p.tracks.filter { OfflineCopies.shared.canDownload($0.id) }
                    guard !allowed.isEmpty else {
                        Toast.shared.show("Esta playlist no tiene canciones descargables en este servidor", symbol: "arrow.down.circle")
                        return
                    }
                    OfflineCopies.shared.pin(id, title: p.title, tracks: p.tracks, cover: cover)
                    Toast.shared.show("Playlist en cola para descargar", symbol: "arrow.down.circle")
                }
                Button("Cancelar", role: .cancel) {}
            } message: {
                if p.tracks.contains(where: { OfflineCopies.shared.canDownload($0.id) }) {
                    Text("Se descargarán ahora las canciones permitidas. Las nuevas se guardarán al abrir la app con una red sin límite de datos. Se conservan las canciones que salgan de la lista.")
                } else {
                    Text("La fuente de esta playlist no permite descargas en este servidor.")
                }
            }
            .toolbar {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    if OfflineCopies.shared.enabled, !p.tracks.isEmpty {
                        if OfflineCopies.shared.lists.contains(where: { $0.id == id }) {
                            Button("Dejar de sincronizar", systemImage: "checkmark.icloud.fill") { OfflineCopies.shared.unpin(id) }
                        } else {
                            Button("Descargar", systemImage: "arrow.down.circle") { askKeep = true }
                        }
                    }
                    // Guardar en «Tu música» solo la referencia: al abrirla se leen sus canciones actuales
                    let saved = lib.isSaved(playlist: id)
                    Button { lib.toggleSaved(PlaylistInfo(id: id, title: p.title, trackCount: p.tracks.count, coverUrl: cover)) } label: {
                        Image(systemName: saved ? "checkmark" : "plus").contentTransition(.symbolEffect(.replace))
                    }
                    .accessibilityLabel(saved ? "Guardada · quitar de tu música" : "Guardar playlist")
                }
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        // Mientras la selección de Lua se está ampliando, la página se actualiza sola (sin deslizar hacia abajo).
        .task(id: "lua-\(id)") {
            guard isLua else { return }
            let player = PlayerModel.shared
            var seen = player.queueRevision
            var refreshedFor = -1
            var stable = 0
            var delay = 2.0
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(delay))
                if Task.isCancelled { return }
                // La cola local, si esta selección está sonando.
                if player.queueRevision != seen { seen = player.queueRevision; refreshTick &+= 1 }
                // La colección del servidor crece aunque el reproductor aún no haya pedido la siguiente tanda
                // (solo la pide al quedar tres canciones): se sigue su recuento real.
                guard let collection = await API.shared.djSnapshot(id: id) else { delay = 4; continue }
                if collection.trackCount > shownCount, collection.trackCount != refreshedFor {
                    refreshedFor = collection.trackCount
                    refreshTick &+= 1
                    #if DEBUG
                    DebugHarness.fileLog("[lua-playlist] \(shownCount) en pantalla → \(collection.trackCount) en el servidor")
                    #endif
                }
                if collection.batch >= 7 || ["limited", "failed"].contains(collection.nextStatus ?? "") { return }
                if collection.nextStatus == "queued" {
                    stable = 0
                    delay = 1.5
                } else {
                    stable += 1
                    delay = stable >= 3 ? 15 : 4
                }
            }
        }
    }
}

/// Selección local de DJ Lua (servidor Rust): pistas resueltas en el catálogo a partir de las búsquedas del modelo.
struct LuaMixView: View {
    let mix: LuaMix
    private let lib = LibraryStore.shared
    @State private var saved = false

    var body: some View {
        let cover = mix.tracks.first?.coverUrl ?? ""
        TrackListPage(title: mix.title, meta: "DJ Lua", tracks: mix.tracks, tintURL: cover, removeFrom: nil, route: .luaMix(mix)) {
            ArtworkView(url: cover, seed: mix.id, px: 900, radius: 10)
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button {
                    lib.createPlaylist(mix.title, with: mix.tracks)
                    saved = true
                    Toast.shared.show("Selección guardada en tus playlists", symbol: "checkmark")
                } label: { Image(systemName: saved ? "checkmark" : "plus").contentTransition(.symbolEffect(.replace)) }
                .disabled(saved || mix.tracks.isEmpty)
                .accessibilityLabel(saved ? "Guardada en tus playlists" : "Guardar selección en tus playlists")
            }
        }
    }
}

/// «Favoritos» (id "liked") o una playlist local.
struct LocalPlaylistView: View {
    let id: String
    @Environment(\.dismiss) private var dismiss
    @State private var askKeep=false
    @State private var askRename = false
    @State private var confirmDelete = false
    @State private var name = ""
    @State private var ordering = false
    private let lib = LibraryStore.shared

    var body: some View {

        let _ = BodyCount.hit("LocalPlaylistView")
        let liked = id == "liked"
        let playlist = lib.playlists.first { $0.id == id }
        let tracks = liked ? lib.liked : (playlist?.tracks ?? [])
        let title = liked ? "Favoritos" : (playlist?.name ?? "Playlist")
        Group {
            if tracks.isEmpty, !liked, let playlist, playlist.loaded == nil, playlist.trackCount > 0 {
                // Playlist del servidor: el índice no trae las pistas, llegan con el detalle
                VStack(spacing: 18) {
                    DetailHeader(title: title, meta: "Playlist") { PlaylistArt(tracks: [], seed: id, radius: 10, px: 800, cover: playlist.cover) }
                    ProgressView().padding(.top, 30)
                    Spacer()
                }.padding(.top, 8)
            } else if tracks.isEmpty {
                VStack(spacing: 18) {
                    DetailHeader(title: title, meta: "Playlist") {
                        if liked { RoundedRectangle(cornerRadius: 10, style: .continuous).fill(LinearGradient(colors: [Color.accentColor, Color.accentColor.opacity(0.55)], startPoint: .topLeading, endPoint: .bottomTrailing)).overlay { Image(systemName: "star.fill").font(.system(size: 80)).foregroundStyle(.white) } }
                        else { PlaylistArt(tracks: [], seed: id, radius: 10) }
                    }
                    Text(liked ? "Marca canciones con ★ en el reproductor o en el menú «⋯» y aparecerán aquí." : "Aún no hay canciones. Usa «⋯» → Añadir a una playlist en cualquier canción.")
                        .font(.subheadline).foregroundStyle(.secondary).multilineTextAlignment(.center).padding(.horizontal, 40)
                    Spacer()
                }.padding(.top, 8)
            } else {
                TrackListPage(title: title, meta: liked ? "Favoritos" : "Playlist", tracks: tracks, tintURL: tracks.first?.coverUrl, removeFrom: id,
                              route: liked ? .librarySongs : .local(id),
                              onMove: liked || !ordering ? nil : { lib.move(in: id, from: $0, to: $1) }) {
                    if liked { RoundedRectangle(cornerRadius: 10, style: .continuous).fill(LinearGradient(colors: [Color.accentColor, Color.accentColor.opacity(0.55)], startPoint: .topLeading, endPoint: .bottomTrailing)).overlay { Image(systemName: "star.fill").font(.system(size: 80)).foregroundStyle(.white) } }
                    else { PlaylistArt(tracks: tracks, seed: id, radius: 10, px: 800) }
                }
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .environment(\.editMode, .constant(ordering ? .active : .inactive))
        .task(id: id) { if liked { await lib.sync() } else { await lib.loadPlaylist(id) } }
        .refreshable { if liked { await lib.sync(force: true) } else { await lib.sync(); await lib.loadPlaylist(id) } }
        .confirmationDialog("Descargar playlist", isPresented: $askKeep, titleVisibility: .visible) {
            Button("Descargar") {
                let allowed = tracks.filter { OfflineCopies.shared.canDownload($0.id) }
                guard !allowed.isEmpty else {
                    Toast.shared.show("Esta playlist no tiene canciones descargables en este servidor", symbol: "arrow.down.circle")
                    return
                }
                OfflineCopies.shared.pin(id, title: title, tracks: tracks, cover: playlist?.coverUrl ?? tracks.first?.coverUrl)
                Toast.shared.show("Playlist en cola para descargar", symbol: "arrow.down.circle")
            }
            Button("Cancelar", role: .cancel) {}
        } message: {
            if tracks.contains(where: { OfflineCopies.shared.canDownload($0.id) }) {
                Text("Se descargarán ahora las canciones permitidas. Las nuevas se guardarán al abrir la app con una red sin límite de datos. Se conservan las canciones que salgan de la lista.")
            } else {
                Text("La fuente de esta playlist no permite descargas en este servidor.")
            }
        }
        .toolbar {
            if !ordering, OfflineCopies.shared.enabled, (!tracks.isEmpty || liked) {
                ToolbarItem(placement: .topBarTrailing) {
                    if OfflineCopies.shared.lists.contains(where: { $0.id == id }) {
                        Button("Dejar de sincronizar", systemImage: "checkmark.icloud.fill") { OfflineCopies.shared.unpin(id) }
                    } else {
                        Button("Descargar", systemImage: "arrow.down.circle") { askKeep = true }
                    }
                }
            }
            if ordering {
                ToolbarItem(placement: .confirmationAction) { Button("OK") { withAnimation { ordering = false } }.fontWeight(.semibold) }
            } else if !liked, playlist != nil {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Button("Renombrar", systemImage: "pencil") { name = playlist?.name ?? ""; askRename = true }
                        if (playlist?.loaded != nil || !(id.hasPrefix("u"))) && tracks.count > 1 {
                            Button("Ordenar canciones", systemImage: "arrow.up.arrow.down") { withAnimation { ordering = true } }
                        }
                        Button("Eliminar playlist", systemImage: "trash", role: .destructive) { confirmDelete = true }
                    } label: { Image(systemName: "ellipsis") }
                }
            }
        }
        .alert("Renombrar playlist", isPresented: $askRename) {
            TextField("Nombre", text: $name)
            Button("Guardar") { let n = name.trimmingCharacters(in: .whitespaces); if !n.isEmpty { lib.rename(id, to: n) } }
            Button("Cancelar", role: .cancel) { }
        }
        .confirmationDialog("¿Eliminar esta playlist?", isPresented: $confirmDelete, titleVisibility: .visible) {
            Button("Eliminar playlist", role: .destructive) { lib.deletePlaylist(id); dismiss() }
        }
    }
}

/// Página de lista de canciones (playlist del servidor o local): cabecera, botones, filas con deslizamientos y pie.
private struct TrackListPage<Art: View>: View {
    let title: String
    let meta: String
    let tracks: [Track]
    let tintURL: String?
    let removeFrom: String?
    /// Página de origen: el título del reproductor lleva a ella.
    var route: Route? = nil
    /// Reordenar arrastrando (playlists propias, en modo edición).
    var onMove: ((IndexSet, Int) -> Void)? = nil
    @ViewBuilder let art: Art

    var body: some View {
        List {
            VStack(spacing: 18) {
                DetailHeader(title: title, meta: meta) { art }
                PlayActions(tracks: tracks, from: title, route: route)
            }
            .padding(.top, 8).padding(.bottom, 10).headerRow()
            ForEach(tracks.indexed) { it in
                TrackRow(track: it.track, number: nil, removeFrom: removeFrom) { PlayerModel.shared.play(tracks, at: it.index, from: title, route: route) }
                    .songRow(it.track, separatorInset: 80)
                    .deleteDisabled(true)
            }
            .onMove(perform: onMove)
            Text(footerText(tracks.count, tracks.reduce(0) { $0 + $1.duration }))
                .font(.footnote).foregroundStyle(.secondary).padding(.horizontal, 20).padding(.vertical, 10).frame(maxWidth: .infinity, alignment: .leading).headerRow()
        }
        .listStyle(.plain).scrollContentBackground(.hidden)
        .tinted(by: tintURL)
        .task(id: tracks.first?.id) { warmFirst(tracks, 2) }
    }
}
