package net.duomusic.app.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.launch
import kotlinx.coroutines.isActive
import net.duomusic.app.DuoApp
import net.duomusic.app.data.LibraryDoc
import net.duomusic.app.data.RecentItem
import net.duomusic.app.data.SavedTrack
import net.duomusic.app.data.Sources
import net.duomusic.app.data.UserPlaylistRow
import net.duomusic.app.data.Track
import net.duomusic.app.player.PlayerController

sealed interface Screen {
    data class Album(val id: String) : Screen
    data class Artist(val id: String) : Screen
    data class ArtistAll(val id: String) : Screen   // todas las canciones y singles del artista
    data class Playlist(val id: String, val title: String = "") : Screen
    data class Local(val id: String) : Screen   // "liked" o id de playlist propia (`u…`, en el servidor)
    data object DjLua : Screen                  // panel para pedirle lo que quieras a DJ Lua
    data object Settings : Screen
    data class Community(val artist: String = "") : Screen
    data object Downloads : Screen
    data object Listening : Screen                      // historial de escucha del nodo (servidor Rust)
    data class LuaMixScreen(val id: String) : Screen   // selección local de DJ Lua (servidor Rust)
    data class TopSongs(val title: String, val subtitle: String = "", val tracks: List<Track> = emptyList(), val cover: String = "") : Screen
}

enum class Tab { Home, Novedades, Search, Library }

class AppState(val player: PlayerController) {
    val api = DuoApp.instance.api
    val downloads get() = DuoApp.instance.downloads
    private val prefs = DuoApp.instance.getSharedPreferences("settings", android.content.Context.MODE_PRIVATE)
    /** Calidad para las nuevas descargas (y para las pendientes si cambia). Se recuerda entre aperturas. */
    var downloadQuality by mutableStateOf(prefs.getString("downloadQuality", "original") ?: "original")
        @JvmName("setStoredDownloadQuality") private set
    fun setDownloadQuality(q: String) {
        if (downloadQuality == q) return
        downloadQuality = q
        prefs.edit().putString("downloadQuality", q).apply()
        val normalized = downloads.normalizedQuality(q)
        copies.changeQuality(normalized)
    }
    private var downloadable by mutableStateOf<Set<String>?>(null)
    fun applyDownloadSources(sources: Sources) { downloadable = sources.downloadable }
    fun canDownload(track: Track): Boolean = downloads.allowed &&
        (downloadable?.contains(track.id.substringBefore(':')) ?: track.id.startsWith("local:"))
    fun download(tracks: List<Track>) {
        val count = downloads.enqueue(tracks.filter(::canDownload),downloadQuality)
        message = when (count) {
            0 -> "Sin descargas nuevas"
            1 -> "Canción en cola. Abre Descargas en tu biblioteca."
            else -> "$count canciones en cola"
        }
    }
    /** Descarga una playlist entera (las permitidas) sin diálogo: la añade a las sincronizadas. */
    fun downloadPlaylist(id: String, title: String, tracks: List<Track>, cover: String? = null) {
        if (!downloads.allowed) return
        if (tracks.none(::canDownload)) { message = "Esta playlist no tiene canciones descargables en este servidor"; return }
        copies.pin(id, title, downloadQuality, tracks.filter(::canDownload), cover)
        message = copies.status
    }
    fun togglePlaylistDownload(id: String, title: String, cover: String?) {
        if (isPlaylistDownloaded(id)) return stopDownloadingPlaylist(id)
        val gen = api.generation
        scope.launch {
            try {
                val p = copies.detail(id, title, library)
                if (gen == api.generation && !isPlaylistDownloaded(id))
                    downloadPlaylist(id, p.title.ifBlank { title }, p.tracks, p.coverUrl.ifBlank { cover })
            } catch (e: kotlinx.coroutines.CancellationException) { throw e }
            catch (e: Exception) {
                if (gen == api.generation) message = if (e is net.duomusic.app.data.AuthException)
                    "La sesión ha caducado" else "No se pudo cargar la playlist"
            }
        }
    }
    fun isPlaylistDownloaded(id: String) = copies.lists.any { it.id == id }
    fun stopDownloadingPlaylist(id: String) { copies.stop(id); message = copies.status }
    private val lib = DuoApp.instance.library
    var tab by mutableStateOf(Tab.Home)
    var nowPlaying by mutableStateOf(false)          // abierto o abriéndose
    /** Posición del reproductor grande: 0 = abierto, 1 = cerrado (fuera de pantalla). Compartida por ambos gestos. */
    val np = androidx.compose.animation.core.Animatable(1f)
    var screenH by mutableFloatStateOf(1f)
    /** Posición de la píldora del mini reproductor (coordenadas de la raíz). El reproductor grande se recoge hasta aquí. */
    var miniRect by mutableStateOf(androidx.compose.ui.geometry.Rect.Zero)
    /** Distancia que recorre el borde superior al abrir: así el reproductor sigue exactamente al dedo. */
    private val travel get() = miniRect.top.takeIf { it > 0f } ?: screenH

    fun dragBy(scope: kotlinx.coroutines.CoroutineScope, dyPx: Float) {
        scope.launch(start = kotlinx.coroutines.CoroutineStart.UNDISPATCHED) { np.snapTo((np.value + dyPx / travel).coerceIn(0f, 1f)) }
    }
    /** Al soltar: decide por la velocidad del dedo y, si es lenta, por lo que se haya recorrido. */
    fun release(scope: kotlinx.coroutines.CoroutineScope, velocityPxS: Float) =
        settle(scope, open = when { velocityPxS < -800f -> true; velocityPxS > 800f -> false; else -> np.value < .5f }, velocityPxS)
    /** Termina el gesto/animación hacia abierto o cerrado, conservando la velocidad del dedo. */
    fun settle(scope: kotlinx.coroutines.CoroutineScope, open: Boolean, velocityPxS: Float = 0f) {
        nowPlaying = open
        scope.launch {
            np.animateTo(
                if (open) 0f else 1f,
                androidx.compose.animation.core.spring(dampingRatio = androidx.compose.animation.core.Spring.DampingRatioNoBouncy, stiffness = SysAnim.stiffness(SysAnim.medium)),   // duración del sistema
                initialVelocity = velocityPxS / travel,
            )
        }
    }
    var message by mutableStateOf<String?>(null)
    /** Biblioteca de la cuenta (favoritos, playlists propias, seguidos): la del servidor, con espejo local por `user.id`. */
    var library by mutableStateOf(LibraryDoc()); private set
    val liked: List<Track> get() = library.favorites.map { it.track }
    val playlists: List<UserPlaylistRow> get() = library.playlists
    /** Sube al cambiar una playlist propia: su pantalla vuelve a pedir el detalle. */
    var playlistVersion by mutableStateOf(0); private set
    /** Hay biblioteca de la versión anterior en el móvil y no se ha decidido si importarla en esta cuenta. */
    var importOffer by mutableStateOf(false)
    var searchQuery by mutableStateOf("")
    var history by mutableStateOf(emptyList<RecentItem>()); private set
    val homeList = androidx.compose.foundation.lazy.LazyListState()
    val libraryList = androidx.compose.foundation.lazy.LazyListState()

    /** Historial de la búsqueda, local y por cuenta, como Spotify: lo buscado y lo que se abre desde los resultados. */
    fun addRecent(q: String) {
        val t = q.trim(); if (t.length < 2) return
        addRecent(RecentItem("query", title = t))
    }
    fun addRecent(item: RecentItem) {
        if (item.kind != "query" && item.id.isEmpty()) return
        history = (listOf(item) + history.filter { !it.sameAs(item) }).take(20); saveHistory()
    }
    fun removeRecent(item: RecentItem) { history = history.filter { !it.sameAs(item) }; saveHistory() }
    fun clearRecents() { history = emptyList(); saveHistory() }
    private fun saveHistory() { api.user?.id?.let { lib.saveHistory(api.profileKey, history) } }
    /** Pila de navegación, propia de cada pestaña: al cambiar de pestaña se conserva la de cada una. */
    private val stacks = androidx.compose.runtime.mutableStateMapOf<Tab, androidx.compose.runtime.snapshots.SnapshotStateList<Screen>>()
    val stack get() = stacks.getOrPut(tab) { mutableStateListOf() }
    fun clearStack(t: Tab = tab) { stacks[t]?.clear() }

    fun push(s: Screen) { if (tab == Tab.Search && stack.isEmpty()) addRecent(searchQuery); nowPlaying = false; kotlinx.coroutines.MainScope().launch { np.snapTo(1f) }; stack.add(s) }
    /** Homónimos entre los que el usuario tiene que elegir (diálogo en MainActivity). */
    var artistChoices by mutableStateOf<List<net.duomusic.app.data.ArtistInfo>>(emptyList())
    private val resolved = java.util.concurrent.ConcurrentHashMap<String, String>()   // memo de la sesión: pista|nombre → id
    private var resolving: kotlinx.coroutines.Job? = null

    /**
     * Abre la ficha del artista por su id. Si la pista no lo trae, lo deduce sin pasar por el buscador:
     * la misma pista en la búsqueda (trae ids reales) → la pista dentro de su álbum → nombre exacto en la búsqueda de
     * artistas (entre homónimos, el que tiene el álbum de la canción en su discografía; si sigue la duda, se pregunta).
     */
    fun openArtist(id: String, name: String, t: Track? = null) {
        if (id.isNotEmpty()) { push(Screen.Artist(id)); return }
        if (name.isBlank()) return
        val key = "${t?.id.orEmpty()}|${norm(name)}"
        resolved[key]?.let { push(Screen.Artist(it)); return }
        resolve("Buscando artista…", "No se encontró el artista") {
            val r = findArtist(name, t)
            if (r.size == 1) { resolved[key] = r[0].id; push(Screen.Artist(r[0].id)) } else if (r.size > 1) artistChoices = r
            r.isNotEmpty()
        }
    }

    /** Abre la ficha del álbum de la pista; si no trae `albumId` lo busca (pista en la búsqueda, o álbum por título y artista). */
    fun openAlbum(t: Track) {
        if (t.albumId.isNotEmpty()) { push(Screen.Album(t.albumId)); return }
        val key = "album|${t.id}"
        resolved[key]?.let { push(Screen.Album(it)); return }
        resolve("Buscando álbum…", "No se encontró el álbum") {
            val id = sameTrack(t)?.albumId?.takeIf { it.isNotEmpty() } ?: t.album.takeIf { it.isNotBlank() }?.let { album ->
                val main = t.artist.split(SEP).first()
                api.search("$album $main").albums.firstOrNull { norm(it.title) == norm(album) && (norm(it.artist).contains(norm(main)) || norm(main).contains(norm(it.artist))) }?.id
            }
            id?.let { resolved[key] = it; push(Screen.Album(it)) }
            id != null
        }
    }

    private fun resolve(busy: String, notFound: String, block: suspend () -> Boolean) {
        if (resolving?.isActive == true) return
        resolving = kotlinx.coroutines.MainScope().launch {
            val slow = launch { kotlinx.coroutines.delay(400); message = busy }
            val t0 = System.currentTimeMillis()
            val ok = try { block() } catch (e: Exception) { false }
            slow.cancel()
            net.duomusic.app.player.PlaybackLog.log("ficha: ${if (ok) "resuelta" else "sin resultado"} en ${System.currentTimeMillis() - t0} ms ($busy)")
            if (!ok) message = notFound
        }
    }

    /** Precalienta la resolución de ids de la pista que suena: abrir su artista/álbum será inmediato (como iOS). */
    private val prefetching = mutableSetOf<String>()
    fun prefetchIds(t: Track) {
        if (t.id.isEmpty() || t.artistId.isNotEmpty()) return
        val key = "${t.id}|${norm(t.artist)}"
        if (resolved[key] != null || t.id in prefetching) return
        prefetching.add(t.id)
        kotlinx.coroutines.MainScope().launch {
            try {
                // Calienta la búsqueda (queda en caché 2 min) y el memo si sale un único artista
                val found = findArtist(t.artist, t)
                if (found.size == 1) resolved[key] = found[0].id
            } catch (_: Exception) { }
            prefetching.remove(t.id)
        }
    }

    /** La misma pista en la búsqueda: sus 10 primeros resultados traen álbum y artistas con id. */
    private suspend fun sameTrack(t: Track?): Track? {
        if (t == null || t.title.isBlank()) return null
        return api.search("${t.title} ${t.artist.split(SEP).first()}").tracks.firstOrNull { it.id == t.id }
    }

    private suspend fun findArtist(name: String, t: Track?): List<net.duomusic.app.data.ArtistInfo> {
        val n = norm(name)
        val mainN = norm(name.split(SEP).first().trim())
        fun fromTrack(x: Track?) = x?.let { tr -> tr.artists.firstOrNull { norm(it.name) == n && it.id.isNotEmpty() }?.id
            ?: tr.artistId.takeIf { it.isNotEmpty() && (norm(tr.artist) == n || tr.artists.size <= 1 && norm(tr.artist).startsWith(n)) } }
        // Una sola búsqueda «título artista»: de ella salen la pista, el álbum y la sección de artistas (como iOS)
        val q = listOfNotNull(t?.title?.takeIf { it.isNotBlank() }, t?.artist?.split(SEP)?.first()?.takeIf { it.isNotBlank() }).joinToString(" ")
        val first = if (q.isNotBlank()) runCatching { api.search(q) }.getOrNull() else null
        val same = first?.tracks?.firstOrNull { it.id == t?.id }
        fromTrack(same)?.let { return listOf(net.duomusic.app.data.ArtistInfo(it, name)) }
        // La misma respuesta ya trae artistas: coincidencia exacta por nombre (y por el nombre principal si es compuesto)
        first?.artists?.firstOrNull { it.id.isNotEmpty() && norm(it.name) == n }?.let { return listOf(it) }
        if (mainN != n) first?.artists?.firstOrNull { it.id.isNotEmpty() && norm(it.name) == mainN }?.let { return listOf(it) }
        val albumId = t?.albumId?.ifEmpty { null } ?: same?.albumId?.ifEmpty { null }
        if (albumId != null) runCatching { api.album(albumId) }.getOrNull()?.let { a ->
            fromTrack(a.tracks.firstOrNull { it.id == t?.id })?.let { return listOf(net.duomusic.app.data.ArtistInfo(it, name)) }
            if (a.artistId.isNotEmpty() && norm(a.artist) == n) return listOf(net.duomusic.app.data.ArtistInfo(a.artistId, name))
        }
        // Último recurso: búsqueda por el nombre del artista (solo si la primera no lo trajo)
        val found = if (first != null) first.artists.filter { it.id.isNotEmpty() } else api.search(name).artists.filter { it.id.isNotEmpty() }
        val exact = found.filter { norm(it.name) == n }
        if (exact.size == 1) return exact
        if (exact.size > 1) {
            if (albumId != null) exact.take(4).filter { c ->
                runCatching { api.artist(c.id).let { d -> (d.albums + d.singles).any { it.id == albumId } } }.getOrDefault(false)
            }.singleOrNull()?.let { return listOf(it) }
            return exact.take(8)
        }
        // Nombre compuesto («A, B», «A feat. B»): el primero con coincidencia exacta
        val parts = name.split(SEP).map { it.trim() }.filter { it.isNotEmpty() }
        if (parts.size > 1) api.search(parts[0]).artists.firstOrNull { it.id.isNotEmpty() && norm(it.name) == norm(parts[0]) }?.let { return listOf(it) }
        return found.take(6)
    }

    fun pop() { if (stack.isNotEmpty()) stack.removeAt(stack.lastIndex) }
    fun isLiked(id: String) = library.favorites.any { it.track.id == id }

    // ── Sesión y biblioteca (patrón de la guía: cuenta + generación, escritura, relectura con ?rev=) ──

    private val scope = kotlinx.coroutines.MainScope()
    internal val copies get() = DuoApp.instance.playlistCopies
    private var refreshing: kotlinx.coroutines.Job? = null

    /** Tras confirmar la sesión: espejo local de la cuenta al instante y luego el servidor. */
    var changedSources by mutableStateOf<Sources?>(null)
        private set
    private var inventoryJob: kotlinx.coroutines.Job? = null

    /** Refresh only on a server notice. Player and session generation stay intact. */
    fun sourcesChanged() {
        if (!api.standalone || api.user == null) return
        val gen = api.generation
        inventoryJob?.cancel()
        inventoryJob = scope.launch {
            val result = runCatching { api.sources() }.getOrNull() ?: return@launch
            if (api.generation != gen || !isActive) return@launch
            val revision = result.revision ?: return@launch
            api.applyInventory(revision)
            applyDownloadSources(result)
            clearRemoteCache()
            changedSources = result
        }
    }

    fun startSession() {
        if (api.user == null) return
        downloadQuality = prefs.getString("downloadQuality", "original") ?: "original"
        downloads.bind()
        copies.bind()
        val gen = api.generation
        scope.launch {
            downloads.awaitRestored()
            if (gen == api.generation) copies.changeQuality(downloadQuality)
        }
        downloadable = null
        changedSources = null
        player.restoreSaved()
        clearRemoteCache()
        library = lib.mirror(api.profileKey) ?: LibraryDoc()
        history = lib.history(api.profileKey)
        importOffer = !api.standalone && lib.hasLegacy && lib.legacyOwner == null
        refreshLibrary()
    }

    /** Al cerrar sesión: nada de la cuenta anterior queda en pantalla ni en marcha. */
    fun endSession() {
        copies.detach()
        downloads.detach()
        downloadable = null
        inventoryJob?.cancel()
        changedSources = null
        refreshing?.cancel(); resolving?.cancel()
        clearRemoteCache(); searchQuery = ""
        library = LibraryDoc(); history = emptyList(); importOffer = false
        resolved.clear(); net.duomusic.app.data.LuaMixes.clear(); stacks.values.forEach { it.clear() }; artistChoices = emptyList(); tab = Tab.Home
        nowPlaying = false; scope.launch { np.snapTo(1f) }
        player.stop()
    }

    /** Relee la biblioteca con `?rev=`: 304 conserva el espejo. Al arrancar y al volver a primer plano. */
    fun refreshLibrary() {
        val uid = api.user?.id ?: return
        val gen = api.generation
        refreshing?.cancel()
        refreshing = scope.launch {
            val doc = try { api.library(library.rev.takeIf { it > 0 }, library.catalogRev) } catch (e: Exception) { return@launch }
            if(doc==null && api.generation==gen)copies.refresh(library)
            if (doc != null && api.generation == gen && api.user?.id == uid && doc.rev >= library.rev) { library = doc; lib.saveMirror(api.profileKey, doc); copies.refresh(doc) }
        }
    }

    /**
     * Escritura en la biblioteca: estado optimista opcional, envío al core y relectura. Ante error se restaura
     * lo anterior. Si entretanto cambió la cuenta, el resultado se descarta.
     */
    private fun write(optimistic: (LibraryDoc.() -> LibraryDoc)? = null, ok: String? = null, fail: String, block: suspend () -> Unit) {
        val uid = api.user?.id ?: return
        val gen = api.generation
        val before = library
        optimistic?.let { library = library.it() }
        scope.launch {
            try {
                block()
                if (api.generation != gen) return@launch
                ok?.let { message = it }
                playlistVersion++
                val doc = api.library(null)
                if (doc != null && api.generation == gen && api.user?.id == uid && doc.rev >= library.rev) { library = doc; lib.saveMirror(api.profileKey, doc); copies.refresh(doc) }
            } catch (e: Exception) {
                if (api.generation != gen) return@launch
                library = before
                playlistVersion++
                message = if (e is net.duomusic.app.data.AuthException) "La sesión ha caducado" else fail
                refreshLibrary()
            }
        }
    }

    fun isSaved(id: String) = library.savedPlaylists.any { it.id == id }
    /** Guarda / quita la referencia a una playlist del catálogo («Tu biblioteca»); no copia sus canciones. */
    fun toggleSaved(id: String, title: String, coverUrl: String, trackCount: Int) {
        val on = !isSaved(id)
        write({ copy(savedPlaylists = if (on) listOf(net.duomusic.app.data.SavedCatalogPlaylist(id, title, trackCount, coverUrl, System.currentTimeMillis())) + savedPlaylists else savedPlaylists.filter { it.id != id }) },
            ok = if (on) "Playlist guardada" else "Quitada de tu biblioteca", fail = "No se pudo actualizar la playlist guardada") { api.setSavedPlaylist(id, on) }
    }
    fun isAlbumSaved(id: String) = library.savedAlbums.any { it.id == id }
    fun toggleSavedAlbum(a: net.duomusic.app.data.AlbumResp) {
        val on = !isAlbumSaved(a.id)
        write({ copy(savedAlbums = if (on) listOf(net.duomusic.app.data.SavedAlbum(a.id, a.title, a.artist, a.artistId, a.coverUrl, a.year, a.tracks.size, System.currentTimeMillis())) + savedAlbums else savedAlbums.filter { it.id != a.id }) },
            ok = if (on) "Álbum guardado" else "Quitado de tu biblioteca", fail = "No se pudo actualizar el álbum guardado") { api.setSavedAlbum(a.id, on) }
    }
    /** Nuevo orden de una playlist propia; con un conflicto (409) se recarga la actual. */
    fun reorderPlaylist(id: String, tracks: List<Track>) =
        write(ok = "Orden guardado", fail = "No se pudo guardar el orden; se ha recargado la playlist") { api.reorderPlaylist(id, tracks.map { it.id }, library.rev) }
    fun toggleLike(t: Track) {
        val on = !isLiked(t.id)
        write({ copy(favorites = if (on) listOf(SavedTrack(t, System.currentTimeMillis())) + favorites else favorites.filter { it.track.id != t.id }) },
            fail = "No se pudo actualizar «Me gusta»") { api.setFavorite(t, on) }
    }
    /** Crea una playlist propia (con [first] dentro, si se indica). Las creaciones no se reintentan a ciegas. */
    fun createPlaylist(name: String, first: Track? = null) =
        write(ok = if (first != null) "Añadida a «${name.trim()}»" else "Playlist creada", fail = "No se pudo crear la playlist") { api.createPlaylist(name.trim(), listOfNotNull(first)) }
    fun addToPlaylist(id: String, t: Track) = write(ok = "Añadida a la playlist", fail = "No se pudo añadir a la playlist") { api.addToPlaylist(id, listOf(t)) }
    fun removeFromLocal(id: String, t: Track) {
        if (id == "liked") write({ copy(favorites = favorites.filter { it.track.id != t.id }) }, fail = "No se pudo quitar de «Me gusta»") { api.setFavorite(t, false) }
        else write(fail = "No se pudo quitar de la playlist") { api.removeFromPlaylist(id, t.id) }
    }
    fun renamePlaylist(id: String, name: String) =
        write({ copy(playlists = playlists.map { if (it.id == id) it.copy(name = name.trim()) else it }) }, fail = "No se pudo renombrar la playlist") { api.renamePlaylist(id, name.trim()) }
    fun deletePlaylist(id: String) {
        pop()
        write({ copy(playlists = playlists.filter { it.id != id }) }, ok = "Playlist eliminada", fail = "No se pudo eliminar la playlist") { api.deletePlaylist(id) }
    }
    fun setFollow(id: String, follow: Boolean, name: String, image: String) =
        write(ok = if (follow) "Sigues a $name" else "Dejaste de seguir a $name", fail = "No se pudo actualizar") {
            if (!api.setFollow(id, follow, name, image)) throw Exception("follow")
        }

    // ── Biblioteca de la versión anterior (solo en este móvil) ──

    /** Importa «Me gusta» y playlists antiguos en la cuenta actual. Los originales no se borran. */
    fun importLegacy() {
        val uid = api.user?.id ?: return
        importOffer = false
        fun conv(id: String) = if (id.isEmpty() || id.contains(':')) id else "amazon:$id"
        fun Track.v1() = copy(id = conv(id), artistId = conv(artistId), albumId = conv(albumId), artists = artists.map { it.copy(id = conv(it.id)) },
            coverMotionUrl = "", coverMotionTallUrl = "", coverMotionPoster = "", coverMotionTallPoster = "")
        val ts = kotlinx.serialization.builtins.ListSerializer(Track.serializer())
        val pls = lib.legacyPlaylists().mapIndexed { i, p ->
            val local = p.id.replace(Regex("[^A-Za-z0-9_.-]"), "").take(120).ifEmpty { "p$i" }
            """{"id":"$local","name":${org.json.JSONObject.quote(p.name.trim().take(100).ifEmpty { "Playlist" })},"tracks":${net.duomusic.app.data.json.encodeToString(ts, p.tracks.map { it.v1() })}}"""
        }
        val body = """{"source":"android","deviceId":"${lib.deviceId}","favorites":${net.duomusic.app.data.json.encodeToString(ts, lib.legacyLiked().map { it.v1() })},"playlists":[${pls.joinToString(",")}]}"""
        write(ok = "Biblioteca importada en tu cuenta", fail = "No se pudo importar la biblioteca; puedes reintentarlo desde Ajustes") {
            api.importLibrary(body)
            lib.legacyOwner = uid      // alreadyImported true o false: la marca ya está confirmada en el servidor
        }
    }
    /** El usuario no quiere importarla en esta cuenta: no se vuelve a preguntar (los datos siguen en el móvil). */
    fun declineLegacy() { importOffer = false; lib.legacyOwner = "-" }
    /** Hay biblioteca antigua sin importar en esta cuenta (en otra, o descartada, se puede importar aquí también). */
    val hasLegacyLibrary: Boolean get() = !api.standalone && lib.hasLegacy && lib.legacyOwner != api.user?.id
    fun offerLegacyAgain() { importOffer = lib.hasLegacy }
}

private val SEP = Regex("\\s*(?:,|&|\\+|\\sy\\s|\\sx\\s|\\sfeat\\.?\\s|\\sft\\.?\\s|\\sfeaturing\\s|\\swith\\s)\\s*", RegexOption.IGNORE_CASE)
/** Nombre sin acentos, mayúsculas ni signos, para comparar. */
fun norm(s: String) = java.text.Normalizer.normalize(s, java.text.Normalizer.Form.NFD).replace(Regex("\\p{Mn}+"), "").lowercase().replace(Regex("[^\\p{L}\\p{N}]+"), " ").trim()
