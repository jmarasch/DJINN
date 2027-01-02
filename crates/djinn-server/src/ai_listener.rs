//! DJINN's own lyrics listener (Admin > AI): a Python worker that listens to
//! songs with local models (faster-whisper, Demucs when installed) and makes
//! or times lyrics for them. Nothing leaves the computer: the models are
//! downloaded once into `<db dir>/ai-listener/models`, and the worker only
//! talks to this DJINN. DJINN carries the worker's source in itself, sets up
//! a private Python environment for it on request (the install can be run
//! again, and a PC install image already has Python and ffmpeg), and runs it
//! as a helper that pulls its songs from `ai_work.rs`. The same pack can
//! run on another computer with a key from Admin > AI.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

/// Windows' flag for a program started with no console window.
#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A program to run, with no console window on Windows. DJINN has no
/// console of its own there, so Windows would open one for every program
/// it starts (a window flashing up while the AI page checks the computer).
pub(crate) fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

use crate::auth::AdminUser;
use crate::backup::data_dir;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

pub const MODEL: &str = "ai_listener_model";
const VOCALS: &str = "ai_listener_vocals";
const AUTO: &str = "ai_listener_auto";
/// Where this computer's listener runs while vocals are stripped on the
/// graphics card: "gpu" (beside the stripper) or "cpu" (the processor,
/// leaving the card to the stripper).
const LISTEN_ON: &str = "ai_listener_listen_on";
/// How many songs' vocals are separated at once (each a stripper of its
/// own, about 1.2 GB on a graphics card), so nodes always have songs ready.
pub const STRIPPERS: &str = "ai_listener_strippers";
pub const STRIPPERS_DEFAULT: i64 = 2;
const STRIPPERS_MOST: i64 = 3;
pub const LOCAL_KEY_NAME: &str = "this computer";
/// Setting key: the listener rests (its programs stopped, which frees the
/// memory and graphics card they hold) while there's nothing for it to do,
/// and starts again by itself when there is.
pub const REST: &str = "ai_listener_rest";
/// How long the listener has had nothing to do before it rests.
const REST_AFTER: std::time::Duration = std::time::Duration::from_secs(120);
/// How often [`watch`] looks.
const WATCH_EVERY: std::time::Duration = std::time::Duration::from_secs(30);
/// The pack's version: a new one is written over the old on install.
const PACK_VERSION: &str = "1";

/// The pack's files, carried in DJINN.
const FILES: &[(&str, &str)] = &[
    (
        "worker.py",
        include_str!("../../../packaging/listener/worker.py"),
    ),
    (
        "models.json",
        include_str!("../../../packaging/listener/models.json"),
    ),
    (
        "requirements.txt",
        include_str!("../../../packaging/listener/requirements.txt"),
    ),
    (
        "requirements-gpu.txt",
        include_str!("../../../packaging/listener/requirements-gpu.txt"),
    ),
    (
        "requirements-vocals.txt",
        include_str!("../../../packaging/listener/requirements-vocals.txt"),
    ),
    (
        "lib/__init__.py",
        include_str!("../../../packaging/listener/lib/__init__.py"),
    ),
    (
        "lib/aligner.py",
        include_str!("../../../packaging/listener/lib/aligner.py"),
    ),
    (
        "lib/audio.py",
        include_str!("../../../packaging/listener/lib/audio.py"),
    ),
    (
        "lib/bootstrap.py",
        include_str!("../../../packaging/listener/lib/bootstrap.py"),
    ),
    (
        "lib/cleaner.py",
        include_str!("../../../packaging/listener/lib/cleaner.py"),
    ),
    (
        "lib/lrc.py",
        include_str!("../../../packaging/listener/lib/lrc.py"),
    ),
    (
        "lib/models.py",
        include_str!("../../../packaging/listener/lib/models.py"),
    ),
];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/ai-listener", get(status))
        .route("/ai-listener/install", post(install))
        .route("/ai-listener/start", post(start))
        .route("/ai-listener/stop", post(stop))
        .route("/ai-listener/settings", axum::routing::put(put_settings))
}

#[derive(Default)]
struct Inner {
    installing: bool,
    log: Vec<String>,
    child: Option<Child>,
    /// The vocal strippers, running beside the listener while vocals are
    /// stripped ahead.
    strippers: Vec<Child>,
    error: Option<String>,
    /// Stopped for having nothing to do: [`watch`] starts it again.
    resting: bool,
    /// Since when it has had nothing to do, while running.
    idle_since: Option<std::time::Instant>,
}

static INNER: Mutex<Option<Inner>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Inner) -> T) -> T {
    let mut guard = INNER.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Inner::default))
}

fn child_running(inner: &mut Inner) -> bool {
    inner
        .child
        .as_mut()
        .is_some_and(|c| matches!(c.try_wait(), Ok(None)))
}

/// Whether the local lyrics listener (or its vocal stripper) is running.
pub fn is_running() -> bool {
    with(|i| child_running(i) || stripper_alive(i))
}

fn stripper_alive(inner: &mut Inner) -> bool {
    inner
        .strippers
        .iter_mut()
        .any(|c| matches!(c.try_wait(), Ok(None)))
}

/// Whether this computer strips vocals ahead for the listeners.
pub fn stripper_running() -> bool {
    with(stripper_alive)
}

/// Adds a line to the listener's log on the Lyrics tab (what helping
/// nodes did shows there beside this computer's own work).
pub fn log_line(line: impl Into<String>) {
    note(line);
}

fn note(line: impl Into<String>) {
    with(|i| {
        i.log.push(line.into());
        let extra = i.log.len().saturating_sub(300);
        i.log.drain(..extra);
    });
}

/// The keepsake (packages and models saved by `make-keepsake.sh`), if the
/// computer has one: `$DJINN_AI_KEEP`, DJINN's own folder, or /opt/djinn/keep
/// (where the install disc puts it). Installing from it needs no internet.
pub fn keepsake(d: &Path) -> Option<PathBuf> {
    [
        std::env::var_os("DJINN_AI_KEEP").map(PathBuf::from),
        Some(d.join("keep")),
        Some(PathBuf::from("/opt/djinn/keep")),
    ]
    .into_iter()
    .flatten()
    .find(|p| p.join("wheelhouse").is_dir())
}

/// Copies a folder, for putting a kept model where the worker looks.
pub fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

pub fn dir(state: &AppState) -> PathBuf {
    data_dir(state).join("ai-listener")
}

pub fn venv_python(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        dir.join(".venv").join("Scripts").join("python.exe")
    } else {
        dir.join(".venv").join("bin").join("python")
    }
}

/// Written when vocal isolation installed, so DJINN knows it can isolate
/// vocals for nodes.
const VOCALS_OK: &str = ".vocals";

/// Whether the listener here can isolate vocals (Demucs installed).
pub fn can_isolate(dir: &Path) -> bool {
    installed(dir) && dir.join(VOCALS_OK).is_file()
}

pub fn installed(dir: &Path) -> bool {
    venv_python(dir).exists()
        && std::fs::read_to_string(dir.join(".installed")).is_ok_and(|v| v.trim() == PACK_VERSION)
}

/// A Python to build the environment with, if the computer has one.
pub async fn find_python() -> Option<String> {
    for name in [
        "python3.12",
        "python3.11",
        "python3.10",
        "python3",
        "python",
        // The launcher that comes with Python on Windows, there even when
        // Python itself isn't on the PATH.
        "py",
    ] {
        let ok = command(name)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .is_ok_and(|s| s.success());
        if ok {
            return Some(name.to_owned());
        }
    }
    None
}

async fn has_nvidia() -> bool {
    command("nvidia-smi")
        .arg("-L")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|s| s.success())
}

pub async fn has_ffmpeg() -> bool {
    command("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|s| s.success())
}

#[derive(Serialize)]
struct Status {
    installed: bool,
    installing: bool,
    running: bool,
    /// Vocal isolation is installed, so it can isolate vocals for nodes.
    can_isolate: bool,
    python: Option<String>,
    ffmpeg: bool,
    nvidia: bool,
    model: String,
    vocals: bool,
    auto_start: bool,
    /// "gpu" or "cpu".
    listen_on: String,
    /// Songs whose vocals are separated at once.
    strippers: i64,
    /// The vocal stripper is running beside the listener.
    stripping: bool,
    /// Stopped while there's nothing to do; starts again by itself.
    resting: bool,
    /// Rest while there's nothing to do (the setting).
    rest: bool,
    error: Option<String>,
    log: Vec<String>,
}

async fn status(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<Status>> {
    let d = dir(&state);
    let (installing, running, stripping, resting, error, log) = with(|i| {
        let running = child_running(i) || stripper_alive(i);
        (
            i.installing,
            running,
            stripper_alive(i),
            i.resting && !running,
            i.error.clone(),
            i.log.clone(),
        )
    });
    let lines: Vec<String> = log.iter().rev().take(40).rev().cloned().collect();
    Ok(Json(Status {
        installed: installed(&d),
        installing,
        running,
        can_isolate: can_isolate(&d),
        python: find_python().await,
        ffmpeg: has_ffmpeg().await,
        nvidia: has_nvidia().await,
        model: state
            .store
            .get_setting(MODEL)
            .await?
            .unwrap_or_else(|| "small".into()),
        vocals: crate::settings::flag(&state.store, VOCALS, false).await?,
        auto_start: crate::settings::flag(&state.store, AUTO, true).await?,
        listen_on: listen_on(&state).await?,
        strippers: strippers(&state).await?,
        stripping,
        resting,
        rest: crate::settings::flag(&state.store, REST, true).await?,
        error,
        log: lines,
    }))
}

#[derive(Deserialize)]
struct Choices {
    model: String,
    vocals: bool,
    auto_start: bool,
    #[serde(default)]
    listen_on: Option<String>,
    #[serde(default)]
    strippers: Option<i64>,
    #[serde(default)]
    rest: Option<bool>,
}

async fn strippers(state: &AppState) -> anyhow::Result<i64> {
    Ok(
        crate::settings::number(&state.store, STRIPPERS, STRIPPERS_DEFAULT)
            .await?
            .clamp(1, STRIPPERS_MOST),
    )
}

async fn listen_on(state: &AppState) -> anyhow::Result<String> {
    Ok(state
        .store
        .get_setting(LISTEN_ON)
        .await?
        .filter(|v| v == "cpu")
        .unwrap_or_else(|| "gpu".into()))
}

pub const MODELS: [&str; 6] = [
    "tiny",
    "base",
    "small",
    "medium",
    "large-v3",
    "large-v3-turbo",
];

async fn put_settings(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<Choices>,
) -> ApiResult<StatusCode> {
    if !MODELS.contains(&body.model.as_str()) {
        return Err(ApiError::bad_request("unknown model"));
    }
    let before = (
        state.store.get_setting(MODEL).await?,
        crate::settings::flag(&state.store, VOCALS, false).await?,
        listen_on(&state).await?,
        strippers(&state).await?,
    );
    state.store.set_setting(MODEL, &body.model).await?;
    crate::settings::set_flag(&state.store, VOCALS, body.vocals).await?;
    crate::settings::set_flag(&state.store, AUTO, body.auto_start).await?;
    if let Some(on) = body.listen_on.as_deref() {
        if !matches!(on, "gpu" | "cpu") {
            return Err(ApiError::bad_request("listen on gpu or cpu"));
        }
        state.store.set_setting(LISTEN_ON, on).await?;
    }
    if let Some(rest) = body.rest {
        crate::settings::set_flag(&state.store, REST, rest).await?;
    }
    if let Some(n) = body.strippers {
        state
            .store
            .set_setting(STRIPPERS, &n.clamp(1, STRIPPERS_MOST).to_string())
            .await?;
    }
    let after = (
        Some(body.model.clone()),
        body.vocals,
        listen_on(&state).await?,
        strippers(&state).await?,
    );
    // A running listener takes changes that shape how it runs at once.
    if before != after && is_running() {
        stop_worker().await;
        if let Err(e) = start_worker(&state).await {
            tracing::warn!(error = %e, "couldn't restart the lyrics listener");
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Runs a command, adding each output line to the log; false if it failed.
pub async fn run_logged(mut command: Command) -> bool {
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let Ok(mut child) = command.spawn() else {
        note("couldn't start the command");
        return false;
    };
    let readers: Vec<_> = [
        child.stdout.take().map(|o| tokio::spawn(log_lines(o))),
        child.stderr.take().map(|e| tokio::spawn(log_lines(e))),
    ]
    .into_iter()
    .flatten()
    .collect();
    let ok = child.wait().await.is_ok_and(|s| s.success());
    for r in readers {
        let _ = r.await;
    }
    ok
}

/// Adds each line a helper writes to the log.
async fn log_lines<R: tokio::io::AsyncRead + Unpin>(reader: R) {
    let mut lines = BufReader::new(reader).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        note(line);
    }
}

/// Writes the pack, makes its Python environment, installs what it needs and
/// downloads the model. Safe to run again.
async fn install(_: AdminUser, State(state): State<AppState>) -> ApiResult<StatusCode> {
    if with(|i| std::mem::replace(&mut i.installing, true)) {
        return Err(ApiError::conflict(
            "the listener is being installed already",
        ));
    }
    let model = state
        .store
        .get_setting(MODEL)
        .await?
        .unwrap_or_else(|| "small".into());
    let vocals = crate::settings::flag(&state.store, VOCALS, false).await?;
    let d = dir(&state);
    tokio::spawn(async move {
        with(|i| {
            i.log.clear();
            i.error = None;
        });
        let result = install_into(&d, &model, vocals).await;
        with(|i| {
            i.installing = false;
            i.error = result.err();
        });
    });
    Ok(StatusCode::ACCEPTED)
}

/// Writes the listener's files (the worker, its library and requirements)
/// into `d`. A node writes its own copy the same way, from its own DJINN.
pub async fn write_pack(d: &Path) -> Result<(), String> {
    for (name, text) in FILES {
        let path = d.join(name);
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| e.to_string())?;
        }
        tokio::fs::write(&path, text)
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Marks the pack as installed.
pub async fn mark_installed(d: &Path) -> Result<(), String> {
    tokio::fs::write(d.join(".installed"), PACK_VERSION)
        .await
        .map_err(|e| e.to_string())
}

/// How to get a program the listener needs, on this system.
const GET_FFMPEG: &str = if cfg!(windows) {
    "in PowerShell: winget install Gyan.FFmpeg, then restart DJINN"
} else {
    "Debian: sudo apt install ffmpeg"
};
const GET_PYTHON: &str = if cfg!(windows) {
    "in PowerShell: winget install Python.Python.3.12, then restart DJINN"
} else {
    "Debian: sudo apt install python3 python3-venv"
};

/// Makes the listener's private Python environment in `d` if it has none.
/// This computer's own (`needs_pip`) is filled by pip; a node without
/// Debian's python3-venv gets an environment without pip, which it fills
/// from Main's kit (`has_pip` tells).
pub async fn make_venv(d: &Path, log: impl Fn(&str), needs_pip: bool) -> Result<(), String> {
    let python = find_python()
        .await
        .ok_or_else(|| format!("Python 3 isn't installed on this computer ({GET_PYTHON})"))?;
    if !venv_python(d).exists() {
        log("Making a private Python environment...");
        let ok = command(&python)
            .args(["-m", "venv"])
            .arg(d.join(".venv"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .is_ok_and(|s| s.success());
        if !ok && needs_pip {
            return Err(format!(
                "couldn't make the Python environment ({GET_PYTHON})"
            ));
        }
        if !ok {
            // Debian without python3-venv: no pip in it, but it can be made.
            let _ = tokio::fs::remove_dir_all(d.join(".venv")).await;
            let bare = command(&python)
                .args(["-m", "venv", "--without-pip"])
                .arg(d.join(".venv"))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await
                .is_ok_and(|s| s.success());
            if !bare {
                return Err("couldn't make the Python environment".into());
            }
        }
    }
    Ok(())
}

/// Whether the environment in `d` has pip.
pub async fn has_pip(d: &Path) -> bool {
    command(venv_python(d))
        .args(["-m", "pip", "--version"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|s| s.success())
}

async fn install_into(d: &Path, model: &str, vocals: bool) -> Result<(), String> {
    // Separating vocals needs ffmpeg; listening alone reads songs without it.
    if vocals && !has_ffmpeg().await {
        return Err(format!(
            "separating vocals needs ffmpeg, which isn't installed on this computer ({GET_FFMPEG}); install it, or untick vocal separation, and try again"
        ));
    }
    write_pack(d).await?;
    note("Listener files written.");
    make_venv(d, |line| note(line), true).await?;
    let py = venv_python(d);
    let keep = keepsake(d);
    if let Some(keep) = &keep {
        note(format!(
            "Using the keepsake in {} (no internet needed for packages)",
            keep.display()
        ));
    }
    // Each set installs from the keepsake's folder for it when there is one.
    let pip = |file: &str, set: &str, extra: &[&str]| {
        let mut c = command(&py);
        c.current_dir(d).args([
            "-m",
            "pip",
            "install",
            "--disable-pip-version-check",
            "-r",
            file,
        ]);
        match keep
            .as_ref()
            .map(|k| k.join("wheelhouse").join(set))
            .filter(|w| w.is_dir())
        {
            Some(wheels) => {
                c.arg("--no-index").arg("--find-links").arg(wheels);
            }
            None => {
                c.args(extra);
            }
        }
        c
    };
    note("Installing the listening software (downloads from the Python package index)...");
    if !run_logged(pip("requirements.txt", "core", &[])).await {
        return Err("couldn't install the listening software".into());
    }
    if has_nvidia().await {
        note("An NVIDIA card was found: installing its libraries...");
        if !run_logged(pip("requirements-gpu.txt", "gpu", &[])).await {
            note("The card's libraries didn't install; the listener will use the processor.");
        }
    }
    let _ = tokio::fs::remove_file(d.join(VOCALS_OK)).await;
    let mut vocals_ok = false;
    if vocals {
        note("Installing vocal isolation (large)...");
        let nvidia = has_nvidia().await;
        // The ordinary PyTorch for Windows can't use a graphics card; the
        // one that can comes from PyTorch's own index, first, so the rest
        // finds it there.
        if nvidia && cfg!(windows) && keep.is_none() {
            note("Installing PyTorch for the NVIDIA card (several GB)...");
            let mut c = command(&py);
            c.current_dir(d).args([
                "-m",
                "pip",
                "install",
                "--disable-pip-version-check",
                "torch",
                "torchaudio",
                "--index-url",
                "https://download.pytorch.org/whl/cu126",
            ]);
            if !run_logged(c).await {
                note("That didn't install; vocals will be separated on the processor.");
            }
        }
        let extra: &[&str] = if nvidia {
            &[]
        } else {
            &["--extra-index-url", "https://download.pytorch.org/whl/cpu"]
        };
        if !run_logged(pip(
            "requirements-vocals.txt",
            if nvidia { "vocals-gpu" } else { "vocals-cpu" },
            extra,
        ))
        .await
        {
            note("Vocal isolation didn't install; the listener will go without it.");
        } else {
            vocals_ok = true;
        }
    }
    // A kept model goes in place first, so nothing is downloaded.
    if let Some(kept) = keep.as_ref().map(|k| k.join("models")) {
        let name = format!("faster-whisper-{model}");
        if kept.join(&name).is_dir() && !d.join("models").join(&name).is_dir() {
            note(format!("Copying the kept {model} model..."));
            copy_dir(&kept.join(&name), &d.join("models").join(&name))
                .map_err(|e| e.to_string())?;
        }
        for extra in ["torch", "hf"] {
            if kept.join(extra).is_dir() && !d.join("models").join(extra).is_dir() {
                let _ = copy_dir(&kept.join(extra), &d.join("models").join(extra));
            }
        }
    }
    note(format!("Downloading the {model} model (once)..."));
    let mut c = command(&py);
    c.current_dir(d)
        .args(["worker.py", "--setup", "--model", model])
        .args(["--vocals", if vocals { "auto" } else { "off" }]);
    if !run_logged(c).await {
        return Err("couldn't download the model".into());
    }
    if vocals_ok {
        tokio::fs::write(d.join(VOCALS_OK), "1")
            .await
            .map_err(|e| e.to_string())?;
    }
    mark_installed(d).await?;
    note("Done.");
    Ok(())
}

/// The key this computer's own worker uses: made on first start, kept in the
/// listener's folder (readable only by DJINN's user), its hash in the list.
async fn local_key(state: &AppState, d: &Path) -> anyhow::Result<String> {
    let file = d.join(".key");
    if let Ok(key) = tokio::fs::read_to_string(&file).await {
        if crate::ai_work::key_is_valid(state, LOCAL_KEY_NAME, key.trim()).await? {
            return Ok(key.trim().to_owned());
        }
    }
    let key = crate::ai_work::replace_key(state, LOCAL_KEY_NAME).await?;
    // Private from the moment it exists: written beside, then moved in.
    let part = file.with_extension("part");
    let _ = tokio::fs::remove_file(&part).await;
    let mut options = tokio::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut out = options.open(&part).await?;
    tokio::io::AsyncWriteExt::write_all(&mut out, key.as_bytes()).await?;
    out.sync_all().await?;
    drop(out);
    tokio::fs::rename(&part, &file).await?;
    Ok(key)
}

async fn start(_: AdminUser, State(state): State<AppState>) -> ApiResult<StatusCode> {
    start_worker(&state)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(StatusCode::ACCEPTED)
}

/// Starts the local worker (also at DJINN's start when switched on).
pub async fn start_worker(state: &AppState) -> anyhow::Result<()> {
    let d = dir(state);
    if !installed(&d) {
        anyhow::bail!("install the listener first");
    }
    if is_running() {
        return Ok(());
    }
    // This DJINN's worker program, so an update reaches an installed
    // listener without installing again (the packages stay as they are).
    write_pack(&d).await.map_err(anyhow::Error::msg)?;
    let key = local_key(state, &d).await?;
    let model = state
        .store
        .get_setting(MODEL)
        .await?
        .unwrap_or_else(|| "small".into());
    let vocals = crate::settings::flag(&state.store, VOCALS, false).await?;
    // With vocal stripping, two workers at once: the stripper separates
    // vocals ahead (on the graphics card when there is one) while the
    // listener hears songs whose vocals are ready.
    let strip = vocals && can_isolate(&d);
    let device = if listen_on(state).await? == "cpu" {
        "cpu"
    } else {
        "auto"
    };
    let spawn = |role: &str, device: &str| -> std::io::Result<Child> {
        let mut command = command(venv_python(&d));
        command
            .current_dir(&d)
            .args(["worker.py", "--server"])
            .arg(format!(
                "http://127.0.0.1:{}",
                crate::system_api::party_port()
            ))
            .args(["--model", &model])
            .args(["--vocals", if vocals { "auto" } else { "off" }])
            .args(["--role", role])
            .args(["--device", device])
            .env("DJINN_WORKER_KEY", &key)
            .env("PYTHONUNBUFFERED", "1")
            .env("PYTHONUTF8", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command.spawn()?;
        if let Some(o) = child.stdout.take() {
            tokio::spawn(log_lines(o));
        }
        if let Some(e) = child.stderr.take() {
            tokio::spawn(log_lines(e));
        }
        Ok(child)
    };
    let mut strip_children = Vec::new();
    if strip {
        for _ in 0..strippers(state).await? {
            strip_children.push(spawn("prepare", "auto")?);
        }
    }
    let child = spawn(if strip { "listen" } else { "all" }, device)?;
    with(|i| {
        i.child = Some(child);
        i.strippers = strip_children;
        i.resting = false;
        i.idle_since = None;
    });
    tracing::info!("lyrics listener started");
    Ok(())
}

async fn stop(_: AdminUser) -> StatusCode {
    // Stopped by hand: it doesn't start again by itself.
    with(|i| i.resting = false);
    stop_worker().await;
    StatusCode::NO_CONTENT
}

pub async fn stop_worker() {
    let (child, strippers) = with(|i| (i.child.take(), std::mem::take(&mut i.strippers)));
    let stopped = child.is_some() || !strippers.is_empty();
    for mut c in child.into_iter().chain(strippers) {
        let _ = c.kill().await;
    }
    if stopped {
        tracing::info!("lyrics listener stopped");
    }
}

/// At DJINN's start: bring the worker back if it's installed and wanted.
pub async fn resume(state: &AppState) {
    if !installed(&dir(state)) {
        return;
    }
    let wanted = crate::settings::flag(&state.store, AUTO, true)
        .await
        .unwrap_or(false)
        && (crate::settings::flag(&state.store, crate::ai_work::WORK_ON, false)
            .await
            .unwrap_or(false)
            || crate::lyrics_verify::is_on(state).await.unwrap_or(false));
    if !wanted {
        return;
    }
    // Nothing to do: rest from the start rather than load the models.
    let rest = crate::settings::flag(&state.store, REST, true)
        .await
        .unwrap_or(true);
    if rest
        && !crate::ai_work::local_work_waiting(state)
            .await
            .unwrap_or(true)
    {
        with(|i| i.resting = true);
        tracing::info!("lyrics listener resting: nothing to work on");
        return;
    }
    if let Err(e) = start_worker(state).await {
        tracing::warn!(error = %e, "couldn't start the lyrics listener");
    }
}

/// Runs for as long as DJINN does: rests this computer's listener once it
/// has had nothing to do for [`REST_AFTER`] (music playing outside the
/// hours rule counts as nothing to do), and starts it again when a song
/// comes up. Also lets go of lined-up songs that were removed.
pub fn watch(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(WATCH_EVERY);
        loop {
            tick.tick().await;
            if let Err(e) = watch_once(&state).await {
                tracing::debug!(error = %e, "checking on the lyrics listener failed");
            }
        }
    });
}

async fn watch_once(state: &AppState) -> anyhow::Result<()> {
    if state.store.ai_drop_stale().await? > 0 {
        crate::ai_work::sweep_vocals(state).await?;
    }
    crate::lyrics_verify::finish_if_done(state).await?;
    if !installed(&dir(state)) {
        return Ok(());
    }
    let rest = crate::settings::flag(&state.store, REST, true).await?;
    let resting = with(|i| i.resting);
    if is_running() {
        let idle = rest
            && !crate::ai_work::local_busy(state).await
            && !crate::ai_work::local_work_waiting(state).await?;
        let since = with(|i| {
            if idle {
                Some(*i.idle_since.get_or_insert_with(std::time::Instant::now))
            } else {
                i.idle_since = None;
                None
            }
        });
        if since.is_some_and(|s| s.elapsed() >= REST_AFTER) {
            stop_worker().await;
            with(|i| {
                i.resting = true;
                i.idle_since = None;
            });
            note("Resting: nothing to work on. Starts again by itself when there is.");
            tracing::info!("lyrics listener resting: nothing to work on");
        }
    } else if resting && (!rest || crate::ai_work::local_work_waiting(state).await?) {
        note("Songs to work on: starting again.");
        tracing::info!("lyrics listener back from resting");
        start_worker(state).await?;
    }
    Ok(())
}
