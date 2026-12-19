import SwiftUI

extension Color {
    /// Morado de la app (AccentColor). Dentro del reproductor `tint` es blanco, así que se usa este para lo activo.
    static let brand = Color("AccentColor")
}

extension Color {
    static let fill1 = Color(.tertiarySystemFill)
}

/// Carátula cuadrada con degradado de reserva mientras carga (o si no hay imagen) y el filo fino de Apple Music.
struct ArtworkView: View {
    let url: String?
    let seed: String
    var px: Int = 300
    var circle = false
    var radius: CGFloat = 8

    var body: some View {

        let _ = BodyCount.hit("ArtworkView")
        let shape = circle ? AnyShape(Circle()) : AnyShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
        seedGradient(seed)
            .aspectRatio(1, contentMode: .fit)
            .overlay { RemoteImage(url: url, px: px) }
            .clipShape(shape)
            .overlay { shape.stroke(Color.primary.opacity(0.08), lineWidth: 0.5) }
    }
}

// MARK: - Carga

extension View {
    @ViewBuilder func refreshable(enabled: Bool, action: @escaping @Sendable () async -> Void) -> some View {
        if enabled { refreshable(action: action) } else { self }
    }
}

/// Carga asíncrona con refresco real (tirar para actualizar), último valor conocido al instante y reintento.
/// Si la sesión caducó avisa al router (vuelve al login).
struct Remote<T, Content: View>: View {
    let key: AnyHashable
    let stale: (() -> T?)?
    let placeholder: AnyView?
    let fetch: (_ force: Bool) async throws -> T
    /// Tirar hacia abajo para actualizar (no en la ficha del artista: ahí el gesto estira la foto).
    let refreshable: Bool
    @ViewBuilder let content: (T) -> Content
    @State private var value: T?
    @State private var failure: String?
    /// Fase de la vista desplazable del contenido (`.interacting` = el dedo está encima).
    @State private var phase: ScrollPhase = .idle
    /// Contenido traído al tirar, a la espera de que la página esté quieta.
    @State private var pending: T?
    /// Métricas del desplazamiento. Van en una clase SIN observación a propósito: el desplazamiento las actualiza en cada
    /// fotograma y, como `@State`, cada escritura invalidaba la página entera (la hacía menos fluida al deslizar).
    /// Solo se leen al parar (`settled`), que es cuando se decide si la página vuelve arriba.
    private final class ScrollMetrics { var aboveTop: CGFloat = 0; var restInset: CGFloat? }
    @State private var metrics = ScrollMetrics()
    @State private var refreshing = false
    @State private var position = ScrollPosition(edge: .top)

    init(key: AnyHashable, stale: (() -> T?)? = nil, placeholder: AnyView? = nil, refreshable: Bool = true,
         fetch: @escaping (_ force: Bool) async throws -> T, @ViewBuilder content: @escaping (T) -> Content) {
        self.key = key; self.stale = stale; self.placeholder = placeholder; self.refreshable = refreshable; self.fetch = fetch; self.content = content
        _value = State(initialValue: stale?())
    }

    var body: some View {
        Group {
            // El contenido entra con un fundido sobre el marcador (sin saltos: la foto provisional se funde con la definitiva)
            if let value {
                if refreshable {
                    content(value).transition(.opacity)
                        .scrollPosition($position)
                        .onScrollGeometryChange(for: [CGFloat].self) { [$0.contentOffset.y, $0.contentInsets.top] } action: { _, g in
                            if !refreshing, phase == .idle, g[0] >= -g[1] - 0.5 { metrics.restInset = g[1] }
                            metrics.aboveTop = g[0] + (metrics.restInset ?? g[1])
                        }
                        .onScrollPhaseChange { _, new in phase = new; if new == .idle { settled() } }
                } else {
                    content(value).transition(.opacity)
                }
            }
            else if let failure {
                ContentUnavailableView {
                    Label("No se pudo cargar", systemImage: "wifi.exclamationmark")
                } description: { Text(failure) } actions: {
                    Button("Reintentar") { Task { await run(force: true) } }.buttonStyle(.borderedProminent)
                }
            } else if let placeholder { placeholder }
            else { ProgressView().controlSize(.large).frame(maxWidth: .infinity, maxHeight: .infinity) }
        }
        .animation(.easeOut(duration: 0.3), value: value != nil)
        .task(id: key) { await run(force: false) }
        .refreshable(enabled: refreshable) { await pullToRefresh() }
    }

    /// Tirar para actualizar. La acción no termina mientras el dedo siga tirando ni antes de medio segundo: Inicio responde en
    /// ~0,1 s y, con un tirón largo, el indicador se cerraba con el dedo aún abajo; la vista desplazable se quedaba entonces con
    /// el hueco del indicador (≈160 pt) sin volver arriba (vídeo del aviso). El contenido nuevo se pone después, cuando el
    /// indicador ya se ha ido: si cambiaba la altura mientras se recolocaba ese hueco, la página también se quedaba bajada
    /// (reproducido con dos tirones seguidos y contenido distinto en cada actualización).
    private func pullToRefresh() async {
        let start = ContinuousClock.now
        refreshing = true
        defer { refreshing = false; Task { @MainActor in try? await Task.sleep(for: .milliseconds(700)); if phase == .idle { settled() } } }
        let v = await run(force: true, apply: value == nil)
        try? await Task.sleep(until: start + .milliseconds(500))
        var waited = 0
        while phase == .interacting, waited < 100, !Task.isCancelled { try? await Task.sleep(for: .milliseconds(50)); waited += 1 }      // máx. 5 s
        #if DEBUG
        DebugHarness.fileLog("[actualizar] \(key): datos \(v == nil ? "no" : "sí"), con el dedo \(waited * 50) ms más, acción \(Int((ContinuousClock.now - start) / .milliseconds(1))) ms")
        #endif
        guard let v, !Task.isCancelled else { return }
        pending = v      // se pone en `settled`, con la página quieta
    }

    /// La página se ha quedado quieta. Si se volvía a tirar antes de que acabara la actualización anterior, el contenido nuevo
    /// llegaba en mitad del gesto o el indicador se cerraba mientras otro empezaba, y la página podía quedarse bajada (aviso con
    /// vídeo). Aquí, sin indicador ni dedo: se pone el contenido pendiente y, si la página sigue por debajo de su sitio, vuelve arriba.
    private func settled() {
        guard !refreshing, phase == .idle else { return }
        if let p = pending { pending = nil; value = p; failure = nil }
        if metrics.aboveTop < -2 {
            #if DEBUG
            DebugHarness.fileLog("[actualizar] \(key): página quieta \(Int(-metrics.aboveTop)) pt por debajo de arriba → vuelve")
            #endif
            withAnimation(.smooth(duration: 0.35)) { position.scrollTo(edge: .top) }
        }
    }

    /// Pide el contenido. `apply`: lo pone al momento (carga inicial, reintento); si no, solo lo devuelve.
    @discardableResult
    private func run(force: Bool, apply: Bool = true) async -> T? {
        #if DEBUG
        let t0 = CFAbsoluteTimeGetCurrent(), hadStale = value != nil
        defer { DebugHarness.mark("contenido \(key): \(Int((CFAbsoluteTimeGetCurrent() - t0) * 1000)) ms\(hadStale ? " (ya había copia)" : "")") }
        #endif
        do {
            let v = try await fetch(force)
            guard !Task.isCancelled else { return nil }
            if apply { value = v; failure = nil }
            return v
        }
        catch APIError.unauthenticated { Router.shared.sessionExpired = true }
        catch is CancellationError { }
        catch let e as URLError where e.code == .cancelled { }
        catch { if value == nil { failure = error.localizedDescription } }     // con algo en pantalla, un fallo de red no lo oculta
        return nil
    }
}

// MARK: - Estantes y tarjetas

/// Cabecera de sección al estilo Apple Music: título en negrita con chevron si lleva a «Ver todo».
struct SectionHeader: View {
    let title: String
    var route: Route? = nil
    var body: some View {
        Group {
            if let route {
                NavigationLink(value: route) {
                    HStack(spacing: 5) {
                        Text(title).font(.title2.bold())
                        Image(systemName: "chevron.right").font(.subheadline.weight(.bold)).foregroundStyle(.tertiary)
                        Spacer(minLength: 0)
                    }
                }.buttonStyle(.plain)
            } else {
                Text(title).font(.title2.bold()).frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(.horizontal, 20)
        .accessibilityAddTraits(.isHeader)
    }
}

/// Estante horizontal con título y ajuste (snap) a la tarjeta.
struct ShelfView<Content: View>: View {
    let title: String
    var route: Route? = nil
    var spacing: CGFloat = 14
    @ViewBuilder let content: Content
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: title, route: route)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: spacing) { content }.scrollTargetLayout()
            }
            .contentMargins(.horizontal, 20, for: .scrollContent)
            .scrollTargetBehavior(.viewAligned)
        }
    }
}

struct CardView: View {
    let title: String
    let subtitle: String
    let image: String?
    let seed: String
    var circle = false
    var size: CGFloat = 160

    var body: some View {

        let _ = BodyCount.hit("CardView")
        VStack(alignment: circle ? .center : .leading, spacing: 3) {
            ArtworkView(url: image, seed: seed, px: Int(size * 3), circle: circle, radius: 10).frame(width: size, height: size)
                .shadow(color: .black.opacity(circle ? 0 : 0.10), radius: 5, y: 2)
                .padding(.bottom, 5)
            titleText(title).font(.subheadline).lineLimit(1)
            if !subtitle.isEmpty { Text(subtitle).font(.subheadline).foregroundStyle(.secondary).lineLimit(1) }
        }
        .frame(width: size, alignment: circle ? .center : .leading)
        .multilineTextAlignment(circle ? .center : .leading)
        .contentShape(Rectangle())
    }
}

struct AlbumCard: View {
    let album: Album
    var size: CGFloat = 160
    /// En la ficha del artista el subtítulo es el año y el tipo (el artista ya se sabe), como en Apple Music.
    var showRelease = false
    /// En Buscar: la página del álbum entra con zoom desde esta carátula.
    var zoom: Namespace.ID? = nil
    var body: some View {
        let _ = BodyCount.hit("AlbumCard")
        let card = CardView(title: album.title, subtitle: showRelease && !album.releaseLine.isEmpty ? album.releaseLine : album.artist, image: album.coverUrl, seed: album.id, size: size)
        ZoomLink(route: .album(album.id), zoom: zoom) { card }
        .buttonStyle(PressScale())
        .accessibilityIdentifier("card.album." + album.id)
        .contextMenu { AlbumMenu(album: album) }
    }
}

struct ArtistCard: View {
    let artist: ArtistInfo
    var size: CGFloat = 160
    var zoom: Namespace.ID? = nil
    var body: some View {
        let _ = BodyCount.hit("ArtistCard")
        if artist.id.isEmpty {
            Button { Router.shared.searchFor(artist.name) } label: {
                CardView(title: artist.name, subtitle: "Artista", image: artist.imageUrl, seed: artist.name, circle: true, size: size)
            }.buttonStyle(PressScale())
        } else {
            ZoomLink(route: .artist(artist.id), zoom: zoom) {
                CardView(title: artist.name, subtitle: "Artista", image: artist.imageUrl, seed: artist.id, circle: true, size: size)
            }.buttonStyle(PressScale())
        }
    }
}

/// Enlace a una ruta; con `zoom` (resultados de Buscar) la página entra con zoom desde este elemento y vuelve a él al salir.
struct ZoomLink<Label: View>: View {
    let route: Route
    let zoom: Namespace.ID?
    @ViewBuilder let label: () -> Label
    var body: some View {
        if let zoom {
            Button { Router.shared.openZoomed(route) } label: { label() }
                .matchedTransitionSource(id: route, in: zoom)
        } else {
            NavigationLink(value: route) { label() }
        }
    }
}

struct PlaylistCard: View {
    let playlist: PlaylistInfo
    var size: CGFloat = 160
    var body: some View {
        let _ = BodyCount.hit("PlaylistCard")
        NavigationLink(value: Route.playlist(playlist.id)) {
            CardView(title: playlist.title, subtitle: playlist.trackCount > 0 ? "\(playlist.trackCount) canciones" : "Playlist", image: playlist.coverUrl, seed: playlist.id, size: size)
        }.buttonStyle(PressScale())
    }
}

/// Tarjeta grande de portada (arriba del Inicio / Novedades): etiqueta, título, artista y carátula.
struct HeroCard: View {
    let label: String
    let album: Album
    let width: CGFloat
    var body: some View {
        let _ = BodyCount.hit("HeroCard")
        NavigationLink(value: Route.album(album.id)) {
            VStack(alignment: .leading, spacing: 0) {
                Text(label.uppercased()).font(.caption.weight(.semibold)).foregroundStyle(.secondary).lineLimit(1)
                titleText(album.title).font(.title3).lineLimit(1).padding(.top, 1)
                Text(album.artist).font(.title3).foregroundStyle(.secondary).lineLimit(1)
                ArtworkView(url: album.coverUrl, seed: album.id, px: Int(width * 3), radius: 12).frame(width: width, height: width)
                    .shadow(color: .black.opacity(0.16), radius: 10, y: 5).padding(.top, 10)
            }
            .frame(width: width, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(PressScale())
        .contextMenu { AlbumMenu(album: album) }
    }
}

/// Respuesta inmediata al tocar (apple-design: el feedback va en la pulsación, no al soltar).
struct PressScale: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? 0.97 : 1)
            .opacity(configuration.isPressed ? 0.85 : 1)
            .animation(.spring(response: 0.25, dampingFraction: 1), value: configuration.isPressed)
    }
}

struct RowPress: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.background(configuration.isPressed ? Color.primary.opacity(0.09) : .clear)
    }
}

// MARK: - Botones de reproducción

struct PlayActions: View {
    let tracks: [Track]
    /// De dónde sale la cola (cabecera del reproductor).
    var from = ""
    /// Página de origen: el título del reproductor lleva a ella.
    var route: Route? = nil
    /// Pulsaciones: la vibración va con el toque (antes seguía a la canción actual y vibraba en cada cambio automático).
    @State private var taps = 0
    var body: some View {
        let _ = BodyCount.hit("PlayActions")
        HStack(spacing: 12) {
            action("Reproducir", "play.fill") { PlayerModel.shared.play(tracks, at: 0, from: from, route: route) }
            action("Aleatorio", "shuffle") { PlayerModel.shared.playShuffled(tracks, from: from, route: route) }
            if OfflineCopies.shared.enabled, !tracks.isEmpty {
                Button {
                    let allowed = tracks.filter { OfflineCopies.shared.canDownload($0.id) }
                    guard !allowed.isEmpty else {
                        Toast.shared.show("No hay canciones descargables en este servidor", symbol: "arrow.down.circle")
                        return
                    }
                    saveOffline(allowed)
                } label: {
                    Image(systemName: "arrow.down.circle.fill").font(.title2).frame(width: 46, height: 46)
                }.accessibilityLabel("Descargar lista")
            }
        }
        .padding(.horizontal, 20)
        .disabled(tracks.isEmpty)
    }
    private func action(_ title: String, _ icon: String, _ run: @escaping () -> Void) -> some View {
        Button {
            taps += 1
            #if DEBUG
            DebugHarness.fileLog("[ui] «\(title)»: \(tracks.count) pistas desde «\(from)»")
            #endif
            run()
        } label: {
            Label(title, systemImage: icon).font(.headline).foregroundStyle(Color.accentColor)
                .frame(maxWidth: .infinity).frame(height: 50)
                .background(Color.fill1, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        }
        .buttonStyle(PressScale())
        .sensoryFeedback(.impact(weight: .light), trigger: taps)
    }
}

// MARK: - Filas de canción

/// Menú de una canción (se comparte entre el botón «⋯», el menú contextual y el reproductor).
struct TrackMenu: View {
    let track: Track
    var removeFrom: String? = nil
    var inPlayer = false
    var body: some View {
        let _ = BodyCount.hit("TrackMenu")
        let lib = LibraryStore.shared, player = PlayerModel.shared
        let fav = lib.isLiked(track.id)
        Button(fav ? "Quitar de favoritos" : "Favorito", systemImage: fav ? "star.slash" : "star") { lib.toggleLike(track) }
        if OfflineCopies.shared.canDownload(track.id) {
            Button("Descargar", systemImage: "arrow.down.circle") { saveOffline([track]) }
        }
        if !inPlayer {
            Button("Reproducir a continuación", systemImage: "text.line.first.and.arrowtriangle.forward") {
                player.addNext(track); Toast.shared.show("Se reproducirá a continuación", symbol: "text.insert")
            }
            Button("Reproducir al final", systemImage: "text.line.last.and.arrowtriangle.forward") {
                player.addToQueue(track); Toast.shared.show("Añadida al final de la cola", symbol: "text.badge.plus")
            }
        }
        if API.shared.profile.personalization {
            Button("Crear radio de esta canción", systemImage: "dot.radiowaves.left.and.right") { player.startRadio(track) }
        }
        if API.shared.profile.personalization || API.shared.profile.djLua == true {
            Button("Pídeselo a DJ Lua", systemImage: "sparkles") { Router.shared.luaSeed = Router.LuaSeed(track: track) }
        }
        Menu("Añadir a una playlist", systemImage: "text.badge.plus") {
            Button("Nueva playlist…", systemImage: "plus") { Router.shared.newPlaylistFor = track }
            ForEach(lib.playlists) { p in Button(p.name) { lib.add(track, to: p.id); Toast.shared.show("Añadida a «\(p.name)»", symbol: "checkmark") } }
        }
        Divider()
        // Sin ids se buscan al pulsar (filas de playlists)
        if !track.title.isEmpty { Button("Ir al álbum", systemImage: "square.stack") { Router.shared.openAlbum(of: track, fromPlayer: inPlayer) } }
        if !track.artist.isEmpty { Button("Ir al artista", systemImage: "music.mic") { Router.shared.openArtist(of: track, fromPlayer: inPlayer) } }
        if let removeFrom {
            Divider()
            Button("Quitar de esta lista", systemImage: "minus.circle", role: .destructive) { lib.remove(track, from: removeFrom) }
        }
    }
}

struct AlbumMenu: View {
    let album: Album
    var body: some View {
        let _ = BodyCount.hit("AlbumMenu")
        let lib = LibraryStore.shared
        Button("Reproducir", systemImage: "play.fill") { Playback.playAlbum(album.id, shuffle: false) }
        Button("Aleatorio", systemImage: "shuffle") { Playback.playAlbum(album.id, shuffle: true) }
        Divider()
        Button(lib.hasAlbum(album.id) ? "Quitar de la biblioteca" : "Añadir a la biblioteca", systemImage: lib.hasAlbum(album.id) ? "minus" : "plus") {
            lib.toggleAlbum(album); Toast.shared.show(lib.hasAlbum(album.id) ? "Añadido a la biblioteca" : "Quitado de la biblioteca", symbol: "checkmark")
        }
        if OfflineCopies.shared.enabled {
            Button("Descargar", systemImage: "arrow.down.circle") {
                Task { @MainActor in
                    guard let a = try? await API.shared.album(album.id) else {
                        Toast.shared.show("No se pudo cargar el álbum", symbol: "wifi.exclamationmark"); return
                    }
                    let allowed = a.enriched.filter { OfflineCopies.shared.canDownload($0.id) }
                    guard !allowed.isEmpty else {
                        Toast.shared.show("No hay canciones descargables en este servidor", symbol: "arrow.down.circle"); return
                    }
                    saveOffline(allowed)
                }
            }
        }
        if !album.artistId.isEmpty { Button("Ir al artista", systemImage: "music.mic") { Router.shared.push(.artist(album.artistId)) } }
    }
}

/// Acciones de reproducción que necesitan pedir datos antes (menús contextuales de tarjetas).
enum Playback {
    @MainActor static func playAlbum(_ id: String, shuffle: Bool) {
        Task {
            guard let a = try? await API.shared.album(id) else { Toast.shared.show("No se pudo cargar el álbum", symbol: "wifi.exclamationmark"); return }
            let tracks = a.enriched
            shuffle ? PlayerModel.shared.playShuffled(tracks, from: a.title) : PlayerModel.shared.play(tracks, at: 0, from: a.title)
        }
    }
}

extension AlbumResp {
    /// El detalle del álbum no siempre trae `artistId`: se toma de sus pistas.
    var resolvedArtistId: String { artistId.isEmpty ? (tracks.first { !$0.artistId.isEmpty }?.artistId ?? "") : artistId }
    /// Pistas con lo que el álbum aporta (nombre, carátula, loop animado).
    var enriched: [Track] {
        tracks.map { t in
            var t = t
            if t.album.isEmpty { t.album = title }
            if t.albumId.isEmpty { t.albumId = id }
            if t.artistId.isEmpty { t.artistId = resolvedArtistId }
            if t.coverUrl.isEmpty { t.coverUrl = coverUrl }
            if t.coverUrlHi.isEmpty { t.coverUrlHi = coverUrlHi }
            t.inherit(motion)
            return t
        }
    }
}

struct IndexedTrack: Identifiable {
    let index: Int
    let track: Track
    var id: String { "\(index)·\(track.id)" }
}
extension Array where Element == Track {
    var indexed: [IndexedTrack] { enumerated().map { IndexedTrack(index: $0.offset, track: $0.element) } }
}

/// Fila de canción: número o carátula, título, artista y «⋯». Toca = reproducir la lista desde aquí.
struct TrackRow: View {
    let track: Track
    var number: Int? = nil
    var showCover = true
    var showArtist = true
    var removeFrom: String? = nil
    let onPlay: () -> Void

    var body: some View {

        let _ = BodyCount.hit("TrackRow")
        let player = PlayerModel.shared
        let playing = player.current?.id == track.id
        HStack(spacing: 0) {
            Button(action: onPlay) {
                HStack(spacing: 12) {
                    if let number {
                        ZStack {
                            if playing { Image(systemName: "waveform").foregroundStyle(Color.accentColor).symbolEffect(.variableColor.iterative, isActive: player.isPlaying) }
                            else { Text("\(number)").font(.body).foregroundStyle(.secondary).monospacedDigit() }
                        }.frame(width: 26)
                    }
                    if showCover {
                        ArtworkView(url: track.coverUrl, seed: track.id, px: 150, radius: 6).frame(width: 48, height: 48)
                            .overlay { if playing { RoundedRectangle(cornerRadius: 6, style: .continuous).fill(.black.opacity(0.35)).overlay {
                                Image(systemName: "waveform").foregroundStyle(.white).symbolEffect(.variableColor.iterative, isActive: player.isPlaying) } } }
                    }
                    VStack(alignment: .leading, spacing: 1) {
                        titleText(track.title).font(.body).foregroundStyle(playing && number != nil ? Color.accentColor : .primary).lineLimit(1)
                        if showArtist && !track.artist.isEmpty { Text(track.artist).font(.subheadline).foregroundStyle(.secondary).lineLimit(1) }
                    }
                    Spacer(minLength: 4)
                }
                .padding(.vertical, 7).contentShape(Rectangle())
            }
            .buttonStyle(RowPress())
            Menu { TrackMenu(track: track, removeFrom: removeFrom) } label: {
                Image(systemName: "ellipsis").font(.body.weight(.semibold)).foregroundStyle(.secondary)
                    .frame(width: 44, height: 48).contentShape(Rectangle())
            }
            .accessibilityLabel("Más opciones de \(splitExplicit(track.title).clean)")
        }
        .contextMenu { TrackMenu(track: track, removeFrom: removeFrom) }
    }
}

extension View {
    /// Ajustes de fila para una `List` de canciones: sin fondo, separador fino desde el título y deslizamientos de Apple Music.
    func songRow(_ track: Track, separatorInset: CGFloat) -> some View {
        self
            .listRowInsets(EdgeInsets(top: 0, leading: 20, bottom: 0, trailing: 8))
            .listRowBackground(Color.clear)
            .alignmentGuide(.listRowSeparatorLeading) { _ in separatorInset }
            .swipeActions(edge: .leading, allowsFullSwipe: true) {
                Button { PlayerModel.shared.addNext(track); Toast.shared.show("Se reproducirá a continuación", symbol: "text.insert") } label: { Label("A continuación", systemImage: "text.insert") }.tint(.indigo)
                Button { PlayerModel.shared.addToQueue(track); Toast.shared.show("Añadida al final de la cola", symbol: "text.badge.plus") } label: { Label("Al final", systemImage: "text.badge.plus") }.tint(.orange)
            }
            .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                let fav = LibraryStore.shared.isLiked(track.id)
                Button { LibraryStore.shared.toggleLike(track) } label: { Label(fav ? "Quitar" : "Favorito", systemImage: fav ? "star.slash" : "star.fill") }.tint(.yellow)
            }
    }
}

/// Calienta el servidor para las primeras pistas de una lista que se acaba de abrir.
func warmFirst(_ tracks: [Track], _ n: Int) {
    let s = Settings.shared
    for t in tracks.prefix(n) where !t.id.isEmpty { API.shared.warm(t.id, quality: s.currentQuality(), spatial: s.currentSpatial()) }
}

// MARK: - Avisos

struct ToastOverlay: View {
    private let toast = Toast.shared
    var body: some View {
        ZStack {
            if let m = toast.message {
                HStack(spacing: 8) {
                    if let s = toast.symbol { Image(systemName: s).font(.subheadline.weight(.semibold)) }
                    Text(m).font(.subheadline.weight(.semibold)).lineLimit(2)
                }
                .padding(.horizontal, 18).padding(.vertical, 12)
                .glassEffect(.regular, in: .capsule)
                .padding(.top, 6)
                .transition(.move(edge: .top).combined(with: .opacity))
                .accessibilityAddTraits(.updatesFrequently)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .animation(.spring(response: 0.4, dampingFraction: 0.85), value: toast.message)
        .allowsHitTesting(false)
    }
}

/// Estado vacío con el estilo de Apple Music (icono grande, título y pie).
struct EmptyState: View {
    let symbol: String, title: String, message: String
    var body: some View {
        ContentUnavailableView { Label(title, systemImage: symbol) } description: { Text(message) }
    }
}
