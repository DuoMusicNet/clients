import SwiftUI

@MainActor
struct CommunityView: View {
    private enum Tab: String, CaseIterable {
        case lists="Playlists", artists="Artistas", friends="Amigos", wall="Muro", notices="Avisos"
    }
    private let issuer=API.shared.profile.issuer
    private let user=Settings.shared.userId
    @State private var tab:Tab
    @State private var term:String
    @State private var search:String
    @State private var home:CommunitySummary?
    @State private var lists=[CommunityList]()
    @State private var artists=[CommunityArtist]()
    @State private var friends=[CommunityPerson]()
    @State private var feed=[CommunityPost]()
    @State private var notices=[CommunityNotice]()
    @State private var problem:String?
    @State private var editing=false
    @State private var sharing=false
    @State private var name=""
    @State private var version=0
    @State private var busy=false

    init(artist:String="") {
        _tab=State(initialValue:artist.isEmpty ? .lists : .artists)
        _term=State(initialValue:artist)
        _search=State(initialValue:artist)
    }

    private var valid:Bool { issuer != nil && API.shared.profile.issuer == issuer && Settings.shared.userId == user }
    private func execute(_ operation:@escaping @MainActor () async throws -> Void){
        guard valid,!busy else{return}
        busy=true
        problem=nil
        Task { @MainActor in
            defer { busy=false }
            do {
                try await operation()
                if valid { version += 1 }
            } catch is CancellationError {} catch {
                problem="No se pudo completar la operación. Revisa tu acceso y vuelve a intentarlo."
            }
        }
    }
    private func write(_ key:CommunityResource,_ body:[String:Any]){
        execute { try await MusicDirectory.writeCommunity(key,issuer:issuer,body:body) }
    }
    private func load() async {
        guard valid else{return}
        let current=tab
        problem=nil
        lists=[];artists=[];friends=[];feed=[];notices=[]
        do {
            let summary:CommunitySummary=try await MusicDirectory.community(.home,issuer:issuer)
            guard !Task.isCancelled,valid else{return}
            home=summary
            switch current {
            case .lists:
                let page:CommunityPage<CommunityList>=try await MusicDirectory.community(.playlists,issuer:issuer,query:term)
                let mine=term.isEmpty ? summary.lists : []
                let ids=Set(mine.map(\.id))
                lists=mine+page.items.filter{!ids.contains($0.id)}
            case .artists:
                let page:CommunityPage<CommunityArtist>=try await MusicDirectory.community(.artists,issuer:issuer,query:term)
                let mine=term.isEmpty ? summary.artists : []
                let ids=Set(mine.map(\.id))
                artists=mine+page.items.filter{!ids.contains($0.id)}
            case .friends:
                let page:CommunityPage<CommunityPerson>=try await MusicDirectory.community(.people,issuer:issuer,query:term)
                var found=Set<String>()
                friends=((term.isEmpty ? summary.friends+summary.following : [])+page.items).filter{found.insert($0.id).inserted}
            case .wall:
                if summary.profile != nil {
                    let page:CommunityPage<CommunityPost>=try await MusicDirectory.community(.feed,issuer:issuer)
                    feed=page.items
                }
            case .notices:
                let page:CommunityPage<CommunityNotice>=try await MusicDirectory.community(.notices,issuer:issuer)
                notices=page.items
            }
        } catch is CancellationError {} catch {
            if !Task.isCancelled { problem="No se pudo abrir la comunidad. Revisa la conexión y tu cuenta general." }
        }
    }

    var body:some View {
        List {
            Section {
                ScrollView(.horizontal,showsIndicators:false){
                    HStack {
                        ForEach(Tab.allCases,id:\.self){section in
                            Button(section.rawValue) { tab=section;term="";search="" }
                                .buttonStyle(.bordered).tint(tab == section ? Color.accentColor : Color.secondary)
                        }
                    }
                }
                if tab == .lists || tab == .friends || tab == .artists {
                    HStack {
                        TextField("Buscar en comunidad",text:$search).submitLabel(.search)
                            .onSubmit { term=String(search.prefix(64)) }
                        Button("Buscar"){ term=String(search.prefix(64)) }.buttonStyle(.borderless)
                    }
                }
                if let problem { Text(problem).foregroundStyle(.red).font(.footnote) }
                if busy || (home==nil && problem==nil){ProgressView()}
                if let home,home.profile == nil {
                    Button("Crear perfil privado"){name=home.username;editing=true}
                }
            }
            if let home,valid {
                switch tab {
                case .lists:
                    if home.profile != nil {
                        Button { sharing=true } label: { Label("Compartir una copia",systemImage:"square.and.arrow.up") }
                    }
                    ForEach(lists){ item in
                        NavigationLink { CommunityPlaylistScreen(id:item.id,issuer:issuer,user:user) } label: {
                            VStack(alignment:.leading,spacing:4){
                                Text(item.title).font(.headline)
                                Text("@\(item.author.username) · \(item.count) canciones").font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                    if lists.isEmpty { Text("No hay playlists en esta selección.").foregroundStyle(.secondary) }
                case .artists: musicianRows(home)
                case .friends: peopleRows(home)
                case .wall: feedRows
                case .notices: inbox
                }
                if issuer == "https://api.duomusic.net", let url=URL(string:"https://web.duomusic.net/comunidad/perfil"){
                    Link("Editar perfil y privacidad en la web",destination:url)
                }
            }
        }
        .navigationTitle("Comunidad")
        .task(id:"\(tab.rawValue)|\(version)|\(term)"){await load()}
        .refreshable{await load()}
        .alert("Nombre visible",isPresented:$editing){
            TextField("Nombre",text:$name)
            Button("Crear perfil privado"){
                write(.profile,["name":String(name.prefix(54)),"visibility":"private","preferences":[String:Bool]()])
            }
            Button("Cancelar",role:.cancel){}
        } message:{Text("Tu perfil empezará privado. Elige qué compartir en Privacidad.")}
        .sheet(isPresented:$sharing){
            PublishCommunityPlaylist(issuer:issuer,user:user) {version+=1;sharing=false}
        }
    }
    @ViewBuilder private func musicianRows(_ home:CommunitySummary)->some View {
        if !term.isEmpty && home.profile != nil && !artists.contains(where:{$0.name.localizedCaseInsensitiveCompare(term) == .orderedSame}) {
            Button("Iniciar ficha pública y seguir a \(term)") { write(.artists,["action":"follow","name":term]) }
        }
        ForEach(artists){a in
            VStack(alignment:.leading,spacing:8) {
                HStack{Text(a.name).font(.headline);if a.verified {Image(systemName:"checkmark.seal.fill").foregroundStyle(Color.accentColor)}}
                Text("\(a.followers) seguidores").font(.caption).foregroundStyle(.secondary)
                if let bio=a.bio,!bio.isEmpty { Text(bio).font(.subheadline) }
                if home.profile != nil {
                    HStack{
                        Button(a.following ? "Dejar de seguir" : "Seguir") {
                            write(.artists,["action":a.following ? "unfollow" : "follow","id":a.id])
                        }
                        if a.following {Button(a.alerts ? "Silenciar" : "Activar avisos"){
                            write(.artists,["action":"alerts","enabled":!a.alerts,"id":a.id])
                        }}
                    }.buttonStyle(.bordered)
                }
            }
        }
    }
    @ViewBuilder private func peopleRows(_ home:CommunitySummary)->some View {
        if !home.requests.isEmpty {
            Section("Solicitudes"){
                ForEach(home.requests){p in
                    HStack {
                        Text("@\(p.username)")
                        Spacer()
                        Button("Aceptar"){write(.relationship,["action":"accept","target":p.id])}
                        Button("Rechazar"){write(.relationship,["action":"reject","target":p.id])}
                    }.buttonStyle(.borderless)
                }
            }
        }
        ForEach(friends){p in
            let following=home.following.contains{$0.id==p.id}
            let friend=home.friends.contains{$0.id==p.id}
            let requested=home.outgoing.contains{$0.id==p.id}
            VStack(alignment:.leading,spacing:9) {
                NavigationLink { CommunityProfileScreen(person:p,issuer:issuer,user:user) } label:{
                    VStack(alignment:.leading){
                        Text(p.name).font(.headline)
                        Text("@\(p.username)"+(friend ? " · Amigos" : "")).font(.subheadline).foregroundStyle(.secondary)
                    }
                }
                if home.profile != nil {
                    HStack {
                        if p.visibility != "private" {
                            Button(following ? "Dejar de seguir" : "Seguir"){write(.relationship,["action":following ? "unfollow" : "follow","target":p.id])}
                        }
                        if p.requests==true && !friend && !home.requests.contains(where:{$0.id==p.id}) {
                            Button(requested ? "Cancelar solicitud" : "Añadir amigo"){write(.relationship,["action":requested ? "cancel" : "request","target":p.id])}
                        }
                        if friend,let item=PlayerModel.shared.current {
                            Button("Enviar canción"){
                                execute{
                                    let meta=try JSONSerialization.jsonObject(with:JSONEncoder().encode(CommunitySong(track:item)))
                                    try await MusicDirectory.writeCommunity(.posts,issuer:issuer,body:["action":"song","song":meta,"target":p.id])
                                }
                            }
                        }
                    }.buttonStyle(.bordered)
                }
            }
        }
    }

    @ViewBuilder private var feedRows:some View {
        if feed.isEmpty { Text("Aún no hay publicaciones.").foregroundStyle(.secondary) }
        ForEach(feed){post in
            VStack(alignment:.leading,spacing:9){
                Text(post.person.name).font(.headline)
                if let title=post.body.title { Text(title).bold() }
                if let message=post.body.message,!message.isEmpty { Text(message) }
                if let song=post.body.song {
                    Button("\(song.title) · \(song.artist)") {
                        execute {
                            let resolved=try await API.shared.resolveMusic([song],modules:false)
                            if let track=resolved.compactMap({$0}).first,valid {
                                PlayerModel.shared.play([track],at:0,from:"Comunidad")
                            } else {problem="No se ha encontrado esa edición en tu biblioteca."}
                        }
                    }.buttonStyle(.bordered)
                }
            }
        }
    }
    @ViewBuilder private var inbox:some View {
        if notices.isEmpty {Text("Estás al día.").foregroundStyle(.secondary)}
        if notices.contains(where:{!$0.seen}),let through=notices.first?.id {
            Button("Marcar como leídos"){write(.notices,["through":through])}
        }
        ForEach(notices){n in
            let labels=["request":"Solicitud de amistad","friend":"Nueva amistad","review":"Revisión de DuoMusic",
                        "song":"Canción compartida","jam":"Invitación a Jam","party":"Escucha programada","follow":"Nuevo seguidor",
                        "release":"Novedad de artista","playlist":"Playlist actualizada","reaction":"Nueva reacción","group":"Invitación de grupo"]
            VStack(alignment:.leading){
                Text(labels[n.kind] ?? "Aviso de comunidad").font(.headline)
                Text((n.kind=="review" ? "DuoMusic" : n.person.name)+(n.seen ? "" : " · Sin leer")).foregroundStyle(.secondary)
            }
        }
    }
}

private struct CommunityProfileScreen: View {
    let person:CommunityPerson
    let issuer:String?
    let user:String
    @State private var detail:CommunityProfile?
    @State private var failed=false
    var body:some View {
        List {
            if let detail {
                Section("@\(detail.profile.username)"){
                    if detail.visible {
                        Text(detail.profile.bio ?? "")
                    } else { Label("Perfil privado",systemImage:"lock") }
                }
                if let lists=detail.lists,!lists.isEmpty {
                    Section("Playlists"){
                        ForEach(lists){item in
                            NavigationLink(item.title) { CommunityPlaylistScreen(id:item.id,issuer:issuer,user:user) }
                        }
                    }
                }
                if let artists=detail.artists,!artists.isEmpty {
                    Section("Artistas"){
                        ForEach(artists){a in NavigationLink(a.name){CommunityView(artist:a.name)}}
                    }
                }
            } else if failed { Text("No puedes ver este perfil.") }
            else { ProgressView() }
        }
        .navigationTitle(person.name)
        .task {
            do {
                guard API.shared.profile.issuer==issuer,Settings.shared.userId==user else{throw DirectoryError.identity}
                detail=try await MusicDirectory.community(.profile,issuer:issuer,id:person.id)
            }catch{failed=true}
        }
    }
}

@MainActor
private struct CommunityPlaylistScreen: View {
    let id:String
    let issuer:String?
    let user:String
    @State private var list:CommunityList?
    @State private var songs:[Track?]?
    @State private var busy=false
    @State private var errorText:String?
    private var valid:Bool {API.shared.profile.issuer==issuer && Settings.shared.userId==user}
    private var ready:[Track]{songs?.compactMap{$0} ?? []}
    private func refresh() async {
        guard valid else{return}
        do{
            let value:CommunityList=try await MusicDirectory.community(.playlists,issuer:issuer,id:id)
            if value.tracks != list?.tracks {songs=nil}
            list=value;errorText=nil
        }catch{errorText="Esta playlist ya no está disponible.";list=nil;songs=nil}
    }
    private func resolve(_ modules:Bool){
        guard !busy,let refs=list?.tracks,valid else{return}
        busy=true
        Task { @MainActor in
            defer{busy=false}
            do{
                let result=try await API.shared.resolveMusic(refs,modules:modules)
                guard valid && refs==list?.tracks else{return}
                songs=result;errorText=nil
            }catch{errorText="No se pudo consultar esta biblioteca. Comprueba el acceso y la versión del servidor."}
        }
    }
    var body:some View {
        List {
            if let errorText{Text(errorText).foregroundStyle(.red)}
            if let list,valid {
                Section {
                    Text("@\(list.author.username) · \(list.count) canciones")
                    if !list.description.isEmpty{Text(list.description)}
                    if !list.mine && list.visibility != "link" {
                        Button(list.saved ? "Quitar de guardadas" : "Guardar playlist"){
                            Task { @MainActor in
                                do{
                                    try await MusicDirectory.writeCommunity(.playlists,issuer:issuer,body:["action":"save","id":id,"enabled":!list.saved])
                                    await refresh()
                                }catch{errorText="Para guardar una playlist necesitas un perfil de comunidad."}
                            }
                        }
                    }
                    if issuer=="https://api.duomusic.net",list.visibility=="public",UUID(uuidString:id) != nil,
                       let url=URL(string:"https://duomusic.net/playlist/"+id){ShareLink(item:url)}
                    Button("Buscar en mis bibliotecas"){resolve(false)}.disabled(busy)
                    Button("Buscar también en complementos"){resolve(true)}.disabled(busy)
                    if busy {ProgressView()}
                    if !ready.isEmpty {
                        Button("Reproducir \(ready.count) de \(list.count)"){
                            if valid {PlayerModel.shared.play(ready,at:0,from:list.title)}
                        }.buttonStyle(.borderedProminent)
                    }
                } footer:{Text("Solo se reproducen coincidencias seguras del servidor elegido.")}
                let refs=list.tracks ?? []
                ForEach(refs.indices,id:\.self){i in
                    let ref=refs[i]
                    if let songs,songs.indices.contains(i),songs[i] != nil {
                        Button {
                            let index=songs.prefix(i).compactMap{$0}.count
                            if valid {PlayerModel.shared.play(ready,at:index,from:list.title)}
                        } label:{
                            Label(ref.title+" · "+ref.artist,systemImage:"play.circle.fill")
                        }
                    }else{
                        VStack(alignment:.leading){
                            Text(ref.title)
                            Text(ref.artist+(songs==nil ? "" : " · Sin coincidencia segura")).foregroundStyle(.secondary).font(.caption)
                        }
                    }
                }
            } else if errorText==nil {ProgressView()}
        }
        .navigationTitle(list?.title ?? "Playlist")
        .task {await refresh()}
        .refreshable {await refresh()}
    }
}
@MainActor
private struct PublishCommunityPlaylist:View {
    let issuer:String?
    let user:String
    let done:()->Void
    @State private var selection=""
    @State private var title=""
    @State private var visible=false
    @State private var busy=false
    @State private var problem:String?
    @Environment(\.dismiss) private var dismiss
    var body:some View {
        NavigationStack {
            Form {
                Picker("Playlist",selection:$selection){
                    Text("Selecciona una playlist").tag("")
                    if (1...1000).contains(LibraryStore.shared.liked.count){Text("Favoritos").tag("liked")}
                    ForEach(LibraryStore.shared.playlists.filter{(1...1000).contains($0.trackCount)}){p in
                        Text(p.name).tag(p.id)
                    }
                }
                TextField("Título de la copia",text:$title)
                Toggle("Visible para cualquier cuenta de DuoMusic",isOn:$visible)
                Text("Hasta 1000 canciones. Cada oyente utiliza sus propias bibliotecas. El archivo de audio se queda en el servidor.").font(.footnote)
                if let problem {Text(problem).foregroundStyle(.red)}
                Button(visible ? "Publicar playlist" : "Crear copia privada"){
                    busy=true
                    Task { @MainActor in
                        defer{busy=false}
                        do {
                            let tracks:[Track]
                            if selection=="liked"{tracks=LibraryStore.shared.liked}
                            else {tracks=try await API.shared.libraryPlaylist(selection).playlist.tracks.map(\.track)}
                            guard (1...1000).contains(tracks.count),Settings.shared.userId==user,API.shared.profile.issuer==issuer else{throw DirectoryError.identity}
                            let refs=try JSONSerialization.jsonObject(with:JSONEncoder().encode(tracks.map{CommunitySong(track:$0)}))
                            try await MusicDirectory.writeCommunity(.playlists,issuer:issuer,body:[
                                "action":"create","title":String(title.prefix(85)),"visibility":visible ? "public":"private","tracks":refs])
                            done()
                        }catch{problem="No se pudo guardar la copia."}
                    }
                }.disabled(selection.isEmpty||title.trimmingCharacters(in:.whitespacesAndNewlines).isEmpty||busy)
            }
            .disabled(busy)
            .navigationTitle("Compartir playlist")
            .toolbar{Button("Cancelar"){dismiss()}.disabled(busy)}
        }
    }
}
