package com.newterrastudios.djinn.go

import com.newterrastudios.djinn.go.data.offeredUpdate
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import com.newterrastudios.djinn.go.data.securityCode
import android.Manifest
import android.app.SearchManager
import android.content.Intent
import android.provider.MediaStore
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope
import androidx.media3.common.util.UnstableApi
import com.newterrastudios.djinn.go.player.CastState
import com.newterrastudios.djinn.go.player.PlayerState
import com.newterrastudios.djinn.go.player.Spectrum
import com.newterrastudios.djinn.go.work.SmartCacheWorker
import com.newterrastudios.djinn.go.work.SyncWorker
import com.newterrastudios.djinn.go.work.DownloadWorker
import com.newterrastudios.djinn.go.data.Offline
import com.newterrastudios.djinn.go.ui.LastPlace
import kotlinx.coroutines.flow.MutableSharedFlow
import com.newterrastudios.djinn.go.ui.ConnectScreen
import com.newterrastudios.djinn.go.ui.DjinnTheme
import com.newterrastudios.djinn.go.ui.MainScreen
import com.newterrastudios.djinn.go.ui.Nav
import com.newterrastudios.djinn.go.ui.blockId
import com.newterrastudios.djinn.go.ui.hasMilkDrop
import com.newterrastudios.djinn.go.ui.ownMilkPresets
import com.newterrastudios.djinn.go.data.MilkStore
import com.newterrastudios.djinn.go.ui.SignInScreen
import com.newterrastudios.djinn.go.i18n.t
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import java.io.IOException

@UnstableApi
class MainActivity : ComponentActivity() {
    private val app get() = application as DjinnApp
    private val player by lazy { PlayerState(app.api) }
    private val cast by lazy { CastState(this, player) }
    private val spokenRequests = MutableSharedFlow<String>(replay = 1, extraBufferCapacity = 1)

    private var asked = false
    private var asking: CompletableDeferred<Boolean>? = null
    private val askPermission =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            asking?.complete(granted)
        }

    /** Asks if it hasn't been granted, and says whether it is now. */
    private suspend fun ask(permission: String): Boolean {
        if (ContextCompat.checkSelfPermission(this, permission) == PackageManager.PERMISSION_GRANTED) {
            return true
        }
        val answer = CompletableDeferred<Boolean>()
        asking = answer
        askPermission.launch(permission)
        return answer.await()
    }

    /** Newer Android blocks the home network without this, even for plain sockets. */
    private suspend fun askLocalNetwork(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.BAKLAVA ||
            ask(Manifest.permission.ACCESS_LOCAL_NETWORK)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The phone's language may have changed since the app started.
        com.newterrastudios.djinn.go.i18n.Strings.load(this)
        enableEdgeToEdge()
        Spectrum.leadMs = app.prefs.visualsLeadMs
        Spectrum.intensity = app.prefs.visualsIntensity
        Spectrum.look = app.prefs.visualLook
        handle(intent)
        setContent {
            DjinnTheme {
                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                    Root()
                }
            }
        }
    }

    @OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
    @androidx.compose.runtime.Composable
    private fun Root() {
        val account = app.account
        val api = app.api
        val signedIn by account.signedIn.collectAsState()
        val server by account.current.collectAsState()
        val scope = rememberCoroutineScope()
        // A player for the Music Folder needs no server and no sign-in.
        val local by app.offlineMode.local.collectAsState()
        if (server == null && !local) {
            ConnectScreen(
                app.offlineMode,
                account,
                api,
                app.offline,
                ::askLocalNetwork,
                askCamera = { ask(Manifest.permission.CAMERA) },
            )
            return
        }
        if (!signedIn && !local) {
            SignInScreen(app.offlineMode, account, api, onChangeServer = account::leave)
            return
        }
        val offlineNow by app.offlineMode.now.collectAsState()
        val offlineOn = offlineNow != Offline.No
        val place = remember(account.scope) { LastPlace() }
        // Everything below belongs to one account on one server, and starts over on another,
        // or when offline mode changes where the screens get what they show.
        key(account.scope, offlineOn, local) {
        val nav = remember {
            Nav(
                api = api,
                player = player,
                offline = app.offline,
                prefs = app.prefs,
                cast = cast,
                server = account.scope.orEmpty(),
                address = account.server.orEmpty(),
                encrypted = account.pin != null || account.server?.startsWith("https://") == true,
                securityCode = account.pin?.let(::securityCode),
                serverName = account.serverName,
                updater = app.updater,
                milk = MilkStore(app.filesDir, api, account.scope.orEmpty()),
                milkDrop = hasMilkDrop(app),
                ownMilk = ownMilkPresets(app),
                switchServer = {
                    player.stop()
                    app.offlineMode.chooseLocal(false)
                    account.leave()
                },
                scope = lifecycleScope,
                signOut = {
                    player.stop()
                    scope.launch {
                        // Ends it on the server too, when the server can be reached.
                        try {
                            api.logout()
                        } catch (_: IOException) {
                        }
                        // Otherwise they stay, locked, for whoever signs back in.
                        if (app.prefs.keepRules.signOut != "keep") app.offline.deleteEverything()
                        account.signOut()
                    }
                },
                onOfflineChange = { SyncWorker.enqueue(this@MainActivity) },
                mode = app.offlineMode,
                offlineOn = offlineOn,
                place = place,
                folder = app.folder,
                local = local,
                playLocally = {
                    player.stop()
                    app.offlineMode.chooseLocal(true)
                    account.leave()
                },
                askStorage = {
                    Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q ||
                        ask(Manifest.permission.WRITE_EXTERNAL_STORAGE)
                },
            )
        }
        LaunchedEffect(Unit) {
            player.connect(this@MainActivity)
            // Once is enough, however often offline mode comes and goes.
            if (asked) return@LaunchedEffect
            asked = true
            if (!local) askLocalNetwork()
            // The music plays either way; this only decides the notification.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                ask(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
        LaunchedEffect(Unit) { player.followPosition() }
        // A TV fetches its songs from the server.
        LaunchedEffect(Unit) { if (offlineOn) cast.stop() }
        // A TV keeps playing what it was given until it's told otherwise.
        LaunchedEffect(Unit) {
            app.account.signedIn.drop(1).filter { !it }.collect { cast.stop() }
        }
        // Each time the app comes to the front, since it can stay open for days.
        LaunchedEffect(Unit) {
            lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
                nav.update = offeredUpdate(api.appRelease(), BuildConfig.VERSION_CODE.toLong())
            }
        }
        LaunchedEffect(Unit) {
            // Songs may have been copied to the folder meanwhile.
            lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { app.folder.look() }
        }
        LaunchedEffect(Unit) {
            // The admin may have renamed it since.
            api.hello()?.let {
                account.setServerName(it.name)
                nav.serverName = it.name
            }
        }
        LaunchedEffect(Unit) {
            nav.blocked.addAll(app.prefs.blocked + app.folder.blocked)
            try {
                app.offline.sync()
                val blocks = api.blocks().map { blockId(it.kind, it.ref) }
                nav.blocked.clear()
                nav.blocked.addAll(blocks + app.folder.blocked)
                app.prefs.blocked = blocks.toSet()
            } catch (_: IOException) {
                // Kept as last seen.
            }
        }
        LaunchedEffect(Unit) {
            nav.liked.addAll(app.prefs.likedIds + app.folder.likedIds)
            nav.likedAlbums.addAll(app.prefs.likedAlbumIds + app.folder.likedAlbumIds)
            nav.likedArtists.addAll(app.prefs.likedArtistIds + app.folder.likedArtistIds)
            nav.likedGenres.addAll(app.prefs.likedGenreKeys)
            try {
                // Hearts given offline first, or the server's list would take them back.
                app.offline.sync()
                val ids = api.likedIds()
                val liked = ids.tracks
                nav.liked.clear()
                nav.liked.addAll(liked + app.folder.likedIds)
                nav.likedAlbums.clear()
                nav.likedAlbums.addAll(ids.albums + app.folder.likedAlbumIds)
                nav.likedArtists.clear()
                nav.likedArtists.addAll(ids.artists + app.folder.likedArtistIds)
                nav.likedGenres.clear()
                nav.likedGenres.addAll(ids.genres)
                nav.saveLikes()
            } catch (_: IOException) {
                // Hearts stay as they were last seen.
            }
        }
        LaunchedEffect(Unit) {
            // Whether songs may stay on this phone, and anything to send from offline.
            app.offline.checkAccess()
            try {
                app.offline.sync()
            } catch (_: IOException) {
                // SyncWorker sends it when it can.
            }
            nav.canKeepSongs = try {
                val permissions = api.me().permissions
                nav.canShare = permissions.sharePlaylists
                permissions.downloads
            } catch (_: IOException) {
                app.offline.dao.songs(nav.server).isNotEmpty()
            }
            if (nav.canKeepSongs) {
                SmartCacheWorker.schedule(this@MainActivity)
                DownloadWorker.schedule(app)
            }
        }
        LaunchedEffect(Unit) {
            try {
                val prefs = api.prefs()
                nav.tapAction = prefs.tap
                nav.radioWander = prefs.radioWander
            } catch (_: IOException) {
                // A tap plays until the server says otherwise.
            }
        }
        LaunchedEffect(Unit) {
            app.offline.dao.songsFlow(nav.server).collect { songs ->
                nav.keptIds = songs.map { it.id }.toSet()
            }
        }
        LaunchedEffect(Unit) {
            // Replaces kept copies of songs whose file changed.
            SyncWorker.enqueue(this@MainActivity)
        }
        LaunchedEffect(Unit) {
            // "Play ... on DJINN GO" from the assistant.
            spokenRequests.collect { query ->
                // Dealt with: going offline or back mustn't play it again.
                spokenRequests.resetReplayCache()
                val found = try {
                    val results = api.search(query)
                    results.tracks.ifEmpty { results.described?.tracks.orEmpty() }
                } catch (_: IOException) {
                    app.offline.searchPlayable(nav.server, query).map { it.toTrack() }
                }.ifEmpty { app.folder.search(query).tracks }
                if (found.isEmpty()) nav.message = t("search.no_matches", "query" to query) else player.play(found)
            }
        }
        LaunchedEffect(Unit) {
            // Collected, not keyed on the value: clearing it mustn't cancel the load.
            snapshotFlow { nav.radioFor }.filterNotNull().collect { seed ->
                nav.radioFor = null
                try {
                    player.queueRadio(seed.id, api.radio(seed.id))
                } catch (_: IOException) {
                    player.error = t("player.radio_failed")
                }
            }
        }
        MainScreen(nav)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    private fun handle(intent: Intent?) {
        if (intent?.action == MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH) {
            intent.getStringExtra(SearchManager.QUERY)?.takeIf { it.isNotBlank() }?.let {
                spokenRequests.tryEmit(it)
            }
        }
    }

    override fun onDestroy() {
        player.disconnect()
        super.onDestroy()
    }
}
