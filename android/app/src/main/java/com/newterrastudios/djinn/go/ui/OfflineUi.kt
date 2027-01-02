package com.newterrastudios.djinn.go.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.QueueMusic
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.CloudOff
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.media3.common.util.UnstableApi
import com.newterrastudios.djinn.go.DjinnApp
import com.newterrastudios.djinn.go.data.DEADLINE_SOON_MS
import com.newterrastudios.djinn.go.data.Download
import com.newterrastudios.djinn.go.data.FAILED
import com.newterrastudios.djinn.go.data.KEEP_LIKED
import com.newterrastudios.djinn.go.data.KeptList
import com.newterrastudios.djinn.go.data.Offline
import com.newterrastudios.djinn.go.data.OfflineMode
import com.newterrastudios.djinn.go.data.OfflineSong
import com.newterrastudios.djinn.go.data.WAITING
import com.newterrastudios.djinn.go.data.awayDeadline
import com.newterrastudios.djinn.go.data.isFolderId
import com.newterrastudios.djinn.go.i18n.t
import com.newterrastudios.djinn.go.work.DownloadWorker
import kotlinx.coroutines.launch
import java.text.DateFormat
import java.util.Date

/** How many waiting songs the On phone page lists by name. */
private const val WAITING_SHOWN = 50

/** When songs here lock without word from the server, in words; null when they don't or already have. */
@UnstableApi
private fun Nav.deadline(): Long? =
    if (prefs.awayLocked) null else awayDeadline(prefs.lastContact, prefs.keepRules)

@UnstableApi
private fun Nav.deadlineText(at: Long): String = t(
    if (prefs.keepRules.away == "delete") "off.deleted_on" else "off.locks_on",
    "date" to DateFormat.getDateInstance(DateFormat.MEDIUM).format(Date(at)),
)

/** Along the top of every screen in offline mode, with the way out of it. */
@UnstableApi
@Composable
fun OfflineBar(nav: Nav) {
    val now by nav.mode.now.collectAsState()
    // With no server there's nothing to go back online for.
    if (now == Offline.No || now == Offline.LocalOnly) return
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                Icons.Default.CloudOff,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.primary,
                modifier = Modifier.size(18.dp),
            )
            Text(
                t(if (now == Offline.Chosen) "off.on" else "off.on_mobile"),
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.weight(1f).padding(horizontal = 8.dp),
            )
            if (now == Offline.Chosen) {
                TextButton(onClick = { nav.mode.choose(false) }) { Text(t("off.go_online")) }
            } else {
                TextButton(onClick = {
                    nav.stack.clear()
                    nav.tab = Tab.Account
                }) { Text(t("settings.title")) }
            }
        }
        val deadline = nav.deadline()
        if (deadline != null && deadline - System.currentTimeMillis() < DEADLINE_SOON_MS) {
            Text(
                nav.deadlineText(deadline),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.error,
                modifier = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp),
            )
        }
    }
}

/** The same way out on the screens before signing in, where nothing works offline. */
@Composable
fun OfflineNotice(mode: OfflineMode) {
    val now by mode.now.collectAsState()
    if (now == Offline.No) return
    Text(t(if (now == Offline.Chosen) "off.on" else "off.on_mobile"), color = MaterialTheme.colorScheme.primary)
    OutlinedButton(onClick = { if (now == Offline.Chosen) mode.choose(false) else mode.chooseOnMobile(false) }) {
        Text(t(if (now == Offline.Chosen) "off.go_online" else "off.allow_mobile"))
    }
}

/** The switch, on Home and in Settings. */
@UnstableApi
@Composable
fun OfflineSwitch(nav: Nav, note: Boolean) {
    val chosen by nav.mode.chosen.collectAsState()
    if (nav.local || (!nav.canKeepSongs && !chosen)) return
    Toggle(t("off.title"), if (note) t("off.note") else null, chosen) { nav.mode.choose(it) }
}

@UnstableApi
@Composable
fun OfflineSettings(nav: Nav) {
    val onMobile by nav.mode.onMobile.collectAsState()
    if (nav.local || (!nav.canKeepSongs && !onMobile && !nav.offlineOn)) return
    val app = LocalContext.current.applicationContext as DjinnApp
    Heading(t("off.heading"))
    OfflineSwitch(nav, note = true)
    Toggle(t("off.mobile"), t("off.mobile_note"), onMobile) {
        nav.mode.chooseOnMobile(it)
        // Downloads then wait for Wi-Fi as well.
        DownloadWorker.schedule(app)
        DownloadWorker.start(app, afresh = true)
    }
    nav.deadline()?.let { Note(nav.deadlineText(it)) }
}

/** "Keep downloaded" for a playlist or what you like: fetched now, and songs added later too. */
@UnstableApi
@Composable
fun KeepToggle(kind: String, id: Long, name: String, nav: Nav) {
    if (!nav.canKeepSongs || nav.offlineOn || isFolderId(id)) return
    val app = LocalContext.current.applicationContext as DjinnApp
    val keeps by remember { nav.offline.dao.keepsFlow(nav.server) }.collectAsState(emptyList())
    Toggle(t("dl.keep"), t("dl.keep_note"), keeps.any { it.kind == kind && it.id == id }) { on ->
        nav.scope.launch {
            if (on) {
                nav.offline.dao.keep(KeptList(nav.server, kind, id, name))
                nav.prefs.listsChecked = 0
                DownloadWorker.start(app)
            } else {
                nav.offline.dao.stopKeeping(nav.server, kind, id)
            }
        }
    }
}

/** How many songs are on their way. Opens Your music > On phone. */
@UnstableApi
@Composable
fun DownloadStatus(nav: Nav) {
    val waiting by remember { nav.offline.dao.waitingFlow(nav.server) }.collectAsState(0)
    Row(
        Modifier
            .fillMaxWidth()
            .clickable { nav.openOnPhone() }
            .padding(horizontal = 16.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            if (waiting > 0) t("download.waiting", "n" to waiting) else t("go.on_phone"),
            modifier = Modifier.weight(1f),
        )
        TextButton(onClick = { nav.openOnPhone() }) { Text(t("dl.open")) }
    }
}

/** What's being fetched, what couldn't be, and the lists kept downloaded. */
class Downloads(
    val waiting: List<Download>,
    val failed: List<Download>,
    val keeps: List<KeptList>,
    val progress: Map<Long, Float?>,
) {
    val isEmpty get() = waiting.isEmpty() && failed.isEmpty() && keeps.isEmpty()
}

@UnstableApi
@Composable
fun rememberDownloads(nav: Nav): Downloads {
    val dao = nav.offline.dao
    val downloads by remember(nav.server) { dao.downloadsFlow(nav.server) }.collectAsState(emptyList())
    val keeps by remember(nav.server) { dao.keepsFlow(nav.server) }.collectAsState(emptyList())
    val progress by nav.offline.progress.collectAsState()
    return Downloads(
        waiting = downloads.filter { it.state == WAITING }.sortedBy { it.id !in progress },
        failed = downloads.filter { it.state == FAILED },
        keeps = keeps,
        progress = progress,
    )
}

/** How many songs are on the phone, the room they take and what's left. */
@Composable
fun KeptSpace(songs: List<OfflineSong>) {
    val context = LocalContext.current
    Note(
        t(
            "dl.space",
            "songs" to t("count.songs", "n" to songs.size),
            "size" to sizeText(context, songs.sumOf { it.bytes }),
            "free" to sizeText(context, context.filesDir.usableSpace),
        ),
    )
}

/** The downloads at the top of On phone. Each part shows only when there's something in it. */
@UnstableApi
fun LazyListScope.downloadItems(downloads: Downloads, nav: Nav, app: DjinnApp) {
    val dao = nav.offline.dao
    val waiting = downloads.waiting
    val failed = downloads.failed
    val keeps = downloads.keeps
    val progress = downloads.progress
    if (waiting.isNotEmpty()) {
        item {
            Heading(t("download.waiting", "n" to waiting.size))
            if (progress.isEmpty()) {
                Note(
                    t(
                        when {
                            nav.offlineOn -> "dl.waits_online"
                            nav.prefs.wifiOnly -> "dl.waits_wifi"
                            else -> "dl.waits_server"
                        },
                    ),
                )
            }
            TextButton(
                onClick = {
                    nav.scope.launch {
                        dao.clearDownloads(nav.server, WAITING)
                        DownloadWorker.stop(app)
                    }
                },
                modifier = Modifier.padding(horizontal = 8.dp),
            ) { Text(t("dl.stop_all")) }
        }
        items(waiting.take(WAITING_SHOWN), key = { "waiting-${it.id}" }) { song ->
            Column {
                Row2(
                    title = song.title,
                    subtitle = song.artist,
                    art = {},
                    onClick = {},
                    end = {
                        IconButton(onClick = { nav.scope.launch { dao.deleteDownload(nav.server, song.id) } }) {
                            Icon(Icons.Default.Close, t("dl.leave_out", "title" to song.title))
                        }
                    },
                )
                if (song.id in progress) {
                    val done = progress[song.id]
                    val bar = Modifier.fillMaxWidth().padding(horizontal = 20.dp)
                    if (done != null) LinearProgressIndicator(progress = { done }, modifier = bar) else LinearProgressIndicator(bar)
                }
            }
        }
        if (waiting.size > WAITING_SHOWN) item { Note(t("dl.and_more", "n" to waiting.size - WAITING_SHOWN)) }
    }
    if (failed.isNotEmpty()) {
        item {
            Heading(t("dl.failed", "n" to failed.size))
            Row(Modifier.padding(horizontal = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                TextButton(onClick = {
                    nav.scope.launch {
                        dao.retryFailed(nav.server)
                        DownloadWorker.start(app)
                    }
                }) { Text(t("common.try_again")) }
                TextButton(onClick = { nav.scope.launch { dao.clearDownloads(nav.server, FAILED) } }) {
                    Text(t("dl.clear"))
                }
            }
        }
        items(failed, key = { "failed-${it.id}" }) { song ->
            Row2(
                title = song.title,
                subtitle = listOfNotNull(song.artist, t("dl.why_${song.reason ?: "server"}")).joinToString(" · "),
                art = {},
                onClick = {},
                end = {
                    IconButton(onClick = { DownloadWorker.enqueue(app, listOf(nav.offline.trackOf(song))) }) {
                        Icon(Icons.Default.Refresh, t("common.try_again"))
                    }
                },
            )
        }
    }
    if (keeps.isNotEmpty()) {
        item {
            Heading(t("dl.keeping"))
            Note(t("dl.keeping_note"))
        }
        items(keeps, key = { "${it.kind}-${it.id}" }) { list ->
            val liked = list.kind == KEEP_LIKED
            val name = if (liked) t("go.liked") else list.name
            Row2(
                title = name,
                subtitle = null,
                art = { Icon(if (liked) Icons.Default.Favorite else Icons.AutoMirrored.Filled.QueueMusic, null) },
                onClick = { if (!liked) nav.push(Screen.Playlist(list.id)) },
                end = {
                    IconButton(onClick = { nav.scope.launch { dao.stopKeeping(list.server, list.kind, list.id) } }) {
                        Icon(Icons.Default.Close, t("dl.stop_keeping", "name" to name))
                    }
                },
            )
        }
    }
}
