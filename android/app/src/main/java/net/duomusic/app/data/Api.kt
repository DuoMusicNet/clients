package net.duomusic.app.data

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.Json
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import coil.imageLoader
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import org.w3c.dom.Element
import java.net.URLEncoder
import javax.xml.parsers.DocumentBuilderFactory

class HistoryResetException : Exception("HISTORY_RESET")
class AuthException : Exception("UNAUTHENTICATED")

private val JSON_TYPE = "application/json".toMediaType()

val json = Json { ignoreUnknownKeys = true; coerceInputValues = true; isLenient = true }

/** La API anterior (`/api/amazon`) responde 410: esta versión de la app ya no sirve. */
/** Disposición de bytes de `/audio` (2 = con `sidx`). Va en la URL y en la clave de caché: no se mezclan rangos de dos layouts. */
const val AUDIO_LAYOUT = "2"

class RetiredException : Exception("Esta versión de la app ya no es compatible con el servidor. Actualízala.")

class Api(private val ctx: Context) {
    private val prefs = ctx.getSharedPreferences("settings", Context.MODE_PRIVATE)
    val session = SessionStore(ctx)
    val directory = Directory(session)
    val server: String get() = session.profile.origin
    val standalone get() = session.profile.standalone
    val profileKey get() = session.profile.key(user?.id.orEmpty(), session.access.sources) + if(session.access.cleanOnly)"|clean" else ""
    val playbackKey get() = session.profile.playbackKey(user?.id.orEmpty(),session.access.sources) + if(session.access.cleanOnly)"|clean" else ""
    val historyEnabled get() = session.profile.history && prefs.getBoolean("uploadListens_$profileKey", true)
    val personalizationAvailable get() = session.profile.personalization
    val hosted get() = !standalone && server == HOSTED_SERVER
    suspend fun resumePlayback(): JSONObject? {
        val result = JSONObject(get(url("playback/resume")))
        return if (result.optString("playbackMode") == "single") result.optJSONObject("snapshot") else null
    }
    suspend fun sources(): Sources = json.decodeFromString(get(url("sources")))
    @Volatile private var inventory = ""
    fun applyInventory(revision: String) = synchronized(sessionLock) {
        if (inventory != revision) {
            inventory = revision
            descriptors.clear()
            cache.clear()
            catalogCache.cancelPending()
        }
    }

    /** Sube en cada login/logout: los resultados de una sesión anterior se descartan al compararla. */
    @Volatile var generation = 0; private set
    private val sessionLock = Any()
    private val changes = MutableStateFlow(0)
    val sessionChanges = changes.asStateFlow()
    private val catalogCache = CatalogCache(java.io.File(ctx.cacheDir, "catalog-v1"), CoroutineScope(SupervisorJob() + Dispatchers.IO))

    @OptIn(coil.annotation.ExperimentalCoilApi::class)
    private fun changedSession() {
        generation++
        descriptors.clear()
        inventory = ""
        cache.clear(); motionCache.clear(); lyricsCache.clear(); noLyricsAt.clear()
        ctx.imageLoader.memoryCache?.clear()
        ctx.imageLoader.diskCache?.clear()
        catalogCache.cancelPending()
        net.duomusic.app.player.Playback.info.clear()
        net.duomusic.app.player.Playback.upcoming=emptyList()
        changes.value = generation
    }

    private fun invalidateSession(token: String?) = synchronized(sessionLock) {
        // Un 401 tardío de A nunca puede cerrar la sesión recién iniciada de B.
        if (token != null && session.token == token) { session.clear(); changedSession() }
    }

    private fun sameSession(version: Int) {
        if (version != generation) throw CancellationException("La cuenta ha cambiado")
    }
    /** Recheck origin and port for every request. Never follow a redirect with credentials. */
    val client: OkHttpClient = OkHttpClient.Builder()
        .followRedirects(false).followSslRedirects(false)
        .addInterceptor { chain ->
            val req = chain.request()
            val token = session.authorization(req.url)
            val download = req.tag(DownloadSession::class.java)
            if (download != null && (token == null || download.generation != generation || !session.access.download)) {
                throw java.io.IOException("La cuenta de la descarga ha cambiado")
            }
            val secured = if (token != null) req.newBuilder().header("Authorization","Bearer $token").build()
                          else req.newBuilder().removeHeader("Authorization").build()
            chain.proceed(secured).also { response ->
                if (token != null && response.code == 401) invalidateSession(token)
            }
        }
        .connectTimeout(15, java.util.concurrent.TimeUnit.SECONDS)
        .readTimeout(90, java.util.concurrent.TimeUnit.SECONDS)
        .build()

    fun artwork(value: String): String = mediaUrl(value)

    fun mediaUrl(value: String): String {
        val raw = value.trim()
        if (raw.isEmpty() || raw.any { it <= ' ' || it == '\\' || it == '\u007f' }) return ""
        val profile = session.profile
        val absolute = when {
            raw.startsWith("//") -> return ""
            raw.startsWith("/") -> (if (profile.standalone) profile.origin else profile.media) + raw
            raw.startsWith("https://") -> raw
            else -> return ""
        }
        val url = absolute.toHttpUrlOrNull() ?: return ""
        val authority = absolute.substringAfter("://").takeWhile { it !in "/?#" }
        if (!url.isHttps || authority.isEmpty() || '@' in authority || url.username.isNotEmpty() || url.password.isNotEmpty()) return ""
        if (url.host == profile.origin.toHttpUrlOrNull()?.host && !profile.accepts(url)) return ""
        return absolute
    }

    var autoplay: Boolean
        get() = personalizationAvailable && prefs.getBoolean("autoplay", true)
        set(value) = prefs.edit().putBoolean("autoplay", value).apply()
    /** Solo builds de depuración: registros de diagnóstico sin datos de cuenta. */
    val debug: Boolean get() = ctx.applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0
    /** ¿Puede este dispositivo decodificar Dolby (E‑AC‑3)? Si no, nunca se pide Atmos (saldría en silencio). */
    val atmosHardware: Boolean by lazy {
        runCatching {
            android.media.MediaCodecList(android.media.MediaCodecList.ALL_CODECS).codecInfos.any { ci ->
                !ci.isEncoder && ci.supportedTypes.any { it.equals("audio/eac3", true) || it.equals("audio/eac3-joc", true) }
            }
        }.getOrDefault(false)
    }
    /** Opción secreta (5 toques sobre el interruptor de Atmos en Ajustes): fuerza Atmos en dispositivos que no lo declaran. */
    var atmosForced: Boolean
        get() = prefs.getBoolean("atmosForced", false)
        set(v) = prefs.edit().putBoolean("atmosForced", v).apply()
    val atmosSupported: Boolean get() = atmosHardware || atmosForced
    /** Espacial efectivo: ajuste del usuario Y soporte del dispositivo. El servidor nuevo admite `spatial` también en servidores propios. */
    val spatialEnabled: Boolean get() = spatial && atmosSupported

    /** Calidad en Wi‑Fi (red sin tarificar). Hereda el antiguo ajuste único. Instalaciones nuevas: 320 (como iOS). */
    var qualityWifi: String
        get() = prefs.getString("qualityWifi", prefs.getString("quality", "320"))!!
        set(v) = prefs.edit().putString("qualityWifi", v).apply()
    /** Calidad con datos móviles (red tarificada). */
    var qualityMobile: String
        get() = prefs.getString("qualityMobile", "192")!!
        set(v) = prefs.edit().putString("qualityMobile", v).apply()

    /** Calidad según la red activa en este momento (se evalúa al abrir cada pista). */
    fun currentQuality(): String {
        val cm = ctx.getSystemService(Context.CONNECTIVITY_SERVICE) as android.net.ConnectivityManager
        return if (cm.isActiveNetworkMetered) qualityMobile else qualityWifi
    }
    /** Carátulas animadas (vídeo en bucle en el reproductor). */
    var animatedCovers: Boolean
        get() = prefs.getBoolean("animatedCovers", true)
        set(v) = prefs.edit().putBoolean("animatedCovers", v).apply()
    var motionOnCellular: Boolean
        get() = prefs.getBoolean("motionOnCellular", true)
        set(v) = prefs.edit().putBoolean("motionOnCellular", v).apply()
    val isMetered: Boolean get() = (ctx.getSystemService(Context.CONNECTIVITY_SERVICE) as android.net.ConnectivityManager).isActiveNetworkMetered
    var spatial: Boolean
        get() = prefs.getBoolean("spatial", false)
        set(v) = prefs.edit().putBoolean("spatial", v).apply()

    val base get() = "$server/api/v1"
    private val descriptors = linkedMapOf<String, Pair<Long, PlaybackDescriptor>>()

    suspend fun playback(trackId: String, quality: String, format: String? = null, layout: String? = null,
                         spatial: Boolean? = null): PlaybackDescriptor = withContext(Dispatchers.IO) {
        val gen = generation
        val body = JSONObject().put("trackId", trackId).put("quality", quality).apply {
            format?.let { put("format", it) }
            layout?.let { put("layout", it) }
            if (spatial == true) put("spatial", true)
        }.toString()
        val key = "$gen:$inventory:$profileKey:${session.access.transcode}:$body"
        synchronized(sessionLock) {
            descriptors[key]?.let { if (android.os.SystemClock.elapsedRealtime() - it.first < 300_000) return@withContext it.second }
        }
        val request = Request.Builder().url(url("playback")).post(body.toRequestBody(JSON_TYPE)).build()
        val raw = kotlinx.coroutines.suspendCancellableCoroutine<String> { continuation ->
            val call = client.newCall(request)
            continuation.invokeOnCancellation { call.cancel() }
            call.enqueue(object : okhttp3.Callback {
                override fun onFailure(call: okhttp3.Call, e: java.io.IOException) = continuation.resumeWith(Result.failure(e))
                override fun onResponse(call: okhttp3.Call, response: okhttp3.Response) {
                    continuation.resumeWith(runCatching {
                        response.use { r -> r.body?.string().orEmpty().also { check(r.code, it) } }
                    })
                }
            })
        }
        val result = json.decodeFromString<PlaybackDescriptor>(raw)
        require(result.trackId == trackId)
        synchronized(sessionLock) {
            sameSession(gen)
            if (descriptors.size >= 32) descriptors.remove(descriptors.keys.first())
            descriptors[key] = android.os.SystemClock.elapsedRealtime() to result
        }
        result
    }
    val user: CoreUser? get() = session.user

    /** URL del core con cada segmento codificado (los ids `amazon:B…` llevan «:» y se envían completos).
     *  La fuente/módulo la decide el servidor (`defaultSource`): el cliente nunca envía `source=`. */
    fun url(vararg segments: String, query: Map<String, String> = emptyMap()): HttpUrl =
        base.toHttpUrl().newBuilder().apply {
            // Rutas fijas con «/»; los ids van codificados del todo (también «:» → %3A)
            segments.forEach { seg -> if (seg.contains('/')) addPathSegments(seg) else addEncodedPathSegment(URLEncoder.encode(seg, "UTF-8").replace("+", "%20")) }
            query.forEach { (k, v) -> addQueryParameter(k, v) }
        }.build()

    /** URL del audio progresivo (fMP4 ya descifrado por el servidor). [next] precalienta hasta 5 pistas de la cola.
     *  `layout=2` trae el índice `sidx` tras el init: ExoPlayer salta directamente al fragmento, sin recorrer el archivo.
     *  Con `quality=original` y sin conversión se pide `format=original` (el fichero tal cual). */
    fun audioUrl(id: String, quality: String, spatial: Boolean, next: List<String> = emptyList()): String {
        val u = url("audio", id, query = buildMap {
            if (!session.access.transcode) {
                put("quality", "original"); put("format", "original")
            } else if (standalone && quality == "original") {
                // Original sin transcode; si se pide espacial se pasa como opción de presentación (los módulos que lo soportan lo entregan).
                put("quality", "original"); put("format", "original")
                if (spatial) put("spatial", "1")
            } else {
                put("quality", quality); put("layout", AUDIO_LAYOUT)
                if (spatial) put("spatial", "1")
                if (!standalone && next.isNotEmpty()) put("next", next.take(5).joinToString(","))
            }
        })
        return u.newBuilder().host(session.profile.media.toHttpUrl().host).port(session.profile.media.toHttpUrl().port).build().toString()
    }

    private suspend fun call(req: Request): String = withContext(Dispatchers.IO) {
        client.newCall(req).execute().use { r ->
            val body = r.body?.string().orEmpty()
            check(r.code, body)
            body
        }
    }

    /** 401 = sesión revocada o caducada (se descarta el token); 410 = app antigua. */
    private fun check(code: Int, body: String) {
        if (code == 401) throw AuthException()
        if (code == 410) throw RetiredException()
        if (code !in 200..299) throw Exception(errorMessage(code, body))
    }

    private suspend fun get(u: HttpUrl): String = call(Request.Builder().url(u).build())
    private suspend fun send(method: String, u: HttpUrl, body: String? = null): String =
        call(Request.Builder().url(u).method(method, body?.toRequestBody(JSON_TYPE) ?: if (method == "DELETE") null else "".toRequestBody(JSON_TYPE)).build())

    /** El servidor responde `{"error", "message"}`: se muestra solo el mensaje, no el JSON crudo. */
    private fun errorMessage(code: Int, body: String): String {
        val msg = runCatching { JSONObject(body).optString("message") }.getOrDefault("").ifEmpty { body.take(400) }
        return "$code $msg".trim()
    }

    private val cache = java.util.concurrent.ConcurrentHashMap<String, Pair<Long, Any>>()
    /** [force] ignora la caché en memoria (tirar para actualizar). Se vacía al cambiar de cuenta. */
    @Suppress("UNCHECKED_CAST")
    private suspend fun <T> cached(u: HttpUrl, ttl: Long = 300_000, force: Boolean = false, parse: (String) -> T): T {
        val gen = generation
        val revision = inventory
        val k = if (revision.isEmpty()) "$profileKey:$u" else "$profileKey:$revision:$u"
        // Las listas editoriales y sus canciones son públicas. La portada personalizada queda en memoria.
        if (u.encodedPath == "/api/v1/catalog/daily" || u.encodedPath.startsWith("/api/v1/catalog/playlists/")) {
            val raw = catalogCache.get(k, ttl, force) { sameSession(gen); get(u).also { sameSession(gen); parse(it) } }
            sameSession(gen)
            return withContext(Dispatchers.Default) { parse(raw) }.also { sameSession(gen) }
        }
        if (!force) cache[k]?.let { if (System.currentTimeMillis() - it.first < ttl) return it.second as T }
        val raw = get(u)
        return withContext(Dispatchers.Default) { parse(raw) }.also {
            synchronized(sessionLock) { sameSession(gen); cache[k] = System.currentTimeMillis() to (it as Any) }
        }
    }

    private val motionCache = java.util.concurrent.ConcurrentHashMap<String, Motion>()
    /** Loop animado de la carátula de la pista (el de su álbum). El servidor responde `200 {}` si no hay; null = sin loop. */
    suspend fun trackMotion(id: String): Motion? {
        motionCache[id]?.let { return it.takeUnless { m -> m.isEmpty } }
        val gen = generation
        val m = try {
            val raw = get(url("catalog/tracks", id, "motion"))
            withContext(Dispatchers.Default) { json.decodeFromString<Motion>(raw) }
        } catch (e: kotlinx.coroutines.CancellationException) { throw e }
        catch (_: Exception) { return null }   // un fallo de red no se cachea
        sameSession(gen)
        motionCache[id] = m
        return m.takeUnless { it.isEmpty }
    }

    // ── Sesión ──

    /** Resultado de comprobar la sesión: válida, no válida, o sin red (se conserva la sesión guardada). */
    enum class Session { Valid, Invalid, Offline }
    suspend fun checkSession(): Session {
        val previous = session.token ?: return Session.Invalid
        return try {
            val r = json.decodeFromString<AuthReply>(get(url("auth/me")))
            synchronized(sessionLock) {
                if (session.token != previous) Session.Invalid
                else if (r.user.id.isEmpty() || r.user.id != session.user?.id || (session.profile.serverId.isNotBlank() && r.serverId!=session.profile.serverId)) {
                    invalidateSession(previous); Session.Invalid
                } else { session.confirm(r); Session.Valid }
            }
        } catch (e: AuthException) { Session.Invalid }
        catch (e: RetiredException) { invalidateSession(previous); Session.Invalid }
        catch (e: java.io.IOException) { Session.Offline }
        // Solo un 401 invalida el token: 429/5xx, respuesta ilegible o similares son fallos recuperables; las cancelaciones se propagan.
        catch (e: kotlinx.coroutines.CancellationException) { throw e }
        catch (e: Exception) { Session.Offline }
    }

    private suspend fun enter(get: suspend () -> Pair<ServerProfile,AuthReply>): String? {
        val gen = generation
        return try {
            val (profile,reply)=get()
            if (reply.session.token.isNullOrEmpty() || reply.user.id.isEmpty()) return "El servidor no devolvió la sesión"
            synchronized(sessionLock) {
                if (gen != generation || session.token!=null) return "Ha cambiado la sesión"
                session.save(reply,profile); changedSession()
            }
            null
        } catch (e: CancellationException) { throw e }
        catch (_: java.io.IOException) { "No se pudo conectar con el servidor" }
        catch (e: Exception) { e.message ?: "No se pudo iniciar sesión" }
    }
    suspend fun login(username:String,password:String,origin:String=session.lastServer): String? =
        enter { directory.local(origin,username,password) }

    suspend fun selectServer(item:DirectoryServer): String? = enter { directory.open(item) }
    /** Prepare the destination completely before interrupting the current player. */
    suspend fun switchOnline(item: DirectoryServer, beforeCommit: () -> Unit) {
        val previous = session.profile
        val credential = session.token ?: throw AuthException()
        val gen = generation
        check(previous.online && previous.issuer == session.accountOrigin)
        val (profile, reply) = directory.open(item)
        check(!reply.session.token.isNullOrEmpty() && reply.user.id.isNotEmpty())
        synchronized(sessionLock) {
            sameSession(gen)
            session.save(reply, profile, beforeCommit)
            changedSession()
        }
        directory.retire(previous, credential)
    }

    fun forgetLocalSession() = synchronized(sessionLock) { session.clear(); changedSession() }

    /** Revoca la sesión en el servidor. Devuelve false si no se pudo confirmar (sin red): la sesión local se conserva. */
    suspend fun logout(): Boolean = withContext(Dispatchers.IO) {
        val previous = session.token
        val ok = try {
            client.newCall(Request.Builder().url(url("auth/logout")).post("".toRequestBody(JSON_TYPE)).build()).execute().use { it.isSuccessful || it.code == 401 }
        } catch (e: java.io.IOException) { false }
        if (ok) synchronized(sessionLock) { if (previous==session.token) { session.clear(); changedSession() } }
        ok
    }

    // ── Catálogo ──

    suspend fun featured(force: Boolean = false) = cached(url("catalog/featured"), 120_000, force) { json.decodeFromString<Featured>(it) }
    suspend fun pools(force: Boolean = false) = cached(url("catalog/daily"), 600_000, force) { json.decodeFromString<PoolsResp>(it).shelves }.also { shelves ->
        // Precarga limitada a las primeras tarjetas; el resto se descarga al entrar en pantalla.
        val loader = coil.Coil.imageLoader(ctx)
        shelves.flatMap { it.items }.map { it.coverUrl }.map { artwork(it) }.filter { it.startsWith("https://") }.distinct().take(12).forEach { cover ->
            loader.enqueue(coil.request.ImageRequest.Builder(ctx).data(cover).size(500).build())
        }
    }
    /** El diario completo (con `generatedAt`), para Novedades. Sin caché de cliente: GET directo, sin `?force=1`
     *  (relanzar la recolección en el servidor es un efecto del parámetro que las apps no deben usar). */
    suspend fun daily(force: Boolean = false): PoolsResp = json.decodeFromString<PoolsResp>(get(url("catalog/daily")))
    /** Descubrimiento: playlists editoriales nuevas, en estantes como el diario. */
    suspend fun discovery(force: Boolean = false) = cached(url("catalog/discovery"), 600_000, force) { json.decodeFromString<PoolsResp>(it) }
    suspend fun search(q: String) = cached(url("catalog/search", query = mapOf("q" to q)), 120_000) { json.decodeFromString<SearchResp>(it) }
    suspend fun uploadListens(account: String, events: org.json.JSONArray) {
        withContext(Dispatchers.IO) {
            val body = JSONObject().put("accountId", account).put("events", events).toString()
            client.newCall(Request.Builder().url(url("history/listens")).post(body.toRequestBody(JSON_TYPE)).build()).execute().use { r ->
                val raw = r.body?.string().orEmpty()
                val code = runCatching { JSONObject(raw).optString("error") }.getOrDefault("")
                if (r.code == 409 && code in listOf("HISTORY_RESET", "PERSONALIZATION_DISABLED", "ACCOUNT_CHANGED", "LISTEN_CONFLICT")) throw HistoryResetException()
                check(r.code, raw)
            }
        }
    }
    suspend fun personalDaily() = json.decodeFromString<PersonalDaily>(get(url("recommendations/daily")))
    /** Only the node session and consented musical descriptions reach the resolver. */
    suspend fun matches(songs: List<MusicReference>, modules: Boolean): List<Track?> {
        val gen = generation
        require(songs.size <= 1000 && session.profile.online)
        val results = ArrayList<Track?>(songs.size)
        for (group in songs.chunked(if (modules) 16 else 80)) {
            sameSession(gen)
            val payload = json.encodeToString(ResolveBody.serializer(), ResolveBody(group, modules))
            val response = send("POST", url("catalog/resolve"), payload)
            sameSession(gen)
            val reply = json.decodeFromString<ResolveResponse>(response)
            results.addAll(reply.ordered(group.size, session.access))
        }
        sameSession(gen)
        return results
    }
    suspend fun startRadio(seed: Track, requestId: String): AiCollection {
        val owner = session.user?.id ?: throw AuthException()
        val result = json.decodeFromString<AiCollection>(send("POST", url("radios"), JSONObject()
            .put("accountId", owner).put("requestId", requestId).put("seed", JSONObject(trackJson(seed))).toString()))
        return awaitRadio(result.id, 0)
    }
    suspend fun nextRadio(id: String, batch: Int, exclude: List<String>): AiCollection {
        val owner = session.user?.id ?: throw AuthException()
        send("POST", url("radios", id, "next"), JSONObject().put("accountId", owner).put("batch", batch)
            .put("exclude", org.json.JSONArray(exclude.takeLast(500))).toString())
        return awaitRadio(id, batch)
    }
    private suspend fun awaitRadio(id: String, batch: Int): AiCollection {
        val gen = generation
        repeat(120) {
            sameSession(gen)
            val result = json.decodeFromString<AiCollection>(get(url("radios", id)))
            if (result.status == "ready" && result.batch >= batch) return result
            if (result.status == "limited") throw Exception("Has alcanzado el límite de generación de hoy. Inténtalo mañana.")
            if (result.status == "failed") throw Exception("No se pudo preparar la radio. Inténtalo más tarde.")
            kotlinx.coroutines.delay(1000)
        }
        throw Exception("La radio sigue preparándose. Inténtalo de nuevo en unos momentos.")
    }

    // ── DJ Lua: petición en texto libre (con o sin canción de referencia) y tandas de continuación ──

    /** Botón/petición de Lua: servicio alojado con personalización o servidor Rust con `djLua`. */
    val luaEnabled get() = personalizationAvailable || session.profile.djLua == true

    /** Lua se puede usar: `enabled` en la cuenta y proveedor de IA disponible (alojado) o DJ habilitado en el nodo. */
    suspend fun luaAvailable(): Boolean {
        if (personalizationAvailable) return try {
            val r = json.decodeFromString<Personalization>(get(url("personalization")))
            r.enabled && r.provider?.available == true
        } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Exception) { false }
        if (session.profile.djLua == true) return try { djSettings().enabled } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Exception) { false }
        return false
    }

    // ── DJ Lua del servidor Rust 1.14: el modelo devuelve búsquedas y el cliente elige las pistas del catálogo ──

    /** `GET /dj`: ajustes del DJ Lua del nodo (`enabled`, `profile`, modelo y proveedor). No expone credenciales. */
    suspend fun djSettings(): DJSettings = try { json.decodeFromString(get(url("dj"))) } catch (e: Exception) { throw djError(e) }

    /** `POST /dj` con `{profile, prompt}` (máx. 200 caracteres): hasta 5 búsquedas que resolver en el catálogo autorizado. */
    suspend fun djSuggestions(profile: String, prompt: String): List<String> = try {
        json.decodeFromString<DJReply>(send("POST", url("dj"), JSONObject().put("profile", profile).put("prompt", prompt.take(200)).toString())).queries
    } catch (e: Exception) { throw djError(e) }

    /** Traduce los códigos del DJ a mensajes que se puedan enseñar al usuario. */
    private fun djError(error: Exception): Exception {
        val text = error.message ?: return error
        val message = when {
            text.contains("DJ_DISABLED") -> "DJ Lua no está activado en este servidor."
            text.contains("DJ_CHANGED") -> "El administrador ha cambiado el modelo de DJ Lua. Inténtalo de nuevo."
            text.contains("DJ_BUSY") -> "Lua está ocupado ahora mismo. Espera un momento."
            text.contains("DJ_UNAVAILABLE") -> "El proveedor de IA de este servidor no está disponible."
            text.contains("DJ_INVALID_RESPONSE") -> "Lua devolvió una respuesta no válida. Inténtalo de nuevo."
            text.contains("SOURCE_NOT_FOUND") -> "No tienes acceso a ninguna fuente de música en este servidor."
            else -> return error
        }
        return Exception("$message")
    }

    // ── Historial de escucha del nodo (servidor Rust: lo registra el servidor al reproducir) ──

    /** `GET /library/listening?period=week|month|year|all|YYYY` */
    suspend fun listening(period: String = "all"): ListeningSummary =
        json.decodeFromString(get(url("library/listening", query = mapOf("period" to period))))
    /** `PUT /library/listening`: activar/desactivar el registro y si se comparte el resumen con el propietario. */
    suspend fun setListening(enabled: Boolean, shareOwner: Boolean) {
        send("PUT", url("library/listening"), JSONObject().put("enabled", enabled).put("shareOwner", enabled && shareOwner).toString())
    }
    /** `DELETE /library/listening`: borrar el historial sin cambiar la preferencia. */
    suspend fun clearListening() { send("DELETE", url("library/listening")) }

    /** Descubrimiento del nodo (`GET /library/discovery`): mezclas diaria y semanal, radar, novedades y tendencias. */
    suspend fun libraryDiscovery(force: Boolean = false) = cached(url("library/discovery"), 600_000, force) { json.decodeFromString<LibraryDiscovery>(it) }

    /** Estado completo de la personalización (ajustes → «Música para ti»). */
    suspend fun personalization(): Personalization = json.decodeFromString<Personalization>(get(url("personalization")))

    /** Activa o desactiva «Música para ti». Desactivar borra perfil, historial y selecciones en el servidor. */
    suspend fun setPersonalization(enabled: Boolean) {
        val owner = session.user?.id ?: throw AuthException()
        val key=profileKey
        send("PUT", url("personalization"), JSONObject().put("accountId", owner).put("enabled", enabled).toString())
        prefs.edit().putBoolean("uploadListens_$key",enabled).apply()
    }

    /** Borra el historial de escuchas (mantiene la personalización). Los pendientes locales los descarta ListenHistory. */
    suspend fun deleteHistory() = send("DELETE", url("history/listens"))

    /** Crea una selección de Lua. [requestId] nuevo por acción; si un fallo transitorio llega antes del
     *  identificador, repetir con el mismo UUID (reutilizarlo con otro texto da 409). */
    suspend fun askLua(message: String, seed: Track? = null, exclude: List<String> = emptyList(), requestId: String = java.util.UUID.randomUUID().toString()): AiCollection {
        val owner = session.user?.id ?: throw AuthException()
        val body = JSONObject().put("accountId", owner).put("requestId", requestId)
            .put("message", message.trim().replace('\n', ' ').take(500))
        seed?.let { body.put("seed", JSONObject(trackJson(it))) }
        if (exclude.isNotEmpty()) body.put("exclude", org.json.JSONArray(exclude.take(200)))
        val first = json.decodeFromString<AiCollection>(send("POST", url("dj"), body.toString()))
        return awaitDj(first.id, 0)
    }

    /** Tanda siguiente de una selección de Lua: [batch] es la última aplicada + 1 (entre 1 y 7). */
    suspend fun nextDj(id: String, batch: Int, exclude: List<String>): AiCollection {
        val owner = session.user?.id ?: throw AuthException()
        send("POST", url("dj", id, "next"), JSONObject().put("accountId", owner).put("batch", batch)
            .put("exclude", org.json.JSONArray(exclude.takeLast(500))).toString())
        return awaitDj(id, batch)
    }

    /** Estado actual de una selección de Lua (todas las pistas acumuladas). */
    suspend fun djStatus(id: String): AiCollection = json.decodeFromString<AiCollection>(get(url("dj", id)))

    private suspend fun awaitDj(id: String, batch: Int): AiCollection {
        val gen = generation
        var wait = 400L   // guía: espera creciente de 400 ms a 1,5 s y hasta ~4 min a la primera tanda
        repeat(200) {
            sameSession(gen)
            val result = json.decodeFromString<AiCollection>(get(url("dj", id)))
            if (result.batch >= batch && result.tracks.isNotEmpty()) return result
            if (result.status == "limited") throw Exception("Lua ha llegado a su límite de hoy. Inténtalo mañana.")
            if (result.status == "failed") throw Exception(result.error ?: "Lua no pudo preparar la selección.")
            kotlinx.coroutines.delay(wait); wait = (wait * 3 / 2).coerceAtMost(1500)
        }
        throw Exception("Lua sigue preparando la selección. Podrás abrirla más tarde desde Tu biblioteca.")
    }

    suspend fun autoplay(seeds: List<Track>, exclude: List<String>): List<Track> {
        val input = JSONObject().put("seeds", org.json.JSONArray().apply {
            seeds.forEach { put(JSONObject().put("id", it.id).put("title", it.title).put("artist", it.artist)) }
        }).put("exclude", org.json.JSONArray(exclude))
        return json.decodeFromString<ArtistTracksResp>(send("POST", url("catalog/autoplay"), input.toString())).tracks
    }
    suspend fun album(id: String, force: Boolean = false) = cached(url("catalog/albums", id), force = force) { json.decodeFromString<AlbumResp>(it) }
    suspend fun artist(id: String, force: Boolean = false) = cached(url("catalog/artists", id), force = force) { json.decodeFromString<ArtistResp>(it) }
    /** Sin caché: un `preparing` guardado no debe impedir ver que el trabajo ha terminado. */
    suspend fun artistPlaylists(id: String) = json.decodeFromString<ArtistPlaylistsResp>(get(url("catalog/artists", id, "playlists")))
    /** «Ver todas las canciones»: populares + colaboraciones (sin duración ni álbum). */
    suspend fun artistTracks(id: String, force: Boolean = false) =
        cached(url("catalog/artists", id, "tracks", query = mapOf("limit" to "200")), force = force) { json.decodeFromString<ArtistTracksResp>(it).tracks }
    /** [title] ayuda al servidor a dar el nombre real de la playlist del catálogo. Las colecciones de IA (`ai:…`)
     *  crecen en el servidor mientras se preparan, así que no se cachean: siempre se piden frescas. */
    suspend fun playlist(id: String, title: String = "", force: Boolean = false) =
        if (id.startsWith("ai:")) json.decodeFromString<PlaylistResp>(get(url("catalog/playlists", id, query = if (title.isNotEmpty()) mapOf("title" to title) else emptyMap())))
        else cached(url("catalog/playlists", id, query = if (title.isNotEmpty()) mapOf("title" to title) else emptyMap()), force = force) { json.decodeFromString<PlaylistResp>(it) }

    // ── Biblioteca de la cuenta (favoritos, playlists propias, seguidos) ──

    /** `null` = 304, la biblioteca no cambió desde [rev]. */
    suspend fun library(rev: Long?, catalogRev: String? = null): LibraryDoc? = withContext(Dispatchers.IO) {
        // Las lecturas condicionales envían las dos revisiones; una actualización del catálogo cambia `catalogRev` con el mismo `rev`
        val u = url("library", query = buildMap { rev?.let { put("rev", it.toString()); catalogRev?.let { c -> put("catalogRev", c) } } })
        client.newCall(Request.Builder().url(u).build()).execute().use { r ->
            if (r.code == 304) return@withContext null
            val body = r.body?.string().orEmpty()
            check(r.code, body)
            json.decodeFromString<LibraryDoc>(body)
        }
    }

    private fun trackJson(t: Track) = json.encodeToString(Track.serializer(), t)

    suspend fun setFavorite(t: Track, on: Boolean) {
        if (on) send("PUT", url("library/favorites", t.id), """{"track":${trackJson(t)}}""") else send("DELETE", url("library/favorites", t.id))
    }

    suspend fun createPlaylist(name: String, tracks: List<Track> = emptyList()): UserPlaylist =
        json.decodeFromString<UserPlaylistResp>(send("POST", url("library/playlists"),
            """{"name":${JSONObject.quote(name)},"tracks":[${tracks.joinToString(",") { trackJson(it) }}]}""")).playlist

    suspend fun userPlaylist(id: String): UserPlaylist = json.decodeFromString<UserPlaylistResp>(get(url("library/playlists", id))).playlist
    /** Sigue / deja de seguir una playlist del catálogo (referencia en la cuenta; idempotente). */
    suspend fun setSavedPlaylist(id: String, on: Boolean) { if (on) send("PUT", url("library/saved-playlists", id), "{}") else send("DELETE", url("library/saved-playlists", id)) }
    /** Guarda / quita un álbum en la cuenta (idempotente). */
    suspend fun setSavedAlbum(id: String, on: Boolean) { if (on) send("PUT", url("library/saved-albums", id), "{}") else send("DELETE", url("library/saved-albums", id)) }
    /** Orden completo de las pistas actuales; 409 si cambiaron desde la lectura. */
    suspend fun reorderPlaylist(id: String, trackIds: List<String>, expectedRev: Long) {
        send("PUT", url("library/playlists", id, "order"), JSONObject().put("trackIds", org.json.JSONArray(trackIds)).put("expectedRev", expectedRev).toString())
    }
    suspend fun renamePlaylist(id: String, name: String) { send("PATCH", url("library/playlists", id), JSONObject().put("name", name).toString()) }
    suspend fun deletePlaylist(id: String) { send("DELETE", url("library/playlists", id)) }
    suspend fun addToPlaylist(id: String, tracks: List<Track>) { send("POST", url("library/playlists", id, "tracks"), """{"tracks":[${tracks.joinToString(",") { trackJson(it) }}]}""") }
    suspend fun removeFromPlaylist(id: String, trackId: String) { send("DELETE", url("library/playlists", id, "tracks", trackId)) }

    /** Importación única de la biblioteca local antigua (`{source,deviceId,favorites,playlists}`, hasta 5 MiB). */
    suspend fun importLibrary(body: String): String = send("POST", url("library/import"), body)

    suspend fun following(): List<FollowedEntry> = json.decodeFromString<FollowingResp>(get(url("following"))).items

    suspend fun setFollow(id: String, follow: Boolean, name: String = "", image: String = ""): Boolean = try {
        if (follow) send("PUT", url("following", id), JSONObject().put("name", name).apply { if (image.startsWith("https://")) put("imageUrl", image) }.toString())
        else send("DELETE", url("following", id))
        cache.keys.removeIf { it.contains("/catalog/featured") }   // el estante de novedades cambia
        true
    } catch (e: AuthException) { throw e } catch (e: Exception) { false }

    private val lyricsCache = java.util.concurrent.ConcurrentHashMap<String, Lyrics>()
    /** Pistas sin letra y cuándo se comprobó: no se vuelve a preguntar durante 10 min. */
    private val noLyricsAt = java.util.concurrent.ConcurrentHashMap<String, Long>()

    /** Letra TTML de una pista; `404` = no hay letra (se recuerda 10 min). */
    suspend fun lyrics(t: Track, durationSec: Long): Lyrics? = withContext(Dispatchers.IO) {
        val gen = generation
        lyricsCache[t.id]?.let { return@withContext it }
        noLyricsAt[t.id]?.let { if (System.currentTimeMillis() - it < 600_000) return@withContext null }
        val u = url("lyrics", t.id, query = buildMap { put("duration", durationSec.toString()); if (t.albumId.isNotEmpty()) put("albumId", t.albumId) })
        val found = try {
            client.newCall(Request.Builder().url(u).build()).execute().use { r ->
                if (r.code == 401) throw AuthException()
                sameSession(gen)
                if (r.code == 404) { noLyricsAt[t.id] = System.currentTimeMillis(); null }
                else if (!r.isSuccessful) null
                else parseTtml(r.body!!.string(), r.header("X-Lyrics-Source") ?: "")
            }
        } catch (e: AuthException) { throw e } catch (e: Exception) { null }
        sameSession(gen)
        found?.also { lyricsCache[t.id] = it }
    }

    /**
     * TTML de Amazon (un `<p begin>` por línea) o de Apple Music (un `<span>` por palabra o sílaba con tiempos absolutos,
     * espacios como texto entre spans y coros en `ttm:role="x-bg"`). Los prefijos de namespace cambian: se leen por nombre local.
     */
    private fun parseTtml(xml: String, source: String): Lyrics? {
        if (xml.length > 2_097_152 || xml.contains("<!DOCTYPE", ignoreCase = true)) return null
        val doc = DocumentBuilderFactory.newInstance().apply {
            isNamespaceAware = true
            isExpandEntityReferences = false
        }.newDocumentBuilder().apply {
            setEntityResolver { _, _ -> throw org.xml.sax.SAXException("No se permiten referencias externas.") }
        }.parse(xml.byteInputStream())
        val ps = doc.getElementsByTagNameNS("*", "p")
        val raw = (0 until ps.length).map { ps.item(it) as Element }.mapNotNull { p ->
            val main = ArrayList<LyricWord>(); val back = ArrayList<LyricWord>()
            collectWords(p, false, main, back)
            val timed = (main + back).any { it.begin != null }
            val begin = ttmlTime(localAttr(p, "begin")) ?: if (timed) (main + back).firstNotNullOfOrNull { it.begin } else null
            if (timed) {
                // Los paréntesis del coro van pegados a su primera y última palabra: fuera (se pinta como coro)
                val bg = stripParens(back)
                val text = plain(main); val bgText = plain(bg)
                if (text.isEmpty() && bgText.isEmpty()) null
                else LyricLine(begin, if (bgText.isEmpty()) text else if (text.isEmpty()) "($bgText)" else "$text ($bgText)", main, bg)
            } else {
                val text = p.textContent.replace(Regex("\\s+"), " ").trim()
                if (text.isEmpty()) null else LyricLine(begin, text)
            }
        }
        if (raw.isEmpty()) return null
        // ¿Tiempos fiables? Deben crecer y ser mayormente distintos; si no (p. ej. tiempos truncados al minuto),
        // se muestra la letra sin sincronizar en lugar de saltar a líneas equivocadas.
        val t = raw.map { it.time }
        val synced = t.none { it == null } && t.zipWithNext().all { (a, b) -> b!! >= a!! } && t.distinct().size >= raw.size * 0.6
        return Lyrics(if (synced) raw else raw.map { it.copy(time = null, words = emptyList(), backing = emptyList()) }, source, synced)
    }

    private fun localAttr(e: Element, local: String): String {
        val a = e.attributes
        for (i in 0 until a.length) { val n = a.item(i); if ((n.localName ?: n.nodeName.substringAfter(':')) == local) return n.nodeValue }
        return ""
    }

    /** Recorre el párrafo conservando el texto entre spans (las sílabas de una palabra no se separan). */
    private fun collectWords(node: org.w3c.dom.Node, bg: Boolean, main: MutableList<LyricWord>, back: MutableList<LyricWord>) {
        val out = if (bg) back else main
        var c = node.firstChild
        while (c != null) {
            when {
                c.nodeType == org.w3c.dom.Node.TEXT_NODE -> if (c.nodeValue.isNotEmpty()) out.add(LyricWord(c.nodeValue))
                c is Element && (c.localName ?: c.nodeName.substringAfter(':')) == "span" -> {
                    val isBg = bg || localAttr(c, "role") == "x-bg"
                    val hasChildSpans = (0 until c.childNodes.length).any { c!!.childNodes.item(it) is Element }
                    if (hasChildSpans) collectWords(c, isBg, main, back)
                    else {
                        val begin = ttmlTime(localAttr(c, "begin")); val end = ttmlTime(localAttr(c, "end")) ?: begin
                        (if (isBg) back else main).add(LyricWord(c.textContent, begin, end))
                    }
                }
            }
            c = c.nextSibling
        }
    }

    private fun plain(w: List<LyricWord>) = w.joinToString("") { it.text }.split(Regex("\\s+")).filter { it.isNotEmpty() }.joinToString(" ")

    private fun stripParens(w: List<LyricWord>): List<LyricWord> {
        val l = w.toMutableList()
        l.indexOfFirst { it.begin != null }.takeIf { it >= 0 && l[it].text.startsWith("(") }?.let { l[it] = l[it].copy(text = l[it].text.removePrefix("(")) }
        l.indexOfLast { it.begin != null }.takeIf { it >= 0 && l[it].text.endsWith(")") }?.let { l[it] = l[it].copy(text = l[it].text.removeSuffix(")")) }
        return l
    }

    private fun ttmlTime(s: String): Double? {
        val v = s.trim(); if (v.isEmpty()) return null
        if (v.endsWith("s")) return v.dropLast(1).toDoubleOrNull()
        return v.split(":").map { it.toDoubleOrNull() ?: return null }.fold(0.0) { a, x -> a * 60 + x }
    }
}

/**
 * Almacenamiento local del dispositivo:
 *  - espejo de la biblioteca de cada cuenta (`LibraryDoc`, por `user.id`) para mostrarla sin red;
 *  - historial de búsquedas por cuenta;
 *  - la biblioteca antigua (antes de Core v1) como respaldo hasta importarla; nunca se borra.
 */
class Library(ctx: Context) {
    private val prefs = ctx.getSharedPreferences("library", Context.MODE_PRIVATE)
    private val ts = ListSerializer(Track.serializer())
    private val ps = ListSerializer(LocalPlaylist.serializer())
    private val ss = ListSerializer(kotlinx.serialization.serializer<String>())

    fun mirror(uid: String): LibraryDoc? = prefs.getString("mirror_$uid", null)?.let { runCatching { json.decodeFromString<LibraryDoc>(it) }.getOrNull() }
    fun saveMirror(uid: String, doc: LibraryDoc) = prefs.edit().putString("mirror_$uid", json.encodeToString(LibraryDoc.serializer(), doc)).apply()

    private val hs = ListSerializer(RecentItem.serializer())
    /** Historial de la búsqueda de la cuenta (más reciente primero, máx. 20). Hasta la 1.46 solo eran textos (`recents_`). */
    fun history(uid: String): List<RecentItem> = prefs.getString("history_$uid", null)?.let { runCatching { json.decodeFromString(hs, it) }.getOrNull() }
        ?: prefs.getString("recents_$uid", null)?.let { runCatching { json.decodeFromString(ss, it) }.getOrNull() }?.map { RecentItem("query", title = it) }
        ?: emptyList()
    fun saveHistory(uid: String, l: List<RecentItem>) = prefs.edit().putString("history_$uid", json.encodeToString(hs, l)).remove("recents_$uid").apply()

    // Biblioteca antigua (claves `liked` y `pls`): solo lectura, como respaldo de la importación
    fun legacyLiked(): List<Track> = prefs.getString("liked", null)?.let { runCatching { json.decodeFromString(ts, it) }.getOrNull() } ?: emptyList()
    fun legacyPlaylists(): List<LocalPlaylist> = prefs.getString("pls", null)?.let { runCatching { json.decodeFromString(ps, it) }.getOrNull() } ?: emptyList()
    val hasLegacy: Boolean get() = legacyLiked().isNotEmpty() || legacyPlaylists().any { it.tracks.isNotEmpty() || it.name.isNotBlank() }
    /** Cuenta en la que se importó (o se descartó importar) la biblioteca antigua: no se vuelve a ofrecer. */
    var legacyOwner: String?
        get() = prefs.getString("legacyOwner", null)
        set(v) = prefs.edit().putString("legacyOwner", v).apply()

    /** Id estable del dispositivo para la marca de importación (`source + deviceId`). */
    val deviceId: String get() = prefs.getString("deviceId", null) ?: java.util.UUID.randomUUID().toString().also { prefs.edit().putString("deviceId", it).apply() }
}
