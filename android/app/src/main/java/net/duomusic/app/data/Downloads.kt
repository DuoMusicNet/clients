package net.duomusic.app.data

import android.os.StatFs
import android.os.storage.StorageManager
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.Serializable
import okhttp3.Call
import okhttp3.Request

@Serializable
enum class CopyState { Queued, Running, Paused, Ready, Error }

@Serializable
data class DownloadItem(
    val track: Track,
    val quality: String,
    val state: CopyState = CopyState.Queued,
    val bytes: Long = 0,
    val expected: Long = 0,
    val validator: String? = null,
    val error: String = "",
    // Survives process death. Explicit pause and removal always win.
    val automatic: Boolean = false,
)

/** Only private, app-owned paths, never names supplied by a server. */
internal class DownloadFiles(base: File, profile: String) {
    private val dir = File(base, key(profile))

    companion object {
        private fun key(text: String): String = MessageDigest.getInstance("SHA-256")
            .digest(text.toByteArray()).joinToString("") { "%02x".format(it) }
        fun completeRange(header: String?, offset: Long, known: Long): Long? {
            val m = Regex("bytes ([0-9]+)-([0-9]+)/([0-9]+)").matchEntire(header.orEmpty()) ?: return null
            val start = m.groupValues[1].toLongOrNull() ?: return null
            val end = m.groupValues[2].toLongOrNull() ?: return null
            val length = m.groupValues[3].toLongOrNull() ?: return null
            return length.takeIf { start == offset && length > offset && end == length - 1 && (known == 0L || known == length) }
        }
        fun move(from: File, dest: File) {
            Files.move(from.toPath(), dest.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        }
    }

    private fun path(id: String, suffix: String) = File(dir, key(id) + suffix)
    fun audio(id: String) = path(id, ".media")
    fun part(id: String) = path(id, ".part")
    fun save(item: DownloadItem) {
        if (!dir.mkdirs() && !dir.isDirectory) throw IOException("No hay una carpeta para la descarga")
        val id = item.track.id
        val tmp = path(id, ".write")
        tmp.writeText(json.encodeToString(DownloadItem.serializer(), item))
        move(tmp, path(id, ".json"))
    }
    fun delete(id: String) {
        for (suffix in listOf(".part", ".media", ".write", ".json")) {
            val f = path(id, suffix)
            if (f.exists() && !f.delete()) throw IOException("No se pudo quitar la copia")
        }
    }
    fun load(): Map<String, DownloadItem> = dir.listFiles().orEmpty().filter {
        it.extension == "json" && it.length() <= 512 * 1024
    }.mapNotNull { f ->
        val item = runCatching { json.decodeFromString(DownloadItem.serializer(), f.readText()) }.getOrNull()
            ?: return@mapNotNull null
        val id = item.track.id
        if (f != path(id, ".json") || id.isBlank()) return@mapNotNull null
        val bytes = audio(id).length()
        when {
            item.state == CopyState.Ready && bytes == item.bytes && bytes > 0L -> id to item
            item.state == CopyState.Ready -> id to item.copy(state=CopyState.Error, bytes=0, error="Copia incompleta")
            else -> id to item.copy(bytes=part(id).length(), state=CopyState.Paused)
        }
    }.toMap()
}

internal data class DownloadSession(val generation: Int)

/** One bounded writer per app. Downloads are independent of the player's LRU cache. */
class Downloads(private val base: File, private val api: Api, private val storage: StorageManager?) {
    private val serial = Executors.newSingleThreadExecutor()
    private val copies = MutableStateFlow<Map<String, DownloadItem>>(emptyMap())
    val entries = copies.asStateFlow()
    private val remaining = MutableStateFlow<Long?>(null)
    val availableSpace = remaining.asStateFlow()
    private var profile = ""
    private var files: DownloadFiles? = null
    @Volatile private var restored = CompletableDeferred<Unit>().apply{complete(Unit)}
    private var epoch = 0L
    private var call: Call? = null
    private var currentId: String? = null
    private val pending = linkedMapOf<String, Any>()
    private val transport = api.client.newBuilder().readTimeout(5, TimeUnit.MINUTES).build()
    val allowed get() = api.user != null && api.standalone && api.session.profile.downloads && api.session.access.download
    private fun permitted(id: String): Boolean {
        val sources = api.session.access.sources
        return allowed && id.contains(':') && !id.contains('/') && (sources == null || id.substringBefore(':') in sources)
    }
    private fun profileKey() = api.profileKey + "|" + api.session.profile.issuer + "|" + api.session.access.transcode

    // Called on the file worker. Bound the estimate by actual free space
    // so a download does not count on automatic eviction of cached files.
    private fun capacity(probe: Boolean = false): Long? {
        val folder = base.parentFile ?: return null
        val free = runCatching { StatFs(folder.path).availableBytes }.getOrNull()
        val manager = storage
        val allocatable = if (probe && manager != null) runCatching {
            manager.getAllocatableBytes(manager.getUuidForPath(folder))
        }.getOrNull() else null
        return listOfNotNull(free,allocatable).minOrNull().also { remaining.value = it }
    }

    suspend fun awaitRestored()=restored.await()

    suspend fun drain() {
        val barrier = CompletableDeferred<Unit>()
        serial.execute { barrier.complete(Unit) }
        barrier.await()
    }

    @Synchronized fun bind() {
        if (allowed && files != null && profile == profileKey()) return
        detach()
        if (!allowed) return
        profile = profileKey()
        val generation = epoch
        val target = DownloadFiles(base, profile)
        files = target
        val ready=CompletableDeferred<Unit>()
        restored=ready
        serial.execute {
            try {
                capacity(probe=true)
                val found = target.load()
                synchronized(this) {
                    if (epoch == generation) copies.value = found.filterKeys(::permitted) + copies.value
                }
            }finally{ready.complete(Unit)}
        }
    }

    @Synchronized fun detach() {
        epoch++
        pending.clear()
        call?.cancel()
        call = null
        currentId = null
        files = null
        profile = ""
        copies.value = emptyMap()
        remaining.value = null
    }

    @Synchronized fun local(id: String): File? {
        if (!permitted(id) || profile != profileKey()) return null
        val item = copies.value[id]?.takeIf { it.state == CopyState.Ready } ?: return null
        return files?.audio(id)?.takeIf { it.isFile && it.length() == item.bytes && item.bytes > 0 }
    }

    fun enqueue(tracks: List<Track>, quality: String) = enqueueBatch(tracks,quality)

    @Synchronized internal fun autoQueue(tracks: List<Track>, quality: String): Int {
        if (api.isMetered) return 0
        return enqueueBatch(tracks.filter {
            val old = copies.value[it.id]
            old == null || old.automatic && old.state != CopyState.Ready
        }, quality, automatic = true)
    }

    // Only interrupt downloads started by the system worker. A foreground
    // transfer on the same executor remains owned by the user.
    @Synchronized internal fun interruptAutomatic() {
        copies.value.filter { (id,item) -> item.automatic && pending.containsKey(id) }
            .keys.forEach { pause(it, interrupted=true) }
    }

    @Synchronized fun retryPending(): Int = enqueueBatch(copies.value.values.filter {
        it.state == CopyState.Paused || it.state == CopyState.Error
    }.map { it.track },null)

    @Synchronized private fun enqueueBatch(tracks: List<Track>, quality: String?, automatic: Boolean = false): Int {
        val target = files ?: return 0
        if (!allowed || profile != profileKey()) return 0
        val additions = linkedMapOf<String, DownloadItem>()
        val jobs = mutableListOf<Pair<DownloadItem, Any>>()
        for (track in tracks) {
            val id = track.id
            if (!permitted(id) || pending.containsKey(id)) continue
            val old = copies.value[id]
            if (old?.state == CopyState.Ready) continue
            val requested = quality ?: old?.quality ?: "original"
            val q = if (api.session.access.transcode && requested in listOf("128","192","320")) requested else "original"
            val item = if (old != null && old.quality == q) old.copy(state=CopyState.Queued,error="",automatic=automatic)
                       else DownloadItem(track,q,automatic=automatic)
            val ticket = Any()
            pending[id] = ticket
            additions[id] = item
            jobs.add(item to ticket)
        }
        copies.value = copies.value + additions
        val session = api.generation
        val generation = epoch
        serial.execute {
            for ((item,ticket) in jobs) {
                val id = item.track.id
                if (valid(id,ticket,session,generation)) runCatching { target.save(item) }
            }
            for ((item,ticket) in jobs) download(target,item,ticket,session,generation)
        }
        return additions.size
    }

    @Synchronized fun pauseAll() {
        val target = files ?: return
        val paused = copies.value.filterKeys { pending.containsKey(it) }
            .mapValues { it.value.copy(state=CopyState.Paused,automatic=false) }
        if (paused.isEmpty()) return
        pending.clear()
        call?.cancel()
        copies.value = copies.value + paused
        serial.execute {
            val saved = paused.mapValues { (id,item) ->
                item.copy(bytes=target.part(id).length()).also { runCatching { target.save(it) } }
            }
            synchronized(this) {
                if (files === target) {
                    copies.value = copies.value + saved.filterKeys { copies.value[it] == paused[it] }
                }
            }
        }
    }

    fun pause(id: String) = pause(id,interrupted=false)

    @Synchronized private fun pause(id: String, interrupted: Boolean) {
        val target = files ?: return
        val item = copies.value[id] ?: return
        if (pending.remove(id) == null) return
        if (currentId == id) call?.cancel()
        val paused = item.copy(state=CopyState.Paused,automatic=interrupted && item.automatic)
        copies.value = copies.value + (id to paused)
        serial.execute {
            val saved = paused.copy(bytes=target.part(id).length())
            runCatching { target.save(saved) }
            synchronized(this) {
                if (files === target && copies.value[id] == paused) copies.value = copies.value + (id to saved)
            }
        }
    }

    @Synchronized fun remove(id: String) {
        val target = files ?: return
        val item = copies.value[id] ?: return
        pending.remove(id)
        if (currentId == id) call?.cancel()
        copies.value = copies.value - id
        delete(target, mapOf(id to item))
    }

    @Synchronized fun removeAll() {
        val target = files ?: return
        val old = copies.value
        pending.clear()
        call?.cancel()
        copies.value = emptyMap()
        delete(target,old)
    }

    private fun delete(target: DownloadFiles, items: Map<String,DownloadItem>) {
        serial.execute {
            val failed = mutableMapOf<String,DownloadItem>()
            for ((id,item) in items) {
                try { target.delete(id) } catch (_: IOException) {
                    failed[id] = item.copy(state=CopyState.Error,error="No se pudo quitar")
                }
            }
            capacity()
            if (failed.isNotEmpty()) {
                synchronized(this) {
                    if (files === target) copies.value = failed + copies.value
                }
            }
        }
    }

    @Synchronized private fun valid(id: String, ticket: Any, session: Int, generation: Long) =
        pending[id] === ticket && epoch == generation && api.generation == session && permitted(id) && profile == profileKey()

    private fun download(target: DownloadFiles, initial: DownloadItem, ticket: Any, session: Int, generation: Long) {
        val id = initial.track.id
        fun validNow() = valid(id,ticket,session,generation)
        if (!validNow()) return
        if (initial.automatic && api.isMetered) {
            synchronized(this) { if(validNow()) pause(id,interrupted=true) }
            return
        }
        val part = target.part(id)
        var item = initial
        try {
            val offset = part.length()
            var resume = offset > 0L && offset >= initial.bytes && !item.validator.isNullOrEmpty() &&
                item.validator!!.startsWith('"') && (item.expected == 0L || offset < item.expected)
            val query = mapOf("download" to "1", "quality" to item.quality,
                "format" to if (item.quality == "original") "original" else "mp3")
            val request = Request.Builder().url(api.url("audio",id,query=query))
                .tag(DownloadSession::class.java,DownloadSession(session))
            if (resume) request.header("Range","bytes=$offset-").header("If-Range",item.validator!!)
            val transfer = transport.newCall(request.build())
            synchronized(this) {
                if (!validNow()) return
                call = transfer
                currentId = id
                copies.value = copies.value + (id to item.copy(state=CopyState.Running))
            }
            var result = transfer.execute()
            if (resume && result.code == 416) {
                result.close()
                resume = false
                val next = transport.newCall(request.removeHeader("Range").removeHeader("If-Range").build())
                synchronized(this) {
                    if (!validNow()) return
                    call = next
                }
                result = next.execute()
            }
            result.use { response ->
                val body = response.body ?: throw IOException()
                val type = response.header("Content-Type").orEmpty().substringBefore(';').lowercase()
                if (response.code == 403) throw IllegalStateException("Sin permiso de descarga")
                if (response.code == 404) throw IllegalStateException("Pista no disponible")
                if (response.code !in listOf(200,206) || !(type.startsWith("audio/") || type in listOf("application/ogg","video/mp4"))) throw IOException()
                val validator = response.header("ETag")
                val append = response.code == 206
                val total = if (append) {
                    if (!resume || validator != item.validator) throw IOException()
                    DownloadFiles.completeRange(response.header("Content-Range"),offset,item.expected) ?: throw IOException()
                } else body.contentLength().coerceAtLeast(0)
                var n = if (append) offset else 0L
                val space = capacity()
                if (total > 0 && space != null && total - n > space + (if (append) 0L else offset)) {
                    throw IllegalStateException("Espacio insuficiente")
                }
                FileOutputStream(part, append).use { output ->
                    item = item.copy(state=CopyState.Running, validator=validator, expected=total, bytes=n)
                    target.save(item)
                    synchronized(this) { if (validNow()) copies.value = copies.value + (id to item) }
                    val input = body.byteStream()
                    val buffer = ByteArray(64 * 1024)
                    var next = 0L
                    while (true) {
                        if (!validNow()) return
                        val count = input.read(buffer)
                        if (count < 0) break
                        output.write(buffer,0,count)
                        n += count
                        if (System.nanoTime() >= next) {
                            if(item.automatic && api.isMetered) {
                                synchronized(this){if(validNow())pause(id,interrupted=true)}
                                return
                            }
                            next = System.nanoTime() + 250_000_000L
                            synchronized(this) { if (validNow()) copies.value = copies.value + (id to item.copy(bytes=n)) }
                        }
                    }
                    output.fd.sync()
                }
                if (n == 0L || total > 0 && total != n) throw IOException()
                synchronized(this) {
                    if (!validNow()) return
                    DownloadFiles.move(part,target.audio(id))
                    item = item.copy(bytes=n,expected=n,state=CopyState.Ready,validator=null,automatic=false)
                    target.save(item)
                    copies.value = copies.value + (id to item)
                }
            }
        } catch (e: Exception) {
            if (validNow()) {
                val message = if (e is IllegalStateException) e.message.orEmpty() else "Descarga interrumpida"
                val failed = item.copy(bytes=part.length(),state=CopyState.Error,error=message)
                runCatching { target.save(failed) }
                synchronized(this) { if (validNow()) copies.value = copies.value + (id to failed) }
            }
        } finally {
            capacity()
            synchronized(this) {
                if (pending[id] === ticket) pending.remove(id)
                if (currentId == id) { call = null; currentId = null }
            }
        }
    }
}
