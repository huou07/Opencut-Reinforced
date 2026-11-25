# The reuse was real and the window forgot it

`docs/evidence/2026-11-21/frame-reuse.md` measured the win: a re-export of a graded
ten-minute project copies 17 683 of 18 000 frames instead of compositing them. The matrix's
dirty-region row named one limitation in the same breath — "the GUI remembers only one
delivery per project for the session" — which reads like a small note and is not. The memory
was a `Map` field in `_AppShellState`:

```dart
final Map<String, String> _lastDeliveries = {};
```

Quit the window and every one of those paths is gone. A person who exports a sequence, looks
at it, closes the editor and comes back the next morning gets a full render — and no
sentence saying why, because `_exportReuseFor` answers `null` and the dialog's
`export-reuse-note` is not drawn at all. The fast path existed and the address to it did
not.

## What is stored, and what is deliberately not

Only the folder path, per project id, in `deliveries.json` beside the editor preferences:

```dart
class DeliveryMemory {
  final Map<String, String> deliveries;
  DeliveryMemory withDelivery(String projectId, String path) => ...
  String? forProject(String projectId) => deliveries[projectId];
}
```

The plan that says WHICH frames still match stays where it was — a
`<folder>.plan.json` sidecar written by the exporter — and the host still decides. That
separation is the whole safety argument: a stale, hand-edited or copied-across-machines
record costs a full render, never a wrong file, because `reuse_plan` in
`crates/or_app_bridge/src/preview.rs` refuses on every reason it cannot trust (no sidecar, an
unreadable one, another schema, a folder that is not a sequence, a different shape, a
different length) and says which in a sentence. This file cannot make the exporter reuse a
frame the plan did not name.

It also could not go into the project file: a delivery folder is a fact about one machine's
file system, and a project opened on another machine must not inherit a path that does not
exist there.

## Why a change and not a whole value

`DeliveryMemoryStore.record` takes the project and the path and loads before writing, for the
reason six earlier increments in this repository learned the hard way (AC11–AC14): the
surfaces that write a preference file do not share a cached copy, and a save of a copy read
earlier drops whatever a sibling recorded since. `record` is the only writer, and
`apps/or_app/lib/shell/app_shell.dart` calls it as `unawaited(_deliveryMemory.record(id, path))`
inside `onExported` — no await, because a failed preferences write must not turn a delivered
file into a reported failure.

## The reading side

`_loadDeliveryMemory` runs beside `_restoreSession` and `_loadWelcome` in `initState`, and a
failure is silent: the person loses a fast path they did not know about, and an error line
about a preferences file would be noise in front of the work. That is the same rule the tab
list follows.

## Proven red

| mutant | result |
|---|---|
| `unawaited(_loadDeliveryMemory());` removed from `initState` | `Found 0 widgets with key [<'export-reuse-note'>]` — this window has delivered nothing, and the project's earlier delivery is invisible |
| a whole value saved instead of a change (`save(memory)` without loading first) | `two records in a row both land` fails: the second record drops the first |
| the promise answers from the address alone (`_exportReuseFor` in `_chooseExportOptions`) | `Found 1 widget with key [<'export-reuse-note'>]` in "a remembered delivery whose folder is gone is not promised" |
| the resolved promise is passed to every profile instead of the sequence only | `Expected: null / Actual: '/tmp/Reuse-frames'` in "the export dialog promises a reuse only when there is one" |
| `onExported` records every destination, not only a sequence | `Expected: '/tmp/mixed-frames' / Actual: '/tmp/mixed.mp4'` in "a finished file does not displace the sequence a project delivered" |

The journey lane is `apps/or_app/test/widget_test.dart::a delivery from a previous launch
still offers its frames`: an injected store carrying `project-id → /tmp/earlier-frames`, a
freshly created project, the sequence profile chosen, and then both halves of the same
decision asserted — the note is drawn, and the path reaches
`gateway.lastExportReuseFrom`. The existing lane above it (nothing delivered → no note; a
file profile → no note) still passes, so the question and the answer are still one function.

## The cost of remembering: an address can outlive its folder

Persisting the address created the case the in-memory map could not have: a person
deletes or moves the delivered folder, and the next launch still holds its path. The
host would refuse it — `reuse_plan` checks the sequence, the shape and the plan
sidecar, and says which — but the dialog speaks FIRST. It would print "frames this
project has not changed are copied" and then start a full render, which is precisely
the failure the one-function rule exists to prevent.

So the promise and the request now differ in one deliberate way.
`_exportReusePromise` asks `deliveryLooksReusable(path)` — does a folder exist there,
and does a `plan.json` sit beside it — before the dialog is drawn; `_exportReuseFor`
still returns the address, and the request still sends it, so the host remains the
decider. Answering "cannot tell" (a permission error) means the dialog stays quiet,
because a missing note costs nothing and a wrong promise costs the person their
patience. The claim about which FRAMES still match is untouched by this check: that
needs the project and belongs to `reuse_plan`.

Wiring it in caught a second defect immediately, in my own edit: resolving the promise
once and passing it to every profile sent `reuseFrom` for an MP4, which cannot copy
frames. The existing lane "the export dialog promises a reuse only when there is one"
failed with `Expected: null / Actual: '/tmp/Reuse-frames'` and the fix restored the
per-profile question. Two lanes, one rule.

## A finished file is not a delivery

`onExported` was called with a destination and a detail line, and the shell recorded
that path as the project's last delivery whoever asked. Only a PNG sequence is a
delivery a later export can copy unchanged frames from: an MP4 is one inter-frame
stream, so `export start --reuse-from` refuses it with its own sentence
(`--reuse-from can only copy frames into a PNG sequence; an encoded delivery is one …`).
Recording the MP4's path therefore did not merely waste a memory slot — it REPLACED
the sequence folder, and the next sequence export rendered every frame with nothing
in the dialog to explain why. Persisting the address made that loss survive restarts.

The profile now travels with the callback:
`void Function(String destination, String? detail, ExportProfile profile) onExported`,
carried by `ExportFlow._profile` from the choice that produced the job, so the shell
decides on the same fact the job was started with rather than on a path's shape. The
guard is `profile == ExportProfile.pngSequence`.

Proven red: dropping the guard makes the lane report
`Expected: '/tmp/mixed-frames' / Actual: '/tmp/mixed.mp4'` with the reason "a video is
not a delivery a sequence can copy frames from, so the folder the project last
delivered has to survive it". The first version of that lane passed under the mutant —
it reused the same fake path for both exports, so the overwrite was invisible; the
lane only bites when the two destinations differ, which is the whole defect.

## Measured

`flutter analyze --no-pub` → `No issues found! (ran in 2.4s)`; `flutter test` in `apps/or_app`
→ **901 passed, EXIT=0** (888 before: ten `delivery_memory_test.dart` lanes, the restart
journey, the stale-address journey, and the two existing reuse lanes which still hold their
own direction).

## What this is not

- Not a claim that reuse works for an encoded profile. It does not: an MP4 is one
  inter-frame stream, and `_exportReuseFor` still answers `null` for every profile but
  `pngSequence`.
- Not a fix for re-exporting INTO the same folder. At the time of this page
  `check_sequence_destination` refused a non-empty folder, so the GUI's suggestion for a
  second export was a NEW folder name — the reuse source and the destination were always
  different folders. **Superseded on 2026-11-25**: a sequence export now replaces the folder
  in place, so the same address can be both, and the dialog says so
  ([a refresh in place](../2026-11-25/a-refresh-in-place.md)).
- Not a validity check on the frames. The dialog asks only whether the folder and its plan
  sidecar are still there; whether the frames still match is `reuse_plan`'s answer, and it
  still refuses with its own sentence and renders everything.
- Not a cap. The map grows by one entry per project that has ever delivered a sequence, and
  nothing prunes it. A project deleted from disk keeps its row until the file is edited;
  that is bounded by the number of projects a person has exported, which is why it has not
  earned a reaper yet.
