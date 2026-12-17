import SwiftUI

struct HomeData {
    var featured: Featured
    var daily: DailyPools?
    var personal: [PlaylistInfo] = []
    var discovery: LibraryDiscovery? = nil
}

/// Botón de cuenta (esquina superior derecha de cada pestaña, como en Apple Music).
struct AccountButton: View {
    var body: some View {
        Button { Router.shared.showAccount = true } label: {
            let name = Settings.shared.username
            if let c = name.first {
                Text(String(c).uppercased()).font(.subheadline.weight(.bold)).foregroundStyle(Color.accentColor)
                    .frame(width: 34, height: 34).background(Color.accentColor.opacity(0.16), in: Circle()).contentShape(Circle())
            } else { Image(systemName: "person.crop.circle") }
        }
        .accessibilityLabel("Cuenta")
    }
}

/// Botón de DJ Lua: a la izquierda del perfil, en la cabecera de cada pestaña (como en Android).
struct LuaButton: View {
    var body: some View {
        let player = PlayerModel.shared
        let active = player.luaSelection != nil
        return Button { Router.shared.openLua() } label: {
            Image(systemName: "sparkles")
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(active ? Color.white : Color.accentColor)
                .frame(width: 34, height: 34)
                .background(active ? Color.accentColor : Color.accentColor.opacity(0.16), in: Circle())
                .contentShape(Circle())
        }
        .accessibilityLabel("DJ Lua")
        .accessibilityHint("Pídele música a Lua en texto libre")
    }
}

private struct TabsHeaderButtons: ViewModifier {
    func body(content: Content) -> some View {
        content.toolbar {
            ToolbarItem(placement: .topBarTrailing) { HStack(spacing: 10) {
                if JamSession.shared.online && ConnectOutput.shared.current==nil {
                    Button {JamSession.shared.visible=true} label:{Label("Jam",systemImage:"person.2.fill")}
                }
                if API.shared.profile.personalization || API.shared.profile.djLua == true { LuaButton() }
                AccountButton()
            } }
                .sharedBackgroundVisibility(.hidden)
        }
    }
}

extension View {
    /// Cabecera de pestaña: DJ Lua y la cuenta, en ese orden (Lua a la izquierda del perfil).
    func tabsHeader() -> some View { modifier(TabsHeaderButtons()) }
}

/// Inicio solo necesita `/featured` (trae el estante corto `pools`); Novedades pide además el diario completo.
private func loadHome(force: Bool, daily: Bool) async throws -> HomeData {
    async let f = API.shared.featured(force: force)
    async let personal = try? API.shared.personalDaily()
    async let discovered: LibraryDiscovery? = API.shared.profile.discovery == true ? try? await API.shared.libraryDiscovery(force: force) : nil
    let dp = daily ? try? await API.shared.dailyPools(force: force) : nil
    var d = HomeData(featured: try await f, daily: dp)
    d.personal = (await personal)?.playlists.filter { $0.status == "ready" }.map { PlaylistInfo(id: $0.id, title: $0.title, trackCount: $0.trackCount, coverUrl: $0.coverUrl) } ?? []
    d.discovery = await discovered
    #if DEBUG
    // -DebugRefreshChanges: cada actualización forzada cambia la altura de Inicio (como cuando llegan novedades reales)
    if force, DebugHarness.flag("-DebugRefreshChanges") {
        DebugHarness.refreshes += 1
        if DebugHarness.refreshes % 2 == 1 { d.featured.artists.items = []; d.featured.pools = nil }
        print("[inicio] actualización \(DebugHarness.refreshes): \(d.featured.albums.items.count) álbumes, \(d.featured.artists.items.count) artistas")
    }
    #endif
    ImageWarmer.warm(d.featured.albums.items.map(\.coverUrl) + d.featured.artists.items.map(\.imageUrl) + (d.featured.followed?.items.map(\.coverUrl) ?? []) + (d.featured.playlists?.items.map(\.coverUrl) ?? []))
    return d
}
/// Título del estante de playlists del día: el que manda el servidor.
private func dailyTitle(_ t: String) -> String { t.isEmpty ? "Listas Diarias" : t }
private func staleHome(daily: Bool) -> HomeData? {
    API.shared.featuredStale().map { HomeData(featured: $0, daily: daily ? API.shared.dailyPoolsStale() : nil, discovery: API.shared.libraryDiscoveryStale()) }
}

/// Mezclas del servidor nuevo (`/library/discovery`): diaria, semanal, radar, novedades y tendencias.
struct DiscoveryMix: Identifiable {
    let title: String; let detail: String; let tracks: [Track]
    var id: String { title }
}
private func discoveryMixes(_ d: LibraryDiscovery?) -> [DiscoveryMix] {
    guard let d else { return [] }
    var out: [DiscoveryMix] = []
    if !d.daily.isEmpty { out.append(DiscoveryMix(title: "Mix diario", detail: "Según tu historial y gustos", tracks: d.daily)) }
    if !d.weekly.isEmpty { out.append(DiscoveryMix(title: "Mix semanal", detail: "Una mezcla para toda la semana", tracks: d.weekly)) }
    if !d.radar.isEmpty { out.append(DiscoveryMix(title: "Radar de artistas", detail: "Novedades de artistas que sigues", tracks: d.radar)) }
    if !d.recent.isEmpty { out.append(DiscoveryMix(title: "Recién añadido", detail: "Lo último de tu biblioteca", tracks: d.recent)) }
    let trends = d.trends.map(\.track)
    if !trends.isEmpty { out.append(DiscoveryMix(title: "Tendencias", detail: "Lo más escuchado en este servidor", tracks: trends)) }
    return out
}

/// Tarjeta de una mezcla de descubrimiento (abre su lista de canciones).
struct DiscoveryMixCard: View {
    let title: String
    let detail: String
    let tracks: [Track]
    var size: CGFloat = 160
    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            PlaylistArt(tracks: tracks, seed: title, radius: 10, px: Int(size * 3)).frame(width: size, height: size)
                .shadow(color: .black.opacity(0.10), radius: 5, y: 2).padding(.bottom, 5)
            Text(title).font(.subheadline).lineLimit(1)
            Text("\(tracks.count) canciones · \(detail)").font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
        }.frame(width: size, alignment: .leading)
    }
}

// MARK: - Inicio

struct HomeView: View {
    @State private var width: CGFloat = 390
    private let lib = LibraryStore.shared

    var body: some View {

        let _ = BodyCount.hit("HomeView")
        Remote(key: "home", stale: { staleHome(daily: false) }, fetch: { try await loadHome(force: $0, daily: false) }) { d in content(d) }
            .navigationTitle("Inicio")
            .tabsHeader()
    }

    private func content(_ d: HomeData) -> some View {
        let f = d.featured
        let followed = f.followed?.items ?? []
        let hero: [(String, Album)] = (followed.prefix(5).map { ("Novedades de tus artistas", $0) } + f.albums.items.prefix(6).map { ("Álbum popular", $0) })
            .reduce(into: [(String, Album)]()) { acc, x in if !acc.contains(where: { $0.1.id == x.1.id }) { acc.append(x) } }
        // Más grandes que las del resto de estantes (160) para que destaquen, pero sin ocupar casi toda la pantalla (antes
        // ancho − 64, 326 pt en un iPhone de 390): ≈ 74 % del ancho útil, 259 pt ahí, asomando la siguiente
        let heroW = min((width - 40) * 0.74, 300)
        let mixes = discoveryMixes(d.discovery)
        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 32) {
                if !d.personal.isEmpty {
                    ShelfView(title: "Para ti", route: .seeAll(ShelfPayload(title: "Para ti", items: d.personal.map { .playlist($0) }))) {
                        ForEach(d.personal) { PlaylistCard(playlist: $0) }
                    }
                }
                if !mixes.isEmpty {
                    VStack(alignment: .leading, spacing: 12) {
                        SectionHeader(title: "Para ti")
                        ScrollView(.horizontal, showsIndicators: false) {
                            LazyHStack(alignment: .top, spacing: 14) {
                                ForEach(mixes) { mix in
                                    NavigationLink(value: Route.topSongs(mix.title, mix.tracks)) {
                                        DiscoveryMixCard(title: mix.title, detail: mix.detail, tracks: mix.tracks)
                                    }.buttonStyle(PressScale())
                                }
                            }.padding(.horizontal, 20)
                        }
                    }
                }
                if !hero.isEmpty {
                    ScrollView(.horizontal, showsIndicators: false) {
                        LazyHStack(alignment: .top, spacing: 16) {
                            ForEach(hero, id: \.1.id) { HeroCard(label: $0.0, album: $0.1, width: heroW) }
                        }.scrollTargetLayout()
                    }
                    .contentMargins(.horizontal, 20, for: .scrollContent).scrollTargetBehavior(.viewAligned)
                }
                if !lib.played.isEmpty {
                    ShelfView(title: "Reproducido recientemente", route: .seeAll(ShelfPayload(title: "Reproducido recientemente", items: lib.played.map { .album($0) }))) {
                        ForEach(lib.played.prefix(12)) { AlbumCard(album: $0) }
                    }
                }
                if !lib.following.isEmpty {
                    ShelfView(title: "Artistas que sigues", route: .libraryArtists) {
                        ForEach(lib.following.prefix(14)) { ArtistCard(artist: ArtistInfo(id: $0.id, name: $0.name, imageUrl: $0.imageUrl)) }
                    }
                }
                if !followed.isEmpty { albumShelf(f.followed?.title.isEmpty == false ? f.followed!.title : "Novedades de tus artistas", followed) }
                if !f.albums.items.isEmpty { albumShelf(f.albums.title.isEmpty ? "Álbumes" : f.albums.title, f.albums.items) }
                if !f.artists.items.isEmpty {
                    ShelfView(title: f.artists.title.isEmpty ? "Artistas" : f.artists.title,
                          route: .seeAll(ShelfPayload(title: f.artists.title, items: f.artists.items.map { .artist($0) }))) {
                        ForEach(f.artists.items) { ArtistCard(artist: $0) }
                    }
                }
                if let lists = f.playlists, !lists.items.isEmpty {
                    let title = lists.title.isEmpty ? "Playlists" : lists.title
                    ShelfView(title: title, route: .seeAll(ShelfPayload(title: title, items: lists.items.map { .playlist($0) }))) {
                        ForEach(lists.items.prefix(12)) { PlaylistCard(playlist: $0) }
                    }
                }
                if let pools = f.pools, !pools.items.isEmpty {
                    let title = dailyTitle(pools.title)
                    ShelfView(title: title, route: .seeAll(ShelfPayload(title: title, items: pools.items.map { .playlist($0) }))) {
                        ForEach(pools.items.prefix(12)) { PlaylistCard(playlist: $0) }
                    }
                }
            }
            .padding(.vertical, 8).padding(.bottom, 24)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { w in
            if abs(w - width) > 0.5 { width = w }      // sin umbral, cualquier fracción de punto re-layoutea la página
        }
    }

    private func albumShelf(_ title: String, _ items: [Album]) -> some View {
        ShelfView(title: title, route: .seeAll(ShelfPayload(title: title, items: items.map { .album($0) }))) {
            ForEach(items) { AlbumCard(album: $0) }
        }
    }
}

// MARK: - Novedades

struct NewView: View {
    @State private var width: CGFloat = 390

    var body: some View {

        let _ = BodyCount.hit("NewView")
        Remote(key: "new", stale: { staleHome(daily: true) }, fetch: { try await loadHome(force: $0, daily: true) }) { d in content(d) }
            .navigationTitle("Novedades")
            .tabsHeader()
    }

    private func content(_ d: HomeData) -> some View {
        let f = d.featured
        let col = max((width - 40 - 14) / 2, 120)
        let heroW = min(width - 64, 380)
        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 32) {
                if !f.albums.items.isEmpty {
                    VStack(alignment: .leading, spacing: 12) {
                        SectionHeader(title: f.albums.title.isEmpty ? "Álbumes" : f.albums.title)
                        ScrollView(.horizontal, showsIndicators: false) {
                            LazyHStack(alignment: .top, spacing: 16) {
                                ForEach(f.albums.items.prefix(6)) { HeroCard(label: "Novedad", album: $0, width: heroW) }
                            }.scrollTargetLayout()
                        }
                        .contentMargins(.horizontal, 20, for: .scrollContent).scrollTargetBehavior(.viewAligned)
                    }
                }
                // Listas Diarias: el snapshot completo; si aún no hay, el estante corto de /featured
                let shelves = (d.daily?.shelves).flatMap { $0.isEmpty ? nil : $0 } ?? (f.pools.map { [$0] } ?? []).filter { !$0.items.isEmpty }
                ForEach(Array(shelves.enumerated()), id: \.offset) { i, sh in
                    VStack(alignment: .leading, spacing: 12) {
                        VStack(alignment: .leading, spacing: 2) {
                            SectionHeader(title: dailyTitle(sh.title))
                            if i == 0, let at = d.daily?.generatedAt {
                                Text("Playlists editoriales del día · actualizado \(at.formatted(.relative(presentation: .named).locale(Locale(identifier: "es_ES"))))")
                                    .font(.subheadline).foregroundStyle(.secondary).padding(.horizontal, 20)
                            }
                        }
                        LazyVGrid(columns: [GridItem(.fixed(col), spacing: 14, alignment: .top), GridItem(.fixed(col), spacing: 14, alignment: .top)], spacing: 18) {
                            ForEach(sh.items) { PlaylistCard(playlist: $0, size: col) }
                        }.padding(.horizontal, 20)
                    }
                }
                if let lists = f.playlists, !lists.items.isEmpty {
                    VStack(alignment: .leading, spacing: 12) {
                        SectionHeader(title: lists.title.isEmpty ? "Playlists" : lists.title)
                        LazyVGrid(columns: [GridItem(.fixed(col), spacing: 14, alignment: .top), GridItem(.fixed(col), spacing: 14, alignment: .top)], spacing: 18) {
                            ForEach(lists.items) { PlaylistCard(playlist: $0, size: col) }
                        }.padding(.horizontal, 20)
                    }
                }
                if !f.artists.items.isEmpty {
                    ShelfView(title: f.artists.title.isEmpty ? "Artistas" : f.artists.title) { ForEach(f.artists.items) { ArtistCard(artist: $0, size: 140) } }
                }
                if f.albums.items.count > 6 {
                    VStack(alignment: .leading, spacing: 12) {
                        SectionHeader(title: "Más álbumes")
                        LazyVGrid(columns: [GridItem(.fixed(col), spacing: 14, alignment: .top), GridItem(.fixed(col), spacing: 14, alignment: .top)], spacing: 18) {
                            ForEach(f.albums.items.dropFirst(6)) { AlbumCard(album: $0, size: col) }
                        }.padding(.horizontal, 20)
                    }
                }
            }
            .padding(.vertical, 8).padding(.bottom, 24)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { w in
            if abs(w - width) > 0.5 { width = w }      // sin umbral, cualquier fracción de punto re-layoutea la página
        }
    }
}

// MARK: - Ver todo

struct SeeAllView: View {
    let payload: ShelfPayload
    @State private var width: CGFloat = 390

    var body: some View {
        let col = max((width - 40 - 14) / 2, 120)
        ScrollView {
            LazyVGrid(columns: [GridItem(.fixed(col), spacing: 14, alignment: .top), GridItem(.fixed(col), spacing: 14, alignment: .top)], spacing: 18) {
                ForEach(payload.items, id: \.id) { item in
                    switch item {
                    case .album(let a): AlbumCard(album: a, size: col)
                    case .artist(let a): ArtistCard(artist: a, size: col)
                    case .playlist(let p): PlaylistCard(playlist: p, size: col)
                    }
                }
            }
            .padding(.horizontal, 20).padding(.vertical, 12)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { w in
            if abs(w - width) > 0.5 { width = w }      // sin umbral, cualquier fracción de punto re-layoutea la página
        }
        .navigationTitle(payload.title).navigationBarTitleDisplayMode(.inline)
    }
}

/// Lista completa de canciones (p. ej. «Ver todo» de los resultados de búsqueda o «Lo más escuchado»).
/// Todas las canciones de un artista: se ven ya las populares y se sustituyen por la lista completa en cuanto llega.
struct ArtistSongsView: View {
    let id: String
    let name: String
    let top: [Track]
    @State private var all: [Track]?
    @State private var failed = false

    var body: some View {
        let tracks = all ?? top
        List {
            PlayActions(tracks: tracks, from: name).listRowInsets(EdgeInsets(top: 4, leading: 0, bottom: 8, trailing: 0)).listRowSeparator(.hidden).listRowBackground(Color.clear)
            ForEach(tracks.indexed) { it in
                TrackRow(track: it.track) { PlayerModel.shared.play(tracks, at: it.index, from: name) }.songRow(it.track, separatorInset: 80)
            }
            if all == nil {
                HStack(spacing: 8) {
                    if failed { Text("No se pudo cargar la lista completa").foregroundStyle(.secondary) }
                    else { ProgressView(); Text("Cargando todas las canciones…").foregroundStyle(.secondary) }
                }
                .font(.footnote).frame(maxWidth: .infinity).padding(.vertical, 12).listRowSeparator(.hidden)
            }
        }
        .listStyle(.plain)
        .navigationTitle(name).navigationBarTitleDisplayMode(.inline)
        .task(id: id) {
            do {
                let t = try await API.shared.artistTracks(id)
                withAnimation(.easeOut(duration: 0.2)) { all = t.isEmpty ? top : t }
            } catch { failed = true }
        }
    }
}

struct SongListView: View {
    let title: String
    let tracks: [Track]
    var body: some View {
        List {
            PlayActions(tracks: tracks, from: title).listRowInsets(EdgeInsets(top: 4, leading: 0, bottom: 8, trailing: 0)).listRowSeparator(.hidden).listRowBackground(Color.clear)
            ForEach(tracks.indexed) { it in
                TrackRow(track: it.track) { PlayerModel.shared.play(tracks, at: it.index, from: title) }.songRow(it.track, separatorInset: 80)
            }
        }
        .listStyle(.plain)
        .navigationTitle(title).navigationBarTitleDisplayMode(.inline)
    }
}
