package com.newterrastudios.djinn.go.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MusicFolderTest {
    private fun song(
        row: Long,
        dir: String = "",
        album: String? = "Album",
        artist: String? = "Artist",
        albumArtist: String? = null,
    ) = FolderSong(
        row, "doc$row", dir, "$row.mp3", 1, "s", "Song $row", artist, albumArtist, album,
        null, null, null, null, null, null, 1f, 0,
    )

    @Test
    fun folderNumbersNeverMeetAServers() {
        assertTrue(isFolderId(folderId(1)))
        assertEquals(42L, folderRow(folderId(42)))
        for (id in listOf(-2L, -1L, 0L, 1L, 99_999L)) assertFalse(isFolderId(id))
    }

    @Test
    fun aNameAndFoldersStandInForTags() {
        fun guess(dir: String, name: String) = guessFromPath(FoundFile("d", dir, name, 1, 0))
        assertEquals(Triple("Blue Sky", "First Album", "The Band"), guess("The Band/First Album", "01 - Blue Sky.mp3"))
        assertEquals(Triple("Blue Sky", "First Album", "The Band"), guess("The Band/First Album/CD 2", "03. Blue_Sky.flac"))
        assertEquals(Triple("Blue Sky", null, null), guess("", "Blue Sky.mp3"))
        // Numbers that are the title stay.
        assertEquals("1979", guess("", "1979.mp3").first)
        assertEquals("99", guess("", "99.mp3").first)
    }

    @Test
    fun aCompilationInOneFolderIsOneAlbum() {
        val places = placeSongs(
            listOf(song(1, "Hits", artist = "A"), song(2, "Hits", artist = "B"), song(3, "Other", artist = "C")),
            "Various",
        )
        assertEquals(places[1]!!.albumKey, places[2]!!.albumKey)
        assertEquals("Various", places[1]!!.albumArtist)
        // The same album name in another folder is another album.
        assertNotEquals(places[1]!!.albumKey, places[3]!!.albumKey)
        assertEquals("C", places[3]!!.albumArtist)
    }

    @Test
    fun discsAndSplitFoldersAreOneAlbum() {
        val discs = placeSongs(listOf(song(1, "X/Album/CD1"), song(2, "X/Album/CD2")), "Various")
        assertEquals(discs[1]!!.albumKey, discs[2]!!.albumKey)
        val tagged = placeSongs(
            listOf(song(1, "one", albumArtist = "Band"), song(2, "two", albumArtist = "band"), song(3, "one", artist = "Guest")),
            "Various",
        )
        assertEquals(1, tagged.values.map { it.albumKey }.distinct().size)
        assertEquals("Band", tagged[3]!!.albumArtist)
    }

    @Test
    fun aSongWithNoAlbumIsOnNone() {
        assertNull(placeSongs(listOf(song(1, album = null)), "Various")[1]!!.albumKey)
    }

    @Test
    fun timedLyricsAreRead() {
        val lyrics = parseLyrics("\uFEFF[ar:Someone]\n[offset:+500]\n[00:12.50][01:02.5]Chorus\n[00:01.00]<00:01.00>One <00:01.50>two\n")!!
        assertNull(lyrics.plain)
        assertEquals(listOf(500L to "One two", 12_000L to "Chorus", 62_000L to "Chorus"), lyrics.lines!!.map { it.ms to it.text })
    }

    @Test
    fun plainLyricsKeepTheirVerses() {
        assertEquals("One\n\nTwo", parseLyrics("[ti:Song]\nOne\n\nTwo\n")!!.plain)
        assertNull(parseLyrics("[ti:Song]\n\n"))
    }

    @Test
    fun lyricsFilesInOldEncodingsAreRead() {
        assertEquals("Café", decodeText("Café".toByteArray(Charsets.ISO_8859_1)))
        assertEquals("Café", decodeText("Café".toByteArray(Charsets.UTF_8)))
        assertEquals("Café", decodeText("Café".toByteArray(Charsets.UTF_16)))
    }

    @Test
    fun wordsInsideAnMp3AreRead() {
        assertEquals("Words", decodeUslt(byteArrayOf(3) + "eng".toByteArray() + "note".toByteArray() + 0 + "Words".toByteArray()))
        val wide = byteArrayOf(1) + "eng".toByteArray() + byteArrayOf(-1, -2, 0, 0) + "Wörter".toByteArray(Charsets.UTF_16)
        assertEquals("Wörter", decodeUslt(wide))
        assertNull(decodeUslt(byteArrayOf(0, 1)))
    }

    @Test
    fun loudnessOnlyTurnsDown() {
        assertEquals(0.5f, gainOf("-6.02 dB")!!, 0.001f)
        assertEquals(1f, gainOf("+3 dB")!!, 0f)
        assertNull(gainOf("loud"))
    }

    @Test
    fun aFilesOwnDateIsNotTheSongsYear() {
        assertEquals(1999, yearOf("1999-05-01"))
        assertEquals(1999, yearOf("1999"))
        assertNull(yearOf("19040101T000000.000Z"))
        assertNull(yearOf("0000"))
    }

    @Test
    fun withNoServerNothingIsSent() {
        assertEquals(Offline.LocalOnly, offlineNow(chosen = false, onMobile = false, free = true, local = true))
        assertEquals(Offline.LocalOnly, offlineNow(chosen = true, onMobile = true, free = false, local = true))
    }

    @Test
    fun songsCanBeTakenOutOfAListByPlace() {
        val tracks = listOf(1L, 2L).map { ShelfSong(Track(id = folderId(it), title = "S$it"), 0) }
        val lists = listOf(SavedPlaylist(-1001, "Mine", songs = listOf(1, 9, 2, 1).map { folderId(it.toLong()) }), SavedPlaylist(-1002, "Empty"))
        val shelf = Shelf(tracks, savedPlaylists = lists, ownLists = true)
        assertEquals(2, shelf.playlists().size)
        // The song that's gone is passed over, and the others keep their places.
        assertEquals(listOf(0L, 2L, 3L), shelf.playlist(-1001).rows.map { it.entryId })
        assertTrue(shelf.playlist(-1001).rows.all { it.removable })
    }
}
