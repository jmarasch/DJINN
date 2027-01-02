//! Party modes (admin): what a party leans into and what it bans. The
//! rules are worked out into sets of songs (`ModeSongs`) whenever they or
//! the library change; every room's jukebox, and the party app's search,
//! Discover and genre pages look songs up in them. DJINN GO is each
//! person's own listening, so nothing there changes.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use djinn_library::genre_web::Web;
use djinn_library::vibe;
use djinn_store::{
    Artist, ArtistSummary, ModeKind, ModeRule, NamedRule, PartyStyle, Track, EVERYDAY_STYLE,
};
use serde::{Deserialize, Serialize};

use crate::auth::AdminUser;
use crate::error::{ApiError, ApiResult};
use crate::events::ServerEvent;
use crate::jukebox::mix::{draw_spread, Favored};
use crate::jukebox::{Jukebox, Learned, ModeSongs, SongLinks, SMART_PLAY, SMART_STRENGTH};
use crate::settings;
use crate::state::AppState;

/// A song is banned by its genres when more than this share of them is
/// banned: one of one is, one of two isn't, two of three are.
const GENRE_BAN_SHARE: f32 = 0.65;
/// Setting: how many songs a mode's preview shows.
const PREVIEW_SIZE: &str = "party_preview_size";
const PREVIEW_DEFAULT: i64 = 50;
const PREVIEW_LEAST: i64 = 10;
const PREVIEW_MOST: i64 = 1000;
/// Most rules in one change, and matches per kind when adding one.
const MAX_CHANGES: usize = 500;
const FOUND: usize = 12;
const MAX_GENRE_NAME: usize = 80;
/// Setting: the room whose party schedule started the mode that's on, which
/// turns it off when its rule ends; 0 when someone started it.
const SCHEDULED: &str = "party_mode_scheduled";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/party/modes/stop", post(stop_mode))
        .route("/party/modes/find", get(find))
        .route("/party/modes/genre", get(genre_kinds))
        .route("/party/modes/{id}", get(detail).put(update))
        .route("/party/modes/{id}/rules", post(change_rules))
        .route("/party/modes/{id}/start", post(start_mode))
        .route("/party/modes/{id}/preview", post(preview))
}

// --- Working the rules out ---

/// A genre as compared: its place on the genre web, or its plain name when
/// the web doesn't know it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum GenreId {
    Web(usize),
    Other(String),
}

/// The genres a tag names; none for a word the house leaves out.
fn genre_ids(web: &Web, tag: &str) -> Vec<GenreId> {
    let found = web.find_all(tag);
    if !found.is_empty() {
        return found.into_iter().map(GenreId::Web).collect();
    }
    let name = vibe::normalize(tag);
    if name.is_empty() || web.ignores(tag) {
        return Vec::new();
    }
    vec![GenreId::Other(name)]
}

/// What the rules are checked against.
struct Library {
    /// Every playable song with its album and main artist.
    songs: Vec<(i64, Option<i64>, Option<i64>)>,
    /// Each song's artists, featured ones too.
    links: Arc<SongLinks>,
    /// Each song's genres, from its own tag and its album's: never what the
    /// AI heard.
    genres: Arc<HashMap<i64, Vec<String>>>,
    web: Web,
}

impl Library {
    async fn load(state: &AppState) -> anyhow::Result<Self> {
        Ok(Self {
            songs: state.store.library_song_places().await?,
            links: crate::smart::song_links(state),
            genres: crate::smart::taste_genres(state),
            web: djinn_library::genre_sources::house_web(&state.store)
                .await?
                .into_owned(),
        })
    }

    /// A song's artists; its main one until the links are loaded.
    fn artists(&self, id: i64, main: Option<i64>) -> Vec<i64> {
        match self.links.artists.get(&id) {
            Some(artists) => artists.clone(),
            None => main.into_iter().collect(),
        }
    }

    /// Each song's genres, each counted once.
    fn song_genres(&self) -> HashMap<i64, Vec<GenreId>> {
        let mut known: HashMap<&str, Vec<GenreId>> = HashMap::new();
        let mut all = HashMap::new();
        for (&id, tags) in self.genres.iter() {
            let mut mine: Vec<GenreId> = Vec::new();
            for tag in tags {
                let ids = known
                    .entry(tag.as_str())
                    .or_insert_with(|| genre_ids(&self.web, tag));
                for genre in ids {
                    if !mine.contains(genre) {
                        mine.push(genre.clone());
                    }
                }
            }
            all.insert(id, mine);
        }
        all
    }

    /// How many playable songs each genre has.
    fn genre_counts(&self) -> HashMap<GenreId, usize> {
        let genres = self.song_genres();
        let mut counts = HashMap::new();
        for (id, ..) in &self.songs {
            for genre in genres.get(id).into_iter().flatten() {
                *counts.entry(genre.clone()).or_default() += 1;
            }
        }
        counts
    }

    /// The branches of the genre web with songs somewhere in them.
    fn alive(&self, counts: &HashMap<GenreId, usize>) -> HashSet<usize> {
        let mut alive = HashSet::new();
        for genre in counts.keys() {
            if let GenreId::Web(id) = genre {
                alive.extend(self.web.lineage(*id));
            }
        }
        alive
    }

    /// The name to show for a genre.
    fn genre_name(&self, genre: &GenreId) -> String {
        match genre {
            GenreId::Web(id) => self.web.genre(*id).name.clone(),
            GenreId::Other(name) => name.clone(),
        }
    }

    /// The songs the rules ban and lean into. A ban beats a lean.
    fn work_out(&self, style: &PartyStyle, rules: &[ModeRule]) -> ModeSongs {
        let ids = |kind: ModeKind, lean: bool| -> HashSet<i64> {
            rules
                .iter()
                .filter(|r| r.kind == kind && r.lean == lean)
                .filter_map(|r| r.reference.parse().ok())
                .collect()
        };
        let named = |lean: bool| -> HashSet<GenreId> {
            rules
                .iter()
                .filter(|r| r.kind == ModeKind::Genre && r.lean == lean)
                .flat_map(|r| genre_ids(&self.web, &r.reference))
                .collect()
        };
        let (no_songs, no_artists, no_genres) = (
            ids(ModeKind::Track, false),
            ids(ModeKind::Artist, false),
            named(false),
        );
        let (more_songs, more_artists, more_genres) = (
            ids(ModeKind::Track, true),
            ids(ModeKind::Artist, true),
            named(true),
        );
        let genres = self.song_genres();
        let mut mode = ModeSongs {
            id: style.id,
            name: style.name.clone(),
            lean_share: style.lean_share as f32 / 100.0,
            ..ModeSongs::default()
        };
        // Songs and banned songs, by artist and by album.
        let mut by_artist: HashMap<i64, (usize, usize)> = HashMap::new();
        let mut by_album: HashMap<i64, (usize, usize)> = HashMap::new();
        for &(id, album, main) in &self.songs {
            let artists = self.artists(id, main);
            let genres = genres.get(&id).map_or(&[][..], Vec::as_slice);
            let banned = no_songs.contains(&id)
                || artists.iter().any(|a| no_artists.contains(a))
                || mostly_banned(genres, &no_genres);
            for artist in &artists {
                let count = by_artist.entry(*artist).or_default();
                count.0 += 1;
                count.1 += usize::from(banned);
            }
            if let Some(album) = album {
                let count = by_album.entry(album).or_default();
                count.0 += 1;
                count.1 += usize::from(banned);
            }
            if banned {
                mode.banned.insert(id);
            } else if more_songs.contains(&id)
                || artists.iter().any(|a| more_artists.contains(a))
                || genres.iter().any(|g| more_genres.contains(g))
            {
                mode.leaned.insert(id);
            }
        }
        let nothing_left = |counts: HashMap<i64, (usize, usize)>| {
            counts
                .into_iter()
                .filter(|(_, (songs, banned))| songs == banned)
                .map(|(id, _)| id)
        };
        mode.banned_artists = nothing_left(by_artist).chain(no_artists).collect();
        mode.banned_albums = nothing_left(by_album).collect();
        mode.banned_genres = no_genres
            .iter()
            .map(|g| vibe::normalize(&self.genre_name(g)))
            .chain(
                self.genres
                    .values()
                    .flatten()
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .filter(|tag| {
                        let ids = genre_ids(&self.web, tag);
                        !ids.is_empty() && ids.iter().all(|g| no_genres.contains(g))
                    })
                    .cloned(),
            )
            .collect();
        mode
    }
}

/// More than [`GENRE_BAN_SHARE`] of a song's genres are banned.
fn mostly_banned(genres: &[GenreId], banned: &HashSet<GenreId>) -> bool {
    if genres.is_empty() || banned.is_empty() {
        return false;
    }
    let hit = genres.iter().filter(|g| banned.contains(g)).count();
    hit as f32 / genres.len() as f32 > GENRE_BAN_SHARE
}

// --- The mode that's on ---

/// One at a time, so an older answer never replaces a newer one.
static LOADING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Works out the mode that's on (none if none is).
pub async fn load(state: &AppState) -> anyhow::Result<()> {
    let _one = LOADING.lock().await;
    let mode = match state.store.party_mode().await? {
        None => None,
        Some(id) => match state.store.party_style(id).await? {
            None => None,
            Some(style) => {
                let rules = state.store.mode_rules(id).await?;
                let library = Library::load(state).await?;
                let songs =
                    tokio::task::spawn_blocking(move || library.work_out(&style, &rules)).await?;
                tracing::debug!(
                    mode = %songs.name,
                    banned = songs.banned.len(),
                    leaned = songs.leaned.len(),
                    "party mode worked out"
                );
                Some(Arc::new(songs))
            }
        },
    };
    state.party_mode.set(mode);
    Ok(())
}

/// Works the mode out again and tells every room and screen.
async fn reload(state: &AppState) -> anyhow::Result<()> {
    load(state).await?;
    for jukebox in state.all_jukeboxes() {
        jukebox.lock().await.mode_changed().await?;
    }
    let _ = state.events.send(event(state));
    Ok(())
}

/// Call after the library, its artists or its genres change.
pub async fn library_changed(state: &AppState) {
    if state.party_mode.get().is_none() {
        return;
    }
    if let Err(e) = reload(state).await {
        tracing::warn!(error = %format!("{e:#}"), "working out the party mode again failed");
    }
}

/// The mode that's on, for screens.
pub fn event(state: &AppState) -> ServerEvent {
    let mode = state.party_mode.get();
    ServerEvent::PartyMode {
        id: mode.as_ref().map(|m| m.id),
        name: mode.as_ref().map(|m| m.name.clone()),
    }
}

/// Turns a mode on for the whole house and starts its mix in one room; the
/// song playing there finishes first. Returns false if there's no such
/// mode. Don't hold a jukebox while calling this.
pub async fn start(
    state: &AppState,
    id: i64,
    room: &tokio::sync::Mutex<Jukebox>,
) -> anyhow::Result<bool> {
    if !state.store.start_party_mode(id).await? {
        return Ok(false);
    }
    tracing::info!(mode = id, "party mode on");
    reload(state).await?;
    room.lock().await.play_mode().await?;
    Ok(true)
}

/// Turns the mode off, if one is on. The music carries on. Don't hold a
/// jukebox while calling this.
pub async fn stop(state: &AppState) -> anyhow::Result<()> {
    if state.store.party_mode().await?.is_none() {
        return Ok(());
    }
    tracing::info!("party mode off");
    state.store.stop_party_mode().await?;
    state.store.set_setting(SCHEDULED, "0").await?;
    reload(state).await
}

/// A room's schedule starts a mode, unless it's on already. Returns false
/// if there's no such mode.
pub async fn start_scheduled(
    state: &AppState,
    id: i64,
    room_id: i64,
    room: &tokio::sync::Mutex<Jukebox>,
) -> anyhow::Result<bool> {
    if state.store.party_mode().await? == Some(id) {
        return Ok(true);
    }
    if !start(state, id, room).await? {
        return Ok(false);
    }
    state
        .store
        .set_setting(SCHEDULED, &room_id.to_string())
        .await?;
    Ok(true)
}

/// That schedule's rule is over: its mode goes off, if it's still on.
pub async fn end_scheduled(state: &AppState, room_id: i64) -> anyhow::Result<()> {
    if settings::number(&state.store, SCHEDULED, 0).await? == room_id {
        stop(state).await?;
    }
    Ok(())
}

/// The mode that's on, for a request from the party app; none for DJINN GO,
/// which party modes don't touch.
pub struct AtTheParty(pub Option<Arc<ModeSongs>>);

impl FromRequestParts<AppState> for AtTheParty {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, std::convert::Infallible> {
        let go = parts.extensions.get::<crate::go::GoRequest>().is_some();
        Ok(Self(if go { None } else { state.party_mode.get() }))
    }
}

/// Taking what the mode bans out of lists. Each does nothing without one.
impl AtTheParty {
    pub fn song(&self, id: i64) -> bool {
        self.0.as_ref().is_none_or(|m| m.allows(id))
    }

    pub fn artist(&self, id: i64) -> bool {
        self.0
            .as_ref()
            .is_none_or(|m| !m.banned_artists.contains(&id))
    }

    pub fn album(&self, id: i64) -> bool {
        self.0
            .as_ref()
            .is_none_or(|m| !m.banned_albums.contains(&id))
    }

    pub fn genre(&self, name: &str) -> bool {
        self.0
            .as_ref()
            .is_none_or(|m| !m.banned_genres.contains(&vibe::normalize(name)))
    }

    pub fn tracks(&self, list: &mut Vec<Track>) {
        list.retain(|t| self.song(t.id));
    }

    pub fn artists(&self, list: &mut Vec<ArtistSummary>) {
        list.retain(|a| self.artist(a.id));
    }

    /// Each song's genres without banned songs and banned genres, for the
    /// genre lists; none when there's nothing to take out.
    pub fn tags(&self, tags: &HashMap<i64, Vec<String>>) -> Option<HashMap<i64, Vec<String>>> {
        self.0.as_ref()?;
        Some(
            tags.iter()
                .filter(|(id, _)| self.song(**id))
                .map(|(id, names)| {
                    let left = names.iter().filter(|n| self.genre(n)).cloned().collect();
                    (*id, left)
                })
                .collect(),
        )
    }
}

// --- Routes ---

async fn start_mode(
    AdminUser(admin): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    let room = state.jukebox_of(admin.id).await;
    // Started by hand, it's not the schedule's to end.
    state.store.set_setting(SCHEDULED, "0").await?;
    if !start(&state, id, &room).await? {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn stop_mode(_: AdminUser, State(state): State<AppState>) -> ApiResult<StatusCode> {
    stop(&state).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct Detail {
    mode: PartyStyle,
    rules: Vec<NamedRule>,
    /// How many songs the preview shows.
    preview: i64,
}

/// A mode's own row. Everyday isn't a mode: it's what's learned while none
/// is on.
async fn the_mode(state: &AppState, id: i64) -> ApiResult<PartyStyle> {
    if id == EVERYDAY_STYLE {
        return Err(ApiError::not_found());
    }
    state
        .store
        .party_style(id)
        .await?
        .ok_or_else(ApiError::not_found)
}

async fn detail(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Detail>> {
    Ok(Json(Detail {
        mode: the_mode(&state, id).await?,
        rules: state.store.named_mode_rules(id).await?,
        preview: preview_size(&state).await?,
    }))
}

async fn preview_size(state: &AppState) -> ApiResult<i64> {
    Ok(
        settings::number(&state.store, PREVIEW_SIZE, PREVIEW_DEFAULT)
            .await?
            .clamp(PREVIEW_LEAST, PREVIEW_MOST),
    )
}

#[derive(Deserialize)]
struct Update {
    lean_share: i64,
}

async fn update(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<Update>,
) -> ApiResult<StatusCode> {
    the_mode(&state, id).await?;
    if !(0..=100).contains(&body.lean_share) {
        return Err(ApiError::bad_request("the share is 0 to 100"));
    }
    state.store.set_mode_lean_share(id, body.lean_share).await?;
    changed(&state, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Call after changing mode `id`: if it's on, the change counts at once.
pub async fn changed(state: &AppState, id: i64) -> anyhow::Result<()> {
    if state.store.party_mode().await? == Some(id) {
        reload(state).await?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Changes {
    #[serde(default)]
    add: Vec<ModeRule>,
    #[serde(default)]
    remove: Vec<ModeRule>,
}

async fn change_rules(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(mut body): Json<Changes>,
) -> ApiResult<Json<Vec<NamedRule>>> {
    the_mode(&state, id).await?;
    if body.add.len() + body.remove.len() > MAX_CHANGES {
        return Err(ApiError::bad_request(format!(
            "at most {MAX_CHANGES} changes at once"
        )));
    }
    let web = djinn_library::genre_sources::house_web(&state.store)
        .await
        .map_err(anyhow::Error::from)?;
    for rule in &mut body.add {
        rule.reference = match rule.kind {
            ModeKind::Genre => {
                let name = rule.reference.trim();
                if name.is_empty()
                    || name.chars().count() > MAX_GENRE_NAME
                    || name.chars().any(char::is_control)
                {
                    return Err(ApiError::bad_request("that isn't a genre"));
                }
                // One name per genre, whichever of its names was given.
                web.find(name)
                    .map_or_else(|| name.to_owned(), |g| web.genre(g).name.clone())
            }
            ModeKind::Artist | ModeKind::Track => rule
                .reference
                .trim()
                .parse::<i64>()
                .map_err(|_| ApiError::bad_request("artists and songs go by their id"))?
                .to_string(),
        };
    }
    state
        .store
        .change_mode_rules(id, &body.add, &body.remove)
        .await?;
    changed(&state, id).await?;
    Ok(Json(state.store.named_mode_rules(id).await?))
}

#[derive(Deserialize)]
struct FindQuery {
    q: String,
}

#[derive(Serialize)]
struct FoundGenre {
    name: String,
    songs: usize,
}

#[derive(Serialize)]
struct Found {
    genres: Vec<FoundGenre>,
    artists: Vec<Artist>,
    tracks: Vec<Track>,
}

/// Genres, artists and songs to add to a mode, whatever's banned now.
async fn find(
    _: AdminUser,
    State(state): State<AppState>,
    Query(query): Query<FindQuery>,
) -> ApiResult<Json<Found>> {
    let found = state.store.search(&query.q, FOUND as i64).await?;
    let wanted = djinn_library::genre_web::key(&query.q);
    let library = Library::load(&state).await?;
    let genres = tokio::task::spawn_blocking(move || {
        if wanted.is_empty() {
            return Vec::new();
        }
        let counts = library.genre_counts();
        let matches = |name: &str| {
            let name = djinn_library::genre_web::key(name);
            // The name itself, its start, the start of a word, anywhere.
            if name == wanted {
                Some(0)
            } else if name.starts_with(&wanted) {
                Some(1)
            } else if name.contains(&format!(" {wanted}")) {
                Some(2)
            } else {
                name.contains(&wanted).then_some(3)
            }
        };
        let alive = library.alive(&counts);
        let all = library.web.genres().iter().enumerate();
        let web = all.filter(|(id, _)| alive.contains(id)).map(|(id, g)| {
            let close = std::iter::once(&g.name)
                .chain(&g.aliases)
                .filter_map(|n| matches(n))
                .min();
            (close, GenreId::Web(id))
        });
        let others = counts
            .keys()
            .filter(|g| matches!(g, GenreId::Other(_)))
            .map(|g| (matches(&library.genre_name(g)), g.clone()));
        let mut list: Vec<(usize, FoundGenre)> = web
            .chain(others)
            .filter_map(|(close, genre)| {
                let found = FoundGenre {
                    name: library.genre_name(&genre),
                    songs: counts.get(&genre).copied().unwrap_or(0),
                };
                Some((close?, found))
            })
            .collect();
        list.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(b.1.songs.cmp(&a.1.songs))
                .then_with(|| a.1.name.cmp(&b.1.name))
        });
        list.into_iter().take(FOUND).map(|(_, g)| g).collect()
    })
    .await?;
    Ok(Json(Found {
        genres,
        artists: found.artists,
        tracks: found.tracks,
    }))
}

#[derive(Deserialize)]
struct GenreQuery {
    name: String,
}

/// A genre under (or close to) another.
#[derive(Serialize)]
struct Kind {
    name: String,
    /// How far below the genre asked about: 1 right under it; 0 for one
    /// that's only close to it.
    depth: u8,
    songs: usize,
}

#[derive(Serialize)]
struct Kinds {
    name: String,
    songs: usize,
    /// The kinds of it the library has songs in, in the family tree's order.
    kinds: Vec<Kind>,
    /// Genres near it, elsewhere in the tree.
    near: Vec<Kind>,
}

/// A genre's sub-genres, to choose which of them a rule takes in.
async fn genre_kinds(
    _: AdminUser,
    State(state): State<AppState>,
    Query(query): Query<GenreQuery>,
) -> ApiResult<Json<Kinds>> {
    let library = Library::load(&state).await?;
    let kinds = tokio::task::spawn_blocking(move || kinds_of(&library, &query.name)).await?;
    Ok(Json(kinds))
}

fn kinds_of(library: &Library, name: &str) -> Kinds {
    let web = &library.web;
    let counts = library.genre_counts();
    let songs = |id: usize| counts.get(&GenreId::Web(id)).copied().unwrap_or(0);
    let Some(top) = web.find(name) else {
        let other = GenreId::Other(vibe::normalize(name));
        return Kinds {
            name: name.trim().to_owned(),
            songs: counts.get(&other).copied().unwrap_or(0),
            kinds: Vec::new(),
            near: Vec::new(),
        };
    };
    let alive = library.alive(&counts);
    let base = web.genre(top).depth;
    let mut kinds = Vec::new();
    let mut inside: HashSet<usize> = HashSet::from([top]);
    let mut waiting: Vec<usize> = web.genre(top).children.iter().rev().copied().collect();
    while let Some(id) = waiting.pop() {
        inside.insert(id);
        if !alive.contains(&id) {
            continue;
        }
        let genre = web.genre(id);
        kinds.push(Kind {
            name: genre.name.clone(),
            depth: genre.depth.saturating_sub(base),
            songs: songs(id),
        });
        waiting.extend(genre.children.iter().rev());
    }
    let mut near: Vec<Kind> = web
        .genre(top)
        .near
        .iter()
        .filter(|id| !inside.contains(id) && songs(**id) > 0)
        .map(|&id| Kind {
            name: web.genre(id).name.clone(),
            depth: 0,
            songs: songs(id),
        })
        .collect();
    near.sort_by_key(|k| std::cmp::Reverse(k.songs));
    Kinds {
        name: web.genre(top).name.clone(),
        songs: songs(top),
        kinds,
        near,
    }
}

#[derive(Deserialize)]
struct PreviewAsk {
    /// How many songs; kept for next time. Without it, as many as last time.
    count: Option<i64>,
    /// The songs shown now: ones still allowed keep their place. Empty draws
    /// them all again.
    #[serde(default)]
    keep: Vec<i64>,
}

#[derive(Serialize)]
struct PreviewSong {
    #[serde(flatten)]
    track: Track,
    /// Its genres as the mode sees them, to ban one of them.
    genres: Vec<String>,
    /// One the mode leans into.
    leaned: bool,
}

#[derive(Serialize)]
struct Preview {
    count: i64,
    songs: Vec<PreviewSong>,
    /// The library's playable songs, and how many of them the mode bans and
    /// leans into.
    library: usize,
    banned: usize,
    leaned: usize,
}

/// A sample of what the mode would play.
async fn preview(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<PreviewAsk>,
) -> ApiResult<Json<Preview>> {
    let style = the_mode(&state, id).await?;
    let count = match body.count {
        Some(count) => {
            let count = count.clamp(PREVIEW_LEAST, PREVIEW_MOST);
            if count != preview_size(&state).await? {
                state
                    .store
                    .set_setting(PREVIEW_SIZE, &count.to_string())
                    .await?;
            }
            count
        }
        None => preview_size(&state).await?,
    };
    let rules = state.store.mode_rules(id).await?;
    let history = state.store.party_history(id).await?;
    let strength = if settings::flag(&state.store, SMART_PLAY, true).await? {
        settings::number(&state.store, SMART_STRENGTH, 100).await? as f32 / 100.0
    } else {
        0.0
    };
    let library = Library::load(&state).await?;
    let wanted = usize::try_from(count).unwrap_or(0);
    let (ids, mode, mut genres, total) = tokio::task::spawn_blocking(move || {
        let mode = library.work_out(&style, &rules);
        let learned = Learned::new(&history, &library.links).weights(&library.links, strength);
        let ids = sample(&library, &mode, &learned, &body.keep, wanted);
        let song_genres = library.song_genres();
        let genres: HashMap<i64, Vec<String>> = ids
            .iter()
            .filter_map(|id| {
                let names = song_genres.get(id)?;
                Some((*id, names.iter().map(|g| library.genre_name(g)).collect()))
            })
            .collect();
        (ids, mode, genres, library.songs.len())
    })
    .await?;
    let songs = state
        .store
        .tracks_by_ids(&ids)
        .await?
        .into_iter()
        .map(|track| PreviewSong {
            genres: genres.remove(&track.id).unwrap_or_default(),
            leaned: mode.leaned.contains(&track.id),
            track,
        })
        .collect();
    Ok(Json(Preview {
        count,
        songs,
        library: total,
        banned: mode.banned.len(),
        leaned: mode.leaned.len(),
    }))
}

/// Draws `wanted` songs as the mode's mix would, keeping the ones in `keep`
/// that are still allowed where they are.
fn sample(
    library: &Library,
    mode: &ModeSongs,
    learned: &HashMap<i64, f32>,
    keep: &[i64],
    wanted: usize,
) -> Vec<i64> {
    let main: HashMap<i64, i64> = library
        .songs
        .iter()
        .filter_map(|&(id, _, artist)| Some((id, artist?)))
        .collect();
    let playable: HashSet<i64> = library.songs.iter().map(|s| s.0).collect();
    let keep = &keep[..keep.len().min(wanted)];
    let stays = |id: &i64| playable.contains(id) && mode.allows(*id);
    let kept: HashSet<i64> = keep.iter().copied().filter(stays).collect();
    let pool: Vec<(i64, f32)> = library.songs.iter().map(|s| (s.0, 1.0)).collect();
    let pool: Vec<(i64, f32)> = mode
        .mix(pool)
        .into_iter()
        .filter(|(id, w)| *w > 0.0 && !kept.contains(id))
        .map(|(id, w)| (id, w * learned.get(&id).copied().unwrap_or(1.0)))
        .collect();
    let mut fresh = draw_spread(
        &pool,
        |id| main.get(&id).copied(),
        &[],
        &Favored::default(),
        wanted - kept.len(),
        &mut rand::rng(),
    )
    .into_iter();
    let mut ids: Vec<i64> = keep
        .iter()
        .filter_map(|id| if stays(id) { Some(*id) } else { fresh.next() })
        .collect();
    ids.extend(fresh);
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{get_body, session};
    use axum::http::{Method, Request};
    use djinn_store::{Role, ScannedTrack};
    use serde_json::{json, Value};

    #[test]
    fn a_song_is_banned_when_most_of_its_genres_are() {
        let genre = |n: usize| GenreId::Web(n);
        let banned: HashSet<GenreId> = [genre(1), genre(2)].into();
        assert!(mostly_banned(&[genre(1)], &banned), "1 of 1");
        assert!(!mostly_banned(&[genre(1), genre(8)], &banned), "1 of 2");
        assert!(
            mostly_banned(&[genre(1), genre(2), genre(8)], &banned),
            "2 of 3"
        );
        assert!(
            !mostly_banned(&[genre(1), genre(2), genre(8), genre(9)], &banned),
            "2 of 4"
        );
        assert!(!mostly_banned(&[], &banned), "no genres");
    }

    /// A party with a few songs, an admin, a guest and a mode (2).
    struct Party {
        state: AppState,
        admin: String,
        guest: String,
    }

    impl Party {
        async fn new() -> Self {
            let state = AppState::for_tests().await;
            let song = |title: &str, artist: &str, genre: &str| ScannedTrack {
                path: format!("/m/{title}.flac"),
                title: title.into(),
                artist: Some(artist.into()),
                album: Some(format!("{artist} Album")),
                genre: Some(genre.into()),
                ..Default::default()
            };
            state
                .store
                .save_scanned(&[
                    song("Barn Song", "Hank", "Country"),
                    song("Outlaw Song", "Waylon", "Outlaw Country"),
                    song("Loud Song", "Metal Band", "Heavy Metal"),
                    song("Mixed Song", "Crossover", "Country; Rock"),
                ])
                .await
                .unwrap();
            let admin = session(&state, "ana", Role::Admin).await;
            let guest = session(&state, "bo", Role::User).await;
            crate::smart::refresh(&state).await;
            state.store.create_party_style("Halloween").await.unwrap();
            Self {
                state,
                admin,
                guest,
            }
        }

        async fn send(&self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
            use tower::ServiceExt;
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json")
                .header("cookie", &self.admin)
                .body(axum::body::Body::from(body.to_string()))
                .unwrap();
            let answer = crate::app(self.state.clone())
                .oneshot(request)
                .await
                .unwrap();
            let status = answer.status();
            let bytes = axum::body::to_bytes(answer.into_body(), 1 << 20)
                .await
                .unwrap();
            (
                status,
                serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            )
        }

        async fn get(&self, path: &str) -> Value {
            let (status, body) = get_body(&self.state, path, &self.guest).await;
            assert_eq!(status, StatusCode::OK, "{path}: {body}");
            serde_json::from_str(&body).unwrap()
        }

        async fn id(&self, title: &str) -> i64 {
            let found = self.state.store.search(title, 5).await.unwrap();
            found.tracks[0].id
        }

        async fn ban(&self, kind: &str, reference: &str) -> Value {
            let change = json!({ "add": [{ "kind": kind, "ref": reference, "lean": false }] });
            let (status, rules) = self
                .send(Method::POST, "/api/party/modes/2/rules", change)
                .await;
            assert_eq!(status, StatusCode::OK);
            rules
        }
    }

    fn titles(list: &Value) -> Vec<&str> {
        let mut titles: Vec<&str> = list
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["title"].as_str().unwrap())
            .collect();
        titles.sort_unstable();
        titles
    }

    #[tokio::test]
    async fn a_mode_hides_and_refuses_what_it_bans_until_the_party_ends() {
        let party = Party::new().await;
        let hank = party.id("Barn").await;
        party.ban("genre", "country").await;
        let all = ["Barn Song", "Loud Song", "Mixed Song", "Outlaw Song"];
        let found = party.get("/api/search?q=song").await;
        assert_eq!(titles(&found["tracks"]), all, "not on yet");
        assert_eq!(found["hidden"], false);

        let (status, _) = party
            .send(Method::POST, "/api/party/modes/2/start", json!({}))
            .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        // Only country itself is banned, not its kinds, and not a song
        // that's as much rock.
        let found = party.get("/api/search?q=song").await;
        assert_eq!(
            titles(&found["tracks"]),
            ["Loud Song", "Mixed Song", "Outlaw Song"]
        );
        assert_eq!(found["hidden"], true);
        let found = party.get("/api/search?q=hank").await;
        for kind in ["tracks", "albums", "artists"] {
            assert_eq!(found[kind], json!([]), "{kind}");
        }

        let ask = json!({ "track_id": hank });
        let (status, _) = party.send(Method::POST, "/api/queue", ask.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "not even an admin");

        // A change counts at once.
        let waylon = party.id("Outlaw").await;
        party.ban("track", &waylon.to_string()).await;
        let found = party.get("/api/search?q=song").await;
        assert_eq!(titles(&found["tracks"]), ["Loud Song", "Mixed Song"]);

        let (status, _) = party.send(Method::POST, "/api/party/end", json!({})).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(party.state.store.party_mode().await.unwrap(), None);
        let found = party.get("/api/search?q=song").await;
        assert_eq!(titles(&found["tracks"]), all);
        let (status, _) = party.send(Method::POST, "/api/queue", ask).await;
        assert_eq!(status, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn go_is_left_alone() {
        let party = Party::new().await;
        party.ban("artist", "1").await;
        party.state.store.start_party_mode(2).await.unwrap();
        load(&party.state).await.unwrap();
        let asked = |go: bool| {
            let mut request = Request::new(());
            if go {
                request.extensions_mut().insert(crate::go::GoRequest);
            }
            let state = party.state.clone();
            async move {
                let (mut parts, ()) = request.into_parts();
                let Ok(party) = AtTheParty::from_request_parts(&mut parts, &state).await;
                party.0.is_some()
            }
        };
        assert!(asked(false).await);
        assert!(!asked(true).await);
    }

    #[tokio::test]
    async fn a_preview_replaces_only_what_gets_banned() {
        let party = Party::new().await;
        let preview = |keep: Vec<i64>| {
            let party = &party;
            async move {
                let ask = json!({ "count": 10, "keep": keep });
                let (status, shown) = party
                    .send(Method::POST, "/api/party/modes/2/preview", ask)
                    .await;
                assert_eq!(status, StatusCode::OK, "{shown}");
                shown
            }
        };
        let shown = preview(Vec::new()).await;
        assert_eq!(titles(&shown["songs"]).len(), 4);
        assert_eq!(shown["banned"], 0);
        let [barn, loud, mixed, outlaw] = [
            party.id("Barn").await,
            party.id("Loud").await,
            party.id("Mixed").await,
            party.id("Outlaw").await,
        ];
        party.ban("track", &barn.to_string()).await;
        // The rest stay where they were; the one left takes the place.
        let shown = preview(vec![loud, barn, mixed]).await;
        let ids: Vec<i64> = shown["songs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_i64().unwrap())
            .collect();
        assert_eq!(ids, [loud, outlaw, mixed]);
        assert_eq!(shown["banned"], 1);
        assert_eq!(shown["songs"][0]["genres"], json!(["Metal"]));
    }

    #[tokio::test]
    async fn genres_list_their_kinds_to_choose_from() {
        let party = Party::new().await;
        let (status, body) = get_body(
            &party.state,
            "/api/party/modes/genre?name=country",
            &party.admin,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let kinds: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(kinds["name"], "Country");
        assert_eq!(kinds["songs"], 2);
        let under = kinds["kinds"].as_array().unwrap();
        assert!(
            under
                .iter()
                .any(|k| k["name"] == "Outlaw country" && k["songs"] == 1),
            "{kinds}"
        );
        let (status, body) =
            get_body(&party.state, "/api/party/modes/find?q=count", &party.admin).await;
        assert_eq!(status, StatusCode::OK);
        let found: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(found["genres"][0]["name"], "Country");
        // Everyday isn't a mode, and guests don't set modes.
        let (status, _) = party
            .send(Method::POST, "/api/party/modes/1/start", json!({}))
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = get_body(&party.state, "/api/party/modes/2", &party.guest).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
}
