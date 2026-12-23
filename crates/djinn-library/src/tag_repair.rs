//! Reading files whose ID3v2 tag lofty refuses over one broken text frame.
//!
//! A text frame may say it holds UTF-16 with a byte order mark and then leave
//! the mark out (some taggers write big-endian text with none). Players skip
//! such a frame, but lofty gives up on the whole tag, so the song would come
//! in with no tags at all. Here the missing marks are put in on a copy in
//! memory and the file is read from that. The file on disk is never changed;
//! saving tags later writes a clean tag, since lofty's writer only reads the
//! old tag's header to know how much to replace.

use std::io::{Cursor, Read};
use std::path::Path;

use lofty::error::FileParseError;
use lofty::file::{FileType, TaggedFile};
use lofty::probe::Probe;

const HEADER: usize = 10;
const MARK_BIG: [u8; 2] = [0xFE, 0xFF];
const MARK_LITTLE: [u8; 2] = [0xFF, 0xFE];
/// The text encoding byte for UTF-16 with a byte order mark.
const UTF16_MARKED: u8 = 1;

/// [`lofty::read_from_path`], but a file lofty can't read is read again with
/// its UTF-16 text frames given the byte order marks they lack. lofty's own
/// error comes back when that doesn't help.
pub(crate) fn read(path: &Path) -> Result<TaggedFile, FileParseError> {
    let first = match lofty::read_from_path(path) {
        Ok(file) => return Ok(file),
        Err(e) => e,
    };
    let Some(fixed) = starts_with_id3(path)
        .then(|| std::fs::read(path).ok())
        .flatten()
        .and_then(|bytes| repair(&bytes))
    else {
        return Err(first);
    };
    let probe = Probe::new(Cursor::new(fixed));
    let probe = match FileType::from_path(path) {
        Some(kind) => probe.set_file_type(kind),
        None => match probe.guess_file_type() {
            Ok(probe) => probe,
            Err(_) => return Err(first),
        },
    };
    match probe.read() {
        Ok(file) => {
            tracing::debug!(path = %path.display(), "read tags after adding missing UTF-16 marks");
            Ok(file)
        }
        Err(_) => Err(first),
    }
}

/// Whether the file begins with an ID3v2 tag, so a big file without one
/// isn't read into memory for nothing.
fn starts_with_id3(path: &Path) -> bool {
    let mut head = [0u8; 3];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head == b"ID3"
}

/// The whole file again with the missing byte order marks put in, or None
/// when its ID3v2 tag (version 2.3 or 2.4, at the start) needs nothing or
/// is laid out in a way this leaves to lofty.
pub(crate) fn repair(file: &[u8]) -> Option<Vec<u8>> {
    let head = file.get(..HEADER)?;
    if &head[..3] != b"ID3" || !matches!(head[3], 3 | 4) {
        return None;
    }
    let major = head[3];
    // Unsynchronised, an extended header or a footer: left to lofty.
    if head[5] & 0xD0 != 0 {
        return None;
    }
    let end = HEADER.checked_add(synchsafe(&head[6..10])?)?;
    let tag = file.get(HEADER..end)?;

    let mut frames = Vec::with_capacity(tag.len() + 16);
    let mut pos = 0;
    let mut changed = false;
    while pos + HEADER <= tag.len() {
        let frame = &tag[pos..pos + HEADER];
        if frame[0] == 0 {
            break; // padding
        }
        let id = &frame[..4];
        if !id
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            return None;
        }
        let (len, plain) = frame_size(major, &frame[4..8])?;
        let body_end = pos.checked_add(HEADER)?.checked_add(len)?;
        let body = tag.get(pos + HEADER..body_end)?;
        match may_touch(major, frame[9])
            .then(|| with_marks(id, body))
            .flatten()
        {
            Some(fixed) => {
                changed = true;
                frames.extend_from_slice(id);
                frames.extend_from_slice(&size_bytes(major, plain, fixed.len())?);
                frames.extend_from_slice(&frame[8..10]);
                frames.extend_from_slice(&fixed);
            }
            None => frames.extend_from_slice(&tag[pos..body_end]),
        }
        pos = body_end;
    }
    if !changed {
        return None;
    }
    frames.extend_from_slice(&tag[pos..]); // the padding stays

    let mut out = Vec::with_capacity(file.len() + 16);
    out.extend_from_slice(&head[..6]);
    out.extend_from_slice(&to_synchsafe(frames.len())?);
    out.extend_from_slice(&frames);
    out.extend_from_slice(&file[end..]);
    Some(out)
}

/// A frame's size and whether it was written as a plain number. 2.4 wants
/// synchsafe sizes, but some taggers write plain ones there too.
fn frame_size(major: u8, bytes: &[u8]) -> Option<(usize, bool)> {
    let plain =
        || usize::try_from(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])).ok();
    if major == 3 || bytes.iter().any(|b| b & 0x80 != 0) {
        plain().map(|n| (n, true))
    } else {
        synchsafe(bytes).map(|n| (n, false))
    }
}

fn size_bytes(major: u8, plain: bool, len: usize) -> Option<[u8; 4]> {
    if major == 3 || plain {
        u32::try_from(len).ok().map(u32::to_be_bytes)
    } else {
        to_synchsafe(len)
    }
}

/// Compressed, encrypted, grouped or unsynchronised frames are left alone.
fn may_touch(major: u8, format_flags: u8) -> bool {
    let mask = if major == 3 { 0xE0 } else { 0x4F };
    format_flags & mask == 0
}

/// A text, comment or lyrics frame's body with a byte order mark before each
/// UTF-16 string that lacks one; None when nothing needed one.
fn with_marks(id: &[u8], body: &[u8]) -> Option<Vec<u8>> {
    // Comments and lyrics carry a three-letter language before their text.
    let before = match id {
        [b'T', ..] => 0,
        b"COMM" | b"USLT" => 3,
        _ => return None,
    };
    let (&encoding, rest) = body.split_first()?;
    if encoding != UTF16_MARKED {
        return None;
    }
    let (language, text) = (rest.get(..before)?, rest.get(before..)?);
    if text.len() % 2 != 0 {
        return None;
    }
    let units: &[[u8; 2]] = text.as_chunks::<2>().0;
    let mut out = Vec::with_capacity(body.len() + 4);
    out.push(encoding);
    out.extend_from_slice(language);
    let mut changed = false;
    let mut start = 0;
    while start < units.len() {
        let end = units[start..]
            .iter()
            .position(|u| *u == [0, 0])
            .map_or(units.len(), |i| start + i);
        let string = &units[start..end];
        if let Some(first) = string.first() {
            if *first != MARK_BIG && *first != MARK_LITTLE {
                out.extend_from_slice(&if big_endian(string) {
                    MARK_BIG
                } else {
                    MARK_LITTLE
                });
                changed = true;
            }
        }
        string.iter().for_each(|u| out.extend_from_slice(u));
        if end < units.len() {
            out.extend_from_slice(&[0, 0]);
        }
        start = end + 1;
    }
    changed.then_some(out)
}

/// Which way round a string's bytes go, by where the zero bytes of plain
/// Latin letters fall. Big-endian when it can't be told, as ID3 says.
fn big_endian(string: &[[u8; 2]]) -> bool {
    let high_first = string.iter().filter(|u| u[0] == 0 && u[1] != 0).count();
    let low_first = string.iter().filter(|u| u[1] == 0 && u[0] != 0).count();
    high_first >= low_first
}

fn synchsafe(bytes: &[u8]) -> Option<usize> {
    if bytes.len() != 4 || bytes.iter().any(|b| b & 0x80 != 0) {
        return None;
    }
    Some(bytes.iter().fold(0usize, |n, b| (n << 7) | usize::from(*b)))
}

fn to_synchsafe(n: usize) -> Option<[u8; 4]> {
    if n >= 1 << 28 {
        return None;
    }
    let byte = |shift: usize| u8::try_from((n >> shift) & 0x7F).ok();
    Some([byte(21)?, byte(14)?, byte(7)?, byte(0)?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::prelude::*;

    fn frame(major: u8, id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = id.to_vec();
        out.extend_from_slice(&size_bytes(major, false, body.len()).unwrap());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(body);
        out
    }

    fn utf8_text(text: &str) -> Vec<u8> {
        let mut body = vec![3];
        body.extend_from_slice(text.as_bytes());
        body
    }

    /// UTF-16 text marked as having a byte order mark, without one.
    fn unmarked(texts: &[&str], big: bool) -> Vec<u8> {
        let mut body = vec![UTF16_MARKED];
        for (i, text) in texts.iter().enumerate() {
            if i > 0 {
                body.extend_from_slice(&[0, 0]);
            }
            for unit in text.encode_utf16() {
                body.extend_from_slice(&if big {
                    unit.to_be_bytes()
                } else {
                    unit.to_le_bytes()
                });
            }
        }
        body
    }

    /// An untagged MP3 with `frames` as its ID3v2 tag, written to a temp file.
    fn song_with(major: u8, frames: &[Vec<u8>], name: &str) -> std::path::PathBuf {
        let audio = std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../djinn-engine/tests/fixtures/gapless_a.mp3"),
        )
        .unwrap();
        let mut tag: Vec<u8> = frames.concat();
        tag.extend_from_slice(&[0; 32]); // padding
        let mut file = b"ID3".to_vec();
        file.extend_from_slice(&[major, 0, 0]);
        file.extend_from_slice(&to_synchsafe(tag.len()).unwrap());
        file.extend_from_slice(&tag);
        file.extend_from_slice(&audio);
        let path = std::env::temp_dir().join(format!(
            "djinn-tag-repair-{name}-{}.mp3",
            std::process::id()
        ));
        std::fs::write(&path, file).unwrap();
        path
    }

    #[test]
    fn a_year_with_no_byte_order_mark_no_longer_hides_every_tag() {
        // As one real file had it: a 2.4 tag whose year says UTF-16 with a
        // mark and holds big-endian "2011" with none. (That file's frame was
        // a TYER, which lofty only reads as the year in a 2.3 tag.)
        let path = song_with(
            4,
            &[
                frame(4, b"TIT2", &utf8_text("Only Dreams")),
                frame(4, b"TPE1", &utf8_text("Somebody")),
                frame(4, b"TDRC", &unmarked(&["2011"], true)),
            ],
            "year",
        );
        assert!(
            lofty::read_from_path(&path).is_err(),
            "lofty alone refuses it"
        );

        let tags = crate::compare::read(&path, true).unwrap();
        assert_eq!(tags.title, "Only Dreams");
        assert_eq!(tags.artist.as_deref(), Some("Somebody"));
        assert_eq!(tags.year, Some(2011));
        assert!(crate::basics(&path).is_some());
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn little_endian_strings_in_a_2_3_tag_are_marked_each() {
        // A user text frame holds two strings, each needing its own mark.
        let path = song_with(
            3,
            &[
                frame(3, b"TIT2", &unmarked(&["Kitchen Song"], false)),
                frame(3, b"TYER", &unmarked(&["1987"], false)),
                frame(3, b"TXXX", &unmarked(&["MOOD", "Bright"], false)),
                frame(3, b"COMM", &{
                    let mut body = vec![UTF16_MARKED];
                    body.extend_from_slice(b"eng");
                    body.extend_from_slice(&unmarked(&["", "a note"], false)[1..]);
                    body
                }),
            ],
            "v23",
        );
        let file = read(&path).unwrap();
        let tag = file.primary_tag().unwrap();
        assert_eq!(tag.title().as_deref(), Some("Kitchen Song"));
        assert_eq!(tag.comment().as_deref(), Some("a note"));
        assert_eq!(crate::compare::read(&path, true).unwrap().year, Some(1987));
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn saving_after_a_repaired_read_writes_a_clean_tag() {
        let path = song_with(
            4,
            &[
                frame(4, b"TIT2", &utf8_text("Old Title")),
                frame(4, b"TDRC", &unmarked(&["1999"], true)),
            ],
            "save",
        );
        crate::write::write_tags(
            &path,
            &[crate::write::FieldValue {
                field: "title".into(),
                value: Some("New Title".into()),
            }],
        )
        .unwrap();
        let file = lofty::read_from_path(&path).expect("lofty reads it on its own now");
        let tag = file.primary_tag().unwrap();
        assert_eq!(tag.title().as_deref(), Some("New Title"));
        assert_eq!(crate::compare::read(&path, true).unwrap().year, Some(1999));
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn tags_that_need_nothing_are_left_alone() {
        let mut file = b"ID3\x04\x00\x00".to_vec();
        let body = frame(4, b"TIT2", &utf8_text("Fine"));
        file.extend_from_slice(&to_synchsafe(body.len()).unwrap());
        file.extend_from_slice(&body);
        assert!(repair(&file).is_none());
        assert!(repair(b"no tag here at all").is_none());
        // Truncated: the frame runs past the end.
        assert!(repair(&file[..file.len() - 2]).is_none());
    }

    #[test]
    fn the_mark_goes_in_and_the_sizes_follow() {
        let body = frame(4, b"TYER", &unmarked(&["2011"], true));
        let mut file = b"ID3\x04\x00\x00".to_vec();
        file.extend_from_slice(&to_synchsafe(body.len()).unwrap());
        file.extend_from_slice(&body);
        file.extend_from_slice(b"AUDIO");
        let fixed = repair(&file).unwrap();
        assert_eq!(synchsafe(&fixed[6..10]), Some(body.len() + 2));
        assert_eq!(synchsafe(&fixed[14..18]), Some(1 + 2 + 8));
        assert_eq!(&fixed[20..23], &[1, 0xFE, 0xFF]);
        assert!(fixed.ends_with(b"AUDIO"));
    }
}
