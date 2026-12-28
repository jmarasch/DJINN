//! Songs that moved: a file gone from one place and a file found in another
//! that are the same song, even when its tags were changed on the way (which
//! changes the file's size). A library check uses it to keep a moved song's
//! id, so its plays, hearts, playlists, lyrics and corrections stay with it;
//! Library Problems uses it so a moved song isn't listed as gone.

use std::collections::{HashMap, HashSet};

use djinn_store::{SongFacts, WantedSong};

use crate::playlist_match::SongIndex;

/// How far apart two lengths may be for the same song, in ms.
pub const SAME_LENGTH_MS: i64 = 3_000;

/// A song gone or found, for matching. `id` is whatever the caller uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveSong {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub album_artist: Option<String>,
    pub duration_ms: Option<i64>,
    pub size: i64,
}

/// The file's name without its folder, in lower case.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_lowercase()
}

fn same_length(a: Option<i64>, b: Option<i64>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if (a - b).abs() <= SAME_LENGTH_MS)
}

/// Pairs of (gone id, found id), each song in one pair at most. In order:
/// the same file name and length; the same song by title and artist (the
/// playlist import's rules) and length; the same size and title. A gone
/// song two found songs could be is left alone, and the other way round.
pub fn find_moves(gone: &[MoveSong], found: &[MoveSong]) -> Vec<(i64, i64)> {
    let mut pairs = Vec::new();
    let mut gone_used: HashSet<i64> = HashSet::new();
    let mut found_used: HashSet<i64> = HashSet::new();
    let by_id: HashMap<i64, &MoveSong> = gone.iter().map(|g| (g.id, g)).collect();

    // The same file name and length.
    let mut by_name: HashMap<String, Vec<&MoveSong>> = HashMap::new();
    for g in gone {
        by_name.entry(file_name(&g.path)).or_default().push(g);
    }
    let mut claimed: HashMap<i64, Vec<i64>> = HashMap::new();
    for f in found {
        let fits: Vec<&&MoveSong> = by_name
            .get(&file_name(&f.path))
            .into_iter()
            .flatten()
            .filter(|g| same_length(g.duration_ms, f.duration_ms))
            .collect();
        if let [only] = fits.as_slice() {
            claimed.entry(only.id).or_default().push(f.id);
        }
    }
    take_unique(claimed, &mut pairs, &mut gone_used, &mut found_used);

    // The same song by title and artist, and length.
    let left: Vec<SongFacts> = gone
        .iter()
        .filter(|g| !gone_used.contains(&g.id))
        .map(|g| SongFacts {
            id: g.id,
            path: g.path.clone(),
            title: g.title.clone(),
            artist: g.artist.clone(),
            album_artist: g.album_artist.clone(),
            duration_ms: g.duration_ms,
        })
        .collect();
    if !left.is_empty() {
        let index = SongIndex::new(left);
        let mut claimed: HashMap<i64, Vec<i64>> = HashMap::new();
        for f in found.iter().filter(|f| !found_used.contains(&f.id)) {
            let wanted = WantedSong {
                title: f.title.clone(),
                artist: f.artist.clone().or(f.album_artist.clone()),
                album: None,
                duration_ms: f.duration_ms,
                path: None,
                either_way: false,
            };
            let Some(id) = index.find(&wanted) else {
                continue;
            };
            if by_id
                .get(&id)
                .is_some_and(|g| same_length(g.duration_ms, f.duration_ms))
            {
                claimed.entry(id).or_default().push(f.id);
            }
        }
        take_unique(claimed, &mut pairs, &mut gone_used, &mut found_used);
    }

    // The same size and title.
    let mut by_size: HashMap<(i64, String), Vec<i64>> = HashMap::new();
    for g in gone.iter().filter(|g| !gone_used.contains(&g.id)) {
        by_size
            .entry((g.size, g.title.to_lowercase()))
            .or_default()
            .push(g.id);
    }
    let mut claimed: HashMap<i64, Vec<i64>> = HashMap::new();
    for f in found.iter().filter(|f| !found_used.contains(&f.id)) {
        if let Some([only]) = by_size
            .get(&(f.size, f.title.to_lowercase()))
            .map(Vec::as_slice)
        {
            claimed.entry(*only).or_default().push(f.id);
        }
    }
    take_unique(claimed, &mut pairs, &mut gone_used, &mut found_used);
    pairs
}

/// Keeps the gone songs exactly one found song claimed.
fn take_unique(
    claimed: HashMap<i64, Vec<i64>>,
    pairs: &mut Vec<(i64, i64)>,
    gone_used: &mut HashSet<i64>,
    found_used: &mut HashSet<i64>,
) {
    let mut claimed: Vec<(i64, Vec<i64>)> = claimed.into_iter().collect();
    claimed.sort_by_key(|(id, _)| *id);
    for (gone, founds) in claimed {
        if let [found] = founds.as_slice() {
            if !found_used.contains(found) && gone_used.insert(gone) {
                found_used.insert(*found);
                pairs.push((gone, *found));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: i64, path: &str, title: &str, length: i64, size: i64) -> MoveSong {
        MoveSong {
            id,
            path: path.into(),
            title: title.into(),
            artist: Some("Kitchen Band".into()),
            album_artist: None,
            duration_ms: Some(length),
            size,
        }
    }

    #[test]
    fn a_song_moved_and_retagged_is_found() {
        let gone = vec![song(1, "/a/Old/01 Morning.mp3", "Morning", 200_000, 5_000)];
        // New folder, new size (tags changed), same name.
        let found = vec![song(
            10,
            "/b/New/01 Morning.mp3",
            "Morning (Remastered)",
            200_400,
            5_300,
        )];
        assert_eq!(find_moves(&gone, &found), vec![(1, 10)]);
    }

    #[test]
    fn a_song_moved_and_renamed_is_found_by_title_and_artist() {
        let gone = vec![song(1, "/a/01 morning.mp3", "Morning", 200_000, 5_000)];
        let found = vec![song(
            10,
            "/b/Kitchen Band - Morning.mp3",
            "Morning",
            201_000,
            5_200,
        )];
        assert_eq!(find_moves(&gone, &found), vec![(1, 10)]);
    }

    #[test]
    fn same_size_and_title_still_counts() {
        let mut gone = song(1, "/a/x.mp3", "Morning", 0, 5_000);
        gone.duration_ms = None;
        let mut found = song(10, "/b/y.mp3", "morning", 0, 5_000);
        found.duration_ms = None;
        found.artist = Some("Someone Else".into());
        assert_eq!(find_moves(&[gone], &[found]), vec![(1, 10)]);
    }

    #[test]
    fn a_song_really_gone_or_another_length_is_not_a_move() {
        let gone = vec![song(1, "/a/01 Morning.mp3", "Morning", 200_000, 5_000)];
        // Same name, different song: a live take minutes longer.
        let found = vec![
            song(10, "/b/01 Morning.mp3", "Morning", 420_000, 9_000),
            song(11, "/b/02 Hallway.mp3", "Hallway", 180_000, 4_000),
        ];
        assert!(find_moves(&gone, &found).is_empty());
    }

    #[test]
    fn two_copies_found_leave_it_undecided() {
        let gone = vec![song(1, "/a/01 Morning.mp3", "Morning", 200_000, 5_000)];
        let found = vec![
            song(10, "/b/01 Morning.mp3", "Morning", 200_000, 5_100),
            song(11, "/c/01 Morning.mp3", "Morning", 200_000, 5_200),
        ];
        assert!(find_moves(&gone, &found).is_empty());
    }

    #[test]
    fn a_whole_album_moved_pairs_each_song_with_its_own() {
        let gone: Vec<MoveSong> = (1..=12)
            .map(|n| {
                song(
                    n,
                    &format!("/a/{n:02}.mp3"),
                    &format!("Song {n}"),
                    180_000 + n * 1_000,
                    4_000,
                )
            })
            .collect();
        let found: Vec<MoveSong> = (1..=12)
            .map(|n| {
                song(
                    100 + n,
                    &format!("/b/{n:02}.mp3"),
                    &format!("Song {n}"),
                    180_000 + n * 1_000,
                    4_100,
                )
            })
            .collect();
        let mut pairs = find_moves(&gone, &found);
        pairs.sort();
        assert_eq!(pairs, (1..=12).map(|n| (n, 100 + n)).collect::<Vec<_>>());
    }
}
