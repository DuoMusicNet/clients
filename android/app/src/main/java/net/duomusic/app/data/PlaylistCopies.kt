package net.duomusic.app.data

import android.content.Context
import androidx.compose.runtime.*
import kotlinx.coroutines.*
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer

@Serializable
internal data class OfflinePlaylist(val id:String,val title:String,val quality:String,val tracks:List<String>,val updated:Long,val cover:String?=null) {
    fun ready(items:Map<String,DownloadItem>):List<Track> = tracks.mapNotNull { id ->
        items[id]?.takeIf{it.state==CopyState.Ready}?.track
    }
}

/** Per-profile memberships for offline use. Files are shared between lists and
 * the user remains in control of removing individual copies. */
internal class PlaylistCopies(private val ctx:Context,private val api:Api,private val downloads:Downloads,private val scope:CoroutineScope) {
    private val cache=ctx.getSharedPreferences("playlist-copies-v1",Context.MODE_PRIVATE)
    private val format=ListSerializer(OfflinePlaylist.serializer())
    private var profile=""
    private var job:Job?=null
    var syncing by mutableStateOf(false); private set
    var lists by mutableStateOf(emptyList<OfflinePlaylist>());private set
    var status by mutableStateOf("");private set

    var background by mutableStateOf(false);private set
    private var running:Job?=null
    private val setting get() = "automatic-"+PlaylistSyncWorker.scopeKey(profile)
    fun allowBackground(enabled:Boolean){
        if(profile.isEmpty() || profile!=api.profileKey)return
        background=enabled && lists.isNotEmpty() && downloads.allowed
        cache.edit().putBoolean(setting,background).apply()
        if(background)PlaylistSyncWorker.schedule(ctx,profile)
        else {
            running?.cancel()
            downloads.interruptAutomatic()
            PlaylistSyncWorker.cancel(ctx)
        }
    }

    fun bind(fromWorker:Boolean=false){
        if(profile.isNotBlank() && profile==api.profileKey && downloads.allowed)return
        detach(cancelSchedule=!fromWorker)
        if(!downloads.allowed)return
        profile=api.profileKey
        lists=runCatching {json.decodeFromString(format,cache.getString(profile,null)?:"[]")}.getOrDefault(emptyList())
        background=lists.isNotEmpty() && cache.getBoolean(setting,false)
        if(background && !fromWorker)PlaylistSyncWorker.schedule(ctx,profile)
    }
    fun detach(cancelSchedule:Boolean=true){
        running?.cancel();running=null
        if(cancelSchedule && background)PlaylistSyncWorker.cancel(ctx)
        background=false
        job?.cancel();job=null
        syncing=false;profile="";lists=emptyList();status=""
    }
    private fun save(items:List<OfflinePlaylist>){
        if(profile.isEmpty() || profile!=api.profileKey)return
        lists=items
        cache.edit().putString(profile,json.encodeToString(format,items)).apply()
    }
    fun changeQuality(quality:String){
        if(profile.isEmpty() || profile!=api.profileKey)return
        val q=downloads.normalizedQuality(quality)
        if(lists.any{it.quality!=q})save(lists.map{it.copy(quality=q)})
        downloads.changeQuality(q)
    }
    fun stop(id:String?=null){
        job?.cancel();syncing=false
        running?.cancel()
        save(lists.filter{id!=null&&it.id!=id})
        if(lists.isEmpty())allowBackground(false)
        status="Sincronización desactivada. Las canciones guardadas se conservan."
    }
    fun pin(id:String,title:String,quality:String,tracks:List<Track>,cover:String?=null){
        if(!downloads.allowed || profile!=api.profileKey)return
        val list=OfflinePlaylist(id,title,downloads.normalizedQuality(quality),tracks.map{it.id},System.currentTimeMillis(),
            cover?.takeIf{it.isNotBlank()} ?: tracks.firstOrNull()?.coverUrl)
        save(lists.filterNot{it.id==id}+list)
        val count=downloads.enqueue(tracks,quality)
        status=when(count){0->"Sin descargas nuevas";1->"Una canción en cola";else->"$count canciones en cola"}
    }
    internal suspend fun detail(id:String,title:String,doc:LibraryDoc?=null):PlaylistResp = when {
        id=="liked" -> {
            val library=doc ?: api.library(null) ?: throw java.io.IOException()
            PlaylistResp(id,title,tracks=library.favorites.map{it.track})
        }
        ':' in id -> api.playlist(id,title)
        else -> {
            val pl=api.userPlaylist(id)
            PlaylistResp(id,pl.name,doc?.playlists?.find{it.id==id}?.coverUrl.orEmpty(),pl.tracks.map{it.track})
        }
    }
    private fun OfflinePlaylist.updated(result:PlaylistResp,tracks:List<Track>) =
        copy(title=result.title.ifBlank{title},tracks=tracks.map{it.id},updated=System.currentTimeMillis(),
            cover=result.coverUrl.takeIf{it.isNotBlank()} ?: cover ?: tracks.firstOrNull()?.coverUrl)

    // Work and UI share the queue and profile guard.
    // Wait for durable queue entries before checkpointing each list. A cancelled
    // batch will be reconsidered on the next unmetered run.
    suspend fun backgroundRefresh(generation:Int,expected:String):Boolean {
        val original=profile
        fun valid()=background && generation==api.generation && original==profile && profile==api.profileKey &&
            PlaylistSyncWorker.scopeKey(profile)==expected && downloads.allowed
        if(!valid() || lists.isEmpty())return true
        if(syncing || running!=null)return false
        val owner=currentCoroutineContext()[Job] ?: return false
        running=owner
        syncing=true
        var failed=0
        try{
            downloads.drain()
            if(!valid() || api.isMetered)return false
            val sources=api.sources().downloadable
            for(item in lists.toList()){
                currentCoroutineContext().ensureActive()
                if(!valid() || api.isMetered)return false
                val result=try {
                    detail(item.id,item.title)
                }catch(e:CancellationException){throw e}
                catch(_:Exception){failed++;continue}
                currentCoroutineContext().ensureActive()
                if(!valid() || api.isMetered)return false
                if(!lists.contains(item))continue
                val tracks=result.tracks.filter{it.id.substringBefore(':') in sources}
                val wanted=automaticTracks(item,tracks,downloads.entries.value)
                downloads.autoQueue(wanted,item.quality)
                downloads.drain()
                if(!valid() || api.isMetered)return false
                if(!lists.contains(item))continue
                val entries=downloads.entries.value
                if(wanted.any{entries[it.id]?.let{copy->copy.automatic && copy.state!=CopyState.Ready}==true})failed++
                val fresh=item.updated(result,tracks)
                save(lists.map{if(it.id==item.id)fresh else it})
            }
            status=if(failed>0)"Hay canciones pendientes. Se volverá a intentar." else "Playlists al día"
            return failed==0
        }finally{
            if(running===owner){
                if(!owner.isActive || api.isMetered || !valid())downloads.interruptAutomatic()
                running=null
                syncing=false
            }
        }
    }

    fun refresh(doc:LibraryDoc,manual:Boolean=false){
        if(running!=null)return
        if(lists.isEmpty() || !downloads.allowed || profile!=api.profileKey)return
        if(!manual && api.isMetered){status="Se actualizará en una red sin límite de datos.";return}
        val generation=api.generation
        val selection=lists
        job?.cancel()
        job=scope.launch {
            syncing=true
            try {
                downloads.awaitRestored()
                ensureActive()
                if(generation!=api.generation || profile!=api.profileKey)return@launch
                val sources=api.sources().downloadable
                var failed=0
                var added=0
                for(item in selection){
                    ensureActive()
                    if(generation!=api.generation || !downloads.allowed || profile!=api.profileKey)return@launch
                    val result=runCatching{
                        detail(item.id,item.title,doc)
                    }.getOrNull()
                    if(result==null){failed++;continue}
                    ensureActive()
                    if(generation!=api.generation || profile!=api.profileKey)return@launch
                    val tracks=result.tracks.filter{it.id.substringBefore(':') in sources}
                    val unchanged=lists.any{it==item}
                    if(!unchanged)continue
                    val fresh=item.updated(result,tracks)
                    save(lists.map{if(it.id==item.id)fresh else it})
                    // Paused downloads stay paused. A manual removal isn't undone by a routine refresh.
                    val before=item.tracks.toSet()
                    added+=if(background && !manual){
                        downloads.autoQueue(automaticTracks(item,tracks,downloads.entries.value),item.quality)
                    }else downloads.enqueue(tracks.filter{
                        (manual || it.id !in before) && downloads.entries.value[it.id]?.state!=CopyState.Paused
                    },item.quality)
                }
                status=when{
                    failed>0->"Hay listas que no se han podido actualizar. Se conserva la última copia."
                    added==1->"Una canción nueva en cola"
                    added>1->"$added canciones nuevas en cola"
                    else->"Playlists al día"
                }
            }catch(e:CancellationException){throw e}
            catch(_:Exception){status="Sin conexión. Se conserva la última copia."}
            finally{if(isActive)syncing=false}
        }
    }
}

/** A missing old ID may have been explicitly deleted. Only new IDs or
 * interrupted system transfers are candidates for an automatic run. */
internal fun automaticTracks(list:OfflinePlaylist,tracks:List<Track>,items:Map<String,DownloadItem>):List<Track>{
    val known=list.tracks.toSet()
    return tracks.distinctBy{it.id}.filter{track->
        val entry=items[track.id]
        if(entry==null)track.id !in known else entry.automatic && entry.state!=CopyState.Ready
    }
}
