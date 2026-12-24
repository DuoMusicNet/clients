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
import androidx.media3.datasource.okhttp.OkHttpDataSource
import okhttp3.OkHttpClient
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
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
    val api = DuoApp.instance.api
    if (!api.animatedCovers || (!api.motionOnCellular && api.isMetered)) return false
    if ((ctx.getSystemService(Context.POWER_SERVICE) as PowerManager).isPowerSaveMode) return false
    return Settings.Global.getFloat(ctx.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) != 0f
}

/** Valida cada segmento HLS y cada redirección, no solo el manifiesto inicial. */
@OptIn(UnstableApi::class)
private val motionSources by lazy {
    val app = DuoApp.instance
    val client = OkHttpClient.Builder().followSslRedirects(false).addNetworkInterceptor { chain ->
        val request = chain.request()
        if (app.api.mediaUrl(request.url.toString()).isEmpty()) throw java.io.IOException("URL de vídeo no válida")
        val builder = request.newBuilder().removeHeader("Authorization")
        app.api.session.authorization(request.url)?.let { builder.header("Authorization", "Bearer $it") }
        chain.proceed(builder.build())
    }.build()
    DefaultMediaSourceFactory(CacheDataSource.Factory().setCache(app.motionCache)
        .setCacheKeyFactory { spec ->
            val key = spec.key ?: spec.uri.toString()
            val url = spec.uri.toString().toHttpUrlOrNull()
            if (url != null && app.api.session.profile.accepts(url)) "${app.api.profileKey}:$key" else key
        }
        .setUpstreamDataSourceFactory(OkHttpDataSource.Factory(client)))
}

/**
 * Vídeo HLS en bucle, mudo. Muestra el frame fijo ([poster]) y funde al vídeo cuando ya pinta el primer fotograma.
 * Con [playing] = false se pausa (reproductor cerrado) y al salir de la composición se libera el decodificador.
 */
@OptIn(UnstableApi::class)
@Composable
fun MotionVideo(url: String, poster: String?, playing: Boolean, modifier: Modifier = Modifier) {
    val ctx = LocalContext.current
    val api = DuoApp.instance.api
    val video = api.mediaUrl(url)
    val image = api.artwork(poster.orEmpty())
    if (video.isEmpty() || !motionAllowed(ctx)) {
        AsyncImage(image, null, modifier, contentScale = ContentScale.Crop)
        return
    }
    var ready by remember(video) { mutableStateOf(false) }
    val player = remember(video) {
        ExoPlayer.Builder(ctx).setMediaSourceFactory(motionSources).build().apply {
            volume = 0f
            repeatMode = Player.REPEAT_MODE_ONE
            trackSelectionParameters = trackSelectionParameters.buildUpon().setMaxVideoSize(1080, 1440).setMaxVideoBitrate(6_000_000).build()   // sin variantes enormes: menos batería
            addListener(object : Player.Listener { override fun onRenderedFirstFrame() { ready = true } })
            setMediaItem(MediaItem.fromUri(video)); prepare()
        }
    }
    DisposableEffect(player) { onDispose { player.release() } }
    LaunchedEffect(player, playing) { player.playWhenReady = playing && motionAllowed(ctx) }
    val fade by animateFloatAsState(if (ready) 1f else 0f, tween(SysAnim.medium), label = "motionFade")
    Box(modifier) {
        if (image.isNotEmpty()) AsyncImage(image, null, Modifier.matchParentSize(), contentScale = ContentScale.Crop)
        AndroidView({ c -> (LayoutInflater.from(c).inflate(R.layout.motion_player, null) as PlayerView).also { it.player = player } },
            Modifier.matchParentSize().alpha(fade), update = { if (it.player !== player) it.player = player })
    }
}
