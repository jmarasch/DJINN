//! Checking lyrics people wrote: the lyrics listener hears a song, DJINN
//! compares the words it heard with the ones the song has
//! (`djinn_library::lyrics_check`), and lyrics that aren't the song's are
//! listed in Library Problems and in a report to send to whoever looks after
//! the files. Songs whose text looks odd go first; how often each oddity
//! turned out to mean wrong lyrics is counted, so the finder gets better at
//! picking them out without listening.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use djinn_library::lyrics_check::{self as check, Sign, Verdict};
use djinn_store::{
    AiHeld, AiJob, CheckedLyrics, LyricsCheck, LyricsCheckCounts, RightLyrics, WrongLyrics,
};
use serde::{Deserialize, Serialize};

use crate::auth::AdminUser;
use crate::error::{ApiError, ApiResult};
use crate::problems_api::csv_cell;
use crate::settings;
use crate::state::AppState;

/// Setting key: a check is under way. Set by Start Checking, cleared by Pause
/// Checking and once nothing is left ([`finish_if_done`]).
pub const ON: &str = "lyrics_verify";
/// Setting key: check every song, not only the ones that look odd.
pub const ALL: &str = "lyrics_verify_all";

/// Setting key: how much of each song to listen to, in percent. The rest is
/// only heard when the part doesn't settle it.
pub const PART: &str = "lyrics_verify_part";
pub const PART_DEFAULT: i64 = 33;

/// Songs read at a time while looking for signs.
const PAGE: i64 = 2_000;
/// Verdicts between working out again what the signs mean.
const RETUNE_EVERY: u64 = 10;
/// The most songs asked for at once.
const MAX_ASKED: usize = 5_000;
/// The longest hearing kept, in characters.
const MAX_HEARD: usize = 20_000;
/// A song a worker holds longer than this isn't being listened to.
const HELD_MS: i64 = 30 * 60 * 1000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/lyrics/verify", get(status).put(put_settings))
        .route("/lyrics/verify/songs", post(ask))
        .route("/lyrics/verify/song/{id}", get(one).put(review))
        .route("/lyrics/verify/report.zip", get(report))
}

pub async fn is_on(state: &AppState) -> anyhow::Result<bool> {
    settings::flag(&state.store, ON, false).await
}

async fn odd_only(state: &AppState) -> anyhow::Result<bool> {
    Ok(!settings::flag(&state.store, ALL, false).await?)
}

/// Whether a listener would be given a song to check now.
pub async fn waiting(state: &AppState) -> anyhow::Result<bool> {
    let background = is_on(state).await? && crate::background::held(state).await.is_none();
    Ok(state
        .store
        .lyrics_checks_waiting(background, odd_only(state).await?, HELD_MS)
        .await?)
}

/// A song for `worker` to check. `free`: background work may run now.
pub async fn claim(
    state: &AppState,
    worker: &str,
    free: bool,
    lease_ms: i64,
) -> anyhow::Result<Option<AiJob>> {
    let background = free && is_on(state).await?;
    Ok(state
        .store
        .claim_lyrics_check(worker, background, odd_only(state).await?, lease_ms)
        .await?)
}

/// Ends the check once every song asked for has been listened to. Songs added
/// later wait for the next time someone starts one.
pub async fn finish_if_done(state: &AppState) -> anyhow::Result<()> {
    if !is_on(state).await? || LOOKING.load(Ordering::Acquire) {
        return Ok(());
    }
    let left = state
        .store
        .lyrics_checks_waiting(true, odd_only(state).await?, HELD_MS)
        .await?;
    let held = state
        .store
        .lyrics_checks_held(djinn_store::now_ms() - HELD_MS)
        .await?;
    if !left && held.is_empty() {
        settings::set_flag(&state.store, ON, false).await?;
        tracing::info!("lyrics check finished");
    }
    Ok(())
}

/// The part of a song its check needs to hear, from and to in milliseconds;
/// None for all of it.
pub async fn part(state: &AppState, job: &AiJob) -> anyhow::Result<Option<(i64, i64)>> {
    let percent = settings::number(&state.store, PART, PART_DEFAULT).await?;
    if percent >= 100 {
        return Ok(None);
    }
    let synced = state
        .store
        .lyrics(job.track_id)
        .await?
        .and_then(|l| l.synced);
    Ok(check::part_of(job.duration_ms, percent, synced.as_deref()))
}

/// What a worker heard, or why it couldn't listen.
#[derive(Deserialize)]
pub struct Heard {
    #[serde(default)]
    heard: String,
    #[serde(default)]
    instrumental: bool,
    #[serde(default)]
    sure_pct: Option<i64>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    pub elapsed_ms: Option<u64>,
    /// It only listened to the part it was told to.
    #[serde(default)]
    part: bool,
    /// It listened to the music as it is, its vocals not separated: quick,
    /// but it mishears and misses a lot.
    #[serde(default)]
    quick: bool,
    #[serde(default)]
    pub error: Option<String>,
}

static LISTENED: AtomicU64 = AtomicU64::new(0);
static LISTENED_MS: AtomicU64 = AtomicU64::new(0);

/// What a worker does next with the song it listened to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Next {
    /// The song is settled, or as settled as it gets.
    Done,
    /// Separate the vocals and listen again.
    Isolate,
    /// Listen to the whole song.
    Whole,
}

/// Compares what was heard with the song's lyrics and keeps the verdict, or
/// asks for a closer listen: a quick one only ever settles that lyrics are
/// right, and part of a song only when it matches or nothing does.
pub async fn take(state: &AppState, id: i64, body: Heard) -> anyhow::Result<Next> {
    if let Some(error) = &body.error {
        let error: String = error.chars().take(200).collect();
        state.store.fail_lyrics_check(id, &error).await?;
        return Ok(Next::Done);
    }
    let Some(plain) = state.store.lyrics(id).await?.and_then(|l| l.plain) else {
        // Removed while it was being listened to; its row went with them.
        return Ok(Next::Done);
    };
    let heard: String = body.heard.chars().take(MAX_HEARD).collect();
    let found = check::compare(&plain, &heard);
    if let Some(ms) = body.elapsed_ms {
        LISTENED_MS.fetch_add(ms, Ordering::Relaxed);
    }
    let settled = check::judge_part(&found, body.sure_pct, body.instrumental);
    let verdict = if body.quick {
        match settled {
            Some(Verdict::Right) => Verdict::Right,
            _ => return Ok(Next::Isolate),
        }
    } else if body.part {
        match settled {
            Some(verdict) => verdict,
            None => return Ok(Next::Whole),
        }
    } else {
        check::judge(&found, body.sure_pct, body.instrumental)
    };
    let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    let short = |t: &Option<String>| {
        t.as_ref()
            .map(|t| t.chars().take(80).collect::<String>())
            .filter(|t| !t.is_empty())
    };
    let (language, model) = (short(&body.language), short(&body.model));
    state
        .store
        .save_lyrics_check(
            id,
            &CheckedLyrics {
                verdict: verdict.as_str(),
                shared_pct: found.shared_pct,
                lyric_words: count(found.lyric_words),
                heard_words: count(found.heard_words),
                sure_pct: body.sure_pct.map(|s| s.clamp(0, 100)),
                language: language.as_deref(),
                heard: &heard,
                model: model.as_deref(),
            },
        )
        .await?;
    if matches!(verdict, Verdict::Wrong | Verdict::NoSinging) {
        tracing::info!(track_id = id, verdict = verdict.as_str(), "lyrics flagged");
    }
    if body.elapsed_ms.is_some()
        && (LISTENED.fetch_add(1, Ordering::Relaxed) + 1).is_multiple_of(RETUNE_EVERY)
    {
        retune(state).await?;
    }
    Ok(Next::Done)
}

// --- What the signs mean ---

/// How a sign has done so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
struct SignCount {
    /// Songs with it not listened to yet.
    waiting: i64,
    checked: i64,
    wrong: i64,
}

type SignCounts = Vec<(String, i64, i64, i64)>;

fn signs_in(set: &str) -> impl Iterator<Item = Sign> + '_ {
    set.split_whitespace().filter_map(Sign::parse)
}

fn count_signs(sets: &SignCounts) -> HashMap<Sign, SignCount> {
    let mut out: HashMap<Sign, SignCount> = HashMap::new();
    for (set, waiting, checked, wrong) in sets {
        for sign in signs_in(set) {
            let c = out.entry(sign).or_default();
            c.waiting += waiting;
            c.checked += checked;
            c.wrong += wrong;
        }
    }
    out
}

/// The chance lyrics with these signs are wrong: the most telling one's.
fn chance_of(set: &str, counts: &HashMap<Sign, SignCount>) -> i64 {
    signs_in(set)
        .map(|sign| {
            let c = counts.get(&sign).copied().unwrap_or_default();
            check::chance(sign, c.checked, c.wrong)
        })
        .max()
        .unwrap_or(0)
}

/// Works out each song's chance again from what listening found.
async fn retune(state: &AppState) -> anyhow::Result<()> {
    let sets = state.store.lyrics_sign_counts().await?;
    let counts = count_signs(&sets);
    for (set, waiting, _, _) in &sets {
        if *waiting > 0 {
            state
                .store
                .set_signs_chance(set, chance_of(set, &counts))
                .await?;
        }
    }
    Ok(())
}

static LOOKING: AtomicBool = AtomicBool::new(false);

/// Looks through every song's lyrics for signs when any are new: after the
/// lyrics job, and when checking is switched on.
pub fn look_for_signs(state: &AppState) {
    if LOOKING.swap(true, Ordering::AcqRel) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(e) = find_signs(&state).await {
            tracing::warn!(error = %format!("{e:#}"), "looking through the lyrics failed");
        }
        LOOKING.store(false, Ordering::Release);
    });
}

/// A song's signs so far, with what tells the same words on another title.
struct Looked {
    id: i64,
    title: String,
    /// The words sing its title.
    named: bool,
    print: Option<u64>,
    signs: Vec<Sign>,
}

async fn find_signs(state: &AppState) -> anyhow::Result<()> {
    if !state.store.lyrics_without_signs().await? {
        return Ok(());
    }
    // All of them, since the same words may be on an old song and a new one.
    let mut songs: Vec<Looked> = Vec::new();
    let mut after = 0;
    loop {
        let page = state.store.lyrics_texts(after, PAGE).await?;
        let Some(last) = page.last() else { break };
        after = last.track_id;
        songs.extend(
            tokio::task::spawn_blocking(move || {
                page.into_iter()
                    .map(|s| Looked {
                        id: s.track_id,
                        named: check::names_title(&s.plain, &s.title),
                        print: check::fingerprint(&s.plain),
                        signs: check::signs(&s.plain, s.synced.as_deref(), s.duration_ms),
                        title: s.title,
                    })
                    .collect::<Vec<_>>()
            })
            .await?,
        );
    }
    let shared = shared_words(&songs);
    let counts = count_signs(&state.store.lyrics_sign_counts().await?);
    let rows: Vec<(i64, String, i64)> = songs
        .into_iter()
        .map(|song| {
            let set: Vec<&str> = Sign::ALL
                .into_iter()
                .filter(|s| {
                    song.signs.contains(s) || (*s == Sign::SameWords && shared.contains(&song.id))
                })
                .map(Sign::as_str)
                .collect();
            let set = set.join(" ");
            let chance = chance_of(&set, &counts);
            (song.id, set, chance)
        })
        .collect();
    for part in rows.chunks(5_000) {
        state.store.save_lyrics_signs(part).await?;
    }
    *state.problem_counts.lock().await = None;
    Ok(())
}

/// Songs whose words are also on another song. The one whose title the words
/// sing is taken for their owner, and isn't one of them.
fn shared_words(songs: &[Looked]) -> HashSet<i64> {
    let mut texts: HashMap<u64, Vec<&Looked>> = HashMap::new();
    for song in songs {
        if let Some(print) = song.print {
            texts.entry(print).or_default().push(song);
        }
    }
    let mut shared = HashSet::new();
    for with_it in texts.values().filter(|s| s.len() > 1) {
        for song in with_it {
            if with_it.iter().any(|other| {
                (other.named || !song.named) && !check::same_song_titles(&song.title, &other.title)
            }) {
                shared.insert(song.id);
            }
        }
    }
    shared
}

// --- Admin ---

#[derive(Serialize)]
struct SignView {
    sign: &'static str,
    #[serde(flatten)]
    count: SignCount,
    chance: i64,
}

#[derive(Serialize)]
struct Status {
    on: bool,
    all: bool,
    /// How much of each song is listened to, in percent.
    part: i64,
    /// The listener is installed on this computer, or another one helps.
    ready: bool,
    /// It's installed here without what separates vocals, which checking
    /// needs, and no other computer helps.
    needs_vocals: bool,
    running: bool,
    held: Option<crate::background::Held>,
    counts: LyricsCheckCounts,
    secs_per_song: Option<f64>,
    now: Vec<AiHeld>,
    signs: Vec<SignView>,
}

async fn status(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<Status>> {
    let counts = count_signs(&state.store.lyrics_sign_counts().await?);
    let listened = LISTENED.load(Ordering::Relaxed);
    #[allow(clippy::cast_precision_loss)]
    let secs_per_song = (listened > 0)
        .then(|| LISTENED_MS.load(Ordering::Relaxed) as f64 / 1000.0 / listened as f64);
    let mut signs: Vec<SignView> = Sign::ALL
        .into_iter()
        .filter_map(|sign| {
            let count = *counts.get(&sign)?;
            Some(SignView {
                sign: sign.as_str(),
                chance: check::chance(sign, count.checked, count.wrong),
                count,
            })
        })
        .collect();
    signs.sort_by_key(|s| std::cmp::Reverse(s.chance));
    let dir = crate::ai_listener::dir(&state);
    let others = crate::ai_work::has_other_keys(&state).await?;
    Ok(Json(Status {
        needs_vocals: crate::ai_listener::installed(&dir)
            && !crate::ai_listener::can_isolate(&dir)
            && !others,
        on: is_on(&state).await?,
        all: !odd_only(&state).await?,
        part: settings::number(&state.store, PART, PART_DEFAULT).await?,
        ready: crate::ai_listener::installed(&dir) || others,
        running: crate::ai_listener::is_running(),
        held: crate::background::held(&state).await,
        counts: state.store.lyrics_check_counts().await?,
        secs_per_song,
        now: state
            .store
            .lyrics_checks_held(djinn_store::now_ms() - HELD_MS)
            .await?,
        signs,
    }))
}

#[derive(Deserialize)]
struct Choice {
    on: bool,
    all: bool,
    #[serde(default)]
    part: Option<i64>,
}

async fn put_settings(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<Choice>,
) -> ApiResult<StatusCode> {
    let was_on = is_on(&state).await?;
    if let Some(part) = body.part {
        if !(10..=100).contains(&part) {
            return Err(ApiError::bad_request("10 to 100 percent of each song"));
        }
        state.store.set_setting(PART, &part.to_string()).await?;
    }
    settings::set_flag(&state.store, ON, body.on).await?;
    settings::set_flag(&state.store, ALL, body.all).await?;
    if body.on && !was_on {
        look_for_signs(&state);
        crate::ai_work::wake_listener(&state).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Songs {
    ids: Vec<i64>,
}

/// Listens to these songs next, whether or not checking is switched on.
async fn ask(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<Songs>,
) -> ApiResult<Json<serde_json::Value>> {
    if body.ids.is_empty() || body.ids.len() > MAX_ASKED {
        return Err(ApiError::bad_request(format!(
            "choose 1 to {MAX_ASKED} songs"
        )));
    }
    if !crate::ai_listener::installed(&crate::ai_listener::dir(&state))
        && !crate::ai_work::has_other_keys(&state).await?
    {
        return Err(ApiError::conflict(
            "install the lyrics listener first, under Admin > AI > Lyrics",
        ));
    }
    let songs = state.store.ask_lyrics_checks(&body.ids).await?;
    if songs > 0 {
        crate::ai_work::wake_listener(&state).await;
    }
    Ok(Json(serde_json::json!({ "songs": songs })))
}

async fn one(
    _: AdminUser,
    State(state): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> ApiResult<Json<Option<LyricsCheck>>> {
    Ok(Json(state.store.lyrics_check(id).await?))
}

#[derive(Deserialize)]
struct Review {
    /// "right", "wrong", or nothing to take it back.
    said: Option<String>,
}

/// The admin's own word on a song's lyrics, which stands over the listener.
async fn review(
    _: AdminUser,
    State(state): State<AppState>,
    UrlPath(id): UrlPath<i64>,
    Json(body): Json<Review>,
) -> ApiResult<StatusCode> {
    let said = body.said.as_deref();
    if said.is_some_and(|s| !matches!(s, "right" | "wrong")) {
        return Err(ApiError::bad_request("right or wrong"));
    }
    if !state.store.review_lyrics(id, said).await? {
        return Err(ApiError::not_found_with("that song has no lyrics to check"));
    }
    retune(&state).await?;
    *state.problem_counts.lock().await = None;
    Ok(StatusCode::NO_CONTENT)
}

// --- The report ---

#[derive(Deserialize)]
struct ReportAsk {
    /// Also the songs that only look odd.
    #[serde(default)]
    odd: bool,
}

const README: &str = "Songs whose lyrics are not the song's own words, found by DJINN.\r\n\
\r\n\
To fix them with DJINN: Library Editor, Library Problems, Open Fix Report, and\r\n\
choose this zip as it is. DJINN shows what it would take out before it changes anything.\r\n\
\r\n\
djinn-report.json What DJINN reads: the wrong lyrics, and the songs whose lyrics are right.\r\n\
wrong-lyrics.csv  The list, for a spreadsheet: each song's file, what is wrong, and where\r\n\
                  the lyrics came from.\r\n\
lyrics            The lyrics each song has now, as .lrc files laid out like the music folders.\r\n\
heard             What a computer heard being sung, to compare. It makes mistakes; use it to\r\n\
                  recognize the song, not as lyrics.\r\n\
\r\n\
Where \"lyrics from\" says the .lrc file or the song's tags, the file itself needs fixing.\r\n\
LRCLIB and imports are only in DJINN.\r\n";

/// The songs with wrong lyrics as a zip, for whoever looks after the files.
async fn report(
    _: AdminUser,
    State(state): State<AppState>,
    Query(ask): Query<ReportAsk>,
) -> ApiResult<Response> {
    let songs = state.store.wrong_lyrics(ask.odd).await?;
    let right = state.store.right_lyrics().await?;
    let roots = crate::folders::library_roots(&state).await?;
    let zip = tokio::task::spawn_blocking(move || report_zip(&songs, &right, &roots)).await??;
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"djinn-wrong-lyrics.zip\"",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        zip,
    )
        .into_response())
}

fn whats_wrong(song: &WrongLyrics) -> &'static str {
    match (song.reviewed.as_deref(), song.verdict.as_deref()) {
        (Some("wrong"), _) => "wrong, checked by a person",
        (_, Some("wrong")) => "the song sings something else",
        (_, Some("no_singing")) => {
            "no singing was heard: an instrumental, or singing too quiet to hear"
        }
        _ => "looks odd, not listened to yet",
    }
}

fn came_from(source: &str) -> &'static str {
    match source {
        "lrc" => "the .lrc file beside the song",
        "file" => "the song's tags",
        "lrclib" => "LRCLIB",
        "bulk" => "an import",
        _ => "typed in DJINN",
    }
}

fn sign_words(signs: &str) -> String {
    signs_in(signs)
        .map(|s| match s {
            Sign::TooManyWords => "too many words for its length",
            Sign::TooFewWords => "hardly any words",
            Sign::Paragraphs => "written in paragraphs",
            Sign::PastEnd => "lines timed after the song ends",
            Sign::EndsEarly => "lines stop before half of the song",
            Sign::Link => "a web address in the words",
            Sign::SameWords => "the same words are on another song",
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The report's name for itself, in its JSON.
pub const REPORT: &str = "djinn-lyrics-report";

/// The report as another DJINN reads it (`lyrics_files`).
#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    pub kind: String,
    pub version: u32,
    /// When it was made, Unix ms.
    pub made_at: i64,
    pub songs: Vec<ReportSong>,
}

/// One song's lyrics and the verdict on them.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportSong {
    /// Under its music folder's name, with `/` between folders.
    pub file: String,
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration_ms: Option<i64>,
    /// The lyrics aren't the song's (else they are).
    pub wrong: bool,
    /// A person said so, not only the listener.
    #[serde(default)]
    pub by_hand: bool,
    /// The fingerprint of the words (`djinn_store::words_key`).
    pub words: String,
    /// The words themselves, for wrong ones.
    #[serde(default)]
    pub text: Option<String>,
}

fn report_of(wrong: &[WrongLyrics], right: &[RightLyrics], roots: &[std::path::PathBuf]) -> Report {
    let file = |path: &str| crate::editor_api::relative(roots, path).replace('\\', "/");
    let wrong = wrong
        .iter()
        // Ones that only look odd are for a person to look at.
        .filter(|s| s.reviewed.as_deref().or(s.verdict.as_deref()) == Some("wrong"))
        .filter_map(|s| {
            let plain = s.plain.as_deref()?;
            Some(ReportSong {
                file: file(&s.path),
                title: s.title.clone(),
                artist: s.artist.clone(),
                album: s.album.clone(),
                duration_ms: s.duration_ms,
                wrong: true,
                by_hand: s.reviewed.is_some(),
                words: djinn_store::words_key(plain)?,
                text: Some(plain.to_owned()),
            })
        });
    let right = right.iter().filter_map(|s| {
        Some(ReportSong {
            file: file(&s.path),
            title: s.title.clone(),
            artist: s.artist.clone(),
            album: s.album.clone(),
            duration_ms: s.duration_ms,
            wrong: false,
            by_hand: false,
            words: djinn_store::words_key(&s.plain)?,
            text: None,
        })
    });
    Report {
        kind: REPORT.into(),
        version: 1,
        made_at: djinn_store::now_ms(),
        songs: wrong.chain(right).collect(),
    }
}

fn report_zip(
    songs: &[WrongLyrics],
    right: &[RightLyrics],
    roots: &[std::path::PathBuf],
) -> anyhow::Result<Vec<u8>> {
    use zip::write::SimpleFileOptions;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("README.txt", options)?;
    zip.write_all(README.as_bytes())?;
    zip.start_file("djinn-report.json", options)?;
    zip.write_all(&serde_json::to_vec(&report_of(songs, right, roots))?)?;
    // The mark spreadsheets need to read accents.
    let mut csv = String::from(
        "\u{feff}file,artist,title,album,what is wrong,lyrics from,odd about the text,words in the lyrics,words heard,in common %,how sure of the words heard %,language heard\r\n",
    );
    let number = |n: Option<i64>| n.map(|n| n.to_string()).unwrap_or_default();
    for song in songs {
        let row = [
            crate::editor_api::relative(roots, &song.path),
            song.artist.clone().unwrap_or_default(),
            song.title.clone(),
            song.album.clone().unwrap_or_default(),
            whats_wrong(song).to_owned(),
            came_from(&song.source).to_owned(),
            sign_words(&song.signs),
            number(song.lyric_words),
            number(song.heard_words),
            number(song.shared_pct),
            number(song.sure_pct),
            song.language.clone().unwrap_or_default(),
        ];
        let cells: Vec<String> = row.iter().map(|c| csv_cell(c)).collect();
        csv.push_str(&cells.join(","));
        csv.push_str("\r\n");
    }
    zip.start_file("wrong-lyrics.csv", options)?;
    zip.write_all(csv.as_bytes())?;
    let mut used = HashSet::new();
    for song in songs {
        let name = crate::lyrics::export_name(Path::new(&song.path), roots);
        if name.is_empty() || !used.insert(name.clone()) {
            continue;
        }
        let text =
            djinn_library::lyrics::export_text(song.synced.as_deref(), song.plain.as_deref());
        if let Some(text) = text {
            zip.start_file(format!("lyrics/{name}"), options)?;
            zip.write_all(text.as_bytes())?;
        }
        if let Some(heard) = song.heard.as_deref().filter(|h| !h.is_empty()) {
            let name = name.trim_end_matches(".lrc");
            zip.start_file(format!("heard/{name}.txt"), options)?;
            zip.write_all(heard.as_bytes())?;
        }
    }
    Ok(zip.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{call, get_body, session};
    use axum::http::Method;
    use djinn_store::{NewLyrics, ProblemKind, Role, ScannedTrack};

    const OWN: &str = "The kettle sings at half past nine\nI hang the washing on the line\nAnd every sheet's a little sail\nThat's bound for somewhere past the rail\nAnd nobody asks me where I've been";
    const OTHER: &str = "Seven engines in the yard tonight\nBurning diesel under yellow light\nMy brother counts the wagons as they go\nHe never tells me what the numbers show\nRoll on, roll on, you heavy iron train\nAnd bring my sister home to me again";

    async fn library(songs: &[(&str, &str)]) -> (AppState, Vec<i64>) {
        let state = AppState::for_tests().await;
        let scanned: Vec<ScannedTrack> = songs
            .iter()
            .map(|(title, _)| ScannedTrack {
                path: format!("/m/{title}.flac"),
                title: (*title).into(),
                artist: Some("Kitchen Band".into()),
                duration_ms: Some(200_000),
                ..Default::default()
            })
            .collect();
        state.store.save_scanned(&scanned).await.unwrap();
        let mut ids = Vec::new();
        for ((_, words), row) in songs.iter().zip(state.store.compare_rows().await.unwrap()) {
            let new = NewLyrics {
                synced: None,
                plain: Some(words),
                instrumental: false,
                source: "file",
            };
            state.store.save_read_lyrics(row.id, 1, &new).await.unwrap();
            ids.push(row.id);
        }
        (state, ids)
    }

    fn heard(text: &str) -> Heard {
        Heard {
            heard: text.into(),
            instrumental: false,
            sure_pct: Some(95),
            language: Some("en".into()),
            model: Some("test".into()),
            elapsed_ms: None,
            part: false,
            quick: false,
            error: None,
        }
    }

    #[tokio::test]
    async fn part_of_a_song_settles_it_or_all_of_it_is_heard() {
        let (state, ids) =
            library(&[("Garden Wall", OWN), ("Iron Train", OWN), ("Sail", OWN)]).await;
        find_signs(&state).await.unwrap();
        let part = |text: &str| Heard {
            part: true,
            ..heard(text)
        };
        assert_eq!(take(&state, ids[0], part(OWN)).await.unwrap(), Next::Done);
        // A quick listen never makes lyrics wrong.
        let quick = Heard {
            quick: true,
            ..part(OTHER)
        };
        assert_eq!(take(&state, ids[1], quick).await.unwrap(), Next::Isolate);
        assert_eq!(take(&state, ids[1], part(OTHER)).await.unwrap(), Next::Done);
        // One line of it: not settled, so everything is heard.
        let some = part(&format!("{OTHER} and every sheet's a little sail"));
        assert_eq!(take(&state, ids[2], some).await.unwrap(), Next::Whole);
        let said = |id| {
            let store = state.store.clone();
            async move { store.lyrics_check(id).await.unwrap().unwrap().verdict }
        };
        assert_eq!(said(ids[0]).await.as_deref(), Some("right"));
        assert_eq!(said(ids[1]).await.as_deref(), Some("wrong"));
        assert_eq!(said(ids[2]).await, None);
        let job = state
            .store
            .claim_lyrics_check("w", true, false, 1000)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(job.track_id, ids[2]);
        // A third of the song, unless told otherwise.
        let (from, to) = super::part(&state, &job).await.unwrap().unwrap();
        assert_eq!(to - from, 66_000);
    }

    #[tokio::test]
    async fn a_check_ends_by_itself_once_nothing_is_left() {
        let (state, ids) = library(&[("Garden Wall", OWN)]).await;
        find_signs(&state).await.unwrap();
        settings::set_flag(&state.store, ON, true).await.unwrap();
        settings::set_flag(&state.store, ALL, true).await.unwrap();
        finish_if_done(&state).await.unwrap();
        assert!(is_on(&state).await.unwrap(), "a song is waiting");
        let job = claim(&state, "w", true, HELD_MS).await.unwrap().unwrap();
        assert_eq!(job.track_id, ids[0]);
        finish_if_done(&state).await.unwrap();
        assert!(is_on(&state).await.unwrap(), "it's being listened to");
        take(&state, ids[0], heard(OWN)).await.unwrap();
        finish_if_done(&state).await.unwrap();
        assert!(!is_on(&state).await.unwrap());
    }

    #[tokio::test]
    async fn one_text_on_two_titles_is_odd_and_listening_settles_it() {
        let (state, ids) = library(&[("Garden Wall", OWN), ("Iron Train", OWN)]).await;
        find_signs(&state).await.unwrap();
        let odd = crate::problems_api::items(&state, ProblemKind::OddLyrics, 0, 10)
            .await
            .unwrap();
        assert_eq!(odd.len(), 2);
        assert_eq!(odd[0].detail, "same_words");
        take(&state, ids[0], heard(OWN)).await.unwrap();
        take(&state, ids[1], heard(OTHER)).await.unwrap();
        let wrong = state
            .store
            .problems(ProblemKind::WrongLyrics, 0, 10)
            .await
            .unwrap();
        assert_eq!(wrong.len(), 1);
        assert_eq!(wrong[0].track_id, Some(ids[1]));
        let first = state.store.lyrics_check(ids[0]).await.unwrap().unwrap();
        assert_eq!(first.verdict.as_deref(), Some("right"));
    }

    #[tokio::test]
    async fn signs_that_prove_wrong_make_other_songs_with_them_likelier() {
        let sets: SignCounts = vec![
            ("paragraphs".into(), 5, 0, 0),
            ("paragraphs link".into(), 0, 20, 18),
            ("past_end".into(), 5, 30, 0),
        ];
        let counts = count_signs(&sets);
        assert!(chance_of("paragraphs", &counts) > 60);
        assert!(chance_of("past_end", &counts) < 5);
        assert_eq!(chance_of("", &counts), 0);
    }

    #[tokio::test]
    async fn the_report_has_the_list_the_lyrics_and_what_was_heard() {
        let (state, ids) = library(&[("Garden Wall", OWN)]).await;
        find_signs(&state).await.unwrap();
        take(&state, ids[0], heard(OTHER)).await.unwrap();
        let songs = state.store.wrong_lyrics(false).await.unwrap();
        let bytes = report_zip(&songs, &[], &[std::path::PathBuf::from("/m")]).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut read = |name: &str| {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut text).unwrap();
            text
        };
        let list = read("wrong-lyrics.csv");
        assert!(list.contains("Garden Wall"), "{list}");
        assert!(list.contains("the song sings something else"), "{list}");
        assert!(list.contains("the song's tags"), "{list}");
        assert!(read("lyrics/m/Garden Wall.lrc").contains("kettle"));
        assert!(read("heard/m/Garden Wall.txt").contains("engines"));
    }

    #[tokio::test]
    async fn an_admin_overrules_the_listener() {
        let (state, ids) = library(&[("Garden Wall", OWN)]).await;
        find_signs(&state).await.unwrap();
        take(&state, ids[0], heard(OTHER)).await.unwrap();
        let admin = session(&state, "admin", Role::Admin).await;
        let guest = session(&state, "listener", Role::User).await;
        let uri = format!("/api/lyrics/verify/song/{}", ids[0]);
        let body = Some(r#"{"said":"right"}"#);
        let (refused, _) = call(&state, Method::PUT, &uri, body, Some(&guest)).await;
        assert_eq!(refused, StatusCode::FORBIDDEN);
        let (done, _) = call(&state, Method::PUT, &uri, body, Some(&admin)).await;
        assert_eq!(done, StatusCode::NO_CONTENT);
        let (_, left) = get_body(&state, "/api/library/problems/wrong_lyrics", &admin).await;
        assert_eq!(left, "[]");
        // With no listener installed there's nobody to ask.
        let asked = format!(r#"{{"ids":[{}]}}"#, ids[0]);
        let uri = "/api/lyrics/verify/songs";
        let (none, _) = call(&state, Method::POST, uri, Some(&asked), Some(&admin)).await;
        assert_eq!(none, StatusCode::CONFLICT);
    }

    /// Looks for signs in a COPY of a real database and counts them:
    /// `DJINN_CHECK_DB=<copy> cargo test --release -p djinn-server signs_in_a_real -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "needs a copy of a database"]
    async fn signs_in_a_real_library() {
        let Ok(db) = std::env::var("DJINN_CHECK_DB") else {
            return;
        };
        let mut state = AppState::for_tests().await;
        state.store = djinn_store::Store::open(Path::new(&db)).await.unwrap();
        let clock = std::time::Instant::now();
        find_signs(&state).await.unwrap();
        println!("looked through the lyrics in {:?}", clock.elapsed());
        let sets = state.store.lyrics_sign_counts().await.unwrap();
        for (sign, count) in count_signs(&sets) {
            println!("{:15} {}", sign.as_str(), count.waiting);
        }
        println!("{:?}", state.store.lyrics_check_counts().await.unwrap());
        let odd = state.store.problems(ProblemKind::OddLyrics, 0, 100_000);
        println!("listed as odd: {}", odd.await.unwrap().len());
    }
}
