//! Everything about sound files: reading WAV and AIFF, writing FLAC, and going back.
pub mod encode;
pub mod pcm;
pub mod rebuild;
pub mod source;

/// Four letters identifying our own FLAC metadata block, for the rare files that the layout used by the
/// official `flac` tool cannot describe: one byte of flags, one with the number of loose bytes at the end of the audio, those
/// bytes, and then the bytes after the last valid chunk.
pub const EXTRA_BLOCK: u32 = u32::from_be_bytes(*b"w2fx");
/// The audio has an odd number of bytes and the padding byte the format asks for is missing.
pub const FLAG_NO_PADDING: u8 = 1;
/// FLAC field that marks a conversion with loss, chosen by the user: the original cannot come back.
pub const LOSSY_TAG: &str = "WAV2FLAC_LOSSY";
