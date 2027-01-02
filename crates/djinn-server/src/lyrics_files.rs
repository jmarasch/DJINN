//! Fixing lyrics in the music files. Two ways in, both on Library Problems:
//! a report from a DJINN that checked lyrics by listening (`lyrics_verify`),
//! whose wrong lyrics come out of the tags, the `.lrc` and the database; and
//! making lyrics tags and `.lrc` files agree (take tags out, put `.lrc`
//! files in, or both in one pass). One job at a time. Each is looked at
//! first (`preview`), and what's written is undone from the editor's history.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use djinn_library::lyrics as found;
use djinn_library::lyrics_check::same_words;
use djinn_library::write::{self, LyricsItem};
use djinn_store::{words_key, KeptLyrics, NewFileEdit, SaidLyrics};
use serde::{Deserialize, Serialize};

use crate::auth::{AdminUser, Device};
use crate::error::{ApiError, ApiResult};
use crate::lyrics_verify::{Report, ReportSong, REPORT};
use crate::protected::{audit, Elevated};
use crate::state::AppState;

/// The largest report taken, and its largest list once unpacked.
const MAX_UPLOAD: usize = 200 * 1024 * 1024;
const MAX_LIST: u64 = 500 * 1024 * 1024;
/// Songs done between two looks at the stop button.
const AT_ONCE: usize = 40;
/// Files read at once while only looking.
const READERS: usize = 4;
/// Songs listed on the page.
const MAX_ROWS: usize = 2_000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/lyrics/files", get(status).delete(stop))
        .route("/lyrics/files/tags", post(start_tags))
        .route(
            "/lyrics/files/report",
            post(load_report)
                .delete(drop_report)
                .layer(DefaultBodyLimit::max(MAX_UPLOAD)),
        )
        .route("/lyrics/files/report/apply", post(apply_report))
}

#[derive(Default)]
pub struct Job {
    running: AtomicBool,
    stop: AtomicBool,
    view: Mutex<View>,
    /// The report loaded, and the songs here it means.
    report: Mutex<Option<Vec<Matched>>>,
}

/// What to do with lyrics tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// A report's wrong lyrics.
    Report,
    /// Take every lyrics tag out.
    Strip,
    /// Put each `.lrc` into its song's tags.
    Fill,
    /// Both: a good `.lrc` goes in, any other lyrics tag comes out.
    Match,
}

/// How a run is going, or went.
#[derive(Clone, Default, Serialize)]
struct View {
    running: bool,
    what: Option<What>,
    /// It only looked; nothing was written.
    preview: bool,
    total: usize,
    done: usize,
    #[serde(flatten)]
    counts: Counts,
    /// The songs a report would change.
    rows: Vec<Row>,
    /// What the report loaded says; None with no report.
    report: Option<ReportInfo>,
    stopped: bool,
    error: Option<String>,
    finished_at: Option<i64>,
    /// The editor history batch that undoes the run.
    batch: Option<i64>,
}

#[derive(Clone, Copy, Default, Serialize)]
struct Counts {
    /// Song files changed (or that would be).
    tags_out: usize,
    tags_in: usize,
    /// `.lrc` files written from tags, and removed.
    lrc_saved: usize,
    lrc_out: usize,
    /// Songs whose lyrics came out of DJINN's own list.
    database: usize,
    /// Nothing to do.
    same: usize,
    /// Left because the lyrics are known to be wrong, or not known right.
    left_wrong: usize,
    left_unchecked: usize,
    /// In folders DJINN may not change.
    view_only: usize,
    failed: usize,
}

impl Counts {
    fn add(&mut self, o: Counts) {
        self.tags_out += o.tags_out;
        self.tags_in += o.tags_in;
        self.lrc_saved += o.lrc_saved;
        self.lrc_out += o.lrc_out;
        self.database += o.database;
        self.same += o.same;
        self.left_wrong += o.left_wrong;
        self.left_unchecked += o.left_unchecked;
        self.view_only += o.view_only;
        self.failed += o.failed;
    }
}

#[derive(Clone, Default, Serialize)]
struct ReportInfo {
    made_at: i64,
    wrong: usize,
    right: usize,
    /// Wrong songs this library doesn't have.
    not_here: usize,
    /// Wrong songs whose lyrics here are others by now.
    changed: usize,
}

/// A song the report would change.
#[derive(Clone, Serialize)]
struct Row {
    track_id: i64,
    title: String,
    artist: Option<String>,
    file: String,
    /// How the wrong lyrics begin.
    start: String,
    by_hand: bool,
    tag: bool,
    lrc: bool,
    database: bool,
    view_only: bool,
}

async fn status(_: AdminUser, State(state): State<AppState>) -> Json<View> {
    let view = state.scan.lyrics_files.view.lock();
    Json(view.map(|v| v.clone()).unwrap_or_default())
}

async fn stop(_: AdminUser, State(state): State<AppState>) -> StatusCode {
    state.scan.lyrics_files.stop.store(true, Ordering::Release);
    StatusCode::NO_CONTENT
}

fn edit_view(state: &AppState, change: impl FnOnce(&mut View)) {
    if let Ok(mut view) = state.scan.lyrics_files.view.lock() {
        change(&mut view);
    }
}

/// Runs `work` in the background as the one job. The report's summary stays
/// on the page through other runs.
fn run<F, Fut>(state: &AppState, what: What, preview: bool, work: F) -> ApiResult<()>
where
    F: FnOnce(AppState) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = anyhow::Result<()>> + Send,
{
    let job = &state.scan.lyrics_files;
    if job.running.swap(true, Ordering::AcqRel) {
        return Err(ApiError::conflict("lyrics in files are being worked on"));
    }
    job.stop.store(false, Ordering::Release);
    edit_view(state, |v| {
        *v = View {
            running: true,
            what: Some(what),
            preview,
            report: v.report.take(),
            ..View::default()
        };
    });
    let state = state.clone();
    tokio::spawn(async move {
        let result = work(state.clone()).await;
        let job = &state.scan.lyrics_files;
        let stopped = job.stop.load(Ordering::Acquire);
        edit_view(&state, |v| {
            v.running = false;
            v.stopped = stopped;
            v.finished_at = Some(crate::logs::now_ms());
            if let Err(e) = &result {
                v.error = Some(format!("{e:#}"));
            }
        });
        if let Err(e) = result {
            tracing::warn!(error = %format!("{e:#}"), "fixing lyrics in files stopped");
        }
        job.running.store(false, Ordering::Release);
        *state.problem_counts.lock().await = None;
        if !preview {
            crate::lyrics::start(&state);
        }
    });
    Ok(())
}

fn stopping(state: &AppState) -> bool {
    state.scan.lyrics_files.stop.load(Ordering::Acquire) || *state.shutdown.borrow()
}

// --- One file ---

/// A `.lrc` file's text. Not UTF-8 or UTF-16: an error, since guessing would
/// put broken letters in the tags.
fn lrc_text(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let wide = |big: bool| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| {
                if big {
                    u16::from_be_bytes(*b)
                } else {
                    u16::from_le_bytes(*b)
                }
            })
            .collect();
        String::from_utf16(&units).map_err(|e| e.to_string())
    };
    let text = match bytes.get(..2) {
        Some([0xff, 0xfe]) => wide(false)?,
        Some([0xfe, 0xff]) => wide(true)?,
        _ => String::from_utf8(bytes).map_err(|_| "the .lrc file isn't Unicode text")?,
    };
    Ok(tidy(&text))
}

/// Text as it's compared and written: no byte order mark, plain line ends.
fn tidy(text: &str) -> String {
    text.trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .trim()
        .to_owned()
}

/// What a song's files say now.
struct Now {
    items: Vec<LyricsItem>,
    lrc_path: Option<PathBuf>,
    lrc: Option<String>,
}

impl Now {
    fn read(file: &Path) -> Result<Now, String> {
        let lrc_path = found::sidecar(file);
        Ok(Now {
            items: write::lyrics_items(file)?,
            lrc: lrc_path.as_deref().map(lrc_text).transpose()?,
            lrc_path,
        })
    }
}

/// What to change in a song's files. None leaves a side as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Change {
    /// The lyrics tags: these items and no others.
    items: Option<Vec<LyricsItem>>,
    /// The `.lrc`: this text, or (Some(None)) no file.
    lrc: Option<Option<String>>,
}

impl Change {
    fn is_none(&self) -> bool {
        self.items.is_none() && self.lrc.is_none()
    }
}

/// What a lyrics change's undo needs (`editor_api`'s "lyrics" kind reads it).
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Before {
    /// The lyrics tags, when they were changed.
    #[serde(default)]
    pub items: Option<Vec<LyricsItem>>,
    /// The `.lrc`'s place, when it was written or removed.
    #[serde(default)]
    pub lrc: Option<String>,
    /// Where the `.lrc` that was there is kept.
    #[serde(default)]
    pub lrc_saved: Option<String>,
    /// DJINN's own lyrics for the song, when they were removed as wrong.
    #[serde(default)]
    pub database: Option<KeptLyrics>,
    /// Words were noted as not the song's.
    #[serde(default)]
    pub wrong: bool,
}

impl Before {
    /// The song's files were changed, not only DJINN's own lyrics.
    pub(crate) fn in_files(&self) -> bool {
        self.items.is_some() || self.lrc.is_some()
    }
}

/// Makes a change and gives what undoes it. The `.lrc` is kept first and
/// written last, so a failed tag write leaves it alone.
fn make(file: &Path, now: &Now, change: &Change, kept: &Path) -> Result<Before, String> {
    let mut before = Before::default();
    let lrc = now
        .lrc_path
        .clone()
        .unwrap_or_else(|| file.with_extension("lrc"));
    if change.lrc.is_some() {
        before.lrc = Some(lrc.to_string_lossy().into_owned());
        if now.lrc_path.is_some() {
            if let Some(folder) = kept.parent() {
                std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
            }
            std::fs::copy(&lrc, kept).map_err(|e| e.to_string())?;
            before.lrc_saved = Some(kept.to_string_lossy().into_owned());
        }
    }
    if let Some(items) = &change.items {
        match items.as_slice() {
            [] => write::replace_lyrics(file, None).map(|_| ())?,
            [one] => write::replace_lyrics(file, Some(&one.text)).map(|_| ())?,
            many => write::restore_lyrics(file, many)?,
        }
        before.items = Some(now.items.clone());
    }
    match &change.lrc {
        Some(Some(text)) => std::fs::write(&lrc, format!("{text}\n")).map_err(|e| e.to_string())?,
        Some(None) if now.lrc_path.is_some() => {
            std::fs::remove_file(&lrc).map_err(|e| e.to_string())?;
        }
        _ => {}
    }
    Ok(before)
}

/// Undoes one song's change: its files, then DJINN's own lyrics for it.
pub(crate) async fn undo_one(
    state: &AppState,
    track_id: Option<i64>,
    path: &str,
    before: Before,
) -> Result<(), String> {
    let file = PathBuf::from(path);
    let (before, lrc_mtime, fresh) = tokio::task::spawn_blocking(move || {
        undo_files(&file, &before)?;
        Ok::<_, String>((before, crate::lyrics::lrc_mtime(&file), found::local(&file)))
    })
    .await
    .map_err(|e| e.to_string())??;
    let Some(id) = track_id else { return Ok(()) };
    let back = async {
        if before.wrong {
            state
                .store
                .bring_back_lyrics(id, before.database.as_ref())
                .await?;
        }
        let source = match state.store.lyrics(id).await? {
            Some(l) => l.source,
            None => "none".into(),
        };
        if matches!(source.as_str(), "file" | "lrc" | "none") {
            let (_, mtime) = crate::editor_api::stat(Path::new(path)).unwrap_or((0, 0));
            crate::lyrics::store_found(&state.store, id, mtime, fresh.as_ref()).await?;
        }
        state.store.save_lrc_seen(&[(id, lrc_mtime)], false).await?;
        anyhow::Ok(())
    };
    back.await.map_err(|e| format!("{e:#}"))
}

/// Undoes [`make`]'s part in the files.
fn undo_files(file: &Path, before: &Before) -> Result<(), String> {
    if let Some(items) = &before.items {
        write::restore_lyrics(file, items)?;
    }
    if let Some(lrc) = before.lrc.as_deref().map(Path::new) {
        match &before.lrc_saved {
            Some(saved) => {
                std::fs::copy(saved, lrc).map_err(|e| e.to_string())?;
                let _ = std::fs::remove_file(saved);
            }
            None if lrc.is_file() => std::fs::remove_file(lrc).map_err(|e| e.to_string())?,
            None => {}
        }
    }
    Ok(())
}

/// Writes down a song's change, and has the library agree with its files.
/// `source`: where DJINN's lyrics for it come from now.
async fn note_change(
    state: &AppState,
    batch: i64,
    user_id: i64,
    song: (i64, &str),
    before: &Before,
    source: &str,
) -> anyhow::Result<()> {
    let (id, path) = song;
    let owned = PathBuf::from(path);
    let (at, lrc_mtime, fresh) = tokio::task::spawn_blocking(move || {
        (
            crate::editor_api::stat(&owned),
            crate::lyrics::lrc_mtime(&owned),
            found::local(&owned),
        )
    })
    .await?;
    let (size, mtime) = at.unwrap_or((0, 0));
    state
        .store
        .record_file_edit(&NewFileEdit {
            batch,
            track_id: Some(id),
            path,
            kind: "lyrics",
            before: &serde_json::to_string(before)?,
            after: "{}",
            size,
            mtime,
            made_by: Some(user_id),
        })
        .await?;
    if before.items.is_some() {
        state.store.note_retagged(id, size, mtime).await?;
    }
    // Lyrics from LRCLIB, an import or typed by hand aren't the file's.
    if matches!(source, "file" | "lrc" | "none") {
        crate::lyrics::store_found(&state.store, id, mtime, fresh.as_ref()).await?;
    }
    state.store.save_lrc_seen(&[(id, lrc_mtime)], false).await?;
    Ok(())
}

// --- Tags and .lrc files ---

#[derive(Clone, Deserialize)]
struct TagsAsk {
    what: What,
    /// Only look, and count.
    #[serde(default)]
    preview: bool,
    /// Lyrics only a tag has are saved as a `.lrc` before the tag goes.
    #[serde(default = "yes")]
    keep: bool,
    /// Only lyrics known to be right go into tags.
    #[serde(default)]
    right_only: bool,
    /// Only songs in this folder (inside a library folder); empty for all.
    #[serde(default)]
    folder: String,
}

fn yes() -> bool {
    true
}

/// What's known of some words for a song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    Right,
    Wrong,
    Unknown,
}

/// What's known of a song's lyrics: the verdict on the ones DJINN has, and
/// words known to be wrong.
#[derive(Default)]
struct Known {
    had: Option<(String, Said)>,
    wrong: HashSet<String>,
}

impl Known {
    fn of(&self, text: &str) -> Said {
        let Some(key) = words_key(text) else {
            return Said::Unknown;
        };
        if self.wrong.contains(&key) {
            return Said::Wrong;
        }
        match &self.had {
            Some((had, said)) if *had == key => *said,
            _ => Said::Unknown,
        }
    }
}

fn known(rows: Vec<SaidLyrics>, wrong: Vec<(i64, String)>) -> HashMap<i64, (Known, String)> {
    let mut out: HashMap<i64, (Known, String)> = HashMap::new();
    for row in rows {
        let said = match row.said.as_deref() {
            Some("right") => Said::Right,
            Some("wrong") => Said::Wrong,
            _ => Said::Unknown,
        };
        let key = row.plain.or(row.synced).as_deref().and_then(words_key);
        let entry = out.entry(row.track_id).or_default();
        entry.0.had = key.map(|k| (k, said));
        entry.1 = row.source;
    }
    for (id, words) in wrong {
        out.entry(id).or_default().0.wrong.insert(words);
    }
    out
}

/// The song's words in a text, with any junk taken out.
fn words_in(text: &str) -> Option<String> {
    found::clean_junk(text).kept.map(|t| tidy(&t))
}

fn unsync(text: String) -> LyricsItem {
    LyricsItem {
        key: "unsync".into(),
        text,
    }
}

/// What a song's files need for `ask`, and how that's counted.
fn plan(ask: &TagsAsk, now: &Now, known: &Known) -> (Change, Counts) {
    let mut counts = Counts::default();
    let mut change = Change::default();
    let lrc = now.lrc.as_deref().and_then(words_in);
    // The tag's timed text before its plain one, as DJINN reads them.
    let mut tags: Vec<String> = now.items.iter().filter_map(|i| words_in(&i.text)).collect();
    tags.sort_by_key(|t| !found::is_timed(t));
    let tag = tags.into_iter().next();
    let good = |text: &str| match known.of(text) {
        Said::Wrong => false,
        Said::Right => true,
        Said::Unknown => !ask.right_only,
    };

    // The words the tag should hold in the end; None for no tag.
    let wanted: Option<String> = match ask.what {
        What::Strip | What::Report => None,
        What::Fill | What::Match => match &lrc {
            Some(text) if good(text) => Some(text.clone()),
            Some(text) => {
                if known.of(text) == Said::Wrong {
                    counts.left_wrong = 1;
                } else {
                    counts.left_unchecked = 1;
                }
                None
            }
            None => tag.clone().filter(|t| good(t)),
        },
    };
    // Words only the tag has are saved beside the song before they go.
    if ask.what != What::Fill && ask.keep && now.lrc.is_none() {
        if let Some(text) = tag.filter(|t| known.of(t) != Said::Wrong) {
            change.lrc = Some(Some(text));
            counts.lrc_saved = 1;
        }
    }
    match wanted {
        Some(text) => {
            let there = now.items.len() == 1 && tidy(&now.items[0].text) == text;
            if !there && (ask.what == What::Match || lrc.is_some()) {
                change.items = Some(vec![unsync(text)]);
                counts.tags_in = 1;
            }
        }
        None if ask.what != What::Fill && !now.items.is_empty() => {
            change.items = Some(Vec::new());
            counts.tags_out = 1;
        }
        None => {}
    }
    if change.is_none() && counts.left_wrong + counts.left_unchecked == 0 {
        counts.same = 1;
    }
    (change, counts)
}

/// Whether a song is in the folder asked for, by its place in the library
/// folder it's in.
fn in_folder(roots: &[PathBuf], path: &str, folder: &str) -> bool {
    let folder = folder.trim().replace('\\', "/");
    let folder = folder.trim_matches('/');
    if folder.is_empty() {
        return true;
    }
    let path = Path::new(path);
    roots.iter().any(|root| {
        path.strip_prefix(root).is_ok_and(|inside| {
            inside.starts_with(folder)
                || root
                    .file_name()
                    .is_some_and(|name| Path::new(name).join(inside).starts_with(folder))
        })
    })
}

async fn start_tags(
    Elevated(admin): Elevated,
    device: Device,
    State(state): State<AppState>,
    Json(ask): Json<TagsAsk>,
) -> ApiResult<StatusCode> {
    if ask.what == What::Report {
        return Err(ApiError::bad_request("strip, fill or match"));
    }
    let detail = format!(
        "{:?}{}{}",
        ask.what,
        if ask.folder.trim().is_empty() {
            ""
        } else {
            " in "
        },
        ask.folder.trim()
    );
    let (what, preview, user_id) = (ask.what, ask.preview, admin.id);
    run(&state, what, preview, move |state| async move {
        tags_job(&state, ask, user_id).await
    })?;
    if !preview {
        audit(&state, &admin, device.ip.as_deref(), "lyrics_tags", &detail).await;
    }
    Ok(StatusCode::ACCEPTED)
}

async fn tags_job(state: &AppState, ask: TagsAsk, user_id: i64) -> anyhow::Result<()> {
    let roots = crate::folders::library_roots(state).await?;
    let editable = crate::editable::editable_roots(state).await?;
    let songs: Vec<(i64, String)> = state
        .store
        .present_move_files()
        .await?
        .into_iter()
        .filter(|s| in_folder(&roots, &s.path, &ask.folder))
        .map(|s| (s.id, s.path))
        .collect();
    edit_view(state, |v| v.total = songs.len());
    let batch = state.store.next_file_batch().await?;
    let undo = crate::editor_api::undo_dir(state).join(batch.to_string());
    for chunk in songs.chunks(AT_ONCE * if ask.preview { READERS } else { 1 }) {
        if stopping(state) {
            break;
        }
        let ids: Vec<i64> = chunk.iter().map(|(id, _)| *id).collect();
        let known = known(
            state.store.said_of_lyrics(&ids).await?,
            state.store.wrong_words(&ids).await?,
        );
        let mut counts = Counts::default();
        let (allowed, view_only): (Vec<_>, Vec<_>) = chunk
            .iter()
            .cloned()
            .partition(|(_, path)| crate::editable::really_inside(Path::new(path), &editable));
        counts.view_only = view_only.len();
        let (work_ask, undo) = (ask.clone(), undo.clone());
        let results = tokio::task::spawn_blocking(move || {
            let nothing = (Known::default(), String::new());
            let one = |(id, path): &(i64, String)| {
                let file = Path::new(path);
                let (known, source) = known.get(id).unwrap_or(&nothing);
                let done = Now::read(file).and_then(|now| {
                    let (change, counts) = plan(&work_ask, &now, known);
                    let before = if change.is_none() || work_ask.preview {
                        None
                    } else {
                        Some(make(file, &now, &change, &undo.join(format!("{id}.lrc")))?)
                    };
                    Ok((counts, before))
                });
                (*id, path.clone(), source.clone(), done)
            };
            // Looking reads a few files at once; writing goes one by one.
            let part = if work_ask.preview {
                allowed.len().div_ceil(READERS).max(1)
            } else {
                allowed.len().max(1)
            };
            std::thread::scope(|scope| {
                let handles: Vec<_> = allowed
                    .chunks(part)
                    .map(|songs| scope.spawn(move || songs.iter().map(one).collect::<Vec<_>>()))
                    .collect();
                handles
                    .into_iter()
                    .flat_map(|h| h.join().unwrap_or_default())
                    .collect::<Vec<_>>()
            })
        })
        .await?;
        let mut wrote = false;
        for (id, path, source, done) in results {
            match done {
                Ok((did, before)) => {
                    counts.add(did);
                    if let Some(before) = before {
                        let song = (id, path.as_str());
                        note_change(state, batch, user_id, song, &before, &source).await?;
                        wrote = true;
                    }
                }
                Err(e) => {
                    counts.failed += 1;
                    tracing::info!("couldn't change the lyrics in {path}: {e}");
                }
            }
        }
        edit_view(state, |v| {
            v.done += chunk.len();
            v.counts.add(counts);
            if wrote {
                v.batch = Some(batch);
            }
        });
    }
    Ok(())
}

// --- A report ---

/// A song here whose lyrics a report calls wrong or right.
#[derive(Clone)]
struct Matched {
    track_id: i64,
    path: String,
    said: ReportSong,
}

fn read_report(bytes: &[u8]) -> Result<Report, String> {
    let list = if bytes.starts_with(b"PK") {
        let mut zip =
            zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
        let file = zip.by_name("djinn-report.json").map_err(|_| {
            "this zip has no DJINN report in it; it may be from an older DJINN, which has to make it again"
        })?;
        let mut out = Vec::new();
        file.take(MAX_LIST)
            .read_to_end(&mut out)
            .map_err(|e| e.to_string())?;
        out
    } else {
        bytes.to_vec()
    };
    let report: Report =
        serde_json::from_slice(&list).map_err(|_| "this isn't a DJINN lyrics report")?;
    if report.kind != REPORT {
        return Err("this isn't a DJINN lyrics report".into());
    }
    if report.version != 1 {
        return Err("this report is from a newer DJINN; update this one first".into());
    }
    Ok(report)
}

/// The last folders and the file name of a path, lower case.
fn end_of(path: &str, parts: usize) -> String {
    let path = path.replace('\\', "/").to_lowercase();
    let all: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    all[all.len().saturating_sub(parts)..].join("/")
}

/// Finds the report's songs here: by their place in the music folder, by
/// their last folders and file name, or by artist, title and length. Right
/// matches aren't crucial: lyrics are only touched when they're the very
/// words the report is about.
fn match_songs(
    report: &[ReportSong],
    here: &[djinn_store::MovedFile],
    roots: &[PathBuf],
) -> Vec<Vec<usize>> {
    let inside = |file: &str| -> String {
        let file = file.replace('\\', "/").to_lowercase();
        file.split_once('/')
            .map_or(file.clone(), |(_, rest)| rest.to_owned())
    };
    let name = |artist: Option<&str>, title: &str| {
        let plain = |t: &str| -> String {
            t.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect()
        };
        (plain(artist.unwrap_or_default()), plain(title))
    };
    let mut by_place: HashMap<String, Vec<usize>> = HashMap::new();
    let mut by_end: HashMap<String, Vec<usize>> = HashMap::new();
    let mut by_name: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (i, song) in here.iter().enumerate() {
        let place = inside(&crate::editor_api::relative(roots, &song.path));
        by_place.entry(place).or_default().push(i);
        by_end.entry(end_of(&song.path, 3)).or_default().push(i);
        by_name
            .entry(name(song.artist.as_deref(), &song.title))
            .or_default()
            .push(i);
    }
    report
        .iter()
        .map(|song| {
            if let Some(found) = by_place
                .get(&inside(&song.file))
                .or_else(|| by_end.get(&end_of(&song.file, 3)))
            {
                return found.clone();
            }
            let close = |i: &&usize| match (here[**i].duration_ms, song.duration_ms) {
                (Some(a), Some(b)) => (a - b).abs() <= 2_000,
                _ => false,
            };
            by_name
                .get(&name(song.artist.as_deref(), &song.title))
                .map(|all| all.iter().filter(close).copied().collect())
                .unwrap_or_default()
        })
        .collect()
}

/// Takes a report and looks at what it would change here.
async fn load_report(
    _: AdminUser,
    State(state): State<AppState>,
    body: Bytes,
) -> ApiResult<StatusCode> {
    let report = tokio::task::spawn_blocking(move || read_report(&body))
        .await
        .map_err(anyhow::Error::from)?
        .map_err(ApiError::bad_request)?;
    run(&state, What::Report, true, move |state| async move {
        look_at_report(&state, report).await
    })?;
    Ok(StatusCode::ACCEPTED)
}

async fn drop_report(_: AdminUser, State(state): State<AppState>) -> ApiResult<StatusCode> {
    if state.scan.lyrics_files.running.load(Ordering::Acquire) {
        return Err(ApiError::conflict("lyrics in files are being worked on"));
    }
    if let Ok(mut report) = state.scan.lyrics_files.report.lock() {
        *report = None;
    }
    edit_view(&state, |v| *v = View::default());
    Ok(StatusCode::NO_CONTENT)
}

async fn look_at_report(state: &AppState, report: Report) -> anyhow::Result<()> {
    let mut info = ReportInfo {
        made_at: report.made_at,
        wrong: report.songs.iter().filter(|s| s.wrong).count(),
        right: report.songs.iter().filter(|s| !s.wrong).count(),
        ..ReportInfo::default()
    };
    edit_view(state, |v| {
        v.total = info.wrong;
        v.report = Some(info.clone());
    });
    if let Ok(mut kept) = state.scan.lyrics_files.report.lock() {
        *kept = None;
    }
    let here = state.store.present_move_files().await?;
    let roots = crate::folders::library_roots(state).await?;
    let editable = crate::editable::editable_roots(state).await?;
    let (matched, not_here) = tokio::task::spawn_blocking(move || {
        let places = match_songs(&report.songs, &here, &roots);
        let mut out = Vec::new();
        let mut not_here = 0;
        for (said, found) in report.songs.into_iter().zip(places) {
            not_here += usize::from(said.wrong && found.is_empty());
            for i in found {
                out.push(Matched {
                    track_id: here[i].id,
                    path: here[i].path.clone(),
                    said: said.clone(),
                });
            }
        }
        (out, not_here)
    })
    .await?;
    info.not_here = not_here;
    let wrong: Vec<Matched> = matched.iter().filter(|m| m.said.wrong).cloned().collect();
    edit_view(state, |v| v.total = wrong.len());
    let (mut rows, mut counts) = (Vec::new(), Counts::default());
    for chunk in wrong.chunks(AT_ONCE) {
        if stopping(state) {
            return Ok(());
        }
        for (m, look) in looks(state, chunk.to_vec()).await? {
            let look = match look {
                Ok(l) => l,
                Err(e) => {
                    counts.failed += 1;
                    tracing::info!("couldn't read the lyrics in {}: {e}", m.path);
                    continue;
                }
            };
            if !look.any() {
                info.changed += 1;
                continue;
            }
            let view_only = !crate::editable::really_inside(Path::new(&m.path), &editable);
            let (tag, lrc) = (look.change.items.is_some(), look.change.lrc.is_some());
            counts.view_only += usize::from(view_only && (tag || lrc));
            if !view_only {
                counts.tags_out += usize::from(tag);
                counts.lrc_out += usize::from(lrc);
            }
            counts.database += usize::from(look.database);
            rows.push(Row {
                track_id: m.track_id,
                title: m.said.title.clone(),
                artist: m.said.artist.clone(),
                file: m.said.file.clone(),
                start: beginning(m.said.text.as_deref().unwrap_or_default()),
                by_hand: m.said.by_hand,
                tag,
                lrc,
                database: look.database,
                view_only,
            });
        }
        edit_view(state, |v| v.done += chunk.len());
    }
    rows.truncate(MAX_ROWS);
    if let Ok(mut kept) = state.scan.lyrics_files.report.lock() {
        *kept = Some(matched);
    }
    edit_view(state, |v| {
        v.report = Some(info);
        v.counts = counts;
        v.rows = rows;
    });
    Ok(())
}

/// The first words of a text, for a list.
fn beginning(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(2)
        .collect::<Vec<_>>()
        .join(" / ");
    line.chars().take(120).collect()
}

/// Where a wrong text is found in a song.
struct Look {
    now: Now,
    change: Change,
    /// DJINN's own lyrics for the song are it.
    database: bool,
    source: String,
    /// The fingerprints of what was found, which may differ by a few words.
    words: HashSet<String>,
}

impl Look {
    fn any(&self) -> bool {
        self.database || !self.change.is_none()
    }
}

/// Looks for the report's wrong words in each song's tags, `.lrc` and row.
async fn looks(
    state: &AppState,
    songs: Vec<Matched>,
) -> anyhow::Result<Vec<(Matched, Result<Look, String>)>> {
    let ids: Vec<i64> = songs.iter().map(|m| m.track_id).collect();
    let mut stored: HashMap<i64, SaidLyrics> = state
        .store
        .said_of_lyrics(&ids)
        .await?
        .into_iter()
        .map(|l| (l.track_id, l))
        .collect();
    let songs: Vec<_> = songs
        .into_iter()
        .map(|m| {
            let had = stored.remove(&m.track_id);
            (m, had)
        })
        .collect();
    Ok(tokio::task::spawn_blocking(move || {
        songs
            .into_iter()
            .map(|(m, had)| {
                let look = Now::read(Path::new(&m.path)).map(|now| look(&m.said, now, had));
                (m, look)
            })
            .collect()
    })
    .await?)
}

fn look(said: &ReportSong, now: Now, had: Option<SaidLyrics>) -> Look {
    let wrong = said.text.as_deref().unwrap_or_default();
    let same = |text: &str| {
        words_key(text).as_deref() == Some(said.words.as_str())
            || (!wrong.is_empty() && same_words(wrong, text))
    };
    let left: Vec<LyricsItem> = now
        .items
        .iter()
        .filter(|i| !same(&i.text))
        .cloned()
        .collect();
    let change = Change {
        items: (left.len() != now.items.len()).then_some(left),
        lrc: now.lrc.as_deref().is_some_and(same).then_some(None),
    };
    let text = had
        .as_ref()
        .and_then(|l| l.plain.as_deref().or(l.synced.as_deref()));
    let words = now
        .items
        .iter()
        .map(|i| i.text.as_str())
        .chain(now.lrc.as_deref())
        .chain(text)
        .filter(|t| same(t))
        .filter_map(words_key)
        .chain([said.words.clone()])
        .collect();
    Look {
        change,
        words,
        database: text.is_some_and(same),
        source: had.map(|l| l.source).unwrap_or_default(),
        now,
    }
}

#[derive(Deserialize)]
struct ApplyAsk {
    /// Songs to leave as they are.
    #[serde(default)]
    leave: Vec<i64>,
}

/// Takes the loaded report's wrong lyrics out, and notes the right ones.
async fn apply_report(
    Elevated(admin): Elevated,
    device: Device,
    State(state): State<AppState>,
    Json(ask): Json<ApplyAsk>,
) -> ApiResult<StatusCode> {
    let report = state
        .scan
        .lyrics_files
        .report
        .lock()
        .ok()
        .and_then(|r| r.clone())
        .ok_or_else(|| ApiError::conflict("load the report first"))?;
    let wrong = report.iter().filter(|m| m.said.wrong).count();
    let leave: HashSet<i64> = ask.leave.into_iter().collect();
    let user_id = admin.id;
    run(&state, What::Report, false, move |state| async move {
        report_job(&state, report, &leave, user_id).await
    })?;
    audit(
        &state,
        &admin,
        device.ip.as_deref(),
        "lyrics_report",
        &format!("{wrong} songs with wrong lyrics"),
    )
    .await;
    Ok(StatusCode::ACCEPTED)
}

async fn report_job(
    state: &AppState,
    report: Vec<Matched>,
    leave: &HashSet<i64>,
    user_id: i64,
) -> anyhow::Result<()> {
    let (wrong, right): (Vec<_>, Vec<_>) = report
        .into_iter()
        .filter(|m| !leave.contains(&m.track_id))
        .partition(|m| m.said.wrong);
    edit_view(state, |v| v.total = wrong.len());
    // Songs heard to be right needn't be listened to here.
    for chunk in right.chunks(1_000) {
        let ids: Vec<i64> = chunk.iter().map(|m| m.track_id).collect();
        let had: HashMap<i64, String> = state
            .store
            .said_of_lyrics(&ids)
            .await?
            .into_iter()
            .filter_map(|l| Some((l.track_id, words_key(l.plain.as_deref()?)?)))
            .collect();
        let same: Vec<i64> = chunk
            .iter()
            .filter(|m| had.get(&m.track_id) == Some(&m.said.words))
            .map(|m| m.track_id)
            .collect();
        state.store.take_right_lyrics(&same).await?;
    }
    let editable = crate::editable::editable_roots(state).await?;
    let batch = state.store.next_file_batch().await?;
    let undo = crate::editor_api::undo_dir(state).join(batch.to_string());
    for chunk in wrong.chunks(AT_ONCE) {
        if stopping(state) {
            break;
        }
        for (m, look) in looks(state, chunk.to_vec()).await? {
            let done = match look {
                Ok(look) => take_out(state, &m, look, &editable, &undo, (batch, user_id)).await?,
                Err(e) => Err(e),
            };
            edit_view(state, |v| match done {
                Ok(counts) => {
                    v.counts.add(counts);
                    if counts.tags_out + counts.lrc_out + counts.database > 0 {
                        v.batch = Some(batch);
                    }
                }
                Err(e) => {
                    v.counts.failed += 1;
                    tracing::info!("couldn't take the lyrics out of {}: {e}", m.path);
                }
            });
        }
        edit_view(state, |v| v.done += chunk.len());
    }
    // Loading it again shows what's left; this one is done with.
    if !stopping(state) {
        if let Ok(mut kept) = state.scan.lyrics_files.report.lock() {
            *kept = None;
        }
    }
    Ok(())
}

/// Takes one song's wrong lyrics out of everywhere they are.
async fn take_out(
    state: &AppState,
    m: &Matched,
    look: Look,
    editable: &[PathBuf],
    undo: &Path,
    (batch, user_id): (i64, i64),
) -> anyhow::Result<Result<Counts, String>> {
    let mut counts = Counts::default();
    if !look.any() {
        counts.same = 1;
        return Ok(Ok(counts));
    }
    let id = m.track_id;
    let (tag, lrc) = (look.change.items.is_some(), look.change.lrc.is_some());
    let mut before = Before::default();
    if tag || lrc {
        if crate::editable::really_inside(Path::new(&m.path), editable) {
            let (file, kept) = (PathBuf::from(&m.path), undo.join(format!("{id}.lrc")));
            let (now, change) = (look.now, look.change);
            let made =
                tokio::task::spawn_blocking(move || make(&file, &now, &change, &kept)).await?;
            match made {
                Ok(b) => before = b,
                Err(e) => return Ok(Err(e)),
            }
            counts.tags_out = usize::from(tag);
            counts.lrc_out = usize::from(lrc);
        } else {
            counts.view_only = 1;
        }
    }
    // Refused from now on, wherever they turn up for this song: here too
    // when the file couldn't be changed.
    for words in &look.words {
        let had = state
            .store
            .note_wrong_words(id, words, look.database)
            .await?;
        before.database = before.database.or(had);
    }
    before.wrong = true;
    counts.database = usize::from(before.database.is_some());
    let source = if look.database {
        "none"
    } else {
        look.source.as_str()
    };
    note_change(state, batch, user_id, (id, &m.path), &before, source).await?;
    Ok(Ok(counts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{call, send_bytes, session};
    use axum::http::Method;
    use djinn_store::{CheckedLyrics, Role, ScannedTrack};

    const OWN: &str = "The kettle sings at half past nine\nI hang the washing on the line\nAnd every sheet's a little sail\nThat's bound for somewhere past the rail\nAnd nobody asks me where I've been";
    const OTHER: &str = "Seven engines in the yard tonight\nBurning diesel under yellow light\nMy brother counts the wagons as they go\nHe never tells me what the numbers show\nRoll on, roll on, you heavy iron train";

    fn timed(text: &str) -> String {
        text.lines()
            .enumerate()
            .map(|(i, l)| format!("[00:{i:02}.00]{l}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// A song file with lyrics in its tag and a `.lrc` beside it.
    fn song(dir: &Path, name: &str, tag: Option<&str>, lrc: Option<&str>) -> PathBuf {
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../djinn-engine/tests/fixtures/gapless_a.mp3");
        let file = dir.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::copy(from, &file).unwrap();
        write::replace_lyrics(&file, tag).unwrap();
        if let Some(text) = lrc {
            std::fs::write(file.with_extension("lrc"), text).unwrap();
        }
        file
    }

    fn tag_of(file: &Path) -> Option<String> {
        write::read_lyrics_raw(file).unwrap()
    }

    fn lrc_of(file: &Path) -> Option<String> {
        std::fs::read_to_string(file.with_extension("lrc"))
            .ok()
            .map(|t| t.trim().to_owned())
    }

    /// A DJINN with these files as its library, read for lyrics.
    async fn djinn(root: &Path, files: &[PathBuf], editable: bool) -> (AppState, String, Vec<i64>) {
        let mut state = AppState::for_tests().await;
        state.library_roots = std::sync::Arc::new(vec![root.to_path_buf()]);
        state.art_dir = root.with_extension("data").join("art").into();
        state
            .store
            .set_setting(crate::protected::LEVEL, "off")
            .await
            .unwrap();
        state
            .store
            .set_setting(crate::lyrics::LYRICS_LOOKUP, "0")
            .await
            .unwrap();
        if editable {
            state
                .store
                .set_setting("editable_folders", &root.to_string_lossy())
                .await
                .unwrap();
        }
        let scanned: Vec<ScannedTrack> = files
            .iter()
            .map(|f| {
                let (size, mtime) = crate::editor_api::stat(f).unwrap();
                ScannedTrack {
                    path: f.to_string_lossy().into_owned(),
                    title: f.file_stem().unwrap().to_string_lossy().into_owned(),
                    artist: Some("Kitchen Band".into()),
                    duration_ms: Some(200_000),
                    size,
                    mtime,
                    ..Default::default()
                }
            })
            .collect();
        state.store.save_scanned(&scanned).await.unwrap();
        let mut ids = Vec::new();
        for s in &scanned {
            let id = state.store.track_id_at(&s.path).await.unwrap().unwrap();
            let fresh = found::local(Path::new(&s.path));
            crate::lyrics::store_found(&state.store, id, s.mtime, fresh.as_ref())
                .await
                .unwrap();
            ids.push(id);
        }
        let admin = session(&state, "admin", Role::Admin).await;
        (state, admin, ids)
    }

    async fn settled(state: &AppState) -> View {
        for _ in 0..400 {
            if !state.scan.lyrics_files.running.load(Ordering::Acquire) {
                return state.scan.lyrics_files.view.lock().unwrap().clone();
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("the job didn't finish");
    }

    async fn tags(state: &AppState, admin: &str, body: &str) -> View {
        let uri = "/api/lyrics/files/tags";
        let (status, text) = call(state, Method::POST, uri, Some(body), Some(admin)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{text:?}");
        settled(state).await
    }

    async fn undo(state: &AppState, admin: &str, batch: i64) {
        let uri = format!("/api/editor/undo/{batch}");
        let (status, body) = call(state, Method::POST, &uri, None, Some(admin)).await;
        assert_eq!(status, StatusCode::OK, "{body:?}");
    }

    async fn said(state: &AppState, id: i64, verdict: &str) {
        state.store.take_right_lyrics(&[id]).await.unwrap();
        state
            .store
            .save_lyrics_check(
                id,
                &CheckedLyrics {
                    verdict,
                    shared_pct: 0,
                    lyric_words: 40,
                    heard_words: 60,
                    sure_pct: Some(90),
                    language: None,
                    heard: "",
                    model: None,
                },
            )
            .await
            .unwrap();
    }

    async fn words(state: &AppState, id: i64) -> Option<String> {
        state.store.lyrics(id).await.unwrap().and_then(|l| l.plain)
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("djinn-lyrics-files-{}-{name}", std::process::id()))
            .join("music");
        std::fs::remove_dir_all(dir.parent().unwrap()).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn tags_come_out_go_in_or_match_and_all_of_it_is_undone() {
        let root = folder("tags");
        let lrc = timed(OWN);
        let files = [
            song(
                &root,
                "Band/One/both.mp3",
                Some("old words of it here"),
                Some(&lrc),
            ),
            song(&root, "Band/One/tag only.mp3", Some(OWN), None),
            song(&root, "Band/Two/lrc only.mp3", None, Some(&lrc)),
            song(
                &root,
                "Band/Two/wrong.mp3",
                Some(OTHER),
                Some(&timed(OTHER)),
            ),
        ];
        let before: Vec<_> = files.iter().map(|f| (tag_of(f), lrc_of(f))).collect();
        let (state, admin, ids) = djinn(&root, &files, true).await;
        said(&state, ids[3], "wrong").await;

        // Looking writes nothing.
        let look = tags(&state, &admin, r#"{"what":"match","preview":true}"#).await;
        assert_eq!((look.counts.tags_in, look.counts.tags_out), (2, 1));
        assert_eq!((look.counts.lrc_saved, look.counts.left_wrong), (1, 1));
        assert!(look.batch.is_none());
        let now: Vec<_> = files.iter().map(|f| (tag_of(f), lrc_of(f))).collect();
        assert_eq!(now, before);

        let done = tags(&state, &admin, r#"{"what":"match"}"#).await;
        assert_eq!(done.counts.failed, 0);
        assert_eq!(tag_of(&files[0]).as_deref(), Some(lrc.as_str()));
        // Words only the tag had are in a .lrc now too, and stay in the tag.
        assert_eq!(tag_of(&files[1]).as_deref(), Some(OWN));
        assert_eq!(lrc_of(&files[1]).as_deref(), Some(OWN));
        assert_eq!(tag_of(&files[2]).as_deref(), Some(lrc.as_str()));
        // Wrong lyrics don't go in; the tag with them comes out.
        assert_eq!(tag_of(&files[3]), None);
        assert!(lrc_of(&files[3]).is_some());
        // The library agrees with the files, so a check reads nothing again.
        let facts = state.store.present_move_files().await.unwrap();
        for f in &files {
            let (size, _) = crate::editor_api::stat(f).unwrap();
            let row = facts.iter().find(|r| Path::new(&r.path) == f).unwrap();
            assert_eq!(row.size, size);
        }
        // Once is enough.
        let again = tags(&state, &admin, r#"{"what":"match","preview":true}"#).await;
        assert_eq!(
            (
                again.counts.tags_in,
                again.counts.tags_out,
                again.counts.lrc_saved
            ),
            (0, 0, 0)
        );

        undo(&state, &admin, done.batch.unwrap()).await;
        let now: Vec<_> = files.iter().map(|f| (tag_of(f), lrc_of(f))).collect();
        assert_eq!(now, before, "undone");

        // Taking tags out saves words only they had, in this folder only.
        let done = tags(
            &state,
            &admin,
            r#"{"what":"strip","folder":"music/Band/One"}"#,
        )
        .await;
        assert_eq!(done.total, 2);
        assert_eq!(tag_of(&files[1]), None);
        assert_eq!(lrc_of(&files[1]).as_deref(), Some(OWN));
        let kept = state.store.lyrics(ids[1]).await.unwrap().unwrap();
        assert_eq!(
            (kept.source.as_str(), kept.plain.as_deref()),
            ("lrc", Some(OWN))
        );
        assert!(tag_of(&files[3]).is_some(), "another folder");
        undo(&state, &admin, done.batch.unwrap()).await;
        // Or lets them go.
        tags(&state, &admin, r#"{"what":"strip","keep":false}"#).await;
        assert!(files.iter().all(|f| tag_of(f).is_none()));
        assert_eq!(lrc_of(&files[1]), None);

        // Only ones known to be right go in.
        said(&state, ids[0], "right").await;
        let done = tags(&state, &admin, r#"{"what":"fill","right_only":true}"#).await;
        assert_eq!((done.counts.tags_in, done.counts.left_unchecked), (1, 1));
        assert!(tag_of(&files[0]).is_some() && tag_of(&files[2]).is_none());
        std::fs::remove_dir_all(root.parent().unwrap()).ok();
    }

    #[tokio::test]
    async fn a_report_from_one_djinn_fixes_the_files_of_another() {
        let root = folder("report");
        // The DJINN that listened: its copies, which it may not change.
        let theirs = root.join("pool");
        // The one looking after the files, kept under another name.
        let ours = root.join("Big Library");
        let names = [
            "Band/One/a.mp3",
            "Band/One/b.mp3",
            "Band/One/c.mp3",
            "Band/One/d.mp3",
        ];
        let make = |at: &Path| {
            [
                song(at, names[0], Some(OTHER), Some(&timed(OTHER))),
                song(at, names[1], Some(OWN), Some(&timed(OWN))),
                song(at, names[2], Some(OTHER), None),
                song(at, names[3], Some(OTHER), None),
            ]
        };
        let (far, near) = (make(&theirs), make(&ours));
        let (a, a_admin, a_ids) = djinn(&theirs, &far, false).await;
        for (id, verdict) in a_ids.iter().zip(["wrong", "right", "wrong", "wrong"]) {
            said(&a, *id, verdict).await;
        }
        let uri = "/api/lyrics/verify/report.zip";
        let (_, zip) = send_bytes(&a, Method::GET, uri, Vec::new(), &a_admin).await;

        // Fixed here since: c has its own words by now.
        write::replace_lyrics(&near[2], Some(OWN)).unwrap();
        let (b, b_admin, b_ids) = djinn(&ours, &near, true).await;
        // d's wrong words came from LRCLIB here.
        write::replace_lyrics(&near[3], None).unwrap();
        b.store
            .bring_back_lyrics(
                b_ids[3],
                Some(&KeptLyrics {
                    source: "lrclib".into(),
                    synced: None,
                    plain: Some(OTHER.into()),
                    instrumental: false,
                    ai: 0,
                    ai_model: None,
                    ai_match: None,
                }),
            )
            .await
            .unwrap();
        let (status, _) = send_bytes(
            &b,
            Method::POST,
            "/api/lyrics/files/report",
            zip.clone(),
            &b_admin,
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let look = settled(&b).await;
        let info = look.report.unwrap();
        assert_eq!(
            (info.wrong, info.right, info.not_here, info.changed),
            (3, 1, 0, 1)
        );
        assert_eq!(look.rows.len(), 2);
        assert_eq!((look.counts.tags_out, look.counts.lrc_out), (1, 1));
        assert!(tag_of(&near[0]).is_some(), "only looked");

        let (status, _) = call(
            &b,
            Method::POST,
            "/api/lyrics/files/report/apply",
            Some("{}"),
            Some(&b_admin),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let done = settled(&b).await;
        assert_eq!((done.counts.failed, done.counts.database), (0, 2));
        assert_eq!((tag_of(&near[0]), lrc_of(&near[0])), (None, None));
        assert!(tag_of(&near[1]).is_some() && lrc_of(&near[1]).is_some());
        assert_eq!(tag_of(&near[2]).as_deref(), Some(OWN));
        for id in [b_ids[0], b_ids[3]] {
            assert_eq!(words(&b, id).await, None);
            // The same words don't come back from anywhere.
            let same = djinn_store::NewLyrics {
                synced: None,
                plain: Some(OTHER),
                instrumental: false,
                source: "lrclib",
            };
            b.store
                .save_looked_up_lyrics(id, Some(&same))
                .await
                .unwrap();
            assert_eq!(words(&b, id).await, None);
        }
        // What was heard to be right needn't be listened to here.
        let right = b.store.lyrics_check(b_ids[1]).await.unwrap().unwrap();
        assert_eq!(right.verdict.as_deref(), Some("right"));

        // Its own report cleans the first DJINN's list, view only or not.
        let (status, _) = send_bytes(
            &a,
            Method::POST,
            "/api/lyrics/files/report",
            zip.clone(),
            &a_admin,
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        settled(&a).await;
        let uri = "/api/lyrics/files/report/apply";
        let leave = format!(r#"{{"leave":[{}]}}"#, a_ids[2]);
        call(&a, Method::POST, uri, Some(&leave), Some(&a_admin)).await;
        let own = settled(&a).await;
        assert_eq!((own.counts.view_only, own.counts.database), (2, 2));
        assert!(tag_of(&far[0]).is_some(), "view only files stay");
        assert_eq!(words(&a, a_ids[0]).await, None);
        assert!(words(&a, a_ids[2]).await.is_some());
        undo(&a, &a_admin, own.batch.unwrap()).await;
        assert!(words(&a, a_ids[0]).await.is_some());

        // Undone: files and DJINN's own lyrics are back.
        undo(&b, &b_admin, done.batch.unwrap()).await;
        assert_eq!(tag_of(&near[0]).as_deref(), Some(OTHER));
        assert!(lrc_of(&near[0]).is_some());
        let back = b.store.lyrics(b_ids[3]).await.unwrap().unwrap();
        assert_eq!(
            (back.source.as_str(), back.plain.as_deref()),
            ("lrclib", Some(OTHER))
        );
        std::fs::remove_dir_all(root.parent().unwrap()).ok();
    }

    #[test]
    fn reports_that_are_not_are_refused() {
        assert!(read_report(b"hello").is_err());
        assert!(read_report(br#"{"kind":"other","version":1,"made_at":0,"songs":[]}"#).is_err());
        let newer = format!(r#"{{"kind":"{REPORT}","version":2,"made_at":0,"songs":[]}}"#);
        assert!(read_report(newer.as_bytes()).unwrap_err().contains("newer"));
    }

    #[test]
    fn songs_are_found_by_place_then_name() {
        let here = |id, path: &str, title: &str, ms| djinn_store::MovedFile {
            id,
            path: path.into(),
            title: title.into(),
            artist: Some("Kitchen Band".into()),
            album_artist: None,
            duration_ms: Some(ms),
            size: 1,
        };
        let library = [
            here(1, "/srv/Music/Band/One/01 Wall.mp3", "Wall", 200_000),
            here(2, "/srv/Music/all/Band/Two/02 Sail.mp3", "Sail", 200_000),
            here(3, "/srv/Music/else/x.mp3", "Kettle", 181_000),
            here(4, "/srv/Music/else/y.mp3", "Kettle", 240_000),
        ];
        let ask = |file: &str, title: &str| ReportSong {
            file: file.into(),
            title: title.into(),
            artist: Some("kitchen band".into()),
            album: None,
            duration_ms: Some(180_000),
            wrong: true,
            by_hand: false,
            words: String::new(),
            text: None,
        };
        let found = match_songs(
            &[
                ask("pool/band/One/01 Wall.mp3", "?"),
                ask(r"pool\Band\Two\02 Sail.mp3", "?"),
                ask("pool/gone.mp3", "Kettle"),
                ask("pool/gone.mp3", "Nothing"),
            ],
            &library,
            &[PathBuf::from("/srv/Music")],
        );
        assert_eq!(found, vec![vec![0], vec![1], vec![2], vec![]]);
    }
}
