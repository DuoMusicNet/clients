import SwiftUI

struct SearchView: View {
    @Environment(Router.self) private var router
    @State private var query = ""
    @State private var scope: Scope = .catalog
    @State private var results: SearchResp?
    @State private var failure: String?
    @State private var resolved: String?      // consulta para la que ya se tiene respuesta (o error)
    @State private var width: CGFloat = 390
    @FocusState private var searchFocused: Bool
    @Namespace private var zoomNS
    /// Playlists de «Descubrimiento» (las de web: `/catalog/discovery`): la copia guardada al instante y luego las frescas.
    @State private var discovery: [PlaylistInfo] = Self.discoveryItems(API.shared.discoveryStale())
    private let lib = LibraryStore.shared
    enum Scope: String, CaseIterable { case catalog = "Catálogo", library = "Biblioteca" }

    var body: some View {

        let _ = BodyCount.hit("SearchView")
        let q = query.trimmingCharacters(in: .whitespaces)
        Group {
            if q.isEmpty { browse }
            else if scope == .library { libraryResults(q) }
            // Mientras se escribe (o se espera la respuesta) solo hay indicador de carga: nunca «sin resultados» antes de tiempo
            else if resolved != q { ProgressView().controlSize(.large).frame(maxWidth: .infinity, maxHeight: .infinity) }
            else if let failure { ContentUnavailableView("No se pudo buscar", systemImage: "wifi.exclamationmark", description: Text(failure)) }
            else if let results, !results.isEmpty { resultsList(results, q) }
            else { ContentUnavailableView.search(text: q) }
        }
        .navigationTitle("Buscar")
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Artistas, canciones, álbumes…")
        .searchFocused($searchFocused)
        .searchScopes($scope) { ForEach(Scope.allCases, id: \.self) { Text($0.rawValue).tag($0) } }
        .onSubmit(of: .search) { lib.addRecent(query) }
        .tabsHeader()
        .task(id: q) { await search(q) }
        .task { if let d = try? await API.shared.discovery() { discovery = Self.discoveryItems(d) } }
        .onAppear { if let s = router.searchSeed { query = s; router.searchSeed = nil } }
        .onChange(of: router.searchSeed) { _, s in if let s { query = s; router.searchSeed = nil } }
        .onChange(of: router.searchFocusRequest) { searchFocused = true }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { w in
            if abs(w - width) > 0.5 { width = w }      // sin umbral, cualquier fracción de punto re-layoutea la página
        }
        .routes(zoom: zoomNS)
    }

    private func search(_ q: String) async {
        guard !q.isEmpty else { results = nil; failure = nil; resolved = nil; return }
        try? await Task.sleep(for: .milliseconds(320))      // espera a que termine de escribir
        if Task.isCancelled { return }
        do {
            let r = try await API.shared.search(q)
            if Task.isCancelled { return }
            results = r; failure = nil; resolved = q
            ImageWarmer.warm(r.albums.map(\.coverUrl) + r.artists.map(\.imageUrl) + r.tracks.map(\.coverUrl), px: 300, limit: 20)
        }
        catch APIError.unauthenticated { router.sessionExpired = true }
        catch is CancellationError { }
        catch let e as URLError where e.code == .cancelled { }     // se siguió escribiendo: la petición vieja se descarta
        catch {
            if Task.isCancelled { return }
            results = nil; failure = error.localizedDescription; resolved = q
        }
    }

    // MARK: - Sin consulta: recientes y Descubrimiento

    private static func discoveryItems(_ d: DailyPools?) -> [PlaylistInfo] {
        var seen = Set<String>()
        return (d?.shelves ?? []).flatMap(\.items).filter { seen.insert($0.id).inserted }
    }

    private var browse: some View {
        let col = max((width - 40 - 14) / 2, 120)
        return ScrollView {
            // Lazy: el contenido de Descubrimiento (recientes + rejilla) se cargaba entero al abrir Buscar.
            // Medido al desplazar: 50 fotogramas perdidos con VStack frente a 2 con LazyVStack (ver PERFORMANCE.md).
            LazyVStack(alignment: .leading, spacing: 26) {
                if !lib.recents.isEmpty {
                    VStack(alignment: .leading, spacing: 4) {
                        HStack {
                            Text("Recientes").font(.title2.bold())
                            Spacer()
                            Button("Borrar") { withAnimation { lib.clearRecents() } }.font(.subheadline)
                        }.padding(.horizontal, 20)
                        ForEach(lib.recents.prefix(6), id: \.self) { r in
                            HStack(spacing: 12) {
                                Button { query = r } label: {
                                    HStack(spacing: 12) {
                                        Image(systemName: "clock").foregroundStyle(.secondary).frame(width: 22)
                                        Text(r).foregroundStyle(.primary).lineLimit(1)
                                        Spacer()
                                    }.padding(.vertical, 10).contentShape(Rectangle())
                                }.buttonStyle(RowPress())
                                Button { withAnimation { lib.removeRecent(r) } } label: { Image(systemName: "xmark").font(.footnote).foregroundStyle(.tertiary).frame(width: 36, height: 36) }
                                    .accessibilityLabel("Quitar «\(r)»")
                            }.padding(.horizontal, 20)
                            Divider().padding(.leading, 54)
                        }
                    }
                }
                if !discovery.isEmpty {
                    VStack(alignment: .leading, spacing: 12) {
                        Text("Descubrimiento").font(.title2.bold()).padding(.horizontal, 20)
                        LazyVGrid(columns: [GridItem(.fixed(col), spacing: 14, alignment: .top), GridItem(.fixed(col), spacing: 14, alignment: .top)], spacing: 18) {
                            ForEach(discovery) { PlaylistCard(playlist: $0, size: col) }
                        }.padding(.horizontal, 20)
                    }
                }
            }
            .padding(.vertical, 8).padding(.bottom, 24)
        }
        .scrollDismissesKeyboard(.immediately)
    }

    // MARK: - Resultados del catálogo

    private func topResult(_ r: SearchResp, _ q: String) -> ShelfItem? {
        let n = q.lowercased()
        if let a = r.artists.first(where: { $0.name.lowercased() == n }) ?? r.artists.first(where: { $0.name.lowercased().contains(n) }) { return .artist(a) }
        if let a = r.albums.first(where: { $0.title.lowercased().contains(n) }) { return .album(a) }
        if let a = r.artists.first { return .artist(a) }
        return r.albums.first.map { .album($0) }
    }

    private func resultsList(_ r: SearchResp, _ q: String) -> some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 28) {
                if let top = topResult(r, q) {
                    VStack(alignment: .leading, spacing: 8) {
                        SectionHeader(title: "Mejor resultado")
                        topCard(top)
                    }
                }
                if !r.tracks.isEmpty {
                    VStack(alignment: .leading, spacing: 0) {
                        SectionHeader(title: "Canciones", route: r.tracks.count > 5 ? .topSongs("Canciones", r.tracks) : nil).padding(.bottom, 6)
                        ForEach(Array(r.tracks.prefix(5)).indexed) { it in
                            TrackRow(track: it.track) { lib.addRecent(q); PlayerModel.shared.startRadio(it.track, notify: false) }.padding(.leading, 20).padding(.trailing, 8)
                            if it.index < min(r.tracks.count, 5) - 1 { Divider().padding(.leading, 80) }
                        }
                    }
                }
                // Una tarjeta por nombre: las dos fichas de un mismo artista llevan a la más completa (`API.artistBest`)
                let artists = r.artists.reduce(into: [ArtistInfo]()) { acc, a in if !acc.contains(where: { $0.name.lowercased() == a.name.lowercased() }) { acc.append(a) } }
                if !artists.isEmpty {
                    ShelfView(title: "Artistas", route: artists.count > 4 ? .seeAll(ShelfPayload(title: "Artistas", items: artists.map { .artist($0) })) : nil) {
                        ForEach(artists) { ArtistCard(artist: $0, size: 140, zoom: zoomNS) }
                    }
                }
                if !r.albums.isEmpty {
                    ShelfView(title: "Álbumes", route: r.albums.count > 4 ? .seeAll(ShelfPayload(title: "Álbumes", items: r.albums.map { .album($0) })) : nil) {
                        ForEach(r.albums) { AlbumCard(album: $0, zoom: zoomNS) }
                    }
                }
                if !r.playlists.isEmpty {
                    ShelfView(title: "Playlists") { ForEach(r.playlists) { PlaylistCard(playlist: $0) } }
                }
            }
            .padding(.vertical, 8).padding(.bottom, 24)
        }
        .scrollDismissesKeyboard(.immediately)
        // Al abrir un resultado la consulta queda en el historial
        .onChange(of: router.searchPath) { _, p in if !p.isEmpty { lib.addRecent(q) } }
    }

    @ViewBuilder private func topCard(_ item: ShelfItem) -> some View {
        switch item {
        case .artist(let a):
            let link = a.id.isEmpty ? nil : Route.artist(a.id)
            topRow(image: a.imageUrl, seed: a.id.isEmpty ? a.name : a.id, circle: true, title: a.name, kind: "Artista", route: link)
        case .album(let a): topRow(image: a.coverUrl, seed: a.id, circle: false, title: a.title, kind: "Álbum · \(a.artist)", route: .album(a.id))
        case .playlist(let p): topRow(image: p.coverUrl, seed: p.id, circle: false, title: p.title, kind: "Playlist", route: .playlist(p.id))
        }
    }

    @ViewBuilder private func topRow(image: String, seed: String, circle: Bool, title: String, kind: String, route: Route?) -> some View {
        let row = HStack(spacing: 14) {
            ArtworkView(url: image, seed: seed, px: 300, circle: circle, radius: 8).frame(width: 76, height: 76)
            VStack(alignment: .leading, spacing: 2) {
                titleText(title).font(.title3.weight(.semibold)).lineLimit(2)
                Text(kind).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 0)
            Image(systemName: "chevron.right").font(.footnote.weight(.bold)).foregroundStyle(.tertiary)
        }
        .padding(.horizontal, 20).padding(.vertical, 6).contentShape(Rectangle())
        if let route { ZoomLink(route: route, zoom: zoomNS) { row }.buttonStyle(RowPress()) }
        else { Button { Router.shared.searchFor(title) } label: { row }.buttonStyle(RowPress()) }
    }

    // MARK: - Resultados de la biblioteca

    private func libraryResults(_ q: String) -> some View {
        let n = q.lowercased()
        let songs = lib.liked.filter { $0.title.lowercased().contains(n) || $0.artist.lowercased().contains(n) }
        let albums = lib.albums.filter { $0.title.lowercased().contains(n) || $0.artist.lowercased().contains(n) }
        let lists = lib.playlists.filter { $0.name.lowercased().contains(n) }
        let artists = lib.following.filter { $0.name.lowercased().contains(n) }
        return Group {
            if songs.isEmpty && albums.isEmpty && lists.isEmpty && artists.isEmpty {
                ContentUnavailableView.search(text: q)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 28) {
                        if !lists.isEmpty {
                            VStack(alignment: .leading, spacing: 6) {
                                SectionHeader(title: "Playlists")
                                ForEach(lists) { p in
                                    NavigationLink(value: Route.local(p.id)) { LibraryRow(title: p.name, subtitle: "\(p.trackCount) canciones", art: AnyView(PlaylistArt(tracks: p.tracks, seed: p.id, cover: p.cover).frame(width: 52, height: 52))) }.buttonStyle(RowPress())
                                }
                            }
                        }
                        if !artists.isEmpty {
                            ShelfView(title: "Artistas") { ForEach(artists) { ArtistCard(artist: ArtistInfo(id: $0.id, name: $0.name, imageUrl: $0.imageUrl), size: 120, zoom: zoomNS) } }
                        }
                        if !albums.isEmpty { ShelfView(title: "Álbumes") { ForEach(albums) { AlbumCard(album: $0, zoom: zoomNS) } } }
                        if !songs.isEmpty {
                            VStack(alignment: .leading, spacing: 0) {
                                SectionHeader(title: "Canciones").padding(.bottom, 6)
                                ForEach(songs.prefix(20).map { $0 }.indexed) { it in
                                    TrackRow(track: it.track) { PlayerModel.shared.play(songs, at: it.index) }.padding(.leading, 20).padding(.trailing, 8)
                                    Divider().padding(.leading, 80)
                                }
                            }
                        }
                    }.padding(.vertical, 8).padding(.bottom, 24)
                }
                .scrollDismissesKeyboard(.immediately)
            }
        }
    }
}
