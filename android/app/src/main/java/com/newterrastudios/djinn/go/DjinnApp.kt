package com.newterrastudios.djinn.go

import com.newterrastudios.djinn.go.data.AppUpdater
import android.app.Application
import androidx.media3.common.util.UnstableApi
import androidx.media3.database.StandaloneDatabaseProvider
import androidx.media3.datasource.cache.LeastRecentlyUsedCacheEvictor
import androidx.media3.datasource.cache.SimpleCache
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.network.okhttp.OkHttpNetworkFetcherFactory
import com.newterrastudios.djinn.go.data.Account
import com.newterrastudios.djinn.go.data.GoApi
import com.newterrastudios.djinn.go.data.MusicFolder
import com.newterrastudios.djinn.go.data.Offline
import com.newterrastudios.djinn.go.data.OfflineMode
import com.newterrastudios.djinn.go.data.OfflineStore
import com.newterrastudios.djinn.go.data.PhoneLibrary
import com.newterrastudios.djinn.go.data.Prefs
import com.newterrastudios.djinn.go.work.DownloadWorker
import com.newterrastudios.djinn.go.work.SyncWorker
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import java.io.File

/** How much the recent cache keeps of what you've played. */
private const val RECENT_CACHE_BYTES = 2L * 1024 * 1024 * 1024

@UnstableApi
class DjinnApp : Application(), SingletonImageLoader.Factory {
    override fun onCreate() {
        super.onCreate()
        com.newterrastudios.djinn.go.i18n.Strings.load(this)
        // Its library answers in offline mode, from the first thing asked.
        offline
        folder
        background.launch {
            offlineMode.now.drop(1).collect { now ->
                if (now != Offline.No) {
                    api.hangUp()
                } else if (account.token != null) {
                    // What happened meanwhile goes out, and waiting downloads carry on.
                    SyncWorker.enqueue(this@DjinnApp)
                    DownloadWorker.start(this@DjinnApp)
                }
            }
        }
    }

    /** For work that belongs to no screen. */
    val background = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    val offlineMode by lazy { OfflineMode(this) }

    val account by lazy { Account(this) }
    val api by lazy { GoApi(account, offlineMode).also { it.onUnreachable = { seeker.lost() } } }
    /** Follows the server in use to a new address on the network. */
    val seeker by lazy { com.newterrastudios.djinn.go.data.ServerSeeker(this, account) { !offlineMode.blocks() } }
    val prefs by lazy { Prefs(this) { account.scope.orEmpty() } }
    val offline by lazy {
        OfflineStore(this, account, api, prefs).also {
            api.keptArt = it::keptArt
            api.phone = PhoneLibrary(it, prefs)
        }
    }
    /** Music on this phone that isn't any server's. */
    val folder by lazy { MusicFolder(this, background).also { api.folder = it } }
    val updater by lazy { AppUpdater(this, api, account) }

    /** Songs as they were streamed, oldest dropped past the limit. */
    val recentCache by lazy {
        SimpleCache(
            File(cacheDir, "songs"),
            LeastRecentlyUsedCacheEvictor(RECENT_CACHE_BYTES),
            StandaloneDatabaseProvider(this),
        )
    }

    override fun newImageLoader(context: PlatformContext): ImageLoader =
        ImageLoader.Builder(context)
            .components { add(OkHttpNetworkFetcherFactory(callFactory = { api.http })) }
            .build()
}
