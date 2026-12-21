# Roadmap

What remains, in priority order, with enough context to pick each item up. Decisions:
[decisions/](decisions/README.md). Plans for multi-step items: [plans/](plans/TEMPLATE.md).

## Status (2026-12-21)

Where the work stands, to pick it up later (≤ 30 lines; history goes to `CHANGELOG.md`):

- Version 2.0.0 is written and waits for review: window, terminal, undo, restore.

## Backlog

One row per item, updated in the same change that starts, finishes or finds part of it. Read it
before proposing work, to avoid duplicates. Ids never change and are never reused (an area
prefix and a number: `API-03`); a duplicate shows with
`grep -oE '^\| [A-Z]+-[0-9]+' docs/roadmap.md | sort | uniq -d`. Status: `idea`, `planned`,
`in-progress`, `partial`, `blocked`, `done` — `done` only when verified, and removed once
released. A fact not verified says so.

| Id | Item | Status | Notes, plan, links |
| --- | --- | --- | --- |
| REL-01 | Signed programs for Windows and macOS | idea | needs paid certificates; without them the system shows a warning |
| GUI-01 | Choose single files in the preview | idea | today the choice is by kind |
| AUD-01 | WAV larger than 4 GB (RF64) | idea | refused today, with the reason |

## Open questions

Decisions waiting for the maintainer, including inferred rules not yet confirmed:

- The repository has no licence: without one, nobody may legally reuse the code. Which one?
