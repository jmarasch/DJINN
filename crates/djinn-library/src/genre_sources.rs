//! Genre sources: asks Discogs, Deezer, Apple, MusicBrainz and Spotify what
//! genres each album has, keeps each answer apart (`genre_answers`), and
//! chooses the genre DJINN shows and plays each song by in the admin's order
//! of sources (`choose`).
//!
//! A song's chosen genre is, in this order: a genre set by hand; the genres
//! of the first source (in the admin's order) that found its album and gave
//! a genre DJINN's genre web knows; the file's own tag when it's a genre the
//! web knows; nothing. Words the web doesn't know are never used. The music
//! files are never written.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use djinn_store::Store;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::genre_web::Web;
use crate::online::{GenreFetch, MusicBrainzGenres};
use crate::{releases, LibraryError};

/// Setting key: the sources in the admin's order, each on or off (JSON).
pub const ORDER: &str = "genre_sources";
/// Setting key: the admin's Discogs personal access token.
pub const DISCOGS_TOKEN: &str = "discogs_token";
/// At most this many genres for one album or song.
const MOST_GENRES: usize = 4;
/// A source that fails this many albums in a row (no network, say) is left
/// until the next run.
const FAILURES_IN_A_ROW: usize = 5;
/// Chosen genres are worked out again after this many new answers, so the
/// library fills in as the lookups go.
const CHOOSE_EVERY: usize = 100;

/// Where genres can come from.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Discogs,
    Deezer,
    Apple,
    Musicbrainz,
    Spotify,
}

impl Source {
    /// The default order.
    pub const ALL: [Source; 5] = [
        Source::Discogs,
        Source::Deezer,
        Source::Apple,
        Source::Musicbrainz,
        Source::Spotify,
    ];

    /// As kept in `genre_answers.source`.
    pub fn key(self) -> &'static str {
        match self {
            Source::Discogs => "discogs",
            Source::Deezer => "deezer",
            Source::Apple => "apple",
            Source::Musicbrainz => "musicbrainz",
            Source::Spotify => "spotify",
        }
    }
}

/// One source in the admin's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSetting {
    pub source: Source,
    pub on: bool,
}

/// The admin's list from the setting's text: every source once, in the
/// order given, any missing ones added at the end switched on.
pub fn parse_order(text: Option<&str>) -> Vec<SourceSetting> {
    let given: Vec<SourceSetting> = text
        .and_then(|t| serde_json::from_str::<Vec<serde_json::Value>>(t).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| serde_json::from_value::<SourceSetting>(v).ok())
        .collect();
    let mut out: Vec<SourceSetting> = Vec::new();
    for s in given {
        if !out.iter().any(|o| o.source == s.source) {
            out.push(s);
        }
    }
    for source in Source::ALL {
        if !out.iter().any(|o| o.source == source) {
            out.push(SourceSetting { source, on: true });
        }
    }
    out
}

/// The admin's list as saved.
pub async fn order(store: &Store) -> Result<Vec<SourceSetting>, LibraryError> {
    Ok(parse_order(store.get_setting(ORDER).await?.as_deref()))
}

/// The genre web's names for `words` (as a source gave them), the most
/// specific ones only (a genre whose kind is also there is left out), at
/// most `MOST_GENRES`; and the words the web doesn't know.
pub fn known_genres(web: &Web, words: &[String]) -> (Vec<String>, Vec<String>) {
    let mut found: Vec<usize> = Vec::new();
    let mut unknown = Vec::new();
    for word in words {
        let hits = web.find_all(word);
        if hits.is_empty() && !web.ignores(word) {
            unknown.push(word.clone());
        }
        for hit in hits {
            if !found.contains(&hit) {
                found.push(hit);
            }
        }
    }
    let genres = web.genres();
    let above = |child: usize, ancestor: usize| {
        let mut at = genres[child].parent;
        while let Some(p) = at {
            if p == ancestor {
                return true;
            }
            at = genres[p].parent;
        }
        false
    };
    let names = found
        .iter()
        .filter(|&&g| !found.iter().any(|&other| other != g && above(other, g)))
        .take(MOST_GENRES)
        .map(|&g| genres[g].name.clone())
        .collect();
    (names, unknown)
}

/// A genre set by hand, word by word: names the web knows become its
/// genres ("goth" is Gothic rock), words the admin left out are dropped, and
/// anything else stays as typed until the admin gives it a genre.
pub fn hand_genres(web: &Web, text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for check in check_genres(web, text) {
        let names = match check.genre {
            Some(genre) => genre.split(", ").map(str::to_owned).collect(),
            None if check.left_out => Vec::new(),
            None => vec![check.word],
        };
        for name in names {
            if !out.iter().any(|o| o.eq_ignore_ascii_case(&name)) {
                out.push(name);
            }
        }
    }
    out
}

/// One word of a genre typed by hand, as the genre web sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GenreCheck {
    pub word: String,
    /// The web's genre (or genres, comma separated) for it, if it knows it.
    pub genre: Option<String>,
    /// The admin chose to leave this word out.
    pub left_out: bool,
}

/// How the web reads each word of `text` (comma separated).
pub fn check_genres(web: &Web, text: &str) -> Vec<GenreCheck> {
    words(text)
        .into_iter()
        .map(|word| {
            let hits = web.find_all(&word);
            let genre = (!hits.is_empty()).then(|| {
                hits.iter()
                    .map(|&g| web.genres()[g].name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            });
            GenreCheck {
                left_out: genre.is_none() && web.ignores(&word),
                genre,
                word,
            }
        })
        .collect()
}

/// A source's genres as kept: comma separated, as it gave them.
fn words(text: &str) -> Vec<String> {
    text.split(',')
        .map(|w| w.trim().to_owned())
        .filter(|w| !w.is_empty())
        .collect()
}

/// The admin's own words for genres the sources give that the genre web
/// doesn't know: each to a genre in the web ("Thug Rap" to "Gangsta rap"),
/// or "" to leave it out. A JSON object, word to genre.
pub const GENRE_WORDS: &str = "genre_words";

/// The admin's words, as saved.
pub async fn genre_words(store: &Store) -> Result<BTreeMap<String, String>, LibraryError> {
    Ok(store
        .get_setting(GENRE_WORDS)
        .await?
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default())
}

/// The genre web with the admin's words (`GENRE_WORDS`) laid over it.
pub async fn house_web(store: &Store) -> Result<Cow<'static, Web>, LibraryError> {
    let words = genre_words(store).await?;
    let web = Web::builtin();
    Ok(if words.is_empty() {
        Cow::Borrowed(web)
    } else {
        Cow::Owned(web.with_words(words.iter().map(|(w, g)| (w.as_str(), g.as_str()))))
    })
}

/// An album a source gave a word for, to see or hear what the word means.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WordAlbum {
    pub id: i64,
    pub title: String,
    pub artist: String,
    /// The sources that gave the word, A to Z, and `HAND` when someone
    /// typed it as a song's genre.
    pub sources: Vec<String>,
    /// Everything those sources gave, so the word is seen beside the rest.
    pub genres: String,
}

/// The albums with songs that a source gave `word` for (as a whole word
/// of its answer, any case), or with a song someone gave it by hand, by
/// artist and title.
pub async fn albums_with_word(store: &Store, word: &str) -> Result<Vec<WordAlbum>, LibraryError> {
    let wanted = word.trim().to_lowercase();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let mut list: Vec<WordAlbum> = Vec::new();
    for row in store.albums_answering(&wanted).await? {
        if !words(&row.genres)
            .iter()
            .any(|w| w.to_lowercase() == wanted)
        {
            continue;
        }
        match list.last_mut() {
            Some(last) if last.id == row.album_id => {
                last.sources.push(row.source);
                for w in words(&row.genres) {
                    if !words(&last.genres)
                        .iter()
                        .any(|g| g.eq_ignore_ascii_case(&w))
                    {
                        last.genres = format!("{}, {w}", last.genres);
                    }
                }
            }
            _ => list.push(WordAlbum {
                id: row.album_id,
                title: row.title,
                artist: row.artist,
                sources: vec![row.source],
                genres: row.genres,
            }),
        }
    }
    for row in store.hand_genres().await? {
        let Some(id) = row.album_id else { continue };
        if !words(&row.genre).iter().any(|w| w.to_lowercase() == wanted) {
            continue;
        }
        match list.iter_mut().find(|a| a.id == id) {
            Some(album) => {
                if !album.sources.iter().any(|s| s == HAND) {
                    album.sources.push(HAND.to_owned());
                }
            }
            None => list.push(WordAlbum {
                id,
                title: row.title,
                artist: row.artist,
                sources: vec![HAND.to_owned()],
                genres: row.genre,
            }),
        }
    }
    list.sort_by(|a, b| {
        (a.artist.to_lowercase(), a.title.to_lowercase())
            .cmp(&(b.artist.to_lowercase(), b.title.to_lowercase()))
    });
    Ok(list)
}

/// `WordAlbum.sources` names a genre set by hand so.
pub const HAND: &str = "hand";

/// Where every album with songs stands on genres, for the whole library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AlbumTotals {
    pub albums: usize,
    /// Its songs have a genre (from a source, by hand or from the files).
    pub with_genre: usize,
    /// No genre, though a source found the album: it gave no genre on the
    /// list (see `unknown_words`).
    pub unlisted: usize,
    /// No genre, and every source being asked answered that it doesn't
    /// know the album.
    pub not_found: usize,
    /// No genre yet, and some source being asked hasn't answered.
    pub waiting: usize,
}

pub async fn album_totals(store: &Store, asking: &[Source]) -> Result<AlbumTotals, LibraryError> {
    let mut answered: HashMap<i64, (Vec<String>, bool)> = HashMap::new();
    for answer in store.genre_answers().await? {
        let entry = answered.entry(answer.album_id).or_default();
        entry.0.push(answer.source);
        entry.1 |= answer.matched.is_some();
    }
    let mut totals = AlbumTotals::default();
    for (album, has_genre) in store.albums_with_genre().await? {
        totals.albums += 1;
        let (sources, found) = answered.get(&album).cloned().unwrap_or_default();
        if has_genre {
            totals.with_genre += 1;
        } else if found {
            totals.unlisted += 1;
        } else if asking.iter().all(|s| sources.iter().any(|k| k == s.key())) {
            totals.not_found += 1;
        } else {
            totals.waiting += 1;
        }
    }
    Ok(totals)
}

/// What changed when chosen genres were worked out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub songs: usize,
    pub albums: usize,
    pub artists: usize,
}

/// 0 when songs may not take their files' genres (Admin > Library > Library
/// Settings > Fill From File Tags); a clear switches it off. On by default.
pub const FILL_GENRE: &str = "fill_from_tags_genre";

/// Whether songs may take their files' genres.
pub async fn fill_genre(store: &Store) -> Result<bool, LibraryError> {
    Ok(store.get_setting(FILL_GENRE).await?.as_deref() != Some("0"))
}

/// The sources a lookup will ask: on, and with what they need.
pub async fn asking(store: &Store, accounts: &Accounts) -> Result<Vec<Source>, LibraryError> {
    Ok(order(store)
        .await?
        .into_iter()
        .filter(|s| s.on && accounts.missing(s.source).is_none())
        .map(|s| s.source)
        .collect())
}

/// Works out every song's, album's and artist's chosen genres from the
/// answers kept, in the admin's order, and writes what changed. Only genres
/// the genre web knows are used, except one set by hand. A song falls back to
/// its file's genre only once every source in `asking` has answered for its
/// album, so a cleared library stays empty until its lookups are done, and
/// never while `FILL_GENRE` is off.
pub async fn choose(store: &Store, asking: &[Source]) -> Result<Choice, LibraryError> {
    let web = house_web(store).await?;
    let web = &*web;
    let fill = fill_genre(store).await?;
    let order: Vec<Source> = order(store)
        .await?
        .into_iter()
        .filter(|s| s.on)
        .map(|s| s.source)
        .collect();
    let mut by_album: HashMap<i64, HashMap<String, String>> = HashMap::new();
    let mut answered: HashMap<i64, Vec<String>> = HashMap::new();
    for answer in store.genre_answers().await? {
        answered
            .entry(answer.album_id)
            .or_default()
            .push(answer.source.clone());
        if answer.matched.is_some() {
            by_album
                .entry(answer.album_id)
                .or_default()
                .insert(answer.source, answer.genres);
        }
    }
    let mut album_choice: HashMap<i64, Vec<String>> = HashMap::new();
    for (album, answers) in &by_album {
        for source in &order {
            if let Some(genres) = answers.get(source.key()) {
                let (names, _) = known_genres(web, &words(genres));
                if !names.is_empty() {
                    album_choice.insert(*album, names);
                    break;
                }
            }
        }
    }

    let looked_up = |album: Option<i64>| match album {
        None => true,
        Some(album) => asking.iter().all(|source| {
            answered
                .get(&album)
                .is_some_and(|got| got.iter().any(|s| s == source.key()))
        }),
    };
    let mut from_file: HashMap<String, Vec<String>> = HashMap::new();
    let mut songs = Vec::new();
    let mut by_artist: HashMap<i64, HashMap<String, usize>> = HashMap::new();
    for row in store.genre_choice_rows().await? {
        let hand = row
            .edit_genre
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty());
        let chosen: Vec<String> = if let Some(hand) = hand {
            hand_genres(web, hand)
        } else if let Some(genres) = row.album_id.and_then(|a| album_choice.get(&a)) {
            genres.clone()
        } else if let Some(tag) = row
            .genre
            .as_deref()
            .map(str::trim)
            .filter(|g| fill && !g.is_empty() && looked_up(row.album_id))
        {
            from_file
                .entry(tag.to_owned())
                .or_insert_with(|| known_genres(web, &[tag.to_owned()]).0)
                .clone()
        } else {
            Vec::new()
        };
        let text = chosen.join(", ");
        if row.chosen_genre.as_deref() != Some(text.as_str()) {
            songs.push((row.id, text));
        }
        if let Some(artist) = row.artist_id {
            let counts = by_artist.entry(artist).or_default();
            for genre in chosen {
                *counts.entry(genre).or_default() += 1;
            }
        }
    }

    let (albums_now, artists_now) = store.album_and_artist_genres().await?;
    let albums: Vec<(i64, Option<String>)> = albums_now
        .into_iter()
        .filter_map(|(id, now)| {
            let want = album_choice.get(&id).map(|g| g.join(", "));
            (want != now).then_some((id, want))
        })
        .collect();
    let artists: Vec<(i64, Option<String>)> = artists_now
        .into_iter()
        .filter_map(|(id, now)| {
            let want = by_artist.get(&id).and_then(|counts| {
                let mut ranked: Vec<(&String, &usize)> = counts.iter().collect();
                ranked.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
                let top: Vec<&str> = ranked
                    .into_iter()
                    .take(MOST_GENRES)
                    .map(|(g, _)| g.as_str())
                    .collect();
                (!top.is_empty()).then(|| top.join(", "))
            });
            (want != now).then_some((id, want))
        })
        .collect();
    let choice = Choice {
        songs: songs.len(),
        albums: albums.len(),
        artists: artists.len(),
    };
    if choice != Choice::default() {
        store.apply_genre_choice(&songs, &albums, &artists).await?;
    }
    Ok(choice)
}

/// A word the genre web doesn't know, from the sources or typed by hand.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UnknownWord {
    pub word: String,
    /// How many albums it came with.
    pub albums: usize,
    /// Someone typed it as a song's genre.
    pub by_hand: bool,
}

/// Words sources gave, or genres set by hand, that the genre web doesn't
/// know, with how many albums each came with, most first.
pub async fn unknown_words(store: &Store) -> Result<Vec<UnknownWord>, LibraryError> {
    let web = house_web(store).await?;
    let mut albums: HashMap<String, (String, HashSet<i64>, bool)> = HashMap::new();
    let mut checked: HashMap<String, bool> = HashMap::new();
    let mut unknown = |word: &str| {
        *checked
            .entry(word.to_lowercase())
            .or_insert_with(|| web.find_all(word).is_empty() && !web.ignores(word))
    };
    for answer in store.genre_answers().await? {
        for word in words(&answer.genres) {
            if unknown(&word) {
                let entry = albums
                    .entry(word.to_lowercase())
                    .or_insert_with(|| (word.clone(), HashSet::new(), false));
                entry.1.insert(answer.album_id);
            }
        }
    }
    for row in store.hand_genres().await? {
        for word in words(&row.genre) {
            if unknown(&word) {
                let entry = albums
                    .entry(word.to_lowercase())
                    .or_insert_with(|| (word.clone(), HashSet::new(), false));
                entry.1.extend(row.album_id);
                entry.2 = true;
            }
        }
    }
    let mut list: Vec<UnknownWord> = albums
        .into_values()
        .map(|(word, set, by_hand)| UnknownWord {
            word,
            albums: set.len().max(1),
            by_hand,
        })
        .collect();
    list.sort_by(|a, b| {
        b.by_hand
            .cmp(&a.by_hand)
            .then(b.albums.cmp(&a.albums))
            .then_with(|| a.word.cmp(&b.word))
    });
    Ok(list)
}

// --- Asking the sources ---

/// The accounts some sources need.
#[derive(Clone, Debug, Default)]
pub struct Accounts {
    pub discogs: Option<String>,
    pub musicbrainz: Option<String>,
    pub spotify: Option<(String, String)>,
}

impl Accounts {
    /// Why `source` can't be asked, if it can't.
    pub fn missing(&self, source: Source) -> Option<&'static str> {
        match source {
            Source::Discogs if self.discogs.is_none() => Some("needs a Discogs token"),
            Source::Musicbrainz if self.musicbrainz.is_none() => {
                Some("needs MusicBrainz turned on with a contact")
            }
            Source::Spotify if self.spotify.is_none() => Some("needs a Spotify app's keys"),
            _ => None,
        }
    }
}

/// Where the lookups are, for the Library page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub running: bool,
    pub source: Option<Source>,
    pub done: usize,
    pub total: usize,
    pub found: usize,
    /// Each source asked, in the admin's order.
    pub by_source: Vec<SourceCount>,
}

/// One source's part in a run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceCount {
    pub source: Source,
    /// Questions sent (not answers already kept).
    pub asked: usize,
    /// Albums this source found with a genre in the list when asked.
    pub found: usize,
    /// Albums settled by this source's answer from an earlier run.
    pub known: usize,
    /// Why it stopped being asked this run, if it did.
    pub stopped: Option<String>,
}

/// How one run went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub asked: usize,
    pub found: usize,
    /// Sources that couldn't be asked this run, and why.
    pub unavailable: Vec<(Source, String)>,
    /// Albums looked at, and found with a genre in the list.
    pub checked: usize,
    pub albums_found: usize,
    /// Each source asked, in the admin's order.
    pub by_source: Vec<SourceCount>,
}

/// Lowercase letters and digits only, without accents, a leading "the" or
/// edition notes (Deluxe, Remastered, ...), for matching names.
pub fn simple(text: &str) -> String {
    let lower: String = text
        .nfkd()
        .filter(|c| c.is_ascii())
        .collect::<String>()
        .to_lowercase();
    let mut kept = String::new();
    let mut depth = 0usize;
    let mut bracket = String::new();
    for c in lower.chars() {
        match c {
            '(' | '[' => {
                depth += 1;
                bracket.clear();
            }
            ')' | ']' if depth > 0 => {
                depth -= 1;
                if !EDITION_WORDS.iter().any(|w| bracket.contains(w)) {
                    kept.push(' ');
                    kept.push_str(&bracket);
                }
                bracket.clear();
            }
            _ if depth > 0 => bracket.push(c),
            _ => kept.push(c),
        }
    }
    let kept = kept.replace('&', " and ");
    let words: Vec<&str> = kept
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let words = match words.first() {
        Some(&"the") if words.len() > 1 => &words[1..],
        _ => &words[..],
    };
    words.join(" ")
}

const EDITION_WORDS: [&str; 14] = [
    "deluxe",
    "remaster",
    "edition",
    "expanded",
    "anniversary",
    "bonus",
    "special",
    "version",
    "reissue",
    "explicit",
    "clean",
    "mono",
    "stereo",
    "disc",
];

/// Whether two names are the same once simplified.
pub fn same(a: &str, b: &str) -> bool {
    let a = simple(a);
    !a.is_empty() && a == simple(b)
}

/// Waits so requests to one service are at least `gap` apart.
pub(crate) async fn pace(next: &Mutex<Option<Instant>>, gap: Duration) {
    let wait = {
        let mut next = next.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let at = next.map_or(now, |n| n.max(now));
        *next = Some(at + gap);
        at - now
    };
    tokio::time::sleep(wait).await;
}

pub(crate) static DISCOGS_NEXT: Mutex<Option<Instant>> = Mutex::new(None);
static DEEZER_NEXT: Mutex<Option<Instant>> = Mutex::new(None);
static APPLE_NEXT: Mutex<Option<Instant>> = Mutex::new(None);
static SPOTIFY_NEXT: Mutex<Option<Instant>> = Mutex::new(None);

fn failed(what: &str, e: impl std::fmt::Display) -> GenreFetch {
    GenreFetch::Failed(format!("{what}: {e}"))
}

#[derive(Deserialize)]
struct DiscogsSearch {
    #[serde(default)]
    results: Vec<DiscogsHit>,
}

#[derive(Deserialize)]
struct DiscogsHit {
    #[serde(default)]
    title: String,
    #[serde(default)]
    id: i64,
    #[serde(default)]
    year: Option<serde_json::Value>,
    #[serde(default)]
    genre: Vec<String>,
    #[serde(default)]
    style: Vec<String>,
}

/// Discogs's artist name without its "(2)" for namesakes and "*" for
/// name variations.
pub(crate) fn discogs_artist(name: &str) -> &str {
    let name = name.trim().trim_end_matches('*');
    match name.rsplit_once(" (") {
        Some((base, tail))
            if tail
                .trim_end_matches(')')
                .chars()
                .all(|c| c.is_ascii_digit()) =>
        {
            base
        }
        _ => name,
    }
}

async fn discogs(token: &str, artist: &str, album: &str) -> GenreFetch {
    let client = match releases::client(releases::AGENT) {
        Ok(c) => c,
        Err(e) => return failed("Discogs", e),
    };
    for kind in ["master", "release"] {
        pace(&DISCOGS_NEXT, Duration::from_millis(1100)).await;
        let response = client
            .get("https://api.discogs.com/database/search")
            .query(&[
                ("type", kind),
                ("artist", artist),
                ("release_title", album),
                ("per_page", "10"),
            ])
            .header(
                reqwest::header::AUTHORIZATION,
                format!("Discogs token={token}"),
            )
            .send()
            .await;
        let response = match response {
            Ok(r) => r,
            Err(e) => return failed("Discogs", e),
        };
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return GenreFetch::Unavailable("Discogs didn't accept the token".into());
        }
        if !status.is_success() {
            return failed("Discogs", status);
        }
        let found: DiscogsSearch = match response.json().await {
            Ok(f) => f,
            Err(e) => return failed("Discogs", e),
        };
        for hit in found.results {
            let (hit_artist, hit_title) = hit.title.split_once(" - ").unwrap_or(("", &hit.title));
            let hit_artist = discogs_artist(hit_artist);
            let artist_ok = same(hit_artist, artist)
                || (!simple(artist).is_empty() && simple(hit_artist).contains(&simple(artist)));
            if same(hit_title, album) && artist_ok {
                let year = hit
                    .year
                    .as_ref()
                    .map(|y| y.to_string().trim_matches('"').to_owned())
                    .filter(|y| !y.is_empty() && y != "null");
                return GenreFetch::Found {
                    matched: format!(
                        "{hit_artist} - {hit_title} ({kind} {}{})",
                        hit.id,
                        year.map(|y| format!(", {y}")).unwrap_or_default()
                    ),
                    genres: discogs_genres(hit.genre, hit.style),
                };
            }
        }
    }
    GenreFetch::NotFound
}

/// Discogs's styles are its specific genres; its fifteen top-level genres
/// (Rock, Electronic, "Folk, World, & Country") only count when an album
/// has no style.
pub(crate) fn discogs_genres(genres: Vec<String>, styles: Vec<String>) -> Vec<String> {
    if !styles.is_empty() {
        return styles;
    }
    genres
        .into_iter()
        .map(|g| {
            if g.starts_with("Folk, World") {
                "Folk".to_owned()
            } else {
                g
            }
        })
        .collect()
}

async fn deezer(artist: &str, album: &str) -> GenreFetch {
    let client = match releases::client(releases::AGENT) {
        Ok(c) => c,
        Err(e) => return failed("Deezer", e),
    };
    pace(&DEEZER_NEXT, Duration::from_millis(300)).await;
    let query = format!("artist:\"{artist}\" album:\"{album}\"");
    let found: serde_json::Value = match releases::get(
        &client,
        "https://api.deezer.com/search/album",
        &[("q", &query), ("limit", "10")],
        "Deezer",
    )
    .await
    {
        Ok(v) => v,
        Err(e) => return failed("Deezer", e),
    };
    if found.get("error").is_some() {
        return failed("Deezer", found["error"].to_string());
    }
    for hit in found["data"].as_array().into_iter().flatten() {
        let (title, name) = (
            hit["title"].as_str().unwrap_or_default(),
            hit["artist"]["name"].as_str().unwrap_or_default(),
        );
        let Some(id) = hit["id"].as_i64() else {
            continue;
        };
        if same(title, album) && same(name, artist) {
            pace(&DEEZER_NEXT, Duration::from_millis(300)).await;
            let detail: serde_json::Value = match releases::get(
                &client,
                &format!("https://api.deezer.com/album/{id}"),
                &[],
                "Deezer",
            )
            .await
            {
                Ok(v) => v,
                Err(e) => return failed("Deezer", e),
            };
            let genres = detail["genres"]["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|g| g["name"].as_str().map(str::to_owned))
                .collect();
            return GenreFetch::Found {
                matched: format!("{name} - {title} ({id})"),
                genres,
            };
        }
    }
    GenreFetch::NotFound
}

async fn apple(artist: &str, album: &str) -> GenreFetch {
    let client = match releases::client(releases::AGENT) {
        Ok(c) => c,
        Err(e) => return failed("Apple", e),
    };
    // Apple's search allows about twenty requests a minute.
    pace(&APPLE_NEXT, Duration::from_millis(3200)).await;
    let term = format!("{artist} {album}");
    let found: serde_json::Value = match releases::get(
        &client,
        "https://itunes.apple.com/search",
        &[("term", &term), ("entity", "album"), ("limit", "15")],
        "Apple",
    )
    .await
    {
        Ok(v) => v,
        Err(e) => return failed("Apple", e),
    };
    for hit in found["results"].as_array().into_iter().flatten() {
        let (title, name) = (
            hit["collectionName"].as_str().unwrap_or_default(),
            hit["artistName"].as_str().unwrap_or_default(),
        );
        if same(title, album) && same(name, artist) {
            let genres = hit["primaryGenreName"]
                .as_str()
                .map(|g| vec![g.to_owned()])
                .unwrap_or_default();
            return GenreFetch::Found {
                matched: format!(
                    "{name} - {title} ({})",
                    hit["collectionId"].as_i64().unwrap_or_default()
                ),
                genres,
            };
        }
    }
    GenreFetch::NotFound
}

async fn spotify(keys: &(String, String), artist: &str, album: &str) -> GenreFetch {
    let token = match releases::spotify_token(keys).await {
        Ok(t) => t,
        Err(e) => return GenreFetch::Unavailable(e.to_string()),
    };
    let client = match releases::client(releases::AGENT) {
        Ok(c) => c,
        Err(e) => return failed("Spotify", e),
    };
    let ask = |url: String, query: Vec<(&'static str, String)>| {
        let client = client.clone();
        let token = token.clone();
        async move {
            pace(&SPOTIFY_NEXT, Duration::from_millis(300)).await;
            let response = client
                .get(url)
                .bearer_auth(token)
                .query(&query)
                .send()
                .await
                .map_err(|e| failed("Spotify", e))?;
            let status = response.status();
            if status == reqwest::StatusCode::FORBIDDEN
                || status == reqwest::StatusCode::UNAUTHORIZED
            {
                let why = response.text().await.unwrap_or_default();
                let why: String = why.chars().take(160).collect();
                return Err(GenreFetch::Unavailable(format!("Spotify refused: {why}")));
            }
            if !status.is_success() {
                return Err(failed("Spotify", status));
            }
            response
                .json::<serde_json::Value>()
                .await
                .map_err(|e| failed("Spotify", e))
        }
    };
    let found = match ask(
        "https://api.spotify.com/v1/search".into(),
        vec![
            ("q", format!("album:{album} artist:{artist}")),
            ("type", "album".into()),
            ("limit", "10".into()),
        ],
    )
    .await
    {
        Ok(v) => v,
        Err(e) => return e,
    };
    for hit in found["albums"]["items"].as_array().into_iter().flatten() {
        let title = hit["name"].as_str().unwrap_or_default();
        let first = &hit["artists"][0];
        let name = first["name"].as_str().unwrap_or_default();
        let Some(artist_id) = first["id"].as_str() else {
            continue;
        };
        if same(title, album) && same(name, artist) {
            let detail = match ask(
                format!("https://api.spotify.com/v1/artists/{artist_id}"),
                Vec::new(),
            )
            .await
            {
                Ok(v) => v,
                Err(e) => return e,
            };
            let genres = detail["genres"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|g| g.as_str().map(str::to_owned))
                .collect();
            return GenreFetch::Found {
                matched: format!(
                    "{name} - {title} ({})",
                    hit["id"].as_str().unwrap_or_default()
                ),
                genres,
            };
        }
    }
    GenreFetch::NotFound
}

/// Asks one source about one album.
pub async fn ask(
    source: Source,
    accounts: &Accounts,
    musicbrainz: &mut Option<MusicBrainzGenres>,
    artist: &str,
    album: &str,
) -> GenreFetch {
    match source {
        Source::Discogs => match &accounts.discogs {
            Some(token) => discogs(token, artist, album).await,
            None => GenreFetch::Unavailable("needs a Discogs token".into()),
        },
        Source::Deezer => deezer(artist, album).await,
        Source::Apple => apple(artist, album).await,
        Source::Musicbrainz => {
            if musicbrainz.is_none() {
                if let Some(contact) = &accounts.musicbrainz {
                    match MusicBrainzGenres::new(contact) {
                        Ok(mb) => *musicbrainz = Some(mb),
                        Err(e) => return GenreFetch::Failed(e.to_string()),
                    }
                }
            }
            match musicbrainz {
                Some(mb) => mb.album(album, artist).await,
                None => {
                    GenreFetch::Unavailable("needs MusicBrainz turned on with a contact".into())
                }
            }
        }
        Source::Spotify => match &accounts.spotify {
            Some(keys) => spotify(keys, artist, album).await,
            None => GenreFetch::Unavailable("needs a Spotify app's keys".into()),
        },
    }
}

/// Looks albums up one at a time, asking the sources that are on, in the
/// admin's order, until one finds the album with a genre the genre web
/// knows; answers already kept are used, not asked again, so a changed
/// order only asks what's missing. An album none of them finds is asked of
/// every source, after which its songs may take their files' genres. Genres
/// are chosen as it goes. `go_on` is asked before each album (false stops
/// the run: switched off, or the background hours ended); `report` is told
/// the progress.
pub async fn lookup<G, GF, R>(
    store: &Store,
    accounts: &Accounts,
    go_on: G,
    report: R,
) -> Result<Summary, LibraryError>
where
    G: FnMut() -> GF,
    GF: Future<Output = bool>,
    R: Fn(&Progress),
{
    let musicbrainz = std::sync::Arc::new(tokio::sync::Mutex::new(None));
    walk(store, accounts, go_on, report, |source, artist, album| {
        let musicbrainz = musicbrainz.clone();
        async move {
            let mut musicbrainz = musicbrainz.lock().await;
            ask(source, accounts, &mut musicbrainz, &artist, &album).await
        }
    })
    .await
}

/// Takes a source out of the rest of a run, saying why straight away.
fn stop_asking(
    progress: &mut Progress,
    summary: &mut Summary,
    out: &mut HashSet<Source>,
    source: Source,
    why: String,
) {
    tracing::warn!(
        source = source.key(),
        why,
        "a genre source stopped answering for this run"
    );
    if let Some(count) = progress.by_source.iter_mut().find(|c| c.source == source) {
        count.stopped = Some(why.clone());
    }
    summary.unavailable.push((source, why));
    out.insert(source);
}

/// `lookup` with the asking passed in.
async fn walk<G, GF, R, A, AF>(
    store: &Store,
    accounts: &Accounts,
    mut go_on: G,
    report: R,
    mut ask: A,
) -> Result<Summary, LibraryError>
where
    G: FnMut() -> GF,
    GF: Future<Output = bool>,
    R: Fn(&Progress),
    A: FnMut(Source, String, String) -> AF,
    AF: Future<Output = GenreFetch>,
{
    let web = house_web(store).await?;
    let web = &*web;
    let mut summary = Summary::default();
    let mut sources = Vec::new();
    for setting in order(store).await? {
        if !setting.on {
            continue;
        }
        match accounts.missing(setting.source) {
            Some(why) => summary.unavailable.push((setting.source, why.to_owned())),
            None => sources.push(setting.source),
        }
    }
    // Every album some source hasn't answered for, in name order.
    let mut seen = HashSet::new();
    let mut albums = Vec::new();
    for source in &sources {
        for album in store.albums_without_answer(source.key()).await? {
            if seen.insert(album.id) {
                albums.push(album);
            }
        }
    }
    albums.sort_by(|a, b| {
        (a.artist.to_lowercase(), a.title.to_lowercase())
            .cmp(&(b.artist.to_lowercase(), b.title.to_lowercase()))
    });
    if albums.is_empty() {
        return Ok(summary);
    }
    let mut kept: HashMap<i64, HashMap<String, (bool, String)>> = HashMap::new();
    for answer in store.genre_answers().await? {
        if seen.contains(&answer.album_id) {
            kept.entry(answer.album_id)
                .or_default()
                .insert(answer.source, (answer.matched.is_some(), answer.genres));
        }
    }
    let settled =
        |found: bool, genres: &str| found && !known_genres(web, &words(genres)).0.is_empty();

    let mut progress = Progress {
        running: true,
        source: None,
        done: 0,
        total: albums.len(),
        found: 0,
        by_source: sources
            .iter()
            .map(|&source| SourceCount {
                source,
                asked: 0,
                found: 0,
                known: 0,
                stopped: None,
            })
            .collect(),
    };
    report(&progress);
    let mut out: HashSet<Source> = HashSet::new();
    let mut failures: HashMap<Source, usize> = HashMap::new();
    // Editions of one album have the same name: each source is asked once.
    let mut asked: HashMap<(Source, String, String), (Option<String>, String)> = HashMap::new();
    let mut since_choice = 0usize;
    for album in albums {
        if !go_on().await {
            break;
        }
        let known = kept.remove(&album.id).unwrap_or_default();
        let key = (simple(&album.artist), simple(&album.title));
        let mut found_here = None;
        let mut already = None;
        for &source in &sources {
            if let Some((found, genres)) = known.get(source.key()) {
                if settled(*found, genres) {
                    already = Some(source);
                    break;
                }
                continue;
            }
            if out.contains(&source) {
                continue;
            }
            progress.source = Some(source);
            report(&progress);
            let count = progress.by_source.iter().position(|c| c.source == source);
            let ask_key = (source, key.0.clone(), key.1.clone());
            let answer = match asked.get(&ask_key) {
                Some(known) => Some(known.clone()),
                None => match ask(source, album.artist.clone(), album.title.clone()).await {
                    GenreFetch::Found { matched, genres } => {
                        failures.remove(&source);
                        Some((Some(matched), genres.join(", ")))
                    }
                    GenreFetch::NotFound => {
                        failures.remove(&source);
                        Some((None, String::new()))
                    }
                    GenreFetch::Failed(why) => {
                        let failed = failures.entry(source).or_default();
                        *failed += 1;
                        if *failed >= FAILURES_IN_A_ROW {
                            stop_asking(&mut progress, &mut summary, &mut out, source, why);
                        }
                        None
                    }
                    GenreFetch::Unavailable(why) => {
                        stop_asking(&mut progress, &mut summary, &mut out, source, why);
                        None
                    }
                },
            };
            if let (Some(i), false) = (count, asked.contains_key(&ask_key)) {
                progress.by_source[i].asked += 1;
            }
            if let Some((matched, genres)) = answer {
                asked.insert(ask_key, (matched.clone(), genres.clone()));
                store
                    .save_genre_answer(album.id, source.key(), matched.as_deref(), &genres)
                    .await?;
                summary.asked += 1;
                if matched.is_some() {
                    summary.found += 1;
                }
                since_choice += 1;
                if settled(matched.is_some(), &genres) {
                    found_here = Some(source);
                    break;
                }
            }
        }
        progress.done += 1;
        if let Some(source) = found_here {
            progress.found += 1;
            if let Some(count) = progress.by_source.iter_mut().find(|c| c.source == source) {
                count.found += 1;
            }
        } else if let Some(source) = already {
            progress.found += 1;
            if let Some(count) = progress.by_source.iter_mut().find(|c| c.source == source) {
                count.known += 1;
            }
        }
        if since_choice >= CHOOSE_EVERY {
            choose(store, &sources).await?;
            since_choice = 0;
        }
        report(&progress);
    }
    if since_choice > 0 {
        choose(store, &sources).await?;
    }
    summary.checked = progress.done;
    summary.albums_found = progress.found;
    summary.by_source = progress.by_source;
    report(&Progress::default());
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_without_editions_and_punctuation() {
        assert!(same("Chuck", "chuck"));
        assert!(same(
            "The Heart Of Everything (Special Edition)",
            "Heart of Everything"
        ));
        assert!(same("Sticks & Stones", "Sticks and Stones"));
        assert!(same("Mötley Crüe", "Motley Crue"));
        assert!(same("Reality (2025 Remaster)", "Reality"));
        // A bracket that isn't an edition stays part of the name.
        assert!(!same("Songs (Live at the Garden)", "Songs"));
        assert!(!same("", ""));
        assert_eq!(discogs_artist("Sum 41 (2)"), "Sum 41");
        assert_eq!(discogs_artist("Prince*"), "Prince");
        assert_eq!(discogs_artist("Earth, Wind & Fire"), "Earth, Wind & Fire");
        let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert_eq!(
            discogs_genres(words(&["Rock"]), words(&["Punk", "Pop Punk"])),
            words(&["Punk", "Pop Punk"])
        );
        assert_eq!(
            discogs_genres(words(&["Folk, World, & Country", "Rock"]), Vec::new()),
            words(&["Folk", "Rock"])
        );
    }

    #[test]
    fn the_order_keeps_every_source_once() {
        let order = parse_order(None);
        assert_eq!(
            order.iter().map(|s| s.source).collect::<Vec<_>>(),
            Source::ALL.to_vec()
        );
        assert!(order.iter().all(|s| s.on));
        let saved = r#"[{"source":"apple","on":false},{"source":"discogs","on":true},
                        {"source":"apple","on":true},{"source":"nonsense","on":true}]"#;
        let order = parse_order(Some(saved));
        let sources: Vec<Source> = order.iter().map(|s| s.source).collect();
        assert_eq!(
            sources,
            vec![
                Source::Apple,
                Source::Discogs,
                Source::Deezer,
                Source::Musicbrainz,
                Source::Spotify
            ]
        );
        assert!(!order[0].on);
        assert_eq!(parse_order(Some("not json")).len(), 5);
    }

    #[test]
    fn only_known_and_most_specific_genres_are_kept() {
        let web = Web::builtin();
        let given: Vec<String> = ["Rock", "Punk", "Pop Punk", "Alternative Rock", "Local"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (names, unknown) = known_genres(web, &given);
        assert_eq!(unknown, vec!["Local".to_string()]);
        assert!(names.contains(&"Pop punk".to_string()), "{names:?}");
        assert!(names.contains(&"Alternative rock".to_string()), "{names:?}");
        // Rock and punk rock are kinds of the ones kept.
        assert!(!names.contains(&"Rock".to_string()), "{names:?}");
        assert!(!names.contains(&"Punk rock".to_string()), "{names:?}");
    }

    async fn library() -> (Store, i64, i64) {
        let store = Store::open_in_memory().await.unwrap();
        let artist: i64 =
            sqlx::query_scalar("INSERT INTO artists (name) VALUES ('Band') RETURNING id")
                .fetch_one(store.pool())
                .await
                .unwrap();
        let album: i64 = sqlx::query_scalar(
            "INSERT INTO albums (title, artist_id) VALUES ('Record', ?) RETURNING id",
        )
        .bind(artist)
        .fetch_one(store.pool())
        .await
        .unwrap();
        for (i, genre) in ["Blues", "Local"].iter().enumerate() {
            sqlx::query(
                "INSERT INTO tracks (path, size, mtime, title, genre, artist_id, album_id, added_at)
                 VALUES (?, 1, 1, 'Song', ?, ?, ?, 0)",
            )
            .bind(format!("/m/{i}.mp3"))
            .bind(genre)
            .bind(artist)
            .bind(album)
            .execute(store.pool())
            .await
            .unwrap();
        }
        (store, artist, album)
    }

    async fn chosen(store: &Store) -> Vec<String> {
        sqlx::query_scalar("SELECT chosen_genre FROM tracks ORDER BY id")
            .fetch_all(store.pool())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn sources_count_in_the_admins_order_then_the_file_tag() {
        let (store, artist, album) = library().await;
        // No answers: the file's tag when the web knows it, else nothing.
        choose(&store, &[]).await.unwrap();
        assert_eq!(
            chosen(&store).await,
            vec!["Blues".to_string(), String::new()]
        );

        store
            .save_genre_answer(album, "musicbrainz", Some("x"), "rock, heavy metal")
            .await
            .unwrap();
        store
            .save_genre_answer(album, "discogs", Some("y"), "Rock, Hard Rock")
            .await
            .unwrap();
        // A source that found it but gave only unknown words doesn't count.
        store
            .save_genre_answer(album, "deezer", Some("z"), "Films/Whatever")
            .await
            .unwrap();
        choose(&store, &[]).await.unwrap();
        assert_eq!(chosen(&store).await, vec!["Hard rock".to_string(); 2]);
        let (albums, artists) = store.album_and_artist_genres().await.unwrap();
        assert_eq!(albums[0], (album, Some("Hard rock".into())));
        assert_eq!(artists[0], (artist, Some("Hard rock".into())));

        // MusicBrainz first: its answer wins.
        let mb_first = r#"[{"source":"musicbrainz","on":true},{"source":"discogs","on":true}]"#;
        store.set_setting(ORDER, mb_first).await.unwrap();
        choose(&store, &[]).await.unwrap();
        assert_eq!(chosen(&store).await, vec!["Rock, Metal".to_string(); 2]);

        // Switched off, a source is never used.
        let off = r#"[{"source":"musicbrainz","on":false},{"source":"discogs","on":false}]"#;
        store.set_setting(ORDER, off).await.unwrap();
        choose(&store, &[]).await.unwrap();
        assert_eq!(
            chosen(&store).await,
            vec!["Blues".to_string(), String::new()]
        );
    }

    /// Runs the walk with answers given per source, and says who was asked.
    async fn walk_with(store: &Store, answers: &[(Source, bool)]) -> Vec<Source> {
        walk_summary(store, answers).await.0
    }

    /// `walk_with`, with the run's summary too.
    async fn walk_summary(store: &Store, answers: &[(Source, bool)]) -> (Vec<Source>, Summary) {
        let accounts = Accounts {
            discogs: Some("token".into()),
            ..Accounts::default()
        };
        let calls = std::sync::Mutex::new(Vec::new());
        let summary = walk(
            store,
            &accounts,
            || async { true },
            |_| {},
            |source, _, _| {
                calls.lock().unwrap().push(source);
                let found = answers.iter().any(|&(s, f)| s == source && f);
                async move {
                    if found {
                        GenreFetch::Found {
                            matched: "Band - Record".into(),
                            genres: vec!["Rock".into()],
                        }
                    } else {
                        GenreFetch::NotFound
                    }
                }
            },
        )
        .await
        .unwrap();
        (calls.into_inner().unwrap(), summary)
    }

    #[tokio::test]
    async fn albums_are_asked_in_order_until_one_source_finds_them() {
        let (store, _, _) = library().await;
        let asked = walk_with(&store, &[(Source::Deezer, true)]).await;
        assert_eq!(asked, vec![Source::Discogs, Source::Deezer]);
        assert_eq!(chosen(&store).await, vec!["Rock".to_string(); 2]);
        // Answers kept aren't asked again, and count as already known.
        let (asked, summary) = walk_summary(&store, &[]).await;
        assert!(asked.is_empty());
        let deezer = summary
            .by_source
            .iter()
            .find(|c| c.source == Source::Deezer)
            .unwrap();
        assert_eq!((deezer.asked, deezer.found, deezer.known), (0, 0, 1));
        assert_eq!(summary.albums_found, 1);
        // Apple moved first: only Apple is asked, and its answer counts.
        let apple_first = r#"[{"source":"apple","on":true},{"source":"discogs","on":true},{"source":"deezer","on":true}]"#;
        store.set_setting(ORDER, apple_first).await.unwrap();
        assert_eq!(walk_with(&store, &[]).await, vec![Source::Apple]);
        assert_eq!(chosen(&store).await, vec!["Rock".to_string(); 2]);
    }

    #[tokio::test]
    async fn each_source_is_counted_and_one_that_keeps_failing_stops() {
        let (store, artist, _) = library().await;
        for title in ["Two", "Three", "Four", "Five", "Six"] {
            sqlx::query("INSERT INTO albums (title, artist_id) VALUES (?, ?)")
                .bind(title)
                .bind(artist)
                .execute(store.pool())
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO tracks (path, size, mtime, title, artist_id, album_id, added_at)
                 SELECT '/m/' || ?, 1, 1, 'Song', ?, max(id), 0 FROM albums",
            )
            .bind(title)
            .bind(artist)
            .execute(store.pool())
            .await
            .unwrap();
        }
        let accounts = Accounts::default();
        let summary = walk(
            &store,
            &accounts,
            || async { true },
            |_| {},
            |source, _, _| async move {
                match source {
                    Source::Deezer => GenreFetch::Failed("busy".into()),
                    _ => GenreFetch::NotFound,
                }
            },
        )
        .await
        .unwrap();
        assert_eq!(summary.checked, 6);
        assert_eq!(summary.albums_found, 0);
        let deezer = &summary.by_source[0];
        assert_eq!(
            (deezer.source, deezer.asked),
            (Source::Deezer, FAILURES_IN_A_ROW)
        );
        assert_eq!(deezer.stopped.as_deref(), Some("busy"));
        let apple = &summary.by_source[1];
        assert_eq!(
            (apple.source, apple.asked, apple.stopped.clone()),
            (Source::Apple, 6, None)
        );
    }

    #[tokio::test]
    async fn an_album_nobody_finds_takes_its_files_genre() {
        let (store, _, _) = library().await;
        let asked = walk_with(&store, &[]).await;
        // MusicBrainz and Spotify aren't set up, so they aren't asked.
        assert_eq!(asked, vec![Source::Discogs, Source::Deezer, Source::Apple]);
        assert_eq!(
            chosen(&store).await,
            vec!["Blues".to_string(), String::new()]
        );
    }

    #[tokio::test]
    async fn the_file_tag_waits_until_every_source_asked_has_answered() {
        let (store, _, album) = library().await;
        let asking = [Source::Discogs, Source::Deezer];
        choose(&store, &asking).await.unwrap();
        assert_eq!(chosen(&store).await, vec![String::new(); 2]);
        store
            .save_genre_answer(album, "discogs", None, "")
            .await
            .unwrap();
        choose(&store, &asking).await.unwrap();
        assert_eq!(chosen(&store).await, vec![String::new(); 2]);
        store
            .save_genre_answer(album, "deezer", None, "")
            .await
            .unwrap();
        choose(&store, &asking).await.unwrap();
        assert_eq!(
            chosen(&store).await,
            vec!["Blues".to_string(), String::new()]
        );
    }

    #[tokio::test]
    async fn the_admins_words_name_or_leave_out_what_sources_give() {
        let (store, _, album) = library().await;
        store.set_setting(FILL_GENRE, "0").await.unwrap();
        store
            .save_genre_answer(album, "discogs", Some("Band - Record"), "Thug Rap, Tribute")
            .await
            .unwrap();
        choose(&store, &[]).await.unwrap();
        assert_eq!(chosen(&store).await, vec![String::new(); 2]);
        let unknown: Vec<String> = unknown_words(&store)
            .await
            .unwrap()
            .into_iter()
            .map(|w| w.word)
            .collect();
        assert_eq!(unknown, vec!["Thug Rap".to_string(), "Tribute".to_string()]);
        let totals = album_totals(&store, &[Source::Discogs]).await.unwrap();
        assert_eq!((totals.albums, totals.unlisted), (1, 1));

        store
            .set_setting(GENRE_WORDS, r#"{"Thug Rap":"Gangsta rap","Tribute":""}"#)
            .await
            .unwrap();
        choose(&store, &[]).await.unwrap();
        assert_eq!(chosen(&store).await, vec!["Gangsta rap".to_string(); 2]);
        assert!(unknown_words(&store).await.unwrap().is_empty());
        let totals = album_totals(&store, &[Source::Discogs]).await.unwrap();
        assert_eq!((totals.with_genre, totals.unlisted), (1, 0));
    }

    #[tokio::test]
    async fn album_totals_say_where_every_album_stands() {
        let (store, _, album) = library().await;
        store.set_setting(FILL_GENRE, "0").await.unwrap();
        choose(&store, &[]).await.unwrap();
        let asking = [Source::Discogs, Source::Deezer];
        let totals = || album_totals(&store, &asking);
        assert_eq!(totals().await.unwrap().waiting, 1);
        store
            .save_genre_answer(album, "discogs", None, "")
            .await
            .unwrap();
        assert_eq!(totals().await.unwrap().waiting, 1);
        store
            .save_genre_answer(album, "deezer", None, "")
            .await
            .unwrap();
        assert_eq!(
            totals().await.unwrap(),
            AlbumTotals {
                albums: 1,
                not_found: 1,
                ..AlbumTotals::default()
            }
        );
    }

    #[tokio::test]
    async fn files_genres_wait_while_filling_is_off() {
        let (store, _, _) = library().await;
        store.set_setting(FILL_GENRE, "0").await.unwrap();
        choose(&store, &[]).await.unwrap();
        assert_eq!(chosen(&store).await, vec![String::new(); 2]);
        store.set_setting(FILL_GENRE, "1").await.unwrap();
        choose(&store, &[]).await.unwrap();
        assert_eq!(
            chosen(&store).await,
            vec!["Blues".to_string(), String::new()]
        );
    }

    #[tokio::test]
    async fn a_genre_set_by_hand_wins() {
        let (store, _, album) = library().await;
        store
            .save_genre_answer(album, "discogs", Some("y"), "Hard Rock")
            .await
            .unwrap();
        let first: i64 = sqlx::query_scalar("SELECT min(id) FROM tracks")
            .fetch_one(store.pool())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO tag_edits (track_id, genre, edited_at) VALUES (?, 'Swamp Stomp', 0)",
        )
        .bind(first)
        .execute(store.pool())
        .await
        .unwrap();
        choose(&store, &[]).await.unwrap();
        assert_eq!(
            chosen(&store).await,
            vec!["Swamp Stomp".to_string(), "Hard rock".to_string()]
        );
        // The clear keeps the hand-set genre; the rest waits for the sources.
        store.clear_genres().await.unwrap();
        choose(&store, &[]).await.unwrap();
        assert_eq!(
            chosen(&store).await,
            vec!["Swamp Stomp".to_string(), String::new()]
        );
    }

    #[tokio::test]
    async fn a_genre_typed_by_hand_waits_to_be_given_one_on_the_list() {
        let (store, _, album) = library().await;
        let first: i64 = sqlx::query_scalar("SELECT min(id) FROM tracks")
            .fetch_one(store.pool())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO tag_edits (track_id, genre, edited_at) VALUES (?, 'goth, Swamp Stomp', 0)",
        )
        .bind(first)
        .execute(store.pool())
        .await
        .unwrap();
        // Another name for a genre on the list counts as it; the rest as typed.
        choose(&store, &[]).await.unwrap();
        assert_eq!(chosen(&store).await[0], "Gothic rock, Swamp Stomp");
        let list = unknown_words(&store).await.unwrap();
        assert_eq!(
            list,
            vec![UnknownWord {
                word: "Swamp Stomp".to_string(),
                albums: 1,
                by_hand: true
            }]
        );
        let albums = albums_with_word(&store, "swamp stomp").await.unwrap();
        assert_eq!(albums.len(), 1);
        assert_eq!(
            (albums[0].id, albums[0].sources.clone()),
            (album, vec![HAND.to_string()])
        );
        // Given a genre, it counts as that one.
        store
            .set_setting(GENRE_WORDS, r#"{"Swamp Stomp":"Blues rock"}"#)
            .await
            .unwrap();
        choose(&store, &[]).await.unwrap();
        assert_eq!(chosen(&store).await[0], "Gothic rock, Blues rock");
        assert!(unknown_words(&store).await.unwrap().is_empty());
        // Left out, it goes.
        store
            .set_setting(GENRE_WORDS, r#"{"Swamp Stomp":""}"#)
            .await
            .unwrap();
        choose(&store, &[]).await.unwrap();
        assert_eq!(chosen(&store).await[0], "Gothic rock");
    }

    #[test]
    fn typed_genres_are_read_word_by_word() {
        let web = Web::builtin();
        let checks = check_genres(web, "rap, Goth ,Nonsense Beat");
        let got: Vec<(&str, Option<&str>)> = checks
            .iter()
            .map(|c| (c.word.as_str(), c.genre.as_deref()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("rap", Some("Hip hop")),
                ("Goth", Some("Gothic rock")),
                ("Nonsense Beat", None)
            ]
        );
        assert_eq!(
            hand_genres(web, "hip hop, Rap"),
            vec!["Hip hop".to_string()]
        );
    }

    #[tokio::test]
    async fn albums_behind_a_word_are_listed() {
        let (store, _, album) = library().await;
        store
            .save_genre_answer(album, "discogs", Some("y"), "Rock, Thug Rap")
            .await
            .unwrap();
        store
            .save_genre_answer(album, "apple", Some("y"), "thug rap, Rap")
            .await
            .unwrap();
        let list = albums_with_word(&store, "Thug Rap").await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, album);
        assert_eq!(list[0].sources, vec!["apple", "discogs"]);
        assert_eq!(list[0].genres, "thug rap, Rap, Rock");
        // Only whole words: "Rap" alone isn't "Thug Rap".
        assert!(albums_with_word(&store, "Thug").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn unknown_words_are_listed() {
        let (store, _, album) = library().await;
        store
            .save_genre_answer(album, "discogs", Some("y"), "Rock, Weird Thing")
            .await
            .unwrap();
        let list = unknown_words(&store).await.unwrap();
        assert_eq!(
            list,
            vec![UnknownWord {
                word: "Weird Thing".to_string(),
                albums: 1,
                by_hand: false
            }]
        );
    }
}
