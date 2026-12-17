package net.duomusic.app.player

import android.os.SystemClock
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import kotlinx.coroutines.*
import org.json.JSONArray
import org.json.JSONObject
import net.duomusic.app.DuoApp
import java.util.UUID

/** Actual playing wall time, independent of seeks. Bounded retries belong to the account that listened. */
class ListenHistory(private val player: Player) : Player.Listener {
    private val api get() = DuoApp.instance.api
    private val prefs = DuoApp.instance.getSharedPreferences("listening_history", android.content.Context.MODE_PRIVATE)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val device = prefs.getString("device", null) ?: UUID.randomUUID().toString().also { prefs.edit().putString("device", it).apply() }
    private var owner = ""
    private var current: JSONObject? = null
    private var active = false
    private var last = SystemClock.elapsedRealtime()
    private var ticks = 0
    private var uploading = false
    init {
        player.addListener(this)
        scope.launch { while (isActive) { delay(1000); sample(); if (++ticks % 30 == 0) { save(); upload() } } }
    }
    override fun onMediaItemTransition(item: MediaItem?, reason: Int) { finish() }
    override fun onIsPlayingChanged(isPlaying: Boolean) { sample(); if (!isPlaying) { save(); upload() } }
    private fun queue(account: String): JSONArray = runCatching { JSONArray(prefs.getString("pending_$account", "[]")) }.getOrDefault(JSONArray())
    private fun save() {
        val event = current ?: return
        if (owner.isEmpty() || event.optLong("listenedMs") < 1000) return
        val old = queue(owner); val out = JSONArray()
        for (i in maxOf(0, old.length() - 99) until old.length()) {
            val e = old.getJSONObject(i)
            if (e.optString("eventId") != event.optString("eventId") && e.optLong("startedAt") > System.currentTimeMillis() - 30L * 86400000) out.put(e)
        }
        out.put(JSONObject(event.toString())); prefs.edit().putString("pending_$owner", out.toString()).apply()
    }
    private fun sample() {
        if (!api.historyEnabled) { current = null; active = false; return }
        val now = SystemClock.elapsedRealtime(); val delta = (now - last).coerceIn(0, 2000); last = now
        if (active) current?.let { it.put("listenedMs", it.optLong("listenedMs") + delta) }
        val account = if (api.user != null) api.profileKey else ""; val item = player.currentMediaItem
        if (account != owner || current?.optJSONObject("track")?.optString("id") != item?.mediaId) { save(); current = null; owner = account }
        if (account.isNotEmpty() && item != null && player.isPlaying && current == null) {
            val meta = item.mediaMetadata
            val t = JSONObject().put("id", item.mediaId).put("title", meta.title?.toString().orEmpty().take(300))
                .put("artist", meta.artist?.toString().orEmpty().take(300)).put("album", meta.albumTitle?.toString().orEmpty().take(300))
                .put("duration", if (player.duration > 0) player.duration / 1000.0 else meta.extras?.getDouble("dur") ?: 0.0)
            for (key in listOf("artistId", "albumId")) meta.extras?.getString(key)?.takeIf { it.matches(Regex("^[a-z][a-z0-9-]{0,31}:[A-Za-z0-9_-]{1,120}$")) }?.let { t.put(key, it) }
            meta.artworkUri?.toString()?.takeIf { it.startsWith("https://") && it.length <= 2048 }?.let { t.put("coverUrl", it) }
            current = JSONObject().put("eventId", UUID.randomUUID().toString()).put("deviceId", device).put("track", t)
                .put("startedAt", System.currentTimeMillis()).put("listenedMs", 0).put("source", "android")
        }
        active = account.isNotEmpty() && item != null && player.isPlaying
    }
    private fun finish() { sample(); save(); current = null; active = false }
    private fun upload() {
        if (!api.historyEnabled) return
        val user = api.session.user?.id ?: return
        val account = api.profileKey
        if (uploading) return
        val gen = api.generation; val old = queue(account); if (old.length() == 0) return
        val sent = JSONArray(); for (i in 0 until minOf(30, old.length())) sent.put(old.getJSONObject(i))
        uploading = true
        scope.launch {
            try {
                if (api.generation != gen || api.profileKey != account) return@launch
                api.uploadListens(user, sent)
                if (api.generation != gen || api.profileKey != account) return@launch
                val sentTimes = (0 until sent.length()).associate { sent.getJSONObject(it).getString("eventId") to sent.getJSONObject(it).getLong("listenedMs") }
                val latest = queue(account); val remaining = JSONArray()
                for (i in 0 until latest.length()) { val e = latest.getJSONObject(i); val time = sentTimes[e.getString("eventId")]; if (time == null || e.getLong("listenedMs") > time) remaining.put(e) }
                prefs.edit().putString("pending_$account", remaining.toString()).apply()
            } catch (e: CancellationException) { throw e }
            catch (_: net.duomusic.app.data.HistoryResetException) {
                prefs.edit().remove("pending_$account").apply()
                if (owner == account) { current = null; active = false }
            }
            catch (_: Exception) { /* Keep the bounded account queue for retry. */ }
            finally { uploading = false }
        }
    }
    fun close() { finish(); player.removeListener(this); scope.cancel() }
}
