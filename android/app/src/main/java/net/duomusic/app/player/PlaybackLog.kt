package net.duomusic.app.player

import android.os.Handler
import android.os.Looper
import net.duomusic.app.DuoApp
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Registro de eventos de reproducción (últimos 400), persistido en disco. Sirve para diagnosticar saltos de pista
 * inesperados: cada cambio queda anotado con su causa (fin natural, salto, error, reintento…).
 */
object PlaybackLog {
    private val fmt = SimpleDateFormat("dd/MM HH:mm:ss", Locale.getDefault())
    private val lines = ArrayDeque<String>()
    private val file by lazy { File(DuoApp.instance.filesDir, "playback.log") }
    private val handler = Handler(Looper.getMainLooper())
    private val save = Runnable { synchronized(this) { runCatching { file.writeText(lines.joinToString("\n")) } } }
    private var loaded = false

    @Synchronized private fun ensureLoaded() {
        if (loaded) return
        loaded = true
        runCatching { file.takeIf { it.exists() }?.readLines()?.takeLast(400)?.let { lines.addAll(it) } }
    }

    @Synchronized fun log(msg: String) {
        ensureLoaded()
        lines.addLast("${fmt.format(Date())}  $msg")
        while (lines.size > 400) lines.removeFirst()
        handler.removeCallbacks(save); handler.postDelayed(save, 2000)
    }

    @Synchronized fun text(): String { ensureLoaded(); return lines.joinToString("\n") }
    @Synchronized fun recent(n: Int = 120): List<String> { ensureLoaded(); return lines.toList().takeLast(n).reversed() }
    @Synchronized fun clear() { ensureLoaded(); lines.clear(); handler.removeCallbacks(save); runCatching { file.delete() } }
}
