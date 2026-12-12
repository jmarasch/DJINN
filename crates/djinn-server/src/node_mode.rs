//! Node mode: this box plays a room for a main DJINN instead of being one.
//!
//! A node keeps no library and serves no party app; phones go to Main. It
//! has its own small page (`/node`) to enter Main's address and to see how
//! pairing stands. It connects to Main over Main's encrypted connection,
//! pins Main's certificate the first time (both screens show Main's security
//! code, so a wrong server shows a wrong code), and asks to join with a
//! secret only it knows. It then checks in now and then: Main answers
//! waiting, accepted (with the room to play), or "unknown node", which after
//! being accepted means kicked: the node wipes its cache at once. Once
//! accepted, the node's page only shows status, so nobody on the network can
//! repoint it; leaving goes through Main's Kick. Before that (waiting,
//! declined, kicked) only its owner may point it at a Main: the browser
//! that set it up or paired it (`OWNER_COOKIE`), the node's own screen and
//! tray, or someone who types the owner code it shows there and on its
//! console. Only a node that's never had a Main is anyone's.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect};
use axum::routing::{get, post};
use axum::{Json, Router};
use djinn_store::Store;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Notify;

use crate::error::{ApiError, ApiResult};

/// Setting key: "node" makes this box a node at the next start.
pub const ROLE: &str = "djinn_role";
const NODE_ID: &str = "node_id";
const NODE_SECRET: &str = "node_secret";
const NODE_MAIN: &str = "node_main";
const NODE_MAIN_FP: &str = "node_main_fingerprint";
const NODE_NAME: &str = "node_name";
const NODE_STATE: &str = "node_state";
/// Who Main is (its server id) and its name on the network, from check-ins,
/// for finding it again at a new address.
const NODE_MAIN_ID: &str = "node_main_id";
const NODE_MAIN_HOST: &str = "node_main_host";
/// Addresses Main had before, newest first, one per line.
const NODE_MAIN_PAST: &str = "node_main_past";
const PAST_KEPT: usize = 5;
/// Main out of reach this long: look for it elsewhere.
const SEARCH_AFTER: Duration = Duration::from_secs(15);
/// And at most this often.
const SEARCH_EVERY: Duration = Duration::from_secs(30);
/// How long to listen for Main's announcement each time.
const LISTEN_FOR: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 6 });
/// Main's port when an address doesn't say.
const MAIN_PORT: u16 = 8066;
const CHECK_WAITING: Duration = Duration::from_secs(5);
/// Joined nodes check in often, so a setting changed on Main arrives soon.
const CHECK_JOINED: Duration = Duration::from_secs(5);

/// True if this box is set up as a node.
pub async fn is_node(store: &Store) -> anyhow::Result<bool> {
    Ok(store.get_setting(ROLE).await?.as_deref() == Some("node"))
}

/// Where a pairing stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pairing {
    /// No Main yet.
    Setup,
    /// Asking Main, or waiting for its admin.
    Waiting,
    Joined,
    /// Main's admin said no.
    Declined,
    /// Main's admin kicked this node; its cache is wiped.
    Kicked,
    /// Main answered with a different certificate than before.
    Changed,
}

impl Pairing {
    fn as_str(self) -> &'static str {
        match self {
            Pairing::Setup => "setup",
            Pairing::Waiting => "waiting",
            Pairing::Joined => "joined",
            Pairing::Declined => "declined",
            Pairing::Kicked => "kicked",
            Pairing::Changed => "changed",
        }
    }

    fn parse(text: &str) -> Pairing {
        match text {
            "waiting" => Pairing::Waiting,
            "joined" => Pairing::Joined,
            "declined" => Pairing::Declined,
            "kicked" => Pairing::Kicked,
            "changed" => Pairing::Changed,
            _ => Pairing::Setup,
        }
    }
}

/// What the node's page shows.
#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub pairing: Pairing,
    /// The DJINN this node runs, and a test build's label ("test build
    /// <commit>, <when>"; empty for a release).
    pub version: &'static str,
    pub build: &'static str,
    /// This node's name, as Main lists it.
    pub name: String,
    /// Main's address, like "https://192.168.1.10:8066".
    pub main: Option<String>,
    pub main_name: Option<String>,
    /// Main's security code (from its certificate), to compare with Main's
    /// Admin > Nodes.
    pub main_code: Option<String>,
    /// This request's code, which Main's admin sees beside it.
    pub code: Option<String>,
    pub room_id: Option<i64>,
    /// Why the last try didn't work, in words.
    pub problem: Option<String>,
    /// Playing Main's music right now.
    pub playing: bool,
    /// How closely this node's clock is known to match Main's, in ms (half
    /// the quickest round trip lately); None until matched.
    pub sync_ms: Option<f64>,
    /// Why the music isn't playing, in words.
    pub audio_problem: Option<String>,
    /// How far this node's speaker runs from Main's, in ms, as measured
    /// (late is positive).
    pub speaker_ms: Option<f64>,
    /// Speaker settings, as Main keeps them.
    pub audio: Option<crate::nodes::AudioSettings>,
    /// Main can't be reached; playing cached songs (or quiet, if there are
    /// none or the setting says stop).
    pub offline: bool,
    /// Songs in this node's cache.
    pub cached: usize,
    /// The room whose music Main sends it now.
    pub audio_room: Option<i64>,
    /// The page a plugged-in screen shows once joined (Main's TV page for
    /// this node's room).
    pub screen: Option<String>,
    /// What its screen shows (its own choice, else its room's): "status",
    /// "off" or the pages; None until Main says.
    pub shows: Option<String>,
    /// The visualizers Main says its screen draws (its own or the house's).
    pub visuals: Option<crate::visuals::Visuals>,
    /// Main DJINNs heard on the network letting nodes join, while this node
    /// hasn't got one. Other nodes don't announce this.
    pub mains: Vec<FoundMain>,
    /// Main's rooms, for the tray icon's Room menu.
    pub rooms: Vec<RoomChoice>,
    /// Stopped from the tray icon: plays nothing until it's unticked.
    pub stopped: bool,
}

/// A room on Main this node can be moved to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoomChoice {
    pub id: i64,
    pub name: String,
}

/// A main DJINN heard on the network.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FoundMain {
    pub name: String,
    /// What to enter as Main's address, like "192.168.1.10:8066".
    pub address: String,
    /// Its "Allow nodes to ask to join" is on.
    pub joining: bool,
}

/// Manage cookies: until when each works, and the address it works from.
type Managers = std::collections::HashMap<String, (std::time::Instant, Option<String>)>;

/// The node's running parts.
#[derive(Clone)]
pub struct Node {
    store: Store,
    cache_dir: Arc<PathBuf>,
    status: Arc<RwLock<Status>>,
    wake: Arc<Notify>,
    /// Main's clock minus this one (µs), and whether that's known yet.
    offset: Arc<AtomicI64>,
    clock_ready: Arc<AtomicBool>,
    /// Speaker settings from Main, for the player to follow.
    audio: Arc<tokio::sync::watch::Sender<Option<crate::nodes::AudioSettings>>>,
    /// What's coming up in Main's room, to cache.
    upcoming: Arc<Mutex<Vec<crate::nodes::Upcoming>>>,
    cache: Arc<crate::node_offline::Cache>,
    /// Main's last volume (f32 bits), for playing offline at the same level.
    volume: Arc<AtomicU32>,
    /// When music from Main last arrived (the shared clock's microseconds, 0
    /// for never). Being connected to Main's feed isn't playing: it stays
    /// open while the room is quiet.
    heard_us: Arc<std::sync::atomic::AtomicI64>,
    /// Main's song is paused: it may carry on any moment, so the box keeps
    /// itself free for it as if it played.
    held: Arc<AtomicBool>,
    /// Browsers let in to manage this node (by a link from Main's Admin >
    /// Nodes > Manage), and until when.
    /// The address each was let in from: the cookie only works from there,
    /// since the node's page is plain HTTP on the home network.
    managers: Arc<Mutex<Managers>>,
    /// Putting an update from Main in place now; and when the last try
    /// failed, so it isn't tried again on every check-in.
    updating: Arc<AtomicBool>,
    update_failed: Arc<Mutex<Option<std::time::Instant>>>,
    /// Since when Main hasn't answered check-ins, and the last search for it.
    lost_since: Arc<Mutex<Option<std::time::Instant>>>,
    searched_at: Arc<Mutex<Option<std::time::Instant>>>,
    /// What the speaker plays, measured for the screen's visualizer.
    levels: djinn_engine::Levels,
    /// Helping with AI lyrics while idle.
    ai: Arc<crate::node_ai::Helper>,
    /// Takes unsigned test builds from Main (`[node] test_builds` in its
    /// own config), not only signed releases.
    test_builds: bool,
    /// When wrong owner codes were typed lately.
    code_misses: Arc<Mutex<VecDeque<std::time::Instant>>>,
    /// The MilkDrop presets and textures Main says to keep copies of (None
    /// until a Main that says so answers).
    milk_wanted: Arc<Mutex<Option<MilkWanted>>>,
}

/// Presets, then textures, by name and version.
type MilkWanted = (Vec<crate::milkdrop::Kept>, Vec<crate::milkdrop::Kept>);

/// After a failed update, how long before trying again.
const UPDATE_RETRY: Duration = Duration::from_secs(10 * 60);

/// The cookie that says a browser may manage this node.
const MANAGE_COOKIE: &str = "djinn_node_manage";
/// How long a browser stays let in after opening a manage link.
const MANAGE_FOR: Duration = Duration::from_secs(12 * 60 * 60);

/// The cookie that says a browser owns this node: it set the node up, or
/// paired it, or was given the owner code. Only an owner (or the node's own
/// screen and tray) may point a node that hasn't joined at a Main; a node
/// that's never had one is anyone's, like a fresh install's setup page.
pub const OWNER_COOKIE: &str = "djinn_node_owner";
/// SHA-256 of each owner cookie handed out, newest first, one per line.
const NODE_OWNERS: &str = "node_owners";
const OWNERS_KEPT: usize = 8;
/// Set on the node's Dev page by its owner: "1" takes Main's unsigned test
/// builds. Never from Main: that would let Main choose the node's program.
const NODE_TEST_BUILDS: &str = "node_test_builds";
/// The owner code, shown on the node's own screen and console.
const NODE_OWNER_CODE: &str = "node_owner_code";
const CODE_LETTERS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
/// Wrong owner codes allowed in CODE_WINDOW, from anyone.
const CODE_TRIES: usize = 10;
const CODE_WINDOW: Duration = Duration::from_secs(10 * 60);

/// The node's owner code ("abcd-efgh"), made the first time.
pub async fn owner_code(store: &Store) -> anyhow::Result<String> {
    if let Some(code) = store
        .get_setting(NODE_OWNER_CODE)
        .await?
        .filter(|c| !c.is_empty())
    {
        return Ok(code);
    }
    let letters = crate::security::random_text(8, CODE_LETTERS)?;
    let code = format!("{}-{}", &letters[..4], &letters[4..]);
    store.set_setting(NODE_OWNER_CODE, &code).await?;
    Ok(code)
}

/// A new owner cookie, kept (as its hash) among the last few: the
/// Set-Cookie header value for it.
pub async fn new_owner(store: &Store) -> anyhow::Result<String> {
    let value = crate::security::random_hex(32)?;
    let hash = crate::security::hex(&Sha256::digest(value.as_bytes()));
    let kept = store.get_setting(NODE_OWNERS).await?.unwrap_or_default();
    let owners: Vec<&str> = std::iter::once(hash.as_str())
        .chain(kept.lines().filter(|l| !l.is_empty()))
        .take(OWNERS_KEPT)
        .collect();
    store.set_setting(NODE_OWNERS, &owners.join("\n")).await?;
    // Ten years: an owner is an owner until the node is set up again.
    Ok(format!(
        "{OWNER_COOKIE}={value}; HttpOnly; SameSite=Strict; Path=/; Max-Age=315360000"
    ))
}

/// Whether a code typed matches the owner code, ignoring capitals, spaces
/// and the dash.
fn same_code(typed: &str, code: &str) -> bool {
    let plain = |s: &str| -> String {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    let (typed, code) = (plain(typed), plain(code));
    !code.is_empty() && crate::security::same_secret(typed.as_bytes(), code.as_bytes())
}

impl Node {
    pub async fn new(store: Store, cache_dir: PathBuf) -> anyhow::Result<Node> {
        let name = match store.get_setting(NODE_NAME).await? {
            Some(name) if !name.is_empty() => name,
            _ => crate::go_announce::computer_name(),
        };
        let pairing = Pairing::parse(&store.get_setting(NODE_STATE).await?.unwrap_or_default());
        let main = store
            .get_setting(NODE_MAIN)
            .await?
            .filter(|m| !m.is_empty());
        let main_code = store
            .get_setting(NODE_MAIN_FP)
            .await?
            .filter(|f| !f.is_empty())
            .map(|f| crate::tls::security_code(&f));
        Ok(Node {
            store,
            cache_dir: Arc::new(cache_dir.clone()),
            status: Arc::new(RwLock::new(Status {
                version: env!("DJINN_RELEASE_VERSION"),
                build: env!("DJINN_BUILD_LABEL"),
                pairing,
                name,
                main,
                main_name: None,
                main_code,
                code: None,
                room_id: None,
                problem: None,
                playing: false,
                sync_ms: None,
                audio_problem: None,
                speaker_ms: None,
                audio: None,
                offline: false,
                cached: 0,
                audio_room: None,
                screen: None,
                shows: None,
                visuals: None,
                mains: Vec::new(),
                rooms: Vec::new(),
                stopped: false,
            })),
            wake: Arc::new(Notify::new()),
            offset: Arc::new(AtomicI64::new(0)),
            clock_ready: Arc::new(AtomicBool::new(false)),
            audio: Arc::new(tokio::sync::watch::Sender::new(None)),
            upcoming: Arc::default(),
            cache: Arc::new(crate::node_offline::Cache::new(
                cache_dir.clone(),
                crate::node_offline::CACHE_LIMIT_BYTES,
            )),
            volume: Arc::new(AtomicU32::new(1.0f32.to_bits())),
            heard_us: Arc::new(std::sync::atomic::AtomicI64::new(0)),
            held: Arc::default(),
            managers: Arc::default(),
            updating: Arc::default(),
            update_failed: Arc::default(),
            lost_since: Arc::default(),
            searched_at: Arc::default(),
            levels: djinn_engine::Levels::new(),
            ai: Arc::new(crate::node_ai::Helper::new(
                cache_dir
                    .parent()
                    .map_or_else(|| PathBuf::from("ai-listener"), |d| d.join("ai-listener")),
            )?),
            test_builds: false,
            code_misses: Arc::default(),
            milk_wanted: Arc::default(),
        })
    }

    /// Takes unsigned test builds: its config says so, or its owner switched
    /// it on on the node's Dev page.
    async fn takes_test_builds(&self) -> bool {
        self.test_builds
            || self
                .store
                .get_setting(NODE_TEST_BUILDS)
                .await
                .ok()
                .flatten()
                .as_deref()
                == Some("1")
    }

    /// Lets this node take unsigned test builds from Main.
    pub fn with_test_builds(mut self, allowed: bool) -> Self {
        self.test_builds = allowed;
        self
    }

    /// The AI lyrics helper.
    pub(crate) fn ai(&self) -> Arc<crate::node_ai::Helper> {
        Arc::clone(&self.ai)
    }

    /// Playing music, holding a paused song or drawing visuals for a screen:
    /// AI work must wait (a worker that started during a pause took the
    /// processor the song needed when it carried on). A quiet room isn't
    /// busy, though the node stays connected to Main's feed.
    pub(crate) fn busy(&self) -> bool {
        self.busy_with().is_some()
    }

    /// What keeps AI work waiting, if anything, for the node's report:
    /// "music" (Main's music is playing here), "held" (Main's song is
    /// paused), "offline" (playing its own kept songs while Main is away) or
    /// "screen" (a screen is drawing the visualizer). A screen showing the
    /// node's page with nothing playing has no sound to draw, so it doesn't
    /// hold the work.
    pub(crate) fn busy_with(&self) -> Option<&'static str> {
        let now = djinn_engine::clock::now_micros();
        if self.music_arriving(now) {
            Some("music")
        } else if self.held.load(Ordering::Acquire) {
            Some("held")
        } else if self.status().offline {
            Some("offline")
        } else if self.levels.watched(now) && self.levels.sounding(now) {
            Some("screen")
        } else {
            None
        }
    }

    /// Whether music from Main arrived in the last few seconds.
    fn music_arriving(&self, now: i64) -> bool {
        let heard = self.heard_us.load(Ordering::Acquire);
        heard != 0 && now - heard < MUSIC_GAP_US
    }

    /// The port this node's page listens on.
    pub(crate) fn port(&self) -> u16 {
        LISTEN.get().map_or(8066, std::net::SocketAddr::port)
    }

    /// Main's address, a client pinned to its certificate and this node's
    /// sign-in, once joined.
    pub(crate) async fn main_client(
        &self,
        timeout: Duration,
    ) -> Option<(String, reqwest::Client, String)> {
        let (main, pin) = self.joined_main().await?;
        let (id, secret) = self.identity().await.ok()?;
        let client =
            pinned_client_with(Some(pin), Arc::new(Mutex::new(None)), Some(timeout)).ok()?;
        Some((main, client, format!("Node {id}:{secret}")))
    }

    pub fn status(&self) -> Status {
        self.status
            .read()
            .map(|s| s.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    fn update(&self, change: impl FnOnce(&mut Status)) {
        match self.status.write() {
            Ok(mut s) => change(&mut s),
            Err(e) => change(&mut e.into_inner()),
        }
    }

    async fn set_pairing(&self, pairing: Pairing) -> anyhow::Result<()> {
        self.store.set_setting(NODE_STATE, pairing.as_str()).await?;
        self.update(|s| s.pairing = pairing);
        Ok(())
    }

    /// This node's id and secret, made the first time.
    async fn identity(&self) -> anyhow::Result<(String, String)> {
        let id = self
            .store
            .get_setting(NODE_ID)
            .await?
            .filter(|v| !v.is_empty());
        let secret = self
            .store
            .get_setting(NODE_SECRET)
            .await?
            .filter(|v| !v.is_empty());
        if let (Some(id), Some(secret)) = (id, secret) {
            return Ok((id, secret));
        }
        let id = format!("node-{}", crate::security::random_hex(8)?);
        let secret = crate::security::random_hex(32)?;
        self.store.set_setting(NODE_ID, &id).await?;
        self.store.set_setting(NODE_SECRET, &secret).await?;
        Ok((id, secret))
    }

    /// Whether this browser holds an owner cookie.
    async fn is_owner(&self, headers: &axum::http::HeaderMap) -> bool {
        let Some(value) = cookie_value(headers, OWNER_COOKIE) else {
            return false;
        };
        let hash = crate::security::hex(&Sha256::digest(value.as_bytes()));
        let kept = self
            .store
            .get_setting(NODE_OWNERS)
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        kept.lines()
            .any(|owner| crate::security::same_secret(owner.as_bytes(), hash.as_bytes()))
    }

    /// Checks a typed owner code, refusing everyone for a while after too
    /// many wrong ones.
    async fn check_code(&self, typed: &str) -> Result<(), String> {
        let now = std::time::Instant::now();
        let too_many = self.code_misses.lock().is_ok_and(|mut misses| {
            while misses.front().is_some_and(|at| now - *at > CODE_WINDOW) {
                misses.pop_front();
            }
            misses.len() >= CODE_TRIES
        });
        if too_many {
            return Err("too many wrong codes: try again in a few minutes".into());
        }
        let code = owner_code(&self.store).await.map_err(|e| e.to_string())?;
        if same_code(typed, &code) {
            return Ok(());
        }
        if let Ok(mut misses) = self.code_misses.lock() {
            misses.push_back(now);
        }
        Err("that isn't this node's code".into())
    }

    /// Points this node at a Main and asks to join. Not once joined: that
    /// goes through Main's Kick.
    pub async fn connect(&self, address: &str, name: &str) -> Result<(), String> {
        if self.status().pairing == Pairing::Joined {
            return Err("this node has joined; kick it on Main to change that".into());
        }
        let main = main_url(address).ok_or("that doesn't look like an address")?;
        let name = name.trim();
        let name = if name.is_empty() {
            crate::go_announce::computer_name()
        } else {
            name.chars().take(60).collect()
        };
        let save = async {
            self.store.set_setting(NODE_MAIN, &main).await?;
            self.store.set_setting(NODE_NAME, &name).await?;
            self.store.set_setting(NODE_MAIN_FP, "").await?;
            self.set_pairing(Pairing::Waiting).await
        };
        save.await.map_err(|e| e.to_string())?;
        self.update(|s| {
            s.main = Some(main);
            s.name = name;
            s.main_code = None;
            s.main_name = None;
            s.code = None;
            s.problem = None;
        });
        self.wake.notify_one();
        Ok(())
    }

    /// After being declined or kicked, or if Main's certificate changed:
    /// a fresh id and secret, Main's certificate learned again, and a new
    /// request.
    pub async fn ask_again(&self) -> Result<(), String> {
        let status = self.status();
        if matches!(status.pairing, Pairing::Joined | Pairing::Setup) {
            return Err("there's nothing to ask again".into());
        }
        let reset = async {
            self.store.set_setting(NODE_ID, "").await?;
            self.store.set_setting(NODE_SECRET, "").await?;
            self.store.set_setting(NODE_MAIN_FP, "").await?;
            self.set_pairing(Pairing::Waiting).await
        };
        reset.await.map_err(|e| e.to_string())?;
        self.update(|s| {
            s.main_code = None;
            s.code = None;
            s.problem = None;
        });
        self.wake.notify_one();
        Ok(())
    }

    /// Deletes every cached song.
    pub fn wipe_cache(&self) {
        wipe(&self.cache_dir);
    }

    /// Keeps the pairing going: asks, waits, checks in, and wipes the cache
    /// if kicked. Runs until the process ends.
    pub async fn run(self) {
        loop {
            let wait = match self.check().await {
                Ok(wait) => wait,
                Err(e) => {
                    tracing::warn!(error = %format!("{e:#}"), "node check failed");
                    Some(CHECK_WAITING)
                }
            };
            match wait {
                Some(wait) => {
                    let _ = tokio::time::timeout(wait, self.wake.notified()).await;
                }
                None => self.wake.notified().await,
            }
        }
    }

    /// One look at Main. Returns how long until the next, or None to wait
    /// until someone acts on the node's page.
    async fn check(&self) -> anyhow::Result<Option<Duration>> {
        let status = self.status();
        let Some(main) = status.main.clone() else {
            return Ok(None);
        };
        if !matches!(status.pairing, Pairing::Waiting | Pairing::Joined) {
            return Ok(None);
        }
        let (id, secret) = self.identity().await?;
        let pinned = self
            .store
            .get_setting(NODE_MAIN_FP)
            .await?
            .filter(|f| !f.is_empty());
        let seen = Arc::new(Mutex::new(None));
        let client = pinned_client(pinned.clone(), Arc::clone(&seen))?;
        let auth = format!("Node {id}:{secret}");

        // Already asked (and Main's certificate known): check in.
        let checked = if pinned.is_some() {
            Some(
                client
                    .get(format!("{main}/api/nodes/me"))
                    .header("authorization", &auth)
                    .header(
                        crate::nodes::NODE_VERSION_HEADER,
                        env!("DJINN_RELEASE_VERSION"),
                    )
                    .header(crate::node_builds::BUILD_HEADER, own_build().await)
                    .header(crate::nodes::NODE_LABEL_HEADER, env!("DJINN_BUILD_LABEL"))
                    .header(crate::nodes::NODE_ADDRESSES_HEADER, own_addresses())
                    .header(
                        crate::node_builds::SCHEMA_HEADER,
                        djinn_store::schema_version().to_string(),
                    )
                    .send()
                    .await,
            )
        } else {
            None
        };
        let response = match checked {
            Some(sent) => sent,
            None => {
                let body = serde_json::json!({
                    "node_id": id,
                    "name": status.name,
                    "secret": secret,
                    "version": env!("DJINN_RELEASE_VERSION"),
                    "platform": platform(),
                });
                client
                    .post(format!("{main}/api/nodes/join"))
                    .json(&body)
                    .send()
                    .await
            }
        };
        let response = match response {
            Ok(response) => response,
            Err(e) => {
                let changed = matches!((&pinned, seen.lock().ok().and_then(|s| s.clone())), (Some(p), Some(s)) if *p != s);
                // Joined, so it's Main that moved (or something else took its
                // old address): look for it, knowing it by its certificate.
                if status.pairing == Pairing::Joined {
                    if let Some(pin) = &pinned {
                        if self.search_if_due(&main, pin, changed).await? {
                            return Ok(Some(Duration::ZERO));
                        }
                    }
                }
                if changed {
                    self.set_pairing(Pairing::Changed).await?;
                    self.update(|s| {
                        s.problem = Some(
                            "Main answered with a different identity than before. If you reinstalled Main, \
                             ask to join again; otherwise something else may be answering at that address."
                                .into(),
                        )
                    });
                    return Ok(None);
                }
                self.update(|s| s.problem = Some(format!("Can't reach Main: {}", plain_error(&e))));
                return Ok(Some(CHECK_WAITING));
            }
        };
        // The certificate this connection saw; pinned from the first answer.
        if pinned.is_none() {
            if let Some(fingerprint) = seen.lock().ok().and_then(|s| s.clone()) {
                self.store.set_setting(NODE_MAIN_FP, &fingerprint).await?;
                self.update(|s| s.main_code = Some(crate::tls::security_code(&fingerprint)));
            }
        }
        let code = crate::nodes::pairing_code(&id, &crate::nodes::hash_secret(&secret));
        let http = response.status();
        if http == reqwest::StatusCode::UNAUTHORIZED {
            // Main doesn't know this node: declined while waiting, or kicked.
            self.ai.set_wanted(None);
            if status.pairing == Pairing::Joined {
                self.wipe_cache();
                self.set_pairing(Pairing::Kicked).await?;
                self.update(|s| s.problem = None);
                tracing::warn!("kicked by Main; cache wiped");
            } else {
                self.set_pairing(Pairing::Declined).await?;
                self.update(|s| s.problem = None);
            }
            return Ok(None);
        }
        if let Ok(mut lost) = self.lost_since.lock() {
            *lost = None;
        }
        let answer: serde_json::Value = response.json().await.unwrap_or_default();
        for (key, field) in [(NODE_MAIN_ID, "server_id"), (NODE_MAIN_HOST, "host")] {
            if let Some(value) = answer[field].as_str().filter(|v| !v.is_empty()) {
                if self.store.get_setting(key).await?.as_deref() != Some(value) {
                    self.store.set_setting(key, value).await?;
                }
            }
        }
        if !http.is_success() {
            let message = answer["error"]
                .as_str()
                .unwrap_or("Main said no")
                .to_owned();
            self.update(|s| {
                s.code = Some(code.clone());
                s.problem = Some(message);
            });
            // Asking again later (joining may be turned on meanwhile) is
            // only a fresh join if nothing was pinned yet.
            if http != reqwest::StatusCode::UPGRADE_REQUIRED {
                self.store.set_setting(NODE_MAIN_FP, "").await?;
            }
            return Ok(Some(CHECK_WAITING));
        }
        let joined = answer["status"].as_str() == Some("approved");
        if joined && status.pairing != Pairing::Joined {
            self.set_pairing(Pairing::Joined).await?;
            tracing::info!(main = %main, "joined Main");
        }
        self.update(|s| {
            s.code = Some(code);
            s.problem = None;
            if let Some(name) = answer["server_name"].as_str() {
                s.main_name = Some(name.to_owned());
            }
            if let Some(room) = answer["room_id"].as_i64() {
                s.room_id = Some(room);
            }
            s.audio_room = answer["audio_room"].as_i64();
            s.screen = answer["screen"].as_str().map(str::to_owned);
            s.shows = answer["shows"].as_str().map(str::to_owned);
            s.visuals = serde_json::from_value(answer["visuals"].clone()).ok();
            s.rooms = serde_json::from_value(answer["rooms"].clone()).unwrap_or_default();
        });
        if answer.get("milkdrop").is_some() {
            let wanted = (
                serde_json::from_value(answer["milkdrop"].clone()).unwrap_or_default(),
                serde_json::from_value(answer["milkdrop_textures"].clone()).unwrap_or_default(),
            );
            if let Ok(mut milk) = self.milk_wanted.lock() {
                *milk = Some(wanted);
            }
        }
        if let Ok(mut page) = MAIN_PAGE.lock() {
            *page = self
                .status()
                .main
                .filter(|_| joined)
                .map(|m| browser_page(&m));
        }
        if let Some(menu) = ROOM_MENU.get() {
            let status = self.status();
            let rooms = status
                .rooms
                .iter()
                .map(|r| (r.id, r.name.clone()))
                .collect();
            menu.set(rooms, status.room_id);
            if let Some(own) = answer.pointer("/audio/screen").and_then(|s| s.as_str()) {
                menu.set_screen(own);
            }
        }
        if let Ok(upcoming) =
            serde_json::from_value::<Vec<crate::nodes::Upcoming>>(answer["upcoming"].clone())
        {
            if let Ok(mut list) = self.upcoming.lock() {
                *list = upcoming;
            }
        }
        if let Ok(audio) =
            serde_json::from_value::<crate::nodes::AudioSettings>(answer["audio"].clone())
        {
            if self.status().audio.as_ref() != Some(&audio) {
                self.update(|s| s.audio = Some(audio.clone()));
                self.audio.send_replace(Some(audio));
            }
        }
        self.ai.set_wanted(
            serde_json::from_value(answer["ai"].clone())
                .ok()
                .filter(|_| joined),
        );
        if let Ok(update) =
            serde_json::from_value::<crate::node_builds::NodeUpdate>(answer["update"].clone())
        {
            self.start_update(update);
        }
        Ok(Some(if joined { CHECK_JOINED } else { CHECK_WAITING }))
    }

    /// Main didn't answer at `main`. Once it's been gone SEARCH_AFTER (or
    /// straight away when something else answered there), and not more
    /// often than SEARCH_EVERY, looks for it: its announcement on the
    /// network, the addresses it had before, its name. Only an answer with
    /// the pinned certificate counts. True if it was found (and saved).
    async fn search_if_due(&self, main: &str, pin: &str, now: bool) -> anyhow::Result<bool> {
        let started = std::time::Instant::now();
        let lost = self
            .lost_since
            .lock()
            .map(|mut l| *l.get_or_insert(started))
            .unwrap_or(started);
        let due = now || started.duration_since(lost) >= SEARCH_AFTER;
        let recent = self
            .searched_at
            .lock()
            .ok()
            .and_then(|s| *s)
            .is_some_and(|at| at.elapsed() < SEARCH_EVERY);
        if !due || (recent && !now) {
            return Ok(false);
        }
        if let Ok(mut at) = self.searched_at.lock() {
            *at = Some(started);
        }
        self.update(|s| {
            s.problem = Some("Can't reach Main; looking for it on the network...".into())
        });
        let id = self
            .store
            .get_setting(NODE_MAIN_ID)
            .await?
            .unwrap_or_default();
        let host = self
            .store
            .get_setting(NODE_MAIN_HOST)
            .await?
            .unwrap_or_default();
        let past = self
            .store
            .get_setting(NODE_MAIN_PAST)
            .await?
            .unwrap_or_default();
        let heard = tokio::task::spawn_blocking(|| announced_mains(LISTEN_FOR))
            .await
            .unwrap_or_default();
        let candidates = search_order(main, &id, &heard, &past, &host);
        for candidate in candidates {
            if self.main_answers(&candidate, pin).await {
                tracing::info!(from = %main, to = %candidate, "found Main at a new address");
                self.store.set_setting(NODE_MAIN, &candidate).await?;
                self.store
                    .set_setting(NODE_MAIN_PAST, &remember_past(&past, main))
                    .await?;
                if let Ok(mut lost) = self.lost_since.lock() {
                    *lost = None;
                }
                self.update(|s| {
                    s.main = Some(candidate.clone());
                    s.problem = None;
                });
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Takes a newer DJINN from Main: checks it's a signed release (or a
    /// test build this node allows), downloads it over the pinned
    /// connection, checks its sum, puts it in place and starts again.
    fn start_update(&self, update: crate::node_builds::NodeUpdate) {
        let recently_failed = self
            .update_failed
            .lock()
            .ok()
            .and_then(|failed| *failed)
            .is_some_and(|at| at.elapsed() < UPDATE_RETRY);
        if recently_failed || self.updating.swap(true, Ordering::AcqRel) {
            return;
        }
        let node = self.clone();
        tokio::spawn(async move {
            tracing::info!(version = %update.version, "updating from Main");
            if let Err(e) = node.put_update_in_place(&update).await {
                tracing::warn!(error = %e, "couldn't update from Main");
                if let Ok(mut failed) = node.update_failed.lock() {
                    *failed = Some(std::time::Instant::now());
                }
                node.updating.store(false, Ordering::Release);
            }
        });
    }

    async fn put_update_in_place(
        &self,
        update: &crate::node_builds::NodeUpdate,
    ) -> Result<(), String> {
        crate::node_builds::may_install(
            update,
            env!("DJINN_RELEASE_VERSION"),
            &platform(),
            self.takes_test_builds().await,
        )?;
        let (main, pin) = self
            .joined_main()
            .await
            .ok_or("this node hasn't joined a main DJINN")?;
        let (id, secret) = self.identity().await.map_err(|e| e.to_string())?;
        let client =
            pinned_client(Some(pin), Arc::new(Mutex::new(None))).map_err(|e| e.to_string())?;
        let bytes = client
            .get(format!("{main}/api/nodes/me/build"))
            .header("authorization", format!("Node {id}:{secret}"))
            .header(
                crate::nodes::NODE_VERSION_HEADER,
                env!("DJINN_RELEASE_VERSION"),
            )
            .header(crate::node_builds::BUILD_HEADER, own_build().await)
            .header(
                crate::node_builds::SCHEMA_HEADER,
                djinn_store::schema_version().to_string(),
            )
            .timeout(Duration::from_secs(600))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| format!("download from Main failed: {}", plain_error(&e)))?
            .bytes()
            .await
            .map_err(|e| format!("download from Main failed: {}", plain_error(&e)))?;
        let got = crate::security::hex(&Sha256::digest(&bytes));
        if got != update.sha256 {
            return Err("the download doesn't match what Main said it was".into());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let new = exe.with_file_name("djinn.update");
        std::fs::write(&new, &bytes).map_err(|e| format!("can't save it: {e}"))?;
        crate::update::replace(&exe, &new).map_err(|e| {
            let _ = std::fs::remove_file(&new);
            format!("can't put it in place: {e}")
        })?;
        tracing::info!(version = %update.version, "updated from Main; starting again");
        start_again();
        Ok(())
    }
}

/// How long without music from Main before the node counts as quiet.
const MUSIC_GAP_US: i64 = 4_000_000;

/// How long Main's music may be gone before playing from the cache (a
/// shorter blip just waits).
const OFFLINE_AFTER: Duration = Duration::from_secs(6);
/// Clock samples kept: the quickest round trip among them gives the offset.
const CLOCK_SAMPLES: usize = 10;
const CLOCK_EVERY: Duration = Duration::from_secs(1);
/// Samples before the clock counts as matched.
const CLOCK_READY: usize = 4;

impl Node {
    /// Main's address and its pinned certificate, once joined.
    async fn joined_main(&self) -> Option<(String, String)> {
        if self.status().pairing != Pairing::Joined {
            return None;
        }
        let main = self.status().main?;
        let pin = self
            .store
            .get_setting(NODE_MAIN_FP)
            .await
            .ok()
            .flatten()
            .filter(|f| !f.is_empty())?;
        Some((main, pin))
    }

    /// Keeps `offset` (Main's clock minus this one) current while joined:
    /// asks Main the time every second and believes the quickest answers,
    /// whose network delay is smallest and most even.
    async fn run_clock(self) {
        let mut samples: VecDeque<(i64, i64)> = VecDeque::new();
        loop {
            let Some((main, pin)) = self.joined_main().await else {
                samples.clear();
                self.clock_ready.store(false, Ordering::Release);
                self.update(|s| s.sync_ms = None);
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            };
            let client = match pinned_client(Some(pin), Arc::new(Mutex::new(None))) {
                Ok(client) => client,
                Err(_) => {
                    tokio::time::sleep(CLOCK_EVERY).await;
                    continue;
                }
            };
            // Quick ones while starting, then steady.
            let wait = if samples.len() < CLOCK_READY {
                Duration::from_millis(150)
            } else {
                CLOCK_EVERY
            };
            let t0 = djinn_engine::clock::now_micros();
            let answer = client.get(format!("{main}/api/nodes/clock")).send().await;
            let t1 = djinn_engine::clock::now_micros();
            let main_now = match answer {
                Ok(r) if r.status().is_success() => r
                    .json::<serde_json::Value>()
                    .await
                    .ok()
                    .and_then(|v| v["now_us"].as_i64()),
                _ => None,
            };
            if let Some(main_now) = main_now {
                let rtt = t1 - t0;
                samples.push_back((main_now - (t0 + t1) / 2, rtt));
                while samples.len() > CLOCK_SAMPLES {
                    samples.pop_front();
                }
                if let Some(&(offset, rtt)) = samples.iter().min_by_key(|s| s.1) {
                    self.offset.store(offset, Ordering::Release);
                    if samples.len() >= CLOCK_READY {
                        self.clock_ready.store(true, Ordering::Release);
                    }
                    self.update(|s| s.sync_ms = Some(rtt as f64 / 2000.0));
                }
            }
            tokio::time::sleep(wait).await;
        }
    }

    /// Plays Main's music while joined, reconnecting when the feed drops.
    async fn run_audio(self) {
        let mut player: Option<Players> = None;
        let mut offline: Option<crate::node_offline::OfflinePlayer> = None;
        let mut lost_since: Option<std::time::Instant> = None;
        loop {
            let Some((main, pin)) = self.joined_main().await else {
                player = None;
                offline = None;
                lost_since = None;
                self.update(|s| {
                    s.playing = false;
                    s.offline = false;
                });
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            };
            if MUSIC_STOPPED.load(Ordering::Acquire) {
                // Stopped from the tray: nothing plays, Main's or cached.
                player = None;
                offline = None;
                lost_since = None;
                self.update(|s| {
                    s.playing = false;
                    s.offline = false;
                    s.stopped = true;
                });
                tokio::time::sleep(Duration::from_millis(500)).await;
                continue;
            }
            if self.status().stopped {
                self.update(|s| s.stopped = false);
            }
            if offline.is_some() || self.status().offline {
                // Back to Main's music as soon as it answers.
                if !self.main_answers(&main, &pin).await {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    continue;
                }
                offline = None;
                lost_since = None;
                tracing::info!("Main is back; following it again");
                self.update(|s| s.offline = false);
            }
            if !self.clock_ready.load(Ordering::Acquire) {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
            let listened = self.listen(&main, &pin, &mut player).await;
            // Main says again whether it's paused when the node reconnects.
            self.held.store(false, Ordering::Release);
            match listened {
                Ok(()) => lost_since = None,
                Err(e) => {
                    tracing::debug!(error = %format!("{e:#}"), "node audio stopped");
                    lost_since.get_or_insert_with(std::time::Instant::now);
                    self.update(|s| {
                        s.playing = false;
                        s.audio_problem = Some(format!("{e:#}"));
                    });
                }
            }
            // Gone a while (not just a blip): play from the cache.
            if lost_since.is_some_and(|since| since.elapsed() >= OFFLINE_AFTER) {
                player = None;
                offline = self.go_offline();
                self.update(|s| s.offline = true);
                tracing::warn!(playing = offline.is_some(), "Main can't be reached");
                continue;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }

    /// True if Main answers right now.
    async fn main_answers(&self, main: &str, pin: &str) -> bool {
        let Ok(client) = pinned_client_with(
            Some(pin.to_owned()),
            Arc::new(Mutex::new(None)),
            Some(Duration::from_secs(3)),
        ) else {
            return false;
        };
        client
            .get(format!("{main}/api/nodes/clock"))
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
    }

    /// Starts playing what was coming up from the cache, then stops or
    /// keeps going as Main's setting for this node says. None if there's
    /// nothing to play.
    fn go_offline(&self) -> Option<crate::node_offline::OfflinePlayer> {
        let upcoming = self.upcoming.lock().map(|u| u.clone()).unwrap_or_default();
        let first = crate::node_offline::coming_up(&self.cache, &upcoming);
        let audio = self.status().audio;
        let keep_going = audio.as_ref().is_some_and(|a| a.offline == "cached");
        if first.is_empty() && !keep_going {
            return None;
        }
        let volume = f32::from_bits(self.volume.load(Ordering::Acquire));
        match crate::node_offline::OfflinePlayer::start(
            48_000,
            audio.as_ref(),
            volume,
            first,
            keep_going,
            self.cache.files(),
        ) {
            Ok(player) => Some(player),
            Err(e) => {
                self.update(|s| s.audio_problem = Some(format!("can't play cached songs: {e:#}")));
                None
            }
        }
    }

    /// Keeps copies of what's coming up in Main's room, while joined.
    async fn run_cache(self) {
        loop {
            if let Some((main, pin)) = self.joined_main().await {
                let upcoming = self.upcoming.lock().map(|u| u.clone()).unwrap_or_default();
                for song in &upcoming {
                    if !self.cache.has(song) {
                        if let Err(e) = self.fetch(&main, &pin, song).await {
                            tracing::debug!(error = %format!("{e:#}"), song = song.id, "couldn't cache a song");
                            break;
                        }
                    }
                    self.cache.touch(song);
                }
                let keep: Vec<PathBuf> = upcoming.iter().map(|s| self.cache.path(s)).collect();
                let cache = Arc::clone(&self.cache);
                let count = tokio::task::spawn_blocking(move || {
                    cache.trim(&keep);
                    cache.files().len()
                })
                .await
                .unwrap_or(0);
                self.update(|s| s.cached = count);
            }
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
    }

    /// Where copies of Main's installed MilkDrop presets and their textures
    /// are kept (inside the cache, so a kicked node loses them too).
    fn milk_dir(&self) -> PathBuf {
        self.cache_dir.join("milkdrop")
    }

    /// Keeps copies of the MilkDrop presets installed on Main and the
    /// textures they use, so the screen draws them without asking Main
    /// (and while Main is away).
    async fn run_milkdrop(self) {
        loop {
            let wanted = self.milk_wanted.lock().ok().and_then(|w| w.clone());
            if let Some((presets, textures)) = wanted {
                if let Some((main, client, auth)) = self.main_client(Duration::from_secs(60)).await
                {
                    let dir = self.milk_dir();
                    let fetch = |path: String| {
                        let request = client
                            .get(format!("{main}{path}"))
                            .header("authorization", auth.clone());
                        async move {
                            let answer = request.send().await?.error_for_status()?;
                            anyhow::Ok(answer.bytes().await?.to_vec())
                        }
                    };
                    if let Err(e) = keep_milkdrop(&dir, &presets, &textures, fetch).await {
                        tracing::debug!(error = %format!("{e:#}"), "couldn't copy MilkDrop presets");
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(15)).await;
        }
    }

    /// Downloads one song into the cache.
    async fn fetch(
        &self,
        main: &str,
        pin: &str,
        song: &crate::nodes::Upcoming,
    ) -> anyhow::Result<()> {
        use futures_util::StreamExt;
        use tokio::io::AsyncWriteExt;
        let (id, secret) = self.identity().await?;
        let client = pinned_client_with(Some(pin.to_owned()), Arc::new(Mutex::new(None)), None)?;
        let response = client
            .get(format!("{main}/api/nodes/song/{}", song.id))
            .header("authorization", format!("Node {id}:{secret}"))
            .send()
            .await?;
        if !response.status().is_success() {
            anyhow::bail!("Main answered {}", response.status());
        }
        let partial = self.cache.partial(song);
        let mut file = tokio::fs::File::create(&partial).await?;
        let mut body = response.bytes_stream();
        while let Some(chunk) = body.next().await {
            file.write_all(&chunk?).await?;
        }
        file.flush().await?;
        drop(file);
        tokio::fs::rename(&partial, self.cache.path(song)).await?;
        Ok(())
    }

    /// One connection to Main's feed, until it ends.
    async fn listen(
        &self,
        main: &str,
        pin: &str,
        player: &mut Option<Players>,
    ) -> anyhow::Result<()> {
        use futures_util::StreamExt;
        let (id, secret) = self.identity().await?;
        let client = pinned_client_with(Some(pin.to_owned()), Arc::new(Mutex::new(None)), None)?;
        let response = client
            .get(format!("{main}/api/nodes/stream"))
            .header("authorization", format!("Node {id}:{secret}"))
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("can't reach Main: {}", plain_error(&e)))?;
        if !response.status().is_success() {
            anyhow::bail!("Main refused the music ({})", response.status());
        }
        let rate: u32 = response
            .headers()
            .get("x-djinn-rate")
            .and_then(|v| v.to_str().ok()?.parse().ok())
            .unwrap_or(48_000);
        let mut settings_rx = self.audio.subscribe();
        let audio = settings_rx.borrow_and_update().clone();
        let wanted = devices_of(audio.as_ref());
        if player
            .as_ref()
            .is_none_or(|p| p.rate != rate || p.wanted != wanted)
        {
            *player = None;
            let mut list = Vec::new();
            for (index, device) in wanted.iter().cloned().enumerate() {
                let offset = Arc::clone(&self.offset);
                let settings = output_settings(audio.as_ref(), index);
                // Only the first speaker's measurements draw the visualizer.
                let levels = if index == 0 {
                    self.levels.clone()
                } else {
                    djinn_engine::Levels::new()
                };
                let started = tokio::task::spawn_blocking(move || {
                    djinn_engine::NodePlayer::start(device, rate, settings, offset, levels)
                })
                .await?;
                if index == 0 {
                    self.report_speakers(main, pin).await;
                }
                match started {
                    Ok(p) => list.push((index, p)),
                    Err(e) if index == 0 => {
                        anyhow::bail!("can't open this computer's speakers: {e}")
                    }
                    // The others are skipped (a Bluetooth speaker that's
                    // off, say); the rest still play.
                    Err(e) => {
                        tracing::warn!(output = index + 1, error = %e, "can't open one of this node's speakers");
                        self.update(|s| {
                            s.audio_problem =
                                Some(format!("can't open speaker {}: {e}", index + 1));
                        });
                    }
                }
            }
            *player = Some(Players { rate, wanted, list });
        }
        self.update(|s| {
            s.playing = true;
            if player
                .as_ref()
                .is_none_or(|p| p.list.len() == p.wanted.len())
            {
                s.audio_problem = None;
            }
        });
        let room = (self.status().room_id, self.status().audio_room);
        let mut buffer = Vec::new();
        let mut body = response.bytes_stream();
        while let Some(chunk) = body.next().await {
            let chunk = chunk
                .map_err(|e| anyhow::anyhow!("the music from Main stopped: {}", plain_error(&e)))?;
            buffer.extend_from_slice(&chunk);
            let pieces = crate::node_audio::decode(&mut buffer)
                .ok_or_else(|| anyhow::anyhow!("Main sent something odd"))?;
            if settings_rx.has_changed().unwrap_or(false) {
                let audio = settings_rx.borrow_and_update().clone();
                if player
                    .as_ref()
                    .is_some_and(|p| p.wanted != devices_of(audio.as_ref()))
                {
                    // Other speakers: open them on the next connection.
                    *player = None;
                    break;
                }
                if let Some(p) = player.as_ref() {
                    for (index, one) in &p.list {
                        one.set(output_settings(audio.as_ref(), *index))?;
                    }
                }
            }
            if let Some(p) = player.as_ref() {
                for piece in pieces {
                    if matches!(piece.mark, djinn_engine::Mark::Audio { .. }) {
                        self.heard_us
                            .store(djinn_engine::clock::now_micros().max(1), Ordering::Release);
                    }
                    match piece.mark {
                        djinn_engine::Mark::Volume(v) => {
                            self.volume.store(v.to_bits(), Ordering::Release);
                        }
                        djinn_engine::Mark::Pause => self.held.store(true, Ordering::Release),
                        djinn_engine::Mark::Resume | djinn_engine::Mark::Flush => {
                            self.held.store(false, Ordering::Release);
                        }
                        djinn_engine::Mark::Audio { .. } => {}
                    }
                    for (_, one) in &p.list {
                        one.piece(piece.clone())?;
                    }
                }
                if let Some((_, first)) = p.list.first() {
                    let error = first.error_ms();
                    self.update(|s| s.speaker_ms = Some(error));
                }
            }
            if self.status().pairing != Pairing::Joined || MUSIC_STOPPED.load(Ordering::Acquire) {
                *player = None;
                break;
            }
            // Moved to another room on Main: take that room's music.
            if (self.status().room_id, self.status().audio_room) != room {
                break;
            }
        }
        self.update(|s| s.playing = false);
        Ok(())
    }
}

impl Node {
    /// Tells Main which speakers this box has, so Admin can offer them.
    async fn report_speakers(&self, main: &str, pin: &str) {
        let Ok(devices) = tokio::task::spawn_blocking(djinn_engine::output_devices).await else {
            return;
        };
        let devices: Vec<serde_json::Value> = devices
            .unwrap_or_default()
            .into_iter()
            .map(|d| serde_json::json!({ "id": d.id, "name": d.name, "is_default": d.is_default }))
            .collect();
        let Ok((id, secret)) = self.identity().await else {
            return;
        };
        let Ok(client) = pinned_client(Some(pin.to_owned()), Arc::new(Mutex::new(None))) else {
            return;
        };
        let _ = client
            .post(format!("{main}/api/nodes/me/devices"))
            .header("authorization", format!("Node {id}:{secret}"))
            .json(&serde_json::json!({ "devices": devices }))
            .send()
            .await;
    }

    /// Sends settings changed on this node's page to Main, which keeps them.
    /// Asks Main whether a manage link is real and for this node; if so,
    /// lets the browser in and gives back its cookie value.
    async fn let_in(&self, token: &str, from: Option<String>) -> Result<String, String> {
        let (main, pin) = self
            .joined_main()
            .await
            .ok_or("this node hasn't joined a main DJINN")?;
        let (id, secret) = self.identity().await.map_err(|e| e.to_string())?;
        let client =
            pinned_client(Some(pin), Arc::new(Mutex::new(None))).map_err(|e| e.to_string())?;
        let response = client
            .post(format!("{main}/api/nodes/me/manage-check"))
            .header("authorization", format!("Node {id}:{secret}"))
            .json(&serde_json::json!({ "token": token }))
            .send()
            .await
            .map_err(|e| format!("can't reach Main: {}", plain_error(&e)))?;
        if !response.status().is_success() {
            return Err("that link has expired or was already used: open Manage again".into());
        }
        let cookie = crate::security::random_hex(16).map_err(|e| e.to_string())?;
        if let Ok(mut managers) = self.managers.lock() {
            let now = std::time::Instant::now();
            managers.retain(|_, (until, _)| *until > now);
            managers.insert(cookie.clone(), (now + MANAGE_FOR, from));
        }
        Ok(cookie)
    }

    /// Whether this request comes from a browser let in to manage the node.
    fn managing(&self, headers: &axum::http::HeaderMap) -> bool {
        let Some(cookie) = cookie_value(headers, MANAGE_COOKIE) else {
            return false;
        };
        let now = std::time::Instant::now();
        let from = peer_of(headers);
        self.managers.lock().is_ok_and(|managers| {
            managers
                .get(&cookie)
                .is_some_and(|(until, at)| *until > now && *at == from)
        })
    }

    async fn save_audio(&self, audio: &crate::nodes::AudioSettings) -> Result<(), String> {
        let (main, pin) = self
            .joined_main()
            .await
            .ok_or("this node hasn't joined a main DJINN")?;
        let (id, secret) = self.identity().await.map_err(|e| e.to_string())?;
        let client =
            pinned_client(Some(pin), Arc::new(Mutex::new(None))).map_err(|e| e.to_string())?;
        let response = client
            .put(format!("{main}/api/nodes/me/audio"))
            .header("authorization", format!("Node {id}:{secret}"))
            .json(audio)
            .send()
            .await
            .map_err(|e| format!("can't reach Main: {}", plain_error(&e)))?;
        if !response.status().is_success() {
            let answer: serde_json::Value = response.json().await.unwrap_or_default();
            return Err(answer["error"]
                .as_str()
                .unwrap_or("Main refused")
                .to_owned());
        }
        self.update(|s| s.audio = Some(audio.clone()));
        self.audio.send_replace(Some(audio.clone()));
        Ok(())
    }
}

/// Listens for main DJINNs on the network whenever `wanted` says so, telling
/// `publish` the list as it changes. Runs on its own thread, for good.
fn browse_mains(wanted: impl Fn() -> bool, publish: impl Fn(Vec<FoundMain>)) {
    loop {
        if !wanted() {
            std::thread::sleep(Duration::from_secs(5));
            continue;
        }
        let browsing = mdns_sd::ServiceDaemon::new().and_then(|daemon| {
            let events = daemon.browse(crate::go_announce::MAIN_SERVICE)?;
            Ok((daemon, events))
        });
        let (daemon, events) = match browsing {
            Ok(browsing) => browsing,
            Err(e) => {
                tracing::debug!(error = %e, "can't listen for main DJINNs");
                std::thread::sleep(Duration::from_secs(30));
                continue;
            }
        };
        let mut found = std::collections::BTreeMap::new();
        while wanted() && !events.is_disconnected() {
            match events.recv_timeout(Duration::from_secs(1)) {
                Ok(mdns_sd::ServiceEvent::ServiceResolved(service)) => {
                    let addresses: Vec<std::net::Ipv4Addr> = service
                        .get_addresses_v4()
                        .into_iter()
                        .filter_map(|ip| ip.to_string().parse().ok())
                        .collect();
                    let Some(ip) = best_address(&addresses) else {
                        continue;
                    };
                    let name = service
                        .get_property_val_str("name")
                        .map_or_else(|| ip.to_string(), str::to_owned);
                    let address = format!("{ip}:{}", service.get_port());
                    let joining = service.get_property_val_str("join") == Some("1");
                    found.insert(
                        service.get_fullname().to_owned(),
                        FoundMain {
                            name,
                            address,
                            joining,
                        },
                    );
                }
                Ok(mdns_sd::ServiceEvent::ServiceRemoved(_, fullname)) => {
                    found.remove(&fullname);
                }
                _ => continue,
            }
            publish(found.values().cloned().collect());
        }
        let _ = daemon.shutdown();
        publish(Vec::new());
    }
}

impl Node {
    /// Listens for main DJINNs while this node has none.
    fn find_mains(self) {
        let looking = self.clone();
        browse_mains(
            move || !matches!(looking.status().pairing, Pairing::Joined | Pairing::Waiting),
            move |list| self.update(|s| s.mains = list),
        );
    }
}

/// While nobody has set up this DJINN, listens for main DJINNs, so the
/// first-start page can ask whether this box is meant as a node for one.
pub fn find_mains_during_setup(state: crate::state::AppState) {
    let handle = tokio::runtime::Handle::current();
    let store = state.store.clone();
    let spawned = std::thread::Builder::new()
        .name("djinn-find-mains".to_owned())
        .spawn(move || {
            browse_mains(
                move || !handle.block_on(store.admin_exists()).unwrap_or(true),
                move |list| {
                    if let Ok(mut found) = state.found_mains.lock() {
                        *found = list;
                    }
                },
            );
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't listen for main DJINNs");
    }
}

/// The SHA-256 of this program's own file, worked out once: Main tells
/// builds apart by it, since a test build keeps the version number.
async fn own_build() -> String {
    static OWN: tokio::sync::OnceCell<String> = tokio::sync::OnceCell::const_new();
    OWN.get_or_init(|| async {
        tokio::task::spawn_blocking(|| {
            std::env::current_exe()
                .and_then(std::fs::read)
                .map(|bytes| crate::security::hex(&Sha256::digest(&bytes)))
                .unwrap_or_default()
        })
        .await
        .unwrap_or_default()
    })
    .await
    .clone()
}

/// Main DJINNs announcing themselves right now, listened to for `wait`:
/// (server id, "ip:port").
fn announced_mains(wait: Duration) -> Vec<(String, String)> {
    let Ok(daemon) = mdns_sd::ServiceDaemon::new() else {
        return Vec::new();
    };
    let Ok(events) = daemon.browse(crate::go_announce::MAIN_SERVICE) else {
        let _ = daemon.shutdown();
        return Vec::new();
    };
    let until = std::time::Instant::now() + wait;
    let mut found = Vec::new();
    while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
        match events.recv_timeout(left) {
            Ok(mdns_sd::ServiceEvent::ServiceResolved(service)) => {
                let addresses: Vec<std::net::Ipv4Addr> = service
                    .get_addresses_v4()
                    .into_iter()
                    .filter_map(|ip| ip.to_string().parse().ok())
                    .collect();
                if let Some(ip) = best_address(&addresses) {
                    let id = service
                        .get_property_val_str("id")
                        .unwrap_or_default()
                        .to_owned();
                    found.push((id, format!("{ip}:{}", service.get_port())));
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = daemon.shutdown();
    found
}

/// This node's own home-network addresses for a check-in. Main sees only
/// where the check-in seems to come from, which a router, NAT or VPN in
/// between can change.
fn own_addresses() -> String {
    crate::banner::lan_addresses()
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// Where to look for Main, as URLs, most likely first and without the
/// address that just failed: what announces itself with Main's id (any
/// main DJINN when the id isn't known yet), then the addresses it had
/// before, then its name on the network.
fn search_order(
    failed: &str,
    id: &str,
    heard: &[(String, String)],
    past: &str,
    host: &str,
) -> Vec<String> {
    let announced = heard
        .iter()
        .filter(|(heard_id, _)| id.is_empty() || heard_id == id)
        .map(|(_, address)| address.as_str());
    let named = (!host.is_empty()).then(|| format!("{host}.local"));
    let mut order: Vec<String> = Vec::new();
    for typed in announced.chain(past.lines()).chain(named.as_deref()) {
        if let Some(url) = main_url(typed) {
            if url != failed && !order.contains(&url) {
                order.push(url);
            }
        }
    }
    order
}

/// The past addresses with `left` added at the front, newest first.
fn remember_past(past: &str, left: &str) -> String {
    std::iter::once(left)
        .chain(past.lines().filter(|p| *p != left && !p.is_empty()))
        .take(PAST_KEPT)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The address a server is most likely reachable at: a home network's
/// before a container's or VPN's.
fn best_address(addresses: &[std::net::Ipv4Addr]) -> Option<std::net::Ipv4Addr> {
    let rank = |ip: &std::net::Ipv4Addr| match ip.octets() {
        [192, 168, ..] => 0,
        [10, ..] => 1,
        [172, ..] => 2,
        _ => 3,
    };
    addresses
        .iter()
        .filter(|ip| !ip.is_loopback() && !ip.is_link_local())
        .min_by_key(|ip| rank(ip))
        .copied()
}

/// The speakers a node plays to: one player each, all fed the same music
/// (each keeps in step with Main's clock on its own, whatever its device's
/// own clock does).
struct Players {
    rate: u32,
    /// The devices asked for (None for the system default), first speaker
    /// first; what's compared to see if they changed.
    wanted: Vec<Option<String>>,
    /// The ones that opened, with their place in `wanted`.
    list: Vec<(usize, djinn_engine::NodePlayer)>,
}

/// The devices the settings ask for: the first speaker, then any others.
fn devices_of(audio: Option<&crate::nodes::AudioSettings>) -> Vec<Option<String>> {
    match audio {
        Some(a) => std::iter::once(a.device.clone())
            .chain(a.outputs.iter().map(|o| o.device.clone()))
            .collect(),
        None => vec![None],
    }
}

/// The settings for speaker `index` (0 is the first): the node's shared
/// equalizer and mode, with that speaker's own delay and trim.
fn output_settings(
    audio: Option<&crate::nodes::AudioSettings>,
    index: usize,
) -> djinn_engine::NodeSettings {
    let mut settings = node_settings(audio);
    if let Some(output) = audio.and_then(|a| index.checked_sub(1).and_then(|i| a.outputs.get(i))) {
        settings.delay_ms = output.delay_ms.clamp(0, 2000) as u32;
        settings.trim = output.trim.clamp(0.0, 1.0) as f32;
    }
    settings
}

/// The player's settings from Main's.
fn node_settings(audio: Option<&crate::nodes::AudioSettings>) -> djinn_engine::NodeSettings {
    match audio {
        Some(a) => djinn_engine::NodeSettings {
            delay_ms: a.delay_ms.clamp(0, 2000) as u32,
            trim: a.trim.clamp(0.0, 1.0) as f32,
            equalizer: a.equalizer.engine_config(),
            free_run: a.free_run,
        },
        None => djinn_engine::NodeSettings {
            trim: 1.0,
            ..djinn_engine::NodeSettings::default()
        },
    }
}

/// The error's own words, without reqwest's long chain.
fn plain_error(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "it didn't answer in time".into()
    } else if e.is_connect() {
        "nothing answered at that address".into()
    } else {
        e.to_string()
    }
}

/// This computer's system and processor, as nodes tell Main ("linux-aarch64").
fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Main's base URL from what was typed: "192.168.1.10", "djinn.local:8066",
/// "http://..." all become "https://host:port" (nodes always encrypt).
pub fn main_url(typed: &str) -> Option<String> {
    let rest = typed.trim().trim_end_matches('/');
    let rest = rest
        .strip_prefix("https://")
        .or_else(|| rest.strip_prefix("http://"))
        .unwrap_or(rest);
    let host_port = rest.split('/').next()?;
    if host_port.is_empty() || host_port.contains(char::is_whitespace) {
        return None;
    }
    let has_port = match host_port.rsplit_once(':') {
        // An IPv6 address in brackets has colons of its own.
        Some((host, port)) => {
            !host.ends_with(':')
                && port.parse::<u16>().is_ok()
                && (!host.contains(':') || host.ends_with(']'))
        }
        None => false,
    };
    Some(if has_port {
        format!("https://{host_port}")
    } else {
        format!("https://{host_port}:{MAIN_PORT}")
    })
}

fn wipe(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let removed = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            if let Err(e) = removed {
                tracing::error!(path = %path.display(), error = %e, "couldn't wipe a cached file");
            }
        }
    }
}

/// Accepts Main's certificate if it's the pinned one, or (the first time,
/// nothing pinned) whatever it is, noting what it saw. The handshake's
/// signatures are still checked, so whoever answers must hold the
/// certificate's key.
#[derive(Debug)]
struct Pin {
    expected: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pin {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let fingerprint = crate::security::hex(&Sha256::digest(end_entity.as_ref()));
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(fingerprint.clone());
        }
        match &self.expected {
            Some(expected) if *expected != fingerprint => {
                Err(rustls::Error::General("Main's certificate changed".into()))
            }
            _ => Ok(ServerCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn pinned_client(
    expected: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
) -> anyhow::Result<reqwest::Client> {
    pinned_client_with(expected, seen, Some(Duration::from_secs(15)))
}

/// A pinned client; `timeout` None for the live audio, which never ends
/// (a stalled read still fails after a while).
fn pinned_client_with(
    expected: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
    timeout: Option<Duration>,
) -> anyhow::Result<reqwest::Client> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pin {
            expected,
            seen,
            provider,
        }))
        .with_no_client_auth();
    let builder = reqwest::Client::builder()
        .use_preconfigured_tls(config)
        .connect_timeout(Duration::from_secs(10))
        .user_agent(concat!("DJINN-node/", env!("CARGO_PKG_VERSION")));
    let builder = match timeout {
        Some(timeout) => builder.timeout(timeout),
        None => builder.read_timeout(Duration::from_secs(10)),
    };
    Ok(builder.build()?)
}

// --- The node's page ---

pub fn router(node: Node) -> Router {
    Router::new()
        .route("/", get(|| async { Redirect::to("/node") }))
        // A plugged-in screen: the node's page (pairing codes) until it
        // joins, then Main's TV page for its room.
        .route("/screen", get(|| async { Redirect::to("/node?screen=1") }))
        .route("/api/node/status", get(status))
        .route("/api/node/join", get(join_code))
        .route("/api/node/join/qr.svg", get(join_qr))
        .route("/api/node/connect", post(connect))
        .route("/api/node/ask-again", post(ask_again))
        .route("/api/node/owner", get(owner_state).post(become_owner))
        .route("/api/node/dev", get(dev_options).put(set_dev_options))
        .route("/api/node/audio", get(get_audio).put(put_audio))
        .route(
            "/api/node/manage",
            get(manage_state).post(manage).delete(stop_managing),
        )
        .route("/api/node/diagnostics", get(diagnostics))
        .route("/api/node/log", get(log_lines))
        .route("/api/node/log/file", get(log_file))
        .route("/api/node/restart", post(restart))
        .route("/api/node/reboot", post(reboot))
        .route("/api/node/levels", get(levels))
        .route("/api/node/milkdrop", get(milkdrop_list))
        .route("/api/node/milkdrop/{name}", get(milkdrop_text))
        .route("/api/node/milkdrop-textures", get(milkdrop_textures))
        .route("/api/node/milkdrop-textures/{name}", get(milkdrop_texture))
        // The AI lyrics helper's worker, passed on to Main.
        .route("/api/ai-work/next", post(crate::node_ai::next))
        .route("/api/ai-work/song/{id}", get(crate::node_ai::song))
        .route("/api/ai-work/result/{id}", post(crate::node_ai::result))
        .fallback(crate::web::static_handler)
        .layer(axum::middleware::from_fn(crate::security::same_origin))
        .layer(axum::middleware::from_fn(node_headers))
        .layer(axum::middleware::from_fn(note_peer))
        .with_state(node)
}

/// Where the node's page notes the address a request came from, for the
/// manage cookie. Whatever a browser sent under this name is dropped first.
const PEER_HEADER: &str = "x-djinn-node-peer";

async fn note_peer(
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    request.headers_mut().remove(PEER_HEADER);
    let peer = request
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip().to_canonical().to_string());
    if let Some(value) = peer.and_then(|p| axum::http::HeaderValue::from_str(&p).ok()) {
        request.headers_mut().insert(PEER_HEADER, value);
    }
    next.run(request).await
}

fn peer_of(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get(PEER_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

/// The same security headers as Main's pages, with the node's own policy.
/// A node never sits behind a proxy's HTTPS, so no HSTS.
async fn node_headers(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let path = request.uri().path().to_owned();
    let mut response = next.run(request).await;
    crate::security::set_page_headers(
        response.headers_mut(),
        &path,
        crate::security::NODE_CSP,
        false,
    );
    response
}

/// The sound as this node's speaker plays it, for the screen's visualizer
/// (`node_audio::levels_events`). Nothing private, so no sign-in.
async fn levels(
    State(node): State<Node>,
    axum::extract::Query(query): axum::extract::Query<LevelsQuery>,
) -> axum::response::sse::Sse<
    impl futures_util::Stream<Item = Result<axum::response::sse::Event, std::convert::Infallible>>,
> {
    crate::node_audio::levels_events(node.levels, query.full)
}

/// The MilkDrop presets installed on Main, for the screen settings here
/// (the copies kept here while Main is away).
async fn milkdrop_list(State(node): State<Node>) -> axum::response::Response {
    let answer = from_main(&node, "/api/nodes/milkdrop".to_owned()).await;
    if answer.status().is_success() {
        return answer;
    }
    let kept = read_kept(&node.milk_dir());
    let list: Vec<serde_json::Value> = kept
        .presets
        .keys()
        .map(|name| serde_json::json!({ "name": name, "group": "", "bytes": 0, "installed": true }))
        .collect();
    axum::Json(list).into_response()
}

/// The textures kept here (Main's, until the first copies are made).
async fn milkdrop_textures(State(node): State<Node>) -> axum::response::Response {
    let kept = read_kept(&node.milk_dir());
    if kept.textures.is_empty() {
        return from_main(&node, "/api/nodes/milkdrop-textures".to_owned()).await;
    }
    let list: Vec<serde_json::Value> = kept
        .textures
        .iter()
        .map(|(name, version)| serde_json::json!({ "name": name, "bytes": 0, "version": version }))
        .collect();
    axum::Json(list).into_response()
}

/// A texture: the copy kept here, else Main's.
async fn milkdrop_texture(
    State(node): State<Node>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> axum::response::Response {
    if !crate::milkdrop::name_ok(&name) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let dir = node.milk_dir().join("textures");
    if let Some((bytes, kind)) = kept_texture(&dir, &name) {
        return (
            [
                (axum::http::header::CONTENT_TYPE, kind),
                (axum::http::header::CACHE_CONTROL, "no-cache"),
            ],
            bytes,
        )
            .into_response();
    }
    from_main(
        &node,
        format!("/api/nodes/milkdrop-textures/{}", url_part(&name)),
    )
    .await
}

/// An added MilkDrop preset's text from Main, for this node's screen.
async fn milkdrop_text(
    State(node): State<Node>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> axum::response::Response {
    if !crate::milkdrop::name_ok(&name) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let copy = node.milk_dir().join("presets").join(format!("{name}.milk"));
    if let Ok(bytes) = std::fs::read(&copy) {
        return (
            [
                (
                    axum::http::header::CONTENT_TYPE,
                    "text/plain; charset=utf-8",
                ),
                (axum::http::header::CACHE_CONTROL, "no-cache"),
            ],
            String::from_utf8_lossy(&bytes).into_owned(),
        )
            .into_response();
    }
    from_main(&node, format!("/api/nodes/milkdrop/{}", url_part(&name))).await
}

/// A name as one part of an address.
fn url_part(name: &str) -> String {
    name.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// What's kept in the MilkDrop copies' folder: each preset's and texture's
/// version, as Main gave it.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
struct KeptMilk {
    presets: std::collections::BTreeMap<String, String>,
    textures: std::collections::BTreeMap<String, String>,
}

const KEPT_MILK: &str = "kept.json";
/// The biggest copy taken (a texture is at most a few MB).
const MAX_MILK_COPY: usize = 16 * 1024 * 1024;

fn read_kept(dir: &Path) -> KeptMilk {
    std::fs::read(dir.join(KEPT_MILK))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write_kept(dir: &Path, kept: &KeptMilk) -> std::io::Result<()> {
    let partial = dir.join(format!("{KEPT_MILK}.part"));
    std::fs::write(&partial, serde_json::to_vec(kept)?)?;
    std::fs::rename(partial, dir.join(KEPT_MILK))
}

/// A kept texture's bytes and type, found by name (any case).
fn kept_texture(dir: &Path, name: &str) -> Option<(Vec<u8>, &'static str)> {
    for (ext, kind) in [("png", "image/png"), ("jpg", "image/jpeg")] {
        let entries = std::fs::read_dir(dir).ok()?;
        let found = entries.flatten().find(|e| {
            e.file_name()
                .to_str()
                .and_then(|f| f.strip_suffix(&format!(".{ext}")))
                .is_some_and(|stem| stem.eq_ignore_ascii_case(name))
        });
        if let Some(entry) = found {
            return Some((std::fs::read(entry.path()).ok()?, kind));
        }
    }
    None
}

/// Brings the copies in line with what Main lists: fetches new and changed
/// ones with `fetch` (a path on Main to its bytes), and removes the rest.
async fn keep_milkdrop<F, Fut>(
    dir: &Path,
    presets: &[crate::milkdrop::Kept],
    textures: &[crate::milkdrop::Kept],
    fetch: F,
) -> anyhow::Result<()>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<Vec<u8>>>,
{
    let preset_dir = dir.join("presets");
    let texture_dir = dir.join("textures");
    std::fs::create_dir_all(&preset_dir)?;
    std::fs::create_dir_all(&texture_dir)?;
    let mut kept = read_kept(dir);
    let before = serde_json::to_vec(&kept)?;
    // Gone from Main's list: removed here.
    kept.presets.retain(|name, _| {
        let wanted = presets.iter().any(|p| &p.name == name);
        if !wanted {
            let _ = std::fs::remove_file(preset_dir.join(format!("{name}.milk")));
        }
        wanted
    });
    kept.textures.retain(|name, _| {
        let wanted = textures.iter().any(|t| &t.name == name);
        if !wanted {
            for ext in ["png", "jpg"] {
                let _ = std::fs::remove_file(texture_dir.join(format!("{name}.{ext}")));
            }
        }
        wanted
    });
    for preset in presets {
        if !crate::milkdrop::name_ok(&preset.name)
            || kept.presets.get(&preset.name) == Some(&preset.version)
        {
            continue;
        }
        let bytes = fetch(format!("/api/nodes/milkdrop/{}", url_part(&preset.name))).await?;
        if bytes.len() > MAX_MILK_COPY {
            continue;
        }
        let partial = preset_dir.join(format!(".{}.part", preset.name));
        std::fs::write(&partial, &bytes)?;
        std::fs::rename(&partial, preset_dir.join(format!("{}.milk", preset.name)))?;
        kept.presets
            .insert(preset.name.clone(), preset.version.clone());
        write_kept(dir, &kept)?;
    }
    for texture in textures {
        if !crate::milkdrop::name_ok(&texture.name)
            || kept.textures.get(&texture.name) == Some(&texture.version)
        {
            continue;
        }
        let bytes = fetch(format!(
            "/api/nodes/milkdrop-textures/{}",
            url_part(&texture.name)
        ))
        .await?;
        if bytes.len() > MAX_MILK_COPY {
            continue;
        }
        let ext = if bytes.starts_with(b"\x89PNG") {
            "png"
        } else {
            "jpg"
        };
        for old in ["png", "jpg"] {
            let _ = std::fs::remove_file(texture_dir.join(format!("{}.{old}", texture.name)));
        }
        let partial = texture_dir.join(format!(".{}.part", texture.name));
        std::fs::write(&partial, &bytes)?;
        std::fs::rename(
            &partial,
            texture_dir.join(format!("{}.{ext}", texture.name)),
        )?;
        kept.textures
            .insert(texture.name.clone(), texture.version.clone());
        write_kept(dir, &kept)?;
    }
    if serde_json::to_vec(&kept)? != before {
        write_kept(dir, &kept)?;
    }
    Ok(())
}

/// Passes a small read on to Main over the pinned connection.
async fn from_main(node: &Node, path: String) -> axum::response::Response {
    let Some((main, client, auth)) = node.main_client(Duration::from_secs(10)).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let answer = client
        .get(format!("{main}{path}"))
        .header("authorization", auth)
        .send()
        .await;
    let Ok(answer) = answer else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    let status = StatusCode::from_u16(answer.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let kind = answer
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("text/plain; charset=utf-8")
        .to_owned();
    match answer.bytes().await {
        Ok(body) if body.len() <= MAX_MILK_COPY => (
            status,
            [
                (axum::http::header::CONTENT_TYPE, kind),
                (axum::http::header::CACHE_CONTROL, "no-cache".to_owned()),
            ],
            body,
        )
            .into_response(),
        _ => StatusCode::BAD_GATEWAY.into_response(),
    }
}

#[derive(Deserialize)]
struct LevelsQuery {
    /// Every sample of the sound too, for MilkDrop presets.
    #[serde(default)]
    full: bool,
}

#[derive(Serialize)]
struct NodeAudioView {
    audio: Option<crate::nodes::AudioSettings>,
    speakers: Vec<serde_json::Value>,
}

/// This node's speaker settings and its speakers, for its page.
async fn get_audio(State(node): State<Node>) -> Json<NodeAudioView> {
    let speakers = tokio::task::spawn_blocking(djinn_engine::output_devices)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default()
        .into_iter()
        .map(|d| serde_json::json!({ "id": d.id, "name": d.name, "is_default": d.is_default }))
        .collect();
    Json(NodeAudioView {
        audio: node.status().audio,
        speakers,
    })
}

/// A cookie's value from a request.
fn cookie_value(headers: &axum::http::HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_owned())
}

#[derive(Serialize)]
struct ManageState {
    managing: bool,
}

async fn manage_state(
    State(node): State<Node>,
    headers: axum::http::HeaderMap,
) -> Json<ManageState> {
    Json(ManageState {
        managing: node.managing(&headers),
    })
}

#[derive(Deserialize)]
struct ManageBody {
    token: String,
}

/// Opening a manage link from Main: checked with Main, then this browser
/// may manage the node for a while.
async fn manage(
    State(node): State<Node>,
    headers: axum::http::HeaderMap,
    Json(body): Json<ManageBody>,
) -> ApiResult<axum::response::Response> {
    let cookie = node
        .let_in(&body.token, peer_of(&headers))
        .await
        .map_err(|e| ApiError::new(StatusCode::FORBIDDEN, e))?;
    let set = format!(
        "{MANAGE_COOKIE}={cookie}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}",
        MANAGE_FOR.as_secs()
    );
    Ok((
        StatusCode::NO_CONTENT,
        [(axum::http::header::SET_COOKIE, set)],
    )
        .into_response())
}

/// Exit node management: this browser isn't let in any more.
async fn stop_managing(
    State(node): State<Node>,
    headers: axum::http::HeaderMap,
) -> axum::response::Response {
    if let Some(cookie) = cookie_value(&headers, MANAGE_COOKIE) {
        if let Ok(mut managers) = node.managers.lock() {
            managers.remove(&cookie);
        }
    }
    let clear = format!("{MANAGE_COOKIE}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0");
    (
        StatusCode::NO_CONTENT,
        [(axum::http::header::SET_COOKIE, clear)],
    )
        .into_response()
}

/// Logs, diagnostics and restarting are for a browser managing the node.
fn must_manage(node: &Node, headers: &axum::http::HeaderMap) -> ApiResult<()> {
    if node.managing(headers) {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "open this page from the main DJINN's Admin > Nodes > Manage",
        ))
    }
}

/// When this node's program started, for its uptime.
static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
/// Where the node's page listens, for its addresses.
static LISTEN: std::sync::OnceLock<std::net::SocketAddr> = std::sync::OnceLock::new();

/// What a node can say about itself, for finding out what's wrong.
#[derive(Serialize)]
struct Diagnostics {
    version: &'static str,
    /// The start of this program's SHA-256 (test builds share a version).
    build: String,
    /// "test <commit> ..." for a test build, empty for releases.
    label: &'static str,
    platform: String,
    uptime_secs: u64,
    addresses: Vec<String>,
    threads: usize,
    /// 0 to 1, over a moment.
    cpu_busy: Option<f32>,
    memory_total: Option<u64>,
    memory_available: Option<u64>,
    disk_total: Option<u64>,
    disk_available: Option<u64>,
    cached_songs: usize,
    cached_bytes: u64,
    /// The log's recording level.
    log_level: &'static str,
    /// This computer lets DJINN restart it (`djinn_platform::power`).
    can_reboot: bool,
}

async fn diagnostics(
    State(node): State<Node>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Diagnostics>> {
    must_manage(&node, &headers)?;
    let build = own_build().await;
    let cache_dir = node.cache_dir.as_ref().clone();
    let listen = LISTEN.get().copied();
    let found = tokio::task::spawn_blocking(move || {
        let before = djinn_platform::system::cpu_times();
        std::thread::sleep(Duration::from_millis(250));
        let after = djinn_platform::system::cpu_times();
        let cpu_busy = before.zip(after).and_then(|(b, a)| a.busy_since(&b));
        let files: Vec<u64> = std::fs::read_dir(&cache_dir)
            .map(|dir| {
                dir.flatten()
                    .filter_map(|e| e.metadata().ok())
                    .filter(std::fs::Metadata::is_file)
                    .map(|m| m.len())
                    .collect()
            })
            .unwrap_or_default();
        (
            cpu_busy,
            djinn_platform::system::memory(),
            djinn_platform::system::disk(&cache_dir),
            files,
            listen.map(crate::banner::urls).unwrap_or_default(),
            djinn_platform::power::can_reboot(),
        )
    })
    .await
    .map_err(anyhow::Error::from)?;
    let (cpu_busy, memory, disk, files, addresses, can_reboot) = found;
    Ok(Json(Diagnostics {
        version: env!("CARGO_PKG_VERSION"),
        build: build.chars().take(12).collect(),
        label: env!("DJINN_BUILD_LABEL"),
        platform: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        uptime_secs: STARTED.get().map_or(0, |s| s.elapsed().as_secs()),
        addresses,
        threads: std::thread::available_parallelism().map_or(1, std::num::NonZero::get),
        cpu_busy,
        memory_total: memory.map(|m| m.total),
        memory_available: memory.map(|m| m.available),
        disk_total: disk.map(|d| d.total),
        disk_available: disk.map(|d| d.available),
        cached_songs: files.len(),
        cached_bytes: files.iter().sum(),
        log_level: crate::logs::record_level(),
        can_reboot,
    }))
}

#[derive(Deserialize)]
struct LogQuery {
    level: Option<String>,
    search: Option<String>,
}

/// The node's latest log lines, newest last.
async fn log_lines(
    State(node): State<Node>,
    headers: axum::http::HeaderMap,
    Query(query): Query<LogQuery>,
) -> ApiResult<Json<Vec<String>>> {
    must_manage(&node, &headers)?;
    Ok(Json(crate::logs::recent(
        query.level.as_deref(),
        query.search.as_deref(),
        500,
    )))
}

/// The node's log file (its last few megabytes) to save.
async fn log_file(
    State(node): State<Node>,
    headers: axum::http::HeaderMap,
) -> ApiResult<axum::response::Response> {
    must_manage(&node, &headers)?;
    let text = match crate::logs::file() {
        Some(path) => tokio::task::spawn_blocking(move || {
            crate::system_api::file_tail(&path, crate::system_api::LOG_DOWNLOAD_BYTES)
        })
        .await
        .map_err(anyhow::Error::from)??,
        None => crate::logs::all(),
    };
    let name = format!(
        "attachment; filename=\"djinn-node-{}.log\"",
        node.status()
            .name
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
    );
    Ok((
        [
            (
                axum::http::header::CONTENT_TYPE,
                "text/plain; charset=utf-8".to_owned(),
            ),
            (axum::http::header::CONTENT_DISPOSITION, name),
        ],
        text,
    )
        .into_response())
}

/// Starts the node's program again.
async fn restart(
    State(node): State<Node>,
    headers: axum::http::HeaderMap,
) -> ApiResult<StatusCode> {
    must_manage(&node, &headers)?;
    tracing::info!("restarting, as asked on the node's page");
    tokio::spawn(async move {
        // Let the answer go out first.
        tokio::time::sleep(Duration::from_millis(300)).await;
        start_again();
    });
    Ok(StatusCode::ACCEPTED)
}

/// Restarts the whole computer, for a sound card or driver that hung where
/// restarting DJINN doesn't help.
async fn reboot(State(node): State<Node>, headers: axum::http::HeaderMap) -> ApiResult<StatusCode> {
    must_manage(&node, &headers)?;
    let allowed = tokio::task::spawn_blocking(djinn_platform::power::can_reboot)
        .await
        .unwrap_or(false);
    if !allowed {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "this computer doesn't let DJINN restart it; restart it by hand (sudo reboot)",
        ));
    }
    tracing::warn!("restarting the computer, as asked on the node's page");
    tokio::spawn(async move {
        // Let the answer go out first.
        tokio::time::sleep(Duration::from_millis(300)).await;
        if let Ok(Err(e)) = tokio::task::spawn_blocking(djinn_platform::power::reboot).await {
            tracing::warn!(error = %e, "couldn't restart the computer");
        }
    });
    Ok(StatusCode::ACCEPTED)
}

async fn put_audio(
    State(node): State<Node>,
    headers: axum::http::HeaderMap,
    Json(body): Json<crate::nodes::AudioSettings>,
) -> ApiResult<StatusCode> {
    if !node.managing(&headers) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "open this page from the main DJINN's Admin > Nodes > Manage to change settings",
        ));
    }
    node.save_audio(&body)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn status(State(node): State<Node>) -> Json<Status> {
    Json(node.status())
}

#[derive(Deserialize)]
struct Connect {
    address: String,
    #[serde(default)]
    name: String,
}

/// A request from this computer itself: its own screen, tray or a browser
/// on it, by a loopback connection with a loopback name (so a web page
/// whose name was pointed at 127.0.0.1 doesn't count).
struct Here(bool);

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for Here {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _: &S,
    ) -> Result<Self, Self::Rejection> {
        let loopback = parts
            .extensions
            .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
            .is_some_and(|peer| peer.0.ip().to_canonical().is_loopback());
        let host = parts
            .headers
            .get(axum::http::header::HOST)
            .and_then(|h| h.to_str().ok())
            .unwrap_or_default();
        let name = match host.rsplit_once(':') {
            Some((name, port)) if port.parse::<u16>().is_ok() => name,
            _ => host,
        };
        let local_name = matches!(name, "localhost" | "127.0.0.1" | "[::1]");
        Ok(Here(loopback && local_name))
    }
}

/// Only an owner, or the node itself, may point a node that has had a Main
/// somewhere else: anyone else on the network could take it over.
async fn must_own(node: &Node, here: &Here, headers: &axum::http::HeaderMap) -> ApiResult<()> {
    if here.0 || node.is_owner(headers).await {
        return Ok(());
    }
    Err(ApiError::new(
        StatusCode::FORBIDDEN,
        "only this node's owner can do that: use the browser that set it up, \
         the node's own screen, or enter the code the node shows",
    ))
}

/// A response with the node's status, and an owner cookie for a browser
/// that hasn't got one (so whoever paired the node can change it later).
async fn status_for_owner(
    node: &Node,
    headers: &axum::http::HeaderMap,
) -> ApiResult<axum::response::Response> {
    let status = Json(node.status());
    if node.is_owner(headers).await {
        return Ok(status.into_response());
    }
    let cookie = new_owner(&node.store).await?;
    Ok(([(axum::http::header::SET_COOKIE, cookie)], status).into_response())
}

async fn connect(
    State(node): State<Node>,
    here: Here,
    headers: axum::http::HeaderMap,
    Json(body): Json<Connect>,
) -> ApiResult<axum::response::Response> {
    if node.status().pairing != Pairing::Setup {
        must_own(&node, &here, &headers).await?;
    }
    node.connect(&body.address, &body.name)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e))?;
    status_for_owner(&node, &headers).await
}

async fn ask_again(
    State(node): State<Node>,
    here: Here,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Status>> {
    must_own(&node, &here, &headers).await?;
    node.ask_again()
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(node.status()))
}

#[derive(Serialize)]
struct OwnerState {
    /// This browser may point the node at a Main.
    owner: bool,
    /// The owner code, only for the node's own screen.
    code: Option<String>,
}

async fn owner_state(
    State(node): State<Node>,
    here: Here,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<OwnerState>> {
    let code = if here.0 {
        Some(owner_code(&node.store).await?)
    } else {
        None
    };
    Ok(Json(OwnerState {
        owner: here.0 || node.is_owner(&headers).await,
        code,
    }))
}

/// The node's Dev page: options only for testing, for its owner only.
#[derive(Serialize, Deserialize)]
struct DevOptions {
    /// Take Main's unsigned test builds.
    test_builds: bool,
    /// The config file already says so (the switch can't turn it off).
    #[serde(default)]
    test_builds_in_config: bool,
}

async fn dev_options(
    State(node): State<Node>,
    here: Here,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<DevOptions>> {
    must_own(&node, &here, &headers).await?;
    let on = node.store.get_setting(NODE_TEST_BUILDS).await?.as_deref() == Some("1");
    Ok(Json(DevOptions {
        test_builds: on,
        test_builds_in_config: node.test_builds,
    }))
}

async fn set_dev_options(
    State(node): State<Node>,
    here: Here,
    headers: axum::http::HeaderMap,
    Json(body): Json<DevOptions>,
) -> ApiResult<Json<DevOptions>> {
    must_own(&node, &here, &headers).await?;
    node.store
        .set_setting(NODE_TEST_BUILDS, if body.test_builds { "1" } else { "" })
        .await?;
    if body.test_builds {
        tracing::warn!("this node now takes unsigned test builds from its main DJINN");
    } else {
        tracing::info!("this node takes only signed releases again");
    }
    // A test build turned down a moment ago can come now.
    if let Ok(mut failed) = node.update_failed.lock() {
        *failed = None;
    }
    dev_options(State(node), here, headers).await
}

#[derive(Deserialize)]
struct OwnerBody {
    code: String,
}

/// The owner code typed: this browser becomes an owner.
async fn become_owner(
    State(node): State<Node>,
    Json(body): Json<OwnerBody>,
) -> ApiResult<axum::response::Response> {
    node.check_code(&body.code)
        .await
        .map_err(|e| ApiError::new(StatusCode::FORBIDDEN, e))?;
    let cookie = new_owner(&node.store).await?;
    Ok((
        StatusCode::NO_CONTENT,
        [(axum::http::header::SET_COOKIE, cookie)],
    )
        .into_response())
}

/// "Stop" ticked in the tray icon.
static MUSIC_STOPPED: AtomicBool = AtomicBool::new(false);
/// The tray icon's Room menu, kept current from each check-in.
static ROOM_MENU: std::sync::OnceLock<djinn_platform::tray::RoomMenu> = std::sync::OnceLock::new();
/// Rooms picked in the tray icon, for `serve`'s task to tell Main.
static ROOM_PICKS: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<i64>> =
    std::sync::OnceLock::new();
/// Screens picked in the tray icon (the setting), for `serve`'s task to tell Main.
static SCREEN_PICKS: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<String>> =
    std::sync::OnceLock::new();

/// Sets what this node's screen shows on Main, from the tray icon's Screen
/// menu (`djinn_platform::tray::SCREEN_CHOICES`).
pub fn pick_screen(index: usize) {
    if let (Some(picks), Some((value, _))) = (
        SCREEN_PICKS.get(),
        djinn_platform::tray::SCREEN_CHOICES.get(index),
    ) {
        let _ = picks.send((*value).to_owned());
    }
}

/// The main DJINN's page for a browser, once joined.
static MAIN_PAGE: Mutex<Option<String>> = Mutex::new(None);

/// Where the tray icon's "Open main DJINN" goes: Main's address over plain
/// HTTP (its port answers both), since a browser would balk at the
/// certificate this node pins.
pub fn main_page() -> Option<String> {
    MAIN_PAGE.lock().ok()?.clone()
}

fn browser_page(main: &str) -> String {
    match main.strip_prefix("https://") {
        Some(rest) => format!("http://{rest}"),
        None => main.to_owned(),
    }
}

/// Stops (or plays again) the music on this node, from the tray icon.
pub fn stop_music(stop: bool) {
    tracing::info!(stop, "music on this node stopped or started from the tray");
    MUSIC_STOPPED.store(stop, Ordering::Release);
}

/// Moves this node to `room` on Main, from the tray icon.
pub fn pick_room(room: i64) {
    if let Some(picks) = ROOM_PICKS.get() {
        let _ = picks.send(room);
    }
}

/// Keeps the tray icon's Room menu current.
pub fn show_rooms_in(menu: djinn_platform::tray::RoomMenu) {
    let _ = ROOM_MENU.set(menu);
}

impl Node {
    /// Tells Main to move this node to `room`, then checks in at once.
    async fn move_to_room(&self, room: i64) -> anyhow::Result<()> {
        let (main, pin) = self
            .joined_main()
            .await
            .ok_or_else(|| anyhow::anyhow!("not joined to a main DJINN"))?;
        let (id, secret) = self.identity().await?;
        let client = pinned_client(Some(pin), Arc::new(Mutex::new(None)))?;
        let response = client
            .put(format!("{main}/api/nodes/me/room"))
            .header("authorization", format!("Node {id}:{secret}"))
            .json(&serde_json::json!({ "room_id": room }))
            .send()
            .await?;
        anyhow::ensure!(
            response.status().is_success(),
            "Main said {}",
            response.status()
        );
        self.wake.notify_one();
        Ok(())
    }

    /// Tells Main what this node's screen shows (empty: follow the room),
    /// then checks in at once so the screen changes.
    async fn set_screen(&self, screen: &str) -> anyhow::Result<()> {
        let (main, pin) = self
            .joined_main()
            .await
            .ok_or_else(|| anyhow::anyhow!("not joined to a main DJINN"))?;
        let (id, secret) = self.identity().await?;
        let client = pinned_client(Some(pin), Arc::new(Mutex::new(None)))?;
        let response = client
            .put(format!("{main}/api/nodes/me/screen"))
            .header("authorization", format!("Node {id}:{secret}"))
            .json(&serde_json::json!({ "screen": screen }))
            .send()
            .await?;
        anyhow::ensure!(
            response.status().is_success(),
            "Main said {}",
            response.status()
        );
        self.wake.notify_one();
        Ok(())
    }

    /// The link guests scan to join the party in this node's room, from Main.
    async fn join_url(&self) -> anyhow::Result<String> {
        let (main, pin) = self
            .joined_main()
            .await
            .ok_or_else(|| anyhow::anyhow!("this node hasn't joined a main DJINN"))?;
        let room = self.status().room_id.unwrap_or(djinn_store::MAIN_ROOM);
        let client = pinned_client(Some(pin), Arc::new(Mutex::new(None)))?;
        let answer: serde_json::Value = client
            .get(format!("{main}/api/join?room={room}"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        answer["url"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow::anyhow!("Main sent no join link"))
    }
}

#[derive(Serialize)]
struct JoinCode {
    url: String,
    room: Option<String>,
}

/// The party's join link for this node's room, and the room's name.
async fn join_code(State(node): State<Node>) -> ApiResult<Json<JoinCode>> {
    let url = node
        .join_url()
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, format!("{e:#}")))?;
    let status = node.status();
    let room = status
        .rooms
        .iter()
        .find(|r| Some(r.id) == status.room_id)
        .map(|r| r.name.clone());
    Ok(Json(JoinCode { url, room }))
}

async fn join_qr(State(node): State<Node>) -> ApiResult<impl axum::response::IntoResponse> {
    let url = node
        .join_url()
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, format!("{e:#}")))?;
    Ok((
        [(axum::http::header::CONTENT_TYPE, "image/svg+xml")],
        crate::api::qr_svg(&url)?,
    ))
}

/// Asks the node to stop, set by `serve`.
static STOP: std::sync::OnceLock<Arc<tokio::sync::Notify>> = std::sync::OnceLock::new();
/// Start the program again once stopped (after an update, or asked to).
static RESTART: AtomicBool = AtomicBool::new(false);

/// Stops the node and starts its program again. Shutting down first
/// matters on Windows, where starting again only starts a second copy: the
/// first has to let go of the port and the database for it.
fn start_again() {
    RESTART.store(true, Ordering::Release);
    if let Some(stop) = STOP.get() {
        stop.notify_one();
    }
}

/// Runs this box as a node until `stop` notifies (the tray, Ctrl+C,
/// SIGTERM) or it starts itself again.
pub async fn serve(
    store: Store,
    db_path: &Path,
    listen: std::net::SocketAddr,
    test_builds: bool,
    stop: Arc<tokio::sync::Notify>,
    until: impl std::future::Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let _ = STOP.set(Arc::clone(&stop));
    let cache_dir = db_path
        .parent()
        .map_or_else(|| PathBuf::from("node-cache"), |dir| dir.join("node-cache"));
    std::fs::create_dir_all(&cache_dir)?;
    STARTED.get_or_init(std::time::Instant::now);
    let _ = LISTEN.set(listen);
    let node = Node::new(store.clone(), cache_dir)
        .await?
        .with_test_builds(test_builds);
    if test_builds {
        tracing::warn!("this node takes unsigned test builds from its main DJINN");
    }
    tokio::spawn(node.clone().run());
    tokio::spawn(node.clone().run_clock());
    tokio::spawn(node.clone().run_audio());
    tokio::spawn(node.clone().run_cache());
    tokio::spawn(node.clone().run_milkdrop());
    tokio::spawn(crate::node_ai::run(node.clone(), node.ai()));
    let (picks, mut picked) = tokio::sync::mpsc::unbounded_channel();
    let _ = ROOM_PICKS.set(picks);
    let mover = node.clone();
    tokio::spawn(async move {
        while let Some(room) = picked.recv().await {
            match mover.move_to_room(room).await {
                Ok(()) => tracing::info!(room, "moved to another room from the tray"),
                Err(e) => tracing::warn!(error = %format!("{e:#}"), "couldn't change rooms"),
            }
        }
    });
    let (screen_picks, mut screen_picked) = tokio::sync::mpsc::unbounded_channel();
    let _ = SCREEN_PICKS.set(screen_picks);
    let changer = node.clone();
    tokio::spawn(async move {
        while let Some(screen) = screen_picked.recv().await {
            match changer.set_screen(&screen).await {
                Ok(()) => tracing::info!(%screen, "screen changed from the tray"),
                Err(e) => tracing::warn!(error = %format!("{e:#}"), "couldn't change the screen"),
            }
        }
    });
    let browsing = node.clone();
    std::thread::Builder::new()
        .name("djinn-find-mains".to_owned())
        .spawn(move || browsing.find_mains())?;
    let listener = crate::bind(listen).await?;
    tracing::info!(%listen, "running as a node; its page is at /node");
    // A page left open on the node (its live updates never end) would keep
    // a graceful shutdown waiting for ever, and an old copy running beside
    // the new one after an update; so open connections get a few seconds.
    let ending = Arc::new(Notify::new());
    let signal = Arc::clone(&ending);
    let serving = std::future::IntoFuture::into_future(
        axum::serve(
            listener,
            router(node).into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            until.await;
            signal.notify_one();
        }),
    );
    tokio::select! {
        served = serving => served?,
        () = async {
            ending.notified().await;
            tokio::time::sleep(Duration::from_secs(3)).await;
        } => tracing::info!("open pages didn't close in time; closing anyway"),
    }
    tracing::info!("closing the database");
    if tokio::time::timeout(Duration::from_secs(5), store.close())
        .await
        .is_err()
    {
        tracing::warn!("the database was still busy; closing anyway");
    }
    tracing::info!("shut down");
    Ok(())
}

/// Whether the node stopped to start again.
pub fn restart_requested() -> bool {
    RESTART.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn milkdrop_copies_follow_mains_list() {
        use crate::milkdrop::Kept;
        let dir = std::env::temp_dir().join(format!("djinn-node-milk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let kept = |name: &str, version: &str| Kept {
            name: name.into(),
            version: version.into(),
        };
        let asked = std::sync::Mutex::new(Vec::<String>::new());
        let fetch = |path: String| {
            asked.lock().unwrap().push(path.clone());
            async move {
                if path.contains("textures") {
                    Ok(b"\x89PNG picture".to_vec())
                } else {
                    Ok(format!("preset from {path}").into_bytes())
                }
            }
        };
        let presets = [kept("Warm Glow", "1"), kept("B", "1")];
        let textures = [kept("rock", "1")];
        keep_milkdrop(&dir, &presets, &textures, fetch)
            .await
            .unwrap();
        assert_eq!(asked.lock().unwrap().len(), 3);
        assert!(asked
            .lock()
            .unwrap()
            .contains(&"/api/nodes/milkdrop/Warm%20Glow".to_owned()));
        assert!(dir.join("presets/Warm Glow.milk").exists());
        assert_eq!(
            kept_texture(&dir.join("textures"), "ROCK").unwrap().1,
            "image/png"
        );

        // Nothing new: nothing fetched. One changed and one gone.
        asked.lock().unwrap().clear();
        keep_milkdrop(&dir, &presets, &textures, fetch)
            .await
            .unwrap();
        assert!(asked.lock().unwrap().is_empty());
        keep_milkdrop(&dir, &[kept("B", "2")], &[], fetch)
            .await
            .unwrap();
        assert_eq!(*asked.lock().unwrap(), ["/api/nodes/milkdrop/B"]);
        assert!(!dir.join("presets/Warm Glow.milk").exists());
        assert!(kept_texture(&dir.join("textures"), "rock").is_none());
        let list = read_kept(&dir);
        assert_eq!(
            list.presets.into_iter().collect::<Vec<_>>(),
            [("B".to_owned(), "2".to_owned())]
        );
        assert!(list.textures.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn main_page_opens_over_plain_http() {
        assert_eq!(
            browser_page("https://192.168.1.10:8066"),
            "http://192.168.1.10:8066"
        );
        assert_eq!(
            browser_page("http://djinn.local:8066"),
            "http://djinn.local:8066"
        );
    }
    use crate::state::AppState;

    #[test]
    fn the_manage_cookie_is_found_among_others() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            "a=1; djinn_node_manage=abc123; b=2".parse().unwrap(),
        );
        assert_eq!(
            cookie_value(&headers, MANAGE_COOKIE).as_deref(),
            Some("abc123")
        );
        assert_eq!(cookie_value(&headers, "missing"), None);
    }

    #[test]
    fn the_home_network_address_is_preferred() {
        let ip = |s: &str| s.parse::<std::net::Ipv4Addr>().unwrap();
        assert_eq!(
            best_address(&[
                ip("172.17.0.1"),
                ip("127.0.0.1"),
                ip("192.168.0.81"),
                ip("10.0.0.2")
            ]),
            Some(ip("192.168.0.81"))
        );
        assert_eq!(best_address(&[ip("127.0.0.1")]), None);
    }

    #[test]
    fn addresses_become_encrypted_urls() {
        assert_eq!(
            main_url("192.168.1.10").as_deref(),
            Some("https://192.168.1.10:8066")
        );
        assert_eq!(
            main_url("http://djinn.local:9000/").as_deref(),
            Some("https://djinn.local:9000")
        );
        assert_eq!(
            main_url(" djinn.local ").as_deref(),
            Some("https://djinn.local:8066")
        );
        assert_eq!(
            main_url("https://host:8066/admin").as_deref(),
            Some("https://host:8066")
        );
        assert_eq!(
            main_url("[::1]:8066").as_deref(),
            Some("https://[::1]:8066")
        );
        assert_eq!(main_url("").as_deref(), None);
        assert_eq!(main_url("two words").as_deref(), None);
    }

    /// A real Main over its encrypted port and a real node pairing with it.
    #[tokio::test]
    async fn a_node_pairs_with_main_and_wipes_its_cache_when_kicked() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let main = AppState::for_tests().await;
        main.store
            .set_setting(crate::nodes::NODES_JOIN, "1")
            .await
            .unwrap();
        crate::go::apply_encryption(&main).await.unwrap();
        let main_fp = main.go.encryption.fingerprint().unwrap();
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = tcp.local_addr().unwrap().port();
        let listener = crate::tls::listen(tcp, Arc::clone(&main.go.encryption)).unwrap();
        let app = crate::app(main.clone());
        tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<crate::tls::Peer>(),
            )
            .await
        });

        let dir = std::env::temp_dir().join(format!("djinn-node-test-{}", std::process::id()));
        let cache = dir.join("node-cache");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("song.flac"), b"cached").unwrap();
        let node = Node::new(Store::open_in_memory().await.unwrap(), cache.clone())
            .await
            .unwrap();
        assert_eq!(node.status().pairing, Pairing::Setup);
        node.connect(&format!("127.0.0.1:{port}"), "Kitchen Pi")
            .await
            .unwrap();

        // Asks: Main pinned, request waiting with matching codes.
        node.check().await.unwrap();
        let status = node.status();
        assert_eq!(status.pairing, Pairing::Waiting, "{:?}", status.problem);
        assert_eq!(status.main_code, Some(crate::tls::security_code(&main_fp)));
        let waiting = main.store.nodes().await.unwrap();
        assert_eq!(waiting.len(), 1);
        assert_eq!(
            status.code,
            Some(crate::nodes::pairing_code(
                &waiting[0].node_id,
                &waiting[0].secret_hash
            ))
        );

        // Accepted on Main: the node sees it.
        let admin = main
            .store
            .create_user("boss", "h", djinn_store::Role::Admin)
            .await
            .unwrap();
        main.store
            .approve_node(waiting[0].id, admin.id)
            .await
            .unwrap();
        node.check().await.unwrap();
        assert_eq!(node.status().pairing, Pairing::Joined);
        assert!(
            node.connect("elsewhere", "x").await.is_err(),
            "can't be repointed once joined"
        );
        assert!(cache.join("song.flac").exists());

        // Kicked: cache gone.
        main.store.remove_node(waiting[0].id).await.unwrap();
        node.check().await.unwrap();
        assert_eq!(node.status().pairing, Pairing::Kicked);
        assert!(!cache.join("song.flac").exists(), "cache wiped");

        // Asking again is a new request.
        node.ask_again().await.unwrap();
        node.check().await.unwrap();
        assert_eq!(node.status().pairing, Pairing::Waiting);
        assert_eq!(main.store.nodes().await.unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn main_is_looked_for_where_it_is_most_likely() {
        let heard = vec![
            ("other".to_owned(), "192.168.1.50:8066".to_owned()),
            ("abc".to_owned(), "192.168.1.23:8066".to_owned()),
        ];
        let past = "https://192.168.1.10:8066\nhttps://192.168.1.23:8066";
        assert_eq!(
            search_order("https://192.168.1.10:8066", "abc", &heard, past, "djinn"),
            ["https://192.168.1.23:8066", "https://djinn.local:8066",],
            "its own announcement first, the failed address and repeats left out"
        );
        assert_eq!(
            search_order("https://x:8066", "", &heard, "", "")[..2],
            ["https://192.168.1.50:8066", "https://192.168.1.23:8066"],
            "any main DJINN while its id isn't known (the certificate decides)"
        );
    }

    #[test]
    fn past_addresses_keep_the_newest_few() {
        let mut past = String::new();
        for n in 0..8 {
            past = remember_past(&past, &format!("https://10.0.0.{n}:8066"));
        }
        let kept: Vec<&str> = past.lines().collect();
        assert_eq!(kept.len(), PAST_KEPT);
        assert_eq!(kept[0], "https://10.0.0.7:8066");
        assert_eq!(remember_past("a\nb", "b"), "b\na", "no repeats");
    }

    /// A Main of its own on 127.0.0.1, encrypted: (state, port). Each
    /// `dir` gets its own certificate.
    async fn running_main(dir: Option<&Path>) -> (AppState, u16) {
        let main = match dir {
            Some(dir) => AppState::for_tests_in(dir).await,
            None => AppState::for_tests().await,
        };
        main.store
            .set_setting(crate::nodes::NODES_JOIN, "1")
            .await
            .unwrap();
        crate::go::apply_encryption(&main).await.unwrap();
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = tcp.local_addr().unwrap().port();
        let listener = crate::tls::listen(tcp, Arc::clone(&main.go.encryption)).unwrap();
        let app = crate::app(main.clone());
        tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<crate::tls::Peer>(),
            )
            .await
        });
        (main, port)
    }

    #[tokio::test]
    async fn a_joined_node_finds_main_at_a_new_address_and_only_main() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let (main, port) = running_main(None).await;
        let other = std::env::temp_dir().join(format!("djinn-impostor-{}", std::process::id()));
        std::fs::create_dir_all(&other).unwrap();
        let (impostor, impostor_port) = running_main(Some(&other)).await;
        assert_ne!(
            impostor.go.encryption.fingerprint(),
            main.go.encryption.fingerprint()
        );
        let node = Node::new(Store::open_in_memory().await.unwrap(), std::env::temp_dir())
            .await
            .unwrap();
        node.connect(&format!("127.0.0.1:{port}"), "Den")
            .await
            .unwrap();
        node.check().await.unwrap();
        let admin = main
            .store
            .create_user("boss", "h", djinn_store::Role::Admin)
            .await
            .unwrap();
        let asked = main.store.nodes().await.unwrap();
        main.store
            .approve_node(asked[0].id, admin.id)
            .await
            .unwrap();
        node.check().await.unwrap();
        assert_eq!(node.status().pairing, Pairing::Joined);
        assert_eq!(
            node.store.get_setting(NODE_MAIN_ID).await.unwrap(),
            Some(crate::go_announce::server_id(&main.store).await.unwrap()),
            "learns who Main is"
        );

        // Main "moves": the node has an address nothing answers at, and
        // knows two others, one of them another DJINN.
        let gone = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gone_port = gone.local_addr().unwrap().port();
        drop(gone);
        let dead = format!("https://127.0.0.1:{gone_port}");
        node.store.set_setting(NODE_MAIN, &dead).await.unwrap();
        node.update(|s| s.main = Some(dead.clone()));
        node.store
            .set_setting(
                NODE_MAIN_PAST,
                &format!("https://127.0.0.1:{impostor_port}\nhttps://127.0.0.1:{port}"),
            )
            .await
            .unwrap();
        // Not gone long enough yet: no search.
        node.check().await.unwrap();
        assert_eq!(node.status().main.as_deref(), Some(dead.as_str()));
        if let Ok(mut lost) = node.lost_since.lock() {
            *lost = Some(std::time::Instant::now() - SEARCH_AFTER);
        }
        node.check().await.unwrap();
        let status = node.status();
        assert_eq!(
            status.main.as_deref(),
            Some(format!("https://127.0.0.1:{port}").as_str()),
            "found at the address with Main's certificate, not the other DJINN: {:?}",
            status.problem
        );
        assert_eq!(status.pairing, Pairing::Joined);
        assert!(node
            .store
            .get_setting(NODE_MAIN_PAST)
            .await
            .unwrap()
            .unwrap_or_default()
            .starts_with(&dead));
        node.check().await.unwrap();
        assert_eq!(node.status().problem, None, "checking in there again");
        let _ = std::fs::remove_dir_all(&other);
    }

    #[tokio::test]
    async fn a_different_main_certificate_stops_the_node() {
        let node = Node::new(Store::open_in_memory().await.unwrap(), std::env::temp_dir())
            .await
            .unwrap();
        let seen = Arc::new(Mutex::new(None));
        let client = pinned_client(Some("00".repeat(32)), Arc::clone(&seen)).unwrap();
        // Nothing to connect to here; the pin itself is what's tested.
        drop(client);
        let pin = Pin {
            expected: Some("00".repeat(32)),
            seen,
            provider: Arc::new(rustls::crypto::ring::default_provider()),
        };
        let cert = CertificateDer::from(vec![1u8, 2, 3]);
        let name = ServerName::try_from("main").unwrap();
        assert!(pin
            .verify_server_cert(&cert, &[], &name, &[], UnixTime::now())
            .is_err());
        let open = Pin {
            expected: None,
            ..pin
        };
        assert!(open
            .verify_server_cert(&cert, &[], &name, &[], UnixTime::now())
            .is_ok());
        assert!(
            open.seen.lock().unwrap().is_some(),
            "the first look is noted"
        );
        assert_eq!(node.status().pairing, Pairing::Setup);
    }

    #[tokio::test]
    async fn the_node_page_sends_security_headers_and_refuses_other_pages() {
        use tower::ServiceExt;
        let dir = std::env::temp_dir().join(format!("djinn-node-headers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let node = Node::new(Store::open_in_memory().await.unwrap(), dir)
            .await
            .unwrap();
        let app = router(node);
        let req = axum::http::Request::builder()
            .uri("/api/node/status")
            .body(axum::body::Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let csp = res
            .headers()
            .get(axum::http::header::CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        assert!(csp.contains("frame-src http: https:"), "{csp}");
        assert_eq!(
            res.headers()
                .get(axum::http::header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );

        // A page from somewhere else can't press the node's buttons.
        let req = axum::http::Request::builder()
            .method("POST")
            .uri("/api/node/ask-again")
            .header(axum::http::header::HOST, "192.168.1.9:8066")
            .header(axum::http::header::ORIGIN, "http://evil.example")
            .body(axum::body::Body::empty())
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn only_an_owner_or_the_node_itself_points_it_at_another_main() {
        use tower::ServiceExt;
        let dir = std::env::temp_dir().join(format!("djinn-node-owner-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open_in_memory().await.unwrap();
        let node = Node::new(store.clone(), dir).await.unwrap();
        let app = router(node.clone());
        let send = |path: &str, body: &str, cookie: Option<&str>, from: Option<(&str, &str)>| {
            let mut req = axum::http::Request::builder()
                .method("POST")
                .uri(path)
                .header(axum::http::header::CONTENT_TYPE, "application/json");
            if let Some(c) = cookie {
                req = req.header(axum::http::header::COOKIE, format!("{OWNER_COOKIE}={c}"));
            }
            let mut req = req.body(axum::body::Body::from(body.to_owned())).unwrap();
            if let Some((peer, host)) = from {
                req.extensions_mut().insert(axum::extract::ConnectInfo(
                    peer.parse::<std::net::SocketAddr>().unwrap(),
                ));
                req.headers_mut()
                    .insert(axum::http::header::HOST, host.parse().unwrap());
            }
            app.clone().oneshot(req)
        };
        let cookie_of = |res: &axum::response::Response| {
            res.headers()
                .get(axum::http::header::SET_COOKIE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.split(';').next())
                .and_then(|v| v.split_once('='))
                .map(|(_, v)| v.to_owned())
        };
        let to = r#"{"address":"192.168.1.10"}"#;

        // A node that's never had a Main is anyone's; whoever points it
        // somewhere becomes its owner.
        let res = send("/api/node/connect", to, None, None).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let owner = cookie_of(&res).expect("an owner cookie");
        assert_eq!(node.status().pairing, Pairing::Waiting);

        // After that, a stranger on the network can't move it.
        let elsewhere = r#"{"address":"203.0.113.5"}"#;
        let res = send("/api/node/connect", elsewhere, None, None)
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
        let res = send("/api/node/ask-again", "", Some("forged"), None)
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            node.status().main.as_deref(),
            Some("https://192.168.1.10:8066")
        );

        // Its owner can, and gets no second cookie.
        let res = send("/api/node/connect", to, Some(&owner), None)
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert!(cookie_of(&res).is_none());

        // So can the node's own screen, but not a page whose name was
        // pointed at this computer.
        let res = send(
            "/api/node/connect",
            to,
            None,
            Some(("127.0.0.1:50000", "localhost:8066")),
        )
        .await
        .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let res = send(
            "/api/node/connect",
            to,
            None,
            Some(("127.0.0.1:50000", "evil.example:8066")),
        )
        .await
        .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
        let res = send(
            "/api/node/connect",
            to,
            None,
            Some(("192.168.1.20:50000", "localhost:8066")),
        )
        .await
        .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);

        // The owner code makes another browser an owner; wrong codes run out.
        let code = owner_code(&store).await.unwrap();
        assert_eq!(code.len(), 9);
        let res = send("/api/node/owner", r#"{"code":"aaaa-aaaa"}"#, None, None)
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
        let typed = format!(r#"{{"code":" {} "}}"#, code.to_uppercase().replace('-', ""));
        let res = send("/api/node/owner", &typed, None, None).await.unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        let second = cookie_of(&res).expect("an owner cookie");
        let res = send("/api/node/connect", to, Some(&second), None)
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(owner_code(&store).await.unwrap(), code, "the code stays");
        for _ in 0..CODE_TRIES {
            let _ = send("/api/node/owner", r#"{"code":"zzzz-zzzz"}"#, None, None).await;
        }
        let right = format!(r#"{{"code":"{code}"}}"#);
        let res = send("/api/node/owner", &right, None, None).await.unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "locked out for a while"
        );

        // The Dev page is the owner's too.
        let put = |cookie: Option<&str>| {
            let mut req = axum::http::Request::builder()
                .method("PUT")
                .uri("/api/node/dev")
                .header(axum::http::header::CONTENT_TYPE, "application/json");
            if let Some(c) = cookie {
                req = req.header(axum::http::header::COOKIE, format!("{OWNER_COOKIE}={c}"));
            }
            app.clone().oneshot(
                req.body(axum::body::Body::from(r#"{"test_builds":true}"#))
                    .unwrap(),
            )
        };
        assert_eq!(put(None).await.unwrap().status(), StatusCode::FORBIDDEN);
        assert!(!node.takes_test_builds().await);
        assert_eq!(put(Some(&owner)).await.unwrap().status(), StatusCode::OK);
        assert!(node.takes_test_builds().await);
    }

    #[tokio::test]
    async fn only_a_managing_browser_sees_the_log_and_diagnostics_until_it_exits() {
        use tower::ServiceExt;
        let dir = std::env::temp_dir().join(format!("djinn-node-manage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let node = Node::new(Store::open_in_memory().await.unwrap(), dir)
            .await
            .unwrap();
        let app = router(node.clone());
        let ask = |method: &str, path: &str, cookie: Option<&str>| {
            let mut req = axum::http::Request::builder().method(method).uri(path);
            if let Some(c) = cookie {
                req = req.header(axum::http::header::COOKIE, format!("{MANAGE_COOKIE}={c}"));
            }
            app.clone()
                .oneshot(req.body(axum::body::Body::empty()).unwrap())
        };
        for path in [
            "/api/node/diagnostics",
            "/api/node/log",
            "/api/node/log/file",
        ] {
            let res = ask("GET", path, None).await.unwrap();
            assert_eq!(res.status(), StatusCode::FORBIDDEN, "{path}");
        }
        for path in ["/api/node/restart", "/api/node/reboot"] {
            let res = ask("POST", path, Some("guess")).await.unwrap();
            assert_eq!(res.status(), StatusCode::FORBIDDEN, "{path}");
        }

        node.managers.lock().unwrap().insert(
            "let-in".to_owned(),
            (std::time::Instant::now() + MANAGE_FOR, None),
        );
        for path in [
            "/api/node/diagnostics",
            "/api/node/log",
            "/api/node/log/file",
        ] {
            let res = ask("GET", path, Some("let-in")).await.unwrap();
            assert_eq!(res.status(), StatusCode::OK, "{path}");
        }

        let res = ask("DELETE", "/api/node/manage", Some("let-in"))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        let cleared = res.headers()[axum::http::header::SET_COOKIE]
            .to_str()
            .unwrap();
        assert!(cleared.contains("Max-Age=0"), "{cleared}");
        let res = ask("GET", "/api/node/diagnostics", Some("let-in"))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN, "out after exiting");
    }
}
