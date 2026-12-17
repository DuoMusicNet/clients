import SwiftUI

/// Panel de DJ Lua: petición editable, estado de preparación y acceso a la selección actual.
/// Se abre desde el reproductor y desde el menú «Pídeselo a DJ Lua» de una canción.
struct LuaPanel: View {
    /// Canción del menú que abrió el panel: se envía como referencia si el usuario quiere.
    var seed: Track?

    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var personalization: PersonalizationState?
    @State private var dj: DJSettings?
    @State private var djFailed = false
    @State private var useSeed = true
    @State private var error: String?
    @State private var polling: Task<Void, Never>?
    @FocusState private var fieldFocused: Bool
    private let player = PlayerModel.shared
    /// Servidor Rust con `djLua`: el modelo devuelve búsquedas y el cliente elige las pistas del catálogo.
    private var isServerDJ: Bool { API.shared.profile.djLua == true }
    private var maxLength: Int { isServerDJ ? LuaMixBuilder.maxPrompt : 500 }

    /// Ideas para la petición. Sin nombrar géneros: la petición puede ser un ánimo, un momento o un artista.
    private var suggestions: [String] {
        if seed != nil {
            return ["Parecido a esta canción", "Más movido que esta", "Algo más tranquilo"]
        }
        return ["Para empezar el día", "Para concentrarme", "Para una cena en casa"]
    }

    /// Texto de ayuda del campo.
    private let placeholder = "¿Qué te apetece escuchar?"

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    if let seed { seedCard(seed) }
                    field
                    if let error { Text(error).font(.footnote).foregroundStyle(.red) }
                    Button { ask() } label: {
                        HStack(spacing: 8) {
                            Image(systemName: "sparkles")
                            Text("Pedir a Lua").font(.headline)
                        }.frame(maxWidth: .infinity).frame(height: 50)
                    }
                    .buttonStyle(.glassProminent).tint(.accentColor)
                    .disabled(disabledReason != nil || text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)

                    if let reason = disabledReason {
                        Text(reason).font(.footnote).foregroundStyle(.secondary)
                    }
                    if let s = player.luaSelection { selection(s) }
                }
                .padding(20)
            }
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle("DJ Lua").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Cerrar") { dismiss() } } }
        }
        .preferredColorScheme(.dark)
        .background(Color(.systemBackground))
        .task {
            if isServerDJ {
                do { dj = try await API.shared.djSettings() }
                catch { djFailed = true; self.error = error.localizedDescription }
                return
            }
            personalization = try? await API.shared.personalization()
            if player.luaSelection == nil { await player.refreshLua() }
            startPolling()
        }
        .onChange(of: player.luaSelection?.id) { _, _ in if !isServerDJ { startPolling() } }   // selección nueva: se sigue su preparación
        // La selección ya suena: se cierra el panel y se abre la playlist generada.
        .onChange(of: player.luaOpen) { _, id in openSelection(id) }
        .onAppear { openSelection(player.luaOpen) }
        .onDisappear { polling?.cancel() }
    }

    /// Cierra el panel y abre la playlist de la selección (una sola vez: el reproductor consume el aviso).
    private func openSelection(_ id: String?) {
        guard id != nil, let id = player.consumeLuaOpen() else { return }
        if id.hasPrefix("lua:") { openMix() } else { openPlaylist(id) }
    }

    /// Cierra el panel (quitando antes el teclado) y abre la selección local de DJ Lua.
    private func openMix() {
        fieldFocused = false
        dismiss()
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(350))   // deja terminar la animación de cierre
            if let mix = PlayerModel.shared.luaMix { Router.shared.openFromPlayer(.luaMix(mix)) }
        }
    }

    /// Cierra el panel (quitando antes el teclado) y abre la playlist generada.
    private func openPlaylist(_ id: String) {
        fieldFocused = false
        dismiss()
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(350))   // deja terminar la animación de cierre
            Router.shared.openFromPlayer(.playlist(id))
        }
    }

    // MARK: - Piezas

    private var disabledReason: String? {
        if isServerDJ {
            if djFailed { return error ?? "No se pudo consultar DJ Lua." }
            if let d = dj, !d.enabled { return "El administrador no ha activado DJ Lua en este servidor." }
            return nil
        }
        guard let p = personalization else { return nil }
        if !p.provider.available { return "El servicio de IA no está disponible ahora mismo." }
        if !p.enabled { return "Activa «Música para ti» en Ajustes para usar Lua." }
        return nil
    }

    private func seedCard(_ t: Track) -> some View {
        HStack(spacing: 12) {
            ArtworkView(url: t.coverUrl, seed: t.id, px: 160, radius: 8)
                .frame(width: 52, height: 52)
                .opacity(useSeed ? 1 : 0.45)
            VStack(alignment: .leading, spacing: 2) {
                Text("Referencia").font(.caption).foregroundStyle(.secondary)
                Text(t.title).font(.subheadline.weight(.semibold)).lineLimit(1)
                Text(t.artist).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            .foregroundStyle(useSeed ? .primary : .secondary)
            Spacer()
            // Siempre visible: al apagarla se sigue pudiendo volver a activar.
            Toggle("", isOn: $useSeed).labelsHidden()
                .accessibilityLabel("Usar esta canción como referencia")
        }
        .padding(12)
        .background(Color.fill1, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    }

    private var field: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Pídele música").font(.headline)
            TextEditor(text: $text)
                .focused($fieldFocused)
                .frame(minHeight: 92)
                .scrollContentBackground(.hidden)
                .padding(10)
                .background(Color.fill1, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay(alignment: .topLeading) {
                    if text.isEmpty {
                        Text(placeholder)
                            .font(.subheadline).foregroundStyle(.secondary).padding(.horizontal, 15).padding(.vertical, 18).allowsHitTesting(false)
                    }
                }
                .onChange(of: text) { _, v in if v.count > maxLength { text = String(v.prefix(maxLength)) } }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(suggestions, id: \.self) { s in
                        Button(s) { text = s }
                            .font(.footnote.weight(.medium)).padding(.horizontal, 12).padding(.vertical, 7)
                            .background(Color.fill1, in: Capsule())
                    }
                }
            }
        }
    }

    private func selection(_ s: PlayerModel.LuaSelection) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Selección actual").font(.headline)
            if s.local {
                if s.id.isEmpty || s.batch < 0 {
                    HStack(spacing: 6) {
                        ProgressView().controlSize(.small)
                        Text("Lua está pensando qué buscar…").font(.footnote).foregroundStyle(.secondary)
                    }
                } else {
                    if !s.queries.isEmpty {
                        Text(s.queries.joined(separator: " · ")).font(.footnote).italic().foregroundStyle(.secondary)
                    }
                    Text("\(s.trackCount) canciones").font(.footnote).foregroundStyle(.secondary)
                    Button { openMix() } label: {
                        Label("Abrir playlist", systemImage: "music.note.list").frame(maxWidth: .infinity).frame(height: 44)
                    }
                    .buttonStyle(.glass).tint(.accentColor)
                    .disabled(player.luaMix == nil)
                }
            } else {
                if let m = s.message, !m.isEmpty {
                    Text(m).font(.subheadline).italic().foregroundStyle(.secondary)
                }
                HStack(spacing: 6) {
                    if s.batch < 0 {
                        ProgressView().controlSize(.small)
                        Text("Preparando la primera tanda…").font(.footnote).foregroundStyle(.secondary)
                    } else if s.nextStatus == "queued" {
                        ProgressView().controlSize(.small)
                        Text("Añadiendo más canciones…").font(.footnote).foregroundStyle(.secondary)
                    } else if s.nextStatus == "limited" || s.nextStatus == "failed" {
                        Text(s.nextStatus == "limited" ? "Se alcanzó el límite de IA por hoy." : "No se pudieron añadir más canciones.")
                            .font(.footnote).foregroundStyle(.secondary)
                    } else {
                        Text("\(s.trackCount) canciones").font(.footnote).foregroundStyle(.secondary)
                    }
                }
                HStack(spacing: 10) {
                    Button {
                        openPlaylist(s.id)
                    } label: {
                        Label("Abrir playlist", systemImage: "music.note.list").frame(maxWidth: .infinity).frame(height: 44)
                    }
                    .buttonStyle(.glass).tint(.accentColor)
                    .disabled(s.batch < 0)
                }
            }
        }
        .padding(.top, 6)
    }

    // MARK: - Acciones

    private func ask() {
        fieldFocused = false      // el teclado se oculta al pedir la selección
        error = nil
        player.startLua(message: text, seed: useSeed ? seed : nil, fromPanel: true)
    }

    /// Mientras el panel está abierto se refresca el estado de la selección (primera tanda y ampliaciones).
    private func startPolling() {
        polling?.cancel()
        guard !isServerDJ else { return }
        polling = Task {
            for _ in 0..<240 {
                try? await Task.sleep(for: .seconds(2))
                if Task.isCancelled { return }
                await player.refreshLua()
                if let s = player.luaSelection, s.batch >= 0, s.nextStatus != "queued" { return }
            }
        }
    }
}
