package net.duomusic.app.player

import android.net.Uri
import androidx.media3.common.C
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.datasource.TransferListener
import net.duomusic.app.DuoApp
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap

/**
 * La fuente elige DASH o audio progresivo. El interceptor OkHttp compartido añade el Bearer.
 *
 * Los MediaItem llevan `duomusic://t/<id>`: la calidad (Wi‑Fi o datos) y el espacial se deciden al abrir la pista.
 */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
object Playback {
    /** Variante servida, leída de las cabeceras `X-Amazon-Codec`, `X-Amazon-Bitrate` y `X-Amazon-Spatial`. */
    data class StreamInfo(val codec: String, val bitrate: Int, val sampleRate: Int, val atmos: Boolean, val atmosLevel: String)
    val info = ConcurrentHashMap<String, StreamInfo>()
    /** Variante de cada pista ya descargada (clave de caché → códec|bitrate|espacial), para cuando suena desde la caché. */
    private val known by lazy { DuoApp.instance.getSharedPreferences("stream_info", android.content.Context.MODE_PRIVATE) }

    /** Siguientes pistas en orden real de reproducción: se mandan en `next=` para que el servidor las precaliente. */
    @Volatile var upcoming: List<String> = emptyList()

    fun updateNear(player: androidx.media3.common.Player) {
        val tl = player.currentTimeline
        if (tl.isEmpty) { upcoming = emptyList(); return }
        val ids = ArrayList<String>()
        var i = player.currentMediaItemIndex
        while (ids.size < 3) {
            i = if (i == C.INDEX_UNSET) break else tl.getNextWindowIndex(i, androidx.media3.common.Player.REPEAT_MODE_OFF, player.shuffleModeEnabled)
            if (i == C.INDEX_UNSET) break
            ids.add(player.getMediaItemAt(i).mediaId)
        }
        upcoming = ids
    }

    const val SCHEME = "duomusic"
    fun mediaUri(id: String, quality: String = "auto", spatial: Boolean? = null): Uri =
        Uri.Builder().scheme(SCHEME).authority("t").appendPath(id)
            .appendQueryParameter("session", DuoApp.instance.api.generation.toString())
            .appendQueryParameter("quality", quality).appendQueryParameter("spatial", spatial?.let { if (it) "1" else "0" } ?: "auto").build()

    /** Resuelve `duomusic://t/<id>` a la URL del core. La clave de caché es la pista + variante, no la URL (que lleva `next=`). */
    fun cacheKey(uri: Uri): String {
        val api = DuoApp.instance.api
        return listOf(uri.lastPathSegment, uri.getQueryParameter("quality"), uri.getQueryParameter("spatial") ?: "0",
            uri.getQueryParameter("layout") ?: "1", api.profileKey, api.session.access.transcode).joinToString("|")
    }

    internal fun options(u: Uri): PlaybackOptions {
        val api = DuoApp.instance.api
        val q = u.getQueryParameter("quality").let { if (it == null || it == "auto") api.currentQuality() else it }
        val sp = u.getQueryParameter("spatial").let { if (it == "auto") api.spatialEnabled else it == "1" }
        return playbackOptions(q, api.session.access.transcode, sp)
    }

    val resolver = object : ResolvingDataSource.Resolver {
        override fun resolveDataSpec(dataSpec: DataSpec): DataSpec {
            val u = dataSpec.uri
            if (u.scheme != SCHEME) {
                if (u.scheme !in listOf("https","http")) throw IOException("Origen de audio no permitido")
                return dataSpec
            }
            val id = u.lastPathSegment ?: throw IOException("id inválido")
            val api = DuoApp.instance.api
            if (api.user == null || u.getQueryParameter("session") != api.generation.toString()) throw IOException("La sesión ha cambiado")
            DuoApp.instance.downloads.local(id)?.let { file ->
                return dataSpec.buildUpon().setUri(Uri.fromFile(file)).setKey(null).build()
            }
            // «auto» = decidir ahora según la red (Wi‑Fi o datos) y los ajustes
            val options = options(u)
            val url = api.audioUrl(id, options.quality, options.spatial == true, upcoming.filter { it != id })
            if (DuoApp.instance.applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0) android.util.Log.d("Audio", "origen ${Uri.parse(url).host}")   // solo depuración, sin ruta ni credenciales
            return dataSpec.buildUpon().setUri(Uri.parse(url)).setKey(cacheKey(Uri.parse(url))).build()
        }
    }

    /** Anota la variante servida a partir de las cabeceras de la respuesta (solo en lecturas de red, no de caché). */
    class InfoCapturingFactory(private val upstream: DataSource.Factory) : DataSource.Factory {
        override fun createDataSource(): DataSource = object : DataSource {
            private val up = upstream.createDataSource()
            override fun addTransferListener(l: TransferListener) = up.addTransferListener(l)
            override fun open(dataSpec: DataSpec): Long {
                val n = up.open(dataSpec)
                val id = dataSpec.key?.substringBefore('|')
                val h = up.responseHeaders
                fun header(name: String) = h.entries.firstOrNull { it.key.equals(name, true) }?.value?.firstOrNull()
                val codec = header("X-Audio-Codec") ?: header("X-Amazon-Codec")
                val bitrate = header("X-Audio-Bitrate") ?: header("X-Amazon-Bitrate")
                val key = dataSpec.key
                if (id != null && key != null) {
                    if (codec != null) {
                        val spatial = (header("X-Audio-Spatial") ?: header("X-Amazon-Spatial")).orEmpty()      // p. ej. SPATIAL_ATMOS_HIGH
                        info[id] = StreamInfo(codec, bitrate?.toIntOrNull() ?: 0, header("X-Audio-Sample-Rate")?.toIntOrNull() ?: 0,
                            spatial.isNotEmpty(), spatial.substringAfterLast('_', "").lowercase())
                        known.edit().putString(key, "$codec|${bitrate ?: ""}|$spatial").apply()
                    } else known.getString(key, null)?.split("|")?.takeIf { it.size == 3 }?.let { (c, b, sp) ->
                        // Leída de la caché de disco (sin cabeceras): la variante que se anotó al descargarla
                        info[id] = StreamInfo(c, b.toIntOrNull() ?: 0, 0, sp.isNotEmpty(), sp.substringAfterLast('_', "").lowercase())
                    }
                }
                return n
            }
            override fun read(buffer: ByteArray, offset: Int, length: Int) = up.read(buffer, offset, length)
            override fun getUri(): Uri? = up.uri
            override fun getResponseHeaders(): Map<String, List<String>> = up.responseHeaders
            override fun close() = up.close()
        }
    }
}
