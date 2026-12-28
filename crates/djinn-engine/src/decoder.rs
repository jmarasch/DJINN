//! Decodes one file to interleaved f32 stereo at its own sample rate.
//!
//! Encoder delay and padding are trimmed by symphonia's decoders where the
//! format supports it (MP3 with a LAME/Xing header, FLAC, Vorbis, WAV), so
//! consecutive tracks join without a gap.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use symphonia::core::audio::Channels;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

use crate::mixdown::StereoMap;
use crate::EngineError;

/// Give up on a file after this many consecutive undecodable packets.
const MAX_CONSECUTIVE_ERRORS: u32 = 50;

pub struct TrackDecoder {
    path: PathBuf,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    sample_rate: u32,
    planes: Vec<Vec<f32>>,
    map: Option<(Channels, StereoMap)>,
    consecutive_errors: u32,
    /// Frames to drop after a seek, which lands on the packet holding the
    /// wanted time, not on the time itself.
    skip_frames: u64,
}

/// An MP3 file read as if its Xing header's frame count (0 in the file)
/// were an upper bound for its size. The file isn't changed.
struct ZeroLengthFix {
    file: File,
    len: u64,
    pos: u64,
    /// Where the frame count is, and what to read there instead.
    at: u64,
    count: [u8; 4],
}

/// The smallest MPEG audio frame, in bytes.
const SMALLEST_FRAME: u64 = 24;
/// How far past the ID3 tag the header is looked for.
const HEADER_WINDOW: u64 = 64 * 1024;

impl ZeroLengthFix {
    /// `None` if the file has no Xing header with a frame count of 0.
    fn open(path: &Path) -> std::io::Result<Option<Self>> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let mut head = [0u8; 10];
        file.read_exact(&mut head)?;
        let tag_end = if head.starts_with(b"ID3") {
            10 + head[6..]
                .iter()
                .fold(0u64, |n, b| (n << 7) | u64::from(b & 0x7f))
        } else {
            0
        };
        file.seek(SeekFrom::Start(tag_end))?;
        let mut window = Vec::new();
        (&mut file).take(HEADER_WINDOW).read_to_end(&mut window)?;
        file.rewind()?;
        // "Xing" or "Info", flags with the frame count's bit, a count of 0.
        let found = window.windows(12).position(|w| {
            (w.starts_with(b"Xing") || w.starts_with(b"Info"))
                && w[4..7] == [0; 3]
                && w[7] & 1 == 1
                && w[8..12] == [0; 4]
        });
        Ok(found.map(|i| Self {
            file,
            len,
            pos: 0,
            at: tag_end + i as u64 + 8,
            count: u32::try_from(len / SMALLEST_FRAME + 1)
                .unwrap_or(u32::MAX)
                .to_be_bytes(),
        }))
    }
}

impl Read for ZeroLengthFix {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(buf)?;
        for (at, byte) in (self.at..).zip(self.count) {
            if let Some(i) = at.checked_sub(self.pos).filter(|&i| i < n as u64) {
                buf[i as usize] = byte;
            }
        }
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for ZeroLengthFix {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.pos = self.file.seek(to)?;
        Ok(self.pos)
    }
}

impl MediaSource for ZeroLengthFix {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

impl TrackDecoder {
    pub fn open(path: &Path) -> Result<Self, EngineError> {
        let file = File::open(path).map_err(|source| EngineError::Open {
            path: path.to_path_buf(),
            source,
        })?;
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let probe_err = |source| EngineError::Probe {
            path: path.to_path_buf(),
            source,
        };
        let track_err = |reason: &str| EngineError::Track {
            path: path.to_path_buf(),
            reason: reason.to_owned(),
        };

        let probe = |source: Box<dyn MediaSource>| {
            symphonia::default::get_probe()
                .probe(
                    &hint,
                    MediaSourceStream::new(source, Default::default()),
                    FormatOptions::default(),
                    MetadataOptions::default(),
                )
                .map_err(probe_err)
        };
        let mut format = probe(Box::new(file))?;
        // An MP3 whose length header says it has no frames would be trimmed
        // to nothing: read it with a count that can't be too small.
        if format
            .default_track(TrackType::Audio)
            .is_some_and(|t| t.num_frames == Some(0))
        {
            if let Ok(Some(fixed)) = ZeroLengthFix::open(path) {
                format = probe(Box::new(fixed))?;
            }
        }
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| track_err("no audio track"))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| track_err("missing codec parameters"))?;
        let track_id = track.id;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(probe_err)?;
        // MP4's own field for the rate is 16 bits, so files over 65 kHz
        // leave it 0; the decoder reads the real one from the AAC setup.
        let sample_rate = params
            .sample_rate
            .filter(|&r| r > 0)
            .or(decoder.codec_params().sample_rate)
            .filter(|&r| r > 0)
            .ok_or_else(|| track_err("unknown sample rate"))?;

        Ok(Self {
            path: path.to_path_buf(),
            format,
            decoder,
            track_id,
            sample_rate,
            planes: Vec::new(),
            map: None,
            consecutive_errors: 0,
            skip_frames: 0,
        })
    }

    /// Moves to `ms` into the track, at or a little before it. Returns
    /// false (staying at the start) if the file can't seek.
    pub fn seek_ms(&mut self, ms: u64) -> bool {
        let Some(time) = Time::try_from_nanos_u128(u128::from(ms) * 1_000_000) else {
            return false;
        };
        let to = SeekTo::Time {
            time,
            track_id: Some(self.track_id),
        };
        let sought = self.format.seek(SeekMode::Accurate, to);
        self.decoder.reset();
        let Ok(sought) = sought else { return false };
        let early = u64::try_from(sought.required_ts.get() - sought.actual_ts.get()).unwrap_or(0);
        let time_base = self
            .format
            .tracks()
            .iter()
            .find(|t| t.id == self.track_id)
            .and_then(|t| t.time_base);
        self.skip_frames = match time_base {
            Some(tb) => {
                early * u64::from(tb.numer.get()) * u64::from(self.sample_rate)
                    / u64::from(tb.denom.get())
            }
            None => early,
        };
        true
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Decodes the next packet and appends interleaved stereo frames to
    /// `out`. Returns `Ok(false)` at the end of the stream.
    pub fn decode_next(&mut self, out: &mut Vec<f32>) -> Result<bool, EngineError> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(false),
                // A chained stream changed its track list. Treat as the end.
                Err(SymphoniaError::ResetRequired) => return Ok(false),
                // Truncated files end with an unexpected EOF.
                Err(SymphoniaError::IoError(e))
                    if e.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    return Ok(false)
                }
                Err(e) => return Err(EngineError::Decode(e)),
            };
            if packet.track_id != self.track_id {
                continue;
            }

            let decoded = match self.decoder.decode(&packet) {
                Ok(decoded) => decoded,
                Err(SymphoniaError::DecodeError(_) | SymphoniaError::IoError(_)) => {
                    self.consecutive_errors += 1;
                    if self.consecutive_errors > MAX_CONSECUTIVE_ERRORS {
                        return Err(EngineError::Track {
                            path: self.path.clone(),
                            reason: "too many corrupt packets".to_owned(),
                        });
                    }
                    continue;
                }
                Err(e) => return Err(EngineError::Decode(e)),
            };
            self.consecutive_errors = 0;

            let spec = decoded.spec();
            if spec.rate() != self.sample_rate {
                // Mid-stream rate changes are vanishingly rare; end the track
                // rather than play it at the wrong speed.
                return Ok(false);
            }
            let frames = decoded.frames();
            if frames == 0 {
                continue;
            }
            let channels = spec.channels();
            if self.map.as_ref().is_none_or(|(c, _)| c != channels) {
                self.map = Some((channels.clone(), StereoMap::new(channels)));
            }
            decoded.copy_to_vecs_planar::<f32>(&mut self.planes);
            if let Some((_, map)) = &self.map {
                if self.planes.len() < map.input_channels() {
                    continue;
                }
                let start = out.len();
                map.mix(&self.planes, frames, out);
                if self.skip_frames > 0 {
                    let drop = (self.skip_frames as usize).min(frames);
                    out.drain(start..start + drop * 2);
                    self.skip_frames -= drop as u64;
                }
            }
            return Ok(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::tests::temp_dir;

    fn decoded(path: &Path) -> usize {
        let mut decoder = TrackDecoder::open(path).unwrap();
        let mut out = Vec::new();
        while decoder.decode_next(&mut out).unwrap() {}
        out.len()
    }

    #[test]
    fn an_mp3_whose_header_says_no_frames_still_plays() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gapless_a.mp3");
        let whole = decoded(&fixture);
        let mut bytes = std::fs::read(&fixture).unwrap();
        let at = bytes
            .windows(4)
            .position(|w| w == b"Xing" || w == b"Info")
            .unwrap();
        bytes[at + 8..at + 12].fill(0);
        let dir = temp_dir("zero-frames");
        let path = dir.join("zero.mp3");
        std::fs::write(&path, bytes).unwrap();
        // The padding at the end isn't trimmed without the real count.
        assert!(decoded(&path) >= whole, "{} of {whole}", decoded(&path));
        let mut decoder = TrackDecoder::open(&path).unwrap();
        assert!(decoder.seek_ms(200));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
