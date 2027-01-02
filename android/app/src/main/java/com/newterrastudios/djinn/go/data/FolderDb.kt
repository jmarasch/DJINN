package com.newterrastudios.djinn.go.data

import android.content.Context
import androidx.room.ColumnInfo
import androidx.room.Dao
import androidx.room.Database
import androidx.room.Entity
import androidx.room.Index
import androidx.room.Insert
import androidx.room.OnConflictStrategy
import androidx.room.PrimaryKey
import androidx.room.Query
import androidx.room.Room
import androidx.room.RoomDatabase

/** A song in the Music Folder, as its tags (or its name and folder) describe it. */
@Entity(tableName = "songs", indices = [Index("doc", unique = true)])
data class FolderSong(
    @PrimaryKey(autoGenerate = true) val row: Long = 0,
    /** Android's id for the file. */
    val doc: String,
    /** The folder it's in, from the Music Folder down; empty for the top. */
    val dir: String,
    val name: String,
    val bytes: Long,
    /** Changes when the file, its lyrics file or its folder's picture does. */
    val stamp: String,
    val title: String,
    val artist: String?,
    @ColumnInfo(name = "album_artist") val albumArtist: String?,
    val album: String?,
    @ColumnInfo(name = "track_no") val trackNo: Int?,
    @ColumnInfo(name = "disc_no") val discNo: Int?,
    val year: Int?,
    val genre: String?,
    @ColumnInfo(name = "duration_ms") val durationMs: Long?,
    val art: String?,
    val gain: Float,
    @ColumnInfo(name = "added_at") val addedAt: Long,
    /** False for a file with no music in it, kept so it isn't read again and again. */
    val playable: Boolean = true,
)

/** An artist's or album's number, which stays the same from one look at the folder to the next. */
@Entity(tableName = "names", indices = [Index("kind", "name", unique = true)])
data class FolderName(
    @PrimaryKey(autoGenerate = true) val row: Long = 0,
    val kind: String,
    val name: String,
)

@Entity(tableName = "lyrics")
data class FolderLyrics(
    @PrimaryKey val song: Long,
    val json: String,
    /** 1 for words, 2 for timed. */
    val level: Int,
)

data class FolderLyricsLevel(val song: Long, val level: Int)

@Entity(tableName = "playlists")
data class FolderPlaylist(
    @PrimaryKey(autoGenerate = true) val row: Long = 0,
    val name: String,
    /** Song rows in order, with commas between. */
    val songs: String = "",
) {
    fun rows(): List<Long> = songs.split(',').mapNotNull { it.toLongOrNull() }
}

@Entity(tableName = "plays")
data class FolderPlay(
    @PrimaryKey(autoGenerate = true) val row: Long = 0,
    val song: Long,
    @ColumnInfo(name = "ms_played") val msPlayed: Long,
    val at: Long,
    @ColumnInfo(name = "play_less") val playLess: Boolean,
)

@Dao
interface FolderDao {
    @Query("SELECT * FROM songs WHERE playable = 1")
    suspend fun songs(): List<FolderSong>

    /** Files with no music in them too. */
    @Query("SELECT * FROM songs")
    suspend fun files(): List<FolderSong>

    @Query("SELECT * FROM songs WHERE `row` = :row")
    suspend fun song(row: Long): FolderSong?

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun putSong(song: FolderSong): Long

    @Query("DELETE FROM songs WHERE `row` = :row")
    suspend fun deleteSong(row: Long)

    @Query("SELECT * FROM names")
    suspend fun names(): List<FolderName>

    @Insert
    suspend fun addNames(names: List<FolderName>)

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun putLyrics(lyrics: FolderLyrics)

    @Query("DELETE FROM lyrics WHERE song = :song")
    suspend fun deleteLyrics(song: Long)

    @Query("SELECT song, level FROM lyrics")
    suspend fun lyricLevels(): List<FolderLyricsLevel>

    @Query("SELECT * FROM lyrics WHERE song = :song")
    suspend fun lyrics(song: Long): FolderLyrics?

    @Query("SELECT * FROM lyrics")
    suspend fun everyLyrics(): List<FolderLyrics>

    @Query("SELECT * FROM playlists ORDER BY name COLLATE NOCASE")
    suspend fun playlists(): List<FolderPlaylist>

    @Query("SELECT * FROM playlists WHERE `row` = :row")
    suspend fun playlist(row: Long): FolderPlaylist?

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun putPlaylist(list: FolderPlaylist): Long

    @Query("DELETE FROM playlists WHERE `row` = :row")
    suspend fun deletePlaylist(row: Long)

    @Insert
    suspend fun addPlay(play: FolderPlay)

    @Query("SELECT * FROM plays WHERE song IN (SELECT `row` FROM songs) ORDER BY at DESC, `row` DESC LIMIT :limit OFFSET :offset")
    suspend fun plays(limit: Int, offset: Int): List<FolderPlay>

    @Query("SELECT DISTINCT song FROM plays WHERE play_less = 1 AND at > :since")
    suspend fun playLess(since: Long): List<Long>
}

/** Apart from the server's songs, so nothing that clears those ever touches it. */
@Database(
    entities = [FolderSong::class, FolderName::class, FolderLyrics::class, FolderPlaylist::class, FolderPlay::class],
    version = 1,
    exportSchema = false,
)
abstract class FolderDb : RoomDatabase() {
    abstract fun dao(): FolderDao

    companion object {
        fun open(context: Context) = Room.databaseBuilder(context, FolderDb::class.java, "folder.db").build()
    }
}
