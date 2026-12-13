//! Genre sources (Admin > Library): the order the sources count in, the
//! Discogs token, the background lookups (`djinn_library::genre_sources`),
//! and Clear and rebuild genres (the Library Editor window's Library Problems tab).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use djinn_library::genre_sources::{
    self as sources, Accounts, Progress, Source, SourceSetting, Summary,
};
use djinn_library::genre_web::Web;
use serde::{Deserialize, Serialize};

use crate::auth::{AdminUser, Device};
use crate::error::{ApiError, ApiResult};
use crate::events::ServerEvent;
use crate::protected::Elevated;
use crate::settings;
use crate::state::AppState;

/// How many words the sources gave that the genre web doesn't know are
/// shown.
const UNKNOWN_SHOWN: usize = 40;

/// The lookups' state, in `ScanState`.
#[derive(Default)]
pub struct Job {
    running: AtomicBool,
    /// Asked to stop (a rebuild is starting).
    stop: AtomicBool,
    /// Run again when this one ends (asked for while it ran).
    again: AtomicBool,
    progress: Mutex<Progress>,
    last: Mutex<Option<(Summary, i64)>>,
    /// Writing DJINN's genres into the files.
    files_running: AtomicBool,
    files_stop: AtomicBool,
    files: Mutex<FileProgress>,
}

/// Where writing genres into the files has got to.
#[derive(Clone, Default, Serialize)]
pub struct FileProgress {
    running: bool,
    done: usize,
    total: usize,
    /// Files whose genre changed.
    written: usize,
    /// Files that already said DJINN's genre.
    same: usize,
    /// Files in folders DJINN may not change.
    view_only: usize,
    failed: usize,
    /// The editor history entry that undoes it.
    batch: Option<i64>,
    finished_at: Option<i64>,
}

/// Songs written per step.
const FILES_AT_ONCE: usize = 200;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/genre-sources", get(status).put(save))
        .route("/genre-sources/lookup", post(lookup_now))
        .route("/genre-sources/rebuild", post(rebuild))
        .route("/library/fill-from-tags", get(fill_status).put(set_fill))
        .route("/genre-sources/words", get(words).put(set_word))
        .route("/genre-sources/words/albums", get(word_albums))
        .route("/genre-sources/check", get(check))
        .route(
            "/genre-sources/files",
            get(files_status).post(write_files).delete(stop_files),
        )
}

/// The accounts the sources may use.
/// 1 to look albums up online (Admin > Library > Album Info Sources). Before
/// it existed album lookups ran while any online lookup was on, so that's
/// its default.
pub const ALBUM_LOOKUPS: &str = "album_lookups";

/// Whether album lookups are switched on.
pub async fn lookups_wanted(store: &djinn_store::Store) -> bool {
    let before = settings::lookups_on(store).await;
    settings::flag(store, ALBUM_LOOKUPS, before)
        .await
        .unwrap_or(before)
}

/// MusicBrainz's tick box in the list is its one switch (album covers,
/// release years and artist matches too).
async fn musicbrainz_on(store: &djinn_store::Store) -> anyhow::Result<bool> {
    let contact = store
        .get_setting(settings::MUSICBRAINZ_CONTACT)
        .await?
        .unwrap_or_default();
    settings::flag(store, settings::MUSICBRAINZ, !contact.trim().is_empty()).await
}

async fn accounts(state: &AppState) -> anyhow::Result<Accounts> {
    let discogs = state
        .store
        .get_setting(sources::DISCOGS_TOKEN)
        .await?
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty());
    let musicbrainz = settings::musicbrainz(&state.store).await?;
    let spotify = crate::editor_lookup::spotify_keys(state).await?;
    Ok(Accounts {
        discogs,
        musicbrainz,
        spotify,
    })
}

/// Starts the lookups in the background, unless online lookups are off.
/// One at a time: asked for while one runs, it runs again after.
pub fn start(state: &AppState) {
    let job = &state.scan.genres;
    if job.running.swap(true, Ordering::AcqRel) {
        job.again.store(true, Ordering::Release);
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        loop {
            state.scan.genres.stop.store(false, Ordering::Release);
            if let Err(e) = run(&state).await {
                tracing::warn!(error = %e, "genre lookups failed");
            }
            if !state.scan.genres.again.swap(false, Ordering::AcqRel) {
                break;
            }
        }
        state.scan.genres.running.store(false, Ordering::Release);
        let _ = state.events.send(ServerEvent::LibraryChanged);
    });
}

async fn run(state: &AppState) -> anyhow::Result<()> {
    if !lookups_wanted(&state.store).await {
        // Nothing will be asked: songs take their files' known genres.
        return choose_again(state).await;
    }
    let accounts = accounts(state).await?;
    let job = &state.scan.genres;
    let summary = sources::lookup(
        &state.store,
        &accounts,
        || async { !job.stop.load(Ordering::Acquire) },
        |p| {
            if let Ok(mut progress) = job.progress.lock() {
                *progress = p.clone();
            }
        },
    )
    .await?;
    if summary.asked > 0 {
        tracing::info!(
            asked = summary.asked,
            found = summary.found,
            "genre lookups finished"
        );
    }
    for (source, why) in &summary.unavailable {
        tracing::info!(source = source.key(), why, "a genre source wasn't asked");
    }
    let changed = summary.asked > 0;
    if let Ok(mut last) = job.last.lock() {
        if changed || last.is_none() {
            *last = Some((summary, djinn_store::now_ms()));
        }
    }
    // New songs on albums already answered get theirs too.
    let again = sources::choose(&state.store, &asking(state).await?).await?;
    if changed || again != sources::Choice::default() {
        chosen(state).await;
    }
    Ok(())
}

/// The sources lookups will ask (none while lookups are off): until each has
/// answered for an album, its songs don't fall back to their files' genres.
async fn asking(state: &AppState) -> anyhow::Result<Vec<Source>> {
    if !lookups_wanted(&state.store).await {
        return Ok(Vec::new());
    }
    Ok(sources::asking(&state.store, &accounts(state).await?).await?)
}

/// After chosen genres change: genre pages, search and the mix see them.
async fn chosen(state: &AppState) {
    if let Ok(mut pulls) = state.genre_pulls.lock() {
        pulls.clear();
    }
    let _ = state.events.send(ServerEvent::LibraryChanged);
    crate::smart::refresh(state).await;
}

/// Works out chosen genres again after a song's tags were corrected;
/// genre pages and the mix are refreshed by the caller.
pub async fn choose_now(state: &AppState) -> anyhow::Result<()> {
    let choice = sources::choose(&state.store, &asking(state).await?).await?;
    if choice != sources::Choice::default() {
        if let Ok(mut pulls) = state.genre_pulls.lock() {
            pulls.clear();
        }
    }
    Ok(())
}

/// Works out chosen genres again (the order changed, or a rebuild).
async fn choose_again(state: &AppState) -> anyhow::Result<()> {
    let choice = sources::choose(&state.store, &asking(state).await?).await?;
    if choice != sources::Choice::default() {
        chosen(state).await;
    }
    Ok(())
}

#[derive(Serialize)]
struct SourceRow {
    source: Source,
    on: bool,
    /// Why it can't be asked now (a missing token, say).
    missing: Option<&'static str>,
}

#[derive(Serialize)]
struct Status {
    sources: Vec<SourceRow>,
    has_discogs_token: bool,
    musicbrainz_contact: String,
    /// Album lookups are switched on (the sources are only asked then).
    on: bool,
    running: bool,
    progress: Progress,
    last: Option<Summary>,
    finished_at: Option<i64>,
    counts: djinn_store::GenreCounts,
    /// Where every album stands on genres, for the whole library.
    totals: sources::AlbumTotals,
    /// Words sources gave, or genres typed by hand, that DJINN's genre web
    /// doesn't know: typed ones first, then most albums first.
    unknown: Vec<sources::UnknownWord>,
}

async fn status(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<Status>> {
    let accounts = accounts(&state).await?;
    let order = sources::order(&state.store)
        .await
        .map_err(anyhow::Error::from)?;
    let mb_on = musicbrainz_on(&state.store).await?;
    let job = &state.scan.genres;
    let last = job.last.lock().ok().and_then(|l| l.clone());
    let mut unknown = sources::unknown_words(&state.store)
        .await
        .map_err(anyhow::Error::from)?;
    unknown.truncate(UNKNOWN_SHOWN);
    Ok(Json(Status {
        sources: order
            .into_iter()
            .map(|s| SourceRow {
                source: s.source,
                on: if s.source == Source::Musicbrainz {
                    mb_on
                } else {
                    s.on
                },
                missing: accounts.missing(s.source),
            })
            .collect(),
        has_discogs_token: accounts.discogs.is_some(),
        musicbrainz_contact: state
            .store
            .get_setting(settings::MUSICBRAINZ_CONTACT)
            .await?
            .unwrap_or_default(),
        on: lookups_wanted(&state.store).await,
        running: job.running.load(Ordering::Acquire),
        progress: job.progress.lock().map(|p| p.clone()).unwrap_or_default(),
        finished_at: last.as_ref().map(|(_, at)| *at),
        last: last.map(|(s, _)| s),
        counts: state.store.genre_counts().await?,
        totals: sources::album_totals(&state.store, &asking(&state).await?)
            .await
            .map_err(anyhow::Error::from)?,
        unknown,
    }))
}

#[derive(Deserialize)]
struct SaveRequest {
    #[serde(default)]
    sources: Option<Vec<SourceSetting>>,
    /// A new Discogs token; empty removes it; left out keeps it.
    #[serde(default)]
    discogs_token: Option<String>,
    /// The contact MusicBrainz asks for; left out keeps it.
    #[serde(default)]
    musicbrainz_contact: Option<String>,
    /// Album lookups on or off; left out keeps it.
    #[serde(default)]
    on: Option<bool>,
}

/// A Discogs personal access token: letters and digits only.
fn token_ok(token: &str) -> bool {
    (20..=80).contains(&token.len()) && token.chars().all(|c| c.is_ascii_alphanumeric())
}

async fn save(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<SaveRequest>,
) -> ApiResult<StatusCode> {
    let mut ask = false;
    let had_musicbrainz = settings::musicbrainz(&state.store).await?.is_some();
    if let Some(token) = body.discogs_token {
        let token = token.trim();
        if !token.is_empty() && !token_ok(token) {
            return Err(ApiError::bad_request(
                "that doesn't look like a Discogs token: copy it from Discogs's Developers page",
            ));
        }
        state
            .store
            .set_setting(sources::DISCOGS_TOKEN, token)
            .await?;
        ask = !token.is_empty();
    }
    if let Some(contact) = body.musicbrainz_contact {
        let contact = contact.trim();
        if contact.chars().count() > 200 {
            return Err(ApiError::bad_request("that contact is too long"));
        }
        state
            .store
            .set_setting(settings::MUSICBRAINZ_CONTACT, contact)
            .await?;
        ask = true;
    }
    if let Some(on) = body.on {
        settings::set_flag(&state.store, ALBUM_LOOKUPS, on).await?;
        if !on {
            // A run already going stops at the next album.
            state.scan.genres.stop.store(true, Ordering::Release);
        }
        ask = on;
    }
    if let Some(list) = body.sources {
        if let Some(mb) = list.iter().find(|s| s.source == Source::Musicbrainz) {
            settings::set_flag(&state.store, settings::MUSICBRAINZ, mb.on).await?;
        }
        let text = serde_json::to_string(&list).map_err(anyhow::Error::from)?;
        let tidy = sources::parse_order(Some(&text));
        let text = serde_json::to_string(&tidy).map_err(anyhow::Error::from)?;
        state.store.set_setting(sources::ORDER, &text).await?;
        choose_again(&state).await?;
        ask = true;
    }
    // MusicBrainz newly on adds covers, years and genres to artists and
    // albums already checked.
    if !had_musicbrainz && settings::musicbrainz(&state.store).await?.is_some() {
        crate::library_api::start_artist_lookup(&state, true);
    }
    if ask {
        // A run already going starts over with the new sources and keys
        // (answers kept aren't asked again).
        state.scan.genres.stop.store(true, Ordering::Release);
        start(&state);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn lookup_now(_: AdminUser, State(state): State<AppState>) -> StatusCode {
    start(&state);
    StatusCode::ACCEPTED
}

/// Clears every genre DJINN keeps but the ones set by hand (each source's
/// answers, songs', albums' and artists' genres, AI styles taken off songs),
/// switches Fill From File Tags off for genres, and asks the sources again
/// when lookups are on. Songs stay empty until every source asked
/// has answered for their album; then ones no source found take their
/// file's genre when the genre web knows it.
async fn rebuild(
    Elevated(admin): Elevated,
    device: Device,
    State(state): State<AppState>,
) -> ApiResult<StatusCode> {
    crate::protected::audit(&state, &admin, device.ip.as_deref(), "genres_rebuilt", "").await;
    let job = &state.scan.genres;
    job.stop.store(true, Ordering::Release);
    state.store.clear_genres().await?;
    // Songs don't take their files' genres again until the admin says so.
    settings::set_flag(&state.store, sources::FILL_GENRE, false).await?;
    sources::choose(&state.store, &asking(&state).await?).await?;
    chosen(&state).await;
    if let Ok(mut last) = job.last.lock() {
        *last = None;
    }
    start(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// Which fields DJINN fills in from the files' tags (Admin > Library >
/// Library Settings). Only genre so far; each field comes with its clear.
#[derive(Serialize, Deserialize)]
struct Fill {
    genre: bool,
}

async fn fill_status(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<Fill>> {
    let genre = sources::fill_genre(&state.store)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(Json(Fill { genre }))
}

async fn set_fill(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<Fill>,
) -> ApiResult<StatusCode> {
    settings::set_flag(&state.store, sources::FILL_GENRE, body.genre).await?;
    // On fills the gaps from the tags; off empties what came from them.
    choose_again(&state).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct Words {
    /// The admin's words: each to a genre, or "" to leave it out.
    words: std::collections::BTreeMap<String, String>,
    /// Every genre in the genre web, to pick from: the families (Rock,
    /// Jazz, Hip hop, ...) first, then the rest A to Z.
    names: Vec<String>,
}

async fn words(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<Words>> {
    let words = sources::genre_words(&state.store)
        .await
        .map_err(anyhow::Error::from)?;
    let mut genres: Vec<_> = Web::builtin().genres().iter().collect();
    genres.sort_by_key(|g| (g.depth > 0, g.name.to_lowercase()));
    let names = genres.into_iter().map(|g| g.name.clone()).collect();
    Ok(Json(Words { words, names }))
}

#[derive(Deserialize)]
struct SetWord {
    word: String,
    /// A genre in the web; "" leaves the word out; none forgets the word.
    genre: Option<String>,
}

#[derive(Deserialize)]
struct WordAsked {
    word: String,
}

/// The albums a source gave a word for, to see or hear what it means.
async fn word_albums(
    _: AdminUser,
    State(state): State<AppState>,
    Query(asked): Query<WordAsked>,
) -> ApiResult<Json<Vec<sources::WordAlbum>>> {
    Ok(Json(
        sources::albums_with_word(&state.store, &asked.word)
            .await
            .map_err(anyhow::Error::from)?,
    ))
}

#[derive(Deserialize)]
struct CheckAsked {
    text: String,
}

/// How the genre list reads a genre typed by hand, word by word, so the
/// page can file other names under their genre and ask about the rest.
async fn check(
    _: AdminUser,
    State(state): State<AppState>,
    Query(asked): Query<CheckAsked>,
) -> ApiResult<Json<Vec<sources::GenreCheck>>> {
    let web = sources::house_web(&state.store)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(Json(sources::check_genres(&web, &asked.text)))
}

/// Longest word kept, and most words.
const WORD_MAX: usize = 100;
const WORDS_MAX: usize = 2000;

/// Names a word sources give that the genre web doesn't know, or leaves
/// it out, then works out chosen genres again.
async fn set_word(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<SetWord>,
) -> ApiResult<StatusCode> {
    let word = body.word.trim().to_owned();
    if word.is_empty() || word.chars().count() > WORD_MAX {
        return Err(ApiError::bad_request("no word given"));
    }
    let web = Web::builtin();
    if web.find(&word).is_some() {
        return Err(ApiError::bad_request(format!(
            "\"{word}\" is already a genre on the list"
        )));
    }
    let mut words = sources::genre_words(&state.store)
        .await
        .map_err(anyhow::Error::from)?;
    words.retain(|w, _| djinn_library::genre_web::key(w) != djinn_library::genre_web::key(&word));
    match body.genre.as_deref().map(str::trim) {
        None => {}
        Some("") => {
            words.insert(word, String::new());
        }
        Some(genre) => {
            let id = web.find(genre).ok_or_else(|| {
                ApiError::bad_request(format!("\"{genre}\" isn't on the genre list"))
            })?;
            words.insert(word, web.genres()[id].name.clone());
        }
    }
    if words.len() > WORDS_MAX {
        return Err(ApiError::bad_request("too many words"));
    }
    state
        .store
        .set_setting(
            sources::GENRE_WORDS,
            &serde_json::to_string(&words).map_err(anyhow::Error::from)?,
        )
        .await?;
    choose_again(&state).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn files_status(_: AdminUser, State(state): State<AppState>) -> Json<FileProgress> {
    let progress = state.scan.genres.files.lock().map(|p| p.clone());
    Json(progress.unwrap_or_default())
}

async fn stop_files(_: AdminUser, State(state): State<AppState>) -> StatusCode {
    state.scan.genres.files_stop.store(true, Ordering::Release);
    StatusCode::NO_CONTENT
}

/// Writes DJINN's genre into every song's file, replacing whatever genre
/// tags it held (none when DJINN has none). Folders DJINN may not change are
/// left out. One entry in the editor's history undoes it.
async fn write_files(
    Elevated(admin): Elevated,
    device: Device,
    State(state): State<AppState>,
) -> ApiResult<StatusCode> {
    let job = &state.scan.genres;
    if job.files_running.swap(true, Ordering::AcqRel) {
        return Err(ApiError::conflict("genres are being written already"));
    }
    crate::protected::audit(&state, &admin, device.ip.as_deref(), "genres_written", "").await;
    job.files_stop.store(false, Ordering::Release);
    if let Ok(mut p) = job.files.lock() {
        *p = FileProgress {
            running: true,
            ..FileProgress::default()
        };
    }
    let worker = state.clone();
    tokio::spawn(async move {
        if let Err(e) = write_all(&worker, admin.id).await {
            tracing::warn!("writing genres into the files stopped: {e}");
        }
        let job = &worker.scan.genres;
        if let Ok(mut p) = job.files.lock() {
            p.running = false;
            p.finished_at = Some(crate::logs::now_ms());
        }
        job.files_running.store(false, Ordering::Release);
        chosen(&worker).await;
    });
    Ok(StatusCode::ACCEPTED)
}

async fn write_all(state: &AppState, user_id: i64) -> anyhow::Result<()> {
    use djinn_store::NewFileEdit;
    let job = &state.scan.genres;
    // DJINN's genres as they stand now, by the current rules and answers.
    sources::choose(&state.store, &asking(state).await?).await?;
    let rows = state.store.genre_file_rows(0, i64::MAX).await?;
    let editable = crate::editable::editable_roots(state).await?;
    let library_roots = crate::folders::library_roots(state).await?;
    let original_years = djinn_library::original_years(&state.store).await?;
    let batch = state.store.next_file_batch().await?;
    if let Ok(mut p) = job.files.lock() {
        p.total = rows.len();
    }
    for chunk in rows.chunks(FILES_AT_ONCE) {
        if job.files_stop.load(Ordering::Acquire) {
            break;
        }
        let (allowed, view_only): (Vec<_>, Vec<_>) =
            chunk.iter().cloned().partition(|(_, path, _)| {
                crate::editable::really_inside(std::path::Path::new(path), &editable)
            });
        let results = tokio::task::spawn_blocking(move || {
            allowed
                .into_iter()
                .map(|(id, path, genre)| {
                    let file = std::path::Path::new(&path);
                    let done =
                        djinn_library::compare::read(file, original_years).and_then(|before| {
                            let wanted = Some(genre.as_str()).filter(|g| !g.trim().is_empty());
                            if !djinn_library::write::replace_genre(file, wanted)? {
                                return Ok(None);
                            }
                            let (size, mtime) =
                                crate::editor_api::stat(file).map_err(|e| e.to_string())?;
                            Ok(Some((before, size, mtime)))
                        });
                    (id, path, genre, done)
                })
                .collect::<Vec<_>>()
        })
        .await?;
        let mut written = Vec::new();
        let (mut same, mut failed) = (0, 0);
        for (id, path, genre, done) in results {
            match done {
                Ok(Some((before, size, mtime))) => {
                    let after = [djinn_library::write::FieldValue {
                        field: "genre".into(),
                        value: Some(genre).filter(|g| !g.trim().is_empty()),
                    }];
                    state
                        .store
                        .record_file_edit(&NewFileEdit {
                            batch,
                            track_id: Some(id),
                            path: &path,
                            kind: "tags",
                            before: &serde_json::to_string(&before)?,
                            after: &serde_json::to_string(&after)?,
                            size,
                            mtime,
                            made_by: Some(user_id),
                        })
                        .await?;
                    written.push(path);
                }
                Ok(None) => same += 1,
                Err(e) => {
                    failed += 1;
                    tracing::debug!("couldn't write the genre into {path}: {e}");
                }
            }
        }
        if !written.is_empty() {
            djinn_library::reread(&state.store, &library_roots, &state.art_dir, &written).await?;
        }
        if let Ok(mut p) = job.files.lock() {
            p.done += chunk.len();
            p.written += written.len();
            p.same += same;
            p.failed += failed;
            p.view_only += view_only.len();
            if p.written > 0 {
                p.batch = Some(batch);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{call, get_body, session};
    use axum::http::Method;
    use djinn_store::Role;

    #[tokio::test]
    async fn admins_set_the_order_and_rebuild_behind_the_lock() {
        let state = AppState::for_tests().await;
        let admin = session(&state, "admin", Role::Admin).await;
        let user = session(&state, "guest", Role::User).await;

        let (status, body) = get_body(&state, "/api/genre-sources", &admin).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            body.starts_with(r#"{"sources":[{"source":"discogs","on":true"#),
            "{body}"
        );
        let (status, _) = get_body(&state, "/api/genre-sources", &user).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let order = r#"{"sources":[{"source":"apple","on":false}],"discogs_token":"bad token"}"#;
        let (status, _) = call(
            &state,
            Method::PUT,
            "/api/genre-sources",
            Some(order),
            Some(&admin),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let order = r#"{"sources":[{"source":"apple","on":false}]}"#;
        let (status, _) = call(
            &state,
            Method::PUT,
            "/api/genre-sources",
            Some(order),
            Some(&admin),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let saved = sources::order(&state.store).await.unwrap();
        assert_eq!(
            saved[0],
            SourceSetting {
                source: Source::Apple,
                on: false
            }
        );
        assert_eq!(saved.len(), 5);

        // Switching lookups off stops a run that's going.
        assert!(!lookups_wanted(&state.store).await);
        state.scan.genres.stop.store(false, Ordering::Release);
        let off = r#"{"on":false}"#;
        let (status, _) = call(
            &state,
            Method::PUT,
            "/api/genre-sources",
            Some(off),
            Some(&admin),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(state.scan.genres.stop.load(Ordering::Acquire));
        let on = r#"{"on":true}"#;
        let (status, _) = call(
            &state,
            Method::PUT,
            "/api/genre-sources",
            Some(on),
            Some(&admin),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(lookups_wanted(&state.store).await);

        // Rebuilding is locked until the protected areas are opened.
        let rebuild = "/api/genre-sources/rebuild";
        let (status, _) = call(&state, Method::POST, rebuild, None, Some(&admin)).await;
        assert_eq!(status, StatusCode::LOCKED);
        state
            .store
            .set_setting(crate::protected::LEVEL, "off")
            .await
            .unwrap();
        let (status, _) = call(&state, Method::POST, rebuild, None, Some(&user)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        // Rebuilding switches filling from the files' genres off.
        assert!(sources::fill_genre(&state.store).await.unwrap());
        let (status, _) = call(&state, Method::POST, rebuild, None, Some(&admin)).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(!sources::fill_genre(&state.store).await.unwrap());
        let fill = "/api/library/fill-from-tags";
        let (_, body) = get_body(&state, fill, &admin).await;
        assert_eq!(body, r#"{"genre":false}"#);
        let on = Some(r#"{"genre":true}"#);
        let (status, _) = call(&state, Method::PUT, fill, on, Some(&user)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = call(&state, Method::PUT, fill, on, Some(&admin)).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(sources::fill_genre(&state.store).await.unwrap());
    }

    #[tokio::test]
    async fn admins_name_words_the_genre_list_lacks() {
        let state = AppState::for_tests().await;
        let admin = session(&state, "admin", Role::Admin).await;
        let user = session(&state, "guest", Role::User).await;
        let words = "/api/genre-sources/words";
        let put = |body: &'static str| call(&state, Method::PUT, words, Some(body), Some(&admin));
        let (status, _) = call(
            &state,
            Method::PUT,
            words,
            Some(r#"{"word":"Thug Rap","genre":"gangsta rap"}"#),
            Some(&user),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        // Only words the list lacks, only to genres on it.
        assert_eq!(
            put(r#"{"word":"Rock","genre":"Blues"}"#).await.0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            put(r#"{"word":"Thug Rap","genre":"Nonsense"}"#).await.0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            put(r#"{"word":"Thug Rap","genre":"gangsta rap"}"#).await.0,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            put(r#"{"word":"Tribute","genre":""}"#).await.0,
            StatusCode::NO_CONTENT
        );
        let (_, body) = get_body(&state, words, &admin).await;
        assert!(
            body.starts_with(r#"{"words":{"Thug Rap":"Gangsta rap","Tribute":""},"names":["#),
            "{body}"
        );
        // A word given again replaces it; none forgets it.
        assert_eq!(
            put(r#"{"word":"thug rap","genre":null}"#).await.0,
            StatusCode::NO_CONTENT
        );
        let (_, body) = get_body(&state, words, &admin).await;
        assert!(body.starts_with(r#"{"words":{"Tribute":""}"#), "{body}");
        let (_, body) = get_body(&state, "/api/genre-sources", &admin).await;
        assert!(body.contains(r#""totals":{"albums":0"#), "{body}");
        // A name the list knows another way ("rap" is hip hop's) is taken.
        assert_eq!(
            put(r#"{"word":"Jazzy Hip-Hop","genre":"rap"}"#).await.0,
            StatusCode::NO_CONTENT
        );
        let (_, body) = get_body(&state, words, &admin).await;
        assert!(body.contains(r#""Jazzy Hip-Hop":"Hip hop""#), "{body}");
        // The families come first in the names to pick from.
        let names = body.split(r#""names":["#).nth(1).unwrap_or_default();
        assert!(names.starts_with(r#""Blues","#), "{names}");
        let (status, body) = get_body(
            &state,
            "/api/genre-sources/words/albums?word=Tribute",
            &admin,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "[]"));
    }

    #[tokio::test]
    async fn djinns_genres_are_written_into_allowed_files() {
        let state = AppState::for_tests().await;
        let admin = session(&state, "admin", Role::Admin).await;
        let files = "/api/genre-sources/files";
        // Locked like every change to the music folders.
        let (status, _) = call(&state, Method::POST, files, None, Some(&admin)).await;
        assert_eq!(status, StatusCode::LOCKED);
        state
            .store
            .set_setting(crate::protected::LEVEL, "off")
            .await
            .unwrap();
        let base = std::env::temp_dir().join(format!("djinn-genre-files-{}", std::process::id()));
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../djinn-engine/tests/fixtures/gapless_a.flac");
        let mut songs = Vec::new();
        for name in ["open", "shut"] {
            let dir = base.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            crate::folders::add_root_for_tests(&state, &dir).await;
            let song = dir.join("song.flac");
            std::fs::copy(&fixture, &song).unwrap();
            djinn_library::write::write_tags(
                &song,
                &[djinn_library::write::FieldValue {
                    field: "genre".into(),
                    value: Some("Rock; Pop".into()),
                }],
            )
            .unwrap();
            let path = song.to_string_lossy().into_owned();
            state
                .store
                .save_scanned(&[djinn_store::ScannedTrack {
                    path: path.clone(),
                    title: "song".into(),
                    ..Default::default()
                }])
                .await
                .unwrap();
            crate::library_api::reread(&state, std::slice::from_ref(&path))
                .await
                .unwrap();
            songs.push(song);
        }
        // Set by hand, so DJINN's choice keeps it.
        let ids: Vec<i64> = state
            .store
            .genre_file_rows(0, 10)
            .await
            .unwrap()
            .into_iter()
            .map(|(id, _, _)| id)
            .collect();
        state
            .store
            .edit_tags(
                &ids,
                &djinn_store::TagChange {
                    genre: Some(Some("Synth-pop, New wave".into())),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        state
            .store
            .set_setting(crate::editable::KEY, &base.join("open").to_string_lossy())
            .await
            .unwrap();
        let run = || async {
            let (status, _) = call(&state, Method::POST, files, None, Some(&admin)).await;
            assert_eq!(status, StatusCode::ACCEPTED);
            for _ in 0..200 {
                if !state.scan.genres.files_running.load(Ordering::Acquire) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
            let (_, body) = get_body(&state, files, &admin).await;
            serde_json::from_str::<serde_json::Value>(&body).unwrap()
        };
        let first = run().await;
        assert_eq!(
            (
                &first["written"],
                &first["view_only"],
                &first["failed"],
                &first["running"]
            ),
            (
                &serde_json::json!(1),
                &serde_json::json!(1),
                &serde_json::json!(0),
                &serde_json::json!(false)
            ),
            "{first}"
        );
        assert!(first["batch"].is_i64(), "{first}");
        let genre_of =
            |song: &std::path::Path| djinn_library::write::read(song, true).unwrap().genre;
        // Typed by hand as "Synth-pop": the list's name goes in.
        assert_eq!(genre_of(&songs[0]).as_deref(), Some("Synth pop, New wave"));
        assert_eq!(genre_of(&songs[1]).as_deref(), Some("Rock; Pop"));
        // Again: the allowed file already says it.
        let again = run().await;
        assert_eq!(
            (&again["written"], &again["same"]),
            (&serde_json::json!(0), &serde_json::json!(1)),
            "{again}"
        );
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn discogs_tokens_are_letters_and_digits() {
        assert!(token_ok("abcdefghijABCDEFGHIJ0123456789abcdefghij"));
        assert!(!token_ok("short"));
        assert!(!token_ok("abcdefghijABCDEFGHIJ 0123456789abcdefgh"));
        assert!(!token_ok("abcdefghijABCDEFGHIJ;DROP TABLE settings"));
    }
}
