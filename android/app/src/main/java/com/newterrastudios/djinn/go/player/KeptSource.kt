package com.newterrastudios.djinn.go.player

import android.net.Uri
import androidx.core.net.toUri
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.ResolvingDataSource
import com.newterrastudios.djinn.go.data.MusicFolder
import com.newterrastudios.djinn.go.data.OfflineStore
import com.newterrastudios.djinn.go.data.isFolderId
import com.newterrastudios.djinn.go.data.parseKeptMediaId
import java.io.File
import java.io.FileNotFoundException
import java.io.InterruptedIOException
import kotlinx.coroutines.runBlocking

/** A song kept from another server: played from its copy or not at all. */
private const val KEPT_HOST = "kept"

/** The error's message when another server's kept song is locked; [PlayerState] words it. */
internal const val KEPT_LOCKED = "kept-song-locked"

/** A Music Folder song's file couldn't be opened, so it's gone (or its memory card is). Error codes from 2000 are reading. */
internal fun PlaybackException.isFolderGone(song: MediaItem?): Boolean =
    errorCode in 2000..2999 && song?.mediaId?.toLongOrNull()?.let(::isFolderId) == true

/** What a Music Folder song's cache key names instead of an account. */
private const val FOLDER_KEY = "folder"

/** The address and cache key of a song on the server in use, by the account's scope. */
internal fun trackUri(id: String): Uri = "$TRACK_SCHEME://track/$id".toUri()
internal fun trackKey(scope: String?, id: String) =
    "${if (id.toLongOrNull()?.let(::isFolderId) == true) FOLDER_KEY else scope}|$id"

/** The address of a song kept from another server; its media id is its key. */
internal fun keptUri(id: Long): Uri = "$TRACK_SCHEME://$KEPT_HOST/$id".toUri()

/** The account and song number a [trackKey] or a kept song's media id names. */
internal fun parseSongKey(key: String): Pair<String, Long>? =
    parseKeptMediaId(key) ?: parseKeptMediaId("kept|$key")

/** A copy on the phone, as it is right now. */
internal data class Copy(val path: String, val version: String, val converted: Boolean)

/**
 * Where one playing of a song reads from. A song is opened again on a seek,
 * and by then its copy may be gone or a new one there: it goes on with what it
 * started with, since a converted copy and the original don't line up.
 */
internal class SongReads {
    private var opened = false
    private var copy: Copy? = null

    /** The file to read, or null to stream. [now] is the copy on the phone, if any. */
    fun next(now: Copy?): String? {
        val first = copy
        if (!opened) {
            opened = true
            copy = now
        } else if (first != null && now != first) {
            // A copy as the server has it carries on from the server.
            if (now != null || first.converted) throw FileNotFoundException("the kept copy changed while playing")
            copy = null
        }
        return copy?.path
    }
}

/**
 * Looks for a song's kept copy when it's opened, not when it's queued: a copy
 * can go (or arrive) while the song waits. One of these per playing.
 */
@UnstableApi
internal class KeptResolver(private val offline: OfflineStore, private val folder: MusicFolder) : ResolvingDataSource.Resolver {
    private val reads = SongReads()

    /** Blocks: only called from the player's loading thread. */
    override fun resolveDataSpec(dataSpec: DataSpec): DataSpec {
        if (dataSpec.uri.scheme != TRACK_SCHEME) return dataSpec
        dataSpec.uri.lastPathSegment?.toLongOrNull()?.takeIf(::isFolderId)?.let { id ->
            val file = waitFor { folder.uri(id) } ?: throw FileNotFoundException("not in the Music Folder any more")
            return dataSpec.withUri(file)
        }
        val song = dataSpec.key?.let(::parseSongKey)
        val copy = song?.let { (scope, id) ->
            waitFor { offline.keptElsewhere(scope, id) }
        }?.let { Copy(it.path, it.version, it.converted) }
        if (copy == null && dataSpec.uri.host == KEPT_HOST) {
            val locked = song != null && offline.isLockedFor(song.first)
            throw FileNotFoundException(if (locked) KEPT_LOCKED else "the kept copy is gone")
        }
        val path = reads.next(copy) ?: return dataSpec
        return dataSpec.withUri(Uri.fromFile(File(path)))
    }

    private fun <T> waitFor(what: suspend () -> T): T = try {
        runBlocking { what() }
    } catch (e: InterruptedException) {
        // The player moved on.
        throw InterruptedIOException(e.message)
    }
}
