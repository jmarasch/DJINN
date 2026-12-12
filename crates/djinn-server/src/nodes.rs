//! Main's side of nodes: other DJINN boxes that play a room on their own
//! speakers, taking everything from here.
//!
//! Pairing: with joining switched on (`nodes_join`), a node connects over an
//! encrypted connection, notes this server's certificate, and asks to join
//! with a long random secret that only it knows; Main keeps only its hash.
//! Both screens show the same short code for the request, so the admin can
//! tell it's the right box, and the admin accepts with their password. From
//! then on the node signs every request with its secret (`Authorization:
//! Node <id>:<secret>`). Kicking deletes the node, so its next request is
//! refused as unknown, which is the node's cue to wipe its cache.

use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{header, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use djinn_store::{JoinRequest, Joined, Node, NodeAudio};

use crate::jukebox::EqualizerSettings;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::auth::{AdminUser, CurrentSession};
use crate::client::{ClientIp, DirectTls};
use crate::error::{ApiError, ApiResult};
use crate::settings;
use crate::state::AppState;

/// Setting key: nodes may ask to join. Off unless "1".
pub const NODES_JOIN: &str = "nodes_join";
/// Join requests one address may send per limiter window.
const JOINS_PER_ADDRESS: usize = 10;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/nodes/join", post(join))
        .route("/nodes/me", get(me))
        .route("/nodes/me/audio", put(put_my_audio))
        .route("/nodes/me/devices", post(put_my_devices))
        .route("/nodes/me/room", put(put_my_room))
        .route("/nodes/me/screen", put(put_my_screen))
        .route("/rooms/{id}/screen", get(room_screen).put(put_room_screen))
        .route("/nodes/song/{id}", get(song))
        .route("/nodes/milkdrop", get(milkdrop_list))
        .route("/nodes/milkdrop/{name}", get(milkdrop_text))
        .route("/nodes/milkdrop-textures", get(milkdrop_textures))
        .route("/nodes/milkdrop-textures/{name}", get(milkdrop_texture))
        .route("/nodes/{id}/audio", put(put_audio))
        .route("/nodes/{id}/screen", get(screen_of))
        .route("/nodes/{id}/manage", post(manage_link))
        .route("/nodes/me/build", get(crate::node_builds::serve))
        .route("/nodes/me/manage-check", post(manage_check))
        .route("/nodes/clock", get(crate::node_audio::clock))
        .route("/nodes/stream", get(crate::node_audio::stream))
        .route("/nodes", get(list))
        .route("/nodes/settings", put(put_settings))
        .route("/nodes/{id}/accept", post(accept))
        .route("/nodes/{id}", axum::routing::patch(update).delete(remove))
}

/// Every address accepted nodes have said they have, or seem to check in
/// from: where a node's own page may be opened, to frame Main's screen pages.
pub async fn node_addresses(state: &AppState) -> Vec<std::net::IpAddr> {
    let Ok(nodes) = state.store.nodes().await else {
        return Vec::new();
    };
    let mut out: Vec<std::net::IpAddr> = nodes
        .iter()
        .filter(|node| node.status == "approved")
        .flat_map(|node| {
            node.addresses
                .lines()
                .chain(node.address.as_deref())
                .filter_map(|a| a.trim().parse().ok())
                .collect::<Vec<_>>()
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// SHA-256 of a secret, hex.
pub fn hash_secret(secret: &str) -> String {
    crate::security::hex(&Sha256::digest(secret.as_bytes()))
}

/// The code both screens show for a request: from the node's id and its
/// secret's hash, so the node works it out the same way.
pub fn pairing_code(node_id: &str, secret_hash: &str) -> String {
    let digest = crate::security::hex(&Sha256::digest(
        format!("djinn-node:{node_id}:{secret_hash}").as_bytes(),
    ));
    format!(
        "{}-{}",
        digest[..4].to_uppercase(),
        digest[4..8].to_uppercase()
    )
}

/// Compares two strings in time that doesn't depend on where they differ.
fn same(a: &str, b: &str) -> bool {
    crate::security::same_secret(a.as_bytes(), b.as_bytes())
}

/// Node traffic only goes over the encrypted connection.
fn require_encrypted(parts_tls: bool) -> ApiResult<()> {
    if parts_tls {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::UPGRADE_REQUIRED,
            "nodes connect over an encrypted connection",
        ))
    }
}

/// Encryption must be on while nodes can join or have joined.
pub async fn wants_encryption(state: &AppState) -> anyhow::Result<bool> {
    Ok(settings::flag(&state.store, NODES_JOIN, false).await? || state.store.has_nodes().await?)
}

fn valid_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

#[derive(Deserialize)]
struct JoinBody {
    node_id: String,
    name: String,
    secret: String,
    version: Option<String>,
    platform: Option<String>,
}

#[derive(Serialize)]
struct JoinAnswer {
    /// "pending" or "approved".
    status: &'static str,
    code: String,
    server_name: String,
    server_id: String,
}

async fn join(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    tls: Option<axum::Extension<DirectTls>>,
    Json(body): Json<JoinBody>,
) -> ApiResult<(StatusCode, Json<JoinAnswer>)> {
    require_encrypted(tls.is_some())?;
    if !settings::flag(&state.store, NODES_JOIN, false).await? {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "joining is turned off on this server. An admin can turn it on under Admin > Nodes.",
        ));
    }
    if state
        .limiter
        .allow("node-join", ip, JOINS_PER_ADDRESS)
        .is_err()
    {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "too many join requests; try again later",
        ));
    }
    let name = body.name.trim();
    if !valid_id(&body.node_id)
        || name.is_empty()
        || name.chars().count() > 60
        || !(32..=128).contains(&body.secret.len())
    {
        return Err(ApiError::bad_request("that isn't a valid join request"));
    }
    let secret_hash = hash_secret(&body.secret);
    let address = ip.map(|ip| ip.to_string());
    let joined = state
        .store
        .request_node_join(&JoinRequest {
            node_id: &body.node_id,
            name,
            secret_hash: &secret_hash,
            address: address.as_deref(),
            version: body.version.as_deref(),
            platform: body.platform.as_deref(),
        })
        .await?;
    let status = match joined {
        Joined::Pending => "pending",
        Joined::Approved => "approved",
        Joined::Taken => return Err(ApiError::conflict("that node id belongs to another node")),
        Joined::Full => {
            return Err(ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "too many nodes are waiting to join; ask the admin to answer them first",
            ))
        }
    };
    // Turning joining on already started encryption; a node joining keeps it.
    crate::go::apply_encryption(&state).await?;
    Ok((
        if status == "pending" {
            StatusCode::ACCEPTED
        } else {
            StatusCode::OK
        },
        Json(JoinAnswer {
            status,
            code: pairing_code(&body.node_id, &secret_hash),
            server_name: crate::go_announce::server_name(&state.store).await?,
            server_id: crate::go_announce::server_id(&state.store).await?,
        }),
    ))
}

/// A request signed by a node that has joined (or is waiting to).
pub struct NodeAuth(pub Node);

impl FromRequestParts<AppState> for NodeAuth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        require_encrypted(parts.extensions.get::<DirectTls>().is_some())?;
        let unknown = || ApiError::new(StatusCode::UNAUTHORIZED, "unknown node");
        let value = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Node "))
            .ok_or_else(unknown)?;
        let (node_id, secret) = value.split_once(':').ok_or_else(unknown)?;
        // Wrong secrets from one address are limited, counted before
        // checking; a right one doesn't count.
        let ip = crate::security::peer(&parts.extensions);
        state
            .limiter
            .begin_key("node", ip, NODE_TRIES)
            .map_err(crate::auth::too_many_tries)?;
        let node = state
            .store
            .node_by_node_id(node_id)
            .await?
            .ok_or_else(unknown)?;
        if !same(&hash_secret(secret), &node.secret_hash) {
            return Err(unknown());
        }
        state.limiter.key_ok("node", ip, NODE_TRIES);
        Ok(NodeAuth(node))
    }
}

/// Wrong node secrets allowed from one address in the limiter's window (a
/// kicked node asks a few times before it notices).
const NODE_TRIES: usize = 30;

/// How many speakers a node may play to at once, the first included.
pub const MAX_NODE_OUTPUTS: usize = 6;

/// One more speaker on a node: its own device, delay and volume trim.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutputSettings {
    /// Device id; None for the system default.
    pub device: Option<String>,
    pub delay_ms: i64,
    /// Volume trim, 0 to 1.
    pub trim: f64,
}

/// A node's speaker settings as pages and nodes see them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioSettings {
    /// Device id; None for the system default.
    pub device: Option<String>,
    pub delay_ms: i64,
    /// Volume trim, 0 to 1.
    pub trim: f64,
    /// The node's other speakers, beyond the first (`device`, `delay_ms` and
    /// `trim`); each plays everything in step with its own delay and trim.
    #[serde(default)]
    pub outputs: Vec<OutputSettings>,
    pub equalizer: EqualizerSettings,
    /// "stop" or "cached".
    pub offline: String,
    /// Plays straight through instead of correcting itself against Main.
    #[serde(default)]
    pub free_run: bool,
    /// Its own choice of what a screen plugged into it shows: "status",
    /// "off", or pages from `SCREEN_PAGES` to try in order, joined by
    /// commas. Empty to follow its room's display setting (`ROOM_SCREEN`).
    #[serde(default)]
    pub screen: String,
    /// Its own visualizers instead of the house's (Admin > Visualizers);
    /// None to follow the house.
    #[serde(default)]
    pub visual: Option<crate::visuals::Visuals>,
    /// Songs, playing and coming up, it keeps copies of (1 to 50).
    #[serde(default = "default_cache_ahead")]
    pub cache_ahead: i64,
}

fn default_cache_ahead() -> i64 {
    12
}

/// Pages a node's screen can show, tried in the order its setting gives:
/// timed lyrics while the song has them, the visualizer while the node's
/// speaker is playing (`visual_lyrics`: with the song's timed lyrics in a
/// box on the left, when it has them), and Main's TV page.
const SCREEN_PAGES: &[&str] = &["lyrics", "visual", "visual_lyrics", "tv"];

/// Setting (per room, `room_key`): what the room's screens show unless a
/// node has its own choice. The TV page when unset.
pub const ROOM_SCREEN: &str = "screen";
/// What a room's screens show when it hasn't said.
const DEFAULT_SCREEN: &str = "tv";

/// What `room`'s screens show by default.
async fn room_default_screen(state: &AppState, room: i64) -> ApiResult<String> {
    Ok(state
        .store
        .get_setting(&crate::jukebox::room_key(room, ROOM_SCREEN))
        .await?
        .filter(|s| !s.is_empty() && valid_screen(s))
        .unwrap_or_else(|| DEFAULT_SCREEN.to_owned()))
}

/// What a node's screen shows: its own choice, else its room's.
async fn shown_screen(state: &AppState, node: &Node) -> ApiResult<String> {
    if node.screen.is_empty() {
        room_default_screen(state, node.room_id).await
    } else {
        Ok(node.screen.clone())
    }
}

/// The pages a screen setting tries, in order; None for the node's own page
/// ("status") or a blank screen ("off").
fn screen_order(screen: &str) -> Option<Vec<&str>> {
    if matches!(screen, "status" | "off") {
        return None;
    }
    Some(screen.split(',').map(str::trim).collect())
}

/// A screen setting that names pages it can show (empty, following the
/// room, is checked apart: only a node can follow).
fn valid_screen(screen: &str) -> bool {
    let Some(order) = screen_order(screen) else {
        return true;
    };
    !order.is_empty()
        && order.iter().all(|page| SCREEN_PAGES.contains(page))
        && order
            .iter()
            .enumerate()
            .all(|(i, page)| !order[..i].contains(page))
}

impl AudioSettings {
    fn of(node: &Node) -> AudioSettings {
        AudioSettings {
            device: node.device.clone(),
            delay_ms: node.delay_ms,
            trim: node.trim,
            outputs: serde_json::from_str(&node.extra_outputs).unwrap_or_default(),
            equalizer: node
                .equalizer
                .as_deref()
                .and_then(|e| serde_json::from_str(e).ok())
                .unwrap_or_default(),
            offline: node.offline.clone(),
            free_run: node.free_run,
            screen: node.screen.clone(),
            visual: Some(node.visual.as_str())
                .filter(|v| !v.is_empty())
                .and_then(|v| serde_json::from_str(v).ok()),
            cache_ahead: node.cache_ahead,
        }
    }
}

async fn save_audio(state: &AppState, id: i64, audio: &AudioSettings) -> ApiResult<()> {
    if !audio.equalizer.valid()
        || !(0..=2000).contains(&audio.delay_ms)
        || !(0.0..=1.0).contains(&audio.trim)
    {
        return Err(ApiError::bad_request(
            "those speaker settings are out of range",
        ));
    }
    if audio.outputs.len() >= MAX_NODE_OUTPUTS
        || audio
            .outputs
            .iter()
            .any(|o| !(0..=2000).contains(&o.delay_ms) || !(0.0..=1.0).contains(&o.trim))
    {
        return Err(ApiError::bad_request(
            "those speaker settings are out of range",
        ));
    }
    if let Some(visual) = &audio.visual {
        visual.check()?;
        crate::milkdrop::install_styles(state, &visual.styles).await?;
    }
    if !audio.screen.is_empty() && !valid_screen(&audio.screen) {
        return Err(ApiError::bad_request(
            "that's not something a screen can show",
        ));
    }
    if !matches!(audio.offline.as_str(), "stop" | "cached") {
        return Err(ApiError::bad_request("offline must be stop or cached"));
    }
    let equalizer = serde_json::to_string(&audio.equalizer)?;
    let visual = match &audio.visual {
        Some(visual) => serde_json::to_string(visual)?,
        None => String::new(),
    };
    let device = audio.device.as_deref().filter(|d| !d.is_empty());
    let extra_outputs = if audio.outputs.is_empty() {
        String::new()
    } else {
        serde_json::to_string(&audio.outputs)?
    };
    state
        .store
        .set_node_audio(
            id,
            &NodeAudio {
                device,
                delay_ms: audio.delay_ms,
                trim: audio.trim,
                equalizer: Some(&equalizer),
                offline: &audio.offline,
                free_run: audio.free_run,
                screen: &audio.screen,
                visual: &visual,
                cache_ahead: audio.cache_ahead,
                extra_outputs: &extra_outputs,
            },
        )
        .await?;
    Ok(())
}

/// A song coming up, for the node to cache.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Upcoming {
    pub id: i64,
    /// The file's extension, so the cached copy decodes the same.
    pub ext: String,
}

/// Songs playing and coming up in Main's room, in order, at most `limit`.
/// Past the requests, the auto mix only plans a few songs ahead, so a big
/// limit only fills up while people have asked for plenty.
async fn upcoming(state: &AppState, room: i64, limit: usize) -> ApiResult<Vec<Upcoming>> {
    let room = state.rooms.leader(room);
    let limit = limit.clamp(1, 50);
    let queue = state.store.queue(room).await?;
    let player = state.jukebox_for(room);
    let (now_playing, planned) = {
        let mut jukebox = player.lock().await;
        // Ask the auto mix to plan far enough for the rest (the playing
        // song and the one lined up count too).
        let more = limit.saturating_sub(queue.len() + 2);
        let planned = jukebox.plan_for_nodes(more).await?;
        (jukebox.now_playing(), planned)
    };
    let mut ids: Vec<i64> = Vec::new();
    let mut push = |id: i64| {
        if !ids.contains(&id) {
            ids.push(id);
        }
    };
    if let Some(entry) = &now_playing.current {
        push(entry.track.id);
    }
    for item in &queue {
        push(item.track.id);
    }
    if let Some(entry) = &now_playing.up_next {
        push(entry.track.id);
    }
    for id in planned {
        push(id);
    }
    ids.truncate(limit);
    let paths = state.store.track_paths(&ids).await?;
    Ok(ids
        .into_iter()
        .filter_map(|id| {
            let path = paths.get(&id)?;
            let ext = std::path::Path::new(path)
                .extension()?
                .to_str()?
                .to_ascii_lowercase();
            Some(Upcoming { id, ext })
        })
        .collect())
}

/// A room a node's tray icon offers.
#[derive(Serialize)]
struct RoomChoice {
    id: i64,
    name: String,
}

#[derive(Serialize)]
struct MeAnswer {
    status: String,
    name: String,
    room_id: i64,
    /// Every room, for the node's tray icon to switch between (only once
    /// accepted).
    rooms: Vec<RoomChoice>,
    server_name: String,
    audio: AudioSettings,
    /// Songs to cache, in play order (only once accepted).
    upcoming: Vec<Upcoming>,
    /// The room whose music it plays now (its room's leader, or Main's while
    /// a quiet room follows Main); a change means reconnecting.
    audio_room: i64,
    /// The page a screen plugged into the node shows; None for the node's
    /// own page (its status, or blank).
    screen: Option<String>,
    /// What its screen shows (its own choice or its room's): "status",
    /// "off", or the pages, as `AudioSettings::screen` has them.
    shows: String,
    /// A newer DJINN for the node to put in place, when it's behind.
    update: Option<crate::node_builds::NodeUpdate>,
    /// The visualizers its screen draws: its own, or else the house's
    /// (with only installed presets).
    visuals: crate::visuals::Visuals,
    /// The installed MilkDrop presets and the textures they use, which the
    /// node keeps copies of for its screen (so they draw while Main is away).
    milkdrop: Vec<crate::milkdrop::Kept>,
    milkdrop_textures: Vec<crate::milkdrop::Kept>,
    /// Who Main is, to know it again in announcements after its address
    /// changes, and its name on the network (`<host>.local`).
    server_id: String,
    host: String,
    /// Help with AI lyrics (while not playing or showing visuals) with this
    /// model; None to stop the helper.
    ai: Option<NodeAiWanted>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeAiWanted {
    pub model: String,
}

/// A node's own visualizers, if it has them.
fn audio_visual(node: &Node) -> Option<crate::visuals::Visuals> {
    AudioSettings::of(node).visual
}

/// The header a node's check-in says its version in.
pub const NODE_VERSION_HEADER: &str = "x-djinn-version";
/// A test build's label (commit, edits, time); absent from releases.
pub const NODE_LABEL_HEADER: &str = "x-djinn-label";
/// The node's own addresses on its network, comma separated.
pub const NODE_ADDRESSES_HEADER: &str = "x-djinn-addresses";

/// Most addresses kept for one node.
const MAX_NODE_ADDRESSES: usize = 6;

/// The home-network addresses in a node's report: private IPv4 only (what a
/// node on a LAN has), at most `MAX_NODE_ADDRESSES`, no repeats. Anything
/// else is dropped, so a node can't point Manage links at somewhere
/// outside the house.
pub fn parse_addresses(report: &str) -> Vec<std::net::Ipv4Addr> {
    let mut found: Vec<std::net::Ipv4Addr> = Vec::new();
    for part in report.split(',') {
        if let Ok(ip) = part.trim().parse::<std::net::Ipv4Addr>() {
            if ip.is_private() && !found.contains(&ip) && found.len() < MAX_NODE_ADDRESSES {
                found.push(ip);
            }
        }
    }
    found
}

/// Where a node's page can be opened from here, most likely first: the
/// addresses it reports for itself, then where its check-ins come from
/// (which a router, NAT or VPN in between can change). The first that
/// answers on the page's port wins; if none does, the first one.
async fn reachable_address(node: &Node, port: u16) -> Option<String> {
    let mut candidates: Vec<String> = node
        .addresses
        .lines()
        .map(str::to_owned)
        .filter(|a| !a.is_empty())
        .collect();
    if let Some(seen) = &node.address {
        if !candidates.contains(seen) {
            candidates.push(seen.clone());
        }
    }
    for candidate in &candidates {
        let Ok(ip) = candidate.parse::<std::net::IpAddr>() else {
            continue;
        };
        let connect = tokio::net::TcpStream::connect((ip, port));
        if matches!(
            tokio::time::timeout(std::time::Duration::from_millis(700), connect).await,
            Ok(Ok(_))
        ) {
            return Some(candidate.clone());
        }
    }
    candidates.into_iter().next()
}

/// What each node's program calls itself, from its last check-in (kept in
/// memory: a node says it again every few seconds).
static LABELS: std::sync::Mutex<Vec<(i64, String)>> = std::sync::Mutex::new(Vec::new());

fn note_label(node: i64, label: &str) {
    if let Ok(mut labels) = LABELS.lock() {
        labels.retain(|(id, _)| *id != node);
        if !label.is_empty() {
            labels.push((node, label.to_owned()));
        }
    }
}

/// Whether a node runs what Main runs: with a test build, the same label
/// (one run of the build script gives every program it makes the same one);
/// otherwise the same version.
fn same_build(node: &Node) -> bool {
    let own = env!("DJINN_BUILD_LABEL");
    if own.is_empty() {
        node.version.as_deref() == Some(env!("DJINN_RELEASE_VERSION"))
    } else {
        label_of(node.id).as_deref() == Some(own)
    }
}

fn label_of(node: i64) -> Option<String> {
    LABELS
        .lock()
        .ok()?
        .iter()
        .find(|(id, _)| *id == node)
        .map(|(_, label)| label.clone())
}

/// The page on Main that a node's screen should show, given what it shows
/// (`shown_screen`), or None for the node's own page. Pages opened this way
/// check back (`screen_of`), so a change of setting reaches a screen
/// already showing one.
/// With more than one page to try, or the visualizer, the page carries the
/// order and switches between them itself. The visualizer's settings come
/// in check-ins (`MeAnswer::visuals`), since the node draws it.
fn screen_url(state: &AppState, node: &Node, shown: &str) -> Option<String> {
    let order = screen_order(shown)?;
    let page = if order.first() == Some(&"tv") {
        "tv"
    } else {
        "lyrics"
    };
    let mut url = format!(
        "{}/{page}?room={}&screen_for={}",
        state.join_url.base(),
        node.room_id,
        node.id
    );
    if order.len() > 1 || order.contains(&"visual") || order.contains(&"visual_lyrics") {
        url.push_str(&format!("&order={}", order.join(",")));
    }
    Some(url)
}

#[derive(Serialize)]
struct ScreenAnswer {
    url: Option<String>,
}

/// One-time links to manage a node on its own page: (SHA-256 of the token,
/// node id, good until in ms). Kept in memory: a restart ends them, which
/// only means asking for another.
static MANAGE_LINKS: std::sync::Mutex<Vec<(String, i64, i64)>> = std::sync::Mutex::new(Vec::new());
/// How long a manage link works, unused.
const MANAGE_LINK_MS: i64 = 10 * 60 * 1000;
/// The port a node's own page listens on (the install images' setting).
const NODE_PAGE_PORT: u16 = 8066;

#[derive(Serialize)]
struct ManageLink {
    url: String,
}

/// A one-time link that opens a node's own page ready to manage it. The
/// node checks it with this server (`manage_check`), over the connection
/// it already trusts, before letting that browser change anything.
async fn manage_link(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<ManageLink>> {
    let node = state
        .store
        .node(id)
        .await?
        .filter(|node| node.status == "approved")
        .ok_or_else(ApiError::not_found)?;
    let address = reachable_address(&node, NODE_PAGE_PORT)
        .await
        .ok_or_else(|| {
            ApiError::bad_request("this node hasn't checked in yet, so its address isn't known")
        })?;
    let token = crate::security::random_hex(16)?;
    let now = djinn_store::now_ms();
    if let Ok(mut links) = MANAGE_LINKS.lock() {
        links.retain(|link| link.2 > now);
        links.push((hash_secret(&token), id, now + MANAGE_LINK_MS));
    }
    let host = if address.contains(':') {
        format!("[{address}]")
    } else {
        address
    };
    Ok(Json(ManageLink {
        url: format!("http://{host}:{NODE_PAGE_PORT}/node?manage={token}"),
    }))
}

#[derive(Deserialize)]
struct ManageCheck {
    token: String,
}

/// A node asking whether a manage link someone opened on it is real (and
/// for it). Each link works once.
async fn manage_check(
    NodeAuth(node): NodeAuth,
    Json(body): Json<ManageCheck>,
) -> ApiResult<StatusCode> {
    let hash = hash_secret(&body.token);
    let now = djinn_store::now_ms();
    let mut links = MANAGE_LINKS
        .lock()
        .map_err(|_| anyhow::anyhow!("manage links unavailable"))?;
    links.retain(|link| link.2 > now);
    match links
        .iter()
        .position(|link| link.0 == hash && link.1 == node.id)
    {
        Some(at) => {
            links.remove(at);
            Ok(StatusCode::NO_CONTENT)
        }
        None => Err(ApiError::forbidden()),
    }
}

/// What a node's screen should show now. Public, like the pages themselves:
/// the browser on the node's screen has no sign-in.
async fn screen_of(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<ScreenAnswer>> {
    let node = state
        .store
        .node(id)
        .await?
        .filter(|node| node.status == "approved")
        .ok_or_else(ApiError::not_found)?;
    let shown = shown_screen(&state, &node).await?;
    Ok(Json(ScreenAnswer {
        url: screen_url(&state, &node, &shown),
    }))
}

/// A node checking in: still waiting, accepted (and which room), or (401)
/// unknown, which means kicked or declined.
async fn me(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    NodeAuth(node): NodeAuth,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<MeAnswer>> {
    let address = ip.map(|ip| ip.to_string());
    // Which version the node runs now (it changes when it updates).
    let version = headers
        .get(NODE_VERSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.chars().take(40).collect::<String>());
    state
        .store
        .node_seen(node.id, address.as_deref(), version.as_deref())
        .await?;
    if let Some(report) = headers
        .get(NODE_ADDRESSES_HEADER)
        .and_then(|v| v.to_str().ok())
    {
        let own: Vec<String> = parse_addresses(report)
            .iter()
            .map(ToString::to_string)
            .collect();
        state
            .store
            .set_node_addresses(node.id, &own.join("\n"))
            .await?;
    }
    let running = crate::node_builds::Running::from_headers(&headers, node.version.as_deref());
    note_label(
        node.id,
        &headers
            .get(NODE_LABEL_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.chars().take(80).collect::<String>())
            .unwrap_or_default(),
    );
    let node = Node {
        version: version.or(node.version),
        ..node
    };
    let audio = AudioSettings::of(&node);
    let shows = shown_screen(&state, &node).await?;
    let upcoming = if node.status == "approved" {
        upcoming(&state, node.room_id, node.cache_ahead as usize).await?
    } else {
        Vec::new()
    };
    let ai = if node.status == "approved"
        && node.ai_help
        && settings::flag(&state.store, crate::ai_work::WORK_ON, false).await?
    {
        Some(NodeAiWanted {
            model: crate::ai_work::model_for(&node),
        })
    } else {
        None
    };
    let rooms = if node.status == "approved" {
        state
            .store
            .rooms()
            .await?
            .into_iter()
            .map(|r| RoomChoice {
                id: r.id,
                name: r.name,
            })
            .collect()
    } else {
        Vec::new()
    };
    let (milkdrop, milkdrop_textures) = if node.status == "approved" {
        crate::milkdrop::for_nodes(&state).await?
    } else {
        Default::default()
    };
    Ok(Json(MeAnswer {
        audio,
        upcoming,
        rooms,
        audio_room: state.rooms.audio_leader(node.room_id),
        screen: screen_url(&state, &node, &shows),
        shows,
        update: crate::node_builds::offer(&state, &node, &running),
        visuals: crate::milkdrop::only_installed(
            match audio_visual(&node) {
                Some(own) => own,
                None => crate::visuals::house(&state).await?,
            },
            &crate::milkdrop::installed(&state).await?,
        ),
        milkdrop,
        milkdrop_textures,
        status: node.status,
        name: node.name,
        room_id: node.room_id,
        server_name: crate::go_announce::server_name(&state.store).await?,
        server_id: crate::go_announce::server_id(&state.store).await?,
        host: crate::go_announce::host_label(&crate::go_announce::computer_name()),
        ai,
    }))
}

#[derive(Serialize)]
struct ListedNode {
    #[serde(flatten)]
    node: Node,
    /// The code the node's own screen shows, to compare.
    code: String,
    audio: AudioSettings,
    /// "test <commit> ..." when the node runs a test build.
    build_label: Option<String>,
    /// The node runs the same build as Main (the same test build, or the
    /// same version when this isn't one).
    same_build: bool,
    /// The speakers the node reported.
    speakers: Vec<serde_json::Value>,
    /// Its AI helper: what it reported, the model suggested and in use, and
    /// its measured speed.
    ai: ListedAi,
}

#[derive(Serialize)]
struct ListedAi {
    #[serde(flatten)]
    report: crate::ai_work::NodeAiReport,
    suggested: &'static str,
    using: String,
    secs_per_minute: Option<f64>,
}

#[derive(Serialize)]
struct NodeList {
    join_open: bool,
    /// This server's security code, which a node shows when it first connects.
    security_code: Option<String>,
    nodes: Vec<ListedNode>,
}

async fn list(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<NodeList>> {
    let nodes = state
        .store
        .nodes()
        .await?
        .into_iter()
        .map(|node| ListedNode {
            code: pairing_code(&node.node_id, &node.secret_hash),
            audio: AudioSettings::of(&node),
            build_label: label_of(node.id),
            same_build: same_build(&node),
            speakers: node
                .devices
                .as_deref()
                .and_then(|d| serde_json::from_str(d).ok())
                .unwrap_or_default(),
            ai: ListedAi {
                report: crate::ai_work::NodeAiReport::of(&node),
                suggested: crate::ai_work::suggested_model(
                    &crate::ai_work::NodeAiReport::of(&node),
                    crate::ai_work::speed_of(&crate::ai_work::node_worker(&node)),
                ),
                using: crate::ai_work::model_for(&node),
                secs_per_minute: crate::ai_work::speed_of(&crate::ai_work::node_worker(&node)),
            },
            node,
        })
        .collect();
    Ok(Json(NodeList {
        join_open: settings::flag(&state.store, NODES_JOIN, false).await?,
        security_code: state
            .go
            .encryption
            .fingerprint()
            .map(|f| crate::tls::security_code(&f)),
        nodes,
    }))
}

#[derive(Deserialize)]
struct NodeSettings {
    join_open: bool,
}

async fn put_settings(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<NodeSettings>,
) -> ApiResult<StatusCode> {
    settings::set_flag(&state.store, NODES_JOIN, body.join_open).await?;
    crate::go::apply_encryption(&state).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Password {
    password: String,
}

/// Accepting a node lets it play (and later cache) the library, so it takes
/// the admin's password, not just a session.
async fn accept(
    me: CurrentSession,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<Password>,
) -> ApiResult<StatusCode> {
    if me.user.role != djinn_store::Role::Admin {
        return Err(ApiError::forbidden());
    }
    if !crate::auth::check_own_password(&state, &me.user, body.password).await? {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "wrong password"));
    }
    if !state.store.approve_node(id, me.user.id).await? {
        return Err(ApiError::not_found_with(
            "that request isn't waiting anymore",
        ));
    }
    tracing::info!(node = id, by = %me.user.username, "node accepted");
    give_own_room(&state, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A node just accepted gets a room of its own, named after it (unless an
/// admin already placed it). The room plays along with Main until someone
/// asks for a song there, so the node isn't silent.
async fn give_own_room(state: &AppState, id: i64) -> anyhow::Result<()> {
    let Some(node) = state.store.node(id).await? else {
        return Ok(());
    };
    if node.room_id != djinn_store::MAIN_ROOM {
        return Ok(());
    }
    let mut room = None;
    for attempt in 1..=20 {
        let name = if attempt == 1 {
            node.name.clone()
        } else {
            format!("{} {attempt}", node.name)
        };
        match state.store.create_room(&name).await {
            Ok(made) => {
                room = Some(made);
                break;
            }
            Err(djinn_store::RoomError::NameTaken) => {}
            Err(e) => return Err(e.into()),
        }
    }
    let Some(room) = room else {
        return Ok(());
    };
    state
        .store
        .set_setting(
            &crate::jukebox::room_key(room.id, crate::rooms_rt::FOLLOW_MAIN),
            "1",
        )
        .await?;
    state.store.set_node_room(id, room.id).await?;
    crate::rooms_rt::sync(state).await?;
    tracing::info!(node = %node.name, room = room.id, "node has its own room");
    Ok(())
}

/// Lets boxes being set up find this server, and whether nodes can ask to
/// join it. Announced once it's set up, unless the admin turned off being
/// found on the network (joining being on still announces). Nodes never
/// announce this, so they don't list each other.
pub fn watch_joining(state: AppState, port: u16) {
    tokio::spawn(async move {
        // What's being announced, and whether it said nodes can join.
        let mut announcing: Option<(crate::go_announce::Announcer, bool)> = None;
        loop {
            let joining = settings::flag(&state.store, NODES_JOIN, false)
                .await
                .unwrap_or(false);
            let findable = settings::flag(&state.store, crate::go_announce::GO_DISCOVERABLE, true)
                .await
                .unwrap_or(true);
            let set_up = state.store.admin_exists().await.unwrap_or(false);
            let name = crate::go_announce::server_name(&state.store)
                .await
                .unwrap_or_default();
            // A node that stopped checking in may be looking for this
            // computer at a new address: be findable for a while, even when
            // hidden otherwise.
            let missing = match state.store.nodes().await {
                Ok(nodes) => any_missing(
                    nodes.iter().map(|n| (n.status.as_str(), n.last_seen)),
                    djinn_store::now_ms(),
                ),
                Err(_) => false,
            };
            let wanted =
                set_up && (joining || findable || missing || state.join_url.moved_lately());
            let stale = announcing
                .as_ref()
                .is_some_and(|(now, said)| !wanted || *said != joining || now.name != name);
            if stale {
                if let Some((stopping, _)) = announcing.take() {
                    stopping.stop();
                }
            }
            if wanted && announcing.is_none() {
                match crate::go_announce::Announcer::start_main(&state.store, port, joining).await {
                    Ok(started) => announcing = Some((started, joining)),
                    Err(e) => {
                        tracing::warn!(error = %format!("{e:#}"), "couldn't announce to nodes");
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        }
    });
}

/// A node counts as missing when it hasn't checked in for this long...
const MISSING_AFTER_MS: i64 = 20_000;
/// ...and Main stops announcing for it this long after its last check-in.
const ANNOUNCE_FOR_MISSING_MS: i64 = 60 * 60 * 1000;

/// Some accepted node has gone quiet lately (not long ago). Nodes are
/// (status, last check-in).
fn any_missing<'a>(nodes: impl IntoIterator<Item = (&'a str, Option<i64>)>, now: i64) -> bool {
    nodes.into_iter().any(|(status, seen)| {
        status == "approved"
            && seen.is_some_and(|seen| {
                let quiet = now - seen;
                quiet > MISSING_AFTER_MS && quiet < ANNOUNCE_FOR_MISSING_MS
            })
    })
}

#[derive(Deserialize)]
struct NodeChange {
    name: Option<String>,
    room_id: Option<i64>,
    /// Help with AI lyrics, with this model ("" or none for the suggested one).
    ai_help: Option<bool>,
    ai_model: Option<String>,
}

async fn update(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<NodeChange>,
) -> ApiResult<StatusCode> {
    if state.store.node(id).await?.is_none() {
        return Err(ApiError::not_found());
    }
    if let Some(name) = body.name.as_deref().map(str::trim) {
        if name.is_empty() || name.chars().count() > 60 {
            return Err(ApiError::bad_request("the name needs 1 to 60 characters"));
        }
        state.store.rename_node(id, name).await?;
    }
    if let Some(room) = body.room_id {
        if !state.store.set_node_room(id, room).await? {
            return Err(ApiError::bad_request("there's no such room"));
        }
    }
    if let Some(help) = body.ai_help {
        let model = body.ai_model.as_deref().filter(|m| !m.is_empty());
        if model.is_some_and(|m| !crate::ai_listener::MODELS.contains(&m)) {
            return Err(ApiError::bad_request("unknown model"));
        }
        state.store.set_node_ai(id, help, model).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn put_audio(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<AudioSettings>,
) -> ApiResult<StatusCode> {
    if state.store.node(id).await?.is_none() {
        return Err(ApiError::not_found());
    }
    save_audio(&state, id, &body).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct MyRoom {
    room_id: i64,
}

/// A room picked from the node's tray icon, by someone at the node.
async fn put_my_room(
    State(state): State<AppState>,
    NodeAuth(node): NodeAuth,
    Json(body): Json<MyRoom>,
) -> ApiResult<StatusCode> {
    if node.status != "approved" {
        return Err(ApiError::forbidden());
    }
    if !state.store.set_node_room(node.id, body.room_id).await? {
        return Err(ApiError::bad_request("there's no such room"));
    }
    tracing::info!(node = %node.name, room = body.room_id, "node moved to another room from its tray");
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ScreenChoice {
    /// What to show, as `AudioSettings::screen`; empty to follow the room.
    screen: String,
}

/// The node's own choice of screen, from its tray icon.
async fn put_my_screen(
    State(state): State<AppState>,
    NodeAuth(node): NodeAuth,
    Json(body): Json<ScreenChoice>,
) -> ApiResult<StatusCode> {
    if node.status != "approved" {
        return Err(ApiError::forbidden());
    }
    let mut audio = AudioSettings::of(&node);
    audio.screen = body.screen;
    save_audio(&state, node.id, &audio).await?;
    tracing::info!(node = %node.name, screen = %audio.screen, "node's screen changed from its tray");
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct RoomScreen {
    screen: String,
}

/// What a room's screens show unless a node has its own choice.
async fn room_screen(
    _: AdminUser,
    State(state): State<AppState>,
    Path(room): Path<i64>,
) -> ApiResult<Json<RoomScreen>> {
    Ok(Json(RoomScreen {
        screen: room_default_screen(&state, room).await?,
    }))
}

async fn put_room_screen(
    _: AdminUser,
    State(state): State<AppState>,
    Path(room): Path<i64>,
    Json(body): Json<ScreenChoice>,
) -> ApiResult<StatusCode> {
    if !valid_screen(&body.screen) {
        return Err(ApiError::bad_request(
            "that's not something a screen can show",
        ));
    }
    if !state.store.rooms().await?.iter().any(|r| r.id == room) {
        return Err(ApiError::not_found());
    }
    state
        .store
        .set_setting(&crate::jukebox::room_key(room, ROOM_SCREEN), &body.screen)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Settings changed on the node's own page.
async fn put_my_audio(
    State(state): State<AppState>,
    NodeAuth(node): NodeAuth,
    Json(body): Json<AudioSettings>,
) -> ApiResult<StatusCode> {
    if node.status != "approved" {
        return Err(ApiError::forbidden());
    }
    save_audio(&state, node.id, &body).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Serialize)]
struct Speaker {
    id: String,
    name: String,
    #[serde(default)]
    is_default: bool,
}

#[derive(Deserialize)]
struct Speakers {
    devices: Vec<Speaker>,
}

/// The node's speakers, so Admin can offer them.
async fn put_my_devices(
    State(state): State<AppState>,
    NodeAuth(node): NodeAuth,
    Json(body): Json<Speakers>,
) -> ApiResult<StatusCode> {
    if node.status != "approved" {
        return Err(ApiError::forbidden());
    }
    let devices: Vec<Speaker> = body
        .devices
        .into_iter()
        .take(32)
        .map(|d| Speaker {
            id: d.id.chars().take(300).collect(),
            name: d.name.chars().take(120).collect(),
            is_default: d.is_default,
        })
        .collect();
    state
        .store
        .set_node_devices(node.id, &serde_json::to_string(&devices)?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A song's file, for a joined node's cache.
async fn song(
    State(state): State<AppState>,
    NodeAuth(node): NodeAuth,
    Path(id): Path<i64>,
    request: axum::extract::Request,
) -> ApiResult<axum::response::Response> {
    use tower::ServiceExt;
    if node.status != "approved" {
        return Err(ApiError::forbidden());
    }
    let paths = state.store.track_paths(&[id]).await?;
    let path = paths.get(&id).ok_or_else(ApiError::not_found)?;
    let response = tower_http::services::ServeFile::new(path)
        .oneshot(request)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(axum::response::IntoResponse::into_response(response))
}

/// The MilkDrop presets an admin added, for a node's screen settings.
async fn milkdrop_list(
    State(state): State<AppState>,
    NodeAuth(node): NodeAuth,
) -> ApiResult<Json<Vec<crate::milkdrop::Added>>> {
    if node.status != "approved" {
        return Err(ApiError::forbidden());
    }
    Ok(Json(crate::milkdrop::screen_list(&state).await?))
}

/// An added MilkDrop preset's text, for a node's screen.
async fn milkdrop_text(
    State(state): State<AppState>,
    NodeAuth(node): NodeAuth,
    Path(name): Path<String>,
) -> ApiResult<axum::response::Response> {
    if node.status != "approved" {
        return Err(ApiError::forbidden());
    }
    crate::milkdrop::text_response(&state, name).await
}

/// The textures kept, for a node's screen.
async fn milkdrop_textures(
    State(state): State<AppState>,
    NodeAuth(node): NodeAuth,
) -> ApiResult<Json<Vec<crate::milkdrop::Texture>>> {
    if node.status != "approved" {
        return Err(ApiError::forbidden());
    }
    Ok(Json(crate::milkdrop::texture_list(&state).await?))
}

/// A texture, for a node's screen.
async fn milkdrop_texture(
    State(state): State<AppState>,
    NodeAuth(node): NodeAuth,
    Path(name): Path<String>,
) -> ApiResult<axum::response::Response> {
    if node.status != "approved" {
        return Err(ApiError::forbidden());
    }
    crate::milkdrop::texture_response(&state, name).await
}

/// Declines a request or kicks a node.
async fn remove(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    if !state.store.remove_node(id).await? {
        return Err(ApiError::not_found());
    }
    tracing::info!(node = id, "node removed");
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_reports_only_home_addresses() {
        let found = parse_addresses(
            "192.168.0.195, 100.84.45.127,8.8.8.8,127.0.0.1,fe80::1,192.168.0.195,10.0.0.7,junk",
        );
        assert_eq!(
            found,
            vec![
                "192.168.0.195".parse::<std::net::Ipv4Addr>().unwrap(),
                "10.0.0.7".parse().unwrap()
            ]
        );
        assert!(parse_addresses("").is_empty());
    }

    #[tokio::test]
    async fn manage_uses_the_address_that_answers_not_where_check_ins_come_from() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let store = djinn_store::Store::open_in_memory().await.unwrap();
        store
            .request_node_join(&JoinRequest {
                node_id: "n1",
                name: "Kitchen",
                secret_hash: "aa",
                // A router or VPN in between: nothing listens here.
                address: Some("192.0.2.1"),
                version: None,
                platform: None,
            })
            .await
            .unwrap();
        let id = store.node_by_node_id("n1").await.unwrap().unwrap().id;
        store
            .set_node_addresses(id, "192.0.2.2\n127.0.0.1")
            .await
            .unwrap();
        let node = store.node(id).await.unwrap().unwrap();
        assert_eq!(
            reachable_address(&node, port).await.as_deref(),
            Some("127.0.0.1")
        );
        // Nothing answers: the first address the node reported.
        drop(listener);
        assert_eq!(
            reachable_address(&node, port).await.as_deref(),
            Some("192.0.2.2")
        );
    }
    use axum::body::Body;

    #[test]
    fn main_announces_itself_while_a_node_is_missing_for_a_while() {
        let now = 10 * ANNOUNCE_FOR_MISSING_MS;
        let seen = |ago: i64| Some(now - ago);
        assert!(
            !any_missing([("approved", seen(5_000))], now),
            "checking in"
        );
        assert!(
            any_missing([("approved", seen(60_000))], now),
            "gone a minute"
        );
        assert!(
            !any_missing([("approved", seen(2 * ANNOUNCE_FOR_MISSING_MS))], now),
            "gone for hours: switched off, not lost"
        );
        assert!(
            !any_missing([("pending", seen(60_000))], now),
            "not accepted"
        );
        assert!(!any_missing([("approved", None)], now), "never checked in");
    }
    use axum::http::{Method, Request};
    use tower::ServiceExt;

    /// Sends a request as it would come over DJINN's encrypted connection
    /// (or not), with an optional session cookie or node signature.
    async fn send(
        state: &AppState,
        method: Method,
        path: &str,
        body: Option<&str>,
        auth: Option<(&str, &str)>,
        encrypted: bool,
    ) -> (StatusCode, String) {
        let mut req = Request::builder().method(method).uri(path);
        if body.is_some() {
            req = req.header(header::CONTENT_TYPE, "application/json");
        }
        if let Some((name, value)) = auth {
            req = req.header(name, value);
        }
        let mut req = req
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_owned())))
            .unwrap();
        if encrypted {
            req.extensions_mut().insert(DirectTls);
        }
        let res = crate::app(state.clone()).oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    async fn ask_to_join(state: &AppState, node_id: &str, name: &str) -> i64 {
        state
            .store
            .request_node_join(&djinn_store::JoinRequest {
                node_id,
                name,
                secret_hash: "hash",
                address: None,
                version: None,
                platform: None,
            })
            .await
            .unwrap();
        state
            .store
            .node_by_node_id(node_id)
            .await
            .unwrap()
            .unwrap()
            .id
    }

    #[tokio::test]
    async fn a_nodes_screen_shows_what_its_settings_say() {
        let state = AppState::for_tests()
            .await
            .with_join_url("http://main:8066/".into());
        let id = ask_to_join(&state, "ccc", "Den").await;
        // Only for accepted nodes.
        let path = format!("/api/nodes/{id}/screen");
        let (status, _) = send(&state, Method::GET, &path, None, None, false).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let node = state.store.node(id).await.unwrap().unwrap();
        // A new node follows its room, whose screens show the TV page.
        assert_eq!(node.screen, "");
        assert_eq!(shown_screen(&state, &node).await.unwrap(), "tv");
        assert_eq!(
            screen_url(&state, &node, "tv").unwrap(),
            format!("http://main:8066/tv?room=1&screen_for={id}")
        );
        assert!(screen_url(&state, &node, "lyrics")
            .unwrap()
            .contains("/lyrics?room=1"));
        assert_eq!(screen_url(&state, &node, "status"), None);
        assert_eq!(screen_url(&state, &node, "off"), None);
        // An order: the first page that isn't the TV, which switches itself.
        assert_eq!(
            screen_url(&state, &node, "lyrics,visual,tv").unwrap(),
            format!("http://main:8066/lyrics?room=1&screen_for={id}&order=lyrics,visual,tv")
        );
        assert!(screen_url(&state, &node, "tv,lyrics")
            .unwrap()
            .contains("/tv?room=1&screen_for=1&order=tv,lyrics"));

        // The room's setting is what it shows, until the node has its own.
        state
            .store
            .set_setting(ROOM_SCREEN, "lyrics,tv")
            .await
            .unwrap();
        assert_eq!(shown_screen(&state, &node).await.unwrap(), "lyrics,tv");
        let own = Node {
            screen: "off".to_owned(),
            ..node.clone()
        };
        assert_eq!(shown_screen(&state, &own).await.unwrap(), "off");
        // Another room's setting is its own.
        let other = Node {
            room_id: 7,
            ..node.clone()
        };
        assert_eq!(shown_screen(&state, &other).await.unwrap(), "tv");
    }

    #[test]
    fn screen_settings_are_checked() {
        for good in [
            "tv",
            "lyrics",
            "status",
            "off",
            "lyrics,visual,tv",
            "visual",
            "visual_lyrics,tv",
        ] {
            assert!(valid_screen(good), "{good}");
        }
        for bad in ["", "lyrics,lyrics", "status,tv", "radio", "tv,"] {
            assert!(!valid_screen(bad), "{bad}");
        }
    }

    #[tokio::test]
    async fn an_accepted_node_gets_its_own_room_that_follows_main() {
        let state = AppState::for_tests().await;
        let first = ask_to_join(&state, "aaa", "Kitchen").await;
        give_own_room(&state, first).await.unwrap();
        let room = state.store.node(first).await.unwrap().unwrap().room_id;
        assert_ne!(room, djinn_store::MAIN_ROOM);
        assert_eq!(
            state.store.room(room).await.unwrap().unwrap().name,
            "Kitchen"
        );
        assert!(
            crate::rooms_rt::quiet_rules(&state.store, room)
                .await
                .unwrap()
                .follow_main
        );

        // A second node with that name gets a room of its own too.
        let second = ask_to_join(&state, "bbb", "Kitchen").await;
        give_own_room(&state, second).await.unwrap();
        let other = state.store.node(second).await.unwrap().unwrap().room_id;
        assert_ne!(other, room);
        assert_eq!(
            state.store.room(other).await.unwrap().unwrap().name,
            "Kitchen 2"
        );

        // One an admin already placed stays where it is.
        give_own_room(&state, first).await.unwrap();
        assert_eq!(
            state.store.node(first).await.unwrap().unwrap().room_id,
            room
        );
    }

    async fn admin_with_password(state: &AppState) -> String {
        use argon2::password_hash::PasswordHasher;
        let hash = argon2::Argon2::default()
            .hash_password(b"correct horse")
            .unwrap()
            .to_string();
        let user = state
            .store
            .create_user("boss", &hash, djinn_store::Role::Admin)
            .await
            .unwrap();
        let token = "token-boss";
        let token_hash = Sha256::digest(token.as_bytes()).to_vec();
        state
            .store
            .create_session(user.id, &token_hash, djinn_store::now_ms() + 60_000)
            .await
            .unwrap();
        format!("djinn_session={token}")
    }

    const SECRET: &str = "0123456789abcdef0123456789abcdef";
    const JOIN: &str = r#"{"node_id":"kitchen-0001","name":"Kitchen","secret":"0123456789abcdef0123456789abcdef","version":"2026.11.7","platform":"linux-aarch64"}"#;

    #[tokio::test]
    async fn a_node_behind_is_offered_the_update_once_main_has_it() {
        let state = AppState::for_tests().await;
        admin_with_password(&state).await;
        settings::set_flag(&state.store, NODES_JOIN, true)
            .await
            .unwrap();
        let old = r#"{"node_id":"den-0001","name":"Den","secret":"0123456789abcdef0123456789abcdef","version":"2020.1.1","platform":"linux-aarch64"}"#;
        let (status, _) = send(
            &state,
            Method::POST,
            "/api/nodes/join",
            Some(old),
            None,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let id = state
            .store
            .node_by_node_id("den-0001")
            .await
            .unwrap()
            .unwrap()
            .id;
        state.store.approve_node(id, 1).await.unwrap();
        let signed = format!("Node den-0001:{SECRET}");
        let node = Some(("authorization", signed.as_str()));
        // The file isn't here yet (fetching it can't work in a test): nothing offered.
        let (_, body) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert!(body.contains(r#""update":null"#), "{body}");
        // Once it's here, it's offered with its sum, and served to the node.
        let dir = state
            .art_dir
            .parent()
            .unwrap()
            .join("node-builds")
            .join(env!("DJINN_RELEASE_VERSION"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("djinn-linux-aarch64"), b"new program").unwrap();
        std::fs::write(dir.join("djinn-linux-aarch64.sha256"), "abc123").unwrap();
        // Not without the release's signed checksums, which the node checks.
        let (_, body) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert!(body.contains(r#""update":null"#), "{body}");
        std::fs::write(dir.join("SHA256SUMS"), "abc123  djinn-linux-aarch64\n").unwrap();
        std::fs::write(dir.join("SHA256SUMS.sig"), "00ff\n").unwrap();
        let (_, body) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert!(body.contains(r#""sha256":"abc123""#), "{body}");
        assert!(body.contains(r#""signature":"00ff""#), "{body}");
        let (status, file) =
            send(&state, Method::GET, "/api/nodes/me/build", None, node, true).await;
        assert_eq!((status, file.as_str()), (StatusCode::OK, "new program"));
        // A node that says it's up to date isn't offered anything.
        let mut req = axum::http::Request::builder()
            .uri("/api/nodes/me")
            .header("authorization", signed.as_str())
            .header(NODE_VERSION_HEADER, env!("DJINN_RELEASE_VERSION"))
            .body(Body::empty())
            .unwrap();
        req.extensions_mut().insert(DirectTls);
        let res = crate::app(state.clone()).oneshot(req).await.unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains(r#""update":null"#));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_node_draws_the_house_visualizers_until_it_has_its_own() {
        let state = AppState::for_tests().await;
        admin_with_password(&state).await;
        settings::set_flag(&state.store, NODES_JOIN, true)
            .await
            .unwrap();
        let (status, _) = send(
            &state,
            Method::POST,
            "/api/nodes/join",
            Some(JOIN),
            None,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let id = state
            .store
            .node_by_node_id("kitchen-0001")
            .await
            .unwrap()
            .unwrap()
            .id;
        state.store.approve_node(id, 1).await.unwrap();
        let signed = format!("Node kitchen-0001:{SECRET}");
        let node = Some(("authorization", signed.as_str()));
        let visuals = |body: &str| -> crate::visuals::Visuals {
            let answer: serde_json::Value = serde_json::from_str(body).unwrap();
            serde_json::from_value(answer["visuals"].clone()).unwrap()
        };
        // The house's, as an admin set them.
        let house = crate::visuals::Visuals {
            styles: vec!["spectrogram".into()],
            ..crate::visuals::Visuals::default()
        };
        state
            .store
            .set_setting(
                crate::visuals::VISUALS,
                &serde_json::to_string(&house).unwrap(),
            )
            .await
            .unwrap();
        let (_, body) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert_eq!(visuals(&body), house);
        // Its own, once it has them.
        let node_row = state.store.node(id).await.unwrap().unwrap();
        let mut audio = AudioSettings::of(&node_row);
        let own = crate::visuals::Visuals {
            styles: vec!["vu".into(), "stars".into()],
            change: "never".into(),
            ..crate::visuals::Visuals::default()
        };
        audio.visual = Some(own.clone());
        save_audio(&state, id, &audio).await.unwrap();
        let (_, body) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert_eq!(visuals(&body), own);
        // Back to the house's.
        audio.visual = None;
        save_audio(&state, id, &audio).await.unwrap();
        let (_, body) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert_eq!(visuals(&body), house);
    }

    /// A node's request with the headers it describes its program with.
    async fn as_node(
        state: &AppState,
        path: &str,
        signed: &str,
        build: &str,
    ) -> (StatusCode, String) {
        let mut req = axum::http::Request::builder()
            .uri(path)
            .header("authorization", signed)
            .header(NODE_VERSION_HEADER, env!("DJINN_RELEASE_VERSION"))
            .header(crate::node_builds::BUILD_HEADER, build)
            .header(
                crate::node_builds::SCHEMA_HEADER,
                djinn_store::schema_version().to_string(),
            )
            .body(Body::empty())
            .unwrap();
        req.extensions_mut().insert(DirectTls);
        let res = crate::app(state.clone()).oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[tokio::test]
    async fn a_test_build_on_main_goes_to_nodes_running_another() {
        let dir = std::env::temp_dir().join(format!("djinn-local-build-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let state = AppState::for_tests_in(&dir).await;
        admin_with_password(&state).await;
        settings::set_flag(&state.store, NODES_JOIN, true)
            .await
            .unwrap();
        let join = format!(
            r#"{{"node_id":"hall-0001","name":"Hall","secret":"{SECRET}","version":"{}","platform":"linux-x86_64"}}"#,
            env!("DJINN_RELEASE_VERSION")
        );
        let (status, _) = send(
            &state,
            Method::POST,
            "/api/nodes/join",
            Some(&join),
            None,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let id = state
            .store
            .node_by_node_id("hall-0001")
            .await
            .unwrap()
            .unwrap()
            .id;
        state.store.approve_node(id, 1).await.unwrap();
        let signed = format!("Node hall-0001:{SECRET}");

        // Same version number as Main, nothing built here: nothing to take.
        let (_, body) = as_node(&state, "/api/nodes/me", &signed, "aaaa").await;
        assert!(body.contains(r#""update":null"#), "{body}");

        // The build script leaves a test build: offered, and served from here.
        let local = dir.join("node-builds").join("local");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join("djinn-linux-x86_64"), b"test build").unwrap();
        std::fs::write(
            local.join("djinn-linux-x86_64.json"),
            format!(
                r#"{{"version":"{}","schema":{},"sha256":"bbbb"}}"#,
                env!("DJINN_RELEASE_VERSION"),
                djinn_store::schema_version()
            ),
        )
        .unwrap();
        let (_, body) = as_node(&state, "/api/nodes/me", &signed, "aaaa").await;
        assert!(body.contains(r#""sha256":"bbbb""#), "{body}");
        let (status, file) = as_node(&state, "/api/nodes/me/build", &signed, "aaaa").await;
        assert_eq!((status, file.as_str()), (StatusCode::OK, "test build"));

        // Running it now: nothing more.
        let (_, body) = as_node(&state, "/api/nodes/me", &signed, "bbbb").await;
        assert!(body.contains(r#""update":null"#), "{body}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_manage_link_works_once_and_only_for_its_node() {
        let state = AppState::for_tests().await;
        let admin = admin_with_password(&state).await;
        let cookie = Some(("cookie", admin.as_str()));
        let signed = format!("Node kitchen-0001:{SECRET}");
        let node = Some(("authorization", signed.as_str()));
        settings::set_flag(&state.store, NODES_JOIN, true)
            .await
            .unwrap();
        let (status, _) = send(
            &state,
            Method::POST,
            "/api/nodes/join",
            Some(JOIN),
            None,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let id = state
            .store
            .node_by_node_id("kitchen-0001")
            .await
            .unwrap()
            .unwrap()
            .id;
        let manage = format!("/api/nodes/{id}/manage");
        // Not before it's accepted.
        let (status, _) = send(&state, Method::POST, &manage, None, cookie, false).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        state.store.approve_node(id, 1).await.unwrap();
        state
            .store
            .node_seen(id, Some("192.168.1.30"), None)
            .await
            .unwrap();
        // Only admins get one.
        let (status, _) = send(&state, Method::POST, &manage, None, None, false).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, body) = send(&state, Method::POST, &manage, None, cookie, false).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let url: String = serde_json::from_str::<serde_json::Value>(&body).unwrap()["url"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            url.starts_with("http://192.168.1.30:8066/node?manage="),
            "{url}"
        );
        let token = url.split("manage=").nth(1).unwrap();

        let check = format!(r#"{{"token":"{token}"}}"#);
        let path = "/api/nodes/me/manage-check";
        // Someone guessing gets nothing.
        let (status, _) = send(
            &state,
            Method::POST,
            path,
            Some(r#"{"token":"guess"}"#),
            node,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        // The node checks it once; a second time it's spent.
        let (status, _) = send(&state, Method::POST, path, Some(&check), node, true).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, _) = send(&state, Method::POST, path, Some(&check), node, true).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn a_node_joins_only_when_allowed_and_accepted_then_can_be_kicked() {
        let state = AppState::for_tests().await;
        let admin = admin_with_password(&state).await;
        let cookie = Some(("cookie", admin.as_str()));
        let signed = format!("Node kitchen-0001:{SECRET}");
        let node = Some(("authorization", signed.as_str()));

        // Off until the admin opens joining.
        let (status, _) = send(
            &state,
            Method::POST,
            "/api/nodes/join",
            Some(JOIN),
            None,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = send(
            &state,
            Method::PUT,
            "/api/nodes/settings",
            Some(r#"{"join_open":true}"#),
            cookie,
            false,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(state.go.encryption.is_on(), "joining needs encryption");

        // Never over plain HTTP.
        let (status, _) = send(
            &state,
            Method::POST,
            "/api/nodes/join",
            Some(JOIN),
            None,
            false,
        )
        .await;
        assert_eq!(status, StatusCode::UPGRADE_REQUIRED);
        let (status, body) = send(
            &state,
            Method::POST,
            "/api/nodes/join",
            Some(JOIN),
            None,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        let code = pairing_code("kitchen-0001", &hash_secret(SECRET));
        assert!(body.contains(&code), "the node is told its code: {body}");

        // Waiting, and the admin sees the same code.
        let (status, body) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains(r#""status":"pending""#), "{body}");
        let (_, list) = send(&state, Method::GET, "/api/nodes", None, cookie, false).await;
        assert!(
            list.contains(&code) && !list.contains("secret_hash"),
            "{list}"
        );
        let wrong = format!("Node kitchen-0001:{}", "f".repeat(32));
        let (status, _) = send(
            &state,
            Method::GET,
            "/api/nodes/me",
            None,
            Some(("authorization", wrong.as_str())),
            true,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        // Accepting takes the password.
        let id = state
            .store
            .node_by_node_id("kitchen-0001")
            .await
            .unwrap()
            .unwrap()
            .id;
        let accept = format!("/api/nodes/{id}/accept");
        let (status, _) = send(
            &state,
            Method::POST,
            &accept,
            Some(r#"{"password":"nope"}"#),
            cookie,
            false,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = send(
            &state,
            Method::POST,
            &accept,
            Some(r#"{"password":"correct horse"}"#),
            cookie,
            false,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (_, body) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert!(body.contains(r#""status":"approved""#), "{body}");

        // Kicked: unknown from then on.
        let (status, _) = send(
            &state,
            Method::DELETE,
            &format!("/api/nodes/{id}"),
            None,
            cookie,
            false,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, body) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(body.contains("unknown node"));
    }

    #[tokio::test]
    async fn a_node_can_play_to_several_speakers_and_each_is_timed() {
        let state = AppState::for_tests().await;
        let admin = admin_with_password(&state).await;
        let cookie = Some(("cookie", admin.as_str()));
        state.store.set_setting(NODES_JOIN, "1").await.unwrap();
        send(
            &state,
            Method::POST,
            "/api/nodes/join",
            Some(JOIN),
            None,
            true,
        )
        .await;
        let id = state
            .store
            .node_by_node_id("kitchen-0001")
            .await
            .unwrap()
            .unwrap()
            .id;
        state.store.approve_node(id, 1).await.unwrap();
        let signed = format!("Node kitchen-0001:{SECRET}");
        let node = Some(("authorization", signed.as_str()));
        let audio = |outputs: &str| {
            format!(
                r#"{{"device":"hw:1","delay_ms":0,"trim":1.0,"outputs":{outputs},"offline":"stop","equalizer":{{"enabled":false,"bands_db":[0,0,0,0,0,0,0,0,0,0,0,0],"output_gain_db":0}}}}"#
            )
        };
        let path = format!("/api/nodes/{id}/audio");
        let (status, _) = send(
            &state,
            Method::PUT,
            &path,
            Some(&audio(r#"[{"device":"hw:2","delay_ms":30,"trim":0.5}]"#)),
            cookie,
            false,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (_, me) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert!(
            me.contains(r#""outputs":[{"device":"hw:2","delay_ms":30,"trim":0.5}]"#),
            "{me}"
        );
        // Out of range, and too many.
        for bad in [
            r#"[{"device":null,"delay_ms":9000,"trim":0.5}]"#.to_owned(),
            r#"[{"device":null,"delay_ms":0,"trim":2}]"#.to_owned(),
            format!(
                "[{}]",
                [r#"{"device":null,"delay_ms":0,"trim":1}"#; MAX_NODE_OUTPUTS].join(",")
            ),
        ] {
            let (status, _) = send(
                &state,
                Method::PUT,
                &path,
                Some(&audio(&bad)),
                cookie,
                false,
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        }
        // The room's timing lists each speaker, and moves the second alone.
        let (_, timing) = send(
            &state,
            Method::GET,
            "/api/rooms/1/timing",
            None,
            cookie,
            false,
        )
        .await;
        assert!(
            timing.contains("Kitchen, speaker 1") && timing.contains("Kitchen, speaker 2"),
            "{timing}"
        );
        let (status, timing) = send(
            &state,
            Method::POST,
            "/api/rooms/1/timing",
            Some(&format!(
                r#"{{"kind":"node","id":{id},"output":1,"ms":10}}"#
            )),
            cookie,
            false,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{timing}");
        let node = state.store.node(id).await.unwrap().unwrap();
        assert_eq!(node.delay_ms, 0);
        assert!(
            node.extra_outputs.contains(r#""delay_ms":40"#),
            "{}",
            node.extra_outputs
        );
    }

    #[tokio::test]
    async fn speaker_settings_go_both_ways_and_are_checked() {
        let state = AppState::for_tests().await;
        let admin = admin_with_password(&state).await;
        let cookie = Some(("cookie", admin.as_str()));
        state.store.set_setting(NODES_JOIN, "1").await.unwrap();
        let (status, _) = send(
            &state,
            Method::POST,
            "/api/nodes/join",
            Some(JOIN),
            None,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let id = state
            .store
            .node_by_node_id("kitchen-0001")
            .await
            .unwrap()
            .unwrap()
            .id;
        let signed = format!("Node kitchen-0001:{SECRET}");
        let node = Some(("authorization", signed.as_str()));
        let audio = |delay: i64, offline: &str| {
            format!(
                r#"{{"device":"hw:1","delay_ms":{delay},"trim":0.8,"offline":"{offline}","equalizer":{{"enabled":true,"bands_db":[1,0,0,0,0,0,0,0,0,0,0,0],"output_gain_db":0}}}}"#
            )
        };
        // Not before it's accepted.
        let (status, _) = send(
            &state,
            Method::PUT,
            "/api/nodes/me/audio",
            Some(&audio(10, "stop")),
            node,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        state.store.approve_node(id, 1).await.unwrap();

        let path = format!("/api/nodes/{id}/audio");
        let (status, _) = send(
            &state,
            Method::PUT,
            &path,
            Some(&audio(150, "cached")),
            cookie,
            false,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (_, me) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert!(
            me.contains(r#""delay_ms":150"#) && me.contains(r#""offline":"cached""#),
            "{me}"
        );
        assert!(me.contains(r#""device":"hw:1""#), "{me}");

        // The node's page changes them too.
        let (status, _) = send(
            &state,
            Method::PUT,
            "/api/nodes/me/audio",
            Some(&audio(40, "stop")),
            node,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (_, list) = send(&state, Method::GET, "/api/nodes", None, cookie, false).await;
        assert!(list.contains(r#""delay_ms":40"#), "{list}");

        // Out of range.
        let (status, _) = send(
            &state,
            Method::PUT,
            &path,
            Some(&audio(5000, "stop")),
            cookie,
            false,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = send(
            &state,
            Method::PUT,
            &path,
            Some(&audio(10, "sometimes")),
            cookie,
            false,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        // Its speakers, reported for Admin.
        let speakers = r#"{"devices":[{"id":"hw:1","name":"USB DAC","is_default":false}]}"#;
        let (status, _) = send(
            &state,
            Method::POST,
            "/api/nodes/me/devices",
            Some(speakers),
            node,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (_, list) = send(&state, Method::GET, "/api/nodes", None, cookie, false).await;
        assert!(list.contains("USB DAC"), "{list}");
    }

    #[tokio::test]
    async fn only_admins_manage_nodes() {
        let state = AppState::for_tests().await;
        let sam = crate::test_util::session(&state, "sam", djinn_store::Role::User).await;
        let (status, _) = send(
            &state,
            Method::GET,
            "/api/nodes",
            None,
            Some(("cookie", sam.as_str())),
            false,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = send(
            &state,
            Method::PUT,
            "/api/nodes/settings",
            Some(r#"{"join_open":true}"#),
            Some(("cookie", sam.as_str())),
            false,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[test]
    fn codes_and_hashes_are_stable() {
        let hash = hash_secret("s3cret");
        assert_eq!(hash.len(), 64);
        assert_eq!(hash, hash_secret("s3cret"));
        let code = pairing_code("node-1234", &hash);
        assert_eq!(code.len(), 9);
        assert_eq!(&code[4..5], "-");
        assert_ne!(code, pairing_code("node-1235", &hash));
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab"));
    }

    #[test]
    fn ids_are_checked() {
        assert!(valid_id("a1b2c3d4-e5f6"));
        assert!(!valid_id("short"));
        assert!(!valid_id("has space in it"));
        assert!(!valid_id(&"x".repeat(65)));
    }

    /// Like `send`, from a computer at home (as AI workers must be).
    async fn from_home(
        state: &AppState,
        method: Method,
        path: &str,
        body: Option<&str>,
        auth: Option<(&str, &str)>,
    ) -> (StatusCode, String) {
        let mut req = Request::builder().method(method).uri(path);
        if body.is_some() {
            req = req.header(header::CONTENT_TYPE, "application/json");
        }
        if let Some((name, value)) = auth {
            req = req.header(name, value);
        }
        let req = req
            .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                [192, 168, 1, 20],
                4000,
            ))))
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_owned())))
            .unwrap();
        let res = crate::app(state.clone()).oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[tokio::test]
    async fn a_node_helps_with_ai_lyrics_from_vocals_main_isolated() {
        use djinn_store::{NewLyrics, ScannedTrack};
        let state = AppState::for_tests().await;
        admin_with_password(&state).await;
        settings::set_flag(&state.store, NODES_JOIN, true)
            .await
            .unwrap();
        send(
            &state,
            Method::POST,
            "/api/nodes/join",
            Some(JOIN),
            None,
            true,
        )
        .await;
        let id = state
            .store
            .node_by_node_id("kitchen-0001")
            .await
            .unwrap()
            .unwrap()
            .id;
        state.store.approve_node(id, 1).await.unwrap();
        let signed = format!("Node kitchen-0001:{SECRET}");
        let node = Some(("authorization", signed.as_str()));
        let me = |body: &str| -> serde_json::Value {
            serde_json::from_str::<serde_json::Value>(body).unwrap()["ai"].clone()
        };
        // Off until the admin switches it on (and lyrics listening is on).
        let (_, body) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert!(me(&body).is_null(), "{body}");
        let (status, _) = send(
            &state,
            Method::POST,
            "/api/nodes/ai/next",
            Some("{}"),
            node,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        settings::set_flag(&state.store, crate::ai_work::WORK_ON, true)
            .await
            .unwrap();
        state.store.set_node_ai(id, true, None).await.unwrap();
        let (_, body) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert_eq!(me(&body)["model"], "tiny", "nothing known about it yet");
        // It reports a decent box: a bigger model is suggested.
        let report = r#"{"phase":"ready","threads":8,"memory_mb":16000,"bench_ms":2000}"#;
        let (status, _) = send(
            &state,
            Method::PUT,
            "/api/nodes/ai/report",
            Some(report),
            node,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (_, body) = send(&state, Method::GET, "/api/nodes/me", None, node, true).await;
        assert_eq!(me(&body)["model"], "small");

        // Two songs without lyrics.
        let song = |t: &str| ScannedTrack {
            path: format!("/m/{t}.mp3"),
            title: t.into(),
            artist: Some("Band".into()),
            duration_ms: Some(60_000),
            ..Default::default()
        };
        state
            .store
            .save_scanned(&[song("One"), song("Two")])
            .await
            .unwrap();
        for row in state.store.compare_rows().await.unwrap() {
            state
                .store
                .save_read_lyrics(row.id, 1, &NewLyrics::NONE)
                .await
                .unwrap();
            state
                .store
                .save_looked_up_lyrics(row.id, None)
                .await
                .unwrap();
        }
        // The node asks first and gets a whole song.
        let (_, body) = send(
            &state,
            Method::POST,
            "/api/nodes/ai/next",
            Some(r#"{"max":1}"#),
            node,
            true,
        )
        .await;
        let first: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(first["jobs"][0]["vocals"], false, "{body}");
        // This computer's vocal stripper prepares the other, for the node
        // that is helping.
        let key = crate::ai_work::replace_key(&state, crate::ai_listener::LOCAL_KEY_NAME)
            .await
            .unwrap();
        let worker = format!("Worker {key}");
        let local = Some(("authorization", worker.as_str()));
        let (_, body) = from_home(
            &state,
            Method::POST,
            "/api/ai-work/next",
            Some(r#"{"max":1,"can_isolate":true,"role":"prepare"}"#),
            local,
        )
        .await;
        let prep: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(prep["jobs"][0]["prepare"], true, "{body}");
        let two = prep["jobs"][0]["track_id"].as_i64().unwrap();
        let (status, _) = from_home(
            &state,
            Method::POST,
            &format!("/api/ai-work/vocals/{two}"),
            Some("not flac"),
            local,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = from_home(
            &state,
            Method::POST,
            &format!("/api/ai-work/vocals/{two}"),
            Some("fLaC vocals"),
            local,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        // The node gets it as vocals, and only its holder can fetch it.
        let (_, body) = send(
            &state,
            Method::POST,
            "/api/nodes/ai/next",
            Some(r#"{"max":1}"#),
            node,
            true,
        )
        .await;
        let got: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            (
                got["jobs"][0]["track_id"].as_i64(),
                got["jobs"][0]["vocals"].as_bool()
            ),
            (Some(two), Some(true)),
            "{body}"
        );
        let (_, audio) = send(
            &state,
            Method::GET,
            &format!("/api/nodes/ai/song/{two}"),
            None,
            node,
            true,
        )
        .await;
        assert_eq!(audio, "fLaC vocals");
        let (status, _) = from_home(
            &state,
            Method::GET,
            &format!("/api/ai-work/song/{two}"),
            None,
            local,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        // Its lyrics come back; the vocals are deleted.
        let lrc = r#"{"lrc":"[ar:Band]\n[ti:Two]\n[by:lyrics-listener (AI-generated; model=tiny)]\n\n[00:01.00]hello","elapsed_ms":30000}"#;
        let (status, text) = send(
            &state,
            Method::POST,
            &format!("/api/nodes/ai/result/{two}"),
            Some(lrc),
            node,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{text}");
        assert_eq!(state.store.lyrics(two).await.unwrap().unwrap().ai, 1);
        assert!(!crate::ai_listener::dir(&state)
            .join("vocals")
            .join(format!("{two}.flac"))
            .exists());
        assert_eq!(crate::ai_work::speed_of("node:kitchen-0001"), Some(30.0));

        // The first song it took was an instrumental: marked as one.
        let one = first["jobs"][0]["track_id"].as_i64().unwrap();
        let (status, text) = send(
            &state,
            Method::POST,
            &format!("/api/nodes/ai/result/{one}"),
            Some(r#"{"error":"instrumental"}"#),
            node,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{text}");
        assert!(state.store.lyrics(one).await.unwrap().unwrap().instrumental);
        // The node is free again and asking: this computer's listener leaves
        // a new song to it (second opinions only)...
        state.store.save_scanned(&[song("Three")]).await.unwrap();
        let three = state
            .store
            .compare_rows()
            .await
            .unwrap()
            .into_iter()
            .find(|r| r.title == "Three")
            .unwrap()
            .id;
        state
            .store
            .save_read_lyrics(three, 1, &NewLyrics::NONE)
            .await
            .unwrap();
        state
            .store
            .save_looked_up_lyrics(three, None)
            .await
            .unwrap();
        let listen = Some(r#"{"max":1,"role":"listen"}"#);
        let (_, body) = from_home(&state, Method::POST, "/api/ai-work/next", listen, local).await;
        let batch: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(batch["jobs"].as_array().unwrap().len(), 0, "{body}");
        // ...unless nodes don't go first.
        settings::set_flag(&state.store, crate::ai_work::NODES_FIRST, false)
            .await
            .unwrap();
        let (_, body) = from_home(&state, Method::POST, "/api/ai-work/next", listen, local).await;
        let batch: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(batch["jobs"][0]["track_id"], three, "{body}");
    }
}
