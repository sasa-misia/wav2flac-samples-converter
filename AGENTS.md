# AGENTS.md

Instructions for AI agents (and humans) working on this repository — the single source; other
agent files only point here. Rules, not a manual: details are one link away. When a rule is in
the way of the user's request, ask.

## What this project is

Converts sample libraries (WAV, AIFF) to FLAC with proof that nothing is lost, tidies up the other files, and can undo everything. For music producers, as a window and a terminal program on Windows, macOS and Linux.

Read first: [README.md](README.md), [docs/README.md](docs/README.md).

## Commands

```bash
cargo run -- FOLDER               # terminal program, preview only
cargo run --bin wav2flac-gui       # window
bash scripts/check.sh              # format + lints + tests + agent files
bash scripts/package.sh SYSTEM     # files of a release, in dist/
```

Check what the change can break, no more:

- Only manuals (`*.md`, `LICENSE`): `agents check`, a few seconds. No build, no tests.
- While working: only the tests of the part you touch, such as `cargo test --test round_trip`.
- Before committing anything else: `bash scripts/check.sh`, once. If it grows beyond a minute or two, choose the
  affected tests here and leave the whole suite to GitHub and to releases.

Gate the commit on the exit status, never on piped output. `agents <cmd>` means `python scripts/agents.py <cmd>`.

## Pillars (never weakened; changed only by the maintainer)

1. **Never invent; state assumptions.** Missing data stays missing (never a silent default);
   missing or invalid is an issue, never "ok". Derived values only from an authoritative source,
   and labelled. Every assumption is stated — in the code where the rule lives, where the value
   is consumed, in the pull request and in replies. Read what inputs say, not what producers
   usually write. Errors are never swallowed: they reach the caller with their context.
2. **One consistent, clean, intuitive interface** on every surface (window, command-line options and output, report, diary format, layout of the FLAC metadata): one concept,
   one name, one representation everywhere, from shared registries and reusable building
   blocks. The window and the terminal share `Options`, `Plan` and `report::summary`; a new choice goes in `Options` and in both.
3. **Reuse and extend the shared code; no redundancy, no dead branches.** Look up the
   [code map](docs/codemap.md) and `agents codemap` before writing a helper; extend or update the
   existing one, never a near-copy. Code left unused by a change is removed in the same change.
   One concept, one definition: one domain model and logic, one name, one representation, one
   [glossary](docs/glossary.md) entry, added in the same pull request. Tunable values and recognition tables live in `src/parameters.rs`, each with its reason.
4. **Modern standard practice; elegant, efficient code.** Rust 2024, no `unsafe`, clippy without warnings. Tests first
   for behaviour changes; the simplest design that fits; small focused files (≈ 200–400 lines,
   800 max); immutable updates; no needless work; comments say _why_; conventional commits.
5. **Robust, secure, fast, clean, scalable.** Validate at boundaries; never execute untrusted
   input; no secrets in code or logs; measure hot paths before and after on realistic inputs;
   layers with one direction of dependency. Files are read and written in pieces, never whole; every change on the disk can be interrupted at any moment. WAV and AIFF are read only in `src/audio/source.rs`: what it does not understand is kept as it is, what is damaged is refused.

## Product rules (do not break)

1. An original is moved or deleted only after its FLAC has given back all its bytes (`rebuild::prove`, called in
   `src/run.rs`; `tests/round_trip.rs`).
2. All metadata is kept. A file whose metadata cannot be saved stays intact and is reported (`src/audio/source.rs`).
3. A conversion with loss happens only on explicit choice, and always keeps the original, in `_old_wav_keep` (`Run::finish`).
4. Nothing changes before the user has seen the preview and said yes (`--apply`, *Start*).
5. A doubtful file stays where it is, with the reason (`Kind::Unsure`). Content decides before extension, extension
   before folder.
6. Every change is in the diary before it happens, and can be undone (`src/journal.rs`, `src/undo.rs`).
7. No file is ever replaced (`files::FreeNames`, `files::move_file`).
8. The programs are single files that need nothing installed (`scripts/package.sh`).

## Engineering conventions

- English everywhere (code, user-facing text, docs, commits).
- Every source file starts with one sentence saying what it is for (feeds the code map).
- `src/lib.rs` and its modules know nothing of the terminal or the window.
- Test on temporary folders or copies, never on a real library.
- Docs, plans and changelogs change in the same pull request as the behaviour they describe
  ([process](docs/agents/process.md)).

## How work flows

- Finished work goes to a pull request on GitHub; the maintainer reviews and merges. Never push to `main`. Steps: the `ship-change` skill.
- Fix the class, not the instance: a reported bug that reveals a class of problems is fixed,
  and tested, for the whole class; the pull request names the class.
- Other repositories and outward actions (issues, comments, messages, deploys elsewhere,
  repository settings) are off-limits without explicit consent; problems found in dependencies
  go to [known issues](docs/known-issues.md).
- Parallel sessions: one task = one worktree + one branch + one pull request; the board
  `.agents/board/` of the main checkout says who owns what — read it before starting
  ([parallel work](docs/agents/parallel-work.md)). Sibling branches are checked against each
  other for conflicts before they are reported ready.
- At the end of each task, the `retrospective` skill (usually: nothing to change). Workflow
  changes go through `evolve-workflow`: [lessons](docs/agents/lessons.md),
  [workflow changelog](docs/agents/workflow-changelog.md).

## Domain peculiarities

- Loop points survive in the FLAC, but many samplers read them only from WAV: users must be told.
- 32-bit float is common in sample packs and often does not fit in 24 bits (about a third of a real sample of 280 files).
- Kontakt, SFZ, Ableton and others open samples by name: `src/protect.rs` leaves those alone.
- The official `flac` 1.4.2 does not rebuild classic 24-bit WAV headers identically: compare with it only on 16 bits.

## Where to find what

| Need                                                  | Where                                                |
| ----------------------------------------------------- | ---------------------------------------------------- |
| Find a doc                                            | [docs/README.md](docs/README.md)                     |
| Reuse code, hot-spot files                            | [docs/codemap.md](docs/codemap.md), `agents codemap` |
| What a word means; add a concept                      | [docs/glossary.md](docs/glossary.md)                 |
| Why something was decided                             | [docs/decisions/](docs/decisions/README.md)          |
| What is done, next, open                              | [docs/roadmap.md](docs/roadmap.md)                   |
| Review a change against pillars and product rules     | `change-reviewer` agent                              |
| Ship a change (pull request, cleanup, deploy)         | `ship-change` skill                                  |
| Look back at the end of a task                        | `retrospective` skill                                |
| Record a lesson, add an agent or skill, change a rule | `evolve-workflow` skill                              |
| Modules, and why the conversion is safe               | [docs/how-it-works.md](docs/how-it-works.md)         |
| What users read                                       | [docs/user-guide.md](docs/user-guide.md)             |
| Recognise a new kind of file                          | `add-input-format` skill                             |
| Review file handling and undo for hidden failures     | `silent-failure-hunter` agent                        |

Agents and skills live in `.agents/` (neutral source); harness folders are generated from it
by `agents sync` — edit the source, never the generated copy.
