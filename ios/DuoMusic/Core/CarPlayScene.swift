#if PRIVATE_CARPLAY && canImport(CarPlay)
import CarPlay
import Observation
import UIKit

private enum CarPlayResult {
    case track(Track)
    case album(Album)
    case artist(ArtistInfo)
    case playlist(id: String, title: String)
}

private struct CarPlayMix {
    var title: String
    var detail: String
    var tracks: [Track]
}

/// Interfaz de CarPlay. Reutiliza la biblioteca, la API y el reproductor de la app de iPhone.
/// El entitlement `com.apple.developer.carplay-audio` debe estar en la firma y en el perfil.
@MainActor
final class CarPlayScene: UIResponder, CPTemplateApplicationSceneDelegate {
    private var interfaceController: CPInterfaceController?
    private var home: CPListTemplate?
    private var library: CPListTemplate?
    private var searchTab: CPListTemplate?
    private var search: CPSearchTemplate?
    private var searchTask: Task<Void, Never>?
    /// Identifica la observación activa de la biblioteca: al desconectar se invalida para no acumular observadores.
    private var libraryObservationGeneration = 0
    /// Selecciones del servicio alojado anterior (`/recommendations/daily`), solo si el servidor lo anuncia.
    private var personal: [AICollection] = []
    private var featured: Featured?
    private var dailyShelves: [Shelf<PlaylistInfo>] = []
    private var discoveryShelves: [Shelf<PlaylistInfo>] = []
    /// Descubrimiento del nodo Rust (`/library/discovery`): mezclas, radar y tendencias.
    private var nodeDiscovery: LibraryDiscovery?

    // MARK: - Ciclo de vida

    func templateApplicationScene(_ templateApplicationScene: CPTemplateApplicationScene,
                                  didConnect interfaceController: CPInterfaceController) {
        self.interfaceController = interfaceController
        #if DEBUG
        DebugHarness.fileLog("[carplay] escena conectada")
        #endif
        configureNowPlaying()
        observePlayer()
        CPNowPlayingTemplate.shared.add(self)

        let home = CPListTemplate(title: "Inicio", sections: [loadingSection()])
        home.tabTitle = "Inicio"; home.tabImage = UIImage(systemName: "house.fill")
        let library = CPListTemplate(title: "Biblioteca", sections: [loadingSection()])
        library.tabTitle = "Biblioteca"; library.tabImage = UIImage(systemName: "music.note.list")
        var tabs: [CPTemplate] = [home, library]
        // La plantilla de búsqueda solo está disponible para apps de audio a partir de iOS 27.
        if #available(iOS 27.0, *) {
            let search = CPSearchTemplate()
            search.delegate = self
            // La barra de pestañas solo admite listas, cuadrículas, información y puntos de interés:
            // la búsqueda se abre desde una fila dentro de su pestaña.
            let searchTab = CPListTemplate(title: "Buscar", sections: [searchSection()])
            searchTab.tabTitle = "Buscar"; searchTab.tabImage = UIImage(systemName: "magnifyingglass")
            self.search = search; self.searchTab = searchTab
            tabs.append(searchTab)
        }
        self.home = home; self.library = library

        interfaceController.setRootTemplate(CPTabBarTemplate(templates: tabs),
                                            animated: true, completion: nil)
        observeLibrary()
        Task { await refresh() }
    }

    func templateApplicationScene(_ templateApplicationScene: CPTemplateApplicationScene,
                                  didDisconnect interfaceController: CPInterfaceController) {
        CPNowPlayingTemplate.shared.remove(self)
        searchTask?.cancel()
        libraryObservationGeneration &+= 1
        self.interfaceController = nil
    }

    // MARK: - Datos

    private func refresh() async {
        await LibraryStore.shared.sync()
        updateSections()

        // Recomendaciones y listas editoriales: lo que hace que Inicio no salga vacío.
        let profile = API.shared.profile
        async let personalTask: PersonalDaily? = profile.personalization ? try? await API.shared.personalDaily() : nil
        async let featuredTask = try? API.shared.featured()
        async let dailyTask = try? API.shared.dailyPools()
        async let editorialTask = try? API.shared.discovery()
        async let nodeTask: LibraryDiscovery? = profile.discovery == true ? try? await API.shared.libraryDiscovery() : nil
        let (personalResp, featuredResp, dailyResp, editorialResp, nodeResp) =
            (await personalTask, await featuredTask, await dailyTask, await editorialTask, await nodeTask)

        personal = (personalResp?.playlists ?? []).filter { $0.status == "ready" && $0.trackCount > 0 }
        featured = featuredResp
        dailyShelves = dailyResp?.shelves ?? []
        discoveryShelves = editorialResp?.shelves ?? []
        nodeDiscovery = nodeResp
        updateSections()
    }

    private func updateSections() {
        let lib = LibraryStore.shared
        OfflineCopies.shared.attach(API.shared.profile, user: Settings.shared.userId, client: API.shared.session)
        home?.updateSections(homeSections(lib))
        library?.updateSections(librarySections(lib))
    }

    /// Refresca las pestañas cuando cambia la biblioteca desde el iPhone (guardar una playlist de Lua, un favorito,
    /// un álbum…), sin esperar a que CarPlay se vuelva a conectar.
    private func observeLibrary() {
        let generation = libraryObservationGeneration
        let lib = LibraryStore.shared
        withObservationTracking {
            _ = lib.liked
            _ = lib.played
            _ = lib.playlists
            _ = lib.savedPlaylists
            _ = lib.albums
            _ = lib.following
        } onChange: { [weak self] in
            Task { @MainActor in
                guard let self, self.libraryObservationGeneration == generation,
                      self.interfaceController != nil else { return }
                self.updateSections()
                self.observeLibrary()
            }
        }
    }

    private func searchSection() -> CPListSection {
        let item = CPListItem(text: "Buscar en Duomusic",
                              detailText: "Canciones, álbumes, artistas y playlists",
                              image: UIImage(systemName: "magnifyingglass"))
        item.accessoryType = .disclosureIndicator
        item.handler = { [weak self] _, done in
            guard let self, let ic = self.interfaceController, let search = self.search else {
                done(); return
            }
            ic.pushTemplate(search, animated: true, completion: nil)
            done()
        }
        return CPListSection(items: [item])
    }

    /// Mezclas de `/library/discovery` para la sección «Para ti».
    private var nodeMixes: [CarPlayMix] {
        guard let d = nodeDiscovery else { return [] }
        var out: [CarPlayMix] = []
        if !d.daily.isEmpty { out.append(CarPlayMix(title: "Mix diario", detail: "Según tu historial y gustos", tracks: d.daily)) }
        if !d.weekly.isEmpty { out.append(CarPlayMix(title: "Mix semanal", detail: "Una mezcla para toda la semana", tracks: d.weekly)) }
        if !d.radar.isEmpty { out.append(CarPlayMix(title: "Radar de artistas", detail: "Novedades de artistas que sigues", tracks: d.radar)) }
        if !d.recent.isEmpty { out.append(CarPlayMix(title: "Recién añadido", detail: "Lo último de tu biblioteca", tracks: d.recent)) }
        let trends = d.trends.map(\.track)
        if !trends.isEmpty { out.append(CarPlayMix(title: "Tendencias", detail: "Lo más escuchado en este servidor", tracks: trends)) }
        return out
    }

    private func homeSections(_ lib: LibraryStore) -> [CPListSection] {
        var sections: [CPListSection] = []

        // Descubrimiento del servidor nuevo primero: ocupa «Para ti» aunque la biblioteca esté vacía.
        let mixes = nodeMixes
        if !mixes.isEmpty {
            let items = mixes.map { mix -> CPListItem in
                let item = CPListItem(text: mix.title, detailText: "\(mix.tracks.count) canciones · \(mix.detail)")
                item.accessoryType = .disclosureIndicator
                item.handler = { [weak self] _, done in
                    Task { await self?.pushTracks(mix.tracks, title: mix.title); done() }
                }
                artwork(item, mix.tracks.first?.coverUrl ?? "")
                return item
            }
            sections.append(CPListSection(items: items, header: "Para ti", sectionIndexTitle: nil))
        }
        // Recomendaciones del servicio alojado anterior, si el servidor las ofrece.
        if !personal.isEmpty {
            sections.append(CPListSection(items: personal.prefix(6).map(personalItem),
                                          header: mixes.isEmpty ? "Para ti" : "Selecciones de Lua", sectionIndexTitle: nil))
        }
        if !lib.liked.isEmpty {
            let item = CPListItem(text: "Favoritos", detailText: "\(lib.liked.count) canciones")
            item.accessoryType = .disclosureIndicator
            item.handler = { [weak self] _, done in
                Task { await self?.pushTracks(lib.liked, title: "Favoritos"); done() }
            }
            sections.append(CPListSection(items: [item], header: "Tu música", sectionIndexTitle: nil))
        }
        if !lib.played.isEmpty {
            sections.append(CPListSection(items: lib.played.prefix(8).map(albumItem),
                                          header: "Reproducido recientemente", sectionIndexTitle: nil))
        }
        let playlists = playlistItems(lib, limit: 8)
        if !playlists.isEmpty {
            sections.append(CPListSection(items: playlists, header: "Tus playlists", sectionIndexTitle: nil))
        }

        for shelf in dailyShelves.prefix(2) {
            let items = shelf.items.prefix(8).map(catalogPlaylistItem)
            if !items.isEmpty {
                sections.append(CPListSection(items: items,
                                              header: shelf.title.isEmpty ? "Listas del día" : shelf.title,
                                              sectionIndexTitle: nil))
            }
        }
        if let albums = featured?.albums, !albums.items.isEmpty {
            sections.append(CPListSection(items: albums.items.prefix(10).map(albumItem),
                                          header: albums.title.isEmpty ? "Álbumes populares" : albums.title,
                                          sectionIndexTitle: nil))
        }
        if let lists = featured?.playlists, !lists.items.isEmpty {
            sections.append(CPListSection(items: lists.items.prefix(10).map(catalogPlaylistItem),
                                          header: lists.title.isEmpty ? "Playlists" : lists.title,
                                          sectionIndexTitle: nil))
        }
        if let followed = featured?.followed?.items, !followed.isEmpty {
            sections.append(CPListSection(items: followed.prefix(10).map(albumItem),
                                          header: "Novedades de tus artistas", sectionIndexTitle: nil))
        }
        if let artists = featured?.artists, !artists.items.isEmpty {
            sections.append(CPListSection(items: artists.items.prefix(8).map(catalogArtistItem),
                                          header: artists.title.isEmpty ? "Artistas" : artists.title,
                                          sectionIndexTitle: nil))
        }
        for shelf in discoveryShelves.prefix(2) {
            let items = shelf.items.prefix(8).map(catalogPlaylistItem)
            if !items.isEmpty {
                let header = shelf.title.isEmpty ? "Descubrimiento" : "Descubrimiento · \(shelf.title)"
                sections.append(CPListSection(items: items, header: header, sectionIndexTitle: nil))
            }
        }

        if sections.isEmpty { sections = [CPListSection(items: [emptyItem(noLibraryText)], header: nil, sectionIndexTitle: nil)] }
        return sections
    }

    private func librarySections(_ lib: LibraryStore) -> [CPListSection] {
        var sections: [CPListSection] = []
        if !lib.liked.isEmpty {
            let item = CPListItem(text: "Favoritos", detailText: "\(lib.liked.count) canciones")
            item.handler = { [weak self] _, done in Task { await self?.pushTracks(lib.liked, title: "Favoritos"); done() } }
            sections.append(CPListSection(items: [item], header: nil, sectionIndexTitle: nil))
        }
        let playlists = playlistItems(lib, limit: 100)
        if !playlists.isEmpty { sections.append(CPListSection(items: playlists, header: "Playlists", sectionIndexTitle: nil)) }
        if !lib.albums.isEmpty {
            sections.append(CPListSection(items: lib.albums.prefix(100).map(albumItem), header: "Álbumes", sectionIndexTitle: nil))
        }
        if !lib.following.isEmpty {
            sections.append(CPListSection(items: lib.following.prefix(100).map(artistItem), header: "Artistas", sectionIndexTitle: nil))
        }
        let saved = OfflineCopies.shared
        if saved.enabled {
            let songs = saved.rows.filter { $0.phase == .ready }.map(\.track)
            if !songs.isEmpty {
                let item = CPListItem(text: "Descargas", detailText: "\(songs.count) canciones")
                item.accessoryType = .disclosureIndicator
                item.handler = { [weak self] _, done in
                    Task { await self?.pushTracks(songs, title: "Descargas"); done() }
                }
                sections.append(CPListSection(items: [item], header: "Sin conexión", sectionIndexTitle: nil))
            }
        }
        if sections.isEmpty { sections = [CPListSection(items: [emptyItem(noLibraryText)], header: nil, sectionIndexTitle: nil)] }
        return sections
    }

    private var noLibraryText: String {
        API.shared.hasSession ? "No hay música en tu biblioteca todavía." : "Inicia sesión en el iPhone para ver tu biblioteca."
    }

    private func playlistItems(_ lib: LibraryStore, limit: Int) -> [CPListItem] {
        var seen = Set<String>()
        let local = lib.playlists.map { (id: $0.id, title: $0.name, detail: "\($0.trackCount) canciones", cover: $0.coverUrl) }
        // Las referencias guardadas que el servidor marca como no disponibles (p. ej. selecciones de IA antiguas) no se abren.
        let saved = lib.savedPlaylists.filter(\.available).map { (id: $0.id, title: $0.title, detail: "\($0.trackCount) canciones", cover: $0.coverUrl) }
        return (local + saved).filter { seen.insert($0.id).inserted }.prefix(limit).map { p in
            let item = CPListItem(text: p.title, detailText: p.detail)
            item.accessoryType = .disclosureIndicator
            item.handler = { [weak self] _, done in Task { await self?.openPlaylist(id: p.id, title: p.title); done() } }
            artwork(item, p.cover)
            return item
        }
    }

    private func albumItem(_ album: Album) -> CPListItem {
        let item = CPListItem(text: album.title, detailText: album.artist)
        item.accessoryType = .disclosureIndicator
        item.handler = { [weak self] _, done in Task { await self?.openAlbum(id: album.id, title: album.title); done() } }
        artwork(item, album.coverUrl)
        return item
    }

    private func artistItem(_ artist: FollowedEntry) -> CPListItem {
        let item = CPListItem(text: artist.name, detailText: "Artista")
        item.accessoryType = .disclosureIndicator
        item.handler = { [weak self] _, done in Task { await self?.openArtist(id: artist.id, name: artist.name); done() } }
        artwork(item, artist.imageUrl)
        return item
    }

    private func personalItem(_ collection: AICollection) -> CPListItem {
        let item = CPListItem(text: collection.title, detailText: "\(collection.trackCount) canciones · Recomendado")
        item.accessoryType = .disclosureIndicator
        item.handler = { [weak self] _, done in
            Task { await self?.openACollection(collection); done() }
        }
        artwork(item, collection.coverUrl)
        return item
    }

    private func catalogPlaylistItem(_ playlist: PlaylistInfo) -> CPListItem {
        let item = CPListItem(text: playlist.title, detailText: "\(playlist.trackCount) canciones")
        item.accessoryType = .disclosureIndicator
        item.handler = { [weak self] _, done in
            Task { await self?.openPlaylist(id: playlist.id, title: playlist.title); done() }
        }
        artwork(item, playlist.coverUrl)
        return item
    }

    private func catalogArtistItem(_ artist: ArtistInfo) -> CPListItem {
        let item = CPListItem(text: artist.name, detailText: "Artista")
        item.accessoryType = .disclosureIndicator
        item.handler = { [weak self] _, done in Task { await self?.openArtist(id: artist.id, name: artist.name); done() } }
        artwork(item, artist.imageUrl)
        return item
    }

    private func openACollection(_ collection: AICollection) async {
        if let full = try? await API.shared.playlist(collection.id), !full.tracks.isEmpty {
            await pushTracks(full.tracks, title: collection.title)
        } else {
            await pushTracks(collection.tracks, title: collection.title)
        }
    }

    // MARK: - Navegación

    private func openPlaylist(id: String, title: String) async {
        let lib = LibraryStore.shared
        if let p = lib.playlists.first(where: { $0.id == id }) {
            if p.tracks.isEmpty, p.id.hasPrefix("u") { await lib.loadPlaylist(id) }
            let tracks = lib.playlists.first(where: { $0.id == id })?.tracks ?? []
            await pushTracks(tracks, title: p.name)
        } else {
            let tracks = (try? await API.shared.playlist(id))?.tracks ?? []
            await pushTracks(tracks, title: title)
        }
    }

    private func openAlbum(id: String, title: String) async {
        guard !id.isEmpty else { return }
        let tracks = (try? await API.shared.album(id))?.enriched ?? []
        await pushTracks(tracks, title: title)
    }

    private func openArtist(id: String, name: String) async {
        guard !id.isEmpty else { return }
        let tracks = (try? await API.shared.artistBest(id))?.tracks ?? []
        await pushTracks(tracks, title: name)
    }

    private func pushTracks(_ tracks: [Track], title: String) async {
        guard !tracks.isEmpty else {
            push(CPListTemplate(title: title, sections: [CPListSection(items: [emptyItem("No hay canciones disponibles.")], header: nil, sectionIndexTitle: nil)]))
            return
        }
        let items = tracks.enumerated().map { index, track in
            let item = CPListItem(text: track.title, detailText: track.artist)
            item.handler = { [weak self] _, done in
                PlayerModel.shared.play(tracks, at: index, from: title)
                self?.showNowPlaying()
                done()
            }
            artwork(item, track.coverUrl)
            return item
        }
        push(CPListTemplate(title: title, sections: [CPListSection(items: items, header: nil, sectionIndexTitle: nil)]))
    }

    private func push(_ template: CPTemplate) {
        interfaceController?.pushTemplate(template, animated: true, completion: nil)
    }

    private func showNowPlaying() {
        guard let ic = interfaceController else { return }
        let tpl = CPNowPlayingTemplate.shared
        if ic.topTemplate !== tpl {
            if ic.templates.contains(where: { $0 === tpl }) {
                ic.pop(to: tpl, animated: true, completion: nil)
            } else {
                ic.pushTemplate(tpl, animated: true, completion: nil)
            }
        }
        configureNowPlaying()
    }

    // MARK: - Ahora suena

    private func configureNowPlaying() {
        let player = PlayerModel.shared
        let template = CPNowPlayingTemplate.shared
        template.isUpNextButtonEnabled = true
        template.upNextTitle = "A continuación"
        template.isAlbumArtistButtonEnabled = player.current != nil

        var buttons: [CPNowPlayingButton] = []
        let shuffle = CPNowPlayingShuffleButton { _ in
            player.toggleShuffle()
            self.configureNowPlaying()
        }
        shuffle.isSelected = player.shuffle
        buttons.append(shuffle)

        let repeatButton = CPNowPlayingRepeatButton { _ in
            player.cycleRepeat()
            self.configureNowPlaying()
        }
        repeatButton.isSelected = player.repeatMode != .off
        buttons.append(repeatButton)

        if let track = player.current {
            let liked = LibraryStore.shared.isLiked(track.id)
            let image = UIImage(systemName: liked ? "heart.fill" : "heart") ?? UIImage()
            let favorite = CPNowPlayingImageButton(image: image) { _ in
                if let current = PlayerModel.shared.current { LibraryStore.shared.toggleLike(current) }
                self.configureNowPlaying()
            }
            buttons.append(favorite)
        }
        template.updateNowPlayingButtons(buttons)
    }

    /// Refresca los botones cuando cambia la pista, la cola, el aleatorio o la repetición.
    private func observePlayer() {
        let player = PlayerModel.shared
        withObservationTracking {
            _ = player.current?.id
            _ = player.upcoming.count
            _ = player.shuffle
            _ = player.repeatMode
        } onChange: { [weak self] in
            Task { @MainActor in
                guard let self, self.interfaceController != nil else { return }
                self.configureNowPlaying()
                self.observePlayer()
            }
        }
    }

    private func pushUpNext() {
        let upcoming = Array(PlayerModel.shared.upcoming.prefix(100))
        guard !upcoming.isEmpty else {
            push(CPListTemplate(title: "A continuación", sections: [CPListSection(items: [emptyItem("No hay más canciones.")], header: nil, sectionIndexTitle: nil)]))
            return
        }
        let items = upcoming.map { entry -> CPListItem in
            let item = CPListItem(text: entry.track.title, detailText: entry.track.artist)
            item.handler = { [weak self] _, done in
                PlayerModel.shared.jump(to: entry.pos)
                self?.showNowPlaying()
                done()
            }
            artwork(item, entry.track.coverUrl)
            return item
        }
        push(CPListTemplate(title: "A continuación", sections: [CPListSection(items: items, header: nil, sectionIndexTitle: nil)]))
    }

    // MARK: - Utilidades

    private func loadingSection() -> CPListSection {
        CPListSection(items: [CPListItem(text: "Cargando…", detailText: nil)], header: nil, sectionIndexTitle: nil)
    }

    private func emptyItem(_ text: String) -> CPListItem {
        let item = CPListItem(text: text, detailText: nil)
        item.isEnabled = false
        return item
    }

    private func artwork(_ item: CPListItem, _ raw: String) {
        guard !raw.isEmpty, let u = URL(string: thumbURL(raw, px: 300)) else { return }
        Task {
            if let image = await ImageStore.shared.load(u, px: 300) { item.setImage(image) }
        }
    }
}

// MARK: - Ahora suena (eventos)

extension CarPlayScene: CPNowPlayingTemplateObserver {
    func nowPlayingTemplateUpNextButtonTapped(_ nowPlayingTemplate: CPNowPlayingTemplate) {
        pushUpNext()
    }

    func nowPlayingTemplateAlbumArtistButtonTapped(_ nowPlayingTemplate: CPNowPlayingTemplate) {
        guard let track = PlayerModel.shared.current else { return }
        Task {
            if !track.albumId.isEmpty {
                await openAlbum(id: track.albumId, title: track.album)
            } else {
                let ids = await API.shared.resolveIds(track)
                if !ids.album.isEmpty { await openAlbum(id: ids.album, title: track.album) }
            }
        }
    }
}

// MARK: - Búsqueda

extension CarPlayScene: CPSearchTemplateDelegate {
    func searchTemplate(_ searchTemplate: CPSearchTemplate, updatedSearchText searchText: String,
                        completionHandler: @escaping ([CPListItem]) -> Void) {
        searchTask?.cancel()
        let q = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !q.isEmpty else { completionHandler([]); return }
        searchTask = Task {
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled else { return }
            guard let r = try? await API.shared.search(q) else { completionHandler([]); return }
            var items: [CPListItem] = []
            for track in r.tracks.prefix(12) {
                let item = CPListItem(text: track.title, detailText: "\(track.artist) · Canción")
                item.userInfo = CarPlayResult.track(track)
                artwork(item, track.coverUrl)
                items.append(item)
            }
            for album in r.albums.prefix(6) {
                let item = CPListItem(text: album.title, detailText: "\(album.artist) · Álbum")
                item.userInfo = CarPlayResult.album(album)
                artwork(item, album.coverUrl)
                items.append(item)
            }
            for artist in r.artists.prefix(6) {
                let item = CPListItem(text: artist.name, detailText: "Artista")
                item.userInfo = CarPlayResult.artist(artist)
                artwork(item, artist.imageUrl)
                items.append(item)
            }
            for playlist in r.playlists.prefix(6) {
                let item = CPListItem(text: playlist.title, detailText: "\(playlist.trackCount) canciones · Playlist")
                item.userInfo = CarPlayResult.playlist(id: playlist.id, title: playlist.title)
                artwork(item, playlist.coverUrl)
                items.append(item)
            }
            completionHandler(items)
        }
    }

    func searchTemplate(_ searchTemplate: CPSearchTemplate, selectedResult item: CPListItem,
                        completionHandler: @escaping () -> Void) {
        guard let result = item.userInfo as? CarPlayResult else { completionHandler(); return }
        switch result {
        case .track(let track):
            if API.shared.profile.personalization {
                PlayerModel.shared.startRadio(track, notify: false)
            } else {
                PlayerModel.shared.play([track], at: 0, from: track.title)
            }
            showNowPlaying()
            completionHandler()
        case .album(let album):
            Task { await openAlbum(id: album.id, title: album.title); completionHandler() }
        case .artist(let artist):
            Task { await openArtist(id: artist.id, name: artist.name); completionHandler() }
        case .playlist(let id, let title):
            Task { await openPlaylist(id: id, title: title); completionHandler() }
        }
    }
}
#endif
