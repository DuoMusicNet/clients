package net.duomusic.app.data

import kotlinx.coroutines.*
import java.io.File
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap

/** JSON del catálogo público: persiste reinicios, sirve la última copia y la refresca detrás.
 * Nunca se usa para auth, biblioteca, seguidos ni la portada personalizada.
 */
class CatalogCache(
    private val directory: File,
    private val scope: CoroutineScope,
    private val now: () -> Long = System::currentTimeMillis,
    private val maxBytes: Long = 32L * 1024 * 1024,
    private val maxEntries: Int = 96,
    private val maxStale: Long = 7L * 24 * 60 * 60 * 1000,
) {
    private data class Entry(val at: Long, val body: String)
    private val pending = ConcurrentHashMap<String, Deferred<String>>()
    private val diskLock = Any()

    suspend fun get(key: String, ttl: Long, force: Boolean = false, load: suspend () -> String): String {
        val entry = withContext(Dispatchers.IO) { read(key) }
        if (!force && entry != null) {
            if (now() - entry.at >= ttl) refresh(key, load)
            return entry.body
        }
        return refresh(key, load).await()
    }

    private fun refresh(key: String, load: suspend () -> String): Deferred<String> {
        pending[key]?.let { return it }
        lateinit var task: Deferred<String>
        task = scope.async(Dispatchers.IO, start = CoroutineStart.LAZY) {
            try { load().also { body -> write(key, body) } }
            finally { pending.remove(key, task) }
        }
        val existing = pending.putIfAbsent(key, task)
        if (existing != null) { task.cancel(); return existing }
        task.start()
        return task
    }

    /** Un logout cancela los refrescos pendientes; las copias públicas en disco pueden reutilizarse. */
    fun cancelPending() { pending.values.forEach { it.cancel() }; pending.clear() }

    private fun file(key: String) = File(directory, MessageDigest.getInstance("SHA-256")
        .digest(key.toByteArray()).joinToString("") { "%02x".format(it) } + ".json")

    private fun read(key: String): Entry? = synchronized(diskLock) {
        runCatching {
            val f = file(key)
            if (!f.isFile || f.length() > MAX_ENTRY_BYTES) return@runCatching null
            val raw = f.readText(); val newline = raw.indexOf('\n')
            if (newline < 0) return@runCatching null
            val at = raw.substring(0, newline).toLongOrNull() ?: return@runCatching null
            if (now() - at > maxStale || at > now() + 300_000) return@runCatching null
            Entry(at, raw.substring(newline + 1))
        }.getOrNull()
    }

    private fun write(key: String, body: String) = synchronized(diskLock) {
        // Un fallo de disco no convierte una respuesta correcta de red en un error de la app.
        runCatching {
            val bytes = (now().toString() + "\n" + body).toByteArray()
            if (bytes.size > MAX_ENTRY_BYTES || bytes.size > maxBytes) return@runCatching
            directory.mkdirs()
            val target = file(key); val tmp = File.createTempFile("catalog-", ".tmp", directory)
            try {
                tmp.writeBytes(bytes)
                if (!tmp.renameTo(target)) return@runCatching
                val files = directory.listFiles { f -> f.extension == "json" }?.sortedBy { it.lastModified() }.orEmpty()
                var total = files.sumOf { it.length() }; var count = files.size
                for (f in files) {
                    if (total <= maxBytes && count <= maxEntries) break
                    val size = f.length()
                    if (f.delete()) { total -= size; count-- }
                }
            } finally { tmp.delete() }
        }
        Unit
    }

    companion object { private const val MAX_ENTRY_BYTES = 2 * 1024 * 1024 }
}
