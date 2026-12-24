package net.duomusic.app

import android.Manifest
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.core.*
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.clickable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.background
import androidx.compose.animation.*
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.outlined.Home
import androidx.compose.material.icons.filled.Whatshot
import androidx.compose.material.icons.outlined.Whatshot
import androidx.compose.material.icons.outlined.LibraryMusic
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.filled.LibraryMusic
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import kotlinx.coroutines.launch
import net.duomusic.app.data.AuthException
import net.duomusic.app.ui.*
import net.duomusic.app.player.ConnectOutput
import net.duomusic.app.player.JamOutput

class MainActivity : ComponentActivity() {
    private var voice by mutableStateOf<Pair<Long,String>?>(null)
    private fun receiveVoice(intent:android.content.Intent){
        if(intent.action!=android.provider.MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH || intent.data!=null)return
        val term=net.duomusic.app.player.spokenSearch(
            intent.getStringExtra(android.app.SearchManager.QUERY),
            intent.getStringExtra(android.provider.MediaStore.EXTRA_MEDIA_TITLE),
            intent.getStringExtra(android.provider.MediaStore.EXTRA_MEDIA_ARTIST)
        )?:return
        if(DuoApp.instance.api.user!=null)voice=System.nanoTime() to term
    }
    override fun onNewIntent(intent:android.content.Intent){
        super.onNewIntent(intent)
        receiveVoice(intent)
    }
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Móvil: solo vertical. Tablets y plegables abiertos (ancho mínimo ≥ 600 dp) giran libremente.
        if (resources.configuration.smallestScreenWidthDp < 600) requestedOrientation = android.content.pm.ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
        enableEdgeToEdge()
        if(savedInstanceState==null)receiveVoice(intent)
        setContent { DuoTheme { Root(voice){voice=null} } }
    }
}

@Composable
fun Root(voice:Pair<Long,String>?=null,consumed:()->Unit={}) {
    val app = remember { DuoApp.instance.appState }
    val ctx = androidx.compose.ui.platform.LocalContext.current
    val scope = rememberCoroutineScope()
    var status by remember { mutableStateOf<Boolean?>(null) }   // null = comprobando, false = login
    val sessionVersion by app.api.sessionChanges.collectAsState()
    var forget by remember { mutableStateOf(false) }
    LaunchedEffect(sessionVersion) {
        if (status == true && app.api.user == null) { app.endSession(); status = false }
    }
    LaunchedEffect(voice?.first,status,sessionVersion) {
        if(voice==null || status==null)return@LaunchedEffect
        if(status!=true || !app.api.standalone || JamOutput.room!=null){consumed();return@LaunchedEffect}
        val stamp=app.api.generation
        val tracks=net.duomusic.app.player.searchForCar(DuoApp.instance,voice.second)
        if(stamp==app.api.generation && JamOutput.room==null){
            if(tracks.isEmpty())app.message="No he encontrado canciones para esa búsqueda."
            else app.player.play(tracks,0)
        }
        consumed()
    }
    if (forget) AlertDialog(
        onDismissRequest = { forget = false },
        title = { Text("El servidor no responde") },
        text = { Text("Puedes quitar esta sesión del teléfono. Seguirá activa en el servidor hasta que caduque o la revoques.") },
        confirmButton = { TextButton({ forget = false; app.api.forgetLocalSession() }) { Text("Quitar del teléfono") } },
        dismissButton = { TextButton({ forget = false }) { Text("Cancelar") } }
    )
    val askNotif = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    LaunchedEffect(Unit) {
        if (Build.VERSION.SDK_INT >= 33 && androidx.core.content.ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED)
            askNotif.launch(Manifest.permission.POST_NOTIFICATIONS)
        // `/auth/me` confirma la cuenta; sin red se entra con la sesión guardada y el espejo local de su biblioteca
        status = app.api.checkSession() != net.duomusic.app.data.Api.Session.Invalid
        if (status == true) app.startSession()
    }
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        when (status) {
            null -> Loading()
            false -> LoginScreen(app) { status = true; app.startSession() }
            true -> key(sessionVersion) {
                Main(app, onAuth = { app.endSession(); status = false }) {
                    val key = app.api.playbackKey
                    scope.launch {
                        if (app.api.logout()) {
                            net.duomusic.app.player.SavedPlayback.clear(key)
                            app.endSession()
                            status = false
                        } else forget = true
                    }
                }
            }
        }
    }
}

@Composable
fun Main(app: AppState, onAuth: () -> Unit, onLogout: () -> Unit) {
    val snack = remember { SnackbarHostState() }
    LaunchedEffect(app.message) { app.message?.let { snack.showSnackbar(it); app.message = null } }
    // Al volver a primer plano se relee la biblioteca (`?rev=`): cambios hechos en otro dispositivo
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle) {
        val obs = androidx.lifecycle.LifecycleEventObserver { _, e -> if (e == androidx.lifecycle.Lifecycle.Event.ON_RESUME) app.refreshLibrary() }
        lifecycle.addObserver(obs); onDispose { lifecycle.removeObserver(obs) }
    }
    // Biblioteca de la versión anterior guardada en el móvil: se importa solo si el usuario confirma la cuenta
    if (app.importOffer) AlertDialog(onDismissRequest = {},
        title = { Text("Biblioteca de este móvil") },
        text = { Text("Hay canciones que te gustan y playlists guardadas en este móvil con la versión anterior de la app. ¿Quieres importarlas en la cuenta «${app.api.user?.username}»? Los originales se conservan en el móvil.") },
        confirmButton = { TextButton({ app.importLegacy() }) { Text("Importar") } },
        dismissButton = { TextButton({ app.declineLegacy() }) { Text("No importar") } })
    // Homónimos al ir a un artista sin id: se elige cuál y se abre su ficha
    if (app.artistChoices.isNotEmpty()) AlertDialog(onDismissRequest = { app.artistChoices = emptyList() }, confirmButton = {},
        dismissButton = { TextButton({ app.artistChoices = emptyList() }) { Text("Cancelar") } },
        title = { Text("¿Qué artista?") }, text = {
            Column { app.artistChoices.forEach { a ->
                Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).clickable { app.artistChoices = emptyList(); app.openArtist(a.id, a.name) }.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    net.duomusic.app.ui.Cover(a.imageUrl, a.id, Modifier.size(40.dp), round = true, px = 200); Spacer(Modifier.width(12.dp)); Text(a.name)
                }
            } }
        })
    // Estado de navegación «buscable»: el gesto atrás predictivo lleva la transición a mano
    val navTarget = Nav(app.stack.size, app.stack.lastOrNull(), app.tab)
    val navState = remember { SeekableTransitionState(navTarget) }
    LaunchedEffect(navTarget) { navState.animateTo(navTarget) }
    PredictiveBackHandler(app.stack.isNotEmpty() && !app.nowPlaying) { events ->
        val prev = Nav(app.stack.size - 1, app.stack.getOrNull(app.stack.size - 2), app.tab)
        try {
            events.collect { e -> navState.seekTo(e.progress, prev) }
            app.pop()                                   // al soltar: se completa desde donde quedó el dedo
        } catch (e: kotlin.coroutines.cancellation.CancellationException) {
            navState.animateTo(navState.currentState)   // gesto cancelado: vuelve atrás
            throw e
        }
    }
    val navTransition = rememberTransition(navState, label = "nav")
    val axis = with(androidx.compose.ui.platform.LocalDensity.current) { 30.dp.roundToPx() }
    LaunchedEffect(app.player.lastError) {
        app.player.lastError?.let {
            if (it.contains("UNAUTHENTICATED")) onAuth()          // la cookie caducó: volver al login
            else app.message = "Error de reproducción: $it"
            app.player.clearError()                                // permite volver a mostrar el mismo error
        }
    }

    BoxWithConstraints(Modifier.fillMaxSize().onSizeChanged { app.screenH = it.height.toFloat() }) {
        val wide = maxWidth >= 600.dp          // tablet o móvil en horizontal: riel lateral en lugar de barra inferior
        val tabs = listOf(Triple(Tab.Home, Icons.Filled.Home to Icons.Outlined.Home, "Inicio"),
            Triple(Tab.Novedades, Icons.Filled.Whatshot to Icons.Outlined.Whatshot, "Novedades"),
            Triple(Tab.Search, Icons.Filled.Search to Icons.Outlined.Search, "Buscar"), Triple(Tab.Library, Icons.Filled.LibraryMusic to Icons.Outlined.LibraryMusic, "Biblioteca"))
        Scaffold(
            containerColor = MaterialTheme.colorScheme.background,
            contentWindowInsets = WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal),   // la barra de estado la gestiona cada pantalla: así el degradado de acento llega hasta arriba
            snackbarHost = { SnackbarHost(snack) },
            bottomBar = {
                Column {
                    if (!wide) MiniSlot(app)
                    if (!wide) NavigationBar(containerColor = MaterialTheme.colorScheme.surfaceContainer, tonalElevation = 0.dp) {
                        tabs.forEach { (tab, icon, label) ->
                            val on = app.tab == tab && app.stack.isEmpty()
                            // Pila propia por pestaña: cambiar de pestaña la conserva; pulsar la activa vuelve a su raíz
                            NavigationBarItem(on, { if (app.tab == tab) app.clearStack(tab) else app.tab = tab }, { Icon(if (on) icon.first else icon.second, label) },
                                label = { Text(label, fontWeight = if (on) FontWeight.Bold else FontWeight.Medium) },
                                colors = NavigationBarItemDefaults.colors(indicatorColor = MaterialTheme.colorScheme.primaryContainer,
                                    selectedIconColor = MaterialTheme.colorScheme.onPrimaryContainer, selectedTextColor = MaterialTheme.colorScheme.onSurface))
                        }
                    }
                }
            },
        ) { pad ->
            Row(Modifier.padding(pad).consumeWindowInsets(pad)) {
                if (wide) NavigationRail(containerColor = MaterialTheme.colorScheme.surfaceContainer) {
                    Spacer(Modifier.weight(1f))
                    tabs.forEach { (tab, icon, label) ->
                        val on = app.tab == tab && app.stack.isEmpty()
                        NavigationRailItem(on, { if (app.tab == tab) app.clearStack(tab) else app.tab = tab }, { Icon(if (on) icon.first else icon.second, label) }, label = { Text(label) })
                    }
                    Spacer(Modifier.weight(1f))
                }
                // Contenido centrado con ancho máximo para que las listas no se estiren en pantallas grandes
                Column(Modifier.weight(1f).fillMaxHeight()) {
                Box(Modifier.weight(1f).fillMaxWidth(), Alignment.TopCenter) {
                    Box(Modifier.widthIn(max = 1400.dp).fillMaxSize()) {
                        // Transiciones de Material 3: «eje compartido X» al entrar/volver (la nueva entra 30 dp desde la derecha
                        // mientras la otra se funde) y «fundido a través» al cambiar de pestaña. Con el gesto atrás predictivo
                        // (Android 14+) la transición de vuelta sigue al dedo y se completa o se deshace al soltar.
                        navTransition.AnimatedContent(
                            transitionSpec = {
                                // Duración del sistema (config_shortAnimTime); el fundido ocupa el 30 % / 70 % como en Material
                                val d = SysAnim.short; val out = d * 3 / 10; val inn = d - out
                                val slide = FastOutSlowInEasing
                                when {
                                    targetState.depth > initialState.depth ->
                                        (slideInHorizontally(tween(d, easing = slide)) { axis } + fadeIn(tween(inn, out, LinearOutSlowInEasing))) togetherWith
                                            (slideOutHorizontally(tween(d, easing = slide)) { -axis } + fadeOut(tween(out, easing = FastOutLinearInEasing)))
                                    // Volver: la anterior ya está debajo (con un leve desplazamiento) y la actual sale por la derecha.
                                    // Lineal para que, con el gesto atrás predictivo, la pantalla vaya pegada al dedo.
                                    targetState.depth < initialState.depth ->
                                        ((slideInHorizontally(tween(d, easing = LinearEasing)) { -axis } + fadeIn(tween(d), initialAlpha = .6f)) togetherWith
                                            slideOutHorizontally(tween(d, easing = LinearEasing)) { it }).apply { targetContentZIndex = -1f }
                                    else -> (fadeIn(tween(inn, out, LinearOutSlowInEasing)) + scaleIn(tween(inn, out, LinearOutSlowInEasing), initialScale = .92f)) togetherWith
                                        fadeOut(tween(out, easing = FastOutLinearInEasing))
                                }
                            },
                            contentKey = { it.top ?: it.tab },
                        ) { nav ->
                            val top = nav.top
                            Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).let { it }) {   // fondo opaco: las pantallas se cruzan al deslizar
                                when {
                                    top is Screen.Settings -> SettingsScreen(app, onLogout)
                                    top != null -> DetailScreen(top, app, onAuth)
                                    nav.tab == Tab.Home -> HomeScreen(app, onAuth)
                                    nav.tab == Tab.Novedades -> NovedadesScreen(app, onAuth)
                                    nav.tab == Tab.Search -> SearchScreen(app, onAuth)
                                    else -> LibraryScreen(app)
                                }
                            }
                        }
                    }
                }
                if (wide) MiniSlot(app, Modifier.navigationBarsPadding())
                }
            }
        }
        // Siempre compuesto (fuera de pantalla) para que abrirlo no cueste una composición pesada
        val following = ConnectOutput.current != null || JamOutput.room!=null
        LaunchedEffect(following) {
            if (following) { app.nowPlaying = false; app.np.snapTo(1f) }
        }
        if (!following && app.player.current != null) NowPlayingScreen(app)
        if (JamOutput.visible) JamSheet() else if (ConnectOutput.visible) ConnectSheet()
    }
}

/** Hueco de la píldora flotante: el reproductor (NowPlayingScreen) se dibuja recogido sobre esta posición. */
@Composable
private fun MiniSlot(app: AppState, modifier: Modifier = Modifier) {
    JamOutput.room?.let { JamBar(it,modifier);return }
    val now = ConnectOutput.current
    if (now != null) {
        RemoteBar(now, modifier)
        return
    }
    if (app.player.current == null) return
    Box(modifier.fillMaxWidth(), Alignment.Center) {
        Box(Modifier.widthIn(max = 720.dp).fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp).height(64.dp)
            .onGloballyPositioned { app.miniRect = it.boundsInRoot() })
    }
}

/** Estado de navegación visible: profundidad de la pila, pantalla de arriba (o ninguna) y pestaña. */
private data class Nav(val depth: Int, val top: Screen?, val tab: Tab)

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
fun SettingsScreen(app: AppState, onLogout: () -> Unit) {
    var qWifi by remember { mutableStateOf(app.api.qualityWifi) }
    var qMobile by remember { mutableStateOf(app.api.qualityMobile) }
    var sp by remember { mutableStateOf(app.api.spatial) }
    var forced by remember { mutableStateOf(app.api.atmosForced) }
    val supported = app.api.atmosHardware || forced
    var taps by remember { mutableIntStateOf(0) }
    var lastTap by remember { mutableLongStateOf(0L) }
    val scope = rememberCoroutineScope()
    var cacheBytes by remember { mutableLongStateOf(DuoApp.instance.audioCache.cacheSpace) }

    Box(Modifier.fillMaxSize(), androidx.compose.ui.Alignment.TopCenter) {
    Column(Modifier.fillMaxHeight().widthIn(max = 640.dp).statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(4.dp), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
            IconButton(app::pop) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Atrás") }
            Text("Ajustes", style = MaterialTheme.typography.headlineMedium)
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 8.dp)) {
            SectionTitle(app.api.session.profile.name)
            ServerSwitcher(app)
            HorizontalDivider(Modifier.padding(vertical = 20.dp))
            SectionTitle("Audio")
            if (app.api.session.access.transcode) {
                QualityPicker("Calidad con Wi‑Fi", qWifi) { qWifi = it; app.api.qualityWifi = it }
                Spacer(Modifier.height(12.dp))
                QualityPicker("Calidad con datos móviles", qMobile) { qMobile = it; app.api.qualityMobile = it }
            }
            run {
                // 5 toques seguidos sobre esta fila activan/desactivan el modo forzado (opción secreta, sin pistas visuales)
                Row(Modifier.fillMaxWidth().padding(top = 16.dp)
                    .clickable(interactionSource = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }, indication = null) {
                        val now = System.currentTimeMillis()
                        taps = if (now - lastTap < 2000) taps + 1 else 1
                        lastTap = now
                        if (taps >= 5) {
                            taps = 0
                            forced = !forced; app.api.atmosForced = forced
                            if (!forced) { sp = false; app.api.spatial = false }
                            app.message = if (forced) "Modo Atmos forzado activado" else "Modo Atmos forzado desactivado"
                        }
                    }, verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Audio espacial (Dolby Atmos)", style = MaterialTheme.typography.bodyLarge)
                        Text(
                            when {
                                !app.api.atmosHardware && forced -> "Modo forzado: tu dispositivo no declara soporte para Atmos; puede no sonar."
                                !supported -> "Tu dispositivo no puede decodificar Dolby Atmos (E‑AC‑3): se reproduce siempre en FLAC/Opus."
                                else -> "Si la pista no lo tiene, se usa la calidad elegida."
                            },
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Switch(sp && supported, { sp = it; app.api.spatial = it }, enabled = supported)
                }
            }
            if (!app.api.standalone) {
                var autoplay by remember { mutableStateOf(app.api.autoplay) }
                Row(Modifier.fillMaxWidth().padding(top = 16.dp), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Reproducción automática", style = MaterialTheme.typography.bodyLarge)
                        Text("Continúa con canciones relacionadas cuando termine la cola.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Switch(autoplay, { autoplay = it; app.api.autoplay = it })
                }
            }
            run {
                var anim by remember { mutableStateOf(app.api.animatedCovers) }
                Row(Modifier.fillMaxWidth().padding(top = 16.dp), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Carátulas animadas", style = MaterialTheme.typography.bodyLarge)
                        Text("Vídeo en bucle en el reproductor cuando el álbum lo tiene. Se desactiva con el ahorro de batería.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Switch(anim, { anim = it; app.api.animatedCovers = it })
                }
                var cellular by remember { mutableStateOf(app.api.motionOnCellular) }
                Row(Modifier.fillMaxWidth().padding(top = 16.dp), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                    Text("Carátulas animadas con datos móviles", Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
                    Switch(cellular, { cellular = it; app.api.motionOnCellular = it })
                }
            }
            Spacer(Modifier.height(16.dp))
            Text("Caché de audio", style = MaterialTheme.typography.bodyLarge)
            Text("Lo que se descarga mientras suena se guarda para repetirlo sin volver a bajarlo. Usado: ${fmtBytes(cacheBytes)} de 1 GB.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            TextButton({
                scope.launch(kotlinx.coroutines.Dispatchers.IO) {
                    val c = DuoApp.instance.audioCache
                    c.keys.toList().forEach { runCatching { c.removeResource(it) } }
                    cacheBytes = c.cacheSpace
                }
            }, Modifier.padding(top = 2.dp)) { Text("Borrar caché") }
            Text("Los cambios se aplican a las canciones que empieces a partir de ahora; la red se evalúa al abrir cada pista.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 8.dp))

            HorizontalDivider(Modifier.padding(vertical = 20.dp))
            if (app.api.personalizationAvailable) {
                SectionTitle("Música para ti")
                var personalized by remember { mutableStateOf<Boolean?>(null) }
                var retention by remember { mutableIntStateOf(90) }
                LaunchedEffect(Unit) {
                    try { val p = app.api.personalization(); personalized = p.enabled; retention = p.retentionDays }
                    catch (e: kotlinx.coroutines.CancellationException) { throw e }
                    catch (_: Exception) { personalized = null }
                }
                Row(Modifier.fillMaxWidth(), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Personalización con IA", style = MaterialTheme.typography.bodyLarge)
                        Text("Historial de escuchas (${retention} días) para «Para ti», radios y Lua. Desactivarla borra el historial y las selecciones generadas.",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Switch(personalized == true, { v ->
                        scope.launch {
                            try { app.api.setPersonalization(v); personalized = v; app.message = if (v) "Personalización activada" else "Personalización desactivada y datos borrados" }
                            catch (e: AuthException) { app.message = "Sesión caducada" }
                            catch (e: kotlinx.coroutines.CancellationException) { throw e }
                            catch (e: Exception) { app.message = e.message ?: "No se pudo cambiar" }
                        }
                    }, enabled = personalized != null)
                }
                OutlinedButton({
                    scope.launch {
                        try { app.api.deleteHistory(); app.message = "Historial de escuchas borrado" }
                        catch (e: AuthException) { app.message = "Sesión caducada" }
                        catch (e: kotlinx.coroutines.CancellationException) { throw e }
                        catch (e: Exception) { app.message = e.message ?: "No se pudo borrar" }
                    }
                }, Modifier.fillMaxWidth().padding(top = 10.dp)) { Text("Borrar historial de escuchas") }

                HorizontalDivider(Modifier.padding(vertical = 20.dp))
            }
            if (app.api.session.profile.listeningHistory == true) {
                HorizontalDivider(Modifier.padding(vertical = 20.dp))
                SectionTitle("Historial de escucha")
                OutlinedButton({ app.push(Screen.Listening) }, Modifier.fillMaxWidth()) { Text("Ver historial y privacidad") }
            }
            HorizontalDivider(Modifier.padding(vertical = 20.dp))
            SectionTitle("Aplicación")
            Text("Versión instalada: ${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})", style = MaterialTheme.typography.bodyMedium)
            SectionTitle("Diagnóstico")
            Text("Anota por qué cambia cada pista (fin natural, salto, error…). Si se salta una canción sola, copia este registro.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            var showLog by remember { mutableStateOf(false) }
            OutlinedButton({ showLog = true }, Modifier.fillMaxWidth().padding(top = 8.dp)) { Text("Registro de reproducción") }
            if (showLog) PlaybackLogDialog { showLog = false }
            HorizontalDivider(Modifier.padding(vertical = 20.dp))
            SectionTitle("Cuenta")
            Text(app.api.user?.username ?: "", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (app.hasLegacyLibrary) OutlinedButton({ app.offerLegacyAgain() }, Modifier.fillMaxWidth().padding(top = 10.dp)) { Text("Importar biblioteca de la versión anterior") }
            Spacer(Modifier.height(10.dp))
            OutlinedButton({ onLogout() }, modifier = Modifier.fillMaxWidth()) { Text(if (app.api.session.profile.online) "Salir del servidor" else "Cerrar sesión") }
            Spacer(Modifier.height(24.dp))
        }
    }
    }
}

@Composable
private fun SectionTitle(t: String) = Text(t, style = MaterialTheme.typography.headlineMedium.copy(fontSize = 20.sp), modifier = Modifier.padding(bottom = 8.dp))

@Composable
private fun QualityPicker(title: String, selected: String, onSelect: (String) -> Unit) {
    Text(title, style = MaterialTheme.typography.labelLarge)
    listOf("original" to "Original", "320" to "Alta (320 kbps)", "192" to "Media (192 kbps)", "128" to "Ahorro (128 kbps)").forEach { (v, l) ->
        Row(Modifier.fillMaxWidth(), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
            RadioButton(selected == v, { onSelect(v) }); Text(l)
        }
    }
}

private fun fmtBytes(b: Long): String = when {
    b >= 1L shl 30 -> "%.1f GB".format(b / (1L shl 30).toDouble())
    b >= 1L shl 20 -> "%d MB".format(b shr 20)
    else -> "%d KB".format(b shr 10)
}

@Composable
private fun PlaybackLogDialog(onClose: () -> Unit) {
    val clip = androidx.compose.ui.platform.LocalClipboardManager.current
    var lines by remember { mutableStateOf(net.duomusic.app.player.PlaybackLog.recent()) }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text("Registro de reproducción") },
        text = {
            Column(Modifier.heightIn(max = 420.dp).verticalScroll(rememberScrollState())) {
                if (lines.isEmpty()) Text("Aún no hay eventos.")
                lines.forEach { l ->
                    Text(l, fontSize = 11.sp, lineHeight = 15.sp, fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace,
                        color = if ("⚠︎" in l) androidx.compose.ui.graphics.Color(0xFFFF9800) else MaterialTheme.colorScheme.onSurface,
                        modifier = Modifier.padding(vertical = 2.dp))
                }
            }
        },
        confirmButton = { TextButton({ clip.setText(androidx.compose.ui.text.AnnotatedString(net.duomusic.app.player.PlaybackLog.text())) }) { Text("Copiar") } },
        dismissButton = {
            Row {
                TextButton({ net.duomusic.app.player.PlaybackLog.clear(); lines = emptyList() }) { Text("Borrar") }
                TextButton(onClose) { Text("Cerrar") }
            }
        },
    )
}
