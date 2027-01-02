package com.newterrastudios.djinn.go.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.ui.semantics.Role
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
import com.newterrastudios.djinn.go.data.isFolderId
import com.newterrastudios.djinn.go.i18n.t
import com.newterrastudios.djinn.go.player.albumId
import com.newterrastudios.djinn.go.player.artistId
import kotlinx.coroutines.launch
import java.io.IOException

/** Never play this song, artist, album or genre for me: wild play, radio and
 * suggested downloads leave it out, and kept songs shuffled offline too. */

/** How a block is kept: `kind:ref`, a genre by its key. */
fun blockId(kind: String, ref: String): String = "$kind:${if (kind == "genre") genreKey(ref) else ref}"

fun Nav.isBlocked(kind: String, ref: String) = blockId(kind, ref) in blocked

/** Changes on screen at once and goes back if the server says no. [ref] is an id or a genre's name. */
internal fun isFolderBlock(id: String): Boolean =
    !id.startsWith("genre:") && id.substringAfter(':').toLongOrNull()?.let(::isFolderId) == true

@UnstableApi
fun Nav.setBlocked(kind: String, ref: String, on: Boolean) {
    val id = blockId(kind, ref)
    fun apply(to: Boolean) {
        if (to) {
            if (id !in blocked) blocked.add(id)
        } else {
            blocked.remove(id)
        }
        // The Music Folder keeps its own.
        prefs.blocked = blocked.filterNot(::isFolderBlock).toSet()
    }
    apply(on)
    scope.launch {
        try {
            api.setBlock(kind, ref, on)
        } catch (e: IOException) {
            if (offline.sendLater(api.blockPath(kind, ref), on, e)) return@launch syncLater()
            apply(!on)
            message = t("settings.not_changed")
        }
    }
}

/** Never play it: asks "Are you sure?" first unless told not to on this phone. */
@UnstableApi
fun Nav.askToBlock(kind: String, ref: String, name: String) {
    if (prefs.askBeforeBlocking) blocking = GoBlock(kind, ref, name) else setBlocked(kind, ref, true)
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
        onClick = { if (blocked) nav.setBlocked(kind, ref, false) else nav.askToBlock(kind, ref, name) },
        modifier = Modifier.semantics { contentDescription = label },
    ) {
        NeverIcon(lit = blocked)
    }
}

/** In place of a heart, on something never played for you: a tap plays it again. */
@UnstableApi
@Composable
fun UnblockHeart(kind: String, ref: String, name: String, nav: Nav, size: Dp = 24.dp, modifier: Modifier = Modifier) {
    val label = t("gb.unblock_named", "name" to name)
    IconButton(
        onClick = { nav.setBlocked(kind, ref, false) },
        modifier = modifier.semantics { contentDescription = label },
    ) {
        NeverIcon(size)
    }
}

/** "Are you sure?" before GO never plays it, with "Don't ask me again". */
@UnstableApi
@Composable
fun BlockConfirm(block: GoBlock, nav: Nav) {
    var dontAsk by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = { nav.blocking = null },
        icon = { NeverIcon() },
        title = { Text(t("gb.title_${block.kind}", "name" to block.name)) },
        text = {
            Column {
                Text(t("gb.explain_${block.kind}", "name" to block.name) + "\n\n" + t("gb.still_yours"))
                Row(
                    Modifier
                        .fillMaxWidth()
                        .padding(top = 8.dp)
                        .toggleable(value = dontAsk, role = Role.Checkbox, onValueChange = { dontAsk = it }),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Checkbox(checked = dontAsk, onCheckedChange = null)
                    Text(t("gb.dont_ask"), Modifier.padding(start = 8.dp))
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                nav.blocking = null
                if (dontAsk) nav.prefs.askBeforeBlocking = false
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
                nav.saveLikes()
                nav.api.setGenreLike(name, on)
            } catch (e: IOException) {
                if (nav.offline.sendLater(nav.api.genreLikePath(name), on, e)) return@launch nav.syncLater()
                if (on) nav.likedGenres.remove(key) else nav.likedGenres.add(key)
                nav.saveLikes()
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
        val server = try {
            nav.api.blocks()
        } catch (_: IOException) {
            emptyList()
        }
        list = server + nav.folder.blocks()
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
                        block.kind == "album" -> nav.push(Screen.Album(id))
                        else -> Unit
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
    var ask by remember { mutableStateOf(nav.prefs.askBeforeBlocking) }
    Row(
        Modifier
            .fillMaxWidth()
            .toggleable(value = ask, role = Role.Checkbox, onValueChange = {
                ask = it
                nav.prefs.askBeforeBlocking = it
            })
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked = ask, onCheckedChange = null)
        Text(t("gb.ask_setting"), Modifier.padding(start = 12.dp))
    }
}

/**
 * The player's never-play question: the song waits while it's open. A choice
 * never plays the song, its album or its artist again, takes what matches out
 * of the queue and plays the next song; Cancel carries on.
 */
@UnstableApi
@Composable
fun NeverPlayNow(
    song: String,
    songId: Long,
    album: String?,
    albumId: Long?,
    artist: String?,
    artistId: Long?,
    nav: Nav,
    onClose: (resume: Boolean) -> Unit,
) {
    data class Choice(val kind: String, val ref: Long, val name: String, val label: String)
    val choices = listOfNotNull(
        Choice("track", songId, song, "gb.now_song"),
        if (albumId != null && album != null) Choice("album", albumId, album, "gb.now_album") else null,
        if (artistId != null && artist != null) Choice("artist", artistId, artist, "gb.now_artist") else null,
    )
    AlertDialog(
        onDismissRequest = { onClose(true) },
        icon = { NeverIcon() },
        title = { Text(t("gb.now_title")) },
        text = {
            Column {
                Text(t("gb.now_note"), style = MaterialTheme.typography.bodySmall)
                choices.forEach { choice ->
                    val ref = choice.ref.toString()
                    if (nav.isBlocked(choice.kind, ref)) {
                        TextButton(onClick = {
                            nav.setBlocked(choice.kind, ref, false)
                            onClose(true)
                        }, modifier = Modifier.fillMaxWidth()) {
                            Text(t("gb.unblock_named", "name" to choice.name), Modifier.fillMaxWidth(), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    } else {
                        TextButton(onClick = {
                            onClose(false)
                            nav.setBlocked(choice.kind, ref, true)
                            nav.player.dropAndSkip { item ->
                                when (choice.kind) {
                                    "track" -> item.mediaId == ref
                                    "album" -> item.albumId == choice.ref
                                    else -> item.artistId == choice.ref
                                }
                            }
                        }, modifier = Modifier.fillMaxWidth()) {
                            NeverIcon(20.dp)
                            Text(
                                t(choice.label, "name" to choice.name),
                                Modifier.fillMaxWidth().padding(start = 8.dp),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = { onClose(true) }) { Text(t("common.cancel")) } },
    )
}
