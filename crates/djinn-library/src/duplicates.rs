//! Finds copies of a song in the library: the same title and artist at
//! about the same length, the same identified recording, or the same sound
//! (fingerprints from sound analysis). Nothing is ever deleted; the admin
//! sees groups with a suggested copy to keep.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};

use djinn_store::DuplicateCandidate;
use serde::Serialize;

use crate::playlist_match::{artist_names, core_title, folded};

/// Copies found by name must be this close in length.
const NAME_GAP_MS: i64 = 3_000;
/// Copies of one identified recording may differ a little more (silence).
const RECORDING_GAP_MS: i64 = 5_000;
/// Songs compared by sound must be this close in length.
const SOUND_GAP_MS: i64 = 3_000;
/// Fingerprints this alike are the same recording.
pub const SAME_SOUND: f32 = 0.85;
/// Fingerprints less alike than this are different recordings, even with
/// the same name (another live take, say).
const DIFFERENT_SOUND: f32 = 0.65;
/// How far prints may be shifted against each other (about 2 seconds) and
/// how much must overlap (about 12 seconds).
pub const MAX_SHIFT: usize = 16;
pub const MIN_OVERLAP: usize = 100;

/// Words in a title that make it another version of the song: an
/// instrumental isn't a copy of the sung one, however alike they sound.
/// Several words name one version ("a cappella" and "acapella").
const VERSIONS: &[(&str, &[&str])] = &[
    ("instrumental", &["instrumental", "instr"]),
    (
        "a cappella",
        &["a cappella", "a capella", "acapella", "acappella"],
    ),
    ("karaoke", &["karaoke"]),
    ("acoustic", &["acoustic", "unplugged"]),
    ("demo", &["demo"]),
    ("live", &["live"]),
    ("remix", &["remix", "rmx"]),
    ("dub", &["dub"]),
    ("reprise", &["reprise"]),
    ("orchestral", &["orchestral", "symphonic"]),
    ("extended", &["extended"]),
];

/// Which versions a title names, as many times as it names them ("Live
/// Wire (Live)" names "live" twice, "Live Wire" once).
fn versions(title: &str) -> Vec<&'static str> {
    let words = format!(" {} ", folded(title));
    let mut found = Vec::new();
    for (version, spellings) in VERSIONS {
        for spelling in *spellings {
            let times = words.matches(&format!(" {spelling} ")).count();
            found.extend(std::iter::repeat_n(*version, times));
        }
    }
    found.sort_unstable();
    found
}

/// Why songs were grouped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// Same title and artist, about the same length.
    Name,
    /// Identified as the same recording.
    Recording,
    /// They sound the same.
    Sound,
}

/// Copies of one song, the suggested one to keep first.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Group {
    pub songs: Vec<i64>,
    pub reasons: Vec<Reason>,
}

/// Pairs of songs that sound the same, kept between looks: comparing every
/// song with every other of its length takes a while, and an edit to the
/// tags changes no sound. Only songs whose fingerprint or length changed
/// are compared again.
#[derive(Default)]
pub struct SoundPairs {
    /// Song id to its length and its fingerprint's hash.
    known: HashMap<i64, (i64, u64)>,
    /// Pairs (smaller id first) that sound the same.
    pairs: HashSet<(i64, i64)>,
}

impl SoundPairs {
    /// Brings the pairs up to date with `songs`, on `threads` threads.
    /// `same` says whether two fingerprints are [`SAME_SOUND`] alike.
    pub fn update(
        &mut self,
        songs: &[DuplicateCandidate],
        threads: usize,
        same: impl Fn(&[u32], &[u32]) -> bool + Sync,
    ) {
        let mut timed: Vec<(i64, i64, Vec<u32>)> = songs
            .iter()
            .filter_map(|s| Some((s.duration_ms?, s.id, s.print_values()?)))
            .collect();
        timed.sort_unstable_by_key(|(length, id, _)| (*length, *id));
        let now: HashMap<i64, (i64, u64)> = timed
            .iter()
            .map(|(length, id, print)| {
                let mut hasher = std::hash::DefaultHasher::new();
                print.hash(&mut hasher);
                (*id, (*length, hasher.finish()))
            })
            .collect();
        let unchanged = |id: &i64| now.get(id).is_some_and(|n| self.known.get(id) == Some(n));
        self.pairs.retain(|(a, b)| unchanged(a) && unchanged(b));
        let fresh: Vec<bool> = timed.iter().map(|(_, id, _)| !unchanged(id)).collect();
        let new: Vec<usize> = (0..timed.len()).filter(|&n| fresh[n]).collect();

        // Each new song against those after it within reach, and against
        // the known ones before it (new ones before it did their own).
        let look = |n: usize, found: &mut Vec<(i64, i64)>| {
            let (length, id, print) = &timed[n];
            let mut compare = |m: usize| {
                let (_, other, theirs) = &timed[m];
                if same(print, theirs) {
                    found.push((*id.min(other), *id.max(other)));
                }
            };
            (n + 1..timed.len())
                .take_while(|&m| timed[m].0 - length <= SOUND_GAP_MS)
                .for_each(&mut compare);
            (0..n)
                .rev()
                .take_while(|&m| length - timed[m].0 <= SOUND_GAP_MS)
                .filter(|&m| !fresh[m])
                .for_each(&mut compare);
        };
        let next = AtomicUsize::new(0);
        let found: Vec<(i64, i64)> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads.clamp(1, new.len().max(1)))
                .map(|_| {
                    scope.spawn(|| {
                        let mut found = Vec::new();
                        while let Some(&n) = new.get(next.fetch_add(1, Ordering::Relaxed)) {
                            look(n, &mut found);
                        }
                        found
                    })
                })
                .collect();
            workers
                .into_iter()
                .flat_map(|w| w.join().unwrap_or_default())
                .collect()
        });
        self.pairs.extend(found);
        self.known = now;
    }
}

/// Groups of copies among `songs`. `similar` compares two fingerprints
/// (0 to 1); `sounds` are the pairs that sound the same; `dismissed` are
/// pairs (smaller id first) the admin said aren't copies. Groups come
/// largest first.
pub fn find(
    songs: &[DuplicateCandidate],
    dismissed: &HashSet<(i64, i64)>,
    sounds: &SoundPairs,
    similar: impl Fn(&[u32], &[u32]) -> f32,
) -> Vec<Group> {
    let prints: Vec<Option<Vec<u32>>> = songs.iter().map(|s| s.print_values()).collect();
    let kinds: Vec<Vec<&str>> = songs.iter().map(|s| versions(&s.title)).collect();
    let mut links = Links::new(songs.len());
    // Never two versions of a song (the sung one and its instrumental),
    // however they were found.
    let allowed = |i: usize, j: usize| {
        let (a, b) = (songs[i].id, songs[j].id);
        !dismissed.contains(&(a.min(b), a.max(b))) && kinds[i] == kinds[j]
    };
    let close = |i: usize, j: usize, gap: i64| match (songs[i].duration_ms, songs[j].duration_ms) {
        (Some(x), Some(y)) => (x - y).abs() <= gap,
        _ => false,
    };
    let sound = |i: usize, j: usize| match (&prints[i], &prints[j]) {
        (Some(x), Some(y)) => Some(similar(x, y)),
        _ => None,
    };

    // By name: same core title, overlapping artists, about as long, unless
    // their prints say they're different recordings.
    let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, song) in songs.iter().enumerate() {
        if song.artist.is_some() && !song.title.trim().is_empty() {
            by_title.entry(core_title(&song.title)).or_default().push(i);
        }
    }
    let names: Vec<Option<HashSet<String>>> = songs
        .iter()
        .map(|s| s.artist.as_deref().map(artist_names))
        .collect();
    for members in by_title.values().filter(|m| m.len() > 1) {
        for (n, &i) in members.iter().enumerate() {
            for &j in &members[n + 1..] {
                let shared = match (&names[i], &names[j]) {
                    (Some(x), Some(y)) => !x.is_disjoint(y),
                    _ => false,
                };
                if shared
                    && close(i, j, NAME_GAP_MS)
                    && allowed(i, j)
                    && sound(i, j).is_none_or(|s| s >= DIFFERENT_SOUND)
                {
                    links.join(i, j, Reason::Name);
                }
            }
        }
    }

    // By identified recording.
    let mut by_recording: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, song) in songs.iter().enumerate() {
        if let Some(recording) = song.recording.as_deref().filter(|r| !r.is_empty()) {
            by_recording.entry(recording).or_default().push(i);
        }
    }
    for members in by_recording.values().filter(|m| m.len() > 1) {
        for (n, &i) in members.iter().enumerate() {
            for &j in &members[n + 1..] {
                if close(i, j, RECORDING_GAP_MS) && allowed(i, j) {
                    links.join(i, j, Reason::Recording);
                }
            }
        }
    }

    // By sound.
    let places: HashMap<i64, usize> = songs.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
    for (a, b) in &sounds.pairs {
        if let (Some(&i), Some(&j)) = (places.get(a), places.get(b)) {
            if allowed(i, j) {
                links.join(i, j, Reason::Sound);
            }
        }
    }

    let mut groups: Vec<Group> = links
        .groups()
        .into_iter()
        .map(|(mut members, reasons)| {
            members.sort_by(|&a, &b| keep_score(&songs[b]).total_cmp(&keep_score(&songs[a])));
            let mut reasons: Vec<Reason> = reasons.into_iter().collect();
            reasons.sort();
            Group {
                songs: members.iter().map(|&i| songs[i].id).collect(),
                reasons,
            }
        })
        .collect();
    groups.sort_by(|a, b| {
        b.songs
            .len()
            .cmp(&a.songs.len())
            .then(a.songs.cmp(&b.songs))
    });
    groups
}

/// Formats that keep every bit of the original.
fn lossless(codec: Option<&str>) -> bool {
    codec.is_some_and(|c| {
        matches!(
            c.to_ascii_lowercase().as_str(),
            "flac" | "wav" | "aiff" | "ape" | "wavpack" | "alac"
        )
    })
}

/// Which copy to keep: lossless first, then the higher bit rate, then the
/// better tagged.
fn keep_score(song: &DuplicateCandidate) -> f64 {
    let kbps = match song.duration_ms {
        Some(ms) if ms > 0 => song.size as f64 * 8.0 / ms as f64,
        _ => 0.0,
    };
    let tagged = [song.album.is_some(), song.year.is_some(), song.has_art]
        .iter()
        .filter(|&&t| t)
        .count();
    let lossless = if lossless(song.codec.as_deref()) {
        1.0
    } else {
        0.0
    };
    // Bit rates stay well under 10,000 kbps, so each part outranks the next.
    lossless * 1e9 + kbps.min(9_999.0) * 1e3 + tagged as f64
}

/// Which songs are linked, and why (union-find).
struct Links {
    parent: Vec<usize>,
    reasons: HashMap<usize, HashSet<Reason>>,
}

impl Links {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            reasons: HashMap::new(),
        }
    }

    fn root(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            self.parent[i] = self.parent[self.parent[i]];
            i = self.parent[i];
        }
        i
    }

    fn join(&mut self, a: usize, b: usize, reason: Reason) {
        let (ra, rb) = (self.root(a), self.root(b));
        if ra != rb {
            self.parent[rb] = ra;
            let moved = self.reasons.remove(&rb).unwrap_or_default();
            self.reasons.entry(ra).or_default().extend(moved);
        }
        self.reasons.entry(ra).or_default().insert(reason);
    }

    fn groups(mut self) -> Vec<(Vec<usize>, HashSet<Reason>)> {
        let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..self.parent.len() {
            let root = self.root(i);
            members.entry(root).or_default().push(i);
        }
        members
            .into_iter()
            .filter(|(_, m)| m.len() > 1)
            .map(|(root, m)| (m, self.reasons.remove(&root).unwrap_or_default()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: i64, title: &str, artist: &str, ms: i64) -> DuplicateCandidate {
        DuplicateCandidate {
            id,
            path: format!("/m/{id}.mp3"),
            title: title.into(),
            artist: Some(artist.into()),
            duration_ms: Some(ms),
            size: 5_000_000,
            codec: Some("mpeg".into()),
            ..Default::default()
        }
    }

    fn print(values: &[u32]) -> Option<Vec<u8>> {
        Some(values.iter().flat_map(|v| v.to_le_bytes()).collect())
    }

    /// `find`, with the sound pairs worked out afresh.
    fn find_all(
        songs: &[DuplicateCandidate],
        dismissed: &HashSet<(i64, i64)>,
        similar: impl Fn(&[u32], &[u32]) -> f32 + Sync,
    ) -> Vec<Group> {
        let mut sounds = SoundPairs::default();
        sounds.update(songs, 2, |a, b| similar(a, b) >= SAME_SOUND);
        find(songs, dismissed, &sounds, similar)
    }

    #[test]
    fn only_songs_whose_sound_changed_are_compared_again() {
        let with = |id: i64, ms: i64, first: u32| {
            let mut s = song(id, &format!("T{id}"), "A", ms);
            s.print = print(&[first, 1]);
            s
        };
        let mut songs = vec![
            with(1, 200_000, 7),
            with(2, 201_000, 7),
            with(3, 202_000, 9),
            with(4, 260_000, 7),
        ];
        let compared = AtomicUsize::new(0);
        let same = |a: &[u32], b: &[u32]| {
            compared.fetch_add(1, Ordering::Relaxed);
            a[0] == b[0]
        };
        let mut sounds = SoundPairs::default();
        sounds.update(&songs, 3, same);
        assert_eq!(sounds.pairs, HashSet::from([(1, 2)]));
        assert_eq!(compared.swap(0, Ordering::Relaxed), 3);
        // New tags only: nothing to compare.
        songs[0].title = "Renamed".into();
        sounds.update(&songs, 3, same);
        assert_eq!(compared.swap(0, Ordering::Relaxed), 0);
        // One song's sound changed, one is gone, one is new.
        songs[2] = with(3, 202_000, 7);
        songs.remove(0);
        songs.push(with(5, 200_500, 7));
        sounds.update(&songs, 3, same);
        assert_eq!(compared.load(Ordering::Relaxed), 3);
        assert_eq!(sounds.pairs, HashSet::from([(2, 3), (2, 5), (3, 5)]));
    }

    /// Prints are "the same" when their first value matches.
    fn same_first(a: &[u32], b: &[u32]) -> f32 {
        if a.first() == b.first() {
            1.0
        } else {
            0.0
        }
    }

    #[test]
    fn finds_copies_by_name_and_keeps_the_best() {
        let mut flac = song(2, "Song (Remastered 2011)", "The Band", 200_500);
        flac.codec = Some("flac".into());
        flac.size = 30_000_000;
        let songs = [
            song(1, "Song", "Band", 200_000),
            flac,
            song(3, "Song (Live)", "Band", 200_000),
            song(4, "Song", "Band", 260_000),
            song(5, "Song", "Someone Else", 200_000),
        ];
        let groups = find_all(&songs, &HashSet::new(), same_first);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].songs, [2, 1], "lossless first");
        assert_eq!(groups[0].reasons, [Reason::Name]);
    }

    #[test]
    fn sound_finds_untagged_copies_and_vetoes_namesakes() {
        let mut a = song(1, "Track 01", "Unknown", 180_000);
        a.print = print(&[7, 1]);
        let mut b = song(2, "Intro", "Someone", 181_000);
        b.print = print(&[7, 2]);
        // Same name, but another recording.
        let mut c = song(3, "Track 01", "Unknown", 180_500);
        c.print = print(&[9, 1]);
        let groups = find_all(&[a, b, c], &HashSet::new(), same_first);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].songs.len(), 2);
        assert!(groups[0].songs.contains(&1) && groups[0].songs.contains(&2));
        assert_eq!(groups[0].reasons, [Reason::Sound]);
    }

    #[test]
    fn versions_of_a_song_are_not_copies() {
        // A single with its instrumental, both also on two albums: the sung
        // ones are copies, the instrumentals are copies, never one of each,
        // however alike they sound.
        let mut songs = Vec::new();
        for (n, base) in [(0, 10), (1, 20), (2, 30)] {
            let mut sung = song(base, "Don't Pray For Me", "Band", 222_000 + n);
            sung.print = print(&[7]);
            let mut bare = song(
                base + 1,
                "Don't Pray For Me (Instrumental)",
                "Band",
                224_000 + n,
            );
            bare.print = print(&[7]);
            songs.extend([sung, bare]);
        }
        let mut groups = find_all(&songs, &HashSet::new(), same_first);
        for group in &mut groups {
            group.songs.sort_unstable();
        }
        groups.sort_by_key(|g| g.songs.clone());
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].songs, [10, 20, 30]);
        assert_eq!(groups[1].songs, [11, 21, 31]);

        assert_eq!(versions("Live Wire"), ["live"]);
        assert_eq!(versions("Live Wire (Live)"), ["live", "live"]);
        assert_eq!(versions("Song - A Cappella"), versions("Song (Acapella)"));
        assert!(versions("Deliver Us").is_empty(), "whole words only");
        assert!(versions("Song (Remastered 2011)").is_empty());
    }

    #[test]
    fn identified_recordings_group_and_dismissals_hold() {
        let mut a = song(1, "One", "X", 100_000);
        a.recording = Some("rec".into());
        let mut b = song(2, "Uno", "Y", 103_000);
        b.recording = Some("rec".into());
        let groups = find_all(&[a.clone(), b.clone()], &HashSet::new(), same_first);
        assert_eq!(groups[0].reasons, [Reason::Recording]);

        let dismissed = HashSet::from([(1, 2)]);
        assert!(find_all(&[a, b], &dismissed, same_first).is_empty());
    }
}
