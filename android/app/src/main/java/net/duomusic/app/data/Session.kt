package net.duomusic.app.data

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Sesión del core (Bearer). El token se guarda cifrado con una clave AES del Android Keystore; el usuario
 * (`id`, nombre, rol) va en claro porque no es secreto. El token solo vive en memoria y en este almacén: nunca en logs ni URLs.
 */
class SessionStore(ctx: Context) {
    private val prefs = ctx.getSharedPreferences("core_session", Context.MODE_PRIVATE)
    private val directory = ctx.getSharedPreferences("directory_session", Context.MODE_PRIVATE)
    val accountOrigin get() = directory.getString("origin", null).orEmpty()
    private val initialOrigin = ""
    val lastServer get() = directory.getString("direct", initialOrigin) ?: initialOrigin
    /** Último servidor de la cuenta abierto con la cuenta general (se recupera al volver a entrar). */
    val lastDirectoryServer get() = directory.getString("server", "").orEmpty()
    @Volatile var profile: ServerProfile = ServerProfile(); private set
    @Volatile var access: Access = Access(); private set
    @Volatile var token: String? = null; private set
    @Volatile var user: CoreUser? = null; private set
    var expiresAt: Long = 0; private set
    @Volatile var verifiedPlayback = false; private set
    @Volatile var playbackResume = prefs.getBoolean("playbackResume", false); private set
    @Volatile var sharedPlayback = prefs.getBoolean("sharedPlayback", false); private set

    @Synchronized fun updatePlayback(mode: String?, supported: Boolean = playbackResume) {
        val shared = supported && mode == "single"
        verifiedPlayback = true
        if (playbackResume == supported && sharedPlayback == shared) return
        playbackResume = supported
        sharedPlayback = shared
        prefs.edit().putBoolean("playbackResume", supported).putBoolean("sharedPlayback", shared).apply()
    }

    init {
        user = prefs.getString("user", null)?.let { runCatching { json.decodeFromString<CoreUser>(it) }.getOrNull() }
        expiresAt = prefs.getLong("expiresAt", 0)
        token = prefs.getString("token", null)?.let { runCatching { decrypt(it) }.getOrNull() }
        try {
            prefs.getString("profile",null)?.let { profile=json.decodeFromString<ServerProfile>(it) }
            prefs.getString("access",null)?.let { access=json.decodeFromString<Access>(it) }
        } catch (_: Exception) { token=null }
        if (token == null || user == null) { token = null; user = null }
    }

    @Synchronized fun saveAccount(issuer: String, credential: String) {
        directory.edit().putString("origin",issuer).putString("bearer",encrypt(credential)).apply()
    }
    @Synchronized fun accountToken(issuer: String): String? {
        if (issuer != accountOrigin || issuer.isEmpty()) return null
        return directory.getString("bearer",null)?.let { runCatching { decrypt(it) }.getOrNull() }
    }
    @Synchronized fun clearAccount() { directory.edit().remove("bearer").remove("origin").apply() }

    @Synchronized fun authorization(url: okhttp3.HttpUrl): String? =
        token?.takeIf { profile.accepts(url) }

    @Synchronized fun save(reply: AuthReply, target: ServerProfile, beforeCommit: () -> Unit = {}) {
        val t = reply.session.token ?: return
        val encrypted=encrypt(t)
        beforeCommit()
        if (!target.online) directory.edit().putString("direct",target.origin).apply()
        else if (target.serverId.isNotEmpty()) directory.edit().putString("server", target.serverId).apply()
        profile=target; access=reply.access
        updatePlayback(reply.playbackMode, reply.playbackResume)
        token = t; user = reply.user; expiresAt = reply.session.expiresAt
        prefs.edit().putString("token", encrypted)
            .putString("profile",json.encodeToString(ServerProfile.serializer(),target))
            .putString("access",json.encodeToString(Access.serializer(),access)).putString("user", json.encodeToString(CoreUser.serializer(), reply.user))
            .putLong("expiresAt", expiresAt).apply()
    }

    /** `/auth/me` confirma la identidad: se actualizan usuario y caducidad (el token no cambia). */
    @Synchronized fun confirm(reply: AuthReply) {
        updatePlayback(reply.playbackMode, reply.playbackResume)
        user = reply.user; expiresAt = reply.session.expiresAt; access=reply.access
        prefs.edit().putString("access",json.encodeToString(Access.serializer(),access)).putString("user", json.encodeToString(CoreUser.serializer(), reply.user)).putLong("expiresAt", expiresAt).apply()
    }

    @Synchronized fun clear() { verifiedPlayback = false; sharedPlayback = false; playbackResume = false; token = null; user = null; expiresAt = 0; access=Access(); profile=ServerProfile(); prefs.edit().clear().apply() }

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getEntry(ALIAS, null) as? KeyStore.SecretKeyEntry)?.let { return it.secretKey }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
            init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
        }.generateKey()
    }

    private fun encrypt(plain: String): String {
        val c = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
        return Base64.encodeToString(c.iv, Base64.NO_WRAP) + ":" + Base64.encodeToString(c.doFinal(plain.toByteArray()), Base64.NO_WRAP)
    }

    private fun decrypt(stored: String): String {
        val (iv, data) = stored.split(":").map { Base64.decode(it, Base64.NO_WRAP) }
        val c = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, iv)) }
        return String(c.doFinal(data))
    }

    private companion object { const val ALIAS = "duomusic_core_session" }
}
