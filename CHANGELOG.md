# Changelog

What users notice, newest first. Versions follow [semantic versioning](https://semver.org).

## [Unreleased]

### Added

- MIT licence.
- `THIRD_PARTY_LICENSES.txt` in every release: the licences of the Rust crates and fonts inside the programs.

## [2.0.0] - 2026-12-21

Written again from scratch, as one program with a window and a terminal version.

**macOS**: the files are added after the others and have not been tried on a Mac. A test there found that undo
deleted the hidden `._` files; the correction has not run on a Mac yet. Try a copy of your samples first.

### Added

- A window, with a preview of everything before it happens.
- Programs for macOS and Linux, besides Windows.
- Each FLAC is proved to give back the original, byte by byte, before the original is touched.
- Loop points, markers and all other metadata are kept inside the FLAC.
- `undo` for a whole run, and `restore` to go from FLAC back to WAV or AIFF.
- Recognition from the content of files: XML and JSON presets are told apart from documents, wrong
  extensions do not matter.
- Samples used by Kontakt, SFZ, Ableton and other instruments and projects are left alone.
- Files that FLAC can hold only by rounding are listed, and you choose. Their originals always stay, in
  `_old_wav_keep`.
- Search for identical files.
- WAV files that count their padding byte as audio are converted too.

### Changed

- ffmpeg is no longer needed.
- Doubtful files stay where they are, with a reason, instead of going to `_Unrecognized`.
- Caches and hidden system files go to `_Junk` instead of being deleted.
- Only presets that really belong to Serum go to `_Serum Banks`; the other `.fxp` files go to `_Presets`.
- An existing FLAC is never replaced.
- The report is one text file per run in `_wav2flac`, instead of `conversion_errors` and `deleted_folders.txt`.

### Fixed

- Floating point and 32-bit files were converted without saying that they could lose quality.
- Names with characters unknown to the conversion table got a `*`, which Windows refuses.

### Removed

- The Python version; it stays in the history of the repository.
