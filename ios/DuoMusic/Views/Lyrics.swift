import SwiftUI

/// Letra al estilo Apple Music, con los valores de Vitrine: la línea que suena, en blanco y algo levantada, reposa al 28 %
/// de la altura; las demás quedan atenuadas (30 %), un poco más pequeñas y más desenfocadas cuanto más lejos (1,4 pt por
/// línea, máx. 6). Los coros entre paréntesis al final van debajo, más pequeños, y las pausas instrumentales son tres
/// puntos que respiran y se van encendiendo. Al desplazarla a mano se ve nítida y deja de seguir la canción durante 3 s.
struct LyricsView: View {
    let lyrics: Lyrics?
    let done: Bool

    var body: some View {

        let _ = BodyCount.hit("LyricsView")
        if !done { ProgressView().controlSize(.large).frame(maxWidth: .infinity, maxHeight: .infinity) }
        else if let l = lyrics, !l.lines.isEmpty { LyricsScroller(lyrics: l) }
        else { Text("No hay letra para esta canción.").foregroundStyle(.white.opacity(0.6)).frame(maxWidth: .infinity, maxHeight: .infinity) }
    }
}

/// Elemento de la letra: una línea (con su coro, si lo hay) o una pausa instrumental.
struct LyricItem: Identifiable, Equatable {
    enum Kind: Equatable { case line(main: String, backing: String?), pause }
    let id: Int
    let kind: Kind
    let start: Double
    let end: Double?
    /// Tiempos por palabra (Apple Music): voz principal y coro. Vacíos en las letras por línea.
    var words: [LyricWord] = []
    var bgWords: [LyricWord] = []

    /// Una pausa así de larga entre dos líneas lleva sus tres puntos, aunque la letra no la marque.
    static let minPause = 7.0

    static func build(_ l: Lyrics) -> [LyricItem] {
        var out: [LyricItem] = []
        func add(_ k: Kind, _ s: Double, _ e: Double?, _ w: [LyricWord] = [], _ bg: [LyricWord] = []) {
            if k == .pause, let last = out.last, last.kind == .pause { return }       // dos pausas seguidas: una
            out.append(LyricItem(id: out.count, kind: k, start: s, end: e, words: w, bgWords: bg))
        }
        guard l.synced else {
            for line in l.lines where !isPause(line.text) { add(split(line.text), 0, nil) }
            return out
        }
        var prevEnd = 0.0
        for (i, line) in l.lines.enumerated() {
            let s = line.time ?? prevEnd
            let next = l.lines[(i + 1)...].first { !isPause($0.text) }?.time
            if isPause(line.text) {
                add(.pause, s, next ?? line.end)
            } else {
                if s - prevEnd >= minPause, out.last?.kind != .pause { add(.pause, prevEnd, s) }
                if line.words.isEmpty && line.backing.isEmpty { add(split(line.text), s, line.end) }
                else {
                    let main = TTML.plain(line.words), bg = TTML.plain(line.backing)
                    add(.line(main: main, backing: bg.isEmpty ? nil : bg), s, line.end, line.words, line.backing)
                }
            }
            prevEnd = line.end ?? s
        }
        // Una pausa sin final (la última) no se muestra: no hay a qué esperar
        if out.last?.kind == .pause, out.last?.end == nil { out.removeLast() }
        return out
    }

    /// «...», «…» o «♪»: Amazon marca así las partes instrumentales.
    static func isPause(_ s: String) -> Bool {
        let t = s.trimmingCharacters(in: .whitespaces)
        return !t.isEmpty && t.allSatisfy { ".…♪♫ ".contains($0) }
    }

    /// «Me siento bichota (¡Ah!)» → línea «Me siento bichota» y coro «¡Ah!». Una línea toda entre paréntesis es solo coro.
    static func split(_ s: String) -> Kind {
        let t = s.trimmingCharacters(in: .whitespaces)
        guard t.hasSuffix(")"), let open = t.lastIndex(of: "(") else { return .line(main: t, backing: nil) }
        let inner = t[t.index(after: open)..<t.index(before: t.endIndex)]
        guard !inner.contains("("), !inner.trimmingCharacters(in: .whitespaces).isEmpty else { return .line(main: t, backing: nil) }
        let main = t[..<open].trimmingCharacters(in: .whitespaces)
        return .line(main: main, backing: String(inner))
    }
}

private struct LyricsScroller: View {
    let lyrics: Lyrics
    private let player = PlayerModel.shared
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var items: [LyricItem] = []
    @State private var cur = -1
    @State private var browsing = false
    @State private var browseEnd: Task<Void, Never>?

    // Vitrine (preset «Apple Music»): 30 pt, 24 pt entre líneas, 30 % las apagadas, 0,97 de escala, 1,4 pt de desenfoque por línea
    private let fontSize: CGFloat = 30, spacing: CGFloat = 24
    private let dimAlpha = 0.3, dimScale: CGFloat = 0.97, blurPerLine: CGFloat = 1.4, maxBlur: CGFloat = 6, lift: CGFloat = 2.5
    private let anchorY: CGFloat = 0.28
    private let backingScale: CGFloat = 0.62, backingAlpha = 0.8

    var body: some View {

        let _ = BodyCount.hit("LyricsScroller")
        GeometryReader { geo in
            ScrollViewReader { proxy in
                ScrollView(showsIndicators: false) {
                    LazyVStack(alignment: .leading, spacing: spacing) {
                        ForEach(items) { item in
                            row(item)
                                .id(item.id)
                                .contentShape(Rectangle())
                                .onTapGesture { seek(to: item, proxy: proxy) }
                        }
                        if !lyrics.synced {
                            Text("Sin sincronizar").font(.system(size: 12)).foregroundStyle(.white.opacity(0.5)).padding(.top, 12)
                        }
                    }
                    .padding(.top, geo.size.height * anchorY)
                    .padding(.bottom, geo.size.height * (1 - anchorY))
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .mask(LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: .black, location: 0.1),
                                             .init(color: .black, location: 0.9), .init(color: .clear, location: 1)], startPoint: .top, endPoint: .bottom))
                .onScrollPhaseChange { _, phase in
                    // Solo lo que hace el dedo (no el desplazamiento programado) pausa el seguimiento
                    if phase == .interacting || phase == .decelerating { browseEnd?.cancel(); browsing = true }
                    else if phase == .idle, browsing {
                        browseEnd?.cancel()
                        browseEnd = Task {
                            try? await Task.sleep(for: .seconds(3))
                            guard !Task.isCancelled else { return }
                            withAnimation(.easeInOut(duration: 0.4)) { browsing = false }
                            follow(proxy, animated: true)
                        }
                    }
                }
                .onChange(of: cur) { _, _ in if !browsing { follow(proxy, animated: true) } }
                .onAppear { follow(proxy, animated: false) }
                .task(id: lyrics.lines) {
                    items = LyricItem.build(lyrics)
                    cur = index(at: player.livePosition)
                    follow(proxy, animated: false)
                    // La línea se decide con la posición real cada 0,1 s (la del modelo llega cada 0,5 s)
                    while lyrics.synced, !Task.isCancelled {
                        let c = index(at: player.livePosition)
                        if c != cur { withAnimation(.spring(response: 0.6, dampingFraction: 0.9)) { cur = c } }
                        try? await Task.sleep(for: .milliseconds(player.isPlaying ? 100 : 300))      // en pausa solo cambia al saltar
                    }
                }
            }
        }
    }

    // MARK: Filas

    /// Líneas que suenan ahora: la actual y, si las voces se solapan (dúos, coros), la anterior mientras no termine.
    private func isLive(_ item: LyricItem) -> Bool {
        guard lyrics.synced, cur >= 0 else { return false }
        if item.id == cur { return true }
        guard item.id == cur - 1, items.indices.contains(cur), let e = item.end else { return false }
        return e > items[cur].start
    }

    @ViewBuilder private func row(_ item: LyricItem) -> some View {
        let synced = lyrics.synced
        let active = !synced || isLive(item)
        let d = CGFloat(abs(item.id - max(cur, 0)))
        let blur = (!synced || browsing || active) ? 0 : min(d * blurPerLine, maxBlur)
        switch item.kind {
        case .line(let main, let backing):
            VStack(alignment: .leading, spacing: 4) {
                if !item.words.isEmpty || !item.bgWords.isEmpty {
                    // Barrido por palabra: solo la línea que suena lleva reloj; las demás, estáticas
                    if !item.words.isEmpty { WordLine(words: item.words, size: fontSize, live: active && synced) }
                    if !item.bgWords.isEmpty {
                        WordLine(words: item.bgWords, size: fontSize * backingScale, live: active && synced)
                            .opacity(item.words.isEmpty ? 1 : backingAlpha)
                    }
                } else {
                    if !main.isEmpty { Text(main).font(.system(size: fontSize, weight: .bold)).lineSpacing(2) }
                    if let backing {
                        Text(backing).font(.system(size: fontSize * backingScale, weight: .bold))
                            .opacity(main.isEmpty ? 1 : backingAlpha)
                    }
                }
            }
            .foregroundStyle(.white)
            .opacity(active ? 1 : dimAlpha)
            .scaleEffect(active ? 1 : dimScale, anchor: .leading)
            .offset(y: active && synced && !reduceMotion ? -lift : 0)
            .blur(radius: blur)
            .frame(maxWidth: .infinity, alignment: .leading)
            .animation(.easeInOut(duration: 0.6), value: blur)
            .accessibilityElement(children: .combine)
        case .pause:
            PauseDots(start: item.start, end: item.end ?? item.start, active: item.id == cur, size: fontSize * 0.5, reduceMotion: reduceMotion)
                // El recorte (que la oculta cuando no es la actual) va al ancho de la fila: si fuera el de los puntos sin escalar,
                // al crecer (respiración ×1,12 y salida +20 %, anclados a la izquierda) se cortaba el tercero
                .frame(maxWidth: .infinity, alignment: .leading)
                .frame(height: item.id == cur ? fontSize * 1.1 : 0, alignment: .leading)
                .clipped()
                .padding(.vertical, item.id == cur ? 0 : -spacing / 2)      // apagada no ocupa sitio
                .accessibilityHidden(true)
        }
    }

    // MARK: Tiempo y desplazamiento

    /// Elemento que suena en `t` (con 0,1 s de adelanto, como el reloj de Vitrine), o -1 antes del primero.
    private func index(at t: Double) -> Int {
        guard lyrics.synced else { return -1 }
        return items.lastIndex { $0.start <= t + 0.1 } ?? -1
    }

    private func follow(_ proxy: ScrollViewProxy, animated: Bool) {
        guard lyrics.synced else { return }
        let target = max(cur, 0)
        if animated { withAnimation(.spring(response: 0.6, dampingFraction: 0.9)) { proxy.scrollTo(target, anchor: UnitPoint(x: 0, y: anchorY)) } }
        else { proxy.scrollTo(target, anchor: UnitPoint(x: 0, y: anchorY)) }
    }

    private func seek(to item: LyricItem, proxy: ScrollViewProxy) {
        guard lyrics.synced else { return }
        player.seek(to: item.start)
        browseEnd?.cancel()
        withAnimation(.easeInOut(duration: 0.3)) { browsing = false }
        withAnimation(.spring(response: 0.6, dampingFraction: 0.9)) { cur = item.id }
        follow(proxy, animated: true)
    }
}

/// Línea con tiempos por palabra/sílaba. Los fragmentos sin espacio entre ellos (sílabas) forman una palabra que no se parte
/// al cambiar de renglón. En la línea que suena, cada fragmento se rellena de izquierda a derecha según el reloj real del
/// reproductor (`livePosition`, así la pausa, el buffering y los saltos no la desincronizan): progreso = (t − begin) / (end − begin).
/// Fuera de la línea que suena se pinta entero, sin reloj (la atenuación de la fila hace el resto).
private struct WordLine: View {
    let words: [LyricWord]
    let size: CGFloat
    let live: Bool
    private let player = PlayerModel.shared

    /// Palabras: grupos de fragmentos separados por espacios (dentro del fragmento o en el texto de enlace).
    private var tokens: [[LyricWord]] {
        var out: [[LyricWord]] = [], cur: [LyricWord] = []
        func flush() { if !cur.isEmpty { out.append(cur); cur = [] } }
        for w in words {
            let lead = w.text.first?.isWhitespace == true, trail = w.text.last?.isWhitespace == true
            let core = w.text.trimmingCharacters(in: .whitespacesAndNewlines)
            if lead { flush() }
            if !core.isEmpty {
                // Texto de enlace sin tiempo (puntuación suelta): toma el tiempo del fragmento anterior
                var piece = LyricWord(text: core, begin: w.begin, end: w.end)
                if piece.begin == nil, let prev = cur.last { piece.begin = prev.end; piece.end = prev.end }
                cur.append(piece)
            }
            if trail { flush() }
        }
        flush()
        return out
    }

    var body: some View {

        let _ = BodyCount.hit("WordLine")
        // En pausa no hay reloj: se pinta en la posición del modelo, que cambia al saltar. Sonando, la línea se recoloca 10 veces
        // por segundo (qué palabra suena) y solo la palabra que suena (o va a sonar) se redibuja con la pantalla, a 120 Hz en
        // ProMotion. Antes toda la línea, con su reparto en renglones, se recalculaba a 30 fps.
        if live && player.isPlaying {
            TimelineView(.animation(minimumInterval: 1.0 / 10)) { _ in flow(t: player.livePosition, ticking: true) }
        } else if live {
            flow(t: player.position)
        } else {
            flow(t: nil)
        }
    }

    private func flow(t: Double?, ticking: Bool = false) -> some View {
        WordFlow(hSpacing: size * 0.26, vSpacing: 2) {
            ForEach(Array(tokens.enumerated()), id: \.offset) { _, token in
                HStack(spacing: 0) {
                    ForEach(Array(token.enumerated()), id: \.offset) { _, w in
                        if ticking, let t, Self.sweeping(w, at: t) {
                            LiveSweep(word: w, size: size)
                        } else {
                            SweepText(text: w.text, size: size, progress: t.map { Self.progress(w, at: $0) })
                        }
                    }
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(TTML.plain(words))
    }

    /// ¿Se está rellenando (o empieza o acaba dentro del próximo recolocado, 0,1 s)? Margen de 0,2 s a cada lado.
    static func sweeping(_ w: LyricWord, at t: Double) -> Bool {
        guard let b = w.begin else { return false }
        let e = max(w.end ?? b, b)
        return e > b && t > b - 0.2 && t < e + 0.2
    }

    static func progress(_ w: LyricWord, at t: Double) -> Double {
        guard let b = w.begin else { return 0 }
        let e = w.end ?? b
        if e <= b { return t >= b ? 1 : 0 }
        return min(max((t - b) / (e - b), 0), 1)
    }
}

/// La palabra que suena, con su propio reloj a la frecuencia de la pantalla (sin intervalo mínimo: 120 Hz en ProMotion).
private struct LiveSweep: View {
    let word: LyricWord
    let size: CGFloat
    var body: some View {
        TimelineView(.animation) { _ in
            SweepText(text: word.text, size: size, progress: WordLine.progress(word, at: PlayerModel.shared.livePosition))
        }
    }
}

/// Fragmento con relleno: base tenue y, encima, el mismo texto en blanco recortado hasta `progress` (borde suave).
/// `progress == nil`: línea que no suena, todo en blanco y sin capa extra.
private struct SweepText: View {
    let text: String
    let size: CGFloat
    let progress: Double?

    var body: some View {

        let _ = BodyCount.hit("SweepText")
        let font = Font.system(size: size, weight: .bold)
        if let p = progress {
            Text(text).font(font).foregroundStyle(.white.opacity(0.35))
                .overlay {
                    if p > 0 {
                        Text(text).font(font).foregroundStyle(.white)
                            .mask {
                                if p >= 1 { Rectangle() }
                                else {
                                    LinearGradient(stops: [.init(color: .white, location: 0), .init(color: .white, location: max(p - 0.06, 0)),
                                                           .init(color: .clear, location: min(p + 0.06, 1)), .init(color: .clear, location: 1)],
                                                   startPoint: .leading, endPoint: .trailing)
                                }
                            }
                    }
                }
        } else {
            Text(text).font(font)
        }
    }
}

/// Reparte las palabras en renglones (alineadas a la izquierda) y solo corta entre palabras.
private struct WordFlow: Layout {
    var hSpacing: CGFloat
    var vSpacing: CGFloat

    private func rows(_ width: CGFloat, _ subviews: Subviews) -> [(items: [(Int, CGSize)], height: CGFloat)] {
        var out: [(items: [(Int, CGSize)], height: CGFloat)] = [([], 0)]
        var x: CGFloat = 0
        for (i, v) in subviews.enumerated() {
            let s = v.sizeThatFits(.unspecified)
            if x > 0, x + s.width > width { out.append(([], 0)); x = 0 }
            out[out.count - 1].items.append((i, s))
            out[out.count - 1].height = max(out[out.count - 1].height, s.height)
            x += s.width + hSpacing
        }
        return out
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        let r = rows(width, subviews)
        let used = r.map { $0.items.reduce(0) { $0 + $1.1.width } + hSpacing * CGFloat(max($0.items.count - 1, 0)) }.max() ?? 0
        let height = r.reduce(0) { $0 + $1.height } + vSpacing * CGFloat(max(r.count - 1, 0))
        return CGSize(width: proposal.width ?? used, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.minY
        for row in rows(bounds.width, subviews) {
            var x = bounds.minX
            for (i, s) in row.items {
                subviews[i].place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(s))
                x += s.width + hSpacing
            }
            y += row.height + vSpacing
        }
    }
}

/// Pausa instrumental: tres puntos que se encienden uno tras otro a lo largo de la pausa y respiran mientras tanto; al
/// acabar se hinchan y desaparecen (Vitrine: respiración 0,85–1,12 cada 4 s, salida de 0,35 s).
private struct PauseDots: View {
    let start: Double, end: Double
    let active: Bool
    let size: CGFloat
    let reduceMotion: Bool
    private let player = PlayerModel.shared

    var body: some View {

        let _ = BodyCount.hit("PauseDots")
        TimelineView(.animation(minimumInterval: 1.0 / 30, paused: !active)) { ctx in
            let t = player.livePosition
            let span = max(end - start, 0.1)
            let p = min(max((t - start) / span, 0), 1)
            let left = end - t
            let breathe = reduceMotion ? 1 : 0.985 + 0.135 * sin(ctx.date.timeIntervalSinceReferenceDate * .pi / 2)
            let out = left < 0.35 ? max(left / 0.35, 0) : 1      // salida: se hinchan y se van
            HStack(spacing: size * 0.54) {
                ForEach(0..<3) { k in
                    let lit = min(max(p * 3 - Double(k), 0), 1)
                    Circle().fill(.white).frame(width: size, height: size).opacity(0.3 + 0.7 * lit)
                }
            }
            .scaleEffect((reduceMotion ? 1 : breathe) * (out < 1 ? 1 + (1 - out) * 0.2 : 1), anchor: .leading)
            .opacity(out)
        }
    }
}
