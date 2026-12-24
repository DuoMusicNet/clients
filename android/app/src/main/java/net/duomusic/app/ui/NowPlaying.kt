package net.duomusic.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.ui.graphics.luminance
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.zIndex
import androidx.compose.ui.text.style.TextAlign
import kotlin.math.roundToInt
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import kotlinx.coroutines.launch
import androidx.compose.foundation.clickable
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.background
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.material.icons.automirrored.filled.QueueMusic
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import net.duomusic.app.R
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.common.Player
import kotlinx.coroutines.delay
import kotlinx.coroutines.withTimeoutOrNull
import net.duomusic.app.data.LyricLine
import net.duomusic.app.data.LyricWord
import net.duomusic.app.data.Lyrics
import androidx.compose.ui.graphics.Color

/** Contenido de la píldora (el reproductor recogido): carátula, título, pausa y siguiente. Tocarla lo abre. */
@Composable
private fun MiniBar(app: AppState, t: net.duomusic.app.data.Track, modifier: Modifier, onOpen: () -> Unit) {
    val p = app.player
    Column(modifier.background(MaterialTheme.colorScheme.surfaceContainerHigh).clickable(onClick = onOpen)) {
        Row(Modifier.weight(1f).padding(start = 8.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Cover(t.coverUrl, t.id, Modifier.size(46.dp), radius = 8.dp, px = 300)
            Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                ExplicitText(t.title, fontWeight = FontWeight.SemiBold, badge = 14.dp)
                Text(t.artist, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (net.duomusic.app.player.ConnectOutput.targets.isNotEmpty())
                IconButton({ net.duomusic.app.player.ConnectOutput.visible = true }) { Icon(Icons.Filled.Devices, "Dispositivos conectados") }
            IconButton(p::toggle) { Icon(if (p.isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow, "Reproducir/Pausar", Modifier.size(30.dp)) }
            IconButton(p::next) { Icon(Icons.Filled.SkipNext, "Siguiente", Modifier.size(30.dp)) }
        }
        MiniProgress(p, t.id)
    }
}

/** Recorte del reproductor: de pantalla completa (f = 0) a la píldora (f = 1), con esquinas cada vez más redondas. */
private class MorphShape(val l: Float, val r: Float, val b: Float, val radius: Float) : androidx.compose.ui.graphics.Shape {
    override fun createOutline(size: androidx.compose.ui.geometry.Size, layoutDirection: androidx.compose.ui.unit.LayoutDirection, density: androidx.compose.ui.unit.Density) =
        androidx.compose.ui.graphics.Outline.Rounded(androidx.compose.ui.geometry.RoundRect(l, 0f, r, b, androidx.compose.ui.geometry.CornerRadius(radius)))
}

/** Barra de progreso del mini reproductor: solo ella se recompone al avanzar. */
@Composable
private fun MiniProgress(p: net.duomusic.app.player.PlayerController, id: String) {
    var frac by remember(id) { mutableFloatStateOf(0f) }
    LaunchedEffect(id) { while (true) { val d = p.duration; frac = if (d > 0) (p.position.toFloat() / d).coerceIn(0f, 1f) else 0f; delay(500) } }
    LinearProgressIndicator({ frac }, Modifier.fillMaxWidth().height(2.dp), color = MaterialTheme.colorScheme.primary, trackColor = androidx.compose.ui.graphics.Color.Transparent)
}

private enum class NpTab { Cover, Lyrics, Queue }

@Composable
fun NowPlayingScreen(app: AppState) {
    val p = app.player
    val scope = rememberCoroutineScope()
    // Atrás predictivo: el reproductor se va recogiendo hacia la píldora mientras se desliza desde el borde
    androidx.activity.compose.PredictiveBackHandler(app.nowPlaying) { events ->
        try {
            events.collect { e -> app.np.snapTo(e.progress * .5f) }
            app.settle(scope, open = false)
        } catch (e: kotlin.coroutines.cancellation.CancellationException) {
            app.settle(scope, open = true); throw e
        }
    }
    val t = p.current
    // Precalienta los ids del artista/álbum en cuanto suena: abrir su ficha será inmediato (como iOS)
    LaunchedEffect(t?.id, t?.artistId) {
        if (t != null) {
            withTimeoutOrNull(10_000) { while (!p.isPlaying) delay(250) }
            app.prefetchIds(t)
        }
    }
    var tab by remember { mutableStateOf(NpTab.Cover) }
    var pos by remember { mutableLongStateOf(0L) }
    var dur by remember { mutableLongStateOf(0L) }
    var drag by remember { mutableStateOf<Float?>(null) }
    var info by remember { mutableStateOf<net.duomusic.app.player.Playback.StreamInfo?>(null) }
    // La letra se carga aquí (y no en la vista) para que el diseño sepa si hay letra o no
    var lyrics by remember(t?.id) { mutableStateOf<Lyrics?>(null) }
    var lyricsDone by remember(t?.id) { mutableStateOf(false) }
    LaunchedEffect(t?.id, app.nowPlaying) {
        if (t != null && app.nowPlaying && !lyricsDone) {
            withTimeoutOrNull(10_000) { while (!p.isPlaying && tab != NpTab.Lyrics) delay(250) }
            lyrics = try { app.api.lyrics(t, (p.duration.takeIf { it > 0 } ?: (t.duration * 1000).toLong()) / 1000) } catch (e: Exception) { null }
            lyricsDone = true
        }
    }
    // Carátula animada (loop HLS): solo si el ajuste, la red y el ahorro de batería lo permiten
    val ctx = androidx.compose.ui.platform.LocalContext.current
    // Reutiliza los datos del álbum, pero cada pista espera a tener colchón de audio.
    val motionKey = t?.let { it.albumId.ifEmpty { it.id } }
    var motionReady by remember(t?.id) { mutableStateOf(false) }
    LaunchedEffect(t?.id) {
        if (t == null) return@LaunchedEffect
        withTimeoutOrNull(10_000) {
            while (!p.isPlaying || p.bufferedMs < 10_000L) delay(250)
        }
        motionReady = true
    }
    val allowed = motionReady && motionAllowed(ctx)
    var albumMotion by remember(motionKey) { mutableStateOf<net.duomusic.app.data.Motion?>(null) }
    var trackMotion by remember(t?.id) { mutableStateOf<net.duomusic.app.data.Motion?>(null) }
    val embedded = if (allowed) t?.motion?.takeUnless { it.isEmpty } else null
    val motion = if (allowed) embedded ?: albumMotion ?: trackMotion else null
    // Loop: el que trae la pista → el de su álbum (ficha en caché de disco) → /tracks/{id}/motion, que no encuentra todos
    LaunchedEffect(motionKey, t?.id, allowed, embedded) {
        if (t != null && allowed && embedded == null && albumMotion == null) {
            albumMotion = t.albumId.takeIf { it.isNotEmpty() }
                ?.let {
                    try { app.api.album(it).motion }
                    catch (e: kotlinx.coroutines.CancellationException) { throw e }
                    catch (_: Exception) { null }
                }?.takeUnless { it.isEmpty }
            if (albumMotion == null) trackMotion = app.api.trackMotion(t.id)
        }
    }
    LaunchedEffect(t?.id) { while (true) { if (app.np.value < 1f) { pos = p.position; dur = p.duration; info = t?.let { net.duomusic.app.player.Playback.info[it.id] } }; delay(300) } }

    // ---- navegación por gestos: izquierda = letra, arriba = cola, derecha/abajo = volver ----
    val cfg = androidx.compose.ui.platform.LocalConfiguration.current
    val density = androidx.compose.ui.platform.LocalDensity.current
    val th = with(density) { 48.dp.toPx() }
    val wideScreen = cfg.screenWidthDp > cfg.screenHeightDp && cfg.screenWidthDp >= 560
    val canvasCapable = !wideScreen && cfg.screenWidthDp < 600 && cfg.screenWidthDp <= cfg.screenHeightDp   // lienzo 3:4 solo en vertical de móvil
    val hasLyrics = !(lyricsDone && lyrics?.lines.isNullOrEmpty())          // sin letra no hay página de letra
    val order = remember(hasLyrics) { listOfNotNull(NpTab.Cover, NpTab.Lyrics.takeIf { hasLyrics }, NpTab.Queue) }
    val shownTab = if (tab == NpTab.Cover && wideScreen && hasLyrics) NpTab.Lyrics else tab
    LaunchedEffect(hasLyrics) { if (!hasLyrics && tab == NpTab.Lyrics) tab = NpTab.Cover }
    fun go(delta: Int) { tab = order[(order.indexOf(tab).coerceAtLeast(0) + delta).coerceIn(0, order.lastIndex)] }
    var dx by remember { mutableFloatStateOf(0f) }
    var dyCover by remember { mutableFloatStateOf(0f) }
    var pull by remember { mutableFloatStateOf(0f) }
    // Horizontal / tablet: letra y cola son listas; al tirar hacia abajo estando arriba del todo se vuelve a la carátula
    val pullBack = remember {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset { if (available.y < 0) pull = 0f; return Offset.Zero }
            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (wideScreen && tab != NpTab.Cover && available.y > 0 && source == NestedScrollSource.UserInput) { pull += available.y; if (pull > th * 2.5f) { pull = 0f; tab = NpTab.Cover } }
                return Offset.Zero
            }
        }
    }

    // Vertical de móvil: dos progresos que siguen al dedo. lyricsP: 0 = carátula, 1 = letra (desliza en horizontal).
    // queueP: 0 = oculta, 1 = cola a pantalla completa (sube desde abajo).
    val lyricsP = remember { Animatable(0f) }
    val queueP = remember { Animatable(0f) }
    // Duraciones del sistema: la letra (desplazamiento corto) en «short», la cola (pantalla completa) en «medium»
    val pageSpring = androidx.compose.animation.core.spring<Float>(dampingRatio = 1f, stiffness = SysAnim.stiffness(SysAnim.short))
    val queueSpring = androidx.compose.animation.core.spring<Float>(dampingRatio = 1f, stiffness = SysAnim.stiffness(SysAnim.medium))
    // UNDISPATCHED: el valor se aplica al instante, así varios eventos seguidos del dedo no pierden desplazamiento
    fun drive(a: Animatable<Float, *>, delta: Float) { scope.launch(start = kotlinx.coroutines.CoroutineStart.UNDISPATCHED) { a.snapTo((a.value + delta).coerceIn(0f, 1f)) } }
    fun settleLyrics(v: Float) {
        val target = when { v < -900f -> 1f; v > 900f -> 0f; lyricsP.value > .5f -> 1f; else -> 0f }
        if (queueP.value == 0f) tab = if (target == 1f) NpTab.Lyrics else NpTab.Cover
        scope.launch { lyricsP.animateTo(target, pageSpring) }
    }
    fun settleQueue(v: Float) {
        val target = when { v < -900f -> 1f; v > 900f -> 0f; queueP.value > .5f -> 1f; else -> 0f }
        tab = if (target == 1f) NpTab.Queue else if (lyricsP.value > .5f) NpTab.Lyrics else NpTab.Cover
        scope.launch { queueP.animateTo(target, queueSpring) }
    }
    val showLyrics by remember { derivedStateOf { lyricsP.value > 0f } }
    val showQueue by remember { derivedStateOf { queueP.value > 0f } }
    BackHandler(showQueue) { settleQueue(1000f) }
    LaunchedEffect(hasLyrics) { if (!hasLyrics && lyricsP.value > 0f) lyricsP.animateTo(0f, pageSpring) }
    // Al cerrar el reproductor se vuelve a la carátula
    LaunchedEffect(app.nowPlaying) { if (!app.nowPlaying && app.np.value >= 1f) { tab = NpTab.Cover; lyricsP.snapTo(0f); queueP.snapTo(0f) } }
    val queueConn = remember {
        object : NestedScrollConnection {
            // Subir con la cola a medio abrir: primero termina de subir, luego scroll de la lista
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                if (available.y < 0 && queueP.value < 1f) { drive(queueP, -available.y / app.screenH); return Offset(0f, available.y) }
                return Offset.Zero
            }
            // Lista arriba del todo y se sigue tirando hacia abajo: la cola baja con el dedo
            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (available.y > 0 && source == NestedScrollSource.UserInput) { drive(queueP, -available.y / app.screenH); return Offset(0f, available.y) }
                return Offset.Zero
            }
            override suspend fun onPreFling(available: androidx.compose.ui.unit.Velocity): androidx.compose.ui.unit.Velocity {
                if (queueP.value in 0.001f..0.999f) { settleQueue(available.y); return available }
                return androidx.compose.ui.unit.Velocity.Zero
            }
        }
    }

    // Barra de estado: iconos claros sobre fondo oscuro (lienzo animado o cola abierta), también en modo claro
    val view = androidx.compose.ui.platform.LocalView.current
    val systemDark = androidx.compose.foundation.isSystemInDarkTheme()
    val darkTop = app.nowPlaying
    DisposableEffect(darkTop, systemDark) {
        val win = (view.context as? android.app.Activity)?.window
        if (win != null) androidx.core.view.WindowCompat.getInsetsController(win, view).isAppearanceLightStatusBars = !darkTop && !systemDark
        onDispose { }
    }

    // ---- piezas reutilizables por los tres diseños ----
    @Composable fun TopBar() {
        Box(Modifier.fillMaxWidth(), Alignment.Center) {
            IconButton({ app.settle(scope, open = false) }, Modifier.align(Alignment.CenterStart)) { Icon(Icons.Filled.KeyboardArrowDown, "Cerrar", Modifier.size(32.dp)) }
            // Página de origen (iOS 2.6): tocarla abre de dónde viene la reproducción y cierra el reproductor
            val o = p.origin
            if (o != null) {
                val scr = when (o.kind) {
                    "album" -> Screen.Album(o.id)
                    "artist" -> Screen.Artist(o.id)
                    "playlist", "ai" -> Screen.Playlist(o.id, o.title)
                    "lua" -> Screen.LuaMixScreen(o.id)
                    "local", "liked" -> Screen.Local(o.id)
                    else -> null
                }
                Surface(shape = CircleShape, color = MaterialTheme.colorScheme.onSurface.copy(alpha = .10f),
                    modifier = Modifier.clip(CircleShape).clickable {
                        if (scr != null && app.stack.lastOrNull() != scr) app.push(scr) else app.settle(scope, open = false)
                    }) {
                    Row(Modifier.padding(horizontal = 12.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(when (o.kind) {
                            "album" -> Icons.Filled.Album
                            "artist" -> Icons.Filled.Person
                            "liked" -> Icons.Filled.Favorite
                            "ai" -> Icons.Filled.AutoAwesome
                            else -> Icons.AutoMirrored.Filled.QueueMusic
                        }, null, Modifier.size(15.dp))
                        Spacer(Modifier.width(7.dp))
                        Text(o.title, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.widthIn(max = 190.dp))
                    }
                }
            }
        }
    }
    @Composable fun TitleRow() {
        if (t == null) return
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                ExplicitText(t.title, fontSize = 22.sp, fontWeight = FontWeight.ExtraBold, badge = 18.dp)
                Text(t.artist, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.clickable { app.openArtist(t.mainArtistId, t.artist, t) })
            }
            IconButton({ app.toggleLike(t) }) { Icon(if (app.isLiked(t.id)) Icons.Filled.Favorite else Icons.Outlined.FavoriteBorder, "Me gusta", tint = if (app.isLiked(t.id)) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant) }
            // Ir al artista (uno por artista si la pista tiene varios) y al álbum; al navegar el reproductor se pliega en el mini
            var menu by remember { mutableStateOf(false) }
            val artists = t.artists.filter { it.name.isNotBlank() }
            Box {
                IconButton({ menu = true }) { Icon(Icons.Filled.MoreVert, "Más", tint = MaterialTheme.colorScheme.onSurfaceVariant) }
                DuoMenu(menu, { menu = false }) {
                    if (app.api.personalizationAvailable) DuoMenuItem("Crear radio de esta canción", Icons.Filled.Radio) { menu = false; app.player.startRadio(t); app.message = "Preparando radio…" }
                    if (app.api.session.profile.djLua == true) DuoMenuItem("Pídeselo a DJ Lua", Icons.Filled.AutoAwesome) { menu = false; LuaFeed.seed = t; app.push(Screen.DjLua) }
                    if (artists.size > 1) artists.forEach { a ->
                        DuoMenuItem("Ir a ${a.name}", Icons.Filled.Person) { menu = false; app.openArtist(a.id, a.name, t) }
                    } else DuoMenuItem("Ir al artista", Icons.Filled.Person) { menu = false; app.openArtist(t.mainArtistId, t.artist, t) }
                    DuoMenuItem("Ir al álbum", Icons.Filled.Album) { menu = false; app.openAlbum(t) }
                }
            }
        }
    }
    @Composable fun Seek(logoInline: Boolean = false) {
        // Espacio reservado: la etiqueta de calidad aparece con un fundido sin desplazar el título ni los controles
        Box(Modifier.fillMaxWidth().height(28.dp), Alignment.Center) {
            androidx.compose.animation.AnimatedVisibility(info != null, enter = androidx.compose.animation.fadeIn(), exit = androidx.compose.animation.fadeOut()) {
                info?.let { QualityBadges(it, showLogo = logoInline && it.atmos) }
            }
        }
        Slider(drag ?: (if (dur > 0) pos.toFloat() / dur else 0f), { drag = it }, onValueChangeFinished = { drag?.let { p.seekTo((it * dur).toLong()) }; drag = null },
            colors = SliderDefaults.colors(thumbColor = MaterialTheme.colorScheme.onSurface, activeTrackColor = MaterialTheme.colorScheme.onSurface,
                inactiveTrackColor = MaterialTheme.colorScheme.onSurface.copy(alpha = .22f), activeTickColor = Color.Transparent, inactiveTickColor = Color.Transparent))
        Row(Modifier.fillMaxWidth()) {
            Text(fmtTime(drag?.let { (it * dur).toLong() } ?: pos), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.weight(1f)); Text(fmtTime(dur), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
    @Composable fun Transport() {
        Row(Modifier.fillMaxWidth().padding(vertical = 12.dp), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            IconButton(p::toggleShuffle) { Icon(Icons.Filled.Shuffle, "Aleatorio", tint = MaterialTheme.colorScheme.onSurface.copy(alpha = if (p.shuffle) 1f else .45f)) }
            IconButton(p::previous, Modifier.size(56.dp)) { Icon(Icons.Filled.SkipPrevious, "Anterior", Modifier.size(36.dp)) }
            FilledIconButton(p::toggle, Modifier.size(72.dp), shape = androidx.compose.foundation.shape.RoundedCornerShape(if (p.isPlaying) 24.dp else 36.dp), colors = IconButtonDefaults.filledIconButtonColors(containerColor = MaterialTheme.colorScheme.onSurface, contentColor = MaterialTheme.colorScheme.background)) {
                Icon(if (p.isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow, "Reproducir/Pausar", Modifier.size(38.dp))
            }
            IconButton(p::next, Modifier.size(56.dp)) { Icon(Icons.Filled.SkipNext, "Siguiente", Modifier.size(36.dp)) }
            IconButton(p::cycleRepeat) {
                Icon(if (p.repeat == Player.REPEAT_MODE_ONE) Icons.Filled.RepeatOne else Icons.Filled.Repeat, "Repetir",
                    tint = MaterialTheme.colorScheme.onSurface.copy(alpha = if (p.repeat != Player.REPEAT_MODE_OFF) 1f else .45f))
            }
        }
    }
    // La carátula es un cuadrado cuyo lado es el menor entre el ancho y el alto libres (nunca se sale del área);
    // el logo de Dolby Atmos va centrado debajo con una pequeña separación.
    @Composable fun CoverWithLogo(modifier: Modifier = Modifier) {
        BoxWithConstraints(modifier, contentAlignment = Alignment.Center) {
            val atmos = info?.atmos == true
            // Hueco del logo siempre reservado: la carátula no cambia de tamaño al pasar de una pista con Atmos a otra sin él
            val side = minOf(maxWidth, maxHeight - 34.dp).coerceAtLeast(0.dp)
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                val sq = motion?.takeIf { it.square.isNotEmpty() && !(it.tall.isNotEmpty() && canvasCapable) }   // con lienzo, el cuadrado no se usa
                if (sq != null) MotionVideo(sq.square, sq.squarePoster.ifEmpty { sq.tallPoster }.ifEmpty { null }, app.nowPlaying, Modifier.size(side).clip(androidx.compose.foundation.shape.RoundedCornerShape(12.dp)))
                else Cover(t?.coverUrlHi?.ifEmpty { null } ?: t?.coverUrl, t?.id ?: "", Modifier.size(side), radius = 12.dp, px = if (t?.coverUrlHi.isNullOrEmpty()) 0 else 1400)
                Spacer(Modifier.height(14.dp))
                val logoAlpha by animateFloatAsState(if (atmos) 1f else 0f, tween(300), label = "dolby")
                SpatialLabel(Modifier.height(12.dp).graphicsLayer { alpha = logoAlpha })
            }
        }
    }
    @Composable fun Pane(which: NpTab) {
        when (which) {
            NpTab.Queue -> QueueView(app)
            else -> LyricsView(lyrics, lyricsDone, pos, { p.position }) { ms -> p.seekTo(ms) }
        }
    }

    val surfaceColor = MaterialTheme.colorScheme.background
    Surface(
        Modifier.fillMaxSize()
            // f = 0 abierto, 1 recogido: el borde superior baja hasta la píldora y el recorte se estrecha a su tamaño
            .graphicsLayer {
                val f = app.np.value; val m = app.miniRect
                translationY = f * m.top
                shape = MorphShape(f * m.left, size.width - f * (size.width - m.right), size.height + f * (m.height - size.height), f * 16.dp.toPx())
                clip = true
                shadowElevation = f * 8.dp.toPx()
            }
            .nestedScroll(pullBack)
            // Horizontal. Móvil vertical: la letra desliza con el dedo. Tablet/horizontal: salto de página
            .draggable(
                rememberDraggableState { d -> if (wideScreen) dx += d else if (hasLyrics && queueP.value == 0f && app.np.value == 0f) drive(lyricsP, -d / cfg.screenWidthDp.dp.let { w -> with(density) { w.toPx() } }) },
                Orientation.Horizontal,
                onDragStarted = { dx = 0f },
                onDragStopped = { v -> if (wideScreen) { if (dx < -th || v < -900f) go(1) else if (dx > th || v > 900f) go(-1) } else if (hasLyrics && queueP.value == 0f && app.np.value == 0f) settleLyrics(v) },
            )
            // Vertical sobre la carátula/letra: abajo cierra el reproductor, arriba sube la cola
            .draggable(
                rememberDraggableState { dy ->
                    if (wideScreen) { dyCover += dy; app.dragBy(scope, dy) }
                    else if (queueP.value > 0f || (dy < 0 && app.np.value <= 0f)) drive(queueP, -dy / app.screenH)
                    else app.dragBy(scope, dy)
                }, Orientation.Vertical, enabled = wideScreen || tab != NpTab.Queue,
                onDragStarted = { dyCover = 0f },
                onDragStopped = { v ->
                    if (wideScreen) {
                        if ((v < -900f || dyCover < -th * 2) && app.np.value < 0.05f) { tab = NpTab.Queue; app.settle(scope, open = true) }
                        else app.release(scope, v)
                    } else if (queueP.value > 0f) settleQueue(v)
                    else app.release(scope, v)
                },
            ),
        color = surfaceColor,
    ) {
      BoxWithConstraints(Modifier.fillMaxSize()) {
        // Fondo de acento con el color de la carátula; al cambiar de canción pasa gradualmente de un color al siguiente.
        // Se desvanece al recoger el reproductor para que el mini reproductor quede neutro.
        val coverTint = rememberCoverColor(t?.coverUrl)
        var lastTint by remember { mutableStateOf<androidx.compose.ui.graphics.Color?>(null) }
        LaunchedEffect(coverTint) { if (coverTint != null) lastTint = coverTint }
        val accent by androidx.compose.animation.animateColorAsState(lastTint ?: surfaceColor, tween(1200), label = "accent")
        // El reproductor es siempre oscuro: carátula desenfocada de fondo (con fundido entre canciones), velo y un toque del color de acento
        val base = Dark.background
        val bgCover = t?.coverUrlHi?.ifEmpty { null } ?: t?.coverUrl
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = 1f - app.np.value }) {
            Box(Modifier.fillMaxSize().background(base))
            androidx.compose.animation.Crossfade(bgCover, animationSpec = tween(1200), label = "bgcover") { c ->
                if (!c.isNullOrEmpty()) coil.compose.AsyncImage(thumb(c, 200), null, Modifier.fillMaxSize().graphicsLayer {
                    scaleX = 1.4f; scaleY = 1.4f
                    if (android.os.Build.VERSION.SDK_INT >= 31) renderEffect = androidx.compose.ui.graphics.BlurEffect(90f, 90f, androidx.compose.ui.graphics.TileMode.Clamp)
                }, contentScale = androidx.compose.ui.layout.ContentScale.Crop, alpha = 1f)
            }
            Box(Modifier.fillMaxSize().background(androidx.compose.ui.graphics.Brush.verticalGradient(
                0f to androidx.compose.ui.graphics.lerp(base, accent, .35f).copy(alpha = .3f),
                .55f to base.copy(alpha = .3f),
                1f to base.copy(alpha = .88f))))
        }
        val canvasMotion = motion?.takeIf { it.tall.isNotEmpty() && canvasCapable }
        // Paso de carátula estática a lienzo animado: el fondo aparece con un fundido mientras la carátula crece y se desvanece
        val canvasIn = animateFloatAsState(if (canvasMotion != null) 1f else 0f, tween(SysAnim.medium, easing = androidx.compose.animation.core.FastOutSlowInEasing), label = "canvasIn")
        val darkUi = true
        val coverGone by remember { derivedStateOf { canvasIn.value >= 1f } }
        if (canvasMotion != null) Box(Modifier.fillMaxSize().graphicsLayer { alpha = canvasIn.value }) {
            Box(Modifier.fillMaxSize().background(androidx.compose.ui.graphics.Color.Black))
            // Con letra o cola el fondo animado se desenfoca y oscurece según avanza el gesto (el blur necesita Android 12+)
            Box(Modifier.fillMaxSize().graphicsLayer {
                val b = maxOf(lyricsP.value, queueP.value)
                if (b > 0f) {
                    scaleX = 1f + b * .1f; scaleY = 1f + b * .1f
                    if (android.os.Build.VERSION.SDK_INT >= 31) renderEffect = androidx.compose.ui.graphics.BlurEffect(b * 60f, b * 60f, androidx.compose.ui.graphics.TileMode.Clamp)
                }
            }) { MotionVideo(canvasMotion.tall, canvasMotion.tallPoster.ifEmpty { null }, app.nowPlaying, Modifier.fillMaxSize()) }
            Box(Modifier.fillMaxSize().background(androidx.compose.ui.graphics.Brush.verticalGradient(listOf(
                androidx.compose.ui.graphics.Color.Black.copy(.40f), androidx.compose.ui.graphics.Color.Black.copy(.05f), androidx.compose.ui.graphics.Color.Black.copy(.75f)))))
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = maxOf(lyricsP.value, queueP.value) }.background(androidx.compose.ui.graphics.Color.Black.copy(.4f)))
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = queueP.value }.background(androidx.compose.ui.graphics.Color.Black.copy(.5f)))   // la cola necesita más contraste
        }
        if (canvasMotion == null && !wideScreen && showQueue) {
            val cover = t?.coverUrlHi?.ifEmpty { null } ?: t?.coverUrl
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = queueP.value }) {
                if (!cover.isNullOrEmpty()) coil.compose.AsyncImage(thumb(cover, 200), null, Modifier.fillMaxSize().graphicsLayer {
                    scaleX = 1.3f; scaleY = 1.3f
                    if (android.os.Build.VERSION.SDK_INT >= 31) renderEffect = androidx.compose.ui.graphics.BlurEffect(90f, 90f, androidx.compose.ui.graphics.TileMode.Clamp)
                }, contentScale = androidx.compose.ui.layout.ContentScale.Crop)
                Box(Modifier.fillMaxSize().background(androidx.compose.ui.graphics.Color.Black.copy(.62f)))
            }
        }
      // Controles: se funden al recogerse en la píldora; el fondo animado sigue visible hasta el final
      Box(Modifier.fillMaxSize().graphicsLayer { alpha = ((.85f - app.np.value) / .45f).coerceIn(0f, 1f) }) {
      DarkIf(darkUi) {
        BoxWithConstraints(Modifier.fillMaxSize().systemBarsPadding()) {
            val wide = maxWidth > maxHeight && maxWidth >= 560.dp     // horizontal / tablet
            val short = maxHeight < 480.dp                             // móvil en horizontal
            val effTab = shownTab
            // En horizontal: panel derecho con letra (si existe) o cola; si no hay letra, todo queda centrado
            val sidePane = effTab == NpTab.Queue || lyrics?.lines?.isNotEmpty() == true

            when {
                !wide -> Column(Modifier.widthIn(max = 680.dp).fillMaxWidth().fillMaxHeight().align(Alignment.TopCenter).padding(horizontal = 24.dp)
                    .graphicsLayer { alpha = 1f - queueP.value; translationY = -queueP.value * 60f }) {   // con la cola abierta solo queda el fondo
                    TopBar()
                    // Carátula y letra son dos páginas que se desplazan con el dedo
                    BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().padding(vertical = 12.dp).clipToBounds()) {
                        val w = constraints.maxWidth.toFloat() + with(androidx.compose.ui.platform.LocalDensity.current) { 40.dp.toPx() }   // ancho + hueco entre páginas
                        Box(Modifier.fillMaxSize().graphicsLayer { translationX = -lyricsP.value * w; alpha = 1f - lyricsP.value * .6f }, Alignment.Center) {
                            if (coverGone) Spacer(Modifier.fillMaxSize())   // con lienzo, el vídeo es el fondo
                            else CoverWithLogo(Modifier.fillMaxSize().graphicsLayer { val c = canvasIn.value; alpha = 1f - c; scaleX = 1f + c * .35f; scaleY = 1f + c * .35f })
                        }
                        if (showLyrics) Box(Modifier.fillMaxSize().graphicsLayer { translationX = (1f - lyricsP.value) * w }, Alignment.Center) {
                            LyricsView(lyrics, lyricsDone, pos, { p.position }) { ms -> p.seekTo(ms) }
                        }
                    }
                    TitleRow(); Seek(logoInline = coverGone); Transport()
                }

                // Tablet / pantalla grande en horizontal: carátula y controles a la izquierda, letra o cola a la derecha
                !short && sidePane -> Column(Modifier.fillMaxSize().padding(horizontal = 32.dp)) {
                    TopBar()
                    Row(Modifier.weight(1f).fillMaxWidth(), horizontalArrangement = if (sidePane) Arrangement.spacedBy(40.dp) else Arrangement.Center) {
                        Column(
                            // sin letra: columna única centrada (máx. 560 dp); con letra: mitad izquierda
                            if (sidePane) Modifier.weight(1f).fillMaxHeight() else Modifier.fillMaxHeight().widthIn(max = 560.dp).fillMaxWidth(),
                            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
                        ) {
                            CoverWithLogo(Modifier.weight(1f).fillMaxWidth().padding(bottom = 12.dp))
                            TitleRow(); Seek(); Transport()
                        }
                        if (sidePane) Box(Modifier.weight(1f).fillMaxHeight().padding(vertical = 8.dp)) { Pane(effTab) }
                    }
                }

                // Móvil en horizontal o tablet sin letra: carátula a la izquierda, información y controles a la derecha
                else -> Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
                    TopBar()
                    Row(Modifier.weight(1f).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(24.dp)) {
                        Cover(t?.coverUrlHi?.ifEmpty { null } ?: t?.coverUrl, t?.id ?: "", Modifier.fillMaxHeight().aspectRatio(1f).padding(bottom = 8.dp), radius = 10.dp, px = if (t?.coverUrlHi.isNullOrEmpty()) 0 else 1400)
                        Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.Center) {
                            TitleRow()
                            if (sidePane) Box(Modifier.weight(1f).fillMaxWidth()) { Pane(effTab) } else Spacer(Modifier.height(4.dp))
                            Seek(logoInline = coverGone); Transport()
                        }
                    }
                }
            }
        }
        // Cola: otra sección que sube desde abajo siguiendo al dedo (solo móvil vertical)
        if (!wideScreen && showQueue) DarkIf(true) {
            Column(Modifier.fillMaxSize().graphicsLayer { translationY = (1f - queueP.value) * app.screenH }
                .systemBarsPadding().padding(horizontal = 24.dp)) {
                Column(Modifier.fillMaxWidth().draggable(
                    rememberDraggableState { dy -> drive(queueP, -dy / app.screenH) }, Orientation.Vertical,
                    onDragStopped = { v -> settleQueue(v) }).padding(top = 10.dp, bottom = 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Box(Modifier.width(40.dp).height(5.dp).clip(CircleShape).background(MaterialTheme.colorScheme.onSurface.copy(alpha = .3f)))
                    Text("Cola de reproducción", Modifier.padding(top = 10.dp), style = MaterialTheme.typography.titleMedium)
                }
                Box(Modifier.weight(1f).nestedScroll(queueConn)) { QueueView(app) }
            }
        }
      }
      }
      }
      // Píldora del mini reproductor, que aparece en el último tramo al recogerse
      val showMini by remember { derivedStateOf { app.np.value > .6f } }
      if (showMini && t != null) Box(Modifier.fillMaxSize()) {     // Box propio: Surface impone su tamaño mínimo a los hijos
          val d = androidx.compose.ui.platform.LocalDensity.current
          MiniBar(app, t, Modifier
              .offset { androidx.compose.ui.unit.IntOffset(app.miniRect.left.toInt(), 0) }
              .size(with(d) { app.miniRect.width.toDp() }, with(d) { app.miniRect.height.toDp() })
              .graphicsLayer { alpha = ((app.np.value - .6f) / .4f).coerceIn(0f, 1f) }) { app.settle(scope, open = true) }
      }
    }
}

/** Fuerza el tema oscuro (también el color de texto heredado) sobre fondos oscuros: lienzo animado o cola. */
@Composable
private fun DarkIf(dark: Boolean, content: @Composable () -> Unit) {
    if (!dark) return content()
    MaterialTheme(colorScheme = Dark, typography = MaterialTheme.typography) {
        CompositionLocalProvider(LocalContentColor provides Dark.onSurface, content = content)
    }
}

@Composable
private fun LyricsView(lyrics: Lyrics?, done: Boolean, posMs: Long, clock: () -> Long, onSeek: (Long) -> Unit) {
    val ls = lyrics?.lines
    when {
        !done -> CircularProgressIndicator()
        ls.isNullOrEmpty() -> Text("No hay letra para esta canción.", color = MaterialTheme.colorScheme.onSurfaceVariant)
        else -> {
            val cur = if (lyrics.synced) ls.indexOfLast { it.time != null && it.time <= posMs / 1000.0 + 0.15 } else -1
            // Al abrir ya sale en la línea que suena (no baja desde arriba): se arranca cerca de ella y se ajusta sin animación
            val state = rememberLazyListState(initialFirstVisibleItemIndex = (cur - 4).coerceAtLeast(0))
            var viewportPx by remember { mutableIntStateOf(0) }
            val density = androidx.compose.ui.platform.LocalDensity.current
            var placed by remember { mutableStateOf(false) }
            // La línea que suena se lleva al centro; al empezar la canción el texto va arriba y, cuando la línea llega a la mitad, se queda ahí
            LaunchedEffect(cur, viewportPx) {
                if (cur < 0 || viewportPx == 0) return@LaunchedEffect
                if (state.layoutInfo.visibleItemsInfo.none { it.index == cur }) state.scrollToItem(cur)
                val item = state.layoutInfo.visibleItemsInfo.firstOrNull { it.index == cur } ?: return@LaunchedEffect
                val delta = (item.offset + item.size / 2 - viewportPx / 2).toFloat()     // al llegar al inicio de la lista se detiene solo
                if (!placed) { state.scrollBy(delta); placed = true } else state.animateScrollBy(delta)
            }
            // Reloj real del reproductor a cada fotograma (pausa, buffering y saltos no desincronizan); solo si hay tiempo por palabra
            val live = remember(lyrics) { mutableDoubleStateOf(posMs / 1000.0) }
            if (lyrics.wordTimed) LaunchedEffect(lyrics) { while (true) { androidx.compose.runtime.withFrameNanos { }; live.doubleValue = clock() / 1000.0 } }
            val scheme = MaterialTheme.colorScheme
            // Degradado arriba y abajo: la letra (y su desenfoque) se funde con el resto de la pantalla sin un corte en seco
            val fade = Modifier.graphicsLayer { compositingStrategy = androidx.compose.ui.graphics.CompositingStrategy.Offscreen }.drawWithContent {
                drawContent()
                val atTop = state.firstVisibleItemIndex == 0 && state.firstVisibleItemScrollOffset == 0      // sin fundido si el texto empieza arriba
                drawRect(androidx.compose.ui.graphics.Brush.verticalGradient(0f to (if (atTop) Color.Black else Color.Transparent), .10f to Color.Black, .80f to Color.Black, 1f to Color.Transparent),
                    blendMode = androidx.compose.ui.graphics.BlendMode.DstIn)
            }
            LazyColumn(Modifier.fillMaxSize().then(fade).onSizeChanged { viewportPx = it.height }, state,
                contentPadding = PaddingValues(bottom = with(density) { (viewportPx / 2).toDp() })) {
                itemsIndexed(ls) { i, l ->
                    // Cuanto más lejos de la línea que suena, más desenfocada (1,4 dp por línea, hasta 6); animado al avanzar. Android 12+
                    val blur by androidx.compose.animation.core.animateDpAsState(
                        if (cur < 0) 0.dp else minOf(kotlin.math.abs(i - cur) * 1.4f, 6f).dp, tween(600), label = "lyricBlur")
                    val m = Modifier.fillMaxWidth().clickable(enabled = l.time != null) { onSeek((l.time!! * 1000).toLong()) }
                        .padding(vertical = 6.dp).then(if (blur > 0.dp) Modifier.blur(blur, androidx.compose.ui.draw.BlurredEdgeTreatment.Unbounded) else Modifier)
                    if (lyrics.wordTimed && (l.words.isNotEmpty() || l.backing.isNotEmpty()))
                        WordLine(l, live, lit = scheme.onSurface, past = scheme.onSurfaceVariant.copy(alpha = .8f), future = scheme.onSurfaceVariant.copy(alpha = .5f), modifier = m)
                    else Text(l.text, fontSize = 24.sp, fontWeight = FontWeight.Bold, lineHeight = 32.sp,
                        color = if (!lyrics.synced || i == cur) scheme.onSurface else scheme.onSurfaceVariant.copy(alpha = if (i < cur) .8f else .5f), modifier = m)
                }
                item {
                    val src = when (lyrics.source) { "apple" -> "Apple Music"; "amazon" -> "Amazon Music"; else -> "" }
                    Text(listOfNotNull(src.takeIf { it.isNotEmpty() }?.let { "Letra: $it" }, "Sin sincronizar".takeIf { !lyrics.synced }).joinToString(" · "),
                        style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant, modifier = Modifier.padding(vertical = 24.dp))
                }
            }
        }
    }
}

/** Línea con tiempo por palabra: voz principal y, debajo y más pequeño, el coro. Apagada, sonando (barrido) o ya cantada. */
@Composable
private fun WordLine(l: LyricLine, live: androidx.compose.runtime.DoubleState, lit: Color, past: Color, future: Color, modifier: Modifier) {
    val all = l.words + l.backing
    val lo = all.firstNotNullOfOrNull { it.begin } ?: 0.0
    val hi = all.mapNotNull { it.end ?: it.begin }.maxOrNull() ?: lo
    // 0 = aún no suena, 1 = suena, 2 = ya cantada; solo recompone la línea al cambiar (el reloj lo leen únicamente las palabras activas)
    val phase by remember(l) { derivedStateOf { val t = live.doubleValue; if (t < lo - 0.1) 0 else if (t > hi + 0.25) 2 else 1 } }
    Column(modifier) {
        if (l.words.isNotEmpty()) WordFlow(l.words, 24.sp, phase, live, lit, past, future)
        if (l.backing.isNotEmpty()) WordFlow(l.backing, 15.sp, phase, live, lit.copy(alpha = .8f), past, future, Modifier.padding(top = 2.dp))
    }
}

/** Reparte los fragmentos en palabras: los pegados (sílabas) no se parten; los espacios son el texto entre spans. */
private fun wordGroups(words: List<LyricWord>): List<List<LyricWord>> {
    val groups = ArrayList<List<LyricWord>>(); var cur = ArrayList<LyricWord>(); var lastEnd: Double? = null
    fun flush() { if (cur.isNotEmpty()) { groups.add(cur); cur = ArrayList() } }
    for (w in words) {
        val t = w.text
        if (t.isBlank()) { flush(); continue }
        if (t.first().isWhitespace()) flush()
        // Texto suelto sin tiempo (puntuación…): sigue a la palabra anterior
        cur.add(if (w.begin == null) w.copy(text = t.trim(), begin = lastEnd, end = lastEnd) else w.copy(text = t.trim()))
        if (w.end != null) lastEnd = w.end
        if (t.last().isWhitespace()) flush()
    }
    flush()
    return groups
}

@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
private fun WordFlow(words: List<LyricWord>, size: androidx.compose.ui.unit.TextUnit, phase: Int, live: androidx.compose.runtime.DoubleState, lit: Color, past: Color, future: Color, modifier: Modifier = Modifier) {
    val groups = remember(words) { wordGroups(words) }
    FlowRow(modifier, horizontalArrangement = Arrangement.spacedBy((size.value * .26f).dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        groups.forEach { g -> Row { g.forEach { Fragment(it, size, phase, live, lit, past, future) } } }
    }
}

/** Un fragmento: se rellena de izquierda a derecha con borde suave según (t − begin) / (end − begin). */
@Composable
private fun Fragment(w: LyricWord, size: androidx.compose.ui.unit.TextUnit, phase: Int, live: androidx.compose.runtime.DoubleState, lit: Color, past: Color, future: Color) {
    val base = androidx.compose.ui.text.TextStyle(fontSize = size, fontWeight = FontWeight.Bold, lineHeight = size * 1.33f)
    if (phase != 1 || w.begin == null) { Text(w.text, color = if (phase == 2) past else if (phase == 1) lit else future, style = base); return }
    val t = live.doubleValue
    val b = w.begin; val e = w.end ?: b
    val p = if (e <= b) (if (t >= b) 1f else 0f) else ((t - b) / (e - b)).toFloat().coerceIn(0f, 1f)
    when {
        p <= 0f -> Text(w.text, color = future, style = base)
        p >= 1f -> Text(w.text, color = lit, style = base)
        else -> Text(w.text, style = base.copy(brush = androidx.compose.ui.graphics.Brush.horizontalGradient(
            0f to lit, p to lit, (p + .12f).coerceAtMost(1f) to future, 1f to future)))
    }
}

@Composable
private fun QueueView(app: AppState) {
    val p = app.player
    val up = remember(p.queueVersion, p.current?.id) { p.upcoming() }
    val list = rememberLazyListState()
    // Arrastre de reordenación: la fila sigue al dedo (traslación = dedo − posición de su hueco),
    // y el cambio de orden se aplica en vivo con movePending (conserva la pista que suena intacta).
    var dragKey by remember { mutableStateOf<String?>(null) }
    var dragSlot by remember { mutableIntStateOf(0) }
    var pointerY by remember { mutableFloatStateOf(0f) }
    // Anclados al empezar el arrastre: posición y offset de la fila, alto de fila (px)
    var startSlot by remember { mutableIntStateOf(0) }
    var startOffset by remember { mutableFloatStateOf(0f) }
    var rowHp by remember { mutableFloatStateOf(0f) }

    fun slotInfo() = dragKey?.let { k -> list.layoutInfo.visibleItemsInfo.firstOrNull { it.key == k } }
    fun retarget() {
        if (rowHp <= 0f) return
        // El objetivo se deduce del punto inicial y del dedo, no del offset en vivo (que va con
        // retraso respecto a los cambios ya aplicados y haría escapar la fila).
        val t = (startSlot + ((pointerY - startOffset) / rowHp).roundToInt()).coerceIn(0, up.size - 1)
        if (t != dragSlot) { p.movePending(dragSlot, t); dragSlot = t }
    }
    // Autoscroll al acercar la fila a los bordes
    LaunchedEffect(dragKey) {
        while (dragKey != null) {
            val info = list.layoutInfo
            val edge = (info.visibleItemsInfo.firstOrNull()?.size ?: 0) / 2
            val over = if (pointerY < info.viewportStartOffset + edge) pointerY - (info.viewportStartOffset + edge)
                else if (pointerY > info.viewportEndOffset - edge) pointerY - (info.viewportEndOffset - edge) else 0f
            if (over != 0f) { list.scrollBy(over * 0.15f); retarget() }
            delay(16)
        }
    }
    if (up.isEmpty()) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Text(
                if (p.current == null) "Nada suena todavía.\nReproduce una canción o añádela con «Añadir a la cola»."
                else "No hay más canciones en la cola.\nPulsa ⋮ en el reproductor para añadir o crear una radio.",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        }
        return
    }
    // Índice de LazyColumn donde empiezan las pendientes: 0 = «Reproduciendo» (si hay), 1 = cabecera «A continuación»
    val pendingOffset = 1 + (if (p.current != null) 1 else 0)
    LazyColumn(state = list, modifier = Modifier.fillMaxSize().pointerInput(up.size) {
        detectDragGesturesAfterLongPress(
            onDragStart = { o ->
                val hit = list.layoutInfo.visibleItemsInfo.firstOrNull { o.y >= it.offset && o.y < it.offset + it.size } ?: return@detectDragGesturesAfterLongPress
                val key = hit.key as? String ?: return@detectDragGesturesAfterLongPress
                if (key.startsWith("t") && hit.index >= pendingOffset) {
                    dragSlot = hit.index - pendingOffset; startSlot = dragSlot
                    startOffset = hit.offset.toFloat(); rowHp = hit.size.toFloat()
                    pointerY = o.y; dragKey = key
                }
            },
            onDrag = { c, _ -> pointerY = c.position.y; retarget() },
            onDragEnd = { dragKey = null },
            onDragCancel = { dragKey = null })
    }) {
        p.current?.let { c -> item(key = "cur") {
            Text("Reproduciendo", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(bottom = 4.dp))
            QRow(c.title, c.artist, c.coverUrl, c.id, true) {}
        } }
        item(key = "hdr") {
            Row(Modifier.fillMaxWidth().padding(top = 12.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("A continuación", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                TextButton(onClick = p::clearPending, contentPadding = PaddingValues(horizontal = 10.dp)) {
                    Text("Vaciar", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.primary) }
            }
        }
        itemsIndexed(up, key = { _, (i, _) -> "t$i" }) { idx, (i, t) ->
            val key = "t$i"
            val dragging = dragKey == key
            var menu by remember { mutableStateOf(false) }
            Row(Modifier.fillMaxWidth().zIndex(if (dragging) 2f else 0f).graphicsLayer {
                    if (dragging) slotInfo()?.let { translationY = pointerY - it.offset }
                    scaleX = if (dragging) 1.03f else 1f; scaleY = if (dragging) 1.03f else 1f
                    shadowElevation = if (dragging) 24f else 0f
                }
                .then(if (dragging) Modifier.background(MaterialTheme.colorScheme.surfaceContainerHigh, RoundedCornerShape(12.dp)) else Modifier)
                .height(56.dp).clickable { p.skipTo(i) },
                verticalAlignment = Alignment.CenterVertically) {
                Cover(t.coverUrl, t.id, Modifier.size(44.dp), px = 300)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    ExplicitText(t.title)
                    Text(t.artist, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                IconButton({ menu = true }) { Icon(Icons.Filled.MoreVert, "Menú", Modifier.size(22.dp)) }
                DuoMenu(menu, { menu = false }) {
                    DuoMenuItem("Reproducir ahora", Icons.Filled.PlayArrow) { menu = false; p.skipTo(i) }
                    DuoMenuItem("Quitar de la cola", Icons.Filled.Close, tint = MaterialTheme.colorScheme.error) { menu = false; p.removePending(idx) }
                }
            }
        }
    }
}

@Composable
private fun QRow(title: String, artist: String, url: String, id: String, active: Boolean, onClick: () -> Unit) =
    Row(Modifier.fillMaxWidth().height(56.dp).clickable(onClick = onClick), verticalAlignment = Alignment.CenterVertically) {
        Cover(url, id, Modifier.size(44.dp), px = 300); Spacer(Modifier.width(12.dp))
        Column {
            ExplicitText(title, color = if (active) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
            Text(artist, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }

@Composable
private fun QualityBadges(i: net.duomusic.app.player.Playback.StreamInfo, showLogo: Boolean = false) {
    val khz = if (i.sampleRate > 0) " · " + (i.sampleRate / 1000.0).toString().removeSuffix(".0").replace('.', ',') + " kHz" else ""
    val label = i.codec.uppercase().ifEmpty { "AUDIO" } + (if (i.bitrate > 0) " · ${i.bitrate} kbps" else "") + khz
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically) {
        Surface(shape = androidx.compose.foundation.shape.RoundedCornerShape(4.dp), color = MaterialTheme.colorScheme.onSurface.copy(alpha = .12f)) {
            Text(label, Modifier.padding(horizontal = 8.dp, vertical = 3.dp), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurface.copy(alpha = .8f))
        }
        if (showLogo) SpatialLabel(Modifier.height(12.dp))
    }
}

@Composable
fun SpatialLabel(modifier: Modifier = Modifier) {
    val logo = painterResource(R.drawable.dolby_atmos)
    val white = ColorFilter.tint(Color.White)
    Box(modifier.aspectRatio(664.11f / 94.11f, matchHeightConstraintsFirst = true)) {
        val layer = Modifier.matchParentSize()
        if (android.os.Build.VERSION.SDK_INT >= 31) {
            Image(logo, null, layer.graphicsLayer {
                scaleX = 1.06f; scaleY = 1.06f; alpha = .5f
            }.blur(5.dp, BlurredEdgeTreatment.Unbounded), contentScale = ContentScale.Fit, colorFilter = white)
        } else {
            Image(logo, null, layer.graphicsLayer {
                scaleX = 1.10f; scaleY = 1.10f; alpha = .22f
            }, contentScale = ContentScale.Fit, colorFilter = white)
        }
        Image(logo, contentDescription = "Dolby Atmos", modifier = layer,
            contentScale = ContentScale.Fit, colorFilter = white)
    }
}
