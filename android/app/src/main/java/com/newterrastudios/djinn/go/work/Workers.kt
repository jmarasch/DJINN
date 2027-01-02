package com.newterrastudios.djinn.go.work

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.content.pm.ServiceInfo
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.media3.common.util.UnstableApi
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.Data
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import com.newterrastudios.djinn.go.DjinnApp
import com.newterrastudios.djinn.go.R
import com.newterrastudios.djinn.go.data.ApiException
import com.newterrastudios.djinn.go.data.KIND_DOWNLOAD
import com.newterrastudios.djinn.go.data.DownloadBroken
import com.newterrastudios.djinn.go.data.FAILED
import com.newterrastudios.djinn.go.data.KIND_SMART
import com.newterrastudios.djinn.go.data.NoSpace
import com.newterrastudios.djinn.go.data.Offline
import com.newterrastudios.djinn.go.data.WAITING
import com.newterrastudios.djinn.go.data.Track
import com.newterrastudios.djinn.go.i18n.t
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.Json
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit

const val DOWNLOAD_TAG = "download"
private const val CHANNEL = "downloads"
private const val NOTIFICATION = 7

private fun Context.downloadNotice(text: String): ForegroundInfo {
    val manager = getSystemService(NotificationManager::class.java)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, t("download.channel"), NotificationManager.IMPORTANCE_LOW),
        )
    }
    val notice = NotificationCompat.Builder(this, CHANNEL)
        .setSmallIcon(R.drawable.ic_notification)
        .setContentTitle("DJINN GO")
        .setContentText(text)
        .setOngoing(true)
        .setSilent(true)
        .build()
    return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        ForegroundInfo(NOTIFICATION, notice, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
    } else {
        ForegroundInfo(NOTIFICATION, notice)
    }
}

/** A song that keeps breaking off part way is given up on after this many tries. */
private const val MOST_TRIES = 5

/** How often lists kept downloaded are compared with the server's. */
private const val LISTS_EVERY_MS = 60 * 60 * 1000L

/**
 * Fetches the songs lined up to be kept, one after another, then what offline
 * mode shows around them. What's lined up is in the app's own database, so
 * nothing is lost when Android or offline mode stops this part way.
 */
@UnstableApi
class DownloadWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    private val app get() = applicationContext as DjinnApp

    override suspend fun getForegroundInfo() = applicationContext.downloadNotice(t("download.songs"))

    override suspend fun doWork(): Result = oneAtATime.withLock {
        running = true
        try {
            takeOld()
            fetchAll()
        } catch (e: ApiException) {
            // The server is unwell, or the sign-in ended: later.
            if (app.account.scope == null) Result.success() else Result.retry()
        } catch (_: IOException) {
            stopped()
        } finally {
            running = false
        }
    }

    /** A song asked for before the app kept its own list. */
    private suspend fun takeOld() {
        val track = inputData.getString(TRACK) ?: return
        if (inputData.getString(SCOPE) == app.account.scope) app.offline.lineUp(listOf(Json.decodeFromString<Track>(track)))
    }

    /** Offline mode turned on by hand starts this again when it ends; a lost connection needs another try. */
    private fun stopped(): Result =
        if (app.offlineMode.now.value == Offline.Chosen) Result.success() else Result.retry()

    private suspend fun fetchAll(): Result {
        val server = app.account.scope ?: return Result.success()
        if (app.offlineMode.blocks()) return stopped()
        val dao = app.offline.dao
        if (!app.api.me().permissions.downloads) return Result.success()
        val keeping = dao.keeps(server).isNotEmpty()
        val age = System.currentTimeMillis() - app.prefs.listsChecked
        val due = age !in 0..(if (keeping) LISTS_EVERY_MS else 12 * LISTS_EVERY_MS)
        if (due && (keeping || dao.waiting(server) > 0 || dao.songs(server).isNotEmpty())) app.offline.updateLists()
        if (dao.waiting(server) > 0) runCatching { setForeground(getForegroundInfo()) }
        while (app.account.scope == server) {
            val next = dao.nextDownload(server) ?: break
            val title = next.title
            runCatching { setForeground(applicationContext.downloadNotice(t("download.one", "title" to title))) }
            val tries = next.tries + 1
            try {
                app.offline.fetch(app.offline.trackOf(next), next.kind)
                dao.finishDownload(server, next.id)
            } catch (e: ApiException) {
                when (e.status) {
                    404 -> dao.markDownload(server, next.id, FAILED, "gone", tries)
                    403 -> dao.markDownload(server, next.id, FAILED, "refused", tries)
                    401, 408, 429 -> throw e
                    else -> dao.markDownload(server, next.id, if (tries < MOST_TRIES) WAITING else FAILED, "server", tries)
                }
            } catch (_: NoSpace) {
                // The rest won't fit either.
                dao.failWaiting(server, "space")
            } catch (e: DownloadBroken) {
                // Called off by offline mode: not the song's fault.
                if (app.offlineMode.blocks()) throw e
                dao.markDownload(server, next.id, if (tries < MOST_TRIES) WAITING else FAILED, "broken", tries)
                // A lost connection breaks every song: wait for the next try.
                if (tries < MOST_TRIES) throw e
            }
        }
        app.offline.saveAround()
        return Result.success()
    }

    companion object {
        private const val TRACK = "track"
        private const val SCOPE = "scope"
        private const val NAME = "downloads"
        private const val DAILY = "downloads-regular"
        private val oneAtATime = Mutex()

        @Volatile
        private var running = false

        /** Songs to keep, added to what's already lined up. */
        fun enqueue(context: Context, tracks: List<Track>) {
            val app = context.applicationContext as DjinnApp
            app.background.launch {
                app.offline.lineUp(tracks)
                start(app)
            }
        }

        /** Without Wi-Fi only, going offline on mobile data would stop it there anyway. */
        private fun constraints(app: DjinnApp): Constraints {
            val free = app.prefs.wifiOnly || app.offlineMode.onMobile.value
            return Constraints.Builder()
                .setRequiredNetworkType(if (free) NetworkType.UNMETERED else NetworkType.CONNECTED)
                .build()
        }

        /**
         * Sets it going. One under way looks again when it's done, unless
         * [afresh], which starts over under the settings as they are now.
         */
        fun start(app: DjinnApp, afresh: Boolean = false) {
            if (app.offlineMode.now.value == Offline.Chosen) return
            val request = OneTimeWorkRequestBuilder<DownloadWorker>()
                .setConstraints(constraints(app))
                .addTag(DOWNLOAD_TAG)
                .build()
            val policy = if (running && !afresh) ExistingWorkPolicy.APPEND_OR_REPLACE else ExistingWorkPolicy.REPLACE
            WorkManager.getInstance(app).enqueueUniqueWork(NAME, policy, request)
        }

        /** Looks for songs added to lists kept downloaded, with the app closed too. */
        fun schedule(app: DjinnApp) {
            val request = PeriodicWorkRequestBuilder<DownloadWorker>(12, TimeUnit.HOURS)
                .setConstraints(constraints(app))
                .build()
            WorkManager.getInstance(app)
                .enqueueUniquePeriodicWork(DAILY, ExistingPeriodicWorkPolicy.UPDATE, request)
        }

        fun stop(app: DjinnApp) {
            WorkManager.getInstance(app).cancelUniqueWork(NAME)
        }
    }
}

/** Keeps what you play most on the phone, on Wi-Fi while charging. */
@UnstableApi
class SmartCacheWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    private val app get() = applicationContext as DjinnApp

    override suspend fun getForegroundInfo() =
        applicationContext.downloadNotice(t("download.smart"))

    override suspend fun doWork(): Result {
        val server = app.account.scope ?: return Result.success()
        // Offline mode: nothing may be asked, so nothing changes either.
        if (app.offlineMode.blocks()) return Result.success()
        app.offline.checkAccess()
        if (!app.prefs.smartCache) {
            removeSmart(server, keep = emptySet())
            return Result.success()
        }
        val me = try {
            app.api.me()
        } catch (_: IOException) {
            return Result.retry()
        }
        if (!me.permissions.downloads) return Result.success()
        val wanted = try {
            app.api.suggested()
        } catch (_: IOException) {
            return Result.retry()
        }
        runCatching { setForeground(getForegroundInfo()) }
        val limit = app.prefs.smartLimitMb * 1024L * 1024L
        var used = 0L
        val keep = mutableSetOf<Long>()
        for (track in wanted) {
            if (isStopped) return Result.retry()
            val song = try {
                app.offline.fetch(track, KIND_SMART)
            } catch (e: ApiException) {
                if (e.status in 400..499) continue
                return Result.retry()
            } catch (_: IOException) {
                return Result.retry()
            }
            if (song.kind == KIND_DOWNLOAD) continue
            used += song.bytes
            keep += track.id
            if (used >= limit) break
        }
        removeSmart(server, keep)
        // Their covers, albums and lyrics, for offline mode.
        DownloadWorker.start(app)
        return Result.success()
    }

    /** Songs in the player's queue stay too, until a later run finds them out of it. */
    private suspend fun removeSmart(server: String, keep: Set<Long>) {
        app.offline.dao.songs(server).filter { it.kind == KIND_SMART && it.id !in keep }.forEach {
            if (server to it.id in app.offline.queued) return@forEach
            File(it.path).delete()
            app.offline.dao.deleteSong(server, it.id)
        }
    }

    companion object {
        private const val NAME = "smart-cache"

        /** Once a day, on Wi-Fi while charging. */
        fun schedule(context: Context) {
            val constraints = Constraints.Builder()
                .setRequiredNetworkType(NetworkType.UNMETERED)
                .setRequiresCharging(true)
                .build()
            val request = PeriodicWorkRequestBuilder<SmartCacheWorker>(1, TimeUnit.DAYS)
                .setConstraints(constraints)
                .build()
            WorkManager.getInstance(context)
                .enqueueUniquePeriodicWork(NAME, ExistingPeriodicWorkPolicy.KEEP, request)
        }

        /** Now, from Settings, on any Wi-Fi. */
        fun runNow(context: Context) {
            val request = OneTimeWorkRequestBuilder<SmartCacheWorker>()
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.UNMETERED).build())
                .addTag(DOWNLOAD_TAG)
                .build()
            WorkManager.getInstance(context)
                .enqueueUniqueWork("$NAME-now", ExistingWorkPolicy.REPLACE, request)
        }
    }
}

/** Sends plays and likes from while offline, as soon as there's a network. */
@UnstableApi
class SyncWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val app = applicationContext as DjinnApp
        if (app.offlineMode.blocks()) return Result.success()
        return try {
            app.offline.sync()
            app.offline.checkAccess()
            app.offline.withdraw()
            if (app.api.me().permissions.downloads) {
                // A song picked by smart cache stays one.
                app.offline.changed().groupBy { it.kind }.forEach { (kind, songs) ->
                    app.offline.lineUp(songs.map { it.toTrack() }, kind)
                }
                DownloadWorker.start(app)
            }
            Result.success()
        } catch (_: IOException) {
            Result.retry()
        }
    }

    companion object {
        fun enqueue(context: Context) {
            // Offline mode sends it all when it ends.
            if ((context.applicationContext as DjinnApp).offlineMode.now.value != Offline.No) return
            val request = OneTimeWorkRequestBuilder<SyncWorker>()
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                .build()
            WorkManager.getInstance(context).enqueueUniqueWork("sync", ExistingWorkPolicy.REPLACE, request)
        }
    }
}
