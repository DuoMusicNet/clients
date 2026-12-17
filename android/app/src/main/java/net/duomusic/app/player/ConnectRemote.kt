package net.duomusic.app.player

import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.Bundle
import android.net.Uri
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.ShuffleOrder.DefaultShuffleOrder
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import okhttp3.*
import org.json.JSONArray
import org.json.JSONObject
import net.duomusic.app.DuoApp
import java.util.UUID
import java.util.concurrent.TimeUnit

/** Control remoto solo mientras existe esta sesión de reproducción. No arranca servicios ni despierta la app. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
class ConnectRemote(private val player: Player) : Player.Listener {
    private val api get() = DuoApp.instance.api
    private val handler = Handler(Looper.getMainLooper())
    private val client = OkHttpClient.Builder().followRedirects(false).followSslRedirects(false)
        .connectTimeout(10, TimeUnit.SECONDS).readTimeout(0, TimeUnit.MILLISECONDS).pingInterval(10, TimeUnit.SECONDS).build()
    private val key: String = DuoApp.instance.getSharedPreferences("connect", Context.MODE_PRIVATE).let { p ->
        p.getString("device", null) ?: UUID.randomUUID().toString().also { p.edit().putString("device", it).apply() }
    }
    private var socket: WebSocket? = null
    private var credential: String? = null
    private var ready = false
    private var closed = false
    private var retryAt = 0L
    private var backoff = 2000L
    private var lastPublish = 0L
    private var clockOffset = 0L
    private var queueRevision = ""
    private var queueSignature = ""
    private var sentQueueRevision = ""
    private var applying = false
    private var unmutedVolume = 1f
    private val scope = MainScope()
    private var resumeJob: Job? = null
    private var checkedSession = -1
    private var focus: String? = null
    private val jam = JamTransport(player, { m ->
        val text = m.toString()
        ready && credential==api.session.token && text.toByteArray().size < 900000 && socket?.send(text)==true
    }, ::track, ::remoteItem, ::queueState) {
        resumeJob?.cancel()
        if (JamOutput.room!=null) ConnectOutput.reset(this)
        sentQueueRevision=""
        publish()
    }

    /** Do not prepare ExoPlayer or acquire an audio stream while browsing.
     * A remote change or a user action always wins over a late HTTP reply. */
    private fun restorePaused() {
        resumeJob?.cancel()
        if (JamOutput.room != null || !api.session.sharedPlayback || player.playWhenReady || transferring || ConnectOutput.current != null) return
        val version = api.generation
        val timeline = player.currentTimeline
        val item = player.currentMediaItemIndex
        resumeJob = scope.launch {
            val saved = runCatching { api.resumePlayback() }.getOrNull() ?: return@launch
            if (closed || JamOutput.room != null || api.generation != version || !api.session.sharedPlayback ||
                player.playWhenReady || player.currentTimeline !== timeline || player.currentMediaItemIndex != item ||
                !focus.isNullOrEmpty() || ConnectOutput.current != null || transferring) return@launch
            applying = true
            try {
                receiveQueue(saved.put("handoff", true).put("playing", false), restore = true)
            } catch (_: Exception) { /* An invalid snapshot never starts playback. */ }
            finally { applying = false }
        }
    }
    private val tick = object : Runnable {
        override fun run() {
            if (closed) return
            val token = api.session.token?.takeIf { api.session.access.connect }
            if (api.session.verifiedPlayback && api.generation != checkedSession) {
                checkedSession = api.generation
                if (!api.session.access.connect) restorePaused()
            }
            val receiver = api.standalone || player.currentMediaItem != null
            if (token != credential || token == null || !receiver) disconnect()
            if (token != null && receiver) {
                if (socket == null && System.currentTimeMillis() >= retryAt) connect(token)
                if (System.currentTimeMillis() - lastPublish >= 5000) publish()
            }
            handler.postDelayed(this, 1000)
        }
    }
    /** Solo en depuración y sin datos: tipos de mensaje y estado de la conexión (nunca el token ni el contenido). */
    private val debug = DuoApp.instance.applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0
    private fun dbg(msg: String) { if (debug) android.util.Log.d("Connect", msg) }
    init { player.addListener(this); handler.post(tick) }

    override fun onEvents(player: Player, events: Player.Events) {
        if (player.playbackState==Player.STATE_ENDED) jam.ended()
        if (!applying) publish()
    }

    private fun connect(token: String) {
        credential = token
        val request = Request.Builder().url(api.server + "/api/v1/connect").header("Authorization", "Bearer $token").build()
        socket = client.newWebSocket(request, object : WebSocketListener() {
            override fun onOpen(ws: WebSocket, response: Response) { handler.post {
                if (closed || socket !== ws || api.session.token != token) { ws.cancel(); return@post }
                ws.send(JSONObject().put("type", "hello").put("version", 1).put("role", if (api.standalone) "both" else "player")
                    .apply { if (api.standalone) { put("watchSources", true); put("includeIdle", true) } }
                    .put("platform", "android").put("deviceKey", key).put("name", Build.MODEL)
                    .put("capabilities", JSONArray().put("playQueue").put("queueControl").apply {
                        if (api.standalone) { put("idle"); put("handoff"); put("jam") }
                    }).toString())
            } }
            override fun onMessage(ws: WebSocket, text: String) { handler.post {
                if (closed || socket !== ws || api.session.token != token) return@post
                runCatching {
                    val m = JSONObject(text)
                    dbg("recibido ${m.optString("type")}${if (m.has("action")) " " + m.optString("action") else ""}")
                    when (m.optString("type")) {
                        "sourcesChanged" -> DuoApp.instance.appState.sourcesChanged()
                        "jam" -> jam.receive(m)
                        "devices" -> devices(m)
                        "result" -> result(m)
                        "ready" -> { focus = null; selfId = m.optString("deviceId"); clockOffset = m.getLong("serverTime") - System.currentTimeMillis(); ready = true; backoff = 2000; sentQueueRevision = ""; if(m.optBoolean("jam"))jam.attach(clockOffset); publish() }
                        "command" -> command(m)
                    }
                }
            } }
            override fun onFailure(ws: WebSocket, t: Throwable, response: Response?) { dbg("fallo ${response?.code ?: t.javaClass.simpleName}"); lost(ws) }
            override fun onClosed(ws: WebSocket, code: Int, reason: String) { dbg("cerrado $code"); lost(ws) }
            override fun onClosing(ws: WebSocket, code: Int, reason: String) { ws.close(code, null); lost(ws) }
            private fun lost(ws: WebSocket) { handler.post {
                if (socket !== ws) return@post
                jam.detach(api.session.token == token)
                resetControl()
                socket = null; ready = false
                retryAt = System.currentTimeMillis() + backoff + (0..1000).random()
                backoff = (backoff * 2).coerceAtMost(30000)
            } }
        })
    }

    private fun track(item: MediaItem) = JSONObject().apply {
        put("id", item.mediaId); put("title", item.mediaMetadata.title?.toString() ?: "")
        put("artist", item.mediaMetadata.artist?.toString() ?: ""); put("album", item.mediaMetadata.albumTitle?.toString() ?: "")
        item.mediaMetadata.artworkUri?.toString()?.takeIf { it.startsWith("https://") }?.let { put("coverUrl", it) }    // solo HTTPS; opcional
        put("artistId", item.mediaMetadata.extras?.getString("artistId") ?: "")
        put("albumId", item.mediaMetadata.extras?.getString("albumId") ?: "")
        if(item.mediaMetadata.extras?.getBoolean("explicit")==true)put("explicit",true)
        put("duration", item.mediaMetadata.extras?.getDouble("dur") ?: 0.0)
    }
    /** Timeline positions, never track IDs: a queue may contain the same song twice. */
    private fun orderedIndices(): List<Int> {
        val timeline = player.currentTimeline
        val indices = ArrayList<Int>()
        var i = timeline.getFirstWindowIndex(player.shuffleModeEnabled)
        while (i != C.INDEX_UNSET && indices.size < 1001) {
            indices.add(i)
            i = timeline.getNextWindowIndex(i, Player.REPEAT_MODE_OFF, player.shuffleModeEnabled)
        }
        return indices
    }
    private fun queueState(): JSONObject? {
        if (player.mediaItemCount !in 1..1000) return null
        val indices = orderedIndices()
        val index = indices.indexOf(player.currentMediaItemIndex)
        if (index < 0 || indices.size != player.mediaItemCount) return null
        val q = JSONArray(); indices.forEach { q.put(track(player.getMediaItemAt(it))) }
        val repeat = when (player.repeatMode) { Player.REPEAT_MODE_ALL -> "all"; Player.REPEAT_MODE_ONE -> "one"; else -> "off" }
        val signature = q.toString() + ":$index:${player.shuffleModeEnabled}:$repeat"
        if (signature != queueSignature) { queueSignature = signature; queueRevision = UUID.randomUUID().toString() }
        return JSONObject().put("queue", q).put("queueRevision", queueRevision).put("queueIndex", index)
            .put("shuffle", player.shuffleModeEnabled).put("repeat", repeat).put("volume", player.volume.toDouble()).put("muted", player.volume == 0f)
    }
    private fun publish() {
        if (!ready || credential != api.session.token) return
        if (JamOutput.room?.audible==false || ConnectOutput.current != null || (api.session.sharedPlayback && player.playbackState == Player.STATE_IDLE && !player.playWhenReady)) {
            socket?.send(JSONObject().put("type", "state").put("state", JSONObject.NULL).toString())
            sentQueueRevision = ""; lastPublish = System.currentTimeMillis()
            return
        }
        val item = player.currentMediaItem
        val state = if (item == null) JSONObject.NULL else JSONObject().put("track", track(item))
            .put("position", player.currentPosition.coerceAtLeast(0) / 1000.0)
            .put("duration", if (player.duration > 0) player.duration / 1000.0 else item.mediaMetadata.extras?.getDouble("dur") ?: 0.0)
            .put("playing", player.playWhenReady && player.playbackState != Player.STATE_ENDED)
            .put("buffering", player.playbackState == Player.STATE_BUFFERING).put("canNext", player.hasNextMediaItem())
        val q = queueState()
        if (state is JSONObject && q != null) {
            q.keys().forEach { key -> if (key != "queue" || sentQueueRevision != queueRevision) state.put(key, q.get(key)) }
        }
        if (socket?.send(JSONObject().put("type", "state").put("state", state).toString()) == true) sentQueueRevision = if (q != null) queueRevision else ""
        lastPublish = System.currentTimeMillis()
    }
    private fun editQueue(m: JSONObject) {
        val q = queueState() ?: error("Queue unavailable")
        check(m.getString("queueRevision") == q.getString("queueRevision"))
        val indices = orderedIndices(); val current = indices.indexOf(player.currentMediaItemIndex)
        fun from(): Int = m.getInt("from").also { check(it in indices.indices) }
        fun restoreShuffle(order: List<Int>) {
            if (player.shuffleModeEnabled) {
                check(player is ExoPlayer)
                player.setShuffleOrder(DefaultShuffleOrder(order.toIntArray(), System.nanoTime()))
            }
        }
        when (m.getString("operation")) {
            "append", "next" -> {
                check(indices.size < 1000)
                val item = remoteItem(m.getJSONObject("track"))
                val at = if (m.getString("operation") == "next") current + 1 else indices.size
                if (player.shuffleModeEnabled) {
                    player.addMediaItem(item)
                    val order = indices.toMutableList(); order.add(at, indices.size); restoreShuffle(order)
                } else player.addMediaItem(at, item)
            }
            "remove" -> {
                val from = from(); check(from > current)
                val removed = indices[from]; player.removeMediaItem(removed)
                restoreShuffle(indices.filterIndexed { i, _ -> i != from }.map { if (it > removed) it - 1 else it })
            }
            "move" -> {
                val from = from(); val to = m.getInt("to"); check(from > current && to > current && to in indices.indices)
                if (player.shuffleModeEnabled) {
                    val order = indices.toMutableList(); order.add(to, order.removeAt(from)); restoreShuffle(order)
                } else player.moveMediaItem(from, to)
            }
            "clear" -> {
                val removed = indices.drop(current + 1).toSet()
                removed.sortedDescending().forEach { player.removeMediaItem(it) }
                restoreShuffle(indices.take(current + 1).map { i -> i - removed.count { it < i } })
            }
            "jump" -> { player.seekToDefaultPosition(indices[from()]); player.play() }
            "shuffle" -> {
                val enabled = m.getBoolean("value")
                if (player.shuffleModeEnabled != enabled) {
                    player.shuffleModeEnabled = enabled
                    if (enabled) restoreShuffle(listOf(player.currentMediaItemIndex) + indices.filter { it != player.currentMediaItemIndex }.shuffled())
                }
            }
            "repeat" -> player.repeatMode = when (m.getString("value")) { "all" -> Player.REPEAT_MODE_ALL; "one" -> Player.REPEAT_MODE_ONE; "off" -> Player.REPEAT_MODE_OFF; else -> error("Repeat") }
            "volume" -> {
                val v = m.getDouble("value"); check(v.isFinite() && v in 0.0..1.0)
                if (v > 0) unmutedVolume = v.toFloat() else if (player.volume > 0) unmutedVolume = player.volume
                player.volume = v.toFloat()
            }
            "mute" -> if (m.getBoolean("value")) { if (player.volume > 0) unmutedVolume = player.volume; player.volume = 0f } else player.volume = unmutedVolume
            else -> error("Unknown queue operation")
        }
    }
    private var selfId = ""
    private var outgoing: String? = null
    private var transferTo: String? = null
    private var transferring = false

    private fun resetControl() {
        selfId = ""; outgoing = null; transferTo = null; transferring = false
        ConnectOutput.reset(this)
    }

    private fun devices(message: JSONObject) {
        if(JamOutput.room!=null)return
        val previous = api.session.sharedPlayback
        if (api.standalone) api.session.updatePlayback(message.optString("playbackMode"))
        if (!api.standalone || message.optString("playbackMode") != "single") {
            focus = null
            resumeJob?.cancel()
            ConnectOutput.reset(this)
            return
        }
        val list = message.optJSONArray("items") ?: return
        val active = if (message.isNull("activeDeviceId")) "" else message.optString("activeDeviceId")
        var follow: ConnectOutput.Now? = null
        val outputs = mutableListOf<ConnectOutput.Target>()
        for (i in 0 until list.length()) {
            val item = list.optJSONObject(i) ?: continue
            val id = item.optString("id")
            if (id.isEmpty() || id == selfId) continue
            val caps = item.optJSONArray("capabilities") ?: JSONArray()
            val name = item.optString("name").ifBlank { "DuoMusic" }
            if ((0 until caps.length()).any { caps.optString(it) == "handoff" }) outputs.add(ConnectOutput.Target(id, name))
            if (id != active) continue
            val state = item.optJSONObject("state") ?: continue
            val song = state.optJSONObject("track") ?: continue
            val age = (message.optLong("serverTime") - state.optLong("updatedAt")).coerceIn(0L, 20000L)
            follow = ConnectOutput.Now(id, name, song.getString("id"), song.optString("title"), song.optString("artist"),
                state.optDouble("position", 0.0), state.optDouble("duration", 0.0), state.optBoolean("playing"),
                state.optBoolean("buffering"), state.optBoolean("canNext"), android.os.SystemClock.elapsedRealtime() - age)
        }
        val wasLocal = ConnectOutput.current == null
        ConnectOutput.update(this, follow, outputs)
        if (api.session.sharedPlayback && (!previous || focus != active)) {
            if (!previous) SavedPlayback.clear(api.playbackKey)
            focus = active
            if (active.isEmpty()) restorePaused() else resumeJob?.cancel()
        }
        if (follow != null && wasLocal) {
            player.pause()
            if (api.session.sharedPlayback) { player.stop(); player.clearMediaItems() }
            publish()
        }
    }

    private fun failure() {
        android.widget.Toast.makeText(DuoApp.instance, "No se pudo completar la orden. Comprueba el dispositivo de salida.", android.widget.Toast.LENGTH_SHORT).show()
    }

    private fun sendControl(id: String, action: String, fields: JSONObject): Boolean {
        if (closed || !ready || !api.standalone || !api.session.access.connect || credential != api.session.token || outgoing != null) return false
        val token = UUID.randomUUID().toString()
        fields.put("type", "command").put("id", token).put("action", action).put("deviceId", id)
        val raw = fields.toString()
        if (raw.toByteArray().size > 2 * 1024 * 1024 - 1024 || socket?.send(raw) != true) return false
        outgoing = token
        ConnectOutput.busy = true
        handler.postDelayed({
            if (outgoing == token) {
                outgoing = null; transferring = false; transferTo = null
                ConnectOutput.busy = false
                failure()
            }
        }, 7000)
        return true
    }

    internal fun control(action: String, position: Double? = null) {
        val current = ConnectOutput.current ?: return
        val fields = JSONObject().put("trackId", current.track)
        if (position != null) fields.put("position", position.coerceIn(0.0, current.duration))
        if (!sendControl(current.id, action, fields)) failure()
    }

    internal fun controlQueue(items: List<MediaItem>, index: Int, shuffle: Boolean) {
        val target = ConnectOutput.current ?: return
        if (index !in items.indices) return
        val from = (index - 999).coerceAtLeast(0)
        val queue = JSONArray()
        items.drop(from).take(1000).forEach { queue.put(track(it)) }
        val fields = JSONObject().put("queue", queue).put("index", index - from).put("shuffle", shuffle)
        if (!sendControl(target.id, "playQueue", fields)) failure()
    }

    internal fun select(id: String?) {
        if(JamOutput.room!=null)return
        val playing = ConnectOutput.current
        if (id == playing?.id || outgoing != null) return
        if (playing != null) {
            if (sendControl(playing.id, "transfer", JSONObject().put("trackId", playing.track))) {
                transferring = true
                transferTo = id
            } else failure()
        } else if (id != null) {
            val local = queueState() ?: return failure()
            val fields = JSONObject().put("queue", local.getJSONArray("queue")).put("index", local.getInt("queueIndex"))
                .put("repeat", local.getString("repeat")).put("shuffle", player.shuffleModeEnabled)
                .put("playing", player.playWhenReady && player.playbackState != Player.STATE_ENDED)
                .put("position", player.currentPosition.coerceAtLeast(0) / 1000.0).put("handoff", true)
            player.pause()
            socket?.send(JSONObject().put("type", "state").put("state", JSONObject.NULL).toString())
            sentQueueRevision = ""
            if (!sendControl(id, "playQueue", fields)) failure()
        }
    }

    private fun result(message: JSONObject) {
        if (message.optString("id") != outgoing) return
        val move = transferring
        val next = transferTo
        outgoing = null; transferring = false; transferTo = null; ConnectOutput.busy = false
        if (!message.optBoolean("ok")) return failure()
        if (!move) return
        val snapshot = message.optJSONObject("snapshot") ?: return failure()
        snapshot.put("handoff", true).put("playing", snapshot.optBoolean("playing", true))
            .put("shuffle", snapshot.optBoolean("shuffle", false))
        if (next != null) {
            if (!sendControl(next, "playQueue", snapshot)) failure()
        } else {
            runCatching { receiveQueue(snapshot) }.onFailure { failure() }
            publish()
        }
    }

    private fun receiveQueue(m: JSONObject, restore: Boolean = false) {
        ConnectOutput.update(this, null, ConnectOutput.targets)
        RadioState.clear()
        val queue = m.getJSONArray("queue"); val index = m.getInt("index")
        check(queue.length() in 1..1000 && index in 0 until queue.length())
        val items = (0 until queue.length()).map { remoteItem(queue.getJSONObject(it)) }
        val shuffled = m.getBoolean("shuffle")
        val moving = api.standalone && m.optBoolean("handoff")
        val position = if (moving) m.getDouble("position") else 0.0
        check(position.isFinite() && position in 0.0..86400.0)
        val repeat = if (moving) when (m.getString("repeat")) {
            "one" -> Player.REPEAT_MODE_ONE
            "all" -> Player.REPEAT_MODE_ALL
            "off" -> Player.REPEAT_MODE_OFF
            else -> error("Invalid repeat")
        } else player.repeatMode
        val playing = !moving || m.getBoolean("playing")
        if (!playing) player.pause()
        if (restore) player.stop()
        player.repeatMode = repeat
        player.shuffleModeEnabled = shuffled
        player.setMediaItems(items, index, (position * 1000).toLong())
        if (shuffled && player is ExoPlayer) {
            // A transferred queue is already in its actual playback order.
            val order = if (moving) items.indices.toList() else listOf(index) + items.indices.filter { it != index }.shuffled()
            player.setShuffleOrder(DefaultShuffleOrder(order.toIntArray(), System.nanoTime()))
        }
        if (!restore) player.prepare()
        if (playing) player.play()
    }

    private fun command(m: JSONObject) {
        val ack = JSONObject().put("type", "ack").put("id", m.getString("id"))
        applying = true
        val ok = runCatching {
            check(JamOutput.room==null)
            check(m.getLong("expiresAt") > System.currentTimeMillis() + clockOffset)
            val action = m.getString("action")
            // Replacing the queue deliberately selects a new song; ordinary
            // controls still reject commands for a song that has already changed.
            check(action == "playQueue" || m.getString("trackId") == player.currentMediaItem?.mediaId)
            when (action) {
                "queueEdit" -> editQueue(m)
                "playQueue" -> {
                    receiveQueue(m)
                }
                "play" -> player.play()
                "pause" -> player.pause()
                "next" -> { check(player.hasNextMediaItem()); player.seekToNextMediaItem() }
                "previous" -> if (player.currentPosition > 3000 || !player.hasPreviousMediaItem()) player.seekTo(0) else player.seekToPreviousMediaItem()
                "seek" -> {
                    val seconds = m.getDouble("position"); check(seconds.isFinite() && seconds >= 0 && seconds * 1000 <= player.duration)
                    player.seekTo((seconds * 1000).toLong())
                }
                "transfer" -> {
                    check(player.mediaItemCount in 1..1000)
                    val q = JSONArray(); val timeline = player.currentTimeline
                    var i = timeline.getFirstWindowIndex(player.shuffleModeEnabled); var index = -1
                    while (i != C.INDEX_UNSET && q.length() < 1000) {
                        if (i == player.currentMediaItemIndex) index = q.length()
                        q.put(track(player.getMediaItemAt(i)))
                        i = timeline.getNextWindowIndex(i, Player.REPEAT_MODE_OFF, player.shuffleModeEnabled)
                    }
                    check(index >= 0)
                    val position = player.currentPosition.coerceAtLeast(0) / 1000.0
                    val playing = player.playWhenReady && player.playbackState != Player.STATE_ENDED
                    player.pause()
                    ack.put("snapshot", JSONObject().put("queue", q).put("index", index).put("position", position)
                        .apply { if (api.standalone) { put("playing", playing); put("shuffle", player.shuffleModeEnabled) } }
                        .put("repeat", when (player.repeatMode) { Player.REPEAT_MODE_ALL -> "all"; Player.REPEAT_MODE_ONE -> "one"; else -> "off" }))
                }
                else -> error("Unknown command")
            }
        }.isSuccess
        applying = false
        publish() // Ordered on the same socket: source paused before handoff ack.
        socket?.send(ack.put("ok", ok).toString())
    }
    private fun remoteItem(t: JSONObject): MediaItem {
        val id = t.getString("id")
        check(id.matches(Regex("^[a-z][a-z0-9_-]{0,31}:[A-Za-z0-9_-]{1,128}$")))
        val duration = t.optDouble("duration", 0.0)
        check(duration.isFinite() && duration in 0.0..86400.0)
        return MediaItem.Builder().setMediaId(id).setUri(Playback.mediaUri(id))
            .setMediaMetadata(MediaMetadata.Builder().setTitle(t.optString("title")).setArtist(t.optString("artist"))
                .setAlbumTitle(t.optString("album"))
                .setArtworkUri(api.artwork(t.optString("coverUrl")).takeIf { it.startsWith("https://") }?.let(Uri::parse))
                .setExtras(Bundle().apply { putString("artistId", t.optString("artistId")); putString("albumId", t.optString("albumId")); putDouble("dur", duration);putBoolean("explicit",t.optBoolean("explicit")) })
                .build()).build()
    }
    private fun disconnect() {
        jam.detach(false)
        resetControl()
        ready = false; val old = socket; socket = null; credential = null
        old?.close(1000, null)
    }
    fun close() {
        closed = true; scope.cancel(); handler.removeCallbacksAndMessages(null); player.removeListener(this); disconnect()
        client.dispatcher.executorService.shutdown(); client.connectionPool.evictAll()
    }
}
