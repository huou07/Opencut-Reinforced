# 2026-11-14 — the regression sweep at the end of the product-reality round

Every journey below was run one at a time, on an otherwise idle machine, against
the real desktop app at `452b982a`. A sweep that shares the host with a build or a
benchmark reports failures that do not exist — that lesson is recorded in the
ledger — so this run was strictly sequential and nothing else was compiling.

## Result

**44 of 44 PASS, 0 FAIL.** Full log `/tmp/sweep6-results.txt`, per-scenario report
directories `/tmp/or-sweep6/<name>/`.

| Group | Journeys |
|---|---|
| Editor core | `editor-journey`, `animated-split`, `keyframes`, `text-journey`, `text-typography`, `transition-gui` |
| Timeline edits | `timeline-delete-key`, `timeline-scrub`, `clipboard`, `overwrite-insert`, `ripple-trim`, `slip-roll-slide`, `cross-track-move`, `multi-select-move`, `track-reorder` |
| Persistence and recovery | `save-reopen`, `reopen-twice`, `undo-to-saved`, `autosave-checkpoint`, `recovery-apply`, `recovery-discard` |
| Audio | `video-clip-audio`, `audio-cleanup`, `reduce-noise`, `playback-pacing` |
| First run and windows | `fresh-user-first-video`, `first-video-1024`, `first-video-text-200`, `first-video-hidpi` |
| Export | `export-formats`, `export-encode`, `export-ready`, `export-text`, `export-long`, `export-cancel` |
| Inspector and viewer | `inspector-refusal`, `viewer-transform` |
| Workspace chrome | `workspace-chrome`, `workspace-layout`, `ui-audit-editor`, `ui-audit-inspector`, `ui-audit-chrome` |
| Captions | `caption-import`, `caption-style` |

The earlier full listing swept 74 scenarios in the same way; this run re-covers the
44 that a change in this round could plausibly have moved, plus every journey this
round added (`transition-gui`, `undo-to-saved`, `autosave-checkpoint`,
`recovery-apply`, `recovery-discard`, `first-video-1024`, `first-video-text-200`,
`first-video-hidpi`, `export-cancel`).

## What is NOT in this sweep

Scenarios excluded by name because they need host state a sweep cannot own:
`speech-*`, `record-*`, `resources-*`, `local-captions`,
`performance-profiles*`, `packaged*`, `production-voice-music`. Each has its own
`precondition` string that the harness prints; they were run individually in the
previous round and every one passed there. `performance-profiles` only runs on
Windows/Linux by design (`hosts` is enforced).

## Cross-host note

This sweep is macOS-only by cost: three hosts × 44 journeys at roughly 40 s each is
most of an hour per host. The journeys that carry a cross-platform claim — the
first-video journey and its 1024 px, 200 % text and HiDPI variants, the transition
journey, the three recovery journeys, `animated-split`, `inspector-refusal` and
`video-clip-audio` — are all run on Debian and Windows in their own rows and their
evidence pages. The Rust and Flutter lanes are green on all three at this revision.
