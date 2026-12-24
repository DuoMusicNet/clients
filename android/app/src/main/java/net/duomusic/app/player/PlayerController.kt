package net.duomusic.app.player

import android.content.ComponentName
import android.content.Context
import android.net.Uri
import android.os.Bundle
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.MoreExecutors
import net.duomusic.app.DuoApp
import net.duomusic.app.data.Track
import kotlinx.coroutines.launch

/** Puente Compose ↔ MediaController. El estado es observable desde la UI. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
class PlayerController(ctx: Context) {
    private var controller: MediaController? = null
    private var lastDurMs = 0L
    private val api get() = DuoApp.instance.api

    var current by mutableStateOf<Track?>(null); private set
    var isPlaying by mutableStateOf(false); private set
    var shuffle by mutableStateOf(false); private set
    var repeat by mutableStateOf(Player.REPEAT_MODE_OFF); private set
    var queueVersion by mutableStateOf(0); private set
    var lastError by mutableStateOf<String?>(null); private set
    /** Página que inició la reproducción (álbum, playlist, artista, Favoritos o colección ai). */
    var origin by mutableStateOf<PlayOrigin?>(null); private set
    private val radioScope = kotlinx.coroutines.MainScope()
    private var radioRequest: kotlinx.coroutines.Job? = null
    private var selectionGeneration = 0
    fun clearError() { lastError = null }
    /** Acción pedida antes de que el MediaController termine de conectar (p. ej. un tap justo al abrir la app). */
    private var pending: (() -> Unit)? = null

    private val listener = object : Player.Listener {
        override fun onIsPlayingChanged(playing: Boolean) { isPlaying = playing; savePlayback() }
        override fun onMediaItemTransition(item: MediaItem?, reason: Int) { current = item?.toTrack(); queueVersion++; savePlayback() }
        // Diagnóstico: por qué cambia la pista (fin natural, salto, cambio de lista…) y a los cuántos segundos
        override fun onPositionDiscontinuity(old: Player.PositionInfo, new: Player.PositionInfo, reason: Int) {
            if (old.mediaItem?.mediaId == new.mediaItem?.mediaId && reason != Player.DISCONTINUITY_REASON_AUTO_TRANSITION) return   // seek dentro de la misma pista
            val name = when (reason) {
                Player.DISCONTINUITY_REASON_AUTO_TRANSITION -> "fin natural"
                Player.DISCONTINUITY_REASON_SEEK -> "salto/seek (siguiente, anterior o lista)"
                Player.DISCONTINUITY_REASON_SKIP -> "omitida"
                Player.DISCONTINUITY_REASON_REMOVE -> "sustituida"
                Player.DISCONTINUITY_REASON_INTERNAL -> "interna"
                else -> "motivo $reason"
            }
            val pos = old.positionMs / 1000; val dur = lastDurMs / 1000
            val early = reason == Player.DISCONTINUITY_REASON_AUTO_TRANSITION && dur > 0 && dur - pos > 4
            PlaybackLog.log("cambio de pista ($name): «${old.mediaItem?.mediaMetadata?.title ?: "—"}» a los $pos s de $dur s → «${new.mediaItem?.mediaMetadata?.title ?: "—"}»" +
                if (early) "  ⚠︎ TERMINÓ ANTES DE TIEMPO" else "")
        }
        override fun onPlaybackStateChanged(state: Int) {
            controller?.duration?.takeIf { it > 0 }?.let { lastDurMs = it }
            if (state == Player.STATE_BUFFERING) PlaybackLog.log("buffering en «${current?.title ?: "—"}» a los ${(controller?.currentPosition ?: 0) / 1000} s")
        }
        override fun onShuffleModeEnabledChanged(on: Boolean) { shuffle = on; queueVersion++; savePlayback() }
        override fun onRepeatModeChanged(mode: Int) { repeat = mode; savePlayback() }
        override fun onTimelineChanged(t: androidx.media3.common.Timeline, reason: Int) { queueVersion++; savePlayback() }
        override fun onPlayerError(e: androidx.media3.common.PlaybackException) {
            if (e.timestampMs == PlaybackSources.retryTimestamp) return // El servicio ya reintenta en progresivo.
            val causes = generateSequence<Throwable>(e) { it.cause }.mapNotNull { it.message?.take(140) }.distinct().joinToString(" ← ")
            handleError(e, "${e.errorCodeName}: $causes")
        }
    }

    init {
        val token = SessionToken(ctx, ComponentName(ctx, PlaybackService::class.java))
        val f = MediaController.Builder(ctx, token).buildAsync()
        f.addListener({
            controller = f.get().also {
                it.addListener(listener)
                isPlaying = it.isPlaying; shuffle = it.shuffleModeEnabled; repeat = it.repeatMode
                current = it.currentMediaItem?.toTrack()
            }
            if (!api.standalone || api.session.verifiedPlayback) restoreSaved()
            pending?.invoke(); pending = null
        }, MoreExecutors.directExecutor())
        // Posición al día aunque no cambie la pista (cada 10 s mientras reproduce)
        kotlinx.coroutines.MainScope().launch {
            while (true) { kotlinx.coroutines.delay(10_000); if (controller?.isPlaying == true) savePlayback() }
        }
    }

    /** Guarda cola, posición, origen y contexto de radio/Lua para recuperarlos al reabrir (una ranura por cuenta). */
    private var restoring = false
    private fun savePlayback() {
        if (restoring || api.session.sharedPlayback || JamOutput.room!=null) return
        val c = controller ?: return
        if (api.user == null || c.mediaItemCount == 0) return
        SavedPlayback.save(api.playbackKey, (0 until c.mediaItemCount).map { c.getMediaItemAt(it).toTrack() },
            c.currentMediaItemIndex, c.currentPosition, c.shuffleModeEnabled, c.repeatMode,
            origin, RadioState.id, RadioState.batch, RadioState.kind)
    }

    /** Página de origen persistente: reabre la app con la cola, la posición y de dónde venía, en pausa. */
    fun restoreSaved() {
        if (JamOutput.room!=null) return
        if (api.session.sharedPlayback) {
            SavedPlayback.clear(api.playbackKey)
            return
        }
        val c = controller ?: return
        if (c.mediaItemCount > 0) return
        val owner = api.session.user?.id ?: return
        val s = SavedPlayback.load(api.playbackKey) ?: return
        if (s.tracks.isEmpty()) return
        origin = s.origin
        retried.clear(); sameRetries.clear()
        restoring = true
        try {
            c.pause()
            c.setMediaItems(s.tracks.map { it.toItem() }, s.index.coerceIn(0, s.tracks.lastIndex), s.position.coerceAtLeast(0))
            c.shuffleModeEnabled = s.shuffle; c.repeatMode = s.repeat
            c.prepare()
        } finally { restoring = false }
        if (s.radioId != null) {
            RadioState.id = s.radioId; RadioState.batch = s.radioBatch; RadioState.kind = s.radioKind
            RadioState.owner = owner; RadioState.generation = api.generation
            RadioState.seen.clear(); RadioState.seen.addAll(s.tracks.map { it.id })
        }
        PlaybackLog.log("restaurada la cola guardada (${s.tracks.size} pistas) en ${s.position / 1000} s")
    }

    val position: Long get() = controller?.currentPosition ?: 0
    val bufferedMs: Long get() = controller?.let { it.bufferedPosition - it.currentPosition } ?: 0L
    val duration: Long get() = controller?.duration?.takeIf { it > 0 } ?: 0

    fun play(tracks: List<Track>, index: Int, origin: PlayOrigin? = null) {
        if (JamOutput.room!=null) return JamOutput.select(tracks.map { it.toItem() },index)
        if (ConnectOutput.current != null) return ConnectOutput.replaceQueue(tracks.map { it.toItem() }, index, false)
        selectionGeneration++; radioRequest?.cancel(); RadioState.clear()
        this.origin = origin
        PlaybackLog.log("usuario: reproducir lista (${tracks.size} pistas) desde «${tracks.getOrNull(index)?.title}»")
        if (tracks.isEmpty()) return
        val c = controller ?: run { pending = { play(tracks, index, origin) }; return }
        retried.clear(); sameRetries.clear()
        c.setMediaItems(tracks.map { it.toItem() }, index.coerceIn(0, tracks.lastIndex), 0)
        c.prepare(); c.play()
    }

    /**
     * Buscar: reproduce la semilla al instante y prepara en silencio una radio de similares.
     * Cuando llega, se añaden al final sin cortar; si el usuario elige otra cosa, se descarta.
     * Sin avisos: el fallo o el límite no afectan a la canción que ya suena.
     */
    fun playSeedWithRadio(t: Track) {
        play(listOf(t), 0)
        if (JamOutput.room!=null || ConnectOutput.current != null || !api.personalizationAvailable) return
        val gen = api.generation
        val owner = api.session.user?.id ?: return
        val selection = selectionGeneration
        RadioState.preparing = true
        radioRequest = radioScope.launch {
            try {
                val radio = api.startRadio(t, java.util.UUID.randomUUID().toString())
                if (api.generation != gen || api.session.user?.id != owner || selectionGeneration != selection) return@launch
                val c = controller ?: return@launch
                val known = (0 until c.mediaItemCount).map { c.getMediaItemAt(it).mediaId }.toHashSet()
                val fresh = radio.tracks.filter { known.add(it.id) }
                if (fresh.isNotEmpty()) c.addMediaItems(fresh.map { it.toItem() })
                if (api.generation != gen || selectionGeneration != selection) return@launch
                RadioState.id = radio.id; RadioState.batch = radio.batch; RadioState.kind = "radio"
                RadioState.owner = owner; RadioState.generation = gen
                RadioState.seen.clear(); RadioState.seen.addAll(radio.tracks.map { it.id }); RadioState.seen.add(t.id)
            } catch (e: kotlinx.coroutines.CancellationException) { throw e }
            catch (_: Exception) { /* silencioso: la semilla sigue sonando */ }
            finally { RadioState.preparing = false }
        }
    }

    fun startRadio(seed: Track) {
        radioRequest?.cancel()
        val gen = api.generation; val owner = api.session.user?.id ?: return
        val selection = selectionGeneration; val radioEpoch = RadioState.epoch; val playingId = controller?.currentMediaItem?.mediaId
        RadioState.preparing = true
        radioRequest = radioScope.launch {
            try {
                val radio = api.startRadio(seed, java.util.UUID.randomUUID().toString())
                if (api.generation != gen || api.session.user?.id != owner || selectionGeneration != selection || RadioState.epoch != radioEpoch || controller?.currentMediaItem?.mediaId != playingId) return@launch
                val c = controller ?: return@launch
                val related = radio.tracks.filter { it.id != seed.id }
                if (related.isEmpty()) throw Exception("No hay canciones relacionadas disponibles")
                if (c.currentMediaItem?.mediaId == seed.id) {
                    val at = c.currentMediaItemIndex
                    c.removeMediaItems(at + 1, c.mediaItemCount)
                    if (at > 0) c.removeMediaItems(0, at)
                    c.shuffleModeEnabled = false; c.repeatMode = Player.REPEAT_MODE_OFF
                    c.addMediaItems(related.map { it.toItem() })
                } else {
                    selectionGeneration++
                    c.shuffleModeEnabled = false; c.repeatMode = Player.REPEAT_MODE_OFF
                    c.setMediaItems((listOf(seed) + related).map { it.toItem() }, 0, 0); c.prepare(); c.play()
                }
                origin = PlayOrigin.ai(radio.id, "Radio de ${seed.title}")
                RadioState.id = radio.id; RadioState.batch = radio.batch; RadioState.kind = "radio"; RadioState.owner = owner; RadioState.generation = gen
                RadioState.seen.clear(); RadioState.seen.addAll(radio.tracks.map { it.id })
            } catch (e: kotlinx.coroutines.CancellationException) { throw e }
            catch (e: Exception) { if (api.generation == gen) lastError = e.message ?: "No se pudo preparar la radio" }
            finally { RadioState.preparing = false }
        }
    }

    /** Reproduce una selección local de DJ Lua (servidor Rust): la cola es la del mezclador, sin continuación en servidor. */
    fun playMix(mix: net.duomusic.app.data.LuaMix, index: Int = 0) {
        if (mix.tracks.isEmpty()) return
        PlaybackLog.log("usuario: reproducir selección de Lua «${mix.title}» (${mix.tracks.size} pistas) desde la ${index + 1}ª")
        play(mix.tracks, index, PlayOrigin.lua(mix.id, mix.title))
    }

    /** Reproduce una selección de DJ Lua y deja el contexto para que Autoplay pida las tandas siguientes (/dj/next). */
    fun playDj(selection: net.duomusic.app.data.AiCollection, index: Int = 0) {
        if (selection.tracks.isEmpty()) return
        radioRequest?.cancel()
        val gen = api.generation
        PlaybackLog.log("usuario: reproducir selección de Lua «${selection.title}» (${selection.tracks.size} pistas, tanda ${selection.batch}) desde la ${index + 1}ª")
        val c = controller ?: return
        selectionGeneration++
        retried.clear(); sameRetries.clear()
        c.shuffleModeEnabled = false; c.repeatMode = Player.REPEAT_MODE_OFF
        c.setMediaItems(selection.tracks.map { it.toItem() }, index.coerceIn(0, selection.tracks.lastIndex), 0)
        c.prepare(); c.play()
        origin = PlayOrigin.ai(selection.id, selection.title.ifEmpty { "Selección de Lua" })
        RadioState.id = selection.id; RadioState.batch = selection.batch; RadioState.kind = "dj"
        RadioState.owner = api.session.user?.id ?: ""; RadioState.generation = gen
        RadioState.seen.clear(); RadioState.seen.addAll(selection.tracks.map { it.id })
    }

    fun playShuffled(tracks: List<Track>, origin: PlayOrigin? = null) {
        if (tracks.isEmpty()) return
        if (JamOutput.room!=null) return JamOutput.select(tracks.map { it.toItem() },tracks.indices.random(),true)
        if (ConnectOutput.current != null) return ConnectOutput.replaceQueue(tracks.map { it.toItem() }, tracks.indices.random(), true)
        val c = controller ?: run { pending = { playShuffled(tracks, origin) }; return }
        c.shuffleModeEnabled = true
        play(tracks, tracks.indices.random(), origin)
    }

    /** Detiene y vacía la cola (al cerrar sesión). */
    fun stop() {
        ConnectOutput.endSession()
        savePlayback()
        restoring = true
        try {
            pending = null
            selectionGeneration++; radioRequest?.cancel(); RadioState.clear(); origin = null
            controller?.let { it.pause(); it.stop(); it.clearMediaItems() }
            current = null; isPlaying = false
        } finally { restoring = false }
    }

    fun toggle() {
        JamOutput.room?.let { return JamOutput.control(if(it.clock.playing)"pause" else "play") }
        controller?.let {
            if (it.isPlaying) it.pause() else {
                if (it.playbackState == Player.STATE_IDLE) it.prepare()
                it.play()
            }
        }
    }
    fun next() { if(JamOutput.room!=null)return JamOutput.control("next"); controller?.seekToNextMediaItem() }
    fun previous() { if(JamOutput.room!=null)return JamOutput.control("previous"); controller?.let { if (it.currentPosition > 3000) it.seekTo(0) else it.seekToPreviousMediaItem() } }
    fun seekTo(ms: Long) { if(JamOutput.room!=null)return JamOutput.control("seek",ms); controller?.seekTo(ms) }
    fun toggleShuffle() { controller?.let { it.shuffleModeEnabled = !it.shuffleModeEnabled } }
    fun cycleRepeat() {
        controller?.let {
            it.repeatMode = when (it.repeatMode) { Player.REPEAT_MODE_OFF -> Player.REPEAT_MODE_ALL; Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE; else -> Player.REPEAT_MODE_OFF }
        }
    }
    fun addNext(t: Track) { if(JamOutput.room!=null){JamOutput.transport?.add(t.toItem(),true);return};controller?.let { if (it.mediaItemCount == 0) play(listOf(t), 0) else it.addMediaItem(it.currentMediaItemIndex + 1, t.toItem()) } }
    fun addToQueue(t: Track) { if(JamOutput.room!=null){JamOutput.transport?.add(t.toItem());return};controller?.let { if (it.mediaItemCount == 0) play(listOf(t), 0) else it.addMediaItem(t.toItem()) } }
    fun skipTo(i: Int) { controller?.let { it.seekToDefaultPosition(i); it.play() } }

    // ---- Edición de la cola (posiciones dentro de upcoming(), 0 = la primera pendiente) ----
    // El orden de barajado solo lo puede tocar el ExoPlayer del servicio, así que las ediciones
    // viajan como comando de sesión y QueueOps las aplica con la misma lógica que ConnectRemote.

    private fun queueEdit(args: android.os.Bundle) {
        controller?.sendCustomCommand(SessionCommand(QueueOps.COMMAND, android.os.Bundle.EMPTY), args)
    }

    /** Quita la pendiente número [k] del orden de reproducción. La que suena nunca se toca. */
    fun removePending(k: Int) { queueEdit(QueueOps.request(QueueOps.OP_REMOVE, mapOf("pos" to k))) }

    /** Mueve la pendiente de la posición [from] a [to] del orden de reproducción. */
    fun movePending(from: Int, to: Int) {
        if (from != to && from >= 0) queueEdit(QueueOps.request(QueueOps.OP_MOVE, mapOf("from" to from, "to" to to)))
    }

    /** Quita todas las pendientes (lo que va después de la pista actual en el orden de reproducción). */
    fun clearPending() { queueEdit(QueueOps.request(QueueOps.OP_CLEAR)) }

    /** Cola en orden de reproducción real (respeta aleatorio). */
    fun upcoming(): List<Pair<Int, Track>> {
        val c = controller ?: return emptyList()
        val tl = c.currentTimeline
        if (tl.isEmpty) return emptyList()
        val out = ArrayList<Pair<Int, Track>>()
        var i = tl.getNextWindowIndex(c.currentMediaItemIndex, Player.REPEAT_MODE_OFF, c.shuffleModeEnabled)
        while (i != C.INDEX_UNSET && out.size < 100) {
            out.add(i to c.getMediaItemAt(i).toTrack())
            i = tl.getNextWindowIndex(i, Player.REPEAT_MODE_OFF, c.shuffleModeEnabled)
        }
        return out
    }

    /**
     * Estrategia ante un error de reproducción:
     *  1. Fallo de red/E-S (corte, timeout, 5xx, ticket caducado): se reintenta **la misma calidad**
     *     (hasta 2 veces) retomando en el mismo segundo.
     *  2. Si persiste, o es un fallo de formato/decodificación: se prueba a 320 kbps si el servidor permite convertir.
     *  3. Si tampoco funciona: se muestra el error y se pasa a la siguiente pista.
     */
    private val sameRetries = HashMap<String, Int>()
    private val retried = HashSet<String>()

    private fun handleError(e: androidx.media3.common.PlaybackException, detail: String) {
        val c = controller ?: return
        val id = c.currentMediaItem?.mediaId ?: return
        // 401 del audio: la sesión del core caducó o se revocó → login, sin saltar a la siguiente
        val http = generateSequence<Throwable>(e) { it.cause }.filterIsInstance<androidx.media3.datasource.HttpDataSource.InvalidResponseCodeException>().firstOrNull()
        if (http?.responseCode == 401) {
            // The interceptor already cleared the matching session. A late
            // error from a previous server must not invalidate its successor.
            if (api.session.token == null) { c.pause(); lastError = "UNAUTHENTICATED" }
            return
        }
        val isIo = e.errorCode in 2000..2999 || e.errorCode == androidx.media3.common.PlaybackException.ERROR_CODE_TIMEOUT
        val n = sameRetries[id] ?: 0
        PlaybackLog.log("⚠︎ error de reproducción en «${c.currentMediaItem?.mediaMetadata?.title}» a los ${c.currentPosition / 1000} s: $detail (${if (isIo) "red/E-S" else "formato/decodificación"}, intento ${n + 1})")
        if (isIo && n < 2) {
            sameRetries[id] = n + 1
            PlaybackLog.log("  → reintento con la misma calidad")
            reload(c, id, Playback.mediaUri(id))        // misma calidad
            return
        }
        lastError = detail
        if (!api.session.access.transcode || id in retried || (api.currentQuality() == "320" && !api.spatialEnabled)) {
            PlaybackLog.log("  → SE OMITE la pista y se pasa a la siguiente (error irrecuperable)")
            if (c.hasNextMediaItem()) c.seekToNextMediaItem(); return
        }
        PlaybackLog.log("  → reintento a 320 kbps sin espacial")
        retried.add(id)
        reload(c, id, Playback.mediaUri(id, "320", false))
    }

    /** Sustituye la pista actual por [uri] y retoma en la misma posición. */
    private fun reload(c: MediaController, id: String, uri: Uri) {
        val pos = c.currentPosition
        val idx = c.currentMediaItemIndex
        val item = c.currentMediaItem!!.buildUpon().setUri(uri).build()
        c.replaceMediaItem(idx, item); c.prepare(); c.seekTo(idx, pos); c.play()
    }

    private fun Track.toItem(): MediaItem = MediaItem.Builder()
        .setMediaId(id)
        .setUri(Playback.mediaUri(id))
        .setMediaMetadata(
            MediaMetadata.Builder().setTitle(title).setArtist(artist).setAlbumTitle(album)
                .setArtworkUri(api.artwork(coverUrl).takeIf { it.isNotEmpty() }?.let(Uri::parse))
                .setExtras(Bundle().apply { putString("artistId", artistId); putString("albumId", albumId); putString("coverHi", coverUrlHi); putDouble("dur", duration); putBoolean("explicit",explicit)
                    putString("artistMain", mainArtistId)
                    putString("mSq", coverMotionUrl); putString("mTall", coverMotionTallUrl); putString("mSqP", coverMotionPoster); putString("mTallP", coverMotionTallPoster) }).build()
        ).build()

    private fun MediaItem.toTrack() = Track(
        id = mediaId, title = mediaMetadata.title?.toString() ?: "", artist = mediaMetadata.artist?.toString() ?: "",
        album = mediaMetadata.albumTitle?.toString() ?: "", coverUrl = mediaMetadata.artworkUri?.toString() ?: "",
        artistId = mediaMetadata.extras?.getString("artistId")?.ifEmpty { null } ?: mediaMetadata.extras?.getString("artistMain") ?: "",
        coverMotionUrl = mediaMetadata.extras?.getString("mSq") ?: "", coverMotionTallUrl = mediaMetadata.extras?.getString("mTall") ?: "",
        coverMotionPoster = mediaMetadata.extras?.getString("mSqP") ?: "", coverMotionTallPoster = mediaMetadata.extras?.getString("mTallP") ?: "", albumId = mediaMetadata.extras?.getString("albumId") ?: "", coverUrlHi = mediaMetadata.extras?.getString("coverHi") ?: "",
        duration = mediaMetadata.extras?.getDouble("dur") ?: 0.0, explicit = mediaMetadata.extras?.getBoolean("explicit") ?: false,
    )
}
