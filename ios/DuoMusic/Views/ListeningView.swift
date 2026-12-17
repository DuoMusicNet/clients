import SwiftUI

/// Historial de escucha del servidor Rust (`/library/listening`): resumen por periodo y controles de privacidad.
/// El registro lo hace el propio nodo al reproducir; aquí solo se consulta, se comparte o se borra.
struct ListeningView: View {
    @State private var period = "week"
    @State private var summary: ListeningSummary?
    @State private var loading = true
    @State private var busy = false
    @State private var error: String?
    @State private var confirmDisable = false
    @State private var confirmClear = false

    private let periods: [(id: String, label: String)] = [("week", "Semana"), ("month", "Mes"), ("year", "Año"), ("all", "Todo")]

    var body: some View {
        Form {
            Section {
                Picker("Periodo", selection: $period) {
                    ForEach(periods, id: \.id) { Text($0.label).tag($0.id) }
                }
                .pickerStyle(.segmented)
            }
            if let err = error {
                Section { Text(err).font(.footnote).foregroundStyle(.red) }
            }
            if let s = summary {
                Section {
                    Toggle("Guardar historial de escucha", isOn: Binding(get: { s.enabled }, set: { value in
                        if value { setEnabled(true, share: s.shareOwner) } else { confirmDisable = true }
                    })).disabled(busy)
                    if s.enabled {
                        Toggle("Compartir resumen con el propietario", isOn: Binding(get: { s.shareOwner }, set: { value in
                            setEnabled(true, share: value)
                        })).disabled(busy)
                        Button("Borrar historial", role: .destructive) { confirmClear = true }.disabled(busy)
                    }
                } header: {
                    Text("Privacidad")
                } footer: {
                    Text(s.enabled ? "El servidor registra tus escuchas en este nodo. Puedes desactivarlo o borrarlo cuando quieras."
                                   : "El historial está desactivado; no se guardan nuevas escuchas.")
                }
                if s.enabled {
                    Section("Resumen") {
                        LabeledContent("Escuchas", value: "\(s.totals.plays)")
                        LabeledContent("Canciones distintas", value: "\(s.totals.tracks)")
                        LabeledContent("Artistas distintos", value: "\(s.totals.artists)")
                        LabeledContent("Tiempo escuchado", value: formatTotal(s.totals.playedMs / 1000))
                    }
                    if !s.top.isEmpty {
                        Section("Lo más escuchado") {
                            ForEach(s.top.prefix(15)) { r in
                                HStack(spacing: 12) {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(r.title).font(.body).lineLimit(1)
                                        if !r.artist.isEmpty { Text(r.artist).font(.subheadline).foregroundStyle(.secondary).lineLimit(1) }
                                    }
                                    Spacer(minLength: 0)
                                    Text("\(r.count)").font(.footnote).foregroundStyle(.secondary).monospacedDigit()
                                }
                            }
                        }
                    }
                    if !s.artists.isEmpty {
                        Section("Artistas") {
                            ForEach(s.artists.prefix(15)) { a in
                                HStack {
                                    Text(a.artist).lineLimit(1)
                                    Spacer(minLength: 0)
                                    Text("\(a.plays)").font(.footnote).foregroundStyle(.secondary).monospacedDigit()
                                }
                            }
                        }
                    }
                    if !s.albums.isEmpty {
                        Section("Álbumes") {
                            ForEach(s.albums.prefix(15)) { a in
                                HStack(spacing: 12) {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(a.album).lineLimit(1)
                                        if !a.artist.isEmpty { Text(a.artist).font(.subheadline).foregroundStyle(.secondary).lineLimit(1) }
                                    }
                                    Spacer(minLength: 0)
                                    Text("\(a.plays)").font(.footnote).foregroundStyle(.secondary).monospacedDigit()
                                }
                            }
                        }
                    }
                    if !s.recent.isEmpty {
                        Section("Escuchado recientemente") {
                            ForEach(s.recent.prefix(15)) { r in
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(r.title).lineLimit(1)
                                    if !r.artist.isEmpty { Text(r.artist).font(.subheadline).foregroundStyle(.secondary).lineLimit(1) }
                                }
                            }
                        }
                    }
                    if s.totals.plays == 0 {
                        Section { Text("Todavía no hay escuchas registradas en este periodo.").foregroundStyle(.secondary) }
                    }
                }
            } else if loading {
                Section { HStack { ProgressView(); Text("Cargando historial…").foregroundStyle(.secondary) } }
            }
        }
        .navigationTitle("Historial de escucha").navigationBarTitleDisplayMode(.inline)
        .task(id: period) { await load() }
        .refreshable { await load() }
        .confirmationDialog("¿Desactivar el historial?", isPresented: $confirmDisable, titleVisibility: .visible) {
            Button("Desactivar", role: .destructive) { setEnabled(false, share: false) }
        } message: {
            Text("Se borrarán las escuchas guardadas y no se registrarán nuevas.")
        }
        .confirmationDialog("¿Borrar el historial?", isPresented: $confirmClear, titleVisibility: .visible) {
            Button("Borrar", role: .destructive) { clear() }
        } message: {
            Text("Se borran las escuchas guardadas. La preferencia no cambia.")
        }
    }

    private func load() async {
        loading = true
        defer { loading = false }
        do {
            let value = try await API.shared.listening(period: period)
            summary = value
            error = nil
        } catch is CancellationError { return }
        catch let e { error = e.localizedDescription }
    }

    private func setEnabled(_ enabled: Bool, share: Bool) {
        guard !busy else { return }
        busy = true; error = nil
        Task {
            defer { busy = false }
            do {
                try await API.shared.setListening(enabled: enabled, shareOwner: share)
                await load()
            } catch { self.error = error.localizedDescription }
        }
    }

    private func clear() {
        guard !busy else { return }
        busy = true; error = nil
        Task {
            defer { busy = false }
            do {
                try await API.shared.clearListening()
                await load()
            } catch { self.error = error.localizedDescription }
        }
    }
}
