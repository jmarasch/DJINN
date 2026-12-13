//! Genre sources (Admin > Library): the order the sources count in, the
//! Discogs token, the background lookups (`djinn_library::genre_sources`),
//! and Clear and rebuild genres (the Library Editor window's Library Problems tab).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use djinn_library::genre_sources::{
    self as sources, Accounts, Progress, Source, SourceSetting, Summary,
};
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
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/genre-sources", get(status).put(save))
        .route("/genre-sources/lookup", post(lookup_now))
        .route("/genre-sources/rebuild", post(rebuild))
}

/// The accounts the sources may use.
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
    if !settings::lookups_on(&state.store).await {
        return Ok(());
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
    if changed {
        chosen(state).await;
    }
    Ok(())
}

/// After chosen genres change: genre pages, search and the mix see them.
async fn chosen(state: &AppState) {
    if let Ok(mut pulls) = state.genre_pulls.lock() {
        pulls.clear();
    }
    let _ = state.events.send(ServerEvent::LibraryChanged);
    crate::smart::refresh(state).await;
}

/// Works out chosen genres again (the order changed, or a rebuild).
async fn choose_again(state: &AppState) -> anyhow::Result<()> {
    sources::choose(&state.store).await?;
    chosen(state).await;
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
    /// Online lookups are on (the sources are only asked then).
    lookups_on: bool,
    running: bool,
    progress: Progress,
    last: Option<Summary>,
    finished_at: Option<i64>,
    counts: djinn_store::GenreCounts,
    /// Words sources gave that DJINN's genre web doesn't know, most first.
    unknown: Vec<(String, usize)>,
}

async fn status(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<Status>> {
    let accounts = accounts(&state).await?;
    let order = sources::order(&state.store)
        .await
        .map_err(anyhow::Error::from)?;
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
                on: s.on,
                missing: accounts.missing(s.source),
            })
            .collect(),
        has_discogs_token: accounts.discogs.is_some(),
        lookups_on: settings::lookups_on(&state.store).await,
        running: job.running.load(Ordering::Acquire),
        progress: job.progress.lock().map(|p| p.clone()).unwrap_or_default(),
        finished_at: last.as_ref().map(|(_, at)| *at),
        last: last.map(|(s, _)| s),
        counts: state.store.genre_counts().await?,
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
    if let Some(list) = body.sources {
        let text = serde_json::to_string(&list).map_err(anyhow::Error::from)?;
        let tidy = sources::parse_order(Some(&text));
        let text = serde_json::to_string(&tidy).map_err(anyhow::Error::from)?;
        state.store.set_setting(sources::ORDER, &text).await?;
        choose_again(&state).await?;
        ask = true;
    }
    if ask {
        start(&state);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn lookup_now(_: AdminUser, State(state): State<AppState>) -> StatusCode {
    start(&state);
    StatusCode::ACCEPTED
}

#[derive(Serialize)]
struct RebuildDone {
    /// Songs whose genre set by hand was taken off.
    corrections: usize,
}

/// Clears every genre DJINN keeps (each source's answers, the genres
/// chosen from them, albums' and artists' genres, genres set by hand and
/// AI styles taken off songs) and asks the sources again. Files are never
/// changed; songs show their file's genre (when DJINN's genre web knows
/// it) until a source answers.
async fn rebuild(
    Elevated(admin): Elevated,
    device: Device,
    State(state): State<AppState>,
) -> ApiResult<Json<RebuildDone>> {
    crate::protected::audit(&state, &admin, device.ip.as_deref(), "genres_rebuilt", "").await;
    let job = &state.scan.genres;
    job.stop.store(true, Ordering::Release);
    let corrected = state.store.clear_genres().await?;
    // Songs whose genre was set by hand read their file's again.
    if !corrected.is_empty() {
        crate::library_api::reread(&state, &corrected).await?;
    }
    choose_again(&state).await?;
    if let Ok(mut last) = job.last.lock() {
        *last = None;
    }
    start(&state);
    Ok(Json(RebuildDone {
        corrections: corrected.len(),
    }))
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
        let (status, _) = call(&state, Method::POST, rebuild, None, Some(&admin)).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[test]
    fn discogs_tokens_are_letters_and_digits() {
        assert!(token_ok("abcdefghijABCDEFGHIJ0123456789abcdefghij"));
        assert!(!token_ok("short"));
        assert!(!token_ok("abcdefghijABCDEFGHIJ 0123456789abcdefgh"));
        assert!(!token_ok("abcdefghijABCDEFGHIJ;DROP TABLE settings"));
    }
}
