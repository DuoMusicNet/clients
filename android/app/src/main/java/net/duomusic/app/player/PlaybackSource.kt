package net.duomusic.app.player

import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Timeline
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.datasource.TransferListener
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.dash.DashMediaSource
import androidx.media3.exoplayer.dash.manifest.DashManifestParser
import androidx.media3.exoplayer.drm.DefaultDrmSessionManager
import androidx.media3.exoplayer.drm.FrameworkMediaDrm
import androidx.media3.exoplayer.drm.LocalMediaDrmCallback
import androidx.media3.exoplayer.source.CompositeMediaSource
import androidx.media3.exoplayer.source.MediaPeriod
import androidx.media3.exoplayer.source.MediaSource
import androidx.media3.exoplayer.upstream.Allocator
import kotlinx.coroutines.*
import kotlinx.coroutines.android.asCoroutineDispatcher
import net.duomusic.app.DuoApp
import net.duomusic.app.data.PlaybackInfo
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap

private data class Rendition(val session: Int, val id: String, val options: PlaybackOptions)

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal class PlaybackSources(
    private val progressive: MediaSource.Factory,
    private val network: DataSource.Factory,
) : MediaSource.Factory by progressive {
    private val failures = ConcurrentHashMap<Rendition, Long>()

    override fun createMediaSource(mediaItem: MediaItem): MediaSource =
        if (mediaItem.localConfiguration?.uri?.scheme == Playback.SCHEME) Pending(mediaItem)
        else progressive.createMediaSource(mediaItem)

    private fun failed(key: Rendition, reason: String) {
        failures[key] = SystemClock.elapsedRealtime() + 300_000
        PlaybackLog.log("DASH: $reason → audio progresivo")
    }

    fun retry(player: ExoPlayer, error: PlaybackException) {
        val item = player.currentMediaItem ?: return
        val key = item.localConfiguration?.tag as? Rendition ?: return
        if (key.session != DuoApp.instance.api.generation || player.playerError !== error) return
        failed(key, error.errorCodeName)
        retryTimestamp = error.timestampMs
        val index = player.currentMediaItemIndex
        val position = player.currentPosition
        player.replaceMediaItem(index, item.buildUpon().setTag(null).setMimeType(null).build())
        player.seekTo(index, position)
        player.prepare()
    }

    companion object {
        @Volatile var retryTimestamp = Long.MIN_VALUE
            private set
    }

    // ExoPlayer prepara cada entrada bajo demanda, incluida la siguiente. Solo su hilo
    // de reproducción instala la fuente hija; liberar la entrada cancela también el POST.
    private inner class Pending(private val item: MediaItem) : CompositeMediaSource<Unit>() {
        private var job: Job? = null
        private var child: MediaSource? = null
        private var preparationError: IOException? = null
        override fun getMediaItem() = item

        override fun maybeThrowSourceInfoRefreshError() {
            preparationError?.let { throw it }
            super.maybeThrowSourceInfoRefreshError()
        }

        override fun prepareSourceInternal(listener: TransferListener?) {
            super.prepareSourceInternal(listener)
            val dispatcher = Handler(Looper.myLooper()!!).asCoroutineDispatcher()
            val errors = CoroutineExceptionHandler { _, cause ->
                preparationError = IOException("No se pudo preparar la pista", cause)
            }
            job = CoroutineScope(dispatcher + errors).launch {
                val dash = withContext(Dispatchers.IO) { resolve(item) }
                if (dash != null) {
                    child = dash.first
                    Playback.info[item.mediaId] = dash.second
                    try {
                        prepareChildSource(Unit, dash.first)
                        return@launch
                    } catch (e: RuntimeException) {
                        failed(dash.first.mediaItem.localConfiguration!!.tag as Rendition, e.javaClass.simpleName)
                        releaseChildSource(Unit)
                    }
                }
                Playback.info.remove(item.mediaId)
                child = progressive.createMediaSource(item)
                prepareChildSource(Unit, child!!)
            }
        }

        override fun onChildSourceInfoRefreshed(id: Unit, source: MediaSource, timeline: Timeline) = refreshSourceInfo(timeline)
        override fun createPeriod(id: MediaSource.MediaPeriodId, allocator: Allocator, startPositionUs: Long) =
            child!!.createPeriod(id, allocator, startPositionUs)
        override fun releasePeriod(period: MediaPeriod) = child!!.releasePeriod(period)
        override fun releaseSourceInternal() {
            job?.cancel()
            super.releaseSourceInternal()
            child = null
            preparationError = null
        }
    }

    private suspend fun resolve(item: MediaItem): Pair<MediaSource, Playback.StreamInfo>? {
        val app = DuoApp.instance
        val api = app.api
        val uri = item.localConfiguration!!.uri
        val gen = api.generation
        val id = item.mediaId
        if (uri.getQueryParameter("session") != gen.toString() || api.user == null || app.downloads.local(id) != null) return null
        val options = Playback.options(uri)
        val key = Rendition(gen, id, options)
        val now = SystemClock.elapsedRealtime()
        failures.entries.removeIf { it.value <= now }
        if (key in failures.keys) return null
        val descriptor = try {
            withTimeoutOrNull(12_000) {
                api.playback(id, options.quality, options.format, options.layout, options.spatial)
            }
        } catch (e: Exception) {
            currentCoroutineContext().ensureActive()
            null
        } ?: return null
        if (!descriptor.useDash() || gen != api.generation) return null
        return try {
            // FrameworkMediaDrm usa el UUID de PSSH común para ClearKey antes de API 27.
            if (android.os.Build.VERSION.SDK_INT >= 27 && !android.media.MediaDrm.isCryptoSchemeSupported(C.CLEARKEY_UUID)) {
                failed(key, "ClearKey no disponible")
                return null
            }
            val base = "${api.base}/"
            val xml = normalizeMpd(descriptor.manifest!!, base)
            val manifest = DashManifestParser().parse(Uri.parse(base), xml.byteInputStream())
            val callback = LocalMediaDrmCallback(clearKeyResponse(descriptor.keys).toByteArray())
            val drm = DefaultDrmSessionManager.Builder()
                .setUuidAndExoMediaDrmProvider(C.CLEARKEY_UUID, FrameworkMediaDrm.DEFAULT_PROVIDER)
                .build(callback)
            val segments = ResolvingDataSource.Factory(network) { spec ->
                val url = spec.uri.toString().toHttpUrlOrNull()
                if (url == null || !url.encodedPath.startsWith("/api/v1/audio/") ||
                    api.session.authorization(url) == null || gen != api.generation) throw IOException("Segmento DASH no permitido")
                spec
            }
            val source = DashMediaSource.Factory(segments).setDrmSessionManagerProvider { drm }
                .createMediaSource(manifest, item.buildUpon().setTag(key).build())
            source to descriptor.info.streamInfo()
        } catch (e: Exception) {
            failed(key, e.javaClass.simpleName)
            null
        }
    }

    private fun PlaybackInfo.streamInfo(): Playback.StreamInfo {
        val level = spatial?.content.orEmpty().takeUnless { it in listOf("0", "false", "null") }.orEmpty()
        return Playback.StreamInfo(codec ?: sourceCodec.orEmpty(), bitrate ?: 0, sampleRate ?: 0,
            level.isNotEmpty(), level.substringAfterLast('_', "").lowercase())
    }
}
