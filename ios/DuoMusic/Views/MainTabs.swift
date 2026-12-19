import SwiftUI

/// Envoltura `Identifiable` para presentar el panel de Lua con `.sheet(item:)`.
/// El id incluye el origen para que el panel se reconstruya si se abre desde otro sitio con otra referencia.
struct LuaPresentation: Identifiable, Equatable {
    var seed: Track?
    var id: String { "lua-" + (seed?.id ?? "none") }
}

struct MainTabs: View {
    @Environment(Router.self) private var router
    private let player = PlayerModel.shared
    private let toast = Toast.shared
    private let updater = UpdateChecker.shared
    @Environment(\.openURL) private var openURL
    @Namespace private var playerNS
    @State private var newPlaylistName = ""

    var body: some View {

        let _ = BodyCount.hit("MainTabs")
        @Bindable var router = router
        @Bindable var output = ConnectOutput.shared
        @Bindable var jam = JamSession.shared
        TabView(selection: Binding(get: { router.tab }, set: { router.select($0) })) {
            Tab("Inicio", systemImage: "house.fill", value: AppTab.home) {
                NavigationStack(path: $router.homePath) { HomeView().id(Settings.shared.catalogRevision).routes() }
            }
            Tab("Novedades", systemImage: "square.grid.2x2.fill", value: AppTab.new) {
                NavigationStack(path: $router.newPath) { NewView().id(Settings.shared.catalogRevision).routes() }
            }
            Tab("Biblioteca", systemImage: "music.note.square.stack.fill", value: AppTab.library) {
                NavigationStack(path: $router.libraryPath) { LibraryView().routes() }
            }
            Tab("Buscar", systemImage: "magnifyingglass", value: AppTab.search, role: .search) {
                NavigationStack(path: $router.searchPath) { SearchView().id(Settings.shared.catalogRevision) }      // sus destinos, con el zoom de Buscar
            }
        }
        // La barra no se minimiza al deslizar: en iOS 26 ese minimizado recoloca la safe area de la vista
        // desplazable en cada fotograma y el desplazamiento pierde fluidez (medido, ver PERFORMANCE.md).
        .tabBarMinimizeBehavior(.onScrollDown)
        .modifier(MiniPlayerAccessory(visible: player.current != nil || output.current != nil || jam.room != nil, ns: playerNS))
        .sheet(isPresented: $output.visible) { ConnectSheet() }
        .sheet(isPresented: $jam.visible) { JamSheet() }
        .onChange(of: jam.room?.id){ _,id in if id != nil {router.showPlayer=false} }
        .onChange(of: output.current?.device.id) { _, target in
            if target != nil { router.showPlayer = false }
        }
        // Reproductor a pantalla completa: se expande desde el mini reproductor (zoom nativo, cierre interactivo)
        .fullScreenCover(isPresented: $router.showPlayer) {
            NowPlayingView().navigationTransition(.zoom(sourceID: "player", in: playerNS))
        }
        .sheet(isPresented: $router.showAccount) { AccountView() }
        // Panel de DJ Lua (fuera del reproductor): desde el menú de una canción.
        .sheet(item: Binding(get: { router.showPlayer ? nil : router.luaSeed.map { LuaPresentation(seed: $0.track) } },
                             set: { if $0 == nil { router.luaSeed = nil } })) { p in
            LuaPanel(seed: p.seed)
        }
        .overlay(alignment: .top) { ToastOverlay() }
        .onChange(of: player.lastError) { _, e in if let e { toast.show(e, symbol: "exclamationmark.triangle") } }
        .task {
            guard API.shared.profile.hosted else { return }
            await updater.check(silent: true)
            if updater.available != nil && Settings.shared.updateAlerts { updater.promptShown = true }
        }
        .alert("Nueva versión \(updater.available?.version ?? "")", isPresented: Binding(get: { updater.promptShown }, set: { updater.promptShown = $0 })) {
            Button("Actualizar") { openURL(UpdateChecker.pageURL) }
            Button("Más tarde", role: .cancel) { }
        } message: { Text(updater.available?.notes ?? "") }
        // Un único diálogo de «Nueva playlist» para todas las filas (antes había uno por fila)
        .alert("Nueva playlist", isPresented: Binding(get: { router.newPlaylistFor != nil }, set: { if !$0 { router.newPlaylistFor = nil } })) {
            TextField("Nombre", text: $newPlaylistName)
            Button("Crear") {
                let n = newPlaylistName.trimmingCharacters(in: .whitespaces)
                if !n.isEmpty, let t = router.newPlaylistFor {
                    LibraryStore.shared.createPlaylist(n, with: [t])
                    toast.show("Añadida a «\(n)»", symbol: "checkmark")
                }
                newPlaylistName = ""
            }
            Button("Cancelar", role: .cancel) { newPlaylistName = "" }
        }
    }
}

extension View {
    /// Destinos de navegación comunes a todas las pestañas. `zoom`: en Buscar, el álbum o artista abierto desde un resultado
    /// entra con zoom desde su foto (`Router.openZoomed`); el resto, con el empuje normal.
    func routes(zoom: Namespace.ID? = nil) -> some View {
        navigationDestination(for: Route.self) { r in
            switch r {
            case .album(let id): AlbumView(id: id).zoomed(from: r, in: zoom)
            case .artist(let id): ArtistView(id: id).zoomed(from: r, in: zoom)
            case .playlist(let id): PlaylistView(id: id)
            case .local(let id): LocalPlaylistView(id: id)
            case .libraryPlaylists: LibraryPlaylistsView()
            case .libraryArtists: LibraryArtistsView()
            case .libraryAlbums: LibraryAlbumsView()
            case .librarySongs: LocalPlaylistView(id: "liked")
            case .downloads: DownloadsView()
            case .seeAll(let p): SeeAllView(payload: p)
            case .topSongs(let title, let tracks): SongListView(title: title, tracks: tracks)
            case .artistSongs(let id, let name, let top): ArtistSongsView(id: id, name: name, top: top)
            case .luaMix(let mix): LuaMixView(mix: mix)
            }
        }
    }
}

private extension View {
    @ViewBuilder func zoomed(from r: Route, in ns: Namespace.ID?) -> some View {
        if let ns, Router.shared.zoomRoute == r { navigationTransition(.zoom(sourceID: r, in: ns)) } else { self }
    }
}

/// Mini reproductor integrado en la barra de pestañas de iOS 26 (se oculta si no hay nada sonando).
struct MiniPlayerAccessory: ViewModifier {
    let visible: Bool
    let ns: Namespace.ID
    func body(content: Content) -> some View {
        if #available(iOS 26.1, *) {
            content.tabViewBottomAccessory(isEnabled: visible) { MiniPlayer(ns: ns) }
        } else {
            content.tabViewBottomAccessory { if visible { MiniPlayer(ns: ns) } }
        }
    }
}

struct MiniPlayer: View {
    private let player = PlayerModel.shared
    let ns: Namespace.ID
    @Environment(Router.self) private var router
    @Environment(\.tabViewBottomAccessoryPlacement) private var placement

    /// La píldora pasa de compacta (junto a la barra minimizada) a ancha mientras el sistema la redimensiona. Si el contenido cambia
    /// de estructura en ese momento (aparecen el artista y «siguiente») o pide su ancho ideal (títulos sin recortar), el sistema
    /// la coloca unos fotogramas desplazada y la corta el borde de la pantalla. Por eso todo está siempre presente: lo que sobra
    /// en la compacta se pliega a 0 y se desvanece, el contenido ocupa el ancho que le dan y se recorta a la píldora.
    var body: some View {
        let _ = BodyCount.hit("MiniPlayer")
        if let room=JamSession.shared.room {
            JamAccessory(room:room)
        } else if let remote = ConnectOutput.shared.current {
            RemoteMiniPlayer(now: remote)
        } else if player.current != nil {
            // `inline` solo decide lo que se pliega. El contenido vive en `PillContent`, que no lee el placement:
            // al minimizar la barra, el sistema redimensiona la píldora y este cuerpo no se vuelve a construir.
            MiniPill(inline: placement == .inline, ns: ns)
        }
    }
}

/// Contenido de la píldora. No depende del placement: se construye una vez por canción/estado y el sistema
/// solo lo recorta al tamaño de la píldora (compacta o ancha).
private struct PillContent: View {
    let track: Track
    let ns: Namespace.ID
    /// Compacta (junto a la barra minimizada): «siguiente» se oculta y no responde.
    let inline: Bool
    private let player = PlayerModel.shared
    private let router = Router.shared

    var body: some View {
        HStack(spacing: 0) {
            ArtworkView(url: track.coverUrl, seed: track.id, px: 120, radius: 6).frame(width: 36, height: 36)
            VStack(alignment: .leading, spacing: 0) {
                titleText(track.title).font(.subheadline.weight(.semibold)).lineLimit(1)
                Text(track.artist).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            .padding(.leading, 10)
            .layoutPriority(1)                     // el texto puede encogerse, pero no empuja a los botones
            // Absorbe el espacio sobrante: los botones quedan siempre pegados al borde derecho de la píldora.
            Spacer(minLength: 0)
            if !inline && !ConnectOutput.shared.targets.isEmpty {
                Button { ConnectOutput.shared.visible = true } label: {
                    Image(systemName: "hifispeaker.2").frame(width: 40, height: 40)
                }
                .buttonStyle(.plain).accessibilityLabel("Dispositivos conectados")
            }
            Button { player.toggle() } label: {
                Image(systemName: player.isPlaying ? "pause.fill" : "play.fill").font(.title3).frame(width: 40, height: 40)
                    .contentTransition(.symbolEffect(.replace))
            }
            .buttonStyle(.plain).accessibilityLabel(player.isPlaying ? "Pausar" : "Reproducir")
            .padding(.leading, 4)
            Button { player.next() } label: { Image(systemName: "forward.fill").font(.title3).frame(width: 40, height: 40) }
                .buttonStyle(.plain).accessibilityLabel("Siguiente")
                // En la compacta se pliega a 0: así el «play» queda pegado al borde derecho de la píldora.
                .frame(width: inline ? 0 : 40).opacity(inline ? 0 : 1).clipped()
                .padding(.leading, inline ? 0 : 10)
                .allowsHitTesting(!inline).accessibilityHidden(inline)
        }
        .padding(.horizontal, 12)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .clipShape(Capsule())
        .contentShape(Rectangle())
        .matchedTransitionSource(id: "player", in: ns)
        .onTapGesture { router.showPlayer = true }
        .accessibilityElement(children: .contain)
        .accessibilityHint("Abre el reproductor")
    }
}

/// Envoltura de la píldora: aplica el recorte según el placement sin tocar el contenido.
private struct MiniPill: View {
    let inline: Bool
    let ns: Namespace.ID
    private let player = PlayerModel.shared

    var body: some View {
        if let t = player.current {
            // Sin máscara ni ancho fijo: el contenido ocupa el ancho que da el sistema. En la compacta el botón
            // «siguiente» se pliega a 0, así que el «play» queda pegado al borde derecho de la píldora.
            PillContent(track: t, ns: ns, inline: inline)
        }
    }
}
