import SwiftUI
import MediaPlayer
import AVKit

/// Reproductor a pantalla completa, con el diseño de Vitrine (Spotify «in glass»): botones de cristal arriba (cerrar,
/// de dónde suena y «⋯»), carátula grande, título con (+) de favoritos, barra fina, una fila con aleatorio · anterior ·
/// reproducir · siguiente · repetir, y abajo letra · salida de audio · cola. La letra sustituye a la carátula (con una
/// cabecera pequeña) y la cola sale en una hoja de cristal. Fondo de malla con los colores de la carátula.
/// Se adapta: vertical (iPhone), horizontal/iPad (carátula a la izquierda y letra a la derecha) y horizontal de iPhone.
struct NowPlayingView: View {
    private let player = PlayerModel.shared
    @Environment(Router.self) private var router
    @State private var mode: Mode = .cover
    @State private var showQueue = false
    @State private var lyrics: Lyrics?
    @State private var lyricsDone = false
    @State private var scrubbing: Double?
    @State private var palette: [UIColor]?
    @State private var playTaps = 0

    enum Mode { case cover, lyrics }

    var body: some View {

        let _ = BodyCount.hit("NowPlayingView")
        GeometryReader { geo in
            let wide = geo.size.width > geo.size.height && geo.size.width >= 560
            let short = geo.size.height < 480
            let sidePane = !(lyrics?.lines.isEmpty ?? true)
            // Con carátula animada (lienzo 3:4) el reproductor se pinta a pantalla completa sobre el vídeo, como Apple Music
            let canvas: Motion? = (!wide && mode == .cover && Settings.shared.animatedCovers) ? player.motion.flatMap { $0.tall.isEmpty ? nil : $0 } : nil

            Group {
                if !wide { portrait(canvas: canvas != nil) }
                else if !short { tablet(sidePane: sidePane) }
                else { compact(geo: geo, sidePane: sidePane) }
            }
            .frame(width: geo.size.width, height: geo.size.height)
            .background { backgroundView(canvas: canvas) }      // como fondo: su tamaño no altera el diseño
        }
        .environment(\.colorScheme, .dark)
        .tint(.white)
        // Los avisos también dentro del reproductor (la píldora de «Preparando radio…», errores…).
        .overlay(alignment: .top) { ToastOverlay().padding(.top, 52) }
        .background(Color.black.ignoresSafeArea())
        .preferredColorScheme(.dark)
        .sheet(isPresented: $showQueue) {
            QueueSheet()
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
                .environment(\.colorScheme, .dark)
        }
        // Panel de DJ Lua sobre el reproductor (la canción actual es la referencia por defecto).
        .sheet(item: Binding(get: { router.showPlayer ? router.luaSeed.map { LuaPresentation(seed: $0.track) } : nil },
                             set: { if $0 == nil { router.luaSeed = nil } })) { p in
            LuaPanel(seed: p.seed)
                .presentationDetents([.large])
                .presentationDragIndicator(.visible)
        }
        .task(id: player.current?.id) { await loadLyrics() }
        #if DEBUG
        .onAppear {
            if let m = DebugHarness.arg("-DebugMode") {
                if m == "queue" { showQueue = true } else if m == "lyrics" { mode = .lyrics } else if m == "lua" { router.luaSeed = Router.LuaSeed(track: player.current) }
            }
        }
        #endif
        .task(id: player.current?.id) {
            let c = await Palette.colors(for: player.current?.coverUrl)
            withAnimation(.easeInOut(duration: 0.9)) { palette = c }
        }
    }

    // MARK: - Fondo

    private func backgroundView(canvas: Motion?) -> some View {
        ZStack {
            Color.black
            // Con el lienzo animado a pantalla completa el fondo de malla no se ve: se evita su coste
            if canvas == nil { PlayerBackground(colors: palette, animate: player.isPlaying && router.playerSettled) }
            if let c = canvas {
                // Lienzo animado 3:4 a pantalla completa: frame fijo debajo y vídeo encima; degradado inferior para leer los controles
                if !c.tallPoster.isEmpty, let u = URL(string: c.tallPoster) {
                    Color.clear.overlay { RemoteImage(url: u.absoluteString, px: 1200) }.clipped()
                }
                // El vídeo solo corre con el reproductor ya abierto (ver `Router.playerSettled`); mientras entra o sale se ve el póster
                if router.playerSettled {
                    MotionVideoView(url: c.tall, width: 1080, playing: player.isPlaying).frame(maxWidth: .infinity, maxHeight: .infinity).transition(.opacity)
                }
                LinearGradient(colors: [.black.opacity(0.35), .clear, .black.opacity(0.78)], startPoint: .top, endPoint: .bottom)
                edgeBlur(.top, height: 130)
                edgeBlur(.bottom, height: 360)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .clipped()
        .animation(.easeInOut(duration: 0.2), value: router.playerSettled)
        .ignoresSafeArea()
    }

    /// Material difuminado que se desvanece hacia el interior (blur progresivo, como Apple Music).
    private func edgeBlur(_ edge: VerticalEdge, height: CGFloat) -> some View {
        let fade = LinearGradient(stops: [.init(color: .black, location: 0), .init(color: .black.opacity(0.6), location: 0.5), .init(color: .clear, location: 1)],
                                  startPoint: edge == .top ? .top : .bottom, endPoint: edge == .top ? .bottom : .top)
        return Rectangle().fill(.ultraThinMaterial).mask(fade)
            .frame(height: height).frame(maxHeight: .infinity, alignment: edge == .top ? .top : .bottom)
            .allowsHitTesting(false)
    }

    // MARK: - Diseños

    private func portrait(canvas: Bool) -> some View {
        VStack(spacing: 0) {
            topBar.padding(.bottom, 10)
            if mode == .lyrics { miniHeader.padding(.top, 6).padding(.bottom, 4).transition(.opacity) }
            Group {
                switch mode {
                case .cover: if canvas { Color.clear } else { CoverBlock().transition(.opacity.combined(with: .scale(scale: 0.94))) }
                case .lyrics: LyricsView(lyrics: lyrics, done: lyricsDone).transition(.opacity)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            if mode == .cover { titleRow.padding(.top, 18).transition(.opacity) }
            SeekBar(scrubbing: $scrubbing, inlineLogo: canvas).padding(.top, 10)
            // Más aire bajo la etiqueta de calidad: queda centrada entre la barra y el botón de reproducir.
            transport.padding(.top, 16).padding(.bottom, 12)
            bottomBar.padding(.bottom, 6)
        }
        .frame(maxWidth: 560)
        .padding(.horizontal, 24)
        .padding(.top, 4)
        .animation(.smooth(duration: 0.38), value: mode)      // abrir/cerrar la letra
    }

    private func tablet(sidePane: Bool) -> some View {
        VStack(spacing: 0) {
            topBar.padding(.bottom, 8)
            HStack(spacing: 48) {
                VStack(spacing: 0) {
                    CoverBlock().padding(.bottom, 8)
                    titleRow.padding(.top, 10)
                    SeekBar(scrubbing: $scrubbing, inlineLogo: false).padding(.top, 10)
                    transport.padding(.top, 14).padding(.bottom, 8)
                    VolumeRow().padding(.bottom, 10)
                    bottomBar
                }
                .frame(maxWidth: sidePane ? .infinity : 560)
                if sidePane && mode == .lyrics {
                    LyricsView(lyrics: lyrics, done: lyricsDone).frame(maxWidth: .infinity)
                }
            }
        }
        .padding(.horizontal, 40).padding(.vertical, 20)
        .animation(.smooth(duration: 0.38), value: mode)
        .onAppear { if sidePane { mode = .lyrics } }
        .onChange(of: sidePane) { _, has in if has, mode == .cover { mode = .lyrics } }
    }

    private func compact(geo: GeometryProxy, sidePane: Bool) -> some View {
        let side = max(geo.size.height - 60, 100)
        return HStack(spacing: 28) {
            ArtworkView(url: coverURL, seed: player.current?.id ?? "", px: coverPx, radius: 10)
                .frame(width: side, height: side).shadow(color: .black.opacity(0.4), radius: 16, y: 8)
            VStack(spacing: 0) {
                titleRow
                if sidePane && mode == .lyrics { LyricsView(lyrics: lyrics, done: lyricsDone) } else { Spacer(minLength: 2) }
                SeekBar(scrubbing: $scrubbing, inlineLogo: true)
                transport.padding(.top, 10).padding(.bottom, 4)
                bottomBar
            }
        }
        .padding(.horizontal, 24).padding(.vertical, 12)
        .animation(.smooth(duration: 0.38), value: mode)
    }

    // MARK: - Piezas

    private var coverURL: String? {
        guard let t = player.current else { return nil }
        return t.coverUrlHi.isEmpty ? t.coverUrl : t.coverUrlHi
    }
    private var coverPx: Int { 1400 }

    /// De dónde suena: lo que eligió el usuario (álbum, playlist, artista…) o, si no se sabe, el álbum de la canción.
    private var contextTitle: String {
        player.context.isEmpty ? (player.current?.album ?? "") : player.context
    }

    /// Página que abrió la cola (o la selección de Lua): el título del reproductor lleva a ella.
    private var contextRoute: Route? {
        player.contextRoute ?? player.djId.map { Route.playlist($0) }
    }

    /// Título de la barra superior; si se conoce la página de origen, se puede tocar.
    private var topTitle: some View {
        Text(contextTitle).font(.footnote.weight(.semibold)).foregroundStyle(.white.opacity(0.85))
            .lineLimit(1).frame(maxWidth: .infinity)
    }

    /// Barra superior de cristal: cerrar · de dónde suena · «⋯».
    private var topBar: some View {
        HStack(spacing: 12) {
            Button { router.showPlayer = false } label: {
                Image(systemName: "chevron.down").font(.body.weight(.semibold)).frame(width: 44, height: 44)
            }
            .buttonStyle(.plain).glassEffect(.regular.interactive(), in: Circle())
            .accessibilityLabel("Cerrar reproductor")
            Group {
                if let route = contextRoute {
                    Button { router.openFromPlayer(route) } label: { topTitle }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Reproduciendo de \(contextTitle)")
                        .accessibilityHint("Abre la página de origen")
                } else {
                    topTitle.accessibilityLabel("Reproduciendo de \(contextTitle)")
                }
            }
            Menu { if let t = player.current { TrackMenu(track: t, inPlayer: true) } } label: {
                Image(systemName: "ellipsis").font(.body.weight(.semibold)).frame(width: 44, height: 44)
            }
            .buttonStyle(.plain).glassEffect(.regular.interactive(), in: Circle())
            .accessibilityLabel("Más opciones")
        }
        .foregroundStyle(.white)
    }

    /// Cabecera pequeña (carátula + título) sobre la letra.
    private var miniHeader: some View {
        HStack(spacing: 12) {
            ArtworkView(url: player.current?.coverUrl, seed: player.current?.id ?? "", px: 200, radius: 6).frame(width: 56, height: 56)
            VStack(alignment: .leading, spacing: 1) {
                titleText(player.current?.title ?? "").font(.headline).lineLimit(1)
                artistMenu(.subheadline)
            }
            Spacer()
            addButton
        }
    }

    /// Nombre del artista: al tocarlo, menú para ir a su página o al álbum de la canción (como en Apple Music).
    private func artistMenu(_ font: Font) -> some View {
        Menu {
            if let t = player.current {
                Button("Ir al artista", systemImage: "music.mic") { router.openArtist(of: t, fromPlayer: true) }
                Button(t.album.isEmpty ? "Ir al álbum" : "Ir al álbum «\(t.album)»", systemImage: "square.stack") { router.openAlbum(of: t, fromPlayer: true) }
            }
        } label: {
            Text(player.current?.artist ?? "").font(font).foregroundStyle(.white.opacity(0.65)).lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
        }
        .menuStyle(.button).buttonStyle(.plain)
        .accessibilityHint("Abre el artista o el álbum")
    }

    private var titleRow: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                MarqueeText(text: player.current?.title ?? "", font: .title2.weight(.bold))
                artistMenu(.body)
            }
            Spacer(minLength: 4)
            addButton
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// Corazón de favoritos junto al título, con fondo circular translúcido.
    private var addButton: some View {
        let lib = LibraryStore.shared
        let fav = player.current.map { lib.isLiked($0.id) } ?? false
        return Group {
            if let t = player.current {
                Button { lib.toggleLike(t) } label: {
                    Image(systemName: fav ? "heart.fill" : "heart")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(fav ? Color.brand : .white)
                        .contentTransition(.symbolEffect(.replace))
                        .frame(width: 40, height: 40)
                        .background(.white.opacity(0.10), in: Circle())
                }
                .buttonStyle(.plain)
                .contextMenu { TrackMenu(track: t, inPlayer: true) }
                .sensoryFeedback(.impact(weight: .light), trigger: fav)
                .accessibilityLabel(fav ? "Quitar de favoritos" : "Añadir a favoritos")
            }
        }
    }

    /// Una fila, como en Vitrine: aleatorio · anterior · reproducir · siguiente · repetir. Activos, en morado.
    private var transport: some View {
        HStack(spacing: 0) {
            modeButton(player.shuffle ? "shuffle" : "shuffle", on: player.shuffle, label: "Aleatorio") { player.toggleShuffle() }
            Button { player.previous() } label: { Image(systemName: "backward.fill").font(.system(size: 30)).frame(maxWidth: .infinity, minHeight: 64) }
                .accessibilityLabel("Anterior")
            Button { playTaps += 1; player.toggle() } label: {
                // Círculo blanco con el símbolo en negro, como en la referencia de Vitrine.
                ZStack {
                    Circle().fill(.white).frame(width: 62, height: 62)
                    Image(systemName: player.isPlaying ? "pause.fill" : "play.fill")
                        .font(.system(size: 24, weight: .bold)).foregroundStyle(.black)
                        .contentTransition(.symbolEffect(.replace))
                }
                .frame(maxWidth: .infinity, minHeight: 64)
            }
            .sensoryFeedback(.impact(weight: .medium), trigger: playTaps)      // no en las pausas de un corte de red
            .accessibilityLabel(player.isPlaying ? "Pausar" : "Reproducir")
            Button { player.next() } label: { Image(systemName: "forward.fill").font(.system(size: 30)).frame(maxWidth: .infinity, minHeight: 64) }
                .accessibilityLabel("Siguiente")
            modeButton(player.repeatMode == .one ? "repeat.1" : "repeat", on: player.repeatMode != .off,
                       label: player.repeatMode == .one ? "Repetir una" : "Repetir") { player.cycleRepeat() }
        }
        .buttonStyle(PressScale()).foregroundStyle(.white)
    }

    private func modeButton(_ icon: String, on: Bool, label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(spacing: 3) {
                Image(systemName: icon).font(.system(size: 20, weight: .semibold))
                Circle().frame(width: 4, height: 4).opacity(on ? 1 : 0)       // el punto de «activo», como Spotify
            }
            .foregroundStyle(on ? Color.brand : .white.opacity(0.85))
            .frame(width: 52, height: 64).contentShape(Rectangle())
        }
        .accessibilityLabel(label).accessibilityAddTraits(on ? .isSelected : [])
        .animation(.snappy(duration: 0.2), value: on)
    }

    /// Fila inferior: letra · Lua · salida de audio · cola.
    private var bottomBar: some View {
        HStack {
            barButton(mode == .lyrics ? "quote.bubble.fill" : "quote.bubble", on: mode == .lyrics, enabled: !noLyrics, label: "Letra") {
                mode = mode == .lyrics ? .cover : .lyrics
            }
            Spacer()
            if API.shared.profile.personalization || API.shared.profile.djLua == true {
                barButton("sparkles", on: player.luaSelection != nil, label: "DJ Lua") {
                    Router.shared.luaSeed = Router.LuaSeed(track: nil)
                }
                Spacer()
            }
            RoutePicker().frame(width: 44, height: 44)
                .background(.white.opacity(0.12), in: Circle())
                .accessibilityLabel("Salida de audio")
            Spacer()
            barButton("list.bullet", on: showQueue, label: "Cola de reproducción") { showQueue = true }
        }
        .font(.title3).buttonStyle(.plain).frame(height: 44).padding(.horizontal, 20)
    }

    /// Ya se sabe que la canción no tiene letra (la búsqueda terminó sin resultado).
    private var noLyrics: Bool { lyricsDone && (lyrics?.lines.isEmpty ?? true) }

    private func barButton(_ name: String, on: Bool, enabled: Bool = true, label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: name).foregroundStyle(on ? Color.brand : .white.opacity(0.85))
                .frame(width: 44, height: 44)
                .background(.white.opacity(0.10), in: Circle())
        }
        .disabled(!enabled).opacity(enabled ? 1 : 0.3).accessibilityLabel(label).accessibilityAddTraits(on ? .isSelected : [])
        .animation(.snappy(duration: 0.2), value: on)
    }

    private func loadLyrics() async {
        lyrics = nil; lyricsDone = false
        guard let t = player.current else { return }
        let dur = Int(player.duration > 0 ? player.duration : t.duration)
        lyrics = try? await API.shared.lyrics(for: t, durationSec: dur)
        if Task.isCancelled { return }
        lyricsDone = true
        if mode == .lyrics, lyrics?.lines.isEmpty ?? true { withAnimation(.smooth(duration: 0.38)) { mode = .cover } }
    }
}

// MARK: - Fondo de malla

/// Malla 3×3 con los cuatro colores dominantes de la carátula, que se desplaza despacio mientras suena.
struct PlayerBackground: View {
    let colors: [UIColor]?
    let animate: Bool

    var body: some View {

        let _ = BodyCount.hit("PlayerBackground")
        let c = (colors?.count == 4 ? colors! : Array(repeating: UIColor(white: 0.22, alpha: 1), count: 4))
        let mid = c[0].mixed(c[3], 0.5).mixed(c[1].mixed(c[2], 0.5), 0.5)
        let grid: [Color] = [
            Color(c[0]), Color(c[0].mixed(c[1], 0.5)), Color(c[1]),
            Color(c[0].mixed(c[2], 0.5)), Color(mid), Color(c[1].mixed(c[3], 0.5)),
            Color(c[2]), Color(c[2].mixed(c[3], 0.5)), Color(c[3]),
        ]
        TimelineView(.animation(minimumInterval: 1.0 / 20, paused: !animate)) { ctx in
            let t = Float(ctx.date.timeIntervalSinceReferenceDate)
            MeshGradient(width: 3, height: 3, points: [
                [0, 0], [0.5, 0], [1, 0],
                [0, 0.5 + 0.10 * sin(t * 0.31)], [0.5 + 0.12 * sin(t * 0.23), 0.5 + 0.12 * cos(t * 0.29)], [1, 0.5 + 0.10 * cos(t * 0.37)],
                [0, 1], [0.5, 1], [1, 1],
            ], colors: grid)
        }
        .overlay { LinearGradient(colors: [.black.opacity(0.10), .black.opacity(0.38)], startPoint: .top, endPoint: .bottom) }
        .animation(.easeInOut(duration: 0.9), value: colors?.map(\.description))
    }
}

// MARK: - Marquesina

/// Texto de una línea que, si no cabe, se desplaza despacio de un extremo a otro (como el título en Apple Music).
struct MarqueeText: View {
    let text: String
    let font: Font
    @State private var textW: CGFloat = 0
    @State private var boxW: CGFloat = 0
    @State private var shift = false

    var body: some View {

        let _ = BodyCount.hit("MarqueeText")
        let overflow = max(textW - boxW, 0)
        // El texto oculto (truncado) fija el alto y se queda con el ancho que le dan; el visible va en un overlay,
        // así un título largo nunca ensancha el diseño.
        titleText(text).font(font).lineLimit(1).hidden()
            .frame(maxWidth: .infinity, alignment: .leading)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { boxW = $0 }
            .overlay(alignment: .leading) {
                titleText(text).font(font).lineLimit(1).fixedSize()
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { textW = $0 }
                    .offset(x: shift ? -(overflow + 12) : 0)
            }
            .clipped()
            .mask { if overflow > 0 { LinearGradient(stops: [.init(color: .black, location: 0), .init(color: .black, location: 0.9), .init(color: .clear, location: 1)], startPoint: .leading, endPoint: .trailing) } else { Color.black } }
            .task(id: "\(text)|\(Int(overflow))") {
                shift = false
                guard overflow > 0 else { return }
                try? await Task.sleep(for: .seconds(2))
                while !Task.isCancelled {
                    withAnimation(.linear(duration: Double(overflow) / 28 + 0.4)) { shift = true }
                    try? await Task.sleep(for: .seconds(Double(overflow) / 28 + 2.4))
                    withAnimation(.linear(duration: Double(overflow) / 28 + 0.4)) { shift = false }
                    try? await Task.sleep(for: .seconds(Double(overflow) / 28 + 2.4))
                }
            }
            .accessibilityLabel(splitExplicit(text).clean)
    }
}

// MARK: - Progreso

private func qualityLabel(_ i: StreamInfo) -> String {
    // Con Dolby Atmos el logo ya va bajo la carátula: aquí solo los datos técnicos (sin repetir «Atmos»)
    var name = ["flac": "LOSSLESS", "opus": "OPUS", "ec-3": "E-AC-3"][i.codec] ?? i.codec.uppercased()
    // El nombre del nivel es la categoría de Amazon, no el bitrate (en muchos discos «medio» ya va a 770 kbps):
    // si es el mejor que tiene la pista se dice «MÁX.», que es lo que de verdad importa
    if i.isBestAtmos { name += " MÁX." }
    else if let l = i.level, let n = ["high": "ALTO", "medium": "MEDIO", "low": "BAJO"][l] { name += " \(n)" }
    return i.bitrate > 0 ? "\(name) · \(i.bitrate) kbps" : name
}

/// Barra de progreso con tiempos y calidad. Lee `player.position` (cambia cada 0,5 s) en su propio `body` para que solo
/// se re-evalúe esta vista y no todo el reproductor.
struct SeekBar: View {
    private let player = PlayerModel.shared
    @Binding var scrubbing: Double?
    let inlineLogo: Bool
    @State private var showInfo = false

    var body: some View {

        let _ = BodyCount.hit("SeekBar")
        let total = max(player.duration > 0 ? player.duration : (player.current?.duration ?? 0), 1)
        let shown = scrubbing ?? player.position
        VStack(spacing: 2) {
            ScrubBar(value: shown, total: total, smooth: scrubbing == nil && player.isPlaying) { v in scrubbing = v } onEnd: { v in player.seek(to: v); scrubbing = nil } onCancel: { scrubbing = nil }
            ZStack {
                HStack {
                    Text(formatTime(shown))
                    Spacer()
                    Text("-" + formatTime(max(total - shown, 0)))
                }
                if inlineLogo {
                    // Con carátula animada, etiqueta y logo van juntos y centrados como grupo: así caben entre
                    // los tiempos y no se solapan. La fila tiene altura fija para que no salte nada al llegar.
                    HStack(spacing: 6) {
                        if Settings.shared.showQualityLabel, let info = player.streamInfo { qualityChip(info) }
                        if player.streamInfo?.atmos == true {
                            DolbyLogo().frame(height: 12)
                                // El wordmark queda ópticamente un punto por encima del texto de la etiqueta.
                                .offset(y: 1.5)
                                .transition(.opacity.combined(with: .scale(scale: 0.9)))
                        }
                    }
                    .animation(.easeInOut(duration: 0.25), value: player.streamInfo?.atmos == true)
                } else if Settings.shared.showQualityLabel, let info = player.streamInfo {
                    qualityChip(info)
                }
            }
            // Altura fija: la fila no crece cuando llega la etiqueta de calidad.
            .frame(height: 20)
            .font(.caption.monospacedDigit()).foregroundStyle(.white.opacity(0.6))
        }
    }

    private func qualityChip(_ info: StreamInfo) -> some View {
        Button { showInfo = true } label: {
            Text(qualityLabel(info)).font(.caption2.weight(.bold))
                .padding(.horizontal, 6).padding(.vertical, 2).background(.white.opacity(0.2), in: RoundedRectangle(cornerRadius: 4, style: .continuous))
        }
        .buttonStyle(.plain)
        .popover(isPresented: $showInfo) { StreamInfoCard(info: info).presentationCompactAdaptation(.popover) }
        .accessibilityHint("Muestra los detalles de la calidad")
    }
}

/// Detalle de la calidad que está sonando (al tocar la etiqueta): códec, bitrate y, con Dolby Atmos, nivel entregado,
/// pedido y los que tiene la pista.
private struct StreamInfoCard: View {
    let info: StreamInfo
    private func name(_ l: String) -> String { Settings.spatialName(l).capitalized }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(info.atmos ? "Dolby Atmos" : (info.codec == "flac" ? "Lossless (FLAC)" : info.codec.uppercased())).font(.headline)
            row("Bitrate", info.bitrate > 0 ? "\(info.bitrate) kbps" : "—")
            if let l = info.level { row("Nivel entregado", name(l) + (info.isBestAtmos ? " (el mejor de esta pista)" : "")) }
            if let r = info.requested { row("Nivel pedido", name(r) + (info.isAtmosFallback ? " — no disponible" : "")) }
            if !info.available.isEmpty { row("Disponibles", info.available.map(name).joined(separator: ", ")) }
            row("Ajuste", Settings.shared.audioSummary())
        }
        .font(.subheadline).padding(16).frame(minWidth: 260, alignment: .leading)
    }
    private func row(_ k: String, _ v: String) -> some View {
        HStack(alignment: .firstTextBaseline) { Text(k).foregroundStyle(.secondary); Spacer(minLength: 12); Text(v).multilineTextAlignment(.trailing) }
    }
}

/// Barra de progreso fina, sin pomo, que crece al arrastrar (estilo Apple Music). Operable con VoiceOver (±10 s).
struct ScrubBar: View {
    let value: Double, total: Double
    var smooth = false
    let onChange: (Double) -> Void
    let onEnd: (Double) -> Void
    let onCancel: () -> Void
    @State private var editing = false
    @State private var last = 0.0

    var body: some View {

        let _ = BodyCount.hit("ScrubBar")
        // Slider nativo de iOS 26 sin pomo: la misma barra que se ensancha al tocarla en Música.
        Slider(value: Binding(get: { min(max(value, 0), total) }, set: { last = $0; onChange($0) }), in: 0...max(total, 1)) { began in
            editing = began
            if !began { onEnd(last) }
        }
        .sliderThumbVisibility(.hidden).tint(.white)
        .animation(smooth && !editing ? .linear(duration: 0.5) : nil, value: value)
        .frame(height: 36)
        .sensoryFeedback(.impact(weight: .light), trigger: editing)
        .accessibilityLabel("Progreso de la canción")
        .accessibilityValue("\(formatTime(value)) de \(formatTime(total))")
        .accessibilityAdjustableAction { dir in
            let step = 10.0
            switch dir {
            case .increment: onEnd(min(value + step, total))
            case .decrement: onEnd(max(value - step, 0))
            @unknown default: break
            }
        }
    }
}

// MARK: - Volumen y salida de audio

/// Control de volumen del sistema con el aspecto de Apple Music: altavoces a los lados y una barra fina que se ensancha al tocarla.
/// La barra es propia (para alinearla con los iconos y animarla); el volumen real lo mueve un `MPVolumeView` oculto.
struct VolumeRow: View {
    @State private var model = VolumeModel()
    @State private var editing = false

    var body: some View {

        let _ = BodyCount.hit("VolumeRow")
        HStack(spacing: 12) {
            Image(systemName: "speaker.fill").frame(width: 24, alignment: .leading)
            Slider(value: Binding(get: { Double(model.level) }, set: { model.set(Float($0)) }), in: 0...1) { editing = $0; model.dragging = $0 }
                .sliderThumbVisibility(.hidden).tint(.white)
            Image(systemName: "speaker.wave.3.fill", variableValue: Double(model.level)).frame(width: 24, alignment: .trailing)
        }
        .font(.footnote).foregroundStyle(.white.opacity(editing ? 0.95 : 0.6))
        .animation(.spring(response: 0.25, dampingFraction: 0.8), value: editing)
        .background { HiddenVolumeView(model: model).frame(width: 1, height: 1).opacity(0.01).allowsHitTesting(false) }
        .sensoryFeedback(.impact(weight: .light), trigger: editing)
        .accessibilityElement(children: .combine).accessibilityLabel("Volumen")
    }
}

/// Volumen de salida del sistema: se lee con KVO (también cambia con los botones físicos) y se escribe con el slider de un `MPVolumeView`.
@Observable @MainActor
private final class VolumeModel {
    var level: Float = AVAudioSession.sharedInstance().outputVolume
    var dragging = false
    fileprivate weak var slider: UISlider?
    @ObservationIgnored private var observation: NSKeyValueObservation?

    init() {
        observation = AVAudioSession.sharedInstance().observe(\.outputVolume, options: [.new]) { [weak self] _, change in
            guard let v = change.newValue else { return }
            // Botones físicos: la barra se desliza hasta el nuevo nivel (al arrastrar ya va pegada al dedo)
            Task { @MainActor in
                guard let self, abs(self.level - v) > 0.001 else { return }
                if self.dragging { self.level = v } else { withAnimation(.spring(response: 0.3, dampingFraction: 1)) { self.level = v } }
            }
        }
    }
    func set(_ v: Float) { level = v; slider?.value = v }
}

private struct HiddenVolumeView: UIViewRepresentable {
    let model: VolumeModel
    func makeUIView(context: Context) -> MPVolumeView {
        MPVolumeView(frame: CGRect(x: 0, y: 0, width: 1, height: 1))      // oculta: solo se usa su deslizador
    }
    func updateUIView(_ v: MPVolumeView, context: Context) {
        model.slider = v.subviews.compactMap { $0 as? UISlider }.first
    }
}

/// Selector de salida de audio del sistema (AirPlay / Bluetooth).
struct RoutePicker: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let v = AVRoutePickerView()
        v.tintColor = UIColor.white.withAlphaComponent(0.85); v.activeTintColor = .white; v.prioritizesVideoDevices = false
        return v
    }
    func updateUIView(_ uiView: AVRoutePickerView, context: Context) {}
}

// MARK: - Carátula

/// Carátula cuadrada: el lado es el menor entre el ancho y el alto libres (nunca se sale de su área), con el logo de
/// Dolby Atmos centrado debajo cuando la pista lo es.
struct CoverBlock: View {
    private let player = PlayerModel.shared
    var body: some View {
        let _ = BodyCount.hit("CoverBlock")
        GeometryReader { geo in
            let atmos = player.streamInfo?.atmos == true
            // Hueco del logo siempre reservado: la carátula conserva tamaño y posición al cambiar entre pistas
            // con Dolby Atmos y sin él.
            let side = max(min(geo.size.width, geo.size.height - 34), 0)
            let t = player.current
            let hi = !(t?.coverUrlHi.isEmpty ?? true)
            VStack(spacing: 14) {
                ArtworkView(url: hi ? t?.coverUrlHi : t?.coverUrl, seed: t?.id ?? "", px: 1400, radius: 12)
                    .frame(width: side, height: side)
                    .overlay { if let m = player.motion?.square, !m.isEmpty { MotionVideoView(url: m, width: 960, playing: player.isPlaying).clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous)) } }
                    .shadow(color: .black.opacity(0.45), radius: 24, y: 12)      // a tamaño completo también en pausa (Vitrine)
                    .id(t.map(MotionIndex.albumKey))       // mismo álbum (misma carátula y bucle): no se rehace al cambiar de pista
                    .transition(.asymmetric(insertion: .opacity.combined(with: .scale(scale: 0.96)), removal: .opacity))
                DolbyLogo().frame(height: 12)
                    .opacity(atmos ? 1 : 0)
                    .scaleEffect(atmos ? 1 : 0.94, anchor: .top)
                    .animation(.easeInOut(duration: 0.28), value: atmos)
                    .accessibilityHidden(!atmos)
            }
            .frame(width: geo.size.width, height: geo.size.height)
            .animation(.smooth(duration: 0.35), value: t.map(MotionIndex.albumKey))
        }
    }
}

/// Logo oficial «Dolby Atmos» (SVG vectorial en blanco) con un glow suave detrás, como en la app anterior.
struct DolbyLogo: View {
    var body: some View {
        Image("DolbyAtmos")
            .renderingMode(.template)
            .resizable()
            .scaledToFit()
            .foregroundStyle(.white)
            .background {
                Image("DolbyAtmos")
                    .renderingMode(.template)
                    .resizable()
                    .scaledToFit()
                    .foregroundStyle(.white)
                    .scaleEffect(1.06)
                    .blur(radius: 5)
                    .opacity(0.5)
            }
            .shadow(color: .white.opacity(0.24), radius: 3)
            .accessibilityLabel("Dolby Atmos")
    }
}

// MARK: - Cola

private extension View {
    /// Mismo margen lateral que la cabecera de la hoja (sin el inset por defecto de la lista).
    func queueInsets() -> some View {
        listRowInsets(EdgeInsets(top: 6, leading: 20, bottom: 6, trailing: 20))
            .alignmentGuide(.listRowSeparatorLeading) { _ in 78 }
    }
}

/// Cola en una hoja de cristal, como en Vitrine: «Cola» y de dónde suena, la canción actual en morado, las siguientes con
/// asas para reordenar, y abajo tres botones grandes: Aleatorio · Repetir · Temporizador.
struct QueueSheet: View {
    private let player = PlayerModel.shared

    var body: some View {

        let _ = BodyCount.hit("QueueSheet")
        VStack(spacing: 0) {
            HStack(alignment: .firstTextBaseline) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Cola").font(.title2.bold())
                    if let from = contextTitle { Text("\(Text("Reproduciendo ").foregroundStyle(.secondary))\(from)").font(.subheadline).lineLimit(1) }
                }
                Spacer()
                if !player.upcoming.isEmpty {
                    Button("Vaciar") { withAnimation { player.clearUpcoming() } }
                        .font(.subheadline.weight(.semibold)).padding(.horizontal, 16).padding(.vertical, 8)
                        .glassEffect(.regular.interactive(), in: Capsule())
                }
            }
            .padding(.horizontal, 20).padding(.top, 22).padding(.bottom, 8)

            List {
                if let t = player.current {
                    row(t, active: true).listRowBackground(Color.clear).queueInsets()
                }
                if !player.upcoming.isEmpty {
                    Section {
                        ForEach(player.upcoming, id: \.entry) { item in      // identidad estable al reordenar o quitar
                            row(item.track, active: false).contentShape(Rectangle()).onTapGesture { player.jump(to: item.pos) }
                                .listRowBackground(Color.clear).queueInsets()
                                .contextMenu { Button("Quitar de la cola", systemImage: "minus.circle", role: .destructive) { player.removeUpcoming(at: item.pos) } }
                        }
                        .onMove { player.moveUpcoming(from: $0, to: $1) }
                        .deleteDisabled(true)      // solo asas, como Vitrine; se quita con el menú contextual
                    } header: {
                        Text("A continuación").font(.headline).foregroundStyle(.primary).textCase(nil)
                            .listRowInsets(EdgeInsets(top: 14, leading: 20, bottom: 4, trailing: 20))
                    }
                } else {
                    Text("No hay más canciones en la cola.").font(.subheadline).foregroundStyle(.secondary)
                        .listRowBackground(Color.clear).listRowSeparator(.hidden).queueInsets()
                }
            }
            .listStyle(.plain).scrollContentBackground(.hidden)
            .environment(\.editMode, .constant(.active))       // asas para reordenar siempre visibles

            HStack(spacing: 10) {
                bigButton("shuffle", "Aleatorio", on: player.shuffle) { player.toggleShuffle() }
                bigButton(player.repeatMode == .one ? "repeat.1" : "repeat", player.repeatMode == .one ? "Repetir una" : "Repetir", on: player.repeatMode != .off) { player.cycleRepeat() }
                Menu {
                    if player.sleepAt != nil || player.sleepAfterTrack { Button("Desactivar", systemImage: "xmark", role: .destructive) { player.cancelSleepTimer() } }
                    Button("Al terminar la canción", systemImage: "music.note") { player.setSleepTimer(minutes: nil) }
                    ForEach([60, 45, 30, 15, 5], id: \.self) { m in Button("\(m) minutos") { player.setSleepTimer(minutes: m) } }
                } label: {
                    if player.sleepAt != nil {      // la cuenta atrás solo con temporizador por minutos
                        TimelineView(.periodic(from: .now, by: 1)) { ctx in bigLabel("timer", timerText(ctx.date), on: true) }
                    } else {
                        bigLabel("timer", timerText(.now), on: player.sleepAfterTrack)
                    }
                }
                .accessibilityLabel("Temporizador")
            }
            .padding(.horizontal, 16).padding(.top, 8).padding(.bottom, 12)
        }
        .tint(Color.brand)
    }

    private var contextTitle: String? {
        let c = player.context.isEmpty ? (player.current?.album ?? "") : player.context
        return c.isEmpty ? nil : c
    }

    private func timerText(_ now: Date) -> String {
        if player.sleepAfterTrack { return "Fin canción" }
        guard let at = player.sleepAt else { return "Temporizador" }
        let s = max(Int(at.timeIntervalSince(now)), 0)
        return String(format: "%d:%02d", s / 60, s % 60)
    }

    private func bigButton(_ icon: String, _ label: String, on: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) { bigLabel(icon, label, on: on) }
            .buttonStyle(PressScale())
            .accessibilityLabel(label).accessibilityAddTraits(on ? .isSelected : [])
            .sensoryFeedback(.selection, trigger: on)
    }

    private func bigLabel(_ icon: String, _ label: String, on: Bool) -> some View {
        VStack(spacing: 5) {
            Image(systemName: icon).font(.title3.weight(.semibold))
            Text(label).font(.caption.weight(.medium)).lineLimit(1).monospacedDigit()
        }
        .foregroundStyle(on ? Color.brand : .primary)
        .frame(maxWidth: .infinity).frame(height: 64)
        .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .animation(.snappy(duration: 0.2), value: on)
    }

    private func row(_ t: Track, active: Bool) -> some View {
        HStack(spacing: 12) {
            ArtworkView(url: t.coverUrl, seed: t.id, px: 150, radius: 6).frame(width: 46, height: 46)
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 5) {
                    if active { Image(systemName: "chart.bar.fill").font(.caption).foregroundStyle(Color.brand).symbolEffect(.variableColor.iterative, isActive: player.isPlaying) }
                    titleText(t.title).lineLimit(1).foregroundStyle(active ? Color.brand : .primary)
                }
                Text(t.artist).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer()
            if active {
                Button { player.toggle() } label: {
                    Image(systemName: player.isPlaying ? "pause.fill" : "play.fill").font(.body.weight(.bold)).foregroundStyle(.black)
                        .frame(width: 38, height: 38).background(.white, in: Circle()).contentTransition(.symbolEffect(.replace))
                }
                .buttonStyle(.plain).accessibilityLabel(player.isPlaying ? "Pausar" : "Reproducir")
            }
        }
        .deleteDisabled(active).moveDisabled(active)
    }
}
