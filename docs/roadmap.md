# Roadmap

What remains, in priority order, with enough context to pick each item up. Decisions:
[decisions/](decisions/README.md). Plans for multi-step items: [plans/](plans/TEMPLATE.md).

## Status (2026-12-29)

Where the work stands, to pick it up later (≤ 30 lines; history goes to `CHANGELOG.md`):

- Version 2.1.0: new icon and look, safer undo and moves. Not tried by hand on a Mac.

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
| GUI-02 | Show the options before *Start* | idea | *Delete the originals* is below it, out of sight in a small window |
| GUI-03 | Screen readers | idea | needs the `accesskit` feature of eframe, a new dependency |
| UND-01 | Undo with a diary damaged in the middle | idea | refused as a whole today; the readable lines could still be undone |
| UND-02 | Give back the read-only attribute | idea | lost when the original was deleted and is rebuilt from its FLAC |
| UND-03 | Clean the `.part` files of an interrupted undo | idea | nothing is lost, but they stay in the folder |
| AUD-01 | WAV larger than 4 GB (RF64) | idea | refused today, with the reason |

## Open questions

Decisions waiting for the maintainer, including inferred rules not yet confirmed:

None now.
