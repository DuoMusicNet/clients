import SwiftUI

@MainActor
func saveOffline(_ tracks: [Track]) {
    let count = OfflineCopies.shared.enqueue(tracks)
    let message = count == 0 ? "Ya está en tus descargas" : (count == 1 ? "Canción en cola" : "\(count) canciones en cola")
    Toast.shared.show(message, symbol: "arrow.down.circle")
}

struct DownloadsView: View {
    @Bindable private var downloads = OfflineCopies.shared
    private var ready: [Track] { downloads.rows.filter { $0.phase == .ready }.map(\.track) }
    private var pending: [OfflineCopy] { downloads.rows.filter { $0.phase != .ready } }

    private func playlistRoute(_ id: String) -> Route {
        if id == "liked" { return .librarySongs }
        if id.contains(":") { return .playlist(id) }
        return .local(id)
    }

    var body: some View {
        List {
            Section {
                if downloads.canConvert {
                    Picker("Calidad de descarga", selection: $downloads.quality) {
                        Text("Original").tag("original")
                        ForEach(["320", "192", "128"], id: \.self) { Text("\($0) kbps").tag($0) }
                    }
                }
                LabeledContent("En este dispositivo", value: size(downloads.rows.reduce(0) { $0 + $1.bytes }))
                if let free = downloads.space { LabeledContent("Espacio disponible", value: size(free)) }
                if downloads.rows.contains(where: { $0.phase == .running || $0.phase == .queued }) {
                    Button("Pausar cola", systemImage: "pause.circle") { downloads.pauseAll() }
                }
                if downloads.rows.contains(where: { $0.phase == .paused || $0.phase == .failed }) {
                    Button("Reanudar pendientes", systemImage: "arrow.clockwise.circle") { downloads.retryPending() }
                }
                if !ready.isEmpty {
                    Button { PlayerModel.shared.play(ready, at: 0, from: "Descargas") } label: {
                        Label("Reproducir sin conexión", systemImage: "play.fill")
                    }
                }
            } header: {
                Text(API.shared.profile.name)
            } footer: {
                Text("Las descargas se guardan en este perfil y se conservan al vaciar la caché.")
            }
            if !downloads.lists.isEmpty {
                Section("Playlists sincronizadas"){
                    ForEach(downloads.lists){list in
                        let tracks=downloads.ready(list)
                        NavigationLink(value: playlistRoute(list.id)) {
                            HStack(spacing: 12) {
                                ArtworkView(url: list.cover ?? tracks.first?.coverUrl, seed: list.id, px: 160, radius: 8)
                                    .frame(width: 52, height: 52)
                                VStack(alignment:.leading,spacing: 2){
                                    Text(list.title).font(.headline).lineLimit(1).foregroundStyle(.primary)
                                    Text("\(tracks.count) de \(list.ids.count) disponibles · \(qualityLabel(list.quality))")
                                        .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                                }
                            }
                        }
                        .swipeActions{
                            Button("Desvincular"){downloads.unpin(list.id)}
                        }
                    }
                    Toggle("Sincronizar en segundo plano",isOn:Binding(
                        get:{downloads.background},set:downloads.allowBackground))
                    Text("iOS decide cuándo actualizar tus listas. Se usan redes sin límite de datos, con espacio y batería suficientes.")
                        .font(.footnote).foregroundStyle(.secondary)
                    Button("Sincronizar ahora"){LibraryStore.shared.refreshCopies(manual:true)}
                }
            }
            if let warning = downloads.issue { Text(warning).foregroundStyle(.red) }
            if downloads.rows.isEmpty && downloads.lists.isEmpty {
                ContentUnavailableView("Sin descargas", systemImage: "arrow.down.circle",
                    description: Text("Elige Descargar en una canción, álbum o playlist."))
            }
            if !pending.isEmpty {
                Section("Descargas pendientes") {
                    ForEach(pending) { item in
                        HStack(spacing: 12) {
                            VStack(alignment: .leading, spacing: 5) {
                                Text(item.track.title).font(.headline).lineLimit(2)
                                Text(item.track.artist).foregroundStyle(.secondary).lineLimit(1)
                                Text(state(item) + " · " + size(item.bytes)).font(.caption).foregroundStyle(.secondary)
                                if item.phase == .running {
                                    if item.total > 0 {
                                        ProgressView(value: Double(item.bytes), total: Double(item.total))
                                    } else { ProgressView() }
                                }
                            }
                            Spacer()
                            switch item.phase {
                            case .failed, .paused:
                                Button { downloads.retry(item.id) } label: {
                                    Image(systemName: "arrow.clockwise").frame(width: 44, height: 44)
                                }.accessibilityLabel("Reanudar \(item.track.title)")
                            case .ready:
                                EmptyView()
                            default:
                                Button { downloads.pause(item.id) } label: {
                                    Image(systemName: "pause.fill").frame(width: 44, height: 44)
                                }.accessibilityLabel("Pausar \(item.track.title)")
                            }
                        }
                        .buttonStyle(.borderless)
                        .swipeActions {
                            Button("Quitar", role: .destructive) { downloads.remove([item.id]) }
                        }
                    }
                }
            }
            if !downloads.rows.isEmpty {
                Button("Quitar todas las descargas", role: .destructive) { downloads.confirmClear = true }
            }
        }
        .navigationTitle("Descargas")
        .onDisappear { downloads.confirmClear = false }
        .confirmationDialog("¿Quitar las copias de este perfil?", isPresented: $downloads.confirmClear, titleVisibility: .visible) {
            Button("Quitar todas", role: .destructive) { downloads.unpin();downloads.remove(Set(downloads.rows.map(\.id))) }
            Button("Cancelar", role: .cancel) {}
        } message: { Text("Los originales se conservarán en el servidor.") }
    }

    private func size(_ n: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: n, countStyle: .file)
    }
    private func qualityLabel(_ q: String) -> String {
        q == "original" ? "Original" : "\(q) kbps"
    }
    private func state(_ item: OfflineCopy) -> String {
        switch item.phase {
        case .ready:
            let codec = item.codec.isEmpty ? item.suffix.uppercased() : item.codec.uppercased()
            let rate = item.bitrate > 0 ? " \(item.bitrate) kbps" : ""
            return "\(qualityLabel(item.quality)) · \(codec)\(rate)"
        case .running: return "Descargando"
        case .queued: return "En cola"
        case .paused: return "En pausa"
        case .failed: return item.problem ?? "Descarga interrumpida"
        }
    }
}
