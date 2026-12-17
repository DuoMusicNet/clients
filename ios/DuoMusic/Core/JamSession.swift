import Foundation
import Observation

struct JamRoom {
    struct Member:Identifiable {
        let id:String
        let username:String
        let device:String
    }
    let id:String, me:String, host:String, speaker:String, code:String?
    let together:Bool, open:Bool, playing:Bool, offline:Bool
    let members:[Member], tracks:[Track]
    let index:Int, revision:Int, epoch:Int, playlist:Int
    let anchor:Double, position:Double
    var audible:Bool { together || speaker==me }
    var owner:Bool { me==host }
    var controls:Bool { open || owner }
    var song:Track? { tracks.indices.contains(index) ? tracks[index] : nil }
    var label:String {
        if offline { return "Reconectando…" }
        if together { return "Todos a la vez" }
        if audible { return "Suena aquí" }
        return "Suena en " + (members.first(where: { $0.id == speaker })?.device ?? "otro equipo")
    }
    func target(_ now:Double) -> Double {
        let expected = position + (playing ? max(0,(now-anchor)/1000) : 0)
        return min((song?.duration ?? 0)>0 ? song!.duration : 86400, max(0,expected))
    }
}

/// The room and its invite are private to the current authenticated socket.
/// No membership credentials, listening data or group queue go to UserDefaults.
@MainActor @Observable
final class JamSession {
    static let shared = JamSession()
    private(set) var room:JamRoom?
    private(set) var online=false
    private(set) var pending=false
    var visible=false
    var error=""
    private var offset=0.0
    @ObservationIgnored private var timing=JamTiming()
    private(set) var ping:Int?
    private(set) var adjustment=JamTiming.limit(UserDefaults.standard.integer(forKey:"jam.audio.ms"))
    private var compensation:Double {room?.together==true ? Double(adjustment) : 0}
    func adjust(_ value:Int) {
        adjustment=JamTiming.limit(value)
        UserDefaults.standard.set(adjustment,forKey:"jam.audio.ms")
        correct(force:true)
    }
    @ObservationIgnored private var start:Task<Void,Never>?
    @ObservationIgnored private var beat:Task<Void,Never>?
    @ObservationIgnored private var timeout:Task<Void,Never>?
    @ObservationIgnored private var code=""
    @ObservationIgnored private var recovery:[String:Any]?
    @ObservationIgnored private var endedAt:Int?
    @ObservationIgnored private let base=Date().timeIntervalSince1970-ProcessInfo.processInfo.systemUptime
    private var local:Double { ((base+ProcessInfo.processInfo.systemUptime)*1000).rounded() }
    var position:Double { room?.target(local+offset+compensation) ?? 0 }

    func attach(delta:Double,supported:Bool) {
        online=supported;timing=JamTiming();ping=nil
        offset=delta+Date().timeIntervalSince1970*1000-local
        guard supported else { exit();return }
        if let recovery { command("rejoin",recovery) }
        else if !code.isEmpty { join(code) }
    }
    func detach(retry:Bool=false) {
        online=false
        exit(keep:retry)
    }
    private func exit(keep:Bool=false) {
        start?.cancel();beat?.cancel();timeout?.cancel()
        if room != nil {
            PlayerModel.shared.correctJamRate(1)
            PlayerModel.shared.stop()
        }
        if !keep { recovery=nil;code="" }
        room=nil;pending=false;visible=false;error="";endedAt=nil
    }
    func failure(_ text:String){
        error=text;visible=true;pending=false
    }
    func command(_ action:String,_ data:[String:Any]=[:]) {
        guard online,ConnectOutput.shared.current == nil else {
            failure("Elige este dispositivo en Connect y comprueba la conexión.");return
        }
        var body=data
        if let r=room {
            guard r.controls || ["clock","sync","append","leave","ended"].contains(action) else {return}
            body["roomId"]=r.id;body["epoch"]=r.epoch;body["playlist"]=r.playlist
        }
        body["type"]="jam";body["action"]=action
        if ["create","join","rejoin"].contains(action) {
            error="";pending=true
            timeout?.cancel()
            timeout=Task {
                try? await Task.sleep(for:.seconds(9))
                if !Task.isCancelled && pending { failure("La sala no ha respondido.") }
            }
        }
        ConnectRemote.shared.sendJam(body)
    }
    func join(_ raw:String){
        let key=raw.uppercased().filter{ !$0.isWhitespace && $0 != "-" }
        guard key.count==12 && key.allSatisfy({$0.isHexDigit}) else {failure("Introduce los 12 caracteres de la sala.");return}
        code=key;command("join",["code":key])
    }
    func create(both:Bool,empty:Bool){
        let p=PlayerModel.shared
        let first=max(0,p.pos-80)
        let tracks:[Track] = empty || p.current==nil ? [] : p.order.dropFirst(first).prefix(500).map{p.queue[$0]}
        command("create",["queue":tracks.map(ConnectRemote.shared.track),"index":tracks.isEmpty ? 0 : p.pos-first,
            "position":tracks.isEmpty ? 0 : max(0,p.livePosition),"playing":p.isPlaying && !tracks.isEmpty,
            "mode":both ? "together":"speaker","openControls":false,"repeat":p.repeatMode.rawValue])
    }
    func options(both:Bool?=nil, speaker:String?=nil, controls:Bool?=nil) {
        guard let r=room,r.owner else {return}
        command("options",["openControls":controls ?? r.open,"mode":(both ?? r.together) ? "together":"speaker","target":speaker ?? r.speaker])
    }
    func add(_ t:Track,next:Bool=false){
        command(next && room?.controls == true ? "nextUp":"append",["track":ConnectRemote.shared.track(t)])
    }
    func select(_ tracks:[Track],_ index:Int,_ shuffled:Bool)->Bool {
        guard let r=room else {return false}
        guard tracks.indices.contains(index) else {return true}
        if r.controls {
            let from=max(0,index-80)
            command("replace",["queue":tracks.dropFirst(from).prefix(500).map(ConnectRemote.shared.track),
                "index":index-from,"shuffle":shuffled])
        } else { add(tracks[index]) }
        return true
    }
    func ended(){
        guard let r=room,r.playing,r.speaker==r.me,r.epoch != endedAt else {return}
        endedAt=r.epoch
        let wait=max(0,Int(compensation))
        Task {
            if wait>0 {try? await Task.sleep(for:.milliseconds(wait))}
            if room?.id==r.id && room?.epoch==r.epoch {command("ended")}
        }
    }
    func control(_ action:String,_ fields:[String:Any]=[:])->Bool {
        guard let r=room else {return false}
        if r.controls { command(action,fields) }
        else if action=="pause" { command("leave") }
        return true
    }
    func receive(_ m:[String:Any]){
        guard online else {return}
        switch m["event"] as? String {
        case "clock":
            if let sent=m["sent"] as? Double,let server=m["serverTime"] as? Double{
                if let sample=timing.measure(sent:sent,server:server,at:local){
                    ping=sample.rtt
                    offset=sample.delta
                }
            }
        case "left":exit()
        case "error":
            if room==nil {code="";recovery=nil}
            let messages=["JAM_NOT_FOUND":"Código incorrecto o sala cerrada.","JAM_NOT_ALLOWED":"El anfitrión controla la música.",
                          "JAM_OTHER_OUTPUT":"Pasa la música a este dispositivo antes de entrar.",
                          "JAM_SOURCE":"Todos necesitan acceso a las canciones de la cola.",
                          "JAM_ALREADY_JOINED":"Tu cuenta ya participa en una Jam."]
            failure(messages[m["error"] as? String ?? ""] ?? "No se pudo completar esa acción.")
        case "room":update(m)
        default:break
        }
    }
    private func update(_ m:[String:Any]){
        guard let id=m["roomId"] as? String,let me=m["self"] as? String,let host=m["host"] as? String,
              let speaker=m["speaker"] as? String,let revision=m["revision"] as? Int,
              let epoch=m["epoch"] as? Int,let playlist=m["playlist"] as? Int,let index=m["index"] as? Int,
              let anchor=m["startAt"] as? Double,let position=m["position"] as? Double,let people=m["members"] as? [[String:Any]],
              let mode=m["mode"] as? String,["speaker","together"].contains(mode) else {return}
        let old=room
        if let old,old.id != id || old.revision>revision {return}
        let items:[Track]
        if let list=m["queue"] as? [[String:Any]] {
            guard list.count<=500 else {return}
            items=list.compactMap(ConnectRemote.shared.decodeTrack)
            guard items.count==list.count else {return}
        }else if let old,old.playlist==playlist {items=old.tracks}
        else {return}
        guard items.isEmpty || items.indices.contains(index) else {return}
        let users=people.compactMap{data->JamRoom.Member? in
            guard let id=data["id"] as? String,let username=data["username"] as? String else {return nil}
            return .init(id:id,username:username,device:data["device"] as? String ?? "DuoMusic")
        }
        let r=JamRoom(id:id,me:me,host:host,speaker:speaker,code:m["code"] as? String,
            together:mode=="together",open:m["openControls"] as? Bool==true,playing:m["playing"] as? Bool==true,
            offline:m["reconnecting"] as? Bool==true,members:users,tracks:items,
            index:index,revision:revision,epoch:epoch,playlist:playlist,anchor:anchor,position:position)
        room=r; pending=false; error="";timeout?.cancel()
        recovery=nil
        if r.owner,let secret=m["reconnect"] as? String {code="";recovery=["roomId":id,"reconnect":secret]}
        if old==nil {
            visible=true
            ConnectOutput.shared.clear()
            PlayerModel.shared.cancelPlaybackRestore()
            beat=Task {
                var count=0
                while !Task.isCancelled {
                    if count<3 || count%22==0{command("clock",["sent":Int64(local)])}
                    correct();count+=1
                    try? await Task.sleep(for:.milliseconds(450))
                }
            }
        }
        if old?.epoch != epoch || old?.index != index || old?.audible != r.audible || old?.song?.id != r.song?.id {
            apply(r)
        }
    }
    private func correct(force:Bool=false){
        guard let r=room,r.playing,r.audible,let song=r.song else{return}
        let p=PlayerModel.shared
        guard p.isPlaying,!p.isBuffering,p.current?.id==song.id else{return}
        let delta=position-p.livePosition
        if abs(delta)>(force ? 0.012 : 0.42){p.correctJamRate(1);p.seek(to:position)}
        else {p.correctJamRate(abs(delta)>0.07 ? min(1.035,max(0.965,1+delta*0.15)) : 1)}
    }
    func resume(){ if let r=room,r.playing && r.audible{apply(r)} }
    private func apply(_ r:JamRoom){
        start?.cancel();endedAt=nil
        let p=PlayerModel.shared
        p.correctJamRate(1)
        guard r.audible,let t=r.song else{p.stop();return}
        p.pause()
        if !r.playing && p.current?.id != t.id {p.stop();return}
        let delay=min(1600,max(0,r.anchor-local-offset-compensation))
        start=Task{
            if r.playing && delay>0{try? await Task.sleep(for:.milliseconds(Int(delay)))}
            guard !Task.isCancelled, room?.id==r.id,room?.epoch==r.epoch else{return}
            if p.current?.id != t.id || p.order.count != 1 || p.pausedBookmark {
                p.playRemoteQueue([t],at:0,shuffled:false,handoff:(position:position,playing:r.playing,mode:.off))
            }else{
                p.seek(to:position)
                if r.playing {p.resume()}
            }
        }
    }
}
