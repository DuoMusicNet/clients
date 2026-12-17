package net.duomusic.app.data

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import net.duomusic.app.DuoApp

/** No credentials, account names, server URLs or track IDs in WorkManager. */
class PlaylistSyncWorker(context:Context,params:WorkerParameters):CoroutineWorker(context,params) {
    companion object {
        private const val WORK = "duomusic-playlists-v1"
        internal fun scopeKey(profile:String) =
            MessageDigest.getInstance("SHA-256").digest(profile.toByteArray()).joinToString("") { "%02x".format(it) }
        internal fun schedule(context:Context,profile:String) {
            val constraints=Constraints.Builder().setRequiredNetworkType(NetworkType.UNMETERED)
                .setRequiresBatteryNotLow(true).setRequiresStorageNotLow(true).build()
            val request=PeriodicWorkRequestBuilder<PlaylistSyncWorker>(6,TimeUnit.HOURS)
                .setConstraints(constraints)
                .setInputData(workDataOf("profile" to scopeKey(profile))).build()
            WorkManager.getInstance(context).enqueueUniquePeriodicWork(WORK, ExistingPeriodicWorkPolicy.UPDATE,request)
        }
        internal fun cancel(context:Context) {
            WorkManager.getInstance(context).cancelUniqueWork(WORK)
        }
    }

    override suspend fun doWork():Result {
        val app = applicationContext as DuoApp
        val api = app.api
        val expected = inputData.getString("profile") ?: return Result.failure()
        val generation = api.generation
        fun valid() = generation==api.generation && app.downloads.allowed && scopeKey(api.profileKey)==expected
        if(!valid())return Result.success()
        if(api.isMetered)return retryLater()
        return try {
            when(api.checkSession()) {
                Api.Session.Invalid -> return Result.success()
                Api.Session.Offline -> return retryLater()
                Api.Session.Valid -> if(!valid())return Result.success()
            }
            val done=withTimeoutOrNull(8*60_000L) {
                withContext(Dispatchers.Main.immediate) {
                    if(!valid())return@withContext true
                    app.downloads.bind()
                    app.playlistCopies.bind(fromWorker=true)
                    app.playlistCopies.backgroundRefresh(generation,expected)
                }
            }
            if(done==true || !valid())Result.success() else retryLater()
        }catch(e:CancellationException){throw e}
        catch(_:Exception){retryLater()}
    }
    private fun retryLater() = if(runAttemptCount<3)Result.retry() else Result.success()
}
