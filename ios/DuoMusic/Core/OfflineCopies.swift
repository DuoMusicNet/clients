import Foundation
import CryptoKit
import Observation

/// An individual download commits its metadata only after the media file has
/// been validated. Files never share the bounded automatic playback cache.
struct OfflineCopy: Codable, Identifiable {
    enum Phase: String, Codable { case queued, running, paused, ready, failed }
    var id: String { track.id }
    var track: Track
    var quality: String
    var phase: Phase = .queued
    var bytes: Int64 = 0
    var total: Int64 = 0
    var validator: String?
    var suffix = "m4a"
    var codec = ""
    var bitrate = 0
    var problem: String?
    // nil for pre-1.12 manifests and manually requested copies.
    var automatic: Bool?
}

struct OfflineList:Codable,Identifiable,Equatable {
    let id:String
    let title:String
    let ids:[String]
    var quality:String
    var cover:String?

    init(id: String, title: String, ids: [String], quality: String, cover: String? = nil) {
        self.id = id; self.title = title; self.ids = ids; self.quality = quality; self.cover = cover
    }
}
@MainActor @Observable
final class OfflineCopies {
    static let shared = OfflineCopies()
    private(set) var rows: [OfflineCopy] = []
    private(set) var lists:[OfflineList] = []
    private(set) var background=false
    private var preference:URL {directory.appendingPathComponent("background.enabled")}
    func allowBackground(_ requested:Bool){
        guard enabled, !owner.isEmpty else{return}
        let value=requested && !lists.isEmpty
        do {
            if value {try Data([1]).write(to:preference,options:.atomic)}
            else if FileManager.default.fileExists(atPath:preference.path) {
                try FileManager.default.removeItem(at:preference)
            }
        } catch {issue="No se ha podido guardar la preferencia de sincronización.";return}
        background=value
        if !value {interruptAutomatic(disable:true)}
        #if os(iOS)
        PlaylistProcessing.update()
        #endif
    }
    private var listIndex:URL {directory.appendingPathComponent("playlists.json")}
    private func persistLists(){
        guard enabled,!owner.isEmpty else {return}
        do {try JSONEncoder().encode(lists).write(to:listIndex,options:.atomic)}
        catch {issue="No se han podido guardar las playlists de este perfil."}
    }
    func ready(_ group:OfflineList)->[Track] {
        let map=Dictionary(rows.filter{$0.phase == .ready}.map{($0.id,$0.track)},uniquingKeysWith:{a,_ in a})
        return group.ids.compactMap{map[$0]}
    }
    func unpin(_ id:String?=nil) {
        lists.removeAll{id==nil || $0.id==id}
        persistLists()
        if lists.isEmpty && background {allowBackground(false)}
    }
    func pin(_ id:String,title:String,tracks:[Track],manual:Bool=true,cover:String?=nil){
        guard enabled,!owner.isEmpty else{return}
        let current=lists.first{$0.id==id}
        let desired=tracks.filter{canDownload($0.id)}
        let chosen = manual ? quality : (current?.quality ?? quality)
        let entry=OfflineList(id:id,title:title,ids:desired.map{$0.id},quality:normalizedQuality(chosen),
                              cover: cover?.isEmpty == false ? cover : (current?.cover ?? desired.first?.coverUrl))
        if let i=lists.firstIndex(where:{$0.id==id}){lists[i]=entry}else{lists.append(entry)}
        persistLists()
        let previous=Set(current?.ids ?? [])
        enqueue(desired.filter{manual || !previous.contains($0.id)},automatic:background && !manual,quality:entry.quality)
    }
    private func normalizedQuality(_ requested: String) -> String {
        canConvert && ["128","192","320"].contains(requested) ? requested : "original"
    }
    private(set) var enabled = false
    private(set) var canConvert = false
    /// Calidad para las nuevas descargas (y para las pendientes si cambia). Se recuerda entre aperturas.
    var quality = UserDefaults.standard.string(forKey: "offlineQuality") ?? "original" {
        didSet {
            guard quality != oldValue else { return }
            UserDefaults.standard.set(quality, forKey: "offlineQuality")
            applyQualityChange()
        }
    }
    // Discard any outstanding confirmation when changing sessions, even if
    // the downloads screen is still in the navigation stack.
    var confirmClear = false
    var issue: String?
    private var downloadable: Set<String>?
    private(set) var space: Int64?
    @ObservationIgnored private var serial = 0
    private struct Worker { let token: UUID; let task: Task<Void, Never> }
    @ObservationIgnored private var workers: [String: Worker] = [:]
    private let maxConcurrent: Int
    @ObservationIgnored private var client: URLSession?
    @ObservationIgnored private var owner = ""
    @ObservationIgnored private var profile = MusicProfile()
    @ObservationIgnored private let base: URL
    private var directory: URL { base.appendingPathComponent(owner, isDirectory: true) }
    private var index: URL { directory.appendingPathComponent("tracks.json") }

    init(base: URL? = nil, maxConcurrent: Int = 3) {
        self.base = base ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("OfflineAudio", isDirectory: true)
        self.maxConcurrent = max(1, maxConcurrent)
    }

    private func url(_ id: String, _ ext: String) -> URL {
        let safe = SHA256.hash(data: Data(id.utf8)).map { String(format: "%02x", $0) }.joined()
        let suffix = ["part", "mp3", "mp4", "m4a", "aac", "wav", "flac", "aiff", "ogg", "opus"].contains(ext) ? ext : "media"
        return directory.appendingPathComponent(safe).appendingPathExtension(suffix)
    }
    private func length(_ file: URL) -> Int64 {
        Int64((try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
    }
    func reset() {
        #if os(iOS)
        if background { PlaylistProcessing.cancel() }
        #endif
        background=false
        serial += 1
        for w in workers.values { w.task.cancel() }
        workers.removeAll()
        owner = ""
        client = nil
        rows = []
        lists = []
        enabled = false
        confirmClear = false
        issue = nil
        downloadable = nil
        space = nil
    }

    /// La calidad elegida se aplica a las listas sincronizadas y a lo que aún no está descargado: lo pendiente se
    /// vuelve a encolar con la nueva calidad (lo ya descargado se conserva hasta quitarlo).
    private func applyQualityChange() {
        guard enabled, !owner.isEmpty else { return }
        let q = normalizedQuality(quality)
        var listsChanged = false
        for i in lists.indices where lists[i].quality != q {
            lists[i].quality = q
            listsChanged = true
        }
        if listsChanged { persistLists() }
        guard canConvert else { return }
        var rowsChanged = false
        for i in rows.indices where rows[i].phase != .ready && rows[i].quality != q {
            let id = rows[i].id
            cancelWorker(id)
            rows[i].quality = q
            rows[i].bytes = 0; rows[i].total = 0; rows[i].validator = nil
            rows[i].problem = nil
            rows[i].phase = .queued
            rows[i].automatic = nil        // la elección manual manda aunque estuviera esperando red sin límite
            rowsChanged = true
        }
        if rowsChanged { save(); start() }
    }
    func attach(_ selected: MusicProfile, user: String, client: URLSession) {
        let key = selected.key(for: user)
        guard !key.isEmpty, selected.standalone, selected.downloads == true,
              selected.access.download ?? (selected.issuer == nil) else { reset(); return }
        if owner == key, self.client === client, profile == selected { return }
        reset()
        profile = selected
        self.client = client
        canConvert = selected.access.transcode != false
        owner = key
        enabled = true
        do {
            var dir = directory
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            var options = URLResourceValues()
            options.isExcludedFromBackup = true
            try dir.setResourceValues(options)
            refreshSpace()
            if let data=try? Data(contentsOf:listIndex),let groups=try? JSONDecoder().decode([OfflineList].self,from:data){
                var seen=Set<String>()
                lists=groups.filter{!$0.id.isEmpty && seen.insert($0.id).inserted}
                if canConvert {
                    // La calidad de descarga es una preferencia del dispositivo: manda sobre listas guardadas con otra.
                    let q = normalizedQuality(quality)
                    var changed = false
                    for i in lists.indices where lists[i].quality != q { lists[i].quality = q; changed = true }
                    if changed { persistLists() }
                }
            }
            background = !lists.isEmpty && (try? Data(contentsOf:preference)) == Data([1])
            #if os(iOS)
            if background { PlaylistProcessing.update() }
            #endif
            guard FileManager.default.fileExists(atPath: index.path) else { return }
            let saved = try JSONDecoder().decode([OfflineCopy].self, from: Data(contentsOf: index))
            var known = Set<String>()
            let preferred = canConvert ? normalizedQuality(quality) : "original"
            for var item in saved where permits(item.id) && known.insert(item.id).inserted {
                if item.phase == .ready {
                    if length(url(item.id, item.suffix)) != item.bytes || item.bytes == 0 {
                        item.phase = .failed
                        item.problem = "Copia incompleta"
                    }
                } else if canConvert && item.quality != preferred {
                    // La calidad configurada cambió desde la última vez: lo pendiente se rehará con la nueva.
                    item.quality = preferred
                    item.phase = .paused
                    item.bytes = 0; item.total = 0; item.validator = nil; item.problem = nil
                } else {
                    item.phase = .paused
                    item.bytes = length(url(item.id, "part"))
                }
                rows.append(item)
            }
        } catch {
            enabled = false
            issue = "No se pudo leer la carpeta de descargas."
        }
    }

    private func permits(_ id: String) -> Bool {
        guard enabled, let source = id.split(separator: ":").first, id.contains(":"), !id.contains("/") else { return false }
        return profile.access.sources?.contains(String(source)) ?? true
    }
    func inventory(_ sources: MusicSources, account: String) {
        guard enabled, account == owner else { return }
        downloadable = sources.downloadable
    }
    func canDownload(_ id: String) -> Bool {
        guard permits(id), let source = id.split(separator: ":").first else { return false }
        return downloadable?.contains(String(source)) ?? (source == "local")
    }
    private func refreshSpace() {
        let values = try? directory.resourceValues(forKeys: [.volumeAvailableCapacityKey])
        space = values?.volumeAvailableCapacity.map(Int64.init)
    }
    private func persist() throws {
        try JSONEncoder().encode(rows).write(to: index, options: .atomic)
    }
    private func save() {
        do { try persist() } catch { issue = "No hay espacio para guardar las descargas." }
    }
    func local(_ id: String, account: String) -> (file: URL, info: StreamInfo)? {
        guard account == owner, permits(id), let item = rows.first(where: { $0.id == id && $0.phase == .ready }) else { return nil }
        let file = url(id, item.suffix)
        guard item.bytes > 0, length(file) == item.bytes else { return nil }
        return (file, StreamInfo(codec: item.codec.isEmpty ? item.suffix : item.codec, bitrate: item.bitrate, atmos: false))
    }
    @discardableResult
    func enqueue(_ tracks: [Track], automatic:Bool=false, quality requested: String? = nil) -> Int {
        var known = Set(rows.map(\.id))
        let q = normalizedQuality(requested ?? quality)
        let old = rows.count
        for t in tracks where canDownload(t.id) && known.insert(t.id).inserted {
            rows.append(OfflineCopy(track: t, quality: q,automatic:automatic ? true : nil))
        }
        let added = rows.count - old
        if added > 0 { save(); start() }
        return added
    }
    func pause(_ id: String) {
        guard let i = rows.firstIndex(where: { $0.id == id && [.queued,.running].contains($0.phase) }) else { return }
        rows[i].phase = .paused
        rows[i].automatic = nil
        cancelWorker(id)
        save(); start()
    }
    func retry(_ id: String) {
        guard let i = rows.firstIndex(where: { $0.id == id && [.paused,.failed].contains($0.phase) }) else { return }
        rows[i].phase = .queued
        rows[i].automatic = nil
        rows[i].problem = nil
        save(); start()
    }
    func pauseAll() {
        guard enabled else { return }
        for w in workers.values { w.task.cancel() }
        workers.removeAll()
        for i in rows.indices where rows[i].phase == .running || rows[i].phase == .queued {
            rows[i].phase = .paused
            rows[i].automatic = nil
        }
        save()
    }
    func retryPending() {
        guard enabled else { return }
        for i in rows.indices where rows[i].phase == .paused || rows[i].phase == .failed {
            rows[i].phase = .queued
            rows[i].automatic = nil
            rows[i].problem = nil
        }
        save()
        start()
    }
    func interruptAutomatic(disable:Bool=false){
        guard enabled else{return}
        let automaticIds = workers.keys.filter { id in rows.contains(where: { $0.id == id && $0.automatic == true }) }
        for id in automaticIds { cancelWorker(id) }
        for i in rows.indices where rows[i].automatic==true && rows[i].phase != .ready {
            rows[i].phase = .paused
            if disable {rows[i].automatic=nil}
        }
        save()
        start()
    }
    func continueAutomatic(account:String){
        guard enabled,background,owner==account else{return}
        let active=Set(lists.flatMap(\.ids))
        for i in rows.indices where rows[i].automatic==true && active.contains(rows[i].id) &&
            (rows[i].phase == .paused || rows[i].phase == .failed) && canDownload(rows[i].id) {
            rows[i].phase = .queued
            rows[i].problem=nil
        }
        save()
        start()
    }
    func waitForAutomatic(account:String) async -> Bool {
        guard account==owner && enabled && background else{return false}
        while !Task.isCancelled, account==owner, background,
              rows.contains(where:{$0.automatic==true && [.running,.queued].contains($0.phase)}) {
            do {try await Task.sleep(nanoseconds:250_000_000)} catch {return false}
        }
        return !Task.isCancelled && account==owner && background &&
            !rows.contains(where:{$0.automatic==true && $0.phase == .failed})
    }
    private func cancelWorker(_ id: String) {
        workers[id]?.task.cancel()
        workers[id] = nil
    }
    func remove(_ ids: Set<String>) {
        for id in ids { cancelWorker(id) }
        rows = rows.filter { item in
            guard ids.contains(item.id) else { return true }
            for ext in [item.suffix,"part"] {
                let path = url(item.id, ext)
                if FileManager.default.fileExists(atPath: path.path) {
                    do { try FileManager.default.removeItem(at: path) } catch { issue = "No se pudo quitar la copia."; return true }
                }
            }
            return false
        }
        refreshSpace()
        save(); start()
    }
    private func start() {
        guard enabled, let client else { return }
        while workers.count < maxConcurrent,
              let i = rows.firstIndex(where: { $0.phase == .queued && workers[$0.id] == nil }) {
            let item = rows[i]
            let id = item.id
            let ticket = serial
            let token = UUID()
            rows[i].phase = .running
            let task = Task { [weak self] in
                guard let self else { return }
                do {
                    try await self.transfer(item, client: client, ticket: ticket)
                } catch {
                    if !Task.isCancelled, ticket == self.serial,
                       let j = self.rows.firstIndex(where: { $0.id == id }) {
                        self.rows[j].phase = .failed
                        self.rows[j].problem = (error as? OfflineError)?.message ?? "Se interrumpió la descarga"
                        self.save()
                    }
                }
                guard ticket == self.serial, self.workers[id]?.token == token else { return }
                self.workers[id] = nil
                self.refreshSpace()
                self.start()
            }
            workers[id] = Worker(token: token, task: task)
        }
    }

    private struct OfflineError: Error { let message: String }
    private func transfer(_ initial: OfflineCopy, client: URLSession, ticket: Int) async throws {
        var row = initial
        let id = row.id
        let part = url(id,"part")
        guard permits(id), let encoded = id.addingPercentEncoding(withAllowedCharacters: .alphanumerics),
              var parts = URLComponents(string: profile.origin + "/api/v1/audio/" + encoded) else { throw URLError(.badURL) }
        parts.queryItems = [URLQueryItem(name:"download",value:"1"), URLQueryItem(name:"quality",value:row.quality),
            URLQueryItem(name:"format",value:row.quality == "original" ? "original" : "mp4")]
        guard let remote = parts.url, profile.accepts(remote) else { throw URLError(.badURL) }
        let block: Int64 = 4 * 1024 * 1024
        var ranged = true
        while ticket == serial {
            try Task.checkCancellation()
            var request = URLRequest(url: remote, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 300)
            if row.automatic==true {
                guard background, canDownload(id) else {throw CancellationError()}
                request.allowsCellularAccess=false
                request.allowsExpensiveNetworkAccess=false
                request.allowsConstrainedNetworkAccess=false
            }
            let offset = ranged && row.validator?.hasPrefix("\"") == true && length(part) == row.bytes && row.bytes < row.total ? row.bytes : 0
            if ranged {
                request.setValue("bytes=\(offset)-\(offset+block-1)", forHTTPHeaderField: "Range")
                if offset > 0 { request.setValue(row.validator, forHTTPHeaderField: "If-Range") }
            }
            let (temp, result) = try await client.download(for: request)
            defer { try? FileManager.default.removeItem(at: temp) }
            try Task.checkCancellation()
            guard ticket == serial, let index = rows.firstIndex(where: { $0.id == id }),
                  let http = result as? HTTPURLResponse else { throw CancellationError() }
            if http.statusCode == 416 && ranged && offset > 0 { ranged = false; continue }
            let status = http.statusCode
            if status == 403 { throw OfflineError(message: "Sin permiso de descarga") }
            if status == 404 { throw OfflineError(message: "Pista no disponible") }
            if status == 422 { throw OfflineError(message: "Esta calidad no está disponible para esta pista") }
            if status == 429 || (500...599).contains(status) { throw OfflineError(message: "El servidor no está disponible; reinténtalo") }
            guard status == 200 || status == 206 else { throw OfflineError(message: "Respuesta no válida del servidor (\(status))") }
            let ext = ["audio/mpeg":"mp3","audio/mp3":"mp3","audio/mp4":"m4a","audio/x-m4a":"m4a","video/mp4":"m4a",
                       "audio/flac":"flac","audio/x-flac":"flac","audio/aac":"aac","audio/aacp":"aac","audio/wav":"wav",
                       "audio/x-wav":"wav","audio/wave":"wav","audio/aiff":"aiff","audio/x-aiff":"aiff","audio/ogg":"ogg",
                       "application/ogg":"ogg","audio/opus":"opus"]
            let mime = (http.mimeType ?? "").split(separator: ";").first.map { $0.lowercased() } ?? ""
            guard let suffix = ext[mime] else { throw OfflineError(message:"Formato no compatible") }
            let n = length(temp)
            guard n > 0, http.expectedContentLength < 0 || http.expectedContentLength == n else { throw URLError(.badServerResponse) }
            let tag = http.value(forHTTPHeaderField:"ETag")
            if http.statusCode == 206 {
                guard ranged, let range = http.value(forHTTPHeaderField:"Content-Range"),
                      let total = Int64(range.split(separator:"/").last ?? ""),
                      range == "bytes \(offset)-\(offset+n-1)/\(total)", total >= offset+n,
                      offset == 0 || (tag == row.validator && total == row.total && suffix == row.suffix)
                else { throw URLError(.badServerResponse) }
                if offset + n < total && tag?.hasPrefix("\"") != true { ranged = false; continue }
                if offset == 0 {
                    refreshSpace()
                    if let space, total - n > space {
                        throw OfflineError(message: "Espacio insuficiente")
                    }
                }
                row.total = total
            } else if http.statusCode == 200 {
                row.total = n
            } else { throw URLError(.badServerResponse) }
            if http.statusCode == 206 && offset > 0 {
                let handle = try FileHandle(forWritingTo: part)
                defer { try? handle.close() }
                try handle.seekToEnd()
                try handle.write(contentsOf: Data(contentsOf: temp, options: .mappedIfSafe))
                try handle.synchronize()
                row.bytes = offset + n
            } else {
                try? FileManager.default.removeItem(at: part)
                try FileManager.default.moveItem(at: temp, to: part)
                row.bytes = n
            }
            row.validator = tag
            row.suffix = suffix
            row.codec = http.value(forHTTPHeaderField:"X-Audio-Codec") ?? suffix
            row.bitrate = Int(http.value(forHTTPHeaderField:"X-Audio-Bitrate") ?? "") ?? 0
            if row.bytes == row.total {
                let target = url(id,suffix)
                try? FileManager.default.removeItem(at: target)
                try FileManager.default.moveItem(at: part, to: target)
                row.phase = .ready
                row.automatic=nil
                row.validator = nil
            }
            rows[index] = row
            try persist()
            if row.phase == .ready { return }
        }
    }
}
