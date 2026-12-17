package net.duomusic.app.player

import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.*
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.abs

internal data class Participant(val id: String, val name: String, val device: String)
internal data class JamRoom(
    val id: String, val me: String, val host: String, val speaker: String, val together: Boolean,
    val open: Boolean, val users: List<Participant>, val clock: JamClock, val items: List<MediaItem>,
    val index: Int, val epoch: Long, val revision: Long, val playlist: Long, val code: String, val offline: Boolean
) {
    val owner get() = host == me
    val audible get() = together || me == speaker
    val controls get() = owner || open
    val track get() = items.getOrNull(index)?.mediaMetadata
    val label get() = when {
        offline -> "Reconectando con el anfitrión…"
        together -> "Todos a la vez"
        audible -> "Suena aquí"
        else -> "Suena en " + (users.find { it.id == speaker }?.device ?: "otro equipo")
    }
}

/** Live state scoped to this media service and the authenticated socket. */
internal object JamOutput {
    var transport by mutableStateOf<JamTransport?>(null)
    var room by mutableStateOf<JamRoom?>(null)
    var visible by mutableStateOf(false)
    var message by mutableStateOf("")
    var pending by mutableStateOf(false)
    val available get() = transport != null && ConnectOutput.current == null
    fun select(items: List<MediaItem>, index: Int, shuffle: Boolean=false) {
        transport?.select(items,index,shuffle)
    }
    fun control(action:String, positionMs:Long?=null) {
        val extra = JSONObject()
        if (positionMs != null) extra.put("position",positionMs.coerceAtLeast(0)/1000.0)
        transport?.command(action,extra)
    }
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal class JamTransport(
    private val player: Player,
    private val send: (JSONObject)->Boolean,
    private val track: (MediaItem)->JSONObject,
    private val decode: (JSONObject)->MediaItem,
    private val queueState: ()->JSONObject?,
    private val change: ()->Unit
) {
    private val handler=Handler(Looper.getMainLooper())
    private val clock=JamNetworkClock()
    private val preferences=net.duomusic.app.DuoApp.instance.getSharedPreferences("jam.audio",0)
    var compensation by mutableIntStateOf(preferences.getInt("offset",0).coerceIn(-500,500));private set
    var roundTrip by mutableStateOf<Long?>(null);private set
    private val wall=System.currentTimeMillis()-android.os.SystemClock.elapsedRealtime()
    private fun localTime()=wall+android.os.SystemClock.elapsedRealtime()
    private fun adjustment()=jamAdjustment(compensation,room?.together==true)
    fun adjust(ms:Int){
        compensation=ms.coerceIn(-500,500)
        preferences.edit().putInt("offset",compensation).apply()
        val r=room?:return
        if(r.together && r.clock.playing && player.isPlaying) {
            player.setPlaybackSpeed(1f)
            player.seekTo(r.clock.target(now()))
        }
    }
    private var memberCode=""
    private var recovery:JSONObject?=null
    private var endedAt=-1L
    private var sent=0L
    private val active get()=JamOutput.transport===this
    private val room get()=if(active) JamOutput.room else null
    private fun now()=localTime()+clock.delta+adjustment()
    private val timeout=Runnable { if(active && JamOutput.pending) errorMessage("El servidor no ha respondido.") }

    fun attach(delta:Long) {
        clock.reset(delta+System.currentTimeMillis()-localTime())
        roundTrip=null
        sent=0L
        JamOutput.transport=this
        JamOutput.message=""
        recovery?.let{command("rejoin",it);return}
        if(memberCode.isNotEmpty()) join(memberCode)
    }
    fun detach(retry:Boolean) {
        if(!active) {
            if(!retry){memberCode="";recovery=null}
            return
        }
        finish(retry)
        JamOutput.transport=null
    }
    private fun finish(retry:Boolean=false) {
        handler.removeCallbacksAndMessages(null)
        if(room!=null){
            player.pause(); player.stop(); player.clearMediaItems(); player.setPlaybackSpeed(1f)
        }
        JamOutput.room=null
        JamOutput.visible=false
        JamOutput.pending=false
        JamOutput.message=""
        endedAt=-1L
        if(!retry){memberCode="";recovery=null}
    }
    private fun errorMessage(text:String) {
        JamOutput.pending=false
        JamOutput.message=text
        JamOutput.visible=true
    }
    fun join(code:String) {
        memberCode=roomCode(code) ?: return errorMessage("Revisa los 12 caracteres de la sala.")
        command("join", JSONObject().put("code",memberCode))
    }
    fun start(together:Boolean,empty:Boolean) {
        val initial=if(empty)null else queueState()
        val index=initial?.optInt("queueIndex") ?: 0
        val from=(index-80).coerceAtLeast(0)
        val items=initial?.optJSONArray("queue")
        val list=JSONArray()
        if(items!=null)for(i in from until minOf(from+500,items.length()))list.put(items.get(i))
        command("create",JSONObject().put("queue",list).put("index",index-from)
            .put("mode",if(together)"together" else "speaker").put("openControls",false)
            .put("position",if(items==null)0.0 else player.currentPosition.coerceAtLeast(0)/1000.0)
            .put("playing",items!=null && player.playWhenReady && player.playbackState!=Player.STATE_ENDED))
    }
    fun select(items:List<MediaItem>, index:Int, shuffle:Boolean) {
        if(index !in items.indices)return
        if(room?.controls!=true){add(items[index]);return}
        val from=(index-80).coerceAtLeast(0)
        val rest=items.drop(from).take(500)
        val selected=if(shuffle) listOf(items[index])+rest.filterIndexed{i,_->i!=index-from}.shuffled() else rest
        val list=JSONArray()
        selected.forEach{list.put(track(it))}
        command("replace",JSONObject().put("index",if(shuffle)0 else index-from).put("queue",list).put("shuffle",shuffle))
    }
    fun add(item:MediaItem,next:Boolean=false) {
        command(if(next && room?.controls==true)"nextUp" else "append",JSONObject().put("track",track(item)))
    }
    fun options(together:Boolean?=null,target:String?=null,open:Boolean?=null) {
        val r=room ?: return
        command("options",JSONObject().put("mode",if(together?:r.together)"together" else "speaker")
            .put("target",target?:r.speaker).put("openControls",open?:r.open))
    }
    fun command(action:String,fields:JSONObject=JSONObject()) {
        if(!active)return
        val r=room
        if(r!=null) {
            if(!r.controls && action !in listOf("clock","sync","leave","ended","append"))return
            fields.put("roomId",r.id).put("epoch",r.epoch).put("playlist",r.playlist)
        }
        if(!send(fields.put("type","jam").put("action",action)))return errorMessage("No se pudo contactar con el servidor.")
        if(action in listOf("create","join","rejoin")){
            JamOutput.message="";JamOutput.pending=true
            handler.removeCallbacks(timeout);handler.postDelayed(timeout,10000)
        }
    }
    fun receive(m:JSONObject) {
        if(!active)return
        when(m.optString("event")){
            "clock" -> {
                clock.observe(m.optLong("sent"),m.optLong("serverTime"),localTime())?.let{roundTrip=it}
                return
            }
            "error" -> {
                if(room==null){memberCode="";recovery=null}
                errorMessage(when(m.optString("error")){
                    "JAM_SOURCE"->"Todos necesitan acceso a las canciones de la cola."
                    "JAM_OTHER_OUTPUT"->"Pasa la música a este dispositivo antes de entrar."
                    "JAM_NOT_FOUND"->"El código no es válido o la sala ha terminado."
                    "JAM_ALREADY_JOINED"->"Tu cuenta ya participa en una Jam."
                    "JAM_NOT_ALLOWED"->"El anfitrión controla la música."
                    else ->"No se pudo completar esa acción en la Jam."
                })
                return
            }
            "left" -> {finish();change();return}
            "room" -> update(m)
        }
    }
    private fun update(m:JSONObject) {
        val previous=room
        if(previous!=null && (previous.id!=m.getString("roomId") || previous.revision>m.getLong("revision")))return
        val list=m.optJSONArray("queue")
        val items=if(list!=null) {
            check(list.length()<=500)
            List(list.length()){decode(list.getJSONObject(it))}
        } else previous?.items ?: return
        val i=m.getInt("index")
        check(items.isEmpty() || i in items.indices)
        val members=m.getJSONArray("members")
        val users=List(members.length()){
            val user=members.getJSONObject(it)
            Participant(user.getString("id"),user.getString("username"),user.getString("device"))
        }
        val duration=items.getOrNull(i)?.mediaMetadata?.extras?.getDouble("dur")?:0.0
        val clock=JamClock(m.getLong("startAt"),(m.getDouble("position")*1000).toLong(),
            (duration*1000).toLong(),m.getBoolean("playing"))
        val next=JamRoom(m.getString("roomId"),m.getString("self"),m.getString("host"),m.getString("speaker"),
            m.optString("mode")=="together",m.optBoolean("openControls"),users,clock,items,i,m.getLong("epoch"),
            m.getLong("revision"),m.getLong("playlist"),m.optString("code"),m.optBoolean("reconnecting"))
        JamOutput.room=next
        JamOutput.pending=false
        JamOutput.message=""
        if(next.owner)memberCode=""
        recovery=if(next.owner)JSONObject().put("roomId",next.id).put("reconnect",m.getString("reconnect")) else null
        if(previous==null) {
            JamOutput.visible=true
            RadioState.clear()
            handler.removeCallbacksAndMessages(null)
            handler.post(beat)
            for(wait in listOf(250L,800L))handler.postDelayed({
                if(room?.id==next.id)command("clock",JSONObject().put("sent",localTime()))
            },wait)
        }
        if(previous==null || next.epoch!=previous.epoch || next.audible!=previous.audible || next.index!=previous.index ||
            next.items.getOrNull(i)?.mediaId!=previous.items.getOrNull(previous.index)?.mediaId){
            apply(next)
        }
        change()
    }
    private fun apply(r:JamRoom){
        endedAt=-1L
        player.pause()
        player.setPlaybackSpeed(1f)
        player.repeatMode=Player.REPEAT_MODE_OFF;player.shuffleModeEnabled=false
        val current=r.items.getOrNull(r.index)
        if(!r.audible || current==null){
            player.stop();player.clearMediaItems()
            return
        }
        val position=r.clock.target(now())
        if(player.currentMediaItem?.mediaId==current.mediaId && player.mediaItemCount==1)player.seekTo(position)
        else player.setMediaItem(current,position)
        if(!r.clock.playing)return
        player.prepare()
        handler.postDelayed({
            if(room?.epoch==r.epoch && room?.audible==true && room?.clock?.playing==true)player.play()
        },(r.clock.start-now()).coerceIn(0,1600))
    }
    fun ended() {
        val r=room?:return
        if(r.speaker==r.me && r.clock.playing && r.epoch!=endedAt) {
            endedAt=r.epoch
            handler.postDelayed({
                if(room?.id==r.id && room?.epoch==r.epoch)command("ended")
            },adjustment().coerceAtLeast(0L))
        }
    }
    fun position()=room?.clock?.target(now())?:0
    fun resume() {room?.takeIf{it.audible && it.clock.playing}?.let(::apply)}
    private val beat=object:Runnable {
        override fun run() {
            val r=room?:return
            if(localTime()-sent>10000){
                sent=localTime();command("clock",JSONObject().put("sent",sent))
            }
            if(r.audible && r.clock.playing && player.isPlaying && player.playbackState==Player.STATE_READY) {
                val current=player.currentPosition
                val speed=r.clock.correction(now(),current)
                if(abs(speed-player.playbackParameters.speed)>.004)player.setPlaybackSpeed(speed)
                if(abs(r.clock.target(now())-current)>370)player.seekTo(r.clock.target(now()))
            }
            handler.postDelayed(this,450)
        }
    }
}
