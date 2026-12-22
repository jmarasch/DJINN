//! Linked servers, stage 4: keeping copies of their songs.
//!
//! The owner of the music allows copies per link and sets the lease: how
//! long they last once the owner can't be reached (`links.copies_allowed`,
//! `lease_hours`, sent with each check-in). This side chooses what to keep
//! per link (`links.keep`): never, songs that play (`keep_played`, from
//! the working folder after a fetch), chosen artists and albums, or
//! everything it lacks (both fetched by the job here, one at a time, within
//! the size limit and leaving room on the disk).
//!
//! Copies are plain files in the admin's copies folder, laid out by the
//! patterns (`place`). Only files DJINN put there, listed in
//! `linked_tracks.copy_path`, still inside the folder and still their size,
//! are ever deleted; emptied folders go too. They go when the link ends,
//! the owner stops allowing copies, the song is no longer shared, keeping
//! is set to never, or the lease runs out (counted from the last contact,
//! but never in DJINN's first hour, so a computer that was off gets a
//! chance to reach the other side first).

use std::collections::HashMap;
use std::path::{Path as FilePath, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use djinn_store::{CopyFacts, KeepSize, KeptCopy};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::auth::{AdminUser, Device};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// The copies folder, size limit and patterns (JSON, `CopySettings`).
pub const COPIES_SETTING: &str = "link_copies";
/// Left free on the copies folder's disk.
const RESERVE: u64 = 1024 * 1024 * 1024;
/// No lease runs out in DJINN's first hour.
const START_GRACE: Duration = Duration::from_secs(60 * 60);
/// The job looks again this often when nothing wakes it.
const JOB_EVERY: Duration = Duration::from_secs(5 * 60);
/// Songs fetched to keep per round.
const PER_ROUND: i64 = 25;
/// The longest lease that can be set: ten years.
const LONGEST_LEASE_HOURS: i64 = 10 * 365 * 24;

static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);
static WAKE: LazyLock<Notify> = LazyLock::new(Notify::new);

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/links/copies", get(get_settings).put(put_settings))
        .route("/links/copies/preview", post(preview))
        .route("/links/{id}/copies", put(put_allowed))
        .route("/links/{id}/keep", put(put_keep))
        .route("/links/{id}/keep-size", get(keep_size))
        .route("/library/keep/{kind}/{id}", get(get_choice).put(put_choice))
}

// --- Settings and patterns ---

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Patterns {
    pub regular: String,
    pub various: String,
    pub soundtracks: String,
    /// For songs of these genres, before the others.
    pub genres: Vec<String>,
    pub genre_pattern: String,
    /// `{letter}` for names that don't start with a letter.
    pub number_letter: String,
}

impl Default for Patterns {
    fn default() -> Self {
        Self {
            regular: "{letter}/{album_artist}/{album}/{disc}-{track} {title}".into(),
            various: "Various Artists/{album}/{disc}-{track} {artist} - {title}".into(),
            soundtracks: "Soundtracks/{album}/{disc}-{track} {title}".into(),
            genres: vec!["Classical".into()],
            genre_pattern: "Classical/{album_artist}/{album}/{disc}-{track} {title}".into(),
            number_letter: "#".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CopySettings {
    /// Where copies go; empty until chosen.
    pub folder: String,
    /// The most kept in all, in GB; 0 for no limit.
    pub max_gb: i64,
    pub patterns: Patterns,
}

pub async fn copy_settings(state: &AppState) -> anyhow::Result<CopySettings> {
    Ok(state
        .store
        .get_setting(COPIES_SETTING)
        .await?
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default())
}

/// The letter a name is filed under.
fn letter(name: &str, number_letter: &str) -> String {
    match name.trim().chars().next() {
        Some(c) if c.is_alphabetic() => c.to_uppercase().collect(),
        _ => number_letter.to_owned(),
    }
}

/// Whether a song's genre names one of `genres`.
fn in_genres(genre: Option<&str>, genres: &[String]) -> bool {
    let Some(genre) = genre else { return false };
    genre
        .split([',', ';', '/', '|'])
        .map(|g| g.trim().to_lowercase())
        .any(|g| {
            genres
                .iter()
                .any(|w| !w.trim().is_empty() && w.trim().to_lowercase() == g)
        })
}

/// A copy's place under the folder: folder names, then the file name with
/// its extension.
pub fn place(song: &CopyFacts, patterns: &Patterns) -> Vec<String> {
    let pattern = if in_genres(song.genre.as_deref(), &patterns.genres) {
        &patterns.genre_pattern
    } else {
        match song.kind.as_str() {
            "soundtracks" => &patterns.soundtracks,
            "various" => &patterns.various,
            _ => &patterns.regular,
        }
    };
    let pattern = if pattern.trim().is_empty() {
        &Patterns::default().regular
    } else {
        pattern
    };
    let text = |t: &Option<String>, missing: &str| {
        t.clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| missing.to_owned())
    };
    let album_artist = text(&song.album_artist, "Unknown Artist");
    let title = if song.title.trim().is_empty() {
        format!("Song {}", song.their_id)
    } else {
        song.title.clone()
    };
    // The disc number only on albums with more than one, taking a
    // separator after it along when it's left out.
    let mut pattern = pattern.to_owned();
    if song.discs <= 1 {
        for sep in [" - ", "-", ".", "_", " "] {
            pattern = pattern.replace(&format!("{{disc}}{sep}"), "");
        }
    }
    let disc = if song.discs > 1 {
        song.disc_no.unwrap_or(1).to_string()
    } else {
        String::new()
    };
    let parts: Vec<String> = pattern
        .split(['/', '\\'])
        .map(|part| {
            crate::editor_api::safe_name(
                &part
                    .replace("{letter}", &letter(&album_artist, &patterns.number_letter))
                    .replace("{disc}", &disc)
                    .replace(
                        "{track}",
                        &song.track_no.map(|n| format!("{n:02}")).unwrap_or_default(),
                    )
                    .replace("{title}", &title)
                    .replace("{artist}", &text(&song.artist, "Unknown Artist"))
                    .replace("{album_artist}", &album_artist)
                    .replace("{album}", &text(&song.album, "Unknown Album"))
                    .replace("{genre}", &text(&song.genre, "Unknown Genre"))
                    .replace(
                        "{year}",
                        &song.year.map(|y| y.to_string()).unwrap_or_default(),
                    ),
            )
        })
        .filter(|p| !p.is_empty())
        .collect();
    let mut parts = if parts.is_empty() {
        vec![crate::editor_api::safe_name(&title)]
    } else {
        parts
    };
    let ext = FilePath::new(&song.path)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| e.len() <= 5 && e.bytes().all(|b| b.is_ascii_alphanumeric()))
        .unwrap_or("bin")
        .to_ascii_lowercase();
    if let Some(last) = parts.last_mut() {
        last.push('.');
        last.push_str(&ext);
    }
    parts
}

/// Checks a copies folder: a full path, not a library folder, inside one,
/// or holding one, and DJINN can write there.
async fn check_folder(state: &AppState, folder: &str) -> ApiResult<PathBuf> {
    let path = PathBuf::from(folder.trim());
    if !path.is_absolute() {
        return Err(ApiError::bad_request("give the copies folder's full path"));
    }
    let roots = crate::folders::library_roots(state).await?;
    tokio::fs::create_dir_all(&path)
        .await
        .map_err(|e| ApiError::bad_request(format!("couldn't make the folder: {e}")))?;
    let inside_library = crate::editable::really_inside(&path, &roots)
        || roots
            .iter()
            .any(|root| crate::editable::really_inside(root, std::slice::from_ref(&path)));
    if inside_library {
        return Err(ApiError::bad_request(
            "the copies folder can't be a library folder, inside one, or hold one",
        ));
    }
    let probe = path.join(".djinn-write-test");
    tokio::fs::write(&probe, b"ok")
        .await
        .map_err(|e| ApiError::bad_request(format!("DJINN can't write there: {e}")))?;
    let _ = tokio::fs::remove_file(&probe).await;
    Ok(path)
}

// --- Keeping ---

/// Puts a fetched file in its place in the copies folder and lists it.
async fn put_in_place(
    state: &AppState,
    settings: &CopySettings,
    id: i64,
    from: &FilePath,
) -> anyhow::Result<()> {
    let Some(song) = state.store.copy_facts(&[id]).await?.into_iter().next() else {
        anyhow::bail!("not a linked song");
    };
    if song.copy_path.is_some() {
        return Ok(());
    }
    let folder = PathBuf::from(&settings.folder);
    let mut dest = folder.clone();
    for part in place(&song, &settings.patterns) {
        dest.push(part);
    }
    // Another song with the same name: a number after it.
    let mut n = 2;
    while tokio::fs::try_exists(&dest).await.unwrap_or(false) {
        let stem = dest
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("song")
            .to_owned();
        let ext = dest
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bin")
            .to_owned();
        dest.set_file_name(format!("{stem} ({n}).{ext}"));
        n += 1;
        if n > 50 {
            anyhow::bail!("no free name");
        }
    }
    if !crate::editable::really_inside(&dest, std::slice::from_ref(&folder)) {
        anyhow::bail!("the copy's place left the copies folder");
    }
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let part = dest.with_extension("djinn-part");
    let size = tokio::fs::copy(from, &part).await?;
    tokio::fs::rename(&part, &dest).await?;
    let text = dest.to_string_lossy().into_owned();
    state
        .store
        .save_copy(id, &text, i64::try_from(size).unwrap_or(i64::MAX))
        .await?;
    state.link_files.add_copy(id, dest);
    Ok(())
}

/// Whether this side may keep copies of `server_id`'s songs now, and how.
async fn keeping(state: &AppState, server_id: &str) -> anyhow::Result<Option<String>> {
    let Some(link) = state.store.link_by_server(server_id).await? else {
        return Ok(None);
    };
    Ok((link.status == "linked" && link.their_copies && link.keep != "never").then_some(link.keep))
}

/// A song fetched to play: kept when its server's songs are kept as they
/// play (or all of them).
pub async fn keep_played(state: &AppState, id: i64, from: &FilePath) {
    let result = async {
        let Some(source) = state.store.linked_source(id).await? else {
            return anyhow::Ok(());
        };
        let Some(keep) = keeping(state, &source.server_id).await? else {
            return Ok(());
        };
        if keep == "chosen" {
            return Ok(());
        }
        let settings = copy_settings(state).await?;
        if settings.folder.is_empty() || !room_for(state, &settings, 0).await? {
            return Ok(());
        }
        put_in_place(state, &settings, id, from).await?;
        make_room(state, &settings).await
    };
    if let Err(e) = result.await {
        tracing::warn!(track = id, error = %format!("{e:#}"), "couldn't keep a copy of a linked song");
    }
}

/// Whether `bytes` more fit under the size limit and leave the disk room.
async fn room_for(state: &AppState, settings: &CopySettings, bytes: i64) -> anyhow::Result<bool> {
    if settings.max_gb > 0 {
        let kept = state.store.kept_bytes().await?;
        if kept + bytes > settings.max_gb * 1_000_000_000 {
            return Ok(false);
        }
    }
    let free = djinn_platform::system::disk(FilePath::new(&settings.folder)).map(|d| d.available);
    Ok(free.is_none_or(|free| free > RESERVE + u64::try_from(bytes).unwrap_or(0)))
}

/// Past the size limit, the least recently played copies that weren't
/// chosen go.
async fn make_room(state: &AppState, settings: &CopySettings) -> anyhow::Result<()> {
    if settings.max_gb <= 0 {
        return Ok(());
    }
    let limit = settings.max_gb * 1_000_000_000;
    let mut kept = state.store.kept_bytes().await?;
    if kept <= limit {
        return Ok(());
    }
    let mut gone = Vec::new();
    for copy in state.store.copies_to_make_room().await? {
        if kept <= limit {
            break;
        }
        kept -= copy.copy_size;
        gone.push(copy);
    }
    remove(state, settings, gone).await
}

/// Deletes copies DJINN made: only files inside the copies folder that are
/// still their size; empty folders above them go too. Each is forgotten
/// either way.
async fn remove(
    state: &AppState,
    settings: &CopySettings,
    copies: Vec<KeptCopy>,
) -> anyhow::Result<()> {
    let folder = PathBuf::from(&settings.folder);
    let mut removed = 0;
    for copy in copies {
        let path = PathBuf::from(&copy.copy_path);
        let ours = !settings.folder.is_empty()
            && crate::editable::really_inside(&path, std::slice::from_ref(&folder))
            && tokio::fs::metadata(&path).await.is_ok_and(|m| {
                m.is_file() && i64::try_from(m.len()).is_ok_and(|n| n == copy.copy_size)
            });
        if ours && tokio::fs::remove_file(&path).await.is_ok() {
            removed += 1;
            let mut dir = path.parent().map(FilePath::to_path_buf);
            while let Some(d) = dir {
                if d == folder || !d.starts_with(&folder) {
                    break;
                }
                // Fails, as it should, while anything is left in it.
                if tokio::fs::remove_dir(&d).await.is_err() {
                    break;
                }
                dir = d.parent().map(FilePath::to_path_buf);
            }
        }
        state.store.forget_copy(copy.track_id).await?;
        state.link_files.drop_copy(copy.track_id);
    }
    if removed > 0 {
        tracing::info!(removed, "kept copies of linked songs deleted");
    }
    Ok(())
}

/// Copies whose lease ran out: their server hasn't answered for longer
/// than its owner allows.
async fn lease_ended(state: &AppState) -> anyhow::Result<Vec<KeptCopy>> {
    if STARTED.elapsed() < START_GRACE {
        return Ok(Vec::new());
    }
    let now = djinn_store::now_ms();
    let mut out = Vec::new();
    for link in state.store.links().await? {
        let Some(hours) = link.their_lease_hours else {
            continue;
        };
        let since = link.last_contact.or(link.linked_at).unwrap_or(now);
        if now - since > hours * 3_600_000 {
            let copies = state.store.kept_copies(Some(&link.server_id)).await?;
            if !copies.is_empty() {
                tracing::info!(server = %link.server_id, "a linked server's lease ran out; its copies go");
            }
            out.extend(copies);
        }
    }
    Ok(out)
}

/// Asks the job to look again now.
pub fn wake(_state: &AppState) {
    WAKE.notify_one();
}

/// Loads the copies and starts the job.
pub fn start(state: AppState) {
    LazyLock::force(&STARTED);
    tokio::spawn(async move {
        match state.store.kept_copies(None).await {
            Ok(list) => state.link_files.set_copies(
                list.into_iter()
                    .map(|c| (c.track_id, PathBuf::from(c.copy_path)))
                    .collect::<HashMap<_, _>>(),
            ),
            Err(e) => tracing::warn!(error = %e, "couldn't read the kept copies"),
        }
        loop {
            if let Err(e) = round(&state).await {
                tracing::warn!(error = %format!("{e:#}"), "keeping copies of linked songs failed");
            }
            let _ = tokio::time::timeout(JOB_EVERY, WAKE.notified()).await;
        }
    });
}

/// One look: deletes what must go, then fetches what's to be kept.
pub(crate) async fn round(state: &AppState) -> anyhow::Result<()> {
    let used = state.link_files.take_used_copies();
    if !used.is_empty() {
        state.store.copies_used(&used).await?;
    }
    let settings = copy_settings(state).await?;
    let mut gone = state.store.copies_to_drop().await?;
    gone.extend(lease_ended(state).await?);
    gone.sort_by_key(|c| c.track_id);
    gone.dedup_by_key(|c| c.track_id);
    remove(state, &settings, gone).await?;
    make_room(state, &settings).await?;
    if settings.folder.is_empty() {
        return Ok(());
    }
    for link in state.store.links().await? {
        if link.status != "linked" || !link.their_copies {
            continue;
        }
        let chosen_only = match link.keep.as_str() {
            "everything" => false,
            "chosen" => true,
            _ => continue,
        };
        loop {
            let songs = state
                .store
                .songs_to_keep(&link.server_id, chosen_only, PER_ROUND)
                .await?;
            if songs.is_empty() {
                break;
            }
            let mut stop = false;
            for (id, size) in songs {
                if !room_for(state, &settings, size).await? {
                    tracing::info!("the copies folder is full; no more copies for now");
                    return Ok(());
                }
                let fetched = match state.link_files.fetched(id) {
                    Some(path) => Ok(path),
                    None => crate::link_files::fetch(state, id)
                        .await
                        .map(|(path, _, _)| path),
                };
                match fetched {
                    Ok(path) => {
                        let placed = put_in_place(state, &settings, id, &path).await;
                        if state.link_files.fetched(id).as_deref() != Some(path.as_path()) {
                            let _ = tokio::fs::remove_file(&path).await;
                        }
                        placed?;
                    }
                    Err(e) => {
                        tracing::debug!(error = %format!("{e:#}"), "couldn't fetch a song to keep");
                        stop = true;
                        break;
                    }
                }
            }
            if stop {
                break;
            }
            // Keep up with other changes between rounds.
            if keeping(state, &link.server_id).await?.is_none() {
                break;
            }
        }
    }
    Ok(())
}

// --- Routes ---

#[derive(Serialize)]
struct SettingsAnswer {
    #[serde(flatten)]
    settings: CopySettings,
    kept_bytes: i64,
    /// Free space where copies go, when known.
    free: Option<u64>,
}

async fn get_settings(
    _: AdminUser,
    State(state): State<AppState>,
) -> ApiResult<Json<SettingsAnswer>> {
    let settings = copy_settings(&state).await?;
    let free = (!settings.folder.is_empty())
        .then(|| djinn_platform::system::disk(FilePath::new(&settings.folder)).map(|d| d.available))
        .flatten();
    Ok(Json(SettingsAnswer {
        kept_bytes: state.store.kept_bytes().await?,
        free,
        settings,
    }))
}

async fn put_settings(
    AdminUser(admin): AdminUser,
    device: Device,
    State(state): State<AppState>,
    Json(mut body): Json<CopySettings>,
) -> ApiResult<StatusCode> {
    if !(0..=1_000_000).contains(&body.max_gb) {
        return Err(ApiError::bad_request("the size limit makes no sense"));
    }
    body.patterns.genres = body
        .patterns
        .genres
        .iter()
        .map(|g| g.trim().to_owned())
        .filter(|g| !g.is_empty())
        .take(50)
        .collect();
    for pattern in [
        &body.patterns.regular,
        &body.patterns.various,
        &body.patterns.soundtracks,
        &body.patterns.genre_pattern,
    ] {
        if pattern.len() > 300 || pattern.contains("..") {
            return Err(ApiError::bad_request("a pattern makes no sense"));
        }
    }
    body.patterns.number_letter = crate::editor_api::safe_name(&body.patterns.number_letter);
    if body.patterns.number_letter.is_empty() {
        body.patterns.number_letter = "#".into();
    }
    let old = copy_settings(&state).await?;
    body.folder = if body.folder.trim().is_empty() {
        String::new()
    } else {
        check_folder(&state, &body.folder)
            .await?
            .to_string_lossy()
            .into_owned()
    };
    if body.folder != old.folder {
        // Copies stay where they were made: they go before the folder moves.
        let all = state.store.kept_copies(None).await?;
        remove(&state, &old, all).await?;
    }
    state
        .store
        .set_setting(
            COPIES_SETTING,
            &serde_json::to_string(&body).map_err(anyhow::Error::from)?,
        )
        .await?;
    crate::protected::audit(
        &state,
        &admin,
        device.ip.as_deref(),
        "link_copies",
        &body.folder,
    )
    .await;
    wake(&state);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct Example {
    title: String,
    path: String,
}

/// Made-up songs of every kind, so the patterns can be tried before any
/// server is linked.
fn made_up() -> Vec<CopyFacts> {
    let song =
        |title: &str, artist: &str, album: &str, kind: &str, disc: i64, discs: i64, genre: &str| {
            CopyFacts {
                title: title.into(),
                artist: Some(artist.into()),
                album_artist: Some(
                    if kind == "regular" {
                        artist
                    } else {
                        "Various Artists"
                    }
                    .into(),
                ),
                album: Some(album.into()),
                year: Some(2001),
                disc_no: Some(disc),
                track_no: Some(4),
                genre: Some(genre.into()),
                kind: kind.into(),
                discs,
                path: "x.flac".into(),
                ..CopyFacts::default()
            }
        };
    vec![
        song(
            "Morning Song",
            "Kitchen Band",
            "First Light",
            "regular",
            1,
            1,
            "Rock",
        ),
        song(
            "Hallway Echo",
            "Kitchen Band",
            "Live Rooms",
            "regular",
            2,
            2,
            "Rock",
        ),
        song(
            "Garden Party",
            "Porch Lights",
            "Summer Mix",
            "various",
            1,
            1,
            "Pop",
        ),
        song(
            "Main Theme",
            "The Attic Orchestra",
            "A Long Night (Original Soundtrack)",
            "soundtracks",
            1,
            1,
            "Soundtrack",
        ),
        song(
            "Andante",
            "The Attic Orchestra",
            "Sonatas",
            "regular",
            1,
            1,
            "Classical",
        ),
        song(
            "Turn It Up",
            "112 Steps",
            "Numbers",
            "regular",
            1,
            1,
            "Hip Hop",
        ),
    ]
}

async fn preview(
    _: AdminUser,
    State(state): State<AppState>,
    Json(patterns): Json<Patterns>,
) -> ApiResult<Json<Vec<Example>>> {
    let mut songs = made_up();
    let real = state.store.copy_samples().await?;
    songs.extend(state.store.copy_facts(&real).await?);
    Ok(Json(
        songs
            .iter()
            .map(|song| Example {
                title: song.title.clone(),
                path: place(song, &patterns).join("/"),
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
struct Allowed {
    allowed: bool,
    lease_hours: Option<i64>,
}

/// The owner's side: whether a linked server may keep copies of this
/// side's music, and its lease.
async fn put_allowed(
    AdminUser(admin): AdminUser,
    device: Device,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<Allowed>,
) -> ApiResult<StatusCode> {
    if body
        .lease_hours
        .is_some_and(|h| !(1..=LONGEST_LEASE_HOURS).contains(&h))
    {
        return Err(ApiError::bad_request("the lease time makes no sense"));
    }
    let link = state
        .store
        .link(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    state
        .store
        .set_link_copies(id, body.allowed, body.lease_hours)
        .await?;
    crate::protected::audit(
        &state,
        &admin,
        device.ip.as_deref(),
        if body.allowed {
            "link_copies_allowed"
        } else {
            "link_copies_refused"
        },
        &link.name,
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct KeepBody {
    keep: String,
}

async fn put_keep(
    AdminUser(admin): AdminUser,
    device: Device,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<KeepBody>,
) -> ApiResult<StatusCode> {
    if !["never", "played", "chosen", "everything"].contains(&body.keep.as_str()) {
        return Err(ApiError::bad_request("unknown choice"));
    }
    let link = state
        .store
        .link(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if body.keep != "never" && copy_settings(&state).await?.folder.is_empty() {
        return Err(ApiError::bad_request(
            "choose a copies folder first (Options)",
        ));
    }
    state.store.set_link_keep(id, &body.keep).await?;
    crate::protected::audit(
        &state,
        &admin,
        device.ip.as_deref(),
        "link_keep",
        &format!("{}: {}", link.name, body.keep),
    )
    .await;
    wake(&state);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct KeepAsked {
    keep: String,
}

#[derive(Serialize)]
struct KeepSizeAnswer {
    #[serde(flatten)]
    size: KeepSize,
    free: Option<u64>,
}

/// What a choice would add for one server, and the space free.
async fn keep_size(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(asked): Query<KeepAsked>,
) -> ApiResult<Json<KeepSizeAnswer>> {
    let link = state
        .store
        .link(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let size = match asked.keep.as_str() {
        "everything" => state.store.keep_size(&link.server_id, false).await?,
        "chosen" => state.store.keep_size(&link.server_id, true).await?,
        _ => KeepSize::default(),
    };
    let settings = copy_settings(&state).await?;
    let free = (!settings.folder.is_empty())
        .then(|| djinn_platform::system::disk(FilePath::new(&settings.folder)).map(|d| d.available))
        .flatten();
    Ok(Json(KeepSizeAnswer { size, free }))
}

#[derive(Serialize)]
struct Choice {
    /// It has songs from a linked server.
    linked: bool,
    chosen: bool,
}

fn kind_of(kind: &str) -> ApiResult<&'static str> {
    match kind {
        "artist" => Ok("artist"),
        "album" => Ok("album"),
        _ => Err(ApiError::not_found()),
    }
}

async fn get_choice(
    _: AdminUser,
    State(state): State<AppState>,
    Path((kind, id)): Path<(String, i64)>,
) -> ApiResult<Json<Choice>> {
    let kind = kind_of(&kind)?;
    Ok(Json(Choice {
        linked: state.store.has_linked_songs(kind, id).await?,
        chosen: state.store.is_keep_choice(kind, id).await?,
    }))
}

#[derive(Deserialize)]
struct ChoiceBody {
    chosen: bool,
}

async fn put_choice(
    _: AdminUser,
    State(state): State<AppState>,
    Path((kind, id)): Path<(String, i64)>,
    Json(body): Json<ChoiceBody>,
) -> ApiResult<StatusCode> {
    let kind = kind_of(&kind)?;
    state.store.set_keep_choice(kind, id, body.chosen).await?;
    wake(&state);
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(kind: &str, discs: i64) -> CopyFacts {
        CopyFacts {
            title: "Hallway Echo".into(),
            artist: Some("Kitchen Band".into()),
            album_artist: Some("Kitchen Band".into()),
            album: Some("First Light".into()),
            year: Some(2001),
            disc_no: Some(2),
            track_no: Some(5),
            genre: Some("Rock".into()),
            kind: kind.into(),
            discs,
            path: "djinn-link://s/0/a/05.FLAC".into(),
            ..CopyFacts::default()
        }
    }

    #[test]
    fn patterns_lay_copies_out_like_a_library() {
        let p = Patterns::default();
        assert_eq!(
            place(&song("regular", 1), &p).join("/"),
            "K/Kitchen Band/First Light/05 Hallway Echo.flac",
            "one disc: no disc number"
        );
        assert_eq!(
            place(&song("regular", 2), &p).join("/"),
            "K/Kitchen Band/First Light/2-05 Hallway Echo.flac"
        );
        assert_eq!(
            place(&song("various", 1), &p).join("/"),
            "Various Artists/First Light/05 Kitchen Band - Hallway Echo.flac"
        );
        assert_eq!(
            place(&song("soundtracks", 1), &p).join("/"),
            "Soundtracks/First Light/05 Hallway Echo.flac"
        );
        let mut classical = song("regular", 1);
        classical.genre = Some("Baroque, classical".into());
        assert_eq!(
            place(&classical, &p).join("/"),
            "Classical/Kitchen Band/First Light/05 Hallway Echo.flac"
        );
    }

    #[test]
    fn names_that_start_with_a_number_go_under_the_number_letter() {
        let p = Patterns {
            number_letter: "_123".into(),
            ..Patterns::default()
        };
        let mut s = song("regular", 1);
        s.album_artist = Some("112 Steps".into());
        assert_eq!(place(&s, &p)[0], "_123");
        s.album_artist = Some("élan".into());
        assert_eq!(place(&s, &p)[0], "É");
    }

    #[test]
    fn missing_parts_and_unsafe_names_stay_inside_the_folder() {
        let mut s = song("regular", 1);
        s.album = None;
        s.album_artist = Some("../../etc".into());
        s.title = "a/b:c".into();
        let parts = place(&s, &Patterns::default());
        assert!(parts
            .iter()
            .all(|p| !p.contains('/') && p != ".." && !p.is_empty()));
        assert_eq!(parts.last().map(String::as_str), Some("05 a-b-c.flac"));
        assert!(parts.contains(&"Unknown Album".to_owned()));
    }
}
