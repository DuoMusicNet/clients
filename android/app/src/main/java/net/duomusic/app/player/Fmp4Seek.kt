package net.duomusic.app.player

import android.net.Uri
import androidx.media3.common.C
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.extractor.Extractor
import androidx.media3.extractor.ExtractorInput
import androidx.media3.extractor.ExtractorOutput
import androidx.media3.extractor.ExtractorsFactory
import androidx.media3.extractor.PositionHolder
import androidx.media3.extractor.SeekMap
import androidx.media3.extractor.SeekPoint
import androidx.media3.extractor.TrackOutput
import androidx.media3.common.Format
import androidx.media3.extractor.mp4.FragmentedMp4Extractor
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList

/**
 * Respaldo para audio sin índice: con `layout=2` el core manda el `sidx` y ExoPlayer ya sabe saltar; si una pista no lo trae,
 * el fMP4 progresivo no tiene índice (`sidx`): ExoPlayer lo da por «no buscable» y no permite saltar.
 * Aquí se construye el índice recorriendo las cabeceras de los fragmentos (`moof` → `tfdt`, unos 10 s cada uno)
 * en segundo plano, leyendo por la misma caché de disco que el reproductor (la pista suele estar ya descargada,
 * así que casi no hay red). Con él, saltar lleva al inicio del fragmento y ExoPlayer descodifica hasta el punto exacto.
 */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
class Fmp4SeekingExtractorsFactory(private val source: DataSource.Factory) : ExtractorsFactory {
    private val standard = androidx.media3.extractor.DefaultExtractorsFactory()
    // Raw tracks can be MP3, FLAC, AAC, Opus or another supported Media3 container.
    override fun createExtractors(): Array<Extractor> = arrayOf<Extractor>(SeekingExtractor(null, source)) + standard.createExtractors()
    override fun createExtractors(uri: Uri, responseHeaders: Map<String, List<String>>): Array<Extractor> =
        if (uri.getQueryParameter("format") == "original") standard.createExtractors(uri, responseHeaders)
        else arrayOf<Extractor>(SeekingExtractor(uri, source)) + standard.createExtractors(uri, responseHeaders)
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
private class SeekingExtractor(private val uri: Uri?, private val source: DataSource.Factory) : Extractor {
    private val inner = FragmentedMp4Extractor()
    override fun sniff(input: ExtractorInput) = inner.sniff(input)
    override fun init(output: ExtractorOutput) = inner.init(object : ExtractorOutput by output {
        override fun seekMap(seekMap: SeekMap) = output.seekMap(if (seekMap.isSeekable || uri == null) seekMap else FragmentSeekMap(seekMap.durationUs, FragmentIndex.of(uri, source)))
        // El core entrega el audio ya descifrado pero su cabecera aún trae el `pssh` de Widevine: ExoPlayer lo toma por DRM,
        // marca la pista como «no soportada» y suena en silencio. Se descarta ese dato de DRM.
        override fun track(id: Int, type: Int): TrackOutput {
            val out = output.track(id, type)
            return object : TrackOutput by out {
                override fun format(format: Format) = out.format(if (format.drmInitData != null) format.buildUpon().setDrmInitData(null).build() else format)
            }
        }
    })
    override fun read(input: ExtractorInput, seekPosition: PositionHolder) = inner.read(ClearAtoms(input), seekPosition)
    override fun seek(position: Long, timeUs: Long) = inner.seek(position, timeUs)
    override fun release() = inner.release()
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
private class FragmentSeekMap(private val durationUs: Long, private val index: FragmentIndex) : SeekMap {
    override fun isSeekable() = true
    override fun getDurationUs() = durationUs
    override fun getSeekPoints(timeUs: Long): SeekMap.SeekPoints {
        val f = index.await(timeUs)
        if (f.isEmpty()) return SeekMap.SeekPoints(SeekPoint.START)
        val i = f.indexOfLast { it.timeUs <= timeUs }.coerceAtLeast(0)
        return if (i + 1 < f.size) SeekMap.SeekPoints(f[i], f[i + 1]) else SeekMap.SeekPoints(f[i])
    }
}

/** Índice de fragmentos (tiempo → byte del `moof`) de una pista, compartido entre extractores y construido una vez. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
private class FragmentIndex private constructor(private val uri: Uri, private val key: String?, private val source: DataSource.Factory) {
    val points = CopyOnWriteArrayList<SeekPoint>()
    @Volatile var done = false
    private val lock = Object()

    init { Thread({ build() }, "fmp4-index").apply { isDaemon = true }.start() }

    /** Espera (hasta 6 s) a que el índice llegue a [timeUs]; si no, devuelve lo que haya. */
    fun await(timeUs: Long): List<SeekPoint> {
        val until = System.currentTimeMillis() + 6_000
        synchronized(lock) {
            while (!done && (points.lastOrNull()?.timeUs ?: -1) < timeUs && System.currentTimeMillis() < until) lock.wait(200)
        }
        return points.toList()
    }

    private fun read(pos: Long, len: Int): ByteArray {
        val ds = source.createDataSource()
        try {
            ds.open(DataSpec.Builder().setUri(uri).setPosition(pos).setLength(len.toLong()).setKey(key).build())
            val out = ByteArray(len); var n = 0
            while (n < len) { val r = ds.read(out, n, len - n); if (r == C.RESULT_END_OF_INPUT) break; n += r }
            return if (n == len) out else out.copyOf(n)
        } finally { ds.close() }
    }

    private fun build() {
        try {
            val head = read(0, 64 * 1024)
            var timescale = 0L; var off = 0L
            // ftyp, moov (mdhd → escala de tiempo)… hasta el primer moof
            while (off + 8 <= head.size) {
                val size = u32(head, off.toInt()); val type = String(head, off.toInt() + 4, 4, Charsets.ISO_8859_1)
                if (type == "moof") break
                if (type == "moov") timescale = findTimescale(head, off.toInt() + 8, (off + size).toInt().coerceAtMost(head.size))
                if (size < 8) return
                off += size
            }
            if (timescale <= 0) return
            while (true) {
                var h = read(off, 1024)
                if (h.size < 16 || String(h, 4, 4, Charsets.ISO_8859_1) != "moof") break
                val moof = u32(h, 0).toInt()
                if (moof + 8 > h.size) h = read(off, moof + 8)
                if (h.size < moof + 8) break
                val base = findTfdt(h, 8, moof) ?: break
                points.add(SeekPoint(base * 1_000_000 / timescale, off))
                synchronized(lock) { lock.notifyAll() }
                val mdat = u32(h, moof)
                if (mdat < 8) break
                off += moof + mdat
            }
        } catch (e: Exception) { /* sin índice: se queda en lo que haya */ }
        finally { done = true; synchronized(lock) { lock.notifyAll() } }
    }

    private fun findTimescale(b: ByteArray, start: Int, end: Int): Long {
        var i = start
        while (i + 8 <= end) {
            val size = u32(b, i).toInt(); val type = String(b, i + 4, 4, Charsets.ISO_8859_1)
            if (size < 8) return 0
            when (type) {
                "trak", "mdia" -> findTimescale(b, i + 8, minOf(i + size, end)).let { if (it > 0) return it }
                "mdhd" -> return if (b[i + 8].toInt() == 1) u32(b, i + 28) else u32(b, i + 20)
            }
            i += size
        }
        return 0
    }

    private fun findTfdt(b: ByteArray, start: Int, end: Int): Long? {
        var i = start
        while (i + 8 <= end) {
            val size = u32(b, i).toInt(); val type = String(b, i + 4, 4, Charsets.ISO_8859_1)
            if (size < 8) return null
            when (type) {
                "traf" -> findTfdt(b, i + 8, minOf(i + size, end))?.let { return it }
                "tfdt" -> return if (b[i + 8].toInt() == 1) (u32(b, i + 12) shl 32) or u32(b, i + 16) else u32(b, i + 12)
            }
            i += size
        }
        return null
    }

    private fun u32(b: ByteArray, i: Int): Long =
        ((b[i].toLong() and 0xff) shl 24) or ((b[i + 1].toLong() and 0xff) shl 16) or ((b[i + 2].toLong() and 0xff) shl 8) or (b[i + 3].toLong() and 0xff)

    companion object {
        private val all = ConcurrentHashMap<String, FragmentIndex>()
        /** Clave de caché a partir de la URL del core: la misma que pone el resolver (`id|calidad|espacial|layout`). */
        fun of(uri: Uri, source: DataSource.Factory): FragmentIndex {
            val key = Playback.cacheKey(uri)
            if (all.size > 40) all.clear()
            return all.getOrPut(key) { FragmentIndex(uri, key, source) }
        }
    }
}

/**
 * Los fragmentos del core llevan, además del audio ya descifrado, los bloques de cifrado `saiz`/`saio`/`senc`. La cabecera de la
 * pista ya no declara cifrado (se perdió su `sinf`), así que ExoPlayer se encuentra datos de cifrado sin pista cifrada y falla.
 * Las cabeceras de átomo (8 bytes) con esos tipos se leen como `free` (se saltan; el tamaño no cambia, los offsets siguen valiendo).
 */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
private class ClearAtoms(private val input: ExtractorInput) : ExtractorInput by input {
    private fun clear(target: ByteArray, offset: Int, length: Int) {
        if (length != 8) return
        val t = String(target, offset + 4, 4, Charsets.ISO_8859_1)
        if (t == "saiz" || t == "saio" || t == "senc") "free".toByteArray(Charsets.ISO_8859_1).copyInto(target, offset + 4)
    }
    override fun readFully(target: ByteArray, offset: Int, length: Int, allowEndOfInput: Boolean): Boolean =
        input.readFully(target, offset, length, allowEndOfInput).also { if (it) clear(target, offset, length) }
    override fun readFully(target: ByteArray, offset: Int, length: Int) { input.readFully(target, offset, length); clear(target, offset, length) }
}
