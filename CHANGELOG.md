# Changelog

What users notice, newest first. Versions follow [semantic versioning](https://semver.org).

## [Unreleased]

## [2.1.0] - 2026-12-29

**macOS**: this version has not been tested on a Mac, neither by the automatic tests nor by hand. It changes how files are
copied, moved and deleted: on a Mac, try it on a copy of your samples first. On Windows and Linux the automatic tests pass.

### Added

- A new icon, drawn by hand: in the files, the window and the taskbar. The window had the logo of the library it is made with.
- *Look again* is a button of its own, to go on after a stop or an undo.

### Changed

- The window asks before undoing a run or rebuilding WAV and AIFF files.
- The window has the colours of the icon, petrol and cream, in light and dark, with a few hand-drawn lines. Checkboxes and
  errors are easier to see.

### Fixed

- With the originals deleted, undo and rebuild could not write back a WAV or AIFF whose name had almost the maximum
  length. Nothing was lost: the FLAC stayed, with everything inside.
- With the originals deleted, undo took any FLAC with the right name for its own: one made by another program, put
  there later, was turned into a plain WAV and deleted with its tags. Now it stays, and is listed. The same with the
  originals kept, when the other FLAC has the same audio.
- A move to another disk can fail or be interrupted at any moment: at least one whole file is left, never half a copy
  under its name, and undo goes on from there.
- Undo and `restore --remove-flac` keep, and list, the FLAC files whose tags or pictures you changed: they were deleted,
  and the changes with them.
- Undo can be repeated when a FLAC is open in another program. One made with loss then stays, and is listed: nothing can
  prove it any more.
- Undo no longer stops at a run that had nothing to do: it goes to the one before.
- Undo tells the real reason when it keeps a FLAC, does not take a file it cannot look at for a missing one, and
  refuses a diary with a damaged last line instead of skipping it.
- `restore --remove-flac` lists the FLAC files it keeps, because another program made them.
- A stopped undo or rebuild says so. A rebuild no longer tells you to "undo again".
- A file dropped on the window, or a folder that does not exist, gets an answer instead of silence.
- Clearer messages: "1 file" and not "1 files", another run in the same folder, sound values that are not numbers.

## [2.0.1] - 2026-12-22

### Added

- MIT licence.
- `THIRD_PARTY_LICENSES.txt` in every release: the licences of the Rust crates and fonts inside the programs.

## [2.0.0] - 2026-12-21

Written again from scratch, as one program with a window and a terminal version.

**macOS**: the automatic tests pass on a Mac, undo included, but nobody has tried the window and the terminal program
there by hand yet. Try a copy of your samples first.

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
