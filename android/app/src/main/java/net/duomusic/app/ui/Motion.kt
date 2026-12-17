package net.duomusic.app.ui

import android.content.Context
import android.os.PowerManager
import android.provider.Settings
import android.view.LayoutInflater
import androidx.annotation.OptIn
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.datasource.cache.CacheDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.ui.PlayerView
import coil.compose.AsyncImage
import net.duomusic.app.DuoApp
import net.duomusic.app.R

/**
 * ¿Se pueden mostrar carátulas animadas ahora? Respeta el ajuste, el ahorro de batería, los datos móviles
 * y «quitar animaciones» del sistema (escala de animación a 0).
 */
fun motionAllowed(ctx: Context): Boolean {
    if (!DuoApp.instance.api.animatedCovers || DuoApp.instance.api.isMetered) return false
    if ((ctx.getSystemService(Context.POWER_SERVICE) as PowerManager).isPowerSaveMode) return false
    return Settings.Global.getFloat(ctx.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) != 0f
}

/** Los bucles se leen a través de una caché de disco propia: la segunda vez no tocan la red. Son públicos (sin Bearer). */
@OptIn(UnstableApi::class)
private val motionSources by lazy {
    DefaultMediaSourceFactory(CacheDataSource.Factory().setCache(DuoApp.instance.motionCache)
        .setUpstreamDataSourceFactory(DefaultHttpDataSource.Factory().setAllowCrossProtocolRedirects(true)))
}

/**
 * Vídeo HLS en bucle, mudo. Muestra el frame fijo ([poster]) y funde al vídeo cuando ya pinta el primer fotograma.
 * Con [playing] = false se pausa (reproductor cerrado) y al salir de la composición se libera el decodificador.
 */
@OptIn(UnstableApi::class)
@Composable
fun MotionVideo(url: String, poster: String?, playing: Boolean, modifier: Modifier = Modifier) {
    val ctx = LocalContext.current
    var ready by remember(url) { mutableStateOf(false) }
    val player = remember(url) {
        ExoPlayer.Builder(ctx).setMediaSourceFactory(motionSources).build().apply {
            volume = 0f
            repeatMode = Player.REPEAT_MODE_ONE
            trackSelectionParameters = trackSelectionParameters.buildUpon().setMaxVideoSize(1080, 1440).setMaxVideoBitrate(6_000_000).build()   // sin variantes enormes: menos batería
            addListener(object : Player.Listener { override fun onRenderedFirstFrame() { ready = true } })
            setMediaItem(MediaItem.fromUri(url)); prepare()
        }
    }
    DisposableEffect(player) { onDispose { player.release() } }
    LaunchedEffect(player, playing) { player.playWhenReady = playing }
    val fade by animateFloatAsState(if (ready) 1f else 0f, tween(SysAnim.medium), label = "motionFade")
    Box(modifier) {
        if (!poster.isNullOrEmpty()) AsyncImage(poster, null, Modifier.matchParentSize(), contentScale = ContentScale.Crop)
        AndroidView({ c -> (LayoutInflater.from(c).inflate(R.layout.motion_player, null) as PlayerView).also { it.player = player } },
            Modifier.matchParentSize().alpha(fade), update = { if (it.player !== player) it.player = player })
    }
}
