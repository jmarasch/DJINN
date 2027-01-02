package com.newterrastudios.djinn.go.ui

import com.newterrastudios.djinn.go.DjinnApp
import com.newterrastudios.djinn.go.i18n.t
import kotlinx.coroutines.withContext
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.foundation.layout.size
import com.newterrastudios.djinn.go.data.SEARCH_WAIT_FALLBACK_MS
import com.newterrastudios.djinn.go.data.Liked
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.clickable
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.BubbleChart
import kotlinx.coroutines.Dispatchers
import com.newterrastudios.djinn.go.data.importText
import com.newterrastudios.djinn.go.data.ShareTarget
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.material3.Checkbox
import androidx.compose.material3.LinearProgressIndicator
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.compose.rememberLauncherForActivityResult
import android.provider.OpenableColumns
import androidx.compose.material3.SecondaryScrollableTabRow
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material3.SmallFloatingActionButton
import com.newterrastudios.djinn.go.data.KeptEntry
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.material3.FilterChip
import androidx.compose.foundation.layout.Column
import androidx.compose.material.icons.filled.Radio
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.background
import androidx.compose.ui.graphics.Color
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.TextButton
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SecondaryTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.media3.common.util.UnstableApi
import com.newterrastudios.djinn.go.data.Album
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import com.newterrastudios.djinn.go.data.Discover
import com.newterrastudios.djinn.go.data.Dial
import com.newterrastudios.djinn.go.data.AlbumDetail
import com.newterrastudios.djinn.go.data.ApiException
import com.newterrastudios.djinn.go.data.CertificateChanged
import com.newterrastudios.djinn.go.data.KEEP_LIKED
import com.newterrastudios.djinn.go.data.KEEP_PLAYLIST
import com.newterrastudios.djinn.go.data.KIND_DOWNLOAD
import com.newterrastudios.djinn.go.data.LibraryLists
import com.newterrastudios.djinn.go.data.LyricHit
import com.newterrastudios.djinn.go.data.isFolderId
import com.newterrastudios.djinn.go.data.isOfflineMode
import com.newterrastudios.djinn.go.data.ArtistDetail
import com.newterrastudios.djinn.go.data.ArtistSummary
import com.newterrastudios.djinn.go.data.GoHome
import com.newterrastudios.djinn.go.data.GoPlaylist
import com.newterrastudios.djinn.go.data.GoPlaylistDetail
import com.newterrastudios.djinn.go.data.largeDownloadWarning
import com.newterrastudios.djinn.go.data.Page
import com.newterrastudios.djinn.go.data.SearchResults
import com.newterrastudios.djinn.go.data.LyricsFound
import com.newterrastudios.djinn.go.data.Track
import com.newterrastudios.djinn.go.data.GenreList
import com.newterrastudios.djinn.go.data.GenreWeb
import com.newterrastudios.djinn.go.data.GenrePage
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.material.icons.automirrored.filled.ViewList
import androidx.compose.material.icons.filled.GridView
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.mutableStateMapOf
import kotlinx.coroutines.flow.collectLatest
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.AssistChip
import com.newterrastudios.djinn.go.work.DownloadWorker
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.io.IOException

/** Loads one thing for a screen, with what to say while it does. */
@Composable
private fun <T : Any> Loaded(
    key: Any,
    load: suspend () -> T,
    /** What to show instead of an error, when there's something. */
    away: (@Composable (String?) -> Unit)? = null,
    content: @Composable (T) -> Unit,
) {
    var value by remember(key) { mutableStateOf<T?>(null) }
    var failed by remember(key) { mutableStateOf<String?>(null) }
    var attempt by remember(key) { mutableStateOf(0) }
    LaunchedEffect(key, attempt) {
        failed = null
        try {
            value = load()
        } catch (e: IOException) {
            failed = when {
                e is ApiException || e is CertificateChanged -> e.message
                e.isOfflineMode() -> t("off.needs_server")
                else -> t("common.no_server")
            }
        }
    }
    val shown = value
    when {
        shown != null -> content(shown)
        failed != null && away != null -> away(failed)
        failed != null -> Column(Modifier.padding(16.dp)) {
            Text(failed ?: "", color = MaterialTheme.colorScheme.error)
            FilledTonalButton(onClick = { attempt++ }) { Text(t("common.try_again")) }
        }
        else -> Note(t("common.loading"))
    }
}

/** How far down a list counts as worth a way back to the top. */
private const val TO_TOP_AFTER_ROWS = 10

/** How far either side of the screen to have rows ready. */
private const val LOAD_AROUND_ROWS = 20

/** How long the list has to stay put before loading, so sliding along the letters doesn't fetch every one. */
private const val LOAD_SETTLE_MS = 120L

/** Room for a row not loaded yet: its picture plus padding. */
private val UNLOADED_ROW = 60.dp

/**
 * A long list from the server. Each row sits at its place in the whole list, so
 * a jump can land anywhere, and pages load around what's on screen.
 */
@Composable
private fun <T : Any> PagedList(
    key: String,
    load: suspend (Int) -> Page<T>,
    /** Options above the list, out of the way until you scroll back up. */
    options: @Composable () -> Unit = {},
    /** The letters or years beside the list, for orders that have them. */
    jumps: suspend () -> List<JumpEntry> = { emptyList() },
    /** Picture tiles instead of rows, when [grid] is on. */
    grid: Boolean = false,
    tile: (@Composable (T) -> Unit)? = null,
    row: @Composable (T) -> Unit,
) {
    val items = remember(key) { mutableStateMapOf<Int, T>() }
    var total by remember(key) { mutableStateOf<Int?>(null) }
    var failed by remember(key) { mutableStateOf(false) }
    var entries by remember(key) { mutableStateOf<List<JumpEntry>>(emptyList()) }
    var pressedLabel by remember(key) { mutableStateOf<String?>(null) }
    val tiles = grid && tile != null
    // Each order starts from its top.
    val state = remember(key) { LazyListState() }
    val gridState = remember(key) { LazyGridState() }
    val columns = if (LocalConfiguration.current.screenWidthDp >= 600) 4 else 2
    val scope = rememberCoroutineScope()
    val missing by remember(key, tiles) {
        derivedStateOf {
            val known = total ?: return@derivedStateOf 0
            val visibleFirst: Int
            val visibleLast: Int
            if (tiles) {
                val visible = gridState.layoutInfo.visibleItemsInfo
                visibleFirst = visible.firstOrNull()?.index ?: 0
                visibleLast = visible.lastOrNull()?.index ?: 0
            } else {
                val visible = state.layoutInfo.visibleItemsInfo
                visibleFirst = visible.firstOrNull()?.index ?: 0
                visibleLast = visible.lastOrNull()?.index ?: 0
            }
            val first = visibleFirst - LOAD_AROUND_ROWS
            val last = visibleLast + LOAD_AROUND_ROWS
            (first.coerceAtLeast(0)..last.coerceAtMost(known - 1)).firstOrNull { it !in items }
        }
    }
    LaunchedEffect(key) {
        snapshotFlow { if (failed) null else missing }.collectLatest { at ->
            if (at == null) return@collectLatest
            if (total != null) delay(LOAD_SETTLE_MS)
            try {
                val page = load(at)
                page.items.forEachIndexed { index, item -> items[at + index] = item }
                total = if (page.items.isEmpty()) at else page.total.toInt()
            } catch (_: IOException) {
                failed = true
            }
        }
    }
    // Asks again after Try again, when the server may be back.
    LaunchedEffect(key, failed) {
        if (failed || entries.isNotEmpty()) return@LaunchedEffect
        // The list works without them, so not reaching the server here says nothing.
        entries = try {
            jumps()
        } catch (_: IOException) {
            emptyList()
        }
    }
    val canBack = if (tiles) gridState.canScrollBackward else state.canScrollBackward
    val goingBack = canBack && (if (tiles) gridState.lastScrolledBackward else state.lastScrolledBackward)
    val firstShown = if (tiles) gridState.firstVisibleItemIndex else state.firstVisibleItemIndex
    val count = total ?: 0
    val showStrip = entries.size > 1 && count > 0
    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            AnimatedVisibility(visible = !canBack || goingBack) { options() }
            if (failed) {
                Column(Modifier.padding(16.dp)) {
                    Text(t("common.load_more_failed"), color = MaterialTheme.colorScheme.error)
                    FilledTonalButton(onClick = { failed = false }) { Text(t("common.try_again")) }
                }
            }
            Row(
                Modifier
                    .fillMaxWidth()
                    .weight(1f),
            ) {
                if (tiles && tile != null) {
                    LazyVerticalGrid(
                        GridCells.Fixed(columns),
                        Modifier
                            .weight(1f)
                            .fillMaxHeight(),
                        state = gridState,
                        contentPadding = PaddingValues(horizontal = 4.dp),
                    ) {
                        items(count) { index ->
                            val item = items[index]
                            if (item != null) tile(item) else Spacer(Modifier.height(UNLOADED_TILE))
                        }
                        if (total == null && !failed) {
                            item(span = { GridItemSpan(maxLineSpan) }) { Note(t("common.loading")) }
                        } else if (total == 0) {
                            item(span = { GridItemSpan(maxLineSpan) }) { Note(t("common.nothing_yet")) }
                        }
                    }
                } else {
                    LazyColumn(
                        Modifier
                            .weight(1f)
                            .fillMaxHeight(),
                        state = state,
                    ) {
                        items(count) { index ->
                            val item = items[index]
                            if (item != null) row(item) else Spacer(Modifier.height(UNLOADED_ROW))
                        }
                        if (total == null && !failed) {
                            item { Note(t("common.loading")) }
                        } else if (total == 0) {
                            item { Note(t("common.nothing_yet")) }
                        }
                    }
                }
                if (showStrip) {
                    JumpStrip(
                        entries,
                        onPressed = { pressedLabel = it },
                        onJump = { offset ->
                            val at = offset.coerceAtMost(count - 1)
                            // A tile view jumps to the row the song, album or artist is in.
                            scope.launch { if (tiles) gridState.scrollToItem(at) else state.scrollToItem(at) }
                        },
                    )
                }
            }
        }
        AnimatedVisibility(
            visible = goingBack && firstShown >= TO_TOP_AFTER_ROWS,
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .padding(end = if (showStrip) 44.dp else 16.dp, bottom = 16.dp),
        ) {
            SmallFloatingActionButton(onClick = { scope.launch { if (tiles) gridState.scrollToItem(0) else state.scrollToItem(0) } }) {
                Icon(Icons.Default.KeyboardArrowUp, contentDescription = t("common.back_to_top"))
            }
        }
        pressedLabel?.let { JumpBubble(it, Modifier.align(Alignment.Center)) }
    }
}

/** Room for a tile not loaded yet. */
private val UNLOADED_TILE = 190.dp

/** List or picture tiles, for the library's lists. */
@Composable
private fun ViewToggle(nav: Nav) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.End,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val on = MaterialTheme.colorScheme.primary
        val off = MaterialTheme.colorScheme.onSurfaceVariant
        IconButton(onClick = { nav.libraryGrid = false; nav.prefs.libraryGrid = false }) {
            Icon(Icons.AutoMirrored.Filled.ViewList, t("library.view_list"), tint = if (!nav.libraryGrid) on else off)
        }
        IconButton(onClick = { nav.libraryGrid = true; nav.prefs.libraryGrid = true }) {
            Icon(Icons.Default.GridView, t("library.view_grid"), tint = if (nav.libraryGrid) on else off)
        }
    }
}

@UnstableApi
@Composable
fun HomeScreen(nav: Nav) {
    // The shelves load beside the rest of Home, so a slow one doesn't hold it up.
    var discover by remember { mutableStateOf<Discover?>(null) }
    LaunchedEffect(Unit) {
        discover = try {
            nav.api.discover()
        } catch (_: IOException) {
            null
        }
    }
    Loaded(
        key = "home-${nav.localKey()}",
        load = { nav.api.home() },
        away = { reason ->
            Column(Modifier.fillMaxSize()) {
                HomeBar(nav)
                Note(t("off.away", "reason" to reason.orEmpty()))
                OfflineSwitch(nav, note = false)
                KeptSongs(nav, wild = true)
            }
        },
    ) { home: GoHome ->
        LazyColumn(Modifier.fillMaxSize()) {
            item { HomeBar(nav) }
            item { UpdateOffer(nav) }
            item { OfflineSwitch(nav, note = false) }
            if (nav.local && home.newest.isEmpty()) {
                item { FolderStart(nav) }
                return@LazyColumn
            }
            if (nav.offlineOn && home.newest.isEmpty()) {
                item { Note(t(if (nav.offline.isLocked()) "off.locked" else "off.empty")) }
                return@LazyColumn
            }
            item { WildPlayRow(nav) }
            home.resume?.let { resume ->
                resume.songs.getOrNull(resume.position)?.let { song ->
                    item {
                        Heading(t("go.carry_on"))
                        Row2(
                            title = song.title,
                            subtitle = song.artist,
                            art = { Art(nav.api.artUrl(song.artHash), 56.dp) },
                            onClick = { nav.player.resume(resume) },
                            end = { Icon(Icons.Default.PlayArrow, contentDescription = t("go.carry_on")) },
                        )
                    }
                }
            }
            if (home.playlists.isNotEmpty()) {
                item { Heading(t("go.your_playlists")) }
                items(home.playlists) { list ->
                    Row2(
                        title = list.name,
                        subtitle = t("count.songs", "n" to list.tracks),
                        art = { Art(null, 44.dp) },
                        onClick = { nav.push(Screen.Playlist(list.id)) },
                    )
                }
            }
            val shelves = discover
            if (shelves != null) {
                discoverItems(shelves, nav)
            } else {
                songSection(t("go.played_lately"), home.recent, nav)
                songSection(t(if (nav.offlineOn) "off.newest" else "go.new_in_library"), home.newest, nav)
            }
        }
    }
}

@UnstableApi
@Composable
private fun HomeBar(nav: Nav) {
    PageTitle(t("go.your_music"), t("go.home_hint"))
}

/** Wild play: songs at random from the whole library, more as it runs low. */
@UnstableApi
@Composable
internal fun WildPlayRow(nav: Nav, folder: Boolean = false) {
    val scope = rememberCoroutineScope()
    Row2(
        title = t("pls.wild"),
        subtitle = t(
            when {
                folder || nav.local -> "mf.wild_note"
                nav.offlineOn -> "gh.wild_note_kept"
                else -> "gh.wild_note"
            },
        ),
        art = { Icon(Icons.Default.Shuffle, null, Modifier.size(44.dp), tint = MaterialTheme.colorScheme.primary) },
        onClick = {
            scope.launch {
                try {
                    val songs = if (folder) nav.folder.wild(emptyList()) else nav.api.wild()
                    if (songs.isEmpty()) nav.message = t("gh.wild_failed") else nav.player.playWild(songs, folder)
                } catch (_: IOException) {
                    nav.message = t("gh.wild_failed")
                }
            }
        },
        end = { Icon(Icons.Default.PlayArrow, contentDescription = t("pls.wild")) },
    )
}

/** Everything on the phone, which needs no server. With `wild`, a Wild play
 * row first shuffles them; without, the downloads are above them. */
@UnstableApi
@Composable
private fun KeptSongs(nav: Nav, wild: Boolean = false) {
    val flow = remember(nav.server) { nav.offline.dao.songsFlow(nav.server) }
    val kept by flow.collectAsState(emptyList())
    val locked = nav.offline.isLocked()
    val songs = if (locked) emptyList() else kept.map { it.toTrack() }
    val downloads = rememberDownloads(nav)
    val app = LocalContext.current.applicationContext as DjinnApp
    LazyColumn(Modifier.fillMaxSize()) {
        if (!wild) {
            if (kept.isNotEmpty()) item { KeptSpace(kept) }
            downloadItems(downloads, nav, app)
        }
        if (locked && kept.isNotEmpty()) {
            item {
                Note(t("kept.locked_away", "n" to kept.size))
            }
        } else if (songs.isEmpty() && (wild || downloads.isEmpty)) {
            item { Note(t("kept.nothing")) }
        }
        if (!wild && songs.isNotEmpty() && !downloads.isEmpty) item { Heading(t("library.songs")) }
        if (wild && songs.isNotEmpty()) {
            item {
                Row2(
                    title = t("pls.wild"),
                    subtitle = t("gh.wild_note_kept"),
                    art = { Icon(Icons.Default.Shuffle, null, Modifier.size(44.dp), tint = MaterialTheme.colorScheme.primary) },
                    onClick = {
                        nav.player.playShuffled(
                            songs.filter { song ->
                                song.artistId?.let { nav.isBlocked("artist", it.toString()) } != true &&
                                    song.albumId?.let { nav.isBlocked("album", it.toString()) } != true
                            }.ifEmpty { songs },
                        )
                    },
                    end = { Icon(Icons.Default.PlayArrow, contentDescription = t("pls.wild")) },
                )
            }
        }
        itemsIndexed(songs) { index, song ->
            SongRow(song, nav) { nav.player.play(songs, index) }
        }
    }
}

/** Everything kept on the phone, from every server, that its rules let play. */
@UnstableApi
@Composable
private fun AllKeptSongs(nav: Nav) {
    var entries by remember { mutableStateOf<List<KeptEntry>?>(null) }
    var locked by remember { mutableStateOf(0) }
    LaunchedEffect(nav.keptIds) {
        val (open, shut) = nav.offline.allKept()
        entries = open
        locked = shut
    }
    val shown = entries ?: return
    val songs = shown.map { it.song }
    LazyColumn(Modifier.fillMaxSize()) {
        if (songs.isNotEmpty()) item { KeptSpace(songs) }
        if (shown.isEmpty() && locked == 0) {
            item { Note(t("kept.nothing")) }
        }
        if (locked > 0) {
            item { Note(t("kept.locked_elsewhere", "n" to locked)) }
        }
        itemsIndexed(shown) { index, (song, serverName) ->
            val here = song.server == nav.server
            Row2(
                title = song.title,
                subtitle = listOfNotNull(song.artist, serverName).joinToString(" · "),
                art = { Art(if (here) nav.api.artUrl(song.artHash) else null, 44.dp) },
                onClick = { nav.player.playKept(songs, index, nav.server) },
            )
        }
    }
}

/** Downloads a page's songs, when the role allows. */
@UnstableApi
@Composable
private fun DownloadAll(nav: Nav, load: suspend () -> List<Track>) {
    if (!nav.canKeepSongs || nav.offlineOn) return
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var warning by remember { mutableStateOf<String?>(null) }
    var songs by remember { mutableStateOf<List<Track>>(emptyList()) }
    fun start() {
        DownloadWorker.enqueue(context, songs)
        nav.message = t(if (nav.prefs.wifiOnly) "download.many_wifi" else "download.many", "n" to songs.size)
    }
    FilledTonalButton(
        onClick = {
            scope.launch {
                songs = try {
                    load().filter { nav.offline.local(it.id)?.kind != KIND_DOWNLOAD }
                } catch (_: IOException) {
                    nav.message = t("common.no_server")
                    return@launch
                }
                if (songs.isEmpty()) {
                    nav.message = t("dl.have_all")
                    return@launch
                }
                warning = try {
                    val bytes = songs.map { it.id }.chunked(500).flatMap { nav.api.versions(it) }.sumOf { it.size }
                    val canConvert = nav.api.playLinks(songs.first().id).canConvert
                    largeDownloadWarning(bytes, nav.prefs.kbps, canConvert)
                } catch (_: IOException) {
                    null
                }
                if (warning == null) start()
            }
        },
        modifier = Modifier.padding(top = 8.dp),
    ) {
        Icon(Icons.Default.Download, contentDescription = null)
        Text(t("menu.download"), modifier = Modifier.padding(start = 8.dp))
    }
    warning?.let { text ->
        AlertDialog(
            onDismissRequest = { warning = null },
            title = { Text(t("download.question", "n" to songs.size)) },
            text = { Text(text) },
            confirmButton = {
                TextButton(onClick = {
                    warning = null
                    start()
                }) { Text(t("menu.download")) }
            },
            dismissButton = { TextButton(onClick = { warning = null }) { Text(t("settings.not_now")) } },
        )
    }
}

/** Your playlists, with a way to start a new one. */
@UnstableApi
@Composable
internal fun PlaylistsTab(nav: Nav, folder: Boolean = false) {
    var naming by remember { mutableStateOf(false) }
    var version by remember { mutableStateOf(0) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var pasting by remember { mutableStateOf(false) }
    fun import(text: String, filename: String?) {
        // Started from the app's scope: leaving this tab shouldn't lose it.
        nav.scope.launch {
            nav.message = t("playlist.importing")
            try {
                val result = nav.api.importPlaylist(text, filename)
                nav.message = result.playlists.joinToString(". ") {
                    "${it.name}: ${it.found} found" + if (it.missing > 0) ", ${it.missing} not in the library" else ""
                }
                version++
            } catch (e: IOException) {
                nav.message = if (e is ApiException) e.message else t("common.no_server")
            }
        }
    }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            nav.scope.launch {
                val file = withContext(Dispatchers.IO) {
                    runCatching {
                        val resolver = context.contentResolver
                        val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                            if (it.moveToFirst()) it.getString(0) else null
                        }
                        val bytes = resolver.openInputStream(uri)?.use { it.readBytes() }
                        bytes?.let { importText(it) to name }
                    }.getOrNull()
                }
                if (file != null) import(file.first, file.second) else nav.message = t("playlist.unreadable")
            }
        }
    }
    Loaded(key = "playlists-$version", load = { if (folder) nav.folder.playlists() else nav.api.playlists() }) { lists: List<GoPlaylist> ->
        LazyColumn(Modifier.fillMaxSize()) {
            if (!nav.offlineOn || nav.local || folder) item {
                Row(
                    Modifier.padding(16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    FilledTonalButton(onClick = { naming = true }) { Text(t("playlist.new")) }
                    // Importing looks songs up on the server.
                    if (!nav.offlineOn && !folder) {
                        FilledTonalButton(onClick = { pasting = true }) { Text(t("playlist.import")) }
                    }
                }
            }
            if (lists.isEmpty()) item { Note(t(if (nav.offlineOn && !nav.local && !folder) "off.no_playlists" else "playlist.none")) }
            items(lists) { list ->
                Row2(
                    title = list.name,
                    subtitle = listOfNotNull(
                        t("count.songs", "n" to list.tracks),
                        if (list.mine) null else t("playlist.from", "name" to (list.owner ?: "")),
                    ).joinToString(" · "),
                    art = { Art(null, 44.dp) },
                    onClick = { nav.push(Screen.Playlist(list.id)) },
                )
            }
        }
    }
    if (pasting) {
        ImportDialog(
            nav,
            onFile = {
                pasting = false
                pick.launch(arrayOf("*/*"))
            },
            onPaste = { text ->
                pasting = false
                import(text, null)
            },
            onCancel = { pasting = false },
        )
    }
    if (naming) {
        NameDialog(t("playlist.new"), "", onDone = { name ->
            naming = false
            if (name != null) {
                scope.launch {
                    try {
                        if (folder) nav.folder.createPlaylist(name, emptyList()) else nav.api.createPlaylist(name)
                        version++
                    } catch (e: IOException) {
                        nav.message = if (e is ApiException) e.message else t("common.no_server")
                    }
                }
            }
        })
    }
}

/** Bring in a playlist: names only, never music. */
@Composable
private fun ImportDialog(nav: Nav, onFile: () -> Unit, onPaste: (String) -> Unit, onCancel: () -> Unit) {
    var text by remember { mutableStateOf("") }
    var youtubeOn by remember { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(Unit) {
        youtubeOn = try {
            nav.api.youtubeLinks().hasKey
        } catch (_: IOException) {
            null
        }
    }
    AlertDialog(
        onDismissRequest = onCancel,
        title = { Text(t("playlist.import_title")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    t("playlist.import_note"),
                    style = MaterialTheme.typography.bodySmall,
                )
                when (youtubeOn) {
                    true -> Text(t("playlist.youtube_on"), style = MaterialTheme.typography.bodySmall)
                    false -> Text(
                        t("playlist.youtube_off"),
                        style = MaterialTheme.typography.bodySmall,
                    )
                    null -> Unit
                }
                FilledTonalButton(onClick = onFile) { Text(t("playlist.choose_file")) }
                OutlinedTextField(
                    value = text,
                    onValueChange = { text = it },
                    minLines = 3,
                    maxLines = 6,
                    label = { Text(if (youtubeOn == false) t("playlist.paste") else t("playlist.paste_or_link")) },
                    placeholder = { Text(t("playlist.paste_hint")) },
                )
            }
        },
        confirmButton = {
            TextButton(enabled = text.isNotBlank(), onClick = { onPaste(text) }) { Text(t("playlist.import")) }
        },
        dismissButton = { TextButton(onClick = onCancel) { Text(t("common.cancel")) } },
    )
}

/** Who can see a playlist of yours: only you, everyone, or particular people. */
@UnstableApi
@Composable
private fun SharingDialog(list: GoPlaylistDetail, nav: Nav, onClose: () -> Unit) {
    val scope = rememberCoroutineScope()
    var everyone by remember { mutableStateOf(list.shared) }
    var people by remember { mutableStateOf<List<ShareTarget>?>(null) }
    val chosen = remember { mutableStateListOf<Long>() }
    fun change(action: suspend () -> Unit, after: () -> Unit) {
        scope.launch {
            try {
                action()
                after()
            } catch (e: IOException) {
                nav.message = if (e is ApiException) e.message else t("common.no_server")
            }
        }
    }
    LaunchedEffect(list.id) {
        try {
            val shares = nav.api.playlistShares(list.id)
            chosen.addAll(shares.map { it.id })
            people = runCatching { nav.api.shareTargets() }.getOrDefault(shares)
        } catch (e: IOException) {
            nav.message = if (e is ApiException) e.message else t("common.no_server")
            onClose()
        }
    }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(t("playlist.share_title", "name" to list.name)) },
        text = {
            LazyColumn {
                item {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(
                            checked = everyone,
                            onCheckedChange = { on ->
                                change({ nav.api.setPlaylistShared(list.id, on) }) { everyone = on }
                            },
                        )
                        Text(t("playlist.everyone"))
                    }
                }
                items(people.orEmpty()) { person ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(
                            checked = person.id in chosen,
                            enabled = !everyone,
                            onCheckedChange = { on ->
                                if (on) {
                                    change({ nav.api.sharePlaylist(list.id, person.id) }) { chosen.add(person.id) }
                                } else {
                                    change({ nav.api.unsharePlaylist(list.id, person.id) }) { chosen.remove(person.id) }
                                }
                            },
                        )
                        Text(person.name)
                    }
                }
                item {
                    Text(
                        t("playlist.share_note"),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text(t("common.done")) } },
    )
}

@Composable
fun NameDialog(title: String, start: String, onDone: (String?) -> Unit) {
    var name by remember { mutableStateOf(start) }
    AlertDialog(
        onDismissRequest = { onDone(null) },
        title = { Text(title) },
        text = {
            OutlinedTextField(value = name, onValueChange = { name = it }, singleLine = true, label = { Text(t("playlist.name")) })
        },
        confirmButton = {
            TextButton(enabled = name.isNotBlank(), onClick = { onDone(name.trim()) }) { Text(t("common.save")) }
        },
        dismissButton = { TextButton(onClick = { onDone(null) }) { Text(t("common.cancel")) } },
    )
}

@UnstableApi
private fun LazyListScope.songSection(title: String, songs: List<Track>, nav: Nav, saveAs: String? = null) {
    if (songs.isEmpty()) return
    item { Heading(title) }
    // Search results: play them all, or keep them as a playlist.
    if (saveAs != null) item { SearchActions(saveAs, songs, nav) }
    itemsIndexed(songs) { index, song ->
        SongRow(song, nav) { nav.player.play(songs, index) }
    }
}

/** Play all and Save as playlist, under a search's songs. */
@UnstableApi
@Composable
private fun SearchActions(name: String, songs: List<Track>, nav: Nav) {
    var saving by remember { mutableStateOf(false) }
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        FilledTonalButton(onClick = { nav.player.play(songs, 0) }) {
            Icon(Icons.Default.PlayArrow, contentDescription = null)
            Text(t("go.play_all"))
        }
        if (!nav.offlineOn || songs.first().let { isFolderId(it.id) }) TextButton(enabled = !saving, onClick = {
            saving = true
            nav.scope.launch {
                try {
                    val list = nav.api.createPlaylist(playlistName(name), songs.map { it.id })
                    nav.message = t("search.made_playlist", "name" to list.name)
                    nav.push(Screen.Playlist(list.id))
                } catch (e: IOException) {
                    nav.message = if (e is ApiException) e.message else t("common.no_server")
                } finally {
                    saving = false
                }
            }
        }) { Text(t("search.save_playlist")) }
    }
}

/** A search as a playlist's name: trimmed, first letter capital, short enough. */
internal fun playlistName(search: String): String =
    search.trim().replace(Regex("\\s+"), " ").take(60).replaceFirstChar { it.titlecase() }

@UnstableApi
@Composable
fun LibraryScreen(nav: Nav) {
    var tab by rememberSaveable { mutableStateOf(0) }
    val folder by nav.folder.state.collectAsState()
    val shown = LIBRARY_TABS.indices.filter { index ->
        when (index) {
            // Genres come from the server.
            GENRES_TAB -> !nav.offlineOn
            // Without a server the other tabs are the folder's already.
            FOLDER_TAB -> folder.name != null && !nav.local
            else -> true
        }
    }
    if (tab !in shown) tab = 0
    Column(Modifier.fillMaxSize()) {
        val tabs: @Composable () -> Unit = {
            shown.forEach { index ->
                Tab(
                    selected = tab == index,
                    onClick = { tab = index },
                    text = { Text(t(LIBRARY_TABS[index]), maxLines = 1, softWrap = false) },
                )
            }
        }
        // Six words only share a phone evenly at small text sizes. Rather than break them, they scroll.
        val configuration = LocalConfiguration.current
        if (configuration.screenWidthDp / configuration.fontScale >= ROOM_FOR_EVEN_TABS_DP) {
            SecondaryTabRow(selectedTabIndex = shown.indexOf(tab), containerColor = Color.Transparent, tabs = tabs)
        } else {
            // No minimum width: each tab just fits its word, so the next one shows at the edge when they scroll.
            SecondaryScrollableTabRow(selectedTabIndex = shown.indexOf(tab), edgePadding = 0.dp, minTabWidth = 0.dp, containerColor = Color.Transparent, tabs = tabs)
        }
        val key = nav.shelfKey()
        when (tab) {
            0 -> ArtistList(nav.api, key, nav)
            1 -> AlbumList(nav.api, key, nav, filters = !nav.offlineOn)
            2 -> SongList(nav.api, key, nav)
            GENRES_TAB -> GenresTab(nav)
            else -> FolderTab(nav)
        }
    }
}

/** A library's artists. Another [key] starts the list over. */
@UnstableApi
@Composable
internal fun ArtistList(lists: LibraryLists, key: String, nav: Nav) {
    val sort = nav.artistSort
    PagedList<ArtistSummary>(
        "artists-$sort-$key",
        { lists.artists(sort, it) },
        options = { Column { ViewToggle(nav); Choices(ARTIST_SORTS, nav.artistSort) { nav.artistSort = it } } },
        jumps = { jumpEntries(lists.artistJumps(sort), sort) },
        grid = nav.libraryGrid,
        tile = { artist ->
            Tile(
                art = { TileArt(nav.api.artUrl(artist.artHash, 256), CircleShape) },
                title = artist.name,
                subtitle = (listOfNotNull(if (artist.albums > 0) "${artist.albums} albums" else null, "${artist.trackCount} songs")).joinToString(" · "),
                onClick = { nav.push(Screen.Artist(artist.id)) },
                corner = { LikeHeart(artist.id, nav.likedArtists, artist.name, nav.api::setArtistLike, nav, "artist") },
            )
        },
    ) { artist ->
        Row2(
            title = artist.name,
            subtitle = listOfNotNull(
                if (artist.albums > 0) "${artist.albums} albums" else null,
                "${artist.trackCount} songs",
            ).joinToString(" · "),
            extra = (listOfNotNull(artist.genres?.split(",")?.take(2)?.joinToString(", ") { it.trim() }) + countParts(artist.plays, artist.likes))
                .joinToString(" · "),
            art = { Art(nav.api.artUrl(artist.artHash), 52.dp, CircleShape) },
            onClick = { nav.push(Screen.Artist(artist.id)) },
            end = { LikeHeart(artist.id, nav.likedArtists, artist.name, nav.api::setArtistLike, nav, "artist") },
        )
    }
}

@UnstableApi
@Composable
internal fun AlbumList(lists: LibraryLists, key: String, nav: Nav, filters: Boolean) {
    val sort = nav.albumSort
    val filter = if (filters) nav.albumFilter else "all"
    PagedList<Album>(
        "albums-$sort-$filter-$key",
        { lists.albums(sort, filter, it) },
        options = {
            Column {
                ViewToggle(nav)
                if (filters) Choices(ALBUM_FILTERS, nav.albumFilter) { nav.albumFilter = it }
                Choices(ALBUM_SORTS, nav.albumSort) { nav.albumSort = it }
            }
        },
        jumps = { jumpEntries(lists.albumJumps(sort, filter), sort) },
        grid = nav.libraryGrid,
        tile = { album ->
            Tile(
                art = { TileArt(nav.api.artUrl(album.artHash, 256), RoundedCornerShape(16.dp)) },
                title = album.title,
                subtitle = listOfNotNull(album.artist, album.year?.toString()).joinToString(" · "),
                onClick = { nav.push(Screen.Album(album.id)) },
                corner = { LikeHeart(album.id, nav.likedAlbums, album.title, nav.api::setAlbumLike, nav, "album") },
            )
        },
    ) { album ->
        AlbumRow(album, nav)
    }
}

@UnstableApi
@Composable
internal fun SongList(lists: LibraryLists, key: String, nav: Nav, above: @Composable () -> Unit = {}) {
    val sort = nav.songSort
    PagedList<Track>(
        "songs-$sort-$key",
        { lists.songs(sort, it) },
        options = { Column { above(); ViewToggle(nav); Choices(SONG_SORTS, nav.songSort) { nav.songSort = it } } },
        jumps = { jumpEntries(lists.songJumps(sort), sort) },
        grid = nav.libraryGrid,
        tile = { song ->
            Tile(
                art = { TileArt(nav.api.artUrl(song.artHash, 256), RoundedCornerShape(16.dp)) },
                title = song.title,
                subtitle = song.artist,
                onClick = { nav.startRadio(song) },
                corner = {
                    if (nav.isBlocked("track", song.id.toString())) {
                        UnblockHeart("track", song.id.toString(), song.title, nav, 20.dp, Modifier.size(36.dp))
                        return@Tile
                    }
                    val liked = song.id in nav.liked
                    IconButton(onClick = { nav.scope.launch { nav.setLiked(song.id, !liked) } }, modifier = Modifier.size(36.dp)) {
                        Icon(
                            if (liked) Icons.Default.Favorite else Icons.Default.FavoriteBorder,
                            contentDescription = if (liked) t("go.unlike_named", "name" to song.title) else t("go.like_named", "name" to song.title),
                            tint = if (liked) MaterialTheme.colorScheme.primary else androidx.compose.ui.graphics.Color.White,
                            modifier = Modifier.size(20.dp),
                        )
                    }
                },
            )
        },
    ) { song ->
        SongRow(song, nav) { nav.startRadio(song) }
    }
}

/** Your music, as in DJINN GO's browser: what you like, your playlists,
 * what you played, your year, and what's on this phone. */
@UnstableApi
@Composable
fun YourMusicScreen(nav: Nav) {
    val shown = MINE_TABS.indices.filter { index ->
        when {
            // The Music Folder keeps its own history; nothing's downloaded without a server.
            nav.local -> index < 3
            nav.offlineOn -> index !in MINE_ONLINE
            else -> true
        }
    }
    val tab = nav.mineTab.takeIf { it in shown } ?: 0
    Column(Modifier.fillMaxSize()) {
        PageTitle(t("go.your_music"))
        SecondaryScrollableTabRow(
            selectedTabIndex = shown.indexOf(tab),
            edgePadding = 0.dp,
            minTabWidth = 0.dp,
            containerColor = Color.Transparent,
        ) {
            shown.forEach { index ->
                Tab(
                    selected = tab == index,
                    onClick = { nav.mineTab = index },
                    text = { Text(t(MINE_TABS[index]), maxLines = 1, softWrap = false) },
                )
            }
        }
        when (tab) {
            0 -> LikedTab(nav)
            1 -> PlaylistsTab(nav)
            2 -> HistoryTab(nav)
            3 -> YearScreen(nav)
            else -> Column {
                Choices(KEPT_VIEWS, nav.keptView) { nav.keptView = it }
                if (nav.keptView == "all") AllKeptSongs(nav) else KeptSongs(nav)
            }
        }
    }
}

private val MINE_TABS = listOf("go.liked", "nav.playlists", "go.history", "go.your_year", "go.on_phone")
/** Where On phone is in them. */
internal const val MINE_ON_PHONE = 4
/** History and Your year, which only the server knows. */
private val MINE_ONLINE = 2..3

/** The artists, albums and songs you like. Taking a heart off leaves the list at once. */
@UnstableApi
@Composable
internal fun LikedTab(nav: Nav, folder: Boolean = false) {
    Loaded(key = "liked-${nav.localKey()}", load = { if (folder) nav.folder.liked() else nav.api.liked() }) { liked: Liked ->
        val artists = liked.artists.filter { it.id in nav.likedArtists }
        val albums = liked.albums.filter { it.id in nav.likedAlbums }
        val songs = liked.tracks.filter { it.id in nav.liked }
        val genres = liked.genres.filter { it.genre in nav.likedGenres }
        LazyColumn(Modifier.fillMaxSize()) {
            if (artists.isEmpty() && albums.isEmpty() && songs.isEmpty() && genres.isEmpty()) {
                item { Note(t("go.liked_empty")) }
            }
            if (artists.isNotEmpty()) {
                item { Heading(t("library.artists")) }
                items(artists, key = { "artist-${it.id}" }) { artist ->
                    Row2(
                        title = artist.name,
                        subtitle = "${artist.trackCount} songs",
                        art = { Art(nav.api.artUrl(artist.artHash), 44.dp, CircleShape) },
                        onClick = { nav.push(Screen.Artist(artist.id)) },
                        end = { LikeHeart(artist.id, nav.likedArtists, artist.name, nav.api::setArtistLike, nav, "artist") },
                    )
                }
            }
            if (albums.isNotEmpty()) {
                item { Heading(t("library.albums")) }
                items(albums, key = { "album-${it.id}" }) { AlbumRow(it, nav) }
            }
            if (genres.isNotEmpty()) {
                item { Heading(t("library.genres")) }
                item { Chips(genres.map { genreTitle(it.name) to { nav.push(Screen.Genre(it.name)) } }) }
            }
            if (songs.isNotEmpty()) {
                item {
                    Row(
                        Modifier.fillMaxWidth().padding(end = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Box(Modifier.weight(1f)) { Heading(t("library.songs")) }
                        TextButton(onClick = { nav.player.play(songs, 0) }) { Text(t("go.play_all")) }
                    }
                    if (!folder) {
                        Row(Modifier.padding(horizontal = 16.dp)) { DownloadAll(nav) { songs } }
                        KeepToggle(KEEP_LIKED, 0, "", nav)
                    }
                }
                itemsIndexed(songs, key = { _, song -> "song-${song.id}" }) { index, song ->
                    SongRow(song, nav) { nav.player.play(songs, index) }
                }
            }
        }
    }
}

/** Songs you played on GO, newest first. */
@UnstableApi
@Composable
private fun HistoryTab(nav: Nav) {
    var more by remember { mutableStateOf(true) }
    val songs = remember { mutableStateListOf<Track>() }
    var failed by remember { mutableStateOf(false) }
    suspend fun load() {
        try {
            val page = nav.api.history(songs.size)
            songs.addAll(page)
            more = page.size == 100
        } catch (_: IOException) {
            failed = true
        }
    }
    LaunchedEffect(Unit) { if (songs.isEmpty()) load() }
    val scope = rememberCoroutineScope()
    LazyColumn(Modifier.fillMaxSize()) {
        if (failed && songs.isEmpty()) item { Note(t("common.no_server")) }
        if (!failed && songs.isEmpty() && !more) item { Note(t("go.history_empty")) }
        itemsIndexed(songs) { index, song ->
            SongRow(song, nav) { nav.player.play(songs.toList(), index) }
        }
        if (more && songs.isNotEmpty()) {
            item {
                TextButton(onClick = { scope.launch { load() } }, modifier = Modifier.fillMaxWidth()) {
                    Text(t("common.show_more"))
                }
            }
        }
    }
}

/** Translation keys of the library tabs. */
private val LIBRARY_TABS = listOf("library.artists", "library.albums", "library.songs", "library.genres", "mf.title")
private const val GENRES_TAB = 3
private const val FOLDER_TAB = 4
private const val ROOM_FOR_EVEN_TABS_DP = 576

// Choices as (value the server knows, translation key of the label).
val KEPT_VIEWS = listOf("here" to "kept.this_server", "all" to "kept.all_servers")
val ARTIST_SORTS = listOf("name" to "library.sort_name", "added" to "library.sort_added")
val ALBUM_SORTS = listOf(
    "name" to "library.sort_name",
    "added" to "library.sort_added",
    "year" to "library.newest",
    "oldest" to "library.oldest",
)
/**
 * How an artist's albums are ordered on the artist screen, as on the web:
 * a button per order (value, its reverse, translation key of the label);
 * tapping the chosen one again reverses it.
 */
val ARTIST_ALBUM_SORTS = listOf(
    Triple("release", "release_old", "av.sort_release"),
    Triple("added", "added_old", "av.sort_added"),
    Triple("name", "name_rev", "av.az"),
)

/**
 * An artist's albums by release year (MusicBrainz's first release when
 * it knows it, else the tags'; "release" newest first,
 * "release_old" oldest first), by when they were added ("added",
 * "added_old"), or by title ("name", "name_rev" Z to A). Albums with no
 * year or added time go last either way, and ties go A to Z.
 */
fun sortArtistAlbums(albums: List<Album>, sort: String): List<Album> {
    val az = compareBy<Album, String>(String.CASE_INSENSITIVE_ORDER) { it.title }
    if (sort == "name") return albums.sortedWith(az)
    if (sort == "name_rev") return albums.sortedWith(az.reversed())
    val key: (Album) -> Long? = if (sort.startsWith("added")) {
        { it.added }
    } else {
        { (it.firstYear ?: it.year)?.toLong() }
    }
    val order = if (sort.endsWith("_old")) nullsLast<Long>() else nullsLast(reverseOrder())
    return albums.sortedWith(compareBy(order, key).then(az))
}

/** The sort buttons above an artist's albums; the chosen one shows which way it runs. */
@Composable
private fun AlbumSortChoices(chosen: String, choose: (String) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        ARTIST_ALBUM_SORTS.forEach { (value, reverse, label) ->
            val on = chosen == value || chosen == reverse
            val hint = when {
                !on -> null
                value == "name" -> t(if (chosen == reverse) "av.z_to_a" else "av.a_to_z")
                else -> t(if (chosen == reverse) "av.oldest_first" else "av.newest_first")
            }
            FilterChip(
                selected = on,
                onClick = { choose(if (chosen == value) reverse else value) },
                label = { Text(if (on) "${t(label)} ${if (chosen == reverse) "↑" else "↓"}" else t(label)) },
                modifier = if (hint != null) Modifier.semantics { stateDescription = hint } else Modifier,
            )
        }
    }
}

val ALBUM_FILTERS = listOf("all" to "library.all_albums", "various" to "library.various", "soundtracks" to "library.soundtracks")
val SONG_SORTS = listOf(
    "title" to "library.sort_title",
    "artist" to "library.sort_artist",
    "added" to "library.sort_added",
    "popular" to "library.sort_popular",
    "year" to "library.newest",
    "oldest" to "library.oldest",
)

/** A heart for an album or artist (or the crossed-out heart if never played). Shows at once, and goes back if the server can't be told. */
@UnstableApi
@Composable
internal fun LikeHeart(id: Long, likes: MutableList<Long>, name: String, set: suspend (Long, Boolean) -> Unit, nav: Nav, kind: String) {
    // Never played for you: the crossed-out heart instead, and a tap plays it again.
    if (nav.isBlocked(kind, id.toString())) {
        UnblockHeart(kind, id.toString(), name, nav)
        return
    }
    val liked = id in likes
    IconButton(onClick = {
        val on = !liked
        if (on) likes.add(id) else likes.remove(id)
        nav.saveLikes()
        nav.scope.launch {
            try {
                set(id, on)
            } catch (e: IOException) {
                if (nav.offline.sendLater("/api/go/likes/$kind/$id", on, e)) return@launch nav.syncLater()
                if (on) likes.remove(id) else likes.add(id)
                nav.saveLikes()
                nav.message = t("settings.not_changed")
            }
        }
    }) {
        Icon(
            if (liked) Icons.Default.Favorite else Icons.Default.FavoriteBorder,
            if (liked) t("go.unlike_named", "name" to name) else t("go.like_named", "name" to name),
            tint = if (liked) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** A row of choices above a list, which scrolls if they don't all fit. */
@Composable
internal fun Choices(choices: List<Pair<String, String>>, chosen: String, choose: (String) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        choices.forEach { (value, label) ->
            FilterChip(selected = value == chosen, onClick = { choose(value) }, label = { Text(t(label)) })
        }
    }
}

@UnstableApi
@Composable
private fun AlbumRow(album: Album, nav: Nav) {
    // An album shows bigger cover art, its year and how many songs it has, so it doesn't read as a song.
    Row2(
        title = album.title,
        subtitle = listOfNotNull(album.artist, album.year?.toString(), album.label).joinToString(" · "),
        extra = (listOfNotNull(if (album.songs > 0) "${album.songs} songs" else null) + countParts(album.plays, album.likes))
            .joinToString(" · "),
        art = { Art(nav.api.artUrl(album.artHash, 256), 68.dp, RoundedCornerShape(14.dp)) },
        onClick = { nav.push(Screen.Album(album.id)) },
        end = { LikeHeart(album.id, nav.likedAlbums, album.title, nav.api::setAlbumLike, nav, "album") },
    )
}

/** Lists of what's on the phone start over when that changes. */
@UnstableApi
@Composable
private fun Nav.shelfKey(): String = if (offlineOn && !local) "phone-${keptIds.size}" else localKey()

/** Changes with the Music Folder's songs when they're all there is. */
@UnstableApi
@Composable
private fun Nav.localKey(): String {
    val version by folder.songsVersion.collectAsState()
    return if (local) "folder-$version" else ""
}

/** A tap in a big list plays that song, then songs like it. */
@UnstableApi
private fun Nav.startRadio(song: Track) {
    player.play(listOf(song))
    radioFor = song
}

@UnstableApi
@Composable
fun AlbumScreen(id: Long, nav: Nav) {
    Loaded(key = id, load = { nav.api.album(id) }) { album: AlbumDetail ->
        LazyColumn(Modifier.fillMaxSize()) {
            item {
                Column(Modifier.padding(16.dp)) {
                    Art(nav.api.artUrl(album.artHash, 512), 200.dp)
                    Text(album.title, style = MaterialTheme.typography.headlineSmall, modifier = Modifier.padding(top = 12.dp))
                    // The artist's name opens their page; the rest is small print.
                    Text(
                        album.artist,
                        color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.clickable { nav.push(Screen.Artist(album.artistId)) },
                    )
                    Text(
                        listOfNotNull(album.year?.toString(), album.label).joinToString(" · "),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (!isFolderId(id)) GenreLinks(album.genres, nav)
                    Row(Modifier.padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                        FilledTonalButton(
                            onClick = { nav.player.play(album.tracks) },
                            enabled = album.tracks.isNotEmpty(),
                        ) { Text(t("go.play_album")) }
                        album.tracks.firstOrNull()?.let { first ->
                            TextButton(onClick = { nav.startRadio(first) }) {
                                Icon(Icons.Default.Radio, contentDescription = null, Modifier.size(18.dp))
                                Text(t("go.radio"), Modifier.padding(start = 6.dp))
                            }
                        }
                        LikeHeart(album.id, nav.likedAlbums, album.title, nav.api::setAlbumLike, nav, "album")
                        BlockButton("album", album.id.toString(), album.title, nav)
                    }
                    if (album.tracks.isNotEmpty()) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            TextButton(onClick = {
                                album.tracks.forEach(nav.player::playNext)
                                nav.message = t("go.album_queued", "n" to album.tracks.size)
                            }) { Text(t("menu.play_next")) }
                            TextButton(onClick = {
                                album.tracks.forEach(nav.player::addToEnd)
                                nav.message = t("go.album_queued", "n" to album.tracks.size)
                            }) { Text(t("menu.add_to_end")) }
                        }
                    }
                    if (album.tracks.isNotEmpty() && !isFolderId(id)) DownloadAll(nav) { album.tracks }
                }
            }
            itemsIndexed(album.tracks) { index, song ->
                SongRow(song, nav) { nav.player.play(album.tracks, index) }
            }
        }
    }
}

@UnstableApi
@Composable
fun ArtistScreen(id: Long, nav: Nav) {
    // The top songs here; Show all opens every song on a screen of its own.
    var total by remember(id) { mutableStateOf(0L) }
    LaunchedEffect(id) {
        total = try {
            nav.api.artistSongs(id, 0, 1).total
        } catch (_: IOException) {
            0L
        }
    }
    val scope = nav.scope
    var similar by remember(id) { mutableStateOf<List<ArtistSummary>>(emptyList()) }
    LaunchedEffect(id) {
        similar = try {
            nav.api.similarArtists(id)
        } catch (_: IOException) {
            emptyList()
        }
    }
    Loaded(key = id, load = { nav.api.artist(id) }) { artist: ArtistDetail ->
        val shown = artist.topTracks
        LazyColumn(Modifier.fillMaxSize()) {
            item {
                Column(Modifier.padding(16.dp)) {
                    Art(nav.api.artUrl(artist.artHash, 512), 160.dp, CircleShape)
                    Text(artist.name, style = MaterialTheme.typography.headlineSmall, modifier = Modifier.padding(top = 12.dp))
                    if (!isFolderId(id)) GenreLinks(artist.genres, nav)
                    Row(Modifier.padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                        FilledTonalButton(
                            enabled = total > 0,
                            onClick = {
                                scope.launch {
                                    try {
                                        val songs = nav.api.artistSongs(id, 0, 5000).tracks
                                        if (songs.isNotEmpty()) nav.player.play(songs, 0)
                                    } catch (_: IOException) {
                                        nav.message = t("common.no_server")
                                    }
                                }
                            },
                        ) { Text(t("go.play_all")) }
                        artist.topTracks.firstOrNull()?.let { first ->
                            TextButton(onClick = { nav.startRadio(first) }) {
                                Icon(Icons.Default.Radio, contentDescription = null, Modifier.size(18.dp))
                                Text(t("go.radio"), Modifier.padding(start = 6.dp))
                            }
                        }
                        LikeHeart(artist.id, nav.likedArtists, artist.name, nav.api::setArtistLike, nav, "artist")
                        BlockButton("artist", artist.id.toString(), artist.name, nav)
                    }
                    if (total > 0 && !isFolderId(id)) DownloadAll(nav) { nav.api.artistSongs(id, 0, 5000).tracks }
                    artist.bio?.let {
                        Text(
                            it,
                            maxLines = 4,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(top = 8.dp),
                        )
                    }
                }
            }
            if (shown.isNotEmpty()) {
                item { Heading(if (total > 0) t("go.songs_total", "n" to total) else t("library.songs")) }
                itemsIndexed(shown, key = { _, song -> song.id }) { index, song ->
                    SongRow(song, nav) { nav.player.play(shown, index) }
                }
                if (shown.size < total) {
                    item {
                        TextButton(
                            onClick = { nav.push(Screen.ArtistSongs(id)) },
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text(t("go.show_all_songs", "n" to total)) }
                    }
                }
            }
            if (artist.albums.isNotEmpty()) {
                item { Heading(t("library.albums")) }
                if (artist.albums.size > 1) {
                    item { AlbumSortChoices(nav.artistAlbumSort) { nav.artistAlbumSort = it } }
                }
                items(sortArtistAlbums(artist.albums, nav.artistAlbumSort), key = { "album-${it.id}" }) {
                    // The year it came out, as the order goes.
                    AlbumRow(it.copy(year = it.firstYear ?: it.year), nav)
                }
            }
            if (artist.appearsOn.isNotEmpty()) {
                item { Heading(t("go.appears_on")) }
                items(artist.appearsOn) { AlbumRow(it, nav) }
            }
            if (similar.isNotEmpty()) {
                item { Heading(t("artist.similar")) }
                items(similar) { other ->
                    Row2(
                        title = other.name,
                        subtitle = listOfNotNull(other.genres?.split(",")?.take(3)?.joinToString(", ") { it.trim() }).firstOrNull(),
                        art = { Art(nav.api.artUrl(other.artHash), 52.dp, CircleShape) },
                        onClick = { nav.push(Screen.Artist(other.id)) },
                        end = { LikeHeart(other.id, nav.likedArtists, other.name, nav.api::setArtistLike, nav, "artist") },
                    )
                }
            }
        }
    }
}

/** Every song by an artist, loading more as you scroll. */
@UnstableApi
@Composable
fun ArtistSongsScreen(id: Long, nav: Nav) {
    val songs = remember(id) { mutableStateListOf<Track>() }
    var total by remember(id) { mutableStateOf<Long?>(null) }
    var name by remember(id) { mutableStateOf("") }
    var failed by remember(id) { mutableStateOf(false) }
    val list = rememberLazyListState()
    val scope = nav.scope
    LaunchedEffect(id) {
        name = try {
            nav.api.artist(id).name
        } catch (_: IOException) {
            ""
        }
    }
    LaunchedEffect(id, failed) {
        if (failed) return@LaunchedEffect
        snapshotFlow { list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }.collect { last ->
            val known = total
            if (known != null && (last < songs.size - GENRE_LOAD_AHEAD || songs.size >= known)) return@collect
            try {
                val page = nav.api.artistSongs(id, songs.size, 100)
                val have = songs.mapTo(HashSet()) { it.id }
                songs.addAll(page.tracks.filter { it.id !in have })
                total = page.total
                if (page.tracks.isEmpty()) total = songs.size.toLong()
            } catch (_: IOException) {
                failed = true
            }
        }
    }
    LazyColumn(Modifier.fillMaxSize(), state = list) {
        item {
            Column(Modifier.padding(16.dp)) {
                Text(
                    if (name.isEmpty()) t("library.songs") else t("go.songs_by", "name" to name),
                    style = MaterialTheme.typography.headlineSmall,
                )
                total?.let { Text(t("go.songs_total", "n" to it), color = MaterialTheme.colorScheme.onSurfaceVariant) }
                FilledTonalButton(
                    enabled = (total ?: 0) > 0,
                    onClick = {
                        scope.launch {
                            try {
                                val all = nav.api.artistSongs(id, 0, 5000).tracks
                                if (all.isNotEmpty()) nav.player.play(all, 0)
                            } catch (_: IOException) {
                                nav.message = t("common.no_server")
                            }
                        }
                    },
                    modifier = Modifier.padding(top = 8.dp),
                ) { Text(t("go.play_all")) }
            }
        }
        itemsIndexed(songs, key = { _, song -> song.id }) { index, song ->
            SongRow(song, nav) { nav.player.play(songs.toList(), index) }
        }
        if (failed) {
            item {
                Column(Modifier.padding(16.dp)) {
                    Text(t("common.load_more_failed"), color = MaterialTheme.colorScheme.error)
                    FilledTonalButton(onClick = { failed = false }) { Text(t("common.try_again")) }
                }
            }
        }
    }
}

/** Genre names are stored in lower case. */
private fun genreTitle(name: String) = name.replaceFirstChar { it.uppercase() }

/** The genre list's request: the list itself is every genre either way. */
private const val GENRE_LIST_TOP = 100
private const val GENRE_LIST_LINES = 4

/** Every genre in the library. */
@UnstableApi
@Composable
private fun GenresTab(nav: Nav) {
    var cloud by remember { mutableStateOf(nav.prefs.genreCloud) }
    val toggle = {
        cloud = !cloud
        nav.prefs.genreCloud = cloud
    }
    if (cloud) {
        // The map: DJINN's genre web.
        var every by remember { mutableStateOf(nav.prefs.genreEvery) }
        Loaded(key = "genre-web", load = { nav.api.genreWeb() }) { web: GenreWeb ->
            Column(Modifier.fillMaxSize()) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    IconButton(onClick = toggle) { Icon(Icons.AutoMirrored.Filled.List, t("genres.as_list")) }
                }
                GenreCloud(
                    web,
                    nav,
                    every,
                    onEvery = {
                        every = it
                        nav.prefs.genreEvery = it
                    },
                    modifier = Modifier.weight(1f),
                )
            }
        }
        return
    }
    Loaded(key = "genres", load = { nav.api.genres(GENRE_LIST_TOP, GENRE_LIST_LINES) }) { list: GenreList ->
        val entries = remember(list) { jumpEntries(letterJumps(list.genres.map { it.name }), "name") }
        val state = rememberLazyListState()
        val scope = rememberCoroutineScope()
        var pressedLabel by remember { mutableStateOf<String?>(null) }
        Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
            IconButton(onClick = toggle) { Icon(Icons.Default.BubbleChart, t("genres.as_cloud")) }
        }
        Box(
            Modifier
                .weight(1f)
                .fillMaxWidth(),
        ) {
            Row(Modifier.fillMaxSize()) {
                LazyColumn(
                    Modifier
                        .weight(1f)
                        .fillMaxHeight(),
                    state = state,
                ) {
                    if (list.genres.isEmpty()) item { Note(t("genres.none")) }
                    items(list.genres) { genre ->
                        Row2(
                            title = genreTitle(genre.name),
                            subtitle = t("count.songs", "n" to genre.songs),
                            art = {},
                            onClick = { nav.push(Screen.Genre(genre.name)) },
                        )
                    }
                }
                if (entries.size > 1) {
                    JumpStrip(
                        entries,
                        onPressed = { pressedLabel = it },
                        onJump = { offset -> scope.launch { state.scrollToItem(offset) } },
                    )
                }
            }
            pressedLabel?.let { JumpBubble(it, Modifier.align(Alignment.Center)) }
        }
        }
    }
}

/** Songs from the end when a genre's list asks for more. */
private const val GENRE_LOAD_AHEAD = 20

/** A genre's artists, side to side, loading more toward the end. */
@UnstableApi
@Composable
private fun GenreArtists(name: String, page: GenrePage, nav: Nav) {
    var artists by remember(name) { mutableStateOf(page.artists) }
    var fetching by remember(name) { mutableStateOf(false) }
    val row = rememberLazyListState()
    LaunchedEffect(name) {
        snapshotFlow { row.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }.collect { last ->
            if (fetching || last < artists.size - 8 || artists.size >= page.artistTotal) return@collect
            fetching = true
            try {
                artists = artists + nav.api.genreArtists(name, artists.size).items
            } catch (_: IOException) {
                // Scrolling again asks again.
            } finally {
                fetching = false
            }
        }
    }
    LazyRow(
        state = row,
        contentPadding = PaddingValues(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        items(artists, key = { it.id }) { artist ->
            Column(
                Modifier
                    .width(88.dp)
                    .clickable { nav.push(Screen.Artist(artist.id)) },
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Box {
                    Art(nav.api.artUrl(artist.artHash), 80.dp, CircleShape)
                    // The heart on the picture's corner, as on the web.
                    Box(
                        Modifier
                            .align(Alignment.TopEnd)
                            .size(36.dp)
                            .background(Color.Black.copy(alpha = 0.45f), CircleShape),
                        contentAlignment = Alignment.Center,
                    ) {
                        LikeHeart(artist.id, nav.likedArtists, artist.name, nav.api::setArtistLike, nav, "artist")
                    }
                }
                Text(
                    artist.name,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

/** One genre: its songs, artists and related genres. */
@UnstableApi
@Composable
fun GenreScreen(name: String, nav: Nav) {
    Loaded(key = name, load = { nav.api.genre(name) }) { page: GenrePage ->
        // The header scrolls with the songs: it's too tall to come and go as a
        // list's options do, which moves everything under your finger.
        val songs = remember(name) { mutableStateListOf<Track>().apply { addAll(page.tracks) } }
        var failed by remember(name) { mutableStateOf(false) }
        val list = rememberLazyListState()
        LaunchedEffect(name, failed) {
            if (failed) return@LaunchedEffect
            snapshotFlow { list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }.collect { last ->
                // Songs start after the header's rows, so this is a little early, which is the idea.
                if (last < songs.size - GENRE_LOAD_AHEAD || songs.size >= page.total) return@collect
                try {
                    val next = nav.api.genreSongs(name, songs.size).items
                    val known = songs.mapTo(HashSet()) { it.id }
                    songs.addAll(next.filter { it.id !in known })
                    if (next.isEmpty()) failed = true
                } catch (_: IOException) {
                    failed = true
                }
            }
        }
        LazyColumn(Modifier.fillMaxSize(), state = list) {
            item {
                Column(Modifier.padding(16.dp)) {
                    Text(genreTitle(name), style = MaterialTheme.typography.headlineSmall)
                    Text(
                        t("genres.shuffled", "n" to page.total),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Row(
                        Modifier.padding(top = 8.dp),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        FilledTonalButton(
                            onClick = { nav.player.play(songs.toList()) },
                            enabled = songs.isNotEmpty(),
                        ) {
                            Icon(Icons.Default.PlayArrow, contentDescription = null)
                            Text(t("player.play"), modifier = Modifier.padding(start = 8.dp))
                        }
                        FilledTonalButton(
                            onClick = { nav.player.playShuffled(songs.toList()) },
                            enabled = songs.isNotEmpty(),
                        ) {
                            Icon(Icons.Default.Shuffle, contentDescription = null)
                            Text(t("player.shuffle"), modifier = Modifier.padding(start = 8.dp))
                        }
                        GenreHeart(name, nav)
                        BlockButton("genre", name, genreTitle(name), nav)
                    }
                }
            }
            if (page.related.isNotEmpty()) {
                item { Heading(t("genres.related")) }
                item {
                    Chips(page.related.map { genreTitle(it.name) to { nav.push(Screen.Genre(it.name)) } })
                }
            }
            if (page.artists.isNotEmpty()) {
                item { Heading(t("genres.artists_total", "n" to page.artistTotal)) }
                item { GenreArtists(name, page, nav) }
            }
            if (songs.isNotEmpty()) item { Heading(t("library.songs")) }
            itemsIndexed(songs, key = { _, song -> song.id }) { index, song ->
                SongRow(song, nav) { nav.player.play(songs.toList(), index) }
            }
            if (failed && songs.size < page.total) {
                item {
                    Column(Modifier.padding(16.dp)) {
                        Text(t("common.load_more_failed"), color = MaterialTheme.colorScheme.error)
                        FilledTonalButton(onClick = { failed = false }) { Text(t("common.try_again")) }
                    }
                }
            }
        }
    }
}

/** Names that open something, wrapping onto as many lines as they need. */
@Composable
internal fun Chips(chips: List<Pair<String, () -> Unit>>) {
    FlowRow(
        Modifier.padding(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        chips.forEach { (label, open) ->
            AssistChip(onClick = open, label = { Text(label) })
        }
    }
}

@UnstableApi
@Composable
fun PlaylistScreen(id: Long, nav: Nav) {
    var version by remember { mutableStateOf(0) }
    var renaming by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    var sharing by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    fun change(action: suspend () -> Unit) {
        scope.launch {
            try {
                action()
                version++
            } catch (e: IOException) {
                nav.message = if (e is ApiException) e.message else t("common.no_server")
            }
        }
    }
    Loaded(key = "$id-$version", load = { nav.api.playlist(id) }) { list: GoPlaylistDetail ->
        LazyColumn(Modifier.fillMaxSize()) {
            item {
                Column(Modifier.padding(16.dp)) {
                    Text(list.name, style = MaterialTheme.typography.headlineSmall)
                    if (!list.mine) {
                        Text(
                            t("playlist.from_owner", "name" to (list.owner ?: "")),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    val flagged = list.rows.count { it.problem != null }
                    if (flagged > 0) {
                        Text(
                            "$flagged can't play and will be skipped",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.error,
                        )
                    }
                    FilledTonalButton(
                        onClick = { nav.player.play(list.songs) },
                        enabled = list.songs.isNotEmpty(),
                        modifier = Modifier.padding(top = 8.dp),
                    ) { Text(t("player.play")) }
                    if (list.songs.isNotEmpty() && !isFolderId(id)) DownloadAll(nav) { list.songs }
                    KeepToggle(KEEP_PLAYLIST, id, list.name, nav)
                    if (list.mine && (!nav.offlineOn || isFolderId(id))) {
                        Row {
                            TextButton(onClick = { renaming = true }) { Text(t("playlist.rename")) }
                            if (!isFolderId(id) && (nav.canShare || list.shared)) {
                                TextButton(onClick = { sharing = true }) { Text(t("playlist.share")) }
                            }
                            TextButton(onClick = { deleting = true }) { Text(t("playlist.delete")) }
                        }
                    }
                }
            }
            items(list.rows) { row ->
                val index = row.songIndex
                val song = index?.let { list.songs.getOrNull(it) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) {
                        if (song != null && index != null) {
                            SongRow(song, nav) { nav.player.play(list.songs, index) }
                        } else {
                            // Nothing to play, so the only thing to do here is take it out.
                            Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                                Text(
                                    row.title,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                row.artist?.let {
                                    Text(
                                        it,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                Text(
                                    row.problemText.orEmpty(),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.error,
                                )
                            }
                        }
                    }
                    if (list.mine && row.removable) {
                        IconButton(onClick = { change { nav.api.removePlaylistEntry(id, row.entryId) } }) {
                            Icon(Icons.Default.Close, t("playlist.take_out", "title" to row.title))
                        }
                    }
                }
            }
        }
        if (sharing) SharingDialog(list, nav) { sharing = false; version++ }
        if (renaming) {
            NameDialog(t("playlist.rename_title"), list.name, onDone = { name ->
                renaming = false
                if (name != null) change { nav.api.renamePlaylist(id, name) }
            })
        }
        if (deleting) {
            AlertDialog(
                onDismissRequest = { deleting = false },
                title = { Text(t("playlist.delete_question", "name" to list.name)) },
                text = { Text(t("playlist.delete_note")) },
                confirmButton = {
                    TextButton(onClick = {
                        deleting = false
                        scope.launch {
                            try {
                                nav.api.deletePlaylist(id)
                                nav.pop()
                            } catch (e: IOException) {
                                nav.message = if (e is ApiException) e.message else t("common.no_server")
                            }
                        }
                    }) { Text(t("playlist.delete")) }
                },
                dismissButton = { TextButton(onClick = { deleting = false }) { Text(t("signin.keep_it")) } },
            )
        }
    }
}

/** Songs a lyrics search asks for at first, and each Show more adds. */
private const val LYRIC_PAGE = 50

/** With a shorter wait than this, the AI reader is asked this long after typing stops. */
private const val ASK_AFTER_MS = 750L

@UnstableApi
@Composable
fun SearchScreen(nav: Nav) {
    var query by rememberSaveable { mutableStateOf("") }
    var results by remember { mutableStateOf<SearchResults?>(null) }
    var failed by remember { mutableStateOf(false) }
    var thinking by remember { mutableStateOf(false) }
    var canWish by remember { mutableStateOf(false) }
    /** Searching only songs' words. */
    var lyricsMode by rememberSaveable { mutableStateOf(false) }
    var lyricHits by remember { mutableStateOf<LyricsFound?>(null) }
    /** The house's wait after typing; 0 is only on the Search key. */
    var waitMs by remember { mutableLongStateOf(SEARCH_WAIT_FALLBACK_MS) }
    /** What has waited long enough (or had the Search key) to be searched. */
    var ready by rememberSaveable { mutableStateOf(query.trim()) }
    LaunchedEffect(Unit) {
        try {
            waitMs = nav.api.searchWait().waitMs
        } catch (_: IOException) {
            // Older server or away: the usual wait.
        }
    }
    LaunchedEffect(query, waitMs) {
        val q = query.trim()
        when {
            q.isEmpty() -> ready = ""
            q == ready || waitMs <= 0 -> Unit
            else -> {
                delay(waitMs)
                ready = q
            }
        }
    }
    val keyboard = LocalSoftwareKeyboardController.current
    val searchNow = {
        ready = query.trim()
        keyboard?.hide()
    }
    /** The Music Folder's, shown apart from the server's. Without a server they're the results. */
    var inFolder by remember { mutableStateOf(SearchResults()) }
    var wordsInFolder by remember { mutableStateOf<List<LyricHit>>(emptyList()) }
    LaunchedEffect(ready, lyricsMode) {
        val look = ready.isNotEmpty() && !nav.local
        inFolder = if (look && !lyricsMode) nav.folder.search(ready) else SearchResults()
        wordsInFolder = if (look && lyricsMode) nav.folder.searchLyrics(ready, LYRIC_PAGE).hits else emptyList()
    }
    var lyricLimit by remember(ready) { mutableStateOf(LYRIC_PAGE) }
    LaunchedEffect(ready, lyricsMode, lyricLimit) {
        if (!lyricsMode || ready.isEmpty()) {
            lyricHits = null
            return@LaunchedEffect
        }
        lyricHits = try {
            nav.api.searchLyrics(ready, lyricLimit)
        } catch (_: IOException) {
            failed = true
            null
        }
    }
    LaunchedEffect(Unit) {
        canWish = try {
            nav.api.wishesEnabled()
        } catch (_: IOException) {
            false
        }
    }
    LaunchedEffect(ready, lyricsMode) {
        failed = false
        thinking = false
        if (ready.isEmpty() || lyricsMode) {
            results = null
            return@LaunchedEffect
        }
        val found = try {
            nav.api.search(ready)
        } catch (e: ApiException) {
            failed = true
            return@LaunchedEffect
        } catch (_: IOException) {
            // Away from the server: what's on this phone.
            results = SearchResults(
                tracks = nav.offline.searchPlayable(nav.server, ready).map { it.toTrack() },
            )
            return@LaunchedEffect
        }
        results = found
        if (!found.ask) return@LaunchedEffect
        // Words only the server's AI reader might know: it takes a few
        // seconds, so with a short wait, wait a little longer for typing to stop.
        thinking = true
        try {
            if (waitMs in 1 until ASK_AFTER_MS) delay(ASK_AFTER_MS - waitMs)
            nav.api.ask(ready)?.let { results = found.copy(described = it) }
        } catch (_: IOException) {
            // Keep what was found.
        } finally {
            thinking = false
        }
    }
    Column(Modifier.fillMaxSize()) {
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            singleLine = true,
            placeholder = { Text(t(
                        when {
                            lyricsMode -> "search.lyrics_placeholder"
                            nav.offlineOn -> "off.search"
                            else -> "search.placeholder"
                        },
                    )) },
            leadingIcon = { Icon(Icons.Default.Search, contentDescription = null) },
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { searchNow() }),
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 12.dp, end = 12.dp, top = 12.dp),
        )
        SearchModeChips(lyricsMode) { lyricsMode = it }
        if (waitMs <= 0 && query.isNotBlank() && query.trim() != ready) {
            TextButton(onClick = { searchNow() }, modifier = Modifier.padding(horizontal = 4.dp)) {
                Text(t("search.press_search"))
            }
        }
        if (failed) Note(t("common.no_server"))
        if (lyricsMode) {
            val words = ready
            val got = lyricHits
            when {
                words.isEmpty() -> Note(t("search.lyrics_hint"))
                got == null -> Unit
                got.hits.isEmpty() && wordsInFolder.isEmpty() -> Note(t("search.no_lyric_matches", "query" to words))
                else -> LazyColumn(Modifier.fillMaxSize()) {
                    if (got.hits.isNotEmpty()) item { Heading(t("search.lyric_matches")) }
                    val songs = got.hits.map { it.track }
                    itemsIndexed(got.hits, key = { _, hit -> hit.track.id }) { index, hit ->
                        Column {
                            SongRow(hit.track, nav) { nav.player.play(songs, index) }
                            LyricQuote(hit.line, words, hit.how)
                        }
                    }
                    if (got.more) {
                        item {
                            TextButton(onClick = { lyricLimit += LYRIC_PAGE }, modifier = Modifier.fillMaxWidth()) {
                                Text(t("search.show_more"))
                            }
                        }
                    }
                    if (wordsInFolder.isNotEmpty()) {
                        item { Heading(t("mf.title")) }
                        val here = wordsInFolder.map { it.track }
                        itemsIndexed(wordsInFolder, key = { _, hit -> hit.track.id }) { index, hit ->
                            Column {
                                SongRow(hit.track, nav) { nav.player.play(here, index) }
                                LyricQuote(hit.line, words, hit.how)
                            }
                        }
                    }
                }
            }
            return@Column
        }
        val found = results ?: run {
            LibraryScreen(nav)
            return@Column
        }
        val empty = found.tracks.isEmpty() && found.albums.isEmpty() && found.artists.isEmpty() &&
            found.described?.tracks.isNullOrEmpty() && found.lyrics.isEmpty() && inFolder.isEmpty()
        LazyColumn(Modifier.fillMaxSize()) {
            if (thinking) {
                item {
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                    Note(t("go.thinking"))
                }
            }
            if (empty && !thinking) item { Note(t("go.no_songs")) }
            foundHeads(found, nav)
            songSection(t("library.songs"), found.tracks, nav, saveAs = ready)
            if (found.lyrics.isNotEmpty()) {
                item { Heading(t("search.lyric_matches")) }
                val songs = found.lyrics.map { it.track }
                itemsIndexed(found.lyrics) { index, hit ->
                    Column {
                        SongRow(hit.track, nav) { nav.player.play(songs, index) }
                        LyricQuote(hit.line, ready, hit.how)
                    }
                }
                item {
                    TextButton(onClick = { lyricsMode = true }, modifier = Modifier.padding(horizontal = 8.dp)) {
                        Text(t("search.more_in_lyrics"))
                    }
                }
            }
            found.described?.let { songSection(it.summary.joinToString(", "), it.tracks, nav, saveAs = it.summary.joinToString(" ")) }
            if (!inFolder.isEmpty()) {
                item { Heading(t("mf.title")) }
                foundHeads(inFolder, nav)
                songSection(t("library.songs"), inFolder.tracks, nav, saveAs = ready)
            }
            if (canWish) item { AskForSong(ready, nav) }
        }
    }
}

private fun SearchResults.isEmpty() = artists.isEmpty() && albums.isEmpty() && tracks.isEmpty()

/** The artists and albums a search found. */
@UnstableApi
private fun LazyListScope.foundHeads(found: SearchResults, nav: Nav) {
    if (found.artists.isNotEmpty()) {
        item { Heading(t("library.artists")) }
        items(found.artists) { artist ->
            Row2(
                title = artist.name,
                subtitle = null,
                art = { Art(nav.api.artUrl(artist.artHash), 44.dp, CircleShape) },
                onClick = { nav.push(Screen.Artist(artist.id)) },
                end = { LikeHeart(artist.id, nav.likedArtists, artist.name, nav.api::setArtistLike, nav, "artist") },
            )
        }
    }
    if (found.albums.isNotEmpty()) {
        item { Heading(t("library.albums")) }
        items(found.albums) { AlbumRow(it, nav) }
    }
}

/** "Not in the library?": asks the admin for a song. */
@UnstableApi
@Composable
private fun AskForSong(query: String, nav: Nav) {
    var asking by remember { mutableStateOf(false) }
    var artist by remember { mutableStateOf("") }
    var title by remember { mutableStateOf("") }
    val scope = nav.scope
    TextButton(
        onClick = {
            title = query
            artist = ""
            asking = true
        },
        modifier = Modifier
            .fillMaxWidth()
            .padding(8.dp),
    ) { Text(t("wish.not_here") + " " + t("wish.ask_for_it")) }
    if (asking) {
        AlertDialog(
            onDismissRequest = { asking = false },
            title = { Text(t("wish.title")) },
            text = {
                Column {
                    OutlinedTextField(
                        value = artist,
                        onValueChange = { artist = it.take(200) },
                        label = { Text(t("wish.artist")) },
                        singleLine = true,
                    )
                    OutlinedTextField(
                        value = title,
                        onValueChange = { title = it.take(200) },
                        label = { Text(t("wish.song")) },
                        singleLine = true,
                    )
                }
            },
            confirmButton = {
                TextButton(enabled = artist.isNotBlank() && title.isNotBlank(), onClick = {
                    asking = false
                    scope.launch {
                        nav.message = try {
                            nav.api.addWish(artist.trim(), title.trim())
                            t("wish.asked")
                        } catch (e: IOException) {
                            if (e is ApiException) e.message else t("common.no_server")
                        }
                    }
                }) { Text(t("wish.ask")) }
            },
            dismissButton = { TextButton(onClick = { asking = false }) { Text(t("common.cancel")) } },
        )
    }
}

// ---- Discover: shelves to find something to play ----

/** A shelf: a heading and a row that scrolls sideways. */
private fun LazyListScope.shelf(title: String, content: LazyListScope.() -> Unit) {
    item { Heading(title) }
    item {
        LazyRow(
            contentPadding = PaddingValues(horizontal = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) { content() }
    }
}

@UnstableApi
private fun LazyListScope.discoverItems(d: Discover, nav: Nav) {
    if (d.speedDial.isNotEmpty()) {
        item { Heading(t("discover.speed_dial")) }
        item { SpeedDial(d.speedDial, nav) }
    }
    if (d.genres.isNotEmpty()) {
        item { Heading(t("discover.genres")) }
        item {
            LazyRow(
                contentPadding = PaddingValues(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items(d.genres) { genre -> GenrePill(genre.name, genre.songs) { nav.push(Screen.Genre(genre.name)) } }
            }
        }
    }
    if (d.listenAgain.isNotEmpty()) shelf(t("discover.listen_again")) { items(d.listenAgain) { SongShelfTile(it, nav) } }
    if (d.newAlbums.isNotEmpty()) shelf(t("discover.new_albums")) { items(d.newAlbums) { AlbumShelfTile(it, nav) } }
    if (d.popularSongs.isNotEmpty()) {
        item {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) { Heading(t("discover.quick_picks")) }
                TextButton(onClick = { nav.player.play(d.popularSongs) }, modifier = Modifier.padding(end = 8.dp)) {
                    Text(t("discover.play_all"))
                }
            }
        }
        items(d.popularSongs.take(6)) { song -> SongRow(song, nav) { nav.startRadio(song) } }
    }
    if (d.forgotten.isNotEmpty()) shelf(t("discover.forgotten")) { items(d.forgotten) { SongShelfTile(it, nav) } }
    if (d.mixes.isNotEmpty()) {
        shelf(t("discover.mixes")) {
            items(d.mixes) { mix ->
                Box(Modifier.width(SHELF_TILE)) {
                    Tile(
                        art = { TileArt(nav.api.artUrl(mix.artHash, 256), RoundedCornerShape(16.dp)) },
                        title = t("discover.mix_named", "name" to mix.name),
                        subtitle = null,
                        onClick = { nav.push(if (mix.kind == "artist") Screen.Artist(mix.id) else Screen.Genre(mix.name)) },
                    )
                }
            }
        }
    }
    d.more.forEach { more ->
        val title = when (more.kind) {
            "decade" -> t("discover.decade", "name" to more.name)
            "genre" -> t("discover.genre_more", "name" to more.name)
            "listened" -> t("discover.listened", "name" to more.name)
            else -> t("discover.like_song", "name" to more.name)
        }
        shelf(title) {
            items(more.songs) { SongShelfTile(it, nav) }
            items(more.albums) { AlbumShelfTile(it, nav) }
            items(more.artists) { ArtistShelfTile(it, nav) }
        }
    }
    d.because?.let { because ->
        shelf(t("discover.because", "name" to because.artist.name)) { items(because.similar) { ArtistShelfTile(it, nav) } }
    }
    if (d.explore.isNotEmpty()) shelf(t("discover.explore")) { items(d.explore) { ArtistShelfTile(it, nav) } }
}

/** The shelves' tiles are this wide. */
private val SHELF_TILE = 140.dp

@UnstableApi
@Composable
private fun SongShelfTile(song: Track, nav: Nav) {
    Box(Modifier.width(SHELF_TILE)) {
        Tile(
            art = { TileArt(nav.api.artUrl(song.artHash, 256), RoundedCornerShape(16.dp)) },
            title = song.title,
            subtitle = song.artist,
            onClick = { nav.startRadio(song) },
            corner = {
                if (nav.isBlocked("track", song.id.toString())) {
                    UnblockHeart("track", song.id.toString(), song.title, nav, 20.dp, Modifier.size(34.dp))
                    return@Tile
                }
                val liked = song.id in nav.liked
                IconButton(onClick = { nav.scope.launch { nav.setLiked(song.id, !liked) } }, modifier = Modifier.size(34.dp)) {
                    Icon(
                        if (liked) Icons.Default.Favorite else Icons.Default.FavoriteBorder,
                        contentDescription = if (liked) t("go.unlike_named", "name" to song.title) else t("go.like_named", "name" to song.title),
                        tint = if (liked) MaterialTheme.colorScheme.primary else Color.White,
                        modifier = Modifier.size(18.dp),
                    )
                }
            },
        )
    }
}

@UnstableApi
@Composable
private fun AlbumShelfTile(album: Album, nav: Nav) {
    Box(Modifier.width(SHELF_TILE)) {
        Tile(
            art = { TileArt(nav.api.artUrl(album.artHash, 256), RoundedCornerShape(16.dp)) },
            title = album.title,
            subtitle = listOfNotNull(album.artist, album.year?.toString()).joinToString(" · "),
            onClick = { nav.push(Screen.Album(album.id)) },
            corner = { LikeHeart(album.id, nav.likedAlbums, album.title, nav.api::setAlbumLike, nav, "album") },
        )
    }
}

@UnstableApi
@Composable
private fun ArtistShelfTile(artist: ArtistSummary, nav: Nav) {
    Box(Modifier.width(SHELF_TILE)) {
        Tile(
            art = { TileArt(nav.api.artUrl(artist.artHash, 256), CircleShape) },
            title = artist.name,
            subtitle = "${artist.trackCount} songs",
            onClick = { nav.push(Screen.Artist(artist.id)) },
            corner = { LikeHeart(artist.id, nav.likedArtists, artist.name, nav.api::setArtistLike, nav, "artist") },
        )
    }
}

/** Nine quick starts in a grid, each a cover with its name along the bottom. */
@UnstableApi
@Composable
private fun SpeedDial(items: List<Dial>, nav: Nav) {
    androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = 12.dp)) {
        val side = (this.maxWidth - 16.dp) / 3
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            items.chunked(3).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    row.forEach { item ->
                        val shape = RoundedCornerShape(14.dp)
                        Box(
                            Modifier
                                .size(side)
                                .neon(shape)
                                .clip(shape)
                                .clickable {
                                    nav.push(if (item.kind == "artist") Screen.Artist(item.id) else Screen.Album(item.id))
                                },
                        ) {
                            Art(nav.api.artUrl(item.artHash, 256), side, shape)
                            Text(
                                item.name,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.labelLarge,
                                color = Color.White,
                                modifier = Modifier
                                    .align(Alignment.BottomStart)
                                    .fillMaxWidth()
                                    .background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.75f))))
                                    .padding(start = 8.dp, end = 8.dp, top = 16.dp, bottom = 6.dp),
                            )
                        }
                    }
                }
            }
        }
    }
}

/** A genre as a neon pill that opens its page. */
@Composable
private fun GenrePill(name: String, songs: Long, onClick: () -> Unit) {
    val shape = RoundedCornerShape(999.dp)
    Row(
        Modifier
            .neon(shape)
            .clip(shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(name)
        if (songs > 0) Text("%,d".format(songs), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** An artist's or album's genres, each opening its page. */
@Composable
private fun GenreLinks(genres: String?, nav: Nav) {
    if (nav.offlineOn) return
    val names = genres?.split(",")?.map { it.trim() }?.filter { it.isNotEmpty() }.orEmpty()
    if (names.isEmpty()) return
    FlowRow(Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        names.take(6).forEach { name -> GenrePill(name, 0) { nav.push(Screen.Genre(name)) } }
    }
}
