package com.newterrastudios.djinn.go.data

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.SystemClock
import android.provider.DocumentsContract
import android.util.Log
import androidx.core.content.edit
import androidx.core.net.toUri
import androidx.media3.common.MediaItem
import androidx.media3.common.util.UnstableApi
import androidx.media3.extractor.metadata.id3.BinaryFrame
import androidx.media3.extractor.metadata.id3.InternalFrame
import androidx.media3.extractor.metadata.id3.TextInformationFrame
import androidx.media3.extractor.metadata.vorbis.VorbisComment
import androidx.media3.inspector.MetadataRetriever
import com.newterrastudios.djinn.go.i18n.t
import java.io.ByteArrayOutputStream
import java.io.File
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json

/**
 * Songs, albums, artists and playlists from the Music Folder have numbers from
 * here down. A server's start at 1, so the two never meet in a queue or on a
 * screen, and the number alone says where a song comes from.
 */
private const val FOLDER_IDS = -1000L

fun isFolderId(id: Long): Boolean = id < FOLDER_IDS

internal fun folderId(row: Long): Long = FOLDER_IDS - row

internal fun folderRow(id: Long): Long = FOLDER_IDS - id

/** Where its hearts, blocks and place are kept, beside the servers' own. */
private const val FOLDER_SCOPE = "music-folder"

/** What a picture's name starts with, so it isn't taken for a server's. */
private const val ART_MARK = "m"
private const val ART_SIDE = 800

/** Goes up when more is read from a file, so every song is read again once. */
private const val READ_VERSION = 2

/** New songs show up in steps this big while a large folder is read. */
private const val SHOW_EVERY = 250

/** Coming back to the app looks at the folder again after this long. */
private const val LOOK_AGAIN_MS = 60_000L

/** "Skip, play less" counts for this long. */
private const val PLAY_LESS_MS = 90L * 24 * 60 * 60 * 1000

private val SONG_FILES = setOf("mp3", "flac", "ogg", "oga", "opus", "m4a", "m4b", "aac", "wav", "mka", "weba")
private val PICTURE_FILES = setOf("jpg", "jpeg", "png", "webp")
private val PICTURE_NAMES = listOf("cover", "folder", "front", "album", "albumart")

private val DISC_FOLDER = Regex("""(?i)^(cd|disc|disk)[ _-]*\d+$""")
private val LEADING_NUMBER = Regex("""^(\d{1,3})(?:\s*[-._)]\s*|\s+)(?=\S)""")

/** A file found in the folder. */
internal data class FoundFile(val doc: String, val dir: String, val name: String, val bytes: Long, val modified: Long) {
    val base get() = name.substringBeforeLast('.')
    val extension get() = name.substringAfterLast('.', "").lowercase()
}

/** A song's place in the library: which artist and album it's under. */
internal data class FolderPlace(val artist: String?, val albumKey: String?, val albumArtist: String)

/** An album's folder, whichever of its discs' folders a song is in. */
private fun albumDir(dir: String): String =
    if (DISC_FOLDER.matches(dir.substringAfterLast('/'))) dir.substringBeforeLast('/', "") else dir

/**
 * Which album each song is on. Songs with an album artist go by that; the rest
 * are an album when they share a folder and the album's name, by various
 * artists when they don't share an artist.
 */
internal fun placeSongs(songs: List<FolderSong>, various: String): Map<Long, FolderPlace> {
    fun folderAlbum(song: FolderSong) = albumDir(song.dir) to plainWords(song.album.orEmpty())
    // A song without an album artist takes the one the rest of its album has.
    val artistOf = songs.filter { it.album != null && it.albumArtist != null }.groupBy(::folderAlbum)
        .mapValues { (_, its) -> its.groupingBy { it.albumArtist!! }.eachCount().maxByOrNull { it.value }!!.key }
    val keys = songs.filter { it.album != null }.associate { song ->
        val by = song.albumArtist ?: artistOf[folderAlbum(song)]
        val (dir, album) = folderAlbum(song)
        song.row to if (by != null) "by|${plainWords(by)}|$album" else "in|$dir|$album"
    }
    val albumArtists = songs.filter { it.row in keys }.groupBy { keys.getValue(it.row) }.mapValues { (_, its) ->
        its.firstNotNullOfOrNull { it.albumArtist }
            ?: its.mapNotNull { it.artist }.distinctBy(::plainWords).singleOrNull()
            ?: various
    }
    return songs.associate { song ->
        val key = keys[song.row]
        song.row to FolderPlace(song.artist, key, key?.let(albumArtists::get) ?: song.artist.orEmpty())
    }
}

/** What a file's name and folders say, for songs whose tags don't: `Artist/Album/01 - Title.mp3`. */
internal fun guessFromPath(file: FoundFile): Triple<String, String?, String?> {
    val title = file.base.replace('_', ' ').trim().replace(LEADING_NUMBER, "").ifBlank { file.base }
    val dirs = albumDir(file.dir).split('/').filter { it.isNotEmpty() }
    return Triple(title, dirs.getOrNull(dirs.size - 1), dirs.getOrNull(dirs.size - 2))
}

/** "3/12" as 3. */
private fun number(text: String?): Int? = text?.substringBefore('/')?.trim()?.toIntOrNull()?.takeIf { it > 0 }

/** The year of "1999", "1999-05-01" and the like. "19040101T000000.000Z" is when a file was made, not its music. */
internal fun yearOf(text: String?): Int? =
    text?.trim()?.takeUnless { FILE_TIME.containsMatchIn(it) }?.take(4)?.toIntOrNull()?.takeIf { it in 1000..9999 }

private val FILE_TIME = Regex("""^\d{8}T""")

/** How reading the folder is going, for the screens. */
data class FolderState(
    /** The folder's name; null when none is chosen. */
    val name: String? = null,
    val songs: Int = 0,
    /** Songs read and to read, while looking. */
    val reading: Pair<Int, Int>? = null,
    val looking: Boolean = false,
    /** The folder couldn't be opened: removed, or on a card that's out. */
    val missing: Boolean = false,
)

/**
 * One folder of music on this phone, used as a library. Files are only ever
 * read. Hearts, playlists and plays of its songs stay on this phone: no server
 * is asked about it or told.
 */
@UnstableApi
class MusicFolder(private val context: Context, private val background: CoroutineScope) :
    ShelfLibrary(Prefs(context) { FOLDER_SCOPE }) {
    private val settings = context.getSharedPreferences(SETTINGS_FILE, Context.MODE_PRIVATE)
    private val resolver = context.contentResolver
    private val dao by lazy { FolderDb.open(context).dao() }
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = false
    }
    private val artFolder = File(context.filesDir, "music-folder-art")

    private val _state = MutableStateFlow(FolderState(name = settings.getString(NAME, null)))
    val state: StateFlow<FolderState> = _state

    /** Goes up when its songs or playlists change, so lists are read again. */
    private val _version = MutableStateFlow(0L)
    val version: StateFlow<Long> = _version

    /** The same for its songs alone. */
    private val _songsVersion = MutableStateFlow(0L)
    val songsVersion: StateFlow<Long> = _songsVersion

    private val tree: Uri? get() = settings.getString(TREE, null)?.toUri()
    val chosen: Boolean get() = tree != null

    /** What's liked and never played, for the screens' hearts. */
    val likedIds get() = prefs.likedIds
    val likedAlbumIds get() = prefs.likedAlbumIds
    val likedArtistIds get() = prefs.likedArtistIds
    val blocked get() = prefs.blocked

    /** What a tap on a song does, when there's no account to keep it on. */
    var tap: String
        get() = settings.getString(TAP, null) ?: "play"
        set(value) = settings.edit { putString(TAP, value) }

    init {
        background.launch { if (chosen) _state.update { it.copy(songs = dao.songs().size) } }
    }

    // ---- choosing ----

    /** Uses this folder from now on. Asked of Android once, and kept over restarts. */
    fun choose(folder: Uri) {
        try {
            resolver.takePersistableUriPermission(folder, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } catch (e: SecurityException) {
            Log.w(TAG, "can't keep the folder", e)
            _state.update { it.copy(missing = true) }
            return
        }
        val name = DocumentsContract.getTreeDocumentId(folder).substringAfterLast('/').substringAfterLast(':')
            .ifEmpty { t("mf.title") }
        settings.edit { putString(TREE, folder.toString()).putString(NAME, name) }
        _state.update { it.copy(name = name, missing = false) }
        look(asked = true)
    }

    /** Stops using the folder and forgets what GO knew about its songs. The files stay. */
    fun forget() {
        settings.edit { remove(TREE).remove(NAME) }
        background.launch {
            reading.withLock {
                // Chosen again meanwhile.
                if (chosen) return@withLock
                dropPermissions()
                dao.files().forEach {
                    dao.deleteSong(it.row)
                    dao.deleteLyrics(it.row)
                }
                dao.playlists().forEach { dao.deletePlaylist(it.row) }
                prefs.likedIds = emptySet()
                prefs.likedAlbumIds = emptySet()
                prefs.likedArtistIds = emptySet()
                prefs.blocked = emptySet()
                prefs.resume = null
                playedLast = false
                artFolder.deleteRecursively()
                _state.value = FolderState()
                songsChanged()
            }
        }
    }

    /** Lets go of folders no longer used. */
    private fun dropPermissions() {
        val now = tree
        resolver.persistedUriPermissions.filter { it.uri != now }.forEach {
            runCatching { resolver.releasePersistableUriPermission(it.uri, Intent.FLAG_GRANT_READ_URI_PERMISSION) }
        }
    }

    // ---- reading ----

    private val reading = Mutex()

    @Volatile
    private var lookedAt = 0L

    /** Looks for songs added, changed or gone. Unless [asked] to, not again right after the last time. */
    fun look(asked: Boolean = false) {
        if (!chosen) return
        val now = SystemClock.elapsedRealtime()
        if (!asked && lookedAt != 0L && now - lookedAt < LOOK_AGAIN_MS) return
        lookedAt = now
        background.launch {
            reading.withLock {
                try {
                    _state.update { it.copy(looking = true) }
                    read()
                } finally {
                    _state.update { it.copy(looking = false, reading = null) }
                }
            }
        }
    }

    private suspend fun read() {
        val from = tree ?: return
        val files = mutableListOf<FoundFile>()
        val whole = walk(from, files) ?: run {
            _state.update { it.copy(missing = true) }
            return
        }
        _state.update { it.copy(missing = false) }
        val inDir = files.groupBy { it.dir }
        val covers = inDir.mapValues { (_, its) -> coverOf(its) }
        val words = files.filter { it.extension == "lrc" }.associateBy { it.dir to it.base.lowercase() }
        val songs = files.filter { it.extension in SONG_FILES && it.bytes > 0 }

        val known = dao.files().associateBy { it.doc }
        val here = songs.mapTo(HashSet()) { it.doc }
        // A file moved or a parent folder chosen: the same song keeps its hearts and playlists.
        val gone = known.values.filter { it.doc !in here }.groupBy { it.name to it.bytes }.toMutableMap()
        fun stamp(file: FoundFile): String {
            val cover = covers[file.dir] ?: covers[albumDir(file.dir)]
            val lrc = words[file.dir to file.base.lowercase()]
            return "$READ_VERSION|${file.bytes}|${file.modified}|${lrc?.modified}|${cover?.modified}"
        }
        val new = songs.filter { known[it.doc]?.stamp != stamp(it) }
        val pictures = HashMap<String, String?>()
        val moved = HashSet<Long>()
        new.forEachIndexed { at, file ->
            currentCoroutineContext().ensureActive()
            // Another folder was chosen: the next look starts on that.
            if (tree != from) return
            _state.update { it.copy(reading = at to new.size) }
            val before = known[file.doc]
                ?: gone[file.name to file.bytes]?.singleOrNull()?.also {
                    gone.remove(file.name to file.bytes)
                    moved += it.row
                }
            val cover = covers[file.dir] ?: covers[albumDir(file.dir)]
            val lrc = words[file.dir to file.base.lowercase()]
            val (song, lyrics) = describe(from, file, lrc, stamp(file)) {
                cover?.let { picture -> pictures.getOrPut(picture.doc) { bytes(from, picture.doc)?.let(::keepPicture) } }
            }
            val row = dao.putSong(song.copy(row = before?.row ?: 0, addedAt = before?.addedAt ?: song.addedAt))
            if (lyrics == null) {
                dao.deleteLyrics(row)
            } else {
                dao.putLyrics(FolderLyrics(row, json.encodeToString(lyrics), if (lyrics.lines.isNullOrEmpty()) 1 else 2))
            }
            if ((at + 1) % SHOW_EVERY == 0) {
                _state.update { it.copy(songs = dao.songs().size) }
                songsChanged()
            }
        }
        // Only when every folder could be read: a song not seen may still be there.
        val lost = if (whole) known.values.filter { it.doc !in here && it.row !in moved } else emptyList()
        if (lost.isNotEmpty()) {
            lost.forEach {
                dao.deleteSong(it.row)
                dao.deleteLyrics(it.row)
            }
        }
        val left = dao.songs()
        if (whole) {
            dropPermissions()
            val used = left.mapNotNullTo(HashSet()) { it.art }
            artFolder.listFiles()?.filter { it.name !in used }?.forEach { it.delete() }
        }
        _state.update { it.copy(songs = left.size) }
        // Nothing new: lists stay where they're scrolled to.
        if (new.isNotEmpty() || lost.isNotEmpty()) songsChanged()
    }

    /** Everything in the folder and the ones in it. False when part of it couldn't be read, null when none could. */
    private suspend fun walk(from: Uri, into: MutableList<FoundFile>): Boolean? {
        var whole = true
        var first = true
        val waiting = ArrayDeque(listOf(DocumentsContract.getTreeDocumentId(from) to ""))
        while (waiting.isNotEmpty()) {
            currentCoroutineContext().ensureActive()
            val (doc, dir) = waiting.removeFirst()
            val read = runCatching {
                resolver.query(DocumentsContract.buildChildDocumentsUriUsingTree(from, doc), COLUMNS, null, null, null)?.use {
                    while (it.moveToNext()) {
                        val name = it.getString(1) ?: continue
                        // Hidden ones are other apps' leftovers.
                        if (name.startsWith(".")) continue
                        if (it.getString(2) == DocumentsContract.Document.MIME_TYPE_DIR) {
                            waiting += it.getString(0) to if (dir.isEmpty()) name else "$dir/$name"
                        } else {
                            into += FoundFile(it.getString(0), dir, name, it.getLong(3), it.getLong(4))
                        }
                    }
                } != null
            }.onFailure { Log.w(TAG, "couldn't read a folder", it) }.getOrDefault(false)
            if (!read) {
                if (first) return null
                whole = false
            }
            first = false
        }
        return whole
    }

    /** A folder's picture: cover.jpg and the like, or its only picture. */
    private fun coverOf(files: List<FoundFile>): FoundFile? {
        val pictures = files.filter { it.extension in PICTURE_FILES }
        return PICTURE_NAMES.firstNotNullOfOrNull { name -> pictures.firstOrNull { it.base.equals(name, ignoreCase = true) } }
            ?: pictures.singleOrNull()
    }

    private fun uriOf(from: Uri, doc: String): Uri = DocumentsContract.buildDocumentUriUsingTree(from, doc)

    private fun bytes(from: Uri, doc: String): ByteArray? =
        runCatching { resolver.openInputStream(uriOf(from, doc))?.use { it.readBytes() } }.getOrNull()

    private fun describe(
        from: Uri,
        file: FoundFile,
        lrc: FoundFile?,
        stamp: String,
        folderPicture: () -> String?,
    ): Pair<FolderSong, Lyrics?> {
        val uri = uriOf(from, file.doc)
        val (title, album, artist) = guessFromPath(file)
        val tags = HashMap<Int, String>()
        var picture: String? = null
        val retriever = MediaMetadataRetriever()
        try {
            retriever.setDataSource(context, uri)
            for (key in TAGS) {
                retriever.extractMetadata(key)?.trim()?.takeIf { it.isNotEmpty() }?.let { tags[key] = it }
            }
            picture = retriever.embeddedPicture?.let(::keepPicture)
        } catch (e: RuntimeException) {
            // No tags it can read: the name and folder will have to do.
            Log.i(TAG, "no tags in a song", e)
        } finally {
            runCatching { retriever.release() }
        }
        val (inside, gain, opens) = insides(uri)
        val beside = lrc?.let { bytes(from, it.doc) }?.let { parseLyrics(decodeText(it)) }
        val song = FolderSong(
            doc = file.doc,
            dir = file.dir,
            name = file.name,
            bytes = file.bytes,
            stamp = stamp,
            title = tags[MediaMetadataRetriever.METADATA_KEY_TITLE] ?: title,
            artist = tags[MediaMetadataRetriever.METADATA_KEY_ARTIST]
                ?: tags[MediaMetadataRetriever.METADATA_KEY_ALBUMARTIST] ?: artist,
            albumArtist = tags[MediaMetadataRetriever.METADATA_KEY_ALBUMARTIST],
            album = tags[MediaMetadataRetriever.METADATA_KEY_ALBUM] ?: album,
            trackNo = number(tags[MediaMetadataRetriever.METADATA_KEY_CD_TRACK_NUMBER])
                ?: number(LEADING_NUMBER.find(file.base)?.groupValues?.get(1)),
            discNo = number(tags[MediaMetadataRetriever.METADATA_KEY_DISC_NUMBER]),
            year = yearOf(tags[MediaMetadataRetriever.METADATA_KEY_YEAR]) ?: yearOf(tags[MediaMetadataRetriever.METADATA_KEY_DATE]),
            genre = tags[MediaMetadataRetriever.METADATA_KEY_GENRE],
            durationMs = tags[MediaMetadataRetriever.METADATA_KEY_DURATION]?.toLongOrNull(),
            art = picture ?: folderPicture(),
            gain = gain ?: 1f,
            addedAt = if (file.modified > 0) file.modified else System.currentTimeMillis(),
            playable = opens || MediaMetadataRetriever.METADATA_KEY_DURATION in tags,
        )
        // Words beside the song win, as on the server.
        return song to (beside ?: inside)
    }

    private data class Insides(val words: Lyrics?, val gain: Float?, val opens: Boolean)

    /** What Android doesn't read from a song: its words, how loud to play it, and whether the player can open it. */
    private fun insides(uri: Uri): Insides {
        var opens = false
        var words: Lyrics? = null
        var gain: Float? = null
        try {
            MetadataRetriever.Builder(context, MediaItem.fromUri(uri)).build().use { retriever ->
                val groups = retriever.retrieveTrackGroups().get(READ_SECONDS, TimeUnit.SECONDS)
                opens = groups.length > 0
                for (group in 0 until groups.length) {
                    val metadata = groups[group].getFormat(0).metadata ?: continue
                    for (at in 0 until metadata.length()) {
                        val (name, value) = when (val entry = metadata[at]) {
                            is VorbisComment -> entry.key to entry.value
                            is TextInformationFrame ->
                                (if (entry.id == "TXXX") entry.description.orEmpty() else entry.id) to entry.values.firstOrNull()
                            is InternalFrame -> entry.description to entry.text
                            is BinaryFrame -> entry.id to if (entry.id == "USLT") decodeUslt(entry.data) else null
                            else -> continue
                        }
                        when (name.uppercase()) {
                            "USLT", "LYRICS", "UNSYNCEDLYRICS", "UNSYNCED LYRICS", "SYNCEDLYRICS" -> {
                                val found = value?.let(::parseLyrics)
                                // Timed ones win when a song has both.
                                if (found != null && (words == null || words.lines == null)) words = found
                            }
                            "REPLAYGAIN_TRACK_GAIN" -> gain = gainOf(value) ?: gain
                        }
                    }
                }
            }
        } catch (e: Exception) {
            if (e is InterruptedException) Thread.currentThread().interrupt()
            Log.i(TAG, "couldn't look inside a song", e)
        }
        return Insides(words, gain, opens)
    }

    /** Keeps a smaller copy of a picture, once however many songs carry it. */
    private fun keepPicture(data: ByteArray): String? = runCatching {
        val name = ART_MARK + MessageDigest.getInstance("SHA-256").digest(data).joinToString("") { "%02x".format(it) }.take(40)
        val file = File(artFolder, name)
        if (file.length() > 0) return@runCatching name
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(data, 0, data.size, size)
        val side = maxOf(size.outWidth, size.outHeight)
        if (side <= 0) return@runCatching null
        val options = BitmapFactory.Options().apply {
            inSampleSize = 1
            while (side / (inSampleSize * 2) >= ART_SIDE) inSampleSize *= 2
        }
        val picture = BitmapFactory.decodeByteArray(data, 0, data.size, options) ?: return@runCatching null
        val out = ByteArrayOutputStream()
        picture.compress(Bitmap.CompressFormat.JPEG, 88, out)
        picture.recycle()
        artFolder.mkdirs()
        val part = File(artFolder, "$name.part")
        part.writeBytes(out.toByteArray())
        if (part.renameTo(file)) name else null
    }.getOrNull()

    // ---- for the player and the pictures ----

    /** Where a song's file is, or null when it's gone. */
    suspend fun uri(id: Long): Uri? {
        val from = tree ?: return null
        return dao.song(folderRow(id))?.let { uriOf(from, it.doc) }
    }

    suspend fun gain(id: Long): Float = dao.song(folderRow(id))?.gain ?: 1f

    /** The picture a song's `artHash` names; null when it isn't one of these. */
    fun picture(hash: String): File? = if (isPicture(hash)) File(artFolder, hash) else null

    // ---- the library ----

    private var held: Pair<Long, Shelf>? = null
    private val making = Mutex()

    private fun changed() {
        _version.update { it + 1 }
    }

    private fun songsChanged() {
        changed()
        _songsVersion.update { it + 1 }
    }

    suspend fun everySong(): List<Track> = shelf().everySong()

    override suspend fun shelf(): Shelf = making.withLock {
        val now = _version.value
        held?.let { (of, shelf) -> if (of == now) return shelf }
        withContext(Dispatchers.IO) { make() }.also { held = now to it }
    }

    private suspend fun make(): Shelf {
        val songs = if (chosen) dao.songs() else emptyList()
        val places = placeSongs(songs, t("mf.various"))
        val numbers = numbers(places.values)
        fun artistId(name: String?) = name?.takeIf { it.isNotBlank() }?.let { numbers[ARTIST to plainWords(it)] }
        val albums = songs.groupBy { places.getValue(it.row).albumKey }.filterKeys { it != null }
        val albumArt = albums.mapValues { (_, its) -> its.firstNotNullOfOrNull { it.art } }
        val tracks = songs.associate { song ->
            val place = places.getValue(song.row)
            song.row to Track(
                id = folderId(song.row),
                title = song.title,
                artist = song.artist,
                album = song.album,
                artistId = artistId(song.artist),
                albumId = place.albumKey?.let { numbers[ALBUM to it] },
                trackNo = song.trackNo,
                durationMs = song.durationMs,
                artHash = song.art ?: albumArt[place.albumKey],
            )
        }
        fun genres(its: List<FolderSong>) =
            its.flatMap { it.genre.orEmpty().split(',', ';') }.map { it.trim() }.filter { it.isNotEmpty() }
                .groupingBy { it }.eachCount().entries.sortedByDescending { it.value }.take(4)
                .joinToString(", ") { it.key }.ifEmpty { null }
        val albumInfo = albums.entries.associate { (key, its) ->
            val by = places.getValue(its.first().row).albumArtist
            val id = numbers.getValue(ALBUM to key!!)
            id to AlbumDetail(
                id = id,
                title = its.first().album.orEmpty(),
                artistId = artistId(by) ?: 0,
                artist = by,
                // The year most of its songs give.
                year = its.mapNotNull { it.year }.groupingBy { it }.eachCount().maxByOrNull { it.value }?.key,
                artHash = albumArt[key],
                tracks = its.sortedWith(
                    compareBy<FolderSong>({ it.discNo ?: 1 }, { it.dir }, { it.trackNo ?: Int.MAX_VALUE }, { it.name }),
                ).map { tracks.getValue(it.row) },
                genres = genres(its),
            )
        }
        val artistInfo = songs.filter { it.artist != null }.groupBy { artistId(it.artist) }.filterKeys { it != null }
            .entries.associate { (id, its) ->
                id!! to ArtistDetail(
                    id = id,
                    name = its.first().artist.orEmpty(),
                    artHash = its.firstNotNullOfOrNull { tracks.getValue(it.row).artHash },
                    genres = genres(its),
                )
            }
        return Shelf(
            songs = songs.map { ShelfSong(tracks.getValue(it.row), it.addedAt) },
            albumInfo = albumInfo,
            artistInfo = artistInfo,
            savedPlaylists = dao.playlists().map { list ->
                SavedPlaylist(folderId(list.row), list.name, songs = list.rows().map(::folderId))
            },
            lyrics = dao.lyricLevels().associate { folderId(it.song) to it.level },
            ownLists = true,
        )
    }

    /** Every artist's and album's number, with new ones for new names. */
    private suspend fun numbers(places: Collection<FolderPlace>): Map<Pair<String, String>, Long> {
        suspend fun known() = dao.names().associate { (it.kind to it.name) to folderId(it.row) }
        val wanted = places.flatMapTo(HashSet()) { place ->
            listOfNotNull(
                place.artist?.takeIf { it.isNotBlank() }?.let { ARTIST to plainWords(it) },
                place.albumArtist.takeIf { it.isNotBlank() }?.let { ARTIST to plainWords(it) },
                place.albumKey?.let { ALBUM to it },
            )
        }
        val have = known()
        val new = wanted.filter { it !in have }
        if (new.isEmpty()) return have
        dao.addNames(new.map { (kind, name) -> FolderName(kind = kind, name = name) })
        return known()
    }

    /** "Skip, play less" songs mostly stay out of what's drawn at random. */
    private suspend fun fewer(songs: List<Track>): List<Track> {
        val less = dao.playLess(System.currentTimeMillis() - PLAY_LESS_MS).mapTo(HashSet(), ::folderId)
        return songs.filter { it.id !in less || Math.random() < 0.25 }.ifEmpty { songs }
    }

    override suspend fun wild(exclude: Collection<Long>) = fewer(super.wild(exclude))

    override suspend fun radio(seed: Long, exclude: Collection<Long>) = fewer(super.radio(seed, exclude))

    override suspend fun lyrics(id: Long): Lyrics? = dao.lyrics(folderRow(id))?.let { read(it) }

    private fun read(saved: FolderLyrics): Lyrics? = runCatching { json.decodeFromString<Lyrics>(saved.json) }.getOrNull()

    override suspend fun allLyrics(): List<Pair<Long, Lyrics>> =
        dao.everyLyrics().mapNotNull { saved -> read(saved)?.let { folderId(saved.song) to it } }

    override suspend fun lately(): List<Long> = dao.plays(HISTORY_PAGE, 0).map { folderId(it.song) }.distinct()

    // ---- what you do with it ----

    suspend fun history(offset: Int): List<Track> =
        shelf().some(dao.plays(HISTORY_PAGE, offset).map { folderId(it.song) })

    suspend fun addPlay(id: Long, msPlayed: Long, at: Long, playLess: Boolean) =
        dao.addPlay(FolderPlay(song = folderRow(id), msPlayed = msPlayed, at = at, playLess = playLess))

    /** Where the queue is, for Carry on. Only this folder's songs count. */
    fun saveResume(save: ResumeSave) {
        prefs.resume = save
        playedLast = true
    }

    /** The song last playing was one of these, so headphones carry on with it. */
    var playedLast: Boolean
        get() = settings.getBoolean(PLAYED_LAST, false)
        set(value) {
            if (value != playedLast) settings.edit { putBoolean(PLAYED_LAST, value) }
        }

    @Synchronized
    fun setLike(kind: String, id: Long, on: Boolean) {
        fun Set<Long>.with() = if (on) this + id else this - id
        when (kind) {
            "artist" -> prefs.likedArtistIds = prefs.likedArtistIds.with()
            "album" -> prefs.likedAlbumIds = prefs.likedAlbumIds.with()
            else -> prefs.likedIds = prefs.likedIds.with()
        }
    }

    @Synchronized
    fun setBlock(kind: String, ref: String, on: Boolean) {
        val id = "$kind:$ref"
        prefs.blocked = if (on) prefs.blocked + id else prefs.blocked - id
    }

    suspend fun blocks(): List<GoBlock> {
        val shelf = shelf()
        return prefs.blocked.mapNotNull { block ->
            val kind = block.substringBefore(':')
            val id = block.substringAfter(':').toLongOrNull() ?: return@mapNotNull null
            val name = runCatching {
                when (kind) {
                    "artist" -> shelf.artist(id).name
                    "album" -> shelf.album(id).title
                    else -> shelf.track(id).title
                }
            }.getOrNull() ?: return@mapNotNull null
            GoBlock(kind, id.toString(), name)
        }.sortedBy { plainWords(it.name) }
    }

    suspend fun createPlaylist(name: String, songs: List<Long>): GoPlaylistDetail {
        val row = dao.putPlaylist(FolderPlaylist(name = name, songs = rows(songs)))
        changed()
        return playlist(folderId(row))
    }

    suspend fun renamePlaylist(id: Long, name: String) = change(id) { it.copy(name = name) }

    suspend fun setPlaylistSongs(id: Long, songs: List<Long>) = change(id) { it.copy(songs = rows(songs)) }

    suspend fun addToPlaylist(id: Long, song: Long) = change(id) { it.copy(songs = (it.rows() + folderRow(song)).joinToString(",")) }

    /** Takes out the song at this place. */
    suspend fun removeEntry(id: Long, entry: Long) =
        change(id) { list -> list.copy(songs = list.rows().filterIndexed { at, _ -> at.toLong() != entry }.joinToString(",")) }

    suspend fun deletePlaylist(id: Long) {
        dao.deletePlaylist(folderRow(id))
        changed()
    }

    private fun rows(songs: List<Long>) = songs.filter(::isFolderId).joinToString(",") { folderRow(it).toString() }

    private suspend fun change(id: Long, how: (FolderPlaylist) -> FolderPlaylist) {
        val list = dao.playlist(folderRow(id)) ?: throw ApiException(404, t("off.not_on_phone"))
        dao.putPlaylist(how(list))
        changed()
    }

    companion object {
        private const val TAG = "DjinnFolder"
        private const val TREE = "music_folder"
        private const val NAME = "music_folder_name"
        private const val TAP = "music_folder_tap"
        private const val PLAYED_LAST = "music_folder_last"
        private const val ARTIST = "artist"
        private const val ALBUM = "album"
        private const val READ_SECONDS = 15L
        private const val HISTORY_PAGE = 100
        private val PICTURE = Regex("^$ART_MARK[0-9a-f]{40}$")
        private val COLUMNS = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_SIZE,
            DocumentsContract.Document.COLUMN_LAST_MODIFIED,
        )
        private val TAGS = listOf(
            MediaMetadataRetriever.METADATA_KEY_TITLE,
            MediaMetadataRetriever.METADATA_KEY_ARTIST,
            MediaMetadataRetriever.METADATA_KEY_ALBUMARTIST,
            MediaMetadataRetriever.METADATA_KEY_ALBUM,
            MediaMetadataRetriever.METADATA_KEY_CD_TRACK_NUMBER,
            MediaMetadataRetriever.METADATA_KEY_DISC_NUMBER,
            MediaMetadataRetriever.METADATA_KEY_YEAR,
            MediaMetadataRetriever.METADATA_KEY_DATE,
            MediaMetadataRetriever.METADATA_KEY_GENRE,
            MediaMetadataRetriever.METADATA_KEY_DURATION,
        )

        /** Whether a picture's name is one of these. */
        fun isPicture(hash: String) = PICTURE.matches(hash)
    }
}
