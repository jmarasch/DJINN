//! MilkDrop presets an admin added: `.milk` files in `<db dir>/milkdrop/`,
//! put there by hand or uploaded in Admin > Visualizers (one file, or a zip
//! of a whole pack). In the rotation they're `milk:added:<name>`, the file's
//! name without `.milk`. Screens fetch a preset's text and draw it in the
//! sealed MilkDrop frame; nothing here runs it.
//!
//! Presets are kept in groups: folders inside the milkdrop folder, up to
//! `MAX_DEPTH` deep (a pack, its folders, theirs). A zip's own folders become
//! groups under the pack's name. A preset's name is still unique across every
//! group, so a rotation never needs to know where a preset is kept, and moving
//! one leaves it in the rotation.
//!
//! Thumbnails are drawn by the browser (only it can run a preset) and kept
//! in `.thumbs/<name>.jpg`, so a pack of thousands isn't drawn again on every
//! visit; one older than its preset's file counts as missing. A preset the
//! browser couldn't draw is kept as an empty thumbnail, so it isn't tried
//! on every visit.
//!
//! Names come from the folder, never joined from a request: a request's name
//! is looked up among the files there, and a group's path is checked part by
//! part before it's joined.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use axum::extract::{DefaultBodyLimit, Path as UrlPath, Query, State};
use axum::http::{header, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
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
/// The thumbnails' folder inside the milkdrop folder (hidden, so never a
/// group).
const THUMBS: &str = ".thumbs";
/// The largest thumbnail kept (they're small JPEGs, a few dozen KB).
const MAX_THUMB_BYTES: usize = 256 * 1024;
/// How deep groups go: a pack, its folders and theirs. Deeper folders in a
/// zip land in the deepest group allowed.
pub const MAX_DEPTH: usize = 3;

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
    /// The group it's kept in, its parts joined with `/`; empty for none.
    pub group: String,
    pub bytes: u64,
    /// When its kept thumbnail was made (seconds), if there's one as new as
    /// the preset; screens address it with this so browsers can keep it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumb: Option<u64>,
    /// The browser couldn't draw it (until the preset changes).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_thumb: bool,
}

/// A preset found on disk.
struct Found {
    name: String,
    group: String,
    path: PathBuf,
    bytes: u64,
}

/// Every preset in the folder and its groups. The first of two with one
/// name counts (only hand copying makes twins).
fn walk(dir: &Path) -> Vec<Found> {
    search(dir, None)
}

/// Where a preset is kept, found by name.
fn find(dir: &Path, name: &str) -> Option<Found> {
    if !name_ok(name) {
        return None;
    }
    search(dir, Some(name)).pop()
}

/// The presets in the folder and its groups, or only the one named `want`
/// (which reads no other file's size and stops when found).
fn search(dir: &Path, want: Option<&str>) -> Vec<Found> {
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut folders = vec![(dir.to_path_buf(), Vec::<String>::new())];
    while let Some((at, parts)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if found.len() >= MAX_PRESETS {
                break;
            }
            let Ok(file_name) = entry.file_name().into_string() else {
                continue;
            };
            // Links aren't followed: a folder can't lead out or round.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if parts.len() < MAX_DEPTH && name_ok(&file_name) {
                    let mut deeper = parts.clone();
                    deeper.push(file_name);
                    folders.push((entry.path(), deeper));
                }
                continue;
            }
            let Some(name) = preset_name(&file_name) else {
                continue;
            };
            if want.is_some_and(|w| w != name) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if kind.is_file() && meta.len() <= MAX_PRESET_BYTES && seen.insert(name.to_owned()) {
                found.push(Found {
                    name: name.to_owned(),
                    group: parts.join("/"),
                    path: entry.path(),
                    bytes: meta.len(),
                });
                if want.is_some() {
                    return found;
                }
            }
        }
    }
    found
}

/// Seconds since 1970 a file was last changed.
fn changed_at(path: &Path) -> Option<u64> {
    let at = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(at.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs())
}

fn thumb_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(THUMBS).join(format!("{name}.jpg"))
}

/// A preset's kept thumbnail's time and whether it's a picture (not the
/// mark of one that couldn't be drawn), if it's as new as the preset.
fn fresh_thumb(dir: &Path, found: &Found) -> Option<(u64, bool)> {
    let meta = std::fs::metadata(thumb_path(dir, &found.name)).ok()?;
    let made = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    (made >= changed_at(&found.path)?).then_some((made, meta.len() > 0))
}

/// The presets in the folder, by name (ignoring case).
pub fn list(dir: &Path) -> Vec<Added> {
    let mut found: Vec<Added> = walk(dir)
        .into_iter()
        .map(|f| {
            let kept = fresh_thumb(dir, &f);
            Added {
                thumb: kept.filter(|k| k.1).map(|k| k.0),
                no_thumb: kept.is_some_and(|k| !k.1),
                name: f.name,
                group: f.group,
                bytes: f.bytes,
            }
        })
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

/// A group as typed or as a zip's folders: parts split on `/` or `\`, each
/// tidied (spaces trimmed, characters a folder can't have dropped), empty
/// ones left out, at most `MAX_DEPTH`. `None` when a part can't be a folder.
pub fn clean_group(group: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in group.split(['/', '\\']) {
        let tidy: String = part
            .chars()
            .filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
            .collect();
        let tidy = tidy.trim().trim_end_matches('.').trim();
        if tidy.is_empty() {
            continue;
        }
        if !name_ok(tidy) {
            return None;
        }
        parts.push(tidy.to_owned());
    }
    parts.truncate(MAX_DEPTH);
    Some(parts.join("/"))
}

/// A clean group's folder (the milkdrop folder itself for none).
fn group_dir(dir: &Path, group: &str) -> PathBuf {
    group
        .split('/')
        .filter(|p| !p.is_empty())
        .fold(dir.to_path_buf(), |at, part| at.join(part))
}

/// Whether `group` is `of` or inside it.
fn within(group: &str, of: &str) -> bool {
    of.is_empty()
        || group == of
        || group
            .strip_prefix(of)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// One preset's text, found by name among the folder's files.
pub fn read(dir: &Path, name: &str) -> Option<String> {
    let found = find(dir, name)?;
    let mut bytes = Vec::new();
    std::fs::File::open(found.path)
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

/// Saves one preset in a group (beside, then renamed over, so a screen never
/// reads half).
fn save(dir: &Path, group: &str, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let at = group_dir(dir, group);
    std::fs::create_dir_all(&at)?;
    let partial = at.join(format!(".{name}.part"));
    std::fs::write(&partial, bytes)?;
    let path = at.join(format!("{name}.milk"));
    std::fs::rename(&partial, &path)?;
    Ok(path)
}

/// Takes away group folders left with nothing in them (not the milkdrop
/// folder itself).
fn prune(dir: &Path) {
    fn empty_out(at: &Path, depth: usize) -> bool {
        let Ok(entries) = std::fs::read_dir(at) else {
            return false;
        };
        let mut empty = true;
        for entry in entries.flatten() {
            let is_dir = entry.file_type().is_ok_and(|k| k.is_dir());
            let thumbs = depth == 0 && entry.file_name() == THUMBS;
            if is_dir && !thumbs && depth < MAX_DEPTH && empty_out(&entry.path(), depth + 1) {
                let _ = std::fs::remove_dir(entry.path());
            } else {
                empty = false;
            }
        }
        empty
    }
    empty_out(dir, 0);
}

/// A preset's kept thumbnail, if it's as new as the preset.
pub fn read_thumb(dir: &Path, name: &str) -> Option<Vec<u8>> {
    let found = find(dir, name)?;
    fresh_thumb(dir, &found)?.1.then_some(())?;
    let bytes = std::fs::read(thumb_path(dir, name)).ok()?;
    (bytes.len() <= MAX_THUMB_BYTES).then_some(bytes)
}

/// Keeps a thumbnail a browser drew for a preset that's there (nothing for
/// one it couldn't draw); returns its time.
pub fn save_thumb(dir: &Path, name: &str, jpeg: &[u8]) -> Result<u64, String> {
    if jpeg.len() > MAX_THUMB_BYTES || !(jpeg.is_empty() || jpeg.starts_with(&[0xFF, 0xD8, 0xFF])) {
        return Err("a thumbnail is a small JPEG".into());
    }
    find(dir, name).ok_or("no such preset")?;
    let at = dir.join(THUMBS);
    std::fs::create_dir_all(&at).map_err(|e| e.to_string())?;
    let partial = at.join(format!(".{name}.part"));
    let path = thumb_path(dir, name);
    std::fs::write(&partial, jpeg)
        .and_then(|()| std::fs::rename(&partial, &path))
        .map_err(|e| format!("couldn't keep the thumbnail: {e}"))?;
    changed_at(&path).ok_or_else(|| "couldn't keep the thumbnail".into())
}

/// Forgets a preset's thumbnail.
fn drop_thumb(dir: &Path, name: &str) {
    let _ = std::fs::remove_file(thumb_path(dir, name));
}

#[derive(Debug, Default, Serialize, PartialEq)]
pub struct AddReport {
    pub added: usize,
    pub replaced: usize,
    /// Files that weren't presets or had a name that can't be kept.
    pub skipped: usize,
    pub names: Vec<String>,
}

/// A pack's group from its zip's name: `presets-cream-of-the-crop-master.zip`
/// is "Cream of the crop".
fn pack_name(file_name: &str) -> String {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut stem = base.get(..base.len().saturating_sub(4)).unwrap_or("");
    for end in ["-master", "-main", "_master", "_main"] {
        if let Some(cut) = stem.strip_suffix(end) {
            stem = cut;
        }
    }
    let lower = stem.to_lowercase();
    if lower.starts_with("presets-") || lower.starts_with("presets_") {
        stem = &stem[8..];
    }
    let spaced = stem.replace(['-', '_'], " ");
    let spaced = spaced.trim();
    let mut letters = spaced.chars();
    match letters.next() {
        None => "Pack".to_owned(),
        Some(first) => first.to_uppercase().chain(letters).collect(),
    }
}

/// Pictures some presets draw with, which come in packs of their own.
fn is_picture(path: &str) -> bool {
    let lower = path.to_lowercase();
    [".jpg", ".jpeg", ".png", ".bmp", ".tga", ".dds", ".gif"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// Adds an upload into a group: one `.milk` file, or every preset in a zip,
/// each in a group named after the pack and the zip's folders under it (a
/// folder that holds all of the zip, as GitHub's downloads have, is left
/// out). A preset with the name of one kept elsewhere replaces it.
pub fn add(dir: &Path, file_name: &str, bytes: &[u8], group: &str) -> Result<AddReport, String> {
    let group = clean_group(group).ok_or("that group's name can't be a folder")?;
    let mut report = AddReport::default();
    let mut existing: HashMap<String, PathBuf> =
        walk(dir).into_iter().map(|f| (f.name, f.path)).collect();
    let mut keep =
        |name: &str, group: &str, data: &[u8], report: &mut AddReport| -> Result<(), String> {
            if !name_ok(name) || !looks_like_preset(data) {
                report.skipped += 1;
                return Ok(());
            }
            if !existing.contains_key(name) && existing.len() >= MAX_PRESETS {
                return Err(format!("DJINN keeps at most {MAX_PRESETS} presets"));
            }
            let path =
                save(dir, group, name, data).map_err(|e| format!("couldn't save {name}: {e}"))?;
            match existing.insert(name.to_owned(), path.clone()) {
                Some(old) => {
                    if old != path {
                        let _ = std::fs::remove_file(old);
                    }
                    report.replaced += 1;
                }
                None => report.added += 1,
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
        // First the presets' places, to see whether one folder holds them all.
        let mut presets: Vec<(usize, Vec<String>, String)> = Vec::new();
        let mut pictures = 0;
        for index in 0..archive.len() {
            let entry = archive.by_index_raw(index).map_err(|e| e.to_string())?;
            if entry.is_dir() {
                continue;
            }
            let path = String::from_utf8_lossy(entry.name_raw()).replace('\\', "/");
            if path.to_lowercase().split('/').any(|p| p == "__macosx") {
                continue;
            }
            let mut parts: Vec<String> = path
                .split('/')
                .filter(|p| !p.is_empty())
                .map(str::to_owned)
                .collect();
            let base = parts.pop().unwrap_or_default();
            if preset_name(&base).is_some() {
                presets.push((index, parts, base));
            } else if base.to_lowercase().ends_with(".milk") {
                report.skipped += 1;
            } else if is_picture(&base) {
                pictures += 1;
            }
        }
        let shared = presets
            .first()
            .and_then(|(_, parts, _)| parts.first().cloned());
        let drop_first = shared.is_some_and(|first| {
            presets
                .iter()
                .all(|(_, parts, _)| parts.first() == Some(&first))
        });
        let pack = pack_name(file_name);
        for (index, mut parts, base) in presets {
            if drop_first {
                parts.remove(0);
            }
            let mut place = vec![group.clone(), pack.clone()];
            place.extend(parts);
            let place = clean_group(&place.join("/")).unwrap_or_else(|| {
                clean_group(&format!("{group}/{pack}")).unwrap_or_else(|| group.clone())
            });
            let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
            // Read at most one byte past the limit, whatever the zip claims.
            let mut data = Vec::new();
            (&mut entry)
                .take(MAX_PRESET_BYTES + 1)
                .read_to_end(&mut data)
                .map_err(|e| format!("couldn't read {base}: {e}"))?;
            let name = preset_name(&base).unwrap_or_default().to_owned();
            keep(&name, &place, &data, &mut report)?;
        }
        if report.added + report.replaced == 0 {
            return Err(if pictures > 0 {
                "that zip holds pictures (textures some presets draw with), not presets \
                 (.milk files); DJINN doesn't use textures yet"
                    .into()
            } else {
                "that zip holds no MilkDrop presets (.milk files)".into()
            });
        }
    } else {
        let base = file_name.rsplit(['/', '\\']).next().unwrap_or("");
        let name = preset_name(base)
            .ok_or("a preset is a .milk file (or a zip of them) with a plain name")?;
        if !looks_like_preset(bytes) {
            return Err("that file isn't a MilkDrop preset".into());
        }
        keep(name, &group, bytes, &mut report)?;
    }
    Ok(report)
}

/// Moves presets into a group (made if new); returns how many moved.
pub fn move_to(dir: &Path, names: &[String], group: &str) -> Result<usize, String> {
    let group = clean_group(group).ok_or("that group's name can't be a folder")?;
    let wanted: std::collections::HashSet<&str> = names.iter().map(String::as_str).collect();
    let mut moved = 0;
    for found in walk(dir) {
        if !wanted.contains(found.name.as_str()) || found.group == group {
            continue;
        }
        let at = group_dir(dir, &group);
        std::fs::create_dir_all(&at).map_err(|e| format!("couldn't make the group: {e}"))?;
        std::fs::rename(&found.path, at.join(format!("{}.milk", found.name)))
            .map_err(|e| format!("couldn't move {}: {e}", found.name))?;
        moved += 1;
    }
    prune(dir);
    Ok(moved)
}

/// Renames a group (its groups go with it); onto another group's name, the
/// two are joined. Returns how many presets moved.
pub fn rename_group(dir: &Path, from: &str, to: &str) -> Result<usize, String> {
    let from = clean_group(from)
        .filter(|g| !g.is_empty())
        .ok_or("no such group")?;
    let to = clean_group(to)
        .filter(|g| !g.is_empty())
        .ok_or("a group needs a name a folder can have")?;
    if to == from {
        return Ok(0);
    }
    if within(&to, &from) {
        return Err("a group can't go inside itself".into());
    }
    let mut moved = 0;
    for found in walk(dir) {
        if !within(&found.group, &from) {
            continue;
        }
        let rest = &found.group[from.len()..];
        let place = clean_group(&format!("{to}{rest}")).unwrap_or_else(|| to.clone());
        let at = group_dir(dir, &place);
        std::fs::create_dir_all(&at).map_err(|e| format!("couldn't make the group: {e}"))?;
        std::fs::rename(&found.path, at.join(format!("{}.milk", found.name)))
            .map_err(|e| format!("couldn't move {}: {e}", found.name))?;
        moved += 1;
    }
    prune(dir);
    if moved == 0 {
        return Err("no such group".into());
    }
    Ok(moved)
}

/// Removes a group and every preset in it; returns the presets' names.
pub fn remove_group(dir: &Path, group: &str) -> Result<Vec<String>, String> {
    let group = clean_group(group)
        .filter(|g| !g.is_empty())
        .ok_or("no such group")?;
    let mut gone = Vec::new();
    for found in walk(dir) {
        if within(&found.group, &group) && std::fs::remove_file(&found.path).is_ok() {
            drop_thumb(dir, &found.name);
            gone.push(found.name);
        }
    }
    prune(dir);
    Ok(gone)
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
        .route(
            "/visuals/milkdrop/{name}/thumb",
            get(get_thumb)
                .put(put_thumb)
                .layer(DefaultBodyLimit::max(MAX_THUMB_BYTES)),
        )
        .route(
            "/visuals/milkdrop-groups",
            axum::routing::delete(delete_group),
        )
        .route("/visuals/milkdrop-groups/move", post(move_presets))
        .route("/visuals/milkdrop-groups/rename", post(rename))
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
    /// The group to add into; empty or missing for none.
    #[serde(default)]
    group: String,
}

async fn upload(
    _: AdminUser,
    State(state): State<AppState>,
    Query(query): Query<UploadQuery>,
    body: axum::body::Bytes,
) -> ApiResult<Json<AddReport>> {
    let report = in_folder(&state, move |dir| {
        add(&dir, &query.name, &body, &query.group)
    })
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
        let gone = find(&dir, &name).is_some_and(|f| std::fs::remove_file(f.path).is_ok());
        if gone {
            drop_thumb(&dir, &name);
        }
        prune(&dir);
        gone
    })
    .await?;
    if !gone {
        return Err(ApiError::not_found());
    }
    Ok(Json(serde_json::json!({ "removed": true })))
}

async fn get_thumb(
    _: AdminUser,
    State(state): State<AppState>,
    UrlPath(name): UrlPath<String>,
) -> ApiResult<Response> {
    let jpeg = in_folder(&state, move |dir| read_thumb(&dir, &name))
        .await?
        .ok_or_else(ApiError::not_found)?;
    let mut response = jpeg.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    // Addressed with its time, so a new one has a new address.
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=31536000, immutable"),
    );
    Ok(response)
}

async fn put_thumb(
    _: AdminUser,
    State(state): State<AppState>,
    UrlPath(name): UrlPath<String>,
    body: axum::body::Bytes,
) -> ApiResult<Json<serde_json::Value>> {
    let made = in_folder(&state, move |dir| save_thumb(&dir, &name, &body))
        .await?
        .map_err(ApiError::bad_request)?;
    Ok(Json(serde_json::json!({ "thumb": made })))
}

#[derive(Deserialize)]
struct MoveBody {
    names: Vec<String>,
    group: String,
}

async fn move_presets(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<MoveBody>,
) -> ApiResult<Json<serde_json::Value>> {
    let moved = in_folder(&state, move |dir| move_to(&dir, &body.names, &body.group))
        .await?
        .map_err(ApiError::bad_request)?;
    Ok(Json(serde_json::json!({ "moved": moved })))
}

#[derive(Deserialize)]
struct RenameBody {
    from: String,
    to: String,
}

async fn rename(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<RenameBody>,
) -> ApiResult<Json<serde_json::Value>> {
    let moved = in_folder(&state, move |dir| rename_group(&dir, &body.from, &body.to))
        .await?
        .map_err(ApiError::bad_request)?;
    Ok(Json(serde_json::json!({ "moved": moved })))
}

#[derive(Deserialize)]
struct GroupQuery {
    name: String,
}

async fn delete_group(
    _: AdminUser,
    State(state): State<AppState>,
    Query(query): Query<GroupQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let gone = in_folder(&state, move |dir| remove_group(&dir, &query.name))
        .await?
        .map_err(ApiError::bad_request)?;
    tracing::info!(removed = gone.len(), "MilkDrop group removed");
    Ok(Json(serde_json::json!({ "removed": gone })))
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

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zipped = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut zipped));
            let options = zip::write::SimpleFileOptions::default();
            for (path, data) in files {
                zip.start_file(*path, options).unwrap();
                zip.write_all(data).unwrap();
            }
            zip.finish().unwrap();
        }
        zipped
    }

    fn places(dir: &Path) -> Vec<(String, String)> {
        list(dir).into_iter().map(|a| (a.group, a.name)).collect()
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
    fn groups_are_tidied_and_never_leave_the_folder() {
        assert_eq!(clean_group("").as_deref(), Some(""));
        assert_eq!(
            clean_group(" Fractal / Nested ").as_deref(),
            Some("Fractal/Nested")
        );
        assert_eq!(clean_group("a\\b//c").as_deref(), Some("a/b/c"));
        assert_eq!(clean_group("a/b/c/d/e").as_deref(), Some("a/b/c"));
        assert_eq!(clean_group("What? Now:").as_deref(), Some("What Now"));
        assert_eq!(clean_group("../up").as_deref(), Some("up"));
        assert_eq!(clean_group("..").as_deref(), Some(""));
        assert!(clean_group(".hidden").is_none());
        assert!(within("a/b", "a") && within("a", "a") && within("x", ""));
        assert!(!within("ab", "a"));
        assert_eq!(
            pack_name("presets-cream-of-the-crop-master.zip"),
            "Cream of the crop"
        );
        assert_eq!(pack_name("My_Pack.ZIP"), "My Pack");
        assert_eq!(pack_name(".zip"), "Pack");
    }

    #[test]
    fn one_preset_is_added_listed_read_and_replaced() {
        let dir = temp_dir("one");
        let report = add(&dir, "Neon Rain.milk", PRESET, "").unwrap();
        assert_eq!((report.added, report.replaced), (1, 0));
        assert_eq!(add(&dir, "Neon Rain.MILK", PRESET, "").unwrap().replaced, 1);
        assert!(add(&dir, "notes.txt", PRESET, "").is_err());
        assert!(add(&dir, "fake.milk", b"hello", "").is_err());
        assert!(add(&dir, "nul.milk", b"[preset00]\0", "").is_err());
        assert!(add(&dir, "x.milk", PRESET, ".hidden").is_err());
        let listed = list(&dir);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Neon Rain");
        assert_eq!(read(&dir, "Neon Rain").unwrap().as_bytes(), PRESET);
        assert!(read(&dir, "../Neon Rain").is_none());
        assert!(read(&dir, "Other").is_none());
        // Added again into a group, it moves there rather than doubling.
        assert_eq!(
            add(&dir, "Neon Rain.milk", PRESET, "Calm")
                .unwrap()
                .replaced,
            1
        );
        assert_eq!(places(&dir), [("Calm".into(), "Neon Rain".into())]);
        assert_eq!(read(&dir, "Neon Rain").unwrap().as_bytes(), PRESET);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_zip_pack_keeps_its_folders_as_groups() {
        let dir = temp_dir("zip");
        let zipped = zip_of(&[
            ("pack-main/One.milk", PRESET),
            ("pack-main/deeper/Two.milk", PRESET),
            ("pack-main/deeper/still/more/Three.milk", PRESET),
            ("pack-main/readme.txt", b"hi"),
            ("pack-main/Broken.milk", b"not a preset"),
            ("__MACOSX/pack-main/._One.milk", PRESET),
        ]);
        let report = add(&dir, "presets-pack-main.zip", &zipped, "").unwrap();
        assert_eq!((report.added, report.skipped), (3, 1));
        assert_eq!(
            places(&dir),
            [
                ("Pack".into(), "One".into()),
                ("Pack/deeper/still".into(), "Three".into()),
                ("Pack/deeper".into(), "Two".into()),
            ]
        );
        // Into a chosen group, the pack goes under it.
        let zipped = zip_of(&[("a/Four.milk", PRESET), ("b/Five.milk", PRESET)]);
        add(&dir, "Extra.zip", &zipped, "Mine").unwrap();
        let groups: Vec<_> = list(&dir).into_iter().map(|a| a.group).collect();
        assert!(groups.contains(&"Mine/Extra/a".to_owned()));
        assert!(groups.contains(&"Mine/Extra/b".to_owned()));
        assert!(add(&dir, "empty.zip", b"PK nope", "").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn thumbnails_are_kept_until_their_preset_changes() {
        let dir = temp_dir("thumbs");
        add(&dir, "Glow.milk", PRESET, "Calm").unwrap();
        assert_eq!(list(&dir)[0].thumb, None);
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        assert!(save_thumb(&dir, "Glow", b"not a jpeg").is_err());
        assert!(save_thumb(&dir, "Nobody", &jpeg).is_err());
        assert!(save_thumb(&dir, "../Glow", &jpeg).is_err());
        let made = save_thumb(&dir, "Glow", &jpeg).unwrap();
        assert_eq!(list(&dir)[0].thumb, Some(made));
        assert_eq!(read_thumb(&dir, "Glow").unwrap(), jpeg);
        // One that couldn't be drawn is remembered, with no picture.
        save_thumb(&dir, "Glow", b"").unwrap();
        assert!(list(&dir)[0].no_thumb && list(&dir)[0].thumb.is_none());
        assert!(read_thumb(&dir, "Glow").is_none());
        save_thumb(&dir, "Glow", &jpeg).unwrap();
        assert!(!list(&dir)[0].no_thumb);
        // The thumbnails' folder is no group and survives tidying up.
        move_to(&dir, &["Glow".into()], "Else").unwrap();
        assert_eq!(places(&dir), [("Else".into(), "Glow".into())]);
        assert_eq!(read_thumb(&dir, "Glow").unwrap(), jpeg);
        // A changed preset makes its thumbnail stale.
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        let file = std::fs::File::options()
            .append(true)
            .open(dir.join("Else/Glow.milk"))
            .unwrap();
        file.set_modified(later).unwrap();
        assert_eq!(list(&dir)[0].thumb, None);
        assert!(read_thumb(&dir, "Glow").is_none());
        remove_group(&dir, "Else").unwrap();
        assert!(!thumb_path(&dir, "Glow").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_zip_of_textures_says_so() {
        let dir = temp_dir("textures");
        let zipped = zip_of(&[
            ("textures/clouds.jpg", b"jpeg"),
            ("textures/README.md", b"hi"),
        ]);
        let error = add(
            &dir,
            "presets-milkdrop-texture-pack-master.zip",
            &zipped,
            "",
        )
        .unwrap_err();
        assert!(error.contains("textures"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn presets_and_groups_move_rename_join_and_go() {
        let dir = temp_dir("groups");
        for (name, group) in [("A", "Old"), ("B", "Old/Inner"), ("C", "Other"), ("D", "")] {
            add(&dir, &format!("{name}.milk"), PRESET, group).unwrap();
        }
        assert_eq!(
            move_to(&dir, &["D".into(), "C".into()], "Fresh").unwrap(),
            2
        );
        // "Other" was left empty, so its folder went.
        assert!(!dir.join("Other").exists());
        assert_eq!(rename_group(&dir, "Old", "New").unwrap(), 2);
        assert!(rename_group(&dir, "New", "New/Deeper").is_err());
        assert!(rename_group(&dir, "Nothing", "X").is_err());
        assert_eq!(
            places(&dir),
            [
                ("New".into(), "A".into()),
                ("New/Inner".into(), "B".into()),
                ("Fresh".into(), "C".into()),
                ("Fresh".into(), "D".into()),
            ]
        );
        // Renamed onto another, the two become one.
        assert_eq!(rename_group(&dir, "Fresh", "New").unwrap(), 2);
        assert_eq!(list(&dir).iter().filter(|a| a.group == "New").count(), 3);
        // Removing a group takes its groups with it.
        let mut gone = remove_group(&dir, "New").unwrap();
        gone.sort();
        assert_eq!(gone, ["A", "B", "C", "D"]);
        assert!(list(&dir).is_empty());
        assert!(remove_group(&dir, "").is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
