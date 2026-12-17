package net.duomusic.app.player

import kotlinx.coroutines.CancellationException
import net.duomusic.app.DuoApp
import net.duomusic.app.data.CopyState
import net.duomusic.app.data.Track

internal fun spokenSearch(query:String?,title:String?,artist:String?):String? {
    val term=query.orEmpty().trim().ifEmpty{listOfNotNull(title,artist).joinToString(" ").trim()}
    return term.takeIf { it.length<=200 && it.none(Char::isISOControl) && !it.contains("://") }
}

/** Resolve a voice request within one authenticated profile, never from a supplied URL. */
internal suspend fun searchForCar(app:DuoApp,term:String):List<Track>{
    val api=app.api
    if(!api.standalone || api.user==null || api.session.token==null)return emptyList()
    val stamp=api.generation
    val songs=try {
        if(term.isBlank())api.library(null)?.favorites.orEmpty().map{it.track}
        else api.search(term).tracks
    }catch(error:CancellationException){throw error}
    catch(_:Exception){
        if(!app.downloads.allowed)emptyList() else app.downloads.entries.value.values
            .filter{it.state==CopyState.Ready}.map{it.track}
            .filter{term.isBlank()||it.title.contains(term,true)||it.artist.contains(term,true)}
    }
    return if(stamp==api.generation && api.user!=null)songs.take(100) else emptyList()
}
