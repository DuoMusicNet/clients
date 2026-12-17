package net.duomusic.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer
import org.json.JSONArray
import org.json.JSONObject
import net.duomusic.app.data.*

private enum class SocialPage(val label:String) {
    Lists("Playlists"), Artists("Artistas"), Friends("Amigos"), Feed("Muro"), Inbox("Avisos")
}

@Composable
private fun SocialBlock(title:String,subtitle:String="",open:(()->Unit)?=null,actions:@Composable ColumnScope.()->Unit={}){
    Surface(modifier=Modifier.fillMaxWidth(),color=MaterialTheme.colorScheme.surfaceContainerLow,shape=MaterialTheme.shapes.large){
        Column(Modifier.padding(16.dp),verticalArrangement=Arrangement.spacedBy(6.dp)){
            Column(if(open==null)Modifier else Modifier.fillMaxWidth().clickable(onClick=open).padding(vertical=4.dp)){
                Text(title,style=MaterialTheme.typography.titleMedium)
                if(subtitle.isNotBlank())Text(subtitle,style=MaterialTheme.typography.bodyMedium,color=MaterialTheme.colorScheme.onSurfaceVariant)
            }
            actions()
        }
    }
}

@Composable
fun CommunityScreen(app:AppState,artist:String=""){
    val directory=app.api.directory
    val owner=app.api.profileKey
    val generation=app.api.generation
    val scope=rememberCoroutineScope()
    val uri=LocalUriHandler.current
    var page by remember { mutableStateOf(if(artist.isNotEmpty())SocialPage.Artists else SocialPage.Lists) }
    var query by remember { mutableStateOf(artist.take(64)) }
    var term by remember { mutableStateOf(query) }
    var version by remember { mutableIntStateOf(0) }
    var home by remember { mutableStateOf<SocialHome?>(null) }
    var people by remember { mutableStateOf(listOf<SocialPerson>()) }
    var artists by remember { mutableStateOf(listOf<GlobalArtist>()) }
    var lists by remember { mutableStateOf(listOf<SharedSelection>()) }
    var inbox by remember { mutableStateOf(listOf<SocialNotice>()) }
    var feed by remember { mutableStateOf(listOf<SocialPost>()) }
    var profile by remember { mutableStateOf<PublicProfile?>(null) }
    var selection by remember { mutableStateOf<SharedSelection?>(null) }
    var matches by remember { mutableStateOf<List<Track?>?>(null) }
    var error by remember { mutableStateOf("") }
    var loading by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var creating by remember { mutableStateOf(false) }
    var sharing by remember { mutableStateOf(false) }
    var blocking by remember { mutableStateOf<SocialPerson?>(null) }
    val session=app.api.session
    fun current()=owner==app.api.profileKey && generation==app.api.generation &&
        session.profile.online && session.accountOrigin==session.profile.issuer
    fun runAction(block:suspend ()->Unit){
        if(!current()||busy)return
        busy=true
        error=""
        scope.launch{
            try{block()}catch(e:CancellationException){throw e}
            catch(_:Exception){error="No se pudo completar la operación. Revisa tu acceso y vuelve a intentarlo."}
            finally{busy=false}
        }
    }
    fun relation(p:SocialPerson,action:String)=runAction {
        directory.updateCommunity(CommunityAction.Relationship,action,p.id)
        if(action=="block")profile=null
        version++
    }
    fun detail(id:String)=runAction {
        val result=directory.communityRead<SharedSelection>(CommunityAction.Detail,id)
        if(current()){selection=result;matches=null}
    }
    fun artistFollow(person:GlobalArtist,alerts:Boolean=false)=runAction {
        if(alerts)directory.updateCommunity(CommunityAction.Artists,"alerts",person.id,!person.alerts)
        else directory.updateCommunity(CommunityAction.Artists,if(person.following)"unfollow" else "follow",person.id)
        version++
    }
    fun exit(){
        if(busy)return
        when{
            selection!=null->{selection=null;matches=null}
            profile!=null->profile=null
            else->app.pop()
        }
    }
    BackHandler(enabled=selection!=null||profile!=null){exit()}
    LaunchedEffect(owner,generation,version,page,term){
        if(!current())return@LaunchedEffect
        loading=true
        error=""
        people=emptyList();artists=emptyList();lists=emptyList();inbox=emptyList();feed=emptyList()
        try{
            val data=directory.communityRead<SocialHome>(CommunityAction.Home)
            if(!current())return@LaunchedEffect
            home=data
            when(page){
                SocialPage.Lists->lists=directory.communityRead<PublicLists>(CommunityAction.Lists,term).items
                SocialPage.Artists->artists=directory.communityRead<GlobalArtists>(CommunityAction.Artists,term).items
                SocialPage.Friends->people=directory.communityRead<PeoplePage>(CommunityAction.People,term).items
                SocialPage.Feed->if(data.profile!=null)feed=directory.communityRead<SocialFeed>(CommunityAction.Feed).items
                SocialPage.Inbox->if(data.profile!=null)inbox=directory.communityRead<SocialInbox>(CommunityAction.Notices).items
            }
        }catch(e:CancellationException){throw e}
        catch(_:Exception){error="No se pudo abrir la comunidad. Comprueba la conexión o vuelve a autorizar tu cuenta."}
        finally{loading=false}
    }
    val me=home
    val full=selection
    val viewing=profile
    Column(Modifier.fillMaxSize().duoBackdrop().statusBarsPadding()){
        Row(Modifier.fillMaxWidth().padding(8.dp),verticalAlignment=Alignment.CenterVertically){
            IconButton({exit()}){Icon(Icons.AutoMirrored.Filled.ArrowBack,"Atrás")}
            Text("Comunidad",style=MaterialTheme.typography.headlineSmall,modifier=Modifier.weight(1f))
            IconButton({if(full!=null)detail(full.id) else {profile=null;version++}},enabled=!busy&&!loading){
                Icon(Icons.Default.Refresh,"Actualizar")
            }
        }
        if(!current()){
            Text("Vuelve a entrar con tu cuenta general.",modifier=Modifier.padding(16.dp))
            return@Column
        }
        if(full==null&&viewing==null){
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal=14.dp),horizontalArrangement=Arrangement.spacedBy(8.dp)){
                SocialPage.entries.forEach { section ->
                    FilterChip(selected=page==section,onClick={page=section;query="";term=""},enabled=!busy,label={
                        Text(section.label+(if(section==SocialPage.Inbox && (me?.unread?:0)>0)" · ${me?.unread}" else ""))
                    })
                }
            }
        }
        if(busy||loading)LinearProgressIndicator(Modifier.fillMaxWidth())
        if(error.isNotBlank())Text(error,color=MaterialTheme.colorScheme.error,modifier=Modifier.padding(12.dp))
        if(me==null)return@Column
        LazyColumn(Modifier.fillMaxSize(),contentPadding=PaddingValues(16.dp),verticalArrangement=Arrangement.spacedBy(12.dp)){
            if(me.profile==null)item{
                SocialBlock("Tu perfil de comunidad","Crea un perfil privado para seguir y compartir. Las playlists públicas ya se pueden consultar."){
                    FilledTonalButton({creating=true},enabled=!busy){Text("Crear perfil privado")}
                }
            }
            if(full!=null){
                item{
                    SocialBlock(full.title,"@${full.author.username} · ${full.count} canciones"){
                        if(full.description.isNotBlank())Text(full.description)
                        if(!full.mine&&me.profile!=null)TextButton({
                            runAction{
                                directory.updateCommunity(CommunityAction.Lists,"save",full.id,!full.saved)
                                selection=full.copy(saved=!full.saved);version++
                            }
                        },enabled=!busy){Text(if(full.saved)"Quitar de guardadas" else "Guardar playlist")}
                        if(full.tracks.isNotEmpty()){
                            Text("Solo se reproducirán coincidencias seguras en ${session.profile.name}.")
                            Button({runAction{matches=app.api.matches(full.tracks,false)}},enabled=!busy){Text("Buscar en mis bibliotecas")}
                            OutlinedButton({runAction{matches=app.api.matches(full.tracks,true)}},enabled=!busy){Text("Buscar también en complementos")}
                        }
                    }
                }
                val ready=matches?.filterNotNull().orEmpty()
                if(ready.isNotEmpty())item{
                    Button({if(current())app.player.play(ready,0)},Modifier.fillMaxWidth()){Text("Reproducir ${ready.size} de ${full.count}")}
                    if(app.downloads.allowed&&ready.any(app::canDownload))TextButton({app.download(ready)}){Text("Descargar coincidencias permitidas")}
                }
                itemsIndexed(full.tracks){i,ref->
                    val found=matches?.getOrNull(i)
                    if(found!=null)TrackRow(found,i,app,{if(current())app.player.play(ready,matches.orEmpty().take(i).count{it!=null})})
                    else SocialBlock(ref.title,ref.artist+if(matches!=null)" · Sin coincidencia segura" else "")
                }
            }else if(viewing!=null){
                item{SocialBlock(viewing.profile.name,"@${viewing.profile.username}"){
                    Text(if(viewing.visible)viewing.profile.bio else "Perfil privado")
                    if(me.profile!=null)TextButton({blocking=viewing.profile}){Text("Bloquear perfil")}
                }}
                items(viewing.artists){a->SocialBlock(a.name,if(a.verified)"Artista verificado" else "Artista"){
                    if(me.profile!=null)TextButton({artistFollow(a)}){Text(if(a.following)"Dejar de seguir" else "Seguir")}
                }}
                items(viewing.lists){list->SocialBlock(list.title,"${list.count} canciones",{detail(list.id)})}
            }else{
                if(page in listOf(SocialPage.Lists,SocialPage.Artists,SocialPage.Friends))item{
                    Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.spacedBy(8.dp)){
                        OutlinedTextField(query,{query=it.take(64)},Modifier.weight(1f),label={Text("Buscar en comunidad")},singleLine=true)
                        FilledTonalButton({term=query.trim()},enabled=!busy){Text("Buscar")}
                    }
                }
                when(page){
                    SocialPage.Lists->{
                        if(me.profile!=null)item{FilledTonalButton({sharing=true},Modifier.fillMaxWidth(),enabled=!busy){
                            Text("Compartir una playlist personal")
                        }}
                        val shown=(if(term.isBlank())me.lists+lists else lists).distinctBy{it.id}
                        if(!loading&&shown.isEmpty())item{Text("Todavía no hay playlists que mostrar.")}
                        items(shown,key={it.id}){list->
                            SocialBlock(list.title,"@${list.author.username} · ${list.count} canciones",{detail(list.id)}){
                                TextButton({detail(list.id)},enabled=!busy){Text("Abrir playlist")}
                            }
                        }
                    }
                    SocialPage.Friends->{
                        if(term.isBlank())items(me.requests){person->
                            SocialBlock(person.name,"Solicitud de amistad"){
                                Row{
                                    TextButton({relation(person,"accept")}){Text("Aceptar")}
                                    TextButton({relation(person,"reject")}){Text("Rechazar")}
                                }
                            }
                        }
                        val shown=(if(term.isBlank())me.friends+me.following+people else people).distinctBy{it.id}
                        if(shown.isEmpty()&&!loading)item{Text("Busca a alguien por su @usuario.")}
                        items(shown,key={it.id}){person->
                            val followed=me.following.any{it.id==person.id}
                            val friend=me.friends.any{it.id==person.id}
                            val pending=me.outgoing.any{it.id==person.id}
                            SocialBlock(person.name,"@${person.username}"+if(friend)" · Amigos" else "",{
                                runAction{profile=directory.communityRead(CommunityAction.Profile,person.id)}
                            }){
                                if(me.profile!=null)Row(Modifier.horizontalScroll(rememberScrollState())){
                                    if(person.visibility!="private")TextButton({relation(person,if(followed)"unfollow" else "follow")}){Text(if(followed)"Dejar de seguir" else "Seguir")}
                                    if(!friend&&person.requests&&me.requests.none{it.id==person.id})TextButton({
                                        relation(person,if(pending)"cancel" else "request")
                                    }){Text(if(pending)"Cancelar solicitud" else "Añadir amigo")}
                                    if(friend&&app.player.current!=null)TextButton({
                                        val song=app.player.current?:return@TextButton
                                        runAction{
                                            val value=json.encodeToString(MusicReference.serializer(),song.reference())
                                            directory.community(CommunityAction.FeedPost,body=JSONObject().put("action","song").put("target",person.id).put("song",JSONObject(value)))
                                            app.message="Canción enviada a @${person.username}"
                                        }
                                    }){Text("Enviar canción actual")}
                                }
                            }
                        }
                    }
                    SocialPage.Artists->{
                        if(term.isNotBlank()&&me.profile!=null&&!loading&&artists.none{it.name.equals(term,true)})item{
                            OutlinedButton({runAction{
                                directory.community(CommunityAction.Artists,body=JSONObject().put("action","follow").put("name",term))
                                version++
                            }}){Text("Crear ficha pública y seguir a $term")}
                        }
                        val shown=(if(term.isBlank())me.artists+artists else artists).distinctBy{it.id}
                        items(shown,key={it.id}){a->
                            SocialBlock(a.name,(if(a.verified)"Artista verificado · " else "")+"${a.followers} seguidores"){
                                if(!a.bio.isNullOrEmpty())Text(a.bio)
                                if(me.profile!=null)Row(Modifier.horizontalScroll(rememberScrollState())){
                                    TextButton({artistFollow(a)}){Text(if(a.following)"Dejar de seguir" else "Seguir artista")}
                                    if(a.following)TextButton({artistFollow(a,true)}){Text(if(a.alerts)"Silenciar avisos" else "Recibir avisos")}
                                }
                                TextButton({app.openArtist("",a.name)}){Text("Buscar en este servidor")}
                            }
                        }
                    }
                    SocialPage.Feed->{
                        if(!loading&&feed.isEmpty())item{Text("Aún no tienes publicaciones en el muro.")}
                        items(feed,key={it.id}){entry->
                            val ref=entry.body.song
                            SocialBlock(entry.person.name,entry.body.message.orEmpty()){
                                Text(ref?.let{"${it.title} · ${it.artist}"}?:entry.body.title.orEmpty())
                                if(ref!=null)TextButton({runAction{
                                    val found=app.api.matches(listOf(ref),false).filterNotNull()
                                    if(found.isNotEmpty()&&current())app.player.play(found,0)
                                    else error="No se ha encontrado esa edición en tu biblioteca."
                                }}){Text("Escuchar en mi biblioteca")}
                            }
                        }
                    }
                    SocialPage.Inbox->{
                        if(!loading&&inbox.isEmpty())item{Text("Estás al día.")}
                        if(inbox.any{!it.seen})item{TextButton({runAction{
                            directory.community(CommunityAction.Notices,body=JSONObject().put("through",inbox.maxOf{it.id}))
                            version++
                        }}){Text("Marcar como leídos")}}
                        items(inbox,key={it.id}){n->SocialBlock(when(n.kind){
                            "release"->"Novedad de artista"
                            "review"->"Revisión de DuoMusic"
                            "request"->"Solicitud de amistad"
                            "playlist"->"Playlist actualizada"
                            "friend"->"Nueva amistad"
                            "song"->"Canción compartida"
                            "party"->"Escucha programada"
                            "jam"->"Invitación a una Jam"
                            "reaction"->"Nueva reacción"
                            else->"Novedad de la comunidad"
                        },(if(n.kind=="review")"DuoMusic" else n.person.name)+if(!n.seen)" · Nuevo" else "")}
                    }
                }
            }
            if(session.accountOrigin=="https://api.duomusic.net")item{
                TextButton({uri.openUri("https://web.duomusic.net/comunidad/perfil")}){Text("Editar perfil y privacidad en la web")}
            }
        }
    }
    if(creating)NameDialog("Nombre del perfil privado",{creating=false},meName(home)){name->
        creating=false
        runAction{
            directory.community(CommunityAction.Profile,body=JSONObject().put("name",name.take(54)).put("visibility","private").put("preferences",JSONObject()))
            version++
        }
    }
    if(sharing)ShareSelection(app,{sharing=false}){name,id,public->
        sharing=false
        runAction{
            val tracks=if(id=="liked")app.liked else app.api.userPlaylist(id).tracks.map{it.track}
            require(tracks.isNotEmpty()&&tracks.size<=1000)
            val snapshot=json.encodeToString(ListSerializer(MusicReference.serializer()),tracks.map{it.reference()})
            if(current()){
                directory.community(CommunityAction.Lists,body=JSONObject().put("action","create").put("title",name.take(85))
                    .put("visibility",if(public)"public" else "private").put("tracks",JSONArray(snapshot)))
                term="";query="";version++
                app.message="Playlist de comunidad creada"
            }
        }
    }
    blocking?.let{person->AlertDialog(onDismissRequest={blocking=null},title={Text("Bloquear a @${person.username}")},
        text={Text("Se retirarán la amistad y los permisos de colaboración.")},
        confirmButton={TextButton({blocking=null;relation(person,"block")}){Text("Bloquear")}},
        dismissButton={TextButton({blocking=null}){Text("Cancelar")}})}
}

private fun meName(home:SocialHome?)=home?.username.orEmpty().take(54)

@Composable
private fun ShareSelection(app:AppState,close:()->Unit,publish:(String,String,Boolean)->Unit){
    var id by remember { mutableStateOf("") }
    var name by remember { mutableStateOf("") }
    var visible by remember { mutableStateOf(false) }
    val choices=app.playlists.filter{it.trackCount in 1..1000}.map{it.id to it.name}+
        (if(app.liked.size in 1..1000)listOf("liked" to "Mis favoritas")else emptyList())
    AlertDialog(onDismissRequest=close,title={Text("Compartir una copia")},text={
        Column{
            Text("Elige hasta 1000 canciones. Cada oyente usa su propio servidor.")
            if(choices.isEmpty())Text("No hay listas compatibles en esta biblioteca.")
            LazyColumn(Modifier.heightIn(max=180.dp)){
                items(choices){entry->TextButton({id=entry.first;name=entry.second.take(85)}){Text(entry.second)}}
            }
            OutlinedTextField(name,{name=it.take(85)},label={Text("Título de la copia")},singleLine=true)
            Row(verticalAlignment=Alignment.CenterVertically){
                Checkbox(visible,{visible=it})
                Text("Visible para cualquier cuenta de DuoMusic")
            }
        }
    },confirmButton={TextButton({publish(name,id,visible)},enabled=id.isNotBlank()&&name.isNotBlank()){
        Text(if(visible)"Publicar" else "Crear copia privada")
    }},dismissButton={TextButton(close){Text("Cancelar")}})
}
