//! Whether a song's lyrics are its own. Two ways to tell: comparing them
//! with what the lyrics listener heard ([`compare`], [`judge`]), and signs in
//! the text itself ([`signs`]) that say which songs are worth listening to
//! first. How often each sign turned out to mean wrong lyrics is counted from
//! the songs already listened to, so the signs that matter in a library are
//! learned from it ([`chance`]).

use std::collections::HashSet;

/// Fewest words heard before lyrics can be called wrong: a few words prove
/// nothing.
const MIN_HEARD: usize = 40;
/// Fewest words in the lyrics, likewise.
const MIN_WORDS: usize = 12;
/// How sure the listener must have been of what it heard, in percent.
const MIN_SURE: i64 = 70;
/// At least this share of three-word runs in common and the words are the
/// song's. On real songs, right lyrics share 14% (growled, live) to 100%,
/// and another song's share 0 to 1%.
const RIGHT_PCT: i64 = 10;
/// At most this share and they're another text.
const WRONG_PCT: i64 = 2;
/// And at least this share of the words heard isn't in the lyrics anywhere.
/// On 38 real songs, a third of each heard with its vocals separated, none
/// of the songs' own lyrics were called wrong and 87% of other songs' were;
/// at 40% missing a growled song's own came close.
const MISSING_PCT: i64 = 50;
/// With this share of the telling words heard (five letters and more) in the
/// lyrics, they may be the song's words badly heard, so they aren't called
/// wrong either.
const TELLING_PCT: i64 = 30;
/// What part of a song must give to settle that its lyrics are right: words
/// heard, and three-word runs in common.
const PART_HEARD: usize = 20;
const PART_SHARED: usize = 6;

/// What the listener's hearing says about a song's lyrics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// They're the song's words.
    Right,
    /// Heard too little, or not clearly enough, to say.
    Unsure,
    /// The song sings something else.
    Wrong,
    /// There are lyrics, but nobody was heard singing.
    NoSinging,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Unsure => "unsure",
            Self::Wrong => "wrong",
            Self::NoSinging => "no_singing",
        }
    }
}

/// Letters of a writing system without spaces between words count as words
/// of their own.
fn stands_alone(c: char) -> bool {
    matches!(u32::from(c), 0x0E00..=0x0E7F | 0x3040..=0x30FF | 0x3400..=0x9FFF | 0xF900..=0xFAFF)
}

/// The words of a text: lower case, no punctuation, apostrophes dropped
/// ("don't" and "dont" meet), and nothing in square brackets ("[Chorus]").
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut brackets = 0_usize;
    for c in text.chars() {
        match c {
            '[' => brackets += 1,
            ']' => brackets = brackets.saturating_sub(1),
            // An unclosed bracket ends with its line.
            '\n' => brackets = 0,
            _ => {}
        }
        if matches!(c, '\'' | '’' | '‘' | '`') {
            continue;
        }
        if brackets > 0 || c == ']' || !c.is_alphanumeric() {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
        } else if stands_alone(c) {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
            out.push(c.to_string());
        } else {
            word.extend(c.to_lowercase());
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// How lyrics and what was heard meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    /// Three-word runs in common, in percent of the shorter text's.
    pub shared_pct: i64,
    /// How many runs that is.
    pub shared: usize,
    /// Of the words heard, how many in a hundred aren't in the lyrics.
    pub missing_pct: i64,
    /// Of the telling words heard, how many in a hundred are.
    pub telling_pct: i64,
    pub lyric_words: usize,
    pub heard_words: usize,
    /// They're in different writing systems (Japanese lyrics in Latin
    /// letters, say), so sharing nothing means nothing.
    pub other_script: bool,
}

fn runs(words: &[String]) -> HashSet<[&str; 3]> {
    words
        .windows(3)
        .map(|w| [w[0].as_str(), w[1].as_str(), w[2].as_str()])
        .collect()
}

/// Whether most of a text's letters are Latin.
fn latin(words: &[String]) -> bool {
    let (mut latin, mut all) = (0_usize, 0_usize);
    for c in words
        .iter()
        .flat_map(|w| w.chars())
        .filter(|c| c.is_alphabetic())
    {
        all += 1;
        latin += usize::from(u32::from(c) < 0x0250);
    }
    latin * 2 >= all
}

pub fn compare(lyrics: &str, heard: &str) -> Match {
    let (lyrics, heard) = (words(lyrics), words(heard));
    let (a, b) = (runs(&lyrics), runs(&heard));
    let least = a.len().min(b.len());
    let shared = a.intersection(&b).count();
    let percent = |part: usize, of: usize| {
        (part * 100)
            .checked_div(of)
            .and_then(|p| i64::try_from(p).ok())
            .unwrap_or(0)
    };
    let known: HashSet<&String> = lyrics.iter().collect();
    let telling: HashSet<&String> = heard.iter().filter(|w| w.chars().count() >= 5).collect();
    let missing = heard.iter().filter(|w| !known.contains(w)).count();
    Match {
        shared_pct: percent(shared, least),
        shared,
        missing_pct: percent(missing, heard.len()),
        telling_pct: percent(telling.intersection(&known).count(), telling.len()),
        lyric_words: lyrics.len(),
        heard_words: heard.len(),
        other_script: latin(&lyrics) != latin(&heard),
    }
}

/// The verdict on lyrics from how they met what was heard. `sure_pct` is how
/// sure the listener was of its words; `instrumental` that it heard none.
pub fn judge(found: &Match, sure_pct: Option<i64>, instrumental: bool) -> Verdict {
    if found.lyric_words < MIN_WORDS {
        return if found.shared_pct >= RIGHT_PCT {
            Verdict::Right
        } else {
            Verdict::Unsure
        };
    }
    if instrumental || found.heard_words == 0 {
        return Verdict::NoSinging;
    }
    if found.shared_pct >= RIGHT_PCT {
        return Verdict::Right;
    }
    let clear = found.heard_words >= MIN_HEARD
        && sure_pct.is_none_or(|s| s >= MIN_SURE)
        && !found.other_script
        && found.missing_pct >= MISSING_PCT
        && found.telling_pct < TELLING_PCT;
    if clear && found.shared_pct <= WRONG_PCT {
        Verdict::Wrong
    } else {
        Verdict::Unsure
    }
}

/// The verdict from hearing part of a song: right when enough of it matches,
/// wrong when nothing does. None for anything between: listen to all of it.
pub fn judge_part(found: &Match, sure_pct: Option<i64>, instrumental: bool) -> Option<Verdict> {
    if found.lyric_words < MIN_WORDS {
        return None;
    }
    if found.heard_words >= PART_HEARD
        && found.shared >= PART_SHARED
        && found.shared_pct >= RIGHT_PCT
    {
        return Some(Verdict::Right);
    }
    (judge(found, sure_pct, instrumental) == Verdict::Wrong).then_some(Verdict::Wrong)
}

/// The shortest part worth listening to.
const PART_LEAST_MS: i64 = 40_000;

/// Which part of a song to listen to, in milliseconds: `percent` of it, where
/// its timed lyrics have the most words, or the middle without timing. None
/// for all of it: a short song, or a part that's nearly everything.
pub fn part_of(duration_ms: Option<i64>, percent: i64, synced: Option<&str>) -> Option<(i64, i64)> {
    let length = duration_ms.filter(|d| *d > 0)?;
    let part = (length * percent.clamp(1, 100) / 100).max(PART_LEAST_MS);
    if part * 10 >= length * 8 {
        return None;
    }
    let last = length - part;
    let lines: Vec<(i64, usize)> = synced
        .map(crate::lyrics::parse)
        .unwrap_or_default()
        .iter()
        .filter_map(|l| Some((i64::try_from(l.ms).ok()?, words(&l.text).len())))
        .collect();
    let sung = |from: i64| -> usize {
        lines
            .iter()
            .filter(|(at, _)| *at >= from && *at < from + part)
            .map(|(_, n)| n)
            .sum()
    };
    let middle = last / 2;
    // A little before the line, so its first word is heard.
    let from = lines
        .iter()
        .map(|(at, _)| (at - 1_000).clamp(0, last))
        .max_by_key(|from| (sung(*from), -(from - middle).abs()))
        .filter(|from| sung(*from) > 0)
        .unwrap_or(middle);
    Some((from, from + part))
}

/// Whether two texts are the same words, give or take a few: one came from a
/// tag and the other from a `.lrc`, say.
pub fn same_words(a: &str, b: &str) -> bool {
    if djinn_store::words_key(a) == djinn_store::words_key(b) {
        return true;
    }
    let found = compare(a, b);
    let (least, most) = (
        found.lyric_words.min(found.heard_words),
        found.lyric_words.max(found.heard_words),
    );
    least >= MIN_WORDS && found.shared_pct >= 85 && least * 5 >= most * 4
}

/// Something about the text itself that lyrics seldom have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    /// More words than anyone sings in the song's length.
    TooManyWords,
    /// Hardly any words for a whole song.
    TooFewWords,
    /// Written in paragraphs, like a letter or an article.
    Paragraphs,
    /// Timed lines after the song's end: another version, or another song.
    PastEnd,
    /// Timed lines that stop before half of the song.
    EndsEarly,
    /// A web address in the words.
    Link,
    /// The same words are on a song with another title.
    SameWords,
}

impl Sign {
    pub const ALL: [Self; 7] = [
        Self::SameWords,
        Self::Paragraphs,
        Self::TooManyWords,
        Self::Link,
        Self::PastEnd,
        Self::EndsEarly,
        Self::TooFewWords,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TooManyWords => "too_many_words",
            Self::TooFewWords => "too_few_words",
            Self::Paragraphs => "paragraphs",
            Self::PastEnd => "past_end",
            Self::EndsEarly => "ends_early",
            Self::Link => "link",
            Self::SameWords => "same_words",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == name)
    }

    /// The first guess at how many in a hundred songs with this sign have
    /// wrong lyrics, until songs have been listened to.
    fn guess(self) -> f64 {
        match self {
            Self::SameWords => 50.0,
            Self::TooManyWords => 45.0,
            Self::Link => 25.0,
            Self::Paragraphs => 15.0,
            Self::PastEnd => 12.0,
            Self::EndsEarly => 6.0,
            Self::TooFewWords => 5.0,
        }
    }
}

/// Songs' worth of trust the first guess gets against what was found.
const GUESS_WEIGHT: f64 = 8.0;

/// The chance (0 to 100) that lyrics with this sign are wrong: the first
/// guess, moved by the `checked` songs with it that were listened to, `wrong`
/// of them wrong.
pub fn chance(sign: Sign, checked: i64, wrong: i64) -> i64 {
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    {
        let (checked, wrong) = (checked.max(0) as f64, wrong.max(0) as f64);
        ((sign.guess() * GUESS_WEIGHT + wrong * 100.0) / (GUESS_WEIGHT + checked)).round() as i64
    }
}

const WORDS_A_MINUTE_MOST: i64 = 230;
const WORDS_A_MINUTE_LEAST: i64 = 8;
/// A song's middle line is this long only in prose.
const PARAGRAPH_CHARS: usize = 90;

/// The signs in a song's lyrics (`plain`, its words; `synced`, its LRC).
/// [`Sign::SameWords`] takes the whole library, so the caller adds it (see
/// [`fingerprint`]).
pub fn signs(plain: &str, synced: Option<&str>, duration_ms: Option<i64>) -> Vec<Sign> {
    let mut out = Vec::new();
    let count = i64::try_from(words(plain).len()).unwrap_or(i64::MAX);
    if count == 0 {
        return out;
    }
    let length = duration_ms.unwrap_or(0);
    if length >= 20_000 && count.saturating_mul(60_000) / length > WORDS_A_MINUTE_MOST {
        out.push(Sign::TooManyWords);
    }
    if length >= 120_000 && count.saturating_mul(60_000) / length < WORDS_A_MINUTE_LEAST {
        out.push(Sign::TooFewWords);
    }
    let mut lines: Vec<usize> = plain
        .lines()
        .map(|l| l.trim().chars().count())
        .filter(|n| *n > 0)
        .collect();
    lines.sort_unstable();
    if lines
        .get(lines.len() / 2)
        .is_some_and(|n| *n > PARAGRAPH_CHARS)
    {
        out.push(Sign::Paragraphs);
    }
    let lower = plain.to_lowercase();
    if ["http://", "https://", "www.", ".com/"]
        .iter()
        .any(|l| lower.contains(l))
    {
        out.push(Sign::Link);
    }
    if let (Some(synced), true) = (synced, length > 0) {
        let times: Vec<i64> = crate::lyrics::parse(synced)
            .iter()
            .filter(|l| !l.text.trim().is_empty())
            .filter_map(|l| i64::try_from(l.ms).ok())
            .collect();
        if let Some(&last) = times.iter().max() {
            if last > length + 8_000 {
                out.push(Sign::PastEnd);
            } else if times.len() > 5 && last < length * 2 / 5 {
                out.push(Sign::EndsEarly);
            }
        }
    }
    out
}

/// What two songs' lyrics share when they're the same text: a hash of their
/// first words. None for texts too short to tell apart.
pub fn fingerprint(plain: &str) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let words = words(plain);
    if words.len() < 30 {
        return None;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    words.iter().take(60).for_each(|w| w.hash(&mut hasher));
    Some(hasher.finish())
}

/// A title without its version notes, so a song's live and remastered
/// versions count as one title when their lyrics are the same.
pub fn title_key(title: &str) -> String {
    let title = title.split(" - ").next().unwrap_or(title);
    let mut depth = 0_usize;
    title
        .chars()
        .filter(|c| {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => {
                    depth = depth.saturating_sub(1);
                    return false;
                }
                _ => {}
            }
            depth == 0
        })
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Words too common in titles to say two of them name one song.
const COMMON: [&str; 16] = [
    "part", "live", "remix", "version", "intro", "this", "that", "with", "your", "from", "what",
    "love", "song", "dont", "have", "when",
];

/// Whether two titles may name one song: "Ice Age" and "Living in the Ice
/// Age", "Another Brick in the Wall, Part 1" and "Part 2".
pub fn same_song_titles(a: &str, b: &str) -> bool {
    let (key_a, key_b) = (title_key(a), title_key(b));
    if key_a.contains(&key_b) || key_b.contains(&key_a) {
        return true;
    }
    let telling = |title: &str| -> HashSet<String> {
        words(title)
            .into_iter()
            .filter(|w| w.chars().count() >= 4 && !COMMON.contains(&w.as_str()))
            .collect()
    };
    !telling(a).is_disjoint(&telling(b))
}

/// Whether the words sing the song's title, which says whose they are when
/// two songs have them.
pub fn names_title(plain: &str, title: &str) -> bool {
    let key = title_key(title);
    key.chars().count() >= 4
        && plain
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
            .contains(&key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SONG: &str = "[Verse 1]\nThe kettle sings at half past nine\nI hang the washing on the line\nAnd every sheet's a little sail\nThat's bound for somewhere past the rail\n[Chorus]\nOh carry me over the garden wall\nOver the garden wall";
    const OTHER: &str = "Seven engines in the yard tonight\nBurning diesel under yellow light\nMy brother counts the wagons as they go\nHe never tells me what the numbers show\nRoll on, roll on, you heavy iron train\nAnd bring my sister home to me again";

    #[test]
    fn words_drop_marks_and_section_names() {
        assert_eq!(
            words("[Chorus]\nDon’t stop, NOW!"),
            vec!["dont", "stop", "now"]
        );
        assert_eq!(words("夜空 star"), vec!["夜", "空", "star"]);
        // A bracket never closed only loses its own line.
        assert_eq!(words("[oops\nhello"), vec!["hello"]);
    }

    #[test]
    fn a_song_heard_with_mistakes_is_still_its_own() {
        let heard = "the kettle sings at half past nine I have the washing on the line and every sheet a little sail bound for somewhere past the whale oh carry me over the garden wall";
        let found = compare(SONG, heard);
        assert!(found.shared_pct > 50, "{found:?}");
        assert_eq!(judge(&found, Some(80), false), Verdict::Right);
    }

    #[test]
    fn another_songs_words_are_wrong_only_when_heard_clearly() {
        let found = compare(SONG, OTHER);
        assert_eq!(found.shared_pct, 0);
        assert_eq!(judge(&found, Some(95), false), Verdict::Wrong);
        // Mumbled, or only a few words: no telling.
        assert_eq!(judge(&found, Some(40), false), Verdict::Unsure);
        let few = compare(SONG, "yeah oh come on baby");
        assert_eq!(judge(&few, Some(95), false), Verdict::Unsure);
        // Nobody sang.
        assert_eq!(judge(&compare(SONG, ""), None, true), Verdict::NoSinging);
        // Written in other letters than it was heard in.
        let kana = "よぞらにほしがひかるきみのこえがきこえるかぜがふいているよるのまちで".repeat(2);
        assert_eq!(
            judge(&compare(SONG, &kana), Some(95), false),
            Verdict::Unsure
        );
    }

    #[test]
    fn words_badly_heard_are_not_called_wrong() {
        // No three words in a row meet, but the telling ones do.
        let lyrics = "silver rivers running under broken bridges carry lanterns\nmothers whisper stories while winter candles gutter slowly\nnobody remembers summer";
        let heard = "the silver and rivers they running a under some broken on bridges we carry those lanterns my mothers they whisper old stories and while in winter two candles for gutter so slowly then nobody he remembers last summer oh yeah oh yeah";
        let found = compare(lyrics, heard);
        assert_eq!(found.shared_pct, 0);
        assert_eq!(judge(&found, Some(95), false), Verdict::Unsure);
    }

    #[test]
    fn a_part_settles_it_when_it_matches_or_nothing_does() {
        let part = "the kettle sings at half past nine I hang the washing on the line and every sheet a little sail";
        let said = |heard: &str, sure| judge_part(&compare(SONG, heard), Some(sure), false);
        assert_eq!(said(part, 90), Some(Verdict::Right));
        assert_eq!(said(OTHER, 90), Some(Verdict::Wrong));
        // One line in common, mumbling, or few words: hear all of it.
        assert_eq!(said(&format!("{OTHER} over the garden wall"), 90), None);
        assert_eq!(said(OTHER, 50), None);
        assert_eq!(said("over the garden wall", 90), None);
        assert_eq!(judge_part(&compare(SONG, ""), None, true), None);
    }

    #[test]
    fn the_part_heard_is_where_the_words_are() {
        // The middle with no timing, all of it when the song is short.
        assert_eq!(part_of(Some(300_000), 33, None), Some((100_500, 199_500)));
        assert_eq!(part_of(Some(45_000), 33, None), None);
        assert_eq!(part_of(Some(300_000), 100, None), None);
        assert_eq!(part_of(None, 33, None), None);
        // Words come late: that's where to listen.
        let late = "[03:30.00]one two three\n[03:40.00]four five six\n[04:00.00]seven eight nine";
        let (from, to) = part_of(Some(300_000), 25, Some(late)).unwrap();
        assert!(from <= 210_000 && to >= 240_000, "{from} {to}");
        assert_eq!(to - from, 75_000);
    }

    #[test]
    fn the_same_words_meet_timed_or_not() {
        let timed = SONG
            .lines()
            .enumerate()
            .map(|(i, l)| format!("[00:{i:02}.00]{l}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(same_words(SONG, &timed));
        assert!(same_words(SONG, &SONG.replace("past nine", "past eight")));
        assert!(!same_words(SONG, OTHER));
        // Half of a text isn't the text.
        assert!(!same_words(
            SONG,
            "The kettle sings at half past nine\nI hang the washing on the line"
        ));
    }

    #[test]
    fn a_line_or_two_is_never_called_wrong() {
        let found = compare("Hey hey hey", OTHER);
        assert_eq!(judge(&found, Some(95), false), Verdict::Unsure);
    }

    #[test]
    fn signs_are_found_in_text_that_is_not_a_songs() {
        assert!(signs(SONG, None, Some(200_000)).is_empty());
        let prose = "This record was made over one long winter in a rented house, and most of what you hear was played in a single take by people who had only just met.\nIt was mixed the following spring and nobody has been able to find the original tapes since then, though many have looked.";
        assert_eq!(signs(prose, None, Some(200_000)), vec![Sign::Paragraphs]);
        assert_eq!(
            signs(&SONG.repeat(12), None, Some(60_000)),
            vec![Sign::TooManyWords]
        );
        assert_eq!(
            signs("La la la", None, Some(240_000)),
            vec![Sign::TooFewWords]
        );
        let late = "[00:10.00]one two\n[05:00.00]three four";
        assert!(signs("one two\nthree four", Some(late), Some(200_000)).contains(&Sign::PastEnd));
    }

    #[test]
    fn versions_of_one_title_are_one() {
        assert_eq!(
            title_key("Garden Wall (Live 1997)"),
            title_key("garden wall - 2011 Remaster")
        );
        assert_ne!(title_key("Garden Wall"), title_key("Iron Train"));
        assert_eq!(fingerprint(SONG), fingerprint(&SONG.to_uppercase()));
        assert_ne!(fingerprint(SONG), fingerprint(OTHER));
        assert_eq!(fingerprint("too short"), None);
    }

    #[test]
    fn what_was_found_outweighs_the_first_guess() {
        assert_eq!(chance(Sign::SameWords, 0, 0), 50);
        assert!(chance(Sign::SameWords, 40, 0) < 10);
        assert!(chance(Sign::TooFewWords, 40, 36) > 70);
    }

    #[test]
    fn titles_of_one_song_are_told_from_other_songs() {
        assert!(same_song_titles("Ice Age", "Living in the Ice Age (live)"));
        assert!(same_song_titles("Quiet Mind", "A Quiet Mind"));
        assert!(same_song_titles("Old Wall, Part 1", "Old Wall, Part 2"));
        assert!(!same_song_titles("Garden Wall", "Iron Train"));
        assert!(!same_song_titles("Part One of Us", "Part of the Sea"));
        assert!(names_title(
            "I built a garden\nwall today",
            "Garden Wall (remix)"
        ));
        assert!(!names_title("I built a garden", "Garden Wall"));
    }
}
