import SwiftUI

struct DirectoryLogin: View {
    let onLogged: () -> Void
    @Binding var busy: Bool
    @State private var issuer = DirectorySession.load()?.issuer ?? "https://api.duomusic.net"
    @State private var connected = DirectorySession.load() != nil
    @State private var approval: DeviceApproval?
    @State private var servers: [DirectoryServer]?
    @State private var message: String?

    var body: some View {
        VStack(spacing: 16) {
            if connected {
                Text("Mis servidores").font(.title2.bold())
                Text(issuer).foregroundStyle(.secondary)
                if servers?.isEmpty == true { Text("Acepta una invitación en tu cuenta para añadir un servidor.") }
                ForEach(servers ?? []) { server in
                    Button {
                        run {
                            let user = try await API.shared.open(server)
                            Settings.shared.signedIn(user)
                            onLogged()
                        }
                    } label: {
                        VStack(alignment: .leading, spacing: 5) {
                            Text(server.name).font(.headline)
                            Text(server.label).font(.caption).foregroundStyle(.secondary)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.vertical, 6)
                    }.buttonStyle(.bordered).disabled(server.relayRequired == true)
                }
                Button("Actualizar") { run { try await refresh() } }
                if let url = URL(string: issuer + "/") { Link("Gestionar invitaciones", destination: url) }
                Button("Cerrar cuenta general", role: .destructive) {
                    run { await MusicDirectory.forget(); connected = false; servers = nil }
                }
            } else if let approval {
                Text("Comprueba el código en \(issuer)")
                Text(approval.userCode).font(.title2.monospaced().bold()).textSelection(.enabled)
                if let url = URL(string: issuer + "/#device=" + approval.userCode) {
                    Link("Autorizar en el navegador", destination: url).buttonStyle(.borderedProminent)
                }
                Button("Cancelar") { self.approval = nil }
            } else {
                Text("Autoriza DuoMusic en el navegador para ver tus servidores.")
                TextField("Servicio de cuentas HTTPS", text: $issuer)
                    .keyboardType(.URL).textContentType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                    .padding(.horizontal, 18).frame(height: 54)
                    .background(Color.fill1, in: RoundedRectangle(cornerRadius: 14))
                Button("Obtener código") {
                    guard let origin = MusicProfile.normalize(issuer) else { message = "Escribe el origen HTTPS de tu cuenta."; return }
                    issuer = origin
                    run { approval = try await MusicDirectory.begin(origin) }
                }.buttonStyle(.borderedProminent).disabled(issuer.isEmpty)
            }
            if busy { ProgressView() }
            if let message { Text(message).font(.footnote).foregroundStyle(.red) }
        }
        .disabled(busy)
        .task {
            if connected && servers == nil { run { try await refresh() } }
        }
        .task(id: approval?.userCode) {
            guard let code = approval else { return }
            do {
                try await MusicDirectory.authorize(issuer, approval: code)
                connected = true
                approval = nil
                run { try await refresh() }
            } catch is CancellationError { return }
            catch {
                if !Task.isCancelled { message = error.localizedDescription; approval = nil }
            }
        }
    }

    private func refresh() async throws {
        servers = try await MusicDirectory.servers()
    }

    private func run(_ action: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true; message = nil
        Task { @MainActor in
            defer { busy = false }
            do { try await action() }
            catch {
                message = error.localizedDescription
                if DirectorySession.load() == nil { connected = false; servers = nil }
            }
        }
    }
}
