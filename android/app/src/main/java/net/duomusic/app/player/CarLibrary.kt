package net.duomusic.app.player

import android.os.Bundle
import android.os.Process
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.session.LibraryResult
import androidx.media3.session.MediaLibraryService.LibraryParams
import androidx.media3.session.MediaLibraryService.MediaLibrarySession
import androidx.media3.session.MediaSession
import androidx.media3.session.SessionError
import androidx.media3.session.SessionResult
import com.google.common.collect.ImmutableList
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.SettableFuture
import kotlinx.coroutines.*
import net.duomusic.app.DuoApp
import net.duomusic.app.data.CopyState
import net.duomusic.app.data.Track

/** Media3 browsable catalog for authorized controllers including Android Auto.
 * Only item IDs are accepted from the car. Audio credentials stay in the app. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal open class CarLibrary(private val scope:CoroutineScope):MediaLibrarySession.Callback {
    private val app get()=DuoApp.instance
    private val api get()=app.api
    private var generation=-1
    private val cache=linkedMapOf<String,MediaItem>()
    private var search:Pair<String,List<MediaItem>>?=null
    private fun valid() :Boolean {
        if(generation!=api.generation){
            generation=api.generation;cache.clear();search=null
        }
        return api.standalone && api.user!=null && api.session.token!=null
    }

    private fun folder(id:String,title:String):MediaItem=MediaItem.Builder().setMediaId(id)
        .setMediaMetadata(MediaMetadata.Builder().setIsBrowsable(true).setIsPlayable(false)
            .setMediaType(MediaMetadata.MEDIA_TYPE_FOLDER_PLAYLISTS).setTitle(title).build()).build()
    private fun song(t:Track):MediaItem {
        return MediaItem.Builder().setMediaId(t.id).setMediaMetadata(MediaMetadata.Builder()
            .setIsBrowsable(false).setIsPlayable(true).setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
            .setTitle(t.title).setArtist(t.artist).setAlbumTitle(t.album)
            .setExtras(Bundle().apply {
                putDouble("dur",t.duration);putString("artistId",t.artistId)
                putString("albumId",t.albumId);putBoolean("explicit",t.explicit)
            }).build()).build()
    }
    private fun remember(items:List<MediaItem>):List<MediaItem> {
        items.forEach{item->cache[item.mediaId]=item}
        while(cache.size>2400)cache.remove(cache.keys.first())
        return items
    }
    private fun <T:Any> query(work:suspend()->LibraryResult<T>):ListenableFuture<LibraryResult<T>> {
        val result=SettableFuture.create<LibraryResult<T>>()
        if(!valid()){
            result.set(LibraryResult.ofError(SessionError.ERROR_SESSION_AUTHENTICATION_EXPIRED));return result
        }
        val stamp=generation
        val job=scope.launch {
            try{
                val data=work()
                if(stamp==api.generation && valid())result.set(data)
                else {
                    cache.clear();search=null
                    result.set(LibraryResult.ofError(SessionError.ERROR_SESSION_AUTHENTICATION_EXPIRED))
                }
            }catch(_:CancellationException){result.cancel(false)}
            catch(_:Exception){result.set(LibraryResult.ofError(SessionError.ERROR_IO))}
        }
        job.invokeOnCompletion{if(!result.isDone)result.cancel(false)}
        return result
    }
    private fun page(items:List<MediaItem>,index:Int,size:Int):List<MediaItem> {
        if(index<0||size<=0)return emptyList()
        val from=(index.toLong()*size).coerceAtMost(items.size.toLong()).toInt()
        return items.subList(from,from+size.coerceAtMost(items.size-from))
    }
    override fun onGetLibraryRoot(session:MediaLibrarySession,browser:MediaSession.ControllerInfo,params:LibraryParams?) =
        Futures.immediateFuture(LibraryResult.ofItem(folder("duo.root","DuoMusic"),params))

    override fun onGetChildren(session:MediaLibrarySession,browser:MediaSession.ControllerInfo,
        parentId:String,page:Int,pageSize:Int,params:LibraryParams?):ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> =
        query {
            val items=when(parentId){
                "duo.root" -> buildList {
                    add(folder("duo.likes","Canciones que te gustan"))
                    add(folder("duo.lists","Mis playlists"))
                    if(app.downloads.allowed)add(folder("duo.saved","Descargas"))
                }
                "duo.likes" -> api.library(null)?.favorites.orEmpty().map{song(it.track)}
                "duo.lists" -> api.library(null)?.playlists.orEmpty().map{folder("duo.list."+it.id,it.name)}
                "duo.saved" -> if(app.downloads.allowed)app.downloads.entries.value.values
                    .filter{it.state==CopyState.Ready}.map{song(it.track)} else emptyList()
                else -> if(parentId.startsWith("duo.list.")&&cache.containsKey(parentId))
                    api.userPlaylist(parentId.removePrefix("duo.list.")).tracks.map {song(it.track)} else emptyList()
            }
            LibraryResult.ofItemList(remember(page(items,page,pageSize)),params)
        }
    override fun onGetItem(session:MediaLibrarySession,browser:MediaSession.ControllerInfo,mediaId:String) =
        query<MediaItem> {
            cache[mediaId]?.let{LibraryResult.ofItem(it,null)}?:LibraryResult.ofError(SessionError.ERROR_BAD_VALUE)
        }

    override fun onSearch(session:MediaLibrarySession,browser:MediaSession.ControllerInfo,query:String,params:LibraryParams?) =
        query<Void> {
            if(query.isBlank()||query.length>256)return@query LibraryResult.ofError(SessionError.ERROR_BAD_VALUE)
            val stamp=generation
            val result=api.search(query).tracks.take(150).map(::song)
            if(stamp==api.generation){
                search=query to remember(result)
                session.notifySearchResultChanged(browser,query,result.size,params)
            }
            LibraryResult.ofVoid()
        }
    override fun onGetSearchResult(session:MediaLibrarySession,browser:MediaSession.ControllerInfo,query:String,page:Int,
        pageSize:Int,params:LibraryParams?)=query<ImmutableList<MediaItem>> {
        val items=search?.takeIf{it.first==query}?.second.orEmpty()
        LibraryResult.ofItemList(page(items,page,pageSize),params)
    }
    override fun onAddMediaItems(session:MediaSession,controller:MediaSession.ControllerInfo,mediaItems:List<MediaItem>):
            ListenableFuture<List<MediaItem>> {
        if(controller.uid==Process.myUid() && mediaItems.all{it.localConfiguration!=null})
            return Futures.immediateFuture(mediaItems)
        if(!valid() || JamOutput.room!=null)return Futures.immediateFuture(emptyList())
        val voice=mediaItems.singleOrNull()?.requestMetadata?.searchQuery
        if(voice!=null){
            val term=spokenSearch(voice,null,null)?:return Futures.immediateFuture(emptyList())
            val future=SettableFuture.create<List<MediaItem>>()
            val stamp=api.generation
            val job=scope.launch {
                val songs=searchForCar(app,term)
                if(stamp==api.generation && valid() && JamOutput.room==null){
                    future.set(songs.map{song(it).buildUpon().setUri(Playback.mediaUri(it.id)).build()})
                }else future.set(emptyList())
            }
            job.invokeOnCompletion{if(!future.isDone)future.cancel(false)}
            return future
        }
        val safe=mediaItems.take(500).mapNotNull{input->
            cache[input.mediaId]?.takeIf{it.mediaMetadata.isPlayable==true}?.buildUpon()
                ?.setUri(Playback.mediaUri(input.mediaId))?.build()
        }
        return Futures.immediateFuture(safe)
    }

    @Suppress("DEPRECATION")
    override fun onPlayerCommandRequest(session:MediaSession,controller:MediaSession.ControllerInfo,playerCommand:Int):Int{
        val room=JamOutput.room?:return SessionResult.RESULT_SUCCESS
        val command=when(playerCommand){
            Player.COMMAND_PLAY_PAUSE->if(room.clock.playing)"pause" else "play"
            Player.COMMAND_SEEK_TO_NEXT,Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM->"next"
            Player.COMMAND_SEEK_TO_PREVIOUS,Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM->"previous"
            Player.COMMAND_CHANGE_MEDIA_ITEMS,Player.COMMAND_SET_MEDIA_ITEM,Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM,
            Player.COMMAND_SEEK_TO_MEDIA_ITEM,Player.COMMAND_SET_REPEAT_MODE,Player.COMMAND_SET_SHUFFLE_MODE->
                return SessionError.ERROR_NOT_SUPPORTED
            else->return SessionResult.RESULT_SUCCESS
        }
        if(room.controls)JamOutput.control(command)
        else if(command=="pause")JamOutput.control("leave")
        return SessionError.ERROR_NOT_SUPPORTED
    }
}
