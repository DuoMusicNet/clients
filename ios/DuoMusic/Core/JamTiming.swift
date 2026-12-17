import Foundation

/// A slow network must be able to replace a previous low-latency sample.
struct JamTiming {
    private var samples:[(at:Double,rtt:Double,delta:Double)]=[]
    static func limit(_ value:Int) -> Int { min(500,max(-500,value)) }
    mutating func measure(sent:Double,server:Double,at:Double) -> (rtt:Int,delta:Double)? {
        let rtt=at-sent
        guard sent.isFinite,server.isFinite,sent>=0,server>0,(0...4000).contains(rtt) else{return nil}
        samples.removeAll{at-$0.at>45000}
        if samples.count>=9 {samples.removeFirst()}
        samples.append((at,rtt,server-sent-rtt/2))
        let sorted=samples.sorted{$0.rtt<$1.rtt}
        let best=sorted[0].rtt
        let offsets=sorted.prefix(3).filter{$0.rtt<=best+max(25,best/2)}.map{$0.delta}.sorted()
        let delta=(offsets[(offsets.count-1)/2]+offsets[offsets.count/2])/2
        return (Int(best.rounded()),delta)
    }
}
