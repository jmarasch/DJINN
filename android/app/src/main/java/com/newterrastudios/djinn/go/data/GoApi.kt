package com.newterrastudios.djinn.go.data

import android.net.Uri
import android.util.Log
import androidx.media3.common.util.UnstableApi
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import okhttp3.Call
import okhttp3.EventListener
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Interceptor
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Request
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.File
import java.io.IOException
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import java.net.URLEncoder
import java.util.Collections
import java.util.WeakHashMap
import java.util.concurrent.TimeUnit

/** The server said no, with something to show the person. */
class ApiException(val status: Int, message: String) : IOException(message)

/** Kept covers are this wide, so a bigger one is worth asking the server for. */
const val KEPT_ART_SIZE = 512

@Serializable
private data class ErrorBody(val error: String? = null)

/** A known server isn't presenting its certificate. Nothing was sent to it. */
class CertificateChanged : IOException(
    "This server's certificate has changed, so nothing was sent to it. Settings > Other servers can check it.",
)

/** What a first look at a server found. */
data class Probed(
    /** Where to reach it: encrypted when it can be. */
    val address: String,
    /** The certificate it presented, unless a real authority vouches for it. */
    val pin: String?,
    val hello: ServerHello?,
    val encrypted: Boolean,
)

/** A genre's address. In a path a "+" stays a plus, so spaces have to be %20. */
internal fun genrePath(name: String) =
    "/api/genres/" + URLEncoder.encode(name, "UTF-8").replace("+", "%20")

/** DJINN GO's API on the server this phone is connected to. */
@UnstableApi
class GoApi(private val account: Account, private val offline: OfflineMode) : LibraryLists {
    val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }
    private val jsonType = "application/json".toMediaType()

    private val pins = { account.servers.value.mapNotNull { it.pin }.toSet() }

    /** Called when the server in use can't be reached, to look for it elsewhere. */
    @Volatile
    var onUnreachable: () -> Unit = {}
    private val trust = PinnedTrust(pins)

    /** What answers instead of the server in offline mode. */
    @Volatile
    var phone: PhoneLibrary? = null

    /** The Music Folder: answers for its own songs always, and for everything when there's no server. */
    @Volatile
    var folder: MusicFolder? = null

    /** The cover kept on this phone for a picture, if there is one. */
    @Volatile
    var keptArt: (String) -> File? = { null }

    /** First in line, so nothing is looked up or connected to in offline mode. */
    private val gate = Interceptor { chain ->
        val request = chain.request()
        val blocked = offline.blocks()
        keptPicture(request, any = blocked)?.let { return@Interceptor it }
        if (blocked) throw OfflineModeOn()
        chain.proceed(request)
    }

    /** A kept cover as the server would have sent it. [any] size will do when the server can't be asked. */
    private fun keptPicture(request: Request, any: Boolean): Response? {
        val url = request.url
        val path = url.encodedPathSegments
        val ours = account.server?.toHttpUrlOrNull()?.let { it.host == url.host && it.port == url.port } == true
        if (!ours || request.method != "GET" || path.size != 3 || path[0] != "api" || path[1] != "art") return null
        if (!any && (url.queryParameter("size")?.toIntOrNull() ?: Int.MAX_VALUE) > KEPT_ART_SIZE) return null
        val file = keptArt(path[2]) ?: return null
        val bytes = runCatching { file.readBytes() }.getOrNull() ?: return null
        return Response.Builder()
            .request(request)
            .protocol(Protocol.HTTP_1_1)
            .code(200)
            .message("OK")
            .body(bytes.toResponseBody("image/jpeg".toMediaType()))
            .build()
    }

    /**
     * Every request until the last of its answer is read. OkHttp's own list
     * lets go of one as soon as the answer starts, with the song still coming.
     */
    private val underWay = Collections.synchronizedSet(Collections.newSetFromMap(WeakHashMap<Call, Boolean>()))

    private val watcher = object : EventListener() {
        override fun callStart(call: Call) {
            underWay += call
        }

        override fun callEnd(call: Call) {
            underWay -= call
        }

        override fun callFailed(call: Call, ioe: IOException) {
            underWay -= call
        }
    }

    /** Ends what's under way when offline mode comes on, songs part way through too. */
    fun hangUp() {
        synchronized(underWay) { underWay.toList() }.forEach { it.cancel() }
        http.dispatcher.cancelAll()
        http.connectionPool.evictAll()
    }

    /** What answers instead of the server right now, if anything does. */
    private fun library(): ShelfLibrary? = when {
        offline.local.value -> folder
        offline.blocks() -> phone
        else -> null
    }

    /** The phone's answer in offline mode, the server's otherwise. */
    private suspend inline fun <T> either(
        crossinline here: suspend (ShelfLibrary) -> T,
        crossinline there: suspend () -> T,
    ): T {
        val library = library()
        return if (library != null) here(library) else there()
    }

    /** The same for one song, album, artist or playlist: the Music Folder's are always answered by it. */
    private suspend inline fun <T> either(
        id: Long,
        crossinline here: suspend (ShelfLibrary) -> T,
        crossinline there: suspend () -> T,
    ): T {
        val library = if (isFolderId(id)) folder else library()
        return if (library != null) here(library) else there()
    }

    /** Changes the Music Folder when [id] is one of its own, otherwise asks the server. */
    private suspend inline fun own(
        id: Long,
        crossinline here: suspend (MusicFolder) -> Unit,
        crossinline there: suspend () -> Unit,
    ) {
        val folder = folder
        if (isFolderId(id) && folder != null) here(folder) else there()
    }

    /** Shared with the player and images, so they carry the sign-in too. */
    val http: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .sslSocketFactory(
            SSLContext.getInstance("TLS").apply { init(null, arrayOf(trust), null) }.socketFactory,
            trust,
        )
        .hostnameVerifier(PinnedHostnames(pins))
        .addInterceptor(gate)
        .eventListener(watcher)
        // After the connection opens and before anything is sent, sign-ins included.
        .addNetworkInterceptor(Interceptor { chain ->
            val url = chain.request().url
            val expected = serverAt(account.servers.value, url.host, url.port)?.pin
            // Not handshake().peerCertificates, which is empty for a certificate no authority signed.
            val socket = chain.connection()?.socket() as? SSLSocket
            val presented = runCatching { socket?.session?.peerCertificates?.firstOrNull() }.getOrNull()
            if (expected != null) {
                if (presented == null || fingerprint(presented) != expected) {
                    throw CertificateChanged()
                }
            } else if (presented != null && fingerprint(presented) in pins()) {
                // A server that should have a real certificate showed another
                // saved server's own one: the trust above let it through only
                // because it's pinned for that other server.
                throw CertificateChanged()
            }
            chain.proceed(chain.request())
        })
        .addInterceptor(Interceptor { chain ->
            val request = chain.request()
            val token = account.token
            // The token only ever goes to the server it came from.
            val ours = account.server?.toHttpUrlOrNull()?.let {
                it.host == request.url.host && it.port == request.url.port
            } == true
            val named = request.newBuilder().header("User-Agent", "DJINN GO for Android")
            if (token != null && ours) named.header("Authorization", "Bearer $token")
            try {
                chain.proceed(named.build())
            } catch (e: IOException) {
                // Couldn't connect (not the server saying no, not a stop asked for):
                // it may have a new address.
                if (ours && e !is ApiException && !chain.call().isCanceled()) onUnreachable()
                throw e
            }
        })
        .build()

    /** A song's picture, or null for no picture. */
    fun artUrl(hash: String?, size: Int? = 128): String? {
        hash ?: return null
        folder?.picture(hash)?.let { return Uri.fromFile(it).toString() }
        val server = account.server ?: return null
        return "$server/api/art/$hash" + (size?.let { "?size=$it" } ?: "")
    }

    /** Works on any thread that may block. */
    @PublishedApi
    internal fun send(method: String, path: String, body: String? = null): String {
        val server = account.server ?: throw ApiException(0, "No server chosen")
        val request = Request.Builder().url(server + path)
            .method(method, body?.toRequestBody(jsonType) ?: if (method == "GET") null else ByteArray(0).toRequestBody())
            .build()
        http.newCall(request).execute().use { response ->
            val text = response.body.string()
            if (response.isSuccessful) return text
            // A dead token ends the sign-in; the password check answers 401 too.
            if (response.code == 401 && account.token != null) account.signOut()
            val said = runCatching { json.decodeFromString<ErrorBody>(text).error }.getOrNull()
            throw ApiException(response.code, said ?: "The server answered ${response.code}")
        }
    }

    private suspend inline fun <reified T> get(path: String): T = withContext(Dispatchers.IO) {
        json.decodeFromString<T>(send("GET", path))
    }

    private suspend inline fun <reified B> write(method: String, path: String, body: B) {
        withContext(Dispatchers.IO) { send(method, path, json.encodeToString(body)) }
    }

    suspend fun check() = withContext(Dispatchers.IO) { send("GET", "/api/auth/mode"); Unit }

    /**
     * Looks at a server before trusting it, sending nothing private. Tries, in
     * order: HTTPS with a certificate an authority vouches for, HTTPS with the
     * server's own certificate, and plain HTTP. A failed connection throws.
     */
    suspend fun probe(typed: String): Probed = withContext(Dispatchers.IO) {
        fun hello(text: String) = runCatching { json.decodeFromString<ServerHello>(text) }.getOrNull()
        fun get(client: OkHttpClient, base: String) =
            client.newCall(Request.Builder().url("$base/api/go/hello").build()).execute()

        if (offline.blocks()) throw OfflineModeOn()
        val quick = OkHttpClient.Builder().addInterceptor(gate).connectTimeout(6, TimeUnit.SECONDS).readTimeout(6, TimeUnit.SECONDS).build()
        if (typed.startsWith("https://")) {
            try {
                get(quick, typed).use { return@withContext Probed(typed, null, hello(it.body.string()), true) }
            } catch (_: IOException) {
                // No authority vouches for it; it may have a certificate of its own.
            }
        }
        val secure = withScheme(typed, "https") ?: throw IOException("Not an address")
        try {
            val reader = CertificateReader()
            val reading = quick.newBuilder()
                .sslSocketFactory(
                    SSLContext.getInstance("TLS").apply { init(null, arrayOf(reader), null) }.socketFactory,
                    reader,
                )
                .hostnameVerifier { _, _ -> true }
                .build()
            get(reading, secure).use { response ->
                val presented = reader.seen ?: throw IOException("No certificate")
                return@withContext Probed(secure, fingerprint(presented), hello(response.body.string()), true)
            }
        } catch (e: IOException) {
            Log.i("DjinnGo", "No encrypted connection to $secure", e)
            if (typed.startsWith("https://")) throw e
        }
        val plain = withScheme(typed, "http") ?: throw IOException("Not an address")
        get(quick, plain).use { Probed(plain, null, hello(it.body.string()), false) }
    }

    suspend fun login(username: String, password: String): SignInReply = withContext(Dispatchers.IO) {
        json.decodeFromString(send("POST", "/api/auth/login", json.encodeToString(Login(username, password))))
    }

    suspend fun twoStep(ticket: String, code: String): SignInReply = withContext(Dispatchers.IO) {
        json.decodeFromString(send("POST", "/api/auth/two-step", json.encodeToString(TwoStep(ticket, code))))
    }

    suspend fun logout() = withContext(Dispatchers.IO) { send("POST", "/api/auth/logout"); Unit }

    suspend fun home(): GoHome =
        either({ it.home() }) { get("/api/go/home") }

    suspend fun keepRules(): KeepRules = get("/api/go/keep-rules")

    /** The MilkDrop presets installed on the server, and the textures they use. */
    suspend fun milkdrop(): MilkList = get("/api/go/milkdrop")

    /** A file's bytes from the server. */
    suspend fun bytes(path: String): ByteArray = withContext(Dispatchers.IO) {
        val server = account.server ?: throw ApiException(0, "No server chosen")
        http.newCall(Request.Builder().url(server + path).build()).execute().use { response ->
            if (!response.isSuccessful) throw ApiException(response.code, "The server answered ${response.code}")
            response.body.bytes()
        }
    }

    suspend fun language(): HouseLanguage = get("/api/language")

    /** The app this server carries, if it does and says so. */
    suspend fun appRelease(): AppRelease? = try {
        get<AppRelease?>("/api/go/app")
    } catch (_: IOException) {
        null
    } catch (_: kotlinx.serialization.SerializationException) {
        null
    }

    /** Who the server says it is. Older servers don't say. */
    suspend fun hello(): ServerHello? = try {
        get("/api/go/hello")
    } catch (_: IOException) {
        null
    }
    override suspend fun artists(sort: String, offset: Int): Page<ArtistSummary> =
        either({ it.artists(sort, offset) }) { get("/api/artists?sort=$sort&offset=$offset") }
    override suspend fun albums(sort: String, filter: String, offset: Int): Page<Album> =
        either({ it.albums(sort, filter, offset) }) { get("/api/albums?sort=$sort&filter=$filter&offset=$offset") }
    override suspend fun songs(sort: String, offset: Int): Page<Track> =
        either({ it.songs(sort, offset) }) { get("/api/tracks?sort=$sort&offset=$offset") }
    override suspend fun artistJumps(sort: String): List<Jump> =
        either({ it.artistJumps(sort) }) { get("/api/artists/jumps?sort=$sort") }
    override suspend fun albumJumps(sort: String, filter: String): List<Jump> =
        either({ it.albumJumps(sort, filter) }) { get("/api/albums/jumps?sort=$sort&filter=$filter") }
    override suspend fun songJumps(sort: String): List<Jump> =
        either({ it.songJumps(sort) }) { get("/api/tracks/jumps?sort=$sort") }
    suspend fun genres(top: Int, lines: Int): GenreList = get("/api/genres?top=$top&lines=$lines")

    /** The genre web, for the genre map. */
    suspend fun genreWeb(): GenreWeb = get("/api/genre-web")
    suspend fun genre(name: String): GenrePage = get(genrePath(name))
    suspend fun genreSongs(name: String, offset: Int): Page<Track> = get(genrePath(name) + "/songs?offset=$offset")
    suspend fun genreArtists(name: String, offset: Int): Page<ArtistSummary> =
        get(genrePath(name) + "/artists?offset=$offset")
    suspend fun album(id: Long): AlbumDetail =
        either(id, { it.album(id) }) { get("/api/albums/$id") }
    suspend fun artist(id: Long): ArtistDetail =
        either(id, { it.artist(id) }) { get("/api/artists/$id") }
    /** Artists that sound like this one, or share its genres. */
    suspend fun similarArtists(id: Long): List<ArtistSummary> =
        either(id, { emptyList() }) { get("/api/artists/$id/similar") }
    suspend fun discover(): Discover = get("/api/discover")
    suspend fun appearance(): Appearance = get("/api/appearance")
    /** Where the house's own background picture is, with the version that keeps a changed one from being cached. */
    fun backgroundUrl(background: String): String? {
        val server = account.server ?: return null
        return when {
            background == "plain" || background == "aurora" || background == "grid" -> null
            background.startsWith("custom:") -> "$server/api/appearance/image?v=${background.removePrefix("custom:")}"
            background == "plum-vinyl" -> "$server/images/backgrounds/plum-vinyl.webp"
            background == "violet-vinyl" -> "$server/images/backgrounds/violet-vinyl.webp"
            background == "tv" -> "$server/images/tv-backdrop.webp"
            else -> "$server/images/listening-waves.webp"
        }
    }
    suspend fun playlist(id: Long): GoPlaylistDetail =
        either(id, { it.playlist(id) }) { get("/api/go/playlists/$id") }
    /** Songs like this one, leaving out any already lined up. */
    suspend fun radio(id: Long, exclude: Collection<Long> = emptyList()): List<Track> =
        either(id, { it.radio(id, exclude) }) { get("/api/go/radio/$id" + excluding(exclude)) }
    /** Wild play: songs at random from the whole library, leaving out `exclude`. */
    suspend fun wild(exclude: Collection<Long> = emptyList()): List<Track> =
        either({ it.wild(exclude) }) { get("/api/go/wild" + excluding(exclude)) }

    /** Songs to leave out. The server isn't told about the Music Folder's. */
    private fun excluding(songs: Collection<Long>): String =
        songs.filterNot(::isFolderId).let { if (it.isEmpty()) "" else "?exclude=" + it.joinToString(",") }

    /** Where you left off: in the Music Folder, if that's what played last. */
    suspend fun resume(): GoResume? =
        folder?.takeIf { it.playedLast }?.home()?.resume ?: home().resume
    suspend fun search(query: String): SearchResults =
        either({ it.search(query) }) { get("/api/search?q=${URLEncoder.encode(query, "UTF-8")}") }

    /** When search boxes search (Admin's "When to search"). */
    suspend fun searchWait(): SearchWait = get("/api/search/wait")

    /** The search read by the server's AI reader, which takes a few seconds. Null if it can't. */
    suspend fun ask(query: String): Described? =
        get("/api/search/ask?q=${URLEncoder.encode(query, "UTF-8")}")

    /** Songs by their words, forgiving a word or two remembered wrong. */
    suspend fun searchLyrics(query: String, limit: Int): LyricsFound =
        either({ it.searchLyrics(query, limit) }) { get("/api/search/lyrics?q=${URLEncoder.encode(query, "UTF-8")}&limit=$limit") }

    /** A song's lyrics, null when there are none. */
    suspend fun lyrics(id: Long): Lyrics? =
        either(id, { it.lyrics(id) }) { get("/api/tracks/$id/lyrics") }

    suspend fun likedIds(): LikedIds = get("/api/go/likes/ids")
    suspend fun liked(): Liked =
        either({ it.liked() }) { get("/api/go/likes") }
    /** A like or a block, by its address. */
    suspend fun setOn(path: String, on: Boolean) = withContext(Dispatchers.IO) {
        send(if (on) "PUT" else "DELETE", path)
        Unit
    }

    fun genreLikePath(name: String) = "/api/go/genre-likes/${pathPart(name)}"
    fun blockPath(kind: String, ref: String) = "/api/go/blocks/$kind/${pathPart(ref)}"

    suspend fun setAlbumLike(id: Long, on: Boolean) =
        own(id, { it.setLike("album", id, on) }) { setOn("/api/go/likes/album/$id", on) }
    suspend fun setArtistLike(id: Long, on: Boolean) =
        own(id, { it.setLike("artist", id, on) }) { setOn("/api/go/likes/artist/$id", on) }
    suspend fun setGenreLike(name: String, on: Boolean) = withContext(Dispatchers.IO) {
        setOn(genreLikePath(name), on)
    }

    /** What you asked never to hear in wild play, radio and suggested downloads. */
    suspend fun blocks(): List<GoBlock> = get("/api/go/blocks")

    /** [ref] is an artist's or album's id, or a genre's name. */
    suspend fun setBlock(kind: String, ref: String, on: Boolean) {
        // A genre's name may be a number, but never one of the folder's.
        val id = if (kind == "genre") 0 else ref.toLongOrNull() ?: 0
        own(id, { it.setBlock(kind, ref, on) }) { setOn(blockPath(kind, ref), on) }
    }

    /** One part of a path: spaces as %20, not +. */
    private fun pathPart(text: String) = URLEncoder.encode(text, "UTF-8").replace("+", "%20")

    suspend fun setLike(id: Long, on: Boolean) =
        own(id, { it.setLike("track", id, on) }) { setOn("/api/go/likes/track/$id", on) }

    /** A fresh link to a song's file. Blocks: the player asks from its own thread. */
    fun playLinksBlocking(id: Long): PlayLinks = json.decodeFromString(send("GET", "/api/go/play/$id"))

    suspend fun playLinks(id: Long): PlayLinks = withContext(Dispatchers.IO) { playLinksBlocking(id) }

    suspend fun reportPlay(id: Long, msPlayed: Long, at: Long? = null, playLess: Boolean = false) =
        own(id, { it.addPlay(id, msPlayed, at ?: System.currentTimeMillis(), playLess) }) {
            write("POST", "/api/go/plays", PlayReport(id, msPlayed, at, playLess))
        }

    suspend fun me(): Me = get("/api/me")
    suspend fun track(id: Long): Track =
        either(id, { it.track(id) }) { get("/api/tracks/$id") }
    suspend fun suggested(): List<Track> = get("/api/go/offline-suggested")

    /** Average bit rate for lossless songs, or the original with 0. */
    suspend fun offlineLink(id: Long, kbps: Int): OfflineLink =
        get("/api/go/offline/$id" + if (kbps > 0) "?kbps=$kbps&vbr=true" else "")

    suspend fun prefs(): GoPrefs =
        folder?.takeIf { offline.local.value }?.let { GoPrefs(tap = it.tap) } ?: get("/api/go/prefs")
    suspend fun setTap(tap: String) {
        val folder = folder
        if (folder != null && offline.local.value) folder.tap = tap else write("PUT", "/api/go/prefs", TapChange(tap))
    }
    suspend fun setRadioWander(wander: String) = write("PUT", "/api/go/prefs", WanderChange(wander))

    /** Of these kept songs, those to delete: a linked server's whose link or lease ended. */
    suspend fun withdrawn(ids: List<Long>): List<Long> = withContext(Dispatchers.IO) {
        json.decodeFromString(send("POST", "/api/go/offline/withdrawn", json.encodeToString(VersionQuery(ids))))
    }

    suspend fun versions(ids: List<Long>): List<SongVersion> = withContext(Dispatchers.IO) {
        json.decodeFromString(send("POST", "/api/go/offline/versions", json.encodeToString(VersionQuery(ids))))
    }

    /** A list of the Music Folder's songs is made there; so is every list when there's no server. */
    suspend fun createPlaylist(name: String, songs: List<Long> = emptyList()): GoPlaylistDetail {
        val folder = folder
        if (folder != null && (offline.local.value || songs.firstOrNull()?.let(::isFolderId) == true)) {
            return folder.createPlaylist(name, songs)
        }
        return withContext(Dispatchers.IO) {
            json.decodeFromString(send("POST", "/api/go/playlists", json.encodeToString(NewPlaylist(name, songs))))
        }
    }

    suspend fun renamePlaylist(id: Long, name: String) =
        own(id, { it.renamePlaylist(id, name) }) { write("PATCH", "/api/go/playlists/$id", PlaylistName(name)) }

    suspend fun deletePlaylist(id: Long) =
        own(id, { it.deletePlaylist(id) }) { setOn("/api/go/playlists/$id", false) }

    /** Replaces the songs, for taking one out. */
    suspend fun setPlaylistSongs(id: Long, songs: List<Long>) =
        own(id, { it.setPlaylistSongs(id, songs) }) { write("PUT", "/api/go/playlists/$id/songs", SongIds(songs)) }

    /** The playlists a song can go in: the Music Folder's songs only go in its own. */
    suspend fun playlistsFor(song: Long): List<GoPlaylist> =
        folder?.takeIf { isFolderId(song) }?.playlists() ?: playlists()

    suspend fun playlists(): List<GoPlaylist> =
        either({ it.playlists() }) { get("/api/go/playlists") }

    /** Makes playlists from a file or pasted songs. */
    suspend fun youtubeLinks(): YoutubeLinks = get("/api/playlists/youtube-key")

    suspend fun importPlaylist(text: String, filename: String?): ImportResult = withContext(Dispatchers.IO) {
        json.decodeFromString(send("POST", "/api/playlists/import", json.encodeToString(ImportRequest(text, filename))))
    }

    /** Takes one line out of a playlist, whether or not it can play. */
    suspend fun removePlaylistEntry(playlist: Long, entry: Long) =
        own(playlist, { it.removeEntry(playlist, entry) }) { setOn("/api/playlists/$playlist/entries/$entry", false) }

    suspend fun setPlaylistShared(id: Long, shared: Boolean) =
        write("PATCH", "/api/go/playlists/$id", SharedSetting(shared))

    suspend fun shareTargets(): List<ShareTarget> = get("/api/playlists/share-targets")
    suspend fun playlistShares(id: Long): List<ShareTarget> = get("/api/playlists/$id/shares")

    suspend fun sharePlaylist(id: Long, user: Long) = withContext(Dispatchers.IO) {
        send("PUT", "/api/playlists/$id/shares/$user", "{}")
        Unit
    }

    suspend fun unsharePlaylist(id: Long, user: Long) = withContext(Dispatchers.IO) {
        send("DELETE", "/api/playlists/$id/shares/$user")
        Unit
    }
    suspend fun addToPlaylist(playlist: Long, song: Long) =
        own(playlist, { it.addToPlaylist(playlist, song) }) {
            write("POST", "/api/go/playlists/$playlist/songs", SongIds(listOf(song)))
        }

    suspend fun saveResume(save: ResumeSave) = write("PUT", "/api/go/resume", save)

    /** Every song by an artist, a page at a time (up to 5,000). */
    suspend fun artistSongs(id: Long, offset: Int, limit: Int): ArtistSongs =
        either(id, { it.artistSongs(id, offset, limit) }) { get("/api/artists/$id/songs?offset=$offset&limit=$limit") }

    /** Songs you played on GO, newest first, 100 at a time. */
    suspend fun history(offset: Int): List<Track> =
        folder?.takeIf { offline.local.value }?.history(offset) ?: get("/api/go/history?offset=$offset")

    suspend fun year(year: Int?): GoYear = get(if (year == null) "/api/go/year" else "/api/go/year?year=$year")

    /** Whether this account gets "Not in the library?". */
    suspend fun wishesEnabled(): Boolean = get("/api/wishes/enabled")

    suspend fun addWish(artist: String, title: String) = write("POST", "/api/wishes", NewWish(artist, title))

    suspend fun reportSong(id: Long, reason: String, note: String?) =
        write("POST", "/api/tracks/$id/report", SongReport(reason, note))
}
