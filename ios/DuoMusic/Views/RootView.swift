import SwiftUI

struct RootView: View {
    @Environment(Router.self) private var router
    @Environment(\.scenePhase) private var scenePhase
    // Con sesión guardada se entra directamente (sin esperar a la red); sin ella, al login
    @State private var phase: Phase = API.shared.hasSession ? .main : .login
    enum Phase { case login, main }

    var body: some View {

        let _ = BodyCount.hit("RootView")
        ZStack {
            switch phase {
            case .login:
                LoginView {
                    PlayerModel.shared.restoreState()
                    phase = .main; router.sessionExpired = false
                    Task { await LibraryStore.shared.sync() }
                }.transition(.opacity)
            case .main:
                MainTabs().id(Settings.shared.profileKey).transition(.opacity)
                    .task(id: Settings.shared.profileKey) {
                        let library = OfflineCopies.shared, key = Settings.shared.profileKey
                        library.attach(API.shared.profile, user: Settings.shared.userId, client: API.shared.session)
                        if library.enabled, let sources = try? await API.shared.sources(), !Task.isCancelled {
                            library.inventory(sources, account: key)
                        }
                    }
            }
        }
        .animation(.easeInOut(duration: 0.3), value: phase)
        .onChange(of: phase) { _, value in
            if value == .login { OfflineCopies.shared.reset() }
        }
        #if DEBUG
        .onAppear { DebugHarness.mark("primer frame (\(phase == .main ? "principal" : "login"))") }
        #endif
        .task {
            #if DEBUG
            await DebugHarness.autoLogin()
            if DebugHarness.flag("-DebugLogout") { phase = .login; return }
            if API.shared.hasSession { phase = .main }
            #endif
            // La sesión se comprueba en segundo plano (`/auth/me`): sin red no se cierra (se sigue con la sesión guardada y el
            // espejo de esa cuenta, marcado «Sin sincronizar»)
            if phase == .main {
                switch await API.shared.checkSession() {
                case .invalid: router.sessionExpired = true
                case .valid(let u):
                    Settings.shared.signedIn(u)
                    PlayerModel.shared.restoreState()
                    await LibraryStore.shared.sync()
                case .offline:
                    PlayerModel.shared.restoreState()
                    await LibraryStore.shared.sync()
                }
            }
            #if DEBUG
            if phase == .main { await DebugHarness.run() }
            #endif
        }
        // Al volver a la app: lo que se haya cambiado desde otro dispositivo (304 si nada)
        .onChange(of: scenePhase) { _, p in if p == .active, phase == .main { Task { await LibraryStore.shared.sync() } } }
        .onChange(of: router.sessionExpired) { _, expired in
            // 401: la credencial ya no vale. El espejo se queda por si vuelve a entrar la misma cuenta (otra lo vacía)
            if expired {
                PlayerModel.shared.stop()
                if API.shared.hasSession { API.shared.forgetSession() }
                DirectorySession.remove()
                LibraryStore.shared.signedOut()
                Settings.shared.userId = ""; Settings.shared.username = ""
                router.resetNavigation()
                phase = .login
            }
        }
        .alert("¿Subir tu biblioteca a la cuenta?", isPresented: Binding(get: { phase == .main && lib.importOffer != nil }, set: { _ in })) {
            Button("Subir") { Task { await lib.acceptImport() } }
            Button("No subir", role: .cancel) { lib.declineImport() }
        } message: {
            let o = lib.importOffer
            Text("En este dispositivo hay \(o?.favorites ?? 0) favoritos y \(o?.playlists ?? 0) playlists de antes de las cuentas. ¿Añadirlos a «\(Settings.shared.username)»? Si no, se quedan guardados aquí sin usarse.")
        }
    }
    private var lib: LibraryStore { LibraryStore.shared }
}

/// Pantalla de acceso con dos pestañas: servidor propio por URL o cuenta de DuoMusic.
struct LoginView: View {
    let onLogged: () -> Void
    @State private var duomusic = false
    @State private var server = UserDefaults.standard.string(forKey: "lastDirectServer") ?? API.apiOrigin
    @State private var user = ""
    @State private var pass = ""
    @State private var error: String?
    @State private var busy = false
    @State private var showServersLink = false
    @FocusState private var focus: Field?
    enum Field { case server, user, pass }

    var body: some View {
        ScrollView {
            VStack(spacing: 28) {
                Spacer(minLength: 56)
                VStack(spacing: 14) {
                    Image("LoginLogo").resizable().scaledToFit().frame(width: 112, height: 112)
                        .clipShape(RoundedRectangle(cornerRadius: 25, style: .continuous))
                        .shadow(color: .black.opacity(0.22), radius: 18, y: 10)
                    Text("Duomusic").font(.system(size: 38, weight: .bold)).tracking(-0.6)
                    Text("Tu música, sin límites.").font(.title3).foregroundStyle(.secondary)
                }
                Picker("Acceso", selection: $duomusic) {
                    Text("Servidor").tag(false)
                    Text("DuoMusic").tag(true)
                }
                .pickerStyle(.segmented)
                .disabled(busy)
                .onChange(of: duomusic) { _, _ in pass = ""; error = nil; showServersLink = false; focus = nil }
                VStack(spacing: 10) {
                    if !duomusic {
                        field { TextField("Servidor (https://…)", text: $server)
                            .keyboardType(.URL).textContentType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                            .focused($focus, equals: .server).submitLabel(.next).onSubmit { focus = .user } }
                            .onChange(of: server) { _, _ in pass = "" }
                    }
                    field { TextField(duomusic ? "Usuario de DuoMusic" : "Usuario", text: $user)
                        .textContentType(.username).textInputAutocapitalization(.never).autocorrectionDisabled()
                        .focused($focus, equals: .user).submitLabel(.next).onSubmit { focus = .pass } }
                    field { SecureField("Contraseña", text: $pass)
                        .textContentType(.password).focused($focus, equals: .pass).submitLabel(.go).onSubmit(submit) }
                    if let error {
                        Text(error).font(.footnote.weight(.medium)).foregroundStyle(.red)
                            .multilineTextAlignment(.center).padding(.top, 2).transition(.opacity)
                    }
                }
                .disabled(busy)
                Button(action: submit) {
                    Group { if busy { ProgressView().tint(.white) } else { Text("Iniciar sesión").font(.headline) } }
                        .frame(maxWidth: .infinity).frame(height: 44)
                }
                .buttonStyle(.glassProminent).tint(.accentColor).controlSize(.large)
                .disabled(busy || user.trimmingCharacters(in: .whitespaces).isEmpty || pass.isEmpty
                          || (!duomusic && server.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty))
                if showServersLink, let url = URL(string: MusicDirectory.officialWeb + "/servers") {
                    Link("Gestionar mis servidores", destination: url).font(.subheadline.weight(.medium))
                }
                Spacer(minLength: 40)
            }
            .frame(maxWidth: 400).padding(.horizontal, 28).frame(maxWidth: .infinity)
            .animation(.snappy, value: error)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(Color(.systemBackground))
    }

    private func field<C: View>(@ViewBuilder _ content: () -> C) -> some View {
        content().padding(.horizontal, 18).frame(height: 54)
            .background(Color.fill1, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    }

    private func submit() {
        guard !busy, !user.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, !pass.isEmpty else { return }
        if duomusic { platformLogin() } else { serverLogin() }
    }

    /// Servidor propio: URL HTTPS + usuario y contraseña locales de ese servidor.
    private func serverLogin() {
        guard let origin = API.normalizeOrigin(server) else { error = "Escribe la dirección HTTPS del servidor"; return }
        busy = true; error = nil; showServersLink = false; focus = nil
        Task {
            defer { busy = false }
            do {
                let u = try await API.shared.login(username: user.trimmingCharacters(in: .whitespacesAndNewlines), password: pass, origin: origin)
                DirectorySession.remove()
                Settings.shared.signedIn(u)
                onLogged()
            } catch APIError.http(let code, _) where code == 401 || code == 400 {
                error = "Usuario o contraseña incorrectos"
            } catch APIError.http(let code, _) where code == 404 || code == 405 {
                error = "Esa dirección no es un servidor de Duomusic"
            } catch let e as DirectoryError {
                error = e.localizedDescription
            } catch let e as APIError {
                error = e.localizedDescription
            } catch is DecodingError {
                error = "Esa dirección no es un servidor de Duomusic"
            } catch is CancellationError {
            } catch let e {
                _ = e
                error = "No se pudo conectar con el servidor"
            }
        }
    }

    /// Cuenta de DuoMusic: el servicio oficial de cuentas valida usuario y contraseña y abre uno de tus servidores.
    private func platformLogin() {
        let username = user.trimmingCharacters(in: .whitespacesAndNewlines)
        busy = true; error = nil; showServersLink = false; focus = nil
        Task {
            defer { busy = false }
            do {
                try await MusicDirectory.login(username: username, password: pass)
                let list = try await MusicDirectory.memberships()
                guard !list.isEmpty else { throw DirectoryError.noServers }
                guard let server = MusicDirectory.preferredServer(from: list) else {
                    throw DirectoryError.message("Tus servidores no están accesibles ahora mismo. Inténtalo de nuevo más tarde.")
                }
                let u = try await API.shared.open(server)
                UserDefaults.standard.set(server.serverId, forKey: "lastDirectoryServerId")
                Settings.shared.signedIn(u)
                onLogged()
            } catch let e as DirectoryError {
                if case .noServers = e { showServersLink = true }
                error = e.localizedDescription
            } catch let e as APIError {
                error = e.localizedDescription
            } catch is CancellationError {
            } catch let e {
                _ = e
                error = "No se pudo conectar con DuoMusic"
            }
        }
    }
}
