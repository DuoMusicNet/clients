package net.duomusic.app

import android.app.Application
import net.duomusic.app.data.Api
import net.duomusic.app.data.Library

class DuoApp : Application(), coil.ImageLoaderFactory {
    val downloads by lazy {
        net.duomusic.app.data.Downloads(java.io.File(noBackupFilesDir, "downloads-v1"), api,
            getSystemService(android.os.storage.StorageManager::class.java))
    }
    internal val playlistCopies by lazy {
        net.duomusic.app.data.PlaylistCopies(this,api,downloads,
            kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.SupervisorJob()+kotlinx.coroutines.Dispatchers.Main.immediate))
    }
    /** Revalida el origen en cada salto, también para los pósteres privados. */
    override fun newImageLoader(): coil.ImageLoader = coil.ImageLoader.Builder(this)
        .okHttpClient {
            okhttp3.OkHttpClient.Builder().addNetworkInterceptor { chain ->
                val request=chain.request()
                val profile = api.session.profile
                val path = request.url.encodedPath
                val restricted = if (path.startsWith("/api/v1/catalog/artwork/")) profile.privateArtwork
                    else profile.standalone && path.startsWith("/api/v1/")
                val credential = if (restricted) api.session.authorization(request.url) else null
                val builder=request.newBuilder().removeHeader("Authorization")
                if (credential!=null) builder.header("Authorization","Bearer $credential")
                chain.proceed(builder.build())
            }.build()
        }
        .memoryCache { coil.memory.MemoryCache.Builder(this).maxSizePercent(0.10).build() }
        .diskCache { coil.disk.DiskCache.Builder().directory(java.io.File(cacheDir, "covers-v1")).maxSizeBytes(128L * 1024 * 1024).build() }
        .respectCacheHeaders(true)
        .build()
    lateinit var api: Api
    lateinit var library: Library
    /** Caché de audio en disco (LRU, 1 GB): lo que se descarga mientras suena se conserva para repetirlo sin red. */
    @androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
    val audioCache: androidx.media3.datasource.cache.SimpleCache by lazy {
        androidx.media3.datasource.cache.SimpleCache(
            java.io.File(cacheDir, "audio"), androidx.media3.datasource.cache.LeastRecentlyUsedCacheEvictor(1024L * 1024 * 1024),
            androidx.media3.database.StandaloneDatabaseProvider(this),
        )
    }

    /** Bucles de las carátulas animadas (HLS público, LRU 200 MB): al repetir un álbum se ven al momento y sin red. */
    @androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
    val motionCache: androidx.media3.datasource.cache.SimpleCache by lazy {
        androidx.media3.datasource.cache.SimpleCache(
            java.io.File(cacheDir, "motion"), androidx.media3.datasource.cache.LeastRecentlyUsedCacheEvictor(200L * 1024 * 1024),
            androidx.media3.database.StandaloneDatabaseProvider(this),
        )
    }

    /** Estado de UI y controlador de reproducción únicos: no se pierden al rotar ni al recrearse la Activity. */
    val appState: net.duomusic.app.ui.AppState by lazy { net.duomusic.app.ui.AppState(net.duomusic.app.player.PlayerController(this)) }

    override fun onCreate() {
        super.onCreate()
        instance = this
        net.duomusic.app.ui.SysAnim.init(this)
        api = Api(this)
        library = Library(this)
    }

    companion object { lateinit var instance: DuoApp }
}
