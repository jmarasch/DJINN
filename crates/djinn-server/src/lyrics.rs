//! Lyrics: a background job finds them (a `.lrc` beside each song, its tags,
//! then LRCLIB when the admin allows), and routes serve them to the party
//! app, GO, the public lyrics page (`/lyrics`, which can be turned off) and
//! an export of `.lrc` files laid out like the library.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use djinn_library::lyrics::{self as found, Found, Line};
use djinn_store::{LyricsCounts, NewLyrics, StoredLyrics};
use serde::{Deserialize, Serialize};

use crate::auth::{AdminUser, CurrentUser};
use crate::error::{ApiError, ApiResult};
use crate::events::{NowPlaying, PlayerState};
use crate::settings;
use crate::state::AppState;

/// Setting key: ask LRCLIB about songs without lyrics. Off unless "1".
pub const LYRICS_LOOKUP: &str = "lyrics_lookup";
/// Setting key: the public lyrics page; on unless "0".
pub const LYRICS_PAGE: &str = "lyrics_page";
/// Setting key: show a note on lyrics an AI worked on; on unless "0".
pub const LYRICS_AI_NOTE: &str = "lyrics_ai_note";

/// Files read between checks on whether heavy work may run.
const READ_BATCH: i64 = 200;
/// Songs asked about per batch, and the pause between questions, so a free
/// service isn't hammered.
const LOOKUP_BATCH: i64 = 50;
const LOOKUP_PAUSE: Duration = Duration::from_millis(400);

static RUNNING: AtomicBool = AtomicBool::new(false);
/// Asked to run again while running (a library check, a setting turned on).
static AGAIN: AtomicBool = AtomicBool::new(false);
/// What the job is doing, for Admin: "", "reading" or "looking up".
static PHASE: std::sync::Mutex<&'static str> = std::sync::Mutex::new("");

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/tracks/{id}/lyrics", get(track_lyrics))
        .route("/search/lyrics", get(search_lyrics))
        .route("/lyrics/status", get(status))
        .route("/lyrics/settings", get(get_settings).put(put_settings))
        .route("/lyrics/recheck", post(recheck))
        .route(
            "/lyrics/{track_id}/block",
            post(block_lyrics).delete(allow_lyrics),
        )
        .route("/lyrics/no-words", axum::routing::put(set_no_words))
        .route("/lyrics/blocks", axum::routing::delete(allow_all_lyrics))
        .route("/lyrics/export", get(export))
        .route("/lyrics-page", get(page))
        .route("/lyrics-page/events", get(crate::sse::lyrics_events))
        .route("/lyrics-page/art/{hash}", get(page_art))
}

// --- The job ---

/// Starts looking for lyrics in the background, or has a running search go
/// round again when it's done.
pub fn start(state: &AppState) {
    if RUNNING.swap(true, Ordering::AcqRel) {
        AGAIN.store(true, Ordering::Release);
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        tell(&state, true).await;
        loop {
            AGAIN.store(false, Ordering::Release);
            if let Err(e) = read_files(&state).await {
                tracing::warn!(error = %format!("{e:#}"), "reading lyrics failed");
            }
            if settings::flag(&state.store, LYRICS_LOOKUP, true)
                .await
                .unwrap_or(false)
            {
                if let Err(e) = look_up(&state).await {
                    tracing::warn!(error = %format!("{e:#}"), "looking up lyrics failed");
                }
            }
            if !AGAIN.load(Ordering::Acquire) {
                break;
            }
        }
        set_phase("");
        RUNNING.store(false, Ordering::Release);
        tell(&state, true).await;
        crate::lyrics_verify::look_for_signs(&state);
    });
}

fn set_phase(phase: &'static str) {
    if let Ok(mut p) = PHASE.lock() {
        *p = phase;
    }
}

/// How finding lyrics is going, for the Library tab's progress box.
#[derive(Clone, Debug, Serialize)]
pub struct Progress {
    pub running: bool,
    /// "reading", "looking up", or "" (idle, or waiting its turn: `held`).
    pub phase: &'static str,
    pub held: Option<crate::background::Held>,
    pub songs: i64,
    /// Songs with lyrics, timed or not.
    pub words: i64,
    pub timed: i64,
    /// Files still to read.
    pub unread: i64,
    /// Songs without lyrics still to ask LRCLIB about; 0 with lookups off.
    pub to_ask: i64,
}

pub async fn progress(state: &AppState) -> ApiResult<Progress> {
    let counts = state.store.lyrics_counts().await?;
    let running = RUNNING.load(Ordering::Acquire);
    let phase = PHASE.lock().map(|p| *p).unwrap_or("");
    let lookups = settings::flag(&state.store, LYRICS_LOOKUP, true).await?;
    Ok(Progress {
        running,
        phase,
        held: (running && phase.is_empty())
            .then(|| crate::background::waiting(state))
            .flatten(),
        songs: counts.songs,
        words: counts.synced + counts.plain,
        timed: counts.synced,
        unread: counts.unread,
        to_ask: if lookups { counts.not_looked_up } else { 0 },
    })
}

/// When progress was last sent, so a quick batch doesn't flood pages.
static SENT_AT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
const SEND_EVERY_MS: i64 = 3_000;

/// Tells open pages how it's going; `now` skips the pause between updates.
async fn tell(state: &AppState, now: bool) {
    let at = djinn_store::now_ms();
    if !now && at - SENT_AT.load(Ordering::Relaxed) < SEND_EVERY_MS {
        return;
    }
    SENT_AT.store(at, Ordering::Relaxed);
    if let Ok(p) = progress(state).await {
        let _ = state.events.send(crate::events::ServerEvent::Lyrics(p));
    }
}

fn to_new(found: &Found) -> NewLyrics<'_> {
    NewLyrics {
        synced: found.synced.as_deref(),
        plain: found.plain.as_deref(),
        instrumental: found.instrumental,
        source: found.source.as_str(),
    }
}

/// Stores what reading a song's file found. Nothing but junk (a watermark, web
/// page code, an "Instrumental" placeholder) counts as no lyrics, kept as a
/// problem and looked up afresh; real words are saved, and when junk came with
/// them the file is still flagged so it can be cleaned. Shared by the read job
/// and the lyrics cleanup, which re-stores from the cleaned file.
pub(crate) async fn store_found(
    store: &djinn_store::Store,
    id: i64,
    mtime: i64,
    found: Option<&Found>,
) -> anyhow::Result<()> {
    let has_words = found.is_some_and(|f| f.plain.is_some() || f.synced.is_some());
    let junk = found.and_then(|f| f.promo.as_deref());
    if !has_words {
        if let Some(mark) = junk {
            let instrumental = found.is_some_and(|f| f.instrumental);
            store
                .note_junk_lyrics(id, mtime, mark, instrumental)
                .await?;
            return Ok(());
        }
    }
    let new = found.map(to_new).unwrap_or(NewLyrics::NONE);
    store.save_read_lyrics(id, mtime, &new).await?;
    if has_words {
        if let Some(mark) = junk {
            store.note_lyrics_junk(id, mark).await?;
        }
    }
    Ok(())
}

/// When the `.lrc` beside a song was last changed; 0 when there's none.
pub(crate) fn lrc_mtime(song: &Path) -> i64 {
    found::sidecar(song)
        .and_then(|p| crate::editor_api::stat(&p).ok())
        .map_or(0, |(_, mtime)| mtime)
}

/// Has songs read again whose `.lrc` came, went or changed while the song
/// file stayed the same. The first look only notes what's there.
async fn note_changed_lrc(state: &AppState) -> anyhow::Result<()> {
    let songs = state.store.lrc_seen().await?;
    for part in songs.chunks(2_000) {
        let part = part.to_vec();
        let (first, changed) = tokio::task::spawn_blocking(move || {
            let (mut first, mut changed) = (Vec::new(), Vec::new());
            for song in part {
                let path = Path::new(&song.path);
                let now = lrc_mtime(path);
                match song.lrc_mtime {
                    Some(seen) if seen == now => {}
                    // Never looked, but where the lyrics came from tells of
                    // a `.lrc` that has gone or come since.
                    None if (song.source == "lrc") != (now != 0) && path.is_file() => {
                        changed.push((song.id, now));
                    }
                    None => first.push((song.id, now)),
                    // A folder that's away for now takes its `.lrc` files
                    // with it: that isn't a removal.
                    Some(_) if now == 0 && !path.is_file() => {}
                    Some(_) => changed.push((song.id, now)),
                }
            }
            (first, changed)
        })
        .await?;
        if !first.is_empty() {
            state.store.save_lrc_seen(&first, false).await?;
        }
        if !changed.is_empty() {
            state.store.save_lrc_seen(&changed, true).await?;
        }
        if *state.shutdown.borrow() {
            break;
        }
    }
    Ok(())
}

async fn read_files(state: &AppState) -> anyhow::Result<()> {
    note_changed_lrc(state).await?;
    loop {
        let batch = state.store.lyrics_to_read(READ_BATCH).await?;
        if batch.is_empty() {
            return Ok(());
        }
        let go_on = crate::background::wait_turn(
            state,
            || async { true },
            || async {
                set_phase("");
                tell(state, true).await;
            },
        )
        .await;
        if !go_on || *state.shutdown.borrow() {
            return Ok(());
        }
        set_phase("reading");
        let paths: Vec<PathBuf> = batch.iter().map(|t| PathBuf::from(&t.path)).collect();
        let results = tokio::task::spawn_blocking(move || {
            // The `.lrc`'s time first: one changed while it's read is read
            // again next time.
            paths
                .iter()
                .map(|p| (lrc_mtime(p), found::local(p)))
                .collect::<Vec<_>>()
        })
        .await?;
        let mut seen = Vec::new();
        for (song, (lrc, result)) in batch.iter().zip(results) {
            store_found(&state.store, song.id, song.mtime, result.as_ref()).await?;
            seen.push((song.id, lrc));
        }
        state.store.save_lrc_seen(&seen, false).await?;
        tell(state, false).await;
    }
}

async fn look_up(state: &AppState) -> anyhow::Result<()> {
    let lrclib = found::Lrclib::new()?;
    loop {
        let batch = state.store.lyrics_to_look_up(LOOKUP_BATCH).await?;
        if batch.is_empty() {
            return Ok(());
        }
        set_phase("looking up");
        for song in batch {
            if *state.shutdown.borrow()
                || !settings::flag(&state.store, LYRICS_LOOKUP, true).await?
            {
                return Ok(());
            }
            let query = found::Query {
                artist: &song.artist,
                title: &song.title,
                album: song.album.as_deref(),
                duration_ms: song.duration_ms,
            };
            // A failed lookup (offline, LRCLIB down) stops this round
            // without marking anything, so the songs are asked again later.
            let answer = lrclib.get(&query).await?;
            state
                .store
                .save_looked_up_lyrics(song.id, answer.as_ref().map(to_new).as_ref())
                .await?;
            tell(state, false).await;
            tokio::time::sleep(LOOKUP_PAUSE).await;
        }
    }
}

// --- What pages get ---

/// A song's lyrics as pages show them: timed lines when there are some,
/// otherwise the plain words.
#[derive(Serialize)]
pub struct LyricsView {
    lines: Option<Vec<Line>>,
    plain: Option<String>,
    instrumental: bool,
    source: String,
    /// "made" (an AI wrote the words by listening: they may be wrong) or
    /// "synced" (a person's words that an AI timed), when an AI worked on them.
    ai: Option<&'static str>,
    ai_model: Option<String>,
    /// How well the AI's timing matched the words, in percent.
    ai_match: Option<i64>,
}

impl From<StoredLyrics> for LyricsView {
    fn from(l: StoredLyrics) -> Self {
        let lines = l
            .synced
            .as_deref()
            .map(found::parse)
            .filter(|lines| !lines.is_empty());
        LyricsView {
            lines,
            plain: l.plain,
            instrumental: l.instrumental,
            source: l.source,
            ai: match l.ai {
                1 => Some("made"),
                2 => Some("synced"),
                _ => None,
            },
            ai_model: l.ai_model,
            ai_match: l.ai_match,
        }
    }
}

pub async fn lyrics_for(state: &AppState, track_id: i64) -> ApiResult<Option<LyricsView>> {
    let mut view = state.store.lyrics(track_id).await?.map(LyricsView::from);
    // The admin can turn the note about AI-made lyrics off.
    if let Some(v) = view.as_mut() {
        if !settings::flag(&state.store, LYRICS_AI_NOTE, true).await? {
            v.ai = None;
        }
    }
    Ok(view)
}

async fn track_lyrics(
    _: CurrentUser,
    State(state): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> ApiResult<Json<Option<LyricsView>>> {
    Ok(Json(lyrics_for(&state, id).await?))
}

/// A song whose words match a search, with the line that matched best.
#[derive(Serialize)]
pub struct LyricHit {
    pub track: djinn_store::Track,
    /// The line that matched best, or two lines joined by " / " when the
    /// words run from one into the next.
    pub line: String,
    /// How the song matched: "phrase" (the words in order), "words" (every
    /// word somewhere) or "close" (most of the words, for lyrics remembered a
    /// little wrong).
    pub how: &'static str,
}

/// Songs looked at for a close match, at most: the best by the rarest words.
const CLOSE_CANDIDATES: i64 = 400;

/// The words typed, as the lyrics index splits them.
fn query_words(query: &str) -> Vec<String> {
    query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Songs whose lyrics match what was typed, best first: the words in order,
/// then every word anywhere, then (when `forgiving`, for three words or
/// more) songs with most of the words. Without `forgiving` it takes two
/// words at least, since one word matches too much among names.
pub async fn search(
    state: &AppState,
    query: &str,
    limit: i64,
    forgiving: bool,
) -> ApiResult<Vec<LyricHit>> {
    use djinn_store::LyricsMatch;
    let words = query_words(query);
    if words.len() < if forgiving { 1 } else { 2 } {
        return Ok(Vec::new());
    }
    let mut tiers = Vec::new();
    if words.len() >= 2 {
        tiers.push((LyricsMatch::Phrase, "phrase"));
    }
    tiers.push((LyricsMatch::AllWords, "words"));
    if forgiving && words.len() >= 3 {
        tiers.push((LyricsMatch::AnyWord, "close"));
    }
    let wanted = usize::try_from(limit).unwrap_or(0);
    let mut seen = std::collections::HashSet::new();
    let mut found: Vec<(i64, String, &'static str)> = Vec::new();
    for (how, name) in tiers {
        if found.len() >= wanted {
            break;
        }
        if how == LyricsMatch::AnyWord {
            let hits = state
                .store
                .search_lyrics_by(query, how, CLOSE_CANDIDATES)
                .await?;
            let least = close_enough(words.len());
            let mut close: Vec<((usize, usize), i64, String)> = hits
                .into_iter()
                .filter(|(id, _)| !seen.contains(id))
                .map(|(id, plain)| {
                    let toks = tokens(&plain);
                    (
                        (longest_run(&toks, &words), words_found(&toks, &words)),
                        id,
                        plain,
                    )
                })
                .filter(|((_, n), ..)| *n >= least)
                .collect();
            // Most words in a row first, then most words; equals keep the
            // index's order (rarer words).
            close.sort_by_key(|a| std::cmp::Reverse(a.0));
            for (_, id, plain) in close.into_iter().take(wanted - found.len()) {
                seen.insert(id);
                found.push((id, plain, name));
            }
            continue;
        }
        for (id, plain) in state.store.search_lyrics_by(query, how, limit).await? {
            if found.len() < wanted && seen.insert(id) {
                found.push((id, plain, name));
            }
        }
    }
    let ids: Vec<i64> = found.iter().map(|h| h.0).collect();
    let mut tracks: std::collections::HashMap<i64, djinn_store::Track> = state
        .store
        .tracks_by_ids(&ids)
        .await?
        .into_iter()
        .map(|t| (t.id, t))
        .collect();
    Ok(found
        .into_iter()
        .filter_map(|(id, plain, how)| {
            Some(LyricHit {
                track: tracks.remove(&id)?,
                line: best_line(&plain, &words),
                how,
            })
        })
        .collect())
}

/// How many of `n` words a close match must have: most of them, two at least.
fn close_enough(n: usize) -> usize {
    (n * 3).div_ceil(5).max(2)
}

/// A text's words, as `query_words` splits them.
fn tokens(text: &str) -> Vec<String> {
    query_words(text)
}

/// Whether a word typed matches a word of the lyrics; the last word typed
/// may be the start of one.
fn word_is(typed: &str, token: &str, last: bool) -> bool {
    if last {
        token.starts_with(typed)
    } else {
        token == typed
    }
}

/// How many of the words typed are among `tokens`.
fn words_found(tokens: &[String], words: &[String]) -> usize {
    let last = words.len().saturating_sub(1);
    words
        .iter()
        .enumerate()
        .filter(|(i, w)| tokens.iter().any(|t| word_is(w, t, *i == last)))
        .count()
}

/// The most words typed that are in `tokens` side by side, in the order typed.
fn longest_run(tokens: &[String], words: &[String]) -> usize {
    let last = words.len().saturating_sub(1);
    let mut best = 0;
    for start in 0..tokens.len() {
        for first in 0..words.len() {
            let run = tokens[start..]
                .iter()
                .zip(&words[first..])
                .enumerate()
                .take_while(|(i, (t, w))| word_is(w, t, first + i == last))
                .count();
            best = best.max(run);
        }
    }
    best
}

/// Whether the words typed are in `tokens` side by side, in order.
fn has_phrase(tokens: &[String], words: &[String]) -> bool {
    if words.len() < 2 || tokens.len() < words.len() {
        return false;
    }
    let last = words.len() - 1;
    tokens.windows(words.len()).any(|run| {
        run.iter()
            .zip(words)
            .enumerate()
            .all(|(i, (t, w))| word_is(w, t, i == last))
    })
}

/// The line with the words in order, else the most of them, the earliest of
/// equals; two lines when the words run across them and one line has fewer.
fn best_line(plain: &str, words: &[String]) -> String {
    let lines: Vec<&str> = plain
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let mut best: Option<((bool, usize, bool), String)> = None;
    for i in 0..lines.len() {
        for span in 1..=2 {
            let Some(window) = lines.get(i..i + span) else {
                continue;
            };
            let toks = tokens(&window.join(" "));
            let score = (
                has_phrase(&toks, words),
                words_found(&toks, words),
                span == 1,
            );
            if best.as_ref().is_none_or(|(b, _)| score > *b) {
                best = Some((score, window.join(" / ")));
            }
        }
    }
    best.map(|(_, line)| line).unwrap_or_default()
}

#[derive(Deserialize)]
struct LyricsSearch {
    #[serde(default)]
    q: String,
    limit: Option<i64>,
}

#[derive(Serialize)]
struct LyricsFound {
    hits: Vec<LyricHit>,
    /// More songs match than were sent: ask again with a bigger `limit`.
    more: bool,
    /// The party mode that's on hid some that matched.
    hidden: bool,
}

/// Songs a lyrics search sends at most at once.
const MAX_LYRIC_SEARCH: i64 = 200;

/// Search in lyrics only, forgiving a word or two remembered wrong.
async fn search_lyrics(
    _: CurrentUser,
    party: crate::party_modes::AtTheParty,
    State(state): State<AppState>,
    Query(query): Query<LyricsSearch>,
) -> ApiResult<Json<LyricsFound>> {
    let limit = query.limit.unwrap_or(50).clamp(1, MAX_LYRIC_SEARCH);
    // Looks further while a party mode may hide some of them.
    let further = if party.0.is_some() { 4 } else { 1 };
    let mut hits = search(&state, &query.q, limit * further + 1, true).await?;
    let before = hits.len();
    hits.retain(|hit| party.song(hit.track.id));
    let hidden = hits.len() < before;
    let more = hits.len() > usize::try_from(limit).unwrap_or(0);
    hits.truncate(usize::try_from(limit).unwrap_or(0));
    Ok(Json(LyricsFound { hits, more, hidden }))
}

// --- Admin ---

#[derive(Serialize)]
struct Status {
    #[serde(flatten)]
    counts: LyricsCounts,
    running: bool,
    /// "reading", "looking up", or "" when idle.
    phase: &'static str,
}

async fn status(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<Status>> {
    Ok(Json(Status {
        counts: state.store.lyrics_counts().await?,
        running: RUNNING.load(Ordering::Acquire),
        phase: PHASE.lock().map(|p| *p).unwrap_or(""),
    }))
}

#[derive(Serialize, Deserialize)]
struct LyricsSettings {
    lookup: bool,
    page: bool,
    ai_note: bool,
}

async fn get_settings(
    _: AdminUser,
    State(state): State<AppState>,
) -> ApiResult<Json<LyricsSettings>> {
    Ok(Json(LyricsSettings {
        lookup: settings::flag(&state.store, LYRICS_LOOKUP, true).await?,
        page: page_on(&state).await?,
        ai_note: settings::flag(&state.store, LYRICS_AI_NOTE, true).await?,
    }))
}

async fn put_settings(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<LyricsSettings>,
) -> ApiResult<StatusCode> {
    let was = settings::flag(&state.store, LYRICS_LOOKUP, true).await?;
    settings::set_flag(&state.store, LYRICS_LOOKUP, body.lookup).await?;
    settings::set_flag(&state.store, LYRICS_PAGE, body.page).await?;
    settings::set_flag(&state.store, LYRICS_AI_NOTE, body.ai_note).await?;
    if body.lookup && !was {
        start(&state);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Default)]
struct BlockBody {
    #[serde(default)]
    reason: Option<String>,
}

/// Removes a song's lyrics as wrong or bad and remembers where they came
/// from, so that source's same text isn't taken again.
async fn block_lyrics(
    admin: AdminUser,
    State(state): State<AppState>,
    UrlPath(track_id): UrlPath<i64>,
    body: Option<Json<BlockBody>>,
) -> ApiResult<StatusCode> {
    let reason = body
        .and_then(|b| b.0.reason)
        .map(|r| r.trim().chars().take(200).collect::<String>())
        .filter(|r| !r.is_empty());
    let source = state
        .store
        .block_lyrics(track_id, admin.0.id, reason.as_deref())
        .await?
        .ok_or_else(|| ApiError::not_found_with("that song has no lyrics"))?;
    state.store.clear_lyrics_reports(track_id).await?;
    tracing::info!(track_id, source, "lyrics removed as bad");
    // Open lyrics pages and the Library tab's numbers follow.
    tell(&state, true).await;
    Ok(StatusCode::NO_CONTENT)
}

/// The most songs marked at once.
const MAX_NO_WORDS: usize = 5000;

#[derive(Deserialize)]
struct NoWords {
    ids: Vec<i64>,
    /// They have no words; false takes the mark off.
    no_words: bool,
}

/// Marks songs as having no words to sing (only in DJINN's database), so
/// they aren't listed as missing lyrics or looked up, or takes that back.
/// Says how many changed; songs that have lyrics don't.
async fn set_no_words(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<NoWords>,
) -> ApiResult<Json<serde_json::Value>> {
    if body.ids.is_empty() || body.ids.len() > MAX_NO_WORDS {
        return Err(ApiError::bad_request(format!(
            "choose 1 to {MAX_NO_WORDS} songs"
        )));
    }
    let songs = if body.no_words {
        state.store.mark_no_words(&body.ids).await?
    } else {
        let songs = state.store.unmark_no_words(&body.ids).await?;
        start(&state);
        songs
    };
    tell(&state, true).await;
    Ok(Json(serde_json::json!({ "songs": songs })))
}

/// Lets one song's removed lyrics come back (they're read and asked about again).
async fn allow_lyrics(
    _: AdminUser,
    State(state): State<AppState>,
    UrlPath(track_id): UrlPath<i64>,
) -> ApiResult<StatusCode> {
    state.store.allow_lyrics_again(Some(track_id)).await?;
    start(&state);
    Ok(StatusCode::NO_CONTENT)
}

async fn allow_all_lyrics(_: AdminUser, State(state): State<AppState>) -> ApiResult<StatusCode> {
    state.store.allow_lyrics_again(None).await?;
    start(&state);
    Ok(StatusCode::NO_CONTENT)
}

async fn recheck(_: AdminUser, State(state): State<AppState>) -> ApiResult<StatusCode> {
    state.store.recheck_lyrics().await?;
    start(&state);
    Ok(StatusCode::ACCEPTED)
}

/// Where a song's `.lrc` goes in the export: under its music folder's name,
/// at the same place as the song, named like it.
pub(crate) fn export_name(song: &Path, roots: &[PathBuf]) -> String {
    let lrc = song.with_extension("lrc");
    let relative = roots
        .iter()
        .filter(|root| lrc.starts_with(root))
        .max_by_key(|root| root.components().count())
        .and_then(|root| {
            let inside = lrc.strip_prefix(root).ok()?;
            let name = root.file_name().map(PathBuf::from).unwrap_or_default();
            Some(name.join(inside))
        })
        .unwrap_or_else(|| {
            lrc.components()
                .filter(|c| matches!(c, std::path::Component::Normal(_)))
                .collect()
        });
    relative
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

async fn export(_: AdminUser, State(state): State<AppState>) -> ApiResult<Response> {
    let roots = crate::folders::library_roots(&state).await?;
    let songs = state.store.lyrics_for_export().await?;
    let zip = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<u8>> {
        use zip::write::SimpleFileOptions;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut used = std::collections::HashSet::new();
        for (path, synced, plain) in songs {
            let Some(text) = found::export_text(synced.as_deref(), plain.as_deref()) else {
                continue;
            };
            let name = export_name(Path::new(&path), &roots);
            // Two songs differing only by extension share a .lrc name.
            if name.is_empty() || !used.insert(name.clone()) {
                continue;
            }
            zip.start_file(name, options)?;
            zip.write_all(text.as_bytes())?;
        }
        Ok(zip.finish()?.into_inner())
    })
    .await??;
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"djinn-lyrics.zip\"",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        zip,
    )
        .into_response())
}

// --- The lyrics page ---

pub async fn page_on(state: &AppState) -> ApiResult<bool> {
    Ok(settings::flag(&state.store, LYRICS_PAGE, true).await?)
}

pub async fn check_page(state: &AppState) -> ApiResult<()> {
    if page_on(state).await? {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "the lyrics page is turned off. The host can turn it on under Admin > Library.",
        ))
    }
}

#[derive(Serialize)]
struct PageSnapshot {
    #[serde(flatten)]
    now_playing: NowPlaying,
    player: PlayerState,
    lyrics: Option<LyricsView>,
    /// Requests waiting, for the page's Coming up.
    queue: Vec<djinn_store::QueueItem>,
    /// The join link, for the page's QR code.
    join_url: String,
}

#[derive(Deserialize)]
struct PageQuery {
    /// Just the lyrics of this song (the page asks when the song changes).
    track: Option<i64>,
    /// Which room to show (Main when missing).
    room: Option<i64>,
}

async fn page(
    State(state): State<AppState>,
    Query(query): Query<PageQuery>,
) -> ApiResult<Response> {
    check_page(&state).await?;
    let room = state
        .rooms
        .leader(query.room.unwrap_or(djinn_store::MAIN_ROOM));
    let (now_playing, player) = {
        let jukebox = state.sound_jukebox_for(room);
        let jukebox = jukebox.lock().await;
        (jukebox.now_playing(), jukebox.player_state())
    };
    let playing = now_playing.current.as_ref().map(|e| e.track.id);
    if let Some(track) = query.track {
        // Only the song playing, so the page shows nothing it couldn't.
        if Some(track) != playing {
            return Err(ApiError::not_found());
        }
        return Ok(Json(lyrics_for(&state, track).await?).into_response());
    }
    let lyrics = match playing {
        Some(id) => lyrics_for(&state, id).await?,
        None => None,
    };
    Ok(Json(PageSnapshot {
        now_playing,
        player,
        lyrics,
        queue: state.store.queue(room).await?,
        // The room asked for, so phones join the room this screen is in.
        join_url: crate::api::join_url_for(&state, query.room),
    })
    .into_response())
}

async fn page_art(
    State(state): State<AppState>,
    UrlPath(hash): UrlPath<String>,
    Query(query): Query<crate::library_api::ArtQuery>,
) -> ApiResult<impl IntoResponse> {
    check_page(&state).await?;
    crate::library_api::serve_art(&state, hash, query).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{call, get_body, session};
    use axum::http::Method;
    use djinn_store::Role;

    #[tokio::test]
    async fn a_changed_lrc_is_read_though_the_song_is_as_it_was() {
        let state = AppState::for_tests().await;
        let dir = std::env::temp_dir().join(format!("djinn-lrc-seen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (song, lrc) = (dir.join("Song.mp3"), dir.join("Song.lrc"));
        std::fs::write(&song, b"no tags").unwrap();
        state
            .store
            .save_scanned(&[djinn_store::ScannedTrack {
                path: song.to_string_lossy().into(),
                size: 7,
                mtime: 1,
                title: "Song".into(),
                ..Default::default()
            }])
            .await
            .unwrap();
        let id = state.store.tracks_by_ids(&[1]).await.unwrap()[0].id;
        let put = |words: &str, at: u64| {
            std::fs::write(&lrc, words).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&lrc)
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(at))
                .unwrap();
        };
        let words = || async {
            read_files(&state).await.unwrap();
            state.store.lyrics(id).await.unwrap().and_then(|l| l.plain)
        };
        put("The first words", 1_000);
        assert_eq!(words().await.as_deref(), Some("The first words"));
        // Changed right after the first read.
        put("Other words now", 2_000);
        assert_eq!(words().await.as_deref(), Some("Other words now"));
        std::fs::remove_file(&lrc).unwrap();
        assert_eq!(words().await, None);
        put("Back again", 3_000);
        assert_eq!(words().await.as_deref(), Some("Back again"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn lyrics_reach_members_search_and_the_page_until_its_off() {
        let state = AppState::for_tests().await;
        state
            .store
            .save_scanned(&[djinn_store::ScannedTrack {
                path: "/music/Band/Song.flac".into(),
                size: 1,
                mtime: 1,
                title: "Song".into(),
                artist: Some("Band".into()),
                ..Default::default()
            }])
            .await
            .unwrap();
        let id = state.store.tracks_by_ids(&[1]).await.unwrap()[0].id;
        let words = NewLyrics {
            synced: Some("[00:01.00]Is this the real life\n[00:05.00]Is this just fantasy"),
            plain: Some("Is this the real life\nIs this just fantasy"),
            instrumental: false,
            source: "lrc",
        };
        state.store.save_read_lyrics(id, 1, &words).await.unwrap();

        let path = format!("/api/tracks/{id}/lyrics");
        let (status, _) = call(&state, Method::GET, &path, None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let sam = session(&state, "sam", Role::User).await;
        let (status, body) = get_body(&state, &path, &sam).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            body.contains(r#"{"ms":5000,"text":"Is this just fantasy"}"#),
            "{body}"
        );

        let (_, body) = get_body(&state, "/api/search?q=just%20fantas", &sam).await;
        assert!(body.contains(r#""line":"Is this just fantasy""#), "{body}");
        let (_, body) = get_body(&state, "/api/search?q=fantasy", &sam).await;
        assert!(
            body.contains(r#""lyrics":[]"#),
            "one word finds nothing: {body}"
        );

        let (status, _) = call(&state, Method::GET, "/api/lyrics-page", None, None).await;
        assert_eq!(status, StatusCode::OK, "no sign-in needed");
        // Only the song playing.
        let asked = format!("/api/lyrics-page?track={id}");
        let (status, _) = call(&state, Method::GET, &asked, None, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = call(&state, Method::GET, "/api/lyrics/status", None, Some(&sam)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        // Only an admin says a song has no words, and lyrics it has stay.
        let body = format!(r#"{{"ids":[{id}],"no_words":true}}"#);
        let mark = "/api/lyrics/no-words";
        let (status, _) = call(&state, Method::PUT, mark, Some(&body), Some(&sam)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let admin = session(&state, "pat", Role::Admin).await;
        let (status, _) = call(&state, Method::PUT, mark, Some(&body), Some(&admin)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(state
            .store
            .lyrics(id)
            .await
            .unwrap()
            .unwrap()
            .plain
            .is_some());

        state.store.set_setting(LYRICS_PAGE, "0").await.unwrap();
        let (status, _) = call(&state, Method::GET, "/api/lyrics-page", None, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = call(&state, Method::GET, "/api/lyrics-page/events", None, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[test]
    fn exports_follow_the_library_layout() {
        let roots = vec![PathBuf::from("/music"), PathBuf::from("/data/More Music")];
        assert_eq!(
            export_name(
                Path::new("/music/Queen/Opera/11 Bohemian Rhapsody.flac"),
                &roots
            ),
            "music/Queen/Opera/11 Bohemian Rhapsody.lrc"
        );
        assert_eq!(
            export_name(Path::new("/data/More Music/A/b.mp3"), &roots),
            "More Music/A/b.lrc"
        );
        assert_eq!(
            export_name(Path::new("/elsewhere/x.ogg"), &roots),
            "elsewhere/x.lrc"
        );
    }

    #[test]
    fn the_matching_line_has_the_most_words() {
        let plain = "Is this the real life\nIs this just fantasy\nCaught in a landslide";
        let words = vec!["just".to_owned(), "fantasy".to_owned()];
        assert_eq!(best_line(plain, &words), "Is this just fantasy");
    }

    #[test]
    fn words_in_order_win_and_may_run_across_two_lines() {
        let plain = "Down by the river\nthe river runs\ncold and slow by the sea";
        let words = query_words("river runs cold");
        assert_eq!(
            best_line(plain, &words),
            "the river runs / cold and slow by the sea"
        );
        // The last word may be half typed; the others must be whole.
        let words = query_words("by the riv");
        assert_eq!(best_line(plain, &words), "Down by the river");
        assert!(!has_phrase(
            &tokens("by the river"),
            &query_words("b the river")
        ));
    }

    #[test]
    fn a_close_match_has_most_of_the_words() {
        assert_eq!(close_enough(3), 2);
        assert_eq!(close_enough(5), 3);
        assert_eq!(close_enough(8), 5);
        let song = tokens("Walking down the empty street tonight");
        assert_eq!(
            words_found(&song, &query_words("walking down an empty road")),
            3
        );
        let typed = query_words("sweet dreams are made of cheese");
        assert_eq!(
            longest_run(&tokens("Sweet dreams are made of this"), &typed),
            5
        );
        assert_eq!(
            longest_run(&tokens("love me sweet, are you made"), &typed),
            1
        );
    }
}
