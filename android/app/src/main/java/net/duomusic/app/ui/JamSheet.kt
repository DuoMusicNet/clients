package net.duomusic.app.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.json.JSONObject
import net.duomusic.app.player.JamOutput
import net.duomusic.app.player.JamRoom
import net.duomusic.app.player.JamTransport
import net.duomusic.app.player.roomCode

@Composable
internal fun JamBar(room:JamRoom, modifier:Modifier) {
    Box(modifier.fillMaxWidth(),Alignment.Center) {
        Surface({JamOutput.visible=true},Modifier.widthIn(max=720.dp).fillMaxWidth().padding(10.dp),
            color=MaterialTheme.colorScheme.secondaryContainer,shape=MaterialTheme.shapes.large) {
            Row(Modifier.padding(12.dp),verticalAlignment=Alignment.CenterVertically) {
                Icon(Icons.Default.Headphones,"Jam",Modifier.padding(end=12.dp))
                Column(Modifier.weight(1f)) {
                    Text(room.track?.title?.toString()?:"Añade una canción",fontWeight=FontWeight.Bold,
                        maxLines=1,overflow=TextOverflow.Ellipsis)
                    Text(room.label+" · "+room.users.size,style=MaterialTheme.typography.bodySmall,maxLines=1)
                }
                if(room.controls)JamToggle(room)
            }
        }
    }
}

@Composable
private fun JamToggle(r:JamRoom) {
    IconButton({ JamOutput.control(if(r.clock.playing)"pause" else "play") },enabled=r.track!=null && !r.offline) {
        Icon(if(r.clock.playing)Icons.Default.Pause else Icons.Default.PlayArrow,
            if(r.clock.playing)"Pausar Jam" else "Reproducir Jam")
    }
}

@Composable
private fun JamWelcome(transport:JamTransport) {
    var code by remember{mutableStateOf("")}
    var both by remember{mutableStateOf(false)}
    var empty by remember{mutableStateOf(false)}
    Text("Escuchar con amigos",style=MaterialTheme.typography.headlineSmall,fontWeight=FontWeight.Bold)
    Text("Solo pueden entrar personas con permiso de Connect en este servidor.")
    OutlinedTextField(code,{code=it.take(16).uppercase()},Modifier.fillMaxWidth(),singleLine=true,
        label={Text("Código de la sala")},supportingText={Text("12 caracteres")})
    Button({transport.join(code)},Modifier.fillMaxWidth(),enabled=roomCode(code)!=null && !JamOutput.pending) {
        Text("Unirme a la Jam")
    }
    HorizontalDivider()
    Text("Nueva Jam",style=MaterialTheme.typography.titleLarge)
    Choice(both,{both=it})
    Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
        Text("Empezar con la cola vacía",Modifier.weight(1f))
        Switch(empty,{empty=it})
    }
    Text("Tus amigos podrán añadir canciones. Tú decides quién controla la música.",style=MaterialTheme.typography.bodyMedium)
    FilledTonalButton({transport.start(both,empty)},Modifier.fillMaxWidth(),enabled=!JamOutput.pending){Text("Crear Jam")}
}

@Composable
private fun Choice(both:Boolean,changed:(Boolean)->Unit) {
    Row(horizontalArrangement=Arrangement.spacedBy(8.dp)){
        FilterChip(!both,{changed(false)},label={Text("Solo un equipo")})
        FilterChip(both,{changed(true)},label={Text("Todos a la vez")})
    }
}

@Composable
private fun JamTimeline(room:JamRoom,transport:JamTransport) {
    val total=room.clock.duration
    if(total<=0)return
    var value by remember(room.epoch){mutableFloatStateOf(transport.position().toFloat())}
    var draft by remember(room.epoch){mutableStateOf<Float?>(null)}
    LaunchedEffect(room.epoch){
        while(true){value=transport.position().toFloat();delay(300)}
    }
    Slider(draft?:value,{draft=it},enabled=room.controls&&!room.offline,
        valueRange=0f..total.toFloat(),onValueChangeFinished={
            draft?.let{ JamOutput.control("seek",it.toLong());value=it };draft=null
        })
}

@Composable
private fun JamControls(r:JamRoom, transport:JamTransport) {
    val clipboard=LocalClipboardManager.current
    var ending by remember{mutableStateOf(false)}
    Text("Jam · "+r.label,style=MaterialTheme.typography.titleMedium,color=MaterialTheme.colorScheme.primary)
    Text(r.track?.title?.toString()?:"Añade la primera canción",style=MaterialTheme.typography.headlineSmall,fontWeight=FontWeight.Bold)
    r.track?.artist?.let{Text(it.toString(),style=MaterialTheme.typography.bodyMedium)}
    JamTimeline(r,transport)
    if(r.controls && r.track!=null) {
        Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceEvenly) {
            IconButton({ JamOutput.control("previous") },enabled=!r.offline){Icon(Icons.Default.SkipPrevious,"Anterior")}
            JamToggle(r)
            IconButton({ JamOutput.control("next") },enabled=!r.offline){Icon(Icons.Default.SkipNext,"Siguiente")}
        }
    } else if(!r.controls)Text("Elige canciones en la biblioteca para añadirlas a la cola. El anfitrión controla la reproducción.")
    if(r.audible && r.clock.playing)TextButton({transport.resume()}){Text("Retomar el sonido aquí")}
    if(r.owner) {
        Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
            Text(r.code.chunked(4).joinToString(" "),Modifier.weight(1f),fontWeight=FontWeight.Bold)
            IconButton({clipboard.setText(AnnotatedString(r.code))}){Icon(Icons.Default.ContentCopy,"Copiar código")}
            IconButton({JamOutput.control("rotate")}){Icon(Icons.Default.Refresh,"Cambiar código")}
        }
        Choice(r.together,{transport.options(together=it)})
        Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically) {
            Text("Todos controlan la reproducción",Modifier.weight(1f))
            Switch(r.open,{transport.options(open=it)})
        }
    }
    if(r.together){
        var open by remember{mutableStateOf(false)}
        TextButton({open=!open}){
            Text("Sincronizar este dispositivo · "+transport.compensation+" ms")
        }
        if(open){
            Text("Si el altavoz Bluetooth suena tarde, adelanta el audio con un valor positivo.",style=MaterialTheme.typography.bodySmall)
            var draft by remember(transport.compensation){mutableFloatStateOf(transport.compensation.toFloat())}
            Slider(draft,{draft=it},valueRange=-500f..500f,steps=99,onValueChangeFinished={transport.adjust(draft.toInt())})
            Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){
                TextButton({transport.adjust(transport.compensation-20)}){Text("−20 ms")}
                TextButton({transport.adjust(0)}){Text("Restablecer")}
                TextButton({transport.adjust(transport.compensation+20)}){Text("+20 ms")}
            }
            transport.roundTrip?.let{Text("Ida y vuelta al servidor · $it ms",style=MaterialTheme.typography.bodySmall)}
        }
    }
    HorizontalDivider()
    Text("Participantes · "+r.users.size,style=MaterialTheme.typography.titleMedium)
    r.users.forEach{u->
        Row(verticalAlignment=Alignment.CenterVertically) {
            Column(Modifier.weight(1f)){
                Text(u.name+if(u.id==r.me)" (tú)" else if(u.id==r.host)" · Anfitrión" else "",fontWeight=FontWeight.Bold)
                Text(u.device,style=MaterialTheme.typography.bodySmall)
            }
            if(r.together||r.speaker==u.id)Icon(Icons.Default.VolumeUp,"Con sonido")
            else if(r.owner) TextButton({transport.options(target=u.id)}){Text("Usar salida")}
            if(r.owner && u.id!=r.me)IconButton({transport.command("kick",JSONObject().put("target",u.id))}){Icon(Icons.Default.PersonRemove,"Retirar de la sala")}
        }
    }
    Button({JamOutput.visible=false},Modifier.fillMaxWidth()){Text("Elegir canciones")}
    if(r.items.size>r.index+1){
        Text("A continuación · "+(r.items.size-r.index-1),fontWeight=FontWeight.Bold)
        r.items.drop(r.index+1).take(30).forEachIndexed{i,t->
            Row(verticalAlignment=Alignment.CenterVertically){
                Text(t.mediaMetadata.title?.toString().orEmpty(),Modifier.weight(1f),maxLines=1,overflow=TextOverflow.Ellipsis)
                if(r.controls)IconButton({transport.command("jump",JSONObject().put("from",r.index+1+i))}){Icon(Icons.Default.PlayArrow,"Saltar a esta canción")}
                if(r.controls)IconButton({transport.command("remove",JSONObject().put("from",r.index+1+i))}){Icon(Icons.Default.Close,"Quitar de la cola")}
            }
        }
    }
    if(ending && r.owner) {
        Text("La música se detendrá para todos.")
        Button({JamOutput.control("end")},Modifier.fillMaxWidth()){Text("Terminar para todos")}
        TextButton({ending=false}){Text("Cancelar")}
    } else TextButton({if(r.owner)ending=true else JamOutput.control("leave")}){Text(if(r.owner)"Terminar Jam" else "Salir de la Jam")}
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun JamSheet() {
    val transport=JamOutput.transport?:return
    val r=JamOutput.room
    ModalBottomSheet(onDismissRequest={JamOutput.visible=false},sheetState=rememberModalBottomSheetState(skipPartiallyExpanded=true)) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal=20.dp).navigationBarsPadding()
            .imePadding().padding(bottom=20.dp),verticalArrangement=Arrangement.spacedBy(12.dp)) {
            if(JamOutput.message.isNotBlank())Text(JamOutput.message,color=MaterialTheme.colorScheme.error)
            if(r==null)JamWelcome(transport) else JamControls(r,transport)
        }
    }
}
