package net.duomusic.app.player

import kotlin.math.abs

/** Absolute server anchors avoid drift after a delayed frame or a device sleep. */
internal data class JamClock(val start: Long, val position: Long, val duration: Long, val playing: Boolean) {
    fun target(now: Long) = (position + if (playing) (now - start).coerceAtLeast(0) else 0L)
        .coerceIn(0L, duration.takeIf { it > 0 } ?: 86_400_000L)
    fun correction(now: Long, current: Long): Float {
        val delta = target(now) - current
        return if (!playing || abs(delta) < 70 || abs(delta) > 370) 1f
               else (1f + delta * .00015f).coerceIn(.965f, 1.035f)
    }
}

internal fun roomCode(raw: String): String? = raw.filterNot { it.isWhitespace() || it == '-' }
    .uppercase().takeIf { it.matches(Regex("[A-F0-9]{12}")) }

/** Keep only recent exchanges. A very fast old LAN sample must not mask
 * every future observation on a higher latency mobile connection. */
internal class JamNetworkClock {
    private data class Sample(val time:Long,val rtt:Long,val diff:Long)
    private val samples=ArrayList<Sample>()
    var delta=0L;private set
    fun reset(value:Long){samples.clear();delta=value}
    fun observe(sent:Long,server:Long,at:Long):Long?{
        val rtt=at-sent
        if(sent<0 || rtt !in 0L..4000L || server<=0)return null
        samples.removeAll{at-it.time>45000}
        while(samples.size>=9)samples.removeAt(0)
        samples.add(Sample(at,rtt,server-sent-rtt/2))
        val sorted=samples.sortedBy{it.rtt}
        val best=sorted.first().rtt
        val valid=sorted.take(3).filter{it.rtt<=best+maxOf(25L,best/2)}.map{it.diff}.sorted()
        delta=(valid[valid.size/2]+valid[(valid.size-1)/2])/2
        return best
    }
}
internal fun jamAdjustment(ms:Int,together:Boolean)=if(together)ms.coerceIn(-500,500).toLong() else 0L
