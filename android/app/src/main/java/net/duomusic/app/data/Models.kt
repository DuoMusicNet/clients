package net.duomusic.app.data

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable data class ArtistRef(val id: String = "", val name: String = "")

@Serializable
data class PlaybackDescriptor(
    val trackId: String = "", val kind: String = "progressive", val audioUrl: String = "",
    val delivery: String = "", val format: String = "", val drm: String? = null,
    val keys: Map<String, String> = emptyMap(), val manifest: String? = null,
    val info: PlaybackInfo = PlaybackInfo(),
) {
    override fun toString() = "PlaybackDescriptor(trackId=$trackId, kind=$kind)"
}

@Serializable
data class PlaybackInfo(
    val codec: String? = null, val sourceCodec: String? = null, val bitrate: Int? = null,
    val sampleRate: Int? = null, val duration: Double? = null, val provider: String? = null,
    val seekable: Boolean? = null, val replayGainDb: Double? = null, val replayPeak: Double? = null,
    val spatial: kotlinx.serialization.json.JsonPrimitive? = null,
)

@Serializable
data class Track(
    val id: String = "",
    val title: String = "",
    val duration: Double = 0.0,
    val artist: String = "",
    val artistId: String = "",
    val albumId: String = "",
    val album: String = "",
    val coverUrl: String = "",
    val coverUrlHi: String = "",       // carátula ~2000 px de Apple Music (opcional)
    val artists: List<ArtistRef> = emptyList(),   // la búsqueda nativa puede dejar `artistId` vacío y traer aquí el id
    // Loop de la carátula: las pistas de `album/:id` heredan los cuatro campos de su álbum
    val coverMotionUrl: String = "", val coverMotionTallUrl: String = "", val coverMotionPoster: String = "", val coverMotionTallPoster: String = "",
    val explicit: Boolean = false,
    val isrc: String? = null,
    val recordingId: String? = null,
    val releaseId: String? = null,
    val artistMbid: String? = null,
    val genre: String? = null,
    val year: Int? = null,
) {
    /** Id del artista principal: `artistId` o, si llega vacío, el primero de `artists` que tenga id. */
    val mainArtistId: String get() = artistId.ifEmpty { artists.firstOrNull { it.id.isNotEmpty() }?.id ?: "" }
    val motion: Motion? get() = Motion(coverMotionUrl, coverMotionTallUrl, coverMotionPoster, coverMotionTallPoster).takeUnless { it.isEmpty }
    /** Copia con el loop de [m] si la pista no trae el suyo. */
    fun withMotion(m: Motion?): Track = if (m == null || motion != null) this
        else copy(coverMotionUrl = m.square, coverMotionTallUrl = m.tall, coverMotionPoster = m.squarePoster, coverMotionTallPoster = m.tallPoster)
}

@Serializable
data class Album(
    val id: String = "",
    val title: String = "",
    val artist: String = "",
    val artistId: String = "",
    val coverUrl: String = "",
    val coverUrlHi: String = "",
    val year: Int = 0,
    val trackCount: Int = 0,
    val type: String = "",   // album | ep | compilation | single (solo en la ficha de artista)
)

@Serializable data class ArtistInfo(val id: String = "", val name: String = "", val imageUrl: String = "", val bannerUrl: String = "")
@Serializable data class PlaylistInfo(
    val id: String = "", val title: String = "", val trackCount: Int = 0, val coverUrl: String = "",
    val sourceTrackCount: Int = 0, val unavailableTrackCount: Int = 0, val indexedAt: Long = 0, val collection: String = "",   // `collection`: daily | discovery | artist
)
@Serializable data class Shelf<T>(val title: String = "", val items: List<T> = emptyList())

@Serializable
data class SearchResp(
    val tracks: List<Track> = emptyList(),
    val albums: List<Album> = emptyList(),
    val artists: List<ArtistInfo> = emptyList(),
    val playlists: List<PlaylistInfo> = emptyList(),
)

@Serializable
data class Featured(
    val albums: Shelf<Album> = Shelf(),
    val artists: Shelf<ArtistInfo> = Shelf(),
    val followed: Shelf<Album>? = null,
    val pools: Shelf<PlaylistInfo>? = null,   // «Diario Amazon»: solo cuando la recolección diaria tiene datos
    val playlists: Shelf<PlaylistInfo>? = null,   // playlists editoriales de la portada del servidor
)

@Serializable data class FollowedEntry(val id: String = "", val name: String = "", val imageUrl: String = "", val addedAt: Long = 0)
@Serializable data class FollowingResp(val rev: Long = 0, val items: List<FollowedEntry> = emptyList())

// ── Core v1: sesión y biblioteca en el servidor (SQLite), separada por cuenta ──
@Serializable data class CoreUser(val id: String = "", val username: String = "", val role: String = "")
@Serializable data class CoreSession(val expiresAt: Long = 0, val token: String? = null, val tokenType: String? = null,
    val queueScope: String? = null)
@Serializable data class AuthReply(val user: CoreUser = CoreUser(), val session: CoreSession = CoreSession(),
    val serverId: String = "", val access: Access = Access(),
    val playbackResume: Boolean = false, val playbackMode: String? = null)
@Serializable data class SavedTrack(val track: Track = Track(), val addedAt: Long = 0)
/** Fila del índice de playlists propias (`u…`): sin pistas, se piden con `/library/playlists/{id}`. */
@Serializable data class UserPlaylistRow(val id: String = "", val name: String = "", val createdAt: Long = 0, val updatedAt: Long = 0, val trackCount: Int = 0, val coverUrl: String = "")
@Serializable data class UserPlaylist(val id: String = "", val name: String = "", val createdAt: Long = 0, val updatedAt: Long = 0, val tracks: List<SavedTrack> = emptyList())
@Serializable data class UserPlaylistResp(val rev: Long = 0, val playlist: UserPlaylist = UserPlaylist())
/** Referencia a una playlist del catálogo guardada en la cuenta; `available:false` conserva la referencia si la fuente falla temporalmente. */
@Serializable data class SavedCatalogPlaylist(
    val id: String = "", val title: String = "", val trackCount: Int = 0, val coverUrl: String = "", val addedAt: Long = 0, val indexedAt: Long = 0, val available: Boolean = true,
)
/** Álbum guardado en la cuenta (solo metadatos; al abrirlo se pide el detalle del catálogo). */
@Serializable data class SavedAlbum(
    val id: String = "", val title: String = "", val artist: String = "", val artistId: String = "", val coverUrl: String = "", val year: Int = 0, val trackCount: Int = 0, val addedAt: Long = 0,
)
@Serializable data class LibraryDoc(
    val rev: Long = 0, val favorites: List<SavedTrack> = emptyList(), val playlists: List<UserPlaylistRow> = emptyList(), val following: List<FollowedEntry> = emptyList(),
    val savedPlaylists: List<SavedCatalogPlaylist> = emptyList(), val savedAlbums: List<SavedAlbum> = emptyList(), val catalogRev: String? = null,
)

/** Listas diarias editoriales (`/catalog/daily`): estantes de playlists `{id, title, coverUrl}`. */
@Serializable data class PoolsResp(val shelves: List<Shelf<PlaylistInfo>> = emptyList(), val note: String = "", val generatedAt: String? = null)

/** Entrada del historial de la búsqueda: lo buscado (`query`) o lo abierto desde los resultados (`artist|album|playlist|track`). */
@Serializable data class RecentItem(val kind: String, val id: String = "", val title: String, val sub: String = "", val image: String = "", val track: Track? = null) {
    fun sameAs(o: RecentItem) = kind == o.kind && if (kind == "query") title.equals(o.title, true) else id == o.id
}

@Serializable
data class AlbumResp(
    val id: String = "", val title: String = "", val artist: String = "", val artistId: String = "",
    val coverUrl: String = "", val coverUrlHi: String = "", val year: Int = 0, val tracks: List<Track> = emptyList(),
    val coverMotionUrl: String = "", val coverMotionTallUrl: String = "", val coverMotionPoster: String = "", val coverMotionTallPoster: String = "",
) {
    /** Carátula animada del álbum, si la tiene. */
    val motion: Motion? get() = Motion(coverMotionUrl, coverMotionTallUrl, coverMotionPoster, coverMotionTallPoster).takeUnless { it.isEmpty }
}

@Serializable data class ArtistResp(
    val artist: ArtistInfo = ArtistInfo(), val albums: List<Album> = emptyList(), val singles: List<Album> = emptyList(), val tracks: List<Track> = emptyList(),
    /** Playlists «This Is» del artista; `playlistsStatus` puede llegar como cadena o como objeto `{status, retryAfter}`. */
    val playlists: List<PlaylistInfo> = emptyList(), val playlistsStatus: kotlinx.serialization.json.JsonElement? = null,
) {
    val playlistsState: String get() = when (val s = playlistsStatus) {
        is kotlinx.serialization.json.JsonPrimitive -> s.content
        is kotlinx.serialization.json.JsonObject -> (s["status"] as? kotlinx.serialization.json.JsonPrimitive)?.content.orEmpty()
        else -> ""
    }
}
/** `GET /catalog/artists/{id}/playlists`: estado actual sin esperar a la preparación (`ready | preparing | empty | unavailable`). */
@Serializable data class ArtistPlaylistsResp(val artistId: String = "", val status: String = "", val playlists: List<PlaylistInfo> = emptyList(), val retryAfter: Int = 5)
@Serializable data class ArtistTracksResp(val tracks: List<Track> = emptyList())
@Serializable data class PlaylistResp(val id: String = "", val title: String = "", val coverUrl: String = "", val tracks: List<Track> = emptyList())

@Serializable data class LocalPlaylist(val id: String, val name: String, val tracks: List<Track> = emptyList())
/** Fragmento de una línea con tiempo por palabra o sílaba (Apple Music), en segundos absolutos de la canción. Sin tiempo: texto de enlace. */
data class LyricWord(val text: String, val begin: Double? = null, val end: Double? = null)
/** [words]: voz principal con tiempos; [backing]: coros (`ttm:role="x-bg"`). Vacíos si la letra es solo por línea. */
data class LyricLine(val time: Double?, val text: String, val words: List<LyricWord> = emptyList(), val backing: List<LyricWord> = emptyList())
/** Letra + fuente (`amazon`/`apple`) + si los tiempos son fiables para sincronizar. */
data class Lyrics(val lines: List<LyricLine>, val source: String, val synced: Boolean) {
    /** Hay tiempos por palabra (`X-Lyrics-Timing: word`): barrido progresivo. */
    val wordTimed: Boolean get() = synced && lines.any { it.words.isNotEmpty() }
}

/** Carátula animada de un álbum: HLS cuadrado 1:1 y alto 3:4 (canvas a pantalla completa), cada uno con su frame fijo. */
@Serializable
data class Motion(
    @SerialName("coverMotionUrl") val square: String = "",
    @SerialName("coverMotionTallUrl") val tall: String = "",
    @SerialName("coverMotionPoster") val squarePoster: String = "",
    @SerialName("coverMotionTallPoster") val tallPoster: String = "",
) { val isEmpty get() = square.isEmpty() && tall.isEmpty() }

@Serializable data class AiCollection(val id: String = "", val title: String = "", val status: String = "queued", val batch: Int = -1,
    val tracks: List<Track> = emptyList(), val coverUrl: String = "", val trackCount: Int = 0, val error: String? = null,
    val kind: String = "", val nextStatus: String? = null, val nextError: String? = null)
@Serializable data class PersonalDaily(val playlists: List<AiCollection> = emptyList(), val historyReady: Boolean = false)
/** Estado de la personalización para la cuenta: `enabled` y si el proveedor de IA está disponible. */
@Serializable data class Personalization(val enabled: Boolean = false, val retentionDays: Int = 90, val provider: AiProvider? = null)
@Serializable data class AiProvider(val available: Boolean? = null)

// ── Servidor Rust 1.14: DJ Lua, descubrimiento e historial ──

/** `GET /dj`: ajustes del DJ Lua del nodo. `profile` identifica la configuración del modelo y se envía al pedir sugerencias. */
@Serializable data class DJSettings(val enabled: Boolean = false, val model: String = "", val profile: String = "", val provider: String = "", val local: Boolean = false)
/** `POST /dj` con `{profile, prompt}`: hasta 5 búsquedas que el cliente resuelve en su catálogo autorizado. */
@Serializable data class DJReply(val queries: List<String> = emptyList())

@Serializable data class MusicFacet(val name: String = "", val count: Int = 0)
@Serializable data class DiscoveryTrend(val track: Track = Track(), val listeners: Int = 0)
/** `GET /library/discovery`: mezclas diaria/semanal, radar de artistas, novedades y tendencias calculadas en el nodo. */
@Serializable data class LibraryDiscovery(
    val daily: List<Track> = emptyList(), val weekly: List<Track> = emptyList(), val recent: List<Track> = emptyList(), val radar: List<Track> = emptyList(),
    val personalized: Boolean = false, val trends: List<DiscoveryTrend> = emptyList(),
    val genres: List<MusicFacet> = emptyList(), val moods: List<MusicFacet> = emptyList(), val decades: List<MusicFacet> = emptyList(),
)
@Serializable data class ListeningTotals(val plays: Int = 0, val tracks: Int = 0, val artists: Int = 0, val playedMs: Long = 0)
/** Fila de `top`/`recent` de `GET /library/listening`: la pista puede faltar si ya no está en las fuentes accesibles. */
@Serializable data class ListeningRank(val id: String = "", val count: Int = 0, val last: Double = 0.0, val playedMs: Double = 0.0, val track: Track? = null)
@Serializable data class ListeningArtist(val artist: String = "", val plays: Int = 0, val playedMs: Long = 0)
@Serializable data class ListeningAlbum(val album: String = "", val artist: String = "", val plays: Int = 0, val playedMs: Long = 0)
@Serializable data class ListeningDay(val date: String = "", val plays: Int = 0, val playedMs: Long = 0)
@Serializable data class ListeningYear(val year: String = "")
/** `GET /library/listening?period=week|month|year|all|YYYY` (el servidor registra las escuchas al reproducir). */
@Serializable data class ListeningSummary(
    val enabled: Boolean = false, val shareOwner: Boolean = false, val period: String = "all",
    val totals: ListeningTotals = ListeningTotals(), val recent: List<ListeningRank> = emptyList(), val top: List<ListeningRank> = emptyList(),
    val artists: List<ListeningArtist> = emptyList(), val albums: List<ListeningAlbum> = emptyList(), val days: List<ListeningDay> = emptyList(),
    val years: List<ListeningYear> = emptyList(),
)

/** Selección local de DJ Lua (servidor Rust): pistas resueltas en el catálogo a partir de las búsquedas del modelo. */
@Serializable data class LuaMix(val id: String, val prompt: String, val title: String, val queries: List<String> = emptyList(), val tracks: List<Track> = emptyList())
