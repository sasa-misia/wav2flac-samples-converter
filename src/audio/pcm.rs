//! Turns stored samples into the whole numbers FLAC works with, and back to the very same bytes.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// 8-bit WAV counts from 0 to 255.
    Unsigned8,
    Integer {
        bytes: u8,
        big_endian: bool,
    },
    Float32 {
        big_endian: bool,
    },
}

/// 2^23: a floating point sample multiplied by this is a 24-bit number.
const FLOAT_SCALE: f32 = 8_388_608.0;
const FLOAT_BITS: u16 = 24;

impl Encoding {
    pub fn bytes(self) -> usize {
        match self {
            Encoding::Unsigned8 => 1,
            Encoding::Integer { bytes, .. } => usize::from(bytes),
            Encoding::Float32 { .. } => 4,
        }
    }

    /// Resolution as whole numbers, before looking for unused bits.
    pub fn bits(self) -> u16 {
        match self {
            Encoding::Float32 { .. } => FLOAT_BITS,
            other => other.bytes() as u16 * 8,
        }
    }

    /// `None` for a floating point value that is not exactly a 24-bit number (louder than full scale,
    /// finer than 24 bits, or a negative zero): it cannot be rebuilt, so the file is not converted.
    pub fn decode(self, sample: &[u8]) -> Option<i32> {
        match self {
            Encoding::Unsigned8 => Some(i32::from(sample[0]) - 128),
            Encoding::Integer { big_endian, .. } => {
                let mut wide = [0; 4];
                // the sample goes to the top bytes, then an arithmetic shift restores the sign
                if big_endian {
                    wide[..sample.len()].copy_from_slice(sample);
                    Some(i32::from_be_bytes(wide) >> (32 - 8 * sample.len()))
                } else {
                    wide[4 - sample.len()..].copy_from_slice(sample);
                    Some(i32::from_le_bytes(wide) >> (32 - 8 * sample.len()))
                }
            }
            Encoding::Float32 { big_endian } => {
                let bytes: [u8; 4] = sample.try_into().ok()?;
                let value = if big_endian { f32::from_be_bytes(bytes) } else { f32::from_le_bytes(bytes) };
                let whole = value * FLOAT_SCALE;
                let fits = (-FLOAT_SCALE..FLOAT_SCALE).contains(&whole);
                let number = fits.then_some(whole as i32)?;
                (from_number(number).to_bits() == value.to_bits()).then_some(number)
            }
        }
    }

    /// Value between -1 and 1 (beyond, for audio louder than full scale); `None` for "not a number".
    pub fn approximate(self, sample: &[u8]) -> Option<f64> {
        if let Encoding::Float32 { big_endian } = self {
            let bytes: [u8; 4] = sample.try_into().ok()?;
            let value = if big_endian { f32::from_be_bytes(bytes) } else { f32::from_le_bytes(bytes) };
            return value.is_finite().then_some(f64::from(value));
        }
        let full_scale = f64::from(1u32 << (self.bits() - 1));
        self.decode(sample).map(|number| f64::from(number) / full_scale)
    }

    pub fn encode(self, number: i32, output: &mut Vec<u8>) {
        match self {
            // the value came from one byte, so it fits by construction
            Encoding::Unsigned8 => output.push((number + 128) as u8),
            Encoding::Integer { bytes, big_endian: true } => {
                output.extend_from_slice(&number.to_be_bytes()[4 - usize::from(bytes)..]);
            }
            Encoding::Integer { bytes, big_endian: false } => {
                output.extend_from_slice(&number.to_le_bytes()[..usize::from(bytes)]);
            }
            Encoding::Float32 { big_endian: true } => output.extend(from_number(number).to_be_bytes()),
            Encoding::Float32 { big_endian: false } => output.extend(from_number(number).to_le_bytes()),
        }
    }
}

fn from_number(number: i32) -> f32 {
    number as f32 / FLOAT_SCALE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there_and_back(encoding: Encoding, bytes: &[u8]) -> Option<Vec<u8>> {
        let mut output = Vec::new();
        encoding.encode(encoding.decode(bytes)?, &mut output);
        Some(output)
    }

    #[test]
    fn every_integer_comes_back_identical() {
        for byte in 0..=255u8 {
            assert_eq!(there_and_back(Encoding::Unsigned8, &[byte]), Some(vec![byte]));
        }
        for big_endian in [true, false] {
            for bytes in 1..=4u8 {
                let encoding = Encoding::Integer { bytes, big_endian };
                for sample in [[0u8, 0, 0, 0], [255; 4], [128, 0, 0, 0], [127, 255, 1, 2], [1, 2, 3, 200]] {
                    let sample = &sample[..usize::from(bytes)];
                    assert_eq!(there_and_back(encoding, sample).as_deref(), Some(sample));
                }
            }
        }
    }

    #[test]
    fn floats_are_accepted_only_when_exact() {
        let encoding = Encoding::Float32 { big_endian: false };
        for exact in [0.0f32, 0.5, -1.0, 1.0 / 8_388_608.0, 0.999_999_9] {
            assert_eq!(there_and_back(encoding, &exact.to_le_bytes()), Some(exact.to_le_bytes().to_vec()));
        }
        for lossy in [1.0f32, -0.0, 1.5, 1e-9, f32::NAN, f32::INFINITY] {
            assert_eq!(encoding.decode(&lossy.to_le_bytes()), None, "{lossy}");
        }
    }
}
