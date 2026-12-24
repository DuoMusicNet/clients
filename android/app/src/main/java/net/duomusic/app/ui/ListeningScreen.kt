package net.duomusic.app.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import net.duomusic.app.data.AuthException
import net.duomusic.app.data.ListeningSummary

/** «12 h 05 min» a partir de milisegundos. */
private fun formatListeningTime(ms: Long): String {
    val min = (ms / 60000).toInt()
    return if (min >= 60) "${min / 60} h ${(min % 60).toString().padStart(2, '0')} min" else "$min min"
}

/**
 * Historial de escucha del servidor Rust (`/library/listening`): resumen por periodo y controles de privacidad.
 * El registro lo hace el propio nodo al reproducir; aquí solo se consulta, se comparte o se borra.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ListeningScreen(app: AppState, onAuth: () -> Unit) {
    val scope = rememberCoroutineScope()
    var period by remember { mutableStateOf("week") }
    var summary by remember { mutableStateOf<ListeningSummary?>(null) }
    var loading by remember { mutableStateOf(true) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var confirmDisable by remember { mutableStateOf(false) }
    var confirmClear by remember { mutableStateOf(false) }
    val periods = listOf("week" to "Semana", "month" to "Mes", "year" to "Año", "all" to "Todo")

    suspend fun load() {
        loading = true
        try { summary = app.api.listening(period); error = null }
        catch (e: AuthException) { onAuth() }
        catch (e: CancellationException) { throw e }
        catch (e: Exception) { error = e.message ?: "No se pudo cargar el historial" }
        loading = false
    }
    fun setEnabled(enabled: Boolean, share: Boolean) {
        if (busy) return
        busy = true; error = null
        scope.launch {
            try { app.api.setListening(enabled, share); load() }
            catch (e: AuthException) { onAuth() }
            catch (e: CancellationException) { throw e }
            catch (e: Exception) { error = e.message ?: "No se pudo cambiar la preferencia" }
            busy = false
        }
    }
    fun clear() {
        if (busy) return
        busy = true; error = null
        scope.launch {
            try { app.api.clearListening(); load() }
            catch (e: AuthException) { onAuth() }
            catch (e: CancellationException) { throw e }
            catch (e: Exception) { error = e.message ?: "No se pudo borrar el historial" }
            busy = false
        }
    }
    LaunchedEffect(period) { load() }

    Box(Modifier.fillMaxSize(), Alignment.TopCenter) {
        Column(Modifier.fillMaxHeight().widthIn(max = 640.dp).statusBarsPadding()) {
            Row(Modifier.fillMaxWidth().padding(4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(app::pop) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Atrás") }
                Text("Historial de escucha", style = MaterialTheme.typography.headlineMedium)
            }
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 8.dp)) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    periods.forEach { (id, label) ->
                        FilterChip(period == id, { period = id }, { Text(label) }, enabled = !busy, modifier = Modifier.weight(1f))
                    }
                }
                error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(top = 8.dp)) }
                val s = summary
                if (s == null) {
                    if (loading) Row(Modifier.padding(top = 24.dp), verticalAlignment = Alignment.CenterVertically) {
                        CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp); Spacer(Modifier.width(10.dp))
                        Text("Cargando historial…", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                } else {
                    SectionLabel("Privacidad")
                    Row(Modifier.fillMaxWidth().padding(top = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text("Guardar historial de escucha", Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
                        Switch(s.enabled, { v -> if (v) setEnabled(true, s.shareOwner) else confirmDisable = true }, enabled = !busy)
                    }
                    if (s.enabled) {
                        Row(Modifier.fillMaxWidth().padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text("Compartir resumen con el propietario", Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
                            Switch(s.shareOwner, { v -> setEnabled(true, v) }, enabled = !busy)
                        }
                        OutlinedButton({ confirmClear = true }, Modifier.fillMaxWidth().padding(top = 10.dp), enabled = !busy) {
                            Text("Borrar historial", color = MaterialTheme.colorScheme.error)
                        }
                    }
                    Text(
                        if (s.enabled) "El servidor registra tus escuchas en este nodo. Puedes desactivarlo o borrarlo cuando quieras."
                        else "El historial está desactivado; no se guardan nuevas escuchas.",
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 6.dp))
                    if (s.enabled) {
                        SectionLabel("Resumen")
                        Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            TotalCard("Escuchas", s.totals.plays.toString(), Modifier.weight(1f))
                            TotalCard("Canciones", s.totals.tracks.toString(), Modifier.weight(1f))
                        }
                        Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            TotalCard("Artistas", s.totals.artists.toString(), Modifier.weight(1f))
                            TotalCard("Tiempo", formatListeningTime(s.totals.playedMs), Modifier.weight(1f))
                        }
                        if (s.top.isNotEmpty()) {
                            SectionLabel("Lo más escuchado")
                            s.top.take(15).forEach { r -> RankRow(r.track?.title ?: r.id, r.track?.artist.orEmpty(), r.count.toString()) }
                        }
                        if (s.artists.isNotEmpty()) {
                            SectionLabel("Artistas")
                            s.artists.take(15).forEach { a -> RankRow(a.artist, "", a.plays.toString()) }
                        }
                        if (s.albums.isNotEmpty()) {
                            SectionLabel("Álbumes")
                            s.albums.take(15).forEach { a -> RankRow(a.album, a.artist, a.plays.toString()) }
                        }
                        if (s.recent.isNotEmpty()) {
                            SectionLabel("Escuchado recientemente")
                            s.recent.take(15).forEach { r -> RankRow(r.track?.title ?: r.id, r.track?.artist.orEmpty(), "") }
                        }
                        if (s.totals.plays == 0) Text("Todavía no hay escuchas registradas en este periodo.", style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 12.dp))
                    }
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
    if (confirmDisable) AlertDialog(onDismissRequest = { confirmDisable = false },
        title = { Text("¿Desactivar el historial?") },
        text = { Text("Se borrarán las escuchas guardadas y no se registrarán nuevas.") },
        confirmButton = { TextButton({ confirmDisable = false; setEnabled(false, false) }) { Text("Desactivar", color = MaterialTheme.colorScheme.error) } },
        dismissButton = { TextButton({ confirmDisable = false }) { Text("Cancelar") } })
    if (confirmClear) AlertDialog(onDismissRequest = { confirmClear = false },
        title = { Text("¿Borrar el historial?") },
        text = { Text("Se borran las escuchas guardadas. La preferencia no cambia.") },
        confirmButton = { TextButton({ confirmClear = false; clear() }) { Text("Borrar", color = MaterialTheme.colorScheme.error) } },
        dismissButton = { TextButton({ confirmClear = false }) { Text("Cancelar") } })
}

@Composable
private fun SectionLabel(t: String) = Text(t, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(top = 20.dp, bottom = 4.dp))

@Composable
private fun TotalCard(label: String, value: String, modifier: Modifier = Modifier) =
    Surface(shape = MaterialTheme.shapes.large, color = MaterialTheme.colorScheme.surfaceContainerLow, modifier = modifier) {
        Column(Modifier.padding(horizontal = 14.dp, vertical = 10.dp)) {
            Text(value, style = MaterialTheme.typography.titleLarge)
            Text(label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }

@Composable
private fun RankRow(title: String, artist: String, count: String) =
    Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (artist.isNotBlank()) Text(artist, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (count.isNotEmpty()) Text(count, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
