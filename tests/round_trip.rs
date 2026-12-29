//! The promise of the program: what goes into a FLAC comes out identical, byte by byte.
mod common;
use common::{aiff, loop_chunk, tone, tone_bytes, wav, wav_chunk};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use wav2flac::audio::encode::{self, Fit};
use wav2flac::audio::{rebuild, source};

struct Files {
    _folder: tempfile::TempDir,
    original: PathBuf,
    flac: PathBuf,
}

fn convert(name: &str, bytes: &[u8]) -> Files {
    let folder = tempfile::tempdir().unwrap();
    let (original, flac) = (folder.path().join(name), folder.path().join("a.flac"));
    fs::write(&original, bytes).unwrap();
    let source = source::read(&original).unwrap_or_else(|refusal| panic!("{name}: {refusal}"));
    let fit = encode::fit(&original, &source).unwrap();
    assert!(matches!(fit, Fit::Exact { .. }), "{name}: {fit:?}");
    encode::to_flac(&original, &source, &fit, &flac).unwrap();
    Files { _folder: folder, original, flac }
}

fn assert_comes_back(name: &str, bytes: &[u8]) -> Files {
    let files = convert(name, bytes);
    let mut rebuilt = Vec::new();
    rebuild::rebuild(&files.flac, &mut rebuilt).unwrap();
    assert!(rebuilt == bytes, "{name}: {} bytes became {}", bytes.len(), rebuilt.len());
    rebuild::prove(&files.flac, &files.original).unwrap();
    assert!(rebuild::is_unchanged(&files.flac, &files.original).unwrap(), "{name}");
    files
}

fn metadata() -> Vec<Vec<u8>> {
    vec![
        loop_chunk(),
        wav_chunk(b"cue ", &[1, 0, 0, 0, 9, 9, 9]),
        wav_chunk(b"LIST", b"INFOINAM\x05\0\0\0Kick\0\0"),
        wav_chunk(b"xyz ", &[7; 333]),
    ]
}

fn floats(values: &[f64]) -> Vec<u8> {
    values.iter().flat_map(|value| (*value as f32).to_le_bytes()).collect()
}

#[test]
fn every_wav_resolution_comes_back() {
    for bytes in 1..=3 {
        for channels in 1..=2 {
            let audio = tone_bytes(40_000, bytes);
            assert_comes_back(
                &format!("{bytes}x{channels}.wav"),
                &wav(1, channels, bytes as u16 * 8, &audio, &metadata()),
            );
        }
    }
}

#[test]
fn wide_formats_come_back_when_24_bits_are_enough() {
    let wide: Vec<u8> = tone_bytes(9000, 3).chunks(3).flat_map(|s| [0, s[0], s[1], s[2]]).collect();
    assert_comes_back("32.wav", &wav(1, 2, 32, &wide, &metadata()));
    let exact: Vec<f64> = tone(9000).iter().map(|value| (value * 32768.0).round() / 32768.0 + 0.0).collect();
    assert_comes_back("float.wav", &wav(3, 1, 32, &floats(&exact), &metadata()));
}

#[test]
fn odd_lengths_and_unusual_endings_come_back() {
    let odd = wav(1, 1, 8, &tone_bytes(1001, 1), &[]);
    assert_comes_back("odd.wav", &odd);
    assert_comes_back("no padding.wav", &odd[..odd.len() - 1]);
    let with_tail = [wav(1, 1, 16, &tone_bytes(1000, 2), &metadata()), b"trailing junk".to_vec()].concat();
    assert_comes_back("tail.wav", &with_tail);
    let padding_as_audio = [tone_bytes(1001, 3), vec![0]].concat();
    assert_comes_back("loose.wav", &wav(1, 1, 24, &padding_as_audio, &metadata()));
    let loose = wav(1, 2, 24, &[tone_bytes(2000, 3), vec![1, 2, 3, 4, 5]].concat(), &[]);
    assert_comes_back("loose, no padding, tail.wav", &loose[..loose.len() - 1]);
    assert_comes_back("one sample.wav", &wav(1, 1, 16, &[1, 2], &[]));
}

#[test]
fn aiff_comes_back() {
    let little = tone_bytes(9000, 2);
    let big: Vec<u8> = little.chunks(2).flat_map(|s| [s[1], s[0]]).collect();
    assert_comes_back("a.aif", &aiff(1, 16, &big, None));
    assert_comes_back("b.aifc", &aiff(1, 16, &little, Some(b"sowt")));
    assert_comes_back("c.aif", &aiff(1, 8, &tone_bytes(1001, 1), None));
}

#[test]
fn an_independent_decoder_reads_the_same_samples() {
    let audio = tone_bytes(50_000, 3);
    let files = convert("a.wav", &wav(1, 2, 24, &audio, &[]));
    let mut reader = claxon::FlacReader::open(&files.flac).unwrap();
    let decoded: Vec<u8> =
        reader.samples().flat_map(|sample| sample.unwrap().to_le_bytes()[..3].to_vec()).collect();
    assert!(decoded == audio);
}

/// Runs only where the official tool is installed; the CI installs it on Linux.
#[test]
fn the_official_tool_rebuilds_the_same_file() {
    if Command::new("flac").arg("--version").output().is_err() {
        assert!(
            std::env::var_os("REQUIRE_FLAC").is_none_or(|value| value.is_empty()),
            "the official flac tool is missing"
        );
        eprintln!("skipped: the official flac tool is not installed");
        return;
    }
    let big: Vec<u8> = tone_bytes(9000, 2).chunks(2).flat_map(|s| [s[1], s[0]]).collect();
    for (name, bytes) in
        [("a.wav", wav(1, 2, 16, &tone_bytes(9000, 2), &metadata())), ("b.aif", aiff(1, 16, &big, None))]
    {
        let files = convert(name, &bytes);
        let rebuilt = files.flac.with_file_name(format!("rebuilt {name}"));
        let flac = |arguments: &[&str], paths: &[&Path]| {
            let output = Command::new("flac").args(arguments).args(paths).output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        };
        flac(&["--test", "--silent"], &[&files.flac]);
        flac(&["--decode", "--silent", "--keep-foreign-metadata", "-o"], &[&rebuilt, &files.flac]);
        assert!(fs::read(&rebuilt).unwrap() == bytes, "{name}");
    }
}

#[test]
fn audio_finer_or_louder_than_24_bits_is_never_called_exact() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.wav");
    for (values, loud) in [(vec![0.1, 1e-9, -0.3], false), (vec![0.5, 1.5, -2.0], true)] {
        fs::write(&path, wav(3, 1, 32, &floats(&values), &[])).unwrap();
        let source = source::read(&path).unwrap();
        let fit = encode::fit(&path, &source).unwrap();
        assert!(matches!(fit, Fit::Rounded { peak, .. } if (peak > 1.0) == loud));
        let flac = folder.path().join(format!("{loud}.flac"));
        encode::to_flac(&path, &source, &fit, &flac).unwrap();
        assert!(rebuild::rebuild(&flac, &mut Vec::new()).unwrap_err().to_string().contains("loss"));
        let mut reader = claxon::FlacReader::open(&flac).unwrap();
        let peak = reader.samples().map(|sample| sample.unwrap().abs()).max().unwrap();
        assert!(peak < 1 << 23, "the peaks are lowered and not cut");
    }
}

#[test]
fn damaged_files_are_refused() {
    let good = wav(1, 2, 16, &tone_bytes(1000, 2), &[]);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.wav");
    for (what, bytes) in [
        ("cut", good[..good.len() - 100].to_vec()),
        ("less than a sample", wav(1, 2, 16, &[1, 2, 3], &[])),
        ("no audio", wav(1, 2, 16, &[], &[])),
        ("empty", Vec::new()),
        ("only the header", good[..12].to_vec()),
    ] {
        fs::write(&path, bytes).unwrap();
        assert!(source::read(&path).is_err(), "{what}");
    }
}

#[test]
fn a_damaged_flac_never_passes_for_an_original() {
    let files = convert("a.wav", &wav(1, 1, 16, &tone_bytes(20_000, 2), &[]));
    let good = fs::read(&files.flac).unwrap();
    for at in [good.len() / 2, good.len() - 10] {
        let mut bad = good.clone();
        bad[at] ^= 0x10;
        fs::write(&files.flac, bad).unwrap();
        assert!(rebuild::rebuild(&files.flac, &mut Vec::new()).is_err(), "byte {at}");
    }
    fs::write(&files.flac, &good[..good.len() / 2]).unwrap();
    assert!(rebuild::rebuild(&files.flac, &mut Vec::new()).is_err());
}

#[test]
fn a_file_full_of_zeros_after_the_audio_does_not_fill_the_memory() {
    let mut bytes = wav(1, 1, 16, &tone_bytes(500, 2), &[]);
    bytes.extend(vec![0; 1 << 20]);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("zeros.wav");
    fs::write(&path, bytes).unwrap();
    assert!(source::read(&path).is_err());
}
