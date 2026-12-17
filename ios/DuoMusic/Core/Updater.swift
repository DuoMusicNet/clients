import Foundation
import Observation

/// Versión publicada en `duomusic.net/releases/ios.json` (copia de `ota/ios/latest.json`, que genera `ios/release.sh`).
struct IOSRelease: Decodable, Equatable {
    var version: String
    var build: Int
    var notes: String
    var page: String        // página de descargas (la app usa siempre `UpdateChecker.pageURL`)
    var size: Int?

    enum CodingKeys: String, CodingKey { case version, build, notes, page, size }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        version = c.v(.version, ""); build = c.v(.build, 0); notes = c.v(.notes, "")
        page = c.v(.page, UpdateChecker.pageURL.absoluteString); size = try? c.decodeIfPresent(Int.self, forKey: .size)
    }
}

/// Comprobación de actualizaciones. iOS no permite instalar una app por sí sola: si hay versión nueva se abre la página
/// `/ipa`, desde la que se instala (OTA con IPA firmado) o se añade la fuente a AltStore/SideStore.
@MainActor @Observable
final class UpdateChecker {
    static let shared = UpdateChecker()

    private(set) var available: IOSRelease?
    private(set) var checking = false
    private(set) var upToDate = false
    private(set) var failed = false
    var promptShown = false

    static var currentBuild: Int { Int(Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "") ?? 0 }
    #if PRIVATE_PREVIEW
    static var currentVersion: String { (Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "?") + " · pruebas" }
    static let enabled = false
    #elseif TESTFLIGHT
    /// TestFlight solo admite números en la versión: la «b» de la compilación con servidor configurable se añade aquí.
    static var currentVersion: String { (Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "?") + "b" }
    /// Las actualizaciones llegan por TestFlight: no se consulta la versión publicada en la web.
    static let enabled = false
    #else
    static var currentVersion: String { Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "?" }
    static let enabled = true
    #endif
    nonisolated static let pageURL = URL(string: "https://duomusic.net/downloads#ios")!
    private static let releaseURL = URL(string: "https://duomusic.net/releases/ios.json")!

    func check(silent: Bool) async {
        guard API.shared.profile.hosted, Self.enabled, !checking else { return }
        checking = true; failed = false; upToDate = false
        defer { checking = false }
        var req = URLRequest(url: Self.releaseURL); req.cachePolicy = .reloadIgnoringLocalCacheData
        do {
            let (data, resp) = try await URLSession.shared.data(for: req)
            guard (resp as? HTTPURLResponse)?.statusCode == 200 else { failed = !silent; return }
            let r = try JSONDecoder().decode(IOSRelease.self, from: data)
            if r.build > Self.currentBuild { available = r } else { available = nil; upToDate = true }
        } catch { failed = !silent }
    }
}
