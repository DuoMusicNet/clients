package net.duomusic.app.player

import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaLibraryService
import androidx.media3.session.MediaLibraryService.MediaLibrarySession
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionResult
import androidx.media3.datasource.ResolvingDataSource
import net.duomusic.app.DuoApp

/** Servicio de reproducción: ExoPlayer con la sesión (cookie) del usuario; notificación y pantalla de bloqueo vía MediaSession. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
class PlaybackService : MediaLibraryService() {
    private val browserScope=MainScope()
    private var session: MediaLibrarySession? = null
    private var connect: ConnectRemote? = null
    private var autoplay: Autoplay? = null
    private var listenHistory: ListenHistory? = null

    override fun onCreate() {
        super.onCreate()
        // Cadena: Resolver (duomusic:// → /api/v1/audio) → cabeceras de variante → caché de disco → red (OkHttp con Bearer)
        val network = OkHttpDataSource.Factory(DuoApp.instance.api.client)
        val cached = androidx.media3.datasource.cache.CacheDataSource.Factory()
            .setCache(DuoApp.instance.audioCache)
            .setUpstreamDataSourceFactory(network)
            .setFlags(androidx.media3.datasource.cache.CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR)
        val sources = androidx.media3.datasource.DefaultDataSource.Factory(this, Playback.InfoCapturingFactory(cached))
        val http = ResolvingDataSource.Factory(sources, Playback.resolver)

        // Descarga por delante: hasta 10 min (la canción entera y la siguiente) y arranque rápido
        val load = androidx.media3.exoplayer.DefaultLoadControl.Builder()
            .setBufferDurationsMs(120_000, 600_000, 1_500, 3_000)
            .setTargetBufferBytes(96 * 1024 * 1024)
            .setPrioritizeTimeOverSizeThresholds(true)
            .build()
        val playbackSources = PlaybackSources(DefaultMediaSourceFactory(http, Fmp4SeekingExtractorsFactory(sources)), network)
        val player = ExoPlayer.Builder(this)
            .setLoadControl(load)
            .setMediaSourceFactory(playbackSources)
            .setAudioAttributes(AudioAttributes.Builder().setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).setUsage(C.USAGE_MEDIA).build(), true)
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .build()
        connect = ConnectRemote(player)
        autoplay = Autoplay(player)
        listenHistory = ListenHistory(player)
        // Tocar la notificación / pantalla de bloqueo abre la app
        val open = android.app.PendingIntent.getActivity(
            this, 0,
            android.content.Intent(this, net.duomusic.app.MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_SINGLE_TOP or android.content.Intent.FLAG_ACTIVITY_CLEAR_TOP),
            android.app.PendingIntent.FLAG_IMMUTABLE or android.app.PendingIntent.FLAG_UPDATE_CURRENT,
        )
        player.addListener(object : androidx.media3.common.Player.Listener {
            override fun onPlayerError(error: androidx.media3.common.PlaybackException) = playbackSources.retry(player, error)
            override fun onMediaItemTransition(item: androidx.media3.common.MediaItem?, reason: Int) { Playback.updateNear(player); autoplay?.refresh() }
            override fun onTimelineChanged(t: androidx.media3.common.Timeline, reason: Int) { Playback.updateNear(player); autoplay?.refresh() }
            override fun onShuffleModeEnabledChanged(on: Boolean) { Playback.updateNear(player); autoplay?.refresh() }
            override fun onPlayWhenReadyChanged(ready: Boolean, reason: Int) { if (ready) autoplay?.refresh() }
            override fun onRepeatModeChanged(repeatMode: Int) { autoplay?.refresh() }
        })
        // Solo en compilaciones de depuración: decodificador, formato de audio, huecos y errores en el log («EventLogger»)
        if (applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0) player.addAnalyticsListener(androidx.media3.exoplayer.util.EventLogger())
        session = MediaLibrarySession.Builder(this, player, object : CarLibrary(browserScope) {
                // Permite el comando de edición de cola (la app no puede tocar el orden de barajado por IPC)
                override fun onConnect(session: MediaSession, controller: MediaSession.ControllerInfo): MediaSession.ConnectionResult {
                    if (controller.uid!=android.os.Process.myUid() && !controller.isTrusted) return MediaSession.ConnectionResult.reject()
                    val base = super.onConnect(session, controller)
                    return MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                        .setAvailableSessionCommands(base.availableSessionCommands.buildUpon().add(SessionCommand(QueueOps.COMMAND, android.os.Bundle.EMPTY)).build())
                        .build()
                }
                override fun onCustomCommand(session: MediaSession, controller: MediaSession.ControllerInfo, command: SessionCommand, args: android.os.Bundle): com.google.common.util.concurrent.ListenableFuture<SessionResult> {
                    if (controller.uid==android.os.Process.myUid() && JamOutput.room==null && command.customAction == QueueOps.COMMAND && session.player is ExoPlayer) {
                        val error = QueueOps.edit(session.player as ExoPlayer, args)
                        if (error != null) PlaybackLog.log("edición de cola rechazada: $error")
                        return com.google.common.util.concurrent.Futures.immediateFuture(SessionResult(if (error == null) SessionResult.RESULT_SUCCESS else androidx.media3.session.SessionError.ERROR_NOT_SUPPORTED))
                    }
                    return super.onCustomCommand(session, controller, command, args)
                }
            }).setSessionActivity(open).build()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo) = session

    override fun onTaskRemoved(rootIntent: android.content.Intent?) {
        val p = session?.player
        if (p == null || !p.playWhenReady || p.mediaItemCount == 0) stopSelf()
    }

    override fun onDestroy() {
        browserScope.cancel()
        connect?.close(); connect = null
        listenHistory?.close(); listenHistory = null
        autoplay?.close(); autoplay = null
        session?.run { player.release(); release() }
        session = null
        super.onDestroy()
    }
}
