//! DJINN GO: your own library. Likes, history, where you left off, your
//! own playlists, personal radio, and sending a song to the party. Only on
//! the GO port; the guard there has already checked the role.

use std::collections::{HashMap, HashSet};

use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use djinn_store::{
    Block, BlockKind, GoPlaylist, GoPlaylistDetail, GoPrefs, LikeKind, Liked, LikedIds, Played,
    RadioWander, RequestOrigin, Resume, Track, User,
};
use rand::rngs::StdRng;
use rand::SeedableRng;
use serde::{Deserialize, Serialize};

use crate::auth::{CurrentSession, Device};
use crate::error::{ApiError, ApiResult};
use crate::go::GoRequest;
use crate::jukebox::mix::{draw_spread, Favored, ARTIST_MEMORY};
use crate::state::AppState;

const MAX_PLAYLIST_NAME: usize = 100;
const MAX_PLAYLIST_SONGS: usize = 20_000;
/// Songs saved of a queue to carry on from.
const MAX_RESUME_QUEUE: usize = 5000;
const RADIO_SONGS: usize = 30;
/// How many songs smart cache gets to choose from.
const OFFLINE_SUGGESTIONS: i64 = 1000;

/// Personal radio avoids songs heard this recently.
const RADIO_FRESH_MS: i64 = 3 * 60 * 60 * 1000;
/// ...and leans away from songs skipped this recently.
const RADIO_SKIPS_MS: i64 = 30 * 24 * 60 * 60 * 1000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/go/home", get(home))
        .route("/go/likes", get(liked))
        .route("/go/likes/ids", get(liked_ids))
        .route("/go/likes/{kind}/{id}", put(like).delete(unlike))
        .route(
            "/go/genre-likes/{name}",
            put(like_genre).delete(unlike_genre),
        )
        .route("/go/blocks", get(blocks))
        .route("/go/blocks/{kind}/{reference}", put(block).delete(unblock))
        .route("/go/plays", post(played))
        .route("/go/offline/versions", post(offline_versions))
        .route("/go/offline/withdrawn", post(offline_withdrawn))
        .route("/go/offline-suggested", get(offline_suggested))
        .route("/go/history", get(history))
        .route("/go/year", get(crate::go_year::year))
        .route("/go/resume", get(resume).put(save_resume))
        .route("/go/prefs", get(prefs).put(set_prefs))
        .route("/go/playlists", get(playlists).post(create_playlist))
        .route(
            "/go/playlists/{id}",
            get(playlist).patch(update_playlist).delete(delete_playlist),
        )
        .route("/go/playlists/{id}/songs", post(add_songs).put(set_songs))
        .route("/go/radio/{id}", get(radio))
        .route("/go/wild", get(wild))
        .route("/go/party/{id}", post(send_to_party))
}

/// A signed-in user, on the GO port only (404 elsewhere).
pub struct GoUser {
    pub user: User,
}

impl FromRequestParts<AppState> for GoUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        if parts.extensions.get::<GoRequest>().is_none() {
            return Err(ApiError::not_found());
        }
        let session = CurrentSession::from_request_parts(parts, state).await?;
        Ok(Self { user: session.user })
    }
}

#[derive(Serialize)]
struct Home {
    resume: Option<ResumeWithSongs>,
    recent: Vec<Track>,
    playlists: Vec<GoPlaylist>,
    newest: Vec<Track>,
}

#[derive(Serialize)]
struct ResumeWithSongs {
    #[serde(flatten)]
    resume: Resume,
    songs: Vec<Track>,
}

async fn resume_with_songs(state: &AppState, user_id: i64) -> ApiResult<Option<ResumeWithSongs>> {
    let Some(resume) = state.store.resume(user_id).await? else {
        return Ok(None);
    };
    let songs = state.store.tracks_by_ids(&resume.queue).await?;
    if songs.is_empty() {
        return Ok(None);
    }
    Ok(Some(ResumeWithSongs { resume, songs }))
}

/// The start page: where you left off, lately played, your playlists, and
/// what's new in the library.
async fn home(me: GoUser, State(state): State<AppState>) -> ApiResult<Json<Home>> {
    let newest = state
        .store
        .tracks_page(djinn_store::TrackSort::Added, 0, 20)
        .await?
        .items;
    Ok(Json(Home {
        resume: resume_with_songs(&state, me.user.id).await?,
        recent: state.store.recently_played(me.user.id, 20).await?,
        playlists: state.store.go_playlists(me.user.id).await?,
        newest,
    }))
}

async fn liked(me: GoUser, State(state): State<AppState>) -> ApiResult<Json<Liked>> {
    Ok(Json(state.store.liked(me.user.id).await?))
}

/// A genre as songs' genres are matched, from how a page names it.
pub fn genre_key(name: &str) -> ApiResult<String> {
    let key = djinn_library::vibe::normalize(name);
    if key.is_empty() || key.chars().count() > MAX_GENRE {
        return Err(ApiError::bad_request("that isn't a genre"));
    }
    Ok(key)
}

/// Longest genre name a heart or block takes.
const MAX_GENRE: usize = 100;

async fn like_genre(
    me: GoUser,
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<StatusCode> {
    let key = genre_key(&name)?;
    state
        .store
        .set_genre_like(me.user.id, &key, name.trim(), true)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn unlike_genre(
    me: GoUser,
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<StatusCode> {
    let key = genre_key(&name)?;
    state
        .store
        .set_genre_like(me.user.id, &key, "", false)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What you never want GO to pick for you.
async fn blocks(me: GoUser, State(state): State<AppState>) -> ApiResult<Json<Vec<Block>>> {
    Ok(Json(state.store.blocks(me.user.id).await?))
}

/// The reference a block is kept under, and the name to show: an
/// artist's or album's id (which must exist), or a genre's key.
async fn block_target(
    state: &AppState,
    kind: BlockKind,
    reference: &str,
) -> ApiResult<(String, String)> {
    let id = || reference.parse::<i64>().map_err(|_| ApiError::not_found());
    match kind {
        BlockKind::Artist => {
            let artist = state
                .store
                .artist(id()?)
                .await?
                .ok_or_else(ApiError::not_found)?;
            Ok((artist.artist.id.to_string(), artist.artist.name))
        }
        BlockKind::Album => {
            let album = state
                .store
                .album(id()?)
                .await?
                .ok_or_else(ApiError::not_found)?;
            Ok((album.album.id.to_string(), album.album.title))
        }
        BlockKind::Genre => Ok((genre_key(reference)?, reference.trim().to_owned())),
        BlockKind::Track => {
            let track = state
                .store
                .track(id()?)
                .await?
                .ok_or_else(ApiError::not_found)?;
            Ok((track.id.to_string(), track.title))
        }
    }
}

async fn block(
    me: GoUser,
    State(state): State<AppState>,
    Path((kind, reference)): Path<(BlockKind, String)>,
) -> ApiResult<StatusCode> {
    let (key, name) = block_target(&state, kind, &reference).await?;
    state
        .store
        .set_block(me.user.id, kind, &key, &name, true)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Unblocking works even for an artist or album since removed.
async fn unblock(
    me: GoUser,
    State(state): State<AppState>,
    Path((kind, reference)): Path<(BlockKind, String)>,
) -> ApiResult<StatusCode> {
    let key = match kind {
        BlockKind::Genre => genre_key(&reference)?,
        _ => reference.trim().to_owned(),
    };
    state
        .store
        .set_block(me.user.id, kind, &key, "", false)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn liked_ids(me: GoUser, State(state): State<AppState>) -> ApiResult<Json<LikedIds>> {
    Ok(Json(state.store.liked_ids(me.user.id).await?))
}

async fn like(
    me: GoUser,
    State(state): State<AppState>,
    Path((kind, id)): Path<(LikeKind, i64)>,
) -> ApiResult<StatusCode> {
    state.store.set_like(me.user.id, kind, id, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn unlike(
    me: GoUser,
    State(state): State<AppState>,
    Path((kind, id)): Path<(LikeKind, i64)>,
) -> ApiResult<StatusCode> {
    state.store.set_like(me.user.id, kind, id, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct PlayReport {
    track_id: i64,
    /// How much was heard; under 30 seconds counts as a skip.
    ms_played: i64,
    /// When, for a play reported later (it happened offline). Now without.
    at: Option<i64>,
    /// Skipped with "play less": counts against the song in radio.
    #[serde(default)]
    play_less: bool,
}

#[derive(Deserialize)]
struct SongIds {
    ids: Vec<i64>,
}

/// The current version of each song still in the library, so an app can
/// replace copies of changed files and notice removed ones.
async fn offline_versions(
    me: GoUser,
    State(state): State<AppState>,
    Json(body): Json<SongIds>,
) -> ApiResult<Json<Vec<djinn_store::TrackVersion>>> {
    downloads_allowed(&state, &me).await?;
    if body.ids.len() > 50_000 {
        return Err(ApiError::bad_request(
            "ask about at most 50,000 songs at once",
        ));
    }
    Ok(Json(state.store.track_versions(&body.ids).await?))
}

/// Of the songs a device keeps, those it must delete: a linked server's
/// whose link ended, whose owner stopped allowing copies or whose lease ran
/// out.
async fn offline_withdrawn(
    _: GoUser,
    State(state): State<AppState>,
    Json(body): Json<SongIds>,
) -> ApiResult<Json<Vec<i64>>> {
    if body.ids.len() > 50_000 {
        return Err(ApiError::bad_request(
            "ask about at most 50,000 songs at once",
        ));
    }
    Ok(Json(state.store.withdrawn_linked(&body.ids).await?))
}

/// What's worth keeping on a device: most played first, then liked.
async fn offline_suggested(
    me: GoUser,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<Track>>> {
    downloads_allowed(&state, &me).await?;
    let mut songs = state
        .store
        .worth_keeping(me.user.id, OFFLINE_SUGGESTIONS)
        .await?;
    // Never what you blocked.
    let blocks = crate::taste::Blocks::from_list(&state.store.blocks(me.user.id).await?);
    if !blocks.is_empty() {
        let genres = crate::smart::taste_genres(&state);
        songs.retain(|t| {
            !blocks.covers(&crate::taste::Place {
                song: t.id,
                album: t.album_id,
                artist: t.artist_id,
                genres: genres.get(&t.id).map_or(&[], Vec::as_slice),
            })
        });
    }
    Ok(Json(songs))
}

async fn downloads_allowed(state: &AppState, me: &GoUser) -> ApiResult<()> {
    if state.store.permissions(&me.user).await?.downloads {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}

/// The player reports each song when it ends or is left.
async fn played(
    me: GoUser,
    State(state): State<AppState>,
    Json(body): Json<PlayReport>,
) -> ApiResult<StatusCode> {
    state
        .store
        .record_go_play_at(
            me.user.id,
            body.track_id,
            body.ms_played,
            body.at,
            body.play_less,
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct PageQuery {
    #[serde(default)]
    offset: i64,
}

async fn history(
    me: GoUser,
    State(state): State<AppState>,
    Query(query): Query<PageQuery>,
) -> ApiResult<Json<Vec<Played>>> {
    Ok(Json(
        state
            .store
            .go_history(me.user.id, query.offset.max(0), 100)
            .await?,
    ))
}

async fn resume(
    me: GoUser,
    State(state): State<AppState>,
) -> ApiResult<Json<Option<ResumeWithSongs>>> {
    Ok(Json(resume_with_songs(&state, me.user.id).await?))
}

/// The player saves where it is every so often, and on pause.
async fn save_resume(
    me: GoUser,
    State(state): State<AppState>,
    Json(mut body): Json<Resume>,
) -> ApiResult<StatusCode> {
    body.queue.truncate(MAX_RESUME_QUEUE);
    state.store.save_resume(me.user.id, &body).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn prefs(me: GoUser, State(state): State<AppState>) -> ApiResult<Json<GoPrefs>> {
    Ok(Json(state.store.go_prefs(me.user.id).await?))
}

/// A change to someone's GO preferences: what's left out stays as it was
/// (older apps send only `tap`).
#[derive(Deserialize)]
struct PrefsChange {
    tap: Option<djinn_store::TapAction>,
    radio_wander: Option<RadioWander>,
}

async fn set_prefs(
    me: GoUser,
    State(state): State<AppState>,
    Json(body): Json<PrefsChange>,
) -> ApiResult<StatusCode> {
    let mut prefs = state.store.go_prefs(me.user.id).await?;
    if let Some(tap) = body.tap {
        prefs.tap = tap;
    }
    if let Some(wander) = body.radio_wander {
        prefs.radio_wander = wander;
    }
    state.store.set_go_prefs(me.user.id, &prefs).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Radio's reach and how many songs come between its own artist's, for
/// how far someone lets it wander.
fn wander(wander: RadioWander) -> (djinn_library::radio::Reach, usize) {
    use djinn_library::radio::Reach;
    match wander {
        RadioWander::Close => (Reach::CLOSE, 2),
        RadioWander::Middle => (Reach::SOME, crate::jukebox::mix::FAVORED_GAP),
        RadioWander::Far => (Reach::FAR, 11),
    }
}

async fn playlists(me: GoUser, State(state): State<AppState>) -> ApiResult<Json<Vec<GoPlaylist>>> {
    Ok(Json(state.store.go_playlists(me.user.id).await?))
}

#[derive(Deserialize)]
struct NewPlaylist {
    name: String,
    #[serde(default)]
    songs: Vec<i64>,
}

fn playlist_name(name: &str) -> ApiResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_PLAYLIST_NAME {
        return Err(ApiError::bad_request(format!(
            "pick a name of 1 to {MAX_PLAYLIST_NAME} characters"
        )));
    }
    Ok(name.to_owned())
}

async fn create_playlist(
    me: GoUser,
    State(state): State<AppState>,
    Json(body): Json<NewPlaylist>,
) -> ApiResult<(StatusCode, Json<GoPlaylistDetail>)> {
    let name = playlist_name(&body.name)?;
    let id = state.store.create_go_playlist(me.user.id, &name).await?;
    if !body.songs.is_empty() {
        let songs: Vec<i64> = body.songs.into_iter().take(MAX_PLAYLIST_SONGS).collect();
        state
            .store
            .set_go_playlist_tracks(me.user.id, id, &songs)
            .await?;
    }
    let detail = state
        .store
        .go_playlist(me.user.id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok((StatusCode::CREATED, Json(detail)))
}

async fn playlist(
    me: GoUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<GoPlaylistDetail>> {
    let detail = state
        .store
        .go_playlist(me.user.id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(detail))
}

#[derive(Deserialize)]
struct PlaylistChange {
    name: Option<String>,
    shared: Option<bool>,
}

async fn update_playlist(
    me: GoUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<PlaylistChange>,
) -> ApiResult<StatusCode> {
    let name = body.name.as_deref().map(playlist_name).transpose()?;
    if body.shared == Some(true) && !state.store.permissions(&me.user).await?.share_playlists {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "your account can't share playlists",
        ));
    }
    if !state
        .store
        .update_go_playlist(me.user.id, id, name.as_deref(), body.shared)
        .await?
    {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_playlist(
    me: GoUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    if !state.store.delete_go_playlist(me.user.id, id).await? {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Songs {
    songs: Vec<i64>,
}

async fn add_songs(
    me: GoUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<Songs>,
) -> ApiResult<StatusCode> {
    if body.songs.len() > MAX_PLAYLIST_SONGS
        || !state
            .store
            .add_to_go_playlist(me.user.id, id, &body.songs)
            .await?
    {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Replaces a playlist's songs: for removing and reordering.
async fn set_songs(
    me: GoUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<Songs>,
) -> ApiResult<StatusCode> {
    if body.songs.len() > MAX_PLAYLIST_SONGS
        || !state
            .store
            .set_go_playlist_tracks(me.user.id, id, &body.songs)
            .await?
    {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct RadioQuery {
    /// Songs already lined up, comma separated, when asking for more: the draw
    /// favors the same few songs, so without this it soon offers nothing new.
    #[serde(default)]
    exclude: String,
}

/// Personal radio from a song: songs that sound like it, more often by its
/// artist, skipping ones you heard in the last few hours and putting ones you
/// skipped lately last. Without sound analysis, the same artist and genre.
async fn radio(
    me: GoUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<RadioQuery>,
) -> ApiResult<Json<Vec<Track>>> {
    let seed = state
        .store
        .track(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let now = djinn_store::now_ms();
    let (fresh_played, fresh_skipped) = state
        .store
        .go_listening_since(me.user.id, now - RADIO_FRESH_MS)
        .await?;
    // Only "play less" keeps songs (and ones like them) away; a plain skip
    // just means not now.
    let skipped_list = state
        .store
        .go_play_less_since(me.user.id, now - RADIO_SKIPS_MS)
        .await?;
    let lined: Vec<i64> = query
        .exclude
        .split(',')
        .filter_map(|t| t.parse().ok())
        .collect();
    let heard: HashSet<i64> = fresh_played
        .iter()
        .copied()
        .chain(fresh_skipped)
        .chain([id])
        .chain(lined.iter().copied())
        .collect();
    let skipped: HashSet<i64> = skipped_list.iter().copied().collect();
    // Weighted like the party's radio: by sound, leaning on the seed's artist
    // as far as you let it wander, then lightly by your taste.
    let (reach, favored_gap) = wander(state.store.go_prefs(me.user.id).await?.radio_wander);
    let ranked: Vec<(i64, f32)> =
        crate::smart::personal_radio(&state, id, &fresh_played, &skipped_list, reach)
            .into_iter()
            .filter(|(t, _)| !heard.contains(t))
            .collect();
    // Never what you blocked; the rest lightly by your taste.
    let songs = crate::taste::Library::load(&state).await?;
    let taste = crate::taste::load(&state, me.user.id, &songs).await?;
    let share = crate::taste::radio_share(&state.store).await?;
    let ranked: Vec<(i64, f32)> = ranked
        .into_iter()
        .filter(|(t, _)| !taste.blocked(&songs.place(*t)))
        .map(|(t, w)| (t, w * taste.factor(t, &songs.place(t)).powf(share)))
        .collect();
    let mut ids = if ranked.is_empty() {
        fallback_radio(&state, &seed).await?
    } else {
        // Drawn with artists spread out, carrying on from what's lined up
        // and what played lately; the seed's artist keeps coming back.
        let known: Vec<i64> = ranked
            .iter()
            .map(|(t, _)| *t)
            .chain(lined.iter().copied())
            .collect();
        let artists: HashMap<i64, Option<i64>> = state
            .store
            .tracks_by_ids(&known)
            .await?
            .into_iter()
            .map(|t| (t.id, t.artist_id))
            .collect();
        let artist_of = |t: i64| artists.get(&t).copied().flatten();
        let recent = latest_artists(&state, me.user.id, &lined, artist_of).await?;
        let favored = Favored::new(seed.artist_id, favored_gap);
        draw_spread(
            &ranked,
            artist_of,
            &recent,
            &favored,
            RADIO_SONGS,
            &mut StdRng::seed_from_u64(rand::random::<u64>()),
        )
    };
    if !ids.is_empty() {
        // Skipped songs are out of the draw; better last than a radio that stops.
        ids.extend(skipped_list.iter().copied().filter(|t| !heard.contains(t)));
    }
    ids.retain(|t| !heard.contains(t) && !taste.blocked(&songs.place(*t)));
    // Stable: keeps the drawn order within "not skipped" and "skipped".
    ids.sort_by_key(|t| skipped.contains(t));
    ids.truncate(RADIO_SONGS);
    let mut songs = vec![seed];
    songs.extend(state.store.tracks_by_ids(&ids).await?);
    Ok(Json(songs))
}

/// Songs wild play hands out at a time.
const WILD_SONGS: usize = 30;

/// Wild play: songs from the whole library, drawn at random, more often the
/// ones you like or play through and less often ones you said "play less"
/// to, leaving out what you heard in the last few hours and what's already
/// lined up (`exclude`).
async fn wild(
    me: GoUser,
    State(state): State<AppState>,
    Query(query): Query<RadioQuery>,
) -> ApiResult<Json<Vec<Track>>> {
    let now = djinn_store::now_ms();
    let (fresh_played, fresh_skipped) = state
        .store
        .go_listening_since(me.user.id, now - RADIO_FRESH_MS)
        .await?;
    let lined: Vec<i64> = query
        .exclude
        .split(',')
        .filter_map(|t| t.parse().ok())
        .collect();
    let heard: HashSet<i64> = fresh_played.into_iter().chain(fresh_skipped).collect();
    let songs = crate::taste::Library::load(&state).await?;
    let library: Vec<i64> = songs.songs.iter().map(|&(id, _, _)| id).collect();
    let library = wild_pool(&library, &heard, &lined);
    // Weighed by your taste: hearts, plays, skips and "play less" on songs,
    // albums, artists and genres.
    let taste = crate::taste::load(&state, me.user.id, &songs).await?;
    let weighted: Vec<(i64, f32)> = library
        .iter()
        .filter(|&&id| !taste.blocked(&songs.place(id)))
        .map(|&id| (id, taste.factor(id, &songs.place(id))))
        .collect();
    let artist_of = |id: i64| songs.artist(id);
    let recent = latest_artists(&state, me.user.id, &lined, artist_of).await?;
    let ids = draw_spread(
        &weighted,
        artist_of,
        &recent,
        &Favored::default(),
        WILD_SONGS,
        &mut StdRng::seed_from_u64(rand::random::<u64>()),
    );
    Ok(Json(state.store.tracks_by_ids(&ids).await?))
}

/// Songs heard lately in GO that count toward spreading artists out.
const LATEST_PLAYS: i64 = ARTIST_MEMORY as i64;

/// The artists of what's lined up (newest first) and then of what you
/// played lately, so each refill carries on spreading artists out.
async fn latest_artists(
    state: &AppState,
    user_id: i64,
    lined: &[i64],
    artist_of: impl Fn(i64) -> Option<i64>,
) -> anyhow::Result<Vec<Option<i64>>> {
    let played = state.store.recently_played(user_id, LATEST_PLAYS).await?;
    let lined_set: HashSet<i64> = lined.iter().copied().collect();
    Ok(lined
        .iter()
        .rev()
        .map(|&id| artist_of(id))
        .chain(
            played
                .iter()
                .filter(|t| !lined_set.contains(&t.id))
                .map(|t| t.artist_id),
        )
        .collect())
}

/// What wild play may draw from: the library less what you heard lately and
/// what's lined up (newest last). A small library that has all played starts
/// over, leaving out only the newer half of what's lined up, so it never stops.
fn wild_pool(library: &[i64], heard: &HashSet<i64>, lined: &[i64]) -> Vec<i64> {
    let lined_set: HashSet<i64> = lined.iter().copied().collect();
    let fresh: Vec<i64> = library
        .iter()
        .copied()
        .filter(|id| !heard.contains(id) && !lined_set.contains(id))
        .collect();
    if !fresh.is_empty() {
        return fresh;
    }
    let recent: HashSet<i64> = lined[lined.len() / 2..].iter().copied().collect();
    library
        .iter()
        .copied()
        .filter(|id| !recent.contains(id))
        .collect()
}

/// Same artist, then same genre, shuffled: radio without sound analysis.
async fn fallback_radio(state: &AppState, seed: &Track) -> ApiResult<Vec<i64>> {
    let mut ids = Vec::new();
    if let Some(artist) = seed.artist_id {
        ids.extend(
            state
                .store
                .tracks_for(djinn_store::EntryKind::Artist, artist)
                .await?,
        );
    }
    if let Some(genre) = seed.genre.as_deref() {
        let first = genre.split([',', ';', '/']).next().unwrap_or("").trim();
        if !first.is_empty() {
            let found = state.store.search(first, 100).await?;
            ids.extend(found.tracks.iter().map(|t| t.id));
        }
    }
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(*id));
    shuffle(&mut ids);
    Ok(ids)
}

fn shuffle(ids: &mut [i64]) {
    use rand::seq::SliceRandom;
    ids.shuffle(&mut rand::rng());
}

#[derive(Serialize)]
struct SentToParty {
    /// "added", or "backed" when someone had already asked for it.
    outcome: djinn_store::RequestOutcome,
}

/// Asks the party for a song, like requesting it from the party app. Only
/// from home: the party plays there.
async fn send_to_party(
    me: GoUser,
    State(state): State<AppState>,
    device: Device,
    Path(id): Path<i64>,
) -> ApiResult<Json<SentToParty>> {
    if !device.home {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "you can send songs to the party from home",
        ));
    }
    let origin = RequestOrigin {
        name: me.user.name().to_owned(),
        mac: me.user.mac.clone(),
        ip: device.ip.clone(),
    };
    // Into the room this person is in at the party.
    let (_, outcome) = state
        .jukebox_of(me.user.id)
        .await
        .lock()
        .await
        .add_request(&me.user, id, &origin)
        .await
        .map_err(crate::player_api::queue_error)?;
    Ok(Json(SentToParty { outcome }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wild_play_starts_over_when_everything_played() {
        let library = [1, 2, 3, 4];
        let heard: HashSet<i64> = [1].into();
        assert_eq!(wild_pool(&library, &heard, &[2]), vec![3, 4]);
        // All lined up or heard: the older half of the queue comes back.
        assert_eq!(wild_pool(&library, &heard, &[2, 3, 4, 1]), vec![2, 3]);
        assert_eq!(wild_pool(&library, &HashSet::new(), &[]), vec![1, 2, 3, 4]);
    }
}
