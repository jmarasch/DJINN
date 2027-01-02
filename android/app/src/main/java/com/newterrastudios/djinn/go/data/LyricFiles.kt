package com.newterrastudios.djinn.go.data

import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.Charset

private val TIME = Regex("""\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?]""")
private val HEADER = Regex("""^\[([a-zA-Z#]+):(.*)]$""")
/** Word by word timings, which GO doesn't use. */
private val WORD_TIME = Regex("""<\d{1,3}:\d{1,2}(?:[.:]\d{1,3})?>""")

/** Words from a `.lrc` file or a song's own tag: timed lines when it has them, else plain. Null when there are none. */
internal fun parseLyrics(text: String): Lyrics? {
    var offset = 0L
    val timed = mutableListOf<LyricLine>()
    val plain = mutableListOf<String>()
    for (raw in text.removePrefix("\uFEFF").lines()) {
        val line = raw.trim()
        val header = HEADER.find(line)
        if (header != null) {
            if (header.groupValues[1].equals("offset", ignoreCase = true)) {
                offset = header.groupValues[2].trim().removePrefix("+").toLongOrNull() ?: 0
            }
            continue
        }
        // The times at the line's start; a repeated line has several.
        val times = mutableListOf<Long>()
        var at = 0
        while (true) {
            val time = TIME.matchAt(line, at) ?: break
            val (minutes, seconds, part) = time.destructured
            times += minutes.toLong() * 60_000 + seconds.toLong() * 1000 + part.padEnd(3, '0').take(3).toLong()
            at = time.range.last + 1
            while (at < line.length && line[at] == ' ') at++
        }
        val words = WORD_TIME.replace(line.substring(at), "").trim()
        times.forEach { timed += LyricLine(it, words) }
        plain += words
    }
    if (timed.isNotEmpty()) {
        // A positive offset means the words come sooner.
        return Lyrics(lines = timed.map { it.copy(ms = (it.ms - offset).coerceAtLeast(0)) }.sortedBy { it.ms })
    }
    val words = plain.joinToString("\n").trim()
    return if (words.isEmpty()) null else Lyrics(plain = words)
}

/** A text file's words, whichever way it was written. */
internal fun decodeText(bytes: ByteArray): String {
    fun starts(vararg with: Int) = bytes.size >= with.size && with.indices.all { bytes[it] == with[it].toByte() }
    if (starts(0xFF, 0xFE) || starts(0xFE, 0xFF)) return String(bytes, Charsets.UTF_16)
    return try {
        Charsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes)).toString().removePrefix("\uFEFF")
    } catch (_: CharacterCodingException) {
        String(bytes, Charset.forName("windows-1252"))
    }
}

/** The words in an MP3's USLT frame: how it's written, a language, a description, then the words. */
internal fun decodeUslt(data: ByteArray): String? {
    if (data.size < 5) return null
    val wide = data[0].toInt() == 1 || data[0].toInt() == 2
    val charset = when (data[0].toInt()) {
        1 -> Charsets.UTF_16
        2 -> Charsets.UTF_16BE
        3 -> Charsets.UTF_8
        else -> Charsets.ISO_8859_1
    }
    var at = 4
    if (wide) {
        while (at + 1 < data.size && (data[at].toInt() != 0 || data[at + 1].toInt() != 0)) at += 2
        at += 2
    } else {
        while (at < data.size && data[at].toInt() != 0) at++
        at++
    }
    if (at >= data.size) return null
    return String(data, at, data.size - at, charset).trim('\u0000').ifBlank { null }
}

/** "-7.25 dB" as how loud to play, 1 being as it is. A phone can only turn down. */
internal fun gainOf(text: String?): Float? {
    val db = text?.trim()?.removeSuffix("dB")?.removeSuffix("DB")?.removeSuffix("db")?.trim()?.toDoubleOrNull() ?: return null
    return Math.pow(10.0, db / 20).toFloat().coerceIn(0f, 1f)
}
