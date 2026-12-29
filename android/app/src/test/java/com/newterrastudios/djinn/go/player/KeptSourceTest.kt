package com.newterrastudios.djinn.go.player

import com.newterrastudios.djinn.go.data.keptMediaId
import java.io.FileNotFoundException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class KeptSourceTest {
    private val original = Copy("/songs/42.mp3", "v1", converted = false)
    private val converted = Copy("/songs/42.mp3", "v1", converted = true)

    @Test
    fun aCopyGoneBeforeTheSongStartsStreams() {
        assertNull(SongReads().next(null))
    }

    @Test
    fun aCopyStillThereIsReadAgain() {
        val reads = SongReads()
        assertEquals(original.path, reads.next(original))
        assertEquals(original.path, reads.next(original))
    }

    @Test
    fun anOriginalGoneMidSongCarriesOnFromTheServer() {
        val reads = SongReads()
        reads.next(original)
        assertNull(reads.next(null))
        assertNull(reads.next(original))
    }

    @Test
    fun aConvertedCopyIsNeverMixedWithTheOriginal() {
        val reads = SongReads()
        reads.next(converted)
        assertThrows(FileNotFoundException::class.java) { reads.next(null) }
    }

    @Test
    fun aCopyArrivingMidSongWaitsForTheNextPlay() {
        val reads = SongReads()
        assertNull(reads.next(null))
        assertNull(reads.next(converted))
        assertEquals(converted.path, SongReads().next(converted))
    }

    @Test
    fun aReplacedCopyIsNotReadHalfway() {
        val reads = SongReads()
        reads.next(original)
        assertThrows(FileNotFoundException::class.java) { reads.next(original.copy(version = "v2")) }
    }

    @Test
    fun keysNameTheAccountAndSong() {
        assertEquals("dorm#3" to 42L, parseSongKey(trackKey("dorm#3", "42")))
        assertEquals("dorm#3" to 42L, parseSongKey(keptMediaId("dorm#3", 42)))
        assertNull(parseSongKey("42"))
    }
}
