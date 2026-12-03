//! DJINN updates for nodes, which take them from their main DJINN and never
//! from the internet on their own (the way phones get GO's app from it).
//!
//! When a node checks in with an older version, Main fetches the release
//! file for that node's system and processor from its own release (checked against the
//! signed SHA256SUMS, like Main's own updates), keeps it in
//! `<db dir>/node-builds/<version>/`, and offers it in the node's next
//! check-in, with the release's SHA256SUMS and its signature. The node
//! checks the signature against DJINN's release key itself (so not even
//! Main can hand it a program of its own), downloads the file over its
//! pinned connection, checks the sum, puts it in place and starts again. Only ever forward: an older
//! program can't open a newer node's database.
//!
//! A local build goes the same way, so testing never means reinstalling a
//! node: `notes/dev-cycle/build-test.sh` builds the node program too and
//! leaves it in `<db dir>/node-builds/local/` (`djinn-<platform>` plus
//! `djinn-<platform>.json`: version, schema, sha256). Main offers it to any
//! node running a different file (nodes send their program's SHA-256), as
//! long as it isn't older and knows the node's database.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::State;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{ApiError, ApiResult};
use crate::nodes::NodeAuth;
use crate::state::AppState;

/// This program's version, which nodes are brought up to.
const VERSION: &str = env!("DJINN_RELEASE_VERSION");
/// After a failed fetch, how long before trying that file again.
const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);

/// Files being fetched now, and when each last failed.
type Fetching = (HashSet<String>, HashMap<String, Instant>);
static FETCHING: Mutex<Option<Fetching>> = Mutex::new(None);

/// Headers a node describes its program with: its file's SHA-256, and the
/// newest database version it knows.
pub const BUILD_HEADER: &str = "x-djinn-build";
pub const SCHEMA_HEADER: &str = "x-djinn-schema";

/// What a node runs, from its headers (and its last known version).
#[derive(Clone, Debug, Default)]
pub struct Running {
    pub version: Option<String>,
    pub sha256: Option<String>,
    pub schema: Option<i64>,
}

impl Running {
    pub fn from_headers(headers: &axum::http::HeaderMap, version: Option<&str>) -> Self {
        let text = |name: &str| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.chars().take(80).collect::<String>())
        };
        Self {
            version: text(crate::nodes::NODE_VERSION_HEADER).or(version.map(str::to_owned)),
            sha256: text(BUILD_HEADER),
            schema: text(SCHEMA_HEADER).and_then(|s| s.parse().ok()),
        }
    }
}

/// A node program built here for testing, beside Main's data.
#[derive(Clone, Debug, Deserialize)]
struct LocalBuild {
    version: String,
    schema: i64,
    sha256: String,
}

fn local_dir(state: &AppState) -> PathBuf {
    state
        .art_dir
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
        .join("node-builds")
        .join("local")
}

/// The local build for this file name, if there's one.
fn local_build(state: &AppState, name: &str) -> Option<(PathBuf, LocalBuild)> {
    let dir = local_dir(state);
    let path = dir.join(name);
    let about = std::fs::read_to_string(dir.join(format!("{name}.json"))).ok()?;
    let build: LocalBuild = serde_json::from_str(&about).ok()?;
    path.is_file().then_some((path, build))
}

/// Whether a node running `running` should take the local build: another
/// file, not older, and able to open the node's database.
fn wants_local(local: &LocalBuild, running: &Running) -> bool {
    running.sha256.as_deref() != Some(local.sha256.as_str())
        && running
            .version
            .as_deref()
            .is_some_and(|v| !crate::update::newer(v, &local.version))
        && running.schema.is_none_or(|s| s <= local.schema)
}

/// The local build to send this node, if it should have it.
fn local_for(state: &AppState, name: &str, running: &Running) -> Option<(PathBuf, LocalBuild)> {
    local_build(state, name).filter(|(_, build)| wants_local(build, running))
}

/// An update offered to a node in its check-in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NodeUpdate {
    pub version: String,
    /// SHA-256 of the file, in hex.
    pub sha256: String,
    /// A release's SHA256SUMS and the release key's signature of it; none
    /// for a local test build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sums: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

/// Files kept beside a release's node builds: its checksums and their
/// signature, passed on with each offer.
const SUMS_FILE: &str = "SHA256SUMS";
const SIGNATURE_FILE: &str = "SHA256SUMS.sig";

/// The node's side: whether it may install `update` from Main. A release
/// must come with SHA256SUMS signed by DJINN's release key, listing this
/// node's file with the sum Main gave; an unsigned (local test) build only
/// when `test_builds` is on in the node's own config. Never an older
/// version than the node runs.
pub fn may_install(
    update: &NodeUpdate,
    own_version: &str,
    platform: &str,
    test_builds: bool,
) -> Result<(), String> {
    may_install_with(
        update,
        own_version,
        platform,
        test_builds,
        crate::update::release_signed,
    )
}

fn may_install_with(
    update: &NodeUpdate,
    own_version: &str,
    platform: &str,
    test_builds: bool,
    signed: impl Fn(&str, &str) -> bool,
) -> Result<(), String> {
    if crate::update::newer(own_version, &update.version) {
        return Err(format!(
            "Main offered {}, older than this node's {own_version}",
            update.version
        ));
    }
    match (&update.sums, &update.signature) {
        (Some(sums), Some(signature)) => {
            if !signed(sums, signature) {
                return Err("Main offered an update not signed with DJINN's release key".into());
            }
            let name = asset(platform).ok_or("there are no releases for this computer")?;
            match crate::update::expected_sum(sums, &name) {
                Some(sum) if sum == update.sha256.to_lowercase() => Ok(()),
                _ => Err("Main offered a file the release's signed checksums don't list".into()),
            }
        }
        _ if test_builds => Ok(()),
        _ => Err(
            "Main offered a test build; this node only takes signed releases \
             (test_builds under [node] in its config.toml allows them)"
                .into(),
        ),
    }
}

/// The release file for a node's platform ("linux-aarch64" and so on), if
/// releases have one. Main fetches it whatever it runs on itself: a Linux
/// Main updates Windows nodes and a Windows Main updates Linux ones.
pub fn asset(platform: &str) -> Option<String> {
    match platform {
        "linux-x86_64" | "linux-aarch64" | "linux-arm" => Some(format!("djinn-{platform}")),
        "windows-x86_64" => Some("djinn-windows-x86_64.exe".to_owned()),
        _ => None,
    }
}

fn builds_dir(state: &AppState) -> PathBuf {
    state
        .art_dir
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
        .join("node-builds")
        .join(VERSION)
}

/// Whether a node at `theirs` should be brought up to `ours`.
fn should_update(ours: &str, theirs: Option<&str>) -> bool {
    theirs.is_some_and(|theirs| crate::update::newer(ours, theirs))
}

/// Whether this release can open the node's database: a node on a newer
/// test build has migrations a stable release doesn't know, and wouldn't
/// start again after taking it.
fn opens_its_database(ours: i64, running: &Running) -> bool {
    running.schema.is_none_or(|theirs| theirs <= ours)
}

/// The update for `node`, if it's behind and the file is ready. Starts
/// fetching the file if it isn't there yet (offered at a later check-in).
pub fn offer(state: &AppState, node: &djinn_store::Node, running: &Running) -> Option<NodeUpdate> {
    if node.status != "approved" {
        return None;
    }
    let name = asset(node.platform.as_deref()?)?;
    if let Some((_, build)) = local_for(state, &name, running) {
        return Some(NodeUpdate {
            version: build.version,
            sha256: build.sha256,
            sums: None,
            signature: None,
        });
    }
    if !should_update(VERSION, running.version.as_deref())
        || !opens_its_database(djinn_store::schema_version(), running)
    {
        return None;
    }
    let dir = builds_dir(state);
    let read = |file: &str| std::fs::read_to_string(dir.join(file)).ok();
    let sum = read(&format!("{name}.sha256"));
    // Builds fetched before nodes checked signatures have no checksums
    // beside them: fetched again.
    match (sum, read(SUMS_FILE), read(SIGNATURE_FILE)) {
        (Some(sum), Some(sums), Some(signature)) if dir.join(&name).is_file() => Some(NodeUpdate {
            version: VERSION.to_owned(),
            sha256: sum.trim().to_owned(),
            sums: Some(sums),
            signature: Some(signature.trim().to_owned()),
        }),
        _ => {
            fetch(dir, name);
            None
        }
    }
}

/// Fetches a release file in the background, once at a time, and not again
/// for a while after it failed.
fn fetch(dir: PathBuf, name: String) {
    {
        let Ok(mut guard) = FETCHING.lock() else {
            return;
        };
        let (running, failed) = guard.get_or_insert_with(Default::default);
        if running.contains(&name)
            || failed
                .get(&name)
                .is_some_and(|at| at.elapsed() < RETRY_AFTER)
        {
            return;
        }
        running.insert(name.clone());
    }
    tokio::spawn(async move {
        let result = download(&dir, &name).await;
        if let Ok(mut guard) = FETCHING.lock() {
            let (running, failed) = guard.get_or_insert_with(Default::default);
            running.remove(&name);
            match &result {
                Ok(()) => {
                    failed.remove(&name);
                }
                Err(_) => {
                    failed.insert(name.clone(), Instant::now());
                }
            }
        }
        match result {
            Ok(()) => tracing::info!(file = %name, version = VERSION, "node update ready"),
            Err(e) => tracing::warn!(file = %name, error = %e, "couldn't get a node update"),
        }
    });
}

async fn download(dir: &Path, name: &str) -> Result<(), String> {
    let release = crate::update::this_release()
        .await?
        .ok_or("there's no release of this version to take node updates from")?;
    let url = release
        .files
        .iter()
        .find(|file| file.0 == name)
        .map(|file| file.1.clone())
        .ok_or_else(|| format!("this release has no {name}"))?;
    let expected = crate::update::expected_sum(&release.sums, name)
        .ok_or_else(|| format!("{name} isn't in the release's checksums"))?;
    let bytes = crate::update::client()?
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| format!("download failed: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("download failed: {e}"))?;
    let got = crate::security::hex(&Sha256::digest(&bytes));
    if got != expected {
        return Err(format!("{name} doesn't match the signed checksum"));
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let part = dir.join(format!("{name}.part"));
    std::fs::write(&part, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&part, dir.join(name)).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(SUMS_FILE), &release.sums).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(SIGNATURE_FILE), &release.signature).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{name}.sha256")), &got).map_err(|e| e.to_string())?;
    Ok(())
}

/// The update file for the asking node's processor.
pub async fn serve(
    State(state): State<AppState>,
    NodeAuth(node): NodeAuth,
    request: axum::extract::Request,
) -> ApiResult<axum::response::Response> {
    use tower::ServiceExt;
    if node.status != "approved" {
        return Err(ApiError::forbidden());
    }
    let name = node
        .platform
        .as_deref()
        .and_then(asset)
        .ok_or_else(ApiError::not_found)?;
    let running = Running::from_headers(request.headers(), node.version.as_deref());
    let path = match local_for(&state, &name, &running) {
        Some((path, _)) => path,
        None => builds_dir(&state).join(name),
    };
    if !path.is_file() {
        return Err(ApiError::not_found());
    }
    let response = tower_http::services::ServeFile::new(path)
        .oneshot(request)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(axum::response::IntoResponse::into_response(response))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodes_only_move_forward() {
        assert!(should_update(
            "2026.11.9-nightly",
            Some("2026.11.8-nightly")
        ));
        assert!(
            should_update("2026.11.9", Some("2026.11.9-nightly")),
            "stable after its nightly"
        );
        assert!(
            !should_update("2026.11.9-nightly", Some("2026.11.9-nightly")),
            "same"
        );
        assert!(
            !should_update("2026.11.8", Some("2026.11.9-nightly")),
            "never back"
        );
        assert!(!should_update("2026.11.9", None), "unknown version");
    }

    #[test]
    fn a_local_build_goes_to_nodes_running_something_else() {
        let local = LocalBuild {
            version: "2026.11.9-nightly".into(),
            schema: 52,
            sha256: "new".into(),
        };
        let running = |version: &str, sha: Option<&str>, schema: Option<i64>| Running {
            version: Some(version.into()),
            sha256: sha.map(str::to_owned),
            schema,
        };
        assert!(
            wants_local(&local, &running("2026.11.9-nightly", Some("old"), Some(52))),
            "same version number, another build"
        );
        assert!(
            wants_local(&local, &running("2026.11.8-nightly", None, None)),
            "an older node that doesn't say its build"
        );
        assert!(
            !wants_local(&local, &running("2026.11.9-nightly", Some("new"), Some(52))),
            "already has it"
        );
        assert!(
            !wants_local(
                &local,
                &running("2026.11.10-nightly", Some("old"), Some(52))
            ),
            "never back to an older version"
        );
        assert!(
            !wants_local(&local, &running("2026.11.9-nightly", Some("old"), Some(53))),
            "never a program that can't open its database"
        );
    }

    #[test]
    fn no_release_a_node_s_database_is_too_new_for() {
        let running = |schema: Option<i64>| Running {
            version: Some("2026.11.14-nightly".into()),
            sha256: None,
            schema,
        };
        assert!(opens_its_database(56, &running(Some(56))));
        assert!(opens_its_database(56, &running(Some(50))));
        assert!(opens_its_database(56, &running(None)), "an older node");
        assert!(!opens_its_database(56, &running(Some(67))));
    }

    #[test]
    fn a_node_takes_only_signed_releases_unless_it_allows_test_builds() {
        use ed25519_dalek::{Signer, SigningKey};
        let key = SigningKey::from_bytes(&[9u8; 32]);
        let public = crate::security::hex(key.verifying_key().as_bytes());
        let sums = "aa11  djinn-linux-aarch64\nbb22  djinn-linux-x86_64\n".to_owned();
        let signature = crate::security::hex(&key.sign(sums.as_bytes()).to_bytes());
        let check = |update: &NodeUpdate, test_builds: bool| {
            may_install_with(
                update,
                "2026.11.27",
                "linux-aarch64",
                test_builds,
                |sums, sig| crate::update::signed(sums.as_bytes(), sig, &public),
            )
        };
        let release = NodeUpdate {
            version: "2026.12.4".into(),
            sha256: "AA11".into(),
            sums: Some(sums.clone()),
            signature: Some(signature.clone()),
        };
        assert_eq!(check(&release, false), Ok(()));

        let other_file = NodeUpdate {
            sha256: "bb22".into(),
            ..release.clone()
        };
        assert!(check(&other_file, true).is_err(), "another platform's file");
        let tampered = NodeUpdate {
            sums: Some(sums.replace("aa11", "cc33")),
            sha256: "cc33".into(),
            ..release.clone()
        };
        assert!(
            check(&tampered, true).is_err(),
            "checksums changed after signing"
        );
        let older = NodeUpdate {
            version: "2026.11.20".into(),
            ..release.clone()
        };
        assert!(check(&older, true).is_err(), "never back");

        let test_build = NodeUpdate {
            version: "2026.12.4-nightly".into(),
            sha256: "dd44".into(),
            sums: None,
            signature: None,
        };
        assert!(check(&test_build, false).is_err(), "unsigned, not allowed");
        assert_eq!(check(&test_build, true), Ok(()));
        let half = NodeUpdate {
            signature: None,
            ..release
        };
        assert!(
            check(&half, false).is_err(),
            "checksums without a signature"
        );
        assert!(
            may_install(&test_build, "2026.11.27", "linux-aarch64", false).is_err(),
            "the real key"
        );
    }

    #[test]
    fn release_files_by_processor() {
        assert_eq!(
            asset("linux-aarch64").as_deref(),
            Some("djinn-linux-aarch64")
        );
        assert_eq!(asset("linux-arm").as_deref(), Some("djinn-linux-arm"));
        assert_eq!(
            asset("windows-x86_64").as_deref(),
            Some("djinn-windows-x86_64.exe"),
            "the file releases publish for Windows"
        );
        assert_eq!(asset("macos-aarch64"), None, "no release for it");
    }
}
