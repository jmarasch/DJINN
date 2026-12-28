//! What exactly is wrong with one row of Library Problems, so it can be put
//! right where it's listed: the songs involved with their tags and files,
//! an album's different covers side by side, its missing track numbers.
//! Nothing here changes anything; the fixes are the library editor's own
//! routes (tags, covers, renames, the trash), with its lock and undo.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path as RoutePath, Query, Request, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use djinn_library::art::{self, Glance};
use djinn_store::{EditorSong, FileFacts, ProblemItem, ProblemKind};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::auth::AdminUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// The most songs one look shows (an artist's, for two spellings).
const MOST_SONGS: usize = 500;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/library/problems/{kind}/look", get(look))
        .route("/library/problems/listen/{id}", get(listen))
}

// --- Pictures ---

type Glances = HashMap<String, Option<Arc<Glance>>>;
/// Pictures looked at, by content hash (which never changes meaning).
static GLANCES: std::sync::LazyLock<Mutex<Glances>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

async fn glances(state: &AppState, hashes: Vec<String>) -> anyhow::Result<Glances> {
    let mut known = GLANCES.lock().await;
    let new: Vec<String> = hashes
        .iter()
        .filter(|h| !known.contains_key(*h))
        .cloned()
        .collect();
    if !new.is_empty() {
        let dir = state.art_dir.clone();
        let threads = crate::duplicates::threads();
        let seen = tokio::task::spawn_blocking(move || {
            let share = new.len().div_ceil(threads).max(1);
            std::thread::scope(|scope| {
                let workers: Vec<_> = new
                    .chunks(share)
                    .map(|part| {
                        let dir = &dir;
                        scope.spawn(move || {
                            part.iter()
                                .map(|h| (h.clone(), art::glance(dir, h).map(Arc::new)))
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                workers
                    .into_iter()
                    .filter_map(|w| w.join().ok())
                    .flatten()
                    .collect::<Vec<_>>()
            })
        })
        .await?;
        known.extend(seen);
    }
    Ok(hashes
        .into_iter()
        .filter_map(|h| known.get(&h).cloned().map(|g| (h, g)))
        .collect())
}

/// Whether all of these are copies of one picture.
fn all_same(glances: &Glances, hashes: &[&str]) -> bool {
    let mut all = hashes
        .iter()
        .map(|h| glances.get(*h).and_then(Option::as_deref));
    let Some(Some(first)) = all.next() else {
        return false;
    };
    all.all(|other| other.is_some_and(|o| art::same_picture(first, o)))
}

fn songs(n: i64) -> String {
    if n == 1 {
        "1 song".into()
    } else {
        format!("{n} songs")
    }
}

// --- Rows ---

/// Says what's wrong in the rows of the kinds that otherwise only name an
/// album.
pub async fn explain(
    state: &AppState,
    kind: ProblemKind,
    rows: &mut [ProblemItem],
) -> anyhow::Result<()> {
    let albums: Vec<i64> = rows.iter().filter_map(|r| r.album_id).collect();
    if albums.is_empty() {
        return Ok(());
    }
    match kind {
        ProblemKind::CoverDiffers => {
            let covers = state.store.album_song_covers(&albums).await?;
            let mut by_album: HashMap<i64, Vec<(String, i64, String)>> = HashMap::new();
            for (album, hash, count, title) in covers {
                by_album
                    .entry(album)
                    .or_default()
                    .push((hash, count, title));
            }
            let glances = glances(
                state,
                by_album.values().flatten().map(|c| c.0.clone()).collect(),
            )
            .await?;
            for row in rows {
                let Some(covers) = row.album_id.and_then(|id| by_album.get(&id)) else {
                    continue;
                };
                let hashes: Vec<&str> = covers.iter().map(|c| c.0.as_str()).collect();
                row.same_picture = all_same(&glances, &hashes);
                row.detail = cover_detail(covers, row.same_picture, &glances);
            }
        }
        ProblemKind::TrackGaps => {
            let mut numbers: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
            for (album, disc, track) in state.store.album_numbers(&albums).await? {
                numbers.entry(album).or_default().push((disc, track));
            }
            for row in rows {
                if let Some(numbers) = row.album_id.and_then(|id| numbers.get(&id)) {
                    row.detail = gaps_detail(&gaps(numbers));
                }
            }
        }
        ProblemKind::SplitAcrossArtists => {
            for row in rows {
                if let Some(album) = row.album_id {
                    let names: Vec<String> = state
                        .store
                        .split_albums(album)
                        .await?
                        .into_iter()
                        .map(|(_, name)| name)
                        .collect();
                    row.detail = format!("Also filed under {}", names.join(", "));
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn cover_detail(covers: &[(String, i64, String)], same: bool, glances: &Glances) -> String {
    let size = |hash: &str| {
        glances
            .get(hash)
            .and_then(Option::as_ref)
            .map(|g| format!("{}x{}", g.width, g.height))
    };
    let each: Vec<String> = covers
        .iter()
        .map(|(hash, count, title)| {
            let who = if *count == 1 {
                format!("\"{title}\"")
            } else {
                songs(*count)
            };
            match size(hash) {
                Some(size) => format!("{size} on {who}"),
                None => format!("one on {who}"),
            }
        })
        .collect();
    format!(
        "{}: {}",
        if same {
            "The same picture, saved more than once".to_owned()
        } else {
            format!("{} different pictures", covers.len())
        },
        each.join(", ")
    )
}

/// A disc's holes and repeats.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Gap {
    disc: i64,
    missing: Vec<i64>,
    repeated: Vec<i64>,
}

/// `numbers` is (disc, track). Holes only count on a disc that starts at 1,
/// as in the list itself.
fn gaps(numbers: &[(i64, i64)]) -> Vec<Gap> {
    let mut discs: BTreeMap<i64, BTreeMap<i64, usize>> = BTreeMap::new();
    for &(disc, track) in numbers {
        *discs.entry(disc).or_default().entry(track).or_default() += 1;
    }
    discs
        .into_iter()
        .map(|(disc, tracks)| {
            let last = tracks.keys().next_back().copied().unwrap_or(0);
            let missing = if tracks.contains_key(&1) {
                // A track number of thousands is a bad tag, not a long album.
                (1..=last.min(999))
                    .filter(|n| !tracks.contains_key(n))
                    .collect()
            } else {
                Vec::new()
            };
            let repeated = tracks
                .iter()
                .filter(|(_, n)| **n > 1)
                .map(|(t, _)| *t)
                .collect();
            Gap {
                disc,
                missing,
                repeated,
            }
        })
        .filter(|g| !g.missing.is_empty() || !g.repeated.is_empty())
        .collect()
}

/// "4 to 6, 9"
fn ranges(numbers: &[i64]) -> String {
    let mut out: Vec<(i64, i64)> = Vec::new();
    for &n in numbers {
        match out.last_mut() {
            Some((_, end)) if *end + 1 == n => *end = n,
            _ => out.push((n, n)),
        }
    }
    out.iter()
        .map(|(a, b)| match b - a {
            0 => a.to_string(),
            1 => format!("{a}, {b}"),
            _ => format!("{a} to {b}"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn gaps_detail(gaps: &[Gap]) -> String {
    gaps.iter()
        .map(|g| {
            let mut parts = Vec::new();
            if !g.missing.is_empty() {
                parts.push(format!("no track {}", ranges(&g.missing)));
            }
            if !g.repeated.is_empty() {
                parts.push(format!("more than one track {}", ranges(&g.repeated)));
            }
            format!("Disc {}: {}", g.disc, parts.join("; "))
        })
        .collect::<Vec<_>>()
        .join(". ")
}

// --- One row, up close ---

#[derive(Deserialize)]
struct Ask {
    track: Option<i64>,
    album: Option<i64>,
    /// The row's `other_id`.
    other: Option<i64>,
    /// Two spellings of an artist, one per line.
    #[serde(default)]
    names: String,
}

#[derive(Serialize)]
struct LookSong {
    #[serde(flatten)]
    song: EditorSong,
    #[serde(flatten)]
    file: FileFacts,
    editable: bool,
    rel_path: String,
    /// The picture in the file itself, when covers are compared.
    embedded: Option<String>,
}

/// One of an album's covers.
#[derive(Serialize)]
struct Cover {
    hash: String,
    width: Option<u32>,
    height: Option<u32>,
    bytes: Option<u64>,
    /// The songs that show it.
    songs: Vec<i64>,
    /// Of those, how many have it in the file.
    in_files: usize,
    /// The picture files in the album's folders that are this cover.
    folder_files: Vec<String>,
    /// The same picture as the first one, saved again.
    same_as_first: bool,
}

#[derive(Serialize)]
struct Look {
    songs: Vec<LookSong>,
    /// More songs than are shown.
    more: bool,
    covers: Vec<Cover>,
    gaps: Vec<Gap>,
}

async fn look(
    _: AdminUser,
    State(state): State<AppState>,
    RoutePath(kind): RoutePath<String>,
    Query(ask): Query<Ask>,
) -> ApiResult<Json<Look>> {
    use ProblemKind as K;
    let kind = K::parse(&kind).ok_or_else(ApiError::not_found)?;
    let mut ids: Vec<i64> = match (kind, ask.track, ask.album) {
        (K::ArtistVariants, _, _) => {
            let mut all = Vec::new();
            let most = i64::try_from(MOST_SONGS).unwrap_or(i64::MAX) + 1;
            for name in ask.names.lines().filter(|n| !n.is_empty()).take(20) {
                all.extend(state.store.songs_naming(name, most).await?);
            }
            all
        }
        (K::IdenticalFiles, Some(track), _) => state.store.identical_songs(track).await?,
        (K::SplitAcrossArtists, _, Some(album)) => {
            let mut albums = vec![album];
            let others = state.store.split_albums(album).await?;
            albums.extend(others.into_iter().map(|(id, _)| id));
            state.store.album_song_ids(&albums).await?
        }
        (_, Some(track), _) => std::iter::once(track).chain(ask.other).collect(),
        (_, None, Some(album)) => {
            let albums: Vec<i64> = std::iter::once(album).chain(ask.other).collect();
            state.store.album_song_ids(&albums).await?
        }
        (_, None, None) => return Err(ApiError::bad_request("say which song or album")),
    };
    let mut seen = std::collections::HashSet::new();
    ids.retain(|id| seen.insert(*id));
    let more = ids.len() > MOST_SONGS;
    ids.truncate(MOST_SONGS);

    let files: HashMap<i64, FileFacts> = state
        .store
        .file_facts(&ids)
        .await?
        .into_iter()
        .map(|f| (f.id, f))
        .collect();
    let editable = crate::editable::editable_roots(&state).await?;
    let roots = crate::folders::library_roots(&state).await?;
    let mut songs: Vec<LookSong> = state
        .store
        .editor_songs_by_id(&ids)
        .await?
        .into_iter()
        .filter_map(|song| {
            Some(LookSong {
                file: files.get(&song.id)?.clone(),
                editable: editable
                    .iter()
                    .any(|root| Path::new(&song.path).starts_with(root)),
                rel_path: crate::editor_api::relative(&roots, &song.path),
                embedded: None,
                song,
            })
        })
        .collect();
    let covers = if kind == K::CoverDiffers {
        compare_covers(&state, &mut songs).await?
    } else {
        Vec::new()
    };
    let gaps = if kind == K::TrackGaps {
        let numbers: Vec<(i64, i64)> = songs
            .iter()
            .filter_map(|s| Some((s.song.disc_no.unwrap_or(1), s.song.track_no?)))
            .filter(|(_, track)| *track > 0)
            .collect();
        gaps(&numbers)
    } else {
        Vec::new()
    };
    Ok(Json(Look {
        songs,
        more,
        covers,
        gaps,
    }))
}

/// The songs' covers, the most used first, and where each comes from: in
/// the files, or a picture in the folder.
async fn compare_covers(state: &AppState, songs: &mut [LookSong]) -> anyhow::Result<Vec<Cover>> {
    let paths: Vec<PathBuf> = songs.iter().map(|s| PathBuf::from(&s.song.path)).collect();
    // Read from the files as they are now, not as the library remembers.
    let (embedded, folders) = tokio::task::spawn_blocking(move || {
        let embedded: Vec<Option<String>> = paths
            .iter()
            .map(|p| {
                let (bytes, _) = djinn_library::write::read_cover(p).ok().flatten()?;
                Some(art::content_hash(&bytes))
            })
            .collect();
        let mut parents: Vec<&Path> = paths.iter().filter_map(|p| p.parent()).collect();
        parents.sort_unstable();
        parents.dedup();
        let folders: Vec<(String, String)> = parents
            .into_iter()
            .filter_map(art::find_folder_art)
            .filter_map(|p| {
                let found = art::content_hash(&std::fs::read(&p).ok()?);
                Some((found, p.file_name()?.to_string_lossy().into_owned()))
            })
            .collect();
        (embedded, folders)
    })
    .await?;
    let mut by_hash: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, song) in songs.iter_mut().enumerate() {
        song.embedded.clone_from(&embedded[i]);
        if let Some(own) = &song.file.own_art {
            by_hash.entry(own.clone()).or_default().push(i);
        }
    }
    let mut groups: Vec<(String, Vec<usize>)> = by_hash.into_iter().collect();
    groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
    let glances = glances(state, groups.iter().map(|g| g.0.clone()).collect()).await?;
    let first = groups.first().map(|g| g.0.clone()).unwrap_or_default();
    Ok(groups
        .into_iter()
        .map(|(hash, members)| {
            let glance = glances.get(&hash).cloned().flatten();
            Cover {
                same_as_first: hash != first && all_same(&glances, &[&first, &hash]),
                width: glance.as_ref().map(|g| g.width),
                height: glance.as_ref().map(|g| g.height),
                bytes: glance.as_ref().map(|g| g.bytes),
                in_files: members
                    .iter()
                    .filter(|&&i| embedded[i].as_deref() == Some(&hash))
                    .count(),
                songs: members.iter().map(|&i| songs[i].song.id).collect(),
                folder_files: folders
                    .iter()
                    .filter(|(h, _)| *h == hash)
                    .map(|(_, name)| name.clone())
                    .collect(),
                hash,
            }
        })
        .collect())
}

/// A song's own file, to hear what's in it from the list.
async fn listen(
    _: AdminUser,
    State(state): State<AppState>,
    RoutePath(id): RoutePath<i64>,
    request: Request,
) -> ApiResult<Response> {
    let path = state
        .store
        .track_path(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    match ServeFile::new(path).oneshot(request).await {
        Ok(response) => Ok(response.map(Body::new).into_response()),
        Err(e) => match e {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes_and_repeats_are_named_by_disc() {
        let numbers = [
            (1, 1),
            (1, 2),
            (1, 2),
            (1, 6),
            (1, 8),
            // A disc that starts later isn't missing its start.
            (2, 5),
            (2, 6),
        ];
        let found = gaps(&numbers);
        assert_eq!(
            found,
            vec![Gap {
                disc: 1,
                missing: vec![3, 4, 5, 7],
                repeated: vec![2],
            }]
        );
        assert_eq!(
            gaps_detail(&found),
            "Disc 1: no track 3 to 5, 7; more than one track 2"
        );
    }
}
