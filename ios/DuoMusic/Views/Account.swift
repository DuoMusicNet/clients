import SwiftUI

/// Cuenta y ajustes (hoja que se abre desde el botón de perfil, como en Apple Music).
struct AccountView: View {
    @Bindable private var s = Settings.shared
    @Environment(Router.self) private var router
    @Environment(\.dismiss) private var dismiss
    @State private var cacheMB = 0
    @State private var motionMB = 0
    @State private var catalogMB = 0
    @State private var songsMB = 0
    @State private var confirmLogout = false
    @State private var logoutFailed = false
    @State private var personalization: PersonalizationState?
    @State private var personalizationBusy = false
    @State private var confirmDeleteHistory = false
    @State private var confirmDisablePersonalization = false
    @State private var alternatives: [DirectoryServer]?
    @State private var switching = false
    @State private var switchError: String?
    @State private var sources: MusicSources?
    @State private var source = API.shared.source
    private let profile = API.shared.profile
    private let updater = UpdateChecker.shared

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack(spacing: 14) {
                        Text(String(s.username.first ?? "D").uppercased()).font(.title2.weight(.bold)).foregroundStyle(Color.accentColor)
                            .frame(width: 56, height: 56).background(Color.accentColor.opacity(0.14), in: Circle())
                        Text(s.username.isEmpty ? "Duomusic" : s.username).font(.title3.weight(.semibold))
                    }.padding(.vertical, 4)
                    LabeledContent(profile.name, value: profile.origin)
                    if let issuer = profile.issuer {
                        Button("Cambiar de servidor") {
                            Task {
                                switching = true; switchError = nil
                                defer { switching = false }
                                do { alternatives = try await MusicDirectory.servers().filter {
                                    $0.serverId != profile.serverId || $0.directOrigin != nil || $0.origin != profile.origin
                                } }
                                catch { switchError = error.localizedDescription }
                            }
                        }.disabled(switching)
                        if let url = URL(string: issuer + "/") { Link("Gestionar invitaciones", destination: url) }
                        if alternatives?.isEmpty == true { Text("Esta cuenta solo pertenece a este servidor.").foregroundStyle(.secondary) }
                        ForEach(alternatives ?? []) { server in
                            Button { switchServer(server) } label: {
                                VStack(alignment: .leading) {
                                    Text(server.serverId == profile.serverId ? "Reconectar · " + server.name : server.name)
                                    Text(server.label).font(.caption).foregroundStyle(.secondary)
                                }
                            }.disabled(switching || server.relayRequired == true)
                        }
                        if switching { ProgressView() }
                        if let switchError { Text(switchError).font(.footnote).foregroundStyle(.red) }
                    }
                    if let options = sources, !options.items.isEmpty {
                        Picker("Módulo", selection: $source) {
                            Text("Predeterminado").tag("")
                            ForEach(options.items.values.sorted { $0.name < $1.name }) { item in
                                Text(item.name + (item.available ? "" : " · Sin conexión")).tag(item.id)
                            }
                        }
                        .onChange(of: source) { _, value in
                            API.shared.source = value
                            s.catalogRevision += 1
                        }
                    }
                }
                Section {
                    if profile.access.transcode != false {
                        Picker("Calidad con Wi‑Fi", selection: $s.qualityWifi) { ForEach(Settings.qualities, id: \.id) { Text($0.label).tag($0.id) } }
                        Picker("Calidad con datos móviles", selection: $s.qualityMobile) { ForEach(Settings.qualities, id: \.id) { Text($0.label).tag($0.id) } }
                    }
                    if !profile.standalone {
                        Toggle("Dolby Atmos", isOn: $s.spatial)
                        Toggle("Reproducción automática", isOn: $s.autoplay)
                    }
                    Toggle("Mostrar etiqueta de calidad", isOn: $s.showQualityLabel)
                } header: { Text("Audio") }
                if !profile.standalone {
                    Section("Carátulas") {
                        Toggle("Carátulas animadas", isOn: $s.animatedCovers)
                        // Dependen de la primera: se ven siempre, desactivadas si las animadas están apagadas
                        Toggle("Carátulas animadas con datos móviles", isOn: $s.motionOnCellular).disabled(!s.animatedCovers)
                        Toggle("Carátulas animadas en pantalla de bloqueo", isOn: $s.lockScreenMotion).disabled(!s.animatedCovers)
                    }
                }
                Section("Almacenamiento") {
                    LabeledContent("Imágenes", value: "\(cacheMB) MB")
                    LabeledContent("Carátulas animadas", value: "\(motionMB) MB")
                    LabeledContent("Catálogo", value: "\(catalogMB) MB")
                    LabeledContent("Canciones", value: "\(songsMB) MB")
                    Button("Borrar caché") {
                        URLCache.shared.removeAllCachedResponses(); ImageStore.shared.clearMemory()
                        MotionCache.clearFiles(); API.shared.clearCatalogCache(); SongCache.shared.clear()
                        refreshCache(); Toast.shared.show("Caché borrada", symbol: "checkmark")
                    }
                }

                if profile.personalization { personalizationSection }
                if profile.hosted {
                    Section {
                        LabeledContent("Versión", value: "\(UpdateChecker.currentVersion) (\(UpdateChecker.currentBuild))")
                        if !UpdateChecker.enabled {
                            // TestFlight: las versiones nuevas llegan por TestFlight
                        } else {
                        Toggle("Avisar de nuevas versiones", isOn: $s.updateAlerts)
                        if let r = updater.available {
                            Link(destination: UpdateChecker.pageURL) {
                                Label("Actualizar a \(r.version)", systemImage: "arrow.down.circle.fill").bold()
                            }
                            if !r.notes.isEmpty { Text(r.notes).font(.footnote).foregroundStyle(.secondary) }
                        } else {
                            Button { Task { await updater.check(silent: false) } } label: {
                                HStack {
                                    Text("Buscar actualización")
                                    Spacer()
                                    if updater.checking { ProgressView() }
                                    else if updater.upToDate { Text("Estás al día").font(.footnote).foregroundStyle(.secondary) }
                                    else if updater.failed { Text("No se pudo comprobar").font(.footnote).foregroundStyle(.red) }
                                }
                            }
                        }
                        }
                    } header: { Text("Aplicación") } footer: {
                        Text(UpdateChecker.enabled ? "Las versiones nuevas se instalan desde la página de descargas (fuente de AltStore/SideStore). Sin el aviso, solo aparecen aquí."
                                                   : "Las versiones nuevas se instalan desde TestFlight.")
                    }
                }
                Section {
                    NavigationLink("Registro de reproducción") { PlaybackLogView() }
                } header: { Text("Diagnóstico") } footer: {
                    Text("Anota por qué cambia cada pista (fin natural, usuario, auriculares, error…). Si se salta una canción sola, comparte este registro.")
                }
                Section {
                    Button("Cerrar sesión del servidor", role: .destructive) { confirmLogout = true }.disabled(switching)
                }
            }
            .navigationTitle("Cuenta").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("OK") { dismiss() }.fontWeight(.semibold) } }
            .confirmationDialog("¿Cerrar sesión?", isPresented: $confirmLogout, titleVisibility: .visible) {
                Button("Cerrar sesión", role: .destructive) { logout() }
            }
            .alert("No se pudo cerrar la sesión", isPresented: $logoutFailed) {
                Button("Reintentar") { logout() }
                Button("Cerrar solo aquí", role: .destructive) { API.shared.forgetSession(); finishLogout() }
                Button("Cancelar", role: .cancel) { }
            } message: {
                Text("No hay conexión con el servidor, así que la sesión sigue activa allí. Puedes reintentarlo o borrarla solo de este dispositivo.")
            }
            .onAppear(perform: refreshCache)
            .task {
                if profile.personalization { personalization = try? await API.shared.personalization() }
            }
            .task(id: s.catalogRevision) {
                if profile.standalone {
                    guard let current = try? await API.shared.sources(), !Task.isCancelled else { return }
                    sources = current
                    OfflineCopies.shared.inventory(current, account: s.profileKey)
                    if current.items[source] == nil, !source.isEmpty {
                        source = ""
                        API.shared.source = ""
                        s.catalogRevision += 1
                    }
                }
            }
            .confirmationDialog("¿Borrar tu historial de escucha?", isPresented: $confirmDeleteHistory, titleVisibility: .visible) {
                Button("Borrar historial", role: .destructive) { deleteHistory() }
            } message: {
                Text("Se borran las escuchas de los últimos 90 días y las selecciones que la IA haya preparado a partir de ellas. La personalización sigue activada.")
            }
            .confirmationDialog("¿Desactivar «Música para ti»?", isPresented: $confirmDisablePersonalization, titleVisibility: .visible) {
                Button("Desactivar", role: .destructive) { setPersonalization(false) }
            } message: {
                Text("Se borra tu historial de escucha y las selecciones generadas. Podrás volver a activarla cuando quieras.")
            }
        }
    }

    /// «Música para ti»: perfil de escucha, IA y privacidad (contracto `GET/PUT /personalization`).
    @ViewBuilder private var personalizationSection: some View {
        let enabled = personalization?.enabled ?? false
        let available = personalization?.provider.available ?? true
        Section {
            if personalization == nil {
                HStack { Text("Música para ti"); Spacer(); ProgressView() }
            } else {
                Toggle("Música para ti", isOn: Binding(get: { enabled }, set: { v in
                    if v { setPersonalization(true) } else { confirmDisablePersonalization = true }
                }))
                .disabled(personalizationBusy)
                Button("Borrar historial de escucha") { confirmDeleteHistory = true }
                    .disabled(personalizationBusy || !enabled)
                if !available {
                    Text("La IA no está disponible ahora mismo.")
                        .font(.footnote).foregroundStyle(.orange)
                }
            }
        } header: {
            Text("Música para ti")
        } footer: {
            Text("Las escuchas alimentan «Para ti», las radios y DJ Lua. Se guardan 90 días y solo las usa tu cuenta. Los títulos y artistas se envían al proveedor de IA para preparar las selecciones.")
        }
    }

    private func setPersonalization(_ enabled: Bool) {
        personalizationBusy = true
        Task {
            defer { personalizationBusy = false }
            do {
                try await API.shared.setPersonalization(enabled: enabled)
                if !enabled { ListeningHistory.shared.discard(account: Settings.shared.profileKey) }
                personalization = try? await API.shared.personalization()
                Toast.shared.show(enabled ? "«Música para ti» activada" : "«Música para ti» desactivada", symbol: "checkmark")
            } catch {
                Toast.shared.show(error.localizedDescription, symbol: "exclamationmark.triangle")
                personalization = try? await API.shared.personalization()
            }
        }
    }

    private func deleteHistory() {
        personalizationBusy = true
        Task {
            defer { personalizationBusy = false }
            do {
                try await API.shared.deleteHistory()
                ListeningHistory.shared.discard(account: Settings.shared.profileKey)
                Toast.shared.show("Historial borrado", symbol: "checkmark")
            } catch {
                Toast.shared.show(error.localizedDescription, symbol: "exclamationmark.triangle")
            }
        }
    }

    private func switchServer(_ item: DirectoryServer) {
        guard !switching else { return }
        switching = true; switchError = nil
        Task { @MainActor in
            defer { switching = false }
            do {
                let user = try await API.shared.switchServer(item) {
                    PlayerModel.shared.stop(keepQueue: true)
                    LibraryStore.shared.signedOut()
                }
                Settings.shared.signedIn(user)
                PlayerModel.shared.restoreState()
                router.resetNavigation()
                router.showAccount = false
                await LibraryStore.shared.sync()
            } catch { switchError = "No se pudo cambiar de servidor. Sigues en " + profile.name + "." }
        }
    }

    /// `POST /auth/logout` revoca la sesión en el servidor; solo entonces se borra todo lo de la cuenta.
    private func logout() {
        Task {
            do { try await API.shared.logout(); finishLogout() } catch { logoutFailed = true }
        }
    }
    private func finishLogout() {
        PlayerModel.shared.stop()
        LibraryStore.shared.signedOut()
        Settings.shared.username = ""; Settings.shared.userId = ""
        dismiss(); router.sessionExpired = true
    }

    private func refreshCache() {
        cacheMB = URLCache.shared.currentDiskUsage >> 20; motionMB = MotionCache.sizeMB(); catalogMB = API.shared.diskCacheMB(); songsMB = SongCache.shared.sizeMB()
    }
}

/// Registro de eventos de reproducción (diagnóstico de saltos de pista inesperados).
struct PlaybackLogView: View {
    private let log = PlaybackLog.shared
    private var report: String {
        "Duomusic \(UpdateChecker.currentVersion) (\(UpdateChecker.currentBuild)) · iOS \(UIDevice.current.systemVersion) · \(UIDevice.current.model)\n\n" + log.text
    }
    var body: some View {
        List {
            if log.lines.isEmpty { Text("Aún no hay eventos.").foregroundStyle(.secondary) }
            ForEach(Array(log.lines.enumerated().reversed()), id: \.offset) { _, l in
                Text(l).font(.system(.footnote, design: .monospaced))
                    .foregroundStyle(l.contains("⚠︎") ? Color.orange : .primary)
            }
        }
        .navigationTitle("Registro")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    ShareLink(item: report) { Label("Enviar registro", systemImage: "square.and.arrow.up") }
                    Button("Copiar", systemImage: "doc.on.doc") { UIPasteboard.general.string = report; Toast.shared.show("Registro copiado", symbol: "checkmark") }
                    Button("Borrar", systemImage: "trash", role: .destructive) { log.clear() }
                } label: { Image(systemName: "ellipsis") }
            }
        }
    }
}
