# A job centre: the workspace could run work it could not describe

**Date:** 2026-11-19
**Host:** macOS M5

## The gap

After `docs/evidence/2026-11-19/per-project-export-flow.md`, each project's export
belongs to its own flow — but there was still no surface that answered **"what is
this machine doing?"**. A background export was a spinner on a tab and one
sentence in the status slot of whichever project happened to be in front. With
three projects open and two encoders running (the `ExportGate` allows two), a
person could see at most one of them.

Part B §5 asks for exactly this: progress, errors and status **per project**, and
Part B §7 asks that a background job stay visible while the person does something
else.

## What was built

`apps/or_app/lib/shell/job_center.dart`:

- `OrJobEntry { projectId, projectName, kind, state, completed, total, detail,
  failureMessage }`. `projectId` is carried but not drawn: two projects may both
  be called "Untitled", and a cancel target resolved by display name would stop
  the wrong export. `projectName` is what a person reads, `projectId` is what a
  cancel is aimed at.
- `OrJobEntry.fraction` returns **null** when the engine has not reported a
  measurement. Null, not zero: a bar pinned at 0% and a bar with no measurement
  are different statements, and only one of them is true.
- `JobCenterDialog` — a dialog, because "what is my machine doing?" is asked from
  anywhere and there is no project whose panel could own the answer. Title
  `Work (N running)`; an empty centre says what *would* appear there rather than
  asking a question, and `Refresh` is offered only when it can be applied.
- A cancel button exists only while a row is running — a cancel on finished work
  is a control that cannot do what it says.

`AppShell` reads its rows from the flows it already holds (`_jobEntries`), so the
centre never asks the engine a second question and cannot disagree with the tab
strip. Palette action `Show Work in Progress` (key
`command-show-work-in-progress`), offered only when at least one flow exists.

## Proven red

| Mutant | Lane | Failure |
|---|---|---|
| rows draw `'Export'` where the project name goes | `job_center_test.dart::a job row names the project it belongs to` | `Found 0 widgets with text "Episode 01"` |
| `fraction` returns `0.0` instead of null | `a bar is drawn only when the engine has a measurement` | `Found 1 widget with key [<'job-center-progress-unmeasured-Export'>]` |
| cancel iterates every flow | `widget_test.dart::the job centre lists work from every project, not only the one in front` | `Actual: <2>` cancels for one press |
| cancel uses the project in front's flow | same lane | `Actual: <0>` |
| rows keyed by display name | `two projects with one name are told apart by their tab` | the second "Untitled" row would be the first |

The shell lane runs **two** exports on purpose. With one job running, "cancel
everything" and "cancel this one" both answer 1 and the lane cannot tell them
apart — the same shape as the vacuous lanes recorded earlier in this mission.

## What this is not

- It lists **exports** only. Imports, transcriptions and motion materialisation
  keep their own progress surfaces; they do not appear here, and a row for them
  would need per-job cancellation the shell does not have.
- It is a snapshot, not a live stream: the dialog reads the flows when it opens
  and offers `Refresh`. A dialog that repainted itself would need a listener per
  row and a way to stop it on close.
- It does not add capacity. The `ExportGate`
  (`docs/evidence/2026-11-19/export-gate.md`) still bounds encoders at two for
  the whole machine; this makes the two visible.
