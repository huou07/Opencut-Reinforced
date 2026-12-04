# Three controls that reached nothing

**Date:** 2026-12-04
**Host:** Debian 13, 20 cores, 15 GB RAM
**Commit at the start:** `99d9bdf7` · **commit measured:** `949dd54c` + the working tree below
**Baseline:** `bash scripts/local_gate.sh debian` on `99d9bdf7` → all seven lanes `ok`, 150 s

## Why this is the first increment

The mission's audit (m00001) asked which features "have an implementation but no
complete workflow". Three of them were the same defect in three places: a verb
existed, the engine validated it, the CLI could run it — and the window either had
no control for it or had a control that drew nothing. Each was found by reading a
sentence the capability matrix already asserted and then looking for the code path
that would make it true.

## 1. Four effect kinds the tests could not reach

`crates/or_app_bridge/src/api/project_clip_settings.rs:1366` walked the effect
kinds with `(1..=20u8)` while the writer's own ceiling,
`const LAST_EFFECT_KIND: u8 = 24` (`crates/or_app_bridge/src/api/project.rs:3851`),
says 24. Kinds 21–24 — Glitch, EdgeDetect, Sketch, Vhs — had arms in that lane's
`match` that no iteration could enter.

The user-visible consequence is the worst shape a bug can take: **the inspector
answers success and the clip does not change**. Nothing was measured wrong, because
nothing was measured.

Fixed by making the ceiling `pub(crate)` and spelling it once
(`(1..=crate::api::project::LAST_EFFECT_KIND)`). Verified by mutation rather than
by reading:

| mutant | before the fix | after the fix |
|---|---|---|
| `21 if false => Some(EffectReference::Glitch { .. })` in `effect_from_view` | lane PASSED | `assertion left == right failed: Glitch { distance_milli: 6000, band_milli: 125 } was named on an empty clip and the clip ended with []` at `project_clip_settings.rs:1477` |
| the Vhs arm disabled | `a_caller_that_changes_one_effect_replaces_only_that_entry` fails | same |
| the Glitch arm disabled | `every_kind_the_writer_knows_is_appended_when_a_caller_names_it` fails | same |

## 2. A saved transition could be saved and never forgotten

`ProjectTransitionHandle::deleteTransitionPreset` (`apps/or_app/lib/project/project_gateway.dart:542`),
`ProjectHostHandle::delete_transition_preset`, `TransitionPresetStore::delete` and
`or effects transitions delete` all existed. No screen called any of them: one
grep for `deleteTransitionPreset` outside the gateway files returned nothing.

So a transition saved under a wrong name was in the picker for ever, and the only
way to remove it was a terminal. The row that offered it (`transition-saved-<slug>`
chip plus an eye to preview) now also offers a bin
(`transition-forget-saved-<slug>`, `Icons.delete_outline`), which asks
(`transition-forget-confirm`, "Keep" / "Forget") and then calls the store. A
`false` from the store keeps the chip and says
`That transition could not be removed from the store.` — a store that answered
"no" is a fact, not a success.

Lane: `a saved transition can be forgotten from the row that made it`. Mutants
`final gone = false;` and deleting the store call both make it fail.

## 3. A sequence could be made, opened … and never removed — and the drill-in drew nothing

`docs/reference/capability-matrix.md:48` said "The app can now MAKE a sequence
…**and remove one**". Half of that was false: `removeTimelineSequence` had no
caller in `apps/or_app/lib`. The terminal could do it
(`or timeline remove-sequence`, `crates/or_cli/src/commands.rs:8891`).

The bin now sits beside the pencil on the contents panel
(`sequence-contents-remove`), asks (`sequence-remove-confirm`, "Keep" / "Remove"),
and runs `ProjectHostHandle::remove_timeline_sequence`.

The signature matters. It answers `Future<String?>` — `null` landed, a sentence
refused — rather than `bool`, because the one refusal a person meets here is the
engine's `TIMELINE_SEQUENCE_IN_USE` ("A clip still draws that sequence. Remove the
clip, or point it at another sequence, before removing the sequence."), and
collapsing it into `false` would print "could not be removed" over the only
sentence that says what to do. A refused removal leaves the drill-in open; a
successful one closes it, because a panel drawing a sequence id that no longer
resolves is worse than no panel.

**Then the lane found the second defect, which is the more serious one.** The
first version of the test reached the clip's own context menu, tapped **Show
sequence contents**, and found nothing on screen: `Found 0 widgets with key
['sequence-contents-remove']`, and no sequence text anywhere in the tree.

`_EditorToolPanel._toolBody` (`apps/or_app/lib/screens/editor_shell_preview_screen.dart`)
tested `selectedTool == 'Media'` **before** testing `sequence != null`. Media is
the tab a project opens on (`String _selectedTool = 'Media';`). So the menu item
ran, the sequence was read, `_openSequence` was set — and the media library was
drawn over it. Every fact the matrix asserted about reading a sequence, adding a
track to it and putting a title in it was true of the *state* and false of the
*screen*.

The drill-in is now the first branch of `_toolBody`, above every tool, and the
comment says why it has to be first rather than merely first-non-Media. Proven by
putting the branch back where it was: the lane fails again with
`Actual: _KeyWidgetFinder:<Found 0 widgets with key [<'sequence-contents-remove'>]>`.

Lanes: `a sequence is removed from the panel that was reading it` (Keep removes
nothing, Remove removes exactly that id, the panel closes) and `a refused sequence
removal says why and keeps the panel` (the engine's sentence reaches the person,
the panel stays). Both walk the clip's context menu at 1280×800 — no lane mounts
the panel directly, which is what let the ordering bug hide.

## 4. The gate said "passed" for three lanes it had just skipped

`scripts/local_gate.sh` had a branch that printed
`== flutter lanes skipped: flutter is not on PATH` and then wrote
`"status": "passed"` into its report, because `status` is only ever set to `failed`
by `run_lane`. The same was true of the `.dart_tool is absent` branch: three lanes
did not run, the report said the gate passed.

That is the reporting shape this repository has spent many receipts correcting — a
claim about the PRODUCT made from a run that could not check it. A host without
Flutter has not found a defect, so the run must not fail; it must not be able to say
it ran the whole gate either.

`status` is now `partial` when anything was skipped, the report carries
`"skipped": [...]`, and `partial` still exits 0. Measured both ways on the same
tree:

```
$ env -i HOME=$HOME PATH=/usr/local/bin:/usr/bin:/bin OR_LOCAL_GATE_LIGHT=1 \
    bash scripts/local_gate.sh selftest-partial
== flutter lanes skipped: flutter is not on PATH
== 3 lane(s) did not run on this host: flutter-static flutter-analyze flutter-tests
{ "label": "selftest-partial", "status": "failed", ..., "skipped": ["flutter-static", "flutter-analyze", "flutter-tests"] }
```

(that run also lost `cargo`, so it failed for a second reason and the two facts are
both in the report: skipped lanes and `first_failure: hygiene`). With `cargo` on
PATH and Flutter absent, the same run reaches four `ok` lanes and writes `skipped`
while failing only on `shellcheck` being missing.

## 5. The gate ran the wrong Flutter, and the docs said to

`docs/operations/local-lab.md:110` and `docs/reference/testing.md:37` both put
`$HOME/or-build/flutter/bin` on `PATH` for Debian. The tree is resolved against
`$HOME/.local/share/flutter` (3.47.7, Dart 3.13.5) — `apps/or_app/.dart_tool/package_config.json`
says so, and there are three SDKs on this host. Following the documented setup
therefore produced, in `flutter test` only:

```
Can't load Kernel binary: Invalid SDK hash.
Hook exited with a reserved exit code: 253. Only 0, 1, 2, and 255 are in use.
Building native assets failed. See the logs for more details.
```

`flutter analyze` under the same wrong SDK was clean, which is what made this
expensive to diagnose: half the Flutter lanes passed.

`scripts/local_gate.sh` now reads the SDK out of `apps/or_app/.dart_tool/package_config.json`
and re-points `PATH` at it when they differ, printing both:

```
== using the Flutter the tree was resolved against: /home/huou07/.local/share/flutter
   (the one on PATH is /home/huou07/or-build/flutter, and a different SDK makes the native-assets hook fail)
```

Driven with the DOCUMENTED (wrong) SDK deliberately on `PATH`
(`PATH=$HOME/or-build/flutter/bin:...`): all seven lanes `ok`, 152 s,
`{ "status": "passed", "skipped": [] }` — the same result as the correct-`PATH`
run, which is the point: the gate is no longer sensitive to which SDK a person
happened to export. Both docs now say to put `~/.cargo/bin` on `PATH` and let the
gate choose Flutter.

## 6. The sequence picker: three more ways it did not work

Turning the drill-in into a scripted journey (`scripts/ui_scenarios/sequence-drill-in-remove.json`,
28 steps, 1440×900) found three defects that no widget lane had touched, because
every lane had handed the picker a project that was already in the state it needed.

**6a. A shot made from the picker was never placed.** With no sequences the picker
asks for a name, calls `onCreateSequence`, gets the new list, asks which sequence to
draw — and then placed it against `widget.project`, the snapshot taken when the
handler STARTED. Making a sequence is a command, so the project's revision moved
underneath that snapshot, and `_runProjectActionAtSnapshot` refused the placement
with `REVISION_CONFLICT` ("The project changed while this action was open"). The
person answered two dialogs and the timeline stayed empty. Fixed by re-reading
`widget.project` after the duration is known and inserting against THAT snapshot.

The journey caught it at step 13 — `wait_label "V1, 1 clip"` timed out after 30 s —
while `_FakeProjectGateway.createTimelineSequence` in `apps/or_app/test/widget_test.dart`
answered `ProjectActionResult(succeeded: true)` and **never moved the revision**. The
fake is now honest: it records the name in `createdSequences`, appends a
`ProjectSequenceSummary`, and calls `_timelineChanged` so the next call sees a stale
snapshot exactly as the packaged app does. Lane: `a shot made from the picker is
placed, not refused as stale`; with the fix reverted it fails `Expected: <1> / Actual: <0>`
on `gateway.placedCompoundClips.length`.

**6b. Every placed sequence clip was five seconds long.** `ProjectRationalTime(BigInt.from(5), 1)`
was hardcoded at the insert. A compound clip's window CUTS the nested programme
(`crates/or_app_bridge/src/preview.rs` draws it at `offset = time − clip.timeline_start`),
so placing a twenty-second shot delivered five seconds of it and dropped the other
fifteen with nothing on the screen saying so. The length is now read from the shot's
own tracks (`_sequenceContentLength`: the maximum `timelineEnd` across its clips,
through `onReadSequenceTimeline`), and an EMPTY shot still gets the five-second
placeholder — a zero-length clip is one the engine refuses, so the alternative would
leave a fresh shot unplaceable until it is filled. Read failures say so:
`The sequence "<name>" could not be read, so the clip was placed five seconds long. Drag its edge to match the shot.`
Lanes: `placing a sequence clip is as long as the shot it draws` (12 s + 8 s of inner
clips → placed `20/1`; with the fix reverted `Expected: '20/1' / Actual: '5/1'`) and
`an empty sequence is still placeable, five seconds long`.

**6c. With no video track it named a chore instead of doing it.** The picker said
"Add an unlocked video track first." while the media insert dialog had already closed
that dead end — `showInsertTimelineDialog` calls `onEnsureTrack` and retries against
the refreshed list (`apps/or_app/lib/screens/editor_timeline_panel.dart`). Two dialogs
offered the same insert and applied two rules, one of them worse. The picker now
ensures the track through the same `onEnsureTrack` callback, re-searches the refreshed
tracks (`_firstVideoTrack`), and refuses only for a track somebody deliberately
LOCKED ("Unlock the video track first.") — unlocking is not that handler's decision.
Lane: `placing a sequence clip creates the track it needs`.

The journey itself now stands as the real-GUI evidence for this row: picker → name
dialog → placement (`V1, 1 clip`) → clip menu → **Show sequence contents** → panel
drawn → bin → confirm → the engine's own `TIMELINE_SEQUENCE_IN_USE` sentence
("A clip still draws that sequence…") with the panel still on screen. Screenshots
`shot-sequence-picker-11.png`, `shot-drill-in-open-18.png`,
`shot-remove-confirm-22.png`, `shot-after-refused-removal-27.png` and the semantic
trees `tree-placed-shot-14.json`, `tree-after-refused-removal-26.json` are written
under `apps/or_app/build/ui-harness/artifacts/` by each run.

## What was NOT done, and why

- **No new crate, manager, service or abstraction.** The sequence removal is a
  callback on the panel that already knows which sequence is open.
- **No project-format change.** Every verb used here already existed and already
  had its undo entry, validation and capacity checks.
- **Nothing about plugins or Rive.** Plugin System stays deferred; Rive stays an
  optional component behind its official C++ runtime.

## Gate

`bash scripts/local_gate.sh debian` at `949dd54c` + this tree: hygiene, rust,
clippy, format, flutter-static, flutter-analyze, flutter-tests → all `ok`, 155 s,
`"skipped": []`. The new lanes run inside the existing `flutter-tests` lane; the two
Rust lanes are untouched by the ceiling fix (`crates/or_app_bridge` compiles, its
4 lanes pass).

## One dead field removed

`EditorShellPreviewScreen.onAddSequenceTimelineMarker`
(`apps/or_app/lib/screens/editor_shell_preview_screen.dart:165` and `:637`) was
declared, passed by nobody, and read by nobody: the sequence marker path goes
through `onAddSequenceMarker` (`String sequenceId, ProjectRationalTime, String`),
which the shell does supply at `apps/or_app/lib/shell/app_shell.dart:1892` from
`_addSequenceTimelineMarker`. A scan of every `this.onX` constructor parameter
against every `onX:` call site found exactly two with no non-null site — this one,
and `onPreview` on the three viewer overlays, which is deliberate (a host that
ignores it still gets the committed value, per its own doc comment).
