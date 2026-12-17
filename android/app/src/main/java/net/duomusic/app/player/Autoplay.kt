package net.duomusic.app.player

import android.net.Uri
import android.os.Bundle
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.ShuffleOrder
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import net.duomusic.app.DuoApp
import net.duomusic.app.data.Track

/** Prepara la continuación en el servicio, también cuando la app está en segundo plano. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
class Autoplay(private val player: ExoPlayer) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var job: Job? = null
    private var retryAt = 0L
    private var retrySeed = ""
    private val api get() = DuoApp.instance.api

    init {
        // A remote queue can change while the previous request is still active.
        // Its result is discarded below; recheck even if Media3 emits no further
        // timeline event, and retry temporary failures after retryAt expires.
        scope.launch {
            while (isActive) {
                delay(1000)
                refresh()
            }
        }
        // DJ Lua: la colección crece en el servidor; se incorpora en cuanto publica la tanda nueva,
        // sin esperar a que queden tres pistas (la guía: «incorporar primero las pistas de la ampliación»).
        scope.launch {
            while (isActive) {
                delay(5000)
                expandDj()
            }
        }
    }

    private var expanding = false

    /** Añade a la cola las pistas nuevas de la selección de Lua en curso (ids aún no vistos). */
    private fun expandDj() {
        if (JamOutput.room!=null)return
        val id = RadioState.id ?: return
        if (RadioState.kind != "dj" || RadioState.owner != api.session.user?.id || RadioState.generation != api.generation || expanding) return
        if (player.mediaItemCount == 0) return
        val gen = api.generation; val owner = RadioState.owner
        expanding = true
        scope.launch {
            try {
                val s = api.djStatus(id)
                if (s.batch <= RadioState.batch || RadioState.id != id || RadioState.kind != "dj" ||
                    RadioState.owner != owner || api.generation != gen || RadioState.owner != api.session.user?.id) return@launch
                val fresh = s.tracks.filter { RadioState.seen.add(it.id) }
                RadioState.batch = s.batch
                if (fresh.isEmpty()) return@launch
                val before = player.mediaItemCount
                player.addMediaItems(fresh.map { it.mediaItem() })
                if (player.shuffleModeEnabled) {
                    player.setShuffleOrder(ShuffleOrder.DefaultShuffleOrder((0 until player.mediaItemCount).toList().toIntArray(), System.currentTimeMillis()))
                }
                PlaybackLog.log("Lua: +${fresh.size} pistas a la cola (tanda ${s.batch}); ${before} → ${player.mediaItemCount}")
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* se reintenta en el siguiente ciclo */ }
            finally { expanding = false }
        }
    }

    fun refresh() {
        if (JamOutput.room!=null) { job?.cancel(); return }
        if (api.standalone) return
        if (RadioState.preparing) return   // radio silenciosa en preparación: nada de autoplay genérico
        if (RadioState.id != null && (RadioState.owner != api.session.user?.id || RadioState.generation != api.generation)) RadioState.clear()
        val radio = RadioState.id
        if ((radio == null && !api.autoplay) || !player.playWhenReady || player.repeatMode != Player.REPEAT_MODE_OFF ||
            player.mediaItemCount == 0 || job?.isActive == true ||
            (System.currentTimeMillis() < retryAt && player.currentMediaItem?.mediaId == retrySeed)) return
        if (radio != null && RadioState.batch >= 7) return
        val timeline = player.currentTimeline
        if (timeline.isEmpty || player.currentMediaItemIndex == C.INDEX_UNSET) return
        val shuffled = player.shuffleModeEnabled
        // The periodic check must remain cheap for a long album/playlist.
        var lookAhead = player.currentMediaItemIndex
        for (step in 0 until 3) {
            lookAhead = timeline.getNextWindowIndex(lookAhead, Player.REPEAT_MODE_OFF, shuffled)
            if (lookAhead == C.INDEX_UNSET) break
        }
        if (lookAhead != C.INDEX_UNSET) return
        val playbackOrder = mutableListOf<Int>()
        var index = timeline.getFirstWindowIndex(shuffled)
        while (index != C.INDEX_UNSET && playbackOrder.size < player.mediaItemCount) {
            playbackOrder.add(index)
            index = timeline.getNextWindowIndex(index, Player.REPEAT_MODE_OFF, shuffled)
        }
        val pos = playbackOrder.indexOf(player.currentMediaItemIndex)
        if (pos < 0 || playbackOrder.size - pos > 3) return
        val signature = (0 until player.mediaItemCount).map { player.getMediaItemAt(it).mediaId }
        val seeds = playbackOrder.subList(maxOf(0, pos - 4), pos + 1).map { i ->
            val item = player.getMediaItemAt(i)
            Track(id = item.mediaId, title = item.mediaMetadata.title?.toString().orEmpty(), artist = item.mediaMetadata.artist?.toString().orEmpty())
        }
        val generation = api.generation
        val seedId = seeds.last().id
        job = scope.launch {
            try {
                val radioReply = radio?.let {
                    if (RadioState.kind == "dj") api.nextDj(it, RadioState.batch + 1, signature.takeLast(500))
                    else api.nextRadio(it, RadioState.batch + 1, signature.takeLast(500))
                }
                val result = radioReply?.tracks ?: api.autoplay(seeds, signature.takeLast(500))
                val current = (0 until player.mediaItemCount).map { player.getMediaItemAt(it).mediaId }
                if ((radio == null && !api.autoplay) || radio != RadioState.id || !player.playWhenReady || player.repeatMode != Player.REPEAT_MODE_OFF ||
                    api.generation != generation || player.currentMediaItem?.mediaId != seedId || player.shuffleModeEnabled != shuffled || current != signature) return@launch
                val known = signature.toHashSet()
                val tracks = result.filter { known.add(it.id) }
                if (radioReply != null) { RadioState.batch = radioReply.batch; RadioState.seen.addAll(tracks.map { it.id }) }
                if (tracks.isEmpty()) { retryAt = System.currentTimeMillis() + 60_000; retrySeed = seedId; return@launch }
                val trim = if (signature.size > 500) maxOf(0, pos - 100) else 0
                val removed = playbackOrder.take(trim).sorted()
                val remainingOrder = playbackOrder.drop(trim).map { old -> old - removed.count { it < old } }
                removed.asReversed().forEach { player.removeMediaItem(it) }
                val previousSize = player.mediaItemCount
                player.addMediaItems(tracks.map { it.mediaItem() })
                if (shuffled) {
                    val nextOrder = (remainingOrder + (previousSize until previousSize + tracks.size)).toIntArray()
                    player.setShuffleOrder(ShuffleOrder.DefaultShuffleOrder(nextOrder, System.currentTimeMillis()))
                }
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { retryAt = System.currentTimeMillis() + 60_000; retrySeed = seedId }
        }
    }

    private fun Track.mediaItem() = MediaItem.Builder().setMediaId(id).setUri(Playback.mediaUri(id)).setMediaMetadata(
        MediaMetadata.Builder().setTitle(title).setArtist(artist).setAlbumTitle(album)
            .setArtworkUri(coverUrl.takeIf { it.isNotEmpty() }?.let(Uri::parse))
            .setExtras(Bundle().apply { putString("artistId", artistId); putString("artistMain", mainArtistId); putString("albumId", albumId); putString("coverHi", coverUrlHi); putDouble("dur", duration) }).build()
    ).build()

    fun close() { scope.cancel() }
}
