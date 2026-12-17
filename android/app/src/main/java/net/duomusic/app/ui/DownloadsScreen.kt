package net.duomusic.app.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import net.duomusic.app.data.CopyState
import java.util.Locale

private fun size(n: Long) = when {
    n >= 1024L * 1024 * 1024 -> String.format(Locale.getDefault(),"%.1f GiB",n / 1073741824.0)
    n >= 1024 * 1024 -> String.format(Locale.getDefault(),"%.1f MiB",n / 1048576.0)
    else -> "${n / 1024} KiB"
}

@Composable
fun DownloadsRow(app: AppState) {
    val items by app.downloads.entries.collectAsState()
    val count = items.values.count { it.state == CopyState.Ready }
    Surface(
        onClick = { app.push(Screen.Downloads) },
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 5.dp),
        shape = MaterialTheme.shapes.extraLarge,
        color = MaterialTheme.colorScheme.primaryContainer
    ) {
        Row(Modifier.padding(17.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Default.Download, null, Modifier.size(28.dp))
            Spacer(Modifier.width(16.dp))
            Column(Modifier.weight(1f)) {
                Text("Descargas", style = MaterialTheme.typography.titleMedium)
                Text(if (count == 0) "Música sin conexión" else if (count == 1) "1 canción guardada" else "$count canciones guardadas",
                    style = MaterialTheme.typography.bodyMedium)
            }
            if (items.values.any { it.state == CopyState.Running }) CircularProgressIndicator(Modifier.size(24.dp))
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun DownloadsScreen(app: AppState, retry: (() -> Unit)? = null) {
    val entries by app.downloads.entries.collectAsState()
    val space by app.downloads.availableSpace.collectAsState()
    val complete = entries.values.filter { it.state == CopyState.Ready }.map { it.track }
    var clear by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().duoBackdrop().statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(end=12.dp),verticalAlignment=Alignment.CenterVertically) {
            if (retry == null) IconButton({ app.pop() }) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Atrás") }
            else Spacer(Modifier.width(18.dp))
            Text("Descargas",style=MaterialTheme.typography.headlineMedium,modifier=Modifier.weight(1f))
            if (entries.isNotEmpty()) IconButton({clear=true}) { Icon(Icons.Default.DeleteOutline,"Quitar todas") }
        }
        LazyColumn(Modifier.fillMaxSize(),contentPadding=PaddingValues(bottom=32.dp)){
            item {
                Column(Modifier.padding(horizontal=18.dp,vertical=14.dp),verticalArrangement=Arrangement.spacedBy(9.dp)) {
                    if (retry != null) {
                        Text(if (complete.isEmpty()) "No se pudo abrir el servidor. Aún no hay canciones disponibles sin conexión en este perfil."
                            else "No se pudo abrir el servidor. Puedes escuchar las canciones guardadas en este dispositivo.")
                        OutlinedButton(onClick=retry) {
                            Icon(Icons.Default.Refresh,null)
                            Text("Volver a conectar")
                        }
                    }
                    Text(app.api.session.profile.name + " · " + size(entries.values.sumOf { it.bytes }) + " en este dispositivo",
                        style=MaterialTheme.typography.bodyMedium, color=MaterialTheme.colorScheme.onSurfaceVariant)
                    space?.let { Text(size(it)+" libres, aproximadamente", style=MaterialTheme.typography.bodySmall) }
                    if (retry == null && app.api.session.access.transcode) {
                        Text("Próximas descargas · Original o MP3 en kbps", style=MaterialTheme.typography.labelLarge)
                        FlowRow(horizontalArrangement=Arrangement.spacedBy(8.dp)){
                            for (q in listOf("original","320","192","128")) FilterChip(
                                selected=app.downloadQuality==q,
                                onClick={app.downloadQuality=q},
                                label={Text(if (q=="original") "Original" else q)}
                            )
                        }
                    }
                    FlowRow(horizontalArrangement=Arrangement.spacedBy(8.dp)) {
                        if (entries.values.any { it.state == CopyState.Queued || it.state == CopyState.Running }) {
                            OutlinedButton(onClick=app.downloads::pauseAll) { Text("Pausar cola") }
                        }
                        if (retry == null && entries.values.any { it.state == CopyState.Paused || it.state == CopyState.Error }) {
                            OutlinedButton(onClick={ app.downloads.retryPending() }) { Text("Reanudar pendientes") }
                        }
                    }
                    if (complete.isNotEmpty()) Button({app.player.play(complete,0)},Modifier.fillMaxWidth().heightIn(min=48.dp)) {
                        Icon(Icons.Default.PlayArrow,null)
                        Text("Reproducir sin conexión")
                    }
                    if(app.copies.lists.isNotEmpty()){
                        HorizontalDivider()
                        Text("Playlists sincronizadas",style=MaterialTheme.typography.titleMedium)
                        for(list in app.copies.lists){
                            val ready=list.ready(entries)
                            Row(verticalAlignment=Alignment.CenterVertically){
                                Column(Modifier.weight(1f)){
                                    Text(list.title, maxLines=1)
                                    Text("${ready.size} de ${list.tracks.size} disponibles",style=MaterialTheme.typography.bodySmall)
                                }
                                IconButton({app.player.play(ready,0)},enabled=ready.isNotEmpty()){Icon(Icons.Default.PlayArrow,"Reproducir ${list.title}")}
                                if(retry==null)TextButton({app.copies.stop(list.id)}){Text("Desvincular")}
                            }
                        }
                        if(retry==null) Row(verticalAlignment=Alignment.CenterVertically,modifier=Modifier.fillMaxWidth()) {
                            Column(Modifier.weight(1f).padding(end=12.dp)) {
                                Text("Sincronizar en segundo plano",style=MaterialTheme.typography.titleSmall)
                                Text("Solo en redes sin límite de datos, con batería y espacio suficientes.",
                                    style=MaterialTheme.typography.bodySmall)
                            }
                            Switch(checked=app.copies.background,onCheckedChange=app.copies::allowBackground)
                        }
                        if(retry==null)OutlinedButton({app.copies.refresh(app.library,true)},enabled=!app.copies.syncing){Text(if(app.copies.syncing)"Sincronizando…" else "Sincronizar ahora")}
                        if(app.copies.status.isNotEmpty())Text(app.copies.status,style=MaterialTheme.typography.bodySmall)
                    }
                    if (entries.isEmpty() && retry == null) Text("Elige Descargar en el menú de una canción o en un álbum o playlist. Se guardará en este perfil.")
                }
            }
            items(entries.values.toList(),key={it.track.id}) { item ->
                val t = item.track
                val isReady = item.state==CopyState.Ready
                val pick = { app.player.play(complete, complete.indexOfFirst { it.id==t.id }.coerceAtLeast(0)) }
                Row(Modifier.fillMaxWidth().clickable(enabled=isReady,onClick=pick).padding(start=16.dp,end=4.dp,top=10.dp,bottom=10.dp),
                    verticalAlignment=Alignment.CenterVertically) {
                    Column(Modifier.weight(1f),verticalArrangement=Arrangement.spacedBy(4.dp)) {
                        Text(t.title,maxLines=2,overflow=TextOverflow.Ellipsis,style=MaterialTheme.typography.titleMedium)
                        val state=when(item.state){
                            CopyState.Queued -> "En cola"
                            CopyState.Paused -> "En pausa"
                            CopyState.Running -> "Descargando"
                            CopyState.Ready -> if(item.quality=="original") "Original" else "MP3 · ${item.quality}"
                            CopyState.Error -> item.error
                        }
                        Text(listOf(t.artist,state,size(item.bytes)).filter(String::isNotEmpty).joinToString(" · "),
                            style=MaterialTheme.typography.bodySmall,color=MaterialTheme.colorScheme.onSurfaceVariant)
                        if(item.state==CopyState.Running){
                            if(item.expected>0) LinearProgressIndicator(progress={item.bytes.toFloat()/item.expected},modifier=Modifier.fillMaxWidth())
                            else LinearProgressIndicator(Modifier.fillMaxWidth())
                        }
                    }
                    when(item.state){
                        CopyState.Ready -> IconButton(pick){ Icon(Icons.Default.PlayArrow,"Reproducir ${t.title}") }
                        CopyState.Paused, CopyState.Error -> IconButton({ app.downloads.enqueue(listOf(t),item.quality) }){ Icon(Icons.Default.Refresh,"Reanudar ${t.title}") }
                        else -> IconButton({app.downloads.pause(t.id)}){ Icon(Icons.Default.Pause,"Pausar ${t.title}") }
                    }
                    IconButton({app.downloads.remove(t.id)}){ Icon(Icons.Default.Close,"Quitar ${t.title}") }
                }
            }
        }
    }
    if(clear)AlertDialog(onDismissRequest={clear=false},title={Text("¿Quitar todas las descargas?")},
        text={ Text("Solo se quitarán las copias guardadas en este perfil. Se conservarán los originales del servidor.") },
        confirmButton={ TextButton({clear=false; app.copies.stop(); app.downloads.removeAll()}) {Text("Quitar todas")} },
        dismissButton={TextButton({clear=false}){Text("Cancelar")}})
}

@Composable
internal fun KeepPlaylist(app:AppState,id:String,title:String,tracks:List<net.duomusic.app.data.Track>){
    if(!app.downloads.allowed)return
    val current=app.copies.lists.any{it.id==id}
    var confirm by remember(id){mutableStateOf(false)}
    Box(Modifier.fillMaxWidth().padding(8.dp),Alignment.Center){
        OutlinedButton({
            if(current){app.copies.stop(id);app.message=app.copies.status}
            else confirm=true
        }){Text(if(current)"Dejar de sincronizar" else "Mantener sin conexión")}
    }
    if(confirm)AlertDialog(onDismissRequest={confirm=false},title={Text("Mantener sin conexión")},
        text={Text("Se descargarán ahora las canciones permitidas de «$title». Las nuevas se guardarán al abrir la app con una red sin límite de datos. Se conservan las canciones que salgan de la lista.")},
        confirmButton={TextButton({
            confirm=false
            app.copies.pin(id,title,app.downloadQuality,tracks.filter(app::canDownload))
            app.message=app.copies.status
        }){Text("Guardar y sincronizar")}},
        dismissButton={TextButton({confirm=false}){Text("Cancelar")}})
}
