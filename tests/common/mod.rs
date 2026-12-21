//! Builds small sound files byte by byte, so that the tests do not depend on the code they check.
#![allow(dead_code)] // every test file uses only some of these

pub fn wav_chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut chunk = [id.as_slice(), &(body.len() as u32).to_le_bytes(), body].concat();
    if body.len() % 2 == 1 {
        chunk.push(0);
    }
    chunk
}

/// `format` is 1 for whole numbers and 3 for floating point.
pub fn wav(format: u16, channels: u16, bits: u16, audio: &[u8], others: &[Vec<u8>]) -> Vec<u8> {
    let frame = channels * bits / 8;
    let mut description = Vec::new();
    description.extend(format.to_le_bytes());
    description.extend(channels.to_le_bytes());
    description.extend(44_100u32.to_le_bytes());
    description.extend((44_100 * u32::from(frame)).to_le_bytes());
    description.extend(frame.to_le_bytes());
    description.extend(bits.to_le_bytes());
    let body = [wav_chunk(b"fmt ", &description), wav_chunk(b"data", audio), others.concat()].concat();
    [b"RIFF".as_slice(), &(body.len() as u32 + 4).to_le_bytes(), b"WAVE", &body].concat()
}

pub fn aiff_chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut chunk = [id.as_slice(), &(body.len() as u32).to_be_bytes(), body].concat();
    if body.len() % 2 == 1 {
        chunk.push(0);
    }
    chunk
}

/// 44100 as the 80-bit number AIFF uses.
const RATE: [u8; 10] = [0x40, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0];

/// `compression` turns the file into an AIFC.
pub fn aiff(channels: u16, bits: u16, audio: &[u8], compression: Option<&[u8; 4]>) -> Vec<u8> {
    let frames = (audio.len() / usize::from(channels * bits / 8)) as u32;
    let mut description = Vec::new();
    description.extend(channels.to_be_bytes());
    description.extend(frames.to_be_bytes());
    description.extend(bits.to_be_bytes());
    description.extend(RATE);
    if let Some(compression) = compression {
        description.extend(compression);
        description.extend([0, 0]);
    }
    let sound = [[0; 8].as_slice(), audio].concat();
    let kind = if compression.is_some() { b"AIFC" } else { b"AIFF" };
    let body = [
        aiff_chunk(b"COMM", &description),
        aiff_chunk(b"NAME", b"Kick"),
        aiff_chunk(b"SSND", &sound),
        aiff_chunk(b"MARK", b"\0\x01\0\x01\0\0\0\x05\x04loop\0"),
    ]
    .concat();
    [b"FORM".as_slice(), &(body.len() as u32 + 4).to_be_bytes(), kind, &body].concat()
}

/// A tone with some noise: like real audio, it can be compressed but not completely.
pub fn tone(samples: usize) -> Vec<f64> {
    let mut noise = 0x2545_F491u32;
    (0..samples)
        .map(|i| {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            (i as f64 * 0.05).sin() * 0.6 + f64::from(noise) / f64::from(u32::MAX) * 0.01
        })
        .collect()
}

pub fn tone_bytes(samples: usize, bytes: usize) -> Vec<u8> {
    let scale = f64::from(1u32 << (bytes * 8 - 1)) - 1.0;
    let all = tone(samples);
    all.iter().flat_map(|value| ((value * scale) as i32).to_le_bytes()[..bytes].to_vec()).collect()
}

/// Loop from frame 10 to 20, as samplers read it.
pub fn loop_chunk() -> Vec<u8> {
    let mut body = vec![0; 28];
    body.extend(1u32.to_le_bytes());
    body.extend([0; 12]);
    body.extend(10u32.to_le_bytes());
    body.extend(20u32.to_le_bytes());
    body.extend([0; 8]);
    wav_chunk(b"smpl", &body)
}
