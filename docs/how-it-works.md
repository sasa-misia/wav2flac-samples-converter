# How it works

## In short

```mermaid
flowchart LR
    F[Folder] --> C[classify<br/>what is each file?]
    C --> P[plan<br/>the preview]
    P -->|Start| R[run]
    R --> E[encode to FLAC] --> V{same bytes<br/>when rebuilt?}
    V -->|yes| J[write in the diary] --> M[put the original away]
    V -->|no| L[leave the original,<br/>report it]
    J -.-> U[undo]
```

## Modules

| Module | Job |
| --- | --- |
| `src/audio/source.rs` | Reads the structure of WAV and AIFF; refuses what is damaged |
| `src/audio/pcm.rs` | Converts samples to whole numbers and back, exactly |
| `src/audio/encode.rs` | Says whether a file fits, writes the FLAC |
| `src/audio/rebuild.rs` | Goes from FLAC to the original bytes; the same code proves each conversion |
| `src/classify.rs` | Says what a file is |
| `src/protect.rs` | Finds the samples used by instruments and projects |
| `src/plan.rs` | Decides everything without changing anything |
| `src/run.rs` | Carries out a plan |
| `src/journal.rs`, `src/undo.rs` | The diary, and the way back |
| `src/parameters.rs` | Every number and table that can be tuned, with its reason |
| `src/main.rs`, `src/gui/` | Terminal and window: they share all of the above |

## Why it is lossless

A FLAC keeps every sample as a whole number, so audio with up to 24 bits comes back identical by
definition. The rest of the file (header, loop points, markers, tags, unknown chunks, even
bytes that should not be there) is stored in FLAC *application* blocks, in the layout used by
`flac --keep-foreign-metadata`. The rare things that layout cannot describe go in one more block,
`w2fx`: a missing padding byte, loose bytes at the end of the audio, bytes after the last chunk.

Then the program does not trust itself: it decodes the FLAC it has just written, rebuilds the whole
original in memory, piece by piece, and compares it with the file on the disk. Only if every byte is
the same does the original move or go away.

The tests also decode with an independent library, and check that the official `flac` tool rebuilds the
same file.

## Why it is safe to interrupt

- A FLAC is written in `_wav2flac/parts` and gets its place only when it is complete and proved.
- The diary receives each change *before* it happens. Undo skips what did not happen.
- No file is ever replaced: a name already taken becomes `Kick (2).flac`.
- Two runs cannot work on the same folder together. Avoid running on a folder and on one inside it at the same time.
- A whole disk, your home folder, the system folders and what is inside them are refused.
- Undo deletes a FLAC only after checking again that its original is there with all its bytes, and that the FLAC has only
  the tags its conversion wrote: what you added since is nowhere else.

## Why no ffmpeg

Version 1 needed `ffmpeg` next to the program. FFmpeg does much more than writing FLAC,
but does not keep all the metadata of a WAV and does not prove the result. A FLAC encoder written in
Rust ([flac-codec](https://crates.io/crates/flac-codec)) is enough, inside a program of less than 10 MB.

Measured on 174 real samples (270 MB) with 10 threads: 150.4 MB, against 149.1 MB for the official
`flac -8`; 9 seconds against 4, because every file is also written safely to the disk and rebuilt.
