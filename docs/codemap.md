# Code map — where to look, what to reuse

The short, hand-written part of the map: the shared building blocks a change must reuse instead
of copying, and the files many changes touch. For every source file with its one-line purpose,
run `agents codemap` (generated on demand, never committed).

## Reuse before writing

A second implementation of one of these is a bug waiting to happen (two rules that drift apart).
Add a row whenever a shared building block appears.

| Need | Use |
| --- | --- |
| A name that is free | `files::FreeNames` |
| Move a file | `files::move_file` |
| Write a file before it takes its name | `files::new_part`, `files::discard` |
| Visit a folder | `files::walk` |
| A path in the diary | `files::relative`, `files::inside` |
| A number with its word ("1 file") | `report::counted` |
| Progress and stop | `plan::Control`; in the window, `gui/job.rs` |
| Colours, buttons, cards | `gui/theme.rs` (same file as in vst3-list: change both) |
| Licences of the crates | `scripts/licenses.py` (same file as in vst3-list: change both) |
| Test sound files | `tests/common/mod.rs` |

## Hot spots (touched by most changes)

Claim one on the board before editing (`agents claim <slug> <you>`), keep the edit to your own
paragraph, rebase early ([parallel work](agents/parallel-work.md)).

| File                       | Why it is hot                         |
| -------------------------- | ------------------------------------- |
| `CHANGELOG.md`             | every user-visible change adds a line |
| `docs/roadmap.md` (Status) | every finished step updates it        |
| `src/parameters.rs`        | every table and limit                 |
| `src/plan.rs` (`Options`)  | every new choice                      |

## Large files

Read the part you need (search first, then a line range); split them along their seams when a
change makes them grow.

None yet.
