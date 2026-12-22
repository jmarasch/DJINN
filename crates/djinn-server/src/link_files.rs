//! Linked servers, stage 3: playing their songs.
//!
//! The player reads whole files, so a linked server's song is fetched
//! before it plays, into `<db dir>/linked-files/` (`.part` until it's all
//! here). The jukebox asks for the songs coming up (`LinkedFiles::want`)
//! and never waits: a song still on its way lets the next one go first,
//! and when it arrives every room is told (`linked_ready`). These copies
//! are temporary: dropped a few hours after last use, oldest first past a
//! size limit, when the link ends, and at every start.
//!
//! Owner side: `/links/song/{id}` sends a shared song's file as it is, a
//! few at a time per link, paced by the admin's upload limit.

use std::collections::{HashMap, HashSet};
use std::path::{Path as FilePath, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::Response;
use axum::routing::{get, put};
use axum::{Json, Router};
use futures_util::StreamExt;
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;

use crate::auth::AdminUser;
use crate::error::{ApiError, ApiResult};
use crate::jukebox::{LinkedFile, LinkedFiles};
use crate::links::LinkAuth;
use crate::settings;
use crate::state::AppState;

/// The most linked servers may download from this one, in kilobits per
/// second, all of them together; 0 for no limit.
pub const UPLOAD_KBPS: &str = "links_upload_kbps";
/// The lowest limit that can be set (1 Mbit/s), so songs still arrive.
pub const LOWEST_KBPS: i64 = 1_000;

/// Songs fetched at once.
const AT_ONCE: usize = 2;
/// Songs one linked server may fetch from here at once.
const STREAMS_PER_LINK: usize = 3;
/// The biggest song fetched.
const BIGGEST_SONG: u64 = 2 * 1024 * 1024 * 1024;
/// A fetched song not wanted for this long goes.
const KEEP_UNUSED: Duration = Duration::from_secs(3 * 60 * 60);
/// Past this much, the least recently used go first.
const KEEP_MOST: u64 = 4 * 1024 * 1024 * 1024;
/// Songs used this recently are never dropped for space.
const IN_USE: Duration = Duration::from_secs(10 * 60);
/// A wish not repeated for this long is forgotten.
const FORGET_WANTED: Duration = Duration::from_secs(15 * 60);
/// Wait before trying a failed fetch again.
const RETRY_AFTER: Duration = Duration::from_secs(20);
/// Failed fetches in a row before the song is skipped.
const GIVE_UP_AFTER: u32 = 2;
/// Failures are forgotten after this, so a song can be tried again.
const FORGET_FAILURE: Duration = Duration::from_secs(10 * 60);
/// Read from the file and sent at a time.
const CHUNK: usize = 64 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/links/song/{id}", get(song))
        .route("/links/upload", put(put_upload))
}

// --- This side: fetching ---

struct Kept {
    path: PathBuf,
    server_id: String,
    size: u64,
    used: Instant,
}

#[derive(Default)]
struct Inner {
    /// Songs fetched and complete.
    kept: HashMap<i64, Kept>,
    /// Songs to fetch, soonest first, with when they were last wanted.
    wanted: Vec<(i64, Instant)>,
    fetching: HashSet<i64>,
    /// Failed fetches in a row, and when the last one was.
    failures: HashMap<i64, (u32, Instant)>,
}

/// The temporary copies of linked servers' songs.
pub struct LinkFiles {
    dir: PathBuf,
    inner: Mutex<Inner>,
    /// Kept copies (stage 4), by song, and which were played lately.
    copies: Mutex<(HashMap<i64, PathBuf>, HashSet<i64>)>,
    /// Something new is wanted.
    wake: Notify,
    /// A song arrived or failed for good.
    arrived: Notify,
}

impl LinkFiles {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            inner: Mutex::new(Inner::default()),
            copies: Mutex::new((HashMap::new(), HashSet::new())),
            wake: Notify::new(),
            arrived: Notify::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn copies(&self) -> MutexGuard<'_, (HashMap<i64, PathBuf>, HashSet<i64>)> {
        self.copies
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A kept copy of the song, noting it was used.
    fn copy_of(&self, id: i64) -> Option<PathBuf> {
        let mut copies = self.copies();
        let path = copies.0.get(&id).cloned()?;
        copies.1.insert(id);
        Some(path)
    }

    /// Every kept copy, as the database lists them.
    pub fn set_copies(&self, list: HashMap<i64, PathBuf>) {
        self.copies().0 = list;
    }

    pub fn add_copy(&self, id: i64, path: PathBuf) {
        self.copies().0.insert(id, path);
    }

    pub fn drop_copy(&self, id: i64) {
        self.copies().0.remove(&id);
    }

    pub fn has_copy(&self, id: i64) -> bool {
        self.copies().0.contains_key(&id)
    }

    /// Copies played since last asked.
    pub fn take_used_copies(&self) -> Vec<i64> {
        self.copies().1.drain().collect()
    }

    /// The working folder's copy (not a kept one), if fetched.
    pub fn fetched(&self, id: i64) -> Option<PathBuf> {
        self.lock().kept.get(&id).map(|k| k.path.clone())
    }

    /// A linked song's file, kept or fetched, if it's here.
    pub fn ready(&self, id: i64) -> Option<PathBuf> {
        if let Some(copy) = self.copy_of(id) {
            return Some(copy);
        }
        let mut inner = self.lock();
        let kept = inner.kept.get_mut(&id)?;
        kept.used = Instant::now();
        Some(kept.path.clone())
    }

    /// The link ended: its songs' copies go.
    pub fn forget_server(&self, server_id: &str) {
        let gone: Vec<PathBuf> = {
            let mut inner = self.lock();
            let ids: Vec<i64> = inner
                .kept
                .iter()
                .filter(|(_, k)| k.server_id == server_id)
                .map(|(id, _)| *id)
                .collect();
            ids.iter()
                .filter_map(|id| inner.kept.remove(id))
                .map(|k| k.path)
                .collect()
        };
        for path in gone {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Puts `id` among the wanted, unless it's here or given up on.
    fn wish(inner: &mut Inner, id: i64, now: Instant) -> bool {
        if let Some(kept) = inner.kept.get_mut(&id) {
            kept.used = now;
            return false;
        }
        if inner
            .failures
            .get(&id)
            .is_some_and(|(n, _)| *n >= GIVE_UP_AFTER)
        {
            return false;
        }
        match inner.wanted.iter_mut().find(|(w, _)| *w == id) {
            Some(entry) => entry.1 = now,
            None => inner.wanted.push((id, now)),
        }
        true
    }

    /// The next song to fetch, marked as being fetched.
    fn claim(&self) -> Option<i64> {
        self.claim_at(Instant::now())
    }

    fn claim_at(&self, now: Instant) -> Option<i64> {
        let mut inner = self.lock();
        let Inner {
            wanted,
            fetching,
            failures,
            ..
        } = &mut *inner;
        let id = wanted.iter().map(|(id, _)| *id).find(|id| {
            !fetching.contains(id)
                && failures
                    .get(id)
                    .is_none_or(|(_, when)| now.duration_since(*when) >= RETRY_AFTER)
        })?;
        fetching.insert(id);
        Some(id)
    }

    /// A fetch finished. True when the jukeboxes should look again.
    fn finish(&self, id: i64, result: anyhow::Result<(PathBuf, u64, String)>) -> bool {
        let mut inner = self.lock();
        inner.fetching.remove(&id);
        match result {
            Ok((path, size, server_id)) => {
                inner.wanted.retain(|(w, _)| *w != id);
                inner.failures.remove(&id);
                inner.kept.insert(
                    id,
                    Kept {
                        path,
                        server_id,
                        size,
                        used: Instant::now(),
                    },
                );
                true
            }
            Err(e) => {
                let failures = inner.failures.entry(id).or_insert((0, Instant::now()));
                failures.0 += 1;
                failures.1 = Instant::now();
                let given_up = failures.0 >= GIVE_UP_AFTER;
                tracing::debug!(track = id, error = %format!("{e:#}"), "couldn't fetch a linked song");
                if given_up {
                    inner.wanted.retain(|(w, _)| *w != id);
                    tracing::info!(
                        track = id,
                        "a linked song couldn't be fetched; it's skipped"
                    );
                }
                given_up
            }
        }
    }

    /// Drops old wishes, old failures and copies not used lately, then the
    /// least recently used past the size limit.
    fn sweep(&self) {
        self.sweep_at(Instant::now());
    }

    fn sweep_at(&self, now: Instant) {
        let gone: Vec<PathBuf> = {
            let mut inner = self.lock();
            inner
                .wanted
                .retain(|(_, when)| now.duration_since(*when) < FORGET_WANTED);
            inner
                .failures
                .retain(|_, (_, when)| now.duration_since(*when) < FORGET_FAILURE);
            let mut old: Vec<i64> = inner
                .kept
                .iter()
                .filter(|(_, k)| now.duration_since(k.used) >= KEEP_UNUSED)
                .map(|(id, _)| *id)
                .collect();
            let mut total: u64 = inner
                .kept
                .iter()
                .filter(|(id, _)| !old.contains(id))
                .map(|(_, k)| k.size)
                .sum();
            if total > KEEP_MOST {
                let mut by_use: Vec<(&i64, &Kept)> = inner
                    .kept
                    .iter()
                    .filter(|(id, k)| !old.contains(id) && now.duration_since(k.used) >= IN_USE)
                    .collect();
                by_use.sort_by_key(|(_, k)| k.used);
                for (id, k) in by_use {
                    if total <= KEEP_MOST {
                        break;
                    }
                    total = total.saturating_sub(k.size);
                    old.push(*id);
                }
            }
            old.iter()
                .filter_map(|id| inner.kept.remove(id))
                .map(|k| k.path)
                .collect()
        };
        for path in gone {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl LinkedFiles for LinkFiles {
    fn file(&self, track_id: i64) -> LinkedFile {
        if let Some(copy) = self.copy_of(track_id) {
            return LinkedFile::Ready(copy);
        }
        let mut inner = self.lock();
        if let Some(kept) = inner.kept.get_mut(&track_id) {
            kept.used = Instant::now();
            return LinkedFile::Ready(kept.path.clone());
        }
        if !Self::wish(&mut inner, track_id, Instant::now()) {
            return LinkedFile::Failed;
        }
        drop(inner);
        self.wake.notify_one();
        LinkedFile::Coming
    }

    fn want(&self, track_ids: &[i64]) {
        let track_ids: Vec<i64> = track_ids
            .iter()
            .copied()
            .filter(|id| !self.has_copy(*id))
            .collect();
        let mut inner = self.lock();
        let now = Instant::now();
        let mut any = false;
        for &id in &track_ids {
            any |= Self::wish(&mut inner, id, now);
        }
        // Soonest first: these go ahead of older wishes, in this order.
        inner
            .wanted
            .sort_by_key(|(id, _)| track_ids.iter().position(|w| w == id).unwrap_or(usize::MAX));
        drop(inner);
        if any {
            self.wake.notify_one();
        }
    }

    fn broken(&self, track_id: i64) {
        // A kept copy that won't play isn't used again this run.
        self.drop_copy(track_id);
        let kept = self.lock().kept.remove(&track_id);
        if let Some(kept) = kept {
            let _ = std::fs::remove_file(kept.path);
        }
    }
}

/// Clears the folder (copies don't outlive a run) and starts fetching.
pub fn start(state: AppState) {
    let files = Arc::clone(&state.link_files);
    let dir = files.dir.clone();
    tokio::spawn(async move {
        if tokio::fs::try_exists(&dir).await.unwrap_or(false) {
            if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
                tracing::warn!(error = %e, "couldn't clear the linked songs' working folder");
            }
        }
        let fetching = state.clone();
        tokio::spawn(async move { fetch_loop(fetching).await });
        loop {
            files.arrived.notified().await;
            for jukebox in state.all_jukeboxes() {
                if let Err(e) = jukebox.lock().await.linked_ready().await {
                    tracing::warn!(error = %format!("{e:#}"), "couldn't line up a linked song");
                }
            }
        }
    });
}

async fn fetch_loop(state: AppState) {
    let files = Arc::clone(&state.link_files);
    let mut tasks = tokio::task::JoinSet::new();
    let mut tick = tokio::time::interval(Duration::from_secs(10));
    let mut ticks: u32 = 0;
    loop {
        while tasks.len() < AT_ONCE {
            let Some(id) = files.claim() else { break };
            let state = state.clone();
            tasks.spawn(async move { (id, fetch(&state, id).await) });
        }
        tokio::select! {
            () = files.wake.notified() => {}
            Some(done) = tasks.join_next(), if !tasks.is_empty() => {
                if let Ok((id, result)) = done {
                    let fetched = result.as_ref().ok().map(|(path, _, _)| path.clone());
                    if files.finish(id, result) {
                        files.arrived.notify_one();
                    }
                    if let Some(path) = fetched {
                        let state = state.clone();
                        tokio::spawn(async move {
                            crate::link_copies::keep_played(&state, id, &path).await;
                        });
                    }
                }
            }
            _ = tick.tick() => {
                ticks = ticks.wrapping_add(1);
                if ticks.is_multiple_of(6) {
                    files.sweep();
                }
            }
        }
    }
}

/// Fetches one linked song into the working folder.
pub(crate) async fn fetch(state: &AppState, id: i64) -> anyhow::Result<(PathBuf, u64, String)> {
    let source = state
        .store
        .linked_source(id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("not a linked song"))?;
    let link = state
        .store
        .link_by_server(&source.server_id)
        .await?
        .filter(|l| l.status == "linked")
        .ok_or_else(|| anyhow::anyhow!("not linked"))?;
    let response = crate::links::signed_download(
        state,
        &link,
        &format!("/api/links/song/{}", source.their_id),
    )
    .await?;
    let expected = response.content_length();
    if expected.is_some_and(|n| n > BIGGEST_SONG) {
        anyhow::bail!("too big");
    }
    let dir = state.link_files.dir.clone();
    tokio::fs::create_dir_all(&dir).await?;
    let path = dir.join(format!("{id}.{}", source.ext));
    let part = dir.join(format!("{id}.{}.part", source.ext));
    let written = write_body(response, &part, expected).await;
    match written {
        Ok(size) => {
            tokio::fs::rename(&part, &path).await?;
            Ok((path, size, source.server_id))
        }
        Err(e) => {
            let _ = tokio::fs::remove_file(&part).await;
            Err(e)
        }
    }
}

async fn write_body(
    response: reqwest::Response,
    part: &FilePath,
    expected: Option<u64>,
) -> anyhow::Result<u64> {
    let mut file = tokio::fs::File::create(part).await?;
    let mut body = response.bytes_stream();
    let mut size: u64 = 0;
    while let Some(chunk) = body.next().await {
        let chunk = chunk?;
        size += chunk.len() as u64;
        if size > BIGGEST_SONG {
            anyhow::bail!("too big");
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    if expected.is_some_and(|n| n != size) {
        anyhow::bail!("cut short");
    }
    if size == 0 {
        anyhow::bail!("empty");
    }
    Ok(size)
}

/// How long a phone waits for a linked song to be fetched before it plays.
const PHONE_WAIT: Duration = Duration::from_secs(45);

/// A song's file to send to a phone or app: the library's own, or a linked
/// server's (kept, fetched, or fetched now, waiting a little for it).
pub async fn song_file(state: &AppState, id: i64) -> anyhow::Result<Option<PathBuf>> {
    if let Some(path) = state.store.track_path(id).await? {
        return Ok(Some(PathBuf::from(path)));
    }
    if state.store.linked_among(&[id]).await?.is_empty() {
        return Ok(None);
    }
    let files = &state.link_files;
    let deadline = Instant::now() + PHONE_WAIT;
    loop {
        match files.file(id) {
            LinkedFile::Ready(path) => return Ok(Some(path)),
            LinkedFile::Failed => return Ok(None),
            LinkedFile::Coming if Instant::now() >= deadline => return Ok(None),
            LinkedFile::Coming => tokio::time::sleep(Duration::from_millis(250)).await,
        }
    }
}

/// Files for songs: the library's own, and linked songs already fetched.
pub async fn song_paths(state: &AppState, ids: &[i64]) -> anyhow::Result<HashMap<i64, PathBuf>> {
    let mut paths: HashMap<i64, PathBuf> = state
        .store
        .track_paths(ids)
        .await?
        .into_iter()
        .map(|(id, path)| (id, PathBuf::from(path)))
        .collect();
    for &id in ids {
        if let std::collections::hash_map::Entry::Vacant(entry) = paths.entry(id) {
            if let Some(path) = state.link_files.ready(id) {
                entry.insert(path);
            }
        }
    }
    Ok(paths)
}

// --- Owner side: sending ---

/// Songs being sent, per link.
static STREAMS: LazyLock<Mutex<HashMap<i64, usize>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// One song being sent; counted until dropped.
struct Sending(i64);

impl Sending {
    fn take(link: i64) -> Option<Self> {
        let mut streams = STREAMS.lock().ok()?;
        let count = streams.entry(link).or_insert(0);
        if *count >= STREAMS_PER_LINK {
            return None;
        }
        *count += 1;
        Some(Self(link))
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        if let Ok(mut streams) = STREAMS.lock() {
            if let Some(count) = streams.get_mut(&self.0) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    streams.remove(&self.0);
                }
            }
        }
    }
}

/// When the upload limit lets the next bytes go, across every link.
static NEXT_FREE: LazyLock<Mutex<Option<Instant>>> = LazyLock::new(|| Mutex::new(None));

/// How long `bytes` must wait under a limit of `rate` bytes a second, given
/// when the line is next free; moves that on.
fn turn(next_free: &mut Option<Instant>, now: Instant, bytes: usize, rate: u64) -> Instant {
    let start = next_free.filter(|t| *t > now).unwrap_or(now);
    let takes = Duration::from_secs_f64(bytes as f64 / rate.max(1) as f64);
    *next_free = Some(start + takes);
    start
}

async fn pace(bytes: usize, rate: u64) {
    let start = match NEXT_FREE.lock() {
        Ok(mut next) => turn(&mut next, Instant::now(), bytes, rate),
        Err(_) => return,
    };
    tokio::time::sleep_until(start.into()).await;
}

/// A shared song's file for a linked server, as it is.
async fn song(
    State(state): State<AppState>,
    LinkAuth(link): LinkAuth,
    Path(id): Path<i64>,
) -> ApiResult<Response> {
    if link.status != "linked" {
        return Err(ApiError::conflict("not linked yet"));
    }
    let folders = crate::link_catalog::shared_folders(&state, &link).await?;
    let folders = serde_json::to_string(&folders).map_err(anyhow::Error::from)?;
    let path = state
        .store
        .shared_song_path(&folders, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let sending = Sending::take(link.id)
        .ok_or_else(|| ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too many songs at once"))?;
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|_| ApiError::not_found())?;
    let size = file.metadata().await?.len();
    let kbps = settings::number(&state.store, UPLOAD_KBPS, 0).await?;
    let rate = u64::try_from(kbps)
        .ok()
        .filter(|&k| k > 0)
        .map(|k| k * 1000 / 8);
    let body = futures_util::stream::unfold(Some((file, sending)), move |held| async move {
        let (mut file, sending) = held?;
        let mut buf = vec![0u8; CHUNK];
        match file.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                if let Some(rate) = rate {
                    pace(n, rate).await;
                }
                Some((Ok(Bytes::from(buf)), Some((file, sending))))
            }
            Err(e) => Some((Err(e), None)),
        }
    });
    Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, size)
        .body(Body::from_stream(body))
        .map_err(|e| ApiError::from(anyhow::Error::from(e)))
}

#[derive(Deserialize)]
struct UploadLimit {
    /// Kilobits a second; 0 for no limit.
    kbps: i64,
}

async fn put_upload(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<UploadLimit>,
) -> ApiResult<StatusCode> {
    if body.kbps != 0 && !(LOWEST_KBPS..=10_000_000).contains(&body.kbps) {
        return Err(ApiError::bad_request(
            "the upload limit must be off or at least 1 Mbit/s",
        ));
    }
    state
        .store
        .set_setting(UPLOAD_KBPS, &body.kbps.to_string())
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_upload_limit_spaces_sends_across_every_stream() {
        let now = Instant::now();
        let mut next = None;
        // 1000 bytes a second: each 500 bytes waits for the one before.
        assert_eq!(turn(&mut next, now, 500, 1000), now);
        assert_eq!(
            turn(&mut next, now, 500, 1000),
            now + Duration::from_millis(500)
        );
        assert_eq!(
            turn(&mut next, now, 500, 1000),
            now + Duration::from_secs(1)
        );
        // After a quiet spell the line is free at once.
        let later = now + Duration::from_secs(5);
        assert_eq!(turn(&mut next, later, 500, 1000), later);
    }

    /// A working folder of its own per test.
    struct Dir(PathBuf);

    impl Dir {
        fn path(&self) -> &FilePath {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn files() -> (LinkFiles, Dir) {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("djinn-link-files-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        (LinkFiles::new(dir.join("linked-files")), Dir(dir))
    }

    #[test]
    fn wanted_songs_are_fetched_soonest_first() {
        let (files, _dir) = files();
        files.want(&[3, 4]);
        files.want(&[5, 3]);
        assert_eq!(files.claim(), Some(5));
        assert_eq!(files.claim(), Some(3));
        assert_eq!(files.claim(), Some(4));
        assert_eq!(files.claim(), None);
    }

    #[test]
    fn a_song_is_skipped_after_failing_twice() {
        let (files, dir) = files();
        assert_eq!(files.file(7), LinkedFile::Coming);
        assert_eq!(files.claim(), Some(7));
        assert!(!files.finish(7, Err(anyhow::anyhow!("away"))));
        // Not again straight away.
        assert_eq!(files.claim(), None);
        assert_eq!(files.file(7), LinkedFile::Coming);
        assert_eq!(files.claim_at(Instant::now() + RETRY_AFTER), Some(7));
        assert!(files.finish(7, Err(anyhow::anyhow!("away"))));
        assert_eq!(files.file(7), LinkedFile::Failed);

        // One that arrives is played from its file.
        let path = dir.path().join("8.flac");
        std::fs::write(&path, b"x").unwrap();
        files.want(&[8]);
        assert_eq!(files.claim(), Some(8));
        assert!(files.finish(8, Ok((path.clone(), 1, "s".into()))));
        assert_eq!(files.file(8), LinkedFile::Ready(path.clone()));
        files.forget_server("s");
        assert!(!path.exists());
        assert_eq!(files.file(8), LinkedFile::Coming);
    }

    #[test]
    fn old_copies_go_and_recent_ones_stay() {
        let (files, dir) = files();
        let old = dir.path().join("1.mp3");
        let new = dir.path().join("2.mp3");
        std::fs::write(&old, b"x").unwrap();
        std::fs::write(&new, b"x").unwrap();
        files.finish(1, Ok((old.clone(), 1, "s".into())));
        files.finish(2, Ok((new.clone(), 1, "s".into())));
        files.lock().kept.get_mut(&2).unwrap().used = Instant::now() + KEEP_UNUSED;
        files.sweep_at(Instant::now() + KEEP_UNUSED);
        assert!(!old.exists());
        assert!(new.exists());
        assert_eq!(files.ready(2), Some(new));
    }
}
