//! State shared by all request handlers.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use djinn_library::ScanProgress;
use djinn_store::Store;
use tokio::sync::{broadcast, watch, Notify};

use crate::events::ServerEvent;
use crate::jukebox::Jukebox;

/// Cached problem counts: `(kind, count)` pairs.
pub type ProblemCounts = Vec<(djinn_store::ProblemKind, i64)>;

#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    /// Cover art cache, next to the database.
    pub art_dir: Arc<PathBuf>,
    /// Library folders from config.toml. Folders added in the app are in
    /// the database; see `folders::library_roots`.
    pub library_roots: Arc<Vec<PathBuf>>,
    /// One-time token for creating the first admin, while none exists.
    pub bootstrap_token: Arc<Mutex<Option<String>>>,
    pub jukebox: Arc<tokio::sync::Mutex<Jukebox>>,
    pub events: broadcast::Sender<ServerEvent>,
    pub scan: Arc<ScanState>,
    /// Set to true on shutdown so long-lived responses (SSE) end and the
    /// graceful shutdown can finish.
    pub shutdown: Arc<watch::Sender<bool>>,
    /// Notified to request a shutdown (from the tray menu).
    pub shutdown_request: Arc<Notify>,
    /// Windows is signing out or shutting down: close fast, it won't wait.
    pub session_ending: Arc<AtomicBool>,
    /// Notified when library folders are added or removed, so the folder
    /// watcher follows.
    pub roots_changed: Arc<Notify>,
    /// The URL guests open, shown on the join page.
    pub join_url: Arc<crate::address::JoinUrl>,
    /// Main DJINNs heard on the network, while this one isn't set up.
    pub found_mains: Arc<std::sync::Mutex<Vec<crate::node_mode::FoundMain>>>,
    /// Whether Windows has the guests' network set to Public.
    pub network: Arc<crate::network::Watch>,
    /// Guests may join with just a name. Mirrors the `guest_mode` setting.
    pub guest_mode: Arc<AtomicBool>,
    /// The live stream for casting, when the engine runs.
    pub stream: Option<djinn_cast::stream::LiveStream>,
    /// Secret in the stream URL; an admin can change it.
    pub cast_token: Arc<std::sync::RwLock<String>>,
    pub caster: djinn_cast::Caster,
    /// Songs as points in sound space, for "more like this".
    pub sound: Arc<std::sync::RwLock<djinn_library::sound::SoundIndex>>,
    /// Song facts for search by description.
    pub catalog: Arc<std::sync::RwLock<crate::smart::Catalog>>,
    /// Genres worked out, by name, until they're too old.
    pub genre_pulls:
        Arc<std::sync::Mutex<std::collections::HashMap<String, Arc<crate::smart::GenrePull>>>>,
    /// Genre to container while genre containers are on (empty when off).
    pub genre_fold: Arc<std::sync::RwLock<std::collections::HashMap<String, String>>>,
    /// Optional AI listening.
    pub ai: Arc<crate::ai::AiState>,
    /// Version checks and self-updates.
    pub update: Arc<crate::update::UpdateState>,
    /// DJINN GO, personal listening on its own port.
    pub go: Arc<crate::go::GoState>,
    /// Slows password guessing.
    pub limiter: Arc<crate::security::Limiter>,
    /// Sign-ins waiting for their two-step code.
    pub tickets: Arc<crate::two_step::Tickets>,
    /// Sessions that have unlocked the protected areas (library changes).
    pub elevations: Arc<crate::protected::Elevations>,
    /// DJINN GO's optional converting.
    pub converter: Arc<crate::convert::Converter>,
    /// Copies of songs, worked out when asked and kept until the library
    /// changes.
    pub duplicates: Arc<tokio::sync::Mutex<Option<Arc<crate::duplicates::Duplicates>>>>,
    /// Which songs sound the same, kept so an edit doesn't compare them all
    /// again.
    pub sound_pairs: Arc<std::sync::Mutex<djinn_library::duplicates::SoundPairs>>,
    /// The Problems page's counts and when they were counted (Unix ms).
    /// Held while counting, so requests that come in meanwhile wait and
    /// share the answer instead of each starting the slow count again.
    pub problem_counts: Arc<tokio::sync::Mutex<Option<(i64, ProblemCounts)>>>,
    /// The mix, timed, for nodes.
    pub node_audio: Arc<crate::node_audio::Hub>,
    /// Players for the other rooms, and who follows whom.
    pub rooms: Arc<crate::rooms_rt::Rooms>,
    /// Who has the party app open, per room.
    pub presence: Arc<crate::presence::Presence>,
    /// First-time setup without the setup link (`server.open_setup`).
    pub open_setup: Arc<AtomicBool>,
    /// Linked servers' songs, fetched to play.
    pub link_files: Arc<crate::link_files::LinkFiles>,
    /// The party mode that's on, worked out (`party_modes.rs`).
    pub party_mode: Arc<crate::jukebox::RunningMode>,
}

#[derive(Default)]
pub struct ScanState {
    pub running: AtomicBool,
    /// An online artist info lookup is running.
    pub lookup_running: AtomicBool,
    /// Asking the genre sources about albums.
    pub genres: crate::genre_sources::Job,
    /// Taking junk out of songs' lyrics tags and `.lrc` files.
    pub lyrics_clean: crate::problems_api::CleanJob,
    /// Fixing lyrics in files: from a report, or tags against `.lrc` files.
    pub lyrics_files: crate::lyrics_files::Job,
    /// "Recheck all" was asked for during a lookup; run it next.
    pub lookup_force_next: AtomicBool,
    /// How the last lookup went, and when it finished (Unix ms).
    pub lookup_last: Mutex<Option<(djinn_library::online::LookupSummary, i64)>>,
    /// Song loudness is being measured for ReplayGain.
    pub loudness_running: AtomicBool,
    /// What sound analysis or AI listening is waiting for, if anything.
    pub held: Mutex<Option<crate::background::Held>>,
    /// Held while fetching an artist's slideshow pictures: one at a time,
    /// so Commons isn't flooded and no artist is fetched twice.
    pub pictures: tokio::sync::Mutex<()>,
    pub last: Mutex<Option<ScanProgress>>,
    /// The latest check of a playlist's files.
    pub playlist_check: Mutex<Option<crate::playlist_import::PlaylistCheck>>,
}

impl AppState {
    pub fn new(
        store: Store,
        art_dir: PathBuf,
        library_roots: Vec<PathBuf>,
        mut jukebox: Jukebox,
        events: broadcast::Sender<ServerEvent>,
    ) -> Self {
        // Models live next to the art cache, in DJINN's data folder.
        let art_dir_for_models = art_dir
            .parent()
            .map_or_else(|| PathBuf::from("models"), |dir| dir.join("models"));
        let linked_files = art_dir.parent().map_or_else(
            || PathBuf::from("linked-files"),
            |dir| dir.join("linked-files"),
        );
        let party_mode = Arc::<crate::jukebox::RunningMode>::default();
        jukebox.set_running_mode(Arc::clone(&party_mode));
        Self {
            store,
            art_dir: Arc::new(art_dir),
            library_roots: Arc::new(library_roots),
            bootstrap_token: Arc::new(Mutex::new(None)),
            jukebox: Arc::new(tokio::sync::Mutex::new(jukebox)),
            events,
            scan: Arc::default(),
            shutdown: Arc::new(watch::Sender::new(false)),
            shutdown_request: Arc::new(Notify::new()),
            session_ending: Arc::new(AtomicBool::new(false)),
            roots_changed: Arc::new(Notify::new()),
            presence: Arc::default(),
            join_url: Arc::default(),
            found_mains: Arc::default(),
            network: Arc::default(),
            guest_mode: Arc::new(AtomicBool::new(false)),
            stream: None,
            cast_token: Arc::default(),
            caster: djinn_cast::Caster::new(),
            sound: Arc::default(),
            catalog: Arc::default(),
            genre_pulls: Arc::default(),
            genre_fold: Arc::default(),
            ai: Arc::new(crate::ai::AiState::new(&art_dir_for_models)),
            update: Arc::default(),
            go: Arc::default(),
            limiter: Arc::default(),
            tickets: Arc::default(),
            elevations: Arc::default(),
            converter: Arc::default(),
            duplicates: Arc::default(),
            sound_pairs: Arc::default(),
            problem_counts: Arc::default(),
            node_audio: Arc::default(),
            rooms: Arc::default(),
            open_setup: Arc::new(AtomicBool::new(false)),
            link_files: Arc::new(crate::link_files::LinkFiles::new(linked_files)),
            party_mode,
        }
    }

    pub fn with_open_setup(self, open: bool) -> Self {
        self.open_setup
            .store(open, std::sync::atomic::Ordering::Release);
        self
    }

    pub fn open_setup(&self) -> bool {
        self.open_setup.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn with_rooms(mut self, rooms: crate::rooms_rt::Rooms) -> Self {
        self.rooms = Arc::new(rooms);
        self
    }

    pub fn with_node_audio(mut self, hub: crate::node_audio::Hub) -> Self {
        self.node_audio = Arc::new(hub);
        self
    }

    pub fn with_stream(mut self, stream: djinn_cast::stream::LiveStream, token: String) -> Self {
        self.stream = Some(stream);
        self.cast_token = Arc::new(std::sync::RwLock::new(token));
        self
    }

    /// The secret in the stream URL just now.
    pub fn stream_token(&self) -> String {
        self.cast_token
            .read()
            .map(|token| token.clone())
            .unwrap_or_default()
    }

    /// Where DJINN GO listens when it's on.
    pub fn with_go_listen(mut self, listen: std::net::SocketAddr) -> Self {
        self.go = Arc::new(crate::go::GoState::new(listen));
        self
    }

    pub fn guest_mode(&self) -> bool {
        self.guest_mode.load(Ordering::Relaxed)
    }

    pub fn with_join_url(mut self, url: String) -> Self {
        self.join_url = Arc::new(crate::address::JoinUrl::new(url));
        self
    }

    /// In-memory state with no audio engine, for tests.
    #[cfg(test)]
    pub async fn for_tests() -> Self {
        let store = Store::open_in_memory().await.unwrap();
        let art_dir = std::env::temp_dir().join(format!("djinn-test-art-{}", std::process::id()));
        Self::for_tests_with(store, art_dir).await
    }

    /// Test state with its database file and art cache in `dir`.
    #[cfg(test)]
    pub async fn for_tests_in(dir: &std::path::Path) -> Self {
        let store = Store::open(&dir.join("djinn.db")).await.unwrap();
        Self::for_tests_with(store, dir.join("art")).await
    }

    #[cfg(test)]
    pub(crate) async fn for_tests_with(store: Store, art_dir: PathBuf) -> Self {
        let (events, _) = broadcast::channel(64);
        let jukebox = Jukebox::new(store.clone(), Box::new(|_| {}), events.clone())
            .await
            .unwrap();
        Self::new(store, art_dir, Vec::new(), jukebox, events)
    }
}
