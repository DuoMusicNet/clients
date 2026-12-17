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

/// Pantalla de acceso: sobria, como la bienvenida de Apple Music (icono, nombre, campos y botón rojo).
struct LoginView: View {
    let onLogged: () -> Void
    @State private var user = ""
    @State private var pass = ""
    @State private var server = UserDefaults.standard.string(forKey: "lastDirectServer") ?? API.apiOrigin
    @State private var online = DirectorySession.load() != nil
    @State private var error: String?
    @State private var busy = false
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
                Picker("Acceso", selection: $online) {
                    Text("Servidor directo").tag(false)
                    Text("Cuenta general").tag(true)
                }
                .pickerStyle(.segmented)
                .disabled(busy)
                .onChange(of: online) { _, _ in pass = ""; error = nil }
                if online {
                    DirectoryLogin(onLogged: onLogged, busy: $busy)
                } else {
                VStack(spacing: 10) {
                    field { TextField("Servidor (https://…)", text: $server)
                        .keyboardType(.URL).textContentType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                        .focused($focus, equals: .server).submitLabel(.next).onSubmit { focus = .user } }
                    field { TextField("Usuario", text: $user)
                        .textContentType(.username).textInputAutocapitalization(.never).autocorrectionDisabled()
                        .focused($focus, equals: .user).submitLabel(.next).onSubmit { focus = .pass } }
                    field { SecureField("Contraseña", text: $pass)
                        .textContentType(.password).focused($focus, equals: .pass).submitLabel(.go).onSubmit(submit) }
                    if let error { Text(error).font(.footnote.weight(.medium)).foregroundStyle(.red).padding(.top, 2).transition(.opacity) }
                }
                .disabled(busy)
                .onChange(of: server) { _, _ in pass = "" }
                Button(action: submit) {
                    Group { if busy { ProgressView().tint(.white) } else { Text("Iniciar sesión").font(.headline) } }
                        .frame(maxWidth: .infinity).frame(height: 44)
                }
                .buttonStyle(.glassProminent).tint(.accentColor).controlSize(.large)
                .disabled(busy || user.trimmingCharacters(in: .whitespaces).isEmpty || pass.isEmpty || serverMissing)
                Text("En tu red local basta con la dirección HTTPS y tu cuenta de ese servidor.")
                    .font(.footnote).foregroundStyle(.secondary)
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

    private var serverMissing: Bool { server.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    private func submit() {
        guard !busy, !user.isEmpty, !pass.isEmpty else { return }
        guard let origin = API.normalizeOrigin(server) else { error = "Escribe la dirección HTTPS del servidor"; return }
        busy = true; error = nil; focus = nil
        Task {
            do {
                let u = try await API.shared.login(username: user.trimmingCharacters(in: .whitespaces), password: pass, origin: origin)
                Settings.shared.signedIn(u)
                onLogged()
            } catch APIError.http(let code, _) where code == 401 || code == 400 {
                error = "Usuario o contraseña incorrectos"
            } catch APIError.http(let code, _) where code == 404 || code == 405 {
                error = "Esa dirección no es un servidor de Duomusic"
            } catch let e as DirectoryError {
                error = e.localizedDescription
            } catch let e as APIError {
                error = e.localizedDescription          // 429 (espera un minuto), 410 (actualizar la app)…
            } catch is DecodingError {
                self.error = "Esa dirección no es un servidor de Duomusic"
            } catch { self.error = "No se pudo conectar con el servidor" }
            busy = false
        }
    }
}
