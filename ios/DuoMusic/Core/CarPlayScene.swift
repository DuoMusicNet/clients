#if PRIVATE_CARPLAY && canImport(CarPlay)
import CarPlay
import UIKit

/// Enabled only by the optional CarPlay project, with an authorized audio profile.
@MainActor
final class CarPlayScene:NSObject,CPTemplateApplicationSceneDelegate {
    private weak var screen:CPInterfaceController?
    private var root:CPListTemplate?
    private var loading:Task<Void,Never>?
    private var observer:Task<Void,Never>?
    private var profile=""

    func templateApplicationScene(_ templateApplicationScene:CPTemplateApplicationScene,
                                  didConnect interfaceController:CPInterfaceController){
        screen=interfaceController
        let home=CPListTemplate(title:"DuoMusic",sections:[])
        root=home
        interfaceController.setRootTemplate(home,animated:false,completion:nil)
        refresh()
        observer=Task{[weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for:.seconds(2))
                guard !Task.isCancelled,let self else{return}
                if self.profile != self.currentKey {
                    self.screen?.popToRootTemplate(animated:false,completion:nil)
                    self.refresh()
                }
            }
        }
    }
    private var currentKey:String {
        API.shared.hasSession && API.shared.profile.standalone ? Settings.shared.profileKey : ""
    }
    private func refresh(){
        loading?.cancel()
        profile=currentKey
        guard !profile.isEmpty else{
            root?.updateSections([CPListSection(items:[CPListItem(text:"Entra en DuoMusic en el iPhone",detailText:nil)])])
            return
        }
        let key=profile
        let refresh=CPListItem(text:"Actualizar biblioteca",detailText:API.shared.profile.name)
        refresh.handler={ [weak self] _,done in self?.refresh();done() }
        var entries=[CPListItem]()
        let saved=OfflineCopies.shared
        saved.attach(API.shared.profile,user:Settings.shared.userId,client:API.shared.session)
        if saved.enabled {
            let songs=saved.rows.filter{$0.phase == .ready}.map(\.track)
            if !songs.isEmpty {entries.append(folder("Descargas",key:key){songs})}
        }
        root?.updateSections([CPListSection(items:entries+[refresh])])
        loading=Task{[weak self] in
            guard let doc=try? await API.shared.library(rev:nil,catalogRev:nil),
                  !Task.isCancelled,let self,self.currentKey==key else{return}
            if !doc.favorites.isEmpty{
                entries.insert(self.folder("Favoritos",key:key){doc.favorites.map(\.track)},at:0)
            }
            for list in doc.playlists.prefix(30){
                entries.append(self.folder(list.name,key:key){
                    let detail=try await API.shared.libraryPlaylist(list.id)
                    return detail.playlist.tracks.map(\.track)
                })
            }
            self.root?.updateSections([CPListSection(items:entries+[refresh])])
        }
    }
    private func folder(_ title:String,key:String,load:@escaping @MainActor () async throws->[Track])->CPListItem{
        let item=CPListItem(text:title,detailText:nil)
        item.accessoryType = .disclosureIndicator
        item.handler={ [weak self] _,done in
            Task { @MainActor in
                defer {done()}
                guard let self, self.currentKey==key,let songs=try? await load(),self.currentKey==key else{return}
                let rows=songs.indices.prefix(80).map{i -> CPListItem in
                    let row=CPListItem(text:songs[i].title,detailText:songs[i].artist)
                    row.handler={ [weak self] _,finished in
                        defer{finished()}
                        guard let self,self.currentKey==key else{return}
                        PlayerModel.shared.play(songs,at:i,from:title)
                        if JamSession.shared.room?.audible != false {
                            self.screen?.pushTemplate(CPNowPlayingTemplate.shared,animated:true,completion:nil)
                        }
                    }
                    return row
                }
                let list=CPListTemplate(title:title,sections:[CPListSection(items:rows)])
                self.screen?.pushTemplate(list,animated:true,completion:nil)
            }
        }
        return item
    }
    func templateApplicationScene(_ templateApplicationScene:CPTemplateApplicationScene,
                                  didDisconnectInterfaceController interfaceController:CPInterfaceController){
        observer?.cancel();loading?.cancel();root=nil;screen=nil
    }
}
#endif
