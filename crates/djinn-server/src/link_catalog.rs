//! Linked servers, stage 2: their music in this library.
//!
//! Owner side: a linked server asks for the catalog of what's shared with
//! it (`/links/catalog`: each song's id and a fingerprint of its details),
//! then the details of the songs it lacks or that changed
//! (`/links/catalog/songs`), and covers as they're wanted (`/links/art/
//! {hash}`). Paths go only as the part inside a shared folder, after the
//! folder's number. Worked out once per stamp and kept in memory.
//!
//! This side: each check-in carries the other's stamp; when it isn't the
//! one last fetched, `sync` fetches what changed into `tracks` (marked
//! linked) and hides what's no longer shared. Songs hide while their server
//! can't be reached and when the link ends, and a song the library has its
//! own copy of stays hidden (`check_copies`).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

use axum::extract::{Path, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use djinn_store::{
    Hidden, Link, LinkedExtras, LinkedSave, ReplayGainTags, ScannedTrack, SharedSong, WantedSong,
    LINKED_PATH_PREFIX,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{ApiError, ApiResult};
use crate::events::ServerEvent;
use crate::links::LinkAuth;
use crate::state::AppState;

/// Songs asked for at once.
const SONGS_PER_ASK: usize = 500;
/// The most songs one linked server may add.
const MOST_SONGS: usize = 500_000;
/// The longest text kept from another server's song.
const LONGEST_TEXT: usize = 500;
const LONGEST_PATH: usize = 2_000;
/// The biggest cover fetched from another server.
const BIGGEST_ART: usize = 20 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/links/catalog", get(catalog))
        .route("/links/catalog/songs", post(catalog_songs))
        .route("/links/catalog/extras", post(catalog_extras))
        .route("/links/art/{hash}", get(art))
}

// --- Owner side ---

/// What's shared with one linked server, as worked out for one stamp.
struct Catalog {
    stamp: String,
    songs: Vec<(SharedSong, String)>,
    by_id: HashMap<i64, usize>,
    art: HashSet<String>,
}

/// Kept per link id; the stamp says when it's out of date.
static CATALOGS: LazyLock<Mutex<HashMap<i64, Arc<Catalog>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The shared folders that are still library folders, each ending in a
/// separator, in the order they were chosen.
pub(crate) async fn shared_folders(state: &AppState, link: &Link) -> anyhow::Result<Vec<String>> {
    let roots = crate::folders::library_roots(state).await?;
    let shared: Vec<String> = serde_json::from_str(&link.shared).unwrap_or_default();
    Ok(shared
        .iter()
        .filter(|s| {
            roots
                .iter()
                .any(|root| std::path::Path::new(s) == root.as_path())
        })
        .map(|text| {
            if text.ends_with(['/', '\\']) {
                text.clone()
            } else {
                format!("{text}{}", std::path::MAIN_SEPARATOR)
            }
        })
        .collect())
}

/// What a linked server compares to notice the catalog changed: the
/// library's lists and the folders shared.
pub(crate) async fn stamp(state: &AppState, folders: &[String]) -> anyhow::Result<String> {
    let library = state.store.shared_stamp().await?;
    let folders = crate::security::hex(&Sha256::digest(serde_json::to_vec(folders)?));
    Ok(format!("{library}.{}", &folders[..12]))
}

/// A song's path as the other side sees it: the shared folder's number
/// and the path inside it, with `/` between folders.
fn shown_path(path: &str, folders: &[String]) -> Option<String> {
    // The longest folder first, should one be inside another.
    let (index, folder) = folders
        .iter()
        .enumerate()
        .filter(|(_, folder)| path.starts_with(folder.as_str()))
        .max_by_key(|(_, folder)| folder.len())?;
    Some(format!(
        "{index}/{}",
        path[folder.len()..].replace('\\', "/")
    ))
}

fn version_of(song: &SharedSong) -> String {
    let digest = Sha256::digest(serde_json::to_vec(song).unwrap_or_default());
    crate::security::hex(&digest[..12])
}

async fn catalog_for(state: &AppState, link: &Link) -> ApiResult<Arc<Catalog>> {
    if link.status != "linked" {
        return Err(ApiError::conflict("not linked yet"));
    }
    let folders = shared_folders(state, link).await?;
    let stamp = stamp(state, &folders).await?;
    if let Some(kept) = CATALOGS
        .lock()
        .ok()
        .and_then(|c| c.get(&link.id).cloned())
        .filter(|c| c.stamp == stamp)
    {
        return Ok(kept);
    }
    let rows = state
        .store
        .shared_songs(&serde_json::to_string(&folders).map_err(anyhow::Error::from)?)
        .await?;
    let mut songs = Vec::with_capacity(rows.len());
    let mut art = HashSet::new();
    for mut song in rows {
        let Some(path) = shown_path(&song.path, &folders) else {
            continue;
        };
        song.path = path;
        for hash in [&song.embedded_art, &song.folder_art, &song.artist_art]
            .into_iter()
            .flatten()
        {
            art.insert(hash.clone());
        }
        let version = version_of(&song);
        songs.push((song, version));
    }
    let by_id = songs
        .iter()
        .enumerate()
        .map(|(i, (song, _))| (song.id, i))
        .collect();
    let catalog = Arc::new(Catalog {
        stamp,
        songs,
        by_id,
        art,
    });
    if let Ok(mut kept) = CATALOGS.lock() {
        kept.retain(|id, _| *id != link.id);
        kept.insert(link.id, Arc::clone(&catalog));
    }
    Ok(catalog)
}

#[derive(Serialize, Deserialize)]
struct CatalogIndex {
    stamp: String,
    /// (id, version) of every song shared.
    songs: Vec<(i64, String)>,
}

async fn catalog(
    State(state): State<AppState>,
    LinkAuth(link): LinkAuth,
) -> ApiResult<Json<CatalogIndex>> {
    let catalog = catalog_for(&state, &link).await?;
    Ok(Json(CatalogIndex {
        stamp: catalog.stamp.clone(),
        songs: catalog
            .songs
            .iter()
            .map(|(song, version)| (song.id, version.clone()))
            .collect(),
    }))
}

#[derive(Serialize, Deserialize)]
struct SongsAsked {
    ids: Vec<i64>,
}

async fn catalog_songs(
    State(state): State<AppState>,
    LinkAuth(link): LinkAuth,
    Json(body): Json<SongsAsked>,
) -> ApiResult<Json<Vec<SharedSong>>> {
    if body.ids.len() > SONGS_PER_ASK {
        return Err(ApiError::bad_request("too many songs at once"));
    }
    let catalog = catalog_for(&state, &link).await?;
    Ok(Json(
        body.ids
            .iter()
            .filter_map(|id| catalog.by_id.get(id))
            .map(|&i| catalog.songs[i].0.clone())
            .collect(),
    ))
}

/// Lyrics, sound analysis and what the AI heard of songs shared with the
/// asker, so its radio, "more like this" and lyrics work on them too.
async fn catalog_extras(
    State(state): State<AppState>,
    LinkAuth(link): LinkAuth,
    Json(body): Json<SongsAsked>,
) -> ApiResult<Json<Vec<LinkedExtras>>> {
    if body.ids.len() > SONGS_PER_ASK {
        return Err(ApiError::bad_request("too many songs at once"));
    }
    let catalog = catalog_for(&state, &link).await?;
    let ids: Vec<i64> = body
        .ids
        .into_iter()
        .filter(|id| catalog.by_id.contains_key(id))
        .collect();
    Ok(Json(state.store.extras_for_link(&ids).await?))
}

/// A cover of a song shared with the asker.
async fn art(
    State(state): State<AppState>,
    LinkAuth(link): LinkAuth,
    Path(hash): Path<String>,
) -> ApiResult<impl IntoResponse> {
    let catalog = catalog_for(&state, &link).await?;
    if !catalog.art.contains(&hash) {
        return Err(ApiError::not_found());
    }
    let art_dir = state.art_dir.as_ref().clone();
    let file = djinn_library::art::path(&art_dir, &hash).ok_or_else(ApiError::not_found)?;
    let bytes = tokio::fs::read(file).await?;
    Ok((
        [(header::CONTENT_TYPE, djinn_library::art::mime_type(&bytes))],
        bytes,
    ))
}

// --- This side ---

/// Links whose catalog is being fetched, so a slow fetch isn't doubled.
static SYNCING: LazyLock<Mutex<HashSet<i64>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

fn text(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.chars().take(LONGEST_TEXT).collect::<String>())
        .filter(|v| !v.trim().is_empty())
}

fn art_hash(value: Option<String>) -> Option<String> {
    value.filter(|h| h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Another server's song as one of this library's, or None if it makes no
/// sense.
fn to_save(server_id: &str, song: SharedSong, version: String) -> Option<LinkedSave> {
    if song.path.len() > LONGEST_PATH || song.path.chars().any(char::is_control) {
        return None;
    }
    let credits: Vec<(String, i64)> = serde_json::from_str(&song.credits).unwrap_or_default();
    let title: String = song.title.chars().take(LONGEST_TEXT).collect();
    Some(LinkedSave {
        their_id: song.id,
        version,
        track: ScannedTrack {
            audio_mark: None,
            path: format!("{LINKED_PATH_PREFIX}{server_id}/{}", song.path),
            size: song.size,
            mtime: song.mtime,
            title,
            artist: text(song.artist),
            album: text(song.album),
            album_artist: text(song.album_artist),
            track_no: song.track_no,
            disc_no: song.disc_no,
            year: song.year,
            genre: text(song.genre),
            duration_ms: song.duration_ms,
            sample_rate: song.sample_rate,
            channels: song.channels,
            codec: text(song.codec),
            embedded_art: art_hash(song.embedded_art),
            folder_art: art_hash(song.folder_art),
            artist_art: art_hash(song.artist_art),
            credits: credits
                .into_iter()
                .filter_map(|(name, featured)| text(Some(name)).map(|n| (n, featured != 0)))
                .take(20)
                .collect(),
            album_owner: text(song.album_owner),
            replay_gain: ReplayGainTags {
                track_gain: song.rg_track_gain,
                track_peak: song.rg_track_peak,
                album_gain: song.rg_album_gain,
                album_peak: song.rg_album_peak,
            },
            tag_problem: None,
        },
        loudness_lufs: song.loudness_lufs,
        loudness_peak: song.loudness_peak,
    })
}

/// Called on every check-in that reached the other server: shows songs
/// hidden while it was away, and fetches its catalog when it changed.
pub(crate) async fn reached(state: &AppState, link: &Link, catalog: Option<&str>) {
    match state.store.back_linked(&link.server_id).await {
        Ok(0) => {}
        Ok(_) => {
            recheck_copies(state).await;
            after_change(state).await
        }
        Err(e) => tracing::warn!(error = %e, "couldn't show a linked server's songs"),
    }
    let Some(stamp) = catalog.filter(|s| *s != link.catalog) else {
        return;
    };
    let Ok(mut syncing) = SYNCING.lock() else {
        return;
    };
    if !syncing.insert(link.id) {
        return;
    }
    drop(syncing);
    let (state, link, stamp) = (state.clone(), link.clone(), stamp.to_owned());
    tokio::spawn(async move {
        match sync(&state, &link).await {
            Ok(()) => {
                let _ = state.store.set_link_catalog(link.id, &stamp).await;
            }
            Err(e) => {
                tracing::warn!(server = %link.server_id, error = %format!("{e:#}"), "couldn't fetch a linked server's music");
            }
        }
        if let Ok(mut syncing) = SYNCING.lock() {
            syncing.remove(&link.id);
        }
    });
}

/// Called when a check-in couldn't reach the other server: once it's been
/// away a while, its songs hide.
pub(crate) async fn unreachable(state: &AppState, link: &Link) {
    crate::link_copies::wake(state);
    if link.status != "linked" {
        return;
    }
    let away = link
        .last_contact
        .is_none_or(|at| djinn_store::now_ms() - at > crate::links::REACHABLE_MS);
    if !away {
        return;
    }
    match state
        .store
        .hide_linked(&link.server_id, None, Hidden::Away)
        .await
    {
        Ok(0) => {}
        Ok(n) => {
            tracing::info!(server = %link.server_id, songs = n, "a linked server is away; its songs are hidden");
            recheck_copies(state).await;
            after_change(state).await;
        }
        Err(e) => tracing::warn!(error = %e, "couldn't hide a linked server's songs"),
    }
}

/// The link ended: its songs go from the library. Their rows stay, so
/// plays and playlists keep them should the two link again.
pub(crate) async fn ended(state: &AppState, server_id: &str) {
    if let Ok(mut kept) = CATALOGS.lock() {
        kept.clear();
    }
    state.link_files.forget_server(server_id);
    crate::link_copies::wake(state);
    if let Err(e) = state.store.forget_link_reports(server_id).await {
        tracing::warn!(error = %e, "couldn't drop reports waiting for a linked server");
    }
    match state.store.hide_linked(server_id, None, Hidden::Gone).await {
        Ok(0) => {}
        Ok(_) => {
            recheck_copies(state).await;
            after_change(state).await
        }
        Err(e) => tracing::warn!(error = %e, "couldn't take a linked server's songs away"),
    }
}

/// Fetches what changed in a linked server's catalog.
pub(crate) async fn sync(state: &AppState, link: &Link) -> anyhow::Result<()> {
    let index: CatalogIndex = crate::links::signed_get(state, link, "/api/links/catalog")
        .await?
        .json()
        .await?;
    if index.songs.len() > MOST_SONGS {
        anyhow::bail!("it shares more songs than DJINN takes from one server");
    }
    let kept: HashMap<i64, (String, String)> = state
        .store
        .linked_kept(&link.server_id)
        .await?
        .into_iter()
        .map(|k| (k.their_id, (k.version, k.hidden)))
        .collect();
    let versions: HashMap<i64, String> = index.songs.iter().cloned().collect();
    let wanted: Vec<i64> = index
        .songs
        .iter()
        .filter(|(id, version)| {
            kept.get(id)
                .is_none_or(|(v, hidden)| v != version || hidden == "gone")
        })
        .map(|(id, _)| *id)
        .collect();
    let gone: Vec<i64> = kept
        .iter()
        .filter(|(id, (_, hidden))| hidden != "gone" && !versions.contains_key(id))
        .map(|(id, _)| *id)
        .collect();
    let mut saved = 0;
    for ids in wanted.chunks(SONGS_PER_ASK) {
        let songs: Vec<SharedSong> = crate::links::signed_post(
            state,
            link,
            "/api/links/catalog/songs",
            &SongsAsked { ids: ids.to_vec() },
        )
        .await?
        .json()
        .await?;
        let batch: Vec<LinkedSave> = songs
            .into_iter()
            .filter_map(|song| {
                let version = versions.get(&song.id)?.clone();
                to_save(&link.server_id, song, version)
            })
            .collect();
        saved += batch.len();
        state
            .store
            .save_linked_songs(&link.server_id, &batch)
            .await?;
        // An older DJINN has no extras to give; its songs still come.
        match fetch_extras(state, link, ids).await {
            Ok(extras) => {
                state
                    .store
                    .save_linked_extras(&link.server_id, &extras)
                    .await?
            }
            Err(e) => {
                tracing::debug!(error = %format!("{e:#}"), "no lyrics or sound analysis from a linked server")
            }
        }
    }
    if !gone.is_empty() {
        state
            .store
            .hide_linked(&link.server_id, Some(&gone), Hidden::Gone)
            .await?;
    }
    tracing::info!(server = %link.server_id, songs = index.songs.len(), fetched = saved, gone = gone.len(), "fetched a linked server's music");
    if saved > 0 || !gone.is_empty() {
        check_copies(state).await?;
        after_change(state).await;
    }
    Ok(())
}

async fn fetch_extras(
    state: &AppState,
    link: &Link,
    ids: &[i64],
) -> anyhow::Result<Vec<LinkedExtras>> {
    Ok(crate::links::signed_post(
        state,
        link,
        "/api/links/catalog/extras",
        &SongsAsked { ids: ids.to_vec() },
    )
    .await?
    .json()
    .await?)
}

/// Hides linked songs the library has its own copy of, and songs another
/// linked server already brings (the server linked first wins, among those
/// that answer or whose song has a copy kept here), and shows ones that are
/// no longer copies. Run after a library check, after fetching a catalog
/// and when a server goes away or comes back.
pub async fn check_copies(state: &AppState) -> anyhow::Result<bool> {
    let linked = state.store.linked_song_facts().await?;
    if linked.is_empty() {
        return Ok(false);
    }
    let now = djinn_store::now_ms();
    let links: Vec<Link> = state
        .store
        .links()
        .await?
        .into_iter()
        .filter(|l| l.status == "linked")
        .collect();
    let away: Vec<String> = links
        .iter()
        .filter(|l| {
            l.last_contact
                .is_none_or(|at| now - at > crate::links::REACHABLE_MS)
        })
        .map(|l| l.server_id.clone())
        .collect();
    let own = djinn_library::playlist_match::SongIndex::new(state.store.song_facts().await?);
    let order: Vec<String> = links.iter().map(|l| l.server_id.clone()).collect();
    let copies = find_copies(&own, linked, &order, &away);
    Ok(state.store.set_linked_copies(&copies, &away).await? > 0)
}

/// `check_copies`, with a failure only logged.
async fn recheck_copies(state: &AppState) {
    if let Err(e) = check_copies(state).await {
        tracing::warn!(error = %format!("{e:#}"), "couldn't check linked songs for copies");
    }
}

fn wanted(song: &djinn_store::SongFacts) -> WantedSong {
    WantedSong {
        title: song.title.clone(),
        artist: song.artist.clone().or(song.album_artist.clone()),
        album: None,
        duration_ms: song.duration_ms,
        path: None,
        either_way: false,
    }
}

/// (linked song, the song it's a copy of): the library's own first, then
/// songs of servers earlier in `order` (reachable ones before away ones).
fn find_copies(
    own: &djinn_library::playlist_match::SongIndex,
    linked: Vec<djinn_store::LinkedFacts>,
    order: &[String],
    away: &[String],
) -> Vec<(i64, i64)> {
    let mut copies = Vec::new();
    let mut by_server: Vec<(String, Vec<djinn_store::LinkedFacts>)> =
        order.iter().map(|id| (id.clone(), Vec::new())).collect();
    by_server.sort_by_key(|(id, _)| away.contains(id));
    for song in linked {
        if let Some(found) = own.find(&wanted(&song.song)) {
            copies.push((song.song.id, found));
        } else if let Some((_, list)) = by_server.iter_mut().find(|(id, _)| *id == song.server_id) {
            list.push(song);
        }
    }
    let mut shown: Vec<djinn_store::SongFacts> = Vec::new();
    for (server, songs) in by_server {
        let earlier = djinn_library::playlist_match::SongIndex::new(shown.clone());
        let is_away = away.contains(&server);
        for song in songs {
            if let Some(found) = earlier.find(&wanted(&song.song)) {
                copies.push((song.song.id, found));
            } else if !is_away || song.kept {
                shown.push(song.song);
            }
        }
    }
    copies
}

/// After linked songs came, went or changed: album and artist pictures
/// and years, genres, the smart mix and every open page catch up.
async fn after_change(state: &AppState) {
    crate::link_copies::wake(state);
    if let Err(e) = state.store.refresh_artwork().await {
        tracing::warn!(error = %e, "couldn't refresh albums after linked songs changed");
    }
    if let Err(e) = crate::genre_sources::choose_now(state).await {
        tracing::warn!(error = %format!("{e:#}"), "couldn't work out genres for linked songs");
    }
    let _ = state.events.send(ServerEvent::LibraryChanged);
    crate::smart::refresh(state).await;
    crate::duplicates::refresh(state);
}

/// A cover a linked server's song uses that isn't here yet: fetched from
/// that server and kept with the others. True if it's here now.
pub async fn fetch_art(state: &AppState, hash: &str) -> bool {
    let well_formed = hash.len() == 32 && hash.bytes().all(|b| b.is_ascii_hexdigit());
    if !well_formed {
        return false;
    }
    let Ok(Some(server_id)) = state.store.linked_art_server(hash).await else {
        return false;
    };
    let Ok(Some(link)) = state.store.link_by_server(&server_id).await else {
        return false;
    };
    if link.status != "linked" {
        return false;
    }
    let fetched = async {
        let response =
            crate::links::signed_get(state, &link, &format!("/api/links/art/{hash}")).await?;
        if response
            .content_length()
            .is_some_and(|n| n > BIGGEST_ART as u64)
        {
            anyhow::bail!("too big");
        }
        let bytes = response.bytes().await?;
        if bytes.len() > BIGGEST_ART {
            anyhow::bail!("too big");
        }
        let art_dir = state.art_dir.as_ref().clone();
        let stored =
            tokio::task::spawn_blocking(move || djinn_library::art::store(&art_dir, &bytes))
                .await??;
        // Content-addressed: anything else isn't the picture asked for.
        if stored != hash {
            let art_dir = state.art_dir.as_ref().clone();
            let _ = djinn_library::art::remove(&art_dir, &stored);
            anyhow::bail!("another picture came");
        }
        anyhow::Ok(())
    };
    match fetched.await {
        Ok(()) => true,
        Err(e) => {
            tracing::debug!(server = %server_id, error = %format!("{e:#}"), "couldn't fetch a linked song's cover");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linked(id: i64, server: &str, title: &str, kept: bool) -> djinn_store::LinkedFacts {
        djinn_store::LinkedFacts {
            song: djinn_store::SongFacts {
                id,
                path: format!("djinn-link://{server}/0/{title}.mp3"),
                title: title.into(),
                artist: Some("Kitchen Band".into()),
                album_artist: None,
                duration_ms: Some(200_000),
            },
            server_id: server.into(),
            kept,
        }
    }

    #[test]
    fn a_song_two_linked_servers_have_shows_once() {
        use djinn_library::playlist_match::SongIndex;
        let own = SongIndex::new(vec![djinn_store::SongFacts {
            id: 1,
            path: "/m/mine.mp3".into(),
            title: "Mine".into(),
            artist: Some("Kitchen Band".into()),
            album_artist: None,
            duration_ms: Some(200_000),
        }]);
        let songs = || {
            vec![
                linked(10, "a", "Morning Song", false),
                linked(11, "a", "Mine", false),
                linked(20, "b", "Morning Song", false),
                linked(21, "b", "Hallway Echo", false),
                linked(22, "b", "Morning Song", false),
            ]
        };
        let order = ["a".to_owned(), "b".to_owned()];
        let mut copies = find_copies(&own, songs(), &order, &[]);
        copies.sort();
        // Own copies first; the first linked server wins; one server's
        // own two copies aren't compared with each other.
        assert_eq!(copies, vec![(11, 1), (20, 10), (22, 10)]);

        // With the first server away its songs can't be the one shown.
        let mut copies = find_copies(&own, songs(), &order, &["a".to_owned()]);
        copies.sort();
        assert_eq!(copies, vec![(10, 20), (11, 1)]);

        // With both away, only a song whose file is kept here can be.
        let both = ["a".to_owned(), "b".to_owned()];
        assert_eq!(find_copies(&own, songs(), &order, &both), vec![(11, 1)]);
        let mut kept = songs();
        kept[0].kept = true;
        let mut copies = find_copies(&own, kept, &order, &both);
        copies.sort();
        assert_eq!(copies, vec![(11, 1), (20, 10), (22, 10)]);
    }

    #[test]
    fn paths_go_as_the_part_inside_the_shared_folder() {
        let folders = vec![
            "/m/".to_owned(),
            "/m/rock/".to_owned(),
            "D:\\Music\\".to_owned(),
        ];
        assert_eq!(
            shown_path("/m/a/b.flac", &folders).as_deref(),
            Some("0/a/b.flac")
        );
        assert_eq!(
            shown_path("/m/rock/x.mp3", &folders).as_deref(),
            Some("1/x.mp3")
        );
        assert_eq!(
            shown_path("D:\\Music\\A\\b.mp3", &folders).as_deref(),
            Some("2/A/b.mp3")
        );
        assert_eq!(shown_path("/other/b.flac", &folders), None);
    }

    #[test]
    fn a_song_that_makes_no_sense_is_left_out_and_text_is_cut() {
        let song = SharedSong {
            id: 4,
            path: "0/a.flac".into(),
            title: "t".repeat(2_000),
            credits: r#"[["Kitchen Band",0],["Hall Singer",1]]"#.into(),
            embedded_art: Some("../../etc/passwd".into()),
            folder_art: Some("0123456789abcdef0123456789abcdef".into()),
            ..Default::default()
        };
        let saved = to_save("srv", song.clone(), "v".into()).unwrap();
        assert_eq!(saved.track.path, "djinn-link://srv/0/a.flac");
        assert_eq!(saved.track.title.len(), LONGEST_TEXT);
        assert_eq!(saved.track.embedded_art, None);
        assert!(saved.track.folder_art.is_some());
        assert_eq!(
            saved.track.credits,
            [
                ("Kitchen Band".to_owned(), false),
                ("Hall Singer".to_owned(), true)
            ]
        );
        let mut odd = song;
        odd.path = "0/a\nb".into();
        assert!(to_save("srv", odd, "v".into()).is_none());
    }
}
