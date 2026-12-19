#if os(iOS)
import BackgroundTasks
import Foundation

/// System-scheduled batches use the existing scoped client, which rejects
/// redirects. Checkpoints survive expiration, with no bearer in task metadata.
@MainActor
enum PlaylistProcessing {
    private static let identifier=(Bundle.main.bundleIdentifier ?? "net.duomusic.app.community")+".playlist-sync"
    private static let accountKey="offline.playlists.pending.profile"
    private static var expected:String? {UserDefaults.standard.string(forKey:accountKey)}

    static func register(){
        BGTaskScheduler.shared.register(forTaskWithIdentifier:identifier,using:.main){ task in
            guard let job=task as? BGProcessingTask else {task.setTaskCompleted(success:false);return}
            Task { @MainActor in
                let account=expected
                let work=Task { @MainActor in await refresh(account) }
                job.expirationHandler={work.cancel()}
                let ok=await work.value
                if work.isCancelled && Settings.shared.profileKey==account {
                    OfflineCopies.shared.interruptAutomatic()
                }
                job.expirationHandler=nil
                job.setTaskCompleted(success:ok && !work.isCancelled)
            }
        }
    }

    static func cancel(){
        BGTaskScheduler.shared.cancel(taskRequestWithIdentifier:identifier)
        UserDefaults.standard.removeObject(forKey:accountKey)
    }
    static func update(){
        let copies=OfflineCopies.shared
        guard copies.enabled,copies.background,!copies.lists.isEmpty,
              API.shared.hasSession,!Settings.shared.userId.isEmpty else {cancel();return}
        let account=Settings.shared.profileKey
        if expected != account {cancel()}
        UserDefaults.standard.set(account,forKey:accountKey)
        schedule()
    }
    private static func schedule(){
        let request=BGProcessingTaskRequest(identifier:identifier)
        request.requiresNetworkConnectivity=true
        request.requiresExternalPower=false
        request.earliestBeginDate=Date(timeIntervalSinceNow:6*60*60)
        do {try BGTaskScheduler.shared.submit(request)}
        catch {OfflineCopies.shared.issue="iOS no ha permitido programar la sincronización. Puedes actualizar las listas manualmente."}
    }
    private static func refresh(_ account:String?) async -> Bool {
        let api=API.shared, copies=OfflineCopies.shared
        guard let account,account==expected,account==Settings.shared.profileKey,api.hasSession else{return false}
        // Resubmit before doing any work, including when a network is metered.
        schedule()
        let live=api.session
        func current()->Bool {
            !Task.isCancelled && account==expected && account==Settings.shared.profileKey &&
                live===api.session && api.hasSession && NetworkMonitor.shared.permitsOfflineSync
        }
        guard current(), !ProcessInfo.processInfo.isLowPowerModeEnabled else{return false}
        switch await api.checkSession() {
        case .invalid:
            if live===api.session && account==expected {cancel();copies.reset()}
            return false
        case .offline: return false
        case .valid(let user):
            guard user.id==Settings.shared.userId, current() else{return false}
            copies.attach(api.profile,user:user.id,client:live)
        }
        guard copies.enabled,copies.background,!copies.lists.isEmpty else{
            if expected==account {cancel()}
            return false
        }
        guard copies.space.map({$0>64*1024*1024}) ?? false,
              let inventory=try? await api.sources(), current() else{return false}
        copies.inventory(inventory,account:account)
        var complete=true
        for list in copies.lists {
            guard current(),copies.background else{return false}
            do {
                let name:String, songs:[Track], cover:String?
                if list.id=="liked" {
                    guard let doc=try await api.library(rev:nil) else{complete=false;continue}
                    name=list.title
                    songs=doc.favorites.map(\.track)
                    cover=doc.favorites.first?.track.coverUrl
                }else if list.id.hasPrefix("u") {
                    let result=try await api.libraryPlaylist(list.id)
                    guard result.playlist.id==list.id else{complete=false;continue}
                    name=result.playlist.name
                    songs=result.playlist.tracks.map(\.track)
                    cover=list.cover ?? songs.first?.coverUrl
                }else{
                    let result=try await api.playlist(list.id, force:true)
                    name=result.title
                    songs=result.tracks
                    cover=result.coverUrl.isEmpty ? list.cover : result.coverUrl
                }
                guard current(),copies.background else{return false}
                if copies.lists.contains(list) {copies.pin(list.id,title:name,tracks:songs,manual:false,cover:cover)}
            } catch {complete=false}
        }
        guard current() else{return false}
        copies.continueAutomatic(account:account)
        let done=await copies.waitForAutomatic(account:account)
        return current() && complete && done
    }
}
#endif
