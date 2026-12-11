package com.newterrastudios.djinn.go.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Block
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.media3.common.util.UnstableApi
import com.newterrastudios.djinn.go.data.GoBlock
import com.newterrastudios.djinn.go.data.genreKey
import com.newterrastudios.djinn.go.i18n.t
import kotlinx.coroutines.launch
import java.io.IOException

/** Never play this artist, album or genre for me: wild play, radio and
 * suggested downloads leave it out, and kept songs shuffled offline too. */

/** How a block is kept: `kind:ref`, a genre by its key. */
fun blockId(kind: String, ref: String): String = "$kind:${if (kind == "genre") genreKey(ref) else ref}"

fun Nav.isBlocked(kind: String, ref: String) = blockId(kind, ref) in blocked

/** Changes on screen at once and goes back if the server says no. [ref] is an id or a genre's name. */
@UnstableApi
fun Nav.setBlocked(kind: String, ref: String, on: Boolean) {
    val id = blockId(kind, ref)
    fun apply(to: Boolean) {
        if (to) {
            if (id !in blocked) blocked.add(id)
        } else {
            blocked.remove(id)
        }
        prefs.blocked = blocked.toSet()
    }
    apply(on)
    scope.launch {
        try {
            api.setBlock(kind, ref, on)
        } catch (_: IOException) {
            apply(!on)
            message = t("settings.not_changed")
        }
    }
}

/** A small heart in a red no-entry sign. */
@Composable
fun NeverIcon(size: Dp = 24.dp, lit: Boolean = true) {
    val ban = if (lit) Color(0xFFE5484D) else MaterialTheme.colorScheme.onSurfaceVariant
    Box(Modifier.size(size), contentAlignment = Alignment.Center) {
        Icon(Icons.Default.FavoriteBorder, contentDescription = null, Modifier.size(size * 0.55f))
        Icon(Icons.Default.Block, contentDescription = null, Modifier.size(size), tint = ban)
    }
}

/** The button on an artist's, album's or genre's page. Lit while it's never
 * played; a tap then plays it again, with no question. */
@UnstableApi
@Composable
fun BlockButton(kind: String, ref: String, name: String, nav: Nav) {
    val blocked = nav.isBlocked(kind, ref)
    val label = if (blocked) t("gb.unblock_named", "name" to name) else t("gb.block_$kind")
    IconButton(
        onClick = { if (blocked) nav.setBlocked(kind, ref, false) else nav.blocking = GoBlock(kind, ref, name) },
        modifier = Modifier.semantics { contentDescription = label },
    ) {
        NeverIcon(lit = blocked)
    }
}

/** "Are you sure?" before GO never plays it. */
@UnstableApi
@Composable
fun BlockConfirm(block: GoBlock, nav: Nav) {
    AlertDialog(
        onDismissRequest = { nav.blocking = null },
        icon = { NeverIcon() },
        title = { Text(t("gb.title_${block.kind}", "name" to block.name)) },
        text = { Text(t("gb.explain_${block.kind}", "name" to block.name) + "\n\n" + t("gb.still_yours")) },
        confirmButton = {
            TextButton(onClick = {
                nav.blocking = null
                nav.setBlocked(block.kind, block.ref, true)
            }) { Text(t("gb.confirm")) }
        },
        dismissButton = { TextButton(onClick = { nav.blocking = null }) { Text(t("common.cancel")) } },
    )
}

/** The heart on a genre's page. */
@UnstableApi
@Composable
fun GenreHeart(name: String, nav: Nav) {
    val key = genreKey(name)
    val liked = key in nav.likedGenres
    IconButton(onClick = {
        val on = !liked
        if (on) nav.likedGenres.add(key) else nav.likedGenres.remove(key)
        nav.scope.launch {
            try {
                nav.api.setGenreLike(name, on)
            } catch (_: IOException) {
                if (on) nav.likedGenres.remove(key) else nav.likedGenres.add(key)
                nav.message = t("settings.not_changed")
            }
        }
    }) {
        Icon(
            if (liked) Icons.Default.Favorite else Icons.Default.FavoriteBorder,
            t("gb.like_genre"),
            tint = if (liked) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** Account: everything never played for you, each with a way to play it again. */
@UnstableApi
@Composable
fun NeverPlayedSettings(nav: Nav) {
    var list by remember { mutableStateOf<List<GoBlock>?>(null) }
    LaunchedEffect(Unit) {
        list = try {
            nav.api.blocks()
        } catch (_: IOException) {
            emptyList()
        }
    }
    Heading(t("gb.list_title"))
    Note(t("gb.list_note"))
    val shown = list.orEmpty().filter { nav.isBlocked(it.kind, it.ref) }
    if (list != null && shown.isEmpty()) Note(t("gb.list_empty"))
    shown.forEach { block ->
        Row(
            Modifier
                .fillMaxWidth()
                .clickable {
                    val id = block.ref.toLongOrNull()
                    when {
                        block.kind == "genre" -> nav.push(Screen.Genre(block.name))
                        id == null -> Unit
                        block.kind == "artist" -> nav.push(Screen.Artist(id))
                        else -> nav.push(Screen.Album(id))
                    }
                }
                .padding(start = 16.dp, end = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            NeverIcon(20.dp)
            Text(
                block.name,
                Modifier.weight(1f).padding(horizontal = 12.dp),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                t("gb.kind_${block.kind}"),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            TextButton(onClick = { nav.setBlocked(block.kind, block.ref, false) }) { Text(t("gb.unblock")) }
        }
    }
}
