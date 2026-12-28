//! The library editor's compare screen: what a file's own tags say next to
//! what DJINN's database holds for the song, field by field, and why they
//! differ. Reads only; neither the files nor the database change.

use std::collections::BTreeMap;
use std::path::Path;

use djinn_store::{CompareRow, ScannedTrack, TagEdit};
use lofty::prelude::*;
use lofty::tag::Tag;
use serde::{Deserialize, Serialize};

use crate::tags::{fill_from_tags, year_of};

/// The tags of one file, without DJINN's corrections or identifications.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct FileTags {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_no: Option<i64>,
    pub disc_no: Option<i64>,
    pub year: Option<i64>,
    pub genre: Option<String>,
    /// The file's other text tags (composer, comment, label...) by their
    /// name in [`crate::write::other_tag_key`], from its main tag.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, String>,
}

/// Reads a file's tags just as they are written, for showing and editing:
/// nothing tidied, no file name standing in for a missing title. Several
/// values of one tag are joined by "; ". The error says why it couldn't be
/// read.
pub fn read(path: &Path, original_years: bool) -> Result<FileTags, String> {
    read_both(path, original_years).map(|(raw, _)| raw)
}

/// Reads a file's tags the way a library check does (no " - Topic" on
/// artists, the file name for a missing title), for looking songs up and
/// naming files.
pub fn read_tidied(path: &Path, original_years: bool) -> Result<FileTags, String> {
    read_both(path, original_years).map(|(_, tidied)| tidied)
}

/// [`read`] and [`read_tidied`] in one go.
pub fn read_both(path: &Path, original_years: bool) -> Result<(FileTags, FileTags), String> {
    let file = crate::tag_repair::read(path).map_err(|e| e.to_string())?;
    let mut track = ScannedTrack::default();
    fill_from_tags(&mut track, &file, original_years);
    let title = if track.title.is_empty() {
        path.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        track.title
    };
    let extra = file
        .primary_tag()
        .map(crate::write::other_tags)
        .unwrap_or_default();
    let tidied = FileTags {
        title,
        artist: track.artist,
        album: track.album,
        album_artist: track.album_artist,
        track_no: track.track_no,
        disc_no: track.disc_no,
        year: track.year,
        genre: track.genre,
        extra: extra.clone(),
    };
    let raw = file
        .primary_tag()
        .or_else(|| file.first_tag())
        .map(|tag| as_written(tag, original_years))
        .unwrap_or_default();
    Ok((FileTags { extra, ..raw }, tidied))
}

/// The grid's fields exactly as `tag` has them.
fn as_written(tag: &Tag, original_years: bool) -> FileTags {
    let all = |key: ItemKey| {
        let values: Vec<&str> = tag.get_strings(key).filter(|v| !v.is_empty()).collect();
        (!values.is_empty()).then(|| values.join("; "))
    };
    let original = tag
        .get_string(ItemKey::OriginalReleaseDate)
        .filter(|_| original_years)
        .and_then(year_of);
    FileTags {
        title: all(ItemKey::TrackTitle).unwrap_or_default(),
        // Files with only the list of artists show that.
        artist: all(ItemKey::TrackArtist).or_else(|| all(ItemKey::TrackArtists)),
        album: all(ItemKey::AlbumTitle),
        album_artist: all(ItemKey::AlbumArtist).or_else(|| all(ItemKey::AlbumArtists)),
        track_no: tag.track().map(i64::from),
        disc_no: tag.disk().map(i64::from),
        year: original.or_else(|| tag.date().map(|d| i64::from(d.year))),
        genre: all(ItemKey::Genre),
        extra: BTreeMap::new(),
    }
}

/// A file's length in ms, as a library check reads it (an MP3 with a
/// varying bit rate and no length header is measured, see `mpeg`).
pub fn length_ms(path: &Path) -> Option<i64> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp3"))
    {
        if let Some(ms) = crate::mpeg::exact_duration_ms(path).filter(|d| *d > 0) {
            return Some(ms);
        }
    }
    let file = crate::tag_repair::read(path).ok()?;
    i64::try_from(
        lofty::file::AudioFile::properties(&file)
            .duration()
            .as_millis(),
    )
    .ok()
    .filter(|d| *d > 0)
}

/// Why the database and the file differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Corrected in DJINN (Edit tags or Edit album).
    Correction,
    /// The file has nothing and an applied identification filled it in.
    Identified,
    /// DJINN tidied what the file says as it read it (" - Topic" off an
    /// artist, the file name for a missing title).
    Tidied,
    /// None of these: the file changed since it was read, or the two readings
    /// differ for another reason.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FieldDiff {
    pub field: &'static str,
    /// What DJINN holds.
    pub database: Option<String>,
    /// What the file says.
    pub file: Option<String>,
    pub why: Why,
}

fn text(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

fn number(value: Option<i64>) -> Option<String> {
    value.map(|v| v.to_string())
}

/// The fields where the database and the file differ. `file` is the tags as
/// written, `tidied` as a library check reads them.
pub fn differences(
    row: &CompareRow,
    file: &FileTags,
    tidied: &FileTags,
    edit: Option<&TagEdit>,
    identified: bool,
) -> Vec<FieldDiff> {
    let mut out = Vec::new();
    let mut check =
        |field: &'static str, db: Option<String>, file: Option<String>, edited: bool| {
            if db == file {
                return;
            }
            let as_read = text(&crate::write::value_of(tidied, field));
            let why = if edited {
                Why::Correction
            } else if db == as_read {
                Why::Tidied
            } else if identified && file.is_none() && db.is_some() {
                Why::Identified
            } else {
                Why::Other
            };
            out.push(FieldDiff {
                field,
                database: db,
                file,
                why,
            });
        };
    let e = |f: fn(&TagEdit) -> bool| edit.is_some_and(f);
    check(
        "title",
        text(&Some(row.title.clone())),
        text(&Some(file.title.clone())),
        e(|x| x.title.is_some()),
    );
    check(
        "artist",
        text(&row.artist),
        text(&file.artist),
        e(|x| x.artist.is_some()),
    );
    check(
        "album",
        text(&row.album),
        text(&file.album),
        e(|x| x.album.is_some()),
    );
    check(
        "album_artist",
        text(&row.album_artist),
        text(&file.album_artist),
        e(|x| x.album_artist.is_some()),
    );
    check(
        "track_no",
        number(row.track_no),
        number(file.track_no),
        e(|x| x.track_no.is_some()),
    );
    check(
        "disc_no",
        number(row.disc_no),
        number(file.disc_no),
        e(|x| x.disc_no.is_some()),
    );
    check(
        "year",
        number(row.year),
        number(file.year),
        e(|x| x.year.is_some()),
    );
    check(
        "genre",
        text(&row.genre),
        text(&file.genre),
        e(|x| x.genre.is_some()),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> CompareRow {
        CompareRow {
            id: 1,
            path: "/m/a.mp3".into(),
            title: "Song".into(),
            artist: Some("Band".into()),
            album: Some("Album".into()),
            album_artist: None,
            track_no: Some(3),
            disc_no: None,
            year: Some(1999),
            genre: Some("Rock".into()),
        }
    }

    fn same_file() -> FileTags {
        FileTags {
            title: "Song".into(),
            artist: Some("Band".into()),
            album: Some("Album".into()),
            album_artist: None,
            track_no: Some(3),
            disc_no: None,
            year: Some(1999),
            genre: Some("Rock".into()),
            extra: BTreeMap::new(),
        }
    }

    #[test]
    fn matching_tags_have_no_differences_and_blank_equals_missing() {
        assert!(differences(&row(), &same_file(), &same_file(), None, false).is_empty());
        let mut file = same_file();
        file.genre = Some("  ".into());
        file.album_artist = Some(String::new());
        let mut db = row();
        db.genre = None;
        assert!(differences(&db, &file, &file, None, false).is_empty());
    }

    #[test]
    fn differences_say_why() {
        let mut file = same_file();
        file.title = "Sng".into();
        file.year = None;
        file.genre = None;
        let edit = TagEdit {
            title: Some("Song".into()),
            ..TagEdit::default()
        };
        let diffs = differences(&row(), &file, &file, Some(&edit), true);
        let why = |f: &str| diffs.iter().find(|d| d.field == f).map(|d| d.why);
        // Corrected in DJINN.
        assert_eq!(why("title"), Some(Why::Correction));
        // The file has none and an identification filled both.
        assert_eq!(why("year"), Some(Why::Identified));
        assert_eq!(why("genre"), Some(Why::Identified));
        // Nothing explains a changed track number.
        file = same_file();
        file.track_no = Some(4);
        let diffs = differences(&row(), &file, &file, None, true);
        assert_eq!(diffs.len(), 1);
        assert_eq!((diffs[0].field, diffs[0].why), ("track_no", Why::Other));
    }

    #[test]
    fn the_raw_read_hides_nothing() {
        let path = std::env::temp_dir().join(format!("djinn-raw-{}.flac", std::process::id()));
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tagged.flac");
        std::fs::copy(fixture, &path).unwrap();
        let mut file = lofty::read_from_path(&path).unwrap();
        let tag = file.primary_tag_mut().unwrap();
        tag.remove_key(ItemKey::TrackTitle);
        tag.insert_text(ItemKey::TrackArtist, "Band - Topic".into());
        tag.insert_text(ItemKey::AlbumArtist, "Band".into());
        tag.insert_text(ItemKey::AlbumTitle, " Album ".into());
        file.save_to_path(&path, lofty::config::WriteOptions::default())
            .unwrap();

        let (raw, tidied) = read_both(&path, true).unwrap();
        assert_eq!(raw.title, "");
        assert_eq!(raw.artist.as_deref(), Some("Band - Topic"));
        assert_eq!(raw.album.as_deref(), Some(" Album "));
        assert_eq!(tidied.artist.as_deref(), Some("Band"));
        assert_eq!(tidied.album.as_deref(), Some("Album"));
        assert!(tidied.title.starts_with("djinn-raw-"));

        // Compare shows the difference and says DJINN made it.
        let db = CompareRow {
            title: tidied.title.clone(),
            artist: tidied.artist.clone(),
            album: tidied.album.clone(),
            album_artist: tidied.album_artist.clone(),
            track_no: tidied.track_no,
            disc_no: tidied.disc_no,
            year: tidied.year,
            genre: tidied.genre.clone(),
            ..row()
        };
        let diffs = differences(&db, &raw, &tidied, None, true);
        let found: Vec<_> = diffs.iter().map(|d| (d.field, d.why)).collect();
        assert_eq!(found, [("title", Why::Tidied), ("artist", Why::Tidied)]);

        // Undo puts back just what was there.
        let artist = |value: &str| crate::write::FieldValue {
            field: "artist".into(),
            value: Some(value.into()),
        };
        crate::write::write_tags(&path, &[artist("Band")]).unwrap();
        assert_eq!(read(&path, true).unwrap().artist.as_deref(), Some("Band"));
        let before = crate::write::value_of(&raw, "artist").unwrap();
        crate::write::restore_tags(&path, &[artist(&before)]).unwrap();
        assert_eq!(read(&path, true).unwrap(), raw);
        std::fs::remove_file(&path).ok();
    }
}
