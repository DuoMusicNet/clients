package net.duomusic.app.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import java.util.concurrent.TimeUnit

const val HOSTED_SERVER = "https://web.duomusic.net"
/** Servicio oficial de cuentas de DuoMusic: fijo, no se escribe en el login. */
const val OFFICIAL_ISSUER = "https://api.duomusic.net"
const val OFFICIAL_WEB = "https://web.duomusic.net"

fun musicOrigin(input: String): String {
    val s = input.trim()
    val parsed = (if ("://" in s) s else "https://$s").toHttpUrlOrNull()
    require(parsed != null && parsed.isHttps && parsed.username.isEmpty() && parsed.password.isEmpty() &&
        parsed.query == null && parsed.fragment == null && parsed.encodedPath.trimEnd('/') in listOf("", "/api/v1")) {
        "Escribe el origen HTTPS del servidor sin ruta ni credenciales."
    }
    return parsed.newBuilder().encodedPath("/").build().toString().trimEnd('/')
}

@Serializable
data class ServerProfile(
    val origin: String = HOSTED_SERVER,
    val serverId: String = "",
    val name: String = "DuoMusic",
    val standalone: Boolean = false,
    val online: Boolean = false,
    val issuer: String = "",
    val history: Boolean = true,
    val personalization: Boolean = true,
    val privateArtwork: Boolean = false,
    val relayed: Boolean = false,
    val downloads: Boolean = false,
    val preferDirect: Boolean = false,
    val queueScope: String? = null,
    /** Capacidades del servidor Rust: nil en perfiles guardados por versiones anteriores. */
    val djLua: Boolean? = null,
    val listeningHistory: Boolean? = null,
    val discovery: Boolean? = null,
) {
    fun playbackKey(user: String, allowed: List<String>? = null): String {
        val scope = queueScope
        if (online && user.isNotEmpty() && scope != null && scope.matches(Regex("[0-9a-f]{64}"))) {
            return copy(origin = "queue:$issuer:$scope").key(user,allowed)
        }
        return key(user,allowed)
    }
    fun requireDirect() {
        check(!relayed) { "Esta dirección es de acceso remoto. Usa Cuenta general." }
    }
    // Only the original hosted client used a separate audio origin.
    val media: String get() = if (!standalone && !online && origin == HOSTED_SERVER)
        "https://legacy.duomusic.net" else origin

    fun accepts(url: HttpUrl): Boolean {
        if (!url.isHttps || url.username.isNotEmpty() || url.password.isNotEmpty()) return false
        val root = url.newBuilder().encodedPath("/").query(null).fragment(null).build().toString().trimEnd('/')
        return (root == origin && url.encodedPath.startsWith("/api/v1/")) ||
            (root == media && url.encodedPath.startsWith("/api/v1/audio/"))
    }

    fun key(user: String, allowed: List<String>? = null): String {
        if (origin == HOSTED_SERVER && !standalone && !online) return user
        return listOf(origin, serverId, user, if (online) "online" else "direct", allowed?.sorted()?.joinToString(",") ?: "*").joinToString(":")
    }
}

@Serializable data class Access(val connect: Boolean = true, val transcode: Boolean = true,
    val download: Boolean = true, val sources: List<String>? = null, val cleanOnly:Boolean = false)
@Serializable data class DirectoryServer(val serverId: String, val name: String, val origin: String,
    val role: String = "member", val online: Boolean = false, val relayed: Boolean = false,
    val relayRequired: Boolean = false, val directOrigin: String? = null, val lanOrigin:String?=null,
    val state: String = "", val invite: String = "") {
    fun choices():List<DirectoryServer> = buildList {
        val main=directOrigin?.toHttpUrlOrNull()
        val local=lanOrigin?.toHttpUrlOrNull()
        if(!relayRequired && main!=null && local!=null && main.isHttps && local.isHttps && main.port==local.port &&
            local.host.substringBefore('.').matches(Regex("lan-[a-f0-9]{16}")) &&
            main.host.substringAfter('.').matches(Regex("[a-f0-9]{32}[.][a-z0-9.-]+")) &&
            main.host.substringAfter('.')==local.host.substringAfter('.') &&
            runCatching { musicOrigin(lanOrigin!!) }.getOrNull()==lanOrigin) {
            add(copy(origin=lanOrigin!!,directOrigin=lanOrigin,relayed=false))
        }
        add(this@DirectoryServer)
        if(relayed && directOrigin!=null && !relayRequired)add(copy(directOrigin=null,lanOrigin=null))
    }
    val label: String get() = when {
        relayRequired -> "Pasarela desconectada"
        origin == lanOrigin && directOrigin == origin -> "Usar red local segura"
        directOrigin != null -> "HTTPS directo"
        relayed -> "Usar pasarela de DuoMusic"
        else -> origin
    }
}
@Serializable data class DirectoryPage(val items: List<DirectoryServer>)
@Serializable data class DeviceApproval(val userCode: String, val deviceCode: String, val expiresAt: Long, val interval: Long)
@Serializable data class SourceCapabilities(val download: Boolean = false)
@Serializable data class SourceSummary(val id: String, val name: String, val available: Boolean = false,
    val capabilities: SourceCapabilities? = null)
@Serializable data class Sources(val items: Map<String, SourceSummary> = emptyMap(), val defaultSource: String? = null,
    val revision: String? = null) {
    val downloadable: Set<String> get() = items.filterValues { it.available && it.capabilities?.download == true }.keys
}

/** Separate, anonymous transport. A central token is only used on its stored issuer. */
class Directory(private val session: SessionStore) {
    private val http = OkHttpClient.Builder().followRedirects(false).followSslRedirects(false)
        .connectTimeout(12, TimeUnit.SECONDS).readTimeout(20, TimeUnit.SECONDS).build()
    private val probe = http.newBuilder().callTimeout(1400,TimeUnit.MILLISECONDS).build()
    private suspend fun call(origin: String, path: String, payload: JSONObject? = null, account: Boolean = false,
                             checking: Boolean = false) =
        withContext(Dispatchers.IO) {
            val builder = Request.Builder().url(musicOrigin(origin) + path)
            if (account) {
                val token = session.accountToken(origin) ?: throw IllegalStateException("Vuelve a autorizar DuoMusic.")
                builder.header("Authorization", "Bearer $token")
            }
            if (payload != null) builder.post(payload.toString().toRequestBody("application/json".toMediaType()))
            (if (checking) probe else http).newCall(builder.build()).execute().use { r ->
                if (!r.isSuccessful) {
                    if (account && r.code == 401 && session.accountOrigin == origin) session.clearAccount()
                    throw IllegalStateException(when (r.code) {
                        401 -> if (account) "Vuelve a autorizar DuoMusic." else "Usuario o contraseña incorrectos."
                        403 -> "Esta cuenta no tiene acceso al servidor."
                        410 -> "El código ha caducado. Vuelve a solicitarlo."
                        429 -> "Demasiados intentos. Espera un minuto."
                        else -> "No se pudo completar la conexión (HTTP ${r.code})."
                    })
                }
                val source = checkNotNull(r.body).source()
                check(!source.request(1_048_577L)) { "Respuesta demasiado grande." }
                source.readUtf8()
            }
        }

    suspend fun begin(raw: String): DeviceApproval {
        val issuer = musicOrigin(raw)
        val discovery = JSONObject(call(issuer,"/v1"))
        check(discovery.optString("service") == "accounts" && discovery.optString("issuer") == issuer) {
            "Esta dirección no corresponde al servicio de cuentas."
        }
        val code = json.decodeFromString<DeviceApproval>(call(issuer, "/v1/devices/start", JSONObject().put("platform","android")))
        check(Regex("[A-Z0-9-]{6,18}").matches(code.userCode)) { "Código de dispositivo inválido." }
        return code
    }

    suspend fun poll(raw: String, approval: DeviceApproval): Boolean {
        val issuer = musicOrigin(raw)
        val reply = JSONObject(call(issuer, "/v1/devices/token", JSONObject().put("deviceCode",approval.deviceCode)))
        if (reply.optString("state") == "pending") return false
        check(reply.getString("state") == "authorized")
        session.saveAccount(issuer,reply.getJSONObject("session").getString("token"))
        return true
    }

    /** General-account tokens must never be attached to a music node. */
    internal suspend fun community(action: CommunityAction, param: String? = null, body: JSONObject? = null): String {
        val profile = session.profile
        val issuer = session.accountOrigin
        check(profile.online && issuer.isNotEmpty() && profile.issuer == issuer) { "Necesitas una cuenta general." }
        val token = session.accountToken(issuer) ?: error("Vuelve a autorizar DuoMusic.")
        val endpoint = (musicOrigin(issuer) + "/v1/community/" + action.resource).toHttpUrl().newBuilder()
        if (param != null) endpoint.addQueryParameter(action.query, param.take(100))
        val response = call(issuer,endpoint.build().toString().removePrefix(issuer),body,account=true)
        check(session.profile == profile && session.accountToken(issuer) == token) { "La sesión ha cambiado." }
        return response
    }

    suspend fun servers(issuer: String): List<DirectoryServer> =
        json.decodeFromString<DirectoryPage>(call(issuer,"/v1/me/servers",account=true)).items.flatMap{it.choices()}

    /** Revoke the previous music session without attaching the new credential. */
    fun retire(profile: ServerProfile, token: String) {
        val req = Request.Builder().url(profile.origin + "/api/v1/auth/logout")
            .post("{}".toRequestBody("application/json".toMediaType()))
            .header("Authorization", "Bearer $token").build()
        if (!profile.accepts(req.url)) return
        http.newCall(req).enqueue(object : okhttp3.Callback {
            override fun onFailure(call: okhttp3.Call, e: java.io.IOException) { /* finite server lease */ }
            override fun onResponse(call: okhttp3.Call, response: okhttp3.Response) { response.close() }
        })
    }

    suspend fun forget() {
        val issuer = session.accountOrigin
        try { if (issuer.isNotEmpty()) call(issuer,"/v1/auth/logout",JSONObject(),account=true) }
        finally { session.clearAccount() }
    }

    private suspend fun profile(raw: String, checking: Boolean = false): ServerProfile {
        val origin = musicOrigin(raw)
        val info = JSONObject(call(origin,"/api/v1",checking=checking))
        check(info.optInt("apiVersion") == 1) { "Versión de servidor no compatible." }
        val caps = info.optJSONObject("capabilities")
        val own = caps?.optBoolean("serverSideAudio") == true
        fun cap(name: String): Boolean? = if (caps?.has(name) == true) caps.optBoolean(name) else null
        return ServerProfile(origin=origin, serverId=info.optString("serverId"),
            name=info.optString("serverName").ifEmpty { origin.toHttpUrl().host }, standalone=own,
            issuer=info.optJSONObject("accounts")?.optString("origin").orEmpty(),
            history=caps?.optBoolean("history", !own) ?: !own, personalization=caps?.optBoolean("personalization",!own) ?: !own,
            privateArtwork=caps?.optBoolean("privateArtwork") == true, relayed=caps?.optBoolean("relayed") == true,
            downloads=own && caps?.optBoolean("downloads") == true,
            preferDirect=caps?.optBoolean("preferDirect") == true,
            djLua=cap("djLua"), listeningHistory=cap("listeningHistory"), discovery=cap("discovery"))
    }

    /** Inicia sesión en el servicio oficial de cuentas con usuario y contraseña de la plataforma. */
    suspend fun login(username: String, password: String, issuer: String = OFFICIAL_ISSUER) {
        val origin = musicOrigin(issuer)
        val discovery = JSONObject(call(origin,"/v1"))
        check(discovery.optString("service") == "accounts" && discovery.optString("issuer") == origin) {
            "Esta dirección no corresponde al servicio de cuentas."
        }
        val body = JSONObject().put("username", username).put("password", password).put("transport", "bearer").toString()
            .toRequestBody("application/json".toMediaType())
        val request = Request.Builder().url(origin + "/v1/auth/login").header("Content-Type","application/json").post(body).build()
        val (code, raw) = withContext(Dispatchers.IO) {
            http.newCall(request).execute().use { r -> r.code to r.body?.string().orEmpty() }
        }
        when (code) {
            200, 201 -> {
                val token = runCatching { JSONObject(raw).optJSONObject("session")?.optString("token").orEmpty() }.getOrDefault("")
                check(token.isNotEmpty()) { "No se pudo iniciar sesión en DuoMusic." }
                session.saveAccount(origin, token)
            }
            202 -> error("Esta cuenta requiere una llave de acceso. Inicia sesión desde la web de DuoMusic.")
            401, 403 -> error("Usuario o contraseña incorrectos")
            429 -> error(runCatching { JSONObject(raw).optString("message") }.getOrDefault("").ifEmpty { "Demasiados intentos. Espera un momento e inténtalo de nuevo." })
            else -> error(runCatching { JSONObject(raw).optString("message") }.getOrDefault("").ifEmpty { "No se pudo iniciar sesión en DuoMusic." })
        }
    }

    /** Servidores de la cuenta general (sin duplicar rutas del mismo servidor ni invitaciones pendientes). */
    suspend fun memberships(): List<DirectoryServer> {
        val issuer = session.accountOrigin
        check(issuer.isNotEmpty()) { "Vuelve a autorizar DuoMusic." }
        val list = servers(issuer)
        return list.filter { it.state.isEmpty() || it.state == "active" || it.state == "accepted" }
            .groupBy { it.serverId.ifBlank { it.origin } }
            .values.map { choices -> choices.firstOrNull { it.directOrigin != null || it.lanOrigin != null } ?: choices.first() }
    }

    /** Servidor con el que entrar desde el login: el último usado si sigue disponible, o el primero accesible. */
    fun preferredServer(from: List<DirectoryServer>): DirectoryServer? {
        val saved = session.lastDirectoryServer
        val usable = from.filter { !it.relayRequired }
        return usable.firstOrNull { it.serverId == saved } ?: usable.firstOrNull()
    }

    suspend fun local(raw: String, user: String, password: String): Pair<ServerProfile,AuthReply> {
        val profile = profile(raw)
        profile.requireDirect()
        val reply = json.decodeFromString<AuthReply>(call(profile.origin,"/api/v1/auth/login",
            JSONObject().put("username",user).put("password",password).put("transport","bearer")))
        check(reply.serverId.isEmpty() || reply.serverId == profile.serverId)
        return profile to reply
    }

    suspend fun open(item: DirectoryServer): Pair<ServerProfile,AuthReply> {
        val issuer = session.accountOrigin
        check(!item.relayRequired && (!issuer.startsWith("https://") || item.origin.startsWith("https://"))) {
            "La pasarela está desconectada. Actualiza la lista de servidores."
        }
        val direct = item.directOrigin?.takeIf { item.relayed && it != issuer && it.startsWith("https://") }?.let { local ->
            try {
                profile(local,checking=true).takeIf { it.origin == local && it.preferDirect && !it.relayed &&
                    it.issuer == issuer && it.serverId == item.serverId }
            } catch (e: kotlinx.coroutines.CancellationException) { throw e }
            catch (_: Exception) { null }
        }
        check(!item.relayed || item.directOrigin==null || direct!=null){
            "No se pudo conectar directamente. Puedes elegir Usar pasarela de DuoMusic."
        }
        val profile = (direct ?: profile(item.origin)).copy(online=true)
        check(profile.serverId.isNotBlank() && profile.serverId == item.serverId && profile.issuer == issuer &&
            (direct != null || (profile.origin == item.origin && profile.relayed == item.relayed))) {
            "Ha cambiado la identidad del servidor."
        }
        check(Regex("[a-zA-Z0-9_-]{1,80}").matches(item.serverId))
        val ticket = JSONObject(call(issuer,"/v1/servers/${item.serverId}/authorizations",JSONObject().put("origin",profile.origin),true))
        check(ticket.getString("serverId")==item.serverId && ticket.getString("origin")==profile.origin)
        val body = JSONObject().put("serverId",item.serverId).put("code",ticket.getString("code")).put("transport","bearer")
        val result = json.decodeFromString<AuthReply>(call(profile.origin,"/api/v1/auth/exchange",body))
        check(result.serverId == item.serverId)
        return profile.copy(queueScope=result.session.queueScope) to result
    }
}
