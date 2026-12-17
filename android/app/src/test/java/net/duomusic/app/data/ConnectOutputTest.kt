package net.duomusic.app.data

import org.junit.Assert.assertEquals
import org.junit.Test
import net.duomusic.app.player.ConnectOutput

class ConnectOutputTest {
    private val sample = ConnectOutput.Now("studio","Estudio","local:t_1","Hacia el mar","Sol",
        8.5, 120.0, true, false, true, 1000L)

    @Test fun onlyLiveAudioAdvances() {
        assertEquals(10.0, sample.seconds(2500L), 0.0001)
        assertEquals(8.5, sample.copy(playing=false).seconds(2500L), 0.0001)
        assertEquals(8.5, sample.copy(buffering=true).seconds(2500L), 0.0001)
    }
    @Test fun elapsedTimeIsBoundedBySampleLifetimeAndDuration() {
        assertEquals(8.5, sample.seconds(800L), 0.0001)
        assertEquals(28.5, sample.seconds(80000L), 0.0001)
        assertEquals(10.0, sample.copy(duration=10.0).seconds(6000L),0.0001)
    }
}
