package com.newterrastudios.djinn.go.player

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import com.newterrastudios.djinn.go.DjinnApp
import com.newterrastudios.djinn.go.data.MusicFolder
import okhttp3.Request
import java.io.File
import java.io.FileNotFoundException

/** Pictures kept for the car, and the most kept. */
private const val FOLDER = "car-art"
private const val KEEP = 300

/** An art hash as the server names pictures, and the sizes it makes. */
private val HASH = Regex("^[0-9a-f]{8,64}$")

private fun isPicture(name: String) = HASH.matches(name) || MusicFolder.isPicture(name)

private val SIZES = 32..2048

/**
 * Song pictures as `content://` addresses, for Android Auto: the car's own
 * screens (the half-screen player card, for one) only load pictures from
 * these, not from the web. Each picture is fetched from the server in use
 * once and kept. The app's own screens read them the same way.
 *
 * Open to other apps so the car can read it; it hands out only album
 * pictures, by the server's hash of the picture.
 */
@OptIn(UnstableApi::class)
class ArtProvider : ContentProvider() {
    override fun onCreate(): Boolean {
        authority = context?.packageName?.let { "$it.art" }
        return true
    }

    override fun getType(uri: Uri) = "image/jpeg"

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        if (mode != "r") throw FileNotFoundException("read only")
        val (hash, size) = parse(uri) ?: throw FileNotFoundException("not a picture")
        val context = context ?: throw FileNotFoundException("not ready")
        val app = context.applicationContext as DjinnApp
        app.folder.picture(hash)?.let { return ParcelFileDescriptor.open(it, ParcelFileDescriptor.MODE_READ_ONLY) }
        val folder = File(context.cacheDir, FOLDER).apply { mkdirs() }
        val file = File(folder, "$hash-$size")
        if (file.length() == 0L) fetch(app, hash, size, folder, file)
        else file.setLastModified(System.currentTimeMillis())
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
    }

    private fun fetch(app: DjinnApp, hash: String, size: Int, folder: File, file: File) {
        val url = app.api.artUrl(hash, size) ?: throw FileNotFoundException("no server")
        val part = File(folder, "${file.name}.part")
        try {
            app.api.http.newCall(Request.Builder().url(url).build()).execute().use { response ->
                val body = response.body
                if (!response.isSuccessful) throw FileNotFoundException("the server said ${response.code}")
                part.outputStream().use { body.byteStream().copyTo(it) }
            }
        } catch (e: FileNotFoundException) {
            part.delete()
            throw e
        } catch (e: Exception) {
            part.delete()
            throw FileNotFoundException("couldn't fetch the picture: ${e.message}")
        }
        if (!part.renameTo(file)) throw FileNotFoundException("couldn't keep the picture")
        trim(folder)
    }

    /** Oldest-used pictures go past [KEEP]. */
    private fun trim(folder: File) {
        val kept = folder.listFiles()?.filter { !it.name.endsWith(".part") } ?: return
        if (kept.size <= KEEP) return
        kept.sortedBy { it.lastModified() }.take(kept.size - KEEP).forEach { it.delete() }
    }

    override fun query(
        uri: Uri,
        projection: Array<out String>?,
        selection: String?,
        selectionArgs: Array<out String>?,
        sortOrder: String?,
    ): Cursor? = null

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?) = 0

    override fun update(
        uri: Uri,
        values: ContentValues?,
        selection: String?,
        selectionArgs: Array<out String>?,
    ) = 0

    companion object {
        /** Set when Android starts the provider, before anything else in the app. */
        @Volatile
        internal var authority: String? = null

        /** The `content://` address of a picture, or null before the provider runs. */
        fun uri(hash: String?, size: Int): Uri? {
            val at = authority ?: return null
            if (hash == null || !isPicture(hash) || size !in SIZES) return null
            return Uri.Builder().scheme("content").authority(at).appendPath(hash).appendPath(size.toString()).build()
        }

        /** The hash and size a picture's address names, if it is one. */
        internal fun parse(uri: Uri): Pair<String, Int>? {
            val parts = uri.pathSegments
            if (parts.size != 2) return null
            val hash = parts[0].takeIf(::isPicture) ?: return null
            val size = parts[1].toIntOrNull()?.takeIf { it in SIZES } ?: return null
            return hash to size
        }
    }
}
