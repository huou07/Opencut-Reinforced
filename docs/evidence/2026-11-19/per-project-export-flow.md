# One export flow per project — the shell could describe exactly one

**Date:** 2026-11-19
**Host:** macOS M5

## The defect

`AppShell` held a single `ExportFlow`:

```dart
late final ExportFlow _export;
```

That flow carries the job, the destination being published, the failure message
and a 400 ms poll timer. One instance for the whole window means every tab shares
it, and two behaviours follow:

1. The export button is disabled by `!_export.isActive`, so a project exporting
   in the BACKGROUND disabled export for whichever project was in front. The
   person sees a disabled button on a project that is idle, with nothing on screen
   saying why.
2. The top bar's cancel button is shown by the same flag and calls
   `_export.cancel()`, so it cancelled **the other project's job** — a cross-project
   write, which is exactly what the multi-project model exists to prevent.

Neither is visible in a single-project test suite, and both are the sort of thing
that only appears with two projects open at once, which is the point of the
feature.

## The fix

`final Map<ProjectSessionHandle, ExportFlow> _exports = {}` keyed by SESSION, not
by tab id: a tab's id becomes the project id once a summary arrives, and
re-keying a flow mid-export would lose the job it is tracking. `_exportFor(session)`
makes one on first use; `_export` is the flow of the project in front, if any.

Three consequences had to be handled rather than discovered later:

- **A background summary must not replace the editor's view.** `onProjectSummary`
  is ignored unless the session is the active one. A background autosave or a
  background export reporting progress would otherwise rewrite the name, revision
  and dirty flag of the project in front.
- **The tab strip is the only place a background export is visible.** The strip
  already had an `activity` slot with a spinner; nothing ever set it. It is now
  driven from the flow's `isActive`, cleared when the flow goes idle, so the
  marker means "working now" rather than "has exported at some point".
- **Closing a background tab had to refuse while it exports.** The editor refuses
  (`_leaveCurrentProject`), so a background tab that closed silently would lose a
  file that the same action refuses to lose one tab over.

## Proven red

Four mutants, each failing a named lane in `apps/or_app/test/widget_test.dart`:

| Mutant | Lane | Failure |
|---|---|---|
| `_export` returns `_exports.values.first` (one flow again) | `a background export belongs to its own tab, not to the one in front` | `Expected: no matching candidates / Actual: Found 1 widget with key [<'cancel-export'>]` |
| `_syncTabActivity` deleted | same | `Found 0 widgets with key [<'project-tab-activity'>]` |
| the close refusal deleted | `closing a background tab that is exporting is refused rather than silently dropping the file` | `Expected: <0> / Actual: <1>` (a `close` call went through) |
| (recorded, not asserted) a colour-only tab marker | — | decoration, not signal |

## A test-harness fact this cost

`pumpAndSettle` **cannot** be used once an export is running: the flow polls every
400 ms and each poll schedules a frame, so "settled" never arrives and the lane
times out after ten seconds. The two lanes pump a fixed 300 ms span instead
(`_pumpSpan`), which keeps the job running when the assertions read it — the same
shape a person sees while something is encoding.

## What this is not

- No job centre: a background export is visible as a spinner on its tab and as
  the top bar's status once that project is in front. There is no list of every
  job across every project, which is what a real queue UI needs.
- The `ExportGate` (`docs/evidence/2026-11-19/export-gate.md`) still bounds
  encoders machine-wide at 2; this change makes the UI honest about which project
  owns the one that is running, it does not add more of them.
- No per-project CPU/GPU budget beyond the gate: preview and decode keep their own
  runtime budgets.
