package net.duomusic.app.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.background
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.material3.*
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import net.duomusic.app.data.*
import net.duomusic.app.player.PlayOrigin

private val lastResults = java.util.concurrent.ConcurrentHashMap<Any, Any>()
private fun songCount(n: Int) = if (n == 1) "1 canción" else "$n canciones"
fun clearRemoteCache() = lastResults.clear()
private data class AccountResult(val owner: String?, val generation: Int, val key: Any?)

/**
 * Carga asíncrona con reintento y control de sesión caducada. Si ya hay datos previos para [key] se muestran al instante
 * y se refrescan detrás. Tirar hacia abajo vuelve a pedir los datos con `force = true` (sin la caché en memoria).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
@Suppress("UNCHECKED_CAST")
fun <T> Remote(key: Any?, app: AppState, onAuth: () -> Unit, load: suspend (force: Boolean) -> T, content: @Composable (T) -> Unit) {
    val owner = app.api.user?.id
    val gen = app.api.generation
    val revision = app.changedSources?.revision
    val cacheKey = AccountResult(owner, gen, revision to key)
    fun current() = app.api.generation == gen && app.api.user?.id == owner &&
        app.changedSources?.revision == revision
    fun save(v: T) {
        if (lastResults.size >= 128) lastResults.clear()
        if (key != null) lastResults[cacheKey] = v as Any
    }
    var state by remember(cacheKey) { mutableStateOf<Result<T>?>((lastResults[cacheKey] as T?)?.let { Result.success(it) }) }
    var attempt by remember(key) { mutableIntStateOf(0) }
    var refreshing by remember(key) { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(cacheKey, attempt) {
        if (state?.isFailure == true) state = null
        try { val v = load(false); if (current()) { save(v); state = Result.success(v) } }
        catch (e: kotlinx.coroutines.CancellationException) { throw e }
        catch (e: AuthException) { if (current()) onAuth() }
        catch (e: Exception) { if (current() && state?.isSuccess != true) state = Result.failure(e) }
    }
    val r = state
    when {
        r == null -> Loading()
        r.isFailure && key == "home" && app.downloads.allowed -> DownloadsScreen(app, retry = { attempt++ })
        r.isFailure -> ErrorBox(r.exceptionOrNull()?.message ?: "Error") { attempt++ }
        else -> PullToRefreshBox(refreshing, {
            refreshing = true
            scope.launch {
                try { val v = load(true); if (current()) { save(v); state = Result.success(v) } }
                catch (e: kotlinx.coroutines.CancellationException) { throw e }
                catch (e: AuthException) { if (current()) onAuth() }
                catch (e: Exception) { if (current()) app.message = "No se pudo actualizar" }
                refreshing = false
            }
        }, Modifier.fillMaxSize()) { content(r.getOrThrow()) }
    }
}

/** Novedades: las listas diarias de Amazon completas, con «actualizado hace…». */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NovedadesScreen(app: AppState, onAuth: () -> Unit) {
    Remote("novedades", app, onAuth, { f -> app.api.daily(f) }) { d ->
        val shelves = d.shelves.filter { it.items.isNotEmpty() }
        Box(Modifier.fillMaxSize().duoBackdrop()) {
            LazyVerticalGrid(
                columns = GridCells.Fixed(2),
                modifier = Modifier.fillMaxSize(),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalArrangement = Arrangement.spacedBy(18.dp),
                contentPadding = PaddingValues(start = 20.dp, end = 16.dp, bottom = 16.dp),
            ) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Column(Modifier.fillMaxWidth().statusBarsPadding().padding(top = 16.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Column(Modifier.weight(1f)) {
                                Text("Novedades", style = MaterialTheme.typography.headlineLarge)
                                d.generatedAt?.let { Text(actualizadoHace(it), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant) }
                            }
                            if (app.api.luaEnabled) FilledTonalIconButton({ app.push(Screen.DjLua) }) { Icon(Icons.Filled.AutoAwesome, "DJ Lua") }
                        }
                    }
                }
                if (shelves.isEmpty()) item(span = { GridItemSpan(maxLineSpan) }) {
                    Text("No hay listas ahora mismo.", Modifier.padding(top = 2.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                shelves.forEach { s ->
                    item(key = "s:${s.title}", span = { GridItemSpan(maxLineSpan) }) {
                        Text(s.title, Modifier.padding(top = 10.dp), style = MaterialTheme.typography.titleLarge)
                    }
                    items(s.items, key = { "p:${s.title}:${it.id.ifEmpty { it.title }}" }) { p ->
                        PlaylistGridCard(p, app)
                    }
                }
            }
        }
    }
}

@Composable
private fun PlaylistGridCard(p: PlaylistInfo, app: AppState) {
    Column(Modifier.fillMaxWidth().clickable { app.push(Screen.Playlist(p.id, p.title)) }) {
        Cover(p.coverUrl, p.id, Modifier.fillMaxWidth().aspectRatio(1f), radius = 20.dp, px = 500)
        Spacer(Modifier.height(10.dp))
        ExplicitText(p.title, style = MaterialTheme.typography.titleSmall, maxLines = 2)
        Text(p.countText(), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** «Actualizado hace…» a partir de la marca ISO del servidor. */
private fun actualizadoHace(iso: String): String {
    val t = runCatching { java.time.Instant.parse(iso) }.getOrElse { return "Actualizado hoy" }
    val mins = java.time.Duration.between(t, java.time.Instant.now()).toMinutes()
    return when {
        mins < 60 -> "Actualizado hace ${mins.coerceAtLeast(1)} min"
        mins < 24 * 60 -> "Actualizado hace ${mins / 60} h"
        else -> "Actualizado hace ${mins / (24 * 60)} días"
    }
}

private data class HomeData(val featured: Featured, val pools: List<Shelf<PlaylistInfo>>)

private fun <T> homeShelves(rows: List<Shelf<T>>, id: (T) -> String): List<Shelf<T>> {
    val shown = linkedMapOf<String, Shelf<T>>()
    val ids = mutableSetOf<String>()
    for (row in rows) {
        val key = row.title.trim().lowercase()
        val previous = shown[key]
        val items = row.items.filter { id(it).isBlank() || id(it) !in ids }
        if (items.isEmpty()) continue
        shown[key] = previous?.copy(items = previous.items + items) ?: row
        ids.addAll(items.map(id))
    }
    return shown.values.toList()
}

private data class DiscoveryMix(val title: String, val detail: String, val tracks: List<Track>)

/** Mezclas del servidor nuevo (`/library/discovery`): diaria, semanal, radar, novedades y tendencias. */
private fun discoveryMixes(d: LibraryDiscovery?): List<DiscoveryMix> {
    if (d == null) return emptyList()
    val out = ArrayList<DiscoveryMix>()
    if (d.daily.isNotEmpty()) out.add(DiscoveryMix("Mix diario", "Según tu historial y gustos", d.daily))
    if (d.weekly.isNotEmpty()) out.add(DiscoveryMix("Mix semanal", "Una mezcla para toda la semana", d.weekly))
    if (d.radar.isNotEmpty()) out.add(DiscoveryMix("Radar de artistas", "Novedades de artistas que sigues", d.radar))
    if (d.recent.isNotEmpty()) out.add(DiscoveryMix("Recién añadido", "Lo último de tu biblioteca", d.recent))
    val trends = d.trends.map { it.track }
    if (trends.isNotEmpty()) out.add(DiscoveryMix("Tendencias", "Lo más escuchado en este servidor", trends))
    return out
}

@Composable
fun HomeScreen(app: AppState, onAuth: () -> Unit) {    // portada: mezclas del nodo o «Para ti» alojado, diario y estantes de la portada
    val account = AccountResult(app.api.user?.id, app.api.generation, app.changedSources?.revision to "home")
    var discovery by remember(account) { mutableStateOf<LibraryDiscovery?>(null) }
    var refresh by remember(account) { mutableIntStateOf(0) }
    suspend fun loadDiscovery(force: Boolean) {
        if (app.api.session.profile.discovery != true) return
        try { discovery = app.api.libraryDiscovery(force) }
        catch (e: kotlinx.coroutines.CancellationException) { throw e }
        catch (e: AuthException) { throw e }
        catch (_: Exception) { /* Mantén las mezclas anteriores si falla la actualización. */ }
    }
    Remote("home", app, onAuth, { f -> coroutineScope {
        val featured = async {
            try { Result.success(app.api.featured(f)) }
            catch (e: kotlinx.coroutines.CancellationException) { throw e }
            catch (e: AuthException) { throw e }
            catch (e: Exception) { Result.failure<Featured>(e) }
        }
        val daily = async {
            try { app.api.pools(f) }
            catch (e: kotlinx.coroutines.CancellationException) { throw e }
            catch (e: AuthException) { throw e }
            catch (e: Exception) { emptyList() }
        }
        val personalized = if (!app.api.personalizationAvailable) emptyList() else try { app.api.personalDaily().playlists.filter { it.status == "ready" }.map { PlaylistInfo(id = it.id, title = it.title, trackCount = it.trackCount, coverUrl = it.coverUrl) } }
            catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Exception) { emptyList() }
        val pools = (if (personalized.isNotEmpty()) listOf(net.duomusic.app.data.Shelf(title = "Para ti", items = personalized)) else emptyList()) + daily.await().filter { it.items.isNotEmpty() }
        val result = featured.await()
        // Solo espera las mezclas si son la única alternativa a mostrar un error.
        if (result.isFailure && pools.isEmpty()) loadDiscovery(f)
        else if (f) refresh++
        val feat = result.getOrElse { if (pools.isNotEmpty() || discovery != null) Featured() else throw it }
        val rows = listOfNotNull(feat.playlists?.let { it.copy(title = it.title.ifBlank { "Playlists" }) }) +
            pools.ifEmpty { listOfNotNull(feat.pools) }.map { it.copy(title = it.title.ifBlank { "Listas diarias" }) }
        HomeData(feat, homeShelves(rows) { it.id })
    }
    }) { d ->
        val f = d.featured
        val pools = d.pools
        LaunchedEffect(account, refresh) {
            withFrameNanos { }
            try { loadDiscovery(refresh > 0) }
            catch (_: AuthException) { onAuth() }
        }
        val mixes = discoveryMixes(discovery)
        Box(Modifier.fillMaxSize().duoBackdrop()) {
        LazyColumn(Modifier.fillMaxSize(), app.homeList, contentPadding = PaddingValues(bottom = 16.dp)) {
            item {
                Column(Modifier.fillMaxWidth().statusBarsPadding().padding(start = 20.dp, end = 16.dp, top = 16.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("DuoMusic", Modifier.weight(1f), style = MaterialTheme.typography.headlineLarge,
                            maxLines = 1, overflow = TextOverflow.Ellipsis)
                        if (net.duomusic.app.player.JamOutput.available) {
                            FilledTonalIconButton({ net.duomusic.app.player.JamOutput.visible = true }, Modifier.padding(end = 10.dp)) {
                                Icon(Icons.Filled.Group, contentDescription = if (net.duomusic.app.player.JamOutput.room == null) "Jam · Escuchar con amigos" else "Abrir Jam")
                            }
                        }
                        if (app.api.luaEnabled) FilledTonalIconButton({ app.push(Screen.DjLua) }, Modifier.padding(end = 10.dp)) { Icon(Icons.Filled.AutoAwesome, "DJ Lua") }
                        FilledTonalIconButton({ app.push(Screen.Settings) }) { Icon(Icons.Outlined.Settings, "Ajustes") }
                    }
                    // Atajo al buscador: el campo abre la pestaña de búsqueda
                    Surface({ app.stack.clear(); app.tab = Tab.Search }, Modifier.fillMaxWidth().padding(top = 16.dp).height(52.dp), shape = androidx.compose.foundation.shape.CircleShape,
                        color = MaterialTheme.colorScheme.surfaceContainerHigh) {
                        Row(Modifier.padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                            Icon(Icons.Filled.Search, null, tint = MaterialTheme.colorScheme.onSurfaceVariant); Spacer(Modifier.width(12.dp))
                            Text("Buscar artistas, álbumes o canciones…", color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                        }
                    }
                }
            }
            if (mixes.isNotEmpty()) item {
                Shelf(if (pools.any { it.title.trim().equals("Para ti", true) }) "Tus mezclas" else "Para ti") {
                    LazyRow(contentPadding = PaddingValues(horizontal = 12.dp)) {
                        items(mixes, key = { it.title }) { m -> Card(m.title, "${songCount(m.tracks.size)} · ${m.detail}", m.tracks.firstOrNull()?.coverUrl, m.title) {
                            app.push(Screen.TopSongs(m.title, m.detail, m.tracks, m.tracks.firstOrNull()?.coverUrl.orEmpty()))
                        } }
                    }
                }
            }
            val albums = listOfNotNull(
                f.followed?.let { it.copy(title = it.title.ifBlank { "Novedades de tus artistas" }) },
                f.albums.copy(title = f.albums.title.ifBlank { "Álbumes" })
            )
            homeShelves(albums) { it.id }.forEach { s -> item { Shelf(s.title) { AlbumRow(s.items, app) } } }
            if (f.artists.items.isNotEmpty()) item { Shelf(f.artists.title.ifEmpty { "Artistas" }) { ArtistRow(f.artists.items, app) } }
            pools.forEach { s -> item { Shelf(s.title.ifEmpty { "Listas diarias" }) { PlaylistRow(s.items, app) } } }
        }
        }
    }
}

@Composable
fun SearchScreen(app: AppState, onAuth: () -> Unit) {
    var q by remember { mutableStateOf(app.searchQuery) }
    var debounced by remember { mutableStateOf(app.searchQuery.trim()) }
    val keyboard = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
    LaunchedEffect(q) { delay(350); debounced = q.trim(); app.searchQuery = q }
    val open: (RecentItem) -> Unit = { app.addRecent(it); keyboard?.hide() }
    Column(Modifier.fillMaxSize().duoBackdrop().statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 16.dp, top = 24.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Buscar", style = MaterialTheme.typography.headlineLarge, modifier = Modifier.weight(1f))
            if (app.api.luaEnabled) FilledTonalIconButton({ app.push(Screen.DjLua) }) { Icon(Icons.Filled.AutoAwesome, "DJ Lua") }
        }
        TextField(q, { q = it }, Modifier.fillMaxWidth().padding(16.dp, 12.dp, 16.dp, 4.dp), singleLine = true,
            colors = TextFieldDefaults.colors(focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh, unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                focusedIndicatorColor = Color.Transparent, unfocusedIndicatorColor = Color.Transparent),
            placeholder = { Text("¿Qué quieres escuchar?") }, leadingIcon = { Icon(Icons.Filled.Search, null) },
            trailingIcon = { if (q.isNotEmpty()) IconButton({ q = "" }) { Icon(Icons.Filled.Close, "Borrar") } },
            shape = androidx.compose.foundation.shape.CircleShape,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { debounced = q.trim(); app.addRecent(q); keyboard?.hide() }))
        if (debounced.isEmpty()) SearchHome(app, onAuth, onQuery = { r -> q = r; debounced = r; app.searchQuery = r; app.addRecent(r); keyboard?.hide() }, open = open)
        else Remote("search:$debounced", app, onAuth, { _ -> app.api.search(debounced) }) { r ->
            if (r.tracks.isEmpty() && r.albums.isEmpty() && r.artists.isEmpty() && r.playlists.isEmpty()) {
                Box(Modifier.fillMaxSize(), Alignment.Center) { Text("Sin resultados para «$debounced»", color = MaterialTheme.colorScheme.onSurfaceVariant) }
            } else LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
                if (r.tracks.isNotEmpty()) {
                    item { Text("Canciones", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(20.dp, 20.dp, 16.dp, 8.dp)) }
                    itemsIndexed(r.tracks.take(10), key = { i, t -> t.id.ifEmpty { "$i" } }) { i, t -> TrackRow(t, null, app, {
                        open(RecentItem("track", t.id, t.title, listOf("Canción", t.artist).filter { it.isNotBlank() }.joinToString(" · "), t.coverUrl, track = t))
                        app.player.playSeedWithRadio(t)
                    }) }
                }
                if (r.artists.isNotEmpty()) item { Shelf("Artistas") { ArtistRow(r.artists, app, open) } }
                if (r.albums.isNotEmpty()) item { Shelf("Álbumes") { AlbumRow(r.albums, app, open) } }
                if (r.playlists.isNotEmpty()) item { Shelf("Playlists") { PlaylistRow(r.playlists, app, open) } }
            }
        }
    }
}

/** Buscar sin texto: historial arriba (lo buscado y lo abierto) y debajo las playlists de Descubrimiento en cuadrícula. */
@Composable
private fun SearchHome(app: AppState, onAuth: () -> Unit, onQuery: (String) -> Unit, open: (RecentItem) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    var discovery by remember { mutableStateOf<PoolsResp?>(null) }
    var failed by remember { mutableStateOf(false) }
    var attempt by remember { mutableStateOf(0) }
    LaunchedEffect(attempt) {
        failed = false
        try { discovery = app.api.discovery() }
        catch (e: kotlinx.coroutines.CancellationException) { throw e }
        catch (e: AuthException) { onAuth() }
        catch (e: Exception) { failed = true }
    }
    val shelves = discovery?.shelves.orEmpty().filter { it.items.isNotEmpty() }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
        if (app.history.isNotEmpty()) {
            item {
                Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp, top = 20.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("Recientes", style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
                    TextButton({ app.clearRecents() }) { Text("Borrar") }
                }
            }
            val shown = if (expanded) app.history else app.history.take(5)
            items(shown, key = { "${it.kind}:${it.id.ifEmpty { it.title.lowercase() }}" }) { r ->
                RecentRow(r, onClick = {
                    when (r.kind) {
                        "query" -> onQuery(r.title)
                        "artist" -> { open(r); app.push(Screen.Artist(r.id)) }
                        "album" -> { open(r); app.push(Screen.Album(r.id)) }
                        "playlist" -> { open(r); app.push(Screen.Playlist(r.id, r.title)) }
                        "track" -> r.track?.let { t -> open(r); app.player.playSeedWithRadio(t) }
                    }
                }, onRemove = { app.removeRecent(r) })
            }
            if (app.history.size > 5) item {
                TextButton({ expanded = !expanded }, Modifier.padding(horizontal = 8.dp)) { Text(if (expanded) "Ver menos" else "Ver todo el historial") }
            }
        }
        item { Text("Descubrimiento", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 20.dp, end = 16.dp, top = 24.dp, bottom = 4.dp)) }
        when {
            discovery == null && !failed -> item { Box(Modifier.fillMaxWidth().padding(32.dp), Alignment.Center) { CircularProgressIndicator() } }
            failed && discovery == null -> item {
                Row(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("No se pudieron cargar las playlists.", color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                    TextButton({ attempt++ }) { Text("Reintentar") }
                }
            }
            shelves.isEmpty() -> item {
                Text(discovery?.note?.ifBlank { null } ?: "Estamos preparando las playlists.", Modifier.padding(horizontal = 16.dp, vertical = 8.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            else -> shelves.forEachIndexed { si, s ->
                // Con un solo estante su título repetiría «Descubrimiento»
                if (shelves.size > 1 || !s.title.equals("Descubrimiento", true)) item(key = "dt$si") {
                    Text(s.title.ifEmpty { "Playlists" }, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 4.dp))
                }
                items(s.items.chunked(2), key = { row -> "d$si:${row.first().id}" }) { row ->
                    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp)) {
                        row.forEach { p -> GridCard(p, Modifier.weight(1f)) { open(p.asRecent()); app.push(Screen.Playlist(p.id, p.title)) } }
                        if (row.size == 1) Spacer(Modifier.weight(1f))
                    }
                }
            }
        }
    }
}

@Composable
private fun RecentRow(r: RecentItem, onClick: () -> Unit, onRemove: () -> Unit) =
    Row(Modifier.fillMaxWidth().clickable(onClick = onClick).padding(start = 16.dp, end = 4.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        if (r.kind == "query") Box(Modifier.size(48.dp).clip(androidx.compose.foundation.shape.RoundedCornerShape(14.dp)).background(MaterialTheme.colorScheme.secondaryContainer), Alignment.Center) {
            Icon(Icons.Filled.History, null, tint = MaterialTheme.colorScheme.onSecondaryContainer)
        } else Cover(r.image, r.id, Modifier.size(48.dp), round = r.kind == "artist", radius = 14.dp)
        Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
            ExplicitText(r.title, style = MaterialTheme.typography.bodyLarge)
            Text(r.sub.ifEmpty { "Búsqueda" }, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        }
        IconButton(onRemove) { Icon(Icons.Filled.Close, "Quitar del historial", tint = MaterialTheme.colorScheme.onSurfaceVariant) }
    }

/** Tarjeta de playlist a media anchura (cuadrícula de Descubrimiento, como en la web). */
@Composable
private fun GridCard(p: PlaylistInfo, modifier: Modifier, onClick: () -> Unit) =
    Column(modifier.padding(4.dp).clip(androidx.compose.foundation.shape.RoundedCornerShape(24.dp)).background(MaterialTheme.colorScheme.surfaceContainerLow).clickable(onClick = onClick).padding(8.dp)) {
        Cover(p.coverUrl, p.id, Modifier.fillMaxWidth().aspectRatio(1f), radius = 18.dp, px = 600)
        Spacer(Modifier.height(8.dp))
        Text(p.title, Modifier.padding(horizontal = 4.dp), style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        Text(p.countText(), Modifier.padding(start = 4.dp, end = 4.dp, bottom = 4.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
    }

@Composable
fun LibraryScreen(app: AppState) {
    var creating by remember { mutableStateOf(false) }
    val followed = app.library.following
    Column(Modifier.fillMaxSize().duoBackdrop().statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 12.dp, top = 16.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Tu biblioteca", style = MaterialTheme.typography.headlineLarge, modifier = Modifier.weight(1f))
            if (app.api.luaEnabled) FilledTonalIconButton({ app.push(Screen.DjLua) }, Modifier.padding(end = 8.dp)) { Icon(Icons.Filled.AutoAwesome, "DJ Lua") }
            FilledTonalIconButton({ creating = true }) { Icon(Icons.Filled.Add, "Nueva playlist") }
        }
        LazyColumn(Modifier.fillMaxSize(), app.libraryList) {
            if (app.api.session.profile.online) item {
                LibRow("Comunidad", "Amigos, artistas y playlists", null, "community") { app.push(Screen.Community()) }
            }
            if (app.downloads.allowed) item {
                val items by app.downloads.entries.collectAsState()
                val count = items.values.count { it.state == net.duomusic.app.data.CopyState.Ready }
                LibRow("Descargas", if (count == 1) "1 canción guardada" else "$count canciones guardadas", null, "downloads") { app.push(Screen.Downloads) }
            }
            item { LibRow("Canciones que te gustan", "Playlist · ${songCount(app.liked.size)}", app.liked.firstOrNull()?.coverUrl, "liked") { app.push(Screen.Local("liked")) } }
            if (followed.isNotEmpty()) item { Shelf("Artistas que sigues") { ArtistRow(followed.map { ArtistInfo(it.id, it.name, it.imageUrl) }, app) } }
            items(app.playlists, key = { it.id }) { p ->
                LibRow(p.name, "Playlist · ${songCount(p.trackCount)}", p.coverUrl, p.id,
                    trailing = { PlaylistDownload(app, p.id, p.name, p.coverUrl) }) { app.push(Screen.Local(p.id)) }
            }
            items(app.library.savedAlbums, key = { "a" + it.id }) { a ->
                LibRow(a.title, "Álbum guardado" + a.artist.takeIf { it.isNotBlank() }?.let { " · $it" }.orEmpty(), a.coverUrl, a.id) { app.push(Screen.Album(a.id)) }
            }
            items(app.library.savedPlaylists.filter { it.available }, key = { "s" + it.id }) { p ->
                LibRow(p.title, "Playlist guardada · ${songCount(p.trackCount)}", p.coverUrl, p.id,
                    trailing = { PlaylistDownload(app, p.id, p.title, p.coverUrl) }) { app.push(Screen.Playlist(p.id, p.title)) }
            }
        }
    }
    if (creating) NameDialog("Nueva playlist", { creating = false }) { app.createPlaylist(it); creating = false }
}

@Composable
private fun PlaylistDownload(app: AppState, id: String, title: String, cover: String) {
    if (!app.downloads.allowed) return
    val pinned = app.isPlaylistDownloaded(id)
    IconButton({ app.togglePlaylistDownload(id, title, cover) }) {
        Icon(if (pinned) Icons.Filled.CloudDone else Icons.Filled.Download,
            if (pinned) "Dejar de sincronizar" else "Descargar")
    }
}

@Composable
private fun LibRow(title: String, sub: String, url: String?, seed: String, trailing: (@Composable () -> Unit)? = null, onClick: () -> Unit) =
    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 3.dp).clip(androidx.compose.foundation.shape.RoundedCornerShape(20.dp)).background(MaterialTheme.colorScheme.surfaceContainerLow)
        .clickable(onClick = onClick).padding(10.dp), verticalAlignment = Alignment.CenterVertically) {
        when (seed) {
            "liked" -> Box(Modifier.size(56.dp).clip(androidx.compose.foundation.shape.RoundedCornerShape(14.dp)).background(androidx.compose.ui.graphics.Brush.linearGradient(listOf(androidx.compose.ui.graphics.Color(0xFF7C3AED), androidx.compose.ui.graphics.Color(0xFFB49CFF)))), Alignment.Center) {
                Icon(Icons.Filled.Favorite, null, tint = androidx.compose.ui.graphics.Color.White)
            }
            "community", "downloads" -> Box(Modifier.size(56.dp).clip(androidx.compose.foundation.shape.RoundedCornerShape(14.dp)).background(MaterialTheme.colorScheme.primaryContainer), Alignment.Center) {
                Icon(if (seed == "community") Icons.Filled.Group else Icons.Filled.Download, null, tint = MaterialTheme.colorScheme.onPrimaryContainer)
            }
            else -> Cover(url, seed, Modifier.size(56.dp), radius = 14.dp, px = 300)
        }
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) { ExplicitText(title, style = MaterialTheme.typography.bodyLarge); Text(sub, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        trailing?.invoke()
        Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }

/** Pantalla de detalle genérica: álbum, artista, playlist o playlist local. */
@Composable
fun DetailScreen(screen: Screen, app: AppState, onAuth: () -> Unit) {
    @Composable fun Scaffoldish(scrim: Boolean = false, content: @Composable () -> Unit) = Box(Modifier.fillMaxSize()) {
        content()
        IconButton(app::pop, Modifier.statusBarsPadding().padding(8.dp).then(if (scrim) Modifier.background(Color.Black.copy(.35f), androidx.compose.foundation.shape.CircleShape) else Modifier)) {
            Icon(Icons.AutoMirrored.Filled.ArrowBack, "Atrás", tint = if (scrim) Color.White else LocalContentColor.current)
        }
    }
    when (screen) {
        is Screen.Album -> Scaffoldish { Remote(screen, app, onAuth, { f -> app.api.album(screen.id, f) }) { a ->
            val tracks = a.playable()
            TrackList(app, tracks, albumMenu = true, afterActions = {
                SaveButton(app.isAlbumSaved(a.id), "Guardar álbum", "Guardado") { app.toggleSavedAlbum(a) }
            }, header = { Hero("Álbum", a.title, listOf(if (a.year > 0) a.year.toString() else "", songCount(tracks.size)).filter { it.isNotEmpty() }.joinToString(" · "), a.coverUrlHi.ifEmpty { a.coverUrl }, a.id, motion = a.motion,
                link = a.artist, onLink = { app.openArtist(a.artistId, a.artist, tracks.firstOrNull()) }) },
                numbered = true, showCover = false, origin = PlayOrigin.album(a.id, a.title))
        } }
        is Screen.Playlist -> Scaffoldish { Remote(screen, app, onAuth, { f -> app.api.playlist(screen.id, screen.title, f) }) { p ->
            val base = remember(p) { p.tracks.map { it.copy(coverUrl = it.coverUrl.ifEmpty { p.coverUrl }) } }   // las playlists de Amazon llegan sin carátula por pista
            // Las colecciones de IA (ai:…) crecen en el servidor: se sondea el detalle mientras está abierto
            var grown by remember(p.id) { mutableStateOf<Pair<List<Track>, String?>?>(null) }
            LaunchedEffect(p.id) {
                if (!p.id.startsWith("ai:")) return@LaunchedEffect
                var ticks = 0
                while (ticks < 300) {
                    val s = try { app.api.djStatus(p.id) }
                        catch (e: kotlinx.coroutines.CancellationException) { throw e }
                        catch (_: Exception) { null }
                    if (s != null) {
                        val list = s.tracks.map { it.copy(coverUrl = it.coverUrl.ifEmpty { p.coverUrl }) }
                        if (list.size > base.size || s.nextStatus != "queued") grown = list to s.nextStatus
                        // La guía: parar con limited, failed o batch >= 7
                        if (s.status == "limited" || s.status == "failed" || s.batch >= 7 || s.nextStatus != "queued") break
                        kotlinx.coroutines.delay(1500)   // 1,5 s mientras el servidor prepara
                    } else kotlinx.coroutines.delay(4000)   // 4 s si la consulta falló
                    ticks++
                }
            }
            val tracks = grown?.first ?: base
            // Solo se anuncia la ampliación cuando el sondeo la confirma (`queued`); así no parpadea al reentrar
            val expanding = p.id.startsWith("ai:") && grown?.second == "queued"
            val saved = app.isSaved(screen.id)
            TrackList(app, tracks, syncPlaylist = true, header = {
                Hero("Playlist", p.title.ifEmpty { screen.title }, tracksMeta(tracks), p.coverUrl.ifEmpty { p.tracks.firstOrNull()?.coverUrl }, p.id)
                if (expanding) Row(Modifier.fillMaxWidth().padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically) {
                    CircularProgressIndicator(Modifier.size(12.dp), strokeWidth = 1.5.dp)
                    Text("Añadiendo más canciones…", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }, afterActions = {
                val cover = p.coverUrl.ifEmpty { tracks.firstOrNull()?.coverUrl.orEmpty() }
                SaveButton(saved, "Guardar playlist", "Guardada") { app.toggleSaved(screen.id, p.title.ifEmpty { screen.title }, cover, tracks.size) }
                KeepPlaylist(app, p.id, p.title.ifEmpty { screen.title }, tracks, cover)
            }, origin = PlayOrigin.playlist(p.id, p.title.ifEmpty { screen.title }))
        } }
        is Screen.Artist -> Scaffoldish(scrim = true) { Remote(screen, app, onAuth, { f -> app.api.artist(screen.id, f) }) { d ->
            val albums = remember(d) { d.albums.filter { it.id.isNotBlank() } }   // sin álbumes no se muestra ni el recuento ni el apartado
            var tab by remember { mutableIntStateOf(0) }
            val following = app.library.following.any { it.id == screen.id }
            val pls = rememberArtistPlaylists(app, screen.id, d)
            TrackList(app, if (tab == 0) d.tracks else emptyList(), showActions = false, header = {
                ArtistHero(d.artist.name, when (albums.size) { 0 -> ""; 1 -> "1 álbum"; else -> "${albums.size} álbumes" }, d.artist.imageUrl, following,
                    { app.setFollow(screen.id, !following, d.artist.name, d.artist.imageUrl) }, { if (d.tracks.isNotEmpty()) app.player.play(d.tracks, 0, PlayOrigin.artist(screen.id, d.artist.name)) }, d.artist.bannerUrl)
                if (albums.isNotEmpty()) TextTabs(listOf("Música", "Álbumes"), tab) { tab = it }
                if (tab == 0) {
                    albums.firstOrNull()?.let { a -> LatestRelease(a) { app.push(Screen.Album(a.id)) } }
                    if (d.tracks.isNotEmpty()) Text("Populares", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 20.dp, top = 16.dp, bottom = 4.dp))
                }
            },
                numbered = true, footer = {
                    if (tab == 0) {
                        TextButton({ app.push(Screen.ArtistAll(screen.id)) }, Modifier.padding(horizontal = 8.dp)) { Text("Ver todas las canciones") }
                        SinglesSection(app, d.singles, origin = PlayOrigin.artist(screen.id, d.artist.name))
                        if (pls.isNotEmpty()) Shelf("Playlists del artista") { PlaylistRow(pls, app) }
                        if (app.api.session.profile.online) TextButton({ app.push(Screen.Community(d.artist.name)) }, Modifier.padding(horizontal = 8.dp)) { Text("Abrir perfil de comunidad") }
                    } else albums.forEach { a -> AlbumListRow(a) { app.push(Screen.Album(a.id)) } }
                }, origin = PlayOrigin.artist(screen.id, d.artist.name))
        } }
        is Screen.ArtistAll -> Scaffoldish { Remote(screen, app, onAuth, { f ->
            val d = app.api.artist(screen.id, f)
            // Si la lista completa falla se muestran las populares
            val all = try { app.api.artistTracks(screen.id, f) } catch (e: AuthException) { throw e } catch (e: Exception) { null }
            Triple(d, all?.takeIf { it.isNotEmpty() } ?: d.tracks, all == null)
        }) { (d, tracks, partial) ->
            TrackList(app, tracks, header = {
                Text("Todo de ${d.artist.name}", style = MaterialTheme.typography.headlineMedium, modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
                if (partial) Text("No se ha podido cargar la lista completa. Se muestran las populares.", Modifier.padding(horizontal = 16.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }, numbered = true, footer = { SinglesSection(app, d.singles, all = true, origin = PlayOrigin.artist(screen.id, d.artist.name)) }, origin = PlayOrigin.artist(d.artist.id.ifEmpty { screen.id }, d.artist.name))
        } }
        Screen.Settings -> {}
        is Screen.Community -> CommunityScreen(app, screen.artist)
        Screen.Downloads -> DownloadsScreen(app)
        Screen.Listening -> ListeningScreen(app, onAuth)
        is Screen.DjLua -> DjLuaScreen(app, onAuth)
        is Screen.LuaMixScreen -> Scaffoldish {
            val mix = LuaMixes.get(screen.id)
            if (mix == null) Box(Modifier.fillMaxSize(), Alignment.Center) {
                Text("Esta selección ya no está disponible.", color = MaterialTheme.colorScheme.onSurfaceVariant)
            } else TrackList(app, mix.tracks, header = {
                Hero("DJ Lua", mix.title, songCount(mix.tracks.size), mix.tracks.firstOrNull()?.coverUrl, mix.id)
            }, origin = PlayOrigin.lua(mix.id, mix.title))
        }
        is Screen.TopSongs -> Scaffoldish { TrackList(app, screen.tracks, header = {
            Hero("Para ti", screen.title, screen.subtitle.ifEmpty { songCount(screen.tracks.size) }, screen.cover.ifEmpty { screen.tracks.firstOrNull()?.coverUrl }, screen.title)
        }) }
        is Screen.Local -> Scaffoldish {
            if (screen.id == "liked") {
                val tracks = app.liked
                TrackList(app, tracks, removeFrom = screen.id, header = {
                    Hero("Playlist", "Canciones que te gustan", songCount(tracks.size), tracks.firstOrNull()?.coverUrl, screen.id)
                }, afterActions={ KeepPlaylist(app,"liked","Canciones que te gustan",tracks,tracks.firstOrNull()?.coverUrl) }, origin = PlayOrigin.liked())
            } else {
                // Playlist propia: el índice no trae pistas, se pide su detalle (y otra vez tras cada cambio)
                val row = app.playlists.find { it.id == screen.id }
                var renaming by remember { mutableStateOf(false) }
                var ordering by remember { mutableStateOf(false) }
                Remote(screen to app.playlistVersion, app, onAuth, { _ -> app.api.userPlaylist(screen.id) }) { pl ->
                    val tracks = remember(pl) { pl.tracks.map { it.track } }
                    val name = row?.name ?: pl.name
                    if (ordering) { ReorderList(tracks, onCancel = { ordering = false }) { app.reorderPlaylist(pl.id, it); ordering = false }; return@Remote }
                    TrackList(app, tracks, removeFrom = screen.id, header = {
                        Hero("Playlist", name, tracksMeta(tracks), row?.coverUrl?.ifEmpty { null } ?: tracks.firstOrNull()?.coverUrl, screen.id)
                    }, afterActions = {
                        KeepPlaylist(app,pl.id,name,tracks,row?.coverUrl?.ifEmpty { null } ?: tracks.firstOrNull()?.coverUrl)
                        if (tracks.size > 1) Box(Modifier.fillMaxWidth().padding(top = 8.dp), Alignment.Center) {
                            TextButton({ ordering = true }) { Icon(Icons.Filled.SwapVert, null, Modifier.size(18.dp)); Spacer(Modifier.width(8.dp)); Text("Ordenar canciones") }
                        }
                    }, footer = {
                        Row(Modifier.padding(8.dp)) {
                            TextButton({ renaming = true }) { Text("Renombrar") }
                            TextButton({ app.deletePlaylist(pl.id) }) { Text("Eliminar playlist", color = MaterialTheme.colorScheme.error) }
                        }
                    }, origin = PlayOrigin.local(pl.id, name))
                    if (renaming) NameDialog("Renombrar playlist", { renaming = false }, initial = name) { app.renamePlaylist(pl.id, it); renaming = false }
                }
            }
        }
    }
}

@Composable
private fun TrackList(
    app: AppState, tracks: List<Track>, header: @Composable () -> Unit, numbered: Boolean = false,
    showCover: Boolean = true, removeFrom: String? = null, footer: @Composable () -> Unit = {}, showActions: Boolean = true, afterActions: @Composable () -> Unit = {},
    origin: PlayOrigin? = null, albumMenu: Boolean = false, syncPlaylist: Boolean = removeFrom != null,
) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
        item { header() }
        item {
            if (showActions && tracks.isNotEmpty()) PlayActions(
                { app.player.play(tracks, 0, origin) },
                { app.player.playShuffled(tracks, origin) },
                if (!syncPlaylist && tracks.any(app::canDownload)) ({ app.download(tracks) }) else null,
                albumMenu = albumMenu
            )
            afterActions()
            Spacer(Modifier.height(8.dp))
        }
        itemsIndexed(tracks) { i, t -> TrackRow(t, if (numbered) i else null, app, { app.player.play(tracks, i, origin) }, showCover, removeFrom) }
        if (showActions && tracks.isEmpty()) item { Text("Aún no hay canciones.", Modifier.padding(32.dp), color = MaterialTheme.colorScheme.onSurfaceVariant) }
        item { footer() }
    }
}

/** Pistas del álbum con los datos que les faltan heredados de la ficha (álbum, carátula y loop). */
private fun AlbumResp.playable() = tracks.map { it.copy(album = it.album.ifEmpty { title }, albumId = it.albumId.ifEmpty { id }, coverUrl = it.coverUrl.ifEmpty { coverUrl }, coverUrlHi = it.coverUrlHi.ifEmpty { coverUrlHi }).withMotion(motion) }

private const val SINGLES_SHOWN = 5

/** Singles del artista en lista, como las canciones: tocar reproduce el single y la flecha abre su ficha. */
@Composable
private fun SinglesSection(app: AppState, singles: List<Album>, all: Boolean = false, origin: PlayOrigin? = null) {
    if (singles.isEmpty()) return
    val scope = rememberCoroutineScope()
    var more by remember(singles) { mutableStateOf(all) }
    Column(Modifier.padding(top = 20.dp)) {
        Text("Singles", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 20.dp, end = 16.dp, top = 4.dp, bottom = 8.dp))
        (if (more) singles else singles.take(SINGLES_SHOWN)).forEachIndexed { i, a ->
            Row(Modifier.fillMaxWidth().clickable {
                scope.launch {
                    runCatching { app.api.album(a.id).playable() }
                        .onSuccess { if (it.isNotEmpty()) app.player.play(it, 0, origin?.copy(kind = "album", id = a.id, title = a.title)) else app.message = "Este single no tiene canciones" }
                        .onFailure { app.message = "No se pudo reproducir el single" }
                }
            }.padding(horizontal = 16.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("${i + 1}", Modifier.width(28.dp), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                Cover(a.coverUrl, a.id, Modifier.size(48.dp), px = 300); Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    ExplicitText(a.title, style = MaterialTheme.typography.bodyLarge)
                    Text("Single" + if (a.year > 0) " · ${a.year}" else "", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                IconButton({ app.push(Screen.Album(a.id)) }) { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, "Abrir single", tint = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
        }
        if (!all && singles.size > SINGLES_SHOWN) TextButton({ more = !more }, Modifier.padding(horizontal = 8.dp)) {
            Text(if (more) "Mostrar menos singles" else "Ver ${singles.size - SINGLES_SHOWN} singles más")
        }
    }
}

@Composable
private fun FollowButton(app: AppState, id: String, name: String, image: String) {
    val f = app.library.following.any { it.id == id }
    Row(Modifier.fillMaxWidth().padding(bottom = 8.dp), horizontalArrangement = Arrangement.Center) {
        OutlinedButton({ app.setFollow(id, !f, name, image) }, shape = androidx.compose.foundation.shape.CircleShape) { Text(if (f) "Siguiendo" else "Seguir") }
    }
}

/** Tarjeta del último lanzamiento del artista. */
@Composable
private fun LatestRelease(a: Album, onClick: () -> Unit) {
    Text("Último lanzamiento", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 20.dp, top = 16.dp, bottom = 8.dp))
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp).clip(androidx.compose.foundation.shape.RoundedCornerShape(20.dp)).background(MaterialTheme.colorScheme.surfaceContainerHigh)
        .clickable(onClick = onClick).padding(10.dp), verticalAlignment = Alignment.CenterVertically) {
        Cover(a.coverUrl, a.id, Modifier.size(72.dp), radius = 14.dp, px = 400)
        Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
            ExplicitText(a.title, style = MaterialTheme.typography.titleSmall, upper = true, maxLines = 2)
            Text("Álbum" + if (a.year > 0) " · ${a.year}" else "", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun AlbumListRow(a: Album, onClick: () -> Unit) =
    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 2.dp).clip(androidx.compose.foundation.shape.RoundedCornerShape(20.dp)).clickable(onClick = onClick).padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Cover(a.coverUrl, a.id, Modifier.size(64.dp), radius = 14.dp, px = 400)
        Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
            ExplicitText(a.title, style = MaterialTheme.typography.bodyLarge)
            Text("Álbum" + if (a.year > 0) " · ${a.year}" else "", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }

/** «49 canciones · 2h 48 min»: solo lo reproducible (sin «de 50» ni «disponibles»). */
fun tracksMeta(tracks: List<Track>): String {
    val count = songCount(tracks.size)
    val min = (tracks.sumOf { it.duration } / 60).toInt()
    return if (min <= 0) count else count + " · " + (if (min >= 60) "${min / 60}h ${min % 60} min" else "$min min")
}

/**
 * Playlists «This Is» del artista. Con la ficha en `ready`/`empty` no se consulta nada; en `preparing` se vuelve a preguntar
 * a la ruta específica (cada `retryAfter` s, 5–30, hasta 30 min) mientras la ficha esté visible y la app en primer plano.
 * Un error de esta sección nunca afecta al resto de la ficha.
 */
@Composable
private fun rememberArtistPlaylists(app: AppState, id: String, d: ArtistResp): List<PlaylistInfo> {
    var pls by remember(id, d) { mutableStateOf(d.playlists) }
    if (app.api.debug) android.util.Log.d("ArtistPls", "ficha: estado='${d.playlistsState}' tarjetas=${d.playlists.size}")
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(id, d) {
        // `unavailable` es un fallo temporal (capacidad ocupada, cobertura insuficiente en ese momento): la ficha puede venir de la caché
        // de 5 min con ese estado, así que al abrirla se pregunta una vez a la ruta específica, que no se cachea.
        val state = d.playlistsState
        if (state != "preparing" && state != "unavailable") return@LaunchedEffect
        val owner = app.api.user?.id; val gen = app.api.generation
        var wait = if (state == "unavailable") 0 else 5
        val deadline = System.currentTimeMillis() + 30 * 60_000
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.STARTED) {
            while (System.currentTimeMillis() < deadline) {
                if (wait > 0) delay(wait * 1000L)
                if (app.api.user?.id != owner || app.api.generation != gen) return@repeatOnLifecycle
                val r = try { app.api.artistPlaylists(id) } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (e: Exception) { null }
                if (app.api.debug) android.util.Log.d("ArtistPls", "consulta: ${r?.status ?: "error"} tarjetas=${r?.playlists?.size}")
                if (r != null) {
                    when (r.status) {
                        "ready" -> { pls = r.playlists; return@repeatOnLifecycle }
                        "empty", "unavailable" -> return@repeatOnLifecycle
                    }
                    wait = r.retryAfter.coerceIn(5, 30)
                } else wait = 10   // error de red: reintento sin bucle apretado
            }
        }
    }
    return pls
}

/** Reordenar: arrastra el asa de cada canción; «Hecho» envía el orden completo y «Cancelar» lo descarta. */
@Composable
private fun ReorderList(tracks: List<Track>, onCancel: () -> Unit, onDone: (List<Track>) -> Unit) {
    var items by remember(tracks) { mutableStateOf(tracks) }
    val state = androidx.compose.foundation.lazy.rememberLazyListState()
    var dragging by remember { mutableStateOf<String?>(null) }
    var offset by remember { mutableFloatStateOf(0f) }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(start = 64.dp, end = 12.dp, top = 8.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Ordenar canciones", style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
            TextButton(onCancel) { Text("Cancelar") }
            Button({ onDone(items) }, enabled = items.map { it.id } != tracks.map { it.id }) { Text("Hecho") }
        }
        LazyColumn(Modifier.fillMaxSize(), state, contentPadding = PaddingValues(bottom = 24.dp)) {
            itemsIndexed(items, key = { _, t -> t.id }) { _, t ->
                val active = dragging == t.id
                Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 2.dp)
                    .then(if (active) Modifier else Modifier.animateItem())
                    .graphicsLayer { translationY = if (active) offset else 0f; shadowElevation = if (active) 16f else 0f }
                    .clip(androidx.compose.foundation.shape.RoundedCornerShape(20.dp))
                    .background(if (active) MaterialTheme.colorScheme.surfaceContainerHighest else MaterialTheme.colorScheme.surfaceContainerLow)
                    .padding(horizontal = 10.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Cover(t.coverUrl, t.id, Modifier.size(48.dp), radius = 12.dp, px = 300)
                    Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                        ExplicitText(t.title, style = MaterialTheme.typography.bodyLarge)
                        Text(t.artist, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                    }
                    Icon(Icons.Filled.DragHandle, "Arrastrar para mover", tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(44.dp).padding(10.dp).pointerInput(t.id) {
                            detectDragGestures(onDragStart = { dragging = t.id; offset = 0f }, onDragEnd = { dragging = null; offset = 0f }, onDragCancel = { dragging = null; offset = 0f }) { change, drag ->
                                change.consume(); offset += drag.y
                                val cur = state.layoutInfo.visibleItemsInfo.firstOrNull { it.key == t.id } ?: return@detectDragGestures
                                val mid = cur.offset + cur.size / 2 + offset
                                val over = state.layoutInfo.visibleItemsInfo.firstOrNull { it.key != t.id && mid >= it.offset && mid <= it.offset + it.size } ?: return@detectDragGestures
                                val from = items.indexOfFirst { it.id == t.id }; val to = items.indexOfFirst { it.id == over.key }
                                if (from >= 0 && to >= 0) {
                                    offset -= (over.offset - cur.offset)
                                    items = items.toMutableList().apply { add(to, removeAt(from)) }
                                }
                            }
                        })
                }
            }
        }
    }
}

/** «Guardar …» / «Guardado»: referencia en la cuenta, no una copia. */
@Composable
private fun SaveButton(saved: Boolean, off: String, on: String, onClick: () -> Unit) = Box(Modifier.fillMaxWidth().padding(top = 12.dp), Alignment.Center) {
    if (saved) FilledTonalButton(onClick, contentPadding = PaddingValues(horizontal = 20.dp)) { Icon(Icons.Filled.Check, null, Modifier.size(18.dp)); Spacer(Modifier.width(8.dp)); Text(on) }
    else OutlinedButton(onClick, contentPadding = PaddingValues(horizontal = 20.dp)) { Icon(Icons.Filled.Add, null, Modifier.size(18.dp)); Spacer(Modifier.width(8.dp)); Text(off) }
}

/** DJ Lua: petición en texto libre, sondeo de la preparación y selección lista para reproducir. */
@Composable
private fun DjLuaScreen(app: AppState, onAuth: () -> Unit) {
    val list = androidx.compose.foundation.lazy.rememberLazyListState()
    LaunchedEffect(LuaFeed.msgs.size, LuaFeed.working) {
        if (LuaFeed.msgs.isNotEmpty()) list.animateScrollToItem(LuaFeed.msgs.lastIndex)
    }
    fun send(text: String) = LuaFeed.send(app, onAuth, text)
    Box(Modifier.fillMaxSize().duoBackdrop()) {
        Column(Modifier.fillMaxSize().statusBarsPadding().imePadding()) {
            Row(Modifier.padding(start = 64.dp, end = 20.dp, top = 14.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Column {   // hueco para el botón atrás
                    Text("DJ Lua", style = MaterialTheme.typography.headlineMedium)
                    Text("Pídele lo que quieras: un estilo, un plan, algo parecido a lo que suena…",
                        style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            LuaFeed.seed?.let { s ->
                Row(Modifier.padding(horizontal = 16.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                    InputChip(selected = true, onClick = { LuaFeed.seed = null },
                        label = { Text("Con «${s.title}» como referencia", maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        trailingIcon = { Icon(Icons.Filled.Close, "Quitar referencia", Modifier.size(16.dp)) })
                }
            }
            LazyColumn(Modifier.weight(1f), list, contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (LuaFeed.msgs.isEmpty()) item {
                    Box(Modifier.fillMaxWidth().padding(top = 48.dp), Alignment.Center) {
                        Text("Cuéntale qué quieres oír.\nPuedes empezar con una de las ideas de abajo.",
                            Modifier.padding(horizontal = 32.dp), style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
                    }
                }
                items(LuaFeed.msgs.size, key = { LuaFeed.msgs[it].id }) { i ->
                    when (val m = LuaFeed.msgs[i]) {
                        is LuaMsg.User -> Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                            Text(m.text, Modifier.background(MaterialTheme.colorScheme.primaryContainer, androidx.compose.foundation.shape.RoundedCornerShape(20.dp, 4.dp, 20.dp, 20.dp))
                                .padding(horizontal = 14.dp, vertical = 10.dp), color = MaterialTheme.colorScheme.onPrimaryContainer)
                        }
                        is LuaMsg.Pending -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                            Text("Preparando tu selección…", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        is LuaMsg.Error -> Text(m.text, Modifier.padding(end = 24.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
                        is LuaMsg.Reply -> LuaCard(app, m)
                    }
                }
            }
            if (!LuaFeed.working) LazyRow(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                items(LuaFeed.suggestions) { s ->
                    AssistChip({ LuaFeed.send(app, onAuth, s) }, label = { Text(s, style = MaterialTheme.typography.bodyMedium) })
                }
            }
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 2.dp, bottom = 12.dp), verticalAlignment = Alignment.Bottom) {
                OutlinedTextField(LuaFeed.draft, { LuaFeed.draft = it }, Modifier.weight(1f), enabled = !LuaFeed.working,
                    placeholder = { Text("Pídele algo a DJ Lua…") }, maxLines = 3,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send), keyboardActions = KeyboardActions(onSend = { send(LuaFeed.draft) }),
                    shape = androidx.compose.foundation.shape.RoundedCornerShape(20.dp))
                Spacer(Modifier.width(10.dp))
                FilledIconButton({ send(LuaFeed.draft) }, Modifier.size(52.dp), enabled = (LuaFeed.draft.isNotBlank() || LuaFeed.seed != null) && !LuaFeed.working) {
                    Icon(Icons.Filled.Send, "Enviar") }
            }
        }
    }
}

/** La respuesta de Lua en el hilo: tarjeta con la selección (colección alojada o mezcla local del servidor Rust). */
@Composable
private fun LuaCard(app: AppState, m: LuaMsg.Reply) {
    // Colección alojada (ai:…): mientras el servidor la amplía se sondea su estado y se actualiza la tarjeta
    LaunchedEffect(m.id) {
        val s = m.sel ?: return@LaunchedEffect
        var ticks = 0
        while (m.sel?.nextStatus == "queued" && ticks < 150) {
            kotlinx.coroutines.delay(2000)
            try { m.sel = app.api.djStatus(s.id) }
            catch (e: kotlinx.coroutines.CancellationException) { throw e }
            catch (_: Exception) { /* reintenta en el siguiente tick */ }
            ticks++
        }
    }
    val sel = m.sel
    val mix = m.mix
    val title = if (mix != null) mix.title else sel?.title.orEmpty().ifEmpty { "Selección de Lua" }
    val cover = if (mix != null) mix.tracks.firstOrNull()?.coverUrl.orEmpty() else sel?.coverUrl.orEmpty()
    val seed = if (mix != null) mix.id else sel?.id.orEmpty()
    val trackCover = if (mix != null) mix.tracks.firstOrNull()?.coverUrl.orEmpty() else sel?.tracks?.firstOrNull()?.coverUrl.orEmpty()
    val count = if (mix != null) mix.tracks.size else (if ((sel?.trackCount ?: 0) > 0) sel!!.trackCount else sel?.tracks?.size ?: 0)
    Surface(shape = androidx.compose.foundation.shape.RoundedCornerShape(20.dp), color = MaterialTheme.colorScheme.surfaceContainerHigh, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Cover(cover.ifEmpty { trackCover }, seed, Modifier.size(56.dp), radius = 12.dp)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text(title, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Text(songCount(count), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            if (mix != null && mix.queries.isNotEmpty()) Text(mix.queries.joinToString(" · "), Modifier.padding(top = 8.dp),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (sel?.nextStatus == "queued") Row(Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(12.dp), strokeWidth = 1.5.dp)
                Text("Añadiendo más canciones…", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Row(Modifier.fillMaxWidth().padding(top = 10.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                FilledTonalButton({
                    if (mix != null) app.player.playMix(mix) else sel?.let { app.player.playDj(it) }
                }, Modifier.weight(1f)) { Icon(Icons.Filled.PlayArrow, null, Modifier.size(18.dp)); Spacer(Modifier.width(8.dp)); Text("Reproducir") }
                OutlinedButton({
                    if (mix != null) app.push(Screen.LuaMixScreen(mix.id)) else sel?.let { app.push(Screen.Playlist(it.id, it.title)) }
                }, Modifier.weight(1f)) { Text("Ver detalle") }
            }
        }
    }
}

/** Hilo de conversación de Lua: vive mientras el proceso, como el feed del DJ. */
sealed class LuaMsg(val id: Int = LuaFeed.nextId()) {
    class User(text: String) : LuaMsg() { val text = text }
    class Pending : LuaMsg()
    /** La selección es estado del mensaje: así la tarjeta recuerda al reentrar que la ampliación ya terminó.
     *  `sel` = colección alojada (ai:…); `mix` = selección local del servidor Rust. */
    class Reply(sel: AiCollection?, mix: LuaMix? = null) : LuaMsg() { var sel by mutableStateOf(sel); var mix by mutableStateOf(mix) }
    class Error(text: String) : LuaMsg() { val text = text }
}

object LuaFeed {
    var seq = 0
    fun nextId() = ++seq
    var working by mutableStateOf(false)
    var draft by mutableStateOf("")
    /** Canción de referencia opcional (menú «Pedir a DJ Lua»): se añade al texto de la petición. */
    var seed by mutableStateOf<Track?>(null)
    val msgs = mutableStateListOf<LuaMsg>()
    val suggestions = listOf("Novedades de mi estilo favorito", "Algo tranquilo para estudiar", "Fiesta de los 2000", "Para una tarde lluviosa")
    private val scope = kotlinx.coroutines.MainScope()

    fun send(app: AppState, onAuth: () -> Unit, raw: String) {
        val msg = raw.trim()
        if ((msg.isEmpty() && seed == null) || working) return
        draft = ""; val ref = seed; seed = null
        msgs.add(LuaMsg.User(msg.ifEmpty { "Algo parecido a esta canción" })); msgs.add(LuaMsg.Pending())
        working = true
        val gen = app.api.generation
        scope.launch {
            try {
                if (app.api.session.profile.djLua == true && !app.api.personalizationAvailable) {
                    val mix = serverMix(app, msg, ref)
                    if (app.api.generation != gen) return@launch
                    LuaMixes.put(mix)
                    msgs.add(LuaMsg.Reply(null, mix))
                    // Suena en cuanto la mezcla está lista, sin dar a nada (como el DJ de Spotify)
                    if (app.player.current == null || mix.tracks.firstOrNull()?.id != app.player.current?.id) app.player.playMix(mix)
                } else {
                    // Que Lua no repita lo que ya está en la cola
                    val exclude = listOfNotNull(app.player.current?.id) + app.player.upcoming().map { it.second.id }
                    val sel = app.api.askLua(msg, seed = ref, exclude = exclude)
                    if (app.api.generation != gen) return@launch
                    msgs.add(LuaMsg.Reply(sel))
                    if (app.player.current == null || sel.tracks.firstOrNull()?.id != app.player.current?.id) app.player.playDj(sel)
                }
            } catch (e: AuthException) { onAuth() }
            catch (e: kotlinx.coroutines.CancellationException) { throw e }
            catch (e: Exception) { msgs.add(LuaMsg.Error(e.message ?: "Lua no pudo preparar la selección.")) }
            msgs.removeAll { it is LuaMsg.Pending }
            working = false
        }
    }

    /** Servidor Rust (`djLua`): el modelo devuelve búsquedas y cada una se resuelve en el catálogo autorizado. */
    private suspend fun serverMix(app: AppState, raw: String, seed: Track?): LuaMix {
        val settings = app.api.djSettings()
        if (!settings.enabled || settings.profile.isEmpty()) throw Exception("DJ Lua no está activado en este servidor.")
        val prompt = LuaMixBuilder.prompt(raw, seed)
        if (prompt.isEmpty()) throw Exception("Escribe qué quieres escuchar")
        val queries = app.api.djSuggestions(settings.profile, prompt)
        val lists = ArrayList<List<Track>>()
        for (q in queries) lists.add(tracksForQuery(app, q))
        val tracks = LuaMixBuilder.interleave(lists)
        if (tracks.isEmpty()) throw Exception("Lua no encontró canciones para esa petición.")
        return LuaMix(id = java.util.UUID.randomUUID().toString().lowercase(), prompt = prompt, title = LuaMixBuilder.title(prompt), queries = queries, tracks = tracks)
    }

    /** Busca una sugerencia en todas las fuentes autorizadas. Si no hay pistas pero sí un artista o álbum, usa sus canciones. */
    private suspend fun tracksForQuery(app: AppState, query: String): List<Track> {
        val r = try { app.api.search(query) } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Exception) { return emptyList() }
        if (r.tracks.isNotEmpty()) return r.tracks.take(8)
        r.artists.firstOrNull { it.id.isNotEmpty() }?.let { a ->
            val t = try { app.api.artistTracks(a.id) } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Exception) { emptyList() }
            if (t.isNotEmpty()) return t.take(8)
        }
        r.albums.firstOrNull { it.id.isNotEmpty() }?.let { al ->
            val d = try { app.api.album(al.id) } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Exception) { null }
            if (d != null && d.tracks.isNotEmpty()) return d.tracks.map {
                it.copy(album = it.album.ifEmpty { d.title }, albumId = it.albumId.ifEmpty { d.id }, coverUrl = it.coverUrl.ifEmpty { d.coverUrl }, coverUrlHi = it.coverUrlHi.ifEmpty { d.coverUrlHi })
            }.let { ts -> ts.map { it.withMotion(d.motion) } }.take(8)
        }
        return emptyList()
    }
}
