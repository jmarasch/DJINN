package com.newterrastudios.djinn.go.player

import com.newterrastudios.djinn.go.data.parseKeptMediaId
import android.app.PendingIntent
import androidx.media3.session.SessionError
import android.content.Intent
import android.os.Process
import android.os.SystemClock
import androidx.core.net.toUri
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.Timeline
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSourceBitmapLoader
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.datasource.cache.CacheDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
import androidx.media3.exoplayer.audio.TeeAudioProcessor
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.CacheBitmapLoader
import androidx.media3.session.LibraryResult
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import androidx.media3.exoplayer.upstream.LoadErrorHandlingPolicy
import androidx.media3.session.MediaLibraryService
import androidx.media3.session.MediaSession
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionCommands
import androidx.media3.session.SessionResult
import android.os.Bundle
import com.google.common.collect.ImmutableList
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.newterrastudios.djinn.go.DjinnApp
import com.newterrastudios.djinn.go.MainActivity
import com.newterrastudios.djinn.go.data.PlayLinks
import com.newterrastudios.djinn.go.data.ResumeSave
import com.newterrastudios.djinn.go.data.PendingPlay
import com.newterrastudios.djinn.go.data.Track
import com.newterrastudios.djinn.go.data.isFolderId
import com.newterrastudios.djinn.go.data.isOfflineMode
import com.newterrastudios.djinn.go.data.scopeOf
import com.newterrastudios.djinn.go.work.SyncWorker
import com.newterrastudios.djinn.go.i18n.t
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.guava.future
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.util.concurrent.ConcurrentHashMap

/** How the player names a song; it becomes a real link only when it's fetched. */
internal const val TRACK_SCHEME = "djinn"
/** The app's own "Skip, play less": reports the song as one to play less, then skips it. */
internal val SKIP_PLAY_LESS = SessionCommand("djinn.SKIP_PLAY_LESS", Bundle.EMPTY)
private const val SAVE_EVERY_MS = 15_000L
/** Links work for a few hours on the server; a fresh one well before that. */
private const val LINK_LIFE_MS = 60 * 60 * 1000L

private class HeldLink(val links: PlayLinks, val at: Long)

/**
 * Plays songs in the background, with lock screen and headphone controls, and
 * keeps GO told what was played and where it stopped.
 *
 * Fetching goes cache first, so a song played before needs neither a link nor
 * the network. Its cache key is the song, not the link, since links change.
 */
@UnstableApi
class PlaybackService : MediaLibraryService() {
    private val app get() = application as DjinnApp
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    /** Telling the server what happened outlives the service. */
    private val reports = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var reporter: Reporter? = null
    private var cacheAhead: CacheAhead? = null
    private var talkOverFocus: TalkOverFocus? = null
    private val links = ConcurrentHashMap<Long, HeldLink>()
    private var session: MediaLibrarySession? = null
    private val searches = ConcurrentHashMap<String, List<Track>>()
    private var ticking: Job? = null

    /** The song being heard, and how much of it, for the play report. */
    private var hearing: Long? = null
    /** Which account that song belongs to, when it's not the one in use. */
    private var hearingFor: String? = null
    private var heardMs = 0L
    private var lastTick = 0L
    private var lastSave = 0L

    override fun onCreate() {
        super.onCreate()
        // The same song number is another song on another server.
        scope.launch {
            app.account.current.collect {
                links.clear()
                searches.clear()
            }
        }
        // However a sign-in ends, here or from the server, the music ends with
        // it. A dead one shows within SAVE_EVERY_MS, when saving the place fails.
        scope.launch {
            app.account.signedIn.drop(1).filter { !it }.collect {
                session?.player?.run {
                    stop()
                    clearMediaItems()
                }
            }
        }
        val network = OkHttpDataSource.Factory(app.api.http)
        val resolving = ResolvingDataSource.Factory(network) { spec ->
            if (spec.uri.scheme != TRACK_SCHEME) return@Factory spec
            val id = spec.uri.lastPathSegment?.toLongOrNull() ?: return@Factory spec
            // Queued on another server: its number is a different song on this one.
            val scope = spec.key?.let(::parseSongKey)?.first
            if (scope != app.account.scope && app.account.servers.value.any { scopeOf(it) == scope }) {
                throw IOException("this song is on another server")
            }
            spec.withUri((app.account.server + link(id).url).toUri())
        }
        val caching = CacheDataSource.Factory()
            .setCache(app.recentCache)
            .setUpstreamDataSourceFactory(resolving)
            .setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR)
        // Kept songs are plain files; everything else goes through the cache.
        val reading = DefaultDataSource.Factory(this, caching)
        val sources = DataSource.Factory {
            ResolvingDataSource(reading.createDataSource(), KeptResolver(app.offline, app.folder))
        }
        GoEqualizer.settings = app.prefs.equalizer
        val renderers = object : DefaultRenderersFactory(this) {
            override fun buildAudioSink(
                context: android.content.Context,
                enableFloatOutput: Boolean,
                enableAudioOutputPlaybackParameters: Boolean,
            ): AudioSink = DefaultAudioSink.Builder(context)
                .setEnableFloatOutput(enableFloatOutput)
                .setEnableAudioOutputPlaybackParameters(enableAudioOutputPlaybackParameters)
                .setAudioProcessors(arrayOf(EqualizerProcessor(), TeeAudioProcessor(Spectrum)))
                .build()
        }
        val attributes = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
            .build()
        val player = ExoPlayer.Builder(this, renderers)
            .setMediaSourceFactory(
                DefaultMediaSourceFactory(this)
                    .setDataSourceFactory(sources)
                    .setLoadErrorHandlingPolicy(OfflinePolicy()),
            )
            .setAudioAttributes(attributes, true)
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .build()
        reporter = Reporter(player).also(player::addListener)
        player.addListener(OfflineSkipper(player) { app.folder.look(asked = true) })
        cacheAhead = CacheAhead(scope, caching, { app.prefs.cacheAhead }) { mediaId ->
            val id = mediaId.toLongOrNull()
            // Kept songs, here or for another server, play from their files, and so does the Music Folder.
            if (id == null || isFolderId(id) || app.offline.local(id) != null) null else trackKey(app.account.scope, mediaId)
        }.also(player::addListener)
        val focus = TalkOverFocus(this, player).also(player::addListener)
        talkOverFocus = focus
        scope.launch {
            app.prefs.talkOverChoice.collect { choice ->
                player.setAudioAttributes(attributes, choice == TalkOver.LOWER)
                focus.choose(choice)
            }
        }
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        session = MediaLibrarySession.Builder(this, player, Callback())
            .setSessionActivity(open)
            .setBitmapLoader(
                CacheBitmapLoader(
                    // Song pictures are content:// addresses (ArtProvider); others the web.
                    DataSourceBitmapLoader.Builder(this)
                        .setDataSourceFactory(DefaultDataSource.Factory(this, network))
                        .build(),
                ),
            )
            .build()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo) = session

    /** Swiping the app away leaves music playing; with nothing playing, it ends. */
    override fun onTaskRemoved(rootIntent: Intent?) {
        val player = session?.player
        if (player == null || !player.playWhenReady || player.mediaItemCount == 0) stopSelf()
    }

    override fun onDestroy() {
        cacheAhead?.stop()
        reporter?.finish()
        app.offline.queued = emptySet()
        talkOverFocus?.release()
        session?.run {
            player.release()
            release()
        }
        session = null
        scope.cancel()
        super.onDestroy()
    }

    /** Blocks: only from the player's loading thread. */
    private fun link(id: Long): PlayLinks {
        val held = links[id]
        val now = SystemClock.elapsedRealtime()
        if (held != null && now - held.at < LINK_LIFE_MS) return held.links
        val fresh = app.api.playLinksBlocking(id)
        links[id] = HeldLink(fresh, now)
        scope.launch { session?.player?.let { applyGain(it) } }
        return fresh
    }

    /** Even loudness from the server's ReplayGain. A device can only turn down. */
    private fun applyGain(player: Player) {
        val mediaId = player.currentMediaItem?.mediaId
        val elsewhere = mediaId?.let(::parseKeptMediaId)
        if (elsewhere != null) {
            scope.launch {
                val kept = app.offline.keptElsewhere(elsewhere.first, elsewhere.second) ?: return@launch
                if (player.currentMediaItem?.mediaId == mediaId) player.volume = kept.gain.coerceIn(0f, 1f)
            }
            return
        }
        val id = mediaId?.toLongOrNull() ?: return
        if (isFolderId(id)) {
            scope.launch {
                val gain = app.folder.gain(id)
                if (player.currentMediaItem?.mediaId == mediaId) player.volume = gain
            }
            return
        }
        val held = links[id]
        if (held != null) {
            player.volume = held.links.gain.coerceIn(0f, 1f)
            return
        }
        // Played from a kept copy or the cache, so nothing has asked the server yet.
        scope.launch {
            val kept = app.offline.local(id)
            if (kept != null) {
                if (player.currentMediaItem?.mediaId?.toLongOrNull() == id) {
                    player.volume = kept.gain.coerceIn(0f, 1f)
                }
                return@launch
            }
            val fresh = runCatching { app.api.playLinks(id) }.getOrNull() ?: return@launch
            links[id] = HeldLink(fresh, SystemClock.elapsedRealtime())
            if (player.currentMediaItem?.mediaId?.toLongOrNull() == id) {
                player.volume = fresh.gain.coerceIn(0f, 1f)
            }
        }
    }

    private inner class Reporter(private val player: Player) : Player.Listener {
        override fun onEvents(player: Player, events: Player.Events) {
            val item = player.currentMediaItem?.mediaMetadata
            NowPlayingWidget.show(
                this@PlaybackService,
                item?.title?.toString(),
                item?.artist?.toString(),
                player.isPlaying,
            )
        }

        override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
            report()
            listen(mediaItem?.mediaId)
            applyGain(player)
            save()
        }

        override fun onPlaybackStateChanged(playbackState: Int) {
            if (playbackState == Player.STATE_ENDED) report()
        }

        /** Songs added, moved or taken out: other devices carry on with this order. */
        override fun onTimelineChanged(timeline: Timeline, reason: Int) {
            if (reason == Player.TIMELINE_CHANGE_REASON_PLAYLIST_CHANGED) {
                app.offline.queued = (0 until player.mediaItemCount).mapNotNullTo(HashSet()) {
                    player.getMediaItemAt(it).localConfiguration?.customCacheKey?.let(::parseSongKey)
                }
                save()
            }
        }

        /** The service is going away. */
        fun finish() {
            report()
            save()
        }

        override fun onIsPlayingChanged(isPlaying: Boolean) {
            ticking?.cancel()
            if (!isPlaying) {
                count()
                save()
                return
            }
            listen(player.currentMediaItem?.mediaId)
            lastTick = SystemClock.elapsedRealtime()
            ticking = scope.launch {
                while (isActive) {
                    delay(1000)
                    count()
                    if (SystemClock.elapsedRealtime() - lastSave > SAVE_EVERY_MS) save()
                }
            }
        }

        private fun listen(mediaId: String?) {
            val elsewhere = mediaId?.let(::parseKeptMediaId)
            hearing = elsewhere?.second ?: mediaId?.toLongOrNull()
            hearingFor = elsewhere?.first
        }

        private fun count() {
            val now = SystemClock.elapsedRealtime()
            if (lastTick != 0L) heardMs += now - lastTick
            lastTick = if (player.isPlaying) now else 0L
        }

        /**
         * "Skip, play less": the song counts against itself, then the next one
         * plays. With nothing after it, the player empties: nothing playing.
         */
        fun skipPlayLess() {
            count()
            // Counts as heard for a moment at least, so the report isn't dropped.
            if (heardMs <= 0) heardMs = 1
            report(playLess = true)
            // Reported: the song change that follows mustn't report it again.
            hearing = null
            hearingFor = null
            if (player.hasNextMediaItem()) {
                player.seekToNextMediaItem()
            } else {
                player.stop()
                player.clearMediaItems()
            }
        }

        private fun report(playLess: Boolean = false) {
            count()
            val id = hearing
            val ms = heardMs
            heardMs = 0
            lastTick = if (player.isPlaying) SystemClock.elapsedRealtime() else 0L
            if (id == null || ms <= 0) return
            val at = System.currentTimeMillis()
            // Another server's song: it hears about it when that server is next in use.
            hearingFor?.let { other ->
                reports.launch {
                    app.offline.dao.addPlay(
                        PendingPlay(server = other, trackId = id, msPlayed = ms, at = at, playLess = playLess),
                    )
                }
                return
            }
            val server = app.account.scope
            reports.launch {
                try {
                    app.api.reportPlay(id, ms, at, playLess)
                } catch (e: IOException) {
                    // Not reachable: it goes when it can. The server saying no is final.
                    if (e !is com.newterrastudios.djinn.go.data.ApiException && server != null) {
                        app.offline.dao.addPlay(
                            PendingPlay(server = server, trackId = id, msPlayed = ms, at = at, playLess = playLess),
                        )
                        SyncWorker.enqueue(this@PlaybackService)
                    }
                }
            }
        }

        private fun save() {
            lastSave = SystemClock.elapsedRealtime()
            val all = (0 until player.mediaItemCount).map { player.getMediaItemAt(it).mediaId.toLongOrNull() }
            // Another server's song means nothing to this one, so that's not where to carry on from.
            val current = all.getOrNull(player.currentMediaItemIndex) ?: return
            // The server and the Music Folder each hear only about their own songs.
            val inFolder = isFolderId(current)
            val items = all.map { id -> id?.takeIf { isFolderId(it) == inFolder } }
            val queue = items.filterNotNull()
            val at = items.take(player.currentMediaItemIndex).count { it != null }
            val save = ResumeSave(queue, at, player.currentPosition)
            if (inFolder) {
                app.folder.saveResume(save)
                return
            }
            app.folder.playedLast = false
            app.prefs.resume = save
            reports.launch { runCatching { app.api.saveResume(save) } }
        }
    }

    private inner class Callback : MediaLibrarySession.Callback {
        /**
         * Android lets any app on the phone connect, as play and pause buttons
         * of its own for example. Those keep working, but only the app itself,
         * the car, the watch and the system see what's in the library or choose
         * what plays.
         */
        override fun onConnect(
            session: MediaSession,
            controller: MediaSession.ControllerInfo,
        ): MediaSession.ConnectionResult {
            val full = controller.uid == Process.myUid() ||
                controller.uid == Process.SYSTEM_UID ||
                controller.isTrusted ||
                session.isAutoCompanionController(controller) ||
                session.isAutomotiveController(controller) ||
                session.isMediaNotificationController(controller) ||
                mayBrowse(controller.packageName)
            if (controller.uid == Process.myUid()) {
                // Not built from super.onConnect: that is a stand-in with empty
                // lists, filled in by Media3 only when passed back unchanged.
                // Copying its lists left the app's own screens unable to play.
                return MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                    .setAvailableSessionCommands(
                        MediaSession.ConnectionResult.DEFAULT_SESSION_AND_LIBRARY_COMMANDS
                            .buildUpon().add(SKIP_PLAY_LESS).build(),
                    )
                    .setAvailablePlayerCommands(MediaSession.ConnectionResult.DEFAULT_PLAYER_COMMANDS)
                    .build()
            }
            if (full) return super.onConnect(session, controller)
            return MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                .setAvailableSessionCommands(SessionCommands.EMPTY)
                .setAvailablePlayerCommands(REMOTE_BUTTONS)
                .build()
        }

        override fun onCustomCommand(
            session: MediaSession,
            controller: MediaSession.ControllerInfo,
            customCommand: SessionCommand,
            args: Bundle,
        ): ListenableFuture<SessionResult> {
            if (customCommand.customAction != SKIP_PLAY_LESS.customAction) {
                return super.onCustomCommand(session, controller, customCommand, args)
            }
            reporter?.skipPlayLess()
            return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
        }

        /**
         * Controllers only send which song; here it gets how to fetch it. A
         * voice request sends words instead, and plays what they find. The car
         * sends just an id, so the rest is looked up.
         */
        override fun onAddMediaItems(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            mediaItems: MutableList<MediaItem>,
        ): ListenableFuture<MutableList<MediaItem>> = scope.future {
            mediaItems.flatMap { item ->
                val query = item.requestMetadata.searchQuery
                when {
                    query != null -> spoken(query).map { playable(it.toMediaItem(app.api)) }
                    parseKeptMediaId(item.mediaId) != null && item.mediaMetadata.title == null -> {
                        val (other, id) = parseKeptMediaId(item.mediaId) ?: return@flatMap emptyList()
                        listOfNotNull(app.offline.keptElsewhere(other, id)?.let { playable(it.toKeptItem()) })
                    }
                    item.mediaMetadata.title == null -> {
                        val id = item.mediaId.toLongOrNull()
                        val track = id?.let { runCatching { app.api.track(it) }.getOrNull() }
                            ?: id?.let { app.offline.local(it)?.toTrack() }
                        listOfNotNull(track?.let { playable(it.toMediaItem(app.api)) })
                    }
                    else -> listOf(playable(item))
                }
            }.toMutableList()
        }

        // What Android Auto browses: lately played, downloads, playlists, albums.
        override fun onGetLibraryRoot(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            params: LibraryParams?,
        ) = Futures.immediateFuture(LibraryResult.ofItem(folder(ROOT, "DJINN GO"), params))

        override fun onGetChildren(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            parentId: String,
            page: Int,
            pageSize: Int,
            params: LibraryParams?,
        ) = scope.future<LibraryResult<ImmutableList<MediaItem>>> {
            LibraryResult.ofItemList(ImmutableList.copyOf(children(parentId).page(page, pageSize)), params)
        }

        override fun onGetItem(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            mediaId: String,
        ) = scope.future<LibraryResult<MediaItem>> {
            val elsewhere = parseKeptMediaId(mediaId)
            val kept = elsewhere?.let { app.offline.keptElsewhere(it.first, it.second) }
            val id = mediaId.toLongOrNull()
            val track = id?.let { runCatching { app.api.track(it) }.getOrNull() }
            if (kept != null) {
                LibraryResult.ofItem(kept.toKeptItem(), null)
            } else if (track != null) {
                LibraryResult.ofItem(track.toMediaItem(app.api), null)
            } else {
                LibraryResult.ofError(SessionError.ERROR_BAD_VALUE)
            }
        }

        override fun onSearch(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            query: String,
            params: LibraryParams?,
        ) = scope.future<LibraryResult<Void>> {
            val found = spoken(query)
            searches[query] = found
            session.notifySearchResultChanged(browser, query, found.size, params)
            LibraryResult.ofVoid()
        }

        override fun onGetSearchResult(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            query: String,
            page: Int,
            pageSize: Int,
            params: LibraryParams?,
        ) = scope.future<LibraryResult<ImmutableList<MediaItem>>> {
            val found = searches[query] ?: spoken(query)
            LibraryResult.ofItemList(ImmutableList.copyOf(found.page(page, pageSize).map { it.toMediaItem(app.api) }), params)
        }

        /** Headphones or the car asking to play with nothing loaded: where GO left off. */
        override fun onPlaybackResumption(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            isForPlayback: Boolean,
        ): ListenableFuture<MediaSession.MediaItemsWithStartPosition> = scope.future {
            val resume = app.api.resume() ?: throw UnsupportedOperationException("Nothing to resume")
            MediaSession.MediaItemsWithStartPosition(
                resume.songs.map { playable(it.toMediaItem(app.api)) },
                resume.position.coerceIn(0, resume.songs.lastIndex),
                resume.positionMs,
            )
        }
    }

    /** Songs for spoken or typed words, or from what's kept without a server. */
    private suspend fun spoken(query: String): List<Track> {
        val server = app.account.scope
        if (server == null && !local) return emptyList()
        return try {
            val found = app.api.search(query)
            found.tracks.ifEmpty { found.described?.tracks.orEmpty() }
        } catch (_: IOException) {
            server?.let { app.offline.searchPlayable(it, query) }.orEmpty().map { it.toTrack() }
        }.ifEmpty { app.folder.search(query).tracks }
    }

    private fun folder(id: String, title: String): MediaItem = MediaItem.Builder()
        .setMediaId(id)
        .setMediaMetadata(
            androidx.media3.common.MediaMetadata.Builder()
                .setTitle(title)
                .setIsBrowsable(true)
                .setIsPlayable(false)
                .build(),
        )
        .build()

    /** A player for the Music Folder, with no server. */
    private val local get() = app.offlineMode.local.value

    private suspend fun children(parent: String): List<MediaItem> {
        val api = app.api
        val scope = app.account.scope
        if (scope == null && !local) return emptyList()
        val server = scope.orEmpty()
        val music = app.folder
        return try {
            when {
                parent == ROOT -> listOfNotNull(
                    folder(RECENT, t("go.played_lately")),
                    if (local) null else folder(KEPT, t("kept.on_this_phone")),
                    folder(PLAYLISTS, t("nav.playlists")),
                    folder(ALBUMS, t("library.albums")),
                    when {
                        local -> folder(FOLDER_SONGS, t("library.songs"))
                        music.chosen -> folder(FOLDER, t("mf.title"))
                        else -> null
                    },
                )
                parent == FOLDER -> listOf(
                    folder(FOLDER_SONGS, t("library.songs")),
                    folder(FOLDER_PLAYLISTS, t("nav.playlists")),
                ) + music.albums("name", "all", 0).items.map { folder("$ALBUM_PREFIX${it.id}", it.title) }
                parent == FOLDER_SONGS -> music.everySong().map { it.toMediaItem(api) }
                parent == FOLDER_PLAYLISTS -> music.playlists().map { folder("$PLAYLIST_PREFIX${it.id}", it.name) }
                parent == RECENT -> api.home().recent.map { it.toMediaItem(api) }
                parent == KEPT -> keptForCar(server)
                parent == PLAYLISTS -> api.playlists().map { folder("$PLAYLIST_PREFIX${it.id}", it.name) }
                parent == ALBUMS -> api.albums("name", "all", 0).items.map { folder("$ALBUM_PREFIX${it.id}", it.title) }
                parent.startsWith(PLAYLIST_PREFIX) ->
                    api.playlist(parent.removePrefix(PLAYLIST_PREFIX).toLong()).songs.map { it.toMediaItem(api) }
                parent.startsWith(ALBUM_PREFIX) ->
                    api.album(parent.removePrefix(ALBUM_PREFIX).toLong()).tracks.map { it.toMediaItem(api) }
                else -> emptyList()
            }
        } catch (_: IOException) {
            // Away from the server, the car still has what's kept here.
            when (parent) {
                ROOT -> listOfNotNull(
                    folder(KEPT, t("kept.on_this_phone")),
                    if (music.chosen) folder(FOLDER, t("mf.title")) else null,
                )
                KEPT -> keptForCar(server)
                else -> emptyList()
            }
        }
    }

    /** Everything on the phone that may play, from any server. */
    private suspend fun keptForCar(server: String): List<MediaItem> =
        app.offline.allKept().first.map { (song, _) ->
            if (song.server == server) song.toTrack().toMediaItem(app.api) else song.toKeptItem()
        }

    /**
     * How to fetch a song. Whether it plays from a copy on the phone is
     * decided when it's opened ([KeptResolver]), since copies come and go.
     */
    private fun playable(item: MediaItem): MediaItem {
        parseKeptMediaId(item.mediaId)?.let { (_, number) ->
            return item.buildUpon().setUri(keptUri(number)).setCustomCacheKey(item.mediaId).build()
        }
        return item.buildUpon()
            .setUri(trackUri(item.mediaId))
            // Per server: the same id on another server is another song.
            .setCustomCacheKey(trackKey(app.account.scope, item.mediaId))
            .build()
    }

    private companion object {
        const val ROOT = "root"
        const val RECENT = "recent"
        const val KEPT = "kept"
        const val PLAYLISTS = "playlists"
        const val ALBUMS = "albums"
        const val FOLDER = "music-folder"
        const val FOLDER_SONGS = "music-folder-songs"
        const val FOLDER_PLAYLISTS = "music-folder-playlists"
        const val PLAYLIST_PREFIX = "playlist-"
        const val ALBUM_PREFIX = "album-"
    }
}

/** Trying again won't help while offline mode is on, so the player hears at once. */
@UnstableApi
private class OfflinePolicy : DefaultLoadErrorHandlingPolicy() {
    override fun getRetryDelayMsFor(loadErrorInfo: LoadErrorHandlingPolicy.LoadErrorInfo): Long =
        if (loadErrorInfo.exception.isOfflineMode()) C.TIME_UNSET else super.getRetryDelayMsFor(loadErrorInfo)
}

/** In offline mode, songs that aren't on the phone are passed over, and always ones gone from the Music Folder. */
@UnstableApi
private class OfflineSkipper(private val player: Player, private val onFolderGone: () -> Unit) : Player.Listener {
    /** Songs passed over since one last played, so repeat can't go round for ever. */
    private var passed = 0

    override fun onIsPlayingChanged(isPlaying: Boolean) {
        if (isPlaying) passed = 0
    }

    override fun onPlayerError(error: PlaybackException) {
        val folderGone = error.isFolderGone(player.currentMediaItem)
        if (folderGone) onFolderGone()
        if (!(folderGone || error.isOfflineMode()) || !player.hasNextMediaItem() || ++passed >= player.mediaItemCount) return
        player.seekToNextMediaItem()
        player.prepare()
    }
}

/** What an app that isn't [mayBrowse] can do: buttons, and what's playing. */
private val REMOTE_BUTTONS = Player.Commands.Builder()
    .addAll(
        Player.COMMAND_PLAY_PAUSE,
        Player.COMMAND_SEEK_TO_NEXT,
        Player.COMMAND_SEEK_TO_PREVIOUS,
        Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
    )
    .build()
