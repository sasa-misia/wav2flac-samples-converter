//! Goes back from FLAC to the original file, byte by byte; the same code proves every conversion.
use super::pcm::Encoding;
use super::source::{self, Container};
use super::{EXTRA_BLOCK, FLAG_NO_PADDING, LOSSY_TAG};
use crate::parameters::FRAMES_PER_STEP;
use anyhow::{Context, Result, anyhow, bail, ensure};
use flac_codec::decode::{FlacSampleReader, Metadata};
use flac_codec::metadata::{Application, BlockList, Cuesheet, Picture, VorbisComment};
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Everything around the audio.
struct Layout {
    before: Vec<u8>,
    /// Bytes counted as audio but too few to be a sample.
    loose: Vec<u8>,
    after: Vec<u8>,
    encoding: Encoding,
    container: Container,
    /// Bytes of audio the original declared.
    declared: u64,
}

/// What a FLAC goes back to.
pub struct Origin {
    pub extension: &'static str,
    /// The original is inside with all its bytes; otherwise a plain WAV is made from the audio.
    pub is_stored: bool,
}

pub fn origin(flac: &Path) -> Result<Origin> {
    let reader = open(flac)?;
    let layout = layout(&reader)?;
    let extension = match layout.container {
        Container::Wav => "wav",
        Container::Aiff => "aif",
    };
    Ok(Origin { extension, is_stored: has_original(&reader) })
}

fn has_original(reader: &FlacSampleReader<BufReader<File>>) -> bool {
    let ids = [Application::RIFF, Application::AIFF];
    reader.metadata().get_all::<Application>().any(|block| ids.contains(&block.id))
}

/// It was made by rounding, so its original cannot come back from it.
pub fn is_lossy(flac: &Path) -> Result<bool> {
    Ok(has_loss(&open(flac)?))
}

fn has_loss(reader: &FlacSampleReader<BufReader<File>>) -> bool {
    reader.metadata().get::<VorbisComment>().is_some_and(|comment| comment.get(LOSSY_TAG).is_some())
}

fn open(flac: &Path) -> Result<FlacSampleReader<BufReader<File>>> {
    let file = File::open(flac).with_context(|| format!("cannot open {}", flac.display()))?;
    FlacSampleReader::new(BufReader::new(file)).context("not a valid FLAC file")
}

pub fn rebuild(flac: &Path, output: &mut impl Write) -> Result<()> {
    let mut reader = open(flac)?;
    if has_loss(&reader) {
        bail!("it was converted with loss, so the original cannot be rebuilt from it");
    }
    let layout = layout(&reader)?;
    let bits = u16::try_from(reader.bits_per_sample())?;
    let shift = u32::from(layout.encoding.bits().checked_sub(bits).context("inconsistent resolution")?);
    let expected_md5 = reader.md5().copied();
    let mut md5 = md5::Context::new();
    let md5_bytes = usize::from(bits.div_ceil(8));

    output.write_all(&layout.before)?;
    let mut numbers = vec![0; FRAMES_PER_STEP * usize::from(reader.channel_count())];
    let (mut bytes, mut signed) = (Vec::new(), Vec::new());
    let mut written = 0;
    loop {
        let read = reader.read(&mut numbers).context("the FLAC file is damaged")?;
        if read == 0 {
            break;
        }
        bytes.clear();
        signed.clear();
        for number in &numbers[..read] {
            signed.extend_from_slice(&number.to_le_bytes()[..md5_bytes]);
            layout.encoding.encode(number << shift, &mut bytes);
        }
        md5.consume(&signed);
        output.write_all(&bytes)?;
        written += bytes.len() as u64;
    }
    // FLAC files carry the checksum of their audio: a damaged one must not pass for an original
    if let Some(expected) = expected_md5 {
        ensure!(md5.finalize().0 == expected, "the FLAC file is damaged: its checksum does not match");
    }
    output.write_all(&layout.loose)?;
    written += layout.loose.len() as u64;
    ensure!(layout.declared == written, "the FLAC file does not contain the audio of the original");
    output.write_all(&layout.after)?;
    Ok(())
}

fn layout(reader: &FlacSampleReader<BufReader<File>>) -> Result<Layout> {
    let blocks: &BlockList = reader.metadata();
    let of = |id| -> Vec<&[u8]> {
        blocks
            .get_all::<Application>()
            .filter(|block| block.id == id)
            .map(|block| block.data.as_slice())
            .collect()
    };
    let (wav, aiff) = (of(Application::RIFF), of(Application::AIFF));
    match (wav.is_empty(), aiff.is_empty()) {
        (true, true) => plain_wav(reader),
        (false, true) => stored(&wav, b"data", Container::Wav, of(EXTRA_BLOCK).first().copied()),
        (true, false) => stored(&aiff, b"SSND", Container::Aiff, of(EXTRA_BLOCK).first().copied()),
        (false, false) => bail!("the FLAC file describes two different originals"),
    }
}

fn stored(blocks: &[&[u8]], audio_id: &[u8], container: Container, extra: Option<&[u8]>) -> Result<Layout> {
    let at = blocks
        .iter()
        .position(|block| block.starts_with(audio_id))
        .context("the FLAC file does not say where the audio was")?;
    let (flags, loose, tail) = match extra {
        None => (0, [].as_slice(), [].as_slice()),
        Some([flags, count, rest @ ..]) => {
            let (loose, tail) = rest.split_at_checked(usize::from(*count)).context("damaged extra data")?;
            (*flags, loose, tail)
        }
        Some(_) => bail!("damaged extra data"),
    };
    let size: [u8; 4] = blocks[at].get(4..8).context("damaged audio header")?.try_into()?;
    let declared = match container {
        Container::Wav => u64::from(u32::from_le_bytes(size)),
        // the AIFF size also counts the 8 bytes of offset and block size
        Container::Aiff => {
            u64::from(u32::from_be_bytes(size)).checked_sub(8).context("damaged audio header")?
        }
    };
    let before = blocks[..=at].concat();
    let mut after = Vec::new();
    if declared % 2 == 1 && flags & FLAG_NO_PADDING == 0 {
        after.push(0);
    }
    after.extend(blocks[at + 1..].concat());
    after.extend_from_slice(tail);
    // the description of the audio may come after it, so read it from the whole set of chunks
    let encoding = source::stored_encoding(container, &blocks[1..])?;
    Ok(Layout { before, loose: loose.to_vec(), after, encoding, container, declared })
}

/// Header for a FLAC that did not come from this program: a standard WAV with the same resolution.
fn plain_wav(reader: &FlacSampleReader<BufReader<File>>) -> Result<Layout> {
    let bits = u16::try_from(reader.bits_per_sample())?;
    let bytes = bits.div_ceil(8);
    let encoding = match bytes {
        1 => Encoding::Unsigned8,
        _ => Encoding::Integer { bytes: bytes as u8, big_endian: false },
    };
    let channels = u16::from(reader.channel_count());
    let frame = channels * bytes;
    let frames = reader.total_samples().context("the FLAC file does not declare its length")?;
    let size = frames * u64::from(frame);
    let riff = u32::try_from(36 + size + size % 2).context("too long for a WAV file (4 GB)")?;
    let mut before = Vec::with_capacity(44);
    before.extend(b"RIFF");
    before.extend(riff.to_le_bytes());
    before.extend(b"WAVEfmt ");
    before.extend(16u32.to_le_bytes());
    before.extend(1u16.to_le_bytes());
    before.extend(channels.to_le_bytes());
    before.extend(reader.sample_rate().to_le_bytes());
    before.extend((reader.sample_rate() * u32::from(frame)).to_le_bytes());
    before.extend(frame.to_le_bytes());
    before.extend((bytes * 8).to_le_bytes());
    before.extend(b"data");
    before.extend(u32::try_from(size)?.to_le_bytes());
    let after = vec![0; (size % 2) as usize];
    Ok(Layout { before, loose: Vec::new(), after, encoding, container: Container::Wav, declared: size })
}

/// Checks that a FLAC file gives back exactly the bytes of `original`.
pub fn prove(flac: &Path, original: &Path) -> Result<()> {
    let mut comparison = Comparison { original: BufReader::new(File::open(original)?), buffer: Vec::new() };
    rebuild(flac, &mut comparison)?;
    let mut rest = [0];
    ensure!(comparison.original.read(&mut rest)? == 0, "the original has more data than the FLAC file");
    Ok(())
}

/// Whether the tags and pictures of a FLAC are still the ones that the conversion of `original` writes: what
/// was changed later is nowhere else. An index or empty space added by other programs does not count.
pub fn is_unchanged(flac: &Path, original: &Path) -> Result<bool> {
    let reader = open(flac)?;
    let blocks: &BlockList = reader.metadata();
    let known = [Application::RIFF, Application::AIFF, EXTRA_BLOCK];
    if blocks.has::<Picture>()
        || blocks.has::<Cuesheet>()
        || blocks.get_all::<Application>().any(|block| !known.contains(&block.id))
        || has_tags_at_the_end(flac)?
    {
        return Ok(false);
    }
    let source = source::read(original).map_err(|refusal| anyhow!("{refusal}"))?;
    let mut written: Vec<String> =
        source.tags.iter().map(|(field, text)| format!("{field}={text}")).collect();
    let is_ours = |tag: &&String| tag.split_once('=').is_none_or(|(field, _)| field != LOSSY_TAG);
    let mut found: Vec<String> = blocks
        .get_all::<VorbisComment>()
        .flat_map(|comment| comment.fields.iter().filter(is_ours).cloned())
        .collect();
    // programs that write tags may change their order
    written.sort();
    found.sort();
    Ok(written == found)
}

/// Some programs add tags of other formats, ID3v1 and APE, after the audio, where FLAC readers do not look.
fn has_tags_at_the_end(flac: &Path) -> Result<bool> {
    const ID3: usize = 128;
    const APE: usize = 32;
    let mut file = File::open(flac)?;
    let from = file.metadata()?.len().saturating_sub((ID3 + APE) as u64);
    file.seek(SeekFrom::Start(from))?;
    let mut end = Vec::with_capacity(ID3 + APE);
    file.read_to_end(&mut end)?;
    let is_at = |distance: usize, mark: &[u8]| {
        end.len().checked_sub(distance).is_some_and(|start| end[start..].starts_with(mark))
    };
    Ok(is_at(ID3, b"TAG") || is_at(APE, b"APETAGEX"))
}

/// Accepts only the bytes of the original file, in order.
struct Comparison {
    original: BufReader<File>,
    buffer: Vec<u8>,
}

impl Write for Comparison {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.buffer.resize(bytes.len(), 0);
        self.original.read_exact(&mut self.buffer)?;
        if self.buffer != bytes {
            return Err(io::Error::other("the FLAC file differs from the original"));
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
