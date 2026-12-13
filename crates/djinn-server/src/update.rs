//! About DJINN and updates (admin): the version, and new releases on
//! GitHub. Checks once a day while that's on; installs when the admin asks,
//! or by itself when nothing is playing if the admin allows it. Downloads
//! must match a SHA256SUMS file signed with DJINN's release key (see
//! docs/releasing.md), then replace the program and restart it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use djinn_store::now_ms;
use ed25519_dalek::{Signature, VerifyingKey};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

use crate::auth::AdminUser;
use crate::download::CheckedFile;
use crate::error::{ApiError, ApiResult};
use crate::settings;
use crate::state::AppState;

pub const REPOSITORY: &str = "jmarasch/DJINN";
pub const CONTACT: &str = "DJINN@newterrastudios.com";
/// DJINN's release key; its secret half signs each release's SHA256SUMS.
const PUBLIC_KEY: &str = "af3998f0197817106cb123aaf315015b8867dd91d0acd60127e4e86bebb69f9e";
/// Set for the new process after an update restarts DJINN.
pub const RESTARTED: &str = "DJINN_RESTARTED";

/// Setting keys: check GitHub once a day; install updates by themselves;
/// take nightly builds as well as stable releases.
const CHECK_UPDATES: &str = "update_check";
const AUTO_UPDATE: &str = "update_auto";
const NIGHTLY: &str = "update_nightly";
/// How many releases to look through for the newest nightly.
const NIGHTLY_LOOKBACK: usize = 30;
const CHECK_EVERY_MS: i64 = 24 * 60 * 60 * 1000;
/// How often the background job wakes to see if it's time to check or
/// install.
const TICK: Duration = Duration::from_secs(10 * 60);
/// Name of the half-downloaded update next to the program.
const PARTIAL: &str = ".djinn-update";

pub struct UpdateState {
    /// The program's path, taken at startup (on Linux it reads as
    /// "(deleted)" once replaced).
    exe: Option<PathBuf>,
    status: Mutex<Checked>,
    installing: AtomicBool,
    restart: AtomicBool,
}

#[derive(Clone, Default)]
struct Checked {
    at: Option<i64>,
    latest: Option<Release>,
    error: Option<String>,
    /// (done, total) bytes while downloading an update.
    progress: Option<(u64, u64)>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Release {
    version: String,
    url: String,
    notes: String,
    published_at: Option<String>,
    #[serde(skip)]
    asset: Option<Asset>,
    /// The guide and language files for this version
    /// ([`crate::content::RELEASE_FILE`]); older releases have none.
    #[serde(skip)]
    content: Option<Asset>,
    #[serde(skip)]
    sums: Option<(String, String)>,
}

#[derive(Clone, Debug)]
struct Asset {
    name: String,
    url: String,
    size: u64,
}

impl UpdateState {
    pub fn new() -> Self {
        Self {
            exe: std::env::current_exe().ok(),
            status: Mutex::new(Checked::default()),
            installing: AtomicBool::new(false),
            restart: AtomicBool::new(false),
        }
    }

    /// True once an update is installed and DJINN should start again.
    pub fn restart_requested(&self) -> bool {
        self.restart.load(Ordering::Acquire)
    }

    /// Shuts DJINN down and starts it again.
    pub fn restart(&self, shutdown_request: &tokio::sync::Notify) {
        self.restart.store(true, Ordering::Release);
        shutdown_request.notify_one();
    }

    pub fn exe(&self) -> Option<&Path> {
        self.exe.as_deref()
    }

    fn checked(&self) -> Checked {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn update(&self, f: impl FnOnce(&mut Checked)) {
        if let Ok(mut status) = self.status.lock() {
            f(&mut status);
        }
    }

    /// Why this copy can't update itself to `release`, if it can't.
    fn blocker(&self, release: &Release) -> Option<String> {
        let Some(exe) = &self.exe else {
            return Some("DJINN can't tell where it's installed.".into());
        };
        let parts: Vec<_> = exe.components().map(|c| c.as_os_str()).collect();
        if parts
            .windows(2)
            .any(|w| w[0] == "target" && (w[1] == "debug" || w[1] == "release"))
        {
            return Some(
                "This copy runs from a build folder; update it with git and cargo.".into(),
            );
        }
        if release.asset.is_none() || release.sums.is_none() {
            return Some(format!(
                "This release has no download for {} {}.",
                std::env::consts::OS,
                std::env::consts::ARCH
            ));
        }
        None
    }
}

impl Default for UpdateState {
    fn default() -> Self {
        Self::new()
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/about", get(about))
        .route("/update/check", post(check_now))
        .route("/update/install", post(install_now))
        .route("/update/reinstall", post(reinstall_now))
        .route("/update/settings", put(set_settings))
}

#[derive(Serialize)]
struct About {
    version: &'static str,
    commit: &'static str,
    commit_date: &'static str,
    /// A test build says so, with its commit, edits and time; empty for
    /// releases and nightlies.
    build_label: &'static str,
    repository: String,
    contact: &'static str,
    check_updates: bool,
    auto_update: bool,
    /// The admin takes nightly builds.
    nightly: bool,
    /// This copy is a nightly build.
    nightly_build: bool,
    /// This copy is a test build made on a developer's computer.
    local_build: bool,
    /// The latest release on the channel can be installed again over this
    /// copy (Reinstall From the Web).
    can_reinstall: bool,
    checked_at: Option<i64>,
    latest: Option<Release>,
    update_available: bool,
    /// Why the update can't be installed from here, if it can't.
    cannot_install: Option<String>,
    error: Option<String>,
    installing: bool,
    progress: Option<(u64, u64)>,
}

async fn about_info(state: &AppState) -> ApiResult<About> {
    let update = &state.update;
    let checked = update.checked();
    let available = checked.latest.as_ref().filter(|r| is_newer(r));
    let can_reinstall = checked
        .latest
        .as_ref()
        .is_some_and(|r| reinstallable(r) && update.blocker(r).is_none());
    Ok(About {
        version: env!("DJINN_RELEASE_VERSION"),
        commit: env!("DJINN_COMMIT"),
        commit_date: env!("DJINN_COMMIT_DATE"),
        build_label: env!("DJINN_BUILD_LABEL"),
        repository: format!("https://github.com/{REPOSITORY}"),
        contact: CONTACT,
        check_updates: settings::flag(&state.store, CHECK_UPDATES, true).await?,
        auto_update: settings::flag(&state.store, AUTO_UPDATE, false).await?,
        nightly: nightly_channel(state).await?,
        nightly_build: built_nightly(),
        local_build: built_at().is_some(),
        can_reinstall,
        checked_at: checked.at,
        update_available: available.is_some(),
        cannot_install: available.and_then(|r| update.blocker(r)),
        latest: checked.latest,
        error: checked.error,
        installing: update.installing.load(Ordering::Acquire),
        progress: checked.progress,
    })
}

async fn about(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<About>> {
    Ok(Json(about_info(&state).await?))
}

async fn check_now(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<About>> {
    check(&state).await;
    Ok(Json(about_info(&state).await?))
}

async fn install_now(_: AdminUser, State(state): State<AppState>) -> ApiResult<StatusCode> {
    let release = state
        .update
        .checked()
        .latest
        .filter(is_newer)
        .ok_or_else(|| ApiError::bad_request("no update to install"))?;
    if let Some(reason) = state.update.blocker(&release) {
        return Err(ApiError::bad_request(reason));
    }
    start_install(&state, release);
    Ok(StatusCode::ACCEPTED)
}

/// Reinstall From the Web: the latest build on the admin's channel, even
/// when it isn't newer, checked with GitHub first.
async fn reinstall_now(_: AdminUser, State(state): State<AppState>) -> ApiResult<StatusCode> {
    check(&state).await;
    let checked = state.update.checked();
    if let Some(error) = checked.error {
        return Err(ApiError::bad_request(error));
    }
    let release = checked
        .latest
        .ok_or_else(|| ApiError::bad_request("no release to install"))?;
    if !reinstallable(&release) {
        return Err(ApiError::bad_request(format!(
            "{} is older than this copy, and couldn't open its database.",
            release.version
        )));
    }
    if let Some(reason) = state.update.blocker(&release) {
        return Err(ApiError::bad_request(reason));
    }
    tracing::info!(version = %release.version, "reinstalling from the web");
    start_install(&state, release);
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
struct Settings {
    check_updates: bool,
    auto_update: bool,
    /// Left out by pages from before there were nightlies.
    #[serde(default)]
    nightly: Option<bool>,
}

async fn set_settings(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<Settings>,
) -> ApiResult<StatusCode> {
    settings::set_flag(&state.store, CHECK_UPDATES, body.check_updates).await?;
    settings::set_flag(&state.store, AUTO_UPDATE, body.auto_update).await?;
    if let Some(nightly) = body.nightly {
        if nightly != nightly_channel(&state).await? {
            settings::set_flag(&state.store, NIGHTLY, nightly).await?;
            // What's newest depends on the channel, so look again.
            if body.check_updates {
                check(&state).await;
            }
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Cleans up after an update and checks daily in the background.
pub fn start(state: &AppState) {
    if let Some(dir) = state.update.exe.as_deref().and_then(Path::parent) {
        let _ = std::fs::remove_file(dir.join(PARTIAL));
        let _ = std::fs::remove_file(dir.join("djinn.old.exe"));
    }
    let state = state.clone();
    tokio::spawn(async move {
        // Let startup settle first.
        tokio::time::sleep(Duration::from_secs(60)).await;
        let mut content_tried: Option<std::time::Instant> = None;
        loop {
            if content_tried.is_none_or(|at| at.elapsed() >= CONTENT_RETRY)
                && !complete_content(&state).await
            {
                content_tried = Some(std::time::Instant::now());
            }
            tick(&state).await;
            tokio::time::sleep(TICK).await;
        }
    });
}

/// How long after a failed try DJINN asks again for its guide and
/// language files.
const CONTENT_RETRY: Duration = Duration::from_secs(60 * 60);

/// Fetches this version's guide and language files from its release when
/// they aren't beside the program: an update made by a DJINN from before
/// they shipped brings only the program, and so does a program file copied
/// in by hand. Only while update checks are on, since it asks GitHub.
/// False while they're still missing, so it's tried again later.
async fn complete_content(state: &AppState) -> bool {
    if !crate::content::missing() {
        return true;
    }
    if settings::number(&state.store, CHECK_UPDATES, 1).await.ok() != Some(1) {
        return false;
    }
    match fetch_own_content().await {
        Ok(()) => {
            tracing::info!("put this version's guide and language files in place");
            true
        }
        Err(e) => {
            tracing::warn!("couldn't fetch this version's guide and language files: {e}");
            false
        }
    }
}

async fn fetch_own_content() -> Result<(), String> {
    let release = this_release()
        .await?
        .ok_or("there's no published release for this version")?;
    let content = release
        .files
        .iter()
        .find(|(name, _, _)| name == crate::content::RELEASE_FILE)
        .map(|(name, url, size)| Asset {
            name: name.clone(),
            url: url.clone(),
            size: *size,
        })
        .ok_or("this version's release has no guide and language files")?;
    let home = crate::content::home().ok_or("DJINN can't tell where it's installed")?;
    install_content(&client()?, &content, &release.sums, &home).await
}

async fn tick(state: &AppState) {
    let setting = |key, default| settings::number(&state.store, key, default);
    if setting(CHECK_UPDATES, 1).await.ok() != Some(1) {
        return;
    }
    let due = state
        .update
        .checked()
        .at
        .is_none_or(|at| now_ms() - at >= CHECK_EVERY_MS);
    if due {
        check(state).await;
    }
    if setting(AUTO_UPDATE, 0).await.ok() != Some(1) {
        return;
    }
    let Some(release) = state
        .update
        .checked()
        .latest
        .filter(|r| newer_than(r, env!("CARGO_PKG_VERSION"), built_at(), CompareTimes::No))
    else {
        return;
    };
    // Never in the middle of the music.
    let playing = state.anything_playing().await;
    if !playing && state.update.blocker(&release).is_none() {
        tracing::info!(version = %release.version, "installing an update by itself");
        start_install(state, release);
    }
}

/// The files of this version's release, with its SHA256SUMS already
/// checked against the release key.
pub struct ReleaseFiles {
    /// (name, download URL, size).
    pub files: Vec<(String, String, u64)>,
    pub sums: String,
    /// The release key's signature of `sums`, in hex, passed on to nodes
    /// so they check it themselves.
    pub signature: String,
}

/// This version's release on GitHub. `None` if there isn't one (or the
/// repository is private).
pub async fn this_release() -> Result<Option<ReleaseFiles>, String> {
    // For testing against a stand-in server, like DJINN_RELEASES_URL.
    let url = std::env::var("DJINN_THIS_RELEASE_URL").unwrap_or_else(|_| {
        format!(
            "https://api.github.com/repos/{REPOSITORY}/releases/tags/v{}",
            env!("DJINN_RELEASE_VERSION")
        )
    });
    let client = client()?;
    let Some(release) = github_release(&client, url).await? else {
        return Ok(None);
    };
    let find = |name: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.browser_download_url.clone())
    };
    let (Some(sums_url), Some(sig_url)) = (find("SHA256SUMS"), find("SHA256SUMS.sig")) else {
        return Err("this release has no checksums".into());
    };
    let text = |url: String| {
        let client = client.clone();
        async move {
            client
                .get(url)
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .map_err(|e| format!("download failed: {e}"))?
                .text()
                .await
                .map_err(|e| format!("download failed: {e}"))
        }
    };
    let sums = text(sums_url).await?;
    let signature = text(sig_url).await?;
    if !signed(sums.as_bytes(), &signature, PUBLIC_KEY) {
        return Err("this release isn't signed with DJINN's release key".into());
    }
    Ok(Some(ReleaseFiles {
        files: release
            .assets
            .into_iter()
            .map(|a| (a.name, a.browser_download_url, a.size))
            .collect(),
        sums,
        signature: signature.trim().to_owned(),
    }))
}

pub fn client() -> Result<reqwest::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .user_agent(concat!("DJINN/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())
}

/// True if this copy is a nightly build (see docs/releasing.md).
fn built_nightly() -> bool {
    env!("DJINN_CHANNEL") == "nightly"
}

/// True if the admin takes nightly builds. Someone who installed a nightly
/// gets nightlies until they say otherwise.
async fn nightly_channel(state: &AppState) -> anyhow::Result<bool> {
    settings::flag(&state.store, NIGHTLY, built_nightly()).await
}

/// Asks GitHub for the latest release, or the latest nightly.
async fn check(state: &AppState) {
    let result = match nightly_channel(state).await {
        Ok(nightly) => latest(nightly).await,
        Err(e) => Err(e.to_string()),
    };
    state.update.update(|s| {
        s.at = Some(now_ms());
        match result {
            Ok(latest) => {
                s.latest = latest;
                s.error = None;
            }
            Err(e) => s.error = Some(e),
        }
    });
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

async fn latest(nightly: bool) -> Result<Option<Release>, String> {
    if nightly {
        return latest_nightly().await;
    }
    // For testing against a stand-in server; downloads still need the
    // release key's signature. GitHub's latest is never a nightly, since
    // nightlies are published as pre-releases.
    let url = std::env::var("DJINN_RELEASES_URL")
        .unwrap_or_else(|_| format!("https://api.github.com/repos/{REPOSITORY}/releases/latest"));
    let release = github_release(&client()?, url).await?;
    Ok(release.map(|release| from_github(release, &asset_name())))
}

/// The newest of the recent stable releases and nightlies.
async fn latest_nightly() -> Result<Option<Release>, String> {
    let url = std::env::var("DJINN_RELEASES_LIST_URL").unwrap_or_else(|_| {
        format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page={NIGHTLY_LOOKBACK}")
    });
    let response = client()?
        .get(url)
        .header("accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("cannot reach GitHub: {e}"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let releases: Vec<GitHubRelease> = response
        .error_for_status()
        .map_err(|e| format!("GitHub said: {e}"))?
        .json()
        .await
        .map_err(|e| format!("unexpected answer from GitHub: {e}"))?;
    Ok(newest(releases).map(|release| from_github(release, &asset_name())))
}

/// The newest stable release or nightly among `releases`; other
/// pre-releases and drafts don't count.
fn newest(releases: Vec<GitHubRelease>) -> Option<GitHubRelease> {
    releases
        .into_iter()
        .filter(|r| !r.draft && (!r.prerelease || r.tag_name.ends_with("-nightly")))
        .filter_map(|r| Some((parse_version(&r.tag_name)?, r)))
        .max_by_key(|(version, _)| *version)
        .map(|(_, r)| r)
}

/// A release from GitHub's API; `None` if there isn't one (no releases
/// yet, or the repository is private).
async fn github_release(
    client: &reqwest::Client,
    url: String,
) -> Result<Option<GitHubRelease>, String> {
    let response = client
        .get(url)
        .header("accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("cannot reach GitHub: {e}"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let release = response
        .error_for_status()
        .map_err(|e| format!("GitHub said: {e}"))?
        .json()
        .await
        .map_err(|e| format!("unexpected answer from GitHub: {e}"))?;
    Ok(Some(release))
}

fn from_github(release: GitHubRelease, wanted: &str) -> Release {
    let find = |name: &str| release.assets.iter().find(|a| a.name == name);
    let sums = find("SHA256SUMS")
        .zip(find("SHA256SUMS.sig"))
        .map(|(sums, sig)| {
            (
                sums.browser_download_url.clone(),
                sig.browser_download_url.clone(),
            )
        });
    let to_asset = |a: &GitHubAsset| Asset {
        name: a.name.clone(),
        url: a.browser_download_url.clone(),
        size: a.size,
    };
    let asset = find(wanted).map(to_asset);
    let content = find(crate::content::RELEASE_FILE).map(to_asset);
    Release {
        version: release.tag_name.trim_start_matches('v').to_owned(),
        url: release.html_url,
        notes: release_notes(release.body.as_deref().unwrap_or_default()),
        published_at: release.published_at,
        asset,
        content,
        sums,
    }
}

/// Ends the "Which file do I download?" guide at the top of each release
/// (packaging/release-notes.md), which is for people downloading by hand.
const GUIDE_END: &str = "<!-- end of the download guide";

/// What a release changed, for Admin > About: its notes after the
/// download guide, cut to a length the page can show.
fn release_notes(body: &str) -> String {
    let changes = match body.find(GUIDE_END) {
        Some(at) => body[at..].split_once("-->").map_or("", |(_, rest)| rest),
        None => body,
    };
    changes.trim().chars().take(4000).collect()
}

/// The release file for this computer: `djinn-linux-x86_64`,
/// `djinn-windows-x86_64.exe`, and so on.
fn asset_name() -> String {
    format!(
        "djinn-{}-{}{}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::env::consts::EXE_SUFFIX
    )
}

/// (year, month, day, stable): a nightly, like any pre-release, comes just
/// before the stable release of the same number, and after the one before.
fn parse_version(v: &str) -> Option<(u64, u64, u64, bool)> {
    let v = v.trim_start_matches('v');
    let core = v.split(['-', '+']).next()?;
    let stable = !v[core.len()..].starts_with('-');
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    Some((
        parts.next()??,
        parts.next()??,
        parts.next().flatten().unwrap_or(0),
        stable,
    ))
}

/// True if `version` is newer than this copy.
/// Whether version `a` comes after version `b`.
pub fn newer(a: &str, b: &str) -> bool {
    matches!((parse_version(a), parse_version(b)), (Some(a), Some(b)) if a > b)
}

/// True if `release` should replace this copy: a later version, or, for a
/// test build made here, one of the same day published after it was built.
fn is_newer(release: &Release) -> bool {
    newer_than(
        release,
        env!("CARGO_PKG_VERSION"),
        built_at(),
        CompareTimes::Yes,
    )
}

/// When this copy was built (Unix seconds), only for a test build made on a
/// developer's computer. GitHub's builds have none: they're built some
/// minutes before they're published, so their own release would look newer.
fn built_at() -> Option<i64> {
    env!("DJINN_BUILD_TIME").parse().ok()
}

#[derive(Clone, Copy, PartialEq)]
enum CompareTimes {
    Yes,
    /// Installing by itself: a test build is only replaced by a later day's
    /// build, never by a same-day one that may lack its work.
    No,
}

fn newer_than(release: &Release, ours: &str, built_at: Option<i64>, times: CompareTimes) -> bool {
    let (Some(theirs), Some(ours)) = (parse_version(&release.version), parse_version(ours)) else {
        return false;
    };
    if theirs != ours {
        return theirs > ours;
    }
    let published = release.published_at.as_deref().and_then(unix_seconds);
    times == CompareTimes::Yes
        && matches!((published, built_at), (Some(published), Some(built)) if published > built)
}

/// "2026-12-13T09:29:57Z" (GitHub's times, always UTC) as Unix seconds.
fn unix_seconds(text: &str) -> Option<i64> {
    let text = text.strip_suffix('Z')?;
    let (date, time) = text.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<u32>().ok());
    let mut t = time
        .split(':')
        .map(|p| p.split('.').next()?.parse::<u32>().ok());
    let day = chrono::NaiveDate::from_ymd_opt(d.next()?? as i32, d.next()??, d.next()??)?;
    let at = day.and_hms_opt(t.next()??, t.next()??, t.next()??)?;
    Some(at.and_utc().timestamp())
}

/// True if `release` may be installed again over this copy: it is this
/// version or a later one. Never an older one, since an older DJINN can't
/// open a database a newer one has upgraded.
fn reinstallable(release: &Release) -> bool {
    matches!(
        (parse_version(&release.version), parse_version(env!("CARGO_PKG_VERSION"))),
        (Some(theirs), Some(ours)) if theirs >= ours
    )
}

/// True if `signature` (hex) is DJINN's release key signing `sums`: how a
/// node knows an update Main passes on is a real release.
pub fn release_signed(sums: &str, signature: &str) -> bool {
    signed(sums.as_bytes(), signature, PUBLIC_KEY)
}

/// True if `signature` (hex) is `key` signing `data`.
pub(crate) fn signed(data: &[u8], signature: &str, key: &str) -> bool {
    let (Some(key), Some(signature)) = (unhex::<32>(key), unhex::<64>(signature.trim())) else {
        return false;
    };
    let Ok(key) = VerifyingKey::from_bytes(&key) else {
        return false;
    };
    key.verify_strict(data, &Signature::from_bytes(&signature))
        .is_ok()
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The sum for `name` in a SHA256SUMS file ("<hex>  <name>" lines).
pub fn expected_sum(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (sum, file) = line.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name).then(|| sum.to_lowercase())
    })
}

fn start_install(state: &AppState, release: Release) {
    if state.update.installing.swap(true, Ordering::AcqRel) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        state.update.update(|s| s.error = None);
        match install(&state, &release).await {
            Ok(()) => {
                tracing::info!(version = %release.version, "update installed; restarting");
                state.update.restart(&state.shutdown_request);
            }
            Err(e) => {
                tracing::error!(error = %e, "installing the update failed");
                state.update.update(|s| s.error = Some(e));
            }
        }
        state.update.update(|s| s.progress = None);
        state.update.installing.store(false, Ordering::Release);
    });
}

async fn install(state: &AppState, release: &Release) -> Result<(), String> {
    let (Some(exe), Some(asset), Some((sums_url, sig_url))) =
        (state.update.exe.clone(), &release.asset, &release.sums)
    else {
        return Err("nothing to install for this computer".into());
    };
    let dir = exe
        .parent()
        .ok_or("DJINN can't tell where it's installed")?;
    let client = client()?;
    let fetch = |url: String| {
        let client = client.clone();
        async move {
            client
                .get(url)
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .map_err(|e| format!("download failed: {e}"))?
                .bytes()
                .await
                .map_err(|e| format!("download failed: {e}"))
        }
    };
    let sums = fetch(sums_url.clone()).await?;
    let signature = fetch(sig_url.clone()).await?;
    if !signed(&sums, &String::from_utf8_lossy(&signature), PUBLIC_KEY) {
        return Err(
            "this release isn't signed with DJINN's release key, so it wasn't installed".into(),
        );
    }
    let expected = expected_sum(&String::from_utf8_lossy(&sums), &asset.name)
        .ok_or("the release's checksums don't list this download")?;

    let partial = dir.join(PARTIAL);
    let mut out = CheckedFile::create(&partial)
        .await
        .map_err(|e| format!("cannot write to {}: {e}", dir.display()))?;
    let response = client
        .get(&asset.url)
        .timeout(Duration::from_secs(600))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("download failed: {e}"))?;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("download broke off: {e}"))?;
        let written = out.write(&chunk).await?;
        state
            .update
            .update(|s| s.progress = Some((written, asset.size)));
    }
    out.finish(asset.size, &expected, "the download").await?;
    if let Some(content) = &release.content {
        if let Err(e) =
            install_content(&client, content, &String::from_utf8_lossy(&sums), dir).await
        {
            let _ = std::fs::remove_file(&partial);
            return Err(e);
        }
    }
    replace(&exe, &partial).map_err(|e| {
        let _ = std::fs::remove_file(&partial);
        format!("cannot replace {}: {e}", exe.display())
    })
}

/// Downloads a release's guide and language files, checks them against its
/// signed checksums, and puts them beside the program (see
/// [`crate::content`]).
async fn install_content(
    client: &reqwest::Client,
    content: &Asset,
    sums: &str,
    dir: &Path,
) -> Result<(), String> {
    let expected = expected_sum(sums, &content.name)
        .ok_or("the release's checksums don't list its guide and language files")?;
    let home = crate::content::home().ok_or("DJINN can't tell where it's installed")?;
    std::fs::create_dir_all(&home)
        .map_err(|e| format!("cannot write to {}: {e}", home.display()))?;
    let partial = dir.join(".djinn-content.zip");
    let mut out = CheckedFile::create(&partial)
        .await
        .map_err(|e| format!("cannot write to {}: {e}", dir.display()))?;
    let response = client
        .get(&content.url)
        .timeout(Duration::from_secs(600))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("download failed: {e}"))?;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("download broke off: {e}"))?;
        out.write(&chunk).await?;
    }
    out.finish(content.size, &expected, "the guide and language files")
        .await?;
    let zip = partial.clone();
    let unpacked = tokio::task::spawn_blocking(move || crate::content::unpack(&zip, &home)).await;
    let _ = std::fs::remove_file(&partial);
    match unpacked {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(format!(
            "couldn't put the guide and language files in place: {e}"
        )),
        Err(e) => Err(format!(
            "couldn't put the guide and language files in place: {e}"
        )),
    }
}

/// Puts `new` in place of the running program at `exe`.
pub(crate) fn replace(exe: &Path, new: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o755))?;
        // Replacing the file is fine while it runs.
        std::fs::rename(new, exe)
    }
    #[cfg(not(unix))]
    {
        // A running .exe can be renamed but not overwritten; the old one is
        // deleted at the next start.
        let old = exe.with_file_name("djinn.old.exe");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(exe, &old)?;
        std::fs::rename(new, exe).inspect_err(|_| {
            let _ = std::fs::rename(&old, exe);
        })
    }
}

/// Starts the (new) program again with the same arguments. On Unix this
/// replaces the process; elsewhere it starts a new one and this one ends.
pub fn restart(exe: &Path) -> std::io::Result<()> {
    let exe = program_now(exe);
    let mut command = std::process::Command::new(&exe);
    command
        .args(std::env::args_os().skip(1))
        .env(RESTARTED, "1");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(command.exec())
    }
    #[cfg(not(unix))]
    {
        command.spawn().map(|_| ())
    }
}

/// The program's file as it is now. Once it was replaced (an update put a
/// new file in its place), Linux names the running one "<path> (deleted)",
/// which can't be started; the new file is at the plain path.
fn program_now(exe: &Path) -> std::path::PathBuf {
    if !exe.exists() {
        if let Some(plain) = exe
            .to_str()
            .and_then(|path| path.strip_suffix(" (deleted)"))
        {
            return std::path::PathBuf::from(plain);
        }
    }
    exe.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn a_replaced_program_starts_from_its_plain_path() {
        let dir = std::env::temp_dir().join(format!("djinn-exe-test-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("djinn");
        std::fs::write(&file, b"new").unwrap();
        let deleted = dir.join("djinn (deleted)");
        assert_eq!(program_now(&deleted), file);
        // A real file keeps its name, odd or not.
        std::fs::write(&deleted, b"odd").unwrap();
        assert_eq!(program_now(&deleted), deleted);
        assert_eq!(program_now(&file), file);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn versions() {
        assert_eq!(parse_version("v2027.01.05"), Some((2027, 1, 5, true)));
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3, true)));
        assert_eq!(parse_version("0.10"), Some((0, 10, 0, true)));
        assert_eq!(parse_version("2.0.0-beta.1"), Some((2, 0, 0, false)));
        assert_eq!(parse_version("1.2.3+build"), Some((1, 2, 3, true)));
        assert_eq!(parse_version("nightly"), None);
        // A nightly comes after the day before and before its own day's release.
        assert!(parse_version("v2027.01.05-nightly") > parse_version("v2027.01.04"));
        assert!(parse_version("v2027.01.05-nightly") < parse_version("v2027.01.05"));
        assert!(parse_version("2027.1.5-nightly") == parse_version("v2027.01.05-nightly"));
        assert!(is_newer(&release("9999.12.31", None)));
        assert!(!is_newer(&release(env!("CARGO_PKG_VERSION"), None)));
        assert!(!is_newer(&release("0.0.1", None)));
        assert!(reinstallable(&release(env!("CARGO_PKG_VERSION"), None)));
        assert!(!reinstallable(&release("0.0.1", None)));
    }

    fn release(version: &str, published_at: Option<&str>) -> Release {
        Release {
            version: version.into(),
            url: String::new(),
            notes: String::new(),
            published_at: published_at.map(Into::into),
            asset: None,
            content: None,
            sums: None,
        }
    }

    #[test]
    fn a_test_build_is_replaced_by_a_later_one_of_its_day() {
        let built = unix_seconds("2026-12-13T07:02:00Z");
        assert_eq!(built, Some(1_797_145_320));
        let nightly = |at| release("2026.12.13-nightly", Some(at));
        let ours = "2026.12.13-localbuild";
        // Published after the test build was made: newer, when asked by hand.
        let later = nightly("2026-12-13T09:29:57Z");
        assert!(newer_than(&later, ours, built, CompareTimes::Yes));
        assert!(!newer_than(&later, ours, built, CompareTimes::No));
        // Published before it: the test build has that work and more.
        let earlier = nightly("2026-12-13T06:00:00Z");
        assert!(!newer_than(&earlier, ours, built, CompareTimes::Yes));
        // A GitHub build has no build time, so its own release isn't newer.
        assert!(!newer_than(
            &later,
            "2026.12.13-nightly",
            None,
            CompareTimes::Yes
        ));
        // Another day goes by the date, as always.
        let next = release("2026.12.14-nightly", None);
        assert!(newer_than(&next, ours, built, CompareTimes::No));
        let stable = release("2026.12.13", None);
        assert!(newer_than(&stable, ours, built, CompareTimes::No));
        assert!(!newer_than(
            &release("2026.12.12", Some("2026-12-14T00:00:00Z")),
            ours,
            built,
            CompareTimes::Yes
        ));
    }

    fn github(tag: &str, prerelease: bool, draft: bool) -> GitHubRelease {
        GitHubRelease {
            tag_name: tag.into(),
            prerelease,
            draft,
            html_url: String::new(),
            body: None,
            published_at: None,
            assets: Vec::new(),
        }
    }

    #[test]
    fn the_nightly_channel_takes_the_newest_of_both() {
        let tag = |releases| newest(releases).map(|r| r.tag_name);
        assert_eq!(
            tag(vec![
                github("v2027.01.04", false, false),
                github("v2027.01.06-nightly", true, false),
                github("v2027.01.05-nightly", true, false),
            ]),
            Some("v2027.01.06-nightly".into())
        );
        // A stable release beats that day's nightly.
        assert_eq!(
            tag(vec![
                github("v2027.01.06-nightly", true, false),
                github("v2027.01.06", false, false),
            ]),
            Some("v2027.01.06".into())
        );
        // Other pre-releases and drafts never count.
        assert_eq!(
            tag(vec![
                github("v2027.01.04", false, false),
                github("v2027.02.01-beta", true, false),
                github("v2027.03.01-nightly", true, true),
            ]),
            Some("v2027.01.04".into())
        );
        assert_eq!(tag(Vec::new()), None);
    }

    #[test]
    fn checks_the_signature() {
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let public = crate::security::hex(key.verifying_key().as_bytes());
        let sums = b"abc123  djinn-linux-x86_64\n";
        let signature = crate::security::hex(&key.sign(sums).to_bytes());
        assert!(signed(sums, &format!("{signature}\n"), &public));
        assert!(!signed(
            b"tampered  djinn-linux-x86_64\n",
            &signature,
            &public
        ));
        assert!(!signed(sums, &signature, PUBLIC_KEY), "a different key");
        assert!(!signed(sums, "not hex", &public));
    }

    #[test]
    fn reads_release_files() {
        let sums = "AA11  djinn-linux-x86_64\nbb22 *djinn-windows-x86_64.exe\n";
        assert_eq!(
            expected_sum(sums, "djinn-windows-x86_64.exe").as_deref(),
            Some("bb22")
        );
        assert_eq!(
            expected_sum(sums, "djinn-linux-x86_64").as_deref(),
            Some("aa11")
        );
        assert_eq!(expected_sum(sums, "djinn-macos-aarch64"), None);

        let asset = |name: &str| GitHubAsset {
            name: name.into(),
            browser_download_url: format!("https://example.com/{name}"),
            size: 10,
        };
        let release = from_github(
            GitHubRelease {
                tag_name: "v0.2.0".into(),
                prerelease: false,
                draft: false,
                html_url: "https://github.com/x".into(),
                body: Some("Notes".into()),
                published_at: None,
                assets: vec![
                    asset("djinn-linux-x86_64"),
                    asset("SHA256SUMS"),
                    asset("SHA256SUMS.sig"),
                ],
            },
            "djinn-linux-x86_64",
        );
        assert_eq!(release.version, "0.2.0");
        assert!(release.asset.is_some() && release.sums.is_some());
        let state = UpdateState {
            exe: Some(PathBuf::from("/home/me/.local/bin/djinn")),
            ..UpdateState::new()
        };
        assert_eq!(state.blocker(&release), None);
        let dev = UpdateState {
            exe: Some(PathBuf::from("/src/djinn/target/release/djinn")),
            ..UpdateState::new()
        };
        assert!(dev.blocker(&release).is_some(), "a build folder");
    }

    #[test]
    fn notes_leave_out_the_download_guide() {
        let guide = include_str!("../../../packaging/release-notes.md");
        let body = format!(
            "{guide}
## What's Changed
* Party styles"
        );
        assert_eq!(
            release_notes(&body),
            "## What's Changed
* Party styles"
        );
        assert_eq!(
            release_notes(
                "Just notes
"
            ),
            "Just notes"
        );
    }
}
