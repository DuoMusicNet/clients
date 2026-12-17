import SwiftUI

/// Carátula de una playlist local: collage 2×2 con cuatro portadas distintas, o la primera; degradado si está vacía.
struct PlaylistArt: View {
    let tracks: [Track]
    let seed: String
    var radius: CGFloat = 8
    var px: Int = 300
    /// Portada del índice del servidor, mientras no se han cargado las pistas.
    var cover: String? = nil

    var body: some View {

        let _ = BodyCount.hit("PlaylistArt")
        let covers = Self.firstCovers(tracks).nonEmpty ?? [cover].compactMap { $0 }.filter { !$0.isEmpty }
        Group {
            if covers.count >= 4 {
                Grid(horizontalSpacing: 0, verticalSpacing: 0) {
                    GridRow { cell(covers[0]); cell(covers[1]) }
                    GridRow { cell(covers[2]); cell(covers[3]) }
                }
                .aspectRatio(1, contentMode: .fit)
                .clipShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
                .overlay { RoundedRectangle(cornerRadius: radius, style: .continuous).strokeBorder(Color.primary.opacity(0.08), lineWidth: 0.5) }
            } else if let c = covers.first {
                ArtworkView(url: c, seed: seed, px: px, radius: radius)
            } else {
                seedGradient(seed).aspectRatio(1, contentMode: .fit)
                    .overlay { Image(systemName: "music.note.list").font(.title).foregroundStyle(.white.opacity(0.85)) }
                    .clipShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
            }
        }
    }
    /// Hasta cuatro portadas distintas, sin recorrer toda la playlist (pueden ser miles de canciones).
    private static func firstCovers(_ tracks: [Track]) -> [String] {
        var out: [String] = []
        for t in tracks where !t.coverUrl.isEmpty && !out.contains(t.coverUrl) {
            out.append(t.coverUrl)
            if out.count == 4 { break }
        }
        return out
    }
    private func cell(_ url: String) -> some View {
        Color.clear.aspectRatio(1, contentMode: .fit).overlay { RemoteImage(url: url, px: px / 2) }.clipped()
    }
}

struct LibraryRow: View {
    let title: String
    let subtitle: String
    let art: AnyView
    var body: some View {
        let _ = BodyCount.hit("LibraryRow")
        HStack(spacing: 14) {
            art
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(.body).lineLimit(1).foregroundStyle(.primary)
                Text(subtitle).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 0)
            Image(systemName: "chevron.right").font(.footnote.weight(.bold)).foregroundStyle(.tertiary)
        }
        .padding(.horizontal, 20).padding(.vertical, 7).contentShape(Rectangle())
    }
}

struct LibraryView: View {
    private let lib = LibraryStore.shared
    @State private var width: CGFloat = 390

    var body: some View {

        let _ = BodyCount.hit("LibraryView")
        let col = max((width - 40 - 14) / 2, 120)
        // Lo último que se añadió: álbumes guardados y playlists propias
        let recents: [ShelfItem] = lib.albums.prefix(8).map { .album($0) }
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                VStack(spacing: 0) {
                    if API.shared.profile.issuer != nil {
                        NavigationLink { CommunityView() } label: {
                            HStack {
                                Label("Comunidad", systemImage:"person.2").font(.title3)
                                Spacer()
                                Image(systemName:"chevron.right").foregroundStyle(.secondary)
                            }.padding(.horizontal,20).padding(.vertical,12).contentShape(Rectangle())
                        }.buttonStyle(RowPress())
                        Divider().padding(.leading,64)
                    }
                    row("Listas de reproducción", "music.note.list", .libraryPlaylists)
                    row("Artistas", "music.mic", .libraryArtists)
                    row("Álbumes", "square.stack", .libraryAlbums)
                    if OfflineCopies.shared.enabled {
                        NavigationLink { DownloadsView() } label: {
                            HStack {
                                Label("Descargas", systemImage: "arrow.down.circle").font(.title3)
                                Spacer()
                                Text(String(OfflineCopies.shared.rows.filter { $0.phase == .ready }.count)).foregroundStyle(.secondary)
                                Image(systemName: "chevron.right").foregroundStyle(.secondary)
                            }.padding(.horizontal, 20).padding(.vertical, 12).contentShape(Rectangle())
                        }.buttonStyle(RowPress())
                        Divider().padding(.leading, 64)
                    }
                    row("Favoritos", "star", .librarySongs, last: true)
                }
                VStack(alignment: .leading, spacing: 12) {
                    SectionHeader(title: "Añadido recientemente")
                    if recents.isEmpty && lib.playlists.isEmpty && lib.savedPlaylists.isEmpty {
                        VStack(spacing: 6) {
                            Image(systemName: "music.note.square.stack").font(.system(size: 40)).foregroundStyle(.secondary)
                            Text("Tu biblioteca está vacía").font(.headline)
                            Text("Añade álbumes con «+», crea playlists y marca canciones con ★ para verlas aquí.")
                                .font(.subheadline).foregroundStyle(.secondary).multilineTextAlignment(.center)
                        }.frame(maxWidth: .infinity).padding(.horizontal, 36).padding(.top, 30)
                    } else {
                        LazyVGrid(columns: [GridItem(.fixed(col), spacing: 14, alignment: .top), GridItem(.fixed(col), spacing: 14, alignment: .top)], spacing: 18) {
                            ForEach(lib.playlists.reversed().prefix(4)) { p in
                                NavigationLink(value: Route.local(p.id)) {
                                    VStack(alignment: .leading, spacing: 3) {
                                        PlaylistArt(tracks: p.tracks, seed: p.id, radius: 10, px: Int(col * 3), cover: p.cover).frame(width: col, height: col)
                                            .shadow(color: .black.opacity(0.10), radius: 5, y: 2).padding(.bottom, 5)
                                        Text(p.name).font(.subheadline).lineLimit(1)
                                        Text("Playlist").font(.subheadline).foregroundStyle(.secondary)
                                    }.frame(width: col, alignment: .leading)
                                }.buttonStyle(PressScale())
                            }
                            ForEach(lib.savedPlaylists.filter(\.available).prefix(4)) { PlaylistCard(playlist: $0, size: col) }
                            ForEach(lib.albums.prefix(8)) { AlbumCard(album: $0, size: col) }
                        }.padding(.horizontal, 20)
                    }
                }
            }
            .padding(.vertical, 8).padding(.bottom, 24)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { w in
            if abs(w - width) > 0.5 { width = w }      // sin umbral, cualquier fracción de punto re-layoutea la página
        }
        .refreshable { await lib.sync() }
        .task { await lib.sync() }
        .safeAreaInset(edge: .top, spacing: 0) {
            if lib.unsynced {
                Label("Sin sincronizar · se muestra lo último guardado en el iPhone", systemImage: "icloud.slash")
                    .font(.footnote).foregroundStyle(.secondary).frame(maxWidth: .infinity).padding(.vertical, 6).background(.bar)
            }
        }
        .navigationTitle("Biblioteca")
        .tabsHeader()
    }

    private func row(_ title: String, _ symbol: String, _ route: Route, last: Bool = false) -> some View {
        VStack(spacing: 0) {
            NavigationLink(value: route) {
                HStack(spacing: 14) {
                    Image(systemName: symbol).font(.title3).foregroundStyle(Color.accentColor).frame(width: 30)
                    Text(title).font(.title3).foregroundStyle(.primary)
                    Spacer()
                    Image(systemName: "chevron.right").font(.footnote.weight(.bold)).foregroundStyle(.tertiary)
                }
                .padding(.horizontal, 20).padding(.vertical, 12).contentShape(Rectangle())
            }.buttonStyle(RowPress())
            if !last { Divider().padding(.leading, 64) }
        }
    }
}

struct LibraryPlaylistsView: View {
    private let lib = LibraryStore.shared
    @State private var askNew = false
    @State private var newName = ""

    var body: some View {
        List {
            Button { askNew = true } label: {
                HStack(spacing: 14) {
                    RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Color.fill1).frame(width: 52, height: 52)
                        .overlay { Image(systemName: "plus").font(.title2.weight(.semibold)).foregroundStyle(Color.accentColor) }
                    Text("Nueva playlist…").font(.body).foregroundStyle(Color.accentColor)
                }
            }
            .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 4, trailing: 20))
            ForEach(lib.playlists) { p in
                NavigationLink(value: Route.local(p.id)) {
                    HStack(spacing: 14) {
                        PlaylistArt(tracks: p.tracks, seed: p.id, px: 160, cover: p.cover).frame(width: 52, height: 52)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(p.name).font(.body).lineLimit(1)
                            Text("\(p.trackCount) canciones").font(.subheadline).foregroundStyle(.secondary)
                        }
                    }
                }
                .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 4, trailing: 20))
                .swipeActions { Button("Eliminar", systemImage: "trash", role: .destructive) { lib.deletePlaylist(p.id) } }
            }
            if lib.savedPlaylists.contains(where: \.available) {
                // Del catálogo, guardadas con «+» en su página: se abren con su contenido actual y no se editan.
                // Las que el servidor marca como no disponibles (referencias antiguas) se omiten.
                Section {
                    ForEach(lib.savedPlaylists.filter(\.available)) { p in
                        NavigationLink(value: Route.playlist(p.id)) {
                            HStack(spacing: 14) {
                                ArtworkView(url: p.coverUrl, seed: p.id, px: 160).frame(width: 52, height: 52)
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(p.title).font(.body).lineLimit(1)
                                    Text("\(p.trackCount) canciones").font(.subheadline).foregroundStyle(.secondary)
                                }
                            }
                        }
                        .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 4, trailing: 20))
                        .swipeActions { Button("Quitar", systemImage: "minus.circle", role: .destructive) { lib.toggleSaved(p) } }
                    }
                } header: { Text("Guardadas").font(.title3.bold()).foregroundStyle(.primary).textCase(nil) }
            }
        }
        .listStyle(.plain)
        .refreshable { await lib.sync() }
        .task { await lib.sync() }
        .navigationTitle("Listas de reproducción").navigationBarTitleDisplayMode(.inline)
        .alert("Nueva playlist", isPresented: $askNew) {
            TextField("Nombre", text: $newName)
            Button("Crear") { let n = newName.trimmingCharacters(in: .whitespaces); if !n.isEmpty { lib.createPlaylist(n) }; newName = "" }
            Button("Cancelar", role: .cancel) { newName = "" }
        }
    }
}

struct LibraryArtistsView: View {
    private let lib = LibraryStore.shared

    var body: some View {
        Group {
            if lib.following.isEmpty {
                EmptyState(symbol: "music.mic", title: "Sin artistas", message: "Sigue a un artista desde su página y aparecerá aquí, con sus novedades en Inicio.")
            } else {
                List {
                    ForEach(lib.following) { e in
                        NavigationLink(value: Route.artist(e.id)) {
                            HStack(spacing: 14) {
                                ArtworkView(url: e.imageUrl, seed: e.id, px: 160, circle: true).frame(width: 56, height: 56)
                                Text(e.name).font(.body).lineLimit(1)
                            }
                        }
                        .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 4, trailing: 20))
                        .swipeActions { Button("Dejar de seguir", role: .destructive) {
                            lib.toggleFollow(ArtistInfo(id: e.id, name: e.name, imageUrl: e.imageUrl))
                        } }
                    }
                }.listStyle(.plain)
            }
        }
        .navigationTitle("Artistas").navigationBarTitleDisplayMode(.inline)
        .task { await lib.sync() }
        .refreshable { await lib.sync() }
    }
}

struct LibraryAlbumsView: View {
    private let lib = LibraryStore.shared
    @State private var width: CGFloat = 390
    var body: some View {
        let col = max((width - 40 - 14) / 2, 120)
        Group {
            if lib.albums.isEmpty {
                EmptyState(symbol: "square.stack", title: "Sin álbumes", message: "Toca «+» en la página de un álbum para añadirlo a tu biblioteca.")
            } else {
                ScrollView {
                    LazyVGrid(columns: [GridItem(.fixed(col), spacing: 14, alignment: .top), GridItem(.fixed(col), spacing: 14, alignment: .top)], spacing: 18) {
                        ForEach(lib.albums) { AlbumCard(album: $0, size: col) }
                    }.padding(.horizontal, 20).padding(.vertical, 12)
                }
            }
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { w in
            if abs(w - width) > 0.5 { width = w }      // sin umbral, cualquier fracción de punto re-layoutea la página
        }
        .task { await lib.sync() }
        .refreshable { await lib.sync() }
        .navigationTitle("Álbumes").navigationBarTitleDisplayMode(.inline)
    }
}

private extension Array { var nonEmpty: Self? { isEmpty ? nil : self } }
