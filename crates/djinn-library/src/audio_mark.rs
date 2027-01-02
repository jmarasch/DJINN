//! What a file's sound is, whatever its tags say: the place of the audio in
//! the file is found, and its length and a few pieces of it are hashed. A
//! file that changed but keeps its mark was only retagged, so its sound
//! analysis still holds. Quick: it reads a few blocks, not the whole file.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use sha2::{Digest, Sha256};

/// Bytes hashed at the start, middle and end of the audio.
const PIECE: u64 = 16 * 1024;
/// How much of an Ogg file's end is hashed.
const OGG_TAIL: u64 = 256 * 1024;

/// The mark of a file's audio, or None when its layout isn't known.
pub fn of(path: &Path) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let start = skip_id3v2(&mut f)?;
    let head = bytes_at(&mut f, start, 12)?;
    if head.starts_with(b"OggS") {
        return ogg(&mut f, len);
    }
    let (kind, from, to) = if head.starts_with(b"fLaC") {
        (
            "flac",
            flac_audio(&mut f, start + 4)?,
            trailer(&mut f, len)?,
        )
    } else if head.get(4..8) == Some(b"ftyp") {
        let (from, to) = mp4_audio(&mut f, len)?;
        ("mp4", from, to)
    } else if head.starts_with(b"RIFF") {
        let (from, to) = wav_audio(&mut f, len)?;
        ("wav", from, to)
    } else {
        ("mpeg", mpeg_audio(&mut f, start)?, trailer(&mut f, len)?)
    };
    let size = to.checked_sub(from).filter(|s| *s > 0)?;
    let mut hash = Sha256::new();
    let piece = size.min(PIECE);
    for at in [from, from + (size - piece) / 2, to - piece] {
        hash.update(bytes_at(&mut f, at, usize::try_from(piece).ok()?)?);
    }
    Some(mark(kind, size, hash))
}

fn mark(kind: &str, size: u64, hash: Sha256) -> String {
    let hex: String = hash
        .finalize()
        .iter()
        .take(12)
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("{kind}-{size}-{hex}")
}

fn bytes_at(f: &mut File, at: u64, len: usize) -> Option<Vec<u8>> {
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut out = vec![0; len];
    f.read_exact(&mut out).ok()?;
    Some(out)
}

/// Where the file goes on after any ID3v2 tags at its start.
fn skip_id3v2(f: &mut File) -> Option<u64> {
    let mut at = 0;
    while let Some(h) = bytes_at(f, at, 10).filter(|h| h.starts_with(b"ID3")) {
        let size = h[6..10]
            .iter()
            .fold(0_u64, |n, b| (n << 7) | u64::from(b & 0x7f));
        let footer = if h[5] & 0x10 == 0 { 0 } else { 10 };
        at += 10 + size + footer;
    }
    Some(at)
}

/// The end of the audio: before an ID3v1, APE or Lyrics3 tag.
fn trailer(f: &mut File, len: u64) -> Option<u64> {
    let mut end = len;
    loop {
        if end >= 128 && bytes_at(f, end - 128, 3)? == b"TAG" {
            end -= 128;
            continue;
        }
        if end >= 32 {
            let foot = bytes_at(f, end - 32, 32)?;
            if foot.starts_with(b"APETAGEX") {
                let number = |at: usize| {
                    u32::from_le_bytes([foot[at], foot[at + 1], foot[at + 2], foot[at + 3]])
                };
                let header = if number(20) & 0x8000_0000 == 0 { 0 } else { 32 };
                end = end.checked_sub(u64::from(number(12)) + header)?;
                continue;
            }
        }
        if end >= 15 {
            let foot = bytes_at(f, end - 15, 15)?;
            if foot.ends_with(b"LYRICS200") {
                let size: u64 = std::str::from_utf8(&foot[..6]).ok()?.parse().ok()?;
                end = end.checked_sub(size + 15)?;
                continue;
            }
        }
        return Some(end);
    }
}

/// The first frame after the tag: padding left by a tag writer isn't sound.
fn mpeg_audio(f: &mut File, start: u64) -> Option<u64> {
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    f.take(1024 * 1024).read_to_end(&mut buf).ok()?;
    let at = buf
        .windows(2)
        .position(|w| w[0] == 0xff && w[1] & 0xe0 == 0xe0)?;
    Some(start + u64::try_from(at).ok()?)
}

fn flac_audio(f: &mut File, mut at: u64) -> Option<u64> {
    loop {
        let h = bytes_at(f, at, 4)?;
        at += 4 + u64::from(u32::from_be_bytes([0, h[1], h[2], h[3]]));
        if h[0] & 0x80 != 0 {
            return Some(at);
        }
    }
}

/// The largest `mdat` box: where the sound is.
fn mp4_audio(f: &mut File, len: u64) -> Option<(u64, u64)> {
    let mut at = 0;
    let mut best: Option<(u64, u64)> = None;
    while at + 8 <= len {
        let h = bytes_at(f, at, 8)?;
        let small = u64::from(u32::from_be_bytes([h[0], h[1], h[2], h[3]]));
        let (head, size) = match small {
            0 => (8, len - at),
            1 => {
                let big = bytes_at(f, at + 8, 8)?;
                (16, big.iter().fold(0_u64, |n, b| (n << 8) | u64::from(*b)))
            }
            n => (8, n),
        };
        let end = at.checked_add(size).filter(|e| size >= head && *e <= len)?;
        if &h[4..8] == b"mdat" && best.is_none_or(|(a, b)| end - at - head > b - a) {
            best = Some((at + head, end));
        }
        at = end;
    }
    best
}

fn wav_audio(f: &mut File, len: u64) -> Option<(u64, u64)> {
    let mut at = 12;
    while at + 8 <= len {
        let h = bytes_at(f, at, 8)?;
        let size = u64::from(u32::from_le_bytes([h[4], h[5], h[6], h[7]]));
        if &h[..4] == b"data" {
            return Some((at + 8, (at + 8 + size).min(len)));
        }
        at += 8 + size + size % 2;
    }
    None
}

/// The pages at the end. Retagging renumbers every page, so the number and
/// the checksum over it are left out; the last page's position says how long
/// the song is. Header pages (position 0) hold the tags.
fn ogg(f: &mut File, len: u64) -> Option<String> {
    let from = len.saturating_sub(OGG_TAIL);
    let tail = bytes_at(f, from, usize::try_from(len - from).ok()?)?;
    let mut at = tail.windows(4).position(|w| w == b"OggS")?;
    let mut hash = Sha256::new();
    let (mut pages, mut last) = (0, 0_u64);
    while let Some(head) = tail.get(at..at + 27).filter(|h| h.starts_with(b"OggS")) {
        let table = tail.get(at + 27..at + 27 + usize::from(head[26]))?;
        let body: usize = table.iter().map(|b| usize::from(*b)).sum();
        let end = at + 27 + table.len() + body;
        let position = u64::from_le_bytes(head[6..14].try_into().ok()?);
        if position != 0 {
            hash.update(&head[..18]);
            hash.update(tail.get(at + 27..end)?);
            pages += 1;
            if position != u64::MAX {
                last = position;
            }
        }
        at = end;
    }
    (pages > 0).then(|| mark("ogg", last, hash))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write::{replace_lyrics, write_cover, write_tags, FieldValue};

    fn copy(name: &str) -> std::path::PathBuf {
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../djinn-engine/tests/fixtures")
            .join(name);
        let to = std::env::temp_dir().join(format!("djinn-mark-{}-{name}", std::process::id()));
        std::fs::copy(from, &to).unwrap();
        to
    }

    #[test]
    fn tags_lyrics_and_covers_leave_the_mark_and_sound_changes_it() {
        for name in ["gapless_a.mp3", "gapless_a.flac"] {
            let path = copy(name);
            let before = of(&path).unwrap();
            let size = std::fs::metadata(&path).unwrap().len();
            replace_lyrics(&path, Some(&"a line of words\n".repeat(900))).unwrap();
            assert_ne!(std::fs::metadata(&path).unwrap().len(), size);
            assert_eq!(of(&path).unwrap(), before, "{name} with lyrics");
            let title = FieldValue {
                field: "title".into(),
                value: Some("Another Name".into()),
            };
            write_tags(&path, &[title]).unwrap();
            write_cover(&path, None).unwrap();
            replace_lyrics(&path, None).unwrap();
            assert_eq!(of(&path).unwrap(), before, "{name} retagged");
            let mut bytes = std::fs::read(&path).unwrap();
            let middle = bytes.len() * 3 / 4;
            bytes.truncate(middle);
            std::fs::write(&path, bytes).unwrap();
            assert_ne!(of(&path), Some(before), "{name} cut short");
            std::fs::remove_file(path).ok();
        }
        let (a, b) = (copy("gapless_a.mp3"), copy("gapless_b.mp3"));
        assert_ne!(of(&a), of(&b));
        std::fs::remove_file(a).ok();
        std::fs::remove_file(b).ok();
    }

    #[test]
    fn a_file_that_is_no_song_has_no_mark() {
        let path = std::env::temp_dir().join(format!("djinn-mark-none-{}", std::process::id()));
        std::fs::write(&path, [0_u8; 4000]).unwrap();
        assert_eq!(of(&path), None);
        std::fs::remove_file(path).ok();
        assert_eq!(of(Path::new("/no/such/file.mp3")), None);
    }

    /// Files given in `DJINN_MARK_FILES` (copies; one per line) are retagged
    /// and must keep their marks: for formats with no fixture here.
    #[test]
    #[ignore = "needs copies of real songs"]
    fn real_files_keep_their_marks() {
        let files = std::env::var("DJINN_MARK_FILES").unwrap();
        for path in files.lines().map(Path::new) {
            let before = of(path);
            assert!(before.is_some(), "{}", path.display());
            replace_lyrics(path, Some(&"[00:01.00]some words\n".repeat(800))).unwrap();
            assert_eq!(of(path), before, "with: {}", path.display());
            replace_lyrics(path, None).unwrap();
            assert_eq!(of(path), before, "without: {}", path.display());
        }
    }
}
