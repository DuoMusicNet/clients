// Foundation test, transport fully local. No device, keychain, DNS or account is used.
import Foundation

private final class FakeMusic: URLProtocol, @unchecked Sendable {
    static let payload = Data(repeating: 91, count: 4 * 1024 * 1024 + 128)
    private static let lock = NSLock()
    private static var ranges: [String] = []
    static var requests: [String] { lock.withLock { ranges } }
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let url = request.url!
        precondition(url.host == "music.invalid" && url.query!.contains("download=1")
                      && url.query!.contains("quality=320") && url.query!.contains("format=mp4"))
        let range = request.value(forHTTPHeaderField: "Range") ?? ""
        let hold = Self.lock.withLock {
            Self.ranges.append(range)
            return Self.ranges.count == 2
        }
        let lower = range.hasPrefix("bytes=0-") ? 0 : 4 * 1024 * 1024
        let end = lower == 0 ? 4 * 1024 * 1024 : Self.payload.count
        if lower != 0 { precondition(request.value(forHTTPHeaderField: "If-Range") == "\"v1\"") }
        // Leave the second range outstanding so the test can pause the actual
        // URLSession task, relaunch the library and reuse the first 4 MiB.
        if hold { return }
        let headers = ["Content-Type":"audio/mpeg", "Content-Length":"\(end-lower)", "ETag":"\"v1\"",
                       "Content-Range":"bytes \(lower)-\(end-1)/\(Self.payload.count)"]
        let result = HTTPURLResponse(url: url, statusCode: 206, httpVersion: "HTTP/1.1", headerFields: headers)!
        client?.urlProtocol(self, didReceive: result, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Self.payload.subdata(in: lower..<end))
        client?.urlProtocolDidFinishLoading(self)
    }
}

@main
struct OfflineCopiesTests {
    private final class FakeSlow: URLProtocol, @unchecked Sendable {
        private static let lock = NSLock()
        private static var active = 0, peak = 0
        static var maxActive: Int { lock.withLock { peak } }
        static func reset() { lock.withLock { active = 0; peak = 0 } }
        override class func canInit(with request: URLRequest) -> Bool { true }
        override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
        override func stopLoading() {}
        override func startLoading() {
            let url = request.url!
            Self.lock.withLock { Self.active += 1; if Self.active > Self.peak { Self.peak = Self.active } }
            let payload = Data(repeating: 7, count: 8 * 1024)
            DispatchQueue.global().asyncAfter(deadline: .now() + 0.25) { [weak self] in
                guard let self else { return }
                Self.lock.withLock { Self.active -= 1 }
                let headers = ["Content-Type":"audio/mpeg", "Content-Length":"\(payload.count)", "ETag":"\"slow\"",
                               "X-Audio-Codec":"mp3", "X-Audio-Bitrate":"128"]
                let result = HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: headers)!
                self.client?.urlProtocol(self, didReceive: result, cacheStoragePolicy: .notAllowed)
                self.client?.urlProtocol(self, didLoad: payload)
                self.client?.urlProtocolDidFinishLoading(self)
            }
        }
    }

    @MainActor static func main() async throws {
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: tmp) }
        let profile = MusicProfile(origin: "https://music.invalid", serverId: "a", standalone: true, downloads: true)
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [FakeMusic.self]
        let client = URLSession(configuration: config)
        defer { client.invalidateAndCancel() }
        let library = OfflineCopies(base: tmp, maxConcurrent: 1)
        library.attach(profile, user: "alex", client: client)
        precondition(library.enabled)
        let legacyList = Data(#"[{"id":"amazon:sp_x","title":"This Is","ids":["amazon:a"],"quality":"original"}]"#.utf8)
        let old = try JSONDecoder().decode([OfflineList].self, from: legacyList)
        precondition(old.count == 1 && old[0].cover == nil && old[0].title == "This Is")
        library.quality = "320"
        precondition(library.quality == "320")
        let dataSources = Data(#"{"items":{"local":{"name":"Local","id":"local","available":true,"capabilities":{"download":true}},"radio":{"name":"Radio","id":"radio","available":true,"capabilities":{"audio":true}},"album":{"name":"Album","id":"album","available":true,"capabilities":{"download":true}}}}"#.utf8)
        let sources = try JSONDecoder().decode(MusicSources.self, from: dataSources)
        library.inventory(sources, account:profile.key(for:"maria"))
        precondition(!library.canDownload("album:track"))
        library.inventory(sources, account:profile.key(for:"alex"))
        precondition(library.canDownload("album:track") && !library.canDownload("radio:song"))
        let t = Track(id:"local:prueba", title:"Prueba")
        precondition(library.enqueue([t,t,Track(id:"radio:song",title:"Radio")]) == 1)
        precondition(library.rows.first?.quality == "320")
        for _ in 0..<120 {
            if FakeMusic.requests.count == 2 { break }
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        precondition(FakeMusic.requests.count == 2)
        let extra = Track(id:"local:otra", title:"Otra")
        precondition(library.enqueue([extra]) == 1)
        library.pauseAll()
        precondition(library.rows.allSatisfy { $0.phase == .paused })
        let owner = profile.key(for:"alex")
        precondition(library.local(t.id, account:owner) == nil)
        library.reset()
        library.attach(profile,user:"alex",client:client)
        precondition(library.rows.first?.phase == .paused && library.rows.first?.bytes == 4194304)
        library.remove([extra.id])
        library.retryPending()
        for _ in 0..<120 {
            if library.rows.first?.phase == .ready || library.rows.first?.phase == .failed { break }
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        guard let item = library.local(t.id, account: owner) else {
            throw NSError(domain:library.rows.first?.problem ?? "No local audio",code:1)
        }
        let data = try Data(contentsOf: item.file)
        precondition(data == FakeMusic.payload && FakeMusic.requests.count == 3)
        precondition(FakeMusic.requests[1] == FakeMusic.requests[2])
        library.pin("uTest",title:"Viaje",tracks:[t],cover:"https://music.invalid/cover.jpg")
        precondition(library.ready(library.lists[0])==[t])
        precondition(library.lists[0].cover == "https://music.invalid/cover.jpg" && library.lists[0].quality == "320")
        precondition(!library.background)
        library.allowBackground(true)
        precondition(library.background)
        library.pin("uTest",title:"Viaje",tracks:[t,extra],manual:false)
        precondition(library.rows.last?.automatic==true)
        library.interruptAutomatic()
        precondition(library.rows.last?.phase == .paused)
        library.reset()
        library.attach(profile,user:"alex",client:client)
        precondition(library.background && library.rows.last?.automatic==true)
        library.continueAutomatic(account:"otro")
        precondition(library.rows.last?.phase == .paused)
        library.continueAutomatic(account:owner)
        precondition(library.rows.last?.phase == .running)
        library.pause(extra.id)
        library.continueAutomatic(account:owner)
        precondition(library.rows.last?.phase == .paused && library.rows.last?.automatic != true)
        library.remove([extra.id])
        library.pin("uTest",title:"Viaje",tracks:[t,extra],manual:false)
        precondition(library.rows.count==1)
        library.confirmClear = true
        library.attach(profile,user:"maria",client:client)
        precondition(!library.confirmClear && library.lists.isEmpty && !library.background)
        precondition(library.rows.isEmpty && library.local(t.id,account:owner) == nil)
        var denied=profile
        denied.access.download = false
        library.attach(denied,user:"alex",client:client)
        precondition(!library.enabled && library.enqueue([t]) == 0)
        library.attach(profile,user:"alex",client:client)
        precondition(library.rows.first?.phase == .ready)
        precondition(library.lists.count==1 && library.ready(library.lists[0])==[t])
        library.unpin("uTest")
        precondition(library.lists.isEmpty && !library.background)
        library.remove([t.id])
        precondition(library.rows.isEmpty && !FileManager.default.fileExists(atPath:item.file.path))
        // Por defecto se descargan 3 pistas a la vez.
        let tmp2 = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: tmp2) }
        let config2 = URLSessionConfiguration.ephemeral
        config2.protocolClasses = [FakeSlow.self]
        let client2 = URLSession(configuration: config2)
        defer { client2.invalidateAndCancel() }
        FakeSlow.reset()
        let parallel = OfflineCopies(base: tmp2)
        parallel.attach(profile, user: "alex", client: client2)
        parallel.inventory(sources, account: profile.key(for: "alex"))
        let batch = (1...5).map { Track(id: "local:p\($0)", title: "Pista \($0)") }
        precondition(parallel.enqueue(batch) == 5)
        for _ in 0..<200 {
            if parallel.rows.allSatisfy({ $0.phase == .ready }) { break }
            try await Task.sleep(nanoseconds: 25_000_000)
        }
        precondition(parallel.rows.allSatisfy { $0.phase == .ready })
        precondition(FakeSlow.maxActive == 3)
        print("OK · pause after 4 MiB, restart, If-Range resume, atomic copy, module opt-in, user permissions, removal and 3 parallel downloads")
    }
}
