package com.newterrastudios.djinn.go.ui

import org.junit.Assert.assertEquals
import org.junit.Test

class LyricSearchTest {
    private fun lit(line: String, query: String) =
        lyricPieces(line, query).filter { it.second }.map { it.first }

    @Test
    fun `the words typed are lit, the last may be half typed`() {
        assertEquals(listOf("Down", "river"), lit("Down by the river", "down riv"))
        assertEquals(listOf("by"), lit("Down by the river", "by ri x"))
    }

    @Test
    fun `accents and capitals don't matter, and nothing is lost`() {
        assertEquals(listOf("Café"), lit("Meet me at the Café, tonight", "cafe"))
        val line = "Meet me at the Café, tonight!"
        assertEquals(line, lyricPieces(line, "cafe").joinToString("") { it.first })
    }
}
