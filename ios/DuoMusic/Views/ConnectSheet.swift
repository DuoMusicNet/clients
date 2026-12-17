import SwiftUI

struct RemoteMiniPlayer: View {
    let now: ConnectOutput.Sample
    var body: some View {
        HStack(spacing: 10) {
            Button { ConnectOutput.shared.visible = true } label: {
                HStack(spacing: 9) {
                    Image(systemName: "hifispeaker.2.fill").foregroundStyle(Color.accentColor)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(now.title).font(.subheadline.weight(.semibold))
                        Text(now.device.name).font(.caption).foregroundStyle(Color.accentColor)
                    }
                    .lineLimit(1)
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .accessibilityHint("Abre los dispositivos conectados")
            Button { ConnectRemote.shared.control(now.playing ? "pause" : "play") } label: {
                Image(systemName: now.playing ? "pause.fill" : "play.fill").font(.title3).frame(width: 44, height: 44)
            }.disabled(ConnectOutput.shared.busy).accessibilityLabel(now.playing ? "Pausar" : "Reproducir")
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 12)
    }
}

struct ConnectSheet: View {
    private let output = ConnectOutput.shared
    private let remote = ConnectRemote.shared
    @State private var draft: Double?
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            List {
                if let sample = output.current {
                    Section {
                        VStack(alignment: .leading, spacing: 8) {
                            Text(sample.title).font(.headline)
                            Text(sample.artist).foregroundStyle(.secondary)
                            if sample.duration > 0 {
                                TimelineView(.periodic(from: .now, by: 0.5)) { _ in
                                    Slider(value: Binding(get: { draft ?? sample.progress() }, set: { draft = $0 }),
                                           in: 0...sample.duration, onEditingChanged: { editing in
                                        if !editing {
                                            if let position = draft { remote.control("seek", position: position) }
                                            draft = nil
                                        }
                                    }).accessibilityLabel("Posición")
                                }
                            }
                            HStack {
                                Spacer()
                                Button { remote.control("previous") } label: { Image(systemName: "backward.fill").frame(width: 44, height: 44) }
                                    .accessibilityLabel("Anterior")
                                Spacer()
                                Button { remote.control(sample.playing ? "pause" : "play") } label: {
                                    Image(systemName: sample.playing ? "pause.circle.fill" : "play.circle.fill")
                                        .font(.system(size: 42)).frame(width: 48, height: 48)
                                }.accessibilityLabel(sample.playing ? "Pausar" : "Reproducir")
                                Spacer()
                                Button { remote.control("next") } label: { Image(systemName: "forward.fill").frame(width: 44, height: 44) }
                                    .disabled(!sample.canNext).accessibilityLabel("Siguiente")
                                Spacer()
                            }.buttonStyle(.borderless)
                        }
                        Button { remote.choose(nil) } label: { Label("Continuar aquí", systemImage: "iphone") }
                    } header: { Text("Sonando en \(sample.device.name)") }
                }
                Section("Dispositivos conectados") {
                    ForEach(output.targets.filter { $0.id != output.current?.device.id }) { target in
                        Button { remote.choose(target.id) } label: {
                            Label(target.name, systemImage: "hifispeaker")
                        }
                    }
                    if output.targets.isEmpty { Text("Abre DuoMusic en otro dispositivo de tu cuenta.").foregroundStyle(.secondary) }
                }
            }
            .disabled(output.busy)
            .navigationTitle("Dónde suena")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Cerrar") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
    }
}
