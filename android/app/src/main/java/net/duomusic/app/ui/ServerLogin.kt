package net.duomusic.app.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import net.duomusic.app.data.*

/** Pantalla de acceso con dos pestañas: servidor propio por URL o cuenta de DuoMusic. */
@Composable
fun LoginScreen(app: AppState, onLogged: () -> Unit) {
    val scope = rememberCoroutineScope()
    val api = app.api
    val directory = api.directory
    val browser = LocalUriHandler.current
    var duomusic by remember { mutableStateOf(false) }
    var server by remember { mutableStateOf(api.session.lastServer.ifEmpty { HOSTED_SERVER }) }
    var user by remember { mutableStateOf("") }
    var pass by remember { mutableStateOf("") }
    var err by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var showServersLink by remember { mutableStateOf(false) }
    fun submit() {
        if (busy || user.isBlank() || pass.isEmpty() || (!duomusic && server.isBlank())) return
        busy = true; err = null; showServersLink = false
        scope.launch {
            try {
                if (duomusic) {
                    // Cuenta de DuoMusic: el servicio oficial de cuentas valida usuario y contraseña y abre uno de tus servidores.
                    directory.login(user.trim(), pass)
                    val list = try { directory.memberships() } catch (e: CancellationException) { throw e } catch (e: Exception) {
                        throw Exception("No se pudo consultar tus servidores. Inténtalo de nuevo.")
                    }
                    if (list.isEmpty()) { showServersLink = true; throw Exception("Tu cuenta todavía no tiene acceso a ningún servidor. Acepta una invitación en Mis servidores.") }
                    val target = directory.preferredServer(list) ?: throw Exception("Tus servidores no están accesibles ahora mismo. Inténtalo de nuevo más tarde.")
                    val e = api.selectServer(target)
                    if (e == null) onLogged() else err = e
                } else {
                    val origin = try { musicOrigin(server) } catch (_: Exception) { err = "Escribe la dirección HTTPS del servidor"; return@launch }
                    val e = api.login(user.trim(), pass, origin)
                    if (e == null) onLogged() else err = e
                }
            } catch (e: CancellationException) { throw e }
            catch (_: java.io.IOException) { err = if (duomusic) "No se pudo conectar con DuoMusic" else "No se pudo conectar con el servidor" }
            catch (e: Exception) { err = e.message ?: "No se pudo iniciar sesión" }
            finally { busy = false; pass = "" }
        }
    }

    Box(Modifier.fillMaxSize().duoBackdrop().systemBarsPadding().imePadding()
        .verticalScroll(rememberScrollState()), Alignment.Center) {
        Column(Modifier.widthIn(max = 460.dp).padding(24.dp), Arrangement.spacedBy(12.dp)) {
            Text("DuoMusic", style = MaterialTheme.typography.displaySmall, color = MaterialTheme.colorScheme.primary)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(!duomusic, { duomusic = false; pass = ""; err = null; showServersLink = false }, { Text("Servidor") }, enabled = !busy)
                FilterChip(duomusic, { duomusic = true; pass = ""; err = null; showServersLink = false }, { Text("DuoMusic") }, enabled = !busy)
            }
            if (!duomusic) {
                OutlinedTextField(server, { server = it; pass = "" }, Modifier.fillMaxWidth(), enabled = !busy,
                    singleLine = true, label = { Text("Servidor (https://…)") },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Next))
            }
            OutlinedTextField(user, { user = it }, Modifier.fillMaxWidth(), enabled = !busy,
                singleLine = true, label = { Text(if (duomusic) "Usuario de DuoMusic" else "Usuario") },
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Next))
            OutlinedTextField(pass, { pass = it }, Modifier.fillMaxWidth(), enabled = !busy, singleLine = true,
                label = { Text("Contraseña") }, visualTransformation = PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { submit() }))
            err?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            Button(::submit, Modifier.fillMaxWidth().height(52.dp),
                enabled = !busy && user.isNotBlank() && pass.isNotEmpty() && (duomusic || server.isNotBlank())) {
                if (busy) CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 2.dp) else Text("Iniciar sesión")
            }
            if (showServersLink) TextButton({ browser.openUri("$OFFICIAL_WEB/servers") }, enabled = !busy) { Text("Gestionar mis servidores") }
        }
    }
}

/** Servidores de la cuenta general: se elige aquí solo si hay más de uno; nunca se muestra la URL completa del servidor. */
@Composable
fun ServerSwitcher(app: AppState) {
    val profile = app.api.session.profile
    if (!profile.online || profile.issuer != app.api.session.accountOrigin) return
    var servers by remember(profile.serverId) { mutableStateOf<List<DirectoryServer>?>(null) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    val browser = LocalUriHandler.current
    LaunchedEffect(profile.serverId, attempt) {
        error = null
        try {
            servers = app.api.directory.memberships()
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { error = "No se pudieron cargar tus servidores." }
    }
    fun run(action: suspend () -> Unit) {
        if (busy) return
        busy = true
        error = null
        scope.launch {
            try { action() }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { error = "No se pudo abrir el destino. Sigues en ${profile.name}." }
            finally { busy = false }
        }
    }
    val list = servers
    if (list != null && list.size > 1) {
        Text("Servidores de tu cuenta", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 12.dp, bottom = 4.dp))
        val active = list.firstOrNull { profile.serverId.isNotBlank() && it.serverId == profile.serverId }
            ?: list.firstOrNull { (profile.serverId.isBlank() || it.serverId.isBlank()) && it.origin == profile.origin }
        list.forEach { server ->
            val current = server == active
            Row(Modifier.fillMaxWidth().padding(vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                TextButton({
                    run {
                        app.api.switchOnline(server) { app.endSession() }
                        app.startSession()
                    }
                }, enabled = !busy && !server.relayRequired && !current, contentPadding = PaddingValues(horizontal = 8.dp)) {
                    Text(server.name, color = if (current) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
                }
                if (server.relayRequired) { Text("No disponible", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant); return@Row }
                if (current) { Icon(Icons.Filled.Check, "Servidor actual", tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(16.dp)) }
            }
        }
    }
    if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
    error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
    if (error != null && servers == null) TextButton({ attempt++ }, enabled = !busy) { Text("Reintentar") }
    TextButton({ browser.openUri("$OFFICIAL_WEB/servers") }, enabled = !busy) { Text("Gestionar mis servidores") }
}
