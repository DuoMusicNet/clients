package net.duomusic.app.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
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
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import net.duomusic.app.data.*

@Composable
fun LoginScreen(app: AppState, onLogged: () -> Unit) {
    val scope = rememberCoroutineScope()
    val api = app.api
    val directory = api.directory
    val browser = LocalUriHandler.current
    var signedIn by remember { mutableStateOf(api.session.accountOrigin.isNotEmpty()) }
    var online by remember { mutableStateOf(signedIn) }
    var origin by remember { mutableStateOf(api.session.lastServer) }
    var issuer by remember { mutableStateOf(api.session.accountOrigin.ifBlank { "https://api.duomusic.net" }) }
    var approval by remember { mutableStateOf<DeviceApproval?>(null) }
    var servers by remember { mutableStateOf<List<DirectoryServer>?>(null) }
    var user by remember { mutableStateOf("") }
    var pass by remember { mutableStateOf("") }
    var err by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    fun execute(block: suspend () -> Unit) {
        if (busy) return
        busy = true
        err = null
        scope.launch {
            try { block() }
            catch (e: CancellationException) { throw e }
            catch (_: java.io.IOException) { err = "No se pudo conectar. Comprueba la dirección y la red." }
            catch (e: Exception) { err = e.message ?: "No se pudo completar la conexión." }
            finally {
                signedIn = api.session.accountOrigin.isNotEmpty()
                busy = false
            }
        }
    }
    fun submit() {
        if (user.isBlank() || pass.isEmpty() || origin.isBlank()) return
        execute {
            err = api.login(user.trim(), pass, origin)
            if (err == null) onLogged()
        }
    }
    LaunchedEffect(online, signedIn) {
        if (online && signedIn && servers == null) execute { servers = directory.servers(issuer) }
    }
    LaunchedEffect(approval) {
        val code = approval ?: return@LaunchedEffect
        try {
            while (System.currentTimeMillis() < code.expiresAt) {
                delay(code.interval.coerceIn(2, 15) * 1000)
                if (directory.poll(issuer, code)) {
                    signedIn = true
                    break
                }
            }
            if (!signedIn) err = "El código ha caducado. Solicita otro."
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { err = "La autorización no se ha completado. Vuelve a intentarlo." }
        finally { if (approval == code) approval = null }
    }

    Box(Modifier.fillMaxSize().duoBackdrop().systemBarsPadding().imePadding()
        .verticalScroll(rememberScrollState()), Alignment.Center) {
        Column(Modifier.widthIn(max = 460.dp).padding(24.dp), Arrangement.spacedBy(12.dp)) {
            Text("DuoMusic", style = MaterialTheme.typography.displaySmall, color = MaterialTheme.colorScheme.primary)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(!online, { online = false; approval = null; err = null },
                    { Text("Servidor directo") }, enabled = !busy)
                FilterChip(online, { online = true; pass = ""; err = null },
                    { Text("Cuenta general") }, enabled = !busy)
            }
            if (!online) {
                Text("Accede a tu biblioteca con el usuario del servidor. Funciona en tu red local sin cuenta general.")
                OutlinedTextField(origin, { origin = it; pass = "" }, Modifier.fillMaxWidth(), enabled = !busy,
                    singleLine = true, label = { Text("Servidor HTTPS") },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Next))
                OutlinedTextField(user, { user = it }, Modifier.fillMaxWidth(), enabled = !busy,
                    singleLine = true, label = { Text("Usuario") }, keyboardOptions = KeyboardOptions(imeAction = ImeAction.Next))
                OutlinedTextField(pass, { pass = it }, Modifier.fillMaxWidth(), enabled = !busy, singleLine = true,
                    label = { Text("Contraseña") }, visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { submit() }))
                Button(::submit, Modifier.fillMaxWidth().height(52.dp),
                    enabled = !busy && origin.isNotBlank() && user.isNotBlank() && pass.isNotEmpty()) { Text("Entrar") }
            } else if (signedIn) {
                Text("Mis servidores", style = MaterialTheme.typography.headlineSmall)
                Text(issuer, color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (servers?.isEmpty() == true) Text("Aún no tienes servidores. Acepta una invitación en tu cuenta.")
                servers.orEmpty().forEach { server ->
                    OutlinedButton({
                        execute {
                            err = api.selectServer(server)
                            if (err == null) onLogged()
                        }
                    }, Modifier.fillMaxWidth(), enabled = !busy && !server.relayRequired) {
                        Column(Modifier.fillMaxWidth()) {
                            Text(server.name, style = MaterialTheme.typography.titleMedium)
                            Text(server.label, style = MaterialTheme.typography.bodySmall)
                        }
                    }
                }
                TextButton({ execute { servers = directory.servers(issuer) } }, enabled = !busy) { Text("Actualizar") }
                TextButton({ browser.openUri("$issuer/") }, enabled = !busy) { Text("Gestionar invitaciones") }
                TextButton({ execute { servers = null; directory.forget() } }, enabled = !busy) { Text("Cerrar cuenta general") }
            } else {
                val code = approval
                if (code == null) {
                    Text("Confirma el acceso en el navegador para ver todos tus servidores.")
                    OutlinedTextField(issuer, { issuer = it }, Modifier.fillMaxWidth(), enabled = !busy, singleLine = true,
                        label = { Text("Servicio de cuentas HTTPS") }, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri))
                    Button({ execute { issuer = musicOrigin(issuer); approval = directory.begin(issuer) } },
                        Modifier.fillMaxWidth(), enabled = !busy && issuer.isNotBlank()) { Text("Obtener código") }
                } else {
                    Text("Comprueba que coincide el código en $issuer")
                    SelectionContainer { Text(code.userCode, style = MaterialTheme.typography.headlineMedium) }
                    Button({ browser.openUri("$issuer/#device=${code.userCode}") }, Modifier.fillMaxWidth()) { Text("Autorizar en el navegador") }
                    TextButton({ approval = null }) { Text("Cancelar") }
                }
            }
            if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
            err?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        }
    }
}

@Composable
fun SourcePicker(app: AppState, showServer: Boolean = false) {
    if (!app.api.standalone) return
    var options by remember { mutableStateOf<Sources?>(null) }
    var expanded by remember { mutableStateOf(false) }
    var attempt by remember { mutableIntStateOf(0) }
    var failed by remember { mutableStateOf(false) }
    val update = app.changedSources
    LaunchedEffect(app.api.generation, attempt, update) {
        try {
            val result = if (update != null && attempt == 0) update else app.api.sources()
            app.applyDownloadSources(result)
            if (app.source !in result.items) app.selectSource("")
            options = result
            failed = false
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { failed = true }
    }
    if (failed) TextButton({ failed = false; attempt++ }) { Text("Reintentar carga de módulos") }
    val data = options ?: return
    val selected = data.items[app.source.ifEmpty { data.defaultSource.orEmpty() }]
    val prefix = if (showServer) app.api.session.profile.name + " · " else ""
    if (data.items.size <= 1) {
        Text(prefix + (selected?.name ?: "Sin bibliotecas"), modifier = Modifier.padding(top = 12.dp),
            style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
        return
    }
    Box {
        OutlinedButton({ expanded = true }) {
            Text(prefix + (selected?.name ?: "Elegir módulo"))
        }
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            if (app.source.isNotEmpty()) {
                DropdownMenuItem(text = { Text("Usar la predeterminada") },
                    onClick = { app.selectSource(""); expanded = false })
            }
            data.items.values.forEach { item ->
                DropdownMenuItem(text = { Text(item.name + if (item.available) "" else " · Sin conexión") },
                    onClick = { app.selectSource(item.id); expanded = false })
            }
        }
    }
}

@Composable
fun ServerSwitcher(app: AppState) {
    val profile = app.api.session.profile
    if (!profile.online || profile.issuer != app.api.session.accountOrigin) return
    var servers by remember { mutableStateOf<List<DirectoryServer>?>(null) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val browser = LocalUriHandler.current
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
    OutlinedButton({
        run { servers = app.api.directory.servers(profile.issuer).filter {
            it.serverId != profile.serverId || it.directOrigin != null || it.origin != profile.origin
        } }
    }, enabled = !busy) { Text("Cambiar de servidor") }
    TextButton({ browser.openUri(profile.issuer + "/") }) { Text("Gestionar invitaciones") }
    if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
    servers?.let { items ->
        if (items.isEmpty()) Text("Esta cuenta solo pertenece a este servidor.")
        items.forEach { server ->
            TextButton({
                run {
                    app.api.switchOnline(server) { app.endSession() }
                    app.startSession()
                }
            }, enabled = !busy && !server.relayRequired) {
                val prefix=if (server.serverId == profile.serverId) "Reconectar · " else ""
                Text("$prefix${server.name} · ${server.label}")
            }
        }
    }
    error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
}
