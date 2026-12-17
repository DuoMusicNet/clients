package net.duomusic.app.data

import kotlinx.serialization.Serializable
import org.json.JSONObject

/** Deliberately excludes local IDs, covers, media URLs and paths. */
@Serializable data class MusicReference(
    val title:String, val artist:String="", val album:String="", val duration:Double=0.0,
    val isrc:String?=null, val recordingId:String?=null, val releaseId:String?=null, val artistMbid:String?=null,
    val genre:String?=null, val year:Int?=null, val explicit:Boolean=false
)
fun Track.reference()=MusicReference(title,artist,album,duration,isrc,recordingId,releaseId,artistMbid,genre,year,explicit)
@Serializable data class ResolveBody(val tracks:List<MusicReference>,val modules:Boolean)
@Serializable data class ResolvedChoice(val track:Track, val score:Int)
@Serializable data class ResolvedRow(val index:Int, val state:String, val choices:List<ResolvedChoice>)
@Serializable data class ResolveResponse(val matches:List<ResolvedRow>){
    fun ordered(count:Int, access:Access):List<Track?> {
        require(matches.size==count && matches.map { it.index }.toSet()==(0 until count).toSet())
        return matches.sortedBy { it.index }.map { row ->
            val best=row.choices.firstOrNull() ?: return@map null
            val song=best.track
            val ambiguous=row.choices.drop(1).any { alternative ->
                alternative.score==best.score && (
                    (song.isrc!=null && alternative.track.isrc!=null && song.isrc!=alternative.track.isrc) ||
                    (song.recordingId!=null && alternative.track.recordingId!=null && song.recordingId!=alternative.track.recordingId))
            }
            song.takeIf {
                !ambiguous && row.state in listOf("exact","likely") && best.score>=90 &&
                it.id.matches(Regex("[a-z][a-z0-9-]{0,31}:[A-Za-z0-9_-]{1,120}")) &&
                access.sources?.contains(it.id.substringBefore(':'))!=false && (!access.cleanOnly || !it.explicit)
            }
        }
    }
}

enum class CommunityAction(val resource:String,val query:String="q") {
    Home("home"), People("people"), Artists("artists"), Lists("playlists"), Detail("playlists","id"),
    Profile("profile","id"), Relationship("relationship"), Notices("notices"), Feed("feed"), FeedPost("posts")
}
@Serializable data class SocialPerson(val id:String,val name:String,val username:String,val requests:Boolean=false,
    val visibility:String="private",val bio:String="")
@Serializable data class GlobalArtist(val id:String,val name:String,val verified:Boolean=false,val following:Boolean=false,
    val followers:Int=0,val genre:String?=null,val bio:String?=null,val alerts:Boolean=false)
@Serializable data class SharedSelection(val id:String,val title:String,val description:String="",val count:Int=0,
    val mine:Boolean=false,val saved:Boolean=false,val visibility:String="private",val author:SocialPerson,
    val tracks:List<MusicReference> = emptyList())
@Serializable data class SocialHome(val username:String,val profile:SocialPerson?=null,val unread:Int=0,
    val friends:List<SocialPerson> = emptyList(),val requests:List<SocialPerson> = emptyList(),
    val following:List<SocialPerson> = emptyList(),val outgoing:List<SocialPerson> = emptyList(),
    val artists:List<GlobalArtist> = emptyList(),val lists:List<SharedSelection> = emptyList())
@Serializable data class PeoplePage(val items:List<SocialPerson>)
@Serializable data class GlobalArtists(val items:List<GlobalArtist>)
@Serializable data class PublicLists(val items:List<SharedSelection>)
@Serializable data class PublicProfile(val profile:SocialPerson,val artists:List<GlobalArtist> = emptyList(),
    val lists:List<SharedSelection> = emptyList(),val visible:Boolean=false)
@Serializable data class SocialNotice(val id:Long,val kind:String,val person:SocialPerson,val seen:Boolean)
@Serializable data class SocialInbox(val items:List<SocialNotice>)
@Serializable data class SocialSong(val song:MusicReference?=null,val message:String?=null,val title:String?=null)
@Serializable data class SocialPost(val id:String,val person:SocialPerson,val body:SocialSong)
@Serializable data class SocialFeed(val items:List<SocialPost>)

internal suspend inline fun <reified T> Directory.communityRead(action:CommunityAction,param:String?=null):T =
    json.decodeFromString<T>(community(action,param))

suspend fun Directory.updateCommunity(resource:CommunityAction,action:String,id:String="",enabled:Boolean?=null){
    val body=JSONObject().put("action",action)
    if(id.isNotBlank())body.put(if(resource==CommunityAction.Relationship)"target" else "id",id)
    if(enabled!=null)body.put("enabled",enabled)
    community(resource,body=body)
}
