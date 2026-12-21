//! Reads the structure of WAV and AIFF files: where the audio is, how it is stored, and all the rest.
use super::pcm::Encoding;
use crate::parameters::{
    MAX_CHANNELS, MAX_METADATA_BLOCK_BYTES, MAX_METADATA_BYTES, MAX_METADATA_CHUNKS, MAX_SAMPLE_RATE,
};
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Wav,
    Aiff,
}

/// Why a file is left as it is.
#[derive(Debug)]
pub enum Refusal {
    /// Broken structure: converting it could hide the damage.
    Damaged(String),
    /// Valid, but FLAC cannot hold it without loss.
    Unsupported(String),
    Io(io::Error),
}

impl From<io::Error> for Refusal {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Refusal::Damaged("the file ends too early".into())
        } else {
            Refusal::Io(error)
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Refusal::Damaged(why) => write!(f, "Damaged file: {why}"),
            Refusal::Unsupported(why) => write!(f, "Not convertible without loss: {why}"),
            Refusal::Io(error) => write!(f, "Cannot be read: {error}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Source {
    pub container: Container,
    pub channels: u16,
    pub sample_rate: u32,
    pub encoding: Encoding,
    pub data_offset: u64,
    pub data_length: u64,
    /// Every part of the file except the audio, in order, one per FLAC metadata block. It is the layout
    /// of `flac --keep-foreign-metadata`: file header, chunks, and only the header of the audio chunk.
    pub blocks: Vec<Vec<u8>>,
    /// Bytes at the end of the audio too few to be a sample: some programs count the padding as audio.
    pub loose: Vec<u8>,
    /// Bytes after the last valid chunk.
    pub tail: Vec<u8>,
    pub missing_padding: bool,
    /// Loop points that samplers read from WAV or AIFF only.
    pub has_loops: bool,
    /// (FLAC field, text), read from the file.
    pub tags: Vec<(&'static str, String)>,
}

impl Source {
    pub fn frame_bytes(&self) -> usize {
        usize::from(self.channels) * self.encoding.bytes()
    }

    pub fn frames(&self) -> u64 {
        self.data_length / self.frame_bytes() as u64
    }

    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / f64::from(self.sample_rate)
    }
}

pub fn read(path: &Path) -> Result<Source, Refusal> {
    let file = File::open(path)?;
    let length = file.metadata()?.len();
    parse(&mut BufReader::new(file), length)
}

#[derive(Default)]
struct Found {
    format: Option<(u16, u32, Encoding)>,
    declared_frames: Option<u64>,
    data: Option<(u64, u64)>,
    has_loops: bool,
    tags: Vec<(&'static str, String)>,
}

pub fn parse<R: Read + Seek>(input: &mut R, length: u64) -> Result<Source, Refusal> {
    let mut header = [0; 12];
    input.read_exact(&mut header)?;
    let container = match (&header[..4], &header[8..]) {
        (b"RIFF", b"WAVE") => Container::Wav,
        (b"FORM", b"AIFF" | b"AIFC") => Container::Aiff,
        (b"RF64" | b"BW64", b"WAVE") => return Err(unsupported("WAV larger than 4 GB (RF64)")),
        _ => return Err(damaged("it is neither a WAV nor an AIFF file")),
    };
    let mut blocks = vec![header.to_vec()];
    let mut found = Found::default();
    let mut position = header.len() as u64;
    let mut missing_padding = false;
    let mut tail = Vec::new();
    let mut extra_bytes = 0;

    while position < length {
        if extra_bytes > MAX_METADATA_BYTES || blocks.len() > MAX_METADATA_CHUNKS {
            return Err(unsupported("it carries more extra data than FLAC can store"));
        }
        input.seek(SeekFrom::Start(position))?;
        let mut chunk_header = [0; 8];
        if length - position < 8 {
            tail = read_bytes(input, length - position)?;
            break;
        }
        input.read_exact(&mut chunk_header)?;
        let id: [u8; 4] = [chunk_header[0], chunk_header[1], chunk_header[2], chunk_header[3]];
        let size_bytes = [chunk_header[4], chunk_header[5], chunk_header[6], chunk_header[7]];
        let size = u64::from(match container {
            Container::Wav => u32::from_le_bytes(size_bytes),
            Container::Aiff => u32::from_be_bytes(size_bytes),
        });
        let body = position + 8;
        let is_audio = matches!((container, &id), (Container::Wav, b"data") | (Container::Aiff, b"SSND"));
        if body + size > length {
            if is_audio {
                return Err(damaged("it declares more audio than it contains"));
            }
            input.seek(SeekFrom::Start(position))?;
            tail = read_bytes(input, length - position)?;
            break;
        }
        let padded = size + size % 2;
        let has_padding = body + padded <= length;
        if is_audio {
            if found.data.is_some() {
                return Err(damaged("it has more than one audio section"));
            }
            let mut block = chunk_header.to_vec();
            let mut start = body;
            if container == Container::Aiff {
                if size < 8 {
                    return Err(damaged("its audio section is too short"));
                }
                let offset_and_block = read_bytes(input, 8)?;
                if offset_and_block.iter().any(|byte| *byte != 0) {
                    return Err(unsupported("AIFF with block-aligned audio"));
                }
                block.extend(offset_and_block);
                start += 8;
            }
            found.data = Some((start, body + size - start));
            blocks.push(block);
            missing_padding = !has_padding;
        } else {
            let content = read_bytes(input, if has_padding { padded } else { size })?;
            interpret(container, &id, &content[..size as usize], &mut found)?;
            extra_bytes += content.len();
            blocks.push([chunk_header.as_slice(), &content].concat());
        }
        position = body + if has_padding { padded } else { size };
    }
    let mut source = finish(container, blocks, tail, missing_padding, found)?;
    let loose = source.data_length % source.frame_bytes() as u64;
    source.data_length -= loose;
    if source.data_length == 0 {
        return Err(damaged("it has no audio"));
    }
    input.seek(SeekFrom::Start(source.data_offset + source.data_length))?;
    source.loose = read_bytes(input, loose)?;
    Ok(source)
}

fn finish(
    container: Container,
    blocks: Vec<Vec<u8>>,
    tail: Vec<u8>,
    missing_padding: bool,
    found: Found,
) -> Result<Source, Refusal> {
    let (channels, sample_rate, encoding) =
        found.format.ok_or_else(|| damaged("the description of the audio is missing"))?;
    let (data_offset, data_length) = found.data.ok_or_else(|| damaged("it has no audio"))?;
    if channels == 0 || sample_rate == 0 {
        return Err(damaged("it declares no channels or no sample rate"));
    }
    if channels > MAX_CHANNELS {
        return Err(unsupported(&format!("{channels} channels, FLAC has at most {MAX_CHANNELS}")));
    }
    if sample_rate > MAX_SAMPLE_RATE {
        return Err(unsupported(&format!("sample rate of {sample_rate} Hz")));
    }
    let source = Source {
        container,
        channels,
        sample_rate,
        encoding,
        data_offset,
        data_length,
        blocks,
        loose: Vec::new(),
        tail,
        missing_padding,
        has_loops: found.has_loops,
        tags: found.tags,
    };
    if found.declared_frames.is_some_and(|frames| frames != source.frames()) {
        return Err(damaged("the declared length differs from the audio"));
    }
    Ok(source)
}

/// How the audio was stored, read from the chunks kept inside a FLAC file.
pub fn stored_encoding(container: Container, chunks: &[&[u8]]) -> anyhow::Result<Encoding> {
    let mut found = Found::default();
    for chunk in chunks {
        let (Some(id), Some(body)) = (chunk.first_chunk::<4>(), chunk.get(8..)) else {
            anyhow::bail!("damaged description of the original");
        };
        interpret(container, id, body, &mut found).map_err(|refusal| anyhow::anyhow!("{refusal}"))?;
    }
    let (.., encoding) =
        found.format.ok_or_else(|| anyhow::anyhow!("the FLAC file does not describe the original audio"))?;
    Ok(encoding)
}

fn read_bytes<R: Read>(input: &mut R, length: u64) -> Result<Vec<u8>, Refusal> {
    if length > MAX_METADATA_BLOCK_BYTES {
        return Err(unsupported("it carries more extra data than FLAC can store"));
    }
    let mut bytes = vec![0; length as usize];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn interpret(container: Container, id: &[u8; 4], body: &[u8], found: &mut Found) -> Result<(), Refusal> {
    match (container, id) {
        (Container::Wav, b"fmt ") => found.format = Some(wav_format(body)?),
        (Container::Wav, b"smpl") => found.has_loops |= le32(body, 28).is_some_and(|loops| loops > 0),
        (Container::Wav, b"LIST") if body.starts_with(b"INFO") => found.tags.extend(info_tags(&body[4..])),
        (Container::Wav, b"acid") => {
            let tempo = le32(body, 20).map(f32::from_bits).filter(|tempo| tempo.is_normal() && *tempo > 0.0);
            // bit 0 marks a one-shot, whose tempo means nothing
            let one_shot = le32(body, 0).is_some_and(|flags| flags & 1 == 1);
            if let Some(tempo) = tempo.filter(|_| !one_shot) {
                found.tags.push(("BPM", format!("{tempo:.2}")));
            }
        }
        (Container::Aiff, b"COMM") => {
            let (format, frames) = aiff_format(body)?;
            found.format = Some(format);
            found.declared_frames = Some(frames);
        }
        // sustain loop play mode: 0 means no loop
        (Container::Aiff, b"INST") => found.has_loops |= be16(body, 8).is_some_and(|mode| mode != 0),
        (Container::Aiff, b"NAME") => push_tag(&mut found.tags, "TITLE", body),
        (Container::Aiff, b"AUTH") => push_tag(&mut found.tags, "ARTIST", body),
        _ => {}
    }
    Ok(())
}

const WAVE_PCM: u16 = 1;
const WAVE_FLOAT: u16 = 3;
const WAVE_EXTENSIBLE: u16 = 0xFFFE;

fn wav_format(body: &[u8]) -> Result<(u16, u32, Encoding), Refusal> {
    let short = |at| le16(body, at).ok_or_else(|| damaged("the description of the audio is too short"));
    let mut tag = short(0)?;
    if tag == WAVE_EXTENSIBLE {
        tag = short(24)?;
    }
    let channels = short(2)?;
    let rate = le32(body, 4).ok_or_else(|| damaged("the description of the audio is too short"))?;
    let bits = short(14)?;
    let encoding = match (tag, bits) {
        (WAVE_PCM, 8) => Encoding::Unsigned8,
        (WAVE_PCM, 16 | 24 | 32) => Encoding::Integer { bytes: (bits / 8) as u8, big_endian: false },
        (WAVE_FLOAT, 32) => Encoding::Float32 { big_endian: false },
        (WAVE_FLOAT, 64) => return Err(unsupported("64-bit floating point audio")),
        (WAVE_PCM, _) => return Err(unsupported(&format!("{bits}-bit audio"))),
        _ => return Err(unsupported(&format!("compressed audio (WAV type {tag:#06x})"))),
    };
    if short(12)? as usize != usize::from(channels) * encoding.bytes() {
        return Err(damaged("the size of a sample is inconsistent"));
    }
    Ok((channels, rate, encoding))
}

fn aiff_format(body: &[u8]) -> Result<((u16, u32, Encoding), u64), Refusal> {
    let too_short = || damaged("the description of the audio is too short");
    let channels = be16(body, 0).ok_or_else(too_short)?;
    let frames = u64::from(be32(body, 2).ok_or_else(too_short)?);
    let bits = be16(body, 6).ok_or_else(too_short)?;
    let rate = extended_float(body.get(8..18).ok_or_else(too_short)?)
        .ok_or_else(|| unsupported("sample rate that is not a whole number"))?;
    let compression = body.get(18..22).unwrap_or(b"NONE");
    let encoding = match (compression, bits) {
        (b"NONE" | b"twos", 1..=32) => Encoding::Integer { bytes: bits.div_ceil(8) as u8, big_endian: true },
        (b"sowt", 9..=32) => Encoding::Integer { bytes: bits.div_ceil(8) as u8, big_endian: false },
        (b"fl32" | b"FL32", _) => Encoding::Float32 { big_endian: true },
        _ => {
            let name = String::from_utf8_lossy(compression);
            return Err(unsupported(&format!("AIFF compression \"{name}\" at {bits} bits")));
        }
    };
    Ok(((channels, rate, encoding), frames))
}

/// 80-bit extended precision number, used by AIFF for the sample rate.
fn extended_float(bytes: &[u8]) -> Option<u32> {
    const BIAS: i32 = 16383 + 63;
    let exponent = i32::from(u16::from_be_bytes([bytes[0], bytes[1]]) & 0x7FFF) - BIAS;
    let mantissa = u64::from_be_bytes(bytes[2..10].try_into().ok()?);
    let shift = u32::try_from(-exponent).ok().filter(|shift| *shift < u64::BITS)?;
    let value = mantissa >> shift;
    (value << shift == mantissa).then_some(value).and_then(|value| u32::try_from(value).ok())
}

const INFO_FIELDS: &[(&[u8; 4], &str)] = &[
    (b"INAM", "TITLE"),
    (b"IART", "ARTIST"),
    (b"IPRD", "ALBUM"),
    (b"IGNR", "GENRE"),
    (b"ICRD", "DATE"),
    (b"ICMT", "COMMENT"),
    (b"ICOP", "COPYRIGHT"),
];

fn info_tags(mut body: &[u8]) -> Vec<(&'static str, String)> {
    let mut tags = Vec::new();
    while let (Some(id), Some(size)) = (body.get(..4), le32(body, 4)) {
        let size = size as usize;
        let Some(text) = body.get(8..8usize.saturating_add(size)) else { break };
        if let Some((_, field)) = INFO_FIELDS.iter().find(|(known, _)| known.as_slice() == id) {
            push_tag(&mut tags, field, text);
        }
        body = body.get(8 + size + size % 2..).unwrap_or_default();
    }
    tags
}

fn push_tag(tags: &mut Vec<(&'static str, String)>, field: &'static str, text: &[u8]) {
    let text = String::from_utf8_lossy(text);
    let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    if !text.is_empty() {
        tags.push((field, text.to_string()));
    }
}

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}
fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}
fn be16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}
fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn damaged(why: &str) -> Refusal {
    Refusal::Damaged(why.into())
}
fn unsupported(why: &str) -> Refusal {
    Refusal::Unsupported(why.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_aiff_sample_rate() {
        // 44100 and 48000 as written by every AIFF encoder
        assert_eq!(extended_float(&[0x40, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0]), Some(44_100));
        assert_eq!(extended_float(&[0x40, 0x0E, 0xBB, 0x80, 0, 0, 0, 0, 0, 0]), Some(48_000));
        assert_eq!(extended_float(&[0; 10]), None);
    }

    #[test]
    fn garbage_is_refused_without_panicking() {
        for bytes in
            [&b""[..], b"RIFF", b"RIFF\x04\0\0\0WAVE", b"RIFF\xff\xff\xff\xffWAVEdata\xff\xff\xff\xff"]
        {
            assert!(parse(&mut io::Cursor::new(bytes), bytes.len() as u64).is_err());
        }
    }
}
