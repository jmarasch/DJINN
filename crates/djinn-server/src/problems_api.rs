//! Admin > Library > Problems: what a library check couldn't add, songs
//! that won't play or whose tags couldn't be read, and gaps in the tags.
//! The admin can hide kinds they already know about.

use axum::extract::{Path as RoutePath, Query, State};
use axum::http::header;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use djinn_store::{NewFileEdit, ProblemItem, ProblemKind, Store, REPORT_REASONS};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::auth::{AdminUser, CurrentUser, Device};
use crate::error::{ApiError, ApiResult};
use crate::protected::{audit, Elevated};
use crate::state::AppState;

/// Setting key: kinds the admin hid, comma separated.
pub const HIDDEN_KEY: &str = "problems_hidden";
const PAGE: i64 = 100;
const MAX_PAGE: i64 = 500;
/// Longest note on a report, in characters.
const MAX_NOTE: usize = 300;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/library/problems", get(summary))
        .route("/library/problems.csv", get(csv))
        .route("/library/problems/hidden", put(set_hidden))
        .route(
            "/library/problems/vanished-days",
            get(vanished_days).put(set_vanished_days),
        )
        .route("/library/problems/measure", post(measure))
        .route(
            "/library/problems/clean-lyrics",
            post(clean_lyrics).get(clean_status),
        )
        .route("/library/problems/{kind}", get(list))
        .route(
            "/library/problems/{kind}/fine",
            put(set_fine).delete(forget_fine),
        )
        .route("/library/reports/{track_id}", delete(clear_reports))
        .route("/tracks/{id}/report", post(report))
}

#[derive(Deserialize)]
struct Report {
    reason: String,
    #[serde(default)]
    note: Option<String>,
}

/// Anyone signed in (guests too) says a song needs fixing.
async fn report(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    RoutePath(id): RoutePath<i64>,
    Json(body): Json<Report>,
) -> ApiResult<StatusCode> {
    if !REPORT_REASONS.contains(&body.reason.as_str()) {
        return Err(ApiError::bad_request("unknown reason"));
    }
    let note: Option<String> = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| n.chars().take(MAX_NOTE).collect());
    if state
        .store
        .report_song(id, user.id, &body.reason, note.as_deref())
        .await?
    {
        return Ok(StatusCode::NO_CONTENT);
    }
    // A linked server's song: the report goes to the server that has it.
    if state
        .store
        .queue_link_report(id, user.id, &body.reason, note.as_deref())
        .await?
    {
        crate::link_reports::send_soon(&state, id);
        return Ok(StatusCode::NO_CONTENT);
    }
    Err(ApiError::not_found())
}

/// The song's been fixed: its reports go.
async fn clear_reports(
    _: AdminUser,
    State(state): State<AppState>,
    RoutePath(track_id): RoutePath<i64>,
) -> ApiResult<StatusCode> {
    state.store.clear_song_reports(track_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct KindCount {
    kind: ProblemKind,
    count: i64,
    /// Not added, or added but broken (rather than a gap in the tags).
    trouble: bool,
    /// Rows are albums.
    per_album: bool,
    hidden: bool,
    /// Its songs can be quarantined (moved or copied to another library folder).
    songs: bool,
    /// Items left out because the admin said they're fine.
    fine: usize,
}

#[derive(Serialize)]
struct Summary {
    kinds: Vec<KindCount>,
    /// Trouble the admin hasn't hidden, for a badge.
    trouble: i64,
}

pub async fn hidden(store: &Store) -> anyhow::Result<Vec<ProblemKind>> {
    Ok(store
        .get_setting(HIDDEN_KEY)
        .await?
        .unwrap_or_default()
        .split(',')
        .filter_map(|name| ProblemKind::parse(name.trim()))
        .collect())
}

#[derive(Deserialize, Default)]
struct SummaryQuery {
    /// Counts up to `CACHED_MS` old will do (for badges).
    #[serde(default)]
    cached: bool,
}

/// How old the counts a badge shows may be.
const CACHED_MS: i64 = 5 * 60 * 1000;

/// The problem counts, counted again when older than `max_age_ms`. Only one
/// count runs at a time: a request that comes in while one is running waits
/// and shares its answer, so a few quick page changes don't start several
/// slow counts at once.
pub async fn counts(state: &AppState, max_age_ms: i64) -> anyhow::Result<Vec<(ProblemKind, i64)>> {
    let asked = djinn_store::now_ms();
    let mut cache = state.problem_counts.lock().await;
    if let Some((at, counts)) = cache.as_ref() {
        if *at >= asked || asked - *at <= max_age_ms {
            return Ok(counts.clone());
        }
    }
    let mut counts = state.store.problem_counts().await?;
    let copies = crate::duplicates::current(state)
        .await?
        .problem_rows()
        .len();
    let gone = vanished(state).await?.len();
    let fine = state.store.problems_fine().await?;
    for (kind, count) in &mut counts {
        if *kind == ProblemKind::Duplicates {
            *count = i64::try_from(copies).unwrap_or(i64::MAX);
        }
        if *kind == ProblemKind::Vanished {
            *count = i64::try_from(gone).unwrap_or(i64::MAX);
        }
        if *count > 0 && fine.contains_key(kind.as_str()) {
            let left = items(state, *kind, 0, i64::from(i32::MAX)).await?.len();
            *count = i64::try_from(left).unwrap_or(i64::MAX);
        }
    }
    *cache = Some((djinn_store::now_ms(), counts.clone()));
    Ok(counts)
}

/// A page of a kind's rows, without the ones the admin said are fine.
pub async fn items(
    state: &AppState,
    kind: ProblemKind,
    offset: i64,
    limit: i64,
) -> anyhow::Result<Vec<ProblemItem>> {
    let fine = state.store.problems_fine().await?;
    let Some(fine) = fine.get(kind.as_str()) else {
        return all_items(state, kind, offset, limit).await;
    };
    let rows = all_items(state, kind, 0, i64::MAX).await?;
    Ok(rows
        .into_iter()
        .filter(|row| !fine.contains(&row.fine_key()))
        .skip(usize::try_from(offset).unwrap_or(0))
        .take(usize::try_from(limit).unwrap_or(0))
        .collect())
}

/// A page of a kind's rows. Duplicates come from the server's groups of
/// copies, the rest from the store.
async fn all_items(
    state: &AppState,
    kind: ProblemKind,
    offset: i64,
    limit: i64,
) -> anyhow::Result<Vec<ProblemItem>> {
    let skip = usize::try_from(offset).unwrap_or(0);
    let take = usize::try_from(limit).unwrap_or(0);
    match kind {
        ProblemKind::Duplicates => {
            let rows = crate::duplicates::current(state).await?.problem_rows();
            Ok(rows.into_iter().skip(skip).take(take).collect())
        }
        ProblemKind::Vanished => Ok(vanished(state)
            .await?
            .iter()
            .skip(skip)
            .take(take)
            .cloned()
            .collect()),
        _ => Ok(state.store.problems(kind, offset, limit).await?),
    }
}

/// How many days songs that went missing are listed (0: not listed).
pub const VANISHED_DAYS: &str = "vanished_days";
const VANISHED_DAYS_DEFAULT: i64 = 30;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

type VanishedKey = ((i64, i64, i64, i64), i64);
type VanishedCache = Option<(VanishedKey, std::sync::Arc<Vec<ProblemItem>>)>;
static VANISHED: std::sync::LazyLock<tokio::sync::Mutex<VanishedCache>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(None));

/// Songs that went missing within the setting's days, leaving out songs
/// whose file only moved: a song in the library now has the same sound, or
/// the same file name and length, or the same title, artist and length, or
/// the same size and title (`djinn_library::moves`). Kept until the
/// library changes.
pub async fn vanished(state: &AppState) -> anyhow::Result<std::sync::Arc<Vec<ProblemItem>>> {
    let days = crate::settings::number(&state.store, VANISHED_DAYS, VANISHED_DAYS_DEFAULT)
        .await?
        .clamp(0, 3650);
    let key = (state.store.duplicates_version().await?, days);
    let mut cached = VANISHED.lock().await;
    if let Some((_, rows)) = cached.as_ref().filter(|(k, _)| *k == key) {
        return Ok(std::sync::Arc::clone(rows));
    }
    let rows = if days == 0 {
        Vec::new()
    } else {
        let since = djinn_store::now_ms() - days * DAY_MS;
        let gone = state
            .store
            .vanished_songs_with_print(since, djinn_engine::PRINT_VERSION)
            .await?;
        if gone.is_empty() {
            Vec::new()
        } else {
            let present = state.store.present_move_files().await?;
            let with_prints = if gone.iter().any(|g| g.print.is_some()) {
                state
                    .store
                    .duplicate_candidates(djinn_engine::PRINT_VERSION)
                    .await?
                    .into_iter()
                    .filter_map(|c| Some((c.duration_ms?, c.print?)))
                    .collect()
            } else {
                Vec::new()
            };
            tokio::task::spawn_blocking(move || still_gone(gone, &present, with_prints)).await?
        }
    };
    let rows = std::sync::Arc::new(rows);
    *cached = Some((key, std::sync::Arc::clone(&rows)));
    Ok(rows)
}

fn print_of(bytes: &[u8]) -> Vec<u32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect()
}

/// The missing songs that didn't move, as Library Problems rows.
/// `with_prints` is (length, fingerprint) of songs in the library.
fn still_gone(
    gone: Vec<djinn_store::VanishedSong>,
    present: &[djinn_store::MovedFile],
    with_prints: Vec<(i64, Vec<u8>)>,
) -> Vec<ProblemItem> {
    use djinn_library::moves::{find_moves, MoveSong, SAME_LENGTH_MS};
    let as_move = |id,
                   path: &str,
                   title: &str,
                   artist: &Option<String>,
                   album_artist: &Option<String>,
                   duration_ms,
                   size| MoveSong {
        id,
        path: path.to_owned(),
        title: title.to_owned(),
        artist: artist.clone(),
        album_artist: album_artist.clone(),
        duration_ms,
        size,
    };
    let gone_songs: Vec<MoveSong> = gone
        .iter()
        .map(|g| {
            as_move(
                g.id,
                &g.path,
                &g.title,
                &g.artist,
                &g.album_artist,
                g.duration_ms,
                g.size,
            )
        })
        .collect();
    let present_songs: Vec<MoveSong> = present
        .iter()
        .map(|p| {
            as_move(
                p.id,
                &p.path,
                &p.title,
                &p.artist,
                &p.album_artist,
                p.duration_ms,
                p.size,
            )
        })
        .collect();
    let moved: std::collections::HashSet<i64> = find_moves(&gone_songs, &present_songs)
        .into_iter()
        .map(|(g, _)| g)
        .collect();
    let mut with_prints: Vec<(i64, Vec<u32>)> = with_prints
        .into_iter()
        .map(|(length, print)| (length, print_of(&print)))
        .collect();
    with_prints.sort_by_key(|(length, _)| *length);
    let same_sound = |g: &djinn_store::VanishedSong| {
        let (Some(length), Some(print)) = (g.duration_ms, g.print.as_deref()) else {
            return false;
        };
        let print = print_of(print);
        let start = with_prints.partition_point(|(l, _)| *l < length - SAME_LENGTH_MS);
        with_prints[start..]
            .iter()
            .take_while(|(l, _)| *l <= length + SAME_LENGTH_MS)
            .any(|(_, other)| {
                djinn_engine::prints_match(
                    &print,
                    other,
                    djinn_library::duplicates::MAX_SHIFT,
                    djinn_library::duplicates::MIN_OVERLAP,
                    djinn_library::duplicates::SAME_SOUND,
                )
            })
    };
    let left: Vec<djinn_store::VanishedSong> = gone
        .into_iter()
        .filter(|g| !moved.contains(&g.id))
        .collect();
    let share = left.len().div_ceil(crate::duplicates::threads()).max(1);
    let heard: Vec<bool> = std::thread::scope(|scope| {
        let workers: Vec<_> = left
            .chunks(share)
            .map(|songs| {
                let same_sound = &same_sound;
                let worker =
                    scope.spawn(move || songs.iter().map(same_sound).collect::<Vec<bool>>());
                (songs.len(), worker)
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|(n, w)| w.join().unwrap_or_else(|_| vec![false; n]))
            .collect()
    });
    left.into_iter()
        .zip(heard)
        .filter(|(_, heard)| !heard)
        .map(|(g, _)| g)
        .map(|g| ProblemItem {
            path: Some(g.path),
            detail: "Gone from the library".into(),
            track_id: Some(g.id),
            album_id: g.album_id,
            title: Some(g.title),
            artist: g.artist,
            album: g.album,
            noticed_at: Some(g.removed_at),
            ..ProblemItem::default()
        })
        .collect()
}

#[derive(Deserialize)]
struct VanishedDays {
    days: i64,
}

/// How many days Library Problems lists songs that went missing.
async fn vanished_days(
    _: AdminUser,
    State(state): State<AppState>,
) -> ApiResult<Json<serde_json::Value>> {
    let days = crate::settings::number(&state.store, VANISHED_DAYS, VANISHED_DAYS_DEFAULT).await?;
    Ok(Json(serde_json::json!({ "days": days })))
}

async fn set_vanished_days(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<VanishedDays>,
) -> ApiResult<StatusCode> {
    if !(0..=3650).contains(&body.days) {
        return Err(ApiError::bad_request("days must be 0 to 3650"));
    }
    state
        .store
        .set_setting(VANISHED_DAYS, &body.days.to_string())
        .await?;
    *state.problem_counts.lock().await = None;
    Ok(StatusCode::NO_CONTENT)
}

async fn summary(
    _: AdminUser,
    State(state): State<AppState>,
    Query(q): Query<SummaryQuery>,
) -> ApiResult<Json<Summary>> {
    let hidden = hidden(&state.store).await?;
    let fine = state.store.problems_fine().await?;
    let kinds: Vec<KindCount> = counts(&state, if q.cached { CACHED_MS } else { 0 })
        .await?
        .into_iter()
        .map(|(kind, count)| KindCount {
            kind,
            count,
            trouble: kind.is_trouble(),
            per_album: kind.per_album(),
            hidden: hidden.contains(&kind),
            songs: crate::quarantine::has_songs(kind),
            fine: fine.get(kind.as_str()).map_or(0, HashSet::len),
        })
        .collect();
    let trouble = kinds
        .iter()
        .filter(|k| k.trouble && !k.hidden)
        .map(|k| k.count)
        .sum();
    Ok(Json(Summary { kinds, trouble }))
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    offset: i64,
    limit: Option<i64>,
}

/// A row, and what "this is fine" keeps it under.
#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    item: ProblemItem,
    key: String,
}

async fn list(
    _: AdminUser,
    State(state): State<AppState>,
    RoutePath(kind): RoutePath<String>,
    Query(page): Query<Page>,
) -> ApiResult<Json<Vec<Listed>>> {
    let kind = ProblemKind::parse(&kind).ok_or_else(ApiError::not_found)?;
    let limit = page.limit.unwrap_or(PAGE).clamp(1, MAX_PAGE);
    let mut rows = items(&state, kind, page.offset, limit).await?;
    crate::problem_look::explain(&state, kind, &mut rows).await?;
    Ok(Json(
        rows.into_iter()
            .map(|item| Listed {
                key: item.fine_key(),
                item,
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
struct Fine {
    /// The row's `key`.
    key: String,
    fine: bool,
}

/// The admin says a row is fine as it is, so it isn't listed any more (or
/// takes that back).
async fn set_fine(
    _: AdminUser,
    State(state): State<AppState>,
    RoutePath(kind): RoutePath<String>,
    Json(body): Json<Fine>,
) -> ApiResult<StatusCode> {
    let kind = ProblemKind::parse(&kind).ok_or_else(ApiError::not_found)?;
    if body.key.is_empty() || body.key.len() > 4096 {
        return Err(ApiError::bad_request("say which one"));
    }
    state
        .store
        .set_problem_fine(kind, &body.key, body.fine)
        .await?;
    *state.problem_counts.lock().await = None;
    Ok(StatusCode::NO_CONTENT)
}

/// Lists everything of a kind the admin said is fine again.
async fn forget_fine(
    _: AdminUser,
    State(state): State<AppState>,
    RoutePath(kind): RoutePath<String>,
) -> ApiResult<StatusCode> {
    let kind = ProblemKind::parse(&kind).ok_or_else(ApiError::not_found)?;
    state.store.forget_problems_fine(kind).await?;
    *state.problem_counts.lock().await = None;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Serialize)]
struct Hidden {
    kinds: Vec<String>,
}

async fn set_hidden(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<Hidden>,
) -> ApiResult<Json<Hidden>> {
    let mut kinds = Vec::new();
    for name in &body.kinds {
        let kind = ProblemKind::parse(name)
            .ok_or_else(|| ApiError::bad_request(format!("no such kind: {name}")))?;
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    let names: Vec<&str> = kinds.iter().map(|k| k.as_str()).collect();
    state
        .store
        .set_setting(HIDDEN_KEY, &names.join(","))
        .await?;
    Ok(Json(Hidden {
        kinds: names.into_iter().map(str::to_owned).collect(),
    }))
}

/// Every problem as a spreadsheet, hidden kinds included.
async fn csv(_: AdminUser, State(state): State<AppState>) -> ApiResult<impl IntoResponse> {
    let mut out = String::from("kind,path,detail,title,artist,album\n");
    for kind in ProblemKind::ALL {
        let mut offset = 0;
        loop {
            let mut page = items(&state, kind, offset, MAX_PAGE).await?;
            crate::problem_look::explain(&state, kind, &mut page).await?;
            for item in &page {
                let row = [
                    kind.as_str(),
                    item.path.as_deref().unwrap_or(""),
                    &item.detail,
                    item.title.as_deref().unwrap_or(""),
                    item.artist.as_deref().unwrap_or(""),
                    item.album.as_deref().unwrap_or(""),
                ];
                let cells: Vec<String> = row.iter().map(|c| csv_cell(c)).collect();
                out.push_str(&cells.join(","));
                out.push('\n');
            }
            if (page.len() as i64) < MAX_PAGE {
                break;
            }
            offset += MAX_PAGE;
        }
    }
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"djinn-library-problems.csv\"",
            ),
        ],
        out,
    ))
}

/// A CSV cell, quoted when needed. A leading =, +, - or @ gets a ' so a
/// spreadsheet doesn't run it as a formula.
pub fn csv_cell(text: &str) -> String {
    let text = if text.starts_with(['=', '+', '-', '@']) {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

/// Songs with no loudness data: measure them now (with the sound analysis,
/// which does both in one read, as the background rules allow).
async fn measure(
    _: crate::auth::AdminUser,
    State(state): State<AppState>,
) -> ApiResult<Json<serde_json::Value>> {
    if !crate::audio_api::analysis_on(&state).await {
        return Err(ApiError::conflict(
            "sound analysis is off; switch it on under Library to measure songs",
        ));
    }
    crate::audio_api::start_analysis(&state).await;
    Ok(Json(serde_json::json!({ "started": true })))
}

/// The lyrics cleanup job: taking junk (web page code, a watermark, an
/// "Instrumental" placeholder) out of songs' lyrics tags and `.lrc` files.
#[derive(Default)]
pub struct CleanJob {
    running: AtomicBool,
    progress: Mutex<CleanProgress>,
}

/// How the lyrics cleanup is going, for the Library Problems page.
#[derive(Clone, Default, Serialize)]
pub struct CleanProgress {
    pub running: bool,
    pub total: usize,
    pub done: usize,
    /// Files whose lyrics were cleaned.
    pub cleaned: usize,
    pub failed: usize,
    /// Songs in folders DJINN may not change, left alone.
    pub view_only: usize,
    pub finished_at: Option<i64>,
    /// The editor history batch that undoes the run.
    pub batch: Option<i64>,
}

#[derive(Deserialize)]
struct CleanReq {
    /// Particular songs; empty cleans every flagged song.
    #[serde(default)]
    ids: Vec<i64>,
}

/// How many flagged songs a cleaned file carried, for one song's work.
struct CleanOutcome {
    /// The lyrics the tag held before, to undo.
    tag_before: Option<String>,
    /// Where the original `.lrc` was saved, to undo (None when none was touched).
    saved_sidecar: Option<String>,
    /// The song had only a placeholder, so mark it an instrumental.
    instrumental: bool,
    size: i64,
    mtime: i64,
    /// What the file says now the junk is gone, to re-store its lyrics.
    fresh: Option<djinn_library::lyrics::Found>,
}

fn clean_progress(state: &AppState) -> CleanProgress {
    state
        .scan
        .lyrics_clean
        .progress
        .lock()
        .map(|p| p.clone())
        .unwrap_or_default()
}

async fn clean_status(_: AdminUser, State(state): State<AppState>) -> Json<CleanProgress> {
    Json(clean_progress(&state))
}

/// Takes the junk out of the flagged songs' files: real words are kept, a tag
/// or `.lrc` that was only junk is emptied, and an "Instrumental" placeholder
/// marks the song an instrumental. Writes behind the lock, audited, and undone
/// from the editor's history.
async fn clean_lyrics(
    Elevated(admin): Elevated,
    device: Device,
    State(state): State<AppState>,
    Json(body): Json<CleanReq>,
) -> ApiResult<Json<serde_json::Value>> {
    let job = &state.scan.lyrics_clean;
    if job.running.swap(true, Ordering::AcqRel) {
        return Err(ApiError::conflict("lyrics are being cleaned already"));
    }
    audit(
        &state,
        &admin,
        device.ip.as_deref(),
        "lyrics_cleaned",
        &if body.ids.is_empty() {
            "all flagged songs".to_owned()
        } else {
            format!("{} song(s)", body.ids.len())
        },
    )
    .await;
    if let Ok(mut p) = job.progress.lock() {
        *p = CleanProgress {
            running: true,
            ..CleanProgress::default()
        };
    }
    let worker = state.clone();
    tokio::spawn(async move {
        if let Err(e) = clean_all(&worker, body.ids, admin.id).await {
            tracing::warn!("cleaning lyrics stopped: {e}");
        }
        let job = &worker.scan.lyrics_clean;
        if let Ok(mut p) = job.progress.lock() {
            p.running = false;
            p.finished_at = Some(crate::logs::now_ms());
        }
        job.running.store(false, Ordering::Release);
    });
    Ok(Json(serde_json::json!({ "started": true })))
}

const CLEAN_AT_ONCE: usize = 50;

async fn clean_all(state: &AppState, ids: Vec<i64>, user_id: i64) -> anyhow::Result<()> {
    let flagged = state
        .store
        .problems(ProblemKind::JunkLyrics, 0, i64::MAX)
        .await?;
    let want: Option<std::collections::HashSet<i64>> =
        (!ids.is_empty()).then(|| ids.into_iter().collect());
    let songs: Vec<(i64, String)> = flagged
        .into_iter()
        .filter_map(|p| Some((p.track_id?, p.path?)))
        .filter(|(id, _)| want.as_ref().is_none_or(|w| w.contains(id)))
        .collect();
    let editable = crate::editable::editable_roots(state).await?;
    let library_roots = crate::folders::library_roots(state).await?;
    let batch = state.store.next_file_batch().await?;
    let undo = crate::editor_api::undo_dir(state).join(batch.to_string());
    if let Ok(mut p) = state.scan.lyrics_clean.progress.lock() {
        p.total = songs.len();
    }
    for chunk in songs.chunks(CLEAN_AT_ONCE) {
        let (allowed, view_only): (Vec<_>, Vec<_>) = chunk
            .iter()
            .cloned()
            .partition(|(_, path)| crate::editable::really_inside(Path::new(path), &editable));
        let undo_dir = undo.clone();
        let results = tokio::task::spawn_blocking(move || {
            allowed
                .into_iter()
                .map(|(id, path)| {
                    let backup = undo_dir.join(format!("{id}.lrc"));
                    let done = clean_one_file(Path::new(&path), &backup);
                    (id, path, done)
                })
                .collect::<Vec<_>>()
        })
        .await?;
        let mut written = Vec::new();
        let (mut cleaned, mut failed) = (0, 0);
        for (id, path, done) in results {
            match done {
                Ok(Some(out)) => {
                    let before = serde_json::json!({
                        "tag": out.tag_before,
                        "sidecar": out.saved_sidecar,
                    })
                    .to_string();
                    state
                        .store
                        .record_file_edit(&NewFileEdit {
                            batch,
                            track_id: Some(id),
                            path: &path,
                            kind: "lyrics",
                            before: &before,
                            after: "{}",
                            size: out.size,
                            mtime: out.mtime,
                            made_by: Some(user_id),
                        })
                        .await?;
                    crate::lyrics::store_found(&state.store, id, out.mtime, out.fresh.as_ref())
                        .await?;
                    if out.instrumental {
                        state.store.mark_instrumental(id).await?;
                    }
                    written.push(path);
                    cleaned += 1;
                }
                Ok(None) => {}
                Err(e) => {
                    failed += 1;
                    tracing::debug!("couldn't clean lyrics in {path}: {e}");
                }
            }
        }
        if !written.is_empty() {
            djinn_library::reread(&state.store, &library_roots, &state.art_dir, &written).await?;
        }
        if let Ok(mut p) = state.scan.lyrics_clean.progress.lock() {
            p.done += chunk.len();
            p.cleaned += cleaned;
            p.failed += failed;
            p.view_only += view_only.len();
            if p.cleaned > 0 {
                p.batch = Some(batch);
            }
        }
    }
    Ok(())
}

/// Cleans one file: takes junk out of its lyrics tag and `.lrc`, keeping any
/// real words. `None` when there was nothing to change. The original tag text
/// and a copy of the original `.lrc` are kept for undo.
fn clean_one_file(file: &Path, backup: &Path) -> Result<Option<CleanOutcome>, String> {
    use djinn_library::lyrics as found;
    use djinn_library::write;

    let tag_before = write::read_lyrics_raw(file)?;
    let tag = tag_before.as_deref().map(found::clean_junk);
    let sidecar = found::sidecar(file);
    let side_text = sidecar
        .as_ref()
        .and_then(|p| std::fs::read(p).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned());
    let side = side_text.as_deref().map(found::clean_junk);

    let tag_junk = tag.as_ref().is_some_and(|c| c.junk.is_some());
    let side_junk = side.as_ref().is_some_and(|c| c.junk.is_some());
    if !tag_junk && !side_junk {
        return Ok(None);
    }
    let instrumental = tag.as_ref().is_some_and(|c| c.instrumental)
        || side.as_ref().is_some_and(|c| c.instrumental);

    let mut saved_sidecar = None;
    if side_junk {
        let sp = sidecar.as_ref().ok_or("the .lrc file vanished")?;
        if let Some(parent) = backup.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::copy(sp, backup).map_err(|e| e.to_string())?;
        saved_sidecar = Some(backup.to_string_lossy().into_owned());
        match side.and_then(|c| c.kept) {
            Some(words) => std::fs::write(sp, format!("{words}\n")).map_err(|e| e.to_string())?,
            None => std::fs::remove_file(sp).map_err(|e| e.to_string())?,
        }
    }
    if tag_junk {
        let kept = tag.and_then(|c| c.kept);
        write::replace_lyrics(file, kept.as_deref())?;
    }
    let (size, mtime) = crate::editor_api::stat(file).map_err(|e| e.to_string())?;
    Ok(Some(CleanOutcome {
        tag_before,
        saved_sidecar,
        instrumental,
        size,
        mtime,
        fresh: found::local(file),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gone(
        id: i64,
        path: &str,
        title: &str,
        size: i64,
        print: Option<&[u32]>,
    ) -> djinn_store::VanishedSong {
        djinn_store::VanishedSong {
            id,
            path: path.into(),
            title: title.into(),
            artist: Some("Kitchen Band".into()),
            album_artist: None,
            album: None,
            album_id: None,
            duration_ms: Some(200_000),
            size,
            removed_at: 1,
            print: print.map(|p| p.iter().flat_map(|v| v.to_le_bytes()).collect()),
        }
    }

    #[test]
    fn songs_that_only_moved_are_not_listed_as_gone() {
        let sound: Vec<u32> = (0..300u32).map(|i| i.wrapping_mul(2_654_435_761)).collect();
        let gone = vec![
            // Moved, retagged: same name, new size.
            gone(1, "/m/old/01 Morning.mp3", "Morning", 5_000, None),
            // Moved and renamed and retitled: only its sound says so.
            gone(2, "/m/old/track2.mp3", "Untitled", 6_000, Some(&sound)),
            // Really gone.
            gone(3, "/m/old/03 Cellar.mp3", "Cellar", 7_000, None),
        ];
        let present = vec![djinn_store::MovedFile {
            id: 10,
            path: "/m/new/01 Morning.mp3".into(),
            title: "Morning".into(),
            artist: Some("Kitchen Band".into()),
            album_artist: None,
            duration_ms: Some(200_500),
            size: 5_400,
        }];
        let prints = vec![(
            201_000,
            sound.iter().flat_map(|v| v.to_le_bytes()).collect(),
        )];
        let left = still_gone(gone, &present, prints);
        assert_eq!(
            left.iter().map(|r| r.track_id).collect::<Vec<_>>(),
            vec![Some(3)]
        );
    }

    /// Times the slow parts of the page over a COPY of a real database:
    /// `DJINN_CHECK_DB=<copy> cargo test --release -p djinn-server problems_timing -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "needs a copy of a database"]
    async fn problems_timing() {
        let Ok(db) = std::env::var("DJINN_CHECK_DB") else {
            return;
        };
        let mut state = AppState::for_tests().await;
        state.store = Store::open(Path::new(&db)).await.unwrap();
        let clock = std::time::Instant::now();
        let copies = crate::duplicates::current(&state).await.unwrap();
        println!(
            "copies: {} groups, {:?}",
            copies.groups.len(),
            clock.elapsed()
        );
        let clock = std::time::Instant::now();
        let gone = vanished(&state).await.unwrap();
        println!("missing: {} songs, {:?}", gone.len(), clock.elapsed());
        let clock = std::time::Instant::now();
        counts(&state, 0).await.unwrap();
        println!("counts with both known: {:?}", clock.elapsed());
        // An edit: the library changed, the sounds didn't.
        let id = state.store.library_track_ids().await.unwrap()[0];
        let change = djinn_store::TagChange {
            year: Some(Some(1999)),
            ..Default::default()
        };
        state.store.edit_tags(&[id], &change).await.unwrap();
        state.store.save_scanned(&[]).await.unwrap();
        *state.duplicates.lock().await = None;
        *VANISHED.lock().await = None;
        let clock = std::time::Instant::now();
        counts(&state, 0).await.unwrap();
        println!("counts after an edit: {:?}", clock.elapsed());
    }

    use crate::test_util::{call, get_body, session};
    use axum::http::{Method, StatusCode};
    use djinn_store::{Role, ScanProblem};

    #[test]
    fn csv_cells_are_quoted_and_defused() {
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_cell("=SUM(A1)"), "'=SUM(A1)");
    }

    #[tokio::test]
    async fn admins_see_problems_and_hide_kinds() {
        let state = AppState::for_tests().await;
        state
            .store
            .replace_walk_problems(&[ScanProblem {
                path: "/m/a.wma".into(),
                kind: ProblemKind::Unsupported,
                detail: "wma".into(),
            }])
            .await
            .unwrap();
        let admin = session(&state, "ana", Role::Admin).await;
        let listener = session(&state, "lu", Role::User).await;

        let (status, _) = get_body(&state, "/api/library/problems", &listener).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, body) = get_body(&state, "/api/library/problems", &admin).await;
        assert_eq!(status, StatusCode::OK);
        let summary: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(summary["trouble"], 1);

        let (_, body) = get_body(&state, "/api/library/problems/unsupported", &admin).await;
        let items: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(items[0]["path"], "/m/a.wma");

        let (status, _) = get_body(&state, "/api/library/problems/nonsense", &admin).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, _) = call(
            &state,
            Method::PUT,
            "/api/library/problems/hidden",
            Some(r#"{"kinds":["unsupported"]}"#),
            Some(&admin),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (_, body) = get_body(&state, "/api/library/problems", &admin).await;
        let summary: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(summary["trouble"], 0);

        let (status, body) = get_body(&state, "/api/library/problems.csv", &admin).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("unsupported,/m/a.wma,wma"));
    }

    #[tokio::test]
    async fn listeners_report_songs_and_admins_clear_them() {
        let state = AppState::for_tests().await;
        state
            .store
            .save_scanned(&[djinn_store::ScannedTrack {
                path: "/m/s.mp3".into(),
                title: "S".into(),
                ..Default::default()
            }])
            .await
            .unwrap();
        let id = state.store.library_track_ids().await.unwrap()[0];
        let admin = session(&state, "ana", Role::Admin).await;
        let listener = session(&state, "lu", Role::User).await;
        let path = format!("/api/tracks/{id}/report");

        let (status, _) = call(
            &state,
            Method::POST,
            &path,
            Some(r#"{"reason":"nonsense"}"#),
            Some(&listener),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = call(
            &state,
            Method::POST,
            &path,
            Some(r#"{"reason":"wrong_cover","note":"  it's the single  "}"#),
            Some(&listener),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, _) = call(
            &state,
            Method::POST,
            "/api/tracks/999/report",
            Some(r#"{"reason":"other"}"#),
            Some(&listener),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (_, body) = get_body(&state, "/api/library/problems/reported", &admin).await;
        assert!(body.contains("wrong_cover\\u001fit's the single"), "{body}");

        let clear = format!("/api/library/reports/{id}");
        let (status, _) = call(&state, Method::DELETE, &clear, None, Some(&listener)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = call(&state, Method::DELETE, &clear, None, Some(&admin)).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (_, body) = get_body(&state, "/api/library/problems/reported", &admin).await;
        assert_eq!(body, "[]");
    }
}
