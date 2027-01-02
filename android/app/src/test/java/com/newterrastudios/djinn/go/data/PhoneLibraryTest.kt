package com.newterrastudios.djinn.go.data

import com.newterrastudios.djinn.go.i18n.Strings
import java.io.File
import java.io.IOException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class PhoneLibraryTest {
    @Before
    fun english() {
        Strings.useEnglish(File("../../web/src/i18n/en.json").readText())
    }

    private fun song(id: Long, title: String, artist: String, artistId: Long, album: String, albumId: Long, no: Int = 1) =
        Track(id, title, artist, album, artistId, albumId, no)

    private val shelf = Shelf(
        songs = listOf(
            song(1, "Élan", "The Lamps", 10, "First Light", 100, 2),
            song(2, "Zebra", "The Lamps", 10, "First Light", 100, 1),
            song(3, "99 Steps", "Ann", 11, "Mix", 101),
            song(4, "Morning", "Bo", 12, "Mix", 101, 2),
        ).mapIndexed { at, track -> ShelfSong(track, at.toLong()) },
        albumInfo = mapOf(
            // Disc 2's first song comes after disc 1's second.
            100L to AlbumDetail(100, "First Light", 10, "The Lamps", 1999, tracks = listOf(Track(1, ""), Track(7, ""), Track(2, "")), genres = "Rock"),
            101L to AlbumDetail(101, "Mix", 99, "Various Artists", 2005),
        ),
        savedPlaylists = listOf(
            SavedPlaylist(1, "Road", songs = listOf(4, 50, 1)),
            SavedPlaylist(2, "Not here", songs = listOf(50, 51)),
        ),
        lyrics = mapOf(1L to 2),
    )

    @Test
    fun `songs sort past accents, with numbers first, and the letters find them`() {
        assertEquals(listOf("99 Steps", "Élan", "Morning", "Zebra"), shelf.songs("title", 0).items.map { it.title })
        assertEquals(listOf("#" to 0, "E" to 1, "M" to 2, "Z" to 3), shelf.songJumps("title").map { it.label to it.offset })
        assertEquals("a page from further down", 4L, shelf.songs("title", 3).total)
        assertEquals(1, shelf.songs("title", 3).items.size)
    }

    @Test
    fun `an album has only its songs that are here, in the album's order`() {
        assertEquals(listOf(1L, 2L), shelf.album(100).tracks.map { it.id })
        assertEquals(1999, shelf.album(100).year)
        assertEquals("Various Artists", shelf.album(101).artist)
        assertEquals(2, shelf.track(1).lyrics)
    }

    @Test
    fun `an artist on someone else's album is there without it being theirs`() {
        val ann = shelf.artist(11)
        assertEquals(emptyList<Album>(), ann.albums)
        assertEquals(listOf("Mix"), ann.appearsOn.map { it.title })
        assertEquals(listOf("Ann", "Bo", "The Lamps"), shelf.artists("name", 0).items.map { it.name })
        assertEquals("the album's own artist has a page", listOf(101L), shelf.artist(99).albums.map { it.id })
    }

    @Test
    fun `what isn't here says so`() {
        assertThrows(ApiException::class.java) { shelf.album(5) }
        assertThrows(ApiException::class.java) { shelf.artist(5) }
        assertThrows(ApiException::class.java) { shelf.playlist(2) }
    }

    @Test
    fun `playlists show the songs that are here, in order`() {
        assertEquals(listOf("Road"), shelf.playlists().map { it.name })
        assertEquals(listOf(4L, 1L), shelf.playlist(1).songs.map { it.id })
        assertEquals(listOf(0, 1), shelf.playlist(1).rows.map { it.songIndex })
    }

    @Test
    fun `search takes words in any order from title, artist and album`() {
        assertEquals(listOf(1L), shelf.search("lamps elan").tracks.map { it.id })
        assertEquals(listOf(100L), shelf.search("first").albums.map { it.id })
        assertEquals(listOf(10L), shelf.search("LAMPS").artists.map { it.id })
        assertTrue(shelf.search("nothing like it").tracks.isEmpty())
        assertTrue(shelf.search("  ").tracks.isEmpty())
    }

    @Test
    fun `carrying on skips songs that aren't here`() {
        val on = shelf.resume(ResumeSave(listOf(1, 50, 4), 1, 9000))!!
        assertEquals(listOf(1L, 4L), on.songs.map { it.id })
        assertEquals("the next one here, from its start", 1 to 0L, on.position to on.positionMs)
        assertEquals(9000L, shelf.resume(ResumeSave(listOf(1, 4), 1, 9000))!!.positionMs)
        assertNull(shelf.resume(ResumeSave(listOf(1, 50), 1, 9000)))
        assertNull(shelf.resume(null))
    }

    @Test
    fun `wild play leaves out what's blocked and starts over when all have played`() {
        assertEquals(setOf(3L, 4L), shelf.wild(emptyList(), setOf("artist:10")).map { it.id }.toSet())
        assertEquals(setOf(3L, 4L), shelf.wild(emptyList(), setOf("genre:rock")).map { it.id }.toSet())
        assertEquals(setOf(4L), shelf.wild(listOf(1, 2, 3), emptySet()).map { it.id }.toSet())
        val again = shelf.wild(listOf(1, 2, 3, 4), emptySet()).map { it.id }
        assertEquals(setOf(1L, 2L, 3L), again.toSet())
        assertFalse(1L in shelf.radio(1, listOf(2), emptySet()).map { it.id })
    }

    @Test
    fun `lyrics are found by a line, or by words spread over several`() {
        val lyrics = Lyrics(lines = listOf(LyricLine(0, "Over the hills"), LyricLine(1, "Café at dawn")))
        assertEquals("Café at dawn" to "phrase", lyricLine(lyrics, "cafe at"))
        assertEquals("words", lyricLine(lyrics, "hills dawn")?.second)
        assertNull(lyricLine(lyrics, "hills night"))
    }

    @Test
    fun `offline by hand always, or on anything but free connections`() {
        assertEquals(Offline.Chosen, offlineNow(chosen = true, onMobile = false, free = true))
        assertEquals(Offline.MobileData, offlineNow(chosen = false, onMobile = true, free = false))
        assertEquals(Offline.No, offlineNow(chosen = false, onMobile = true, free = true))
        assertEquals(Offline.No, offlineNow(chosen = false, onMobile = false, free = false))
    }

    @Test
    fun `offline mode is known however deep in a failure it is`() {
        assertTrue(IOException("source", IOException(OfflineModeOn())).isOfflineMode())
        assertFalse(IOException("timeout").isOfflineMode())
        assertFalse((null as Throwable?).isOfflineMode())
    }

    @Test
    fun `the day songs lock follows the admin's rules`() {
        val day = 24L * 60 * 60 * 1000
        assertEquals(40 * day, awayDeadline(10 * day, KeepRules()))
        assertNull(awayDeadline(10 * day, KeepRules(away = "off")))
        assertNull(awayDeadline(0, KeepRules()))
    }
}
