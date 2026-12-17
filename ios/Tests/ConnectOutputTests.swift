import Foundation

@main
struct ConnectOutputTests {
    @MainActor static func main() {
        var clock=JamTiming()
        precondition(clock.measure(sent:1000,server:1110,at:1020)?.delta==100)
        precondition(clock.measure(sent:2000,server:2340,at:2550)?.rtt==20)
        precondition(clock.measure(sent:1000,server:5000,at:6900)==nil)
        precondition(clock.measure(sent:60000,server:60200,at:60160)?.delta==120)
        precondition(JamTiming.limit(600)==500 && JamTiming.limit(-700) == -500)
        let control = ConnectOutput.shared
        let track = ["id": "local:qa", "title": "Hacia el mar", "artist": "Sol"]
        func report(_ playing: Bool, buffering: Bool = false) -> [String: Any] {
            ["track": track, "position": 10.0, "duration": 30.0, "playing": playing,
             "buffering": buffering, "updatedAt": 49000.0, "canNext": true]
        }
        let idle: [String: Any] = ["id": "home", "name": "Casa", "state": NSNull(), "capabilities": ["idle", "handoff"]]
        let me: [String: Any] = ["id": "phone", "name": "Local", "state": report(true), "capabilities": ["handoff"]]
        func update(_ state: [String: Any], mode: String = "single", focus: String = "studio") {
            let item: [String: Any] = ["id":"studio", "name":"Estudio", "state":state, "capabilities":["handoff"]]
            control.apply(["playbackMode": mode, "serverTime": 50000.0, "activeDeviceId": focus,
                           "items": [idle, me, item]], selfID: "phone", uptime: 100)
        }
        update(report(true))
        precondition(control.current?.device.id == "studio")
        precondition(control.current?.track == "local:qa")
        precondition(control.targets.map { $0.id } == ["home", "studio"])
        precondition(control.current?.progress(at: 101) == 12)
        precondition(control.current?.progress(at: 200) == 30)
        update(report(false))
        precondition(control.current?.progress(at: 101) == 10)
        update(report(true, buffering: true))
        precondition(control.current?.progress(at: 101) == 10)
        update(report(true), focus: "phone")
        precondition(control.current == nil)
        update(report(true), mode: "multiple")
        precondition(control.current == nil && control.targets.isEmpty)
        update(report(true))
        control.visible = true
        control.clear()
        precondition(!control.visible && control.current == nil && control.targets.isEmpty)
        print("Connect selection, handoff targets, position, pause, independent mode and reset verified")
    }
}
