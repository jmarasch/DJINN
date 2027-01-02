//! Browsing the library: search, tracks, albums, artists, art, rescans,
//! and tag corrections.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::Ordering;

use axum::body::{to_bytes, Body};
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use djinn_library::{art, ScanProgress};
use djinn_store::{
    Album, AlbumDetail, AlbumFilter, AlbumSort, ArtistDetail, ArtistSort, ArtistSummary, Counts,
    Jump, Page, SearchResults, TagChange, TagEdit, Track, TrackSort,
};
use serde::{Deserialize, Serialize};

use crate::auth::{AdminUser, CurrentUser};
use crate::error::{ApiError, ApiResult};
use crate::events::{LookupStatus, ServerEvent};
use crate::party_modes::AtTheParty;
use crate::settings;
use crate::state::AppState;

const DEFAULT_SEARCH_LIMIT: i64 = 20;
const MAX_SEARCH_LIMIT: i64 = 100;
const DEFAULT_PAGE: i64 = 50;
const MAX_PAGE: i64 = 200;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/search", get(search))
        .route("/search/ask", get(ask))
        .route("/tracks", get(tracks))
        .route("/tracks/jumps", get(track_jumps))
        .route("/tracks/{id}", get(track))
        .route("/tracks/{id}/edit", get(track_edit))
        .route("/tracks/edit", put(edit_tracks))
        .route("/albums", get(albums))
        .route("/albums/jumps", get(album_jumps))
        .route("/albums/{id}", get(album))
        .route("/artists", get(artists))
        .route("/artists/jumps", get(artist_jumps))
        .route("/artists/{id}", get(artist))
        .route("/artists/{id}/songs", get(artist_songs))
        .route(
            "/artists/{id}/pictures",
            get(artist_pictures).post(add_artist_picture),
        )
        .route("/artists/{id}/pictures/manage", get(manage_artist_pictures))
        .route(
            "/artists/{id}/pictures/unsplash",
            get(search_unsplash).post(add_unsplash_picture),
        )
        .route("/artists/{id}/pictures/order", put(order_artist_pictures))
        .route(
            "/artists/{id}/pictures/recheck",
            post(recheck_artist_pictures),
        )
        .route(
            "/artists/{id}/pictures/{hash}",
            delete(remove_artist_picture),
        )
        .route("/artists/{id}/edit", put(edit_artist))
        .route("/art/{hash}", get(cover_art))
        .route("/library/rescan", post(rescan))
        .route("/library/artist-info", post(artist_info))
        .route("/library/open-art-folder", post(open_art_folder))
        .route("/library/art-cache", get(art_cache_status))
        .route("/library/status", get(status))
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
    limit: Option<i64>,
}

#[derive(Serialize)]
struct SearchResponse {
    #[serde(flatten)]
    results: SearchResults,
    /// Songs fitting the query read as a description ("80's hair metal").
    described: Option<crate::smart::Described>,
    /// The AI reader might understand it better: ask `/search/ask`.
    ask: bool,
    /// Songs whose lyrics have the words, with the line that matched.
    lyrics: Vec<crate::lyrics::LyricHit>,
    /// The party mode that's on hid something that matched.
    hidden: bool,
}

/// Songs found by their words, at most.
const LYRIC_HITS: i64 = 20;
/// How much further a search looks while a party mode may hide matches.
const LOOK_FURTHER: i64 = 4;

async fn search(
    CurrentUser(user): CurrentUser,
    party: AtTheParty,
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> ApiResult<Json<SearchResponse>> {
    let limit = query
        .limit
        .unwrap_or(DEFAULT_SEARCH_LIMIT)
        .clamp(1, MAX_SEARCH_LIMIT);
    let further = if party.0.is_some() { LOOK_FURTHER } else { 1 };
    let mut results = state.store.search(&query.q, limit * further).await?;
    let plain_found =
        !results.tracks.is_empty() || !results.albums.is_empty() || !results.artists.is_empty();
    let allowed = crate::reader::allowed_for(&state, &user).await;
    let read = allowed.then(|| state.ai.reader.cached(&query.q)).flatten();
    let ask =
        allowed && read.is_none() && crate::smart::worth_asking(&state, &query.q, plain_found);
    let described =
        crate::smart::describe(&state, &query.q, plain_found, read.as_ref(), &party).await?;
    let mut lyrics = crate::lyrics::search(&state, &query.q, LYRIC_HITS * further, false).await?;
    // Counted before hiding anything, so the search log doesn't take a
    // banned song for a missing one.
    let found = results.tracks.len()
        + results.albums.len()
        + results.artists.len()
        + described.as_ref().map_or(0, |d| d.tracks.len())
        + lyrics.len();
    crate::wishes_api::log_search(&state, user.id, &query.q, found);
    let matched =
        |r: &SearchResults, l: usize| r.tracks.len() + r.albums.len() + r.artists.len() + l;
    let before = matched(&results, lyrics.len());
    party.tracks(&mut results.tracks);
    results.albums.retain(|a| party.album(a.id));
    results.artists.retain(|a| party.artist(a.id));
    lyrics.retain(|hit| party.song(hit.track.id));
    let hidden = matched(&results, lyrics.len()) < before;
    let most = usize::try_from(limit).unwrap_or(0);
    results.tracks.truncate(most);
    results.albums.truncate(most);
    results.artists.truncate(most);
    lyrics.truncate(usize::try_from(LYRIC_HITS).unwrap_or(0));
    Ok(Json(SearchResponse {
        hidden,
        described,
        results,
        ask,
        lyrics,
    }))
}

/// The query read by the AI reader (a few seconds), as a description.
async fn ask(
    CurrentUser(user): CurrentUser,
    party: AtTheParty,
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> ApiResult<Json<Option<crate::smart::Described>>> {
    if !crate::reader::allowed_for(&state, &user).await {
        return Ok(Json(None));
    }
    let Some(read) = crate::reader::read(&state, &query.q).await else {
        return Ok(Json(None));
    };
    Ok(Json(
        crate::smart::describe(&state, &query.q, false, Some(&read), &party).await?,
    ))
}

#[derive(Deserialize)]
struct PageQuery {
    #[serde(default)]
    offset: i64,
    limit: Option<i64>,
    #[serde(default)]
    sort: TrackSort,
    /// Only songs with lyrics (`words`) or timed lyrics (`timed`).
    #[serde(default)]
    lyrics: djinn_store::LyricsFilter,
    /// Admins only: songs of this library (`here`) or of one linked server
    /// (its id).
    from: Option<String>,
}

impl PageQuery {
    fn bounds(&self) -> (i64, i64) {
        (
            self.offset.max(0),
            self.limit.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE),
        )
    }
}

#[derive(Deserialize)]
struct ArtistQuery {
    #[serde(default)]
    offset: i64,
    limit: Option<i64>,
    #[serde(default)]
    sort: ArtistSort,
}

/// A row in the library's artist or album list, with how often its songs
/// were played and how many people favorited it.
#[derive(Serialize)]
struct Counted<T> {
    #[serde(flatten)]
    item: T,
    #[serde(flatten)]
    counts: Counts,
}

fn counted<T>(
    page: Page<T>,
    id: impl Fn(&T) -> i64,
    mut counts: HashMap<i64, Counts>,
) -> Page<Counted<T>> {
    Page {
        total: page.total,
        items: page
            .items
            .into_iter()
            .map(|item| Counted {
                counts: counts.remove(&id(&item)).unwrap_or_default(),
                item,
            })
            .collect(),
    }
}

async fn artists(
    _: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<ArtistQuery>,
) -> ApiResult<Json<Page<Counted<ArtistSummary>>>> {
    let (offset, limit) = PageQuery {
        offset: query.offset,
        limit: query.limit,
        sort: TrackSort::default(),
        lyrics: djinn_store::LyricsFilter::All,
        from: None,
    }
    .bounds();
    let show = settings::flag(&state.store, "show_collaboration_artists", true).await?;
    let page = state
        .store
        .artists_page_filtered(query.sort, show, offset, limit)
        .await?;
    let ids: Vec<i64> = page.items.iter().map(|a| a.id).collect();
    let counts = state
        .store
        .artist_counts(&ids, play_count_percent(&state).await?)
        .await?;
    Ok(Json(counted(page, |a| a.id, counts)))
}

#[derive(Deserialize)]
struct AlbumQuery {
    #[serde(default)]
    offset: i64,
    limit: Option<i64>,
    #[serde(default)]
    sort: AlbumSort,
    #[serde(default)]
    filter: AlbumFilter,
}

async fn albums(
    _: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<AlbumQuery>,
) -> ApiResult<Json<Page<Counted<Album>>>> {
    let page = PageQuery {
        offset: query.offset,
        limit: query.limit,
        sort: TrackSort::default(),
        lyrics: djinn_store::LyricsFilter::All,
        from: None,
    };
    let (offset, limit) = page.bounds();
    let page = state
        .store
        .albums_page_filtered(query.sort, query.filter, offset, limit)
        .await?;
    let ids: Vec<i64> = page.items.iter().map(|a| a.id).collect();
    let counts = state
        .store
        .album_counts(&ids, play_count_percent(&state).await?)
        .await?;
    Ok(Json(counted(page, |a| a.id, counts)))
}

/// Where each letter starts in the artist list, for the jump strip.
async fn artist_jumps(
    _: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<ArtistQuery>,
) -> ApiResult<Json<Vec<Jump>>> {
    let show = settings::flag(&state.store, "show_collaboration_artists", true).await?;
    Ok(Json(
        state.store.artist_jumps_filtered(query.sort, show).await?,
    ))
}

/// Where each letter or year starts in the album list.
async fn album_jumps(
    _: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<AlbumQuery>,
) -> ApiResult<Json<Vec<Jump>>> {
    Ok(Json(
        state
            .store
            .album_jumps_filtered(query.sort, query.filter)
            .await?,
    ))
}

/// Where each letter or year starts in the song list.
async fn track_jumps(
    _: CurrentUser,
    State(state): State<AppState>,
    Query(page): Query<PageQuery>,
) -> ApiResult<Json<Vec<Jump>>> {
    // A list picked by lyrics changes as they're found: no jumps for it.
    if page.lyrics != djinn_store::LyricsFilter::All || page.from.is_some() {
        return Ok(Json(Vec::new()));
    }
    Ok(Json(state.store.track_jumps(page.sort).await?))
}

/// A song in the library's song list, with a genre or two to show.
#[derive(Serialize)]
struct ListedTrack {
    #[serde(flatten)]
    track: Track,
    genres: Vec<String>,
    #[serde(flatten)]
    counts: Counts,
}

async fn tracks(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Query(page): Query<PageQuery>,
) -> ApiResult<Json<Page<ListedTrack>>> {
    let (offset, limit) = page.bounds();
    // Whose music it is stays between admins.
    let from = page.from.as_deref().filter(|_| user.is_admin());
    let found = state
        .store
        .tracks_page_picked(page.sort, page.lyrics, from, offset, limit)
        .await?;
    let mut genres = crate::smart::list_genres(&state, found.items.iter().map(|t| t.id));
    let ids: Vec<i64> = found.items.iter().map(|t| t.id).collect();
    let mut counts = state
        .store
        .track_counts(&ids, play_count_percent(&state).await?)
        .await?;
    Ok(Json(Page {
        total: found.total,
        items: found
            .items
            .into_iter()
            .map(|track| ListedTrack {
                genres: genres.remove(&track.id).unwrap_or_default(),
                counts: counts.remove(&track.id).unwrap_or_default(),
                track,
            })
            .collect(),
    }))
}

async fn track(
    _: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Track>> {
    state
        .store
        .track(id)
        .await?
        .map(Json)
        .ok_or_else(ApiError::not_found)
}

#[derive(Serialize)]
struct TrackEdit {
    track: Track,
    /// The fields corrected in the app; the rest come from the file.
    edited: TagEdit,
}

async fn track_edit(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<TrackEdit>> {
    let track = state
        .store
        .track(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let edited = state.store.tag_edit(id).await?;
    Ok(Json(TrackEdit { track, edited }))
}

/// Corrections for some songs. A field left out stays as it is, null goes
/// back to the file's value, and a value replaces it.
#[derive(Deserialize)]
struct EditTracks {
    track_ids: Vec<i64>,
    #[serde(default, deserialize_with = "present")]
    title: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    artist: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    album: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    album_artist: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    year: Option<Option<i64>>,
    #[serde(default, deserialize_with = "present")]
    genre: Option<Option<String>>,
}

/// Tells a field sent as null (`Some(None)`) from one left out (`None`).
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// A text correction, trimmed. Empty goes back to the file's value.
fn text_field(field: Option<Option<String>>, name: &str) -> ApiResult<Option<Option<String>>> {
    let Some(value) = field else {
        return Ok(None);
    };
    let value = value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    if let Some(v) = &value {
        if v.chars().count() > 300 || v.chars().any(char::is_control) {
            return Err(ApiError::bad_request(format!(
                "the {name} should be plain text, at most 300 characters"
            )));
        }
    }
    Ok(Some(value))
}

async fn edit_tracks(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<EditTracks>,
) -> ApiResult<StatusCode> {
    if body.track_ids.is_empty() || body.track_ids.len() > 5_000 {
        return Err(ApiError::bad_request("pick 1 to 5000 songs"));
    }
    if let Some(Some(year)) = body.year {
        if djinn_store::real_year(year).is_none() {
            return Err(ApiError::bad_request(format!(
                "the year should be 1000 to {}",
                djinn_store::latest_year()
            )));
        }
    }
    let change = TagChange {
        title: text_field(body.title, "title")?,
        artist: text_field(body.artist, "artist")?,
        album: text_field(body.album, "album")?,
        album_artist: text_field(body.album_artist, "album artist")?,
        year: body.year,
        genre: text_field(body.genre, "genre")?,
        ..TagChange::default()
    };
    let paths = state.store.edit_tags(&body.track_ids, &change).await?;
    reread(&state, &paths).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Corrections for an artist: a new name on every song and album they're
/// on, and genres for the songs they lead. Left out stays, null goes back
/// to the files' values.
#[derive(Deserialize)]
struct EditArtist {
    #[serde(default, deserialize_with = "present")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    genre: Option<Option<String>>,
}

#[derive(Serialize)]
struct EditedArtist {
    /// Where the artist is now; a new name can make them a new artist.
    id: i64,
}

async fn edit_artist(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<EditArtist>,
) -> ApiResult<Json<EditedArtist>> {
    let old = state
        .store
        .artist(id)
        .await?
        .ok_or_else(ApiError::not_found)?
        .artist
        .name;
    let name = text_field(body.name, "name")?;
    let genre = text_field(body.genre, "genre")?;
    let songs = state.store.artist_songs(id).await?;
    let mut paths = Vec::new();
    match &name {
        None => {}
        Some(None) => {
            let ids: Vec<i64> = songs.iter().map(|s| s.id).collect();
            let change = TagChange {
                artist: Some(None),
                album_artist: Some(None),
                ..Default::default()
            };
            paths.extend(state.store.edit_tags(&ids, &change).await?);
        }
        Some(Some(new)) => {
            // Songs whose credits end up the same are corrected together.
            let mut groups: BTreeMap<(Option<String>, Option<String>), Vec<i64>> = BTreeMap::new();
            for song in &songs {
                let artist = song.artist.as_deref().and_then(|a| renamed(a, &old, new));
                let album_artist = song
                    .album_artist
                    .as_deref()
                    .and_then(|a| renamed(a, &old, new));
                if artist.is_some() || album_artist.is_some() {
                    groups
                        .entry((artist, album_artist))
                        .or_default()
                        .push(song.id);
                }
            }
            for ((artist, album_artist), ids) in groups {
                let change = TagChange {
                    artist: artist.map(Some),
                    album_artist: album_artist.map(Some),
                    ..Default::default()
                };
                paths.extend(state.store.edit_tags(&ids, &change).await?);
            }
            state.store.rename_artist(id, new).await?;
        }
    }
    if let Some(genre) = genre {
        let led: Vec<i64> = songs.iter().filter(|s| s.leads).map(|s| s.id).collect();
        let change = TagChange {
            genre: Some(genre),
            ..Default::default()
        };
        paths.extend(state.store.edit_tags(&led, &change).await?);
    }
    paths.sort();
    paths.dedup();
    if !paths.is_empty() {
        reread(&state, &paths).await?;
    }
    let now = match name {
        Some(Some(new)) => state.store.artist_named(&new).await?,
        // Whoever the files name on a song they led.
        Some(None) => match songs.iter().find(|s| s.leads).or(songs.first()) {
            Some(song) => state.store.track(song.id).await?.and_then(|t| t.artist_id),
            None => None,
        },
        None => None,
    };
    Ok(Json(EditedArtist {
        id: now.unwrap_or(id),
    }))
}

/// `credit` with the name `old` replaced by `new` wherever it stands as a
/// whole name ("A feat. Old" becomes "A feat. New"); `None` if it isn't in
/// there.
fn renamed(credit: &str, old: &str, new: &str) -> Option<String> {
    let is_name = |c: char| c.is_alphanumeric();
    let mut out = String::with_capacity(credit.len());
    let mut rest = credit;
    let mut found = false;
    while !rest.is_empty() {
        let starts_word = !out.chars().next_back().is_some_and(is_name);
        let at = rest
            .get(..old.len())
            .filter(|s| s.eq_ignore_ascii_case(old));
        let ends_word = !rest[at.map_or(0, str::len)..].starts_with(is_name);
        if let (Some(at), true, true) = (at, starts_word, ends_word) {
            out.push_str(new);
            rest = &rest[at.len()..];
            found = true;
        } else if let Some(c) = rest.chars().next() {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    found.then_some(out)
}

/// Reads files again after something changed how they read (a correction,
/// an identification), and tells everyone.
pub async fn reread(state: &AppState, paths: &[String]) -> ApiResult<()> {
    let roots = crate::folders::library_roots(state).await?;
    djinn_library::reread(&state.store, &roots, &state.art_dir, paths)
        .await
        .map_err(anyhow::Error::from)?;
    // A genre corrected by hand counts at once, not after the next lookup.
    crate::genre_sources::choose_now(state).await?;
    let _ = state.events.send(ServerEvent::LibraryChanged);
    crate::smart::refresh(state).await;
    // A new name makes a new artist or album to look up.
    if settings::lookups_on(&state.store).await {
        start_artist_lookup(state, false);
    }
    Ok(())
}

async fn album(
    _: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<AlbumDetail>> {
    state
        .store
        .album(id)
        .await?
        .map(Json)
        .ok_or_else(ApiError::not_found)
}

#[derive(Deserialize)]
struct SongPage {
    #[serde(default)]
    offset: i64,
    limit: Option<i64>,
}

#[derive(Serialize)]
struct ArtistSongs {
    /// Songs in all.
    total: i64,
    tracks: Vec<djinn_store::Track>,
}

/// Every song by an artist, a page at a time (up to 5,000, enough to play
/// them all).
async fn artist_songs(
    _: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(page): Query<SongPage>,
) -> ApiResult<Json<ArtistSongs>> {
    let limit = page.limit.unwrap_or(100).clamp(1, 5000);
    let (total, tracks) = state.store.artist_song_page(id, page.offset, limit).await?;
    Ok(Json(ArtistSongs { total, tracks }))
}

async fn artist(
    _: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<ArtistDetail>> {
    let mut artist = state
        .store
        .artist(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if artist.genres.as_deref().is_none_or(|g| g.trim().is_empty()) {
        artist.genres = crate::smart::song_genres(&state, id);
    }
    Ok(Json(artist))
}

#[derive(Deserialize)]
pub struct ArtQuery {
    /// Thumbnail size in pixels (128 or 512); omit for the original.
    pub size: Option<u32>,
}

/// Cover art by content hash, optionally as a thumbnail.
async fn cover_art(
    _: CurrentUser,
    State(state): State<AppState>,
    Path(hash): Path<String>,
    Query(query): Query<ArtQuery>,
) -> ApiResult<impl IntoResponse> {
    serve_art(&state, hash, query).await
}

pub async fn serve_art(
    state: &AppState,
    hash: String,
    query: ArtQuery,
) -> ApiResult<impl IntoResponse + use<>> {
    let art_dir = state.art_dir.as_ref().clone();
    // A linked server's cover is fetched the first time it's wanted.
    if art::path(&art_dir, &hash).is_none() && !crate::link_catalog::fetch_art(state, &hash).await {
        return Err(ApiError::not_found());
    }
    let file = tokio::task::spawn_blocking(move || match query.size {
        Some(size) => art::thumbnail(&art_dir, &hash, size),
        None => Ok(art::path(&art_dir, &hash)),
    })
    .await
    .map_err(anyhow::Error::from)?
    .map_err(anyhow::Error::from)?
    .ok_or_else(ApiError::not_found)?;
    let bytes = tokio::fs::read(file).await?;
    Ok((
        [
            (header::CONTENT_TYPE, art::mime_type(&bytes)),
            // Content-addressed: a hash never changes meaning.
            (
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable",
            ),
        ],
        bytes,
    ))
}

#[derive(Serialize)]
struct LibraryStatus {
    scanning: bool,
    last_scan: Option<ScanProgress>,
    tracks: i64,
    /// The background work after a check, for the progress bar: sound
    /// analysis, then AI listening; artist lookups alongside.
    analysis: crate::events::LoudnessStatus,
    listening: crate::ai::Listening,
    lookup_running: bool,
    /// Finding lyrics, alongside like the lookups.
    lyrics: crate::lyrics::Progress,
    /// Where cover art and artist photos are cached.
    art_dir: String,
}

async fn status(_: CurrentUser, State(state): State<AppState>) -> ApiResult<Json<LibraryStatus>> {
    Ok(Json(LibraryStatus {
        scanning: state.scan.running.load(Ordering::Relaxed),
        last_scan: state.scan.last.lock().ok().and_then(|l| l.clone()),
        tracks: state.store.track_count().await?,
        analysis: crate::audio_api::loudness_status(&state).await?,
        listening: crate::ai::listening(&state).await?,
        lookup_running: state.scan.lookup_running.load(Ordering::Acquire),
        lyrics: crate::lyrics::progress(&state).await?,
        art_dir: state.art_dir.display().to_string(),
    }))
}

/// Opens the image cache in the file manager of the computer DJINN runs
/// on (admin).
async fn open_art_folder(_: AdminUser, State(state): State<AppState>) -> ApiResult<StatusCode> {
    std::fs::create_dir_all(state.art_dir.as_ref()).map_err(anyhow::Error::from)?;
    open::that_detached(state.art_dir.as_ref()).map_err(|e| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            format!("couldn't open the folder on this computer: {e}"),
        )
    })?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct ArtCacheStatus {
    used_bytes: u64,
    max_bytes: u64,
}

async fn art_cache_status(
    _: AdminUser,
    State(state): State<AppState>,
) -> ApiResult<Json<ArtCacheStatus>> {
    let limits = PictureSettings::load(&state.store).await?;
    let dir = state.art_dir.as_ref().clone();
    let used_bytes = tokio::task::spawn_blocking(move || art::cache_usage(&dir))
        .await
        .map_err(anyhow::Error::from)??;
    Ok(Json(ArtCacheStatus {
        used_bytes,
        max_bytes: (limits.cache_mb as u64).saturating_mul(1024 * 1024),
    }))
}

/// What a request to start background work did.
#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum StartOutcome {
    /// It started now.
    Started,
    /// One is already running; nothing new was started.
    Running,
    /// One is running; this one runs right after it.
    Queued,
}

#[derive(Serialize)]
struct StartResponse {
    status: StartOutcome,
}

fn started(status: StartOutcome) -> (StatusCode, Json<StartResponse>) {
    let code = match status {
        StartOutcome::Started | StartOutcome::Queued => StatusCode::ACCEPTED,
        StartOutcome::Running => StatusCode::OK,
    };
    (code, Json(StartResponse { status }))
}

async fn rescan(_: AdminUser, State(state): State<AppState>) -> (StatusCode, Json<StartResponse>) {
    started(if start_scan(&state) {
        StartOutcome::Started
    } else {
        StartOutcome::Running
    })
}

#[derive(Deserialize, Default)]
struct LookupRequest {
    /// Look up every artist again, not just new or stale ones.
    #[serde(default)]
    force: bool,
}

/// Looks up artist photos and bios online now (admin). If a lookup is
/// already running, a "recheck all" is queued to run right after it.
async fn artist_info(
    _: AdminUser,
    State(state): State<AppState>,
    body: Option<Json<LookupRequest>>,
) -> (StatusCode, Json<StartResponse>) {
    let force = body.map(|Json(b)| b.force).unwrap_or_default();
    if start_artist_lookup(&state, force) {
        return started(StartOutcome::Started);
    }
    if force {
        state.scan.lookup_force_next.store(true, Ordering::Release);
        return started(StartOutcome::Queued);
    }
    started(StartOutcome::Running)
}

/// Current lookup state, for clients and the SSE snapshot.
pub fn lookup_status(state: &AppState) -> LookupStatus {
    let last = state.scan.lookup_last.lock().ok().and_then(|l| l.clone());
    LookupStatus {
        running: state.scan.lookup_running.load(Ordering::Acquire),
        finished_at: last.as_ref().map(|(_, at)| *at),
        last: last.map(|(summary, _)| summary),
    }
}

/// Setting key: 1 to show slideshows of more artist pictures, from
/// Wikimedia Commons (with artist photos and bios, and MusicBrainz).
pub const ARTIST_PICTURES: &str = "artist_pictures";

/// How much of a song a play must hear to count in the library lists, in percent.
pub const PLAY_COUNT_PERCENT: &str = "play_count_percent";
pub const PLAY_COUNT_PERCENT_DEFAULT: i64 = 50;

async fn play_count_percent(state: &AppState) -> anyhow::Result<i64> {
    Ok(
        settings::number(&state.store, PLAY_COUNT_PERCENT, PLAY_COUNT_PERCENT_DEFAULT)
            .await?
            .clamp(0, 100),
    )
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct PictureSettings {
    /// Most slideshow pictures kept for one artist.
    pub count: i64,
    /// Space for one artist's slideshow, 0 for no separate limit.
    pub per_artist_mb: i64,
    /// Whole art cache including covers and thumbnails, 0 for no limit.
    pub cache_mb: i64,
    /// Longest side of a stored artist picture.
    pub max_edge: i64,
    /// Source images smaller than these dimensions are skipped.
    pub min_width: i64,
    pub min_height: i64,
    pub deezer: bool,
    pub wikipedia: bool,
    pub commons: bool,
    pub fanart: bool,
    pub fanart_key: String,
    pub audiodb: bool,
    pub audiodb_key: String,
    pub unsplash: bool,
    pub unsplash_key: String,
    pub allow_remote: bool,
}

impl Default for PictureSettings {
    fn default() -> Self {
        Self {
            count: 8,
            per_artist_mb: 20,
            cache_mb: 0,
            max_edge: 1920,
            min_width: 800,
            min_height: 450,
            deezer: true,
            wikipedia: true,
            commons: true,
            fanart: false,
            fanart_key: String::new(),
            audiodb: false,
            audiodb_key: "123".into(),
            unsplash: false,
            unsplash_key: String::new(),
            allow_remote: false,
        }
    }
}

impl PictureSettings {
    pub async fn load(store: &djinn_store::Store) -> anyhow::Result<Self> {
        let default = Self::default();
        Ok(Self {
            count: settings::number(store, "artist_picture_count", default.count).await?,
            per_artist_mb: settings::number(
                store,
                "artist_picture_per_artist_mb",
                default.per_artist_mb,
            )
            .await?,
            cache_mb: settings::number(store, "art_cache_max_mb", default.cache_mb).await?,
            max_edge: settings::number(store, "artist_picture_max_edge", default.max_edge).await?,
            min_width: settings::number(store, "artist_picture_min_width", default.min_width)
                .await?,
            min_height: settings::number(store, "artist_picture_min_height", default.min_height)
                .await?,
            deezer: settings::flag(store, "artist_source_deezer", default.deezer).await?,
            wikipedia: settings::flag(store, "artist_source_wikipedia", default.wikipedia).await?,
            commons: settings::flag(store, "artist_source_commons", default.commons).await?,
            fanart: settings::flag(store, "artist_source_fanart", default.fanart).await?,
            fanart_key: store
                .get_setting("fanart_api_key")
                .await?
                .unwrap_or_default(),
            audiodb: settings::flag(store, "artist_source_audiodb", default.audiodb).await?,
            audiodb_key: store
                .get_setting("audiodb_api_key")
                .await?
                .unwrap_or(default.audiodb_key),
            unsplash: settings::flag(store, "artist_source_unsplash", default.unsplash).await?,
            unsplash_key: store
                .get_setting("unsplash_access_key")
                .await?
                .unwrap_or_default(),
            allow_remote: settings::flag(store, "artist_remote_images", default.allow_remote)
                .await?,
        })
    }

    pub fn validate(&self) -> ApiResult<()> {
        if !(1..=20).contains(&self.count)
            || !(0..=200).contains(&self.per_artist_mb)
            || !(0..=100_000).contains(&self.cache_mb)
            || !(512..=4096).contains(&self.max_edge)
            || !(0..=4096).contains(&self.min_width)
            || !(0..=4096).contains(&self.min_height)
            || self.min_width > self.max_edge
            || self.min_height > self.max_edge
        {
            return Err(ApiError::bad_request("invalid artist picture limits"));
        }
        for key in [&self.fanart_key, &self.audiodb_key, &self.unsplash_key] {
            if key.len() > 128
                || !key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Err(ApiError::bad_request("invalid image-source API key"));
            }
        }
        if (self.fanart && self.fanart_key.is_empty())
            || (self.audiodb && self.audiodb_key.is_empty())
            || (self.unsplash && self.unsplash_key.is_empty())
        {
            return Err(ApiError::bad_request(
                "enabled image sources need their API keys",
            ));
        }
        Ok(())
    }

    pub async fn save(&self, store: &djinn_store::Store) -> anyhow::Result<()> {
        for (key, value) in [
            ("artist_picture_count", self.count),
            ("artist_picture_per_artist_mb", self.per_artist_mb),
            ("art_cache_max_mb", self.cache_mb),
            ("artist_picture_max_edge", self.max_edge),
            ("artist_picture_min_width", self.min_width),
            ("artist_picture_min_height", self.min_height),
        ] {
            store.set_setting(key, &value.to_string()).await?;
        }
        for (key, value) in [
            ("artist_source_deezer", self.deezer),
            ("artist_source_wikipedia", self.wikipedia),
            ("artist_source_commons", self.commons),
            ("artist_source_fanart", self.fanart),
            ("artist_source_audiodb", self.audiodb),
            ("artist_source_unsplash", self.unsplash),
            ("artist_remote_images", self.allow_remote),
        ] {
            settings::set_flag(store, key, value).await?;
        }
        for (key, value) in [
            ("fanart_api_key", &self.fanart_key),
            ("audiodb_api_key", &self.audiodb_key),
            ("unsplash_access_key", &self.unsplash_key),
        ] {
            store.set_setting(key, value).await?;
        }
        art::set_cache_limit((self.cache_mb as u64).saturating_mul(1024 * 1024));
        Ok(())
    }
}

async fn artist_pictures(
    _: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<djinn_store::ArtistPicture>>> {
    Ok(Json(pictures_for(&state, id).await?))
}

/// An artist's slideshow pictures: fetched from Commons the first time
/// they're wanted, then from the image cache. Empty while switched off.
pub async fn pictures_for(state: &AppState, id: i64) -> ApiResult<Vec<djinn_store::ArtistPicture>> {
    let store = &state.store;
    let on = settings::flag(store, ARTIST_PICTURES, false).await?
        && settings::flag(store, settings::ONLINE_INFO, false).await?;
    if !on {
        return Ok(Vec::new());
    }
    let source = store
        .picture_source(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let existing = store.artist_pictures(id).await?;
    if source.checked {
        return visible_pictures(store, existing).await;
    }
    let _turn = state.scan.pictures.lock().await;
    // Fetched by someone else while this waited.
    if store.picture_source(id).await?.is_some_and(|s| s.checked) {
        return visible_pictures(store, store.artist_pictures(id).await?).await;
    }
    let limits = PictureSettings::load(store).await?;
    let existing_downloads: Vec<_> = existing
        .iter()
        .filter(|picture| picture.source != "manual" && picture.source != "unsplash")
        .cloned()
        .collect();
    let retained: Vec<_> = existing
        .into_iter()
        .filter(|picture| picture.source == "manual" || picture.source == "unsplash")
        .collect();
    let count = (limits.count as usize).saturating_sub(retained.len());
    let used = pictures_size(&state.art_dir, &retained);
    let max_bytes = if limits.per_artist_mb == 0 {
        0
    } else {
        (limits.per_artist_mb as u64)
            .saturating_mul(1024 * 1024)
            .saturating_sub(used)
    };
    if count == 0 || (limits.per_artist_mb > 0 && max_bytes == 0) {
        store.save_artist_pictures(id, &[]).await?;
        cleanup_unused_pictures(state, &existing_downloads).await?;
        return visible_pictures(store, store.artist_pictures(id).await?).await;
    }
    let options = djinn_library::online::PictureOptions {
        max_count: count,
        max_bytes,
        max_edge: limits.max_edge as u32,
        min_width: limits.min_width as u32,
        min_height: limits.min_height as u32,
        deezer: limits.deezer,
        wikipedia: limits.wikipedia,
        commons: limits.commons,
        fanart_key: if limits.fanart {
            Some(limits.fanart_key.clone())
        } else {
            None
        },
        audiodb_key: if limits.audiodb {
            Some(limits.audiodb_key.clone())
        } else {
            None
        },
    };
    match djinn_library::online::artist_pictures(&source, &state.art_dir, &options).await {
        Ok(Some(pictures)) => {
            store.save_artist_pictures(id, &pictures).await?;
            cleanup_unused_pictures(state, &existing_downloads).await?;
            visible_pictures(store, store.artist_pictures(id).await?).await
        }
        Ok(None) => visible_pictures(store, store.artist_pictures(id).await?).await,
        Err(e) => {
            tracing::warn!(error = %e, "fetching artist pictures failed");
            visible_pictures(store, store.artist_pictures(id).await?).await
        }
    }
}

async fn cleanup_unused_pictures(
    state: &AppState,
    pictures: &[djinn_store::ArtistPicture],
) -> ApiResult<()> {
    for old in pictures {
        if !state.store.art_hash_in_use(&old.art_hash).await? {
            let dir = state.art_dir.as_ref().clone();
            let hash = old.art_hash.clone();
            tokio::task::spawn_blocking(move || art::remove(&dir, &hash))
                .await
                .map_err(anyhow::Error::from)??;
        }
    }
    Ok(())
}

async fn visible_pictures(
    store: &djinn_store::Store,
    pictures: Vec<djinn_store::ArtistPicture>,
) -> ApiResult<Vec<djinn_store::ArtistPicture>> {
    if settings::flag(store, "artist_remote_images", false).await? {
        Ok(pictures)
    } else {
        Ok(pictures
            .into_iter()
            .filter(|p| p.remote_url.is_none())
            .collect())
    }
}

fn pictures_size(art_dir: &std::path::Path, pictures: &[djinn_store::ArtistPicture]) -> u64 {
    pictures
        .iter()
        .filter_map(|picture| art::path(art_dir, &picture.art_hash))
        .filter_map(|path| std::fs::metadata(path).ok())
        .map(|meta| meta.len())
        .sum()
}

#[derive(Deserialize)]
struct UnsplashSelection {
    photo_id: String,
}

#[derive(Serialize)]
struct UnsplashChoice {
    id: String,
    thumbnail: String,
    credit: String,
    credit_url: String,
    width: u64,
    height: u64,
}

async fn unsplash_json(path: &str, key: &str) -> ApiResult<serde_json::Value> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    // No redirects: the key rides along in a header.
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let response = client
        .get(format!("https://api.unsplash.com/{path}"))
        .header("Authorization", format!("Client-ID {key}"))
        .header("Accept-Version", "v1")
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "Unsplash could not be reached or rejected the API key",
        ));
    }
    let body = djinn_library::fetch::body(response, 4 * 1024 * 1024)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, e))?;
    Ok(serde_json::from_slice(&body)?)
}

fn unsplash_choice(photo: &serde_json::Value) -> Option<UnsplashChoice> {
    let id = photo["id"].as_str()?;
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    let thumb = photo["urls"]["small"].as_str()?;
    let page = photo["user"]["links"]["html"].as_str()?;
    if !unsplash_image_url(thumb) || !page.starts_with("https://unsplash.com/") {
        return None;
    }
    let name = photo["user"]["name"].as_str()?;
    Some(UnsplashChoice {
        id: id.into(),
        thumbnail: thumb.into(),
        credit: format!("{name} on Unsplash"),
        credit_url: page.into(),
        width: photo["width"].as_u64()?,
        height: photo["height"].as_u64()?,
    })
}

fn unsplash_image_url(url: &str) -> bool {
    reqwest::Url::parse(url)
        .is_ok_and(|u| u.scheme() == "https" && u.host_str() == Some("images.unsplash.com"))
}

async fn search_unsplash(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<UnsplashChoice>>> {
    let source = state
        .store
        .picture_source(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let settings = PictureSettings::load(&state.store).await?;
    if !settings.unsplash || !settings.allow_remote {
        return Err(ApiError::bad_request(
            "enable Unsplash and remote images in Library settings",
        ));
    }
    let query = reqwest::Url::parse_with_params(
        "https://api.unsplash.com/search/photos",
        &[
            ("query", format!("{} musician", source.name)),
            ("per_page", "15".into()),
        ],
    )?;
    let path =
        query.path().trim_start_matches('/').to_owned() + "?" + query.query().unwrap_or_default();
    let result = unsplash_json(&path, &settings.unsplash_key).await?;
    Ok(Json(
        result["results"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(unsplash_choice)
            .filter(|p| {
                p.width >= settings.min_width as u64 && p.height >= settings.min_height as u64
            })
            .collect(),
    ))
}

async fn add_unsplash_picture(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(selection): Json<UnsplashSelection>,
) -> ApiResult<Json<Vec<djinn_store::ArtistPicture>>> {
    if selection.photo_id.is_empty()
        || selection.photo_id.len() > 64
        || !selection
            .photo_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ApiError::bad_request("invalid Unsplash photo ID"));
    }
    let _turn = state.scan.pictures.lock().await;
    state
        .store
        .picture_source(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let settings = PictureSettings::load(&state.store).await?;
    if !settings.unsplash || !settings.allow_remote {
        return Err(ApiError::bad_request(
            "enable Unsplash and remote images in Library settings",
        ));
    }
    let existing = state.store.artist_pictures(id).await?;
    if existing.len() >= settings.count as usize {
        return Err(ApiError::bad_request(
            "this artist has reached the picture count limit",
        ));
    }
    let photo = unsplash_json(
        &format!("photos/{}", selection.photo_id),
        &settings.unsplash_key,
    )
    .await?;
    let choice = unsplash_choice(&photo)
        .ok_or_else(|| ApiError::bad_request("Unsplash did not return a usable photo"))?;
    if choice.width < settings.min_width as u64 || choice.height < settings.min_height as u64 {
        return Err(ApiError::bad_request(
            "image is below the minimum resolution",
        ));
    }
    let remote_url = photo["urls"]["regular"]
        .as_str()
        .filter(|url| unsplash_image_url(url))
        .ok_or_else(|| ApiError::bad_request("Unsplash did not provide a valid image URL"))?;
    let hash = format!("unsplash-{}", choice.id);
    if existing.iter().any(|p| p.art_hash == hash) {
        return Err(ApiError::conflict(
            "this picture is already on the artist page",
        ));
    }
    state
        .store
        .add_artist_picture(
            id,
            &djinn_store::ArtistPicture {
                art_hash: hash,
                credit: choice.credit,
                credit_url: choice.credit_url,
                source: "unsplash".into(),
                remote_url: Some(remote_url.into()),
            },
        )
        .await?;
    // Unsplash asks API integrations to register a download when a photo is selected.
    let _ = unsplash_json(
        &format!("photos/{}/download", selection.photo_id),
        &settings.unsplash_key,
    )
    .await;
    Ok(Json(state.store.artist_pictures(id).await?))
}

async fn manage_artist_pictures(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<djinn_store::ArtistPicture>>> {
    state
        .store
        .picture_source(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(state.store.artist_pictures(id).await?))
}

#[derive(Deserialize)]
struct NewPicture {
    credit: String,
    #[serde(default)]
    credit_url: String,
}

async fn add_artist_picture(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<NewPicture>,
    body: Body,
) -> ApiResult<Json<Vec<djinn_store::ArtistPicture>>> {
    let credit = query.credit.trim();
    let url = query.credit_url.trim();
    if credit.is_empty()
        || credit.chars().count() > 200
        || url.len() > 500
        || (!url.is_empty() && !(url.starts_with("https://") || url.starts_with("http://")))
    {
        return Err(ApiError::bad_request(
            "add a short credit and an optional http link",
        ));
    }
    let bytes = to_bytes(body, 20 * 1024 * 1024)
        .await
        .map_err(|_| ApiError::bad_request("image must be 20 MB or smaller"))?;
    let _turn = state.scan.pictures.lock().await;
    state
        .store
        .picture_source(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let limits = PictureSettings::load(&state.store).await?;
    let existing = state.store.artist_pictures(id).await?;
    if existing.len() >= limits.count as usize {
        return Err(ApiError::bad_request(
            "this artist has reached the picture count limit",
        ));
    }
    let image = tokio::task::spawn_blocking({
        let bytes = bytes.to_vec();
        let min_width = limits.min_width as u32;
        let min_height = limits.min_height as u32;
        let max_edge = limits.max_edge as u32;
        move || art::prepare_artist_image(&bytes, min_width, min_height, max_edge)
    })
    .await
    .map_err(anyhow::Error::from)?
    .map_err(|e| ApiError::bad_request(format!("couldn't read that image: {e}")))?
    .ok_or_else(|| ApiError::bad_request("image is below the minimum resolution"))?;
    let used = pictures_size(&state.art_dir, &existing);
    if limits.per_artist_mb > 0
        && used.saturating_add(image.len() as u64) > (limits.per_artist_mb as u64) * 1024 * 1024
    {
        return Err(ApiError::bad_request(
            "this artist has reached the picture storage limit",
        ));
    }
    let hash = art::store(&state.art_dir, &image).map_err(|e| {
        ApiError::new(
            StatusCode::INSUFFICIENT_STORAGE,
            format!("couldn't store picture: {e}"),
        )
    })?;
    if existing.iter().any(|picture| picture.art_hash == hash) {
        return Err(ApiError::conflict(
            "this picture is already on the artist page",
        ));
    }
    state
        .store
        .add_artist_picture(
            id,
            &djinn_store::ArtistPicture {
                art_hash: hash,
                credit: credit.to_owned(),
                credit_url: url.to_owned(),
                source: "manual".to_owned(),
                remote_url: None,
            },
        )
        .await?;
    Ok(Json(state.store.artist_pictures(id).await?))
}

async fn remove_artist_picture(
    _: AdminUser,
    State(state): State<AppState>,
    Path((id, hash)): Path<(i64, String)>,
) -> ApiResult<Json<Vec<djinn_store::ArtistPicture>>> {
    let _turn = state.scan.pictures.lock().await;
    if !state.store.remove_artist_picture(id, &hash).await? {
        return Err(ApiError::not_found());
    }
    if !state.store.art_hash_in_use(&hash).await? {
        let dir = state.art_dir.as_ref().clone();
        tokio::task::spawn_blocking(move || art::remove(&dir, &hash))
            .await
            .map_err(anyhow::Error::from)??;
    }
    Ok(Json(state.store.artist_pictures(id).await?))
}

async fn order_artist_pictures(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(hashes): Json<Vec<String>>,
) -> ApiResult<Json<Vec<djinn_store::ArtistPicture>>> {
    let _turn = state.scan.pictures.lock().await;
    if !state.store.reorder_artist_pictures(id, &hashes).await? {
        return Err(ApiError::bad_request(
            "the picture list changed; reload it and try again",
        ));
    }
    Ok(Json(state.store.artist_pictures(id).await?))
}

async fn recheck_artist_pictures(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<djinn_store::ArtistPicture>>> {
    state
        .store
        .picture_source(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    state.store.recheck_artist_pictures(id).await?;
    Ok(Json(pictures_for(&state, id).await?))
}

/// Starts an online artist lookup in the background. Returns false if one
/// is already running.
/// At startup: finishes lookups that failed last time (a busy service, no
/// network), without rechecking anything that already worked.
pub async fn retry_unfinished_lookups(state: &AppState) {
    if !settings::lookups_on(&state.store).await {
        return;
    }
    // Nothing is ever older than the oldest possible time, so these are
    // only the ones never finished.
    let artists = state.store.artists_for_info_lookup(i64::MIN).await;
    let albums = state.store.albums_for_info_lookup(i64::MIN).await;
    let due = artists.is_ok_and(|a| !a.is_empty()) || albums.is_ok_and(|a| !a.is_empty());
    if due {
        tracing::info!("finishing artist lookups that didn't complete last time");
        start_artist_lookup(state, false);
    } else {
        // Albums the genre sources haven't answered for yet.
        crate::genre_sources::start(state);
    }
}

pub fn start_artist_lookup(state: &AppState, force: bool) -> bool {
    if state.scan.lookup_running.swap(true, Ordering::AcqRel) {
        return false;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let mut force = force;
        loop {
            let _ = state
                .events
                .send(ServerEvent::ArtistLookup(lookup_status(&state)));
            tracing::info!(force, "looking up artist photos and bios online");
            let options = djinn_library::online::LookupOptions {
                force,
                photos_and_bios: settings::flag(&state.store, settings::ONLINE_INFO, false)
                    .await
                    .unwrap_or(false),
                musicbrainz_contact: settings::musicbrainz(&state.store).await.ok().flatten(),
                picture_options: PictureSettings::load(&state.store)
                    .await
                    .map(|limits| djinn_library::online::PictureOptions {
                        max_count: limits.count as usize,
                        max_bytes: (limits.per_artist_mb as u64).saturating_mul(1024 * 1024),
                        max_edge: limits.max_edge as u32,
                        min_width: limits.min_width as u32,
                        min_height: limits.min_height as u32,
                        deezer: limits.deezer,
                        wikipedia: limits.wikipedia,
                        commons: limits.commons,
                        fanart_key: if limits.fanart {
                            Some(limits.fanart_key)
                        } else {
                            None
                        },
                        audiodb_key: if limits.audiodb {
                            Some(limits.audiodb_key)
                        } else {
                            None
                        },
                    })
                    .unwrap_or_default(),
            };
            let result =
                djinn_library::online::lookup_artists(&state.store, &state.art_dir, &options).await;
            match result {
                Ok(summary) => {
                    tracing::info!(
                        checked = summary.checked,
                        photos = summary.photos,
                        bios = summary.bios,
                        covers = summary.covers,
                        genres = summary.genres,
                        "artist lookup finished"
                    );
                    // A run with nothing due keeps the last useful summary.
                    let did_work = summary != Default::default();
                    if let Ok(mut last) = state.scan.lookup_last.lock() {
                        if did_work || last.is_none() {
                            *last = Some((summary, djinn_store::now_ms()));
                        }
                    }
                    let _ = state.events.send(ServerEvent::LibraryChanged);
                    crate::duplicates::refresh(&state);
                    // New genres change search by description and similar
                    // artists.
                    if did_work {
                        crate::smart::refresh(&state).await;
                    }
                }
                Err(e) => tracing::error!(error = %e, "artist lookup failed"),
            }
            // A "recheck all" asked for while this ran goes next.
            if !state.scan.lookup_force_next.swap(false, Ordering::AcqRel) {
                break;
            }
            force = true;
        }
        state.scan.lookup_running.store(false, Ordering::Release);
        let _ = state
            .events
            .send(ServerEvent::ArtistLookup(lookup_status(&state)));
        // Then the genre sources, for albums they haven't answered yet.
        crate::genre_sources::start(&state);
    });
    true
}

/// Starts a library scan in the background. Returns false if one is
/// already running.
pub fn start_scan(state: &AppState) -> bool {
    if state.scan.running.swap(true, Ordering::AcqRel) {
        return false;
    }
    let state = state.clone();
    tokio::spawn(async move {
        tracing::info!("checking the library for changes");
        let started = std::time::Instant::now();
        let progress_state = state.clone();
        let roots = match crate::folders::library_roots(&state).await {
            Ok(roots) => roots,
            Err(e) => {
                tracing::error!(error = %format!("{e:#}"), "reading library folders failed");
                state.scan.running.store(false, Ordering::Release);
                return;
            }
        };
        let result = djinn_library::scan(&state.store, &roots, &state.art_dir, move |progress| {
            if let Ok(mut last) = progress_state.scan.last.lock() {
                *last = Some(progress.clone());
            }
            let _ = progress_state
                .events
                .send(ServerEvent::ScanProgress(progress.clone()));
        })
        .await;
        state.scan.running.store(false, Ordering::Release);
        match result {
            Ok(summary) => {
                tracing::info!(
                    found = summary.found,
                    read = summary.read,
                    removed = summary.removed,
                    secs = started.elapsed().as_secs_f32(),
                    "library check finished"
                );
                let changed = summary.read > 0 || summary.removed > 0;
                if let Err(e) = crate::playlist_import::after_library_check(&state, changed).await {
                    tracing::error!(error = %format!("{e:#}"), "updating playlists failed");
                }
                if changed {
                    if let Err(e) = crate::wishes_api::grant_wishes(&state).await {
                        tracing::warn!(error = %format!("{e:#}"), "checking wishes failed");
                    }
                }
                // Changed or retagged files are read again; quick when
                // nothing changed.
                crate::mp3_check::start(&state);
                crate::audio_marks::start(&state);
                // Nothing new or gone: no artists to look up, no songs to
                // measure, and the playlist is the same.
                if !changed {
                    return;
                }
                let _ = state.events.send(ServerEvent::LibraryChanged);
                // A linked server's song this library now has hides.
                match crate::link_catalog::check_copies(&state).await {
                    Ok(true) => {
                        if let Err(e) = state.store.refresh_artwork().await {
                            tracing::warn!(error = %e, "refreshing albums failed");
                        }
                    }
                    Ok(false) => {}
                    Err(e) => {
                        tracing::warn!(error = %format!("{e:#}"), "checking linked songs for copies failed");
                    }
                }
                if settings::lookups_on(&state.store).await {
                    start_artist_lookup(&state, false);
                }
                crate::audio_api::start_analysis(&state).await;
                crate::ai::start(&state);
                crate::lyrics::start(&state);
                // New tracks may have joined albums and artists in the
                // active playlist.
                for jukebox in state.all_jukeboxes() {
                    if let Err(e) = jukebox.lock().await.auto_mix_changed().await {
                        tracing::error!(error = %format!("{e:#}"), "refreshing the queue failed");
                    }
                }
            }
            Err(e) => tracing::error!(error = %e, "library scan failed"),
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{call, get_body, send_bytes, session};
    use axum::http::Method;
    use djinn_store::Role;

    #[test]
    fn unsplash_choices_use_provider_urls_and_photographer_credit() {
        let photo = serde_json::json!({
            "id": "abc_123",
            "width": 2400,
            "height": 1600,
            "urls": { "small": "https://images.unsplash.com/photo-test?w=400" },
            "user": { "name": "Photographer", "links": { "html": "https://unsplash.com/@photographer" } }
        });
        let choice = unsplash_choice(&photo).unwrap();
        assert_eq!(choice.credit, "Photographer on Unsplash");
        assert_eq!(choice.width, 2400);
        assert!(!unsplash_image_url(
            "https://images.unsplash.com.evil.test/photo"
        ));
    }

    #[tokio::test]
    async fn admin_can_import_and_remove_artist_picture_with_size_checks() {
        use djinn_store::ScannedTrack;
        let state = AppState::for_tests().await;
        state
            .store
            .save_scanned(&[ScannedTrack {
                path: "/music/song.flac".into(),
                title: "Song".into(),
                artist: Some("Band".into()),
                album: Some("Album".into()),
                ..Default::default()
            }])
            .await
            .unwrap();
        let id = state.store.search("Band", 10).await.unwrap().artists[0].id;
        let admin = session(&state, "admin", Role::Admin).await;
        let listener = session(&state, "listener", Role::User).await;
        let url = format!("/api/artists/{id}/pictures?credit=Photographer");
        let encode = |width, height| {
            let mut bytes = Vec::new();
            image::RgbImage::from_pixel(width, height, image::Rgb([30, 60, 90]))
                .write_to(
                    &mut std::io::Cursor::new(&mut bytes),
                    image::ImageFormat::Png,
                )
                .unwrap();
            bytes
        };
        let (status, _) = send_bytes(&state, Method::POST, &url, encode(100, 100), &admin).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = send_bytes(&state, Method::POST, &url, encode(800, 450), &listener).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = send_bytes(&state, Method::POST, &url, encode(800, 450), &admin).await;
        assert_eq!(status, StatusCode::OK);
        let pictures = state.store.artist_pictures(id).await.unwrap();
        assert_eq!(pictures.len(), 1);
        assert_eq!(pictures[0].source, "manual");
        assert!(art::path(&state.art_dir, &pictures[0].art_hash).is_some());
        let (status, body) = get_body(
            &state,
            &format!("/api/artists/{id}/pictures/manage"),
            &admin,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("Photographer"));
        let (status, _) = call(
            &state,
            Method::DELETE,
            &format!("/api/artists/{id}/pictures/{}", pictures[0].art_hash),
            None,
            Some(&admin),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(art::path(&state.art_dir, &pictures[0].art_hash).is_none());
    }

    #[tokio::test]
    async fn starting_work_twice_is_not_an_error() {
        let state = AppState::for_tests().await;
        let admin = session(&state, "admin", Role::Admin).await;
        // Pretend a lookup is already running.
        state.scan.lookup_running.store(true, Ordering::Release);

        let lookup = "/api/library/artist-info";
        let (status, _) = call(
            &state,
            Method::POST,
            lookup,
            Some(r#"{"force":false}"#),
            Some(&admin),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "already running");
        assert!(!state.scan.lookup_force_next.load(Ordering::Acquire));

        let (status, _) = call(
            &state,
            Method::POST,
            lookup,
            Some(r#"{"force":true}"#),
            Some(&admin),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "recheck all is queued");
        assert!(state.scan.lookup_force_next.load(Ordering::Acquire));

        state.scan.running.store(true, Ordering::Release);
        let (status, _) = call(
            &state,
            Method::POST,
            "/api/library/rescan",
            None,
            Some(&admin),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "already checking for changes");
    }

    #[test]
    fn renaming_finds_whole_names_only() {
        assert_eq!(renamed("Kream", "kream", "KREAM").as_deref(), Some("KREAM"));
        assert_eq!(
            renamed("Zara Larsson feat. Kream", "Kream", "KREAM").as_deref(),
            Some("Zara Larsson feat. KREAM")
        );
        assert_eq!(renamed("Kreamy", "Kream", "KREAM"), None);
        assert_eq!(renamed("Björk", "Björk", "Bjork").as_deref(), Some("Bjork"));
        assert_eq!(renamed("Someone", "Kream", "KREAM"), None);
    }

    #[tokio::test]
    async fn renaming_an_artist_corrects_their_songs() {
        use djinn_store::ScannedTrack;
        let state = AppState::for_tests().await;
        let admin = session(&state, "admin", Role::Admin).await;
        state
            .store
            .save_scanned(&[
                ScannedTrack {
                    path: "/gone/a.flac".into(),
                    title: "Own".into(),
                    artist: Some("Kream".into()),
                    album: Some("Ours".into()),
                    credits: vec![("Kream".into(), false)],
                    ..Default::default()
                },
                ScannedTrack {
                    path: "/gone/b.flac".into(),
                    title: "Guest spot".into(),
                    artist: Some("Zara feat. Kream".into()),
                    credits: vec![("Zara".into(), false), ("Kream".into(), true)],
                    ..Default::default()
                },
            ])
            .await
            .unwrap();
        let kream = state.store.artist_named("Kream").await.unwrap().unwrap();
        let ids = state.store.library_track_ids().await.unwrap();
        let body = r#"{"name":"KREAM Two","genre":"House"}"#;
        let (status, _) = call(
            &state,
            Method::PUT,
            &format!("/api/artists/{kream}/edit"),
            Some(body),
            Some(&admin),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let mut edits = Vec::new();
        for id in ids {
            edits.push(state.store.tag_edit(id).await.unwrap());
        }
        edits.sort_by(|a, b| a.artist.cmp(&b.artist));
        assert_eq!(edits[0].artist.as_deref(), Some("KREAM Two"));
        assert_eq!(edits[0].genre.as_deref(), Some("House"), "songs they lead");
        assert_eq!(edits[1].artist.as_deref(), Some("Zara feat. KREAM Two"));
        assert_eq!(edits[1].genre, None, "only featured");
        assert_eq!(
            state.store.artist_named("KREAM Two").await.unwrap(),
            Some(kream),
            "the same artist, keeping their photo and bio"
        );
    }

    #[tokio::test]
    async fn admins_correct_tags() {
        let state = AppState::for_tests().await;
        let admin = session(&state, "admin", Role::Admin).await;
        let user = session(&state, "sam", Role::User).await;
        state
            .store
            .save_scanned(&[djinn_store::ScannedTrack {
                path: "/gone/a.flac".into(),
                title: "Untitled".into(),
                ..Default::default()
            }])
            .await
            .unwrap();
        let id = state.store.library_track_ids().await.unwrap()[0];
        let put = |body: String, who: &String| {
            let (state, who) = (state.clone(), who.clone());
            async move {
                call(
                    &state,
                    Method::PUT,
                    "/api/tracks/edit",
                    Some(&body),
                    Some(&who),
                )
                .await
                .0
            }
        };

        let body = format!(r#"{{"track_ids":[{id}],"title":" Lush Life ","year":2015}}"#);
        assert_eq!(put(body.clone(), &user).await, StatusCode::FORBIDDEN);
        assert_eq!(put(body, &admin).await, StatusCode::NO_CONTENT);
        // Left out stays, null goes back to the file's value.
        let body = format!(r#"{{"track_ids":[{id}],"year":null,"genre":"Pop"}}"#);
        assert_eq!(put(body, &admin).await, StatusCode::NO_CONTENT);
        let edit = state.store.tag_edit(id).await.unwrap();
        assert_eq!(edit.title.as_deref(), Some("Lush Life"));
        assert_eq!(edit.year, None);
        assert_eq!(edit.genre.as_deref(), Some("Pop"));

        let body = format!(r#"{{"track_ids":[{id}],"year":20150}}"#);
        assert_eq!(put(body, &admin).await, StatusCode::BAD_REQUEST);
        let body = r#"{"track_ids":[]}"#.to_owned();
        assert_eq!(put(body, &admin).await, StatusCode::BAD_REQUEST);
    }
}
