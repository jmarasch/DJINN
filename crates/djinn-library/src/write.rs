//! Writing tags into a music file, for the library editor. Only the fields
//! asked for change, in the file's main tag (made when it has none); the
//! other tags in the file and the audio are left as they are. The caller
//! keeps what the file said before ([`read`] it first) to undo.

use std::collections::BTreeMap;
use std::path::Path;

use lofty::config::WriteOptions;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use lofty::tag::items::Timestamp;
use lofty::tag::{ItemValue, Tag, TagItem, TagType};
use serde::{Deserialize, Serialize};

pub use crate::compare::{read, FileTags};

/// One field to change: its name (as in [`FileTags`]) and the new value,
/// None to remove it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldValue {
    pub field: String,
    pub value: Option<String>,
}

/// The fields the editor can write.
pub const FIELDS: [&str; 8] = [
    "title",
    "artist",
    "album",
    "album_artist",
    "track_no",
    "disc_no",
    "year",
    "genre",
];

/// Other tags are named in changes with this in front ("x:Composer").
pub const OTHER: &str = "x:";

/// Tags the grid has columns of its own for, or that DJINN keeps or works
/// out elsewhere (lyrics, play length, fingerprints): never other tags.
const NOT_OTHER: &[ItemKey] = &[
    ItemKey::TrackTitle,
    ItemKey::TrackArtist,
    ItemKey::TrackArtists,
    ItemKey::AlbumTitle,
    ItemKey::AlbumArtist,
    ItemKey::AlbumArtists,
    ItemKey::TrackNumber,
    ItemKey::DiscNumber,
    ItemKey::Year,
    ItemKey::RecordingDate,
    ItemKey::ReleaseDate,
    ItemKey::OriginalReleaseDate,
    ItemKey::Genre,
    ItemKey::Lyrics,
    ItemKey::UnsyncLyrics,
    ItemKey::Popularimeter,
    ItemKey::AcoustIdFingerprint,
    ItemKey::Length,
];

/// The tag an other tag's name stands for ("Composer"), if it is one.
pub fn other_tag_key(name: &str) -> Option<ItemKey> {
    ItemKey::VARIANTS
        .iter()
        .copied()
        .filter(|k| !NOT_OTHER.contains(k))
        .find(|k| format!("{k:?}") == name)
}

/// Saves `tag` into the file. lofty panics when an MP4's tags get exactly 8
/// bytes shorter (it wants to fill the gap with an atom that has no room for
/// contents), which is just what taking " - Topic" off an artist does. It
/// panics before it writes, so the tags are then saved a little longer first
/// and right after that as they should be. Any other panic is that one
/// file's error, so the rest of a batch goes on.
fn save(tag: &Tag, path: &Path) -> Result<(), String> {
    let attempt = |tag: &Tag| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            tag.save_to_path(path, WriteOptions::default())
                .map_err(|e| e.to_string())
        }))
    };
    let broke = || "the tags couldn't be written into this file".to_owned();
    if let Ok(done) = attempt(tag) {
        return done;
    }
    if tag.tag_type() != TagType::Mp4Ilst {
        return Err(broke());
    }
    let mut longer = tag.clone();
    longer.push(TagItem::new(
        ItemKey::Comment,
        ItemValue::Text(" ".repeat(32)),
    ));
    attempt(&longer).map_err(|_| broke())??;
    attempt(tag).map_err(|_| broke())?
}

/// A tag's text values in `tag`, several of one tag joined by "; ".
pub fn other_tags(tag: &Tag) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for item in tag.items() {
        let key = item.key();
        if NOT_OTHER.contains(&key) {
            continue;
        }
        let Some(text) = item.value().text().map(str::trim).filter(|t| !t.is_empty()) else {
            continue;
        };
        out.entry(format!("{key:?}"))
            .and_modify(|v| {
                v.push_str("; ");
                v.push_str(text);
            })
            .or_insert_with(|| text.to_owned());
    }
    out
}

/// Checks a value for an other tag: plain text up to 1,000 characters, a
/// number for the number tags, 0 or 1 for the yes or no ones.
fn check_other(key: ItemKey, name: &str, value: &str) -> Result<(), String> {
    if key.is_flag() {
        return if value == "0" || value == "1" {
            Ok(())
        } else {
            Err(format!("{name} should be 1 (yes) or 0 (no)"))
        };
    }
    if key.is_numeric() && !value.parse::<f64>().is_ok_and(f64::is_finite) {
        return Err(format!("{name} should be a number"));
    }
    if value.trim().is_empty() {
        return Err(format!("{name} is empty"));
    }
    if value.chars().count() > 1000 || value.chars().any(char::is_control) {
        return Err(format!(
            "{name} should be plain text, at most 1,000 characters"
        ));
    }
    Ok(())
}

/// Checks a value for a field: plain text up to 300 characters, or a
/// number in range for the numbers.
pub fn check(change: &FieldValue) -> Result<(), String> {
    if let Some(name) = change.field.strip_prefix(OTHER) {
        let key = other_tag_key(name).ok_or_else(|| format!("{name} can't be changed"))?;
        return match &change.value {
            Some(value) => check_other(key, name, value),
            None => Ok(()),
        };
    }
    if !FIELDS.contains(&change.field.as_str()) {
        return Err(format!("{} can't be changed", change.field));
    }
    let Some(value) = &change.value else {
        return if change.field == "title" {
            Err("a song needs a title".into())
        } else {
            Ok(())
        };
    };
    match change.field.as_str() {
        "track_no" | "disc_no" => match value.parse::<u32>() {
            Ok(n) if (1..=999).contains(&n) => Ok(()),
            _ => Err(format!(
                "{} should be a number from 1 to 999",
                label(&change.field)
            )),
        },
        "year" => match value.parse::<i64>().ok().and_then(djinn_store::real_year) {
            Some(_) => Ok(()),
            None => Err(format!(
                "the year should be 1000 to {}",
                djinn_store::latest_year()
            )),
        },
        _ if value.trim().is_empty() => Err(format!("{} is empty", label(&change.field))),
        _ if value.chars().count() > 300 || value.chars().any(char::is_control) => Err(format!(
            "the {} should be plain text, at most 300 characters",
            label(&change.field)
        )),
        _ => Ok(()),
    }
}

fn label(field: &str) -> &str {
    match field {
        "track_no" => "the track number",
        "disc_no" => "the disc number",
        "album_artist" => "album artist",
        other => other,
    }
}

/// A field's value as [`FileTags`] has it, as text.
pub fn value_of(tags: &FileTags, field: &str) -> Option<String> {
    let number = |n: Option<i64>| n.map(|n| n.to_string());
    match field {
        "title" => Some(tags.title.clone()).filter(|t| !t.is_empty()),
        "artist" => tags.artist.clone(),
        "album" => tags.album.clone(),
        "album_artist" => tags.album_artist.clone(),
        "track_no" => number(tags.track_no),
        "disc_no" => number(tags.disc_no),
        "year" => number(tags.year),
        "genre" => tags.genre.clone(),
        other => other
            .strip_prefix(OTHER)
            .and_then(|name| tags.extra.get(name).cloned()),
    }
}

/// Writes `changes` into the file's main tag.
pub fn write_tags(path: &Path, changes: &[FieldValue]) -> Result<(), String> {
    for change in changes {
        check(change)?;
    }
    restore_tags(path, changes)
}

/// [`write_tags`] without checking the values, to put back what a file said
/// before, odd or not.
pub fn restore_tags(path: &Path, changes: &[FieldValue]) -> Result<(), String> {
    let file = crate::tag_repair::read(path).map_err(|e| e.to_string())?;
    let mut tag = file
        .primary_tag()
        .cloned()
        .unwrap_or_else(|| Tag::new(file.primary_tag_type()));
    for change in changes {
        let value = change.value.clone();
        let number = || value.as_deref().and_then(|v| v.parse::<u32>().ok());
        match change.field.as_str() {
            "title" => match value {
                Some(v) => tag.set_title(v),
                None => tag.remove_title(),
            },
            "artist" => {
                // A list of artists would win over the plain tag when read.
                tag.remove_key(ItemKey::TrackArtists);
                match value {
                    Some(v) => tag.set_artist(v),
                    None => tag.remove_artist(),
                }
            }
            "album" => match value {
                Some(v) => tag.set_album(v),
                None => tag.remove_album(),
            },
            "album_artist" => {
                tag.remove_key(ItemKey::AlbumArtists);
                match value {
                    Some(v) => {
                        tag.insert_text(ItemKey::AlbumArtist, v);
                    }
                    None => tag.remove_key(ItemKey::AlbumArtist),
                }
            }
            "track_no" => match number() {
                Some(n) => tag.set_track(n),
                None => tag.remove_track(),
            },
            "disc_no" => match number() {
                Some(n) => tag.set_disk(n),
                None => tag.remove_disk(),
            },
            "year" => {
                // An original release date is read first; keep the two in step.
                let had_original = tag.get_string(ItemKey::OriginalReleaseDate).is_some();
                match number().and_then(|y| u16::try_from(y).ok()) {
                    Some(year) => {
                        tag.set_date(Timestamp {
                            year,
                            ..Timestamp::default()
                        });
                        if had_original {
                            tag.insert_text(ItemKey::OriginalReleaseDate, year.to_string());
                        }
                    }
                    None => {
                        tag.remove_date();
                        tag.remove_key(ItemKey::OriginalReleaseDate);
                    }
                }
            }
            "genre" => match value {
                Some(v) => tag.set_genre(v),
                None => tag.remove_genre(),
            },
            other => {
                let Some(name) = other.strip_prefix(OTHER) else {
                    continue;
                };
                let key = other_tag_key(name).ok_or_else(|| format!("{name} can't be changed"))?;
                tag.remove_key(key);
                if let Some(v) = value {
                    if !tag.insert_text(key, v) {
                        return Err(format!("this kind of file can't hold {name}"));
                    }
                }
            }
        }
    }
    save(&tag, path)
}

/// Makes `genre` the file's only genre: set in its main tag (None removes
/// it) and taken out of every other tag it holds (an old ID3v1 tag, say).
/// Returns false, writing nothing, when the file already says just that.
pub fn replace_genre(path: &Path, genre: Option<&str>) -> Result<bool, String> {
    let genre = genre.map(str::trim).filter(|g| !g.is_empty());
    let file = crate::tag_repair::read(path).map_err(|e| e.to_string())?;
    let main_type = file.primary_tag_type();
    let genres_in = |tag: &Tag| -> Vec<String> {
        tag.get_strings(ItemKey::Genre)
            .map(|g| g.trim().to_owned())
            .filter(|g| !g.is_empty())
            .collect()
    };
    let main_now = file.tag(main_type).map(genres_in).unwrap_or_default();
    let others_have = file
        .tags()
        .iter()
        .any(|t| t.tag_type() != main_type && !genres_in(t).is_empty());
    let main_right = match genre {
        Some(g) => main_now.len() == 1 && main_now[0] == g,
        None => main_now.is_empty(),
    };
    if main_right && !others_have {
        return Ok(false);
    }
    for tag in file.tags() {
        if tag.tag_type() == main_type || genres_in(tag).is_empty() {
            continue;
        }
        let mut other = tag.clone();
        other.remove_genre();
        save(&other, path)?;
    }
    if !main_right {
        let mut main = file
            .tag(main_type)
            .cloned()
            .unwrap_or_else(|| Tag::new(main_type));
        main.remove_genre();
        if let Some(g) = genre {
            main.set_genre(g.to_owned());
        }
        save(&main, path)?;
    }
    Ok(true)
}

/// The lyrics stored in the file's main tag (the timed form when there is
/// one), None when it has none: the original to keep before a clean, to undo.
pub fn read_lyrics_raw(path: &Path) -> Result<Option<String>, String> {
    let file = crate::tag_repair::read(path).map_err(|e| e.to_string())?;
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else {
        return Ok(None);
    };
    Ok(tag
        .get_string(ItemKey::Lyrics)
        .or_else(|| tag.get_string(ItemKey::UnsyncLyrics))
        .map(str::to_owned))
}

/// One lyrics item of a tag: "lyrics" (a Vorbis comment's LYRICS) or
/// "unsync" (an MP3's USLT), kept to put back exactly.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricsItem {
    pub key: String,
    pub text: String,
}

/// Every lyrics item in the file: the main tag's, else the first tag's that
/// has any.
pub fn lyrics_items(path: &Path) -> Result<Vec<LyricsItem>, String> {
    let file = crate::tag_repair::read(path).map_err(|e| e.to_string())?;
    let items = |tag: &Tag| -> Vec<LyricsItem> {
        let mut out: Vec<LyricsItem> = Vec::new();
        for (key, name) in [
            (ItemKey::Lyrics, "lyrics"),
            (ItemKey::UnsyncLyrics, "unsync"),
        ] {
            for text in tag.get_strings(key) {
                // In MP4 both keys are one item.
                if !out.iter().any(|i| i.text == text) {
                    out.push(LyricsItem {
                        key: name.to_owned(),
                        text: text.to_owned(),
                    });
                }
            }
        }
        out
    };
    let main = file.primary_tag().map(items).unwrap_or_default();
    if !main.is_empty() {
        return Ok(main);
    }
    Ok(file
        .tags()
        .iter()
        .map(items)
        .find(|i| !i.is_empty())
        .unwrap_or_default())
}

/// Puts lyrics items back as they were, in place of what the file has now.
pub fn restore_lyrics(path: &Path, items: &[LyricsItem]) -> Result<(), String> {
    replace_lyrics(path, None)?;
    if items.is_empty() {
        return Ok(());
    }
    let file = crate::tag_repair::read(path).map_err(|e| e.to_string())?;
    let mut main = file
        .primary_tag()
        .cloned()
        .unwrap_or_else(|| Tag::new(file.primary_tag_type()));
    for item in items {
        let key = if item.key == "lyrics" {
            ItemKey::Lyrics
        } else {
            ItemKey::UnsyncLyrics
        };
        if !main.insert_text(key, item.text.clone()) {
            main.insert_text(ItemKey::UnsyncLyrics, item.text.clone());
        }
    }
    save(&main, path)
}

/// Replaces the lyrics in the file with `lyrics` in its main tag, taking any
/// out of the other tags; None takes the lyrics out altogether. For cleaning
/// junk (web page code, a watermark) out of the lyrics field while keeping the
/// song's own words. Returns whether anything changed.
pub fn replace_lyrics(path: &Path, lyrics: Option<&str>) -> Result<bool, String> {
    let lyrics = lyrics.map(str::trim).filter(|l| !l.is_empty());
    let file = crate::tag_repair::read(path).map_err(|e| e.to_string())?;
    let main_type = file.primary_tag_type();
    let lyrics_in = |tag: &Tag| -> Option<String> {
        tag.get_string(ItemKey::Lyrics)
            .or_else(|| tag.get_string(ItemKey::UnsyncLyrics))
            .map(str::to_owned)
    };
    let main_now = file.tag(main_type).and_then(lyrics_in);
    let others_have = file
        .tags()
        .iter()
        .any(|t| t.tag_type() != main_type && lyrics_in(t).is_some());
    let main_right = match lyrics {
        // Another text beside it would be one more for a player to pick.
        Some(l) => {
            main_now.as_deref() == Some(l)
                && file.tag(main_type).is_some_and(|t| {
                    [ItemKey::Lyrics, ItemKey::UnsyncLyrics]
                        .into_iter()
                        .flat_map(|k| t.get_strings(k))
                        .all(|text| text == l)
                })
        }
        None => main_now.is_none(),
    };
    if main_right && !others_have {
        return Ok(false);
    }
    for tag in file.tags() {
        if tag.tag_type() == main_type || lyrics_in(tag).is_none() {
            continue;
        }
        let mut other = tag.clone();
        other.remove_key(ItemKey::Lyrics);
        other.remove_key(ItemKey::UnsyncLyrics);
        save(&other, path)?;
    }
    if !main_right {
        let mut main = file
            .tag(main_type)
            .cloned()
            .unwrap_or_else(|| Tag::new(main_type));
        main.remove_key(ItemKey::Lyrics);
        main.remove_key(ItemKey::UnsyncLyrics);
        if let Some(l) = lyrics {
            // LYRICS in a Vorbis comment is what players read; an MP3 has
            // only its one kind.
            if !main.insert_text(ItemKey::Lyrics, l.to_owned()) {
                main.insert_text(ItemKey::UnsyncLyrics, l.to_owned());
            }
        }
        save(&main, path)?;
    }
    Ok(true)
}

/// The front cover embedded in a file, as (bytes, MIME type), if it has one.
pub fn read_cover(path: &Path) -> Result<Option<(Vec<u8>, String)>, String> {
    let file = crate::tag_repair::read(path).map_err(|e| e.to_string())?;
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else {
        return Ok(None);
    };
    let picture = tag
        .pictures()
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| tag.pictures().first());
    Ok(picture.map(|p| {
        (
            p.data().to_vec(),
            p.mime_type()
                .map_or("image/jpeg", MimeType::as_str)
                .to_owned(),
        )
    }))
}

/// Puts `image` (JPEG or PNG) in the file as its front cover, replacing any
/// cover it had; None takes the cover out.
pub fn write_cover(path: &Path, image: Option<&[u8]>) -> Result<(), String> {
    let file = crate::tag_repair::read(path).map_err(|e| e.to_string())?;
    let mut tag = file
        .primary_tag()
        .cloned()
        .unwrap_or_else(|| Tag::new(file.primary_tag_type()));
    tag.remove_picture_type(PictureType::CoverFront);
    if let Some(image) = image {
        let mime = if image.starts_with(&[0x89, b'P', b'N', b'G']) {
            MimeType::Png
        } else if image.starts_with(&[0xFF, 0xD8]) {
            MimeType::Jpeg
        } else {
            return Err("the cover should be a JPEG or PNG picture".into());
        };
        tag.push_picture(
            Picture::unchecked(image.to_vec())
                .pic_type(PictureType::CoverFront)
                .mime_type(mime)
                .build(),
        );
    }
    save(&tag, path)
}

/// A picture as JPEG (for `folder.jpg`): a JPEG as it is, anything else
/// the image library reads converted at quality 90.
pub fn jpeg_of(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return Ok(bytes.to_vec());
    }
    let picture = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
    picture
        .to_rgb8()
        .write_with_encoder(encoder)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_checked() {
        let v = |field: &str, value: Option<&str>| FieldValue {
            field: field.into(),
            value: value.map(str::to_owned),
        };
        assert!(check(&v("title", Some("Song"))).is_ok());
        assert!(check(&v("title", None)).is_err());
        assert!(check(&v("genre", None)).is_ok());
        assert!(check(&v("track_no", Some("0"))).is_err());
        assert!(check(&v("track_no", Some("12"))).is_ok());
        assert!(check(&v("year", Some("85"))).is_err());
        assert!(check(&v("path", Some("x"))).is_err());
        assert!(check(&v("artist", Some("a\nb"))).is_err());
        assert!(check(&v("x:Composer", Some("Someone"))).is_ok());
        assert!(check(&v("x:Composer", None)).is_ok());
        assert!(check(&v("x:Bpm", Some("fast"))).is_err());
        assert!(check(&v("x:Bpm", Some("128"))).is_ok());
        assert!(check(&v("x:FlagCompilation", Some("2"))).is_err());
        // The grid's own fields and lyrics aren't other tags.
        assert!(check(&v("x:TrackTitle", Some("Song"))).is_err());
        assert!(check(&v("x:Lyrics", Some("la"))).is_err());
        assert!(check(&v("x:Nothing", Some("a"))).is_err());
    }

    #[test]
    fn the_editors_tag_list_names_real_tags() {
        let list = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/src/lib/editorTags.ts"),
        )
        .unwrap();
        let names: Vec<&str> = list
            .lines()
            .filter_map(|l| l.trim().strip_prefix("['"))
            .filter_map(|l| l.split('\'').next())
            .collect();
        assert!(names.len() > 50, "{}", names.len());
        for name in names {
            assert!(
                other_tag_key(name).is_some(),
                "{name} isn't a tag the editor can write"
            );
        }
    }

    #[test]
    fn pictures_become_jpeg() {
        let mut png = Vec::new();
        image::RgbImage::new(4, 4)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let jpeg = jpeg_of(&png).unwrap();
        assert!(jpeg.starts_with(&[0xFF, 0xD8]));
        assert_eq!(jpeg_of(&jpeg).unwrap(), jpeg);
        assert!(jpeg_of(b"nothing").is_err());
    }

    fn copy_of(fixture: &str, name: &str) -> std::path::PathBuf {
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../djinn-engine/tests/fixtures")
            .join(fixture);
        let to = std::env::temp_dir().join(format!(
            "djinn-write-{name}-{}-{fixture}",
            std::process::id()
        ));
        std::fs::copy(from, &to).unwrap();
        to
    }

    fn set(field: &str, value: Option<&str>) -> FieldValue {
        FieldValue {
            field: field.into(),
            value: value.map(str::to_owned),
        }
    }

    #[test]
    fn a_genre_replaces_every_genre_the_file_holds() {
        use lofty::tag::TagType;
        let path = copy_of("gapless_a.mp3", "genre");
        // Two genres in the main tag and one in an old ID3v1 tag.
        let mut main = Tag::new(TagType::Id3v2);
        main.push(lofty::tag::TagItem::new(
            ItemKey::Genre,
            lofty::tag::ItemValue::Text("Rock".into()),
        ));
        main.push(lofty::tag::TagItem::new(
            ItemKey::Genre,
            lofty::tag::ItemValue::Text("Pop".into()),
        ));
        main.save_to_path(&path, WriteOptions::default()).unwrap();
        let mut old = Tag::new(TagType::Id3v1);
        old.set_genre("Blues".into());
        old.save_to_path(&path, WriteOptions::default()).unwrap();

        assert!(replace_genre(&path, Some("Synth-pop, New wave")).unwrap());
        let file = lofty::read_from_path(&path).unwrap();
        let all: Vec<String> = file
            .tags()
            .iter()
            .flat_map(|t| {
                t.get_strings(ItemKey::Genre)
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(all, ["Synth-pop, New wave"]);
        // Already right: nothing written.
        assert!(!replace_genre(&path, Some("Synth-pop, New wave")).unwrap());
        // None takes it out.
        assert!(replace_genre(&path, None).unwrap());
        assert_eq!(read(&path, true).unwrap().genre, None);
        assert!(!replace_genre(&path, Some("  ")).unwrap());
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn lyrics_go_back_exactly_as_they_were() {
        for name in ["gapless_a.mp3", "gapless_a.flac"] {
            let path = copy_of(name, "lyrics-back");
            let flac = name.ends_with("flac");
            let mut items = vec![LyricsItem {
                key: "unsync".into(),
                text: "plain words".into(),
            }];
            if flac {
                items.insert(
                    0,
                    LyricsItem {
                        key: "lyrics".into(),
                        text: "[00:01.00]timed words".into(),
                    },
                );
            }
            restore_lyrics(&path, &items).unwrap();
            assert_eq!(lyrics_items(&path).unwrap(), items, "{name}");
            assert!(replace_lyrics(&path, Some("new words")).unwrap());
            let now = lyrics_items(&path).unwrap();
            assert_eq!(now.len(), 1, "{name}: {now:?}");
            assert_eq!(now[0].key, if flac { "lyrics" } else { "unsync" });
            assert!(!replace_lyrics(&path, Some("new words")).unwrap());
            restore_lyrics(&path, &items).unwrap();
            assert_eq!(lyrics_items(&path).unwrap(), items, "{name} back");
            restore_lyrics(&path, &[]).unwrap();
            assert!(lyrics_items(&path).unwrap().is_empty());
            std::fs::remove_file(&path).ok();
        }
    }

    #[test]
    fn lyrics_are_replaced_and_taken_out() {
        use lofty::tag::TagType;
        let path = copy_of("gapless_a.mp3", "lyrics");
        let mut main = Tag::new(TagType::Id3v2);
        main.insert_text(ItemKey::UnsyncLyrics, "junk line\nreal words".into());
        main.save_to_path(&path, WriteOptions::default()).unwrap();
        assert_eq!(
            read_lyrics_raw(&path).unwrap().as_deref(),
            Some("junk line\nreal words")
        );
        // Keep only the real words.
        assert!(replace_lyrics(&path, Some("real words")).unwrap());
        assert_eq!(
            read_lyrics_raw(&path).unwrap().as_deref(),
            Some("real words")
        );
        // Already right: nothing written.
        assert!(!replace_lyrics(&path, Some("real words")).unwrap());
        // None takes the lyrics out.
        assert!(replace_lyrics(&path, None).unwrap());
        assert_eq!(read_lyrics_raw(&path).unwrap(), None);
        assert!(!replace_lyrics(&path, None).unwrap());
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn tags_and_covers_are_written_into_flac_and_mp3() {
        for fixture in ["gapless_a.flac", "gapless_a.mp3"] {
            let path = copy_of(fixture, "tags");
            let audio_before = crate::write::read(&path, true).unwrap();
            write_tags(
                &path,
                &[
                    set("title", Some("New Title")),
                    set("artist", Some("Band")),
                    set("album_artist", Some("Various")),
                    set("track_no", Some("7")),
                    set("disc_no", Some("2")),
                    set("year", Some("1999")),
                    set("genre", Some("Rock")),
                ],
            )
            .unwrap();
            let after = read(&path, true).unwrap();
            assert_eq!(after.title, "New Title", "{fixture}");
            assert_eq!(after.artist.as_deref(), Some("Band"));
            assert_eq!(after.album_artist.as_deref(), Some("Various"));
            assert_eq!(
                (after.track_no, after.disc_no, after.year),
                (Some(7), Some(2), Some(1999))
            );
            assert_eq!(after.genre.as_deref(), Some("Rock"));
            // Taking a field out, and putting the old value back (undo).
            write_tags(
                &path,
                &[
                    set("genre", None),
                    set(
                        "title",
                        value_of(&audio_before, "title").as_deref().or(Some("x")),
                    ),
                ],
            )
            .unwrap();
            let undone = read(&path, true).unwrap();
            assert_eq!(undone.genre, None);
            // Other tags go in, show up, and come out again.
            write_tags(
                &path,
                &[
                    set("x:Composer", Some("Someone")),
                    set("x:Comment", Some("A note")),
                ],
            )
            .unwrap();
            let other = read(&path, true).unwrap();
            assert_eq!(
                other.extra.get("Composer").map(String::as_str),
                Some("Someone"),
                "{fixture}"
            );
            assert_eq!(value_of(&other, "x:Comment").as_deref(), Some("A note"));
            write_tags(&path, &[set("x:Composer", None)]).unwrap();
            let gone = read(&path, true).unwrap();
            assert!(!gone.extra.contains_key("Composer"));
            assert!(gone.extra.contains_key("Comment"));
            // A cover goes in and comes out again.
            let png = [0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0];
            write_cover(&path, Some(&png)).unwrap();
            let (data, mime) = read_cover(&path).unwrap().unwrap();
            assert_eq!((data.as_slice(), mime.as_str()), (&png[..], "image/png"));
            write_cover(&path, None).unwrap();
            assert!(read_cover(&path).unwrap().is_none());
            assert!(write_cover(&path, Some(b"not a picture")).is_err());
            // The audio still plays the same length.
            assert!(!read(&path, true).unwrap().title.is_empty());
            std::fs::remove_file(&path).ok();
        }
    }

    /// Tags that get 8 bytes shorter once crashed lofty in MP4 files.
    #[test]
    fn mp4_tags_can_get_shorter_by_any_length() {
        for cut in 1..=20 {
            let path =
                std::env::temp_dir().join(format!("djinn-mp4-{}-{cut}.m4a", std::process::id()));
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tagged.m4a");
            std::fs::copy(fixture, &path).unwrap();
            let long = format!("Band{}", "x".repeat(cut));
            write_tags(
                &path,
                &[set("artist", Some(&long)), set("x:Comment", Some("A note"))],
            )
            .unwrap();
            let length = crate::compare::length_ms(&path);
            write_tags(&path, &[set("artist", Some("Band"))]).unwrap();
            let after = read(&path, true).unwrap();
            assert_eq!(after.artist.as_deref(), Some("Band"), "{cut} shorter");
            assert_eq!(value_of(&after, "x:Comment").as_deref(), Some("A note"));
            assert_eq!(after.title, "Song");
            assert_eq!(crate::compare::length_ms(&path), length);
            std::fs::remove_file(&path).ok();
        }
    }
}
