//! MilkDrop presets an admin added: `.milk` files in `<db dir>/milkdrop/`,
//! put there by hand or uploaded in Admin > Visualizers (one file, or a zip
//! of a whole pack). In the rotation they're `milk:added:<name>`, the file's
//! name without `.milk`. Screens fetch a preset's text and draw it in the
//! sealed MilkDrop frame; nothing here runs it.
//!
//! Names come from the folder, never joined from a request: a request's name
//! is looked up among the files there.

use std::io::Read;
use std::path::{Path, PathBuf};

use axum::extract::{DefaultBodyLimit, Path as UrlPath, Query, State};
use axum::http::{header, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::auth::AdminUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Style prefix of an added preset.
pub const ADDED: &str = "milk:added:";
/// The folder beside the database.
const FOLDER: &str = "milkdrop";
/// The largest preset file (real ones are a few to a few dozen KB).
pub const MAX_PRESET_BYTES: u64 = 512 * 1024;
/// The largest upload (a zip of a pack).
const MAX_UPLOAD: usize = 150 * 1024 * 1024;
/// The most files a zip may hold, and presets in all.
const MAX_ENTRIES: usize = 50_000;
const MAX_PRESETS: usize = 50_000;

/// Whether `name` can be an added preset's name: a plain file name any
/// computer can keep (no folders, nothing Windows refuses, no hidden files).
pub fn name_ok(name: &str) -> bool {
    (1..=150).contains(&name.chars().count())
        && name.len() <= 200
        && !name.starts_with(['.', ' '])
        && !name.ends_with(['.', ' '])
        && name.chars().all(|c| {
            !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
}

/// Whether a style is an added preset with a name that can be one.
pub fn is_added(style: &str) -> bool {
    style.strip_prefix(ADDED).is_some_and(name_ok)
}

pub fn folder(state: &AppState) -> PathBuf {
    crate::backup::data_dir(state).join(FOLDER)
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Added {
    pub name: String,
    pub bytes: u64,
}

/// The presets in the folder, by name (ignoring case).
pub fn list(dir: &Path) -> Vec<Added> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<Added> = entries
        .flatten()
        .filter_map(|entry| {
            let file_name = entry.file_name().into_string().ok()?;
            let name = preset_name(&file_name)?;
            let meta = entry.metadata().ok()?;
            (meta.is_file() && meta.len() <= MAX_PRESET_BYTES).then(|| Added {
                name: name.to_owned(),
                bytes: meta.len(),
            })
        })
        .take(MAX_PRESETS)
        .collect();
    found.sort_by_key(|a| (a.name.to_lowercase(), a.name.clone()));
    found
}

/// `Name.milk` (any case) to `Name`, when it can be a preset's name.
fn preset_name(file_name: &str) -> Option<&str> {
    let dot = file_name.rfind('.')?;
    let (name, ext) = file_name.split_at(dot);
    (ext.eq_ignore_ascii_case(".milk") && name_ok(name)).then_some(name)
}

/// One preset's text, found by name among the folder's files.
pub fn read(dir: &Path, name: &str) -> Option<String> {
    if !name_ok(name) {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    let path = entries.flatten().find_map(|entry| {
        let file_name = entry.file_name().into_string().ok()?;
        (preset_name(&file_name)? == name).then(|| entry.path())
    })?;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_PRESET_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_PRESET_BYTES {
        return None;
    }
    // Older presets are often Windows-1252; their odd letters sit in comments.
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Whether some bytes look like a MilkDrop preset: text with a `[preset`
/// section or the version line.
fn looks_like_preset(bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.len() as u64 > MAX_PRESET_BYTES || bytes.contains(&0) {
        return false;
    }
    let text = String::from_utf8_lossy(bytes).to_lowercase();
    text.contains("[preset") || text.contains("milkdrop_preset_version")
}

/// Saves one preset (beside, then renamed over, so a screen never reads half).
fn save(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let partial = dir.join(format!(".{name}.part"));
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, dir.join(format!("{name}.milk")))
}

#[derive(Debug, Default, Serialize, PartialEq)]
pub struct AddReport {
    pub added: usize,
    pub replaced: usize,
    /// Files that weren't presets or had a name that can't be kept.
    pub skipped: usize,
    pub names: Vec<String>,
}

/// Adds an upload: one `.milk` file, or every preset in a zip (folders in
/// it flattened; the last of two with one name wins).
pub fn add(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<AddReport, String> {
    let mut report = AddReport::default();
    let mut existing: std::collections::HashSet<String> =
        list(dir).into_iter().map(|a| a.name).collect();
    let mut keep = |name: &str, data: &[u8], report: &mut AddReport| -> Result<(), String> {
        if !name_ok(name) || !looks_like_preset(data) {
            report.skipped += 1;
            return Ok(());
        }
        if !existing.contains(name) && existing.len() >= MAX_PRESETS {
            return Err(format!("DJINN keeps at most {MAX_PRESETS} presets"));
        }
        save(dir, name, data).map_err(|e| format!("couldn't save {name}: {e}"))?;
        if existing.insert(name.to_owned()) {
            report.added += 1;
        } else {
            report.replaced += 1;
        }
        report.names.push(name.to_owned());
        Ok(())
    };
    let lower = file_name.to_lowercase();
    if lower.ends_with(".zip") {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| format!("that isn't a zip DJINN can read: {e}"))?;
        if archive.len() > MAX_ENTRIES {
            return Err(format!(
                "that zip holds {} files; the most is {MAX_ENTRIES}",
                archive.len()
            ));
        }
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
            if entry.is_dir() {
                continue;
            }
            let path = String::from_utf8_lossy(entry.name_raw()).into_owned();
            let base = path.rsplit(['/', '\\']).next().unwrap_or("");
            if path.to_lowercase().split('/').any(|p| p == "__macosx") {
                continue;
            }
            let Some(name) = preset_name(base) else {
                if !base.is_empty() && base.to_lowercase().ends_with(".milk") {
                    report.skipped += 1;
                }
                continue;
            };
            // Read at most one byte past the limit, whatever the zip claims.
            let mut data = Vec::new();
            (&mut entry)
                .take(MAX_PRESET_BYTES + 1)
                .read_to_end(&mut data)
                .map_err(|e| format!("couldn't read {path}: {e}"))?;
            let name = name.to_owned();
            keep(&name, &data, &mut report)?;
        }
        if report.added + report.replaced == 0 {
            return Err("that zip holds no MilkDrop presets (.milk files)".into());
        }
    } else {
        let base = file_name.rsplit(['/', '\\']).next().unwrap_or("");
        let name = preset_name(base)
            .ok_or("a preset is a .milk file (or a zip of them) with a plain name")?;
        if !looks_like_preset(bytes) {
            return Err("that file isn't a MilkDrop preset".into());
        }
        keep(name, bytes, &mut report)?;
    }
    Ok(report)
}

/// Admin's routes; the screens' are in `tv_api.rs`, `nodes.rs` and
/// `node_mode.rs`, through `text_response`.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/visuals/milkdrop",
            get(get_list)
                .post(upload)
                .layer(DefaultBodyLimit::max(MAX_UPLOAD)),
        )
        .route("/visuals/milkdrop/{name}", get(get_text).delete(remove))
}

async fn in_folder<T: Send + 'static>(
    state: &AppState,
    work: impl FnOnce(PathBuf) -> T + Send + 'static,
) -> ApiResult<T> {
    let dir = folder(state);
    Ok(tokio::task::spawn_blocking(move || work(dir))
        .await
        .map_err(anyhow::Error::from)?)
}

async fn get_list(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<Vec<Added>>> {
    Ok(Json(in_folder(&state, |dir| list(&dir)).await?))
}

/// The presets for a screen (the same list, without the admin check).
pub async fn screen_list(state: &AppState) -> ApiResult<Vec<Added>> {
    in_folder(state, |dir| list(&dir)).await
}

/// A preset's text as a response, for Admin and the screens.
pub async fn text_response(state: &AppState, name: String) -> ApiResult<Response> {
    let text = in_folder(state, move |dir| read(&dir, &name))
        .await?
        .ok_or_else(ApiError::not_found)?;
    let mut response = text.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    Ok(response)
}

async fn get_text(
    _: AdminUser,
    State(state): State<AppState>,
    UrlPath(name): UrlPath<String>,
) -> ApiResult<Response> {
    text_response(&state, name).await
}

#[derive(Deserialize)]
struct UploadQuery {
    name: String,
}

async fn upload(
    _: AdminUser,
    State(state): State<AppState>,
    Query(query): Query<UploadQuery>,
    body: axum::body::Bytes,
) -> ApiResult<Json<AddReport>> {
    let report = in_folder(&state, move |dir| add(&dir, &query.name, &body))
        .await?
        .map_err(ApiError::bad_request)?;
    tracing::info!(
        added = report.added,
        replaced = report.replaced,
        skipped = report.skipped,
        "MilkDrop presets added"
    );
    Ok(Json(report))
}

async fn remove(
    _: AdminUser,
    State(state): State<AppState>,
    UrlPath(name): UrlPath<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let gone = in_folder(&state, move |dir| {
        if !name_ok(&name) {
            return false;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return false;
        };
        let path = entries.flatten().find_map(|entry| {
            let file_name = entry.file_name().into_string().ok()?;
            (preset_name(&file_name)? == name).then(|| entry.path())
        });
        path.is_some_and(|p| std::fs::remove_file(p).is_ok())
    })
    .await?;
    if !gone {
        return Err(ApiError::not_found());
    }
    Ok(Json(serde_json::json!({ "removed": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const PRESET: &[u8] = b"[preset00]\nzoom=1.0\nper_frame_1=wave_r = 0.5;\n";

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("djinn-milk-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names_are_plain_file_names() {
        assert!(name_ok("Geiss - Swirl 2"));
        assert!(name_ok("Flexi, martin + geiss - dedicated (remix) & more!"));
        assert!(!name_ok(""));
        assert!(!name_ok(".hidden"));
        assert!(!name_ok("../up"));
        assert!(!name_ok("a/b"));
        assert!(!name_ok("a\\b"));
        assert!(!name_ok("c:thing"));
        assert!(!name_ok("trailing."));
        assert!(!name_ok("tab\there"));
        assert!(is_added("milk:added:Geiss - Swirl"));
        assert!(!is_added("milk:added:../x"));
        assert!(!is_added("milk:warp"));
    }

    #[test]
    fn one_preset_is_added_listed_read_and_replaced() {
        let dir = temp_dir("one");
        let report = add(&dir, "Neon Rain.milk", PRESET).unwrap();
        assert_eq!((report.added, report.replaced), (1, 0));
        assert_eq!(add(&dir, "Neon Rain.MILK", PRESET).unwrap().replaced, 1);
        assert!(add(&dir, "notes.txt", PRESET).is_err());
        assert!(add(&dir, "fake.milk", b"hello").is_err());
        assert!(add(&dir, "nul.milk", b"[preset00]\0").is_err());
        let listed = list(&dir);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Neon Rain");
        assert_eq!(read(&dir, "Neon Rain").unwrap().as_bytes(), PRESET);
        assert!(read(&dir, "../Neon Rain").is_none());
        assert!(read(&dir, "Other").is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_zip_pack_adds_every_preset_in_it() {
        let dir = temp_dir("zip");
        let mut zipped = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut zipped));
            let options = zip::write::SimpleFileOptions::default();
            for (path, data) in [
                ("pack/One.milk", PRESET),
                ("pack/deeper/Two.milk", PRESET),
                ("pack/readme.txt", b"hi".as_slice()),
                ("pack/Broken.milk", b"not a preset".as_slice()),
                ("__MACOSX/pack/._One.milk", PRESET),
            ] {
                zip.start_file(path, options).unwrap();
                zip.write_all(data).unwrap();
            }
            zip.finish().unwrap();
        }
        let report = add(&dir, "Pack.zip", &zipped).unwrap();
        assert_eq!((report.added, report.skipped), (2, 1));
        let names: Vec<_> = list(&dir).into_iter().map(|a| a.name).collect();
        assert_eq!(names, ["One", "Two"]);
        assert!(add(&dir, "empty.zip", b"PK nope").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
