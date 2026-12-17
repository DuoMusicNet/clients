package net.duomusic.app.player

import org.junit.Assert.*
import org.junit.Test

class JamClockTest {
    @Test fun changingNetworksExpiresStaleMinimumAndHonoursLocalCompensation(){
        val clock=JamNetworkClock()
        clock.reset(0)
        assertEquals(20L,clock.observe(1000,1110,1020))
        assertEquals(100L,clock.delta)
        assertEquals(20L,clock.observe(2000,2340,2550))
        assertNull(clock.observe(1000,5000,6900))
        assertEquals(160L,clock.observe(60000,60200,60160))
        assertEquals(120L,clock.delta)
        assertEquals(0L,jamAdjustment(200,false))
        assertEquals(500L,jamAdjustment(900,true))
        val room=JamClock(1000,2500,9500,true)
        assertEquals(3200L,room.target(1500+jamAdjustment(200,true)))
        assertEquals(2500L,room.copy(playing=false).target(1500+jamAdjustment(200,true)))
    }
    @Test fun startWaitSeekAndCap() {
        val playing=JamClock(1000,2500,9500,true)
        assertEquals(2500L,playing.target(950))
        assertEquals(3000L,playing.target(1500))
        assertEquals(9500L,playing.target(10000))
        assertEquals(2500L,playing.copy(playing=false).target(8000))
        assertEquals(1f,playing.correction(2000,3480),.0001f)
        assertTrue(playing.correction(2000,3350)>1f)
        assertTrue(playing.correction(2000,3740)<1f)
        assertEquals(1f,playing.correction(2000,4050),.0001f)
    }
    @Test fun invitations() {
        assertEquals("AA22BB33CC44",roomCode("aa22-bb33 cc44"))
        assertNull(roomCode("DDDDDDDDDDZZ"))
        assertNull(roomCode("AA22"))
    }
}
