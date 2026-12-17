// Foundation-only transport test. Feed a real room frame to JamSession while
// substituting the audio device and the socket, so no accounts are required.
import Foundation

enum RepeatMode: String {case off}

@MainActor final class PlayerModel {
    static let shared=PlayerModel()
    var isPlaying=false, isBuffering=false, pausedBookmark=false
    var livePosition=0.0, speed=1.0, pos=0
    var queue:[Track]=[]
    var order:[Int]=[]
    var current:Track? {queue.first}
    let repeatMode=RepeatMode.off
    func correctJamRate(_ value:Double){speed=value}
    func stop(){isPlaying=false;queue=[];order=[]}
    func pause(){isPlaying=false}
    func resume(){isPlaying=true}
    func cancelPlaybackRestore(){}
    func seek(to:Double){livePosition=to}
    func playRemoteQueue(_ list:[Track],at:Int,shuffled:Bool,handoff:(position:Double,playing:Bool,mode:RepeatMode)?){
        queue=list;order=Array(list.indices)
        livePosition=handoff?.position ?? 0
        isPlaying=handoff?.playing ?? false
    }
}

@MainActor final class ConnectRemote {
    static let shared=ConnectRemote()
    var messages=[[String:Any]]()
    func track(_ t:Track)->[String:Any]{["id":t.id,"title":t.title]}
    func decodeTrack(_ fields:[String:Any])->Track?{
        guard let id=fields["id"] as? String else{return nil}
        return Track(id:id,title:"Fiesta")
    }
    func sendJam(_ body:[String:Any]){messages.append(body)}
}

@main struct JamSessionTests {
    @MainActor static func main() async throws {
        let session=JamSession.shared
        let player=PlayerModel.shared
        let defaults=UserDefaults.standard
        let old=defaults.object(forKey:"jam.audio.ms")
        defer{defaults.set(old,forKey:"jam.audio.ms")}
        session.attach(delta:0,supported:true)
        session.adjust(0)
        let now=Date().timeIntervalSince1970*1000
        var event:[String:Any]=[
            "event":"room","roomId":"room","self":"visitor","host":"driver","speaker":"driver",
            "revision":1,"epoch":1,"playlist":1,"index":0,"startAt":now,"position":2.0,
            "members":[["id":"driver","username":"Host"],["id":"visitor","username":"Guest"]],
            "mode":"speaker","playing":true,"queue":[["id":"local:t_first"]]]
        session.receive(event)
        precondition(session.room?.audible==false && !player.isPlaying)
        let before=ConnectRemote.shared.messages.count
        session.command("pause")
        precondition(ConnectRemote.shared.messages.count==before)
        session.command("append",["track":["id":"local:t_second"]])
        precondition(ConnectRemote.shared.messages.last?["action"] as? String=="append")
        event["mode"]="together";event["revision"]=2;event["epoch"]=2
        session.receive(event)
        try await Task.sleep(nanoseconds:150_000_000)
        precondition(player.isPlaying && player.current?.id=="local:t_first")
        let unadjusted=session.position
        session.adjust(200)
        precondition(abs(player.livePosition-unadjusted-0.2)<0.065)
        session.adjust(-1000)
        precondition(session.adjustment == -500)
        event["playing"]=false;event["revision"]=3;event["epoch"]=3;event["position"]=7.0
        session.receive(event)
        try await Task.sleep(nanoseconds:100_000_000)
        precondition(!player.isPlaying && session.position==7)
        session.detach()
        precondition(session.room==nil && player.current==nil && player.speed==1)
        print("Jam confirmed silent guests, add-only controls, together, local offset, pause and exit")
    }
}
