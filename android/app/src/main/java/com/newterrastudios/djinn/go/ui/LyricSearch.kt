package com.newterrastudios.djinn.go.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import com.newterrastudios.djinn.go.i18n.t
import java.text.Normalizer

// Searching songs by their words: the Lyrics mode of the search screen,
// like the web's lyricSearch.svelte.ts.

private val WORD = Regex("[\\p{L}\\p{N}]+")
private val MARKS = Regex("\\p{M}+")

/** A word without accents or capitals, the way the server compares them. */
private fun fold(word: String) = MARKS.replace(Normalizer.normalize(word, Normalizer.Form.NFD), "").lowercase()

/** A line cut into words and what's between, each word marked when it's one
 * typed (the last typed word may be the start of one). */
fun lyricPieces(line: String, query: String): List<Pair<String, Boolean>> {
    val typed = WORD.findAll(query).map { fold(it.value) }.toList()
    val pieces = mutableListOf<Pair<String, Boolean>>()
    var at = 0
    for (m in WORD.findAll(line)) {
        if (m.range.first > at) pieces += line.substring(at, m.range.first) to false
        val word = fold(m.value)
        val hit = typed.withIndex().any { (i, w) -> if (i == typed.lastIndex) word.startsWith(w) else word == w }
        pieces += m.value to hit
        at = m.range.last + 1
    }
    if (at < line.length) pieces += line.substring(at) to false
    return pieces
}

/** The lyric line a search matched, under its song, with the words typed lit. */
@Composable
fun LyricQuote(line: String, query: String, how: String) {
    val lit = MaterialTheme.colorScheme.primary
    val text = buildAnnotatedString {
        append("“")
        for ((piece, hit) in lyricPieces(line, query)) {
            if (hit) withStyle(SpanStyle(color = lit, fontWeight = FontWeight.SemiBold, fontStyle = FontStyle.Normal)) { append(piece) } else append(piece)
        }
        append("”")
        if (how == "close") append("  · " + t("search.close_match"))
    }
    Text(
        text,
        style = MaterialTheme.typography.bodySmall,
        fontStyle = FontStyle.Italic,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(start = 72.dp, end = 16.dp, bottom = 8.dp),
    )
}

/** Search everything, or only songs' words. */
@Composable
fun SearchModeChips(lyrics: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        modifier = Modifier.padding(start = 12.dp, end = 12.dp, bottom = 4.dp),
    ) {
        FilterChip(selected = !lyrics, onClick = { onChange(false) }, label = { Text(t("search.mode_all")) })
        FilterChip(selected = lyrics, onClick = { onChange(true) }, label = { Text(t("search.mode_lyrics")) })
    }
}
