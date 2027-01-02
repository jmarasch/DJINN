package com.newterrastudios.djinn.go.ui

import android.content.ActivityNotFoundException
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.media3.common.util.UnstableApi
import com.newterrastudios.djinn.go.data.FolderState
import com.newterrastudios.djinn.go.data.isFolderId
import com.newterrastudios.djinn.go.i18n.t

/** Opens Android's folder picker. */
@UnstableApi
@Composable
private fun rememberFolderPicker(nav: Nav): () -> Unit {
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) nav.folder.choose(uri)
    }
    return {
        try {
            pick.launch(null)
        } catch (_: ActivityNotFoundException) {
            nav.message = t("mf.no_picker")
        }
    }
}

/** What GO knows of the folder: how many songs, how far along it is, or what's wrong. */
@Composable
private fun FolderStatus(state: FolderState) {
    val reading = state.reading
    Note(
        when {
            state.missing -> t("mf.missing")
            reading != null -> t("mf.reading", "done" to reading.first, "total" to reading.second)
            state.looking -> t("mf.looking")
            state.songs == 0 -> t("mf.empty")
            else -> t("count.songs", "n" to state.songs)
        },
    )
    if (state.looking) {
        val line = Modifier.fillMaxWidth().padding(horizontal = 16.dp)
        if (reading != null && reading.second > 0) {
            LinearProgressIndicator(progress = { reading.first.toFloat() / reading.second }, modifier = line)
        } else {
            LinearProgressIndicator(line)
        }
    }
}

/** In place of the songs when there are none yet: choosing the folder, or how reading it goes. */
@UnstableApi
@Composable
fun FolderStart(nav: Nav) {
    val state by nav.folder.state.collectAsState()
    val pick = rememberFolderPicker(nav)
    if (state.name != null) FolderStatus(state) else Note(t("mf.note"))
    if (state.name == null || state.missing || (state.songs == 0 && !state.looking)) {
        FilledTonalButton(onClick = pick, modifier = Modifier.padding(horizontal = 16.dp)) { Text(t("mf.choose")) }
    }
}

/** Settings: the folder, looking again, and using GO without a server. */
@UnstableApi
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun FolderSettings(nav: Nav) {
    val state by nav.folder.state.collectAsState()
    val pick = rememberFolderPicker(nav)
    var stopping by remember { mutableStateOf(false) }
    Heading(t("mf.title"))
    val name = state.name
    if (name == null) {
        FolderStart(nav)
    } else {
        Text(name, Modifier.padding(horizontal = 16.dp))
        FolderStatus(state)
        FlowRow(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(enabled = !state.looking, onClick = { nav.folder.look(asked = true) }) { Text(t("mf.look")) }
            OutlinedButton(onClick = pick) { Text(t("mf.change")) }
            OutlinedButton(onClick = { stopping = true }) { Text(t("mf.stop")) }
        }
    }
    if (!nav.local) {
        Note(t("mf.local_note"))
        OutlinedButton(onClick = nav.playLocally, modifier = Modifier.padding(horizontal = 16.dp)) { Text(t("mf.local")) }
    }
    if (stopping) {
        AlertDialog(
            onDismissRequest = { stopping = false },
            title = { Text(t("mf.stop_question")) },
            text = { Text(t("mf.stop_note")) },
            confirmButton = {
                TextButton(onClick = {
                    stopping = false
                    nav.player.dropWhere { item -> item.mediaId.toLongOrNull()?.let(::isFolderId) == true }
                    listOf(nav.liked, nav.likedAlbums, nav.likedArtists).forEach { it.removeAll(::isFolderId) }
                    nav.blocked.removeAll(::isFolderBlock)
                    nav.folder.forget()
                }) { Text(t("mf.stop")) }
            },
            dismissButton = { TextButton(onClick = { stopping = false }) { Text(t("common.cancel")) } },
        )
    }
}

private val FOLDER_VIEWS = listOf(
    "artists" to "library.artists",
    "albums" to "library.albums",
    "songs" to "library.songs",
    "liked" to "go.liked",
    "playlists" to "nav.playlists",
)

/** Library > Music Folder, beside a server's own songs. */
@UnstableApi
@Composable
fun FolderTab(nav: Nav) {
    var view by rememberSaveable { mutableStateOf(FOLDER_VIEWS.first().first) }
    val state by nav.folder.state.collectAsState()
    val version by nav.folder.songsVersion.collectAsState()
    if (state.songs == 0) {
        Column(Modifier.fillMaxSize()) { FolderStart(nav) }
        return
    }
    Column(Modifier.fillMaxSize()) {
        Choices(FOLDER_VIEWS, view) { view = it }
        val key = "folder-$version"
        when (view) {
            "artists" -> ArtistList(nav.folder, key, nav)
            "albums" -> AlbumList(nav.folder, key, nav, filters = false)
            "songs" -> SongList(nav.folder, key, nav) { WildPlayRow(nav, folder = true) }
            "liked" -> LikedTab(nav, folder = true)
            else -> PlaylistsTab(nav, folder = true)
        }
    }
}
