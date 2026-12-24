package net.duomusic.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.PlaylistAdd
import androidx.compose.material.icons.automirrored.filled.PlaylistPlay
import androidx.compose.material.icons.automirrored.filled.QueueMusic
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.animation.core.animateFloat
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.luminance
import androidx.compose.animation.core.tween
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.AsyncImage
import kotlinx.coroutines.launch
import net.duomusic.app.data.*

fun seedColors(seed: String): Brush {
    var h = 0; for (c in seed) h = (h * 31 + c.code) % 360
    return Brush.linearGradient(listOf(Color.hsv(h.toFloat(), .45f, .75f), Color.hsv(((h + 40) % 360).toFloat(), .5f, .5f)))
}

/**
 * Las carátulas llegan en resolución original (cientos de KB). Para miniaturas se pide a la CDN
 * una versión del tamaño necesario (Amazon: `._SL<px>_`, Deezer: `<px>x<px>`), 10× más ligera.
 */
fun thumb(raw: String, px: Int): String {
    val url = net.duomusic.app.DuoApp.instance.api.artwork(raw)
    if (px <= 0) return url                       // 0 = imagen original (máxima calidad)
    Regex("^(https://m\\.media-amazon\\.com/images/I/[^./]+)\\.(jpg|png)$").find(url)?.let { return "${it.groupValues[1]}._SL${px}_.${it.groupValues[2]}" }
    Regex("^(https://[^/]*mzstatic\\.com/.*/)\\d+x\\d+(bb|ac|cc|sr)\\.(jpg|png)$").find(url)?.let { return "${it.groupValues[1]}${px}x${px}${it.groupValues[2]}.${it.groupValues[3]}" }   // Apple Music (bb|ac|cc|sr)
    if (url.contains("dzcdn.net") && url.contains("1000x1000")) {
        val d = when { px <= 250 -> 250; px <= 500 -> 500; else -> 1000 }
        return url.replace("1000x1000", "${d}x$d")
    }
    return url
}

private val coverColors = HashMap<String, Color>()

/** Color vivo y dominante de una carátula (media ponderada por saturación de una miniatura de 24 px); null mientras carga. */
@Composable
fun rememberCoverColor(url: String?): Color? {
    val ctx = androidx.compose.ui.platform.LocalContext.current
    var c by remember(url) { mutableStateOf(url?.let { coverColors[it] }) }
    LaunchedEffect(url) {
        if (url.isNullOrEmpty() || c != null) return@LaunchedEffect
        val bmp = (coil.Coil.imageLoader(ctx).execute(coil.request.ImageRequest.Builder(ctx).data(thumb(url, 100)).size(24).allowHardware(false).build()).drawable as? android.graphics.drawable.BitmapDrawable)?.bitmap ?: return@LaunchedEffect
        var r = 0.0; var g = 0.0; var b = 0.0; var w = 0.0
        val px = IntArray(bmp.width * bmp.height).also { bmp.getPixels(it, 0, bmp.width, 0, 0, bmp.width, bmp.height) }
        val hsv = FloatArray(3)
        for (p in px) {
            android.graphics.Color.colorToHSV(p, hsv)
            val k = (hsv[1] * hsv[2]).toDouble() + .02
            r += android.graphics.Color.red(p) * k; g += android.graphics.Color.green(p) * k; b += android.graphics.Color.blue(p) * k; w += k
        }
        android.graphics.Color.colorToHSV(android.graphics.Color.rgb((r / w).toInt(), (g / w).toInt(), (b / w).toInt()), hsv)
        val out = Color.hsv(hsv[0], hsv[1].coerceIn(.35f, .85f), hsv[2].coerceIn(.45f, .8f))
        coverColors[url] = out; c = out
    }
    return c
}

private val EXPLICIT = Regex("""\s*[\[(]\s*explicit\s*[\])]""", RegexOption.IGNORE_CASE)
/** Quita «[Explicit]» / «(Explicit)» del título; el segundo valor indica si lo llevaba. */
fun splitExplicit(title: String): Pair<String, Boolean> { val c = EXPLICIT.replace(title, "").trim(); return c to (c != title.trim()) }

/** Distintivo «E» de contenido explícito. */
@Composable
fun ExplicitBadge(size: Dp = 15.dp) {
    Box(Modifier.size(size).clip(RoundedCornerShape(size / 5)).background(MaterialTheme.colorScheme.onSurface.copy(alpha = .55f)), Alignment.Center) {
        Text("E", color = MaterialTheme.colorScheme.background, fontSize = (size.value * .66f).sp, lineHeight = (size.value * .66f).sp, fontWeight = androidx.compose.ui.text.font.FontWeight.ExtraBold)
    }
}

/** Título con el distintivo «E» al final (en vez del texto «[Explicit]»); recorta el texto, nunca el icono. */
@Composable
fun ExplicitText(
    text: String, modifier: Modifier = Modifier, style: androidx.compose.ui.text.TextStyle = LocalTextStyle.current, color: Color = Color.Unspecified,
    maxLines: Int = 1, upper: Boolean = false, center: Boolean = false, badge: Dp = 15.dp,
    fontSize: androidx.compose.ui.unit.TextUnit = androidx.compose.ui.unit.TextUnit.Unspecified, fontWeight: androidx.compose.ui.text.font.FontWeight? = null,
) {
    val (clean, explicit) = remember(text) { splitExplicit(text) }
    val shown = if (upper) clean.uppercase() else clean
    val align = if (center) TextAlign.Center else null
    if (!explicit) { Text(shown, modifier, color, fontSize, fontWeight = fontWeight, maxLines = maxLines, overflow = TextOverflow.Ellipsis, textAlign = align, style = style); return }
    Row(modifier, if (center) Arrangement.Center else Arrangement.Start, Alignment.CenterVertically) {
        Text(shown, Modifier.weight(1f, fill = false), color, fontSize, fontWeight = fontWeight, maxLines = maxLines, overflow = TextOverflow.Ellipsis, textAlign = align, style = style)
        Spacer(Modifier.width(6.dp)); ExplicitBadge(badge)
    }
}

@Composable
fun Cover(url: String?, seed: String, modifier: Modifier = Modifier, round: Boolean = false, radius: Dp = 12.dp, px: Int = 300, align: Alignment = Alignment.Center) {
    val shape = if (round) CircleShape else RoundedCornerShape(radius)
    val brush = remember(seed) { seedColors(seed) }
    Box(modifier.clip(shape).background(brush)) {
        if (!url.isNullOrEmpty()) AsyncImage(thumb(url, px), null, Modifier.matchParentSize(), contentScale = ContentScale.Crop, alignment = align)
    }
}

@Composable
fun Card(title: String, sub: String, url: String?, seed: String, round: Boolean = false, onClick: () -> Unit) {
    Column(
        Modifier.width(172.dp).clip(RoundedCornerShape(24.dp)).clickable(onClick = onClick).padding(8.dp),
        horizontalAlignment = if (round) Alignment.CenterHorizontally else Alignment.Start,
    ) {
        Cover(url, seed, Modifier.size(156.dp).shadow(10.dp, if (round) CircleShape else RoundedCornerShape(20.dp)), round, radius = 20.dp, px = 500)
        Spacer(Modifier.height(10.dp))
        ExplicitText(title, style = MaterialTheme.typography.titleSmall, center = round)
        Text(sub, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
fun Shelf(title: String, content: @Composable () -> Unit) {
    Column(Modifier.padding(top = 24.dp)) {
        Text(title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 20.dp, end = 16.dp, top = 4.dp, bottom = 8.dp))
        content()
    }
}

// [onOpen] recibe lo abierto como entrada de historial (la búsqueda lo guarda; el resto de pantallas lo ignoran)
@Composable fun AlbumRow(items: List<Album>, app: AppState, onOpen: (RecentItem) -> Unit = {}) = LazyRow(contentPadding = PaddingValues(horizontal = 12.dp)) {
    items(items, key = { it.id.ifEmpty { it.title } }) { a -> Card(a.title, (if (a.year > 0) "${a.year} · " else "") + a.artist, a.coverUrl, a.id) {
        onOpen(RecentItem("album", a.id, a.title, listOf("Álbum", a.artist).filter { it.isNotBlank() }.joinToString(" · "), a.coverUrl))
        app.push(Screen.Album(a.id))
    } }
}
@Composable fun ArtistRow(items: List<ArtistInfo>, app: AppState, onOpen: (RecentItem) -> Unit = {}) = LazyRow(contentPadding = PaddingValues(horizontal = 12.dp)) {
    items(items, key = { it.id.ifEmpty { it.name } }) { a -> Card(a.name, "Artista", a.imageUrl, a.id.ifEmpty { a.name }, round = true) {
        onOpen(RecentItem("artist", a.id, a.name, "Artista", a.imageUrl))
        app.openArtist(a.id, a.name)
    } }
}
@Composable fun PlaylistRow(items: List<PlaylistInfo>, app: AppState, onOpen: (RecentItem) -> Unit = {}) = LazyRow(contentPadding = PaddingValues(horizontal = 12.dp)) {
    items(items, key = { it.id.ifEmpty { it.title } }) { p -> Card(p.title, p.countText(), p.coverUrl, p.id) {
        onOpen(p.asRecent()); app.push(Screen.Playlist(p.id, p.title))
    } }
}
fun PlaylistInfo.countText() = when (trackCount) { 0 -> "Playlist"; 1 -> "1 canción"; else -> "$trackCount canciones" }
fun PlaylistInfo.asRecent() = RecentItem("playlist", id, title, "Playlist", coverUrl)

fun fmtTime(ms: Long): String { if (ms <= 0) return "0:00"; val s = ms / 1000; return "${s / 60}:${(s % 60).toString().padStart(2, '0')}" }

@Composable
fun TrackRow(
    t: Track, index: Int?, app: AppState, onClick: () -> Unit, showCover: Boolean = true,
    removeFrom: String? = null,
) {
    val playing = app.player.current?.id == t.id
    val liked = app.isLiked(t.id)
    var menu by remember { mutableStateOf(false) }
    var pick by remember { mutableStateOf(false) }
    val hl by androidx.compose.animation.animateColorAsState(if (playing) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent, label = "playing")
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 2.dp).clip(RoundedCornerShape(20.dp)).background(hl).clickable(onClick = onClick).padding(horizontal = 10.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        if (index != null) Box(Modifier.width(32.dp), Alignment.CenterStart) {
            if (playing) EqBars(app.player.isPlaying, MaterialTheme.colorScheme.primary)
            else Text("${index + 1}", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
        }
        if (showCover) { Cover(t.coverUrl, t.id, Modifier.size(52.dp), radius = 12.dp, px = 300); Spacer(Modifier.width(14.dp)) }
        Column(Modifier.weight(1f)) {
            ExplicitText(t.title, style = MaterialTheme.typography.bodyLarge, color = if (playing) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
            Text(t.artist, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        IconButton({ app.toggleLike(t) }) { Icon(if (liked) Icons.Filled.Favorite else Icons.Outlined.FavoriteBorder, "Me gusta", tint = if (liked) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant) }
        Box {
            IconButton({ menu = true }) { Icon(Icons.Filled.MoreVert, "Más", tint = MaterialTheme.colorScheme.onSurfaceVariant) }
            DuoMenu(menu, { menu = false }) {
                DuoMenuItem("Reproducir a continuación", Icons.AutoMirrored.Filled.PlaylistPlay) { menu = false; app.player.addNext(t); app.message = "Se reproducirá a continuación" }
                if (app.api.personalizationAvailable) DuoMenuItem("Crear radio de esta canción", Icons.Filled.Radio) { menu = false; app.player.startRadio(t); app.message = "Preparando radio…" }
                if (app.api.session.profile.djLua == true) DuoMenuItem("Pídeselo a DJ Lua", Icons.Filled.AutoAwesome) { menu = false; LuaFeed.seed = t; app.push(Screen.DjLua) }
                DuoMenuItem("Añadir a la cola", Icons.AutoMirrored.Filled.QueueMusic) { menu = false; app.player.addToQueue(t); app.message = "Añadida a la cola" }
                DuoMenuItem("Añadir a playlist", Icons.AutoMirrored.Filled.PlaylistAdd) { menu = false; pick = true }
                if (app.canDownload(t)) DuoMenuItem("Descargar", Icons.Filled.Download) {
                    menu = false; app.download(listOf(t))
                }
                HorizontalDivider(Modifier.padding(vertical = 4.dp, horizontal = 12.dp), color = MaterialTheme.colorScheme.outlineVariant)
                DuoMenuItem("Ir al álbum", Icons.Filled.Album) { menu = false; app.openAlbum(t) }
                DuoMenuItem("Ir al artista", Icons.Filled.Person) { menu = false; app.openArtist(t.mainArtistId, t.artist, t) }
                if (removeFrom != null) DuoMenuItem("Quitar de esta playlist", Icons.Filled.RemoveCircleOutline, MaterialTheme.colorScheme.error) { menu = false; app.removeFromLocal(removeFrom, t) }
            }
        }
    }
    if (pick) PlaylistPicker(app, t) { pick = false }
}

/** Menú contextual con la estética de la app: esquinas muy redondeadas, fondo de superficie e iconos. */
@Composable
fun DuoMenu(expanded: Boolean, onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) =
    DropdownMenu(expanded, onDismiss, shape = RoundedCornerShape(20.dp), containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
        shadowElevation = 8.dp, modifier = Modifier.widthIn(min = 220.dp), content = content)

@Composable
fun DuoMenuItem(text: String, icon: ImageVector, tint: Color = Color.Unspecified, onClick: () -> Unit) =
    DropdownMenuItem({ Text(text, style = MaterialTheme.typography.bodyLarge) }, onClick,
        Modifier.padding(horizontal = 6.dp).clip(RoundedCornerShape(12.dp)),
        leadingIcon = { Icon(icon, null) },
        colors = MenuDefaults.itemColors(
            textColor = if (tint == Color.Unspecified) MaterialTheme.colorScheme.onSurface else tint,
            leadingIconColor = if (tint == Color.Unspecified) MaterialTheme.colorScheme.onSurfaceVariant else tint))

/** Hoja inferior para elegir playlist: la canción arriba, «Nueva playlist» y las playlists con su carátula y número de canciones. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PlaylistPicker(app: AppState, t: Track, onDismiss: () -> Unit) {
    var creating by remember { mutableStateOf(false) }
    if (creating) { NameDialog("Nueva playlist", { onDismiss() }) { n -> app.createPlaylist(n, t); onDismiss() }; return }
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    // Cierra la hoja con su animación y después actúa
    fun close(then: () -> Unit) { scope.launch { sheet.hide() }.invokeOnCompletion { then() } }
    ModalBottomSheet(onDismiss, sheetState = sheet, containerColor = MaterialTheme.colorScheme.surface) {
        Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Cover(t.coverUrl, t.id, Modifier.size(52.dp), radius = 10.dp)
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text("Añadir a playlist", style = MaterialTheme.typography.titleMedium)
                Text(listOf(t.title, t.artist).filter { it.isNotBlank() }.joinToString(" · "), style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        HorizontalDivider(Modifier.padding(horizontal = 20.dp), color = MaterialTheme.colorScheme.outlineVariant)
        LazyColumn(Modifier.fillMaxWidth(), contentPadding = PaddingValues(top = 8.dp, bottom = 24.dp)) {
            item {
                PickerRow("Nueva playlist", null, { close { creating = true } }) {
                    Box(Modifier.size(52.dp).clip(RoundedCornerShape(14.dp)).background(MaterialTheme.colorScheme.primaryContainer), Alignment.Center) {
                        Icon(Icons.Filled.Add, null, tint = MaterialTheme.colorScheme.onPrimaryContainer, modifier = Modifier.size(28.dp))
                    }
                }
            }
            items(app.playlists, key = { it.id }) { p ->
                PickerRow(p.name, if (p.trackCount == 1) "1 canción" else "${p.trackCount} canciones", { close { app.addToPlaylist(p.id, t); onDismiss() } }) {
                    Cover(p.coverUrl, p.id, Modifier.size(52.dp), radius = 10.dp)
                }
            }
            if (app.playlists.isEmpty()) item {
                Text("Aún no tienes playlists. Crea una y la canción se añadirá a ella.", Modifier.padding(horizontal = 20.dp, vertical = 12.dp),
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

@Composable
private fun PickerRow(title: String, sub: String?, onClick: () -> Unit, leading: @Composable () -> Unit) =
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp).clip(RoundedCornerShape(14.dp)).clickable(onClick = onClick).padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically) {
        leading()
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (sub != null) Text(sub, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }

@Composable
fun NameDialog(title: String, onDismiss: () -> Unit, initial: String = "", onOk: (String) -> Unit) {
    var v by remember { mutableStateOf(initial) }
    AlertDialog(onDismissRequest = onDismiss, title = { Text(title) },
        text = { OutlinedTextField(v, { v = it }, singleLine = true, label = { Text("Nombre") }) },
        confirmButton = { TextButton({ if (v.isNotBlank()) onOk(v) }) { Text(if (initial.isEmpty()) "Crear" else "Guardar") } },
        dismissButton = { TextButton(onDismiss) { Text("Cancelar") } })
}

@Composable
fun Hero(kind: String, title: String, sub: String, url: String?, seed: String, round: Boolean = false, motion: Motion? = null, link: String = "", onLink: () -> Unit = {}) {
    val ctx = androidx.compose.ui.platform.LocalContext.current
    val tint = rememberCoverColor(url)
    val base = MaterialTheme.colorScheme.background
    val wash = androidx.compose.animation.animateColorAsState(tint?.copy(alpha = if (base.luminance() > .5f) .85f else .9f) ?: Color.Transparent, tween(600), label = "wash").value
    Column(Modifier.fillMaxWidth().background(Brush.verticalGradient(0f to wash, .6f to wash.copy(alpha = wash.alpha * .45f), 1f to Color.Transparent)).statusBarsPadding().padding(16.dp).padding(top = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        // Carátula animada del álbum (vídeo cuadrado en bucle) si la tiene y el ajuste/red/batería lo permiten
        val sq = motion?.takeIf { it.square.isNotEmpty() && motionAllowed(ctx) }
        if (sq != null) MotionVideo(sq.square, sq.squarePoster.ifEmpty { url }, true, Modifier.size(240.dp).shadow(24.dp, RoundedCornerShape(28.dp)).clip(RoundedCornerShape(28.dp)))
        else Cover(url, seed, Modifier.size(240.dp).shadow(24.dp, if (round) CircleShape else RoundedCornerShape(28.dp)), round, radius = 28.dp, px = 1200)
        Spacer(Modifier.height(16.dp))
        Text(kind.uppercase(), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        ExplicitText(title, style = MaterialTheme.typography.headlineSmall.copy(letterSpacing = 0.5.sp), upper = true, center = true, maxLines = 3, badge = 20.dp)
        // Enlace bajo el título (en los álbumes, el artista: lleva a su página)
        if (link.isNotEmpty()) Text(link, Modifier.clip(RoundedCornerShape(6.dp)).clickable(onClick = onLink).padding(horizontal = 6.dp, vertical = 2.dp),
            style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.primary, textAlign = TextAlign.Center)
        if (sub.isNotEmpty()) Text(sub, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
    }
}

@Composable
fun PlayActions(onPlay: () -> Unit, onShuffle: () -> Unit, onDownload: (() -> Unit)? = null, albumMenu: Boolean = false) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically) {
        FilledIconButton(onPlay, Modifier.size(64.dp)) { Icon(Icons.Filled.PlayArrow, "Reproducir", Modifier.size(36.dp)) }
        FilledTonalIconButton(onShuffle, Modifier.size(52.dp)) { Icon(Icons.Filled.Shuffle, "Aleatorio") }
        if (onDownload != null && albumMenu) Box {
            var menu by remember { mutableStateOf(false) }
            IconButton({ menu = true }) { Icon(Icons.Filled.MoreVert, "Más opciones del álbum") }
            DuoMenu(menu, { menu = false }) {
                DuoMenuItem("Reproducir", Icons.Filled.PlayArrow) { menu = false; onPlay() }
                DuoMenuItem("Aleatorio", Icons.Filled.Shuffle) { menu = false; onShuffle() }
                HorizontalDivider()
                DuoMenuItem("Descargar", Icons.Filled.Download) { menu = false; onDownload() }
            }
        } else if (onDownload != null) FilledTonalIconButton(onDownload, Modifier.size(52.dp)) { Icon(Icons.Filled.Download, "Descargar lista") }
    }
}

@Composable
fun Loading() = Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() }

@Composable
fun ErrorBox(msg: String, retry: () -> Unit) = Column(Modifier.fillMaxSize().padding(32.dp), Arrangement.Center, Alignment.CenterHorizontally) {
    Text("No se pudo cargar", style = MaterialTheme.typography.titleMedium)
    Text(msg, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
    Spacer(Modifier.height(12.dp)); FilledTonalButton(retry) { Text("Reintentar") }
}

/** Tres barras animadas para la canción que suena (quietas a media altura si está en pausa). */
@Composable
fun EqBars(playing: Boolean, color: Color) {
    val t = androidx.compose.animation.core.rememberInfiniteTransition(label = "eq")
    Row(Modifier.height(16.dp), horizontalArrangement = Arrangement.spacedBy(2.dp), verticalAlignment = Alignment.Bottom) {
        listOf(420, 560, 340).forEach { ms ->
            val h by t.animateFloat(.25f, 1f, androidx.compose.animation.core.infiniteRepeatable(androidx.compose.animation.core.tween(ms, easing = androidx.compose.animation.core.LinearEasing), androidx.compose.animation.core.RepeatMode.Reverse), label = "bar")
            Box(Modifier.width(3.dp).fillMaxHeight(if (playing) h else .5f).clip(RoundedCornerShape(2.dp)).background(color))
        }
    }
}

/** Cabecera de artista a sangre: foto que se funde con el fondo, nombre en grande y acciones (seguir / reproducir). */
@Composable
fun ArtistHero(name: String, sub: String, image: String?, following: Boolean, onFollow: () -> Unit, onPlay: () -> Unit, banner: String = "") {
    val base = MaterialTheme.colorScheme.background
    Box(Modifier.fillMaxWidth().height(420.dp)) {
        // Con banner (como la web), el fondo a sangre es el banner ancho; sin banner, la foto redonda/recorte
        if (banner.isNotEmpty()) Cover(banner, name, Modifier.matchParentSize(), radius = 0.dp, px = 1200)
        else Cover(image, name, Modifier.matchParentSize(), radius = 0.dp, px = 1200, align = androidx.compose.ui.BiasAlignment(0f, -.7f))   // en pantallas anchas el recorte conserva la cara
        Box(Modifier.matchParentSize().background(Brush.verticalGradient(0f to Color.Black.copy(.45f), .25f to Color.Transparent, .5f to Color.Black.copy(.15f), .85f to Color.Black.copy(.55f), 1f to base)))
        Column(Modifier.align(Alignment.BottomStart).padding(start = 20.dp, end = 20.dp, bottom = 12.dp)) {
            Text(name.uppercase(), style = MaterialTheme.typography.displaySmall.copy(fontSize = 44.sp, lineHeight = 48.sp, fontWeight = androidx.compose.ui.text.font.FontWeight.ExtraBold), color = Color.White, maxLines = 2)
            if (sub.isNotEmpty()) Text(sub, style = MaterialTheme.typography.bodyLarge, color = Color.White.copy(alpha = .8f))
            Row(Modifier.fillMaxWidth().padding(top = 14.dp), verticalAlignment = Alignment.CenterVertically) {
                OutlinedButton(onFollow, shape = CircleShape, colors = ButtonDefaults.outlinedButtonColors(contentColor = Color.White), border = androidx.compose.foundation.BorderStroke(1.5.dp, Color.White.copy(alpha = .8f))) { Text(if (following) "Siguiendo" else "Seguir", fontWeight = androidx.compose.ui.text.font.FontWeight.SemiBold) }
                Spacer(Modifier.weight(1f))
                FilledIconButton(onPlay, Modifier.size(60.dp)) { Icon(Icons.Filled.PlayArrow, "Reproducir", Modifier.size(34.dp)) }
            }
        }
    }
}

/** Pestañas de texto con subrayado de acento (Música / Álbumes). */
@Composable
fun TextTabs(items: List<String>, selected: Int, onSelect: (Int) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp)) {
        items.forEachIndexed { i, label ->
            Column(Modifier.clip(RoundedCornerShape(12.dp)).clickable { onSelect(i) }.padding(horizontal = 12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(label, Modifier.padding(vertical = 12.dp), style = MaterialTheme.typography.titleSmall, color = if (i == selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                Box(Modifier.height(3.dp).width(28.dp).clip(RoundedCornerShape(2.dp)).background(if (i == selected) MaterialTheme.colorScheme.primary else Color.Transparent))
            }
        }
    }
    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
}
