import SwiftUI

@main
struct DuoMusicApp: App {
    init() {
        #if DEBUG
        setvbuf(stdout, nil, _IOLBF, 0)      // antes de cualquier salida: que las trazas lleguen al fichero aunque la app se cierre
        #endif
        // Caché HTTP de las carátulas (las descargas de `ImageStore` van por URLSession.shared)
        URLCache.shared = URLCache(memoryCapacity: 16 << 20, diskCapacity: 200 << 20)
        PlaylistProcessing.register()
        _ = NetworkMonitor.shared
        _ = PlayerModel.shared
        ConnectRemote.shared.start()
        API.shared.prewarmStale()
        CrashWatch.shared.start()
        #if DEBUG
        DebugHarness.start()
        #endif
        // Arranque rápido: se calientan caché de disco y carátulas del inicio mientras se dibuja la interfaz, y en paralelo
        // se piden los datos frescos.
        Task.detached(priority: .userInitiated) {
            if let f = API.shared.featuredStale() {
                ImageWarmer.warm(f.albums.items.map(\.coverUrl) + f.artists.items.map(\.imageUrl) + (f.followed?.items.map(\.coverUrl) ?? []))
            }
            guard API.shared.hasSession else { return }
            async let f = try? await API.shared.featured()
            async let p = try? await API.shared.dailyPools()
            _ = await (f, p)
        }
    }

    var body: some Scene {
        WindowGroup { RootView().environment(Router.shared) }
    }
}
