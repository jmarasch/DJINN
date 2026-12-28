//! Copies of songs (admin): groups from `djinn_library::duplicates`,
//! worked out when asked and kept until the library, fingerprints,
//! identifications or dismissals change. The jukebox asks which songs are
//! copies of one another so the auto mix doesn't play two close together.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use djinn_library::duplicates::{self, Group, Reason, MAX_SHIFT, MIN_OVERLAP};
use djinn_store::{DuplicateCandidate, ProblemItem};
use serde::{Deserialize, Serialize};

use crate::auth::AdminUser;
use crate::error::{ApiError, ApiResult};
use crate::settings;
use crate::state::AppState;

/// Setting key: also list copies of a song that sit in different albums
/// (a greatest hits next to the original). Off: those are fine.
pub const ACROSS_ALBUMS: &str = "duplicates_across_albums";
const PAGE: usize = 50;
/// At most this many songs dismissed at once (one group).
const MAX_DISMISS: usize = 100;

/// Groups of copies, as of `version`.
pub struct Duplicates {
    version: (i64, i64, i64, i64),
    pub groups: Vec<Group>,
    /// Song id to its group's index.
    by_song: HashMap<i64, usize>,
    /// The songs in groups.
    songs: HashMap<i64, DuplicateCandidate>,
}

impl Duplicates {
    /// The groups worth showing the admin. Unless `across` is on, copies
    /// sit in one folder at one place: the same disc and track number (no
    /// disc counts as the first), or both without a number. So a song on
    /// its single, its album and a greatest hits isn't listed, and neither
    /// is anything in another folder. Albums that are themselves copies
    /// are the Problems page's business.
    pub fn shown(&self, across: bool) -> Vec<Group> {
        if across {
            return self.groups.clone();
        }
        let place = |id: &i64| {
            self.songs.get(id).map(|s| {
                let folder = s.path.rfind(['/', '\\']).map_or("", |at| &s.path[..at]);
                let disc = s.track_no.map(|_| s.disc_no.unwrap_or(1));
                (folder, disc, s.track_no)
            })
        };
        let mut shown = Vec::new();
        for group in &self.groups {
            // Each place's songs, in the group's order (the keeper first).
            let mut places: Vec<(Option<_>, Vec<i64>)> = Vec::new();
            for id in &group.songs {
                let at = place(id);
                match places.iter_mut().find(|(p, _)| *p == at) {
                    Some((_, ids)) => ids.push(*id),
                    None => places.push((at, vec![*id])),
                }
            }
            shown.extend(
                places
                    .into_iter()
                    .filter(|(at, ids)| at.is_some() && ids.len() > 1)
                    .map(|(_, songs)| Group {
                        songs,
                        reasons: group.reasons.clone(),
                    }),
            );
        }
        shown
    }

    /// Library Problems' Duplicates rows: the copies the card lists with
    /// `across` off, each but the one to keep (its file is the detail),
    /// so quarantining the kind takes only the extra copies.
    pub fn problem_rows(&self) -> Vec<ProblemItem> {
        let mut rows = Vec::new();
        for group in self.shown(false) {
            let Some(keep) = group.songs.first().and_then(|id| self.songs.get(id)) else {
                continue;
            };
            for song in group.songs[1..].iter().filter_map(|id| self.songs.get(id)) {
                rows.push(ProblemItem {
                    path: Some(song.path.clone()),
                    detail: keep.path.clone(),
                    track_id: Some(song.id),
                    album_id: song.album_id,
                    title: Some(song.title.clone()),
                    artist: song.artist.clone(),
                    album: song.album.clone(),
                    other_id: Some(keep.id),
                    ..ProblemItem::default()
                });
            }
        }
        rows.sort_by(|a, b| a.path.cmp(&b.path));
        rows
    }

    /// The other copies of a song, if it has any.
    pub fn copies_of(&self, id: i64) -> impl Iterator<Item = i64> + '_ {
        self.by_song.get(&id).into_iter().flat_map(move |&g| {
            self.groups[g]
                .songs
                .iter()
                .copied()
                .filter(move |&s| s != id)
        })
    }
}

/// Threads for comparing sounds: half of them, so playback has room.
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1))
}

/// The current groups, worked out again if anything changed.
pub async fn current(state: &AppState) -> anyhow::Result<Arc<Duplicates>> {
    let mut cached = state.duplicates.lock().await;
    let version = state.store.duplicates_version().await?;
    if let Some(found) = cached.as_ref().filter(|d| d.version == version) {
        return Ok(Arc::clone(found));
    }
    let songs = state
        .store
        .duplicate_candidates(djinn_engine::PRINT_VERSION)
        .await?;
    let dismissed = state.store.dismissed_duplicates().await?;
    let sounds = Arc::clone(&state.sound_pairs);
    let found = tokio::task::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let mut sounds = sounds.lock().unwrap_or_else(|e| e.into_inner());
        sounds.update(&songs, threads(), |a, b| {
            djinn_engine::prints_match(a, b, MAX_SHIFT, MIN_OVERLAP, duplicates::SAME_SOUND)
        });
        let groups = duplicates::find(&songs, &dismissed, &sounds, |a, b| {
            djinn_engine::print_similarity(a, b, MAX_SHIFT, MIN_OVERLAP)
        });
        let mut by_song = HashMap::new();
        for (index, group) in groups.iter().enumerate() {
            for &id in &group.songs {
                by_song.insert(id, index);
            }
        }
        let songs: HashMap<i64, DuplicateCandidate> = songs
            .into_iter()
            .filter(|s| by_song.contains_key(&s.id))
            .map(|mut s| {
                s.print = None;
                (s.id, s)
            })
            .collect();
        tracing::debug!(
            groups = groups.len(),
            ms = started.elapsed().as_millis(),
            "looked for copies of songs"
        );
        Duplicates {
            version,
            groups,
            by_song,
            songs,
        }
    })
    .await?;
    let found = Arc::new(found);
    *cached = Some(Arc::clone(&found));
    Ok(found)
}

/// Works the groups out again in the background if anything changed, so
/// the jukebox has them without waiting.
pub fn refresh(state: &AppState) {
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(e) = current(&state).await {
            tracing::warn!(error = %format!("{e:#}"), "looking for copies of songs failed");
        }
    });
}

/// The jukebox's view: the groups last worked out, never waiting for new
/// ones (while they're being worked out, no song has copies).
pub struct KnownCopies(Arc<tokio::sync::Mutex<Option<Arc<Duplicates>>>>);

impl KnownCopies {
    pub fn new(state: &AppState) -> Self {
        Self(Arc::clone(&state.duplicates))
    }
}

impl crate::jukebox::Copies for KnownCopies {
    fn copies_of(&self, id: i64) -> Vec<i64> {
        let Ok(cached) = self.0.try_lock() else {
            return Vec::new();
        };
        cached
            .as_ref()
            .map(|d| d.copies_of(id).collect())
            .unwrap_or_default()
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/library/duplicates", get(list))
        .route("/library/duplicates/dismiss", post(dismiss))
        .route("/library/duplicates/settings", put(set_across))
}

/// How many groups the card lists (what the nightly check counts too).
pub async fn shown_count(state: &AppState) -> anyhow::Result<usize> {
    let across = settings::flag(&state.store, ACROSS_ALBUMS, false).await?;
    Ok(current(state).await?.shown(across).len())
}

#[derive(Deserialize)]
struct Across {
    across_albums: bool,
}

async fn set_across(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<Across>,
) -> ApiResult<StatusCode> {
    settings::set_flag(&state.store, ACROSS_ALBUMS, body.across_albums).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct Copy {
    id: i64,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    album_id: Option<i64>,
    path: String,
    format: Option<String>,
    sample_rate: Option<i64>,
    /// Average bit rate from the file size.
    kbps: Option<i64>,
    duration_ms: Option<i64>,
    /// The copy DJINN suggests keeping.
    keep: bool,
}

#[derive(Serialize)]
struct GroupView {
    reasons: Vec<Reason>,
    songs: Vec<Copy>,
}

#[derive(Serialize)]
struct Listing {
    /// Groups in all.
    total: usize,
    /// Songs in groups.
    songs: usize,
    groups: Vec<GroupView>,
    /// Copies in different albums are listed too.
    across_albums: bool,
    /// Without sound analysis only names and identifications are compared.
    sound_analysis: bool,
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    offset: usize,
}

async fn list(
    _: AdminUser,
    State(state): State<AppState>,
    Query(page): Query<Page>,
) -> ApiResult<Json<Listing>> {
    let found = current(&state).await?;
    let across_albums = settings::flag(&state.store, ACROSS_ALBUMS, false).await?;
    let shown = found.shown(across_albums);
    let groups = shown
        .iter()
        .skip(page.offset)
        .take(PAGE)
        .map(|group| GroupView {
            reasons: group.reasons.clone(),
            songs: group
                .songs
                .iter()
                .enumerate()
                .filter_map(|(i, id)| found.songs.get(id).map(|s| copy(s, i == 0)))
                .collect(),
        })
        .collect();
    Ok(Json(Listing {
        total: shown.len(),
        songs: shown.iter().map(|g| g.songs.len()).sum(),
        groups,
        across_albums,
        sound_analysis: crate::audio_api::analysis_on(&state).await,
    }))
}

fn copy(song: &DuplicateCandidate, keep: bool) -> Copy {
    Copy {
        id: song.id,
        title: song.title.clone(),
        artist: song.artist.clone(),
        album: song.album.clone(),
        album_id: song.album_id,
        path: song.path.clone(),
        format: song.codec.clone(),
        sample_rate: song.sample_rate,
        kbps: song
            .duration_ms
            .filter(|&ms| ms > 0)
            .map(|ms| song.size * 8 / ms),
        duration_ms: song.duration_ms,
        keep,
    }
}

#[derive(Deserialize)]
struct Dismiss {
    ids: Vec<i64>,
}

/// These songs aren't copies of each other.
async fn dismiss(
    _: AdminUser,
    State(state): State<AppState>,
    Json(body): Json<Dismiss>,
) -> ApiResult<StatusCode> {
    if body.ids.len() < 2 || body.ids.len() > MAX_DISMISS {
        return Err(ApiError::bad_request("name between 2 and 100 songs"));
    }
    state.store.dismiss_duplicates(&body.ids).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_copies_in_one_folder_at_one_place_are_shown() {
        let song =
            |id: i64, path: &str, disc: Option<i64>, track: Option<i64>| DuplicateCandidate {
                id,
                path: path.into(),
                disc_no: disc,
                track_no: track,
                ..Default::default()
            };
        let groups = vec![
            // A single, its album and a greatest hits: three folders.
            Group {
                songs: vec![1, 2, 3],
                reasons: vec![Reason::Name],
            },
            // Copied twice into one folder at track 8 (disc 1 or none), and
            // once more on track 3 of the same folder.
            Group {
                songs: vec![4, 5, 6, 7],
                reasons: vec![Reason::Name],
            },
            // Two loose songs with no numbers in one folder.
            Group {
                songs: vec![8, 9],
                reasons: vec![Reason::Sound],
            },
        ];
        let songs = [
            song(1, "/m/A/Single/01 Song.m4a", None, Some(1)),
            song(2, "/m/A/Album/08 Song.m4a", None, Some(8)),
            song(3, "/m/A/Hits/08 Song.m4a", None, Some(8)),
            song(4, "/m/A/Album/08 Song.flac", Some(1), Some(8)),
            song(5, "/m/A/Album/08 Song (1).m4a", None, Some(8)),
            song(6, "/m/A/Album/03 Song.m4a", None, Some(3)),
            song(7, "/m/A/Album/CD2/08 Song.m4a", Some(2), Some(8)),
            song(8, "C:\\Loose\\song.mp3", None, None),
            song(9, "C:\\Loose\\song (copy).mp3", None, None),
        ]
        .into_iter()
        .map(|s| (s.id, s))
        .collect();
        let found = Duplicates {
            version: (0, 0, 0, 0),
            groups,
            by_song: HashMap::new(),
            songs,
        };
        let shown = found.shown(false);
        assert_eq!(
            shown.iter().map(|g| g.songs.clone()).collect::<Vec<_>>(),
            vec![vec![4, 5], vec![8, 9]]
        );
        assert_eq!(found.shown(true).len(), 3);

        // Problems lists each copy but the one to keep, naming that one.
        let rows: Vec<_> = found
            .problem_rows()
            .into_iter()
            .map(|r| (r.track_id, r.detail))
            .collect();
        assert_eq!(
            rows,
            vec![
                (Some(5), "/m/A/Album/08 Song.flac".to_owned()),
                (Some(9), "C:\\Loose\\song.mp3".to_owned()),
            ]
        );
    }
    use crate::test_util::{call, get_body, session};
    use axum::http::Method;
    use djinn_store::{Role, ScannedTrack};

    #[tokio::test]
    async fn lists_copies_and_forgets_dismissed_ones() {
        let state = AppState::for_tests().await;
        let song = |path: &str, codec: &str| ScannedTrack {
            path: path.into(),
            title: "Song".into(),
            artist: Some("Band".into()),
            duration_ms: Some(200_000),
            codec: Some(codec.into()),
            size: 4_000_000,
            ..Default::default()
        };
        state
            .store
            .save_scanned(&[song("/m/a.mp3", "mpeg"), song("/m/b.flac", "flac")])
            .await
            .unwrap();
        let admin = session(&state, "ana", Role::Admin).await;

        let (status, body) = get_body(&state, "/api/library/duplicates", &admin).await;
        assert_eq!(status, StatusCode::OK);
        let listing: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(listing["total"], 1);
        let first = &listing["groups"][0]["songs"][0];
        assert_eq!(first["path"], "/m/b.flac");
        assert_eq!(first["keep"], true);
        assert_eq!(listing["groups"][0]["reasons"][0], "name");

        let ids = state.store.library_track_ids().await.unwrap();
        let found = current(&state).await.unwrap();
        assert_eq!(found.copies_of(ids[0]).collect::<Vec<_>>(), [ids[1]]);

        let body = format!(r#"{{"ids":[{},{}]}}"#, ids[0], ids[1]);
        let (status, _) = call(
            &state,
            Method::POST,
            "/api/library/duplicates/dismiss",
            Some(&body),
            Some(&admin),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (_, body) = get_body(&state, "/api/library/duplicates", &admin).await;
        let listing: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(listing["total"], 0);
    }
}
