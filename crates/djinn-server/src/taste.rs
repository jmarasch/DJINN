//! Your taste in DJINN GO: how much each song weighs when GO picks music
//! for you (wild play fully, radio a little). What you do counts at four
//! levels, the song, its album, its artist and its genres: a heart, a song
//! played through, an early skip or "play less" on a song also counts
//! toward its album, artist and genres at a smaller share, and a heart on an
//! album, artist or genre reaches every song under it. Older listening
//! counts less. Each level and the total stay within limits. Only the
//! person's own GO listening counts; the party never uses it.

use std::collections::{HashMap, HashSet};

use djinn_store::Store;

use crate::settings;

/// Setting keys (Admin > Smart Play), with their defaults.
pub const STRENGTH: &str = "go_taste_strength";
pub const STRENGTH_DEFAULT: i64 = 100;
pub const SKIPS: &str = "go_taste_skips";
pub const FADE_DAYS: &str = "go_taste_fade_days";
pub const FADE_DAYS_DEFAULT: i64 = 180;
pub const MOST: &str = "go_taste_most";
pub const MOST_DEFAULT: i64 = 8;
pub const LEAST: &str = "go_taste_least";
pub const LEAST_DEFAULT: i64 = 20;
/// How much taste counts in radio, in percent of wild play's.
pub const RADIO: &str = "go_taste_radio";
pub const RADIO_DEFAULT: i64 = 25;

/// How much of someone's taste radio uses: an exponent on the taste's
/// factor, 0 (none) to 1 (as much as wild play).
pub async fn radio_share(store: &Store) -> anyhow::Result<f32> {
    let strength = settings::number(store, RADIO, RADIO_DEFAULT).await?;
    Ok(strength.clamp(0, 100) as f32 / 100.0)
}

/// The settings as Admin > Smart Play shows them.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Shown {
    /// Percent, 0 to 200.
    pub strength: i64,
    pub skips: bool,
    /// 0 never fades.
    pub fade_days: i64,
    /// The most a song can be lifted, times.
    pub most: i64,
    /// The least, as one in this many.
    pub least: i64,
    /// Percent of taste radio uses, 0 to 100.
    pub radio: i64,
}

impl Shown {
    pub async fn load(store: &Store) -> anyhow::Result<Self> {
        Ok(Self {
            strength: settings::number(store, STRENGTH, STRENGTH_DEFAULT).await?,
            skips: settings::flag(store, SKIPS, true).await?,
            fade_days: settings::number(store, FADE_DAYS, FADE_DAYS_DEFAULT).await?,
            most: settings::number(store, MOST, MOST_DEFAULT).await?,
            least: settings::number(store, LEAST, LEAST_DEFAULT).await?,
            radio: settings::number(store, RADIO, RADIO_DEFAULT).await?,
        })
    }

    pub async fn save(&self, store: &Store) -> anyhow::Result<()> {
        store
            .set_setting(STRENGTH, &self.strength.clamp(0, 200).to_string())
            .await?;
        settings::set_flag(store, SKIPS, self.skips).await?;
        store
            .set_setting(FADE_DAYS, &self.fade_days.clamp(0, 3650).to_string())
            .await?;
        store
            .set_setting(MOST, &self.most.clamp(1, 50).to_string())
            .await?;
        store
            .set_setting(LEAST, &self.least.clamp(1, 1000).to_string())
            .await?;
        store
            .set_setting(RADIO, &self.radio.clamp(0, 100).to_string())
            .await?;
        Ok(())
    }
}

/// What a song played through adds to it.
const THROUGH: f32 = 0.07;
/// An early skip (under 30 seconds), about a fifth of "play less".
const EARLY_SKIP: f32 = -0.3;
const PLAY_LESS: f32 = -1.5;
/// A heart on a song, and on an album, artist or genre.
const SONG_HEART: f32 = 0.7;
const HEART: f32 = 0.4;

/// How much of what you do to a song counts toward each level above it.
const ALBUM_SHARE: f32 = 0.2;
const ARTIST_SHARE: f32 = 0.35;
/// Shared among the song's genres; a genre holds thousands of songs.
const GENRE_SHARE: f32 = 0.03;

/// Each level's limits, as (lowest, highest) share of an ordinary song's
/// weight. The artist can go lowest: that's where strong dislikes live.
const SONG_LIMITS: (f32, f32) = (0.2, 3.0);
const ALBUM_LIMITS: (f32, f32) = (0.2, 2.0);
const ARTIST_LIMITS: (f32, f32) = (0.1, 2.0);
const GENRE_LIMITS: (f32, f32) = (0.2, 1.5);

const DAY_MS: f32 = 86_400_000.0;

/// The house's settings for taste.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// 1 is as designed; 0 turns taste off, 2 doubles it.
    pub strength: f32,
    /// Early skips count a little.
    pub skips: bool,
    /// Listening this old counts half; None never fades.
    pub fade_days: Option<f32>,
    /// The total's limits.
    pub most: f32,
    pub least: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            strength: STRENGTH_DEFAULT as f32 / 100.0,
            skips: true,
            fade_days: Some(FADE_DAYS_DEFAULT as f32),
            most: MOST_DEFAULT as f32,
            least: 1.0 / LEAST_DEFAULT as f32,
        }
    }
}

impl Settings {
    pub async fn load(store: &Store) -> anyhow::Result<Self> {
        let strength = settings::number(store, STRENGTH, STRENGTH_DEFAULT).await?;
        let fade = settings::number(store, FADE_DAYS, FADE_DAYS_DEFAULT).await?;
        let most = settings::number(store, MOST, MOST_DEFAULT).await?;
        let least = settings::number(store, LEAST, LEAST_DEFAULT).await?;
        Ok(Self {
            strength: strength.clamp(0, 200) as f32 / 100.0,
            skips: settings::flag(store, SKIPS, true).await?,
            fade_days: (fade > 0).then_some(fade as f32),
            most: most.clamp(1, 50) as f32,
            least: 1.0 / least.clamp(1, 1000) as f32,
        })
    }
}

/// Something done in GO to one song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Through,
    EarlySkip,
    PlayLess,
}

/// One play, from `go_plays`.
#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub track: i64,
    pub at: i64,
    pub mark: Mark,
}

/// What a song belongs to.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place<'a> {
    pub song: i64,
    pub album: Option<i64>,
    pub artist: Option<i64>,
    /// Its own genre tag's genres and its album's; never what the AI heard.
    pub genres: &'a [String],
}

/// Hearts at each level.
#[derive(Clone, Debug, Default)]
pub struct Hearts {
    pub tracks: HashSet<i64>,
    pub albums: HashSet<i64>,
    pub artists: HashSet<i64>,
    pub genres: HashSet<String>,
}

/// What someone never wants GO to pick for them.
#[derive(Clone, Debug, Default)]
pub struct Blocks {
    pub songs: HashSet<i64>,
    pub artists: HashSet<i64>,
    pub albums: HashSet<i64>,
    /// Normalized names.
    pub genres: HashSet<String>,
}

impl Blocks {
    pub fn from_list(list: &[djinn_store::Block]) -> Self {
        let mut blocks = Self::default();
        for block in list {
            match block.kind {
                djinn_store::BlockKind::Artist => {
                    blocks.artists.extend(block.reference.parse::<i64>().ok());
                }
                djinn_store::BlockKind::Album => {
                    blocks.albums.extend(block.reference.parse::<i64>().ok());
                }
                djinn_store::BlockKind::Genre => {
                    blocks.genres.insert(block.reference.clone());
                }
                djinn_store::BlockKind::Track => {
                    blocks.songs.extend(block.reference.parse::<i64>().ok());
                }
            }
        }
        blocks
    }

    pub fn is_empty(&self) -> bool {
        self.songs.is_empty()
            && self.artists.is_empty()
            && self.albums.is_empty()
            && self.genres.is_empty()
    }

    /// True if GO must never pick this song for them.
    pub fn covers(&self, place: &Place) -> bool {
        self.songs.contains(&place.song)
            || place.artist.is_some_and(|a| self.artists.contains(&a))
            || place.album.is_some_and(|a| self.albums.contains(&a))
            || place.genres.iter().any(|g| self.genres.contains(g))
    }
}

/// Someone's taste, worked out once per draw.
#[derive(Debug, Default)]
pub struct Taste {
    song: HashMap<i64, f32>,
    album: HashMap<i64, f32>,
    artist: HashMap<i64, f32>,
    genre: HashMap<String, f32>,
    settings: Option<Settings>,
    pub blocks: Blocks,
}

impl Taste {
    /// `place` says where each song that was played belongs.
    pub fn build<'a>(
        events: &[Event],
        hearts: &Hearts,
        place: impl Fn(i64) -> Place<'a>,
        now: i64,
        settings: Settings,
    ) -> Self {
        let mut taste = Self {
            settings: Some(settings),
            ..Self::default()
        };
        for event in events {
            let value = match event.mark {
                Mark::Through => THROUGH,
                Mark::EarlySkip if settings.skips => EARLY_SKIP,
                Mark::EarlySkip => continue,
                Mark::PlayLess => PLAY_LESS,
            };
            let age_days = (now - event.at).max(0) as f32 / DAY_MS;
            let fade = settings
                .fade_days
                .map_or(1.0, |half| 0.5f32.powf(age_days / half));
            taste.add_song(event.track, value * fade, &place(event.track));
        }
        for &track in &hearts.tracks {
            taste.add_song(track, SONG_HEART, &place(track));
        }
        for &album in &hearts.albums {
            *taste.album.entry(album).or_default() += HEART;
        }
        for &artist in &hearts.artists {
            *taste.artist.entry(artist).or_default() += HEART;
        }
        for genre in &hearts.genres {
            *taste.genre.entry(genre.clone()).or_default() += HEART;
        }
        taste
    }

    /// What's done to a song counts for it and, at a smaller share, for
    /// its album, artist and genres.
    fn add_song(&mut self, track: i64, value: f32, place: &Place) {
        *self.song.entry(track).or_default() += value;
        if let Some(album) = place.album {
            *self.album.entry(album).or_default() += value * ALBUM_SHARE;
        }
        if let Some(artist) = place.artist {
            *self.artist.entry(artist).or_default() += value * ARTIST_SHARE;
        }
        let genres = place.genres.len().max(1) as f32;
        for genre in place.genres {
            *self.genre.entry(genre.clone()).or_default() += value * GENRE_SHARE / genres;
        }
    }

    /// True if GO must never pick this song for them. Leave such songs out
    /// of a draw altogether rather than weighing them 0.
    pub fn blocked(&self, place: &Place) -> bool {
        self.blocks.covers(place)
    }

    /// How much a song weighs: 1 for an ordinary one, more for what you
    /// like, less for what you don't, within the limits.
    pub fn factor(&self, track: i64, place: &Place) -> f32 {
        let Some(settings) = self.settings else {
            return 1.0;
        };
        let strength = settings.strength;
        let level = |score: Option<&f32>, (low, high): (f32, f32)| {
            (strength * score.copied().unwrap_or(0.0))
                .exp()
                .clamp(low, high)
        };
        let mut total = level(self.song.get(&track), SONG_LIMITS);
        if let Some(album) = place.album {
            total *= level(self.album.get(&album), ALBUM_LIMITS);
        }
        if let Some(artist) = place.artist {
            total *= level(self.artist.get(&artist), ARTIST_LIMITS);
        }
        if !place.genres.is_empty() {
            // The genres together count as one level: their average.
            let logs: f32 = place
                .genres
                .iter()
                .map(|g| level(self.genre.get(g), GENRE_LIMITS).ln())
                .sum();
            total *= (logs / place.genres.len() as f32).exp();
        }
        total.clamp(settings.least, settings.most)
    }
}

/// Where every playable song belongs, for weighing a whole library.
pub struct Library {
    pub songs: Vec<(i64, Option<i64>, Option<i64>)>,
    genres: std::sync::Arc<HashMap<i64, Vec<String>>>,
    at: HashMap<i64, usize>,
}

impl Library {
    pub async fn load(state: &crate::state::AppState) -> anyhow::Result<Self> {
        let songs = state.store.library_song_places().await?;
        let at = songs
            .iter()
            .enumerate()
            .map(|(i, &(id, _, _))| (id, i))
            .collect();
        Ok(Self {
            songs,
            genres: crate::smart::taste_genres(state),
            at,
        })
    }

    pub fn place(&self, track: i64) -> Place<'_> {
        let (album, artist) = self
            .at
            .get(&track)
            .map_or((None, None), |&i| (self.songs[i].1, self.songs[i].2));
        Place {
            song: track,
            album,
            artist,
            genres: self.genres.get(&track).map_or(&[], Vec::as_slice),
        }
    }

    pub fn artist(&self, track: i64) -> Option<i64> {
        self.at.get(&track).and_then(|&i| self.songs[i].2)
    }
}

/// Someone's taste from their GO listening and hearts.
pub async fn load(
    state: &crate::state::AppState,
    user_id: i64,
    library: &Library,
) -> anyhow::Result<Taste> {
    let settings = Settings::load(&state.store).await?;
    let events: Vec<Event> = state
        .store
        .go_taste_plays(user_id)
        .await?
        .into_iter()
        .map(|(track, at, skipped, less)| Event {
            track,
            at,
            mark: if less {
                Mark::PlayLess
            } else if skipped {
                Mark::EarlySkip
            } else {
                Mark::Through
            },
        })
        .collect();
    let liked = state.store.liked_ids(user_id).await?;
    let hearts = Hearts {
        tracks: liked.tracks.into_iter().collect(),
        albums: liked.albums.into_iter().collect(),
        artists: liked.artists.into_iter().collect(),
        genres: state
            .store
            .liked_genres(user_id)
            .await?
            .into_iter()
            .map(|g| g.genre)
            .collect(),
    };
    let mut taste = Taste::build(
        &events,
        &hearts,
        |t| library.place(t),
        djinn_store::now_ms(),
        settings,
    );
    taste.blocks = Blocks::from_list(&state.store.blocks(user_id).await?);
    Ok(taste)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000 * 86_400_000;

    fn event(track: i64, mark: Mark) -> Event {
        Event {
            track,
            at: NOW,
            mark,
        }
    }

    /// Songs 1 to 500 by artist 1 on album 1 (pop); 501 and up by artist
    /// 2 on album 2 (rock).
    fn place(track: i64) -> Place<'static> {
        static POP: std::sync::LazyLock<Vec<String>> =
            std::sync::LazyLock::new(|| vec!["pop".to_owned()]);
        static ROCK: std::sync::LazyLock<Vec<String>> =
            std::sync::LazyLock::new(|| vec!["rock".to_owned()]);
        if track <= 500 {
            Place {
                song: track,
                album: Some(1),
                artist: Some(1),
                genres: &POP,
            }
        } else {
            Place {
                song: track,
                album: Some(2),
                artist: Some(2),
                genres: &ROCK,
            }
        }
    }

    fn build(events: &[Event], hearts: &Hearts) -> Taste {
        Taste::build(events, hearts, place, NOW, Settings::default())
    }

    #[test]
    fn nothing_done_weighs_one() {
        let taste = build(&[], &Hearts::default());
        assert_eq!(taste.factor(7, &place(7)), 1.0);
        assert_eq!(Taste::default().factor(7, &place(7)), 1.0);
    }

    #[test]
    fn twenty_early_skips_push_the_whole_artist_down() {
        let skips: Vec<Event> = (1..=20).map(|t| event(t, Mark::EarlySkip)).collect();
        let taste = build(&skips, &Hearts::default());
        // A song of theirs never played is near a tenth.
        let other = taste.factor(300, &place(300));
        assert!(other < 0.15, "{other}");
        // Someone else's is untouched.
        assert_eq!(taste.factor(600, &place(600)), 1.0);
    }

    #[test]
    fn a_single_skip_barely_matters() {
        let taste = build(&[event(1, Mark::EarlySkip)], &Hearts::default());
        let other = taste.factor(300, &place(300));
        assert!(other > 0.8, "{other}");
    }

    #[test]
    fn play_less_counts_about_five_skips() {
        let less = build(&[event(1, Mark::PlayLess)], &Hearts::default());
        let skips: Vec<Event> = (0..5).map(|_| event(1, Mark::EarlySkip)).collect();
        let skipped = build(&skips, &Hearts::default());
        let (a, b) = (
            less.factor(300, &place(300)),
            skipped.factor(300, &place(300)),
        );
        assert!((a - b).abs() < 0.01, "{a} {b}");
    }

    #[test]
    fn skips_can_be_left_out() {
        let settings = Settings {
            skips: false,
            ..Settings::default()
        };
        let taste = Taste::build(
            &[event(1, Mark::EarlySkip)],
            &Hearts::default(),
            place,
            NOW,
            settings,
        );
        assert_eq!(taste.factor(1, &place(1)), 1.0);
    }

    #[test]
    fn hearts_lift_and_reach_down_the_chain() {
        let hearts = Hearts {
            tracks: [600].into(),
            artists: [1].into(),
            genres: ["rock".to_owned()].into(),
            ..Hearts::default()
        };
        let taste = build(&[], &hearts);
        assert!((taste.factor(300, &place(300)) - 0.4f32.exp()).abs() < 0.01);
        assert!(
            taste.factor(600, &place(600)) > 2.5,
            "song, album, artist and genre"
        );
        assert!(
            taste.factor(700, &place(700)) > 1.4,
            "the genre's heart reaches it"
        );
    }

    #[test]
    fn listening_through_lifts_a_little_and_stays_within_limits() {
        let plays: Vec<Event> = (0..10).map(|_| event(600, Mark::Through)).collect();
        let taste = build(&plays, &Hearts::default());
        // The song itself, against another of the same album.
        let song = taste.factor(600, &place(600)) / taste.factor(601, &place(601));
        assert!((1.8..2.2).contains(&song), "{song}");
        let lots: Vec<Event> = (0..1000).map(|_| event(600, Mark::Through)).collect();
        let taste = build(&lots, &Hearts::default());
        assert!(taste.factor(600, &place(600)) <= 8.0);
        assert!(taste.factor(601, &place(601)) <= 2.0 * 2.0 * 1.5 + 1e-3);
    }

    #[test]
    fn the_total_has_a_floor() {
        let less: Vec<Event> = (0..100).map(|_| event(1, Mark::PlayLess)).collect();
        let taste = build(&less, &Hearts::default());
        assert!((taste.factor(1, &place(1)) - 0.05).abs() < 1e-6);
    }

    #[test]
    fn old_listening_fades() {
        let old = Event {
            at: NOW - 180 * 86_400_000,
            ..event(1, Mark::PlayLess)
        };
        let fresh = build(&[event(1, Mark::PlayLess)], &Hearts::default());
        let faded = build(&[old], &Hearts::default());
        let (f, o) = (fresh.factor(1, &place(1)), faded.factor(1, &place(1)));
        assert!(o > f, "{o} {f}");
        // Half as much: the score halves, so the factor is the square root.
        assert!((o - f.sqrt()).abs() < 0.02, "{o} {f}");
    }

    #[test]
    fn blocks_cover_artists_albums_and_genres() {
        let mut taste = build(&[], &Hearts::default());
        assert!(!taste.blocked(&place(1)));
        taste.blocks.genres.insert("rock".to_owned());
        assert!(taste.blocked(&place(600)));
        assert!(!taste.blocked(&place(1)));
        taste.blocks = Blocks {
            artists: [1].into(),
            ..Blocks::default()
        };
        assert!(taste.blocked(&place(300)));
        let list = [djinn_store::Block {
            kind: djinn_store::BlockKind::Album,
            reference: "2".to_owned(),
            name: "B".to_owned(),
            at: 0,
        }];
        assert!(Blocks::from_list(&list).covers(&place(700)));
        let list = [djinn_store::Block {
            kind: djinn_store::BlockKind::Track,
            reference: "7".to_owned(),
            name: "A Song".to_owned(),
            at: 0,
        }];
        let blocks = Blocks::from_list(&list);
        assert!(blocks.covers(&place(7)));
        assert!(!blocks.covers(&place(8)));
    }

    #[test]
    fn strength_zero_turns_it_off() {
        let settings = Settings {
            strength: 0.0,
            ..Settings::default()
        };
        let taste = Taste::build(
            &[event(1, Mark::PlayLess)],
            &Hearts::default(),
            place,
            NOW,
            settings,
        );
        assert_eq!(taste.factor(1, &place(1)), 1.0);
    }
}
