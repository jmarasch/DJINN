package com.newterrastudios.djinn.go.data

import com.newterrastudios.djinn.go.i18n.t
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.text.Normalizer

/** A playlist as saved on the phone: its songs by number, in order. */
@Serializable
data class SavedPlaylist(
    val id: Long,
    val name: String,
    val mine: Boolean = true,
    val owner: String? = null,
    val shared: Boolean = false,
    val songs: List<Long> = emptyList(),
)

/** A song on the phone, and when it got there. */
data class ShelfSong(val track: Track, val addedAt: Long)

/** Words as search and sorting see them: no capitals, no accents. */
internal fun plainWords(text: String): String =
    Normalizer.normalize(text.lowercase(), Normalizer.Form.NFD)
        .replace(ACCENTS, "")
        .replace('\u2019', '\'')
        .trim()

private val ACCENTS = Regex("\\p{Mn}+")

/** Where each letter starts in names already in order; anything else is under "#". */
internal fun letterJumps(names: List<String>): List<Jump> {
    val jumps = mutableListOf<Jump>()
    names.forEachIndexed { index, name ->
        val first = plainWords(name).firstOrNull()?.uppercaseChar()
        val label = if (first != null && first in 'A'..'Z') first.toString() else "#"
        if (jumps.none { it.label == label }) jumps += Jump(label, index)
    }
    return jumps
}

/** Names in A to Z order, with digits and signs first, where the strip's "#" is. */
private fun <T> List<T>.byName(name: (T) -> String): List<T> =
    map { it to plainWords(name(it)) }
        .sortedWith(compareBy({ it.second.firstOrNull()?.let { c -> c in 'a'..'z' } ?: false }, { it.second }))
        .map { it.first }

/** Every word typed is somewhere in the text. */
private fun hasWords(text: String, words: List<String>) = words.all { it in text }

private const val SONGS_AT_ONCE = 25
private const val NEWEST = 30

/**
 * The library as it is on this phone: what the screens, search, the car and
 * wild play see while GO is offline. Everything is worked out from the songs
 * kept here and what was saved with them.
 */
class Shelf(
    songs: List<ShelfSong>,
    /** Albums and artists as the server described them, without their songs. */
    private val albumInfo: Map<Long, AlbumDetail> = emptyMap(),
    private val artistInfo: Map<Long, ArtistDetail> = emptyMap(),
    savedPlaylists: List<SavedPlaylist> = emptyList(),
    /** Songs by number whose lyrics are saved: 1 for words, 2 for timed. */
    lyrics: Map<Long, Int> = emptyMap(),
    /** The playlists live here, not on a server: empty ones show, and songs can be taken out. */
    private val ownLists: Boolean = false,
) {
    private val shelf = songs.map { it.copy(track = it.track.copy(lyrics = lyrics[it.track.id] ?: 0)) }
    private val tracks = shelf.map { it.track }
    private val byId = tracks.associateBy { it.id }
    private val added = shelf.associate { it.track.id to it.addedAt }
    private val byAlbum = tracks.filter { it.albumId != null }.groupBy { it.albumId!! }
    private val byArtist = tracks.filter { it.artistId != null }.groupBy { it.artistId!! }

    private val allAlbums = byAlbum.map { (id, its) ->
        val info = albumInfo[id]
        Album(
            id = id,
            title = info?.title ?: its.first().album.orEmpty(),
            artistId = info?.artistId ?: its.first().artistId ?: 0,
            artist = info?.artist ?: its.first().artist.orEmpty(),
            year = info?.year,
            artHash = info?.artHash ?: its.firstNotNullOfOrNull { it.artHash },
            label = info?.label,
            added = its.maxOf { added[it.id] ?: 0 },
            songs = its.size.toLong(),
            genres = info?.genres,
        )
    }

    private val allArtists = byArtist.map { (id, its) ->
        val info = artistInfo[id]
        ArtistSummary(
            id = id,
            name = info?.name ?: its.first().artist.orEmpty(),
            artHash = info?.artHash ?: its.firstNotNullOfOrNull { it.artHash },
            trackCount = its.size.toLong(),
            albums = its.mapNotNull { it.albumId }.distinct().size.toLong(),
            genres = info?.genres,
        )
    }

    private val playlistsHere = savedPlaylists.filter { list -> ownLists || list.songs.any { it in byId } }

    private fun missing(): Nothing = throw ApiException(404, t("off.not_on_phone"))

    private fun <T> page(all: List<T>, offset: Int) = Page(all.drop(offset), all.size.toLong())

    private fun yearOf(track: Track) = track.albumId?.let { albumInfo[it]?.year }

    private fun sortedSongs(sort: String): List<Track> = when (sort) {
        "artist" -> tracks.byName { "${it.artist.orEmpty()} ${it.album.orEmpty()}" }
        "added" -> tracks.sortedByDescending { added[it.id] }
        "year" -> tracks.byName { it.title }.sortedByDescending { yearOf(it) ?: 0 }
        "oldest" -> tracks.byName { it.title }.sortedBy { yearOf(it) ?: Int.MAX_VALUE }
        else -> tracks.byName { it.title }
    }

    private fun sortedAlbums(sort: String): List<Album> = when (sort) {
        "added" -> allAlbums.sortedByDescending { it.added }
        "year" -> allAlbums.byName { it.title }.sortedByDescending { it.year ?: 0 }
        "oldest" -> allAlbums.byName { it.title }.sortedBy { it.year ?: Int.MAX_VALUE }
        else -> allAlbums.byName { it.title }
    }

    private fun sortedArtists(sort: String): List<ArtistSummary> =
        if (sort == "added") {
            allArtists.sortedByDescending { artist -> byArtist[artist.id].orEmpty().maxOfOrNull { added[it.id] ?: 0 } }
        } else {
            allArtists.byName { it.name }
        }

    fun songs(sort: String, offset: Int) = page(sortedSongs(sort), offset)
    fun albums(sort: String, offset: Int) = page(sortedAlbums(sort), offset)
    fun artists(sort: String, offset: Int) = page(sortedArtists(sort), offset)

    fun songJumps(sort: String): List<Jump> = when (sort) {
        "title" -> letterJumps(sortedSongs(sort).map { it.title })
        "artist" -> letterJumps(sortedSongs(sort).map { it.artist.orEmpty() })
        else -> emptyList()
    }

    fun albumJumps(sort: String) = if (sort == "name") letterJumps(sortedAlbums(sort).map { it.title }) else emptyList()
    fun artistJumps(sort: String) = if (sort == "name") letterJumps(sortedArtists(sort).map { it.name }) else emptyList()

    fun track(id: Long): Track = byId[id] ?: missing()

    private fun albumSongs(id: Long): List<Track> {
        // The album's own order, which knows about discs; then by number.
        val place = albumInfo[id]?.tracks.orEmpty().withIndex().associate { (at, song) -> song.id to at }
        return byAlbum[id].orEmpty()
            .sortedWith(compareBy({ place[it.id] ?: Int.MAX_VALUE }, { it.trackNo ?: Int.MAX_VALUE }, { it.title }))
    }

    fun album(id: Long): AlbumDetail {
        val album = allAlbums.firstOrNull { it.id == id } ?: missing()
        return AlbumDetail(
            id = id,
            title = album.title,
            artistId = album.artistId,
            artist = album.artist,
            year = album.year,
            artHash = album.artHash,
            label = album.label,
            tracks = albumSongs(id),
            genres = album.genres,
        )
    }

    fun artistSongs(id: Long, offset: Int, limit: Int): ArtistSongs {
        val its = byArtist[id].orEmpty()
        val ordered = its.groupBy { it.albumId }.entries
            .sortedWith(compareBy({ it.key?.let { album -> albumInfo[album]?.year } ?: Int.MAX_VALUE }, { it.value.first().album }))
            .flatMap { (album, songs) ->
                val mine = songs.mapTo(HashSet()) { it.id }
                if (album == null) songs.sortedBy { it.title } else albumSongs(album).filter { it.id in mine }
            }
        return ArtistSongs(ordered.size.toLong(), ordered.drop(offset).take(limit))
    }

    fun artist(id: Long): ArtistDetail {
        val its = byArtist[id].orEmpty()
        val own = allAlbums.filter { it.artistId == id }
        if (its.isEmpty() && own.isEmpty()) missing()
        val info = artistInfo[id]
        val summary = allArtists.firstOrNull { it.id == id }
        val on = its.mapNotNullTo(HashSet()) { it.albumId }
        return ArtistDetail(
            id = id,
            name = info?.name ?: summary?.name ?: own.first().artist,
            artHash = info?.artHash ?: summary?.artHash,
            bio = info?.bio,
            topTracks = artistSongs(id, 0, 10).tracks,
            albums = own,
            appearsOn = allAlbums.filter { it.artistId != id && it.id in on },
            genres = info?.genres,
        )
    }

    fun playlists(): List<GoPlaylist> = playlistsHere.map { list ->
        GoPlaylist(
            id = list.id,
            name = list.name,
            tracks = list.songs.count { it in byId }.toLong(),
            owner = list.owner,
            mine = list.mine,
            shared = list.shared,
        )
    }

    fun playlist(id: Long): GoPlaylistDetail {
        val list = playlistsHere.firstOrNull { it.id == id } ?: missing()
        val here = list.songs.withIndex().filter { it.value in byId }
        val songs = here.map { byId.getValue(it.value) }
        return GoPlaylistDetail(
            id = id,
            name = list.name,
            mine = list.mine,
            owner = list.owner,
            shared = list.shared,
            songs = songs,
            rows = songs.mapIndexed { at, song ->
                // Its place in the whole list, songs that are gone included.
                val entry = if (ownLists) here[at].index.toLong() else 0
                PlaylistRow(entryId = entry, removable = ownLists, songIndex = at, title = song.title, artist = song.artist)
            },
        )
    }

    fun liked(songs: Set<Long>, albums: Set<Long>, artists: Set<Long>) = Liked(
        tracks = tracks.filter { it.id in songs }.byName { it.title },
        albums = allAlbums.filter { it.id in albums }.byName { it.title },
        artists = allArtists.filter { it.id in artists }.byName { it.name },
    )

    fun newest(): List<Track> = sortedSongs("added").take(NEWEST)

    /** The songs of these that are here, in the same order. */
    fun everySong(): List<Track> = tracks.sortedBy { plainWords(it.title) }

    fun some(ids: List<Long>): List<Track> = ids.mapNotNull { byId[it] }

    /** Where a queue left off, without the songs that aren't here. */
    fun resume(saved: ResumeSave?): GoResume? {
        saved ?: return null
        val playing = saved.queue.getOrNull(saved.position) ?: return null
        val here = saved.queue.withIndex().filter { it.value in byId }
        if (here.isEmpty()) return null
        val at = here.indexOfFirst { it.index >= saved.position }.takeIf { it >= 0 } ?: return null
        return GoResume(
            queue = here.map { it.value },
            position = at,
            positionMs = if (here[at].value == playing) saved.positionMs else 0,
            songs = some(here.map { it.value }),
        )
    }

    fun search(query: String): SearchResults {
        val words = plainWords(query).split(' ').filter { it.isNotEmpty() }
        if (words.isEmpty()) return SearchResults()
        val whole = words.joinToString(" ")
        // A name starting with what was typed comes before one only containing it.
        fun rank(name: String): Int {
            val plain = plainWords(name)
            return when {
                plain == whole -> 0
                plain.startsWith(whole) -> 1
                hasWords(plain, words) -> 2
                else -> 3
            }
        }
        return SearchResults(
            tracks = tracks
                .filter { hasWords(plainWords("${it.title} ${it.artist.orEmpty()} ${it.album.orEmpty()}"), words) }
                .byName { it.title }.sortedBy { rank(it.title) }.take(100),
            albums = allAlbums.filter { hasWords(plainWords("${it.title} ${it.artist}"), words) }
                .byName { it.title }.sortedBy { rank(it.title) }.take(20),
            artists = allArtists.filter { hasWords(plainWords(it.name), words) }
                .byName { it.name }.sortedBy { rank(it.name) }.take(20)
                .map { Artist(it.id, it.name, it.artHash) },
        )
    }

    private fun isBlocked(song: Track, blocked: Set<String>): Boolean =
        "track:${song.id}" in blocked ||
            song.artistId?.let { "artist:$it" in blocked } == true ||
            song.albumId?.let { "album:$it" in blocked } == true ||
            genresOf(song).any { "genre:${genreKey(it)}" in blocked }

    private fun genresOf(song: Track): List<String> =
        (song.albumId?.let { albumInfo[it]?.genres } ?: song.artistId?.let { artistInfo[it]?.genres })
            ?.split(',')?.map { it.trim() }?.filter { it.isNotEmpty() }.orEmpty()

    /** Songs at random, leaving out what's lined up until everything has been. */
    fun wild(exclude: Collection<Long>, blocked: Set<String>): List<Track> {
        val allowed = tracks.filterNot { isBlocked(it, blocked) }
        val lined = exclude.toSet()
        val fresh = allowed.filter { it.id !in lined }
        if (fresh.isNotEmpty()) return fresh.shuffled().take(SONGS_AT_ONCE)
        val last = exclude.lastOrNull()
        return allowed.filter { it.id != last || allowed.size == 1 }.shuffled().take(SONGS_AT_ONCE)
    }

    /** Songs like one: by the same artist or in its genres, mixed up. */
    fun radio(seed: Long, exclude: Collection<Long>, blocked: Set<String>): List<Track> {
        val from = byId[seed]
        val genres = from?.let(::genresOf).orEmpty().mapTo(HashSet(), ::genreKey)
        val lined = exclude.toSet() + seed
        return tracks
            .filter { it.id !in lined && !isBlocked(it, blocked) }
            .map { song ->
                val shared = genresOf(song).count { genreKey(it) in genres }
                val same = from?.artistId != null && song.artistId == from.artistId
                song to shared.coerceAtMost(3) * 0.5 + (if (same) 0.5 else 0.0) + Math.random()
            }
            .sortedByDescending { it.second }
            .take(SONGS_AT_ONCE)
            .map { it.first }
    }
}

/** The line of saved lyrics with the words typed, or null when they aren't all there. */
internal fun lyricLine(lyrics: Lyrics, query: String): Pair<String, String>? {
    val words = plainWords(query).split(' ').filter { it.isNotEmpty() }
    if (words.isEmpty()) return null
    val lines = lyrics.lines?.map { it.text } ?: lyrics.plain?.lines().orEmpty()
    val whole = words.joinToString(" ")
    val plain = lines.map(::plainWords)
    plain.indexOfFirst { whole in it }.takeIf { it >= 0 }?.let { return lines[it] to "phrase" }
    if (!hasWords(plain.joinToString(" "), words)) return null
    val best = plain.indices.maxByOrNull { at -> words.count { it in plain[at] } } ?: return null
    return lines[best] to "words"
}

/** The library's lists, wherever they come from. */
interface LibraryLists {
    suspend fun artists(sort: String, offset: Int): Page<ArtistSummary>
    suspend fun albums(sort: String, filter: String, offset: Int): Page<Album>
    suspend fun songs(sort: String, offset: Int): Page<Track>
    suspend fun artistJumps(sort: String): List<Jump>
    suspend fun albumJumps(sort: String, filter: String): List<Jump>
    suspend fun songJumps(sort: String): List<Jump>
}

/** A library on this phone, as the screens ask for it. */
abstract class ShelfLibrary(
    /** Where its hearts, blocks and place in the queue are kept. */
    protected val prefs: Prefs,
) : LibraryLists {
    protected abstract suspend fun shelf(): Shelf

    /** Songs played lately, newest first. */
    protected abstract suspend fun lately(): List<Long>

    abstract suspend fun lyrics(id: Long): Lyrics?

    /** Every song's saved words. */
    protected abstract suspend fun allLyrics(): List<Pair<Long, Lyrics>>

    override suspend fun songs(sort: String, offset: Int) = shelf().songs(sort, offset)
    override suspend fun albums(sort: String, filter: String, offset: Int) = shelf().albums(sort, offset)
    override suspend fun artists(sort: String, offset: Int) = shelf().artists(sort, offset)
    override suspend fun songJumps(sort: String) = shelf().songJumps(sort)
    override suspend fun albumJumps(sort: String, filter: String) = shelf().albumJumps(sort)
    override suspend fun artistJumps(sort: String) = shelf().artistJumps(sort)
    suspend fun track(id: Long) = shelf().track(id)
    suspend fun album(id: Long) = shelf().album(id)
    suspend fun artist(id: Long) = shelf().artist(id)
    suspend fun artistSongs(id: Long, offset: Int, limit: Int) = shelf().artistSongs(id, offset, limit)
    suspend fun playlists() = shelf().playlists()
    suspend fun playlist(id: Long) = shelf().playlist(id)
    suspend fun liked() = shelf().liked(prefs.likedIds, prefs.likedAlbumIds, prefs.likedArtistIds)
    suspend fun search(query: String) = shelf().search(query)
    open suspend fun wild(exclude: Collection<Long>) = shelf().wild(exclude, prefs.blocked)
    open suspend fun radio(seed: Long, exclude: Collection<Long>) = shelf().radio(seed, exclude, prefs.blocked)

    suspend fun home(): GoHome {
        val shelf = shelf()
        return GoHome(
            resume = shelf.resume(prefs.resume),
            recent = shelf.some(lately().take(NEWEST)),
            playlists = shelf.playlists(),
            newest = shelf.newest(),
        )
    }

    suspend fun searchLyrics(query: String, limit: Int): LyricsFound {
        val shelf = shelf()
        val hits = allLyrics().mapNotNull { (id, lyrics) ->
            val track = shelf.some(listOf(id)).firstOrNull() ?: return@mapNotNull null
            lyricLine(lyrics, query)?.let { (line, how) -> LyricHit(track, line, how) }
        }.sortedBy { if (it.how == "phrase") 0 else 1 }
        return LyricsFound(hits.take(limit), hits.size > limit)
    }
}

/** The songs kept from a server, and what's saved alongside them. */
class PhoneLibrary(private val offline: OfflineStore, prefs: Prefs) : ShelfLibrary(prefs) {
    private val json = Json { ignoreUnknownKeys = true }
    private var held: Pair<String, Shelf>? = null

    /** Worked out again only when something here has changed. */
    override suspend fun shelf(): Shelf {
        val scope = offline.scope() ?: throw OfflineModeOn()
        val key = "$scope|${offline.changes.get()}|${offline.isLocked()}"
        held?.let { (of, shelf) -> if (of == key) return shelf }
        val dao = offline.dao
        fun <T> read(saved: List<SavedItem>, parse: (String) -> T): Map<Long, T> =
            saved.mapNotNull { item -> runCatching { item.id to parse(item.json) }.getOrNull() }.toMap()
        val adds = dao.adds().filter { it.server == scope }.groupBy({ it.playlistId }, { it.trackId })
        val lists = read(dao.saved(scope, SAVED_PLAYLIST)) { json.decodeFromString<SavedPlaylist>(it) }.values
            .map { it.copy(songs = it.songs + adds[it.id].orEmpty()) }
            .sortedBy { plainWords(it.name) }
        val made = Shelf(
            songs = offline.playable(scope).map { ShelfSong(it.toTrack(), it.addedAt) },
            albumInfo = read(dao.saved(scope, SAVED_ALBUM)) { json.decodeFromString<AlbumDetail>(it) },
            artistInfo = read(dao.saved(scope, SAVED_ARTIST)) { json.decodeFromString<ArtistDetail>(it) },
            savedPlaylists = lists,
            lyrics = dao.levels(scope, SAVED_LYRICS).associate { it.id to it.level },
        )
        held = key to made
        return made
    }

    override suspend fun lately(): List<Long> {
        val scope = offline.scope()
        return offline.dao.plays().filter { it.server == scope }.map { it.trackId }.reversed().distinct()
    }

    override suspend fun lyrics(id: Long): Lyrics? {
        val scope = offline.scope() ?: return null
        if (offline.isLocked()) return null
        val saved = offline.dao.savedItem(scope, SAVED_LYRICS, id) ?: return null
        return runCatching { json.decodeFromString<Lyrics?>(saved.json) }.getOrNull()
    }

    override suspend fun allLyrics(): List<Pair<Long, Lyrics>> {
        val scope = offline.scope() ?: return emptyList()
        return offline.dao.savedAtLeast(scope, SAVED_LYRICS, 1).mapNotNull { item ->
            runCatching { json.decodeFromString<Lyrics?>(item.json) }.getOrNull()?.let { item.id to it }
        }
    }
}
