//! Radio and learning from the party: what radio draws from (the
//! [`Mixer`], in `smart.rs`, which knows how songs sound), how much each
//! song weighs after what parties did with it, and weighted draws.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use djinn_store::SongHistory;
use rand::{Rng, RngExt};
use serde::{Deserialize, Serialize};

/// Where a radio starts from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RadioSeed {
    Track { id: i64 },
    Artist { id: i64 },
    Genre { name: String },
}

/// The radio playing, as saved in settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Radio {
    pub seed: RadioSeed,
    /// What it's named after ("Taped Up Heart", "KREAM", "house").
    pub name: String,
    /// Unix ms; only what played since counts as this radio's session.
    pub started_at: i64,
}

/// Picks the songs radio draws from.
pub trait Mixer: Send + Sync {
    /// Songs for `seed`, best first, with weights. `played` and `skipped`
    /// are this radio's songs so far, newest first.
    fn radio(&self, seed: &RadioSeed, played: &[i64], skipped: &[i64]) -> Vec<(i64, f32)>;

    /// Each song's artists and genres, for learning beyond the song.
    fn links(&self) -> Arc<SongLinks> {
        Arc::default()
    }
}

/// Which songs are copies of one another, so the auto mix treats a copy
/// of a song that played recently as played too.
pub trait Copies: Send + Sync {
    /// The other copies of a song (none if it has none or nobody knows).
    fn copies_of(&self, id: i64) -> Vec<i64>;
}

/// How much a song weighs in wild play and radio after what parties did
/// with it: requested songs more (up to 5x), often skipped ones less (down
/// to 0.15x). Songs with no history weigh 1.
pub fn party_weight(requests: i64, finished: i64, skipped: i64) -> f32 {
    let asked = 1.0 + 0.4 * requests.clamp(0, 10) as f32;
    let finished = finished.max(0) as f32;
    let kept = (finished + 2.0) / (finished + 2.0 + 1.5 * skipped.max(0) as f32);
    (asked * kept).clamp(0.15, 5.0)
}

/// Which artists and genres each song has, so what a party did with one
/// song carries over to others by the same artists or in the same genres.
#[derive(Debug, Default)]
pub struct SongLinks {
    pub artists: HashMap<i64, Vec<i64>>,
    /// Normalized genre names.
    pub genres: HashMap<i64, Vec<String>>,
    /// How hyped each analyzed song is, -1 (calm) to 1 (hyped).
    pub energy: HashMap<i64, f32>,
}

/// How far the mood dial moves the odds at full strength: a song whose
/// energy matches a dial turned all the way weighs `e^MOOD_REACH` times
/// as much as an average one, the opposite kind as little.
const MOOD_REACH: f32 = 2.0;

/// A song's weight for the mood (-1 chill to 1 hype) at `strength` (0 to
/// 1): songs that fit it more, ones that don't less. Songs not analyzed
/// (no energy) weigh 1.
pub fn mood_weight(energy: Option<f32>, mood: f32, strength: f32) -> f32 {
    let Some(energy) = energy else { return 1.0 };
    (MOOD_REACH * strength.clamp(0.0, 1.0) * mood.clamp(-1.0, 1.0) * energy.clamp(-1.0, 1.0)).exp()
}

/// What parties of one style liked: a factor per song, artist and genre
/// (above 1 favored, below 1 avoided). Artists and genres pool their
/// songs' history and count for less than a song's own.
#[derive(Debug, Default)]
pub struct Learned {
    pub songs: HashMap<i64, f32>,
    pub artists: HashMap<i64, f32>,
    pub genres: HashMap<String, f32>,
}

/// How much an artist's pooled history counts, as a power of its weight.
const ARTIST_SHARE: f32 = 0.5;
/// The same for a genre, which pools far more songs.
const GENRE_SHARE: f32 = 0.25;

impl Learned {
    pub fn new(history: &[SongHistory], links: &SongLinks) -> Self {
        let mut artists: HashMap<i64, (i64, i64, i64)> = HashMap::new();
        let mut genres: HashMap<&str, (i64, i64, i64)> = HashMap::new();
        let add = |sum: &mut (i64, i64, i64), h: &SongHistory| {
            sum.0 += h.requests;
            sum.1 += h.finished;
            sum.2 += h.skipped;
        };
        for h in history {
            for artist in links.artists.get(&h.track_id).into_iter().flatten() {
                add(artists.entry(*artist).or_default(), h);
            }
            for genre in links.genres.get(&h.track_id).into_iter().flatten() {
                add(genres.entry(genre.as_str()).or_default(), h);
            }
        }
        let pooled = |(r, f, s): (i64, i64, i64), share: f32| party_weight(r, f, s).powf(share);
        Self {
            songs: history
                .iter()
                .map(|h| (h.track_id, party_weight(h.requests, h.finished, h.skipped)))
                .collect(),
            artists: artists
                .into_iter()
                .map(|(id, sum)| (id, pooled(sum, ARTIST_SHARE)))
                .collect(),
            genres: genres
                .into_iter()
                .map(|(name, sum)| (name.to_owned(), pooled(sum, GENRE_SHARE)))
                .collect(),
        }
    }

    /// A song's weight: its own factor times its artists' and genres'
    /// (each averaged when it has several), at `strength` (0 ignores the
    /// party, 1 is full effect).
    pub fn weight(&self, id: i64, links: &SongLinks, strength: f32) -> f32 {
        let song = self.songs.get(&id).copied().unwrap_or(1.0);
        let artists = mean_of(links.artists.get(&id), |a| self.artists.get(a));
        let genres = mean_of(links.genres.get(&id), |g| self.genres.get(g));
        (song * artists * genres)
            .clamp(0.1, 8.0)
            .powf(strength.clamp(0.0, 1.0))
    }

    /// Every song's weight that isn't 1, for the weighted draws.
    pub fn weights(&self, links: &SongLinks, strength: f32) -> HashMap<i64, f32> {
        let ids: HashSet<i64> = self
            .songs
            .keys()
            .chain(links.artists.keys())
            .chain(links.genres.keys())
            .copied()
            .collect();
        ids.into_iter()
            .map(|id| (id, self.weight(id, links, strength)))
            .filter(|(_, w)| (w - 1.0).abs() > 1e-3)
            .collect()
    }
}

/// Geometric mean of the factors `factor` finds for `keys` (1 for none).
fn mean_of<'a, K>(keys: Option<&Vec<K>>, factor: impl Fn(&K) -> Option<&'a f32>) -> f32 {
    let logs: Vec<f32> = keys
        .into_iter()
        .flatten()
        .map(|k| factor(k).copied().unwrap_or(1.0).ln())
        .collect();
    if logs.is_empty() {
        1.0
    } else {
        (logs.iter().sum::<f32>() / logs.len() as f32).exp()
    }
}

/// Draws one song from `pool` (id, weight) by weight, leaving out
/// `recent` unless nothing else is left.
pub fn weighted_draw(
    pool: &[(i64, f32)],
    recent: &HashSet<i64>,
    party: &HashMap<i64, f32>,
    rng: &mut impl Rng,
) -> Option<i64> {
    let weigh = |id: i64, w: f32| w.max(0.0) * party.get(&id).copied().unwrap_or(1.0);
    let fresh: Vec<(i64, f32)> = pool
        .iter()
        .filter(|(id, _)| !recent.contains(id))
        .map(|&(id, w)| (id, weigh(id, w)))
        .collect();
    let choices = if fresh.iter().any(|(_, w)| *w > 0.0) {
        fresh
    } else {
        pool.iter()
            .map(|&(id, w)| (id, weigh(id, w).max(1e-6)))
            .collect()
    };
    let total: f32 = choices.iter().map(|(_, w)| w).sum();
    if choices.is_empty() || total <= 0.0 {
        return None;
    }
    let mut at = rng.random::<f32>() * total;
    for &(id, w) in &choices {
        if at < w {
            return Some(id);
        }
        at -= w;
    }
    choices.last().map(|(id, _)| *id)
}

/// An artist heard within this many songs is left out while anyone else
/// is left, so no artist plays twice in a row or nearly.
pub const ARTIST_GAP: usize = 4;
/// How many of the latest songs count toward an artist's repeats.
pub const ARTIST_MEMORY: usize = 40;
/// Each of an artist's songs among the latest leaves their next one this
/// share of its weight, so an artist with hundreds of songs near a sound
/// can't fill an evening (refills count what's lined up and what played).
pub const ARTIST_REPEAT: f32 = 0.6;

/// The artists a radio started from, and how many other songs come
/// between theirs (5 for the usual radio: one song in six).
#[derive(Clone, Debug, Default)]
pub struct Favored {
    pub artists: HashSet<i64>,
    pub gap: usize,
}

/// How many songs come between a radio's own artist's, for the usual radio.
pub const FAVORED_GAP: usize = 5;

impl Favored {
    pub fn new(artists: impl IntoIterator<Item = i64>, gap: usize) -> Self {
        Self {
            artists: artists.into_iter().collect(),
            gap,
        }
    }
}

/// How much each artist's songs keep of their weight after the songs
/// heard and lined up lately.
pub struct ArtistSpread {
    /// How many songs back each artist was last heard (0 the latest).
    last: HashMap<i64, usize>,
    seen: HashMap<i64, i32>,
    /// Artists a radio started from: their own gap, and no thinning.
    favored: Favored,
}

impl ArtistSpread {
    /// `recent` is the latest songs' artists, newest first.
    pub fn new(recent: impl IntoIterator<Item = Option<i64>>, favored: Favored) -> Self {
        let mut last = HashMap::new();
        let mut seen: HashMap<i64, i32> = HashMap::new();
        let memory = ARTIST_MEMORY.max(favored.gap);
        for (at, artist) in recent.into_iter().take(memory).enumerate() {
            let Some(artist) = artist else { continue };
            last.entry(artist).or_insert(at);
            if at < ARTIST_MEMORY {
                *seen.entry(artist).or_default() += 1;
            }
        }
        Self {
            last,
            seen,
            favored,
        }
    }

    /// The share of its weight a song by `artist` keeps: none while the
    /// artist was just heard.
    pub fn factor(&self, artist: Option<i64>) -> f32 {
        let Some(artist) = artist else { return 1.0 };
        let favored = self.favored.artists.contains(&artist);
        let gap = if favored {
            self.favored.gap
        } else {
            ARTIST_GAP
        };
        if self.last.get(&artist).is_some_and(|&at| at < gap) {
            return 0.0;
        }
        if favored {
            return 1.0;
        }
        ARTIST_REPEAT.powi(self.seen.get(&artist).copied().unwrap_or(0))
    }
}

/// Draws `count` songs from `pool` (id, weight) one after another by
/// weight, spreading artists out: after `recent` (the latest songs'
/// artists, newest first) and each song drawn. When only just-heard
/// artists are left, they come anyway, so a small pool never stalls.
pub fn draw_spread(
    pool: &[(i64, f32)],
    artist_of: impl Fn(i64) -> Option<i64>,
    recent: &[Option<i64>],
    favored: &Favored,
    count: usize,
    rng: &mut impl Rng,
) -> Vec<i64> {
    let artists: Vec<Option<i64>> = pool.iter().map(|&(id, _)| artist_of(id)).collect();
    let mut taken = vec![false; pool.len()];
    let mut drawn: Vec<usize> = Vec::new();
    while drawn.len() < count.min(pool.len()) {
        let latest = drawn
            .iter()
            .rev()
            .map(|&i| artists[i])
            .chain(recent.iter().copied());
        let spread = ArtistSpread::new(latest, favored.clone());
        let weigh = |spread_on: bool| -> Vec<f32> {
            pool.iter()
                .enumerate()
                .map(|(i, &(_, w))| {
                    if taken[i] {
                        0.0
                    } else if spread_on {
                        w.max(0.0) * spread.factor(artists[i])
                    } else {
                        w.max(1e-6)
                    }
                })
                .collect()
        };
        let mut weights = weigh(true);
        if !weights.iter().any(|w| *w > 0.0) {
            weights = weigh(false);
        }
        let total: f32 = weights.iter().sum();
        if total <= 0.0 {
            break;
        }
        let mut at = rng.random::<f32>() * total;
        let mut pick = None;
        for (i, &w) in weights.iter().enumerate() {
            if w <= 0.0 {
                continue;
            }
            pick = Some(i);
            if at < w {
                break;
            }
            at -= w;
        }
        let Some(i) = pick else { break };
        taken[i] = true;
        drawn.push(i);
    }
    drawn.into_iter().map(|i| pool[i].0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::StdRng;
    use rand::SeedableRng;

    #[test]
    fn party_weights() {
        assert!((party_weight(0, 0, 0) - 1.0).abs() < 1e-6, "no history");
        assert!(party_weight(3, 0, 0) > 2.0, "requested");
        assert!(party_weight(0, 0, 4) < 0.3, "skipped a lot");
        assert!(
            party_weight(0, 20, 2) > 0.8,
            "a skip or two among many full plays hardly matters"
        );
        assert!((party_weight(100, 0, 0) - 5.0).abs() < 1e-6, "capped");
        assert!((party_weight(0, 0, 1000) - 0.15).abs() < 1e-6, "floored");
    }

    #[test]
    fn draws_by_weight_and_skips_recent() {
        let mut rng = StdRng::seed_from_u64(7);
        let pool = [(1, 1.0), (2, 1.0), (3, 1.0)];
        let party: HashMap<i64, f32> = [(1, 5.0), (2, 0.15)].into_iter().collect();
        let mut counts = HashMap::new();
        for _ in 0..2000 {
            let id = weighted_draw(&pool, &HashSet::new(), &party, &mut rng).unwrap();
            *counts.entry(id).or_insert(0) += 1;
        }
        assert!(counts[&1] > counts[&3] * 3, "requested songs come up more");
        assert!(counts[&3] > counts.get(&2).copied().unwrap_or(0) * 3);

        let recent: HashSet<i64> = [1, 3].into_iter().collect();
        assert_eq!(
            weighted_draw(&pool, &recent, &party, &mut rng),
            Some(2),
            "only 2 is left"
        );
        let all: HashSet<i64> = [1, 2, 3].into_iter().collect();
        assert!(
            weighted_draw(&pool, &all, &party, &mut rng).is_some(),
            "a small pool never stalls"
        );
        assert_eq!(weighted_draw(&[], &all, &party, &mut rng), None);
    }

    #[test]
    fn artists_are_spread_out_and_thinned_across_refills() {
        let mut rng = StdRng::seed_from_u64(3);
        // Artist 1 has 50 songs, ten others one each, all equally liked.
        let pool: Vec<(i64, f32)> = (0..60).map(|id| (id, 1.0)).collect();
        let artist_of = |id: i64| Some(if id < 50 { 1 } else { id });
        for _ in 0..50 {
            let drawn = draw_spread(&pool, artist_of, &[], &Favored::default(), 10, &mut rng);
            assert_eq!(drawn.len(), 10);
            let unique: HashSet<i64> = drawn.iter().copied().collect();
            assert_eq!(unique.len(), 10, "each song once");
            for pair in drawn.windows(ARTIST_GAP + 1) {
                let big = pair.iter().filter(|&&id| id < 50).count();
                assert!(big <= 1, "artist 1 twice within the gap: {drawn:?}");
            }
        }
        // A refill after artist 1 just played starts with someone else.
        let recent = [Some(1), Some(55)];
        let drawn = draw_spread(&pool, artist_of, &recent, &Favored::default(), 3, &mut rng);
        assert!(drawn.iter().all(|&id| id >= 50 && id != 55), "{drawn:?}");
    }

    #[test]
    fn a_pool_of_one_artist_still_plays() {
        let mut rng = StdRng::seed_from_u64(5);
        let pool: Vec<(i64, f32)> = (0..8).map(|id| (id, 1.0)).collect();
        let drawn = draw_spread(
            &pool,
            |_| Some(7),
            &[Some(7)],
            &Favored::default(),
            8,
            &mut rng,
        );
        assert_eq!(drawn.len(), 8);
    }

    #[test]
    fn a_favored_artist_has_its_own_gap_and_no_thinning() {
        let favored = Favored::new([1], 4);
        let recent = [
            Some(2),
            Some(3),
            Some(4),
            Some(5),
            Some(1),
            Some(1),
            Some(1),
        ];
        let spread = ArtistSpread::new(recent, favored.clone());
        assert_eq!(spread.factor(Some(1)), 1.0);
        let wide = ArtistSpread::new(recent, Favored::new([1], 11));
        assert_eq!(
            wide.factor(Some(1)),
            0.0,
            "heard five songs ago, gap eleven"
        );
        let plain = ArtistSpread::new(recent, Favored::default());
        assert!(plain.factor(Some(1)) < 0.25);
        assert_eq!(spread.factor(Some(2)), 0.0, "just heard");
        assert_eq!(spread.factor(None), 1.0);
    }

    fn history(track_id: i64, requests: i64, finished: i64, skipped: i64) -> SongHistory {
        SongHistory {
            track_id,
            requests,
            finished,
            skipped,
        }
    }

    /// Songs 1 and 2 by artist 10 (rock), song 3 by artist 20 (rock, jazz),
    /// song 4 by artist 30 (polka).
    fn links() -> SongLinks {
        SongLinks {
            artists: [(1, vec![10]), (2, vec![10]), (3, vec![20]), (4, vec![30])]
                .into_iter()
                .collect(),
            genres: [
                (1, vec!["rock".to_owned()]),
                (2, vec!["rock".to_owned()]),
                (3, vec!["rock".to_owned(), "jazz".to_owned()]),
                (4, vec!["polka".to_owned()]),
            ]
            .into_iter()
            .collect(),
            energy: HashMap::new(),
        }
    }

    #[test]
    fn mood_favors_songs_that_fit() {
        let hyped = Some(1.0);
        let calm = Some(-1.0);
        assert_eq!(
            mood_weight(hyped, 0.0, 1.0),
            1.0,
            "a centered dial changes nothing"
        );
        assert_eq!(mood_weight(hyped, 1.0, 0.0), 1.0, "nor does zero strength");
        assert_eq!(
            mood_weight(None, 1.0, 1.0),
            1.0,
            "songs not analyzed stay even"
        );
        assert!(mood_weight(hyped, 1.0, 1.0) > 5.0);
        assert!(mood_weight(calm, 1.0, 1.0) < 0.2);
        assert!(
            mood_weight(calm, -1.0, 1.0) > 5.0,
            "chill favors calm songs"
        );
        assert!(mood_weight(hyped, 0.5, 1.0) < mood_weight(hyped, 1.0, 1.0));
        assert!(
            mood_weight(hyped, 5.0, 9.0) <= MOOD_REACH.exp(),
            "out of range is clamped"
        );
    }

    #[test]
    fn learning_reaches_artists_and_genres() {
        let links = links();
        let learned = Learned::new(&[history(1, 4, 4, 0), history(4, 0, 0, 3)], &links);

        let requested = learned.weight(1, &links, 1.0);
        let same_artist = learned.weight(2, &links, 1.0);
        let same_genre = learned.weight(3, &links, 1.0);
        let skipped = learned.weight(4, &links, 1.0);
        assert!(requested > same_artist, "the song itself counts most");
        assert!(same_artist > same_genre, "then its artist");
        assert!(same_genre > 1.0, "then its genre");
        assert!(skipped < 0.5, "skipped polka sinks");
    }

    #[test]
    fn strength_scales_what_was_learned() {
        let links = links();
        let learned = Learned::new(&[history(1, 4, 4, 0)], &links);
        assert!((learned.weight(1, &links, 0.0) - 1.0).abs() < 1e-6, "off");
        assert!(learned.weight(1, &links, 0.5) < learned.weight(1, &links, 1.0));
        assert!(learned.weight(1, &links, 0.5) > 1.0);
    }

    #[test]
    fn weights_cover_songs_never_played() {
        let links = links();
        let learned = Learned::new(&[history(1, 4, 4, 0)], &links);
        let weights = learned.weights(&links, 1.0);
        assert!(weights.contains_key(&2), "same artist, never played");
        assert!(!weights.contains_key(&4), "nothing learned about polka");
        assert!(Learned::default().weights(&links, 1.0).is_empty());
    }
}
