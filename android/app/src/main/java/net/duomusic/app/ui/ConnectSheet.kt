package net.duomusic.app.ui

import android.os.SystemClock
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import net.duomusic.app.player.ConnectOutput

@Composable
internal fun RemoteBar(now: ConnectOutput.Now, modifier: Modifier) {
    Box(modifier.fillMaxWidth(), Alignment.Center) {
        Surface(modifier = Modifier.widthIn(max = 720.dp).fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
            color = MaterialTheme.colorScheme.surfaceContainerHigh, shape = RoundedCornerShape(18.dp)) {
            Column(Modifier.clickable { ConnectOutput.visible = true }) {
                Row(Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { ConnectOutput.visible = true }) {
                        Icon(Icons.Default.Devices, "Dispositivos conectados", tint = MaterialTheme.colorScheme.primary)
                    }
                    Column(Modifier.weight(1f).padding(horizontal = 6.dp)) {
                        Text(now.title, maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.SemiBold)
                        Text(now.name, color = MaterialTheme.colorScheme.primary, maxLines = 1,
                            overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall)
                    }
                    RemoteToggle(now)
                    IconButton({ ConnectOutput.control("next") }, enabled = !ConnectOutput.busy && now.canNext) {
                        Icon(Icons.Default.SkipNext, "Siguiente")
                    }
                }
                RemotePosition(now, false)
            }
        }
    }
}

@Composable
private fun RemoteToggle(now: ConnectOutput.Now) {
    IconButton(onClick = { ConnectOutput.control(if (now.playing) "pause" else "play") }, enabled = !ConnectOutput.busy) {
        Icon(if (now.playing) Icons.Default.Pause else Icons.Default.PlayArrow,
            if (now.playing) "Pausar" else "Reproducir", Modifier.size(30.dp))
    }
}

@Composable
private fun RemotePosition(now: ConnectOutput.Now, editable: Boolean) {
    if (now.duration <= 0.0) return
    var value by remember(now) { mutableFloatStateOf(now.seconds(SystemClock.elapsedRealtime()).toFloat()) }
    LaunchedEffect(now) {
        while (now.playing && !now.buffering) {
            delay(300)
            value = now.seconds(SystemClock.elapsedRealtime()).toFloat()
        }
    }
    if (!editable) {
        LinearProgressIndicator(progress = { (value / now.duration.toFloat()).coerceIn(0f,1f) },
            modifier = Modifier.fillMaxWidth().height(3.dp))
        return
    }
    var draft by remember(now.id,now.track) { mutableStateOf<Float?>(null) }
    Slider(value = draft ?: value, onValueChange = { draft = it }, valueRange = 0f..now.duration.toFloat(),
        enabled = !ConnectOutput.busy, onValueChangeFinished = {
            draft?.let { ConnectOutput.control("seek",it.toDouble()); value = it }
            draft = null
        })
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ConnectSheet() {
    val now = ConnectOutput.current
    ModalBottomSheet(onDismissRequest = { ConnectOutput.visible = false }) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp)
            .navigationBarsPadding().padding(bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text("Dónde suena", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
            if (now != null) {
                Text(now.title, style = MaterialTheme.typography.titleLarge)
                Text(now.artist + " · " + now.name, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.primary)
                RemotePosition(now, true)
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                    IconButton({ ConnectOutput.control("previous") }, enabled = !ConnectOutput.busy) {
                        Icon(Icons.Default.SkipPrevious, "Anterior")
                    }
                    RemoteToggle(now)
                    IconButton({ ConnectOutput.control("next") }, enabled = !ConnectOutput.busy && now.canNext) {
                        Icon(Icons.Default.SkipNext, "Siguiente")
                    }
                }
                Button(onClick = { ConnectOutput.choose(null) }, enabled = !ConnectOutput.busy, modifier = Modifier.fillMaxWidth()) {
                    Text("Continuar aquí")
                }
            } else {
                Text("Reproduciendo en este dispositivo. Elige otro para pasarle la canción y la cola.")
            }
            ConnectOutput.targets.filter { it.id != now?.id }.forEach { target ->
                OutlinedButton(onClick = { ConnectOutput.choose(target.id) }, enabled = !ConnectOutput.busy, modifier = Modifier.fillMaxWidth()) {
                    Icon(Icons.Default.Devices,null)
                    Spacer(Modifier.width(10.dp))
                    Text(target.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}
