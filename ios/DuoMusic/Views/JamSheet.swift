import SwiftUI

struct JamAccessory:View {
    let room:JamRoom
    var body:some View {
        HStack(spacing:8) {
            Button { JamSession.shared.visible=true } label:{
                HStack {
                    Image(systemName:"person.2.fill").foregroundStyle(Color.accentColor)
                    VStack(alignment:.leading,spacing:1) {
                        Text(room.song?.title ?? "Elige una canción").font(.subheadline.bold()).lineLimit(1)
                        Text("Jam · "+room.label).font(.caption).lineLimit(1).foregroundStyle(.secondary)
                    }
                    Spacer(minLength:0)
                }.contentShape(Rectangle())
            }
            if room.controls && room.song != nil {
                Button {JamSession.shared.command(room.playing ? "pause":"play")} label:{
                    Image(systemName:room.playing ? "pause.fill":"play.fill").frame(width:44,height:44)
                }.accessibilityLabel(room.playing ? "Pausar Jam":"Reproducir Jam")
            }
        }.buttonStyle(.plain).padding(.horizontal,16)
    }
}

struct JamSheet:View {
    private let session=JamSession.shared
    @State private var key=""
    @State private var both=false
    @State private var empty=false
    @State private var end=false
    @State private var draft:Double?
    @Environment(\.dismiss) private var dismiss
    var body:some View{
        NavigationStack {
            List {
                if !session.error.isEmpty { Text(session.error).foregroundStyle(.red) }
                if let room=session.room { connected(room) }
                else {
                    Section {
                        TextField("Código de 12 caracteres",text:$key)
                            .textInputAutocapitalization(.characters).autocorrectionDisabled().font(.body.monospaced())
                        Button("Unirme a la Jam") {session.join(key)}
                            .disabled(key.isEmpty || session.pending || !session.online)
                    } header:{Text("Entrar en una sala")} footer:{
                        Text("Necesitas acceso a este servidor y permiso de Connect.")
                    }
                    Section {
                        modes($both)
                        Toggle("Empezar con la cola vacía",isOn:$empty)
                        Button("Crear Jam"){session.create(both:both,empty:empty)}
                            .disabled(session.pending || !session.online)
                    } header:{Text("Nueva Jam")} footer:{
                        Text("Tus amigos podrán añadir canciones. Tú decides quién controla la reproducción.")
                    }
                }
            }
            .navigationTitle("Jam")
            .toolbar {ToolbarItem(placement:.confirmationAction){Button("Listo"){dismiss()}}}
            .confirmationDialog("Se detendrá la música para todos",isPresented:$end,titleVisibility:.visible){
                Button("Terminar para todos",role:.destructive){session.command("end")}
                Button("Cancelar",role:.cancel){}
            }
        }
    }
    private func modes(_ binding:Binding<Bool>)->some View {
        Picker("Dónde suena",selection:binding){
            Text("Solo un equipo").tag(false)
            Text("Todos a la vez").tag(true)
        }.pickerStyle(.segmented)
    }
    @ViewBuilder private func connected(_ r:JamRoom)->some View{
        Section(r.label) {
            if let song=r.song {
                VStack(alignment:.leading) {
                    Text(song.title).font(.title3.bold())
                    Text(song.artist).foregroundStyle(.secondary)
                }
                if song.duration>0 {
                    TimelineView(.periodic(from:.now,by:0.5)){_ in
                        Slider(value:Binding(get:{min(song.duration,draft ?? session.position)},set:{draft=$0}),
                               in:0...song.duration,onEditingChanged:{editing in
                            if !editing, let value=draft{session.command("seek",["position":value]);draft=nil}
                        }).disabled(!r.controls || r.offline)
                    }
                }
                if r.controls {
                    HStack {
                        Spacer()
                        Button {session.command("previous")} label:{Image(systemName:"backward.fill").frame(width:44,height:44)}
                        Spacer()
                        Button {session.command(r.playing ? "pause":"play")} label:{
                            Image(systemName:r.playing ? "pause.circle.fill":"play.circle.fill").font(.largeTitle).frame(width:52,height:52)
                        }
                        Spacer()
                        Button {session.command("next")} label:{Image(systemName:"forward.fill").frame(width:44,height:44)}
                        Spacer()
                    }.buttonStyle(.borderless).disabled(r.offline)
                }
                if r.audible {
                    HStack {
                        Button("Retomar el sonido aquí"){session.resume()}.disabled(!r.playing)
                        Spacer()
                        RoutePicker().frame(width:44,height:44)
                    }
                }
            }else{Text("Elige la primera canción en la biblioteca.")}
            Button("Elegir canciones"){dismiss()}
        }
        if r.owner,let code=r.code{
            Section("Invitar"){
                HStack {
                    Text(code).font(.headline.monospaced()).textSelection(.enabled)
                    Spacer()
                    ShareLink(item:"Entra en mi Jam de DuoMusic con el código \(code).")
                }
                Button("Renovar código"){session.command("rotate")}
            }
            Section("Reproducción") {
                modes(Binding(get:{r.together},set:{session.options(both:$0)}))
                if !r.together {
                    Picker("Equipo",selection:Binding(get:{r.speaker},set:{session.options(speaker:$0)})){
                        ForEach(r.members){m in Text(m.username+" · "+m.device).tag(m.id)}
                    }
                }
                Toggle("Todos pueden controlar la música",isOn:Binding(get:{r.open},set:{session.options(controls:$0)}))
            }
        }
        if r.together {
            Section {
                DisclosureGroup("Sincronizar este dispositivo · \(session.adjustment) ms") {
                    Text("Si el altavoz Bluetooth suena tarde, usa un valor positivo. Solo afecta a este dispositivo.").font(.footnote)
                    Stepper("Compensación de audio",value:Binding(get:{session.adjustment},set:session.adjust),in:-500...500,step:10)
                    Button("Restablecer"){session.adjust(0)}.disabled(session.adjustment==0)
                    if let ping=session.ping {Text("Ida y vuelta al servidor · \(ping) ms").font(.caption).foregroundStyle(.secondary)}
                }
            }
        }
        Section("Participantes · \(r.members.count)") {
            ForEach(r.members){m in
                HStack {
                    VStack(alignment:.leading) {
                        Text(m.username+(m.id==r.me ? " (tú)" : ""))
                        Text(m.device+(m.id==r.host ? " · Anfitrión":"")).font(.caption).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if r.together || r.speaker==m.id {Image(systemName:"speaker.wave.2.fill").foregroundStyle(Color.accentColor)}
                }.swipeActions {
                    if r.owner && m.id != r.me {
                        Button("Retirar",role:.destructive){session.command("kick",["target":m.id])}
                        Button("Hacer anfitrión"){session.command("host",["target":m.id])}
                    }
                }
            }
        }
        if r.index+1<r.tracks.count {
            Section("A continuación") {
                ForEach(Array(r.tracks.indices.dropFirst(r.index+1)),id:\.self){i in
                    HStack{
                        Text(r.tracks[i].title)
                        Spacer()
                        if r.controls {
                            Button { session.command("jump",["from":i]) } label:{ Image(systemName:"play.fill") }
                                .accessibilityLabel("Saltar a esta canción")
                        }
                    }.swipeActions{
                        if r.controls { Button("Quitar",role:.destructive){session.command("remove",["from":i])} }
                    }
                }
            }
        }
        Button(r.owner ? "Terminar Jam":"Salir de la Jam",role:.destructive){
            if r.owner {end=true}else{session.command("leave")}
        }
    }
}
