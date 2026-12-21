# Glossary

One definition for every concept users meet, for users and developers alike. Each entry says
what the word means, where it appears (with its representation in a registry — an icon, an
error code, a config key, a unit — when it has one) and where to read more. A word means one thing everywhere: a change that brings a new
concept adds its entry here in the same pull request, and the concept's code has one domain
definition and one logic ([AGENTS.md](../AGENTS.md), pillar 3). "To be defined" marks a concept
whose definition is not settled yet.

Entry format, alphabetical under a letter heading:

```
### Term

What it means, in one to three plain sentences; how it differs from a neighbouring term.

Where: the screens, endpoints, commands, fields or files that show it. Registry key (if any).
Defined in: `path/to/domain/module` · See: link to the doc that explains it.
```

## D

### Diary

The list of the changes made by a run, written before each one. Undo reads it backwards.

Where: `_wav2flac/run-NNNN.jsonl`. Defined in: `src/journal.rs`

## F

### Fit

How well FLAC can hold a file: *exact* (every sample is kept) or *rounded* (24 bits are not enough).

Where: preview, `--lossy`. Defined in: `src/audio/encode.rs` · See: [user guide](user-guide.md)

## P

### Plan

Everything a run would do, decided without changing anything. The preview is the plan.

Where: preview. Defined in: `src/plan.rs`

### Proof

Rebuilding the original from the FLAC and comparing every byte with the file on the disk.

Where: before an original is put away. Defined in: `src/audio/rebuild.rs`

### Protection

Leaving alone the samples near an instrument or project that opens them by name.

Where: preview, `--ignore-instruments`. Defined in: `src/protect.rs`
