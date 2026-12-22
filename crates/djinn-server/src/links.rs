//! Linked servers: another DJINN whose music shows in this one's library,
//! and the other way round. Stage 1: asking, accepting, check-ins, ending.
//!
//! Asking: this server's admin types the other's address and their
//! password. This server connects over DJINN's encrypted port, notes the
//! certificate it meets, and sends its id, name, its own certificate's
//! fingerprint and a secret it will sign with. The other server keeps the
//! request (and a hash of the secret) for its admin, if it takes requests
//! at all (`links_join`), from home addresses only. Both screens show a
//! code worked out from both servers' ids and certificates and the
//! secret's hash, so a server in the middle shows a different one.
//!
//! Accepting: the other admin types their password and picks folders to
//! share. The asking side, checking every few seconds, sees it and fetches
//! the secret the other side signs with (`/links/key`), keeping its hash.
//! From then on both sides check in with each other (`/links/me`): each
//! request is signed `Link <server id>:<secret>` and only goes to the
//! pinned certificate.
//!
//! Their music (stage 2) is `link_catalog`.
//!
//! Ending: either side deletes its row and tells the other. If the other
//! is away, it learns at its next check-in: a signed request answered with
//! 401 means the link is gone there, once the two have spoken at all.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{header, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use djinn_store::{Asked, Link, NewLink};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Notify;

use crate::auth::{AdminUser, CurrentSession, Device};
use crate::client::DirectTls;
use crate::error::{ApiError, ApiResult};
use crate::settings;
use crate::state::AppState;

/// Whether other servers may ask to link with this one.
pub const LINKS_JOIN: &str = "links_join";
/// Sent with every request, so either side can tell what the other speaks.
pub const PROTOCOL: u32 = 1;
/// Where the other side reaches this server: its own port, sent with
/// every signed request (the address is where the request came from).
const PORT_HEADER: &str = "x-djinn-link-port";

const ASK_PER_ADDRESS: usize = 10;
/// Wrong link secrets allowed from one address in the limiter's window.
const LINK_TRIES: usize = 30;
/// How often a linked server is checked, and an asking one.
const CHECK_LINKED: Duration = Duration::from_secs(30);
const CHECK_ASKING: Duration = Duration::from_secs(5);
/// After a failed check, how long until the next.
const CHECK_AFTER_FAILURE: Duration = Duration::from_secs(60);
/// A linked server counts as reachable if it answered this recently.
pub(crate) const REACHABLE_MS: i64 = 90_000;
/// A link accepted here that the other side never finished (its admin
/// ended it before it fetched the key) is dropped after this long.
const NEVER_FINISHED_MS: i64 = 24 * 60 * 60 * 1000;

static PORT: OnceLock<u16> = OnceLock::new();
static WAKE: LazyLock<Notify> = LazyLock::new(Notify::new);

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/links", get(list).post(ask))
        .route("/links/settings", put(put_settings))
        .route("/links/{id}/accept", post(accept))
        .route("/links/{id}/shared", put(put_shared))
        .route("/links/{id}", axum::routing::delete(remove))
        // From the other server.
        .route("/links/join", post(join))
        .route("/links/me", get(me))
        .route("/links/key", get(key))
        .route("/links/end", post(end))
}

/// Encryption stays on while links can be asked for or exist.
pub async fn wants_encryption(state: &AppState) -> anyhow::Result<bool> {
    Ok(settings::flag(&state.store, LINKS_JOIN, false).await? || state.store.has_links().await?)
}

fn hash_secret(secret: &str) -> String {
    crate::security::hex(&Sha256::digest(secret.as_bytes()))
}

/// The code both screens show for a request. Either side works it out the
/// same way from its own id and certificate, the other's as it saw them,
/// and the asking side's secret's hash.
pub fn link_code(own: (&str, &str), other: (&str, &str), asker_secret_hash: &str) -> String {
    let (first, second) = if own.0 <= other.0 {
        (own, other)
    } else {
        (other, own)
    };
    let digest = crate::security::hex(&Sha256::digest(
        format!(
            "djinn-link:{}:{}:{}:{}:{asker_secret_hash}",
            first.0, first.1, second.0, second.1
        )
        .as_bytes(),
    ));
    format!(
        "{}-{}",
        digest[..4].to_uppercase(),
        digest[4..8].to_uppercase()
    )
}

fn valid_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn valid_fingerprint(fp: &str) -> bool {
    fp.len() == 64 && fp.chars().all(|c| c.is_ascii_hexdigit())
}

/// Where to reach a server from its address and the port it says it
/// listens on.
fn address_of(ip: IpAddr, port: u16) -> String {
    match ip {
        IpAddr::V6(v6) => format!("https://[{v6}]:{port}"),
        IpAddr::V4(v4) => format!("https://{v4}:{port}"),
    }
}

fn client(
    expected: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
) -> anyhow::Result<reqwest::Client> {
    crate::pinned::client(
        expected,
        seen,
        Some(Duration::from_secs(15)),
        concat!("DJINN-link/", env!("CARGO_PKG_VERSION")),
    )
}

fn own_port() -> u16 {
    PORT.get().copied().unwrap_or(8066)
}

/// This server's id and certificate fingerprint (encryption is turned on
/// if it isn't).
async fn own_identity(state: &AppState) -> ApiResult<(String, String)> {
    crate::go::apply_encryption(state).await?;
    let fingerprint = state.go.encryption.fingerprint().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "this server couldn't set up encrypted connections, which links need; see the server log",
        )
    })?;
    Ok((
        crate::go_announce::server_id(&state.store).await?,
        fingerprint,
    ))
}

/// The folders chosen, checked against the library's own; stored as JSON.
async fn chosen_folders(state: &AppState, folders: &[String]) -> ApiResult<String> {
    let roots: Vec<String> = crate::folders::library_roots(state)
        .await?
        .iter()
        .map(|root| root.to_string_lossy().into_owned())
        .collect();
    let mut chosen = Vec::new();
    for folder in folders {
        if !roots.contains(folder) {
            return Err(ApiError::bad_request(format!(
                "{folder} isn't one of the library's folders"
            )));
        }
        if !chosen.contains(folder) {
            chosen.push(folder.clone());
        }
    }
    Ok(serde_json::to_string(&chosen).map_err(anyhow::Error::from)?)
}

/// The shared folders that are still library folders, and how many songs
/// they hold.
async fn sharing(state: &AppState, link: &Link) -> anyhow::Result<(i64, i64, String)> {
    let folders = crate::link_catalog::shared_folders(state, link).await?;
    let songs = state
        .store
        .songs_under(&serde_json::to_string(&folders)?)
        .await?;
    let stamp = crate::link_catalog::stamp(state, &folders).await?;
    Ok((
        i64::try_from(folders.len()).unwrap_or(i64::MAX),
        songs,
        stamp,
    ))
}

// --- Admin ---

#[derive(Serialize)]
struct ListedLink {
    id: i64,
    server_id: String,
    name: String,
    address: String,
    status: String,
    /// The code to compare, while asking or waiting.
    code: Option<String>,
    /// Short form of the other server's certificate.
    security_code: String,
    shared: Vec<String>,
    their_folders: i64,
    their_songs: i64,
    version: Option<String>,
    requested_at: i64,
    linked_at: Option<i64>,
    last_contact: Option<i64>,
    last_heard: Option<i64>,
    reachable: bool,
    problem: Option<String>,
    /// Their songs showing in this library, and ones left out because the
    /// library has its own copy.
    in_library: i64,
    already_yours: i64,
    /// This side lets the other keep copies, and for how long (hours, None
    /// for no end) once this side can't be reached.
    copies_allowed: bool,
    lease_hours: Option<i64>,
    /// The other side lets this one keep copies, and its lease.
    their_copies: bool,
    their_lease_hours: Option<i64>,
    /// What this side keeps of the other's music.
    keep: String,
    /// Copies kept of their songs, and their size.
    kept: i64,
    kept_bytes: i64,
}

fn listed(link: Link, own: Option<&(String, String)>) -> ListedLink {
    let asker_hash = match link.status.as_str() {
        "asking" => Some(hash_secret(&link.own_secret)),
        "waiting" => Some(link.their_secret_hash.clone()),
        _ => None,
    };
    let code = asker_hash
        .zip(own)
        .map(|(hash, (id, fp))| link_code((id, fp), (&link.server_id, &link.fingerprint), &hash));
    let reachable = link.status == "linked"
        && link
            .last_contact
            .is_some_and(|at| djinn_store::now_ms() - at < REACHABLE_MS);
    ListedLink {
        id: link.id,
        security_code: crate::tls::security_code(&link.fingerprint),
        shared: serde_json::from_str(&link.shared).unwrap_or_default(),
        server_id: link.server_id,
        name: link.name,
        address: link.address,
        status: link.status,
        code,
        their_folders: link.their_folders,
        their_songs: link.their_songs,
        version: link.version,
        requested_at: link.requested_at,
        linked_at: link.linked_at,
        last_contact: link.last_contact,
        last_heard: link.last_heard,
        reachable,
        problem: link.problem,
        copies_allowed: link.copies_allowed,
        lease_hours: link.lease_hours,
        their_copies: link.their_copies,
        their_lease_hours: link.their_lease_hours,
        keep: link.keep,
        kept: 0,
        kept_bytes: 0,
        in_library: 0,
        already_yours: 0,
    }
}

#[derive(Serialize)]
struct LinkList {
    join_open: bool,
    /// The most linked servers may download from here, kilobits a second
    /// (0 for no limit).
    upload_kbps: i64,
    /// Short form of this server's certificate, to compare on the other.
    security_code: Option<String>,
    /// The library's folders, to choose what to share.
    folders: Vec<String>,
    links: Vec<ListedLink>,
}

async fn list(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<LinkList>> {
    let links = state.store.links().await?;
    let counts = state.store.linked_counts().await?;
    let fingerprint = state.go.encryption.fingerprint();
    let own = match &fingerprint {
        Some(fp) => Some((
            crate::go_announce::server_id(&state.store).await?,
            fp.clone(),
        )),
        None => None,
    };
    Ok(Json(LinkList {
        join_open: settings::flag(&state.store, LINKS_JOIN, false).await?,
        upload_kbps: settings::number(&state.store, crate::link_files::UPLOAD_KBPS, 0).await?,
        security_code: fingerprint.as_deref().map(crate::tls::security_code),
        folders: crate::folders::library_roots(&state)
            .await?
            .iter()
            .map(|root| root.to_string_lossy().into_owned())
            .collect(),
        links: links
            .into_iter()
            .map(|l| {
                let music = counts.iter().find(|c| c.server_id == l.server_id);
                let (shown, same) = music.map_or((0, 0), |c| (c.shown, c.same));
                let mut listed = listed(l, own.as_ref());
                listed.in_library = shown;
                listed.already_yours = same;
                listed.kept = music.map_or(0, |c| c.kept);
                listed.kept_bytes = music.map_or(0, |c| c.kept_bytes);
                listed
            })
            .collect(),
    }))
}

#[derive(Deserialize)]
struct JoinSetting {
    join_open: bool,
}

async fn put_settings(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<JoinSetting>,
) -> ApiResult<StatusCode> {
    settings::set_flag(&state.store, LINKS_JOIN, body.join_open).await?;
    crate::go::apply_encryption(&state).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// An admin, who typed their password again.
async fn admin_with_password(
    state: &AppState,
    me: CurrentSession,
    password: String,
) -> ApiResult<djinn_store::User> {
    if me.user.role != djinn_store::Role::Admin {
        return Err(ApiError::forbidden());
    }
    if !crate::auth::check_own_password(state, &me.user, password).await? {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "wrong password"));
    }
    Ok(me.user)
}

#[derive(Deserialize)]
struct AskBody {
    address: String,
    password: String,
    #[serde(default)]
    folders: Vec<String>,
}

#[derive(Serialize)]
struct JoinBody<'a> {
    protocol: u32,
    server_id: &'a str,
    name: &'a str,
    secret: &'a str,
    fingerprint: &'a str,
    port: u16,
    version: &'a str,
}

#[derive(Deserialize)]
struct JoinAnswer {
    code: String,
    server_id: String,
    name: String,
    #[serde(default)]
    version: Option<String>,
}

/// The error text another server answered with, or a plain description.
async fn their_error(response: reqwest::Response) -> String {
    let status = response.status();
    let body: serde_json::Value = response.json().await.unwrap_or_default();
    body["error"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("it answered {status}"))
}

/// Asks another server to link.
async fn ask(
    me: CurrentSession,
    device: Device,
    State(state): State<AppState>,
    Json(body): Json<AskBody>,
) -> ApiResult<(StatusCode, Json<ListedLink>)> {
    let admin = admin_with_password(&state, me, body.password).await?;
    let shared = chosen_folders(&state, &body.folders).await?;
    let address = crate::node_mode::main_url(&body.address).ok_or_else(|| {
        ApiError::bad_request("type the other server's address, like 192.168.1.20 or its name")
    })?;
    let (own_id, own_fp) = own_identity(&state).await?;
    let name = crate::go_announce::server_name(&state.store).await?;
    let secret = crate::security::random_hex(32)?;
    let seen = Arc::new(Mutex::new(None));
    let response = client(None, Arc::clone(&seen))?
        .post(format!("{address}/api/links/join"))
        .json(&JoinBody {
            protocol: PROTOCOL,
            server_id: &own_id,
            name: &name,
            secret: &secret,
            fingerprint: &own_fp,
            port: own_port(),
            version: env!("DJINN_RELEASE_VERSION"),
        })
        .send()
        .await
        .map_err(|e| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                format!("couldn't reach a DJINN at {address}: {}", plain_error(&e)),
            )
        })?;
    if !response.status().is_success() {
        let status = response.status();
        let message = their_error(response).await;
        return Err(ApiError::new(
            if status == StatusCode::NOT_FOUND {
                StatusCode::BAD_GATEWAY
            } else {
                status
            },
            if status == StatusCode::NOT_FOUND {
                "the server at that address isn't a DJINN that can link (it may need updating)"
                    .to_owned()
            } else {
                message
            },
        ));
    }
    let answer: JoinAnswer = response.json().await.map_err(|_| {
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "the other server's answer made no sense",
        )
    })?;
    let their_fp = seen.lock().ok().and_then(|s| s.clone()).ok_or_else(|| {
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "the other server sent no certificate",
        )
    })?;
    if answer.server_id == own_id || their_fp == own_fp {
        return Err(ApiError::bad_request("that's this server"));
    }
    if !valid_id(&answer.server_id) {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "the other server's answer made no sense",
        ));
    }
    let code = link_code(
        (&own_id, &own_fp),
        (&answer.server_id, &their_fp),
        &hash_secret(&secret),
    );
    if code != answer.code {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "the other server worked out a different code, so something between the two may be listening in. Nothing was linked.",
        ));
    }
    let their_name: String = answer.name.trim().chars().take(60).collect();
    let added = state
        .store
        .add_asking_link(&NewLink {
            server_id: &answer.server_id,
            name: if their_name.is_empty() {
                &address
            } else {
                &their_name
            },
            address: &address,
            fingerprint: &their_fp,
            own_secret: &secret,
            their_secret_hash: "",
            version: answer.version.as_deref(),
            shared: &shared,
        })
        .await?;
    if !added {
        return Err(ApiError::conflict(
            "this server already has a link with that one, or a request from it is waiting here",
        ));
    }
    crate::go::apply_encryption(&state).await?;
    crate::protected::audit(
        &state,
        &admin,
        device.ip.as_deref(),
        "link_asked",
        &their_name,
    )
    .await;
    tracing::info!(server = %answer.server_id, %address, "asked to link");
    WAKE.notify_one();
    let link = state
        .store
        .link_by_server(&answer.server_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok((
        StatusCode::CREATED,
        Json(listed(link, Some(&(own_id, own_fp)))),
    ))
}

#[derive(Deserialize)]
struct AcceptBody {
    password: String,
    #[serde(default)]
    folders: Vec<String>,
}

async fn accept(
    me: CurrentSession,
    device: Device,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<AcceptBody>,
) -> ApiResult<StatusCode> {
    let admin = admin_with_password(&state, me, body.password).await?;
    let shared = chosen_folders(&state, &body.folders).await?;
    let link = state
        .store
        .link(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if !state.store.accept_link(id, admin.id, &shared).await? {
        return Err(ApiError::not_found_with(
            "that request isn't waiting anymore",
        ));
    }
    crate::protected::audit(
        &state,
        &admin,
        device.ip.as_deref(),
        "link_accepted",
        &link.name,
    )
    .await;
    tracing::info!(server = %link.server_id, by = %admin.username, "link accepted");
    WAKE.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct SharedBody {
    folders: Vec<String>,
}

async fn put_shared(
    AdminUser(admin): AdminUser,
    device: Device,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<SharedBody>,
) -> ApiResult<StatusCode> {
    let shared = chosen_folders(&state, &body.folders).await?;
    let link = state
        .store
        .link(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    state.store.set_link_shared(id, &shared).await?;
    crate::protected::audit(
        &state,
        &admin,
        device.ip.as_deref(),
        "link_shared",
        &link.name,
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Ends a link, declines a request, takes back this side's request or
/// forgets a declined one. The other side is told if it can be reached.
async fn remove(
    AdminUser(admin): AdminUser,
    device: Device,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    let link = state
        .store
        .link(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if matches!(link.status.as_str(), "linked" | "asking") {
        let told = tell_ended(&state, &link).await;
        if let Err(e) = told {
            tracing::info!(server = %link.server_id, error = %e, "couldn't tell the other server the link ended; it will find out");
        }
    }
    state.store.remove_link(id).await?;
    crate::go::apply_encryption(&state).await?;
    crate::link_catalog::ended(&state, &link.server_id).await;
    let kind = match link.status.as_str() {
        "waiting" => "link_declined",
        _ => "link_ended",
    };
    crate::protected::audit(&state, &admin, device.ip.as_deref(), kind, &link.name).await;
    tracing::info!(server = %link.server_id, status = %link.status, "link removed");
    Ok(StatusCode::NO_CONTENT)
}

async fn tell_ended(state: &AppState, link: &Link) -> anyhow::Result<()> {
    signed(
        state,
        link,
        reqwest::Method::POST,
        "/api/links/end",
        Arc::new(Mutex::new(None)),
    )
    .await?
    .send()
    .await?;
    Ok(())
}

// --- From the other server ---

#[derive(Deserialize)]
struct JoinRequest {
    #[serde(default)]
    protocol: u32,
    server_id: String,
    name: String,
    secret: String,
    fingerprint: String,
    port: u16,
    #[serde(default)]
    version: Option<String>,
}

#[derive(Serialize)]
struct JoinReply {
    status: &'static str,
    code: String,
    server_id: String,
    name: String,
    version: &'static str,
}

fn require_encrypted(tls: bool) -> ApiResult<()> {
    if tls {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "links only work over DJINN's encrypted connection",
        ))
    }
}

fn require_home(device: &Device) -> ApiResult<()> {
    if device.home {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "links only work on the home network or a VPN like Tailscale",
        ))
    }
}

/// Another server asks to link.
async fn join(
    State(state): State<AppState>,
    device: Device,
    tls: Option<axum::Extension<DirectTls>>,
    Json(body): Json<JoinRequest>,
) -> ApiResult<(StatusCode, Json<JoinReply>)> {
    require_encrypted(tls.is_some())?;
    require_home(&device)?;
    if !settings::flag(&state.store, LINKS_JOIN, false).await? {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "that server doesn't take link requests right now. Its admin can turn on Accept link requests under Admin > Linked Servers.",
        ));
    }
    if state
        .limiter
        .allow("link-ask", device.addr, ASK_PER_ADDRESS)
        .is_err()
    {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "too many link requests; try again later",
        ));
    }
    let name: String = body.name.trim().chars().take(60).collect();
    if !valid_id(&body.server_id)
        || name.is_empty()
        || !(32..=128).contains(&body.secret.len())
        || !valid_fingerprint(&body.fingerprint)
        || body.port == 0
        || body.protocol == 0
    {
        return Err(ApiError::bad_request("that isn't a valid link request"));
    }
    let ip = device
        .addr
        .ok_or_else(|| ApiError::bad_request("couldn't tell where the request came from"))?;
    let (own_id, own_fp) = own_identity(&state).await?;
    if body.server_id == own_id {
        return Err(ApiError::bad_request("that's this server"));
    }
    let secret_hash = hash_secret(&body.secret);
    let own_secret = crate::security::random_hex(32)?;
    let address = address_of(ip, body.port);
    let asked = state
        .store
        .add_waiting_link(&NewLink {
            server_id: &body.server_id,
            name: &name,
            address: &address,
            fingerprint: &body.fingerprint.to_ascii_lowercase(),
            own_secret: &own_secret,
            their_secret_hash: &secret_hash,
            version: body.version.as_deref(),
            shared: "[]",
        })
        .await?;
    let status = match asked {
        Asked::Waiting => "waiting",
        Asked::Linked => "linked",
        Asked::Taken => {
            return Err(ApiError::conflict(
                "the other server already has a link with this one, or asked this one to link; end it there first",
            ))
        }
        Asked::Full => {
            return Err(ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "too many link requests are waiting on the other server; ask its admin to answer them first",
            ))
        }
    };
    tracing::info!(server = %body.server_id, %address, "a server asked to link");
    Ok((
        if status == "waiting" {
            StatusCode::ACCEPTED
        } else {
            StatusCode::OK
        },
        Json(JoinReply {
            status,
            code: link_code(
                (&own_id, &own_fp),
                (&body.server_id, &body.fingerprint.to_ascii_lowercase()),
                &secret_hash,
            ),
            server_id: own_id,
            name: crate::go_announce::server_name(&state.store).await?,
            version: env!("DJINN_RELEASE_VERSION"),
        }),
    ))
}

/// A request signed by a server that asked to link or is linked.
pub struct LinkAuth(pub Link);

impl FromRequestParts<AppState> for LinkAuth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        require_encrypted(parts.extensions.get::<DirectTls>().is_some())?;
        let Ok(device) = Device::from_request_parts(parts, state).await;
        require_home(&device)?;
        let unknown = || ApiError::new(StatusCode::UNAUTHORIZED, "unknown link");
        let value = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Link "))
            .ok_or_else(unknown)?;
        let (server_id, secret) = value.split_once(':').ok_or_else(unknown)?;
        // Wrong secrets from one address are limited, counted before
        // checking; a right one doesn't count.
        state
            .limiter
            .begin_key("link", device.addr, LINK_TRIES)
            .map_err(crate::auth::too_many_tries)?;
        let link = state
            .store
            .link_by_server(server_id)
            .await?
            .filter(|link| matches!(link.status.as_str(), "waiting" | "linked"))
            .filter(|link| !link.their_secret_hash.is_empty())
            .ok_or_else(unknown)?;
        if !crate::security::same_secret(
            hash_secret(secret).as_bytes(),
            link.their_secret_hash.as_bytes(),
        ) {
            return Err(unknown());
        }
        state.limiter.key_ok("link", device.addr, LINK_TRIES);
        // It may have moved: reach it where it called from.
        let port = parts
            .headers
            .get(PORT_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u16>().ok())
            .filter(|p| *p != 0);
        let address = device.addr.zip(port).map(|(ip, port)| address_of(ip, port));
        state
            .store
            .link_heard(
                link.id,
                address.as_deref().filter(|_| link.status == "linked"),
            )
            .await?;
        Ok(LinkAuth(link))
    }
}

#[derive(Serialize, Deserialize)]
struct MeAnswer {
    protocol: u32,
    status: String,
    server_id: String,
    name: String,
    version: String,
    /// What this side shares with the asker.
    folders: i64,
    songs: i64,
    /// Changes whenever what's shared does (`link_catalog`).
    #[serde(default)]
    catalog: Option<String>,
    /// The asker may keep copies of this side's music.
    #[serde(default)]
    copies: bool,
    /// How long those copies last once this side can't be reached, in
    /// hours; None for no end.
    #[serde(default)]
    lease_hours: Option<i64>,
}

async fn me(
    State(state): State<AppState>,
    LinkAuth(link): LinkAuth,
) -> ApiResult<(StatusCode, Json<MeAnswer>)> {
    let copies_allowed = link.status == "linked" && link.copies_allowed;
    let (folders, songs, catalog) = if link.status == "linked" {
        let (folders, songs, stamp) = sharing(&state, &link).await?;
        (folders, songs, Some(stamp))
    } else {
        (0, 0, None)
    };
    Ok((
        if link.status == "linked" {
            StatusCode::OK
        } else {
            StatusCode::ACCEPTED
        },
        Json(MeAnswer {
            protocol: PROTOCOL,
            status: link.status,
            server_id: crate::go_announce::server_id(&state.store).await?,
            name: crate::go_announce::server_name(&state.store).await?,
            version: env!("DJINN_RELEASE_VERSION").to_owned(),
            folders,
            songs,
            catalog,
            copies: copies_allowed,
            lease_hours: link.lease_hours,
        }),
    ))
}

#[derive(Serialize, Deserialize)]
struct KeyAnswer {
    secret: String,
}

/// The secret this side signs with, for the side that asked, once linked.
async fn key(LinkAuth(link): LinkAuth) -> ApiResult<Json<KeyAnswer>> {
    if link.status != "linked" {
        return Err(ApiError::conflict("not linked yet"));
    }
    Ok(Json(KeyAnswer {
        secret: link.own_secret,
    }))
}

/// The other side ended the link, or took back its request.
async fn end(State(state): State<AppState>, LinkAuth(link): LinkAuth) -> ApiResult<StatusCode> {
    state.store.remove_link(link.id).await?;
    crate::go::apply_encryption(&state).await?;
    crate::link_catalog::ended(&state, &link.server_id).await;
    tracing::info!(server = %link.server_id, name = %link.name, "the other server ended the link");
    Ok(StatusCode::NO_CONTENT)
}

// --- Check-ins ---

/// A request to the other server, signed and pinned to its certificate.
async fn signed(
    state: &AppState,
    link: &Link,
    method: reqwest::Method,
    path: &str,
    seen: Arc<Mutex<Option<String>>>,
) -> anyhow::Result<reqwest::RequestBuilder> {
    let own_id = crate::go_announce::server_id(&state.store).await?;
    Ok(client(Some(link.fingerprint.clone()), seen)?
        .request(method, format!("{}{path}", link.address))
        .header(
            header::AUTHORIZATION,
            format!("Link {own_id}:{}", link.own_secret),
        )
        .header(PORT_HEADER, own_port().to_string()))
}

/// A signed GET of a song's file: no limit on the whole time, only on
/// waiting for each piece.
pub(crate) async fn signed_download(
    state: &AppState,
    link: &Link,
    path: &str,
) -> anyhow::Result<reqwest::Response> {
    let own_id = crate::go_announce::server_id(&state.store).await?;
    Ok(crate::pinned::client(
        Some(link.fingerprint.clone()),
        Arc::new(Mutex::new(None)),
        None,
        concat!("DJINN-link/", env!("CARGO_PKG_VERSION")),
    )?
    .get(format!("{}{path}", link.address))
    .header(
        header::AUTHORIZATION,
        format!("Link {own_id}:{}", link.own_secret),
    )
    .header(PORT_HEADER, own_port().to_string())
    .send()
    .await?
    .error_for_status()?)
}

/// A signed GET to a linked server, failing on an error answer.
pub(crate) async fn signed_get(
    state: &AppState,
    link: &Link,
    path: &str,
) -> anyhow::Result<reqwest::Response> {
    Ok(signed(
        state,
        link,
        reqwest::Method::GET,
        path,
        Arc::new(Mutex::new(None)),
    )
    .await?
    .send()
    .await?
    .error_for_status()?)
}

/// A signed POST of JSON to a linked server, failing on an error answer.
pub(crate) async fn signed_post<T: Serialize + ?Sized>(
    state: &AppState,
    link: &Link,
    path: &str,
    body: &T,
) -> anyhow::Result<reqwest::Response> {
    Ok(signed(
        state,
        link,
        reqwest::Method::POST,
        path,
        Arc::new(Mutex::new(None)),
    )
    .await?
    .json(body)
    .send()
    .await?
    .error_for_status()?)
}

fn plain_error(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "it didn't answer in time".into()
    } else if e.is_connect() {
        "nothing answered there".into()
    } else {
        e.to_string()
    }
}

/// One look at the other server. Returns how long until the next.
pub async fn check(state: &AppState, link: &Link) -> anyhow::Result<Duration> {
    let seen = Arc::new(Mutex::new(None));
    let sent = signed(
        state,
        link,
        reqwest::Method::GET,
        "/api/links/me",
        Arc::clone(&seen),
    )
    .await?
    .send()
    .await;
    let response = match sent {
        Ok(response) => response,
        Err(e) => {
            let other_certificate = seen
                .lock()
                .ok()
                .and_then(|s| s.clone())
                .is_some_and(|s| s != link.fingerprint);
            let problem = if other_certificate {
                "Something answered at its address with a different certificate. If that server was reinstalled, end the link and link again.".to_owned()
            } else {
                format!("Can't reach it: {}", plain_error(&e))
            };
            state.store.link_problem(link.id, &problem).await?;
            crate::link_catalog::unreachable(state, link).await;
            return Ok(CHECK_AFTER_FAILURE);
        }
    };
    let http = response.status();
    if http == StatusCode::UNAUTHORIZED {
        return unknown_there(state, link).await;
    }
    if http == StatusCode::ACCEPTED {
        // Still waiting for its admin.
        if link.problem.is_some() {
            state.store.link_problem(link.id, "").await?;
        }
        return Ok(CHECK_ASKING);
    }
    if !http.is_success() {
        let problem = their_error(response).await;
        state.store.link_problem(link.id, &problem).await?;
        crate::link_catalog::unreachable(state, link).await;
        return Ok(CHECK_AFTER_FAILURE);
    }
    let answer: MeAnswer = response.json().await?;
    if answer.server_id != link.server_id {
        state
            .store
            .link_problem(link.id, "Another server answered at its address.")
            .await?;
        crate::link_catalog::unreachable(state, link).await;
        return Ok(CHECK_AFTER_FAILURE);
    }
    if link.status == "asking" {
        // Accepted there: fetch the secret it signs with.
        let key: KeyAnswer = signed(state, link, reqwest::Method::GET, "/api/links/key", seen)
            .await?
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if !(32..=128).contains(&key.secret.len()) {
            anyhow::bail!("the other server's key made no sense");
        }
        state
            .store
            .link_accepted(link.id, &hash_secret(&key.secret))
            .await?;
        tracing::info!(server = %link.server_id, "the other server accepted the link");
    }
    let name: String = answer.name.trim().chars().take(60).collect();
    state
        .store
        .link_contact(
            link.id,
            if name.is_empty() { &link.name } else { &name },
            Some(&answer.version),
            answer.folders,
            answer.songs,
        )
        .await?;
    if answer.copies != link.their_copies || answer.lease_hours != link.their_lease_hours {
        state
            .store
            .set_their_copies(link.id, answer.copies, answer.lease_hours)
            .await?;
        if !answer.copies && link.their_copies {
            crate::link_copies::wake(state);
        }
    }
    crate::link_catalog::reached(state, link, answer.catalog.as_deref()).await;
    crate::link_reports::send(state, link).await;
    Ok(CHECK_LINKED)
}

/// The other server answered a signed request with "unknown link".
async fn unknown_there(state: &AppState, link: &Link) -> anyhow::Result<Duration> {
    match link.status.as_str() {
        "asking" => {
            state.store.link_declined(link.id).await?;
            tracing::info!(server = %link.server_id, "the other server declined the link");
            Ok(CHECK_LINKED)
        }
        // Spoken before, so it ended the link there.
        _ if link.last_contact.is_some()
            || link
                .linked_at
                .is_some_and(|at| djinn_store::now_ms() - at > NEVER_FINISHED_MS) =>
        {
            state.store.remove_link(link.id).await?;
            crate::go::apply_encryption(state).await?;
            crate::link_catalog::ended(state, &link.server_id).await;
            tracing::info!(server = %link.server_id, name = %link.name, "the other server ended the link");
            Ok(CHECK_LINKED)
        }
        // Accepted here a moment ago: the other side hasn't fetched the key.
        _ => {
            state
                .store
                .link_problem(link.id, "Waiting for the other server to finish linking.")
                .await?;
            Ok(CHECK_ASKING)
        }
    }
}

/// Checks every link in turn, for as long as DJINN runs.
pub fn start(state: AppState, port: u16) {
    let _ = PORT.set(port);
    tokio::spawn(async move {
        if let Err(e) = state.store.forget_link_catalogs().await {
            tracing::warn!(error = %e, "couldn't reset the linked servers' catalogs");
        }
        let mut due: HashMap<i64, Instant> = HashMap::new();
        let mut shutdown = state.shutdown.subscribe();
        loop {
            let links = match state.store.links().await {
                Ok(links) => links,
                Err(e) => {
                    tracing::warn!(error = %e, "couldn't read the linked servers");
                    Vec::new()
                }
            };
            due.retain(|id, _| links.iter().any(|l| l.id == *id));
            let now = Instant::now();
            for link in links
                .iter()
                .filter(|l| matches!(l.status.as_str(), "asking" | "linked"))
            {
                if due.get(&link.id).is_some_and(|at| *at > now) {
                    continue;
                }
                let wait = match check(&state, link).await {
                    Ok(wait) => wait,
                    Err(e) => {
                        tracing::debug!(server = %link.server_id, error = %e, "link check failed");
                        let _ = state.store.link_problem(link.id, &e.to_string()).await;
                        crate::link_catalog::unreachable(&state, link).await;
                        CHECK_AFTER_FAILURE
                    }
                };
                due.insert(link.id, Instant::now() + wait);
            }
            tokio::select! {
                () = WAKE.notified() => due.clear(),
                () = tokio::time::sleep(CHECK_ASKING) => {}
                _ = shutdown.changed() => return,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_work_out_the_same_code_and_a_go_between_changes_it() {
        let a = ("aaaaaaaa11", "fa");
        let b = ("bbbbbbbb22", "fb");
        let code = link_code(a, b, "hash");
        assert_eq!(code, link_code(b, a, "hash"));
        assert_eq!(code.len(), 9);
        assert_ne!(
            code,
            link_code(a, ("bbbbbbbb22", "fm"), "hash"),
            "another certificate"
        );
        assert_ne!(code, link_code(a, b, "other"), "another secret");
    }

    async fn serve(state: &AppState) -> u16 {
        crate::go::apply_encryption(state).await.unwrap();
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = tcp.local_addr().unwrap().port();
        let listener = crate::tls::listen(tcp, Arc::clone(&state.go.encryption)).unwrap();
        let app = crate::app(state.clone());
        tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<crate::tls::Peer>(),
            )
            .await
        });
        port
    }

    async fn admin(state: &AppState, name: &str) -> String {
        use argon2::password_hash::PasswordHasher;
        let hash = argon2::Argon2::default()
            .hash_password(b"long enough password")
            .unwrap()
            .to_string();
        let user = state
            .store
            .create_user(name, &hash, djinn_store::Role::Admin)
            .await
            .unwrap();
        let token = format!("token-{name}");
        state
            .store
            .create_session(
                user.id,
                &Sha256::digest(token.as_bytes()),
                djinn_store::now_ms() + 60_000,
            )
            .await
            .unwrap();
        token
    }

    fn api(port: u16) -> reqwest::Client {
        let _ = port;
        crate::pinned::client(
            None,
            Arc::new(Mutex::new(None)),
            Some(Duration::from_secs(10)),
            "test",
        )
        .unwrap()
    }

    /// Two real servers over their encrypted ports: one asks, the other
    /// accepts, both check in, then one ends it and the other follows.
    #[tokio::test]
    async fn two_servers_link_check_in_and_end_it_on_both_sides() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let a = AppState::for_tests().await;
        // Its own folder, so its own certificate (kept beside the art).
        let b_dir = std::env::temp_dir().join(format!("djinn-test-link-b-{}", std::process::id()));
        let b = AppState::for_tests_with(
            djinn_store::Store::open_in_memory().await.unwrap(),
            b_dir.join("art"),
        )
        .await;
        let a_port = serve(&a).await;
        let b_port = serve(&b).await;
        let _ = PORT.set(a_port);
        let a_token = admin(&a, "ada").await;
        let b_token = admin(&b, "bea").await;

        // B doesn't take requests yet.
        let ask = |token: String| {
            api(a_port)
                .post(format!("https://127.0.0.1:{a_port}/api/links"))
                .header("cookie", format!("djinn_session={token}"))
                .json(&serde_json::json!({
                    "address": format!("127.0.0.1:{b_port}"),
                    "password": "long enough password",
                }))
                .send()
        };
        let refused = ask(a_token.clone()).await.unwrap();
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        assert!(their_error(refused).await.contains("Accept link requests"));

        settings::set_flag(&b.store, LINKS_JOIN, true)
            .await
            .unwrap();
        let asked = ask(a_token.clone()).await.unwrap();
        assert_eq!(
            asked.status(),
            StatusCode::CREATED,
            "{:?}",
            asked.text().await
        );
        let on_a = a.store.links().await.unwrap();
        let on_b = b.store.links().await.unwrap();
        assert_eq!(
            (on_a[0].status.as_str(), on_b[0].status.as_str()),
            ("asking", "waiting")
        );
        assert_eq!(on_a[0].fingerprint, b.go.encryption.fingerprint().unwrap());
        assert_eq!(on_b[0].fingerprint, a.go.encryption.fingerprint().unwrap());
        // Both screens show the same code.
        let a_id = crate::go_announce::server_id(&a.store).await.unwrap();
        let b_id = crate::go_announce::server_id(&b.store).await.unwrap();
        let a_own = (a_id.clone(), a.go.encryption.fingerprint().unwrap());
        let b_own = (b_id.clone(), b.go.encryption.fingerprint().unwrap());
        let code_a = listed(on_a[0].clone(), Some(&a_own)).code.unwrap();
        let code_b = listed(on_b[0].clone(), Some(&b_own)).code.unwrap();
        assert_eq!(code_a, code_b);
        // Asking again gives both sides the new secret and a new code.
        assert_eq!(
            ask(a_token.clone()).await.unwrap().status(),
            StatusCode::CREATED
        );
        let on_a = a.store.links().await.unwrap();
        let on_b = b.store.links().await.unwrap();
        assert_eq!((on_a.len(), on_b.len()), (1, 1));
        let again = listed(on_a[0].clone(), Some(&a_own)).code.unwrap();
        assert_ne!(again, code_a);
        assert_eq!(again, listed(on_b[0].clone(), Some(&b_own)).code.unwrap());

        // Waiting: A's check sees no answer yet.
        assert_eq!(check(&a, &on_a[0]).await.unwrap(), CHECK_ASKING);

        // B accepts, sharing nothing yet; A fetches the key.
        let accepted = api(b_port)
            .post(format!(
                "https://127.0.0.1:{b_port}/api/links/{}/accept",
                on_b[0].id
            ))
            .header("cookie", format!("djinn_session={b_token}"))
            .json(&serde_json::json!({ "password": "long enough password" }))
            .send()
            .await
            .unwrap();
        assert_eq!(accepted.status(), StatusCode::NO_CONTENT);
        // B checks first: A doesn't know B's key yet, so B waits.
        let b_link = b.store.links().await.unwrap().remove(0);
        assert_eq!(check(&b, &b_link).await.unwrap(), CHECK_ASKING);
        assert!(
            b.store.has_links().await.unwrap(),
            "not taken for an ended link"
        );
        let a_link = a.store.links().await.unwrap().remove(0);
        assert_eq!(check(&a, &a_link).await.unwrap(), CHECK_LINKED);
        let a_link = a.store.links().await.unwrap().remove(0);
        assert_eq!(a_link.status, "linked");
        assert!(a_link.last_contact.is_some());
        let b_link = b.store.links().await.unwrap().remove(0);
        assert_eq!(check(&b, &b_link).await.unwrap(), CHECK_LINKED);
        let b_link = b.store.links().await.unwrap().remove(0);
        assert!(b_link.last_contact.is_some() && b_link.last_heard.is_some());
        assert!(listed(b_link.clone(), None).reachable);

        // A wrong secret is an unknown link.
        let mut forged = a_link.clone();
        forged.own_secret = "0".repeat(64);
        let answer = signed(
            &a,
            &forged,
            reqwest::Method::GET,
            "/api/links/me",
            Arc::new(Mutex::new(None)),
        )
        .await
        .unwrap()
        .send()
        .await
        .unwrap();
        assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);

        // Another certificate at B's address is refused.
        let mut moved = a_link.clone();
        moved.fingerprint = "0".repeat(64);
        assert_eq!(check(&a, &moved).await.unwrap(), CHECK_AFTER_FAILURE);
        let problem = a
            .store
            .link(a_link.id)
            .await
            .unwrap()
            .unwrap()
            .problem
            .unwrap();
        assert!(problem.contains("different certificate"), "{problem}");

        // B ends it while A is listening: A's row goes at once.
        tell_ended(&b, &b_link).await.unwrap();
        assert!(!a.store.has_links().await.unwrap());
        // B's own row, if B were away: its next check finds the link gone.
        assert_eq!(check(&b, &b_link).await.unwrap(), CHECK_LINKED);
        assert!(!b.store.has_links().await.unwrap());
        let _ = std::fs::remove_dir_all(&b_dir);
    }

    /// Waits for a catalog fetch that a check-in started.
    async fn fetched(state: &AppState, id: i64, before: &str) {
        for _ in 0..200 {
            let link = state.store.link(id).await.unwrap().unwrap();
            if link.catalog != before && !link.catalog.is_empty() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the catalog was never fetched");
    }

    /// Two real servers, linked: what one shares shows in the other's
    /// library, covers come when wanted, its own copies stay hidden, and
    /// the songs hide when sharing stops, the server is away or the link
    /// ends.
    #[tokio::test]
    async fn shared_music_shows_on_the_other_server() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let a_dir = std::env::temp_dir().join(format!("djinn-test-cat-a-{}", std::process::id()));
        let b_dir = std::env::temp_dir().join(format!("djinn-test-cat-b-{}", std::process::id()));
        let a = AppState::for_tests_with(
            djinn_store::Store::open_in_memory().await.unwrap(),
            a_dir.join("art"),
        )
        .await;
        let b = AppState::for_tests_with(
            djinn_store::Store::open_in_memory().await.unwrap(),
            b_dir.join("art"),
        )
        .await;
        let a_port = serve(&a).await;
        let b_port = serve(&b).await;
        let (a_id, a_fp) = own_identity(&a).await.unwrap();
        let (b_id, b_fp) = own_identity(&b).await.unwrap();
        let _ = admin(&b, "bea").await;
        let b_music = b_dir.join("music");
        let shared_b = serde_json::to_string(&[b_music.to_string_lossy()]).unwrap();
        let in_b = |name: &str| {
            b_music
                .join("Kitchen Band")
                .join("First")
                .join(name)
                .to_string_lossy()
                .into_owned()
        };
        std::fs::create_dir_all(b_music.join("Kitchen Band").join("First")).unwrap();
        let sound = b"fLaC pretend sound".repeat(5000);
        std::fs::write(in_b("01.flac"), &sound).unwrap();

        // B's library: a song only B has, and one A has too.
        std::fs::create_dir_all(b_dir.join("art")).unwrap();
        let cover =
            djinn_library::art::store(&b_dir.join("art"), b"\x89PNG\r\n\x1a\nnot really").unwrap();
        crate::folders::add_root_for_tests(&b, &b_music).await;
        let song = |path: &str, title: &str| djinn_store::ScannedTrack {
            path: path.into(),
            size: 10,
            mtime: 1,
            title: title.into(),
            artist: Some("Kitchen Band".into()),
            album: Some("First".into()),
            duration_ms: Some(200_000),
            ..Default::default()
        };
        let mut only_b = song(&in_b("01.flac"), "Only Here");
        only_b.folder_art = Some(cover.clone());
        b.store
            .save_scanned(&[only_b, song(&in_b("02.flac"), "Both")])
            .await
            .unwrap();
        a.store
            .save_scanned(&[song("/music/a/02.flac", "Both")])
            .await
            .unwrap();
        // B's song has lyrics and has been analyzed.
        let b_only_id = b
            .store
            .known_files()
            .await
            .unwrap()
            .into_iter()
            .find(|k| k.path.ends_with("01.flac"))
            .unwrap()
            .id;
        b.store
            .save_edited_lyrics(b_only_id, None, Some("la la kitchen"))
            .await
            .unwrap();
        b.store
            .save_analysis(
                b_only_id,
                7,
                3,
                None,
                Some((&[0.5_f32; 37], 120.0)),
                Some(&[1, 2, 3]),
            )
            .await
            .unwrap();

        // Linked, B sharing its folder.
        let (sa, sb) = ("a".repeat(64), "b".repeat(64));
        a.store
            .add_asking_link(&NewLink {
                server_id: &b_id,
                name: "B",
                address: &format!("https://127.0.0.1:{b_port}"),
                fingerprint: &b_fp,
                own_secret: &sa,
                their_secret_hash: "",
                version: None,
                shared: "[]",
            })
            .await
            .unwrap();
        let a_link = a.store.links().await.unwrap().remove(0);
        a.store
            .link_accepted(a_link.id, &hash_secret(&sb))
            .await
            .unwrap();
        b.store
            .add_waiting_link(&NewLink {
                server_id: &a_id,
                name: "A",
                address: &format!("https://127.0.0.1:{a_port}"),
                fingerprint: &a_fp,
                own_secret: &sb,
                their_secret_hash: &hash_secret(&sa),
                version: None,
                shared: "[]",
            })
            .await
            .unwrap();
        let b_link = b.store.links().await.unwrap().remove(0);
        assert!(b.store.accept_link(b_link.id, 1, &shared_b).await.unwrap());

        // A's check-in sees B's catalog and fetches it.
        let a_link = a.store.links().await.unwrap().remove(0);
        assert_eq!(check(&a, &a_link).await.unwrap(), CHECK_LINKED);
        fetched(&a, a_link.id, "").await;
        let counts = a.store.linked_counts().await.unwrap();
        assert_eq!(
            (counts[0].shown, counts[0].same),
            (1, 1),
            "A's own copy wins"
        );
        let kept = a.store.linked_kept(&b_id).await.unwrap();
        for k in &kept {
            assert_eq!(a.store.track_path(k.track_id).await.unwrap(), None);
        }
        // Its lyrics and sound analysis came along.
        let theirs_id = kept.iter().find(|k| k.hidden.is_empty()).unwrap().track_id;
        let words = a.store.lyrics(theirs_id).await.unwrap().unwrap();
        assert_eq!(words.plain.as_deref(), Some("la la kitchen"));
        let analyzed = a.store.sound_rows(7).await.unwrap();
        assert_eq!(
            analyzed
                .iter()
                .map(|r| (r.track_id, r.features.len()))
                .collect::<Vec<_>>(),
            vec![(theirs_id, 37)]
        );

        // A listener's report on it goes to B, without their name.
        let _ = admin(&a, "ada").await;
        assert!(!a
            .store
            .report_song(theirs_id, 1, "wrong_cover", None)
            .await
            .unwrap());
        assert!(a
            .store
            .queue_link_report(theirs_id, 1, "wrong_cover", Some("upside down"))
            .await
            .unwrap());
        let a_link = a.store.links().await.unwrap().remove(0);
        crate::link_reports::send(&a, &a_link).await;
        assert!(a
            .store
            .link_reports_to_send(&b_id)
            .await
            .unwrap()
            .is_empty());
        let reports = b
            .store
            .problems(djinn_store::ProblemKind::Reported, 0, 10)
            .await
            .unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].track_id, Some(b_only_id));
        assert_eq!(reports[0].detail, "wrong_cover\u{1f}[A] upside down");
        // B sees nothing of A's: A shares nothing, and A's linked songs
        // are never passed on.
        let b_link = b.store.links().await.unwrap().remove(0);
        check(&b, &b_link).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(b.store.linked_counts().await.unwrap().is_empty());

        // The cover comes from B the first time it's wanted; a picture B
        // doesn't share doesn't.
        assert!(djinn_library::art::path(&a_dir.join("art"), &cover).is_none());
        assert!(crate::link_catalog::fetch_art(&a, &cover).await);
        assert!(djinn_library::art::path(&a_dir.join("art"), &cover).is_some());
        assert!(!crate::link_catalog::fetch_art(&a, &"0".repeat(32)).await);

        // A fetches the song to play it, whole; B sends only what it shares.
        let theirs = kept.iter().find(|k| k.hidden.is_empty()).unwrap();
        let (path, size, server) = crate::link_files::fetch(&a, theirs.track_id).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), sound);
        assert_eq!((size, server.as_str()), (sound.len() as u64, b_id.as_str()));
        assert!(path.starts_with(a_dir.join("linked-files")));
        let own = b.store.known_files().await.unwrap();
        let not_shared = own.iter().map(|k| k.id).max().unwrap() + 100;
        let a_link = a.store.links().await.unwrap().remove(0);
        assert!(
            signed_download(&a, &a_link, &format!("/api/links/song/{not_shared}"))
                .await
                .is_err()
        );

        // Away: hidden; back: shown.
        let mut away = a.store.links().await.unwrap().remove(0);
        away.last_contact = Some(0);
        crate::link_catalog::unreachable(&a, &away).await;
        assert_eq!(a.store.linked_counts().await.unwrap()[0].away, 1);
        let a_link = a.store.links().await.unwrap().remove(0);
        check(&a, &a_link).await.unwrap();
        assert_eq!(a.store.linked_counts().await.unwrap()[0].shown, 1);

        // B lets A keep copies; A keeps songs as they play.
        b.store
            .set_link_copies(b_link.id, true, Some(24))
            .await
            .unwrap();
        let a_link = a.store.links().await.unwrap().remove(0);
        check(&a, &a_link).await.unwrap();
        let a_link = a.store.links().await.unwrap().remove(0);
        assert!(a_link.their_copies);
        assert_eq!(a_link.their_lease_hours, Some(24));
        a.store.set_link_keep(a_link.id, "played").await.unwrap();
        let copies = a_dir.join("copies");
        std::fs::create_dir_all(copies.join("K")).unwrap();
        std::fs::write(copies.join("K").join("mine.txt"), b"hand made").unwrap();
        a.store
            .set_setting(
                crate::link_copies::COPIES_SETTING,
                &serde_json::json!({ "folder": copies.to_string_lossy() }).to_string(),
            )
            .await
            .unwrap();
        crate::link_copies::keep_played(&a, theirs.track_id, &path).await;
        let kept_copy = copies
            .join("K")
            .join("Kitchen Band")
            .join("First")
            .join("Only Here.flac");
        assert_eq!(std::fs::read(&kept_copy).unwrap(), sound);
        assert_eq!(a.link_files.ready(theirs.track_id), Some(kept_copy.clone()));
        // The copy keeps the song while B is away.
        let mut away = a.store.links().await.unwrap().remove(0);
        away.last_contact = Some(0);
        crate::link_catalog::unreachable(&a, &away).await;
        let counts = a.store.linked_counts().await.unwrap();
        assert_eq!((counts[0].shown, counts[0].away, counts[0].kept), (1, 0, 1));

        // B stops sharing: gone at A's next check-in.
        b.store.set_link_shared(b_link.id, "[]").await.unwrap();
        let a_link = a.store.links().await.unwrap().remove(0);
        let before = a_link.catalog.clone();
        check(&a, &a_link).await.unwrap();
        fetched(&a, a_link.id, &before).await;
        let counts = a.store.linked_counts().await.unwrap();
        assert_eq!((counts[0].shown, counts[0].gone), (0, 2));
        // A song no longer shared: its copy goes, nothing else does.
        crate::link_copies::round(&a).await.unwrap();
        assert!(!kept_copy.exists());
        assert!(!copies.join("K").join("Kitchen Band").exists());
        assert!(copies.join("K").join("mine.txt").exists());
        assert!(a.link_files.ready(theirs.track_id).is_none());

        // Shared again, then the link ends.
        b.store.set_link_shared(b_link.id, &shared_b).await.unwrap();
        let a_link = a.store.links().await.unwrap().remove(0);
        let before = a_link.catalog.clone();
        check(&a, &a_link).await.unwrap();
        fetched(&a, a_link.id, &before).await;
        assert_eq!(a.store.linked_counts().await.unwrap()[0].shown, 1);
        // (Tests share one port setting, so B noted A at another port.)
        b.store
            .link_heard(b_link.id, Some(&format!("https://127.0.0.1:{a_port}")))
            .await
            .unwrap();
        let b_link = b.store.links().await.unwrap().remove(0);
        tell_ended(&b, &b_link).await.unwrap();
        let counts = a.store.linked_counts().await.unwrap();
        assert_eq!((counts[0].shown, counts[0].gone), (0, 2));
        let _ = std::fs::remove_dir_all(&a_dir);
        let _ = std::fs::remove_dir_all(&b_dir);
    }

    #[tokio::test]
    async fn a_declined_request_shows_as_declined() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let a = AppState::for_tests().await;
        // Its own folder, so its own certificate (kept beside the art).
        let b_dir = std::env::temp_dir().join(format!("djinn-test-link-c-{}", std::process::id()));
        let b = AppState::for_tests_with(
            djinn_store::Store::open_in_memory().await.unwrap(),
            b_dir.join("art"),
        )
        .await;
        let b_port = serve(&b).await;
        crate::go::apply_encryption(&a).await.unwrap();
        settings::set_flag(&b.store, LINKS_JOIN, true)
            .await
            .unwrap();
        let (own_id, own_fp) = own_identity(&a).await.unwrap();
        let secret = crate::security::random_hex(32).unwrap();
        let seen = Arc::new(Mutex::new(None));
        let answer = client(None, Arc::clone(&seen))
            .unwrap()
            .post(format!("https://127.0.0.1:{b_port}/api/links/join"))
            .json(&JoinBody {
                protocol: PROTOCOL,
                server_id: &own_id,
                name: "A",
                secret: &secret,
                fingerprint: &own_fp,
                port: 1,
                version: "test",
            })
            .send()
            .await
            .unwrap();
        assert_eq!(answer.status(), StatusCode::ACCEPTED);
        let answer: JoinAnswer = answer.json().await.unwrap();
        let fingerprint = seen.lock().unwrap().clone().unwrap();
        a.store
            .add_asking_link(&NewLink {
                server_id: &answer.server_id,
                name: &answer.name,
                address: &format!("https://127.0.0.1:{b_port}"),
                fingerprint: &fingerprint,
                own_secret: &secret,
                their_secret_hash: "",
                version: None,
                shared: "[]",
            })
            .await
            .unwrap();
        let waiting = b.store.links().await.unwrap().remove(0);
        b.store.remove_link(waiting.id).await.unwrap();
        let asking = a.store.links().await.unwrap().remove(0);
        check(&a, &asking).await.unwrap();
        assert_eq!(a.store.links().await.unwrap()[0].status, "declined");
        let _ = std::fs::remove_dir_all(&b_dir);
    }
}
