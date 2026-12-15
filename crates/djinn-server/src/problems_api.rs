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
        .route("/library/problems/measure", post(measure))
        .route(
            "/library/problems/clean-lyrics",
            post(clean_lyrics).get(clean_status),
        )
        .route("/library/problems/{kind}", get(list))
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
    if !state
        .store
        .report_song(id, user.id, &body.reason, note.as_deref())
        .await?
    {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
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
    for (kind, count) in &mut counts {
        if *kind == ProblemKind::Duplicates {
            *count = i64::try_from(copies).unwrap_or(i64::MAX);
        }
    }
    *cache = Some((djinn_store::now_ms(), counts.clone()));
    Ok(counts)
}

/// A page of a kind's rows. Duplicates come from the server's groups of
/// copies, the rest from the store.
pub async fn items(
    state: &AppState,
    kind: ProblemKind,
    offset: i64,
    limit: i64,
) -> anyhow::Result<Vec<ProblemItem>> {
    if kind != ProblemKind::Duplicates {
        return Ok(state.store.problems(kind, offset, limit).await?);
    }
    let rows = crate::duplicates::current(state).await?.problem_rows();
    let skip = usize::try_from(offset).unwrap_or(0);
    let take = usize::try_from(limit).unwrap_or(0);
    Ok(rows.into_iter().skip(skip).take(take).collect())
}

async fn summary(
    _: AdminUser,
    State(state): State<AppState>,
    Query(q): Query<SummaryQuery>,
) -> ApiResult<Json<Summary>> {
    let hidden = hidden(&state.store).await?;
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

async fn list(
    _: AdminUser,
    State(state): State<AppState>,
    RoutePath(kind): RoutePath<String>,
    Query(page): Query<Page>,
) -> ApiResult<Json<Vec<ProblemItem>>> {
    let kind = ProblemKind::parse(&kind).ok_or_else(ApiError::not_found)?;
    let limit = page.limit.unwrap_or(PAGE).clamp(1, MAX_PAGE);
    Ok(Json(items(&state, kind, page.offset, limit).await?))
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
            let page = items(&state, kind, offset, MAX_PAGE).await?;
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
