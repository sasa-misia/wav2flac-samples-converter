# User guide

## The first time you open it

The programs are not signed with a paid certificate, so the system may stop them once:

- **Windows**: "Windows protected your PC" → *More info* → *Run anyway*.
- **macOS**: open it, close the warning, then *System Settings* → *Privacy & Security* → *Open anyway*.
- **Linux**: extract the archive with `tar -xzf`. The window needs a desktop with OpenGL; the terminal
  program runs on any distribution.

To be sure that a file is the published one, compare it with `SHA256SUMS` in the release.

## What happens to each file

The program looks at the **content** of a file first, then at its extension, then at its folder.

| File | What happens |
| --- | --- |
| WAV, AIFF | Becomes FLAC in the same place; the original goes to `_old_wav_check` |
| MIDI | `_MIDI` |
| Presets and banks | `_Serum Banks`, `_Vital Banks`, `_Arturia Banks`, `_Ableton Banks`, `_NI Banks`, or `_Presets` |
| PDF, pictures, text, web pages | `_Documentation` |
| ZIP, RAR, 7z… | `_Archives` |
| `.asd`, `.reapeaks`, `._*`, `.DS_Store`, `Thumbs.db` | `_Junk`: programs create them again, delete the folder when you like |
| MP3, Ogg, FLAC… | Stays: it is already compressed |
| Kontakt, SFZ, Decent Sampler, Ableton projects… | Stays, **together with the samples next to it**: they open samples by file name, and would not find them any more. Also what lies in the folder of the instrument stays |
| Anything doubtful | Stays, and the preview tells you why |

Inside those folders each file keeps the path it had. Empty folders are removed.

If the folder you choose is itself the library of an instrument (`Instruments` and `Samples` directly inside it), the
program cannot tell its samples from the others: it warns you in the preview, and you should choose another folder.

An XML or JSON file can be a preset or a document: the program reads its structure. If that is not
enough it looks at the name of the folder, and if it is still not sure it leaves the file alone.

## Samples that do not fit exactly

FLAC stores whole numbers up to 24 bits. Most WAV files fit exactly. Some do not:

- 32-bit floating point files with details finer than 24 bits, or louder than full scale;
- 32-bit files that really use all their bits.

These files are listed apart and **left as they are**. You can choose to convert them too (`--lossy`):
the difference is below what you can hear, but it is a loss, so their originals always go to
`_old_wav_keep`, even if you chose to delete the others. **Do not delete that folder**: no FLAC can give those files back.

## Loop points

Loop points are kept inside the FLAC and come back when you rebuild the WAV. Many samplers, though,
read them only from WAV or AIFF. If you use your samples in one of those, turn on *Leave the files with
loop points* (`--leave-loops`).

## Go back

- **Undo the last run**: button in the window, or `wav2flac undo FOLDER`. Everything returns to its
  place, also the originals that were deleted: they are rebuilt from the FLAC files, identical. What you
  deleted or replaced since is listed, and no FLAC is deleted unless its original is really there. A FLAC whose
  tags or pictures you changed stays too. Run it again to undo the run before.
- **Rebuild some originals**: *More* → *Rebuild WAV and AIFF*, or `wav2flac restore FILE_OR_FOLDER`. The
  FLAC files stay, unless you add `--remove-flac`, and even then those whose tags or pictures you changed. A FLAC made
  by another program becomes a plain WAV.

The window asks before both.

Undo needs the folder `_wav2flac`, where the program keeps its diary: do not delete it until you are
happy with the result.

## Options

| Window | Terminal | Meaning |
| --- | --- | --- |
| Start | `--apply` | Without it, the terminal program only shows the preview |
| Delete the originals after checking each FLAC | `--delete-originals` | Instead of collecting them in `_old_wav_check` |
| Convert also the files that FLAC can hold only by rounding | `--lossy` | See above |
| Leave the files with loop points | `--leave-loops` | See above |
| Leave the samples used by instruments and projects (on) | `--ignore-instruments` turns it off | |
| Convert WAV and AIFF (on) | `--no-convert` turns it off | Only tidies up |
| Collect MIDI, presets, documents, archives, caches (on) | `--keep midi,presets,documents,archives,junk` | Leaves those kinds where they are |
| Replace accented and special characters in names | `--ascii-names` | `Città.wav` → `Citta.wav` |
| Look for identical files | `--find-duplicates` | Only lists them |
| | `--verbose` | Lists every file in the preview |
| | `--jobs N` | How many files at the same time |

## The report

After each run you find `_wav2flac/run-0001.txt` (then `0002`…) with what was done, the errors, and the files left
alone with the reason.

| Message | What to do |
| --- | --- |
| *Damaged file: …* | The WAV is broken. Listen to it: if it is good, export it again from an audio program |
| *FLAC would not be smaller* | Nothing: very short or noisy files do not get smaller |
| *Cannot be read* | Files that exist only in the cloud (OneDrive, Dropbox) must be downloaded first |
| *not enough free space* | Free some space and start again: what was done stays done |
