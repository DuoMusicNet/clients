package net.duomusic.app.player

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.media3.common.MediaItem

/** UI state belongs to the active media service, never to saved credentials. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
object ConnectOutput {
    data class Target(val id: String, val name: String)
    data class Now(val id: String, val name: String, val track: String, val title: String, val artist: String,
                   val position: Double, val duration: Double, val playing: Boolean, val buffering: Boolean,
                   val canNext: Boolean, val sampledAt: Long) {
        fun seconds(at: Long): Double {
            val delta = if (playing && !buffering) (at - sampledAt).coerceIn(0, 20000) / 1000.0 else 0.0
            return (position + delta).coerceIn(0.0, duration.takeIf { it > 0 } ?: (position + delta))
        }
    }
    private var owner: ConnectRemote? = null
    var current by mutableStateOf<Now?>(null); private set
    var targets by mutableStateOf(emptyList<Target>()); private set
    var busy by mutableStateOf(false); internal set
    var visible by mutableStateOf(false)
    internal fun update(connection: ConnectRemote, remote: Now?, choices: List<Target>) {
        owner = connection
        current = remote
        targets = choices
        if (remote == null && choices.isEmpty() && !busy) visible = false
    }
    internal fun endSession() { owner?.let { reset(it) } }
    internal fun reset(connection: ConnectRemote) {
        if (owner === connection) {
            current = null; targets = emptyList(); owner = null; visible = false; busy = false
        }
    }
    fun control(action: String, position: Double? = null) { owner?.control(action, position) }
    fun choose(id: String?) { owner?.select(id); visible = false }
    fun replaceQueue(items: List<MediaItem>, index: Int, shuffle: Boolean) { owner?.controlQueue(items,index,shuffle) }
}
