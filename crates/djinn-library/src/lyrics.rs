//! Song lyrics: read from a `.lrc` file beside the song or from its tags,
//! or looked up on LRCLIB (lrclib.net, free and open, no key). Timed lyrics
//! are LRC text: lines like `[01:02.50]words`, which [`parse`] turns into
//! [`Line`]s. The music library is only read, never written.

use std::path::{Path, PathBuf};
use std::time::Duration;

use lofty::file::TaggedFileExt;
use lofty::tag::ItemKey;
use serde::{Deserialize, Serialize};

/// One timed line: when it starts, in milliseconds from the song's start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    pub ms: u64,
    pub text: String,
}

/// Where lyrics were found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A `.lrc` file beside the song.
    Lrc,
    /// The song's own tags.
    File,
    /// LRCLIB.
    Lrclib,
    /// An imported zip of lyrics files.
    Bulk,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Lrc => "lrc",
            Source::File => "file",
            Source::Lrclib => "lrclib",
            Source::Bulk => "bulk",
        }
    }
}

/// Lyrics as found: timed (LRC text), plain, or both. An instrumental has
/// neither and says so.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub synced: Option<String>,
    pub plain: Option<String>,
    pub instrumental: bool,
    pub source: Source,
    /// Set when the lyrics field held something that isn't the song's words: a
    /// scraper's web page code, a release group's watermark (a Telegram or web
    /// link), or a placeholder like "Instrumental". Holds a short description,
    /// so it can be shown as a problem and the file offered for cleaning. When
    /// the junk was all there was, `synced` and `plain` are both `None` (the
    /// song counts as having no lyrics and is looked up afresh); when real words
    /// came with it, they are kept and this still flags the file.
    pub promo: Option<String>,
}

impl Found {
    /// Sorts text into timed or plain. Blank text is nothing. Scraper code, a
    /// release group's watermark or a placeholder standing in for absent words
    /// is taken out and noted in `promo`: when words remain they are kept, and
    /// when nothing does the song counts as having no lyrics.
    pub(crate) fn from_text(text: &str, source: Source) -> Option<Found> {
        let text = text.trim_start_matches('\u{feff}').trim();
        if text.is_empty() {
            return None;
        }
        // A scraper's or ad network's code pasted in with (or instead of) the
        // words: drop those lines, and what's left is the words or nothing.
        let script = text.lines().find(|l| is_script_line(l));
        let body: String = text
            .lines()
            .filter(|l| !is_script_line(l))
            .collect::<Vec<_>>()
            .join("\n");
        let body = body.trim();
        let placeholder = placeholder(body);

        // What in here isn't the song's words.
        let junk = script
            .map(|l| format!("web page code: {}", shorten(l, 60)))
            .or_else(|| promo_watermark(body))
            .or_else(|| placeholder.as_ref().map(|(p, _)| p.clone()));

        // The words left once the junk is gone.
        let words = if body.is_empty() || promo_watermark(body).is_some() || placeholder.is_some() {
            None
        } else if is_timed(body) {
            Some((Some(body.to_owned()), Some(plain_of(body))))
        } else {
            clean(body).map(|p| (None, Some(p)))
        };

        match (words, junk) {
            (Some((synced, plain)), promo) => Some(Found {
                synced,
                plain,
                instrumental: false,
                source,
                promo,
            }),
            // Nothing but junk: no lyrics, and an "Instrumental" placeholder
            // says the song is an instrumental.
            (None, Some(mark)) => Some(Found {
                synced: None,
                plain: None,
                instrumental: placeholder.is_some_and(|(_, inst)| inst),
                source,
                promo: Some(mark),
            }),
            (None, None) => None,
        }
    }

    /// The text that's searched: the plain words.
    pub fn search_text(&self) -> Option<&str> {
        self.plain.as_deref().filter(|p| !p.trim().is_empty())
    }
}

/// Said by lyrics sites in place of the full words: the rest is only an excerpt.
const EXCERPT_NOTICES: [&str; 1] = ["we are not licensed to display the full lyrics"];

/// A watermark is a few short lines at most; real lyrics are many.
const MAX_PROMO_LINES: usize = 4;
/// A line of the watermark that isn't a link may carry a short label
/// ("Downloaded from", "PMEDIA"); more real words than this means lyrics.
const PROMO_LABEL_WORDS: usize = 3;

/// A release group's watermark instead of the song's words: PMEDIA and others
/// stamp a Telegram or web link (for example `www.t.me/pmedia_music`) into the
/// lyrics tag or a `.lrc` file. Returns the text when the whole thing is only
/// such a watermark (every line is a link or a short label and at least one
/// link is present), so it can be shown as a problem while the lyrics count as
/// none and are looked up afresh. Real lyrics, even with a trailing credit
/// line, are not a watermark (their lines have words and no link).
pub fn promo_watermark(text: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() || lines.len() > MAX_PROMO_LINES {
        return None;
    }
    let mut has_link = false;
    for line in &lines {
        if line.split_whitespace().any(is_link_token) {
            has_link = true;
        } else if line.split_whitespace().count() > PROMO_LABEL_WORDS {
            return None;
        }
    }
    has_link.then(|| lines.join(" "))
}

/// A token that is a web link, a Telegram link or an `@handle`.
fn is_link_token(token: &str) -> bool {
    let t = token
        .to_ascii_lowercase()
        .trim_matches(|c: char| {
            matches!(
                c,
                '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'' | ',' | '|' | '•' | '*' | '.'
            )
        })
        .to_owned();
    if t.len() < 2 {
        return false;
    }
    if t.contains("t.me") || t.contains("://") || t.contains("telegram") || t.starts_with("www.") {
        return true;
    }
    if t.starts_with('@') && t[1..].chars().any(|c| c.is_ascii_alphanumeric()) {
        return true;
    }
    // A bare domain like "site.me/x": a name, a dot, a known ending.
    let host = t.split('/').next().unwrap_or(&t);
    host.rsplit_once('.').is_some_and(|(name, tld)| {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            && matches!(
                tld,
                "me" | "com" | "net" | "org" | "ru" | "io" | "co" | "tv" | "info" | "biz" | "cc"
            )
    })
}

/// Placeholder words some taggers leave in the lyrics field when a song has
/// none; matched only when they are the whole of the text, so a `(Instrumental)`
/// line inside real lyrics stays.
const PLACEHOLDERS: [&str; 7] = [
    "instrumental",
    "no lyrics",
    "no lyric",
    "no lyrics available",
    "lyrics not available",
    "lyrics unavailable",
    "lyrics not found",
];

/// A line of a scraper's or ad network's code (what lyrics sites embed next to
/// the words): none of these ever appear in a song's own words.
fn is_script_line(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    [
        "<script",
        "adunit_id",
        "div_id",
        "googletag",
        "musixmatch",
        "lyricfind",
        "pagead",
        "document.getelement",
        "function()",
    ]
    .iter()
    .any(|s| l.contains(s))
}

/// When the whole text is only a stand-in for absent lyrics: the placeholder as
/// written, and whether it marks the song an instrumental.
fn placeholder(text: &str) -> Option<(String, bool)> {
    let t = text.trim();
    if t.is_empty() || t.lines().nth(1).is_some() {
        return None;
    }
    let key = t
        .trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | '.' | '!' | '*' | ' '))
        .to_ascii_lowercase();
    PLACEHOLDERS
        .contains(&key.as_str())
        .then(|| (t.to_owned(), key == "instrumental"))
}

/// Text put on one line and cut to `max` characters, with an ellipsis when cut.
fn shorten(text: &str, max: usize) -> String {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= max {
        return t;
    }
    let cut: String = t.chars().take(max).collect();
    format!("{}...", cut.trim_end())
}

/// Plain lyrics as tagging tools copied them off web pages: scripts, HTML tags,
/// wiki templates and entities taken out, `<br>` kept as a line break. An
/// excerpt (a site saying it can't show the rest) counts as no lyrics, so the
/// online lookup may find the whole song. None when nothing's left.
pub fn clean(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    if EXCERPT_NOTICES.iter().any(|n| lower.contains(n)) {
        return None;
    }
    if !text.contains(['<', '&', '{']) {
        return Some(text.to_owned());
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['<', '&', '{']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(after) = skip_markup(rest, &mut out) {
            rest = after;
        } else {
            let c = rest.chars().next().unwrap_or('<');
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out.push_str(rest);
    // What tags leave behind: "[]" from "[<span>]", spaces before line ends,
    // and runs of blank lines.
    let out = out.replace("[]", "");
    let mut lines: Vec<&str> = Vec::new();
    for line in out.lines().map(str::trim_end) {
        if line.is_empty() && lines.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let joined = lines.join("\n");
    (!joined.trim().is_empty()).then_some(joined)
}

/// Markup at the start of `text`: what it leaves in `out` (a line break for
/// `<br>`, the character for an entity), and the text after it. None when
/// it isn't markup, so the character stays.
fn skip_markup<'a>(text: &'a str, out: &mut String) -> Option<&'a str> {
    if let Some(inner) = text.strip_prefix("{{") {
        let end = inner.find("}}")?;
        return Some(&inner[end + 2..]);
    }
    if let Some(entity) = text.strip_prefix('&') {
        let end = entity.find(';').filter(|&e| e <= 8)?;
        let name = &entity[..end];
        let c = match name {
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            "lt" => '<',
            "gt" => '>',
            "nbsp" => ' ',
            _ => {
                let code = match name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => name.strip_prefix('#')?.parse().ok()?,
                };
                char::from_u32(code)?
            }
        };
        out.push(c);
        return Some(&entity[end + 1..]);
    }
    let inner = text.strip_prefix('<')?;
    let name: String = inner
        .trim_start_matches('/')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    // Not a tag ("<3", "< and >"): leave it.
    if name.is_empty() && !inner.starts_with('!') {
        return None;
    }
    let close = inner.find('>')?;
    let after = &inner[close + 1..];
    if name == "br" || name == "p" || name == "div" {
        out.push('\n');
    }
    // Everything up to the closing tag goes for these.
    if matches!(name.as_str(), "script" | "style" | "noscript") && !inner.starts_with('/') {
        let closing = format!("</{name}");
        let lower = after.to_ascii_lowercase();
        let end = lower.find(&closing)?;
        let tail = &after[end..];
        return Some(tail.find('>').map_or("", |e| &tail[e + 1..]));
    }
    Some(after)
}

/// `[mm:ss]`, `[mm:ss.x]`, `[mm:ss.xx]` or `[mm:ss.xxx]` (also with `:` before
/// the fraction), as milliseconds.
pub(crate) fn timestamp(tag: &str) -> Option<u64> {
    let (minutes, rest) = tag.split_once(':')?;
    let minutes: u64 = minutes.trim().parse().ok()?;
    let (seconds, fraction) = match rest.find(['.', ':']) {
        Some(i) => (&rest[..i], &rest[i + 1..]),
        None => (rest, ""),
    };
    let seconds: u64 = seconds.trim().parse().ok()?;
    if seconds >= 60 || !fraction.chars().all(|c| c.is_ascii_digit()) || fraction.len() > 3 {
        return None;
    }
    let fraction_ms = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<u64>().ok()? * 100,
        2 => fraction.parse::<u64>().ok()? * 10,
        _ => fraction.parse::<u64>().ok()?,
    };
    Some(minutes * 60_000 + seconds * 1000 + fraction_ms)
}

/// Splits a line's leading `[...]` tags from its words.
pub(crate) fn leading_tags(line: &str) -> (Vec<&str>, &str) {
    let mut tags = Vec::new();
    let mut rest = line.trim_start();
    while let Some(after) = rest.strip_prefix('[') {
        let Some(end) = after.find(']') else { break };
        tags.push(&after[..end]);
        rest = after[end + 1..].trim_start();
    }
    (tags, rest)
}

/// True if the text is LRC: some line starts with a timestamp.
pub fn is_timed(text: &str) -> bool {
    text.lines()
        .any(|line| leading_tags(line).0.iter().any(|t| timestamp(t).is_some()))
}

/// Timed lines in order. A line with several timestamps (a repeated chorus)
/// appears at each; `[offset:+250]` moves every line earlier by 250 ms, as
/// the format says; other tags (`[ar:...]`) are skipped, and so are words
/// inside `<...>` timings of enhanced LRC.
pub fn parse(text: &str) -> Vec<Line> {
    let mut offset: i64 = 0;
    let mut lines = Vec::new();
    for raw in text.lines() {
        let (tags, words) = leading_tags(raw);
        let mut times = Vec::new();
        for tag in tags {
            if let Some(ms) = timestamp(tag) {
                times.push(ms);
            } else if let Some(value) = tag.strip_prefix("offset:") {
                offset = value.trim().parse().unwrap_or(0);
            }
        }
        if times.is_empty() {
            continue;
        }
        let words = strip_word_timings(words);
        for ms in times {
            lines.push(Line {
                ms,
                text: words.clone(),
            });
        }
    }
    for line in &mut lines {
        line.ms = (line.ms as i64 - offset).max(0) as u64;
    }
    lines.sort_by_key(|l| l.ms);
    lines
}

/// Enhanced LRC times each word as `<01:02.50>`; only the words are kept.
fn strip_word_timings(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    let mut rest = words;
    while let Some(start) = rest.find('<') {
        match rest[start..].find('>') {
            Some(end) if timestamp(&rest[start + 1..start + end]).is_some() => {
                out.push_str(&rest[..start]);
                rest = &rest[start + end + 1..];
            }
            _ => {
                out.push_str(&rest[..=start]);
                rest = &rest[start + 1..];
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words of LRC text, one line each, without times or tags; each
/// repeated line once, where it first comes.
pub fn plain_of(text: &str) -> String {
    let mut out = Vec::new();
    for raw in text.lines() {
        let (tags, words) = leading_tags(raw);
        let timed = tags.iter().any(|t| timestamp(t).is_some());
        if !timed && !tags.is_empty() {
            continue;
        }
        out.push(strip_word_timings(words));
    }
    out.join("\n").trim().to_owned()
}

/// The `.lrc` file beside a song: same name, `.lrc` or `.LRC`.
pub fn sidecar(song: &Path) -> Option<PathBuf> {
    ["lrc", "LRC"]
        .into_iter()
        .map(|ext| song.with_extension(ext))
        .find(|p| p.is_file())
}

/// Lyrics on disk: the `.lrc` beside the song first, then its tags (timed
/// ones before plain). Reads files only. Real lyrics win over a watermark
/// wherever both turn up, so the watermark is only returned when it's all
/// there is.
pub fn local(song: &Path) -> Option<Found> {
    let mut promo: Option<Found> = None;
    if let Some(found) = sidecar(song)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| Found::from_text(&String::from_utf8_lossy(&bytes), Source::Lrc))
    {
        if found.promo.is_none() {
            return Some(found);
        }
        promo = Some(found);
    }
    let file = std::panic::catch_unwind(|| crate::tag_repair::read(song))
        .ok()?
        .ok()?;
    let mut texts: Vec<String> = Vec::new();
    for tag in file.tags() {
        for key in [ItemKey::Lyrics, ItemKey::UnsyncLyrics] {
            if let Some(text) = tag.get_string(key) {
                texts.push(text.to_owned());
            }
        }
    }
    // Timed text wins over plain when a file has both.
    texts.sort_by_key(|t| !is_timed(t));
    for text in &texts {
        if let Some(found) = Found::from_text(text, Source::File) {
            if found.promo.is_none() {
                return Some(found);
            }
            promo.get_or_insert(found);
        }
    }
    promo
}

/// What a file's lyrics field holds once any junk is taken out, for cleaning
/// the file: the words to keep (None when it was only junk) and a short note of
/// the junk (None when the text was only the song's words).
pub struct Cleaned {
    pub kept: Option<String>,
    pub junk: Option<String>,
    /// True when the junk was an "Instrumental" placeholder, so the song can be
    /// marked an instrumental once the placeholder is taken out.
    pub instrumental: bool,
}

/// Separates the song's words from any junk around them in a lyrics tag or
/// `.lrc` body (a scraper's web page code, a watermark, a placeholder).
pub fn clean_junk(text: &str) -> Cleaned {
    match Found::from_text(text, Source::File) {
        None => Cleaned {
            kept: None,
            junk: None,
            instrumental: false,
        },
        Some(f) => Cleaned {
            kept: f.synced.or(f.plain),
            junk: f.promo,
            instrumental: f.instrumental,
        },
    }
}

/// What an export file holds: the timed LRC when there is one, otherwise
/// the plain words.
pub fn export_text(synced: Option<&str>, plain: Option<&str>) -> Option<String> {
    synced
        .or(plain)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| format!("{t}\n"))
}

/// What to ask LRCLIB for.
pub struct Query<'a> {
    pub artist: &'a str,
    pub title: &'a str,
    pub album: Option<&'a str>,
    pub duration_ms: Option<i64>,
}

/// A lookup that failed (network, or LRCLIB having trouble), as opposed to
/// LRCLIB not knowing the song.
#[derive(Debug, thiserror::Error)]
#[error("LRCLIB lookup failed: {0}")]
pub struct LookupError(String);

#[derive(Deserialize)]
struct LrclibSong {
    #[serde(rename = "plainLyrics")]
    plain: Option<String>,
    #[serde(rename = "syncedLyrics")]
    synced: Option<String>,
    #[serde(default)]
    instrumental: bool,
}

/// Talks to LRCLIB. Ask it one song at a time; it's a free service.
pub struct Lrclib {
    client: reqwest::Client,
}

impl Lrclib {
    pub fn new() -> Result<Lrclib, LookupError> {
        // reqwest is built without a default TLS provider; use ring.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .user_agent(concat!(
                "DJINN/",
                env!("CARGO_PKG_VERSION"),
                " (https://github.com/jmarasch/DJINN)"
            ))
            .timeout(Duration::from_secs(20))
            .redirect(crate::fetch::redirects())
            .build()
            .map_err(|e| LookupError(e.to_string()))?;
        Ok(Lrclib { client })
    }

    /// The song's lyrics, `None` if LRCLIB doesn't have them. Matching uses
    /// artist, title, album and length (within a couple of seconds), so a
    /// different version of a song isn't timed wrong.
    pub async fn get(&self, query: &Query<'_>) -> Result<Option<Found>, LookupError> {
        let mut params = vec![
            ("artist_name", query.artist.to_owned()),
            ("track_name", query.title.to_owned()),
        ];
        if let Some(album) = query.album.filter(|a| !a.is_empty()) {
            params.push(("album_name", album.to_owned()));
        }
        // LRCLIB answers 400 unless the length is 1 to 3600 seconds, so a
        // longer one (a DJ mix) is left out, as is a zero.
        if let Some(secs) = query
            .duration_ms
            .map(|ms| (ms + 500) / 1000)
            .filter(|s| (1..=3600).contains(s))
        {
            params.push(("duration", secs.to_string()));
        }
        let response = self
            .client
            .get("https://lrclib.net/api/get")
            .query(&params)
            .send()
            .await
            .map_err(|e| LookupError(e.to_string()))?;
        let status = response.status();
        // A 400 means LRCLIB won't take this one song's details; it counts as
        // "doesn't know" so one odd song can't hold up all the others.
        if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::BAD_REQUEST {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(LookupError(format!("status {status}")));
        }
        let song: LrclibSong = response
            .json()
            .await
            .map_err(|e| LookupError(e.to_string()))?;
        if song.instrumental {
            return Ok(Some(Found {
                synced: None,
                plain: None,
                instrumental: true,
                source: Source::Lrclib,
                promo: None,
            }));
        }
        let synced = song.synced.filter(|s| is_timed(s));
        let plain = song
            .plain
            .filter(|p| !p.trim().is_empty())
            .or_else(|| synced.as_deref().map(plain_of));
        if synced.is_none() && plain.is_none() {
            return Ok(None);
        }
        Ok(Some(Found {
            synced,
            plain,
            instrumental: false,
            source: Source::Lrclib,
            promo: None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_take_every_common_form() {
        assert_eq!(timestamp("01:02"), Some(62_000));
        assert_eq!(timestamp("01:02.5"), Some(62_500));
        assert_eq!(timestamp("01:02.50"), Some(62_500));
        assert_eq!(timestamp("01:02.505"), Some(62_505));
        assert_eq!(timestamp("01:02:50"), Some(62_500));
        assert_eq!(timestamp("12:00.00"), Some(720_000));
        assert_eq!(timestamp("ar:Queen"), None);
        assert_eq!(timestamp("01:75"), None);
    }

    #[test]
    fn lines_come_in_order_with_repeats_and_offset() {
        let lrc = "[ar:Band]\n[ti:Song]\n[offset:+500]\n\
                   [00:10.00]First line\n\
                   [00:20.00][00:40.00]Chorus\n\
                   [00:30.00]  Second   verse \n\
                   no time here\n";
        let lines = parse(lrc);
        let got: Vec<(u64, &str)> = lines.iter().map(|l| (l.ms, l.text.as_str())).collect();
        assert_eq!(
            got,
            vec![
                (9_500, "First line"),
                (19_500, "Chorus"),
                (29_500, "Second verse"),
                (39_500, "Chorus"),
            ]
        );
    }

    #[test]
    fn a_negative_offset_moves_lines_later_and_none_go_below_zero() {
        let lines = parse("[offset:-1000]\n[00:00.50]Hi\n");
        assert_eq!(lines[0].ms, 1_500);
        let lines = parse("[offset:2000]\n[00:01.00]Hi\n");
        assert_eq!(lines[0].ms, 0);
    }

    #[test]
    fn enhanced_word_timings_are_dropped() {
        let lines = parse("[00:01.00]<00:01.00>Hello <00:01.50>there <b>bold</b>\n");
        assert_eq!(lines[0].text, "Hello there <b>bold</b>");
    }

    #[test]
    fn plain_text_is_the_words_without_tags() {
        let lrc = "[ar:Band]\n[00:01.00]One\n[00:02.00][00:05.00]Two\n\n[00:03.00]Three";
        assert_eq!(plain_of(lrc), "One\nTwo\n\nThree");
        assert!(is_timed(lrc));
        assert!(!is_timed("Just words\nNo times [here]"));
    }

    #[test]
    fn text_sorts_into_timed_or_plain() {
        let timed = Found::from_text("\u{feff}[00:01.00]Hi\n", Source::Lrc).unwrap();
        assert_eq!(timed.synced.as_deref(), Some("[00:01.00]Hi"));
        assert_eq!(timed.plain.as_deref(), Some("Hi"));
        let plain = Found::from_text("Hi\nthere", Source::File).unwrap();
        assert_eq!(
            (plain.synced, plain.plain.as_deref()),
            (None, Some("Hi\nthere"))
        );
        assert!(Found::from_text("  \n ", Source::File).is_none());
    }

    #[test]
    fn a_sidecar_lrc_is_found_beside_the_song() {
        let dir = std::env::temp_dir().join(format!("djinn-lyrics-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("01 Song.flac");
        std::fs::write(&song, b"not really audio").unwrap();
        assert!(local(&song).is_none());
        std::fs::write(dir.join("01 Song.lrc"), "[00:01.00]Hello\n").unwrap();
        let found = local(&song).unwrap();
        assert_eq!(found.source, Source::Lrc);
        assert_eq!(found.plain.as_deref(), Some("Hello"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn web_page_leftovers_are_cleaned_from_plain_lyrics() {
        let script = "<script>(function() {var s=document.getElementsByTagName(\"script\")[0];})();</script>Parlami\nIl tuo silenzio";
        assert_eq!(clean(script).as_deref(), Some("Parlami\nIl tuo silenzio"));
        assert_eq!(
            clean("One<br>Two<br />Three &amp; four &#39;five&#x27;").as_deref(),
            Some("One\nTwo\nThree & four 'five'"),
        );
        assert_eq!(
            clean("{{Covered\n|a1 = Someone\n}}\n\n<noscript>.lyricbox{display:none}</noscript>\nWords").as_deref(),
            Some("Words"),
        );
        // Not markup: kept as written.
        assert_eq!(
            clean("I <3 you, a < b & c {x}").as_deref(),
            Some("I <3 you, a < b & c {x}")
        );
        assert_eq!(clean("<script>only()</script>"), None);
    }

    #[test]
    fn a_site_excerpt_counts_as_no_lyrics() {
        let excerpt = "Hide you[...]\n\nUnfortunately, we are not licensed to display the full lyrics for this song at the moment. Until then, how about a ?[<span style=\"font-size:80%;\">]";
        assert_eq!(clean(excerpt), None);
        assert_eq!(Found::from_text(excerpt, Source::File), None);
    }

    #[test]
    fn a_release_group_watermark_counts_as_no_lyrics() {
        // The real PMEDIA case: one bare link line.
        assert_eq!(
            promo_watermark("www.t.me/pmedia_music").as_deref(),
            Some("www.t.me/pmedia_music")
        );
        // A short label line beside the link is still a watermark.
        assert_eq!(
            promo_watermark("Downloaded from\nwww.t.me/pmedia_music").as_deref(),
            Some("Downloaded from www.t.me/pmedia_music")
        );
        assert!(promo_watermark("https://t.me/somepack\n@somepack").is_some());
        assert!(promo_watermark("Join us: site.me/x").is_some());
        // Real lyrics are not a watermark, even with a trailing credit line.
        assert_eq!(
            promo_watermark("Is this the real life\nIs this just fantasy\nCaught in a landslide"),
            None
        );
        assert_eq!(
            promo_watermark("I walk this road alone tonight\nwww.lyrics.com"),
            None
        );
        // No link at all: not a watermark.
        assert_eq!(promo_watermark("Hey\nHo\nLet's go"), None);
        // Read as a promo marker with no words.
        let found = Found::from_text("www.t.me/pmedia_music", Source::File).unwrap();
        assert_eq!(
            (found.synced, found.plain, found.promo.as_deref()),
            (None, None, Some("www.t.me/pmedia_music"))
        );
    }

    #[test]
    fn junk_in_the_lyrics_field_is_taken_out_and_flagged() {
        // An ad/scraper script pasted in front of the real words: the words are
        // kept, and the file is flagged so the junk can be cleaned out.
        let text =
            "<script>(function() {var opts = {artist: \"Band\",adunit_id: 393};})();</script>\n\
                    and the melody feels like it's trapped inside\nall I need is a bit of light";
        let found = Found::from_text(text, Source::File).unwrap();
        assert_eq!(
            found.plain.as_deref(),
            Some("and the melody feels like it's trapped inside\nall I need is a bit of light")
        );
        assert!(found
            .promo
            .as_deref()
            .is_some_and(|p| p.contains("web page code")));
        assert!(!found.instrumental);

        // A script with nothing after it: no words, flagged.
        let only =
            Found::from_text("<script>var opts={adunit_id:1};</script>", Source::File).unwrap();
        assert_eq!((only.synced, only.plain), (None, None));
        assert!(only.promo.is_some());

        // A bare lyrics-site address as the whole tag: no words, flagged.
        let site = Found::from_text("hiphopa.net", Source::File).unwrap();
        assert_eq!((site.synced.is_none(), site.plain.is_none()), (true, true));
        assert_eq!(site.promo.as_deref(), Some("hiphopa.net"));

        // An "Instrumental" placeholder: no words, flagged, marked instrumental.
        for p in ["Instrumental", "(Instrumental)", "instrumental"] {
            let f = Found::from_text(p, Source::File).unwrap();
            assert_eq!((f.synced, f.plain), (None, None));
            assert!(f.instrumental, "{p}");
            assert!(f.promo.is_some(), "{p}");
        }
        // "No lyrics" placeholder: no words, flagged, not instrumental.
        let none = Found::from_text("No lyrics available", Source::File).unwrap();
        assert!(none.plain.is_none() && !none.instrumental && none.promo.is_some());

        // A "(Instrumental)" line inside real lyrics stays and isn't junk.
        let within = Found::from_text(
            "(Instrumental)\nTequila\n(Instrumental)\nTequila!",
            Source::File,
        )
        .unwrap();
        assert_eq!(
            within.plain.as_deref(),
            Some("(Instrumental)\nTequila\n(Instrumental)\nTequila!")
        );
        assert!(within.promo.is_none());

        // Ordinary lyrics are untouched and unflagged.
        let clean =
            Found::from_text("Is this the real life\nIs this just fantasy", Source::File).unwrap();
        assert!(clean.promo.is_none() && clean.plain.is_some());
    }

    #[test]
    fn export_prefers_timed_text() {
        assert_eq!(
            export_text(Some("[00:01.00]Hi"), Some("Hi")).as_deref(),
            Some("[00:01.00]Hi\n")
        );
        assert_eq!(export_text(None, Some("Hi ")).as_deref(), Some("Hi\n"));
        assert_eq!(export_text(None, Some("  ")), None);
    }
}
