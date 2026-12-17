package net.duomusic.app.player

import android.content.Context
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.Json
import net.duomusic.app.DuoApp
import net.duomusic.app.data.Track

/**
 * Cola y posición guardadas al cerrar la app (iOS 2.6: «página de origen persistente»).
 * Se restauran al reabrir, en pausa y en el mismo punto, junto con la página de origen y el
 * contexto de radio/Lua para que la continuación siga funcionando.
 */
object SavedPlayback {
    const val PREFS = "saved_playback"
    private val json = Json { ignoreUnknownKeys = true; encodeDefaults = true }
    private val prefs by lazy { DuoApp.instance.getSharedPreferences(PREFS, Context.MODE_PRIVATE) }

    @Serializable data class Snapshot(
        val owner: String,
        val tracks: List<Track>,
        val index: Int,
        val position: Long,
        val shuffle: Boolean,
        val repeat: Int,
        val origin: PlayOrigin? = null,
        val radioId: String? = null,
        val radioBatch: Int = 0,
        val radioKind: String = "radio",
        val savedAt: Long = 0,
    )

    fun save(owner: String, tracks: List<Track>, index: Int, position: Long, shuffle: Boolean, repeat: Int,
             origin: PlayOrigin?, radioId: String?, radioBatch: Int, radioKind: String) {
        if (owner.isEmpty() || tracks.isEmpty()) return
        runCatching {
            val doc = Snapshot(owner, tracks, index, position.coerceAtLeast(0), shuffle, repeat, origin, radioId, radioBatch, radioKind,
                System.currentTimeMillis())
            prefs.edit().putString(owner, json.encodeToString(Snapshot.serializer(), doc)).apply()
        }
    }

    fun load(owner: String): Snapshot? = runCatching {
        prefs.getString(owner, null)?.let { json.decodeFromString(Snapshot.serializer(), it) }
    }.getOrNull()

    /** Al cerrar sesión: no debe quedar la cola de otra cuenta. */
    fun clear(owner: String) = runCatching { prefs.edit().remove(owner).apply() }
}
