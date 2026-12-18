//! A fix for Ogg files that Android's player (Media3) can't open.
//!
//! When a header packet (usually the tags, with a cover inside) is an exact
//! multiple of 255 bytes long, Ogg ends it with a zero-length segment. Some
//! taggers put that segment alone on a page of its own, with no bytes in its
//! body. That's valid Ogg and most players read it, but Media3 loses its
//! place there and reports the file as malformed.
//!
//! [`header_patch`] finds that empty page and gives the same two pages laid
//! out another way: the last 255-byte segment of the page before moves onto
//! the empty one. The packets are unchanged, the file keeps its size and
//! every other byte stays where it was, so a patch can be laid over any byte
//! range of the file as it's sent. The file itself is never changed.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// Extensions of files that may be Ogg.
const OGG_EXTENSIONS: &[&str] = &["ogg", "oga", "opus"];

/// How many pages to read looking for the header's end. Headers are a
/// handful of pages, a big cover a few dozen.
const MAX_HEADER_PAGES: usize = 2000;

/// The bytes to send in place of the file's own, from `offset` on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patch {
    pub offset: u64,
    pub bytes: Vec<u8>,
}

impl Patch {
    /// Lays the patch over `chunk`, which starts at `start` in the file.
    pub fn apply(&self, start: u64, chunk: &mut [u8]) {
        let end = start.saturating_add(chunk.len() as u64);
        let patch_end = self.offset.saturating_add(self.bytes.len() as u64);
        let from = start.max(self.offset);
        let to = end.min(patch_end);
        if from >= to {
            return;
        }
        let (Ok(at), Ok(src), Ok(len)) = (
            usize::try_from(from - start),
            usize::try_from(from - self.offset),
            usize::try_from(to - from),
        ) else {
            return;
        };
        chunk[at..at + len].copy_from_slice(&self.bytes[src..src + len]);
    }
}

/// Whether the file may be Ogg, by its extension.
pub fn may_be_ogg(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| OGG_EXTENSIONS.iter().any(|o| e.eq_ignore_ascii_case(o)))
}

/// The patch the file needs for Media3, if any. Reads only page headers and
/// the two pages it changes.
pub fn header_patch(path: &Path) -> io::Result<Option<Patch>> {
    if !may_be_ogg(path) {
        return Ok(None);
    }
    let mut file = File::open(path)?;
    let mut previous: Option<PageAt> = None;
    let mut pos = 0u64;
    for _ in 0..MAX_HEADER_PAGES {
        let Some(page) = read_page_head(&mut file, pos)? else {
            return Ok(None);
        };
        if let Some(prev) = &previous {
            if page.is_empty_ending() && prev.serial == page.serial {
                return two_pages(&mut file, prev, &page);
            }
        }
        // Past the headers: audio pages carry a position.
        if page.granule != 0 && page.granule != -1 {
            return Ok(None);
        }
        pos = page.end();
        previous = Some(page);
    }
    Ok(None)
}

/// One page's header, where it lies in the file.
struct PageAt {
    pos: u64,
    head: [u8; 27],
    lacing: Vec<u8>,
    serial: u32,
    granule: i64,
}

impl PageAt {
    fn body_len(&self) -> u64 {
        self.lacing.iter().map(|&l| u64::from(l)).sum()
    }

    fn body_pos(&self) -> u64 {
        self.pos + 27 + self.lacing.len() as u64
    }

    fn end(&self) -> u64 {
        self.body_pos() + self.body_len()
    }

    /// A continued page that only ends the packet before: a single segment
    /// with no bytes.
    fn is_empty_ending(&self) -> bool {
        self.head[5] & 1 == 1 && self.lacing == [0]
    }
}

fn read_page_head(file: &mut File, pos: u64) -> io::Result<Option<PageAt>> {
    file.seek(SeekFrom::Start(pos))?;
    let mut head = [0u8; 27];
    if let Err(e) = file.read_exact(&mut head) {
        return match e.kind() {
            io::ErrorKind::UnexpectedEof => Ok(None),
            _ => Err(e),
        };
    }
    if &head[..4] != b"OggS" || head[4] != 0 {
        return Ok(None);
    }
    let mut lacing = vec![0u8; usize::from(head[26])];
    file.read_exact(&mut lacing)?;
    let mut granule = [0u8; 8];
    granule.copy_from_slice(&head[6..14]);
    let mut serial = [0u8; 4];
    serial.copy_from_slice(&head[14..18]);
    Ok(Some(PageAt {
        pos,
        head,
        lacing,
        serial: u32::from_le_bytes(serial),
        granule: i64::from_le_bytes(granule),
    }))
}

/// Moves the last segment of `prev` onto the empty page `empty`, which
/// follows it directly.
fn two_pages(file: &mut File, prev: &PageAt, empty: &PageAt) -> io::Result<Option<Patch>> {
    let n = prev.lacing.len();
    // The moved segment must be a full one, and the page before keeps one.
    if n < 2 || prev.lacing[n - 1] != 255 || prev.end() != empty.pos {
        return Ok(None);
    }
    let mut body = vec![0u8; usize::try_from(prev.body_len()).unwrap_or(0)];
    file.seek(SeekFrom::Start(prev.body_pos()))?;
    file.read_exact(&mut body)?;
    let (kept, moved) = body.split_at(body.len() - 255);
    let first = page(&prev.head, &prev.lacing[..n - 1], kept);
    let mut second_head = empty.head;
    // The moved segment starts a packet when the one before it ended one.
    if prev.lacing[n - 2] == 255 {
        second_head[5] |= 1;
    } else {
        second_head[5] &= !1;
    }
    let second = page(&second_head, &[255, 0], moved);
    let mut bytes = first;
    bytes.extend_from_slice(&second);
    if bytes.len() as u64 != empty.end() - prev.pos {
        return Ok(None);
    }
    Ok(Some(Patch {
        offset: prev.pos,
        bytes,
    }))
}

/// A whole page with its checksum.
fn page(head: &[u8; 27], lacing: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(27 + lacing.len() + body.len());
    out.extend_from_slice(&head[..26]);
    out.push(u8::try_from(lacing.len()).unwrap_or(u8::MAX));
    out.extend_from_slice(lacing);
    out.extend_from_slice(body);
    out[22..26].fill(0);
    let sum = crc(&out);
    out[22..26].copy_from_slice(&sum.to_le_bytes());
    out
}

/// Ogg's page checksum (CRC-32, polynomial 0x04c11db7, no reflection).
fn crc(data: &[u8]) -> u32 {
    let mut c = 0u32;
    for &byte in data {
        c ^= u32::from(byte) << 24;
        for _ in 0..8 {
            c = if c & 0x8000_0000 != 0 {
                (c << 1) ^ 0x04c1_1db7
            } else {
                c << 1
            };
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(flags: u8, granule: i64, seq: u32) -> [u8; 27] {
        let mut h = [0u8; 27];
        h[..4].copy_from_slice(b"OggS");
        h[5] = flags;
        h[6..14].copy_from_slice(&granule.to_le_bytes());
        h[14..18].copy_from_slice(&7u32.to_le_bytes());
        h[18..22].copy_from_slice(&seq.to_le_bytes());
        h
    }

    /// Splits pages back into packets, checking every checksum.
    fn packets(data: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut current = Vec::new();
        let mut pos = 0;
        while pos < data.len() {
            assert_eq!(&data[pos..pos + 4], b"OggS");
            let n = usize::from(data[pos + 26]);
            let lacing = &data[pos + 27..pos + 27 + n];
            let body_len: usize = lacing.iter().map(|&l| usize::from(l)).sum();
            let end = pos + 27 + n + body_len;
            let mut check = data[pos..end].to_vec();
            check[22..26].fill(0);
            assert_eq!(
                crc(&check).to_le_bytes(),
                data[pos + 22..pos + 26],
                "checksum at {pos}"
            );
            let mut at = pos + 27 + n;
            for &l in lacing {
                current.extend_from_slice(&data[at..at + usize::from(l)]);
                at += usize::from(l);
                if l < 255 {
                    out.push(std::mem::take(&mut current));
                }
            }
            pos = end;
        }
        out
    }

    /// A stream like the files Media3 refuses: a 30-byte first packet, a
    /// tags packet of 2 * 4 * 255 bytes over two full pages and an empty
    /// one, then a setup packet and an audio page.
    fn tagged_stream() -> Vec<u8> {
        let tags: Vec<u8> = (0..2040u32).map(|i| (i % 251) as u8).collect();
        let mut d = page(&head(2, 0, 0), &[30], &[1; 30]);
        d.extend(page(&head(0, -1, 1), &[255; 4], &tags[..1020]));
        d.extend(page(&head(1, -1, 2), &[255; 4], &tags[1020..]));
        d.extend(page(&head(1, -1, 3), &[0], &[]));
        d.extend(page(&head(0, 0, 4), &[40], &[5; 40]));
        d.extend(page(&head(4, 4096, 5), &[10], &[9; 10]));
        d
    }

    fn patched(data: &[u8]) -> (Option<Patch>, Vec<u8>) {
        let dir = std::env::temp_dir().join(format!("djinn-ogg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join(format!("{}.ogg", data.len()));
        std::fs::write(&path, data).ok();
        let patch = header_patch(&path).ok().flatten();
        std::fs::remove_file(&path).ok();
        let mut out = data.to_vec();
        if let Some(p) = &patch {
            p.apply(0, &mut out);
        }
        (patch, out)
    }

    #[test]
    fn the_empty_page_gets_a_segment_and_the_packets_stay() {
        let data = tagged_stream();
        let (patch, out) = patched(&data);
        let patch = patch.expect("a patch");
        assert_eq!(out.len(), data.len());
        assert_eq!(packets(&out), packets(&data));
        // The page that was empty now holds the last segment and the zero.
        let third = patch.offset as usize + 27 + 3 + 765;
        assert_eq!(&out[third..third + 4], b"OggS");
        assert_eq!(out[third + 26], 2);
        assert_eq!(&out[third + 27..third + 29], &[255, 0]);
        assert_eq!(out[third + 5] & 1, 1, "still a continued page");
    }

    #[test]
    fn a_file_without_an_empty_page_needs_nothing() {
        let mut d = page(&head(2, 0, 0), &[30], &[1; 30]);
        d.extend(page(&head(0, -1, 1), &[255, 255, 10], &[3; 520]));
        d.extend(page(&head(0, 0, 2), &[40], &[5; 40]));
        d.extend(page(&head(4, 4096, 3), &[10], &[9; 10]));
        assert_eq!(patched(&d).0, None);
        assert_eq!(patched(b"not an ogg file at all, just text").0, None);
    }

    #[test]
    fn a_patch_lands_on_any_range() {
        let data = tagged_stream();
        let (patch, whole) = patched(&data);
        let patch = patch.expect("a patch");
        for size in [1usize, 7, 300, 1024, 5000] {
            let mut out = Vec::new();
            for (i, chunk) in data.chunks(size).enumerate() {
                let mut chunk = chunk.to_vec();
                patch.apply((i * size) as u64, &mut chunk);
                out.extend(chunk);
            }
            assert_eq!(out, whole, "chunks of {size}");
        }
        // A range starting in the middle of the patch.
        let start = patch.offset as usize + 500;
        let mut tail = data[start..].to_vec();
        patch.apply(start as u64, &mut tail);
        assert_eq!(tail, whole[start..]);
    }

    #[test]
    fn only_ogg_names_are_read() {
        assert!(may_be_ogg(Path::new("a/b.OGG")));
        assert!(may_be_ogg(Path::new("a/b.opus")));
        assert!(!may_be_ogg(Path::new("a/b.mp3")));
    }
}
