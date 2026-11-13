# 2026-11-14 — cancelling an export, from the button a person presses

Last reviewed: 2026-11-14

Scope: the real app on macOS (M5) driven through `scripts/or_ui.py`. The
cancellation *ordering* was already fixed and pinned earlier in this mission
(a cancel after `writer.finish()` made a published export report `cancelled`;
a `DurabilityUncertain` publish was reported as failed). What had never been
done is the part a person actually experiences: press Export, watch it run,
press the `×` in the top bar, and read what the workspace says next.

## The journey

`scripts/ui_scenarios/export-cancel.json` — **PASS**, 78 steps, macOS:

1. New project, import `long720_h264_aac.mp4` (6 s), insert it at `0/1`.
2. Insert nine more copies at `6/1` … `54/1`, waiting for the Insert dialog to
   close after each, until the track reads `10 clips` (a 60 s composition).
3. Export → `Keep every pixel` (Matroska, lossless) → `Continue`.
4. `wait_key cancel-export` — the control exists only while a job is active, so
   this step is itself the assertion that the export started.
5. Tap `cancel-export`.
6. `wait "Export cancelled"` — budget 180 s, because a cancel must win against a
   lossless encode that is already writing.

Result: the top bar reads **`Export cancelled`** in the status slot
(`shot-cancelled-76.png`, OCR `[430, 23] … Export cancelled`), the semantics tree
carries the same sentence (`tree-cancelled-77.txt:25`), and the receipt the export
would have produced (`Exported …`) never appears.

## Why the profile and the length matter

The first drafts of this journey were dishonest and failed for the right reason:

- A two-clip 12 s MP4 export **finished before the cancel step ran**, so
  `cancel-export` was already gone and the tap had nothing to press. That is the
  product behaving correctly — the control mirrors an active job — and the
  journey was wrong to assume a short export stays cancellable.
- A 24 s lossless export also finished inside the harness's per-step budget for
  the same reason.
- 60 s of lossless Matroska keeps the job running long enough that step 5 races
  a real encode, which is the condition under which the earlier cancellation
  defects could appear.

## What this journey would have caught

The two defects fixed earlier in the mission, if they had still been present:

- A `cancelled` verdict for a file that was published (the receipt said the
  export never happened).
- A published export reported as failed (a delivered file, a failure notice).

Both are also pinned by paired unit tests; this journey is the pointer-level
version, so a regression in the *wiring* — a cancel button that no longer reaches
`ExportFlow.cancel`, a status slot that stops rendering — is caught too.

## What it does not prove

- The output directory is not inspected afterwards: the harness cannot read the
  picker's answer back, so "the partial file was removed" is asserted by the
  unit tests, not here.
- Only the macOS leg has run. Debian and Windows need the same journey; the
  cancel path has no platform branch, but a Windows file lock on a half-written
  export is exactly the sort of thing that would only show there.
