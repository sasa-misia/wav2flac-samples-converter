//! Writes a FLAC file that contains the audio and everything else the original file had.
use super::source::{Container, Source};
use super::{EXTRA_BLOCK, FLAG_NO_PADDING, LOSSY_TAG};
use crate::parameters::{FRAMES_PER_STEP, MAX_FLAC_BITS, SECONDS_WITHOUT_SEEK_TABLE};
use anyhow::{Context, Result};
use flac_codec::encode::{FlacSampleWriter, Options};
use flac_codec::metadata::Application;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom};
use std::path::Path;

/// How well FLAC can hold the audio of a file.
#[derive(Debug, Clone, PartialEq)]
pub enum Fit {
    /// Every sample is kept, using this many bits.
    Exact { bits: u16 },
    /// Only by rounding to 24 bits. `peak` above 1 means louder than full scale: the whole file is
    /// lowered by that much, instead of cutting the peaks.
    Rounded { peak: f64, why: String },
}

/// Reads the whole audio when the format alone does not give the answer.
pub fn fit(path: &Path, source: &Source) -> Result<Fit> {
    let bits = source.encoding.bits();
    let is_float = matches!(source.encoding, super::pcm::Encoding::Float32 { .. });
    if bits <= MAX_FLAC_BITS && !is_float {
        return Ok(Fit::Exact { bits });
    }
    let unused = u32::from(bits - MAX_FLAC_BITS);
    let (mut exact, mut peak) = (true, 0f64);
    each_step(path, source, |bytes| {
        for sample in bytes.chunks_exact(source.encoding.bytes()) {
            exact &= source.encoding.decode(sample).is_some_and(|number| number.trailing_zeros() >= unused);
            let value =
                source.encoding.approximate(sample).context("it contains values that are not numbers")?;
            peak = peak.max(value.abs());
        }
        Ok(())
    })?;
    if exact {
        return Ok(Fit::Exact { bits: MAX_FLAC_BITS });
    }
    let why = if peak > 1.0 {
        "floating point audio louder than full scale"
    } else if is_float {
        "floating point audio finer than 24 bits"
    } else {
        "32-bit audio, while samplers read FLAC up to 24 bits"
    };
    Ok(Fit::Rounded { peak, why: why.into() })
}

pub fn to_flac(path: &Path, source: &Source, fit: &Fit, target: &Path) -> Result<()> {
    let output = BufWriter::new(File::create_new(target).context("cannot create the FLAC file")?);
    let mut options = options(source);
    let bits = match fit {
        Fit::Exact { bits } => *bits,
        Fit::Rounded { peak, .. } => {
            let gain = if *peak > 1.0 { -20.0 * peak.log10() } else { 0.0 };
            options = options.tag(LOSSY_TAG, format!("rounded to {MAX_FLAC_BITS} bits, gain {gain:.2} dB"));
            MAX_FLAC_BITS
        }
    };
    let mut writer = FlacSampleWriter::new(
        output,
        options,
        source.sample_rate,
        u32::from(bits),
        u8::try_from(source.channels)?,
        Some(source.frames() * u64::from(source.channels)),
    )?;
    let convert = sample_converter(source, fit);
    let mut numbers = Vec::with_capacity(FRAMES_PER_STEP * usize::from(source.channels));
    each_step(path, source, |bytes| {
        numbers.clear();
        for sample in bytes.chunks_exact(source.encoding.bytes()) {
            numbers.push(convert(sample).context("the file changed while it was read")?);
        }
        Ok(writer.write(&numbers)?)
    })?;
    writer.finalize()?;
    Ok(())
}

/// Turns one stored sample into the number written in the FLAC.
type Converter = dyn Fn(&[u8]) -> Option<i32>;

fn sample_converter(source: &Source, fit: &Fit) -> Box<Converter> {
    let encoding = source.encoding;
    match *fit {
        Fit::Exact { bits } => {
            let shift = encoding.bits() - bits;
            Box::new(move |sample| encoding.decode(sample).map(|number| number >> shift))
        }
        Fit::Rounded { peak, .. } => {
            let highest = f64::from((1i32 << (MAX_FLAC_BITS - 1)) - 1);
            let scale = highest / peak.max(1.0);
            Box::new(move |sample| encoding.approximate(sample).map(|value| (value * scale).round() as i32))
        }
    }
}

fn options(source: &Source) -> Options {
    // samples are many and small: no reserved space, and an index only where it helps
    let mut options = Options::best().no_padding();
    if source.seconds() < SECONDS_WITHOUT_SEEK_TABLE {
        options = options.no_seektable();
    }
    for (field, text) in &source.tags {
        options = options.tag(field, text);
    }
    let id = match source.container {
        Container::Wav => Application::RIFF,
        Container::Aiff => Application::AIFF,
    };
    for block in &source.blocks {
        options = options.application(Application { id, data: block.clone() });
    }
    if source.missing_padding || !source.loose.is_empty() || !source.tail.is_empty() {
        let flags = if source.missing_padding { FLAG_NO_PADDING } else { 0 };
        // always fewer than a frame, which has at most 8 channels of 4 bytes
        let data = [&[flags, source.loose.len() as u8], source.loose.as_slice(), &source.tail].concat();
        options = options.application(Application { id: EXTRA_BLOCK, data });
    }
    options
}

/// Reads the audio a piece at a time; a piece always ends at the end of a sample.
fn each_step(path: &Path, source: &Source, mut step: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let mut input = BufReader::new(File::open(path)?);
    input.seek(SeekFrom::Start(source.data_offset))?;
    let mut bytes = vec![0; FRAMES_PER_STEP * source.frame_bytes()];
    let mut left = source.data_length;
    while left > 0 {
        let size = left.min(bytes.len() as u64) as usize;
        input.read_exact(&mut bytes[..size]).context("the file changed while it was read")?;
        step(&bytes[..size])?;
        left -= size as u64;
    }
    Ok(())
}
