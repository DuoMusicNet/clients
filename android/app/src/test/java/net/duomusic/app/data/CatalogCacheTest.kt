package net.duomusic.app.data

import kotlinx.coroutines.*
import org.junit.Assert.*
import org.junit.Test
import java.nio.file.Files
import java.util.concurrent.atomic.AtomicInteger

class CatalogCacheTest {
    private fun runCase(block: suspend (java.io.File, CoroutineScope) -> Unit) = runBlocking {
        val dir = Files.createTempDirectory("catalog-test").toFile()
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try { withTimeout(10_000) { block(dir, scope) } }
        finally { scope.cancel(); dir.deleteRecursively() }
    }

    @Test fun freshCacheSurvivesRestart() = runCase { dir, scope ->
        val cache = CatalogCache(dir, scope, now = { 1000 })
        assertEquals("lists", cache.get("daily", 500) { "lists" })
        val restarted = CatalogCache(dir, scope, now = { 1200 })
        assertEquals("lists", restarted.get("daily", 500) { error("Unexpected network") })
    }

    @Test fun staleValueReturnsBeforeRefreshCompletes() = runCase { dir, scope ->
        var now = 1000L
        val cache = CatalogCache(dir, scope, now = { now })
        cache.get("daily", 100) { "yesterday" }
        now = 2000
        val entered = CompletableDeferred<Unit>(); val release = CompletableDeferred<Unit>()
        val value = cache.get("daily", 100) { entered.complete(Unit); release.await(); "today" }
        assertEquals("yesterday", value)
        entered.await(); release.complete(Unit)
        assertEquals("today", cache.get("daily", 100, force = true) { "today" })
    }

    @Test fun concurrentMissesShareOneRequest() = runCase { dir, scope ->
        val cache = CatalogCache(dir, scope)
        val calls = AtomicInteger(); val release = CompletableDeferred<Unit>()
        val requests = (1..12).map { scope.async {
            cache.get("playlist", 60000) { calls.incrementAndGet(); release.await(); "tracks" }
        } }
        while (calls.get() == 0) delay(5)
        delay(50); release.complete(Unit)
        assertTrue(requests.awaitAll().all { it == "tracks" })
        assertEquals(1, calls.get())
    }

    @Test fun expiredCopyRequiresNetwork() = runCase { dir, scope ->
        CatalogCache(dir, scope, now = { 1000 }, maxStale = 100).get("daily", 50) { "old" }
        assertEquals("new", CatalogCache(dir, scope, now = { 2000 }, maxStale = 100).get("daily", 50) { "new" })
    }

    @Test fun diskFailureDoesNotBreakSuccessfulNetwork() = runCase { dir, scope ->
        val notADirectory = java.io.File(dir, "file").apply { writeText("occupied") }
        assertEquals("tracks", CatalogCache(notADirectory, scope).get("playlist", 100) { "tracks" })
    }

    @Test fun diskCacheIsBounded() = runCase { dir, scope ->
        val cache = CatalogCache(dir, scope, maxEntries = 3, maxBytes = 500)
        repeat(12) { n -> cache.get("playlist-$n", 100) { "tracks-$n" } }
        val files = dir.listFiles()!!.filter { it.extension == "json" }
        assertTrue(files.size <= 3)
        assertTrue(files.sumOf { it.length() } <= 500)
        assertFalse(dir.listFiles()!!.any { it.extension == "tmp" })
    }
}
