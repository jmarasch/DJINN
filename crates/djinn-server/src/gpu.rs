//! The optional GPU pack (admin): the AI reader built for NVIDIA graphics
//! cards (`djinn-gpu`, see djinn-ai) and the NVIDIA CUDA libraries it
//! needs, downloaded from this version's GitHub release and checked
//! against its signed SHA256SUMS. DJINN itself stays one download that
//! runs on the processor everywhere; with the pack it tries the graphics
//! card first and falls back to the processor.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use djinn_ai::Reading;
use futures_util::StreamExt;
use serde::Deserialize;

use crate::ai::Fetch;
use crate::download::CheckedFile;

/// Roughly how much the pack downloads, before the release says exactly.
pub const PACK_ESTIMATE: u64 = 300_000_000;
/// Written last, so a half-finished pack doesn't count as installed.
const COMPLETE: &str = "complete";
/// The release's checksums of the packed files the pack came from, so the
/// next version can tell whether its pack is the same one.
const SOURCE: &str = "source.sums";
/// Loading compiles the GPU code the first time, which takes a while.
const LOAD_WAIT: Duration = Duration::from_secs(180);
const READ_WAIT: Duration = Duration::from_secs(30);

/// Where this version's pack lives under DJINN's models folder.
pub fn pack_dir(models_dir: &Path) -> PathBuf {
    models_dir.join(format!("gpu-{}", env!("CARGO_PKG_VERSION")))
}

/// Installed packs of other versions in the models folder `dir` sits in.
/// After an update this version has none of its own until it's fetched.
pub fn other_packs(dir: &Path) -> Vec<PathBuf> {
    let (Some(models), Some(own)) = (dir.parent(), dir.file_name()) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(models) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name();
            name != own
                && name.to_string_lossy().starts_with("gpu-")
                && e.file_type().is_ok_and(|t| t.is_dir())
        })
        .map(|e| e.path())
        .collect()
}

/// Deletes other versions' packs (each can only run with its own DJINN).
pub async fn remove_other_packs(dir: &Path) {
    for old in other_packs(dir) {
        match tokio::fs::remove_dir_all(&old).await {
            Ok(()) => tracing::info!(pack = %old.display(), "removed an older GPU pack"),
            Err(e) => {
                tracing::warn!(pack = %old.display(), error = %e, "cannot remove an older GPU pack")
            }
        }
    }
}

/// The lines of `sums` for `files`, sorted: what [`SOURCE`] keeps.
fn source_of(sums: &str, files: &[&(String, String, u64)]) -> Option<String> {
    let mut lines = files
        .iter()
        .map(|(name, _, _)| expected_line(sums, name))
        .collect::<Option<Vec<_>>>()?;
    lines.sort();
    Some(lines.join("\n"))
}

fn expected_line(sums: &str, name: &str) -> Option<String> {
    crate::update::expected_sum(sums, name).map(|sum| format!("{sum}  {name}"))
}

/// An installed pack of another version made from exactly the files
/// `source` lists, so it's this version's pack too.
fn same_pack(dir: &Path, source: &str) -> Option<PathBuf> {
    other_packs(dir).into_iter().find(|old| {
        installed(old)
            && std::fs::read_to_string(old.join(SOURCE)).is_ok_and(|kept| kept.trim() == source)
    })
}

pub fn installed(dir: &Path) -> bool {
    dir.join(COMPLETE).exists() && dir.join(helper_name()).exists()
}

fn helper_name() -> String {
    format!("djinn-gpu{}", std::env::consts::EXE_SUFFIX)
}

/// Release files of the pack for this computer start with this, then the
/// file's own name, then `.zst`.
fn asset_prefix() -> String {
    format!("gpu-{}-{}.", std::env::consts::OS, std::env::consts::ARCH)
}

/// True if an NVIDIA graphics driver is installed (the pack can only help
/// then).
pub fn nvidia_present() -> bool {
    #[cfg(target_os = "linux")]
    {
        Path::new("/proc/driver/nvidia/version").exists()
    }
    #[cfg(windows)]
    {
        std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .is_some_and(|root| root.join("System32").join("nvcuda.dll").exists())
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        false
    }
}

/// Downloads the pack into `dir`, reporting progress through `fetch` and
/// calling `progressed` now and then.
pub async fn download(
    dir: &Path,
    fetch: &Fetch,
    progressed: impl Fn() -> futures_util::future::BoxFuture<'static, ()>,
) -> Result<(), String> {
    let release = crate::update::this_release().await?.ok_or(
        "GPU packs come with published releases, and there isn't one for this version yet",
    )?;
    let prefix = asset_prefix();
    let files: Vec<&(String, String, u64)> = release
        .files
        .iter()
        .filter(|(name, _, _)| name.starts_with(&prefix) && name.ends_with(".zst"))
        .collect();
    if !files
        .iter()
        .any(|(name, _, _)| name.contains(&helper_name()))
    {
        return Err(format!(
            "this release has no GPU pack for {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
    }
    let source = source_of(&release.sums, &files)
        .ok_or("this release's checksums don't list its GPU pack")?;
    // Releases often carry the same pack as the last one: then the one
    // already here is moved over instead of downloaded again.
    if let Some(old) = same_pack(dir, &source) {
        // Anything here is a half-finished pack (callers check first).
        let _ = tokio::fs::remove_dir_all(dir).await;
        if tokio::fs::rename(&old, dir).await.is_ok() {
            tokio::fs::write(dir.join(COMPLETE), env!("CARGO_PKG_VERSION"))
                .await
                .map_err(|e| e.to_string())?;
            tracing::info!(from = %old.display(), "GPU pack unchanged in this release: kept");
            return Ok(());
        }
    }
    let total: u64 = files.iter().map(|(_, _, size)| size).sum();
    fetch.set_progress(Some((0, total)));
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let _ = tokio::fs::remove_file(dir.join(COMPLETE)).await;
    let client = crate::update::client()?;
    let mut done = 0u64;
    for (name, url, size) in files {
        let expected = crate::update::expected_sum(&release.sums, name)
            .ok_or_else(|| format!("{name} isn't in the release's checksums"))?;
        let file = name
            .strip_prefix(&prefix)
            .and_then(|n| n.strip_suffix(".zst"))
            .filter(|n| !n.is_empty() && !n.contains(['/', '\\']) && *n != COMPLETE)
            .ok_or_else(|| format!("unexpected file {name}"))?;
        let packed = dir.join(format!("{file}.zst"));
        let mut out = CheckedFile::create(&packed)
            .await
            .map_err(|e| e.to_string())?;
        let response = client
            .get(url)
            .timeout(Duration::from_secs(1800))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("cannot download {name}: {e}"))?;
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            if fetch.cancelled() {
                out.discard().await;
                return Err("stopped".into());
            }
            let chunk = chunk.map_err(|e| format!("download of {name} broke off: {e}"))?;
            let written = out.write(&chunk).await?;
            fetch.set_progress(Some((done + written, total)));
            if written % (4 << 20) < chunk.len() as u64 {
                progressed().await;
            }
        }
        out.finish(*size, &expected, name).await?;
        let target = dir.join(file);
        let unpacked = packed.clone();
        tokio::task::spawn_blocking(move || unpack(&unpacked, &target))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("cannot unpack {name}: {e}"))?;
        let _ = tokio::fs::remove_file(&packed).await;
        done += size;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            dir.join(helper_name()),
            std::fs::Permissions::from_mode(0o755),
        )
        .map_err(|e| e.to_string())?;
    }
    tokio::fs::write(dir.join(SOURCE), &source)
        .await
        .map_err(|e| e.to_string())?;
    tokio::fs::write(dir.join(COMPLETE), env!("CARGO_PKG_VERSION"))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Decompresses a zstd file (one or more frames).
fn unpack(packed: &Path, target: &Path) -> std::io::Result<()> {
    let mut input = BufReader::new(std::fs::File::open(packed)?);
    let mut output = std::io::BufWriter::new(std::fs::File::create(target)?);
    while !input.fill_buf()?.is_empty() {
        let mut frame = ruzstd::decoding::StreamingDecoder::new(&mut input)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
        std::io::copy(&mut frame, &mut output)?;
    }
    output.flush()
}

/// The `djinn-gpu` helper, running.
pub struct Helper {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
}

#[derive(Deserialize)]
struct Ready {
    #[serde(default)]
    ready: bool,
    #[serde(default)]
    gpu: bool,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    reading: Option<Reading>,
    #[serde(default)]
    error: Option<String>,
}

impl Helper {
    /// Starts the helper from `pack` with the model in `model`, and waits
    /// until it has loaded onto the graphics card.
    pub fn start(pack: &Path, model: &Path) -> Result<Self, String> {
        let mut command = Command::new(pack.join(helper_name()));
        command
            .arg(model)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // The CUDA libraries sit next to it.
        #[cfg(target_os = "linux")]
        {
            let mut path = std::ffi::OsString::from(pack.as_os_str());
            if let Some(old) = std::env::var_os("LD_LIBRARY_PATH") {
                path.push(":");
                path.push(old);
            }
            command.env("LD_LIBRARY_PATH", path);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window for the helper.
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("cannot start the GPU helper: {e}"))?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err("cannot talk to the GPU helper".into());
        };
        let (send, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            while reader.by_ref().read_line(&mut line).is_ok_and(|n| n > 0) {
                if send.send(std::mem::take(&mut line)).is_err() {
                    break;
                }
            }
        });
        let mut helper = Self {
            child,
            stdin,
            lines,
        };
        let first = helper.next_line(LOAD_WAIT)?;
        let ready: Ready = serde_json::from_str(&first)
            .map_err(|_| "the GPU helper said something unexpected".to_owned())?;
        if let Some(error) = ready.error {
            return Err(format!("the GPU helper couldn't load: {error}"));
        }
        if !ready.ready || !ready.gpu {
            return Err("the graphics card couldn't be used".into());
        }
        Ok(helper)
    }

    fn next_line(&mut self, wait: Duration) -> Result<String, String> {
        self.lines.recv_timeout(wait).map_err(|e| match e {
            RecvTimeoutError::Timeout => "the GPU helper stopped answering".to_owned(),
            RecvTimeoutError::Disconnected => "the GPU helper stopped".to_owned(),
        })
    }

    pub fn read(&mut self, query: &str) -> Result<Reading, String> {
        let line = serde_json::json!({ "read": query }).to_string();
        writeln!(self.stdin, "{line}")
            .and_then(|()| self.stdin.flush())
            .map_err(|_| "the GPU helper stopped".to_owned())?;
        let answer: Answer = serde_json::from_str(&self.next_line(READ_WAIT)?)
            .map_err(|_| "the GPU helper said something unexpected".to_owned())?;
        match (answer.reading, answer.error) {
            (Some(reading), _) => Ok(reading),
            (None, error) => Err(error.unwrap_or_else(|| "no answer".into())),
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(dir: &Path, source: Option<&str>) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(COMPLETE), "old").unwrap();
        std::fs::write(dir.join(helper_name()), "").unwrap();
        if let Some(source) = source {
            std::fs::write(dir.join(SOURCE), source).unwrap();
        }
    }

    #[test]
    fn an_older_pack_is_kept_only_when_the_release_has_the_same_files() {
        let models = std::env::temp_dir().join(format!("djinn-gpu-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&models);
        std::fs::create_dir_all(models.join("reader")).unwrap();
        let own = pack_dir(&models);
        let files = [
            (
                "gpu-linux-x86_64.djinn-gpu.zst".to_string(),
                String::new(),
                1,
            ),
            (
                "gpu-linux-x86_64.libcudart.so.12.zst".to_string(),
                String::new(),
                1,
            ),
        ];
        let listed: Vec<_> = files.iter().collect();
        let sums = "BBBB  gpu-linux-x86_64.libcudart.so.12.zst\n\
                    aaaa *gpu-linux-x86_64.djinn-gpu.zst\n\
                    cccc  djinn-linux-x86_64\n";
        let source = source_of(sums, &listed).unwrap();
        assert_eq!(
            source,
            "aaaa  gpu-linux-x86_64.djinn-gpu.zst\nbbbb  gpu-linux-x86_64.libcudart.so.12.zst"
        );
        assert!(source_of("aaaa  gpu-linux-x86_64.djinn-gpu.zst", &listed).is_none());

        // Before this change packs kept no record: never taken as the same.
        pack(&models.join("gpu-2026.10.31"), None);
        pack(&models.join("gpu-2026.11.01"), Some("other"));
        assert!(same_pack(&own, &source).is_none());
        pack(&models.join("gpu-2026.11.02"), Some(&format!("{source}\n")));
        assert_eq!(
            same_pack(&own, &source),
            Some(models.join("gpu-2026.11.02"))
        );

        let mut others = other_packs(&own);
        others.sort();
        assert_eq!(
            others.len(),
            3,
            "the reader's folder isn't a pack: {others:?}"
        );
        pack(&own, None);
        assert_eq!(
            other_packs(&own).len(),
            3,
            "this version's own isn't another"
        );
        std::fs::remove_dir_all(&models).unwrap();
    }
}
