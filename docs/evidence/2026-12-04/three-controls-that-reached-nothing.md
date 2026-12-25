# Three controls that reached nothing

**Date:** 2026-12-04
**Hosts:** Debian 13 (20 cores, 15 GB RAM), macOS 27.2 arm64, Windows 11 (MINGW64)
**Commit at the start:** `99d9bdf7` · **commits measured:** `63e0ad39` and the working
tree below (the three-host gate table is in [Gate](#gate))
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

## 7. Two more hosts: a lane that hung, two toolchains that agreed on their version, and three preconditions

Section 4 found that `scripts/local_gate.sh` printed a line for three skipped lanes
and still wrote `"status": "passed"`. The fix added a `partial` verdict with a
`skipped` array. The very next cross-host run found two more ways the same gate
reported on work it had not done.

**A lane with no bound does not fail, it waits.** The first macOS run of the gate
reached `flutter-static` and sat there: `dart format --output=none
--set-exit-if-changed .` at 0.0 % CPU and a 32 KiB resident set, for more than
twenty-six minutes, until it was killed by hand. Nothing in the report would ever
have said so, because the script had no per-lane timeout, so the honest description
of its state was "still running". Every lane is now wrapped in
`timeout "$lane_timeout"` (`OR_GATE_LANE_TIMEOUT`, default 3600 s), a lane killed
that way is reported as `TIMED OUT after Ns` and recorded as
`"first_failure": "<lane> (timed out)"`, and a host without `timeout(1)` prints one
`WARN` and runs unbounded rather than silently losing the bound. Verified with
`OR_GATE_LANE_TIMEOUT=4`: the report came back
`"status": "failed", "first_failure": "hygiene (timed out)"`.

Two defects in that fix were found by running it, not by reading it:
- `if ! cmd; then local code=$?` reads the status of the NEGATION, so every failure
  was recorded as exit 0 and a timeout could never be distinguished from a red lane.
  The command now runs first with `|| code=$?`.
- `first_failure` was assigned before the timeout branch, so a timed-out lane was
  tagged as a plain failure — the one word the report exists to get right.

**Two toolchains, one version string.** The same run failed `clippy` with

```
error[E0514]: found crate `serde` compiled by an incompatible version of rustc
 --> crates/or_core/src/lib.rs:1:5
   = note: the following crate versions were found:
           crate `serde` compiled by rustc 1.98.0 (88d9e12ae 2026-08-18)
   = help: please recompile that crate using this compiler (rustc 1.98.0 (88d9e12ae 2026-08-18) (Homebrew))
```

seven of them (`serde`, `serde_json`, `rusqlite`, `sha2`, `uuid`, `url`,
`subtitler`). Both compilers print `1.98.0`, which is why the message reads like a
corrupt target directory and not like a PATH problem. `cargo test` had run the
rustup toolchain; `cargo clippy` had found `/opt/homebrew/bin/cargo-clippy` (a
symlink into Homebrew's Cellar) because **the rustup `stable-<host>` toolchain on
that host has `cargo` and no `cargo-clippy`**. The gate now resolves the toolchain
`rust-toolchain.toml` pins, requires `cargo-clippy` beside `cargo` before accepting
a directory, and puts it first; when the `cargo` on PATH is already the rustup shim
in `CARGO_HOME/bin` it says nothing and changes nothing, because rustup honours the
pin itself. Verified both ways on Debian: silent on the normal PATH, and with a
1.90 `cargo` first on PATH it printed the banner and all lanes still passed.

**A Dart binary that hangs instead of failing.** With the toolchain fixed, the
Flutter lanes began and `flutter-static` hung again. The binary itself was the
problem: `/opt/homebrew/share/flutter/bin/cache/dart-sdk/bin/dart` carried
`com.apple.quarantine`, so every launch waited on a Gatekeeper assessment that never
answered — same bytes copied to another directory ran in milliseconds, and a copy in
the SAME directory under a different name ran too. `xattr -c` on the original did not
help; what worked was keeping the bytes beside it and making the name a symlink
(`cp dart real-dart && ln -s real-dart dart`). `spctl -a -vv` on the original said
`rejected (the code is valid but does not seem to be an app)` while
`codesign -v` was silent, which is exactly why this looked like a broken toolchain.
Recorded in `docs/operations/local-macos.md` under "A Dart binary that hangs with no
error".

With both fixed, the same commit `63e0ad39` gives:
`{"label": "macos", "status": "passed", "seconds": 221, "skipped": [], "host": "Darwin 27.2.0 arm64"}`
— seven lanes, from a host that had reported `partial` an hour earlier.

**A host precondition the report called a product failure.** Windows then failed
`flutter-tests` with

```
error: failed to run custom build command for `ffmpeg-sys-the-third v6.0.0+ffmpeg-9.0`
  called `Result::unwrap()` on an `Err` value: Could not run `PKG_CONFIG_ALLOW_SYSTEM_LIBS=1
  PKG_CONFIG_ALLOW_SYSTEM_CFLAGS=1 pkg-config --libs --cflags libavutil`
  The pkg-config command could not be found.
```

and the rust, clippy, format, `flutter-static` and `flutter-analyze` lanes all green
beside it. The prefix the hook wants is
`apps/or_app/.dart_tool/windows-ffmpeg-install` (`apps/or_app/pubspec.yaml:28`,
`windows_ffmpeg_install_root`), staged by `scripts/stage_windows_ffmpeg.ps1` from
`C:\orb\tmp\ffmpeg-8.1.3-install`; that directory did not exist in a fresh
`git worktree`, so the hook fell through to pkg-config, which is not installed on
that host. Neither error names the directory or the script. The gate now stages it
before the Flutter lanes when it is absent, because a fresh worktree is the normal
way this gate runs and a lane that needs a staged prefix should stage it rather
than ask a person to read a pkg-config message.

**bindgen needs `LIBCLANG_PATH` and its directory on `PATH`.** With the prefix
staged, Windows failed one lane further along:

```
C:\...\.dart_tool\windows-ffmpeg-install\include\libavutil/adler32.h:30:10:
  fatal error: 'stddef.h' file not found
Unable to generate bindings: ClangDiagnostic("... 'stddef.h' file not found\n")
error: failed to run custom build command for `ffmpeg-sys-the-third v6.0.0+ffmpeg-9.0`
```

`docs/reference/testing.md:54` lists `set LIBCLANG_PATH=C:\msys64\clang64\bin\libclang.dll`
as a prerequisite of the manual Windows run, and `scripts/run_windows_lane.ps1:44-50`
shows why the DIRECTORY has to be on `PATH` too: clang loads its sibling DLLs from
there, so naming the DLL alone leaves it unable to find its own compiler headers.
The gate now does both when `libclang.dll` is present and `LIBCLANG_PATH` is not
already set. Only the last of those three lines reaches the gate's `tail -20`, where
it reads as a broken tree.

With that, all seven lanes pass on Windows at the same commit:
`{"label": "win11", "status": "passed", "seconds": 1282, "skipped": [], "host": "MINGW64_NT-10.0-26300 3.6.10-5a1665c8.x86_64 x86_64"}`.

## 8. A diagnostic that outlived the run it was written for

`apps/or_app/lib/shell/app_shell.dart` carried `_journeyTrace(String message)` and
seven calls to it inside the media-import path — each one a synchronous
`File(target).writeAsStringSync(...)` with `flush: true` when the environment named
a file, inside the handler that also runs the import. The commit that added it,
`198016bb` on 2026-11-02, said so plainly: "Temporary diagnostic for the packaged
import hang; removed before release."

The defect it was written for was found and fixed on 2026-11-05 — the import decode
gate asked for a single in-flight lease and refused its own session, so every import
reported `DECODE_UNAVAILABLE` (written up in
`docs/archive/evidence/2026-11-05-guided-mode-typography-capability.md`). The
diagnostic stayed: 32 days, a release and 1 130 more test lanes later, nothing ever
set `OR_IMPORT_TRACE_FILE` — a grep for it across the whole tree returned exactly the
two lines of its own definition and use. The branch that wrote to disk was therefore
unreachable in every run, including the packaged journey it was written for, because
no script, scenario or lane ever exported that variable.

Removed: the helper and all seven calls. `flutter analyze --no-pub` clean,
`dart format` unchanged, `flutter test --no-pub --concurrency=8` 1 132 tests pass
(identical count before and after — the removal changes no behaviour, which is the
point: it was costing a check per import for a file nobody asked for).

This is a class, not an instance, and it is worth naming: a temporary instrument left
in a shipping path is invisible to every gate the repository has, because gates test
behaviour and the instrument's only effect is on a path no gate takes. Searching for
the commit wording ("temporary", "debug", "TRACE") is what found it; `TODO`/`FIXME`
searching does not, since the author wrote neither.

## 9. A file nothing imported, and what a graph scan can and cannot say

`apps/or_app/lib/project/motion_scene_snapshot.dart` (42 lines) was written by
`f16ba1ba` so "the editor can report [a render] after the dialog closes". Nothing
ever imported it: `MotionSceneSnapshot` appeared only inside its own file, and the
same commit's real path is `MotionMaterializationOutcome`
(`apps/or_app/lib/project/project_gateway.dart:5231`) built by
`rust_project_gateway.dart:2385` and consumed by
`apps/or_app/lib/shell/motion_materialize_dialog.dart:38`. Deleted after a
graph scan over `import`/`export`/`part` in every Dart file under `apps/or_app`
reported it as the ONE lib file with no importer, and a name scan showed its class
named nowhere else. `flutter analyze --no-pub` clean; 1 132 tests pass; the full gate
green at `bf5aa514` + this file.

What the scan cannot say, recorded because the distinction matters for the rest of
the audit: 36 public classes are named in no other file, and 34 of them are used
INSIDE their own file (private painters, `*State` widgets, records a single service
returns — `StaggerPlan`, `VoiceoverRequest`, `MediaImportOutcome`). Class-name
counting therefore cannot find dead Dart code; an import graph over whole files can,
and it found exactly one. The Dart analyzer's `unreachable_from_main` would answer
more precisely and is not available for a Flutter app.

## 10. A lane that tested a drive it had already let finish

`scripts/test_android_preview_runner.py` drives the real SAF runner with stub
`adb`/`flutter` binaries so the control flow can be checked in seconds. One of its
three cases, `test_picker_failure_stops_a_stalled_flutter_drive`, exists to prove
the runner KILLS a driver that has stalled once the native picker has failed.

Two defects, both found by attacking the lane rather than reading it:

**It could not see the kill it was testing for.** The stub driver was written as
`exec sleep 60`, and the stub directory places a `sleep` that exits immediately on
`PATH` (the settle waits the other cases would otherwise spend). So the "stalled"
driver finished at once, the runner waited on a process that had already gone, and
the case passed whether or not the runner ever called
`stop_process_tree "$drive_pid"`. Proved: deleting that call from the
`picker_status != 0` branch left the lane GREEN. The stub now spells
`exec /bin/sleep 60`, and deleting the same call makes the lane fail with

    subprocess.TimeoutExpired: Command '['bash', '.../scripts/run-android-preview-check.sh',
    'saf', 'integration_test.dart', 'driver.dart', 'fixture.apk', 'recovery.apk']
    timed out after 45 seconds

**Its bound was a performance budget nobody had measured.** The deadline was
`timeout=20`. The same case measures 15 s on Debian and 17–19 s on this Windows host
(three consecutive runs: 19.16 s, 19.20 s, 19.26 s), so a slow host crossed it and
the Windows `hygiene` lane went red with a message naming the stub script rather
than anything about the product — twice, on a commit that passed on Debian. The
bound is an assertion about stopping a stuck driver, not about speed: the stubs
hold the driver open for 60 s, so anything comfortably under a minute still fails a
runner that waits. It is now `STUB_RUNNER_TIMEOUT_SECONDS = 45`, defined once with
the measurements in its comment.

## 11. One catalog, described two ways

`or commands` answers in two forms. The JSON form serializes `CommandDescriptor`
and was always right. The text form spelled

```rust
let behavior = if command.id == "project.rename" {
    "mutates, transaction allowed"
} else {
    "mutates"
};
```

— a second copy, inside the printer, of a field the descriptor already carries
(`crates/or_core/src/application/types.rs:20 pub allowed_in_transaction: bool`). The
copy is invisible because `project.rename` is the only one of the 41 catalog entries
with `allowed_in_transaction: true`, so the two forms agree by coincidence. The
moment one command's allowance changed, the text form would have gone on describing
the old catalog while the JSON form said the new one.

The arm now matches on `(mutates_project, allowed_in_transaction)`. The two `reads`
arms are unreachable while every command mutates and are kept deliberately: the
match is over the descriptor's own flags, so a command that stopped mutating would
compile and print correctly instead of printing "mutates" until somebody noticed.

The lane had to be built twice. The first version compared the text lines against
the sentence each JSON descriptor implies — which cannot fail today for the reason
above, so it was not a guard. The shipped version,
`the_text_catalog_says_what_the_json_catalog_says`
(`crates/or_cli/tests/commands.rs`), reads `crates/or_cli/src/commands.rs` and
refuses the SHAPE: the printer's source may not contain a bare quoted command id.
Comments are stripped first, so the arm may explain why it no longer names one.
Reinstating the old line fails with

    the `or commands` text arm names "project.rename" instead of reading its
    descriptor; a field the catalog carries must not be re-derived from a name

## 12. Eleven assertions against a key the format stopped writing

`scripts/ui_scenarios/effect-reorder-remove.json` failed on this host at step 32:

    expected project.timeline.tracks.0.clips.0.settings.value.effects.1.value.amount_milli
    to be 100 but it is null

The bridge was not the problem. The project FILE is: since project schema 14 an
effect row is written `{"kind": …, "parameters": {…}}` (`crates/or_core/src/timeline.rs`,
`impl Serialize for EffectReference`, and the version note at
`crates/or_core/src/project_document.rs:1161-1175`), while `"value"` is the pre-14
spelling the loader still READS so no document has to be migrated. Read support is
what hid this: the engine answers, the app saves, the loader accepts — and only the
path a scenario looked at was wrong.

Measured with the CLI, on a throwaway project:

    or timeline set-clip-visual --project fx.orproj --clip $CLIP --brightness 10 --contrast 20
    # fx.orproj  →  "effects": [ { "kind": "brightness",
    #                               "parameters": { "amount_milli": 10 } }, … ]

Eleven assertions across seven shipped scenarios named `effects.N.value.<param>`:
`effect-library.json`, `effect-preset.json`, `effect-reorder-remove.json`,
`glow-and-grain.json` (3), `motion-blur.json` (2), `spin-zoom-blur.json` (2),
`track-effects.json`. All eleven now say `parameters`, and each of the seven
journeys was re-run to green on Debian/Xvfb rather than assumed:

| scenario | result |
|---|---|
| `effect-library` | `OR_UI=PASS` |
| `effect-preset` | `OR_UI=PASS` |
| `effect-reorder-remove` | `OR_UI=PASS` (was the failure) |
| `glow-and-grain` | `OR_UI=PASS` |
| `motion-blur` | `OR_UI=PASS` |
| `spin-zoom-blur` | `OR_UI=PASS` |
| `track-effects` | `OR_UI=PASS` |
| `effect-reset` | `OR_UI=PASS` (control: it never named the key) |

The guard is `test_no_scenario_reads_an_effect_row_in_the_pre_14_spelling` in
`scripts/test_or_ui.py`: it fails on any shipped step whose `path` matches
`effects\.\d+\.value\.`, and proves itself by failing when one such path is put
back —

    'zzz-mutant.json step 25: …settings.value.effects.0.value.amount_milli'

Hermetic and instant, which is the point: the eleven assertions were in a journey
nobody had run to that step on this host, and a run is 40–120 s while the check is
0.09 s.

Why the shape drifted and the assertions did not: `docs/evidence/2026-11-16/effect-library.md:91`,
`docs/evidence/2026-11-17/motion-blur.md:142` and
`docs/evidence/2026-11-17/track-effects-ui.md:107` each record the paths they wrote
at the time, and those pages are dated history — a receipt for a run that happened
under schema 13 keeps its wording. What was missing was a check that the SHIPPED
scenarios still name a key the current writer emits.

## 13. A host-scoped manifest that got committed, and the macOS link the gate never made

Two defects found by running the gate on a host that is not the one that wrote the
last commit. Both are about what a fresh `git worktree` does not inherit.

**The tracked Rust manifest listed one platform.** `crates/or_app_bridge/rust-toolchain.toml`
on `main` at `8a1e0921` declared

```toml
targets = [
    "x86_64-unknown-linux-gnu",
]
```

while the same file on the macOS and Windows working copies, and at `3d072c9c`, declared
seven targets. The cause is a scripted, legitimate rewrite:
`scripts/run_linux_ui_preflight.py:107 linux_toolchain_target()` narrows the tracked
manifest to the host triple for the duration of a run and restores the exact bytes in
`finally` — and `recover_interrupted_manifest()` repairs a run that was SIGKILLed on the
NEXT preflight, from `docs/evidence/.local-gate/rust-toolchain.toml.original`. A run killed
and a commit made before the next preflight leaves the narrowed file in history. Linux is
the one target the rewrite keeps, so every Linux lane stayed green, and the commit that
carried it (`8a1e0921`, the Android stub-bound fix) says nothing about toolchains.

The first macOS worktree to run the Flutter lanes then failed with

    Unhandled exception:
    RustValidationException(
      - The rust-toolchain.toml does not include the target `aarch64-apple-darwin`.
    If you wish to support this target, please add it to the `targets` array in the
    rust-toolchain.toml file.
    ...
      Building assets for package:or_app_bridge failed.
      build.dart returned with exit code: 255.
    Building native assets failed. See the logs for more details.

— which names neither the file nor the run that edited it, and stopped the whole
`flutter-tests` lane.

The fix is two-part, because recovery that depends on somebody running the preflight again
cannot protect a commit:

- the manifest lists all seven targets again (`8a1e0921` + this tree);
- `test_the_repository_manifest_declares_every_platform_we_build` in
  `scripts/test_linux_ui_preflight.py` reads the TRACKED file with `tomllib` and fails if the
  target list is not the seven-platform list, with the message
  `the tracked manifest is host-scoped; a preflight rewrite was committed`. It runs inside
  `scripts/check-repo.sh` (`scripts/check-repo.sh:355`), so the `hygiene` lane catches it on
  every host.
- `recover_interrupted_manifest`'s doc comment now records this, so the next person who
  reads it knows why the hermetic guard exists as well.

**The macOS Flutter hook needs a link the Windows one had an equivalent for.**
`scripts/local_gate.sh` staged `apps/or_app/.dart_tool/windows-ffmpeg-install` before the
Flutter lanes but did nothing on macOS, where the hook reads
`macos_ffmpeg_install_root: .dart_tool/macos-ffmpeg-install` (`apps/or_app/pubspec.yaml:27`).
`docs/operations/local-macos.md:96-100` documents the symlink to the LGPL prefix by hand, so
the gate now makes the same link when it is absent — `== linking the macOS FFmpeg prefix the
bridge hook looks for` — and it deliberately does NOT run `scripts/stage_macos_ffmpeg.sh`,
because downloading and compiling FFmpeg is not something a verification lane may start
doing on its own. With no prefix at all it prints `== WARN: no macOS FFmpeg prefix at …` and
names the script.

Measured, in this order: the gate in `~/or-verify` at `3faf69f8` reported
`{"label": "macos", "status": "failed", "seconds": 103}` with only `flutter-tests` red, while
the identical commit in `~/Projects/or` passed in 226 s; the log's `[CONFIG] RustBuilder`
line showed `macos_ffmpeg_install_root: .dart_tool/macos-ffmpeg-install` and
`ls ~/or-verify/apps/or_app/.dart_tool/` held no such entry, while `~/Projects/or/…` held a
directory with `include/` and `lib/`. The manifest defect was found by reading the exception
the next run produced, which the first run had truncated.

## 14. Three journeys that asserted the opposite of a working machine

The first long sweep over every shipped journey (139 scenario files, Debian/Xvfb,
software GL) found a class of failure that is neither a product defect nor a host
defect: scenarios that are TRUE on the machine they were written for and FALSE on a
machine that is set up.

`companion-tools-catalog` and `companion-install-uninstall` assert that the glTF
renderer is NOT installed — that is where the Setup button, the download page and the
install-then-remove journey come from. `companion-lottie-run` starts the Lottie
renderer's background job, which needs that renderer installed. This host has glTF
0.137.0 installed and Lottie missing, so the first two failed at

    step 19 (expect) not_found: {'key': 'companion-tool-gltf-setup'}
    step 7 (expect)  not_found: {'key': 'companion-tool-gltf-setup'}

and the third at `step 9 (expect_text) not_found: no visible text "Choose a file and
run…"` — because with Lottie missing its row draws the Setup control, not the job
button. Each is an accurate statement about THIS machine and reads, in a sweep log, as
a product that lost a control.

All three carried the answer already, as prose:

    "precondition": "the glTF companion is not installed in ~/.or/companions, so the
    row offers Setup; the run installs it (needs `npm` and network) and then removes
    it again"

Nothing read that field. The harness printed it (`== precondition: … ==`) and then ran
the scenario anyway, which is worse than not having it: a declaration the runner
ignores looks like coverage. This is the same shape as `hosts`, which became
`require_supported_host` after `speech-runtime-install` hung four minutes inside a
download dialog on a host that could not install the engine.

**The fix has two halves.** A scenario may now declare machine state, and the harness
checks it before anything launches:

```json
"requires": {
  "companion": {
    "gltf": "missing"
  }
}
```

`require_companion_state` (`scripts/or_ui.py`) reads the built CLI's own
`or tools list --json` — the same answer the panel is about to draw, so a scenario
cannot disagree with the app about what is installed — and refuses with a sentence that
names both states and the folder:

    BLOCKED: this scenario needs gltf to be missing, and it is ready in
    /home/huou07/.or/companions
      settle with: run this scenario on a host set up that way, or set
      OR_COMPANION_ROOT to a folder that holds only the companions it needs
      (declared: gltf=missing)

The settle line names the mechanism that actually works:
`OR_COMPANION_ROOT` (`crates/or_tools/src/process.rs:26 COMPANION_ROOT_ENV`,
`:49 companion_root()`), and pointing it at an empty directory makes
`or tools list --json` answer `gltf missing` — measured. The harness never installs a
companion to satisfy a scenario: `npm i puppeteer-lottie` is 500 MB of host mutation,
and a verification lane does not change host privileges. This host could then run the
catalog journey by declaring the folder, and cannot run the Lottie one at all, which is
`BLOCKED` with a reason rather than `FAIL` with a shrug.

**The second half is why the sweep was expensive to read.** Linux and Windows answered

    the scenario runner exited 1:   Test failed. See exception logs above. |
    The test description was: OR UI scenario |    | 00:08 +0 -1: (tearDownAll)

while macOS named the step. The transcript the Linux runner had already written held

    step 19 (expect) not_found: {'key': 'companion-tool-gltf-setup'} -
    no widget matched {key: companion-tool-gltf-setup}

— the entire answer, in a file beside the report, which is why every failure in this
session cost an extra file read. One `failure_reason(steps, completed, target)` in
`scripts/or_ui.py` now serves all three runners and prints the step, its op, its status,
its selector and its detail; an app that died before the first step still gets the log
tail. Asserted hermetically in `scripts/test_or_ui.py` (no Xvfb needed) for all three
targets, plus the no-transcript half. The first sweep line after the change read
`FAIL effect-bypass :: … step 23 (wait_label) timeout: {'label_regex': 'Saved'} - no
control labelled /Saved/ appeared within 20000ms`, which is the whole point.

Not every sweep failure was this class: `assistant-edit` and `assistant-motion` drive the
real DeepSeek Harness over ACP/MCP and fail on `step 22 (wait_label): no control labelled
/.*Hello from AI.*/ appeared within 120000ms` on a host with no harness reachable — an
environment dependency, recorded as such, not a product verdict.

## 15. Two surfaces that printed a wire code instead of a sentence

The window has four places a refusal code becomes a sentence, and
`crates/or_app_bridge/tests/refusal_sentences.rs` gates three of them. What no gate
covered was a surface that did not consult a table at all.

**The user asset library.** `_addUserAssetFile` and `_removeUserAsset`
(`apps/or_app/lib/shell/app_shell.dart`) answered

```dart
return '${result.message} (${result.errorCode})';
```

so a person who picked a 600 MB file read

    That file is larger than the library takes (512 MB). (ASSET_TOO_LARGE)

— the engine's own sentence with an identifier in brackets after it. It is the only
place in the app that formatted `result.errorCode` itself, and because it skipped the
table, six of the library's eight codes had no sentence and no lane missed them. The
two that DID have one (`ASSET_INVALID_FILE`, `ASSET_UNKNOWN_KIND`) cannot be provoked
from the panel's own dialog, which offers only the extensions the library takes: the
six a person can reach were the six with no sentence, which is the shape a hand-kept
table fails in. Both call sites now go through `projectErrorMessage`, and all eight
codes have a sentence.

**The code-to-video dialog.** `_submit` in
`apps/or_app/lib/shell/motion_materialize_dialog.dart` answered a failed render with

```dart
_status = '${outcome.errorCode}: ${outcome.message}';
```

and for everything the bridge forwards from the rasteriser, the encoder and the scene
parser the message IS the code — `crates/or_app_bridge/src/api/motion.rs` answers
`failure(error.code(), error.code().to_owned(), …)` — so a scene with a stray key reached
a person as

    MOTION_INVALID_SCENE: MOTION_INVALID_SCENE

in a warning-coloured line under the Render button they had just pressed. None of the
twenty-eight codes on that path had a sentence. That is not an oversight beside the
formatting: it is the CAUSE of it. There was nothing else to print.

Both now ask the window's one table, which falls back to the engine's sentence for a
code it does not know, so this cannot hide a refusal it does not explain.

### The gates, and where they came from

Two lanes in `crates/or_app_bridge/tests/refusal_sentences.rs`:

| lane | what it derives the set from |
|---|---|
| `every_user_asset_refusal_has_a_sentence_in_the_app_table` | the arms of `UserAssetError::code()` (`crates/or_core/src/user_asset.rs`), because that match is what the bridge copies into `UserAssetResult.error_code` |
| `every_illustration_refusal_has_a_sentence_in_the_app_table` | the `MOTION_*`/`CODE_*` literals `api/motion.rs` raises, plus the arms of every `pub fn code()` in `crates/or_motion/src/code.rs`, `crates/or_motion/src/lib.rs`, `crates/or_render/src/motion.rs`, `crates/or_render/src/motion_image.rs` |

Neither list is written by hand, which is the point: a code added to any of those
matches fails the lane until the window can say it.

| mutant | result |
|---|---|
| rename `'ASSET_TOO_LARGE' =>` in the table | `a person would read the engine's own words for ["ASSET_TOO_LARGE"]` |
| rename `'MOTION_ENCODER_FAILED' =>` in the table | `a person would read the engine's own words for ["MOTION_ENCODER_FAILED"]` |
| restore `${outcome.errorCode}: ${outcome.message}` in the dialog | widget lane fails: `Expected: not contains 'MOTION_INVALID_SCENE' / Actual: 'MOTION_INVALID_SCENE: MOTION_INVALID_SCENE'` |

### The lane that caught its own reader

The illustration lane first failed on a code that was ALREADY in the table:

    a person would read the engine's own words for ["CODE_INVALID_UTF8"]

`codes_on_marked_lines` — the helper every lane in that file uses to read the app's
table — accepted `c.is_ascii_uppercase() || c == '_'`. No digit. So `CODE_INVALID_UTF8`
sat in the table, answered correctly, and was invisible to every gate in the file for as
long as the helper existed. Any future code with a digit in it (a format version, an
encoder number) would have been equally unseen. The filter now accepts a digit, and
`a_grouped_arm_answers_every_code_on_it` asserts `CODE_INVALID_UTF8` is seen, so the
reader cannot silently narrow again.

That is worth stating plainly: the gate written to find ten silent codes failed on a
code it could not see, and the failure was in the gate's own parser rather than in the
product.

## 16. The motion library printed the engine's prose, fifteen times

The library panel is where a person saves, reopens and inserts a MotionScene asset. Every
refusal it showed came from the engine, because none of the library's own twelve codes had
a sentence in the window's table. Measured shapes:

    the motion library catalog is invalid: duplicate asset id
    no asset in the library has id 0b9d2f6e-5c1a-4f3b-9d8e-7a6b5c4d3e2f
    the path leaves the library root: ../../.ssh/id_ed25519

The first is addressed to whoever maintains the catalog. The second names a UUID a person
never typed. The third is a security refusal written as a diagnostic.

`apps/or_app/lib/motion/motion_library_controller.dart` had fifteen sites of

```dart
_error = view.message.isEmpty ? view.code : view.message;
```

— prefer the engine's prose, fall back to the wire code — which is the same defect as
`projectErrorMessage`'s absence: there was nothing else to print. Every one now goes through
one `_refusal(code, message)` helper that asks the window's table, whose own fallback IS
`message`, so a code nobody has named yet still reaches the person as something.

Twenty-one sentences were added: the twelve `MOTION_LIBRARY_*` codes from
`crates/or_motion/src/library.rs`, and the nine scene-side codes
`crates/or_app_bridge/src/api/motion_library.rs` raises itself (`MOTION_SCENE_NOT_FOUND`,
`MOTION_SCENE_NOT_FILE`, `MOTION_SCENE_UNWRITABLE`, `MOTION_SVG_UNREADABLE`,
`MOTION_LOTTIE_UNREADABLE`, `MOTION_COMPOSE_MISMATCH`, `MOTION_INVALID_DURATION`,
`MOTION_INVALID_TIME`, and the `MOTION_LIBRARY_INVALID_CATEGORY` the bridge raises directly).

Two lanes in `apps/or_app/test/motion_library_test.dart`, and the fake gained a
`libraryRefusal` field so a refusal can be answered without a Rust library:

| lane | what it holds |
|---|---|
| `a library refusal reads as a sentence, not as engine prose` | `MOTION_LIBRARY_INVALID_CATALOG` arrives as the table's sentence; neither `catalog is invalid` nor the wire code is on screen |
| `a library refusal the table does not know still shows the engine message` | an unknown code still reaches the person — the fallback cannot hide a refusal |

Proven red by restoring `message.isEmpty ? code : message` in `_refusal`:
`Expected: not contains 'catalog is invalid' / Actual: 'the motion library catalog is invalid: duplicate asset id'`.

## 17. The gate called a worktree "resolved" because a directory existed

Measured on Windows at `aea8766e`, worktree `C:\Users\hp\or-verify`:

    == flutter-analyze
       FAILED   error - Undefined name 'findsOneWidget' … test\workspace_panel_test.dart:187
                error - The function 'tearDownAll' isn't defined … 37223 issues found
    == flutter-tests
       FAILED   Error: cannot run without a dependency on either "package:flutter_test" or
                "package:test". Ensure the following lines are present in your pubspec.yaml

Both messages describe a broken project. The worktree was fine; it had never run
`flutter pub get`, and `.dart_tool/` held exactly one entry:

    windows-ffmpeg-install

created by this script's own staging step a few lines earlier. The guard was

```bash
if [[ -d apps/or_app/.dart_tool ]]; then
```

so the staging step it performed to FIX one failure disabled the check that would have
named the other. It is the same shape as section 4's skipped lanes: a check that answers
"is there a directory" where the question is "are the packages resolved".

The guard now tests the file the tool actually reads —
`apps/or_app/.dart_tool/package_config.json` — and the skip message says why a directory
is not enough, naming the 37 000-undefined-names shape it replaces.

### Windows, again, for the record

Getting a green Windows verdict at `aea8766e` took three host repairs before the run
above, and this one fourth:

| shape | cause | repair |
|---|---|---|
| `Building native assets failed` + pkg-config missing | no `.dart_tool/windows-ffmpeg-install` in a fresh worktree | gate runs `scripts/stage_windows_ffmpeg.ps1` |
| `libavutil/adler32.h:30:10: fatal error: 'stddef.h' file not found` | `LIBCLANG_PATH` names the DLL but clang reads headers from its directory | `PATH=/c/msys64/clang64/bin:$PATH` + `LIBCLANG_PATH` |
| `37223 issues found`, `cannot run without a dependency on …` | `.dart_tool` exists for the FFmpeg prefix only | this section's guard |

## 18. The scene editor said "no node with id title-2"

The fifteen `MOTION_EDIT_*` refusals (`crates/or_motion/src/edit.rs:196 pub fn code(&self)`)
and five of the `MOTION_ASSET_*` ones (`crates/or_motion/src/asset.rs:562`) reach a person
through `_applyEdits` → `editScene` → `view.message`, and none of them had a sentence. What
the scene editor showed for a drag that named a node the scene no longer held:

    no node with id title-2

True, and written for whoever composed the scene rather than for whoever is dragging it —
`no node with id 4f2a…` is the same shape as section 16's UUID, one level down. The same
absence produced `title-2 is not a text node`, `a Rotated node has no corners to round` and
`one edit may name at most 64 nodes`.

Twenty sentences added (fifteen `MOTION_EDIT_*`, five `MOTION_ASSET_*`), each naming the
object or the move that resolves it — for the animated-size refusal the sentence is "Remove
the size keyframes first, then resize it", because the engine's `its size is driven by the
track` names the mechanism and not the next step.

Held by the SAME mechanism as sections 15-16, extended rather than invented:
`crates/or_app_bridge/tests/refusal_sentences.rs::every_scene_edit_refusal_has_a_sentence_in_the_app_table`
reads the `=> "…"` arms of every `pub fn code(` in `crates/or_motion/src/edit.rs` and
`crates/or_motion/src/asset.rs` (floor of 20 so a broken parse cannot pass by finding
nothing). Proved red by renaming one arm in the table:

    a person would read the engine's own words for ["MOTION_EDIT_UNKNOWN_NODE"]; add them
    to apps/or_app/lib/project/project_error_message.dart

## 19. Noise reduction named its own code twice

The media library's "Clean up audio" action is the one media operation whose refusal the
BRIDGE worded itself:

```rust
// crates/or_app_bridge/src/api/project_media.rs:214
Err(error) => MediaCleanupResultView::failure(
    error.code().as_str(),
    format!("noise reduction failed: {}", error.code().as_str()),
),
```

so the shell had nothing to ask and printed that line under a prefix of its own:

```dart
// apps/or_app/lib/shell/app_shell.dart:7818
'Audio cleanup failed: ${outcome.message.isEmpty ? outcome.errorCode : outcome.message}',
```

A person who pressed that action on a silent recording read

    Audio cleanup failed: noise reduction failed: CLEANUP_SILENT_SOURCE

— the same fact three times, in two voices, ending in a wire code. None of the four
`CLEANUP_*` codes had a sentence in the window's table, which is why the bridge wrote its
own: it is the same absence as sections 15–18, one layer lower, in Rust.

Four sentences added, each saying what happened to the FILE — every one of them ends by
saying the original was left alone, because the cleanup stages into `.part` and only renames
on success (`crates/or_core/src/audio_cleanup.rs`). The shell now asks the table with
`projectErrorMessage(ProjectGatewayException(outcome.errorCode, outcome.message))`, whose
fallback IS the bridge message, so a code the table does not know is unchanged.

Held three ways:

| where | what it holds |
|---|---|
| `crates/or_app_bridge/tests/refusal_sentences.rs::every_audio_cleanup_refusal_has_a_sentence_in_the_app_table` | reads `AudioCleanupErrorCode::as_str` (`crates/or_core/src/audio_cleanup.rs`), keeps only the `CLEANUP_*` arms, asserts exactly four and that each has a sentence |
| `apps/or_app/test/project_error_message_test.dart::a cleanup refusal says what happened to the recording` | no `noise reduction failed`, no `CLEANUP_` in what a person reads |
| `apps/or_app/test/widget_test.dart::a failed audio cleanup imports nothing and says so` | end to end: the snackbar says `produced nothing usable`, and the fake's engine message is NOT on screen |

Proven red both ways: renaming the table arm gives
`a person would read the engine's own words for ["CLEANUP_SILENT_SOURCE"]`; restoring the
shell's own formatting gives
`Expected: exactly one matching candidate / Actual: Found 0 widgets with text containing
produced nothing usable`.

## 20. `or timeline` was one 3 414-line function inside a 14 621-line file

`crates/or_cli/src/commands.rs` held every `or` verb in one module. Measured before touching
it: 14 621 lines, 265 top-level items (232 `fn`, 18 `const`, 5 `struct`, 3 `impl`, 1 `enum`,
4 `use`, 2 `mod`), and `fn run_timeline(args: &[OsString], json: bool) ->
Result<String, CliError>` alone ran from line 6 441 to 9 854 — 3 414 lines of one function.

The split was resolved from the CALL GRAPH, not from the size of anything. Taking
`run_timeline` and closing over "reached from it and from nothing else" gave 48 items and
4 797 lines; extending each upward over its own `///`, `#[…]` and `//` lines merged them into
15 contiguous ranges totalling 4 818 lines. Nothing else in the file reached any of the 48:

| | before | after |
|---|---|---|
| `crates/or_cli/src/commands.rs` | 14 621 lines | 9 804 lines |
| `crates/or_cli/src/commands/timeline.rs` | — | 4 831 lines (48 items, `run_timeline` `pub(super)`) |

What stayed in the parent, deliberately: the two noun tables, `run` and the dispatch, and every
shared parser a noun uses (`parse_cli_rational`, `parse_track_id`, `rational_value`, …) — the
moved text reaches those through `use super::*;`. So "where does `or timeline` go" still has one
answer in one place, and there is no second copy of a parser.

Two defects the move itself produced, both fixed:

- **The private enum was narrowed.** The module declaration was inserted by anchoring on
  `enum CommandOutput {`, and the replacement dropped its `pub(super)`. `crates/or_cli/src/main.rs`
  has matched on that enum since it existed, so the build answered
  `error[E0603]: enum `CommandOutput` is private` twice, at `crates/or_cli/src/main.rs:55` and
  `:59`. This is the same failure a text edit produces every time: the anchor is the thing you
  are changing.
- **The test reader was wrong about where the code lives.** Six lanes in
  `crates/or_cli/tests/commands.rs` read the source as text, and
  `every_noun_table_matches_the_arms_that_dispatch_it` panicked with
  `run_timeline is in commands.rs` — a true statement about the file's NEW shape and a false one
  about the code. The fix is a reader that reads the surface rather than one file:
  `read_command_sources()` returns `src/commands.rs` followed by every `src/commands/*.rs` in
  name order, so the next split is a move instead of six red lanes. Proven still able to fail by
  renaming one arm in the new file:

      run_timeline and timeline's table disagree: dispatched but not in the table ["snapz"],
      in the table but not dispatched ["snap"]

One defect the move EXPOSED, in the same family as section 8's stapled doc comments:
`timeline_buses` was carrying `timeline_track_state`'s doc comment — the paragraph
"Reads one track's state through the attached session … a `set-track-state` that carried only
the fader once erased the effect stack" sat directly above a function that reads audio BUSES,
with its real subject 60 lines below. The doc-comment blocks were adjacent with no blank-line
paragraph break between them, which is why no scanner saw it and why the function that lost its
doc never complained. Both now open with their own paragraph.

Nothing here is a new crate, module tree or abstraction: it is one file becoming two, with one
visibility change (`pub(super) fn run_timeline`).

## 21. Five journeys that could only hold on one machine, and one that asserted a string the app stopped printing

The 139-scenario sweep on Debian/Xvfb (`/tmp/sweep9.log`) ended with six FAILs. Two were the
assistant journeys (the real DeepSeek Harness over ACP/MCP — an environment dependency). The
other four were the same defect in four costumes, and a fifth of the same family sat beside them:

| scenario | waited for | why it can never appear on Linux |
|---|---|---|
| `scripts/ui_scenarios/performance-profiles.json` | `h264_videotoolbox (hardware)` | `H264_ENCODER_CANDIDATES` is per-`cfg(target_os)` (`crates/or_media/src/encoder.rs:68-75`); a Linux build lists VAAPI/NVENC |
| `scripts/ui_scenarios/performance-profiles-windows.json` | `h264_mf (hardware)` | Media Foundation exists only on the `windows` list |
| `scripts/ui_scenarios/performance-receipt.json` | `Encoding with h264_videotoolbox` | the same list, read in the job's `detail` |
| `scripts/ui_scenarios/production-voice-music.json` | `Linh (vi_VN)` | a voice installed in macOS `say`; Linux narration comes from `espeak-ng` (`apps/or_app/lib/production/voiceover_service.dart:98`) |
| `scripts/ui_scenarios/export-blocked-destination.json` | `did not allow this app to write` | the ENGINE's text (`crates/or_media/src/encoder.rs:2430`); the app has printed its own sentence since the tables landed |

The first four are a single missing field. `hosts` is checked by
`require_supported_host` (`scripts/or_ui.py:270`), whose own doc comment records the last time
this happened (`speech-runtime-install` hung four minutes on macOS). Four files simply did not
carry it, so each declared nothing and ran everywhere:

    "hosts": ["macos"]     performance-profiles, performance-receipt, production-voice-music
    "hosts": ["windows"]   performance-profiles-windows
    "hosts": ["linux"]     performance-profiles-linux

The guard is a token map, not a word list: `h264_videotoolbox`, `VideoToolbox`, `Linh (vi_VN)`,
`h264_mf`, `Media Foundation`, `h264_vaapi`, `VAAPI`, and the `hosts` a scenario declares must
EQUAL the platforms whose names it prints. `test_a_scenario_that_names_one_platforms_hardware_declares_it`
in `scripts/test_or_ui.py`, red-proven by deleting one line:

    performance-profiles.json names ['macos'] hardware but declares hosts=None

The prose exemption is deliberate and written into the lane: a journey that mentions macOS
while explaining a TCC dialog is not a macOS-only journey, and a guard that refused it would
teach people to delete the word instead of declaring the fact.

The fifth is a different shape, and the one worth keeping: `export-blocked-destination` asserted
the engine's sentence for a state the window has not shown since 2026-11-09 (`5bf96750` reworded
the remedy per platform; `exportFlow` renders `exportRefusalSentence('EXPORT_DESTINATION_NOT_WRITABLE')`
instead — `apps/or_app/lib/shell/export_flow.dart:408`). Nobody noticed because the scenario had
never been driven on a host where the write actually fails. Re-pointed at both halves of what a
person reads:

    That folder cannot be written to
    Choose one inside your home folder, such as

Measured after the fix, Debian/Xvfb at 1440×900: `RESULT: OR_UI=PASS` (23 steps), with the tree
captured at `tree-export-blocked-notice-21.json` holding the two sentences and no engine text.
`performance-profiles-linux` re-ran `OR_UI=PASS` unchanged; the four platform-declared scenarios
now answer `RESULT: OR_UI=BLOCKED` on Debian with the reason the declaration carries, instead of
five 60-second timeouts dressed as product failures.

## 22. The same seam, one noun further: `or motion`

The `timeline` split was not a one-off, and the measurement says which noun is next in
the same way. Repeating the call-graph closure on what remained in
`crates/or_cli/src/commands.rs` gave, per noun:

| verb | items reached only from it | lines |
|---|---|---|
| `run_motion` | 37 | 2 209 |
| `run_composition` | 14 | 1 096 |
| `run_media` | 27 | 1 049 |
| `run_effects` | 10 | 845 |
| `run_workspace` | 7 | 660 |
| `run_export` | 12 | 623 |
| `run_assets` | 13 | 639 |

`run_motion` is the largest, and it is the one with the fewest strings attached: of its
37 items, exactly 17 are the shared plumbing the parent keeps (`join_actions`,
`json_string`, `parse_cli_rational`, `parse_track_id`, `timeline_mutation`, …) and
`run_motion` itself is the only name the parent needs back. Moved, with the same
`use super::*;` rule and the same one-line visibility change:

| | before | after |
|---|---|---|
| `crates/or_cli/src/commands.rs` | 9 804 lines | 7 595 lines |
| `crates/or_cli/src/commands/motion.rs` | — | 2 224 lines (37 items, `pub(super) fn run_motion`) |
| `crates/or_cli/src/commands/timeline.rs` | 4 831 lines | unchanged |

Nothing about the surface moved: `or motion --help`, `or motion inspect --help` and the
`motion` dispatch answer exactly as before, and the lanes that read the source
(`every_noun_table_matches_the_arms_that_dispatch_it`, `every_dispatchable_verb_is_documented`,
`no_noun_sentence_spells_a_verb_list_of_its_own`) went green without an edit, because
`read_command_sources()` reads `src/commands/*.rs` rather than one file. That is the
difference between section 20 and this one: there, the reader was the defect; here the
reader was already fixed and the move cost nothing.

## 23. Reopening the voiceover dialog threw away the source the person had chosen

Not a declared-state defect and not found by reading code: found by running
`scripts/ui_scenarios/voiceover-local.json` with the committed stand-in answering
(`python3 scripts/fake_local_tts.py --port 8000`). It still failed at

    step 19 (wait_label) timeout: {'label_regex': 'Connected'}

with a server that `curl http://127.0.0.1:8000/health` answered in one millisecond.

`_loadVoices()` in `apps/or_app/lib/production/voiceover_dialog.dart` read the saved
narration choices and the installed voice list inside ONE `try`:

```dart
try {
  final voices = await _voiceover.listVoices();   // throws on Linux without espeak-ng
  NarrationSettings saved;
  try { saved = await _settings.load(); } on Object { … }   // never reached
```

On a Linux host with no `espeak-ng` — this one — `listVoices()` throws
`The system voice needs espeak-ng on Linux. Install it with your package manager, for
example `sudo apt install espeak-ng`, or use a local voice server instead.`, the
outer catch set `_error`, and the dialog never looked at the saved settings. So it
opened on `system` with an empty picker even when the file it had written last time
said `"provider":"local"` with the server URL and voice id in it. The person's choice
of narration source was discarded by a fact about which binary the machine has — and
the scenario's own step 19 is the assertion that catches it.

Fixed three ways:

1. The saved choices are read FIRST, before any list, in their own `try`, and adopted
   with one `setState` — so `_provider`, `_localBaseUrl`, `_localVoiceId` describe the
   saved choice before anything can throw.
2. The installed-voice list is its own `try`. A failure still sets `_error` and is
   still visible, but it no longer stops the dialog from loading the source the person
   chose.
3. The source is loaded AFTER both: `if (_provider == 'local') await
   _loadLocalVoices(); else if (_provider != 'system') await _loadCloudVoices();` —
   which was already written that way, one line too far inside the block that threw.

Held by `apps/or_app/test/voiceover_dialog_source_test.dart`
(`a saved local server is used even when the installed voices cannot be read`): a
`VoiceoverService` subclass whose `listVoices()` throws the espeak-ng sentence, a
`NarrationSettingsStore` with an injected loader answering `provider: 'local'`, and a
`LocalTtsService` subclass that counts `probe()` calls. It asserts `probes == 1` and
that `Connected` is on screen. Proven red by restoring the old ordering:
`Expected: <1> / Actual: <0>`.

To make that lane possible the dialog took three replaceable collaborators
(`voiceover`, `settings`, `localTts`) defaulting to the real ones — the same shape
`NarrationSettingsStore` already uses for its `loader`/`saver`, and the reason a
widget test can reach this path at all.

Re-ran `scripts/ui_scenarios/voiceover-local.json` on Debian/Xvfb: `RESULT: OR_UI=PASS`,
24 steps, ending `Added 1 narration`. Whole Dart suite 1 137 lanes green.

## 24. Three more journeys that asserted host state nothing enforced

Section 21 fixed five by declaring `hosts`. The sweep's remaining failures were the
same defect in two more shapes, plus one that is not a verdict at all:

| scenario | what it waited for | what the machine said |
|---|---|---|
| `speech-model-manager` | `speech-model-remove-whisper-small-multilingual` | `441 MiB · Download needed` on the Base row — the downloaded model was Base |
| `speech-runtime-install` | `tools-speech-install` | the panel has an installed runtime, so it draws Remove, not Install |
| `voiceover-local` | `Connected` after reopening | no server was ever started |
| `assistant-edit`, `assistant-motion` | `/.*Hello from AI.*/`, `/.*demo-motion.*\.mkv.*/` | a live model provider's answer |

The first two had the same bug in two directions: `speech-model-manager` carried the
sentence "one speech model is already downloaded, so the picker offers its remove
control" as prose, and then named SMALL — so on a host whose download is Base the
control it wanted was in the tree, under a different key, and the lane read as a broken
picker. `speech-runtime-install` asserts the Install button, which
`apps/or_app/lib/updates/runtime_setup_panel.dart:284` draws only when
`!ready && !_canRemoveSpeech && !engineInstalled`.

Declared state, all read from the folders the app itself reads:

    speech-model-manager    "requires": {"speech": {"speech-model": "installed"}}
    speech-runtime-install  "requires": {"speech": {"speech-runtime": "absent"}}
    voiceover-local         "requires": {"local_tts": true}
    assistant-edit/motion   "requires": {"provider": "live"}

`requires.speech` is answered by `speech_state()` in `scripts/or_ui.py`, which reads
`<app data>/speech-runtime/.or-speech-install.json` — the record the Remove control
needs, written by `_installManifest` (`apps/or_app/lib/updates/resource_center.dart:364`)
— and `<app data>/Models/*.model`. `app_data_directory()` mirrors
`HostPlatform.appDataDirectory` (`apps/or_app/lib/support/host_platform.dart:83`) rather
than guessing, and a hermetic lane asserts the two agree. That lane first asserted
`opencut-reinforced` on every host and failed only on macOS, where the folder is
`Library/Application Support/Opencut Reinforced` — product name, spaces and capitals —
while Linux, by freedesktop convention, gets `~/.local/share/opencut-reinforced`:
`AssertionError: 'opencut reinforced' != 'opencut-reinforced'`. The expected name now
comes from `sys.platform` and BOTH spellings are asserted against
`apps/or_app/lib/support/host_platform.dart`, so the harness and the app cannot drift
apart in either direction.

`requires.local_tts` is a one-second socket probe of `/health`, not a retry loop: either
a server is up or the journey cannot start. `requires.provider` is opt-in by name
(`OR_UI_LIVE_PROVIDER=1`) because reaching a model costs money and cannot be held
constant — which is exactly what `docs/operations/ui-harness.md` already said about
these two journeys ("run it where a model is configured, not as a regression check")
while nothing enforced it, so a sweep spent 120 s and 240 s and reported two failures
beside the ones that are verdicts.

`speech-model-manager` also stopped naming a model id it does not control: the
assertion is now `{"key_regex": "^speech-model-remove-.*$"}`, with the scenario's own
description recording why — the row that reports itself installed is a fact about the
machine, and which row that is, is not the journey's business.

Measured after the change, each on Debian/Xvfb:

    speech-model-manager    OR_UI=PASS  (16 steps)
    speech-runtime-install  OR_UI=BLOCKED  "needs speech-runtime to be absent, and it is installed in
                                            /home/huou07/.local/share/opencut-reinforced"
    voiceover-local         OR_UI=BLOCKED  (no server) / OR_UI=PASS (with the stand-in; see section 23)
    assistant-edit          OR_UI=BLOCKED  "this scenario's answer comes from a live model provider"

Four hermetic lanes in `scripts/test_or_ui.py` hold it: every journey that asserts host
state declares it (red-proven by deleting `requires` from `voiceover-local` →
`'local_tts' not found in {}`), the app-data folder agrees with `host_platform.dart`, a
refusal names both states and the folder, and the probe answers False for a port with
nothing on it.

## 25. The Follow button printed the estimator's own fragment

Found by asking the question section 15-19 asked four times, of one more surface: which
codes can reach a person, and does the table that words them know all of them.

`ProjectClipTracking.summary` (`apps/or_app/lib/project/project_gateway.dart`) answered

```dart
if (!succeeded) {
  return message.isEmpty ? 'The clip was not tracked.' : message;
}
```

and `message` is whatever the walker said. Measured shapes from
`crates/or_app_bridge/src/api/project_tracking.rs` and the crates behind it:

    the tracked patch is too small to measure            (EstimateError::PatchTooSmall)
    the search radius leaves no part of the patch inside the frame
    the two frames are not the same size
    a stabilised path needs at least two samples

Four lowercase fragments, written for a log, printed under a panel button. The rest of
the panel's refusals come from `tracking_error`, which already said proper sentences for
`CLIP_TOO_SHORT`, `NO_SEQUENCE_RATE`, `NOT_A_MEDIA_CLIP`, `NO_VIDEO_STREAM` — and
`summary` ignored them, because it never asked. `NO_SEQUENCE_RATE` was the clearest case:
the bridge says "This sequence has no frame rate to sample at." and the table already had
"…Set a frame rate in the sequence settings." which nobody could reach.

Fixed: `summary` asks `projectErrorMessage(ProjectGatewayException(errorCode, message))`,
the same call every other refusal surface in the window makes, with the engine's text as
the fallback so a code the table does not know is still visible. Seven sentences added
(`CLIP_TOO_SHORT`, `NO_SEQUENCE_RATE`, `NOT_A_MEDIA_CLIP`, `NO_VIDEO_STREAM`,
`MEDIA_UNREADABLE`, `TRACKING_FAILED`, `TRACKING_UNAVAILABLE`), each naming the knob that
resolves it.

Held by `crates/or_app_bridge/tests/refusal_sentences.rs::every_tracking_refusal_has_a_sentence_in_the_app_table`,
which reads the codes out of the bridge (nine lanes in that file now, up from seven) and
by three widget lanes in `apps/or_app/test/clip_tracking_panel_test.dart`. The capability
matrix's motion-tracking row (`docs/reference/capability-matrix.md:67`) records the
sentence contract beside the measurement it already carried:

| lane | asserts |
|---|---|
| `a refused walk says why instead of claiming it worked` | the app's sentence is shown and `to sample at` is NOT |
| `a walk the engine answers in a fragment reads as a sentence` | `the tracked patch is too small` is NOT shown; `Shorten the clip` is |
| `a refusal the table does not know is still visible` | an unknown code still shows its engine text |

Red-proven by restoring the old `return message`:
`Expected: contains 'Set a frame rate in the sequence settings' / Actual: 'This sequence
has no frame rate to sample at.'` and
`Expected: not contains 'the tracked patch is too small' / Actual: 'the tracked patch is
too small to measure'`.

Two things the new lane taught, both recorded because the first version got them wrong:

- Scoping the reader to `tracking_error`'s `match` found five codes and a floor of seven
  failed with `got ["CLIP_TOO_SHORT", "MEDIA_UNREADABLE", "NO_SEQUENCE_RATE",
  "TRACKING_FAILED", "TRACKING_UNAVAILABLE"]`. `NOT_A_MEDIA_CLIP` and `NO_VIDEO_STREAM`
  are raised by `track_clip_inner` BEFORE that match is reached, so the reader now scans
  the whole file.
- Adding `MEDIA_UNREADABLE` to the table broke
  `the_app_table_holds_no_command_code_the_enum_does_not`, which calls it stale because no
  timeline or media COMMAND returns it. The fix is not a hand-written exclusion list: that
  lane now subtracts the codes the tracking surface raises, read from its file, so the
  next surface that shares the table does not have to be added by name.

## 26. Sixteen refusals were worded for a log, and five of them had no sentence

Section 25 asked the question of one surface. This asks it of the whole bridge, by the
only property that separates a refusal written for a person from one written for a log:
a `message` that starts with a lowercase letter.

    the four corners must form a convex quad inside ten layer widths
    an adjustment layer has no picture to warp
    the table intensity must be between 0 and 100%
    that group is not in this project
    a playhead is numerator/denominator
    the project id could not be parsed
    keyframe easing must be linear, ease_in, ease_out, …

Sixteen codes had that shape across `crates/or_app_bridge/src/**`; the app's table —
whose FALLBACK is exactly that message — knew eleven of them. The five it did not know
reached a person verbatim, under the gesture that produced them: a corner pin pulled
past its limit, a curve point out of range, a mixer group whose row was still on screen.

Eleven sentences added. Two of the five are worth naming: `INVALID_PROJECT_ID` is a
window holding a project identity the engine does not recognise, so the sentence says
to reopen the project rather than naming the id; `INVALID_PLAYHEAD` arrives from the tab
strip and says what shape the value has to be.

Held by
`crates/or_app_bridge/tests/refusal_sentences.rs::every_lowercase_bridge_refusal_has_a_sentence_in_the_app_table`
— eleven lanes in that file now (from seven at the start of this session). The lane is
on the SHAPE, not a list: it walks every non-generated `.rs` under
`crates/or_app_bridge/src`, cuts the `#[cfg(test)]` module off each, and pairs each
`code: "…"` with the `message:` that follows it before the next `code:`. Red-proven by
renaming the `INVALID_CORNER_PIN` arm:

    "INVALID_CORNER_PIN (…/project_clip_settings.rs: \"the four corners must form a
     convex quad inside ten layer wi\")"
    "INVALID_CORNER_PIN (…/project_clip_settings.rs: \"an adjustment layer has no
     picture to warp\")"

Two defects in the lane itself, both found by running it against code that was already
correct:

- It first read the message as "the next string literal anywhere after `message:`",
  which picked up unrelated constants past `message: String::new()` and
  `message: error.to_string()`. It reported `OK (…: "group")` and
  `INVALID_CACHE_KEY (…: "image/png")` — two codes with nothing wrong with them. The
  reader now requires the literal to BE the message (`"…"` or `format!("…")`).
- The floor of sixteen is a guard on the reader, not on the code: a regex that silently
  stopped matching would otherwise pass by finding nothing.

## 27. A refusal caught from the bridge printed a Dart type name

`rust.ProjectBridgeError` is GENERATED (`packages/or_app_bridge/lib/src/rust/api/views.dart:622`)
and implements `FrbException` with no `toString`. Every `'$error'` therefore renders

    Instance of 'ProjectBridgeError'

— the code and the message both gone, and with them the only two things a person could
act on. Measured with a probe lane in this tree rather than inferred:

    INTERPOLATED=[Instance of 'ProjectBridgeError']

Three surfaces caught around a `rust.…` call and interpolated what they caught:

- `apps/or_app/lib/shell/app_shell.dart` `_loadWorkspaceFor` — the series tree on the
  Projects screen. Its reader is `readWorkspaceFromBridge`, which calls
  `rust.loadWorkspaceView`/`rust.scanWorkspaceView`, both `Result<_, ProjectBridgeError>`.
- `apps/or_app/lib/updates/performance_panel.dart` `FutureBuilder` errors for the
  machine report and for the encode plan (`rust.performanceReport`, `rust.encodingPlan`).
- The same file's plan row, whose `reason` said `the plan could not be resolved: $error`.

Fixed with one translator, `failureSentence(Object error)` in
`apps/or_app/lib/project/project_error_message.dart`, which routes a
`rust.ProjectBridgeError` and a `ProjectGatewayException` through the ONE sentence table
and returns `'$error'` for anything else (a `FileSystemException` already carries a
sentence, and the tables answer only for codes). A function rather than an extension or a
`toString` override because that file is generated and must not be edited by hand.

The `WORKSPACE_UNREADABLE` sentence had to be written for this: the workspace refusals are
the one family the table had never seen, and they are files a person edits by hand —

    That series folder could not be read. Its workspace file is written by hand, so check
    it for a typo, a version this build does not know, or a path that leaves the folder.

### And the workspace error had never been drawn at all

Chasing the lane exposed the larger half. `_loadWorkspaceFor` sets `_workspaceTree = null`
when the read throws, and `apps/or_app/lib/screens/projects_screen.dart` mounted the panel
only `if (workspace case final tree?)`. So the shell built the failure report, passed it
down as `workspaceError`, and the screen never mounted it: a series whose manifest was
broken produced an EMPTY Projects screen with no reason on it. The panel's own
`workspace-error` key existed, its widget lane passed, and nothing ever reached it from a
real read failure.

Both halves are now proven red independently, which is what says they are two defects and
not one:

| mutation | lane result |
|---|---|
| `if (workspace != null \|\| workspaceError != null)` reverted to `if (workspace case final tree?)` | `Expected: exactly one matching candidate / Actual: _KeyWidgetFinder:<Found 0 widgets with key [<'workspace-error'>]>` |
| `'Series: ${failureSentence(error)}'` reverted to `'Series: $error'` | `Expected: no matching candidates / Actual: _TextContainingWidgetFinder:<Found 1 widget with text containing Instance of` |

Lanes: `apps/or_app/test/widget_test.dart::a series that could not be read says why, not
what type it was` (drives the real path — open a project under `/series/groups/…`, return
home, open Projects, and read the panel); `apps/or_app/test/project_error_message_test.dart`
(three lanes on the translator: a bridge refusal, a code the table has not learned, a
non-bridge exception); `apps/or_app/test/performance_panel_test.dart::a plan the bridge
refused reads as a reason, not as a type name`, which completes a `Completer` with an error
after the first build — throwing from the fake instead lands in the test's zone as an
uncaught error and proves a fact about the schedule, not about the panel.

## 28. The gateway let the same unreadable error through in twelve methods

Section 27 fixed the three surfaces that interpolated what they caught. The cause sat one
layer down and was still there: `RustProjectGateway`
(`apps/or_app/lib/project/rust_project_gateway.dart`) converts `rust.ProjectBridgeError`
into the window's `ProjectGatewayException` in most of its methods and let it through in
**twelve** — measured, not guessed, by reading which bridge functions answer
`Result<_, ProjectBridgeError>` in Rust and then asking which Dart bodies never convert:

    previewResetMeters, previewLoudnessCorrection,
    selectTranscriptionModel, removeTranscriptionModel,
    beginTranscriptionModelDownload, finishTranscriptionModelDownload,
    cancelTranscriptionModelDownload, startTranscription, transcriptionJob,
    transcriptionProposal, clearTranscriptionProposal, cancelTranscription

Those are exactly the paths that only fail when the engine is unhappy — clearing the meter
holds, every step of the local-caption flow, and the loudness measurement — and the four
snackbars in `apps/or_app/lib/screens/editor_shell_preview_screen.dart` printed what they
caught:

    OrSnackBar.show(context, 'The shutter could not be changed: $error');

so a refused measure said `The meter holds could not be cleared: Instance of
'ProjectBridgeError'`. The caption flow was worse: `_generateCaptions` catches
`ProjectGatewayException` by name to show the engine's sentence, and an unconverted bridge
error fell past that arm into `catch (_) { _showUnavailable('Local caption generation
could not be completed.'); }` — a sentence that names neither the cause nor the next step.

Fixed two ways, because there are two different mistakes:

- `static Future<T> _converted<T>(Future<T> Function() call)` on `RustProjectGateway` wraps
  the twelve call sites. One place decides what a bridge failure means.
- The four snackbars ask `failureSentence(error)`, which is the same translator §27 added;
  they now read `The master could not be changed. <what happened>`.

Guard: `apps/or_app/test/bridge_error_guard_test.dart`, which does not restate either side.
It scans `crates/or_app_bridge/src/**/*.rs` (minus `frb_generated.rs`, minus test modules)
for `pub fn` answering a `ProjectBridgeError`, then scans every `RustProjectGateway` member
and fails on any member that calls such a function without `_converted(`, an
`on rust.ProjectBridgeError` arm, or `_translating<`. Its second lane asserts the generated
`ProjectBridgeError` still has no `toString`, so the guard's premise cannot quietly expire.

| mutation | lane result |
|---|---|
| `_converted(() => _host(session).previewResetMeters())` reverted to the bare call | `Expected: empty / Actual: ['previewResetMeters calls previewResetMeters']` |

Two dead ends while writing the guard, both worth keeping: keying the bridge table by the
Rust snake name left every lookup empty (the guard passed while the gateway still leaked —
the Dart body calls the camel spelling), and a first attempt to wrap the artifact event
stream in `_converted` had to be reverted because the method answers a `Stream`, which
`_translating<…>` already converts on the error channel.

## 29. The bridge's own codes were answered by no table, and two readers could not see them

Sections 25–28 gave sentences to the tracking walker, the mixer, the illustration dialog and
the gateway. This is the same question asked of the bridge itself: `crates/or_app_bridge/src/api/*.rs`
writes `code: "…"` inline in 147 places, and the app's fallback for an unknown code IS the
message beside it. Measured after §26–§28, **26 of those codes were answered by no table at
all**, and eleven of them carry a message copied from a Rust `Display`:

    INVALID_JOB_ID            invalid length: expected length 8, found 3
    INVALID_MEDIA_ID          invalid character: expected an optional prefix of `urn:uuid:`
    INVALID_TRACK_ID          invalid character: expected an optional prefix of `urn:uuid:`
    SESSION_UNREADABLE        the session file could not be read: …
    INVALID_BUS_ID            0b9d2f6e-… is not a group id
    TRANSCRIPTION_UNAVAILABLE Another transcription is still running.

Each of those reaches a person through an ordinary button: a caption run (`start_transcription`,
`transcription_job`, `cancel_transcription`), a relink, a group mute, a multi-clip drag, a
text-clip edit, a sequence canvas or shutter change in the inspector.

### Two readers that could not see the shape

The gates that already existed read two other shapes, and the gap between them is where
these codes lived:

| reader | what it reads | why it missed these |
|---|---|---|
| `every_lowercase_bridge_refusal_has_a_sentence_in_the_app_table` | a `message: "…"` literal starting lowercase | a `message: error.to_string()` is not a literal |
| `every_command_refusal_code_has_a_sentence_in_the_app_table` | the `OperationErrorCode` enum | these codes are written inline, not as variants |

The new lane asks the question a person's experience answers, of every inline code: is there
a sentence in `projectErrorMessage` or `exportRefusalSentence`, **or** is the bridge's own
message already a sentence (it starts with a capital)? A code with neither reaches a person
as a fragment, and the failure names the file that has to change.

### The third defect, found by writing that lane

The first version of every bridge reader in `crates/or_app_bridge/tests/refusal_sentences.rs`
cut a source file at `find("#[cfg(test)]")`. That is not where the test modules are:

- `crates/or_app_bridge/src/api/project.rs` has a `#[cfg(test)] fn compositions_for` at
  line 74, so the reader saw 74 lines of an 11 000-line file — no `CAPTION_*`, no
  `INVALID_SEQUENCE_*`, no `UNSUPPORTED_CLIP_SETTINGS`.
- `crates/or_app_bridge/src/preview.rs` has `#[cfg(test)] mod export_size_tests` in the
  middle, so `MEDIA_SOURCE_MISSING` and `MEDIA_DECODE_FAILED` vanished from the staleness
  lane's view and it reported them as codes no command returns.

`without_test_modules` now brace-matches and removes the module block, and keeps a
`#[cfg(test)] fn` (a test-only accessor raises no codes). The lane asserts it finds at least
120 inline codes, which is what makes a reader that cuts too much fail loudly instead of
reporting success on an empty list.

### What changed

Twenty sentences were added. Ten answer the `to_string()` copies and the lowercase fragments
(`EVENT_SUBSCRIPTION_FAILED`, `INVALID_CACHE_KEY`, `INVALID_MEDIA_ID`,
`INVALID_MEDIA_METADATA`, `INVALID_ASSET`, `INVALID_JOB_ID`, `TRANSCRIPTION_UNAVAILABLE`,
`SESSION_UNREADABLE`, `TRANSITION_PREVIEW_FAILED`, `INVALID_BUS_ID`), and ten more answer the
`project.rs` codes the fixed reader then exposed (`INVALID_CLIP_ID`, `INVALID_TRACK_ID`,
`INVALID_SEQUENCE_ID`, `INVALID_PROJECT_INSTANCE_ID`, `INVALID_SEQUENCE_CANVAS`,
`INVALID_SEQUENCE_FRAME_RATE`, `INVALID_SEQUENCE_SHUTTER`, `INVALID_MASTER`,
`UNSUPPORTED_CLIP_SETTINGS`, `CACHE_UNAVAILABLE`). Codes whose own message is already a
sentence — `INVALID_CLIP_IDS` says "Select at least one clip to move." — deliberately get no
copy: the fallback is the right answer for them, and a duplicate would drift.

`the_app_table_holds_no_command_code_the_enum_does_not` used to exclude the tracking codes
by calling `tracking_refusal_codes()` and the preview's by naming three strings; it now
subtracts the whole inline set, which is why `TIMELINE_CLIP_CONTENT_MISMATCH` — a code no
command enum carries — stopped being reported as stale.

| mutation | lane result |
|---|---|
| `'INVALID_TRACK_ID'` arm renamed | `these codes are written by the bridge, carry a message written for a log, and are answered by no table … ["INVALID_TRACK_ID", "api/project.rs", "<expression>"]` |
| cutting at the first `#[cfg(test)]` again | `the bridge's inline codes must still be found; got 65` (the floor is 120) |

Twelve lanes in `crates/or_app_bridge/tests/refusal_sentences.rs` pass; the Dart suite is
1 147 lanes; `cargo test -p or_app_bridge --lib` is 354 passed / 16 ignored.
## 30. Fourteen doc comments described the member above or below them

Dart attaches a `///` block to the next declaration, and only when the two are adjacent.
Nothing in the toolchain says a word when they are not: `flutter analyze` is clean,
`dart format` is clean, and `dart doc` silently drops the detached block. Inserting a
member by anchoring on the text before another one is what produces it, which is the same
failure `scripts/check-lane-attributes.py` catches for `#[test]`.

Three shapes were on this tree, fourteen times over:

| shape | example | what a person reads |
|---|---|---|
| block, blank line, declaration | `apps/or_app/lib/screens/editor_viewer_panel.dart:486` (`seekBy`), `apps/or_app/lib/screens/editor_inspector_panel.dart:81`, `apps/or_app/lib/project/recent_projects.dart:89` | the member looks undocumented |
| block, blank line, SECOND block, one declaration | `apps/or_app/lib/shell/app_shell.dart` — `_subscribeTo` carried `_activateTab`'s two paragraphs while `Future<void> _activateTab(String id)` at `:8956` had none | a function documented by a stranger's prose |
| two summaries concatenated, no `///` blank line | `apps/or_app/lib/project/project_gateway.dart:749` — `enum ProjectLoudnessTarget` opened "The programme's integrated loudness … The delivery level a loudness correction aims at." | two unrelated paragraphs, one declaration |

The third shape is why the misplacements were invisible to review: every individual
sentence is true and belongs SOMEWHERE in the file.

All fourteen were moved to the member they describe, and the shape now has a guard:
`scripts/check-dart-doc-comments.py` (exits 1 and names the file, line and shape).
`scripts/test_check_dart_doc_comments.py` feeds it twelve cases, including the one that
matters for false positives — a continuation line that starts lowercase after a full stop
is the tree's style and is NOT reported, so the merge rule keys on a capitalised line.

Two mutation results:

| mutation | guard |
|---|---|
| `/// …content.\n  ///\n  /// Presentation only…` collapsed to two adjacent lines in `apps/or_app/lib/screens/editor_viewer_panel.dart` | `apps/or_app/lib/screens/editor_viewer_panel.dart:486: a second summary with no blank line: Presentation only: no project revision is involved.` |
| the same guard run against the four files as they were at `f77ad750` (`/tmp/old/`) | nine lines reported, including `project_gateway.dart:1945: a second summary with no blank line: One shader a project holds.` — the sentence that belonged to `ProjectShaderSummary` while it sat above `ProjectSequenceSummary` |

A first attempt at this scan was useless and is worth recording: it looked for a
capitalised line after a sentence end ANYWHERE, which flagged 757 blocks — the tree's
house style is a summary sentence followed by explanation. The distinction that works is
narrower: only a block with NO `///` blank line at all can be a merge, because a block
that separates its paragraphs has already said where the break is.

## 31. `or tools` documented six of its ten actions nowhere, and dropped every flag

`or tools` is the one noun whose actions dispatch in `main.rs` rather than through the
noun tables `every_dispatchable_verb_is_documented` reads (`crates/or_cli/tests/commands.rs:357`),
so no lane had ever asked it a question. Three defects in `crates/or_cli/src/main.rs`:

1. **Six actions answered `no help for`.** The usage block advertised the family as
   `or tools [list|check <id>|launch <id>|run <id> [-- args...]] [--json]` plus
   `or tools start <id> […] | status [<id>] | stop <id>`, so `setup`, `remove` and the
   four job flags (`--input`, `--artboard`, `--state-machine`, `--animation`) were
   documented nowhere a terminal could reach:
   ```
   $ or tools setup --help
   no help for `or tools setup`
   $ or tools start --help          # the whole group, not the action
     or tools start <id> [--input PATH] [--artboard NAME] [--state-machine NAME] [--animation NAME] [-- args...] | status [<id>] | stop <id> [--json]
   ```
   `setup` and `remove` are the two the PANEL uses to install and uninstall a companion
   (`docs/features/external-tools.md`), so the terminal half of the one workflow an
   agent needs most was undocumented.
2. **Every action silently dropped every flag it did not read.** The family scanned for
   `--json` and matched the action word; nothing else was ever validated. Measured:
   `or tools list --jsonn` printed the whole table, `or tools status --zzz` answered
   `--zzz has not run on this machine yet`, and `or tools list --attach /tmp/x.json` —
   a flag no `tools` action can honour, because none of them reaches a session —
   succeeded. `every_nested_reading_verb_refuses_an_option_it_does_not_take` already
   covered four other groups and named this one in its own comment.
3. **`--json` past the `--` was taken away from the tool.** The whole argument list was
   scanned and every copy stripped, so `or tools run node -- script.js --json` removed
   node's own flag AND answered in `or`'s JSON envelope:
   ```
   $ or tools run node -- -e 'console.log(JSON.stringify(process.argv.slice(1)))' --json
   node: bad option: --json
   ```
   That contradicts the documented "arguments are passed to the process, never through a
   shell" in the one verb whose entire job is to pass them.

The fourth defect was in the MCP server, exposed by the third fix: `run_or_owned`
(`crates/or_cli/src/mcp.rs:357`) appended `--attach <path> --json` at the END of the
command, so a `tools provenance write … -- CMD` had them on the tool's side of the
separator. It worked only because `or tools` validated nothing. `or mcp`'s
`run_cli` therefore now inserts its own flags before the separator, and passes no
`--attach` to a `tools` verb — which reaches no session.

Fixes, in the same commit:

- one usage line per action (ten lines, each naming its own flags), so `or tools <action>
  --help` answers the action and `or tools --help` lists all ten;
- `fn tools_flags(action, sub_action) -> Option<&'static [&'static str]>` plus
  `fn refuse_unknown_tools_flags(own: &[OsString])`, called before anything dispatches:
  `unknown option: --jsonn; or tools list takes no options`,
  `unknown option: --jsonn; or tools provenance takes only --file`. A `None` from the
  table means "not a shape the table knows" and is left to the dispatcher's sentence,
  so a mistyped sub-verb still gets `unknown effects presets action; expected …` rather
  than a complaint about an unrelated flag;
- `run_tools` splits its argument list at the first `--`: flags before it are `or`'s,
  everything from it on is the tool's.

Three lanes, each proven red:

| lane | mutation | failure |
|---|---|---|
| `every_tools_action_answers_help_about_itself` | restore the bracketed usage line | `or tools list --help was refused: no help for \`or tools list\`` |
| `every_tools_action_refuses_a_flag_it_does_not_take` | delete the `refuse_unknown_tools_flags` call | `or tools list ignores an option it does not take:` + the whole table |
| `the_json_flag_stops_being_ours_at_the_separator` | restore the whole-list scan | `the tool must receive its own argument, got: { "id": "node", … }` |

The action list in the first lane is read from `run_tools`'s own OUTER match arms by
brace depth, not from a hand-written list: `provenance` has a nested match whose
`read`/`write` arms are sub-actions, and `or tools read --help` is correctly a refusal.
A floor of nine guards the reader. Two dead ends are worth recording: a first version
matched `Some("…")` anywhere in the function and collected the nested `read`/`write`
arms (which failed on the correct `no help for` refusals), and grouping `provenance`
with the plain actions made `or tools provenance --file x` answer "takes no options"
to a person who had only mistyped the verb.

Verified: `cargo test -p or_cli` 181 lanes across four binaries, `cargo clippy -p or_cli
--all-targets --locked -- -D warnings` clean, `cargo fmt --all` applied,
`scripts/check_doc_links.py` PASS, `scripts/check_doc_freshness.sh --quiet` PASS.


## 32. The shortcut sheet printed four chords the app never bound

The sheet is the one place a beginner is told what a key does, and its own comment
promised it was "the readable mirror" of the shell's two maps. It was a mirror only one
way: `test/shortcut_sheet_test.dart` proved that every key the maps BIND appears in the
sheet, and nothing asked whether every chord the sheet PRINTS dispatches.

Four did not.

| printed | what was really bound | what pressing it did |
|---|---|---|
| `Ctrl/⌘ N` | nothing | nothing |
| `Ctrl/⌘ O` | nothing | nothing |
| `Ctrl/⌘ ⇧ I` | `SingleActivator(keyI, shift: true)` — a bare Shift+I | nothing with a modifier held |
| (`Ctrl/⌘ ,` was not printed at all) | nothing | nothing |

The first two existed only as a menu label. `apps/or_app/lib/shell/platform_menus.dart:103`
and `:108` pass `SingleActivator(LogicalKeyboardKey.keyN, meta: true)` to a menu entry, and
Flutter's own documentation says what that means
(`~/.local/share/flutter/packages/flutter/lib/src/material/menu_anchor.dart:799-812`):
"Even though the shortcut labels are displayed in the menu, shortcuts are not
automatically handled." `MenuBar` installs `_kMenuTraversalShortcuts` and nothing else
(`:71-80`), and no `ShortcutRegistry` existed anywhere in `apps/or_app/lib`. So the File
menu offered New and Open with a chord beside them, and the only way to reach either was
the pointer.

The third is the same class in the other direction: `Shift+I` worked, so nobody
noticed that the sheet's command spelling of it did not. `OrCommandActivator.accepts`
(`apps/or_app/lib/shell/or_shortcuts.dart:18-26`) requires control or meta and requires
shift to match exactly, which is exactly how the two spellings diverge.

Measured before the fix, by dispatching real key events through the shell's own map:

```
NOTHING  <-  Ctrl+N          NOTHING  <-  Ctrl+Shift+I
NOTHING  <-  Ctrl+O          NOTHING  <-  Ctrl+comma
SaveProjectIntent  <-  Ctrl+S
ImportFolderIntent <-  Shift+I alone
```

Fixed by binding the four: `NewProjectIntent`, `OpenProjectIntent` and
`OpenSettingsIntent` are new intents in `apps/or_app/lib/shell/or_shortcuts.dart`, placed
in `_alwaysShortcuts` beside K, S and E because a command chord is one a text field would
never receive; the folder import gained the command spelling beside the bare one; and the
sheet prints `Ctrl/⌘ ,` for Settings, which the menu bar had offered all along and the
sheet had omitted.

Two directions are now both proved:

| lane | what it asks |
|---|---|
| `test/shortcut_sheet_test.dart` → `every chord the sheet prints actually dispatches` | resolves every printed row into modifier sets and keys and presses them through `orShellShortcuts(textInputFocused: false)`; fails naming the row |
| `test/shortcut_sheet_test.dart` → `no command chord lives only in a menu label` | reads `platform_menus.dart` for `SingleActivator(…, meta: true)` and requires the same key in the shell map |
| `test/widget_test.dart` → `the chords the menu bar printed actually work` | presses ⌘N, ⌘O and ⌘, in the real shell and asserts the effect a person sees: the new-project dialog, one picker call, the Settings screen |

Mutation results:

| mutation | lane |
|---|---|
| the three new bindings removed | `the sheet prints these chords and pressing them does nothing: ['Ctrl/⌘ N (New project)', 'Ctrl/⌘ O (Open project)', 'Ctrl/⌘ , (Settings)']`; `the menu bar prints these chords and nothing binds them: [keyN, keyO, comma]`; widget lane `Expected: exactly one matching candidate / Actual: Found 0 widgets with key [<'new-project-name'>]` with reason `⌘N has to open the new-project dialog` |
| the command spelling of the folder import removed | `every chord the sheet prints actually dispatches` fails on `Ctrl/⌘ ⇧ I (Import a folder)` |

The library's Guide tab carried the same third row independently —
`apps/or_app/lib/library/usage_guide.dart:247` is `GuideShortcut('Shift+I', 'Import
folder', command: true)`, which `apps/or_app/lib/screens/library_screen.dart:1193`
renders as `Cmd+Shift+I` / `Ctrl+Shift+I` — so two surfaces told a person to press a
modifier form nothing handled. One binding repaired both; the guide's rows stay checked as
prose (`apps/or_app/test/library_catalog_test.dart` asserts none of them hard-codes
`Cmd+` or `Ctrl+`), not as chords, because its spellings (`Left / Right`, `Alt+Arrow`) are
English rather than keys.

A dead end worth recording: the first version of the dispatch lane only collected the
intents the map holds, so an intent bound but never dispatched by `Actions` would have
passed — the map's presence is not a working chord. Pressing the keys is the property
that matters, and it is the one that caught all four.

## 33. A refusal the table could answer still reached the screen as a log line

The table `apps/or_app/lib/project/project_error_message.dart` decides how a
refusal reads. `crates/or_app_bridge/tests/refusal_sentences.rs` proves every code
the bridge can raise has a row in it, and section 29 closed the last of those gaps.
Both are about the TABLE. Nothing asked whether the surface that shows a refusal
asks for a sentence at all.

### The measurement

`ProjectActionResult.message` is the engine's own text by construction:
`action_operation_error` copies `error.to_string()` (`crates/or_app_bridge/src/
api/project.rs:4461`) and `action_error` copies `ProjectBridgeError.message`
(`:4470`). Both are written for a log. For `INVALID_SEQUENCE_SHUTTER` the engine
says

```
a shutter of 12000 basis points is past the 100000 basis points this build accepts
```

and the table already answered "That shutter is longer than three frames at this
rate, which this build does not sample. Shorten it, or raise the frame rate."
Nobody read the second sentence, because the shutter dropdown printed the first:

```dart
if (!result.succeeded) {
  OrSnackBar.show(
    context,
    result.message.isEmpty ? 'The shutter could not be changed.' : result.message,
  );
```

Twenty-four arms had that shape. Eleven of them can show a code the table knows:

| surface | code that has a sentence and never got it |
|---|---|
| `lib/screens/editor_shell_preview_screen.dart:1489` (`_setSequenceShutter`) | `INVALID_SEQUENCE_SHUTTER` |
| `lib/screens/editor_shell_preview_screen.dart:1585` (`_setTimelineMaster`) | `INVALID_MASTER` |
| `lib/shell/app_shell.dart:2801` (`_applyInitialFrameRate`) | `INVALID_SEQUENCE_FRAME_RATE` |
| `lib/shell/app_shell.dart:3396` (`_applyTemplateCanvas`) | `INVALID_SEQUENCE_CANVAS` |
| `lib/screens/editor_timeline_panel.dart:1977` (`_writeSelectionLink`) | `INVALID_CLIP_ID`, `INVALID_ARGUMENTS` |
| `lib/screens/editor_timeline_panel.dart:2704` (`_commitPointerGesture`) | every code an edit raises |
| `lib/screens/clip_stagger.dart:83`/`:91` | `REVISION_CONFLICT` |
| `lib/screens/clip_animation_panel.dart:132`/`:146`/`:235` | `REVISION_CONFLICT`, `TIMELINE_CLIP_NOT_FOUND` |
| `lib/production/ducking_service.dart:54` | `TIMELINE_NOTHING_TO_DUCK` |
| `lib/production/music_dialog.dart:297`, `lib/production/voiceover_service.dart:623` | every code their commands raise |
| `lib/shell/export_flow.dart:268` | `INVALID_SEQUENCE_FRAME_RATE` |

`_writeSelectionLink` made the same refusal read two ways in one gesture: the
snackbar printed `result.message` and the next line forwarded `result.message`
again to `onTimelineEditError`.

### The fix

Every arm now asks the table. `projectErrorMessage(ProjectGatewayException(code,
message))` answers a sentence for a code it knows and falls through to the engine's
own message for one it does not, so no refusal became less specific.

Two arms deliberately keep the engine's text: `_captionImport`'s comment says the
import path reports `CAPTION_FILE_TOO_LARGE` / `CAPTION_FORMAT_UNSUPPORTED` /
`CAPTION_FILE_INVALID` / `CAPTION_FILE_READ_FAILED`, and the table does not answer
any of the four — "Only SubRip (.srt) and WebVTT (.vtt) are supported." is a better
sentence than any generic one, so the fallthrough is the correct behaviour, not a
gap. The comment now says so instead of implying the message is being swallowed.

### The lane

`apps/or_app/test/gateway_refusal_surface_test.dart` reads every
`on ProjectGatewayException catch` arm out of `lib` by brace matching and refuses
one that mentions `.message` without asking `projectErrorMessage(`,
`_showProjectError(` or `failureSentence(`. Two lessons are built into it:

- The arm's own line begins with the `}` that closed the previous arm. Counting the
  whole line nets zero depth and the reader stops after the header, which made the
  first version pass against a reverted site. The depth now starts at one and is
  counted only after the arm's opening brace; a third assertion feeds a three-line
  sample through the reader so the reader itself is covered.
- `flutter test` runs with `apps/or_app` as the root, so the bridge sources are at
  `../../crates/...` from the test file — the same relative shape
  `bridge_error_guard_test.dart` already uses.

### The behavioural lane

The source scan proves the call is made; one widget lane proves it reaches a
person. `apps/or_app/test/widget_test.dart`,
`a refused shutter change reads as a sentence`: `_FakeProjectGateway` gained
`ProjectActionResult? shutterAnswer;` and `setTimelineSequenceShutter` answers it
when set, so the lane drives the REAL path (open the project inspector's shutter
dropdown, pick 360°) against a refusal carrying the engine's own text —

```
INVALID_SEQUENCE_SHUTTER: a shutter of 120000 basis points is past the 100000
basis points this build accepts
```

— and asserts the snackbar holds "longer than three frames at this rate" and does
NOT hold "basis points this build accepts". Restoring the old
`result.message.isEmpty ? 'The shutter could not be changed.' : result.message`
makes it fail, so the sentence is proved to be the table's and not a coincidence of
wording.

Mutation: restoring `_error = error.message;` in
`apps/or_app/lib/screens/editor_inspector_panel.dart:1328` fails with

```
these arms show the engine message where a sentence belongs:
lib/screens/editor_inspector_panel.dart:1328, lib/shell/app_shell.dart:7864
```

(the second line is the audio-cleanup arm, which was still printing
`'Audio cleanup failed: ${error.message}'` — the prefix now goes away with it,
because the sentence already reports the failure).

## 34. `--do` took a command id, and neither the help nor the refusals named one

`or timeline in-sequence --do TIMELINE_COMMAND` is the whole scoped-edit door: it carries an
ordinary command id and its arguments, and the door refuses anything outside
`SEQUENCE_EDIT_COMMANDS` (`crates/or_core/src/application/timeline.rs`). Measured on a scratch
project:

```
$ or timeline in-sequence --project p.orproj --id $SEQ --do timeline.nonsense
unknown command                                                        (exit 3)
$ or timeline in-sequence --project p.orproj --id $SEQ --do timeline.sequences.create
that command cannot be run inside a sequence                           (exit 3)
$ or timeline in-sequence --project p.orproj --id $SEQ --do timeline.track.add --arguments '{}'
operation arguments are invalid                                        (exit 3)
$ or timeline in-sequence --help
  or timeline in-sequence --project PATH|--attach DESCRIPTOR --id SEQUENCE_ID
     --do TIMELINE_COMMAND [--arguments JSON | --input PATH.json] [--json]
```

Four questions and no answers: which ids exist, which of them a sequence may run, which id the
refusal was about, and which arguments the id takes. The 27 ids lived in one `const` in
`or_core`, so the only way to learn them was to read the crate.

**The list itself was wrong.** It carried `timeline.sequence.settings` from ADR 0024 (2026-11-29)
until this page — and that id is in `QUERIES`, not `COMMANDS`
(`crates/or_core/src/application/types.rs`), so `apply_sequence_timeline_command` looked it up in
`COMMANDS`, found nothing and answered `unknown command`. An entry in an allow-list that can never
run reads to a caller as "this verb exists and you may not use it", which is worse than absence.
Reading a held sequence's own rate, canvas and shutter is `project.sequence.timeline`, a read that
needs no door.

What changed:

* `SEQUENCE_EDIT_COMMANDS` is `pub` and re-exported from `or_core` (26 ids now), so the CLI prints
  the engine's list rather than a second copy of it.
* `or timeline in-sequence --help` prints the ids under its usage line
  (`main.rs::help_lines_for`, from the constant).
* `CliError::naming_sequence_command` turns all three refusals into sentences that name the id that
  was passed and point at that help, and puts the list in `details.allowed_commands` in the JSON
  form so an agent does not parse prose.
* `crates/or_cli/tests/commands.rs::the_sequence_command_list_is_printed_where_a_caller_can_read_it`
  asserts every id is one `command_catalog()` holds, that the help prints all of them, that both
  refusals name the id, and that the JSON list equals the constant. **Proven red twice**: removing
  the help block reports `does not print ["timeline.track.add", …]`, and removing the refusal
  wrapper reports `the refusal does not name the id that was passed: unknown command`. The
  catalog check is what found `timeline.sequence.settings`.

Not changed: `INVALID_ARGUMENTS` is still the shared code for bad arguments (the message now names
the command), and the ids remain core command names rather than the CLI's kebab verbs — 39 of the 52
catalog ids still answer no per-verb help, which is the larger discovery gap and a separate
increment.

**Closed 2026-12-08 (`b80c785a`), and this paragraph is why it took a second increment.** All 52
ids were re-read through the binary: `crates/or_core/src/application/types.rs`'s `COMMANDS` (41) and
`QUERIES` (11), each asked as `or <id> --help`, and **all 52 answer the verb's usage line with exit
0** — the count above was right when it was written and is now zero. The pairing could not be
derived (a word-subset rule resolved 23 of 41: `media.add` collides with eight add-verbs,
`shader.add` is `timeline add-shader`, `timeline.sequences.command` is `timeline in-sequence`), so
it is written down once as `CATALOG_VERBS` plus a `catalog_verb()` that translates an id before the
usage block is asked. It stays a spelling map, not a second description of any verb.

## 35. A render's refusals reached the row in the engine's own words

A linked composition's render is a JOB (`ExportRequest::RenderComposition`), so its refusals
arrive on the same `ProjectExportJob` the export rows read — `succeeded`, `error_code`,
`message`, `state`, `failure_message`. The composition row printed them straight:

```dart
// apps/or_app/lib/screens/composition_panel.dart, before
() => _answer = 'The render could not start: ${started.message}',
_answer = job.state == 'cancelled' ? 'Stopped.' : (job.failureMessage ?? job.message);
```

Five codes reach those two lines and **none of them had a sentence anywhere**:

| code | raised at | what a person read |
|---|---|---|
| `COMPOSITION_QUEUE_FULL` | `crates/or_app_bridge/src/preview.rs:947`, `:951` | "The render could not start: too many renders are already waiting" |
| `COMPOSITION_RUNTIME_UNAVAILABLE` | `:955` | "The render could not start: the render runtime is shutting down" |
| `COMPOSITION_JOB_UNAVAILABLE` | `:965` | "The render could not start: the new render job could not be inspected" |
| `COMPOSITION_JOB_NOT_FOUND` | `:986`, `:1008`, `:1017`, `:1041` | "the render job is no longer available" |
| `COMPOSITION_LEDGER_UNREADABLE` | `:886` | "this window has no project file, so its renders cannot be found" |

`COMPOSITION_LEDGER_UNREADABLE` was the one in a table at all, and in the WRONG one for this
surface: it sits in `projectErrorMessage`, while the row that draws it prints `job.message`. So
even the sentence that existed was unreachable from the render row.

Four of the five were also outside the reach of every existing lane. `crates/or_app_bridge/tests/
export_refusal_sentences.rs` reads the export request's codes out of `crates/or_app_bridge/src/
preview.rs` and compares them against `exportRefusalSentence` (`apps/or_app/lib/shell/export_flow.dart`)
— but its filter was `code.contains("EXPORT") || code.starts_with("FFMPEG_")`, so a
`COMPOSITION_*` literal in that same file was invisible. That is the third reader in this session
whose FILTER was the defect rather than its comparison (after the digitless `codes_on_marked_lines`
and the `find("#[cfg(test)]")` cut).

### What changed

* The five sentences are in `apps/or_app/lib/project/project_error_message.dart`, not in
  `exportRefusalSentence`: `CompositionPanel` is a screen, and no screen in `apps/or_app/lib/screens/`
  imports anything from `apps/or_app/lib/shell/` — the export table is reachable only from the shell
  and from the child widget that already takes its job through the shell. Putting them in the export
  table would have been a layering violation to save one import.
* `CompositionPanel._render` and `_watchRender` now ask `projectErrorMessage(
  ProjectGatewayException(code, message))`, whose fallback is the engine's own message — so an
  unrecognised code still says something true rather than nothing.
* New lane
  `crates/or_app_bridge/tests/refusal_sentences.rs::every_composition_render_refusal_has_a_sentence_in_the_app_table`
  reads every `COMPOSITION_*` literal out of `crates/or_app_bridge/src/preview.rs` (floor of five,
  so a broken read cannot pass by finding nothing) and compares it with the app's table.
  **Proven red** by deleting the `COMPOSITION_QUEUE_FULL` arm: `a person would read the engine's own
  words for ["COMPOSITION_QUEUE_FULL"]; add them to projectErrorMessage in
  apps/or_app/lib/project/project_error_message.dart`.
* Two widget lanes in `apps/or_app/test/composition_panel_test.dart`, each proven red by reverting
  its own arm:
  * `a render refused because the queue is full says so in words` — with the old prefix restored,
    `Expected: exactly one matching candidate / Actual: _TextContainingWidgetFinder:<Found 0 widgets
    with text containing already rendering as many scenes>`.
  * `a render that failed on a known code reads as a sentence` — with `job.failureMessage` restored,
    `Actual: _TextContainingWidgetFinder:<Found 0 widgets with text containing no longer listed>`.
* `apps/or_app/test/project_error_message_test.dart::a composition render refusal names the next
  move` holds all five with their phrases and asserts the engine's text is not what a person reads.

### And a queued render said "Render status."

The watcher's progress line read `job.message` whenever the job had no frame count yet:

```dart
final progress = job.progressTotal == null || job.progressTotal == BigInt.zero
    ? job.message
    : '${job.progressCompleted} of ${job.progressTotal} frame(s)';
```

`message` is the bridge's answer to the QUESTION — `ExportResponse::status("Render status.", snapshot)`
(`crates/or_app_bridge/src/preview.rs:983`, `:1025`) — so the first second of every render put
"Render status." under the spinner: the app telling a person what it had asked the engine. It now says
`Waiting to render…` for a queued job and `Rendering again…` for a running one, and the frame counter
takes over the moment the job reports one. Lane `a queued render with no frame count says it is waiting`
in `apps/or_app/test/composition_panel_test.dart`; **proven red** by restoring `job.message`:
`Actual: _TextContainingWidgetFinder:<Found 0 widgets with text containing Waiting to render>`.

## 36. The Library guide kept a second shortcut table, and its prose reversed a chord

`apps/or_app/lib/library/usage_guide.dart` carried its own `GuideShortcut` list —
24 rows — beside the `?` sheet's 33 (`apps/or_app/lib/shell/shortcut_sheet.dart`,
`orShortcutGroups`). Both are drawn, on different screens, from different copies.
Two consequences, both visible to a first-time reader:

- **A chord taught backwards.** The `edit` section's "Snapping and zoom" step read
  "Zoom with the timeline controls **or the bracket keys**, and Fit shows the whole
  sequence." `apps/or_app/lib/shell/app_shell.dart:247` binds
  `SingleActivator(LogicalKeyboardKey.bracketLeft): SeekPreviewIntent(-5)` and
  `:248` bracketRight `(5)`; the zoom chords are `:251` `equal` (`ZoomTimelineIntent(1.25)`)
  and `:253` `minus` (`(0.8)`). The guide taught a seek as a zoom, in the one
  section whose whole job is to say which key does what. The sheet's row
  (`+  /  −`, "Zoom the timeline") had it right the entire time.
- **Nine bindings a Guide reader is never told about.** Normalising both tables
  (guide `Shift+Z` → `⇧ Z`, `Left/Right` → `←/→`, `Comma/Period` → `, /.`,
  `Alt+Arrow` → four arrows, `command: true` → control) leaves sheet-only chords
  `Esc`, `A`, `G`, `P`, `Ctrl/⌘ ,`, `Ctrl/⌘ N`, `Ctrl/⌘ O`, `Ctrl/⌘ ⇧`, `⇧ M`.

### The fix: one list, drawn twice

`lib/library/shortcut_rows.dart` now holds `OrShortcut`, `OrShortcutGroup`,
`orShortcutGroups` and `shortcutKeysForHost(keys, isMacOS:)`; it imports no Flutter,
so `lib/library/usage_guide.dart` can read it without taking an edge to `lib/shell/`
(no file under `lib/screens/` or `lib/library/` imports `../shell/`, and that
direction stayed that way). `lib/shell/shortcut_sheet.dart` keeps the dialog and
re-exports the rows, so nothing that imports the sheet today changed.
`GuideSection.shortcuts` and `GuideShortcut` are GONE: a second table is now a
compile error rather than a review comment. `lib/screens/library_screen.dart`
renders `orShortcutGroups` with the group headings, the host's modifier, and rows
keyed `library-shortcut-row-<group>-<chord>` — keyed by chord because two rows
legitimately share the action "Step one frame" (`⇧ ←` and `, .`) and a `Column`
asserts on duplicate keys where the sheet's `ListView` never did (`Duplicate keys
found … has multiple children with key [<'library-shortcut-row-Step one frame'>]`).

The prose now reads: "Zoom with the timeline controls, = and -, or F5 to fit the
whole sequence. The bracket keys [ and ] move five seconds, so the timeline can be
read without zooming out."

### And the mirror was still one-directional for modifiers

Moving the list did not make it complete. `test/shortcut_sheet_test.dart::every key
the app binds is printed in the sheet` compares key NAMES, so a chord that differs
only by its MODIFIER is invisible to it: `C` was printed ("Blade mode on / off")
and `Ctrl/⌘ C` was not, although `apps/or_app/lib/shell/app_shell.dart:273-274`
binds `OrCommandActivator(LogicalKeyboardKey.keyC): CopyClipIntent()` and `keyV:
PasteClipIntent()`. Copy/paste is reachable from the Edit menu
(`apps/or_app/lib/shell/platform_menus.dart:165`, `:169`, with no `shortcut:`
label) and by guessing the chord every other editor uses — nowhere in a printed
list. The GeneXus-style audit that found it read the two maps and asked, per
command chord, whether any row carries the same key AND the same modifier:
`CMD-CHORDS-NOT-PRINTED=[ctrl|V -> PasteClipIntent]` (the probe is deleted; the
lane below is the permanent form).

The list gained `OrShortcut('Ctrl/⌘ C  /  Ctrl/⌘ V', 'Copy  /  paste the selected
clip')`, and the new lane
`test/shortcut_sheet_test.dart::every command chord the app binds is printed with
its modifier` compares key + modifier both ways.

### Lanes

- `test/library_screen_test.dart::the guide draws the chords the sheet draws, and no others`
  walks every row of `orShortcutGroups` and scrolls the Guide tab to each — **proven
  red** by rendering nothing (`if (false) ...[` in place of the section guard):
  `the sheet lists "Ctrl/⌘ K" (Command palette) and the guide does not draw it`.
- `test/library_catalog_test.dart::the zoom step names the chords that zoom, and not the ones that do not`
  reads the `edit` section's own step and rejects the old sentence — **proven red** by
  restoring it.
- `test/library_catalog_test.dart::the guide keeps no shortcut table of its own` asserts
  the single list is well formed and that no chord is spelled twice.
- `test/shortcut_sheet_test.dart::every command chord the app binds is printed with its
  modifier` — **proven red** by deleting the new row:
  `the app binds these command chords and no printed row carries them, so a person
  can only find them by guessing: {keyC, keyV}`.
- `test/library_screen_test.dart::the guide renders the shortcut modifier of the host`
  now expects `Cmd K`/`Ctrl K`, because the guide draws the sheet's own spelling
  (`Ctrl/⌘ K` → `Cmd K`) instead of a second `$commandKey+${keys}` format.

## 37. A query the engine published, no verb reached, and the summary that was mistaken for it

`or_core::query_catalog()` publishes eleven read ids. The CLI named ten of them. The
eleventh, `project.sequence.timeline`, was answered by the core
(`crates/or_core/src/application/mod.rs:842`), carried by `QueryResult.sequence_timeline`,
consumed by the bridge twice (`crates/or_app_bridge/src/api/project.rs:1364`,
`crates/or_app_bridge/src/api/timeline.rs:2568`) and by `crates/or_app_bridge/src/preview.rs:5283`
— and reachable from no `or` verb at all:

```
$ or timeline sequences --project p.orproj --json     # a SUMMARY: id, name, tracks, clips
{"sequences": [{"id": "7b97…", "name": "Shot A", "tracks": 1, "clips": 0}]}
$ or timeline tracks --project p.orproj --json        # the ROOT timeline, not the shot's
{"timeline_tracks_v2": []}
$ or timeline clips --project p.orproj --track 1111…  # the track inside the shot
{"error": {"code": "TIMELINE_TRACK_NOT_FOUND", …}}
```

So the loop the mission cares about — a person or an agent CREATES a sequence, fills it
through `or timeline in-sequence`, and then verifies what it built — closed only in the
window. `or timeline in-sequence --help` names the 26 verbs a sequence accepts (§34), and
nothing could show what those verbs had done.

### The verb

`or timeline sequence-timeline --project PATH|--attach DESCRIPTOR --id SEQUENCE_ID [--json]`
answers `project.sequence.timeline`. The text form states the sequence's own rate, canvas
and shutter, its markers, then each track with its state and each clip through `clip_line`,
a helper the ROOT `or timeline clips` renderer now shares so the two surfaces cannot print
one clip two ways:

```
Sequence 7b978f8d-5f8f-49e9-b4e4-1d1aa10467b9 "Shot A" at revision 3:
Frame rate: 24/1 fps; canvas: 1920x1080; shutter closed (one instant per frame)
No markers.
11111111-1111-4111-8111-111111111111 video (0 clips, locked=false, visible=true, muted=false, solo=false)
```

`--id` that is not a sequence answers `--id must be a sequence ID`; a well-formed id the
project does not hold answers `TIMELINE_SEQUENCE_NOT_FOUND` / "the sequence this command
names is not held by the project" rather than an empty document.

### The guard that makes it a class rather than an instance

`crates/or_cli/tests/commands.rs::every_read_the_engine_publishes_is_reachable_from_the_cli`
walks `or_core::query_catalog()` and fails on any id no CLI source names — the catalog is
the authority, so a twelfth query cannot be published unreachable. **Proven red** by
renaming the id in the dispatch: `these query ids are published by the engine and named by
no CLI verb, so a caller that reads `or queries` cannot reach them:
["project.sequence.timeline"]`. The read itself is proved end to end in
`crates/or_cli/tests/semantic_cli.rs::a_sequence_can_be_filled_without_leaving_the_sequence`,
which now reads its own filled sequence back in JSON and in text — **proven red** by
dropping the clip lines from the renderer (`the clip: Sequence …`).

## 38. The first refusal in the CLI printed 18,830 bytes after one line

`or projet` is the most likely typo in the whole CLI, and it was the most expensive
one to make. Measured on Debian:

| command | bytes on stderr | first line |
|---|---|---|
| `or projet` | 18 831 | `unknown command: projet` |
| `or project craze` | 81 | `unknown project action; expected create, audit, receipt, summary, rename or save` |
| `or timeline craze` | 796 | `unknown timeline action; expected tracks, link, clips, …` |

The refusal BELOW the first word was already written the way every noun's is: name
the mistake, name the set it was measured against, stop. The refusal ABOVE it — the
one a person meets first, with the whole CLI still unknown to them — appended
`usage()`, 18 806 bytes of it, after a single line. So the answer to "I typed it
wrong" was a screenful that named the mistake and then said nothing about it, and an
agent that hit it paid 18 KB of context for a one-word error.

Two more shapes in the same block:

- A positional word was reported as an `option`: `or version summary` answered
  `unknown option: summary`, and `or projet summary` answered `unknown option:
  summary` — the second word, when the FIRST word is what the person got wrong.
- A flag before the verb was reported as a command: `or --json` answered `unknown
  command: --json`.

And the two catalog verbs lost their word entirely: `or commands extra` and
`or queries --jsom` both answered bare `unexpected argument`, naming neither the
word nor the fact that the verb takes only `--json`.

### The fix

`crates/or_cli/src/main.rs` — `run_bootstrap` now refuses an unknown first word
before it looks at anything else, with `bootstrap_words()`, `is_bootstrap_word()`,
`refuse_word()` and `closest_word()`/`edit_distance()` beside it:

```
unknown command: projet

did you mean `or project`?

or takes: version, health, capabilities, tools, commands, queries, project, history,
recovery, media, motion, effects, captions, export, mcp, timeline, workspace, assets,
composition, lut, session.
Run `or --help` for every verb.
```

283 bytes, down from 18 831. The word list is READ OUT OF `usage()` — the first word
after `or` on every line, with `<version|health|capabilities>` split on `|` — because
a hand-written list beside the block is the second description this crate has already
paid for twice (`TIMELINE_ACTIONS` against the help block, `SEQUENCE_EDIT_COMMANDS`
against the catalog). The suggestion is an edit distance of 2 for words of six letters
or more and 1 below that, falling back to a prefix in either direction, so `motio` →
`motion` and `time` → `timeline` both resolve.

`crates/or_cli/src/commands.rs` — `require_no_arguments` takes the verb's own name
and answers `unknown option: --jsom; `or commands` takes only --json` or
`unexpected argument: extra; …` instead of `unexpected argument`.

### Lanes

`crates/or_cli/tests/commands.rs::a_mistyped_word_is_refused_with_the_words_or_takes`:
parses the bootstrap words out of `or --help` (floor 20), then for every one of them
runs `or <word> --help` and fails if it answers `unknown command: <word>`, so the
list the refusal prints is a list the CLI answers; then for four typos asserts the
word is named, the verb meant is named, the answer is under 1 000 bytes, and every
word still appears; then separates an argument from an option in both directions and
a flag before the verb; then checks both catalog verbs name the word they refused.

**Proven red twice, on the two halves independently.** Restoring
`answer.push_str(&format!("\n\n{}", usage()))` gives
`a one-word typo cost 18859 bytes; the usage block is 18 830: unknown command: projet`.
Forcing `closest_word` to `None` gives the `did you mean` assertion at
`crates/or_cli/tests/commands.rs:225`.

## 39. One icon in a hundred announced no name

The effect browser's search field had a clear button drawn as a bare glyph:

```dart
suffixIcon: _query.text.isEmpty ? null : IconButton(
  key: const ValueKey('effect-browser-clear'),
  icon: const Icon(Icons.close, size: 16),
  onPressed: ...
)
```

No `tooltip`, no `Semantics` wrapper. Measured with a probe that mounted the two
shapes side by side under `ensureSemantics()`:

```
named label=[] tooltip=[Clear the search]
bare  label=[] tooltip=[]
```

So a screen reader announces a button with no name, and a pointer hovering it gets
nothing — and `label` is empty on BOTH, which means a check that read `label` would
have passed for ever. The tooltip is the only property that separates them.

The sweep read every `IconButton(` in `apps/or_app/lib` — 100 of them — and this was
the only one with no name. Eight of the others take their name from a
`Tooltip(message: …, child: IconButton(…))` wrapper rather than a `tooltip:`
argument, which is why the check has to follow the `child:` chain.

### The lane, and the two readers that had to be replaced

`apps/or_app/test/icon_button_name_test.dart` brace-matches each constructor's own
argument list and walks back over `child:`/`const` to a `Tooltip(`'s own arguments.

Two versions of the reader passed against their own mutants and were thrown away:

1. A sixteen-line window either side of the constructor. Removing the new
   `tooltip:` line changed nothing the lane could see, because the next control's
   tooltip was inside the window. Fixed by brace-matching the constructor.
2. A regex that excluded constructor DECLARATIONS (`const _IconButton({`). It also
   excluded nothing else, and reported `assistant_panel.dart:586` — the wrapper
   class's own `IconButton` inside `build`, four lines into its body, where the name
   arrives as a field. Fixed by skipping any match whose preceding character is an
   identifier character, so `_IconButton(` and `myIconButton(` are both out.

Proven red twice on the finished reader: removing the `tooltip:` line reports
`lib/screens/effect_browser_panel.dart:438`; removing the wrapper reader reports the
six controls `apps/or_app/lib/shell/app_top_bar.dart` names from outside
(`:111`, `:372`, `:400`, `:412`, `:456`) plus `editor_timeline_panel.dart:1422`.

## 40. The palette a keyboard could not drive

`apps/or_app/lib/shell/command_palette.dart` drew a search field, a filtered list
and one `InkWell` per row. Typing narrowed the list. Nothing else worked:

| what a person pressed | what happened |
|---|---|
| `Enter` after typing `save` | nothing at all — no `onSubmitted`, no action, palette still open |
| `ArrowDown` / `ArrowUp` | nothing — no row ever took focus |
| `Tab`, then `Enter` | the first row ran, which is the only route that existed |

Measured with a probe over the real dialog: `MATCHES=1`, then
`AFTER_ENTER ran=0 dialogOpen=1`. After a `Tab`, `AFTER_TAB_ENTER ran=1`. So every
command in the palette was two keystrokes away from a keyboard user only if they
guessed that Tab moves into the list, and nothing on screen said which row Enter
would run.

### The fix

The field keeps focus while a person types, so the arrows and Enter are read by a
`Focus(canRequestFocus: false, onKeyEvent: …)` ancestor rather than by a
`FocusableActionDetector` per row — one listener, no focus fight with the text
field. `_onKey` answers `KeyDownEvent`/`KeyRepeatEvent` only:

- `ArrowDown`/`ArrowUp` move `_highlighted` by ±1 modulo the match count (so
  ArrowUp from the first row wraps to the last), and scroll the row into view.
- `Enter`/`numpadEnter` pops the selection of `_highlighted`, clamped to the list.
- Everything else is `KeyEventResult.ignored`, so Escape still closes the dialog
  through `ModalBarrier`.

The highlighted row is painted `OrColors.surfaceSelected` with its icon in
`OrColors.selection`; `onChanged` resets `_highlighted` to 0, so narrowing the
query can never leave the highlight pointing at a command that is no longer on
screen.

### The lane

`apps/or_app/test/command_palette_test.dart` (five tests): Enter runs the
highlighted command and closes the palette; the arrows move it, both directions,
with the wrap; typing again puts it back on the first match; Enter on an empty
result list runs nothing and leaves the palette open ("an empty list is not a
decision"); Escape still closes it. The colour assertion reads the `Container`
inside the row rather than looking for an icon, so removing the highlight fails
even though the row is still tappable.

Proven red three ways: `onKeyEvent` answering `KeyEventResult.ignored` fails three
lanes; `onChanged: (_) => setState(() {})` (no reset) fails "typing again …" with
`Expected: ['save'] / Actual: ['split']`; painting every row transparent fails the
colour assertion with `Actual: Color(alpha: 0.0000, …)`.

One trap worth recording: the first draft of the highlight test typed `split`,
which matched exactly ONE command, so there was no second row to compare against
and `_rowColour` threw `Bad state: No element`. A highlight test needs at least two
matches; the fixture's commands are all prefixed `Zulu` so a query of `zulu`
matches three and nothing else does.

## 41. Three dialogs whose Enter key did nothing

A sweep of every `TextField` in `apps/or_app/lib` with `autofocus: true`, a single
line, and no `onSubmitted` found three, in two shapes:

| dialog | file | what Enter did |
|---|---|---|
| Add Marker (label field) | `apps/or_app/lib/screens/editor_timeline_panel.dart` | nothing |
| Rename Marker | `apps/or_app/lib/screens/editor_timeline_actions.dart` | nothing |
| Save scene to library | `apps/or_app/lib/motion/motion_library_panel.dart` | nothing |

All three are forms: a name, one obvious button, and `autofocus` on the field so the
next thing a person types lands there. Pressing Enter is the shape every desktop app
teaches, and in all three it was a no-op — the button's action was reachable only by
picking up the pointer. The sweep leaves exactly one file with the same shape and no
`onSubmitted`: `apps/or_app/lib/shell/command_palette.dart`, where Enter is
deliberately read by an ancestor `Focus` (section 40), because that list is what the
chord drives rather than a form.

### The second defect, found by opening the motion dialog for the first time

Writing the lane for the scene-name dialog immediately threw:

```
A TextEditingController was used after being disposed.
```

`_askSceneName` popped the route, then called `field.dispose()` on the next line,
while the route was still animating out and its field still painting. EVERY save
printed that assertion, and no lane had ever seen it because nothing in
`test/motion_library_test.dart` had ever pressed "Save to library". The fix waits
for the exit animation exactly as `editor_timeline_actions.dart` already did for the
same reason.

### The fix, and the one-function rule

Each dialog gained a local `save(context)` / `add(context)` / `rename(context)` and
BOTH the field's `onSubmitted` and the button's `onPressed` call it. The marker
dialogs had their validation and command duplicated inside the button closure; that
copy is gone, so Enter and a click cannot drift apart. Removing either `onSubmitted`
fails its lane with `Expected: <1> / Actual: <0>` on the gateway counter; restoring
`field.dispose()` without the settle delay fails with the assertion above.

### A trap for the next lane

`tester.sendKeyEvent(LogicalKeyboardKey.enter)` does NOT reach `onSubmitted` in a
widget test. Measured on a bare `TextField` with a print in `onSubmitted`: the key
event produced nothing, `tester.testTextInput.receiveAction(TextInputAction.done)`
printed the value. The first draft of both lanes used the key event and asserted
against a callback the harness could never call; the lanes now use the platform
action, which is what a real keyboard sends.

## 42. A lookup table could be named but never added

The inspector's LOOKUP TABLE dropdown (`key: 'inspector-visual-lut'`) lists
`<project>.or-luts/*.cube` through `ProjectLutHandle.listLuts()` →
`crates/or_app_bridge/src/api/effect_library.rs:1464 pub fn list_luts`, and the
strength slider beside it writes the grade. Nowhere in the window was there a way
to ADD one. `grep -rn "importLut\|import_lut"` over `crates/or_app_bridge/src`,
`packages/or_app_bridge/lib/src/rust/api/*.dart` and `apps/or_app/lib` answered
nothing; `or lut import --project P --file PATH.cube` existed in the CLI alone. A
person who bought a `.cube` had to know that the tables live in a folder whose name
is the project's own path plus `.or-luts`, and copy the file there by hand.
`scripts/ui_scenarios/lut-look.json` stages exactly that (`fixtures:
["lut:crates/or_core/tests/fixtures/warm-film.cube"]`), which is how the gap stayed
invisible: the journey provided the state the product could not produce.

The shader half of the same row was already symmetric — `_editShader`,
`ShaderEditorDialog`, `inspector-visual-shader-edit` — so a person could write a
shader in the window and not add a table.

**What was added.** The bridge gained `import_lut(path, name)` and `remove_lut(name)`
(`crates/or_app_bridge/src/api/effect_library.rs`), answering
`ProjectLutImportView { ok, code, message, name, size, is3D }`. The cap is answered
from the FILESYSTEM (`std::fs::metadata` before `read_to_string`) because eight
megabytes is a fact about the file, not about the parse — a host that handed the
bytes over would already have loaded something this build refuses to store. The
library parses before it writes (`LutLibrary::import` writes `.cube.tmp` then
renames), so the folder can never hold a table this build would not apply.

One defect inside the new lane, worth keeping: `LutLibrary::import` WRAPS the
parser's error, so a first version answered `LUT_INVALID` for a file with no header
— three different mistakes (no header, a value that is not a number, both a 1D and a
3D size declared) collapsed into one code. `fn lut_refusal(&LutLibraryError)` unwraps
`Invalid(inner)` to the parser's own code and sentence, and both the import and the
reload path go through it.

**The window.** `EditorInspectorPanel.pickLutTable` (`Future<String?> Function()?`)
carries the seam: null means the host has no picker, and then no import control is
drawn at all — which is what keeps the row honest on a build without one. The shell
supplies `_pickLutTable` (`openCompanionInput(label: 'Lookup table (.cube)',
extensions: const ['cube'])`, plus its own extension check, because a platform
picker is a hint and not a guarantee). The inspector reads the file through the
bridge, so only a PATH crosses the seam.

`inspector-visual-lut-import` adds; `inspector-visual-lut-remove` deletes after an
`AlertDialog` (`inspector-visual-lut-remove-cancel` "Keep" /
`inspector-visual-lut-remove-accept` "Remove"); `inspector-visual-lut-error` shows
the refusal. The stored table is offered AND chosen at once — a person who picked a
table and still saw "No table" would reasonably conclude the import failed. A
removal that leaves a clip naming the table keeps the name: the renderer already
says a table is missing, and quietly ungrading a clip would be the app editing a
grade nobody asked it to touch.

**Sentences.** `LUT_INVALID_NAME`, `LUT_MISSING`, `LUT_TOO_LARGE`, `LUT_INVALID` and
the six parser codes gained app sentences, and
`every_lookup_table_refusal_has_a_sentence_in_the_app_table`
(`crates/or_app_bridge/tests/refusal_sentences.rs`) reads BOTH enums
(`LutLibraryError`, `LutError`) rather than a hand-written list, with a floor of
eleven so a broken read fails loudly.

**Mutations.** Removing the import control entirely → the lane dies at
`Bad state: No element` in `ensureVisible`. Replacing the sentence with
`imported.message` → `Expected: contains 'not a lookup table' / Actual: 'A .cube file
needs a LUT_1D_SIZE or LUT_3D_SIZE line before its values.'`. Returning early from
`_forgetLut` after the confirmation → `Expected: ['warm-film'] / Actual: []`.

## 43. A scratch folder named from the clock alone

The macOS gate at `88204811` came back red on ONE lane, and not the same lane twice:

    api::timeline::sequence_verb_tests::a_sequence_nothing_draws_can_be_removed_and_one_that_is_drawn_cannot
    called `Result::unwrap()` on an `Err` value: ProjectFileSessionError { code: DestinationExists,
    detail: "a file already exists at the new project location" }
    test result: FAILED. 358 passed; 1 failed; 16 ignored

`crates/or_app_bridge/src/api/project.rs` built its test host's folder as
`temp_dir()/or-bridge-test-<pid>-<nanos>` and then `create_dir_all` — the pid
separates processes, so two parallel THREADS of one test binary land in the same
namespace and rely on the clock to differ. macOS resolves `SystemTime::now()`
coarsely; when two lanes read the same nanosecond, the second `create_dir_all`
succeeds on a folder the first lane already owns and its `create_new` finds a file
inside it. Nothing in the lane was wrong: the name was. This is the same defect
`docs/reference/testing.md:512` already records as "uniqueness is not optional",
just in a helper that had not been converted.

`or_scratch::Scratch` — already a dev-dependency of this crate, and the reason the
22 385 leaked `or-*` folders stopped growing — names from a process-wide counter as
well as the clock and removes the folder in `Drop`, including when a lane panics.
`TestHostDirectory` now holds one. The two per-module `temporary(name)` helpers
(`crates/or_app_bridge/src/api/project_preview.rs`,
`crates/or_app_bridge/src/api/project_tracking.rs`) carried the identical race and
four hand-written `remove_dir_all` calls each — cleanup that only ran on the happy
path — so they take the guard too, and the four calls are gone.

`cargo test -p or_app_bridge --lib` → 360 passed / 16 ignored. The lane that failed
is one of the 360.

## 44. Two lanes that failed only on another host

The three-host pass on `88204811` found the product green everywhere and two lanes
red for reasons about the host:

| host | lane | what it said | what it was |
|---|---|---|---|
| Windows | `a lookup table is added from the row that lists tables` / `a table is removed from the row that shows it` | `Expected: ['warm-film']` style name mismatch | the fake split the picked path on `Platform.pathSeparator`; a forward-slash path has no backslash, so the whole path became the name |
| macOS | `the_json_flag_stops_being_ours_at_the_separator` | `or's own --json must still answer in JSON: ` (empty) | the gate's PATH has no `/opt/homebrew/bin`, so `or tools run node` answered `Node.js is not ready: node: No such file or directory (os error 2)` and printed nothing on stdout |

Neither was a product defect and both were persisted in the gate as if they were.
The Windows one is a one-line fix (`RegExp(r'[\\/]')`). The macOS one now asks the app's
own probe — `or tools check node --json` — and prints the host's reason instead of
failing, which is the same contract a UI scenario keeps with `requires.companion`:
a lane that needs a program declares it or names why it cannot run. Measured: under
`bash -lc`, where node exists at `/opt/homebrew/bin/node`, the lane passes 3/3 and
`cargo test --workspace --offline` exits 0.

## 45. A run began with the last run's stars, and a row the loop walked past

Two defects in the harness that reports the evidence, both found by running the same
shipped scenario twice in a row — which no sweep had ever done.

**Every run owned its stores and never cleared them.** `scripts/or_ui.py` points the
app at `<report-dir>/presets` and `<report-dir>/usage` through `OR_PRESET_ROOT` and
`OR_USAGE_ROOT`, so a scenario cannot touch the developer's own looks. The directory
is `apps/or_app/build/ui-harness` on every run. So a second `effect-favourites` began
with `usage/effects.json` holding `{"schema": "or.effect-usage/1", "favourites":
["temperature"], "recent": ["brightness"]}` and failed `step 16 (expect_absent)
still_present: {'key': 'effect-browser-group-favourites'}` — the FAVOURITES group
already existed because the star was already pressed. `effect-preset` failed the same
way, having already saved `warm-film`. Both read exactly like product defects, and in
a sweep that ran each scenario once they were invisible.

`reset_run_stores(report_dir)` now removes both folders at the start of every Linux,
macOS and Windows run, and `scripts/test_or_ui.py` asserts it on a folder holding a
leftover of each — a missing folder is not an error. Each scenario was run twice in a
row afterwards: `effect-favourites` PASS, PASS; `effect-preset` PASS, PASS;
`track-effects` PASS, PASS.

**`scroll_until` only looked at rows already on screen.** `video-clip-audio` failed
`step 16 (scroll_until) no widget matched {key: 'inspector-audio-gain_db'}` on every
host, twice in a row, while a `tree` probe showed the field built and drawn — `Gain
(dB)`, rect top 511, value `0.000`. The probe that settled it printed the list's own
numbers on each jump:

```
pixels=8000.0 max=10236.16 offstageToo=0 target=0
pixels=8500.0 max=10061.63 offstageToo=1 target=0
pixels=9000.0 max=9405.92  offstageToo=1 target=0
pixels=9451.4 max=9451.4   offstageToo=0 target=0
```

The field is BUILT at 8 500 px and gone again at 9 000, because a long list builds a
row and scrolls it back out; the list ends at 9 451. `find.byKey` skips offstage
widgets by default, so the loop looked for a row it was scrolling past and failed
after it had gone. The fix is one argument: `scroll_until` asks `_requireFinder(step,
skipOffstage: false)` and then reveals the row with `ensureVisible`, so "a row exists
somewhere in the list" is what the loop travels toward and "the row is on screen for
the next step" is what it ends with. `_anyFinder`/`_baseFinder` gained the flag
throughout, so key, key_regex, label, label_regex and text selectors all honour it.

A guard reads the `scroll_until` case out of the runner and asserts both halves —
the loose finder and the reveal:

```
AssertionError: '_requireFinder(step, skipOffstage: false)' not found in ... case 'scroll_until': ...
```

Verified on Debian/Xvfb: `video-clip-audio` PASS, PASS; `effect-reset` PASS;
`effect-library` PASS.

## 46. A saved look the store would not remove said nothing at all

The effect browser's SAVED LOOKS row draws a bin on every chip
(`deleteButtonTooltipMessage: 'Forget this look'`,
`apps/or_app/lib/screens/effect_browser_panel.dart:549`). `_deletePreset` awaited the
removal, reloaded the list and — in the `catch` only — set a sentence:

```dart
try {
  await remove(name);
  await _loadPresets();
} catch (error) {
  if (mounted) setState(() => _presetError = 'That look could not be removed: $error');
}
```

`deletePreset` is `Future<bool> Function(String name)?`, and the bridge answers
`pub fn delete_effect_preset(name: String) -> bool`
(`crates/or_app_bridge/src/api/effect_library.rs:992`) with
`or_core::PresetStore::default().delete(&name).unwrap_or(false)`, so
`PresetError::Storage` (the store could not be written) is the SAME answer as "there
was no such look": `false`. Nothing read that boolean. A refused removal therefore
left the chip in the list, drew no message, and read exactly like a dead button —
the class of defect this page keeps finding, this time inside the one place the app
already knew to ask.

The answer alone cannot be reported, because `false` legitimately means "already
gone". The reload is what tells them apart: a look still in `_presets` after the
reload was not removed. `_deletePreset` now says
`That look could not be removed from the store.` in that case, and stays silent when
the chip really is gone.

The lane is `a look the store would not remove says so and stays` in
`apps/or_app/test/widget_test.dart`: a `deletePreset` that records the name and
answers `false`, a `loadPresets` that keeps returning the same look, and three
assertions — the name reached the store once, the chip is still drawn, and
`effect-preset-error` reads the sentence.

Red proof (the previous body restored):

```
Expected: exactly one matching candidate
  Actual: _KeyWidgetFinder:<Found 0 widgets with key [<'effect-preset-error'>]: []>
```

Two smaller things learned writing it: the bin is an `InputChip`'s delete icon, so
it is reached with `find.byTooltip('Forget this look')` rather than an
`Icons.cancel` descendant; and the guard `_presetError == null &&` keeps a reload
refusal from being overwritten by the removal sentence.

## 47. A refused import named the import matrix

Choose a `.avi` in the media picker and the summary said:

```
Imported 0 of 1 selected files. 1 could not be imported. the media container is not in the import matrix
```

That sentence is about a table the app keeps. It does not say what the file is, who
refused it, or what to do next — and the person had just chosen the file, so the one
fact they already knew was the only one the refusal repeated.

### Why it read like that

`ProjectActionResult` is built from the error by construction: `action_operation_error`
copies `error.to_string()` into `message`
(`crates/or_app_bridge/src/api/project.rs:4461`), and the import path builds the same
shape from `MediaImportError` in `crates/or_app_bridge/src/api/project_media.rs:113`
(`prepare_import_source`). `importSummary`
(`apps/or_app/lib/production/media_import_flow.dart:128`) prints the first failure under
`Imported 0 of 1 selected files.` verbatim. So the whole surface — every refusal the
picker can produce — was the engine's lowercase log line.

### Which codes were in that path, and how many were answered

Three enums decide them:

| enum | file | codes |
|---|---|---|
| `MediaImportError::code_str` | `crates/or_core/src/media_import.rs:43` | `SOURCE_NOT_FOUND`, `SOURCE_UNAVAILABLE`, `INVALID_SOURCE_URI`, `SOURCE_URI_TOO_LONG`, `INVALID_MEDIA_METADATA`, `INVALID_ASSET`, `UNSUPPORTED_CODEC`, `DECODE_UNAVAILABLE`, `VECTOR_IMPORT_FAILED` |
| `MediaProbeErrorCode::as_str` | `crates/or_core/src/media_probe.rs:56` | `MEDIA_NOT_FOUND`, `MEDIA_NOT_REGULAR_FILE`, `PROBE_BACKEND_UNAVAILABLE`, `UNSUPPORTED_CONTAINER`, `UNSUPPORTED_CODEC`, `PROBE_TIMEOUT`, `PROBE_OUTPUT_TOO_LARGE`, `PROBE_FAILED`, `INVALID_PROBE_OUTPUT`, `INVALID_MEDIA_METADATA` |
| `SourceFingerprintError::code` | `crates/or_core/src/media_artifacts.rs:55` | `SOURCE_NOT_FOUND`, `SOURCE_NOT_REGULAR_FILE`, `SOURCE_METADATA_FAILURE`, `SOURCE_READ_FAILURE` |

Twenty distinct codes. Fifteen of them answered nothing at all; the only two a person
ever read as a sentence were the two the shell wrote inline in its own branch chain
(`apps/or_app/lib/shell/app_shell.dart:4174-4188` for
`PROBE_BACKEND_UNAVAILABLE` and `SOURCE_NOT_FOUND`), which is why the two existing lanes
(`probe backend unavailability is shown honestly`, `missing media feedback explains the
recovery action`) both passed while every other code in the path reached the summary as
a fragment.

Measured refusals before the change, from `or media add --project p.orproj --source …`:

| file | code | what a person read |
|---|---|---|
| empty file, or text renamed `.mp4` | `UNSUPPORTED_CONTAINER` | `the media container is not in the import matrix` |
| a directory | `MEDIA_NOT_REGULAR_FILE` | `media path is not a regular file` |
| a path that is gone | `SOURCE_NOT_FOUND` | `media file was not found` |

### What changed

Fifteen sentences were added to `apps/or_app/lib/project/project_error_message.dart`
next to `MEDIA_SOURCE_ALREADY_EXISTS`, each naming the move that resolves the refusal:
`UNSUPPORTED_CONTAINER` says which exports this build does import,
`PROBE_TIMEOUT` says to copy the file off the slow drive first, `PROBE_FAILED` says the
file may still be copying, `INVALID_SOURCE_URI` says only files on this machine can be
imported, `SOURCE_URI_TOO_LONG` says to shorten the path.

Two codes are deliberately NOT in the table, and the lane says why in its own comment:
`DECODE_UNAVAILABLE` (`crates/or_core/src/media_import.rs:109`, "This machine cannot
decode av1 video (…). Import the file as H.264 or VP9 instead.") and
`VECTOR_IMPORT_FAILED` (`:113`, "This vector file could not be turned into a picture: …
Open it in the app that made it and export a PNG instead."). The engine already writes
an actionable sentence for both, and `scripts/ui_scenarios/media-decode-refused.json`
waits for those words — a table copy would be a regression, not a gap.

The two inline branches in the shell are gone, with their words moved into the table
(`PROBE_BACKEND_UNAVAILABLE` keeps its exact sentence; `SOURCE_NOT_FOUND` keeps
"The selected media file could not be found. Check that the source still exists."), so
one code has one sentence whichever surface shows it. `MEDIA_NOT_FOUND` keeps its own
inline branch because it says something different in an import batch than in the library
("that item is no longer in this project").

### The lanes, and what they are read from

- `every_media_import_refusal_has_a_sentence_in_the_app_table` in
  `crates/or_app_bridge/tests/refusal_sentences.rs` (that file is now 15 lanes). It
  finds each of the three enum bodies by its `impl` header, brace-matches the one
  function, and reads every string literal in it that looks like a code — so a code
  added to any of the three enums fails this lane the day it is added, and no list is
  written down here. A floor of twenty guards the reader.
- `the_app_table_holds_no_command_code_the_enum_does_not` (the staleness lane) now
  subtracts `media_import_refusal_codes()` as well. Without that, adding
  `MEDIA_NOT_REGULAR_FILE` made it report the sentence as one "no timeline or media
  command returns" — which is true, because the PROBE raises it. A hand-named exclusion
  would have been the fifth of its kind in that lane; reading the enums is what
  `TIMELINE_CLIP_CONTENT_MISMATCH` already argued for.
- `a refused import says what the file is, not what the matrix is` in
  `apps/or_app/test/widget_test.dart` drives the real path: `_FakeProjectGateway` gained
  `nextImportRefusalCode`/`nextImportRefusalMessage`, the picker answers `/tmp/clip.avi`,
  and the lane asserts the summary says `not a video, audio or image this build imports`
  and never `the import matrix`.
- `a refused import names the file, not the import matrix` in
  `apps/or_app/test/project_error_message_test.dart` walks all fifteen sentences, and
  also asserts the two engine-written codes still surface the engine's own words.

Red proofs, each reverted:

```
every_media_import_refusal_has_a_sentence_in_the_app_table:
  a person would read the engine's own words for ["UNSUPPORTED_CONTAINER"];
  add them to apps/or_app/lib/project/project_error_message.dart

the_app_table_holds_no_command_code_the_enum_does_not (subtraction removed):
  these sentences answer codes no timeline or media command returns: ["MEDIA_NOT_REGULAR_FILE"]

a refused import says what the file is, not what the matrix is:
  (the sentence arm renamed) — the summary showed the engine's fragment again
```

## 48. A track that could not be added said only that

Drop a file on a timeline whose next track the engine will not hold and the only thing
the window said was:

```
The track could not be added.
```

That line is true of four different refusals, and it is actionable for none of them.

### What the command can answer

`timeline.track.add` (`crates/or_core/src/application/timeline.rs:74`
`apply_timeline_track_add`) refuses four ways, and every one already had a sentence in
`apps/or_app/lib/project/project_error_message.dart`:

| code | when |
|---|---|
| `TIMELINE_LIMIT_EXCEEDED` | the 257th track (`crates/or_core/src/timeline.rs:16` `MAX_TIMELINE_TRACKS = 256`) |
| `TIMELINE_TRACK_ID_ALREADY_EXISTS` | a track id already in the project |
| `HISTORY_STORAGE_FAILURE` | the timeline could not reserve room for the undo entry |
| `REVISION_CONFLICT` | the project moved since the dialog read it |

The generic line lived in `_ensureTimelineTrack`
(`apps/or_app/lib/shell/app_shell.dart`), the one function that adds a track on the way
to placing a clip — it exists so a media insert never answers "Add a compatible Video or
Audio track first." (`showInsertTimelineDialog`,
`apps/or_app/lib/screens/editor_timeline_panel.dart`). Before the fix its refusal branch
was:

```dart
if (!result.succeeded || view == null) {
  if (mounted) _showUnavailable('The track could not be added.');
  return null;
}
```

so a person with a full timeline, a duplicate id or a stale revision read the same four
words. The engine's own text was not shown either, which is what makes this worse than an
untranslated code: `TIMELINE_LIMIT_EXCEEDED` says "The project has reached a limit this
build sets. Remove something before adding more.", and that sentence was in the table and
unreachable from this path.

### What changed

`_ensureTimelineTrack` asks the window's one table:

```dart
_showUnavailable(
  result.errorCode.isEmpty
      ? 'The track could not be added.'
      : projectErrorMessage(
          ProjectGatewayException(result.errorCode, result.message),
        ),
);
```

The generic line survives only as the fallback for a host that answers no code at all,
and no path in this tree does — it keeps `_showUnavailable` fed with something rather
than an empty string.

### The lane

`a track a full timeline refused says why` in `apps/or_app/test/widget_test.dart` drives
the real path: one video item in the library, no tracks, and `nextTimelineFailure =
'TIMELINE_LIMIT_EXCEEDED'` on the fake, which is exactly what
`_timelineOperationFailure` shapes from a code the engine returns. Tapping the library
row asks for the track first, and the lane asserts that

- `addTimelineTrackCalls == 1` (the refusal came from the track add, not from the insert),
- `The track could not be added.` is NOT on screen,
- the table's sentence `reached a limit this build sets` IS,
- and no exception escaped.

Red proof (the previous branch restored):

```
Expected: no matching candidates
  Actual: _TextWidgetFinder:<Found 1 widget with text "The track could not be added.">
```

## 49. A failed preview tile said the same thing for four different reasons

The media library's tile is 52 by 36 pixels and it is the whole retry target. When a
preview could not be produced it drew one sentence:

```
Preview unavailable. Retry.
```

Four different reasons reach that tile, and the tile was told which one every time —
`ProjectMediaPreview.errorCode` (`apps/or_app/lib/project/project_gateway.dart:4149`,
the `errorCode` field) is set on all four paths:

| code | who sets it | what happened |
|---|---|---|
| `PREVIEW_UNAVAILABLE` | `apps/or_app/lib/shell/app_shell.dart:8776` (and `:8891` from an event) | the request threw before it answered; nothing was ever asked of the engine |
| `ARTIFACT_READ_FAILED` | `apps/or_app/lib/production/media_preview_reader.dart:53`, `apps/or_app/lib/shell/app_shell.dart:8927`/`:8944` | the artifact read threw, or the bytes came back without a PNG |
| `ARTIFACT_NOT_FOUND` | `apps/or_app/lib/production/media_preview_reader.dart:45` | the read returned nothing: no artifact was ever written |
| `INVALID_ARTIFACT_RESPONSE` | `apps/or_app/lib/shell/app_shell.dart:8702`/`:8727`/`:8745` | the answer named a different kind, or a ready artifact with no cache key |

`apps/or_app/lib/screens/editor_media_preview.dart` read `preview.state` and
`preview.bytes`, and never `preview.errorCode`. A person who pressed the tile got the
same nothing back four times, and the one case that is not worth pressing twice — the
engine answered, and it has no thumbnail to give — was indistinguishable from a read
that would work on the next attempt.

### The fix

`mediaPreviewFailureLabel` in `apps/or_app/lib/production/media_preview_kinds.dart`
(where the artifact KIND is already decided, so one file holds the rules about this
tile) answers per code, and the tile draws the answer as both the tooltip and the
semantics label — a 52-pixel icon has no room for text but a tooltip is what a person
gets on hover, and the label is what a screen reader reads.

A code this build has not learned keeps `Preview unavailable. Retry.`, which is still
true: something is missing and asking again is all that is on offer.

### Proof

`apps/or_app/test/media_preview_kinds_test.dart::a failed preview says which reason it
failed for` maps all four codes plus an unknown code and a null.

`apps/or_app/test/widget_test.dart::the whole failed preview tile is the retry target`
drove the tile before this change too — it asserted `Preview unavailable. Retry.` as the
semantics label, which is exactly why the shared sentence looked intentional. It now
asserts the `PREVIEW_UNAVAILABLE` sentence and still taps the tile corner to count a
second request.

Proven red by restoring the fixed line in the tile:

```
    final failure = 'Preview unavailable. Retry.';
→ Expected: exactly one matching candidate
  Actual: _ElementPredicateWidgetFinder:<Found 0 widgets with a semantics label
  named "The preview request failed, so nothing came back. Retry to ask again.">
```

## 50. The inspector kept the audio numbers of the revision it could not read

`scripts/ui_scenarios/video-clip-audio.json` set `Reduce noise (dB)` to 12, pressed
`Ctrl/⌘ Z`, and asserted the field was back to `0`. It failed like this on two
consecutive runs, then passed on five:

```
step 33 (expect_value) wrong_value: {'key': 'inspector-audio-noise_reduction_db'}
  - expected "0" but the field holds "12"
```

The field was not stale because the undo did not happen — the project's own settings
read `0`. It was stale because the panel never re-read them.

### The mechanism

`apps/or_app/lib/screens/editor_shell_preview_screen.dart` resolves the clip the panel
is about from `widget.timelineClipPages`, and `_selectedInspectorClip` returns **null**
for any page whose `projectRevision` is not the project's own. A `project_changed`
event lands the new project revision in the shell (`apps/or_app/lib/shell/app_shell.dart:4114`
→ `_refreshProjectState`) *before* the clip page for that revision has been fetched, so
for a frame or two the shell holds revision 5 while the clip page still says 4, and

- `clip: _selectedInspectorClip` is null,
- `_showsClipAudio` (`apps/or_app/lib/screens/editor_inspector_panel.dart:1279`) is
  therefore false, because it needs `clip?.contentKind == media`,
- `_loadSettings` refreshes the VISUAL fields and skips the audio read entirely.

Then the clip page catches up, the clip resolves, and the audio rows are drawn again
from `_audioFields` — the controllers still holding the pre-undo text. Nothing re-read
them, because `didUpdateWidget` only reloads on a change of project id, instance id,
revision, track id, clip id, or which kind of track is selected. The clip arriving is
none of those.

Instrumented with temporary `debugPrint` lines in `_loadSettings`, `_writeAudioSettings`
and `didUpdateWidget` and read out of `apps/or_app/build/ui-harness/run.log`, the two
shapes are visible:

```
# failing run             # passing run
load gen=6 rev=5 clip=<id> audio=false     load gen=6 rev=5 clip=<id> audio=true
visual returned gen=6 rev=5 …              visual returned gen=6 rev=5 …
load gen=7 rev=6 clip=<id> audio=false     load gen=7 rev=6 clip=<id> audio=true
                                           read audio gen=7 noise=0
```

### The fix

`didUpdateWidget` now also reloads when the resolved clip itself changes
(`oldWidget.clip?.clipId` / `contentKind`), so the moment the clip page catches up the
panel re-reads the settings it is about to draw. The comment in the file records the
measurement, because the condition looks redundant next to `clipId` until you know the
two arrive in different frames.

### Proof

`apps/or_app/test/editor_inspector_clip_resolution_test.dart::a clip that resolves after
its page only draws fresh audio` mounts the panel with revision 5 and no clip, then
remounts it with the clip and the SAME revision, and asserts the audio settings were
read once and the field holds the re-read `0` rather than the `12` it was left with.

Proven red by dropping the two conditions (so the panel matches the shape it had):

```
    oldWidget.clip?.clipId != widget.clip?.clipId || …
→ Expected: <1>
  Actual: <0>
  the resolved clip is read once
```

### What else it says

The journey itself was right to demand this: an undo that leaves a control showing the
value it undid is the kind of thing a person reports as "undo did not work". Two runs of
`video-clip-audio` pass after the fix, three consecutive runs pass, and the whole Dart
suite is green at 1 178 lanes.

## 51. Two doc paragraphs sat on the wrong doors, in the shape the guard cannot see

`scripts/check-dart-doc-comments.py` (section 30) catches a block with no `///` blank line
whose lines read as two summaries. It cannot catch a block that ALREADY had a paragraph
break with a stray paragraph merged in above it — so those were found by reading, and two
were on the same file, one of them twice.

`apps/or_app/lib/shell/app_shell.dart`, in the run of eighteen sequence doors:

| the paragraph | where it sat | whose it is |
|---|---|---|
| "Takes a clip out of a held sequence, answering whether it landed." | above `_askForTitleText` | `_removeSequenceClip`, which had none |
| "Puts a title INSIDE a sequence, through the scoped verb. …" | above `_editSequenceMarker` | `_insertSequenceTitle`, which had none |

Both are the shape an insertion by anchoring produces: the new member's own block landed
between an existing summary and its declaration, so the summary attached to the new
member and the member it described was left bare. `_insertSequenceTitle` and
`_removeSequenceClip` read as undocumented while two neighbouring doors each wore a
stranger's sentence.

### The fix

Each paragraph moved above its own declaration, and the guard's header now records the
shape it cannot see — with the two sites named — so the next reader knows the script
narrows the search rather than closing it. The concatenation rule is unchanged: a
capitalised line after a full stop inside a block that has a `///` blank line is the
tree's house style, and tightening it there reported dozens of correct comments (measured:
the per-pair version flagged `apps/or_app/lib/production/local_tts_service.dart:373` and
ten others).

### Proof

`python3 scripts/check-dart-doc-comments.py` → `every doc comment in 162 Dart file(s) is
attached to its declaration`; `python3 -m unittest scripts.test_check_dart_doc_comments`
→ 12 cases OK, including the false-positive case that keeps the rule keyed on a
capitalised line. `flutter analyze --no-pub` clean.

## 52. Every scoped edit inside a sequence answered `true` or `false`

A sequence's timeline is edited by its own verbs, and the window reaches them through
eighteen callbacks on `apps/or_app/lib/screens/editor_shell_preview_screen.dart`. Every one
of them was typed `Future<bool> Function(...)`, and every shell side answered
`return result.succeeded;` — with `catch (_) { return false; }` around it.

### The mechanism

`ProjectActionResult` carries `errorCode` and `message`; the message is the engine's own
text by construction (`action_operation_error` copies `error.to_string()`, and `action_error`
copies `ProjectBridgeError.message`). Answering `result.succeeded` throws both away at the
seam, so the panel — which only ever sees a `bool` — prints one fixed line per button:

| door | what it printed for every refusal |
|---|---|
| `_addTrackInsideOpenSequence` | `That track could not be added to the sequence.` |
| `_addTitleInsideOpenSequence` / `_addCaptionInsideOpenSequenceTrack` | `A text track could not be added to the sequence.` / `A caption track could not be added to the sequence.` |
| `_askForSequenceTitle` / `_addCaptionInsideOpenSequence` | `That title could not be added to the sequence.` / `That caption could not be added to the sequence.` |
| `_editSequenceMarker` | `That marker could not be changed inside the sequence.` |
| `_editOpenSequenceOutput` | `That sequence output could not be set.` |
| `_moveTrackInsideOpenSequence` / `_removeTrackInsideOpenSequence` / `_setTrackStateInsideOpenSequence` | `That track could not be moved/removed/changed inside the sequence.` |
| `_splitClipInsideOpenSequence` / `_rippleDeleteClipInsideOpenSequence` | `That clip could not be split/removed inside the sequence.` |
| `_removeClipInsideOpenSequence` / `_moveClipInsideOpenSequence` / `_trimClipInsideOpenSequence` | `That clip could not be taken out of/moved/trimmed inside the sequence.` |
| `_editClipsInsideOpenSequence` (slip, roll, slide, multi-move, words) | `That clip could not be slipped/rolled/slid …`, `Those clips could not be moved …`, `Those words could not be changed …` |

Every reason the engine had already worded was therefore unreachable from the drill-in —
`TIMELINE_TRACK_ID_ALREADY_EXISTS` ("The project already has a track with that ID. Try the
edit again."), `TIMELINE_TRACK_NOT_FOUND`, `TIMELINE_CLIP_NOT_FOUND`,
`TIMELINE_SEQUENCE_NOT_FOUND`, `REVISION_CONFLICT` ("The project changed while this action
was open"), and `TIMELINE_LIMIT_EXCEEDED` on the 257th track. The same class as the track
added on the way to placing a clip (§48), fifteen doors over.

Measured from the CLI, which walks the identical core commands:
`or timeline in-sequence --do timeline.track.remove --arguments '{"track_id":...}'` and
`--do timeline.track.move …` both answer `TIMELINE_TRACK_NOT_FOUND`, and
`--do timeline.clip.split` with a plausible payload answers `INVALID_ARGUMENTS` naming the
26 allowed ids — so the reasons existed and travelled as far as the bridge.

### The fix

Sixteen callbacks and eighteen shell helpers became `Future<String?>`: `null` is success and
a `String` is the refusal, the convention `onRemoveSequence` already used. Each shell helper
answers
`projectErrorMessage(ProjectGatewayException(result.errorCode, result.message))` and its
`catch` answers `failureSentence(error)`; a missing session answers
`'There is no open project.'` instead of a silent `false`. The panel prints the sentence it
was handed, and `_editClipsInsideOpenSequence` lost its per-call-site `failure` argument
altogether — one body, one sentence from the engine.

### Proof

Lane `a track the sequence refused says what the engine said`
(`apps/or_app/test/widget_test.dart`): a `timeline.track.add` inside a held sequence refused
with `TIMELINE_TRACK_ID_ALREADY_EXISTS` must show the table's sentence and must not show the
old generic line. **Proven red** by answering the old line from the shell:

```
Expected: exactly one matching candidate
  Actual: _TextContainingWidgetFinder:<Found 0 widgets with text containing already has a track with
the engine names the reason, so the panel must print it
```

### What is still generic, deliberately

Three panel sentences survive because they are not engine refusals at all: "Scrub to the
point where the clip should be cut, then split again." (a missing playhead),
"That clip does not name a sequence this window can read." (a clip with no `sequenceId`),
and "Unlock the video track first." / "Add an unlocked video track first." (state the window
itself reads). None of them can be answered by a code.

## 53. The guard that holds the bridge's errors said eleven call sites were clean

`apps/or_app/test/bridge_error_guard_test.dart` reads both sides from source: which Rust
functions answer `Result<_, ProjectBridgeError>`, and whether the gateway method that calls
one converts it. It cut every Rust file at its FIRST `#[cfg(test)]`.

### The mechanism

`crates/or_app_bridge/src/api/project.rs` mentions that attribute at line 3 577 — inside a
DOC COMMENT:

```
/// `#[cfg(test)]` because the PRODUCT never asks this question: it always knows the
```

`String.indexOf` does not know the difference between an attribute and prose about one, so
eleven thousand lines of that file were invisible to the guard, including
`list_compositions`, `composition_dependencies`, `set_composition_auto_refresh`,
`composition_fingerprint`, `refresh_composition`, `sequence_timeline` and `project_shaders`.
The Dart side then reported those methods clean while they let the error through
unconverted — and an unconverted `rust.ProjectBridgeError` has no `toString`, so a surface
showing the caught object reads `Instance of 'ProjectBridgeError'`.

Eleven sites, measured by running the same scan with a brace-matched reader:

```
LEAK compositionDependencies calls compositionDependencies
LEAK listCompositions calls listCompositions
LEAK setCompositionAutoRefresh calls setCompositionAutoRefresh
LEAK compositionFingerprint calls compositionFingerprint
LEAK renderComposition calls summary
LEAK compositionRenderStatus calls summary
LEAK cancelCompositionRender calls summary
LEAK refreshComposition calls refreshComposition
LEAK listProjectSequences calls projectSequences
LEAK sequenceTimeline calls sequenceTimeline
LEAK listShaders calls projectShaders
```

Three of them are reached on the panel a person opens while a render is stale, so the worst
one is not rare: `renderComposition` calls `summary()` to learn the identity a job is
submitted under, and a refused `summary` reached the panel as a Dart type name in the
render row.

### The fix

- `_withoutTests` in `apps/or_app/test/bridge_error_guard_test.dart` now brace-matches and
  removes ONLY an attribute followed by a `mod` declaration — honouring `pub `,
  `pub(super) ` and `pub(crate) ` — and leaves a `#[cfg(test)] fn` alone, because a `pub`
  body that calls a test-only accessor is still a body to read. Comments and both kinds of
  string literal are skipped while matching braces, so a `}` inside one cannot end a module
  early. Same rule, same reason, as `without_test_modules` in
  `crates/or_app_bridge/tests/refusal_sentences.rs` (§29).
- Eleven call sites wrapped in `_converted`: the seven composition methods,
  `listProjectSequences`, `sequenceTimeline`, `listShaders` (which calls through
  `RustProjectGateway._converted`, because `_RustProjectSession` has no helper of its own),
  and the three `_readModel(await _host(session).summary())` bodies that render and cancel a
  composition.

### Proof

The guard's own premise now fails loudly in both directions:

| reader | `listCompositions` left un-converted |
|---|---|
| the old `indexOf` cut | `All tests passed!` — the defect this section is about |
| the brace-matched reader | `these gateway methods can raise a bridge error a surface cannot read: listCompositions calls listCompositions` |

`flutter test --no-pub --concurrency=8` → 1 179 lanes pass; `flutter analyze --no-pub`
clean.

## 54. A refused motion render printed the wire code the bridge sent

`crates/or_app_bridge/src/api/motion.rs` forwards four refusals from the rasteriser, the
parser and the encoder as `failure(error.code(), error.code().to_owned(), …)` — the code is
also the message:

```
88:        Err(error) => return failure(error.code(), error.code().to_owned(), &output),
147:        Err(error) => return failure(error.code(), error.code().to_owned(), &output),
200:        Err(error) => return failure(error.code(), error.code().to_owned(), output_path),
405:        Err(error) => return failure(error.code(), error.code().to_owned(), output),
```

The materialise dialog was fixed for this in §4 (it reads `projectErrorMessage` and its own
comment names the exact symptom: "this line used to read `MOTION_INVALID_SCENE:
MOTION_INVALID_SCENE`"). Two other surfaces were not:

- `apps/or_app/lib/motion/motion_library_panel.dart` `_insert` and `_renderAgain` printed
  `view.message` — so a scene saved by a newer build answered `MOTION_UNSUPPORTED_SCHEMA_VERSION`
  where the table has "That scene was written by a newer build than this one. Open it in the
  build that wrote it, or render it there."
- `apps/or_app/lib/screens/editor_shell_preview_screen.dart` `_insertMotionAsset` did the
  same for a card dragged onto the timeline.

Both now call one helper, `motionRenderFailure(code, message, fallback:)` in
`apps/or_app/lib/motion/motion_render_failure.dart`, which asks `projectErrorMessage` when a
code arrived and keeps the message as-is when the table does not know it (the encoder's own
"the encoder could not finish the file: …" relies on that), falling back to the controller's
error only when nothing came back at all.

### Proof

`apps/or_app/test/motion_library_test.dart::a refused render says why in words, not in a wire
code` drives the panel with a fake whose `materializeScene`/`materializeAsset` answer
`succeeded: false, code: 'MOTION_INVALID_JSON', message: 'MOTION_INVALID_JSON'` — the shape
the bridge actually sends — and asserts the notice holds "not JSON this build understands"
and not the code. Restoring
`final message = view?.message ?? '';` fails it. `apps/or_app/test/motion_render_failure_test.dart`
holds the other two halves of the contract: a code the table does not know keeps its own
words, and a refusal that never reached the bridge uses the fallback.

## 55. Making a sequence answered one guess for three refusals

`or_core`'s `timeline.sequences.create` refuses three ways, each with its own code and
sentence (`crates/or_core/src/application/timeline.rs:2267-2280`):

| code | the engine's line | the window's sentence |
|---|---|---|
| `TIMELINE_SEQUENCE_NAME_INVALID` | "a sequence needs a name of 1 to 200 bytes" | "A sequence needs a name of 1 to 200 letters or digits." |
| `TIMELINE_SEQUENCE_ID_ALREADY_EXISTS` | "a sequence with that id is already held by this project" | "A sequence with that id is already in this project." |
| `TIMELINE_SEQUENCE_LIMIT_EXCEEDED` | "this project already holds as many sequences as it can" | "This project already holds as many sequences as it can. Remove one you no longer use before adding another." |

The picker that offers to MAKE a shot out of an empty project called
`onCreateProjectSequence`, which answered `List<ProjectSequenceSummary>?` — a list, or
null for every failure — and the screen replied with one guess:

```
'That sequence could not be made. The name may be in use, or the project may have reached its sequence limit.'
```

Two refusals were guessed at, the third (a name that is blank or longer than 200 bytes) was
not mentioned, and the refusal itself was reported by
`_runProjectActionAtSnapshot` as a snackbar BEHIND the dialog the person was still looking
at, so on the surface in front of them nothing appeared at all.

### The fix

`_createProjectSequence` answers `(List<ProjectSequenceSummary>?, String?)` — the list it
made, or the sentence the engine refused it with — and passes `onFailure:` so the shared
runner does not report the same failure a second time behind the dialog. The screen prints
`refusal ?? 'That sequence could not be made.'`; the guess is gone. The callback type is
`Future<(List<ProjectSequenceSummary>?, String?)?>`: a null ANSWER still means "this host
wired no handler", which is a different statement from "the engine said no", and only the
latter has words.

### Proof

`apps/or_app/test/widget_test.dart::a sequence the project refused says which refusal it was`
gives the fake `createSequenceFailure = 'TIMELINE_SEQUENCE_LIMIT_EXCEEDED'`, drives the
picker's empty state, and asserts the sentence about the sequence limit is on screen while
the old guess ("The name may be in use") is not. Restoring the guess fails with
`Expected: exactly one matching candidate / Actual: _TextContainingWidgetFinder:<Found 0
widgets with text containing holds as many sequences as it can>`.

`flutter test --no-pub --concurrency=8` → 1 184 lanes pass.

## 56. Three doors said nothing at all while another action was running

The shell holds one flag, `_busy` (`apps/or_app/lib/shell/app_shell.dart:772`), and
nineteen entry points consult it. Sixteen of them answer with a sentence:

```
Another project action is still running. Wait for it to finish, then try again.
```

`_addTextPresetFromLibrary` (`:3542`), `_addSoundEffectFromLibrary` (`:3582`),
`_addCatalogueAsset` (`:3608`), `_runProjectActionAtSnapshot` (`:4148`) and
`_importMediaSources` (`:7881`, which says "…then import again.") — and the comment
above `_runProjectActionAtSnapshot`'s guard records why: "A silent no-op here read as a
broken button: the owner clicked Import or Add track, nothing moved, and no message
said why."

Three did not:

| function | line | what a press during a save did |
|---|---|---|
| `_createProject` | `apps/or_app/lib/shell/app_shell.dart:2741` | `return` — no dialog, no message |
| `_openProjectLocation` | `apps/or_app/lib/shell/app_shell.dart:3701` | `return` — no picker, no message |
| `_closeProject` | `apps/or_app/lib/shell/app_shell.dart:9096` | `return` — the project stayed open, silently |

These are the three a person presses first, and each is reachable while `_busy` is
set: the top bar disables `workspace-close` while busy
(`apps/or_app/lib/shell/app_shell.dart:1553`, `editor && !_busy ? _closeProject : null`)
but the Projects screen's own Close (`apps/or_app/lib/screens/projects_screen.dart:88`
→ `apps/or_app/lib/project/active_project_card.dart:76`, key `active-project-close`)
is drawn unconditionally, and ⌘N/⌘O are shell-wide shortcuts that stay bound.

### The same silence, ten more times, for a different reason

The three doors are reachable because a caller draws their control unconditionally.
Ten more guards are the mirror image: their control IS drawn, because the caller has no
`_busy` to pass down, and the guard is the only thing between a press and silence.

| surface | control that stays drawn |
|---|---|
| `_removeMedia` (`:8109`) | the media library's remove, drawn from `onRemoveMedia` |
| `_relinkMedia` / `_relinkMissingMedia` (`:8203`, `:8152`) | relink, and the "Relink N missing" row |
| `_cleanUpMediaAudio` (`:8023`) | "Reduce noise", drawn whenever the item has audio |
| `_importTimelineCaptions` / `_exportTimelineCaptions` (`:4774`, `:5612`) | the timeline `+` menu's caption rows (`PopupMenuButton.enabled: !widget.busy` — the MENU is gated, the handlers were not) |
| `_generateCaptions` (`:4826`) | the library row's "Generate captions" |
| `_manageSpeechModel` (`:5402`) | Settings and the resource panel (`onManageSpeechModels`) |
| `_adjustClipVolume` (`:7285`) | the timeline's `timeline-selection-volume` button (`onPressed: widget.busy ? null : …` — but the shell re-checked and returned) |
| `_ensureTimelineTrack` (`:4726`) | the insert dialog's "Add a track first" path |
| `_addMaterializedIllustration` (`:2507`) | the motion dialog's "Add to timeline", which stays open on `false` and said nothing |

And the sentence itself had drifted: the media importer said "…then **import** again."
because the line was retyped at each of the sixteen sites that did answer.

### The fix

One helper, `_refuseWhileRunning()`, and one constant it holds —
`busySentence` (`apps/or_app/lib/shell/app_shell.dart:3757`) — called from all
nineteen guards. The importer's "then import again" spelling is gone with it. Nothing
else changed: the guards still refuse to stack commands.

### Proof

`apps/or_app/test/widget_test.dart::closing a project mid-action says why nothing
happened` holds a save open with `gateway.nextSaveCompleter`, opens Projects, taps
`active-project-close`, and asserts the sentence is on screen and `gateway.closeCalls`
is still 0.

`apps/or_app/test/widget_test.dart::New Project says why it did nothing while an
action runs` and `…::Open Project says why it did nothing while an action runs` are one
lane per door (`New Project`, `Open Project`) for the same reason
§3's three picker lanes are separate: a shared lane would pass on the other door's
message. Each asserts the sentence, that no dialog opened
(`new-project-name` finds nothing) and that no picker was raised
(`picker.openCalls == 0`).

Restoring any one guard to `if (_busy) return;` fails only its own lane:

| guard restored | lane that fails |
|---|---|
| `_createProject` | `New Project says why it did nothing while an action runs` |
| `_openProjectLocation` | `Open Project says why it did nothing while an action runs` |
| `_closeProject` | `closing a project mid-action says why nothing happened` |

Each fails with `Expected: exactly one matching candidate / Actual:
_TextWidgetFinder:<Found 0 widgets with text "Another project action is still
running.` — no other lane moves, which is what says the three were independent.

Pressing thirteen more doors would take thirteen more lanes and still prove nothing
about the fourteenth, so the rest is held by source scan:
`apps/or_app/test/busy_guard_test.dart::every guard that refuses while an action runs
says why` reads `lib/shell/app_shell.dart`, walks each `_busy` guard's own block by
INDENTATION, and fails on one that answers neither `_refuseWhileRunning(`,
`_showUnavailable(`, a returned sentence, nor the one deliberate
`REVISION_CONFLICT` (the snap resolver, which throws rather than refuses).

Getting that reader right took two attempts, both recorded because both would have
shipped: a fixed twelve-line window found `_showUnavailable(` further down the function
for a guard whose own block was empty, so a silent `return` inside a guard was
invisible; and the first version only looked at `if (_busy) {` blocks, so the one-line
form `if (… || _busy) return;` — which is exactly how ten of the thirteen were written —
was not a candidate at all. Proven red by restoring `_relinkMedia`'s one-line guard:
`Actual: [ 'lib/shell/app_shell.dart:8205: if (session == null || _activeProject == null
|| _busy) return;' ]`. A second lane,
`the sentence the guards answer with is one sentence`, reads every
"Another project action is still running…" spelling out of the source and fails when one
of them does not end in "then try again." — that is what the importer's variant was.

`flutter test --no-pub --concurrency=8` → 1 190 lanes pass (1 184 before this increment).

## 57. Two viewer refusals the table knew and the viewer did not ask about

`apps/or_app/lib/screens/editor_viewer_panel.dart` lost its exceptions through one
private switch:

```dart
String _errorMessage(Object error) => switch (error) {
  ProjectGatewayException(:final message) => message,
  _ => error.toString(),
};
```

Two of the controls that reach it WRITE a project setting, and both refusals arrive
with a code the app table already words:

| control | code | the engine's line | the table's sentence |
|---|---|---|---|
| `_setCanvas` (`:615`, the `preview-canvas` menu) | `INVALID_SEQUENCE_CANVAS` (`crates/or_app_bridge/src/api/project.rs:1804`, `:1813`) | "choose an even canvas size between 16 and 7680 within a 4:1 ratio" | "That canvas cannot be used: both sides are needed, each even, between 16 and 7680 pixels, and no side more than four times the other." |
| `_setFrameRate` (`:685`) | `INVALID_SEQUENCE_FRAME_RATE` (`crates/or_app_bridge/src/api/project.rs:1768`) | a `RationalRate` parse line | "That frame rate cannot be used. Pick one from the list, or type a whole-number rate like 30000/1001." |

So a canvas the engine refused showed the engine's fragment in the
`preview-error` banner, one line above the picker that produced it.

### The fix

`_errorMessage` answers `failureSentence(error)`
(`apps/or_app/lib/project/project_error_message.dart`), the same translator the shell,
the inspector, the export dialog and the composition panel use: a
`ProjectGatewayException` and a `rust.ProjectBridgeError` both ask the table, and
anything else keeps its own `toString` (a `FormatException` from a typed rate still
reads as itself). The doc comment records both codes and why.

### Proof

`apps/or_app/test/widget_test.dart::a refused canvas says why in words, not in engine
prose` gives the fake `canvasAnswer = ProjectActionResult(succeeded: false,
errorCode: 'INVALID_SEQUENCE_CANVAS', message: 'choose an even canvas size between 16
and 7680 within a 4:1 ratio')` — the exact shape `set_timeline_sequence_canvas`
answers — opens the canvas menu, picks the portrait preset, and asserts the banner
holds "both sides are needed" and NOT "4:1 ratio".

Restoring the old switch fails with
`Actual: 'choose an even canvas size between 16 and 7680 within a 4:1 ratio'` — the
engine's own text where a sentence belongs.

`flutter test --no-pub --concurrency=8` → 1 188 lanes pass (1 187 before).

## 58. The node lane asked one door whether another door would work

`crates/or_cli/tests/commands.rs::the_json_flag_stops_being_ours_at_the_separator`
is the one lane in that file that needs a REAL companion, because `or tools run`
only runs a catalog tool and `node` is the only one with a generic command line.
It already declared that need, after a macOS gate once failed it with an empty
stdout — but it asked the wrong door:

```rust
let probe = spawn(&["tools", "check", "node", "--json"]);
```

`or tools check` answers from the catalog's own probe; the lane then shells out to
`or tools run node -- …`, which needs the binary on the PATH of the process it
starts. On the macOS gate those two disagree. Measured on that host, inside
`~/or-verify`:

| command | answer |
|---|---|
| `./target/debug/or tools check node --json` | `{"state": "ready", "executable": "node", "version": "24.19.0", "detail": "Node.js answered."}` |
| `env PATH=/usr/bin:/bin:/usr/sbin:/sbin ./target/debug/or tools run node -- -e "console.log(1)"` | `Node.js is not ready: node: No such file or directory (os error 2)`, exit 2 |

The gate prepends the rust toolchain and the FFmpeg shims to a PATH that has no
`/opt/homebrew/bin`, which is where Homebrew's node lives. So the gate failed
`rust` with

```
thread 'the_json_flag_stops_being_ours_at_the_separator' panicked at crates/or_cli/tests/commands.rs:2208:5:
the tool must receive its own argument, got:
 /
```

— an assertion about `--json` boundaries, failing because a program was missing.
Re-running the same lane by hand with `bash -lc` and `PATH="$HOME/.local/ffmpeg8:$PATH"`
answered `1 passed; 71 filtered out`.

The fix is one probe, through the door the lane is about to use:

```rust
let probe = spawn(&["tools", "run", "node", "--", &script, "--probe"]);
if !String::from_utf8_lossy(&probe.stdout).contains("--probe") {
    let reason = String::from_utf8_lossy(&probe.stderr);
    println!(
        "the_json_flag_stops_being_ours_at_the_separator: `or tools run node` cannot \
         start a script here: {}",
        reason.trim()
    );
    let _ = std::fs::remove_file(&script);
    return;
}
```

It costs one extra process on a host that has node and prints the runner's own
sentence on a host that does not — `Node.js is not ready: node: No such file or
directory (os error 2)` — instead of a boundary assertion. The old `missing_node()`
check stays: it is cheaper and it names the state.

This is the same class as §4's `partial` verdict and §14's declared companion state:
a lane that needs the machine must say so, and must ask the thing it will actually
run. It is the second time this session that a check asked a different door than the
one under test (§53 is the first: the bridge guard cut its input at a doc comment).

    cargo fmt --all
    cargo test -p or_cli --test commands the_json_flag_stops_being_ours_at_the_separator
    # → 1 passed; 71 filtered out
    # and with the binary unreachable, PATH=/tmp/emptydir:
    # → the_json_flag_stops_being_ours_at_the_separator: no usable node on this host:
    #   node: No such file or directory (os error 2) … 1 passed

## 59. The project-open number was measuring the harness

`scripts/ui_scenarios/interaction-latency.json` reported `project-open-from-recents`
at **p50 1 606–1 691 ms** across four runs on 2026-12-05/06, and the same block had
been recorded at 1 449.79 ms on the M5 in 2026-11-14
(`docs/reference/quality.md:409`). Both read like a slow open. They were not.

`measure` times the wall clock of the steps inside it (`_measure`,
`apps/or_app/integration_test/or_ui_scenario_test.dart:1098`), and `_settle()`
inside a measured step is 20 × (pump 16 ms + `runAsync` 8 ms) — about **340 ms** of
harness budget per action. Every other measured block in the file turns that off
(`"settle": false`) except this one:

```json
{ "op": "tap", "selector": { "key_regex": "^recent-project-" }, "allow_multiple": true }
```

The block was also written to measure an action that no longer happens: the tap
opens a project, and `wait` for `No timeline tracks` then returns in **0.4–1.2 ms**
because the empty timeline is already drawn. Splitting the block, on this host:

| step | p50 |
|---|---|
| the tap alone, settling (the shipped form) | 1 606–1 691 ms |
| the tap alone, `settle: false` | 6.96–10.46 ms |
| `wait` for `No timeline tracks` on its own | 0.40–0.85 ms |
| the two together, `settle: false` | **151.8–162.0 ms** |

The last row is the number the block was always trying to record: a project opens
from the recents list, and its first frame is on screen, in about 160 ms on this
host. The 1.4–1.7 s rows were the harness waiting on itself.

**Four scenarios had the shape**, so the rule is held by a check rather than by
memory: `apps/or_app/test`-style source scanning would not do here — the rule is
about a JSON file, so the test is hermetic Python.
`scripts/test_or_ui.py::test_no_measured_block_times_its_own_settle` walks every
`measure` block in every shipped scenario and fails an action inside one that does
not carry `"settle": false`. Red: removing it from `export-encode` reports
`a measured step that settles times the harness, not the app; add "settle": false:
['export-encode.json: export-end-to-end tap settles']`.

Fixed files: `scripts/ui_scenarios/interaction-latency.json` (the recents tap),
`export-encode.json`, `export-long.json` and `performance-receipt.json` (the
`export-project` and `Continue` taps in `export-end-to-end`). Measured after:

| scenario | before | after |
|---|---|---|
| `interaction-latency` `project-open-from-recents` | p50 1 606–1 691 ms | **p50 151.8–162.0 ms** |
| `interaction-latency` `screen-switch-projects-and-home` | p50 133 ms | p50 120 ms (unchanged within noise) |
| `interaction-latency` `preview-frame-step-forward-and-back` | p50 6.8 ms | p50 6.6 ms (unchanged) |
| `export-encode` `export-end-to-end` | p50 3 179 ms | p50 **760 ms** |

The export row is the same defect on a path where it matters more: a three-second
export was reported at 3.2 s because two taps inside it each paid 340 ms, and the
`Continue` tap paid it twice over (settle plus the dialog's own animation).

`apps/or_app/build/ui-harness/run.log` also carries the shell's own timings — a
temporary `debugPrint` showed `openProject=4ms summary=1ms fetches=71ms
startProject=78ms` for one open, which is what told us the remaining wall clock was
not in the gateway.

## 60. The edit KEYS said nothing on a locked track

Every verb whose strip button is drawn disabled on a locked track is also bound to a
key, and a key has no disabled state. The key reached a panel method whose first act
was a guard that returned in silence:

| press | panel method | guard |
|---|---|---|
| `⌫` / `Backspace` | `confirmDeleteSelectedClip` (`apps/or_app/lib/screens/editor_timeline_panel.dart:2054`) | `track.state.locked` → `return` |
| `S` / `⌘B` | `splitSelectedClipAtPlayhead` (`:2088`) | same |
| `⇧⌫` | `rippleDeleteSelectedClip` (`:2110`) | same |
| `⌘D` | `duplicateSelectedClip` (`:1851`) | same |
| `⌘V` (paste) | `pasteClipboardClip` (`:1789`) | same |

The panel already had the sentence it needed —
`_showLockedTrackNotice()` (`:2405`, "This track is locked. Unlock it to edit its
clips.") — and used it from exactly one place, the right-click menu (`:2229`). So a
right-click on a locked track explained itself while the keyboard said nothing: the
same refusal, two different answers, decided by which hand the owner used.

Measured first, with a probe lane mounting a project whose only track is locked and
pressing the keys: `deleteCalls=0` and `splitCalls=0` with the only lock text on
screen being the inspector's own "Unlock the selected track to edit clip settings."
— i.e. nothing the timeline said.

Two defects, not one:

1. The five guards above. Each now raises the notice instead of returning.
2. `_deleteSelectedClips` (`:1907`) — the multi-clip path — skipped a locked clip
   with `continue` and then cleared the selection, so a set deleted across a locked
   track lost the locked clips from the selection, deleted nothing, and cleared the
   strip as if the clips had gone. It now remembers that it skipped one and says so
   once, after the clips it could delete.

What was NOT changed: the strip buttons stay `enabled: false` on a locked track
(`_timelineViewControls`, `canDelete`/`canSplit`/`canDuplicate` all require
`!selectedTrack.state.locked`). A disabled button is the honest answer for a
pointer, and the notice is the honest answer for a key.

Proven by `apps/or_app/test/widget_test.dart::an edit key on a locked track says why
nothing happened`, which presses all four keys and then shift-selects a second clip
and deletes the set. Restoring the original file makes it fail at the first press:
`Expected: at least one matching candidate / Actual: _TextWidgetFinder:<Found 0
widgets with text "This track is locked. Unlock it to edit its clips.">`.

## 61. Six glyph-only tap targets announced nothing

§39 named the one `IconButton` in a hundred with no name. The same defect exists
without an `IconButton`, and the lane that was written for §39 could not see it: an
`InkWell` or `InkResponse` whose whole child is a glyph announces an empty label and
an empty tooltip exactly as a bare `IconButton` does.

Measured the same way — two shapes mounted side by side under `ensureSemantics()`:

| shape | `label` | `tooltip` |
|---|---|---|
| `InkResponse(onTap: …, child: Icon(Icons.star))` | `[]` | `[]` |
| the same under `Semantics(label: 'Star this look')` | `[Star this look]` | `[]` |

Six sites, each a control a person hits repeatedly:

| file:line | control | what it drew |
|---|---|---|
| `apps/or_app/lib/motion/motion_library_panel.dart:633` | message dismiss | a bare `Icons.close` |
| `apps/or_app/lib/motion/motion_library_panel.dart:684` | per-asset select | `check_box_outline_blank` / `check_box_outlined` |
| `apps/or_app/lib/motion/motion_scene_editor.dart:1271` | layer-outline swatch | a colour box, or `Icons.block` for "no outline" |
| `apps/or_app/lib/motion/motion_scene_editor.dart:1446` | layer checkbox | the same box pair as above |
| `apps/or_app/lib/screens/editor_inspector_panel.dart:949` | saved-transition eye | `visibility` / `visibility_off` |
| `apps/or_app/lib/screens/transition_preview.dart:304` | replay | `Icons.replay` |

The bin beside that eye was already named (§2) — so within one row of the inspector
one icon explained itself and the one beside it did not.

Named with `Tooltip(message: …)` where the control is a verb whose name is short
("Dismiss the message", "Preview this transition" / "Stop previewing this
transition"), and with `Semantics(label: …, selected: …)` where the control's STATE
is half its meaning (the two checkboxes, the outline swatch, the replay button).

Deliberately NOT named: the drag handles in `apps/or_app/lib/screens/
viewer_transform_overlay.dart` and `apps/or_app/lib/screens/viewer_mask_overlay.dart`
(`GestureDetector` with `onPanStart`/`onUpdate`/`onEnd` and no `onTap`). They have no
keyboard or screen-reader operation to announce, so a label would announce a control
nobody can operate.

The check is a second test in `apps/or_app/test/icon_button_name_test.dart`, and its
first draft could not work: `greaterThan(30)` on the candidate count failed with
`Actual: <7>` — the real number is small because most `InkWell`s draw words next to
their glyph — so the floor is `greaterThan(5)` and the reader's honesty is proven by
removing one label:
`Actual: ['lib/screens/transition_preview.dart:305']`.

## 62. The compact dock's Levels and Scopes buttons opened a placeholder

The desktop rail beside the viewer draws two panels that read state the screen already
holds: **Levels** is `CompositionPanel` over `MeterPanel`
(`apps/or_app/lib/screens/editor_shell_preview_screen.dart`, the `selectedTool == 'Levels'`
branch of `_EditorToolPanel._toolBody`) and **Scopes** is `ScopesPanel`. On a phone-sized
window the same two tools are buttons on `_MobileToolDock`, and tapping either opened a
sheet reading **"Unavailable in this Developer Preview"**.

The sheet's branch list was the whole defect: `_showMobileToolSheet` handled `Inspector`
(and the drill-in), `Assistant`, and `(Media | Text | Audio | Motion) && isProjectWorkspace`,
then fell to `return _UnavailableToolSheet(tool: tool);`. `Levels` and `Scopes` matched
nothing, so the two tools a narrow window needs MOST — a meter and a scope are what you
watch while a fader moves, and the compact layout has no room to show them beside the
picture — were the two it refused.

Measured before the fix, with a throwaway scenario at 320x440 (deleted afterwards): tapping
`mobile-editor-tool-levels` and `mobile-editor-tool-scopes` both answered
`RESULT: OR_UI=PASS` — nothing asserts the content of a sheet — while the semantics tree
held `label: "Levels"` then `label: "Unavailable in this Developer Preview"`, and the same
for `"Scopes"`. No lane and no shipped journey covered it: `compact-editor-journey.json`
taps only `mobile-editor-tool-media`.

### What changed

- The branch condition names all six tools that have a panel, and the sheet's
  `_EditorToolPanel` now passes what the desktop mount passes: `compositions`,
  `onReloadCompositions`, `onOpenCompositionClip`, `onLoadCompositionDependencies`,
  `onRenderComposition`, `onCompositionRenderStatus`, `onCancelCompositionRender`,
  `onCompositionRenderFinished`, `onToggleCompositionWatch`, and `compact: true`.
- The Levels prologue runs for the sheet too, on BOTH routes: opening the sheet straight
  onto Levels starts `_compositionWatch`, `_loadMasterSettings()` and
  `_reloadCompositionsByHand()` before the sheet is built, the in-sheet tab switch repeats
  them when a person moves from another tool to Levels, and `_compositionWatch.stop()` runs
  when the sheet closes — the desktop rail's comment is the reason: a poll nobody is looking
  at is a stat per file for nothing.
- `ScopesPanel` gained `compact` (it already had the constructor parameter and the doc
  comment saying the three shapes stack instead of sitting side by side; the desktop mount
  simply never passed it, and the sheet could not construct the panel at all).

### The lane

`scripts/ui_scenarios/compact-levels-scopes.json` — 18 steps at 320x440: make a project,
tap the dock's Levels button, expect `meter-tracks`, dump the tree and take a shot, press
Escape, tap Scopes, expect `scopes-histogram`, dump and shoot. Both keys are the panels'
own: `meter-tracks` (`apps/or_app/lib/screens/meter_panel.dart`) and `scopes-histogram`
(`apps/or_app/lib/screens/scopes_panel.dart`). On the previous build it fails at step 8:

```
step 8 (expect) not_found: {'key': 'meter-tracks'} - no widget matched {key: meter-tracks}
```

`scopes-empty` was the first assertion tried and is wrong: a project with no frame yet
still draws the three shapes, so the honest key is `scopes-histogram`.

## 63. The compact timeline could not arm the blade, place a shot or drop a marker

Two mounts of the same panel disagree only at the top of the file. The desktop mount of
`EditorTimelinePanel` (`apps/or_app/lib/screens/editor_shell_preview_screen.dart`, the
`_desktopLayout` branch) passes eighty parameters; the compact one (`_compactLayout`)
passed seventy-six. Parsing both argument lists by brace depth gives exactly four the
compact mount never named:

```
bladeMode, onToggleBladeMode, onInsertSequenceClip, onRequestMarker
```

What each omission costs on a phone-sized window:

| absent | what a person sees |
|---|---|
| `bladeMode` / `onToggleBladeMode` | `IconButton(key: 'timeline-blade-toggle', onPressed: widget.onToggleBladeMode)` is DRAWN and disabled — a greyed scissors beside the zoom controls, with the tooltip still saying "Blade tool (C) · click a clip to cut it" |
| `onInsertSequenceClip` | `timelineMenuItems(hasSequenceClip: panel.onInsertSequenceClip != null)` answers false, so the + menu silently has no "Add sequence clip…" row — a shot cannot be placed from the compact layout at all |
| `onRequestMarker` | the + menu has no "Add marker at playhead" row, and `M` reaches `addMarkerAtPlayhead` on a panel whose marker handler is null |

Measured before the fix with a scenario at 390x844 (deleted afterwards): after tapping
`timeline-blade-toggle` the tree's blade node kept `flags: isButton, hasEnabledState,
hasSelectedState` and no `isEnabled`, and its tooltip stayed `"Blade tool (C) · click a
clip to cut it"` — the tap landed, the state never changed. The + menu's row list ended at
"Export captions (SRT)…" where the desktop list carries "Add sequence clip…", "Add marker
at playhead" before it.

Why nothing caught it: `compact-editor-journey.json` uses the dock sheet and the media
insert, never the blade button or the + menu, and no lane compares the two mounts.

### The fix

The compact mount now passes the same four answers the desktop mount does (`_bladeMode`,
`setBladeMode(!_bladeMode)`, `_showAddTimelineSequenceClip` behind the same
`onInsertTimelineCompoundClip != null && onListProjectSequences != null` guard, and
`_showAddTimelineMarker` behind `isProjectWorkspace`), with a comment naming the three
controls the omission cost.

### The lane

`scripts/ui_scenarios/compact-timeline-tools.json`, 19 steps at 390x844: make a project,
add a video track, open the + menu, expect `Add sequence clip…` and `Add marker at
playhead`, tree + shot, Escape, tap the blade button, tree + shot. On the previous build it
fails at step 9:

```
step 9 (expect) not_found: {'text': 'Add sequence clip…'} - no widget matched {text: Add sequence clip…}
```

and on the fixed build the armed tree holds `Blade tool on · click a clip to cut it`.

## 64. The dock still called five tools unavailable after the sheet drew them

Fixing §62 (the sheet's branch list) left a second copy of the same claim behind, in the
dock's own tooltip:

```dart
message: tool.label == 'Media' && isProjectWorkspace
    ? 'Open the project media library'
    : tool.label == 'Inspector' && hasClipSelection
    ? 'Edit selected clip settings'
    : '${tool.label} — unavailable in this Developer Preview',
```

That ternary was written when the sheet really did answer almost everything with a
placeholder. After §62 the sheet draws `Scopes` and `Levels`, and it has always drawn
`Text`, `Audio` and `Motion` on a project workspace — those three are `_ToolActionsPanel`
and `_EditorToolPanel` branches, and on a fresh project they are simply EMPTY rather than
absent. So a person on a phone-sized window read "Scopes — unavailable in this Developer
Preview", tapped anyway, and got a working scope; and read the same sentence on Text,
Audio and Motion, which open the panels that add their first track.

Measured at 390x844 on a fresh project, from the semantics tree:

```
tooltip: "Open the project media library"
tooltip: "Assistant — unavailable in this Developer Preview"
tooltip: "Text — unavailable in this Developer Preview"
tooltip: "Audio — unavailable in this Developer Preview"
tooltip: "Motion — unavailable in this Developer Preview"
tooltip: "Scopes — unavailable in this Developer Preview"
tooltip: "Levels — unavailable in this Developer Preview"
```

### What changed

The sentence and the accessible name come from two functions above `_MobileToolDock`
(`_toolDockDescription`, `_toolDockName`) driven by ONE list, `_toolSheetTools`, which is
the same set the sheet branches on. `_MobileToolDock` gained `assistantAvailable` (the
sheet's own Assistant branch tests `widget.assistant != null`, so the dock asks rather than
assumes), and the Assistant sentence now reads "Open the assistant" when that is true. After
the change the same tree reads:

```
tooltip: "Open the project media library"
tooltip: "Open the assistant"
tooltip: "Open Text"
tooltip: "Open Audio"
tooltip: "Open Motion"
tooltip: "Open Scopes"
tooltip: "Open Levels"
```

### The lane

`apps/or_app/test/widget_test.dart::the dock describes a tool the sheet draws as a tool`
(390x844, fresh project): every one of `Scopes`, `Levels`, `Text`, `Audio`, `Motion` must
carry `byTooltip('Open $tool')`, and Media keeps its own sentence. Red-proven by deleting the
`_toolSheetTools` branch from `_toolDockDescription`: the lane fails with
`the sheet draws Scopes, so the dock may not call it unavailable`.

The lesson is §62's, one copy further out: a description of another widget's behaviour has
to be READ from that widget's rule, not restated beside it.

## 65. The compact viewer had no transform box, and no inspector without a selection

The same two-mount oversight as §63, one panel over. Comparing the desktop and compact
mounts of `EditorViewerPanel` (`apps/or_app/lib/screens/editor_shell_preview_screen.dart`)
leaves three parameters only the desktop one answers:

```
selectedVisualSettings, onCommitTransform, hasTimelineContent
```

- The overlay is built only `else if (widget.selectedVisualSettings != null &&
  widget.onCommitTransform != null)` (`apps/or_app/lib/screens/editor_viewer_panel.dart`),
  so on a phone-sized window a selected clip had NO transform box and no mask or corner-pin
  button (`_maskButton`/`_pinButton` both return `SizedBox.shrink()` without
  `selectedVisualSettings`). The clip could be selected and moved on the timeline and never
  moved in the picture.
- `hasTimelineContent` false made `_viewerPlaceholder` say **"Drag a clip to the timeline to
  preview it"** beside a timeline that already held one.

And a third defect on the same surface, found while measuring the two: the dock offered the
**Inspector** button only `if (hasClipSelection)`. With nothing selected — which is the state
a project opens in — a phone-sized window had no inspector at all, while the desktop rail
beside it showed the SEQUENCE section (frame rate, shutter, duration, track and clip counts)
and the PROJECT section (name, path). Measuring the desktop tree with no selection confirms
those rows exist: `SEQUENCE`, `Frame rate`, `Shutter`, `Duration`, `PROJECT`.

### What changed

- The compact mount passes the three answers, with a comment naming both consequences.
- The dock offers Inspector whenever `isProjectWorkspace`, the way the desktop rail does, and
  its tooltip/name say what it will show: "Read this project and sequence" / "Project facts"
  with no selection, "Edit selected clip settings" / "Clip settings" with one.

### The lanes

- `scripts/ui_scenarios/compact-editor-transform.json` (26 steps, 320x440): import a real
  video clip through the media sheet, select it, `expect viewer-transform-overlay`, tree +
  shot, drag `viewer-transform-handle-br` by 18x14, then expect the overlay again. Red-proven
  by stashing the mount fix, which fails at step 18 with
  `not_found: {'key': 'viewer-transform-overlay'}`.
- `apps/or_app/test/widget_test.dart::the dock describes a tool the sheet draws as a tool`
  (§64) also covers the Inspector being present with no selection.

## 66. The compact inspector could not reverse a clip, hold a frame, or set the sequence rate

The third mount of the same family. `EditorInspectorPanel` is constructed twice in
`apps/or_app/lib/screens/editor_shell_preview_screen.dart` — once on the desktop right rail
(`:2882`) and once inside the compact tool sheet (`:3465`) — and the sheet's copy omits six
parameters the rail's passes:

```
onSetReversed, onSetFrozen, onSetSequenceFrameRate, onSetSequenceShutter,
sequenceShutterBasisPoints, showHeader
```

Five of them are functional, and the panel hides rather than disables a row whose callback is
missing: `_reverseRow` (`apps/or_app/lib/screens/editor_inspector_panel.dart:2183`) and
`_freezeRow` (`:2234`) both open with `if (clip == null || widget.onSetReversed == null) return
const SizedBox.shrink();`, and `_projectInspector` (`:3643`) draws the frame rate and shutter as
read-only `_inspectorFactRow`s when their setters are null. So on a phone-sized window:

- a media clip had **no Reverse switch** and **no Hold-this-frame switch** at all;
- the sequence's **frame rate and shutter** could be read but not changed — the two values a
  project's whole timing rests on;
- and nothing said any of it was missing, because an absent row looks like a feature that does
  not exist rather than a control this layout forgot.

Measured at 320x440 on a selected video clip: the sheet's inspector tree held
`TRANSFORM`, `PLACEMENT`, `X (%)`, `Y (%)`, `Width (%)`, `Rotation (°)`, `Reset`, `Apply` and
nothing else — no `Play backwards`, no `Hold this frame`.

### What changed

The sheet's mount passes the same five answers the rail does
(`widget.onSetSequenceFrameRate`, `_sequenceShutterBasisPoints`, `_canWrite ? _setSequenceShutter
: null`, `widget.onSetTimelineClipReversed`, `widget.onSetTimelineClipFrozen`), with a comment
naming what their absence cost.

### The lane

`scripts/ui_scenarios/compact-inspector-clip-actions.json` (24 steps, 320x440): import a real video
clip through the media sheet, select it, open the dock's Inspector, expect
`inspector-clip-frozen` and `inspector-clip-reversed`, tree + shot. Red-proven by stashing the
mount fix, which fails at step 21:

```
step 21 (expect) not_found: {'key': 'inspector-clip-frozen'} - no widget matched {key: inspector-clip-frozen}
```

### The general finding

`/tmp/mountscan2.py` — brace-match every `Name(` … `)` in `apps/or_app/lib`, keep the widgets
built at two or more places with ten or more named arguments, and report an argument at least two
mounts pass and another does not — lists exactly three defects, all in this file and all fixed in
this range: `EditorTimelinePanel` (§63, four arguments), `EditorViewerPanel` (§65, three) and this
one (five, plus the cosmetic `showHeader`). Everything else it reports is a widget whose
parameters genuinely vary by call site (`OrPanel`, `ActionChip`, `BoxDecoration`), so the scan is
now a reusable check rather than a one-off: a shared panel mounted twice must be handed the same
answers or say why not.

## 67. A compound clip's preview asked a drawn frame for a descriptor

*(Numbered 66 when commit `83078c1f` was written; renumbered here because two sections
shared the number. That commit's message still says §66.)*

A compound clip has no source to decode: its picture is the nested programme rendered at
that instant, and `crates/or_app_bridge/src/preview.rs` pushes it as the one frame variant
this process DREW rather than decoded:

```rust
enum DecodedVideoFrame { Rgba(or_media::VideoFrame), Nv12(or_media::VideoFrame), Drawn(DrawnFrame) }
struct DrawnFrame { width: u32, height: u32, pixels: Vec<u8> }
```

Its `descriptor()` answered `Self::Drawn(_) => unreachable!("a drawn frame is sized, not
described")`, and the comment above it said why that was safe: "Nothing outside this module
asks for a descriptor without asking for the size first". The canvas size for a preview that
was NOT given a fixed size was exactly that:

```rust
fixed_size.unwrap_or_else(|| frames.first().map(|(frame, _)| {
    fit_size(frame.descriptor().width(), frame.descriptor().height())
}).unwrap_or((MAX_BLANK_WIDTH, MAX_BLANK_HEIGHT)))
```

So a project whose first live layer is a compound clip panicked inside a preview, and the
window's own title bar carried the text — measured, at 1440x900 and at 390x844:

```
PanicException(internal error: entered unreachable code: a drawn frame is sized, not described)
```

`sized()` already existed three functions below for exactly this reason and answered both
variants; two of the three call sites used it.

### What changed

The one site now asks `frame.size()` and `descriptor()` is deleted, so the variant that has
no descriptor cannot be asked for one — the `unreachable!` is not made reachable, it stops
existing. A compile is the guard here: a new frame variant must answer `size()` because
`size()` is the only way to ask.

### The lane

`scripts/ui_scenarios/compound-preview.json` (17 steps, 1440x900): makes a shot from the
`+` menu's own "Add sequence clip…", places it, and asserts no control labelled
`PanicException` appears. Red-proven by putting the `descriptor()` call and its method back:
`step 15 (wait_label_absent) timeout: {'label_regex': 'PanicException'} - a control labelled
/PanicException/ was still present after 8000ms`. `cargo test -p or_app_bridge --lib` 360
lanes pass with the fix.

## 68. Two controls that could not survive the display scale the OS was set to

The harness has carried a `text_scale` field since the 200 % text work, and exactly one
scenario used it (`scripts/ui_scenarios/first-video-text-200.json`, 1280x800). Measuring the
FIRST dialog and the FIRST phone-sized control at 200 % found two overflows on ordinary
buttons:

- `_ProjectNameDialog` (`apps/or_app/lib/shell/app_shell.dart`) — the new-project dialog, i.e.
  the first thing a person meets. Its `Column` (name field + frame-rate dropdown with a
  two-line helper) overflowed at 320x440/200 %:

  ```
  A RenderFlex overflowed by 22 pixels on the bottom.
  The relevant error-causing widget was: Column Column:.../lib/shell/app_shell.dart:9595:14
  ```

  with the frame-rate menu cut off, and its content was a bare `SizedBox(width: 380)` — wider
  than a 320 px window allows once the dialog's own padding is taken. Now `scrollable: true`
  and `width: OrDialogSizes.width(context, 380)` (the existing helper whose doc already says a
  fixed width overflows on a small window or a 125 % display scale).

- `_MobileToolDock` — a fixed 58 px bar around a fixed 56 px button whose label grows with the
  text scale, so the column inside had 50 px of usable height at 200 %:

  ```
  A RenderFlex overflowed by 3.0 pixels on the bottom.   (×16 in one run)
  The relevant error-causing widget was: Column Column:.../editor_shell_preview_screen.dart:4882:32
  ```

  Both heights now come from `_heightFor(context, …)`, which multiplies by
  `MediaQuery.textScalerOf(context).scale(1)` and clamps at 1.5× so the dock cannot take the
  height the timeline needs (past the cap the full name stays in the tooltip and the semantic
  label).

### The lane

`scripts/ui_scenarios/compact-large-text.json` (12 steps, 390x844, `text_scale: 2.0`): makes a
project, expects `mobile-editor-tool-dock`, reaches `timeline-empty-add-video` (which needs
`scroll_until`, because the empty state scrolls), adds a track and waits for `V1`. Red both
ways: with only the dialog reverted the lane dies at `step 3 (tap) exception: {'key':
'confirm-new-project'} - Multiple exceptions (8) were detected …`; with only the dock reverted it
dies at the same step with the 16 `overflowed by 3.0 pixels on the bottom` reports. Green with
both. The Dart suite stays at 1 193 lanes and `flutter analyze --no-pub` is clean.

## 69. The drill-in on a phone could not remove a sequence, title it or caption it

`SequenceContentsPanel` has one rule for every control it owns: draw nothing when the callback
did not arrive. `sequence-contents-remove` sits under `if (onRemove != null)`, and `_titleOffer`
and `_captionOffer` return `null` without `onAskTitle` / `onAskCaption`. The rule is right — a
door the shell cannot walk is worse than no door — but it means a mount that forgets a callback
does not draw a disabled button, it draws NOTHING, and nothing is what both a person and a lane
report as "this build cannot do it".

The panel has two mounts in `apps/or_app/lib/screens/editor_shell_preview_screen.dart`: the
desktop rail's `_EditorToolPanel` branch, which passed every callback but `onEditOutput`, and the
compact Inspector sheet's drill-in inside `_showMobileToolSheet`, which passed neither
`onRemove` nor `onAskTitle` nor `onAskCaption`. On a phone that sheet is the only way in: the
clip's `secondary_tap` lands under the tool dock (the handoff's third open item), so the drill-in
opens from the dock's Inspector and nowhere else. Measured on Debian at 800x900 — still under
`OrBreakpoints.editorCompact`, 980 px, so the sheet is the tool surface there too — the drill-in
opened and the header drew FOUR buttons where the rail draws five:

```
structure "Dialog" 0,0 800x900
structure "Shot A" 92,172 416x17
button         508,162 40x38      <- output, rename, refresh, close
button         548,162 40x38
button         588,162 40x38
button         628,162 40x38
structure "0 track(s) · 0 clip(s) · 1920x1080 · 24/1 fps · closed shutter" 96,200 608x17
button    "Add a video track" 96,262 155x32
button    "Add a audio track" 259,262 155x32
button    "Add a text track" 422,262 144x32
```

and after adding a text track the counts line read `1 track(s) · 0 clip(s)` with no
`sequence-insert-title` above it — while the rail on the same data drew both.

The fix is three arguments on that one mount, the same three the rail passes:
`onRemove: _removeOpenSequence`, `onAskTitle: _askForSequenceTitle`,
`onAskCaption: _addCaptionInsideOpenSequence`, each gated on the field it needs. All three
handlers already existed on the screen; nothing in the engine, the bridge or the shell changed,
and the caption door stays absent for a sequence with no CAPTION track because the engine's pair
rule refuses a caption on a text track.

### The lanes

- `apps/or_app/test/widget_test.dart::the compact drill-in offers the same three doors as the
  rail` — 800x900, a compound clip, the drill-in reached through the clip's menu and the dock's
  Inspector. Asserts the panel, `sequence-contents-remove`, `sequence-insert-title`, the ABSENCE
  of `sequence-insert-caption` (the sequence holds a text track, not a caption one), and that
  Keep removes nothing. Red with the three callbacks removed:
  `Expected: exactly one matching candidate / Actual: _KeyWidgetFinder:<Found 0 widgets with key
  [<'sequence-contents-remove'>]: []>`.
- `scripts/ui_scenarios/compact-sequence-drill-in.json` — the same shape through the real app:
  makes a project, places a sequence clip through the + menu, opens the drill-in, asserts the
  remove door, answers its question with Remove and waits for the panel to still be there (the
  compound clip still draws the shot, so `TIMELINE_SEQUENCE_IN_USE` refuses and the panel stays),
  then adds a text track and asserts `sequence-insert-title`. Before the fix:
  `step 23 (expect) not_found: {'key': 'sequence-contents-remove'} - no widget matched`. After
  it: `RESULT: OR_UI=PASS`, 38 steps, and the header's fifth button is the one this section adds.

The journey does NOT assert the refusal's sentence, and the tree shows why: the sentence arrives
as a snackbar on the overlay, above the sheet's own route, and a semantics tree read from inside
that route does not contain it (measured — the tree after `sequence-remove-accept` holds 17 nodes
and none of them is the message). The sentence itself is held by `::a refused sequence removal
says why and keeps the panel`, which asserts `find.textContaining('still draws that sequence')`
on the rail's mount.

### What the sweep lesson says about the gap

This is the third drift of the same shape found by mounting the two branches side by side: §66
was `EditorInspectorPanel` (four parameters), §63 was `EditorTimelinePanel` (four parameters) and
this is `SequenceContentsPanel` (three). Each was measured rather than guessed, and each was
found by asking what the compact branch DOES NOT pass. The panel's own doc already says the
control is drawn only when the callback arrives; the mounts are where that rule is broken.

## 70. The wide window could not say what shape a shot is, and the shutter it did say was wrong

§69 gave the compact Inspector sheet the three doors the deskop rail already had. Diffing
the TWO mounts afterwards — every named argument of `SequenceContentsPanel` at
`apps/or_app/lib/screens/editor_shell_preview_screen.dart:3441` (compact) against `:4398`
(the rail) — showed the drift ran the other way for a fourth door: the sheet passed
`onEditOutput` and the rail passed NOTHING, so `sequence-contents-output` existed only on a
window narrower than 980 px.

Measured at 1440x900 through the real window (`scripts/or_ui.py`, Debian/Xvfb), a shot made
from the timeline's own picker and opened through its compound clip's menu:
`step 16 (expect) not_found: {'key': 'sequence-contents-output'} - no widget matched
{key: sequence-contents-output}`. The semantics tree at that point held
`sequence-contents-rename`, `-remove`, `-refresh` and `-close` and no output button.

The cause is structural rather than a forgotten argument: `_EditorToolPanel`
(`apps/or_app/lib/screens/editor_shell_preview_screen.dart:4117`) never had an
`onEditSequenceOutput` field at all — `grep -n "EditOutput"` over that class found only the
compact sheet's own use at `:3453` — so the rail's copy could not pass what it never
received. R16w says the three values MUST be settable "wherever the sequence can be opened";
the capability matrix row meanwhile said a sequence's output "is statable from the contents
panel". Only one of the two surfaces could.

The fix is the same shape as §69: the field, one gated argument on the rail's mount, and
the panel's existing rule (draw the button exactly when a handler arrived):

```dart
onEditSequenceOutput:
    widget.onSetSequenceOutput == null || _openSequence == null
    ? null
    : (read) => _editOpenSequenceOutput(read),
```
and in `_toolBody`: `onEditOutput: onEditSequenceOutput == null || sequence == null ? null :
() => onEditSequenceOutput!(sequence!)`.

**Then the same button showed the second defect.** With the door reachable, setting a 180
degree shutter on that shot left the contents panel reading
`0 track(s) · 0 clip(s) · 1920x1080 · 24/1 fps · 50.0° shutter`. 5 000 ten-thousandths of a
frame interval is 180 degrees (360 degrees IS one interval), which is what
`apps/or_app/lib/screens/sequence_output_dialog.dart:107` computes — and what the dialog's
own field had just shown the person — while
`apps/or_app/lib/screens/sequence_contents_panel.dart:665` divided by a hundred. Two
conversions of one engine number, disagreeing by a factor of 3.6, on the two halves of one
feature: the form that SETS the shutter and the panel that REPORTS it. The panel now calls
`shutterAngleLabel` from the dialog's file, so there is one conversion and the panel cannot
drift from the form again. Measured after the fix, same journey:
`0 track(s) · 0 clip(s) · 1920x1080 · 24/1 fps · 180.0° shutter`.

Lanes: `apps/or_app/test/widget_test.dart::the rail drill-in can restate the shot it is
showing` (1440x900; **proven red** by deleting the rail wiring — `Found 0 widgets with key
[<'sequence-contents-output'>]`), `apps/or_app/test/sequence_contents_panel_test.dart::the
counts line states the shutter a camera would` (5 000 must read `180.0° shutter`, zero must
read `closed shutter`; **proven red** by restoring `/ 100` —
`Actual: '0 track(s) · 0 clip(s) · no canvas · no rate · 50.0° shutter'`), and
`scripts/ui_scenarios/sequence-output-rail.json` (25 steps at 1440x900) which drives the
whole thing through the real host: make a shot from the picker, place it, open it from its
menu, press the output button, type 180, apply, read the counts line.

**What this pair says about §69's fix.** Two increments in a row found the same class of
defect in the two mounts of one panel, and both were found by diffing the mounts rather than
by reading the panel. The panel's rule — every control is drawn exactly when its handler
arrived — makes a missing handler silent, so the nine arguments the two mounts share hide the
one they do not. That is now the SECOND time a mount has been fixed one argument at a time
(§69 added three, this adds a fourth), which is the case for a single constructor shared by
both surfaces; it is NOT done here because the two mounts are ~14 and ~20 arguments over a
widget with 15 fields and the rail's copy is built inside a 5 000-line build method, so the
change is a real refactor with its own regression surface rather than a fifth argument.

## 71. Adding a clip on a phone told the person to add a track

The third mount gap in the same family, found by the same diff (every `on*` argument of
every widget with more than one construction site, across `apps/or_app/lib`): 118 widget
classes carry `on*` constructor parameters, and eight of them are mounted with a DIFFERENT
set of them at two or more sites. Seven are deliberate (`EditorShellPreviewScreen`'s
`onClose` and its 93 argument-less error state, the three `_TimelinePointerSurface` sites
that are three different gestures, `EffectBrowserPanel`'s preset row, `ObjectDragDetector`'s
tap-less variants, `_TopBarIcon`). Three are the `_EditorToolPanel` problem this session has
now fixed three times.

Measured at 800x900 through the real window, one media file imported and its
`media-add-timeline-…` action tapped on a project with no tracks:

```
'Add a compatible Video or Audio track first.'
```

where the rail at 1440x900 answers `'Insert Clip'` — with the same media, on the same
build. `showInsertTimelineDialog`
(`apps/or_app/lib/screens/editor_timeline_panel.dart:4694`) creates the track its insert
needs through `onEnsureTrack` and falls back to the sentence only when a handler is absent
or a compatible track is LOCKED; the rail's mount passes `onEnsureTrack`
(`apps/or_app/lib/screens/editor_shell_preview_screen.dart:2776`) and the sheet's did not.
So on a phone-sized window the media dialog named a chore — "add a track" — for a track it
would have created itself, which is the exact defect the rail's copy was fixed for in the
sequence picker (§52's third correction).

The fix is one gated argument, drawn from the same fact as the argument beside it:
`onEnsureTrack: widget.isProjectWorkspace && !widget.busy ? widget.onEnsureTrack : null`.
After it, the same journey at the same width opens the insert dialog and lands
`V1, 1 clip`.

Lanes: `apps/or_app/test/widget_test.dart::the compact media insert creates the track it
needs too` (800x900, the dock's Media tool, the row's add action; **proven red** by removing
the argument — `Expected: <1> / Actual: <0>` on `addTimelineTrackCalls`) and
`scripts/ui_scenarios/compact-auto-track.json` (23 steps at 800x900; fails at step 12 with
`not_found: {'text': 'Insert Clip'}` without the fix).

**The count, stated plainly.** Three increments in this session — §69, §70 and this one —
were all one missing argument on a second mount of one panel, and each was found by
diffing the mounts rather than by reading the code. `_EditorToolPanel` is declared with 50
`on*` fields and mounted twice (106 arguments at the rail, 38 at the sheet), so the class
BEFORE this session's second and third fixes passed a different subset of the same 50
fields on each mount, and nothing in the language, the analyzer or any lane objected. The
honest structural answer is one constructor both surfaces share — a `_EditorToolPanelArgs`
value object, or the sheet mounting the rail's panel rather than a second call — and it is
NOT done here: the sheet's mount is 14 arguments over a widget whose rail copy is built
inside a 5 000-line build method, so it is a refactor with its own regression surface
rather than a fourth argument. What IS done is that the diff is now written down as a
lane-shaped check it can be repeated from (below), so the next mount cannot drift silently.

**The diff that found all three is now a lane**, `apps/or_app/test/mount_drift_test.dart`: it
walks `apps/or_app/lib`, takes every `class X extends {StatelessWidget, StatefulWidget}`, reads
the `this.on…` names its constructor declares, finds every `X(` in the tree, balances the
parentheses and collects the `on…` names passed at nesting depth 0. A class whose two sites
omit different names fails. 118 classes carry `on…` parameters; 8 are mounted with differing
sets; 6 records cover them and each record states the EXACT omitted set, so the allowlist
cannot hide a newly dropped callback on a class it names — proven by deleting the §71
argument again and watching `_EditorToolPanel` report
`recorded:   omits [onClose]` against an observed site omitting twelve names.
Two lanes, not one: the second asserts every record still describes a real difference, so a
refactor that removes one has to remove its line.
## 72. The panel that states every licence stated a different one

The Library's **Bundled content and licences** panel is the screen a person reads before
publishing, and it answered the licence question from a hand-written list. The catalogue in
`or_core::asset_catalog` answered the same question from `AssetLicence`, and the two
disagreed: the panel said of all seven sound effects

```
licence: 'Generated on this device'
allows:  'Anything, including commercial video. No attribution is required because no
          third party owns the samples.'
```

while the catalogue records every one of them as MIT, `requires_attribution: true`,
attributed `Sound generated by Opencut Reinforced.` — the same line the media row, the
export dialog and `or assets credits --project` state. The templates row claimed
`Same as the app (GPLv3-or-later)` for two entries that are MIT. `asset_catalog_panel.dart`
had already written the hazard down in its own header ("a SECOND answer to a question the
core answers … the two could disagree without anything noticing"), and nothing noticed: no
lane compared them, because the panel's own lane pinned the strings the panel had written.

The panel is now built from the catalogue. `searchAssets` was already in the Library's
arguments (the assets tab draws the same search), so `ContentCreditsPanel` takes it, reads
`search('', '')` once, and groups the answer by kind — one row per kind, every word in it
derived: the licence from the distinct `licence` values, `credit it: <attribution>` from
`requires_attribution`, `paid videos not allowed` when any entry says so rather than an
average, and the count of entries that carry a file and a recorded digest. Two rows have no
catalogue entry to read (`music` is generated per project, `motion` comes from the motion
library) and they stay hand-written, which is now a stated exception rather than the rule.
The two branches a reader needs are drawn too: a build with no catalogue says so instead of
stating a licence, and a failed read says it failed rather than drawing an empty catalogue —
the same distinction `asset_catalog_panel.dart` makes.

One list of kinds now serves both panels (`apps/or_app/lib/library/asset_kinds.dart`); the
assets tab's chips and the credits rows fell out of step the moment there were two copies,
and `sound_effect` → `sound-effects` keeps the key the existing journey already named.

Measured in the running app (`scripts/ui_scenarios/library-tour.json`, now 43 steps): the
sound row states `MIT` with `credit it: Sound generated by Opencut Reinforced.`, and
`Anything, including commercial video. No attribution is required` is gone from every row.
Before the change the same journey failed at
`step 34 (expect_absent) still_present: {'text': 'Anything, including commercial video. No
attribution is required because no third party owns the samples.'}`; with the OLD panel
restored the six new Dart lanes fail with `Expected: 'MIT' / Actual: 'Generated on this
device'`.

What this does NOT settle: the fonts are not catalogue entries, so their two rows remain
hand-written (SIL OFL 1.1, from `assets/fonts/…`) and nothing compares them to the licence
files in `assets/fonts/`. And the panel still does not list which sounds a project has
USED — that answer lives in the export dialog, which reads the open session.

## 73. A project credited a sound its file no longer was

`relinkMediaRecording` was the one bridge method of the 141 the app's `ProjectGateway`
declares that no caller reached. The reason it existed is that a relink states a PATH: the
engine keeps the credit the project already recorded, because moving a file is not a claim
that it stopped being the same asset. Measured on the shipped binary:

```
or media add --project p.orproj --source tick.wav --asset or-sfx-tick
or assets credits --project p.orproj      -> ["or-sfx-tick"]
or media relink --project p.orproj --id <media> --source click.wav
or assets credits --project p.orproj      -> ["or-sfx-tick"]      # the bytes are Click's now
```

`or media relink --asset or-sfx-click` corrects it, so the engine and the CLI were never the
gap — the window was. It called only the silent form, so an item that recorded one bundled
sound and was pointed at another's bytes kept crediting the one it no longer was, and no
surface could say otherwise. The export dialog reads `projectAssetCredits`, so the wrong
line reached the credits a person publishes with.

The window now asks the catalogue which entry the replacement's bytes are and, when that is
a DIFFERENT entry, calls the relink that states it. The question is answered by recorded
length first and by digest only when a catalogue entry has that length (`sha256` over the
whole file is a read of however many gigabytes the person just picked), and the matching
rule itself lives in the core — `catalogue_entry_for_digest` compares the recorded length
AND the recorded digest, so two surfaces cannot decide "the same asset" differently. Three
outcomes, each with its own answer: a different entry restates the credit and says which
one; the same entry relinks silently, because nothing changed; the same entry as before is
not re-stated, so an undo keeps its meaning. Bytes that are no catalogue entry keep the
recorded credit and the window says so — "the credit it owes has not changed" — rather than
implying a correction the command cannot make.

Measured in the running app (`scripts/ui_scenarios/relink-credit.json`, 20 steps, against a
real project built by the binary and then pointed at a file that is gone): the row menu's
`Relink Source` is given `or-sfx-click`'s 3 884 bytes, the notice reads
`Relinked to Click, so its credit replaced the one this file recorded.`, and the SAVED
project reports `project.media.0.asset_id == "or-sfx-click"` — read out of the file, not out
of the tree. With the window sending the silent relink again the lane fails at
`step 14 (wait_label) timeout: {'label_regex': 'Relinked to Click'}`.

The diagnostic that found the last precondition is worth recording: the first version of the
journey relinked successfully and the project then refused it with
`That media has no stream this track can show. Put it on a track of its own kind.` — the
fixture's clip asked for 3/50 s of the item while the replacement click is 1/25 s, and the
engine refuses a relink that leaves a clip pointing at frames the new file does not have.
The fixture was shortened; the refusal was correct.

What this does NOT do: nothing re-reads the digest of a file after it settles, so a file
REPLACED IN PLACE by different bytes still keeps its credit (the same gap
`2026-11-22/project-credits-linkage.md` records about open-time verification), and the app
does not offer to forget a credit. The engine had a `MediaItem::without_asset_id` for that
gap, and nothing called it: §120 removed it rather than leave a door on the type that no
surface opens. A verb that drops a credit would restore it together with the caller that
needs it, and the same evidence page would then name that verb.

## 74. Every panel header clipped its own badge on a phone

`OrPanel` and `OrSectionHeader` are the two shapes every panel in the app is built from, and
both drew the trailing badge on the same row as the title. A badge is a sentence about the
whole panel rather than a word — the Library's text presets state
`Large centred headline for an opening frame.` — so at a phone-sized window the row cannot
hold both, and the badge went past the panel's own border with a striped bar over it.
Measured in the running app, on the Library's Text tab at 320x440:

```
A RenderFlex overflowed by 22 pixels on the right
  creator: Row ← Padding ← Column ← Padding ← DecoratedBox ← Container ← OrPanel ←
    _TextPresetCard ← Padding ← Column ← _TextPresetList ← Column ← ⋯
  constraints: BoxConstraints(w=258.0, 0.0<=h<=Infinity)
A RenderFlex overflowed by 20 pixels on the right   (the next card, a longer sentence)
```

Two of them, one per preset card, and the harness refused the journey at the next tap
(`Multiple exceptions (2) were detected during the running of the current test`). Nothing
had ever looked: the panel shapes are used by every screen, and every lane that mounts one
either uses a desktop-sized window or asserts keys rather than layout.

The header is now built from the width it actually has. Below `OrBreakpoints.isCompact`
(760 px) the badge takes its own line under the title, so a sentence stays a sentence; above
it the row is what it was. A panel with no badge is unchanged at every width, which is why
the fix could not be "wrap everything in a scroll view": the overflow is one badge too wide
for one row, not a page too wide for one window.

Measured with the fix, same window and same journey: `RESULT: OR_UI=PASS`, and the eleven
screens the app draws are unchanged at 1440x900. Without it the journey fails at
`step 10 (tap) exception: {'key': 'library-tab-text'}`; restoring the old header makes the
widget lane report `A RenderFlex overflowed by 255 pixels on the right` (and seven more
lengths up to 255 px on the other cards), which is why the lane asserts
`tester.takeException()` is null rather than a pixel count.

The same badge at 200 % display scale — `scripts/ui_scenarios/library-compact-scale.json`,
the same 320x440 journey with `text_scale: 2.0` — failed on the old header with
`Multiple exceptions (7)` and seven distinct overflow lengths per card
(`79, 130, 159, 174, 206, 269, 273 pixels on the right`) and passes on the new one with no
render exception at all, so a badge on its own line is wide enough for the words it
carries at twice the type size.

What this does NOT do: `OrSectionHeader` has the same shape and no caller that passes a
badge today, so it was changed the same way and stays unproven by any lane; and nothing
measures a text scale above 200 %, where a single unbreakable word could still be wider
than the panel.

## 75. Three doors on the app's own contract were reached by nothing

`ProjectGateway` is the window's description of what the engine can do. Three of its
methods were reached by no production code at all:

```
importTimelineCaptions   lib/project/project_gateway.dart:4497
refreshComposition       lib/project/project_gateway.dart:4592
runSequenceCommand       lib/project/project_gateway.dart:4884
```

Measured by reading the contract's declarations out of source and then searching
everything else in `apps/or_app` for each name: 138 declarations, 3 unreached, and each
one had a live sibling the app actually uses. `importTimelineCaptions` was superseded by
`previewTimelineCaptions` plus `importReviewedTimelineCaptions`, which is what
`_importTimelineCaptions` (`lib/shell/app_shell.dart:4784`) has called since caption
review shipped — the old door was the shape where a person could not see the cues before
they landed. `refreshComposition` was superseded by `renderComposition`, a job form the
row can poll and stop, because the blocking door froze the window for the length of a
render. `runSequenceCommand` was the escape hatch under 22 named verbs.

None of the three was wrong. Each was a SECOND way to do something, and the cost of a
second way is paid by the next reader: the contract said the app could import captions
without review, refresh a render by blocking, and run an arbitrary inner command, and a
contributor implementing against any of them would have built a surface calling a door
the product had already left. The dead doors also hid the real question — whether a verb
the ENGINE publishes has no way into the window — behind a method that looked like the
way in.

They are gone: the three declarations, their two implementations, the fake bodies in
`apps/or_app/test/widget_test.dart` and the forwarding bodies in
`apps/or_app/integration_test/core_bridge_test.dart`, `ProjectCompositionRefresh` (the
shape only `refreshComposition` returned, whose one field the fake's render body read),
and the two doc sentences that pointed at the removed names. The bridge still exposes
`import_timeline_captions` and `refresh_composition` because they are the IPC surface the
CLI drives and its own lanes press them; this is the APP's contract, and the app does not
use them.

A lane now holds the line: `apps/or_app/test/gateway_contract_test.dart` reads the
declarations out of the contract and fails if any of them is mentioned nowhere but the two
files that spell it. It excludes its own source — without that, its negative control
(a name nothing mentions must read unreached) passed on its own search strings, which is
the exact shape of a guard that is worthless. **Proven red** by putting a door no caller
mentions back on the contract:

```
Expected: empty
  Actual: ['refreshCompositionSilently']
these declarations are reached by nothing but themselves, so the contract promises a
door the app does not have: refreshCompositionSilently
```

### The lane itself only worked on two of the three hosts

`apps/or_app/test/gateway_contract_test.dart` excludes three files from its own search:
the contract, the Rust-backed implementation, and itself. It excluded itself with
`path.endsWith('test/gateway_contract_test.dart')`, and `Directory.listSync` answers a
Windows path with backslashes, so on Windows the exclusion missed, the lane's own
`aDoorThatWasNeverWritten` string counted as a mention, and the negative control failed:

```
C:/Users/hp/or-verify/apps/or_app/test/gateway_contract_test.dart:
  the gateway is the only place a declaration may live
00:00 +1211 ~7 -1: Some tests failed.
```

Debian and macOS had been green for the whole increment. The fix normalises the path
(`path.replaceAll(r'\', '/')`) and a third lane now pins it with a Windows-shaped
literal, so the guard cannot rot back:

```
Expected: true
  Actual: <false>
```

for `_isContractFile(r'C:\Users\hp\or-verify\apps\or_app\test\gateway_contract_test.dart')`
when the normalisation is removed. This is the same lesson as the sentence lane in §76 and
the four-lane `_busy` guard before it: a check written and run on one host has only been
shown to work on that host, and "the gate is green" means all three.

What it does NOT do: it counts a mention anywhere, so a door reached only by a test
double passes; it cannot see a capability the engine publishes that no declaration exists
for at all; and it says nothing about whether a reachable door's ARGUMENTS are the right
ones. Those are the capability matrix's job, and the matrix's own rule — a row is only
EXISTING_GOOD when a person can reach it — is not something source reading can verify.

## 76. The batch relink credited the file it replaced

Section 73 gave the single-file relink a way to restate a credit, and called the
job done. It was not: `or media relink --all-from DIR` and the window's "Relink
Missing…" go through a different code path, and that path still passed no id. So
the door that matches by FILE NAME — which is precisely how a person swaps one
synthesised sound for another, because the name is what the project already
records — could replace every sound in a project and go on printing the licences
of the ones it replaced.

Measured on the built binary before the fix:

```
or project create --file /tmp/batchd/p.orproj --name Batch
or media add --project … --source tick.wav --asset or-sfx-tick
cp click.wav found/tick.wav      # Click's bytes, the Tick's name
rm tick.wav
or media relink --project … --all-from found --json
  → {"relinked":[{"media_id":"e8c8b8b7-…","source":"/tmp/batchd/found/tick.wav"}],"skipped":[]}
or assets credits --project … --json
  → {"asset_ids":["or-sfx-tick"],"count":1,…}      # the file is now or-sfx-click
```

The credits list is not decoration: the export dialog prints it and a person
pastes it into a description. A project that names the wrong bundled asset there
has stated a licence it is not honouring, and the asset it IS using goes
uncredited.

**The rule moved into the core, because two doors were about to answer it.**
`or_core::catalogue_entry_for_bytes(&[u8]) -> Option<&'static str>`
(`crates/or_core/src/asset_catalog.rs`) requires BOTH recorded facts — the length
and the digest — and returns `None` for an entry that describes no single file
(a template is a recipe). `or media relink --all-from` reads the candidate and
passes the answer into `headless_media_relink`; `relink_missing_media` in
`crates/or_app_bridge/src/api/project_media.rs` does the same before it builds the
item, and only restates when the catalogue names an entry. A replacement that is
no entry keeps the recorded credit, which is the engine's own rule
(`MediaItem::inheriting_asset_of`): a move is not a claim that the file stopped
being the same asset.

**The mistake inside the fix is worth recording.** The bridge lane first compared
the CREDITS LIST — and passed while the credit was still wrong, because every
bundled sound states the same sentence, "Sound generated by Opencut Reinforced."
Two assets cannot be told apart by their attribution, so the lane now asserts
`page.items[0].asset_id`. A lane that compares a sentence the wrong value still
satisfies is the same shape of worthless check section 75 ran into.

**Proven red, on the door that was wrong:**

```
# CLI, batch path sending None
assertion `left == right` failed: the credit must follow the bytes, not the file name:
{"asset_ids":["or-sfx-tick"],"count":1,"credits":["Sound generated by Opencut Reinforced."]}

# bridge, batch path sending no id
  left: Some("or-sfx-tick")
 right: Some("or-sfx-click")

# the window, through the real door
step 14 (expect_file_json) wrong_value: None - expected project.media.0.asset_id
to be or-sfx-click but it is or-sfx-tick
```

`scripts/ui_scenarios/relink-missing-credit.json` drives the window: it opens a
project whose only item records `or-sfx-tick` with its file gone, hands "Relink
Missing…" a folder that offers `or-sfx-click`'s bytes under the name `tick.wav`,
and asserts the saved file. The harness needed a new fixture kind for it — a
`folder:` fixture resolves a directory through its own walk, because
`File.existsSync` is false for a directory and a fixture resolved as a file would
be silently skipped, leaving the batch answering "no folder" for a scenario that
named one.

What this does NOT do: it reads the candidate file to hash it, which the relink is
about to read anyway, but it does so a second time when the file is large and is
no entry; and it says nothing about a file that is a catalogue entry under two
ids, which the catalogue forbids by id but does not check by digest.

## 77. A short window covered the way to Settings with a warning about pixels

The window is not always the shape the design was measured on. Two regions of the
shell assumed otherwise, and both were found by asking a different question than the
one the last three sections asked: not "is this control reachable", but "what does the
app draw when the window is 300 pixels tall".

**The navigation rail, at 1024 px wide.** It is a fixed `Column`: two headings, four
40 px destinations, a divider, and the "Developer Preview" note. Nothing in it
scrolls, and a `Spacer` above the divider takes whatever is left — so the moment there
was nothing left, the column overflowed. Measured on the real app at three heights,
with no user action beyond opening the window:

```
1024x420  A RenderFlex overflowed by 8.0 pixels on the bottom.
1024x360  A RenderFlex overflowed by 68 pixels on the bottom.
1024x300  A RenderFlex overflowed by 128 pixels on the bottom.
      Column:lib/shell/app_navigation.dart:68:16
```

The stripe is drawn over the BOTTOM of the overflowing box, and the bottom of that
column is the last destination — Settings. A person on a laptop in landscape with a
browser snapped above the app therefore had the way to Settings painted over, with no
scroll to reach it, because the rail had no scroll view at all.

The destinations now scroll (`desktop-navigation-scroll`) and the note stays pinned,
because the note is a statement about the build rather than a row a person travels to.
At 300 px tall the rail scrolls about 130 px; nothing is dropped, so nothing has to be
justified as less important than something else.

**The empty timeline, at 640x360 with a 200 % text setting.** The panel had two
branches that disagreed about the same 46 px view-control row:

```
if (snapshot.items.isEmpty) { … _timelineViewControls(), … }      // always drawn
else { … if (constraints.maxHeight >= 60) _timelineViewControls(), … }  // guarded
```

The populated branch already knew the row does not fit a region this short. The empty
branch drew it anyway, into the 37 px the timeline was given:

```
A RenderFlex overflowed by 9.0 pixels on the bottom.
      Column:lib/screens/editor_timeline_panel.dart:664:14
```

Which means EVERY new project opened on such a window carried a warning stripe where
its first step should be — the import button and the two "Add … track" links — because
the stripe is drawn over the bottom of the region, and the region is where the first
step lives. The empty branch now uses the same guard as its sibling. The controls are
not lost: they are in the timeline's `+` menu, which is the one place the panel's own
comment says creation lives.

**The media panel, found by the same question one panel deeper.** The tool column
holds the media library, and the library's own column is five stacked rows: the title,
the two import buttons, the search field, the count, and the sentence that says the
library is empty. At 1024x360 with a 200 % text setting the column was given 114.6 px
and the panel overflowed by 45 px — from `editor_media_library.dart:186`, over the
bottom of the box, which is exactly where the empty state's own hint sits.

A second measurement came from the other direction. At 1440x320 — a short but perfectly
ordinary desktop window — the same column was given 90.6 px and the wrapped action row
alone needed 108, so the Column overflowed by 17 px:

```
constraints: BoxConstraints(w=320.0, h=90.6)
  RenderPadding Size(320.0, 108.0)
    RenderWrap Size(304.0, 100.0)      <- two 48 px buttons, stacked
```

What the panel gives up, in order, is chosen rather than incidental:

* the **title** goes first (`maxHeight < 130`): the tool rail and the sheet's tab strip
  already name the category, while the buttons below it are the only way a file enters
  the project;
* the **search field and the count** go next (`maxHeight < 180`): they are a convenience
  over the list, and the list is what the panel is for;
* the **action row** stops wrapping and becomes one scrolling row when two lines do not
  fit, so both buttons keep their own size instead of one being pushed off the right
  edge — a control that exists and cannot be reached is worse than a taller header. A
  Row was tried first and rejected for exactly that reason;
* the **empty state** scrolls, so its sentence and its "Clear search" button never
  displace each other.

Red proofs, each by restoring the plain Column: the journey at 1024x360 fails at
`step 3 (tap) exception: {'key': 'confirm-new-project'} - A RenderFlex overflowed by 45
pixels on the bottom.`; the widget lanes report `Expected: null / Actual:
FlutterError:<A RenderFlex overflowed by 52 pixels on the bottom.>` at a 240 px panel and
`… by 172 pixels` at 320x90.6 with 200 % text.

The lesson is the one §74 taught about `OrPanel` and this section repeats about a panel's
own stack: the shapes the app is built from are where a window dimension turns into a
defect, so a lane that varies the window must visit a SCREEN, not just the shell's frame.

**Then the same question at a phone size with large text, which is a different
window.** Asking what a SHAPE draws found the two regions above; asking what a
PERSON SETTING draws found more, and none of it threw. At 320x440 with a 200 % text
setting the workspace is left 197 px by the two bars above it and the tool dock below
it, and the compact layout split those 197 as 4:2 — so the timeline got 18 px. Its
empty state then rendered its import button and two "Add … track" links BELOW its own
clip, and the journey that taps one was answered:

```
step 16 (tap) not_hittable: {'key': 'timeline-empty-add-audio'} - the centre of
{key: timeline-empty-add-audio} is covered by RenderDecoratedBox ->
RenderConstrainedBox -> RenderStack -> RenderMetaData -> RenderFlex -> RenderFlex:
tap would land on another widget and report success without acting
```

No exception, no stripe: the controls were drawn, at the right size, in the wrong
place. A lane that only watches for framework errors cannot see this, which is why it
survived every sweep since the compact layout was written.

The split is now height- and scale-aware — below 360 px tall AND above a 130 % text
setting the timeline takes two thirds, because the work is in the timeline, and the
viewer at 65 px still shows the frame. Both conditions, because a short window at a
normal setting fits the old split (a lane pins 320x440) and a tall window at 200 % has
room for both panels.

Making the viewer that small surfaced three more overflows inside it, each measured
before it was touched:

* `A RenderFlex overflowed by 20 pixels on the bottom.` from the scrub row, in a 65 px
  panel. Under 120 px the scrub row goes; the timeline's own ruler still drags the
  playhead and the readout still states where it is.
* the transport row needs ~400 px with four 44 px touch targets, a rate label and a
  readout, and drew 105 px past a 296 px panel — which put the PLAY control itself
  outside the viewer. Under 400 px wide the readout and the rate's words go; the
  buttons stay, and the rate menu keeps a 44 px square so the contact floor holds.
* the two clock labels under the ruler are 316 px wide at 200 % text, also 105 px past
  the panel. They are a second statement of numbers the ruler and the readout already
  give, so under 340 px they are not drawn.

Red proofs: the journey above fails at `step 16` on the old split, and the widget lane
reports `Expected: null / Actual: FlutterError:<A RenderFlex overflowed by 105 pixels on
the right.>` on the old viewer.

What this does NOT do: the viewer below 90 px tall drops its transport entirely, and no
lane has judged that at a window shorter than 440 px where the picture itself is under
30 px — the honest statement is that the picture is what survives, not that it is
comfortable.

**Then the surfaces a person cannot scroll out of.** Every shape so far was a
region of the shell, and a region can grow a scroll bar. A DIALOG cannot: its
actions are drawn at the bottom, its content is clipped above them, and nothing in
the frame says a field is missing.

Two were measured on the real app at 320x440 and in a widget lane across six
window/text pairs:

| dialog | window | text | overflow |
|---|---|---|---|
| sequence output | 320x440 | 100 % | `by 48 pixels on the bottom.` |
| sequence output | 320x440 | 150 % | `by 228 pixels` |
| sequence output | 320x640 | 200 % | `by 144 pixels` |
| sequence output | 640x360 | 200 % | `by 248 pixels` |
| sequence rename | 320x440 | 200 % | `by 24 pixels` |

The sequence output form is four stacked fields, and at a NORMAL text setting on
the smallest window the product supports its shutter field — the thing the form
exists for — was below the fold while its Apply button was not. The rename form
is the create form with a longer title, and that was enough.

The fix is the framework's own: `scrollable: true`. What makes it a section rather
than a one-liner is that 55 of the app's 73 `AlertDialog` sites had neither that
nor a width rule, and the two that were measured are the two somebody happened to
mount at a phone size. So the lane covers the FAMILY: it reads `lib/`, finds every
`AlertDialog` whose content is a `Column` — the shape that can outgrow a window —
and fails on any of them that does not pass `scrollable: true`. Twelve were
changed; none was argued about, because the alternative is a form whose lower half
is unreachable on the window the feature was designed for.

**The sequence panel above those dialogs had the same disease one level up**, and
the same journey found it. Its header and counts line are fixed rows above an
`Expanded` track list, so a panel shorter than both overflows before the list is
reached: at 1024x360 with a 200 % text setting the rail was given 114.6 px and
`A RenderFlex overflowed by 98 pixels on the bottom.` from
`sequence_contents_panel.dart:609` pushed the list off the bottom. The counts line
now goes below 160 px of height — the header still names the sequence and still
holds every action — and the empty state scrolls, because a sentence plus three
"Add … track" buttons needed 2 px more than a phone left it at 200 % text, which
cut off the text-track button that makes a title possible.

Red proofs: the dialog lane reports the four figures above; the panel lanes report
`… by 637 pixels on the bottom.` and `… by 127 pixels`; and
`scripts/ui_scenarios/sequence-panel-short.json` fails on the old panel at
`step 13 (tap) exception: {'text': 'Show sequence contents'} - A RenderFlex
overflowed by 98 pixels on the bottom.`

What this does NOT do: it does not measure dialogs that are taller than a window
for a reason other than a `Column` of fields (a list of a hundred rows already
scrolls by construction), and it does not judge whether the fields are in a
sensible ORDER once they scroll.

**What both have in common, and why it took three sections to reach them.** AC38's lane
compares the ARGUMENTS each mount of a widget receives, and it was the right tool for
the three defects before this one. These two are not mounts: they are single widgets
whose layout depends on a window dimension that no lane had ever varied. The repository
had four scenario lanes at 320 px wide and none at any height below 640, so "the app
fits a small window" was a claim with no measurement behind it. There are now two
lanes, one per axis of the claim: `short-window.json` walks all four destinations at
1024x300, and `short-window-compact.json` opens a project at 640x360 with 200 % text.

**Proven red on both doors**, by restoring each layout in turn:

```
# the rail
step 0 (pump) exception: None - A RenderFlex overflowed by 128 pixels on the bottom.

# the empty timeline
step 3 (tap) exception: {'key': 'confirm-new-project'} - A RenderFlex overflowed by 9.0
pixels on the bottom.
```

and in the widget lanes, `Expected: null / Actual: FlutterError:<A RenderFlex overflowed
by 128 pixels on the bottom.>` and `… by 9.0 pixels on the bottom.`

**The grid that keeps it true.** Three lanes now cover the claim from three directions and
none replaces another: `short-window.json` (1024x300, all four destinations),
`short-window-compact.json` (640x360 at 200 % text, a new project), and
`viewport-grid.json` — the four destinations at NINE window shapes from 320x440 to
1440x900, resized in one run, which is the axis no lane had varied before (the repository
had four scenario files at 320 px WIDE and none shorter than 640 px). Ten shapes were
measured one run at a time during the audit (`320x440, 320x640, 390x844, 640x360, 760x500,
800x600, 1024x300, 1024x600, 1280x720, 1440x900`, each at text 1.0 and 2.0, four
destinations apiece): every one drew no overflow stripe and no exception. The grid lane
keeps the nine that a single run can drive, because two shots at the same size in one run
are the same question twice.

**Gate status.** Debian `{ "label": "debian", "status": "passed", "commit": "0af2844f",
"seconds": 170, "skipped": [] }` and Windows `{ "label": "win11", "status": "passed",
"commit": "0af2844f", "seconds": 1382, "skipped": [] }`. macOS is **UNVERIFIED for this
revision**: the host stopped resolving (`ssh: Could not resolve hostname
m5meomeo.local: Name or service not known`) at 2026-12-07 00:04 and had not come back by
01:45, and reading `~/.ssh/config` for an address is refused by the environment's safety
net. This paragraph is the record of that gap rather than a licence to call the work
verified on three hosts.

What this does NOT do: it makes no claim about the region below 300 px tall or about
what the editor does at 280 px (its viewer and timeline share a fixed flex split, and
the strip that survives at 360 px has not been judged at 200 px); and the compact
editor at a 200 % text setting on a 360 px-tall window still cannot reach Home's New
Project button, which is below the fold rather than broken, and is a question about
that page rather than about the shell.

## 78. Full screen hid the way out behind its own transport

Full screen is the only surface in the product with no second place to look. Every
other panel this week could lose a row and still leave the person a way back: the
rail scrolls, the timeline has a `+` menu, a dialog can be dismissed. Deep in full
screen, a control that runs past the edge is simply gone.

Measured in the real app (`scripts/or_ui.py`), opening the canvas journey at
1440x900, entering full screen, and then making the window the size a phone has
at a 200 % text setting:

```
step 21 (resize) exception: None - A RenderFlex overflowed by 148 pixels on the right.
Row:editor_viewer_panel.dart:2329  constraints: BoxConstraints(0.0<=w<=288.0, 0.0<=h<=Infinity)
```

The row is three 44 px transport buttons, a flexible time readout, an end label, a
`Spacer`, a speed chip and the exit button. Four targets alone are 176 px, the
readout wants about 90, the end label about 70, the chip 51 and the exit button 44
— 436 px of content in a 288 px row, so what went over the right edge was the
close button. A person who entered full screen on a phone could not leave it.

The fix follows the rule the rest of this week's work settled on: drop what the
surface repeats before it drops what the person presses. Below 400 px of row width
the readout and the end label go — the scrubber directly above already says where
the playhead is, and the position is on the application bar behind it — and every
control stays at its 44 px touch floor. The `tight` decision reads
`MediaQuery.sizeOf(context).width`, the same figure the rest of the viewer uses,
rather than the row's own constraints, because the row is inside a `Stack` and its
constraints are the frame's, not the panel's.

Lanes: `scripts/ui_scenarios/fullscreen-phone.json` (36 steps) opens the canvas
journey at 1440x900, enters full screen, resizes to 320x440 at 200 %, and asserts
no render exception plus `fullscreen-play`, `-skip-back`, `-skip-forward`, `-close`
and the speed menu's 2× item all reachable, with `fullscreen-time-readout` absent.
Proven red by restoring the row: `step 21 (resize) exception: None - A RenderFlex
overflowed by 148 pixels on the right.` `scripts/ui_scenarios/fullscreen-short-200.json`
(1024x360 at 200 %) and `scripts/ui_scenarios/canvas-export-transport.json`
(1440x900, the lane that existed) both still pass, so the wide transport is
unchanged.

What this does NOT do: it does not measure the full-screen surface on a phone whose
window is SHORTER than 360 px, where the scrubber itself may need a tier; and it
does not judge whether the remaining buttons are in the best ORDER once two of the
five rows are gone.

## 79. The sheet that teaches the chords clipped its own last rows

The keyboard shortcut sheet is a fixed `SizedBox(width: 520, height: 460)` inside
an `AlertDialog`. Both figures are wider and taller than a phone, and neither was
ever compared against the window.

Measured in a widget lane on 2026-12-07 at 320x440 with a 200 % text setting:

```
Expected: null
  Actual: FlutterError:<A RenderFlex overflowed by 8.0 pixels on the bottom.>
  constraints: BoxConstraints(w=240.0, 0.0<=h<=392.0)
```

The overflow is the DIALOG's own column, which means the actions row — `Close` —
was drawn at the bottom of a 392 px box whose content wanted 400, so it sat on top
of the last rows of the list. The sheet is the only place a person can learn the
chords; a sheet that hides its last rows and covers them with its own button is a
reference that stops halfway.

The fix is the framework's `scrollable: true`, which caps the dialog at the screen
and wraps the content in a scroll view. Two things had to change with it:

* the body had to become a `Column` rather than a lazily built `ListView`. The
  scroll-view path asks its child for an intrinsic width, which a viewport
  answers by throwing — the first attempt with a `ListView` beside
  `scrollable: true` produced sixteen exceptions per open and never drew a frame.
* the rows had to be keyed by action PLUS an ordinal. `⇧ ←/→` and `,/.` are both
  "Step one frame", so keying by action alone gave two rows the same key and
  Flutter answered `Duplicate keys found.` on every open — a defect the fixed box
  had been hiding, because the sheet threw before it got that far.

The second one is worth stating plainly: **fixing the first defect exposed a
second**, and the duplicate key had been in the file since both bindings were
added. Nothing had ever built that list at a phone size to notice.

Lanes: `apps/or_app/test/shortcut_sheet_test.dart::the sheet fits a phone at a
large text setting` (320x440 at 200 %: no exception, every group title drawn, and
Close still closes — proven red with `… by 8.0 pixels on the bottom.`) and
`::two bindings for one action both keep their own row` (both `Step one frame`
rows carry distinct keys).
`scripts/ui_scenarios/shortcut-sheet-phone.json` walks the same shape in the
running app through the command palette; it passes on BOTH the old sheet and the
new one, because the built app pads the dialog slightly differently from a bare
`MaterialApp` in a widget lane. That journey is coverage, not proof, and the page
says so rather than counting it as verification.

What this does NOT do: it does not measure the sheet at a window SHORTER than
440 px, where even a scrolling dialog may have no room for a title, a body and an
action; and it does not shorten the list — 60 rows in eight groups is still the
whole reference, printed twice where two bindings share one action.

## 80. The wide rail's own panels had never been measured at a short window

Every panel swept this week was reached from a phone. The wide editor's tool rail
carries its own six panels built from the same column-of-fixed-rows shape, and no
lane had ever opened them in a window that was short.

One lane does now: `scripts/ui_scenarios/wide-rail-short.json`, 1024x360 at a 200 %
text setting, tapping Media, Text, Audio, Motion, Scopes and Levels in turn. It
found two defects on the first run.

**The motion panel overflowed by 34 px.** Its header is a fixed `SizedBox(height:
38)` above an `Expanded` list and a pinned action row, so a column shorter than the
fixed rows overflows before the list is reached:

```
A RenderFlex overflowed by 34 pixels on the bottom.
Column:motion_library_panel.dart:359   constraints: BoxConstraints(w=264.0, h=114.6)
```

The rail gave the panel 114.6 px. The header is the row that goes — the tab strip
directly above it already says "Motion" — and the actions stay, because they are
what a person opened the panel for. Below 160 px of height the header is not built.

**The meter drew two rows past its own edge.** Delivery levels and ceiling limits
are plain `Row`s of `TextButton`s:

```
A RenderFlex overflowed by 32 pixels on the right.
Row:meter_panel.dart:383   constraints: BoxConstraints(w=248.0, h=30.0)
A RenderFlex overflowed by 7.4 pixels on the right.
Row:meter_panel.dart:462   constraints: BoxConstraints(w=248.0, h=32.0)
```

These are the controls that set a ceiling, so the one that fell off the right edge
was `-6 dB` — a limit a person cannot choose is a limit the panel does not offer.
Both rows now scroll horizontally inside their fixed height: the buttons are not
shrunk and not dropped, and the row keeps the height it had.

Red proofs: `apps/or_app/test/motion_library_test.dart::a short rail keeps the
panel actions under the list` fails on the old panel with the header present in a
114.6 px box; `apps/or_app/test/meter_panel_test.dart::the master rows scroll
rather than draw past a narrow panel` fails with `… by 78 pixels on the right.` and
`… by 58 pixels on the right.` at 248 px. The journey itself fails on either fix
being reverted: `step 18 (tap) … by 34 pixels on the bottom.` and `step 26 (tap) …
Multiple exceptions (2)`.

What this does NOT do: it does not measure the rail's panels at a window SHORTER
than 360 px, where the panel would have no room even for its actions; and it does
not decide whether a scrolling row of buttons is the right answer on a mouse, where
a horizontal scroll has no discoverable affordance — the alternative, a `Wrap`, was
rejected because two rows of buttons inside a fixed 30 px height is the same
overflow one line lower.

## 81. Settings drew its own buttons seven hundred pixels off the panel

Settings is the destination a person reaches to install the runtime, pick a speech
model or add a companion tool. Every row in it is a paragraph with the button that
acts on the paragraph beside it, and a `Text` beside an `OutlinedButton.icon` inside
a `Row` is unbounded on both sides.

Measured 2026-12-07 in widget lanes at 320x640 and a 200 % text setting, on the two
panels `apps/or_app/lib/screens/settings_screen.dart:304` and `:313` mount:

```
A RenderFlex overflowed by 446 pixels on the right.
Row:resource_center_panel.dart:188   constraints: BoxConstraints(w=286.0, 0.0<=h<=Infinity)
A RenderFlex overflowed by 242 pixels on the right.
Row:resource_center_panel.dart:262
A RenderFlex overflowed by 116 pixels on the right.
Row:resource_center_panel.dart:523
A RenderFlex overflowed by 731 pixels on the right.
Row:external_tools_panel.dart:664    constraints: BoxConstraints(w=286.0, 0.0<=h<=Infinity)
```

Four separate causes, and the first one is the least obvious: the runtime line was a
bare `Text` in a `Row` with a spinner, so at that scale the sentence was four
hundred pixels wider than the panel and there was no place for it to wrap.
`OutlinedButton.icon` around two words is 300+ px at 200 %, which is why the update
row and the speech-models row could not hold a button beside their words at all —
and the companion summary's own count was the row that went 731 px over.

The fixes keep the rule the rest of this week used — the words stay, the ACTION
moves rather than shrinking or disappearing:

* `_WordsWithAction` in `resource_center_panel.dart` puts the button under the
  paragraph below 460 px of row and keeps the side-by-side shape above it. Both the
  update block and `_ResourceRow` use it, so the two rows cannot drift apart.
* the runtime sentence and the companion `_Loading` sentence are `Flexible`.
* the companion summary is a `LayoutBuilder` that stacks "Check all" under the
  count below 460 px. A `Flexible` around the count alone still left 2.9 px over,
  because the button cannot shrink — worth recording, because the obvious fix was
  not enough.
* the per-row "check again" icon is not drawn below 560 px: the panel's own "Check
  all" does the same job for every row, so it is the convenience that goes.
* the tool's name and its state word became a `Wrap`. At 200 % the state alone was
  77 px wider than the 176 px it had, so the name was ellipsised to `B…`; a `Wrap`
  puts the state under the name and both stay whole.

Proven red by restoring each file: `resource_center_test.dart` reports the 446/105/
232 px lengths and `external_tools_panel_test.dart` reports 731/674/8.6/77 px. Both
new lanes are at 320x640 with a 200 % text setting, and both assert the full button
LABEL as well as the absence of an exception, because a fix that shortened the label
to "Check" would pass an exception-only check and lose the words.

What this does NOT do: it does not measure Settings below 320 px wide, where a
`Wrap`'s runs may themselves be too tall for the row's minimum height; and it does
not shorten any of the paragraphs — the panel still explains itself in full, which
is what makes it 731 px wide at 200 % in the first place.

## 82. Two more panels in the same shape, and one control that was as wide as its longest item

Section 81 fixed four rows of Settings. Asking the same question of the rest of the
app found the same shape twice more, and a different cause behind a third.

**`_SetupRow` in `runtime_setup_panel.dart`** was a `Row` of an icon, an `Expanded`
paragraph and a button — the exact shape `_WordsWithAction` exists for. At 320 wide
with a 200 % text setting the rows drew `A RenderFlex overflowed by 540 pixels on the
right.` and `768 pixels` (`runtime_setup_panel.dart:514`, `constraints w=286.0`). The
private helper from section 81 moved to `apps/or_app/lib/widgets/or_widgets.dart` as
`OrWordsWithAction` and both files use it, so the third and fourth copies of this row
cannot drift.

**A `DropdownButtonFormField` without `isExpanded` is as wide as its widest item.**
The engine picker offered "Custom OpenAI-compatible server", and at 200 % that one
item drew `A RenderFlex overflowed by 891 pixels on the right.` inside a 230 px field
(`runtime_setup_panel.dart:404`). Four `DropdownButtonFormField`s in the tree lacked
the flag — the engine picker, both `music_dialog.dart` pickers and the user-asset kind
picker — and the other twenty-one already had it, which is how an omission like this
survives: the shape was known and applied by hand.

**`UserAssetPanel` had it in two places.** The header's trailing group (a count badge
and "Add a file") overflowed by 34 px in a 290 px box (`user_asset_panel.dart:174`),
so the only way to put a file of your own into the library was drawn past the panel's
edge; it is a `Wrap` now. And each row put three badges and a `Remove` button beside a
name, a summary and a digest — `A RenderFlex overflowed by 863 pixels on the right.`
in a 286 px box (`user_asset_panel.dart:286`). The facts move UNDER the words below
520 px of row, and every badge keeps its whole sentence: "Not for paid videos"
shortened would be a licence claim lost.

Red proofs, one per file: `runtime_setup_panel_test.dart` reports `518`, `735` and
`739 px on the right`; `user_asset_panel_test.dart` reports `34` and `863 px`.

What this does NOT do: it does not sweep every remaining `Row` in the app for the same
shape — the scanner used here looks for a `Text` in a `Row` with no `Flexible`, which
finds the obvious cases and would miss one whose text is short today and long in
another language; and it does not translate anything, so every length quoted here is
an English one.

## 83. The Projects list drew "Reading the workspace…" past its own edge

The scanner from section 82 (a `Text` inside a `Row` with no `Flexible`) walked the
whole app: 37 rows carry that shape. Probing them at 320 wide with a 200 % text
setting found exactly one that overflows with its real content — the others are
short words beside a control, or already inside an `Expanded`.

The one that overflows is the sentence a person watches while the Projects list scans
a folder:

```
A RenderFlex overflowed by 224 pixels on the right.
Row:apps/or_app/lib/screens/workspace_panel.dart:131:16
```

A spinner, a gap, and `Text('Reading the workspace…')` — no writer, no bound, no
second place the sentence could be. It is `Flexible` now, which is the whole fix.

Worth stating because it is the fifth instance of one shape this week: the app is
full of rows that assume a word is as short as the word chosen when the row was
written. The scanner that finds them is thirty lines of Python over `apps/or_app/lib`,
and it is NOT a lane — `apps/or_app/test/gateway_contract_test.dart` shows what a
source-scanning lane costs to keep honest (it caught its own source twice), so the
question of turning this scan into one is recorded as open rather than answered.

Red proof: `apps/or_app/test/workspace_panel_test.dart::the reading line fits a phone
at 200 % text` fails on the old row with `Expected: null / Actual:
FlutterError:<A RenderFlex overflowed by 224 pixels on the right.>`.

What this does NOT do: the other 36 rows the scanner names were checked by hand at
one size and one text scale and none of them overflowed, which is a weaker statement
than a lane would make — a row whose text is short in English and long in another
language would pass this sweep and fail for a user.

## 84. The asset catalogue drew its licence and its add button off the panel

`_AssetRow` in `asset_catalog_panel.dart` was the same shape section 82 made a shared
widget for — words, then a licence badge and `Add to project` beside them — but it had
been written before that helper existed, so it kept its own hand-spelled `Row`.

Measured 2026-12-07 in a widget lane at 320 wide with a 200 % text setting:

```
A RenderFlex overflowed by 496 pixels on the right.
Row:apps/or_app/lib/screens/asset_catalog_panel.dart:251:16
```

The two controls that let a person ACT on an entry — the licence in shipping words and
the button that puts the file in the project — were drawn five hundred pixels off
their own panel. Both moved under the words; nothing shrank and nothing was dropped.

The lane asserts both are still drawn AND that the words survive (`Paid videos OK`,
`Add to project`), because a fix that had shortened either label would pass an
exception-only check. Proven red by restoring the row: `… by 469 pixels on the right.`

Worth recording as a pattern rather than a defect: **the same omission appeared six
times in two days** (sections 81 to 84 and the two it shares with 79 and 82), always in
a row written before the shared helper, and always in a panel nobody had opened at a
phone width with large text. `OrWordsWithAction` is now the answer inside the app; what
is still missing is anything that would CATCH a new row written the old way.

## 85. The voiceover dialog drew its local-server controls past its own edge

`VoiceoverDialog`'s local-server branch is where a person points the app at a local
speech server, picks a clip to clone and enrols the voice. Five controls sat in `Row`s
beside their own labels. Measured 2026-12-07 in a widget lane at 320 wide with a 200 %
text setting:

```
A RenderFlex overflowed by 9.6 pixels on the right.    voiceover_dialog.dart:1090
A RenderFlex overflowed by 378 pixels on the right.    voiceover_dialog.dart:1220
A RenderFlex overflowed by 124 pixels on the right.    voiceover_dialog.dart:1277
```

`Connect`, `Choose clip…`/`Record…` and `Enrol voice` were drawn past the dialog's
edge, and the cloud branch's "Loading … voices…" sentence had the same shape (a bare
`Text` beside a spinner) and is `Flexible` now. The three rows use
`OrWordsWithAction` — the same helper sections 81–84 introduced — so the buttons move
under the fields below 460 px of row and no label is shortened.

Red proof: `apps/or_app/test/voiceover_dialog_source_test.dart::a phone at 200 % text
keeps the local server controls` reports `… by 358 pixels on the right.` and
`… by 117 pixels on the right.` against the old rows, and asserts every one of the six
local-branch keys is still drawn.

What this does NOT do: the cloud branch's own picker and the narration-settings dialog
mounted from here were not probed at this size; only the local branch and its loading
sentence were measured.

## 86. The record dialog put the button that starts the take below its own frame

`RecordVoiceDialog` is the surface a person uses to make a narration sample: a
48 kHz take, previewed, then kept as media or as a reference clip. Its content was a
bare `Column` inside a `SizedBox` — no scroll view and no `scrollable` on the
`AlertDialog` — so nothing could move when the content was taller than the dialog.

Measured 2026-12-07 in a widget lane at 320 wide with a 200 % text setting:
`A RenderFlex overflowed by 24 pixels on the bottom.`, and with the view laid out
without a phone's inset padding the same column ran 930 px past its box. The control
that starts the take was below the frame with nothing to scroll to it.

Fixes, both inside the dialog: `scrollable: true`, and the two take buttons moved from
a centred `Row` into a `Wrap` — at 200 % text `Start recording` + `Play` are 250 px
wider than the row they sat in, and a centred `Row` draws the second one past the edge
where, again, nothing can scroll sideways.

Red proof: `apps/or_app/test/voice_recorder_test.dart::a phone at 200 % text keeps the
record button on the dialog` fails on the old dialog with
`Expected: null / Actual: FlutterError:<A RenderFlex overflowed by 24 pixels on the
bottom.>`, and it does not merely check that the widget exists — it scrolls the button
into view and presses it, because a lane that only checks existence passes with the
button laid out under the dialog's frame.

**The scanner behind this and section 85** (`/tmp/scan_dialogs.py`) reads every
`AlertDialog` in `apps/or_app/lib`, takes its `content:` argument, and flags the ones
whose content contains a `Column(` but neither a `SingleChildScrollView` nor a
`ListView`, and whose `scrollable` is absent or not `true`. It reports **73 sites, 5
flagged** — `clip_stagger.dart:127`, `editor_timeline_dialogs.dart:83`,
`media_provenance_dialog.dart:36`, `app_shell.dart:7325`, `app_shell.dart:9526`. Three
of those five were probed at 320x440, 320x640 and 1024x360 with 200 % text and NONE
overflowed (the stagger dialog, the clip-speed dialog, and a fourth that refused to
mount without a bridge), so the scan names suspects, not defects; the unprobed two are
`media_provenance_dialog.dart:36` and `app_shell.dart:9526`
(`_ExportFrameRateDialog`, which already carries `scrollable: true` at `:9646` per the
2026-11-14 measurement quoted in its own comment).

## 87. The reveal button on a saved export was drawn past the message

`OrSnackBar` is the one transient message surface, and the export completion message
is the one that carries an action: the host's reveal label (`Show in Explorer` on
Windows, `Show in Finder` on macOS, `Show in Files` on Linux). The action was passed
through `SnackBar.action`, which Material draws on the message's own row.

Measured 2026-12-07 in a widget lane at 320 wide with a 200 % text setting, one label
at a time:

```
Show in Explorer   A RenderFlex overflowed by 306 pixels on the right.
Show in Finder     A RenderFlex overflowed by 195 pixels on the right.
Show in Files      A RenderFlex overflowed by 165 pixels on the right.
Reveal             A RenderFlex overflowed by 5.3 pixels on the right.
```

The row was `Size(274.0, 48.0)` with `mainAxisAlignment: end`. So the label the HOST
chooses decided whether the control was readable, and the longest label failed by six
times the row's own height budget.

**The framework's own escape hatch does not work here.** `SnackBar.actionOverflowThreshold`
is documented as the point where the action moves to its own row, and setting it to
`0.0` (every action overflows) changed nothing: the same 306 px, from the same render
object. The framework's estimate counts the close button's 48 px tap target as 24 px
(`snack_bar.dart`, `actionAndIconWidth` uses `iconButton?.iconSize`), which is exactly
the kind of near-miss that a threshold cannot fix — the estimate says the row fits and
the layout disagrees.

The fix moves the action INSIDE the content, which the framework hands to an
`Expanded`: a `Column(mainAxisSize: min, crossAxisAlignment: start)` holding the message
(2 lines, ellipsis, unchanged) and, when there is an action, a zero-padding `TextButton`
keyed `or-snackbar-action`. After the fix every one of the four labels measures 0 px.

Red proof: `apps/or_app/test/widget_test.dart::a snackbar action stays readable on a
phone at 200 % text` walks all four labels and asserts no exception, the label's own
text on screen, AND the message text still present — a fix that dropped the message to
make room would pass an exception-only check. Against the old bar it reports
`Actual: FlutterError:<A RenderFlex overflowed by 306 pixels on the right.>`

Not done: no journey lane. The message appears only when a real export finishes, so a
scenario would need a full export per label; the widget lane covers the geometry, which
is what the defect was.

## 88. The cloud voice settings drew Save, Test and Create personal voice past the panel

`CloudVoiceSettingsPanel` is the only surface where a person pastes a provider key,
tests it, removes it, and creates a personal voice. Two of its rows put a text field or
a status sentence beside the buttons that act on them. Measured 2026-12-07 in a widget
lane at 320 wide with a 200 % text setting:

```
A RenderFlex overflowed by 6.0 pixels on the right.    cloud_voice_settings_panel.dart:358  (twice)
A RenderFlex overflowed by 326 pixels on the right.    cloud_voice_settings_panel.dart:485
```

`Save`, `Test` and `Remove` sat beside the key field, and `Create personal voice` beside
its own status sentence, so the second overflow drew that button 326 px past the panel —
the whole reason the panel exists, unreachable on a phone.

Both rows became `OrWordsWithAction` (the helper sections 81–87 introduced): the words
in the field/status slot, the buttons in a `Wrap` as the action, `gap: OrSpacing.x2`.
Nothing was shortened and nothing was dropped, and the status sentence is still keyed
`cloud-voice-clone-status` — it is simply blank while there is nothing to say instead of
being left out of the layout.

Red proof: `apps/or_app/test/cloud_voice_service_test.dart::a phone at 200 % text keeps
the key and voice controls` reports all three old overflows
(`Actual: 'Multiple exceptions (3) were detected…'`) and asserts the key field,
`cloud-voice-save-elevenlabs`, `cloud-voice-test-elevenlabs` and
`cloud-voice-clone-create` are still drawn.

## 89. The shared words-with-action row gave its action unlimited width

`OrWordsWithAction` — the shape sections 81–88 kept applying — laid the action out as a
plain non-flex child of a `Row`. Flutter gives such a child `BoxConstraints` with
`maxWidth: infinity`, so a `Wrap` of buttons inside it never wrapped and a `Column` of a
progress bar plus a sentence sized to its widest child: the or-helper was bug-free at
320 wide and wrong at 1024x360, where the speech-runtime row's numbers were drawn
`A RenderFlex overflowed by 27 pixels on the right.` (measured 2026-12-07 through
`apps/or_app/test/runtime_setup_panel_test.dart`; the probe that first saw it, mounting
panels at three window shapes with a 200 % text setting, measured 60 px with a slightly
different fake service).

The fix caps the action at `_actionShare = 0.55` of the row's own width with a
`ConstrainedBox`, so the action's content wraps to the space it really has. The row
keeps the same shape above `stackBelow`; nothing is dropped, and a 320-wide window is
unaffected because the stacking branch already handled it.

Red proof: `apps/or_app/test/runtime_setup_panel_test.dart::a short wide window keeps
the runtime numbers inside the row` reports
`Expected: null / Actual: FlutterError:<A RenderFlex overflowed by 27 pixels on the
right.>` against the uncapped helper.

Two probe results were REJECTED rather than fixed, and are recorded so the next person
does not repeat them:
- `NarrationSettingsDialog` appeared to overflow by 34 px at 320 wide — but only when the
  dialog was mounted as a body child inside a `SingleChildScrollView`. Opened through
  `showDialog`, which is how both call sites use it
  (`apps/or_app/lib/screens/settings_screen.dart:167`,
  `apps/or_app/lib/production/voiceover_dialog.dart:643`), it is clean at every probed
  shape. The apparent defect was the probe.
- `VoiceoverDialog` opened through `showDialog` at 320x640, 320x440 and 1024x360 with a
  200 % text setting is clean after section 85.

## 90. Two Library rows computed a file size with two copies of one rule

The Library draws the bundled catalogue (`apps/or_app/lib/screens/asset_catalog_panel.dart`)
and the files the person added (`apps/or_app/lib/screens/user_asset_panel.dart`) in two
panels a scroll apart, and each carried its own private `_sizeLabel(int)` — the same
four lines, transcribed. The size is the fact a person compares against the file on
disk, and two transcriptions of a rounding rule are one edit away from disagreeing.

Both now call `apps/or_app/lib/support/byte_size.dart::byteSizeLabel`, which keeps the
spelling the app already showed (`kB`, `MB`, `GB`, one decimal above a kilobyte) so no
row's words changed. Lane: `apps/or_app/test/byte_size_test.dart` pins the boundaries
(1023 bytes, 1 kB, 5804 → `6 kB`, 1536 KiB → `1.5 MB`, 3.5 GB), and the two panels'
existing lanes (`asset_catalog_panel_test.dart`'s `startsWith('66 kB · sha256 ')`,
`user_asset_panel_test.dart`) still pass unchanged.

**Deliberately NOT unified, and why.** Three other rules stay where they are, and the
disagreement is written down instead of refactored under a lane that pins their words:
`apps/or_app/lib/updates/system_check.dart::formatBytes` (RAM and disk: `B`/`KB`/`MB`/
`GB`/`TB`, whole units at and above ten, pinned by
`apps/or_app/test/system_check_test.dart` as `1.0 KB`, `1.5 KB`, `16 GB`), the download
rows (`apps/or_app/lib/updates/resource_center_panel.dart:330-331` and
`apps/or_app/lib/updates/runtime_setup_panel.dart:265-266` say `MiB`), and the export
estimate `_AppShellState.formatByteSize` (`apps/or_app/lib/shell/app_shell.dart:5751`,
`BigInt`, `kB`/`MB`/`GB`, pinned by
`apps/or_app/test/widget_test.dart::…` through `export-size-estimate`). Three spellings
in one app is a real finding, but they are three different questions — installed memory,
a download's progress, and a bound on an encode — and merging them would change wording
people read today.

## 91. The same refusal was written down three times, in two voices

`apps/or_app/lib/shell/app_shell.dart`'s `_runProjectAction` intercepted three error codes
with hand-written sentences before falling through to `projectErrorMessage`:

```
'MEDIA_NOT_FOUND'  -> 'The selected media file could not be found. Check that the source still exists.'
'NOTHING_TO_UNDO'  -> 'Nothing to undo. This project has no earlier change in this session.'
'NOTHING_TO_REDO'  -> 'Nothing to redo. Undo a change first.'
```

**`MEDIA_NOT_FOUND` printed `SOURCE_NOT_FOUND`'s sentence.** That sentence is about a
FILE that went missing (`apps/or_app/lib/project/project_error_message.dart:455`), while
the mapper already had one for this code: "That item is no longer in this project. Refresh
the library to see what it holds." A relink aimed at a media id the project no longer
holds therefore told the person to check a source path, about an item that is not in the
project at all.

**The other two had already drifted.**
`apps/or_app/lib/project/project_error_message.dart:375-378` owns
`There is nothing to undo: this project has no change behind it yet.` and
`There is nothing to redo: nothing has been undone since the last edit.` — so the shell's
`Nothing to undo. This project has no earlier change in this session.` was a second
answer to the same question, and neither surface could show the other's words.

None of the three had a lane: nothing pinned the shell's sentences, and no journey reached
an undo on an unchanged project. The branch is deleted; every code except
`REVISION_CONFLICT` now goes through the mapper, which is where a code's words live.

Lane: `apps/or_app/test/widget_test.dart::undoing nothing says the same thing from every
surface` runs both palette actions on a project with no edits and asserts the mapper's
sentence appears, and that the shell's second wording does not. **Proven red** against the
old branch: `Expected: exactly one matching candidate / Actual: _TextWidgetFinder:<Found 0
widgets with text "There is nothing to undo: this project has no change behind it yet."` —
i.e. the palette said the other thing.

**Also unified, found by the same scan.** Two more sentences were written twice:
`projectSyncFailedSentence` (the save that reached the device but not the document — the
platform channel's `PROJECT_SYNC_FAILED` map plus two catch-alls in the shell) and
`exportLocationUnavailableSentence` (the cancelled export location — the shell's export
path and the illustration dialog's own status line). Both now live in
`apps/or_app/lib/project/project_file_picker.dart` beside the picker that raises them and
are imported by both surfaces. No wording changed.

The scan itself: 1 537 distinct string literals of 40–140 characters in
`apps/or_app/lib`, of which 11 appear in more than one file. That is the whole list, so
the next person does not have to run it again.

## 92. The densest panel in the app drew four rows past its own edge at 200 % text

The inspector is where a clip's grade, mask, chroma key, curves and audio all
live, and it had never been opened at a large text setting. Measured 2026-12-07
in a widget lane that mounts `EditorInspectorPanel` at 304 px wide with a 200 %
text setting and scrolls it from top to bottom — the width Settings and the rail
give it, not a comfortable one:

```
A RenderFlex overflowed by 31 pixels on the right.   Row:lib/screens/editor_inspector_panel.dart:2621  (COLOUR WHEELS header)
A RenderFlex overflowed by 49 pixels on the right.   Row:lib/screens/curve_editor.dart:292            (each curve editor's footer, four times)
A RenderFlex overflowed by 47 pixels on the right.   Row:lib/screens/effect_browser_panel.dart:497    (SAVED LOOKS header)
```

All three are the same mistake in three files: a heading, a value and a button
on one row, held apart by `const Spacer()` or `Expanded`, which cannot give space
back to a `Text` or a `TextButton` that wants its natural width. `Spacer` takes
the LEFTOVER; when there is no leftover the row overflows.

Fixes:

- `apps/or_app/lib/screens/editor_inspector_panel.dart` — the `COLOUR WHEELS`
  header, and the four headers written the same way (`_wheel`'s zone label,
  `CORNERS`, `MASK`, `CHROMA KEY`), now put the label in
  `Flexible(child: Text(…, overflow: TextOverflow.ellipsis))`, so the label
  yields before the row does. Each of the five carried the same `const Spacer()`.
- `apps/or_app/lib/screens/curve_editor.dart` — the footer ("N points" +
  `Straighten`) became a `Wrap` with centres aligned, so the button drops under
  the count instead of hanging off the control. The control's width is fixed at
  240 px by design (a `Column` stretches, and a control that LOOKED 240 px wide
  had a 304 px hit box), so the footer has to wrap rather than grow.
- `apps/or_app/lib/screens/effect_browser_panel.dart` — the `SAVED LOOKS` header
  uses `OrWordsWithAction`, the shared shape for a sentence beside an action, and
  imports `lib/widgets/or_widgets.dart` for it.

Lane: `apps/or_app/test/inspector_scale_test.dart::no inspector row draws past the
panel at 200 % text`. **Proven red** by restoring all three files from HEAD:
`Actual: ['overflowed by 206 pixels on the right @ Row:…/editor_inspector_panel.dart:2621', 'overflowed by 1.3 pixels … :2425', 'overflowed by 46 pixels … :2425', 'overflowed by 49 pixels … curve_editor.dart:292', …]`.

**Two more rows, found by a widget probe over `SettingsScreen`** (every
`SettingsSection` at 320x640, 320x440 and 1440x900, 200 % text):

```
A RenderFlex overflowed by 2270 pixels on the right.  Row:lib/screens/settings_screen.dart:288  (`Reading this installation…` beside a 16 px spinner, 254 px panel)
A RenderFlex overflowed by 2654 pixels on the right.  Row:lib/screens/settings_screen.dart:688  (`Loading Rust core diagnostics…`, same shape)
A RenderFlex overflowed by 34 pixels on the right.    Row:lib/production/cloud_voice_settings_panel.dart:431 (`WAV sample path` field beside `Choose…`, 202 px column)
```

The first two now wrap their sentence in `Flexible`; the third uses
`OrWordsWithAction`. Lanes:
`apps/or_app/test/settings_screen_test.dart::the resources placeholder fits a
phone at 200 % text` and `::the diagnostics placeholder fits a phone at 200 %
text` (both proven red: `Actual: ['overflowed by 509 pixels on the right @ …',
'overflowed by 622 pixels on the right @ …']`), and
`apps/or_app/test/cloud_voice_service_test.dart::a phone at 200 % text keeps the
key and voice controls` extended to the sample row and mounted in Settings' real
254 px column (proven red: `Actual: FlutterError:<A RenderFlex overflowed by 34
pixels on the right.>`).

**One more, found by probing the automation graph the same way:**
`apps/or_app/lib/screens/automation_editor.dart`'s header put a label, a count and
`Clear` on one row inside the control's fixed width (the graph's width, because a
`Column` would stretch it to the panel), held apart by `const Spacer()`:
`A RenderFlex overflowed by 55 pixels on the right.` at 304 px wide with 200 %
text. The row is now a `Wrap`, so `Clear` drops under the count. Lane:
`apps/or_app/test/automation_editor_test.dart::the header wraps rather than
drawing past the graph` (**proven red** with `Actual: FlutterError:<A RenderFlex
overflowed by 46 pixels on the right.>`).

**A measurement lesson that cost three attempts.** The cloud voice lane had been
green since the earlier §88 fix because it mounted the panel edge to edge on a
320 px window; the panel in Settings lives in a 254 px column (gutter plus a 46 px
section padding), and at that width the sample row overflowed. A probe has to
reproduce the CONTAINER the app gives a widget, or it measures a surface nobody
sees. The same applied to the settings lanes: `SettingsScreen` needs `Scaffold`
(its section buttons are `InkWell`s) and a gateway whose `appInfo`, `health` and
`capabilities` never complete, or the sections leave their placeholder before the
row can be judged.

## 93. The motion scene editor could not be used on a phone at all

The expanded scene editor puts the canvas and its properties beside each other.
The properties column is a FIXED 260 px — a scene's layer list and its numbers are
unreadable narrower — so the pair needs about 720 px before anything wraps. Below
that the dialog did not wrap: it drew its properties panel past its own edge.

Measured 2026-12-07 in the real dialog at a 320 px window with a 200 % text
setting:

```
A RenderFlex overflowed by 16 pixels on the right.  Row:lib/motion/motion_scene_editor.dart:1700  (canvas beside properties)
A RenderFlex overflowed by 576 pixels on the right. Row:lib/motion/motion_scene_editor.dart:1722  (Add text / Add from library / select all)
```

The second number appeared once the first was fixed, which is what made this one
worth chasing: the outer row hid an action row that was three times its own width.
Neither could be scrolled to, so a person editing a scene on a phone could not
reach the properties of anything they selected.

Fixes in `apps/or_app/lib/motion/motion_scene_editor.dart`:

- the canvas-and-properties row is now a `LayoutBuilder` with
  `final side = constraints.maxWidth < 720;`: below 720 the two stack inside one
  `SingleChildScrollView`, above it they sit side by side exactly as before;
- the canvas's own action row became a `Wrap` (`spacing: OrSpacing.x2`,
  `runSpacing: OrSpacing.x1`), so `Add from library` and select-all drop to the
  next line rather than hanging 576 px out.

The threshold is measured against the row's own width, not the window's, because
the dialog's `insetPadding` and the 260 px column are both subtracted from it.

Lane: `apps/or_app/test/motion_library_test.dart::the expanded editor fits a phone
at 200 % text` (320x640, 200 %, opens the expanded editor through
`motion-scene-expand`, asserts no overflow and that `motion-editor-add-text`,
`motion-editor-add-asset`, `motion-editor-select-all` and `motion-editor-close`
are all still drawn). **Proven red** against HEAD: `Actual: ['overflowed by 16
pixels on the right @ Row:…/motion_scene_editor.dart:1700']`.

## 94. A companion tool's record was the part of its own dialog that fell off

`showMediaProvenanceDialog` is the answer to "where did this file come from": it
lists the source project, the scene or manifest, the result file, the command and
the record. Every one of those is a PATH, and a path wraps to two or three lines
at a large text setting — but the dialog was an `AlertDialog` whose content was a
`Column` with no scroll view and no `scrollable` flag.

Found by the 200 %-text sweep of every journey: `companion-provenance` at
1440x900,

```
A RenderFlex overflowed by 185 pixels on the bottom.  AlertDialog:lib/screens/media_provenance_dialog.dart:36
```

and `companion-lottie`, the same dialog reached from a different tool,
`A RenderFlex overflowed by 30 pixels on the bottom.` The record a person is meant
to be able to CHECK was the part drawn past the dialog, and there was nothing to
scroll.

Fix: `scrollable: true` on the `AlertDialog` in
`apps/or_app/lib/screens/media_provenance_dialog.dart`.

Lane: `apps/or_app/test/media_provenance_row_test.dart::the origin dialog fits a
phone at 200 % text` — 320x440 at 200 %, opens the dialog through the row's menu,
asserts no overflow and that every one of `media-provenance-source-project`,
`-manifest`, `-command` and `-record` can be scrolled to, with the Close action
still drawn. **Proven red** against HEAD at that size: `Actual: ['overflowed by
192 pixels on the bottom @ AlertDialog:…/media_provenance_dialog.dart:36']`.

A measurement note worth keeping: the same lane at 320x640 passed against the
unfixed dialog, because a taller window gives the column the room it wants. The
overflow needs BOTH a narrow window and a short one, which is why the sweep found
it at a 1440x900 window with 200 % text rather than in any existing lane.

## 95. The lane that judged every dialog was reading less than half of them

`apps/or_app/test/dialog_fit_test.dart` has a scan that fails any `AlertDialog`
whose `content:` is a `Column` without `scrollable: true` or a scroll view. It
matched the literal text `content:\s*Column\(`, so it only saw the dialogs that
pass their column as the first thing after `content:`. Of the 44 dialogs that
stack fields, 37 wrap the column in a `SizedBox`, a `ConstrainedBox` or a
`Padding` first — and none of those were judged.

That is exactly how §94 got through: `media_provenance_dialog.dart` wraps its
column in `SizedBox(width: OrDialogSizes.width(context, 460))` and drew a
companion record 185 px past its own bottom at a 200 % text setting with this
lane green.

The scan now reads the whole `content:` argument (`content:` up to `actions:`) and
only then asks whether a `Column` is inside, whether the dialog is `scrollable`,
and whether a scroll view is already in the body. It reports the dialogs it has
not yet fixed with their shape:

```
lib/screens/editor_timeline_dialogs.dart:83 (wrapped Column, no scroll)
lib/screens/clip_stagger.dart:127 (wrapped Column, no scroll)
lib/shell/app_shell.dart:5142 (wrapped Column, no scroll)
lib/shell/app_shell.dart:7312 (wrapped Column, no scroll)
lib/shell/app_shell.dart:9513 (wrapped Column, no scroll)
```

Five, not the thirty-seven the arithmetic above suggests, because 32 of the 44
already carry `scrollable: true` or a scroll view in the body — the scan had been
congratulating itself on a family it could not see, while the five it could not
see were the untested ones.

All five now scroll: the clip speed form (`Clip speed`), the stagger form (a delay
field per clip, so its height follows the selection), the speech-model picker (a
paragraph, an optional warning and a bounded model list), the clip volume dialog
(value, slider, quiet-until line) and the export frame-rate form (two paragraphs
and six rate chips, whose explanation is the reason the dialog exists). The floor
in the lane rose from `stacked > 8` to `stacked > 30` so a reader that stops
finding dialogs cannot pass, and the offender message now says which SHAPE it
found — `bare Column` or `wrapped Column` — because the second one is what the
old scan could not detect.

Verified: `flutter test test/dialog_fit_test.dart` (3 lanes) green,
`scripts/ui_scenarios/clip-speed.json` and
`scripts/ui_scenarios/speech-model-manager.json` both PASS, Dart suite
`+1248 ~6: All tests passed!`.

## 96. The export question asked on a phone: not reproduced, and now walked every gate

Section 92's "What was not done" left one item open: an 11 px overflow reported from
the export dialog's action bar at 320 wide with a 200 % text setting, where
`Continue` was "clipped so the last step of an export could not be read or
pressed". Two attempts to change the dialog's `actions:` changed nothing, so the
entry named the wrong suspect and the failing journey was deleted rather than
committed red.

Measured again 2026-12-07 at `c0048a02`, with a lane that walks the whole job
instead of only opening the dialog — `scripts/ui_scenarios/export-phone-200.json`:

1. a project with a clip on `V1`, saved;
2. `resize` to 320x440 at `text_scale: 2.0`;
3. `export-project`, wait for `Export video`;
4. **`Continue` tapped — and the encode runs to completion**, because the lane then
   waits for the receipt sentence `Exported export.mp4` and for the snackbar's own
   action (`or-snackbar-action`, §87);
5. `RESULT: OR_UI=PASS`, and `grep -c overflowed apps/or_app/build/ui-harness/run.log`
   answers `0`.

So the 11 px is **not reproduced at this revision**, and the honest record is:
not fixed on the strength of a cause nobody identified, but now measured on every
gate. Two things changed under it since the report: the export dialog's profile
list is the `scrollable` shape every stacked dialog now uses (§95), and the
snackbar action moved inside its content (§87). Either could have been the row the
old journey saw, and neither was proven to be.

What the lane pins that the deleted one did not: that the LAST step of an export is
reachable on a phone at 200 % text **and that pressing it produces a file**. A lane
that only asserts `Continue` is drawn would pass with the button under the dialog,
which is the failure the original report described.

A harness fact this cost: `expect` with a bare `label_regex` is read as a TEXT
selector (`_selector` in `apps/or_app/integration_test/or_ui_scenario_test.dart`
collects inline keys from the step, and only `key`/`key_regex`/`label`/`label_regex`/
`text`/`role` reach it — a step that carries BOTH `label_regex` and `key` silently
uses one of them), so a semantics sentence must be waited for with `wait_label`,
and a `wait` needs literal visible text. The transient `Export complete` line is
folded into a tooltip at a phone width by design
(`apps/or_app/lib/shell/app_top_bar.dart`: "Only a phone-width bar folds it into the
tooltip"), which is why this lane waits for the receipt instead.

## 97. The motion library showed four starters and not one asset at 200 % text

Found by the 200 %-text sweep (`/tmp/mk200.py` copying every scenario at a width of
900 or more with `text_scale: 2.0`), which reported:

```
motion-library      :: FAIL  step 9 (wait) timeout: {'text': 'mountain'} - text "mountain" never appeared within 30000ms
motion-scene-edit   :: FAIL  step 9 (wait) timeout: {'text': 'mountain'} - ...
```

Neither failure was an overflow, which is why no earlier sweep found them: the panel
fits its box, it just spends the whole box on four chips. Measured through a
tree dump at 1440x900 with a 200 % text setting: the starter strip
(`apps/or_app/lib/motion/motion_library_panel.dart` `_starterList()`) occupied
`top: 186, height: 147` — 306 px of the list's 323 px viewport — because its `Wrap`
laid the four chips out ONE PER ROW at that scale. Below it the search field
(44 px) and the nine category chips (40 px each, three per row) filled the rest, so
the first asset card sat at `top: 621` inside a viewport that ended at 502. The
library a person had just opened showed four starters and not one asset.

Two changes:

- The strip is ONE sideways-scrolling row when
  `MediaQuery.textScalerOf(context).scale(1) >= 1.6` (keyed
  `motion-starter-strip`), and the `Wrap` it grew out of is kept for the ordinary
  scale. The chips are one `_starterChip(starter)` helper so both layouts draw the
  same control. Cost at 200 %: the strip is 147 px tall instead of 306.
- The asset list is keyed `motion-library-scroll`, so a lane can scroll the
  library rather than guessing at a drag target.

Lanes: `apps/or_app/test/motion_library_test.dart::a phone at 200 % text keeps the
assets below the starters` (340x520 at `TextScaler.linear(2)`: no exception, the
strip key exists, its height is under 160 px, and the first asset is reachable after
one drag) — **proven red** by restoring the `Wrap` →
`Actual: 'Multiple exceptions (2) were detected during the running of the current test'`;
and two 1440x900 journeys at `text_scale: 2.0` —
`scripts/ui_scenarios/motion-library-text-200.json` (the library alone) and
`scripts/ui_scenarios/motion-scene-edit-text-200.json` (the library plus the scene
editor: import an image, check the strip, add to the scene, materialise, insert).
Both are **proven red** by forcing `largeText = false` →
`step 9 (expect) not_found: {'key': 'motion-starter-strip'}`. The second one also
covers section 93's editor fix at this scale, which no lane reached before.

The un-scaled `scripts/ui_scenarios/motion-library.json` still PASSES, which is the
point: the strip only changes where it has to.

A lesson about a lane that scrolls: the first version of this journey reached
`mountain` by dragging the panel and it PASSED with `largeText = false` — a drag can
land anywhere, including past the starters. It now asserts the strip's own key
FIRST and scrolls `motion-library-scroll` afterwards, so the layout is what the lane
checks rather than the drag's luck.

## 98. A message about a failed import covered the only button under it

Measured, not fixed. The 200 %-text sweep named two journeys that stop on a control
a transient message is sitting on top of:

```
editor-journey  :: FAIL  step 16 (tap) not_hittable: {'key': 'timeline-empty-import-media'}
                        - the centre of {key: timeline-empty-import-media} is covered by
                          RenderParagraph -> RenderFlex -> RenderPadding -> RenderFlex
                          -> RenderWrap -> RenderPadding
clip-speed      :: FAIL  step 38 (tap) not_hittable: {'key_regex': '^recent-project-'}
```

A tree dump of the editor at 1280x800 with `text_scale: 2.0` after a rejected import:

```
"Imported 0 of 1 selected files. 1 could not be imported. …"   left 0, top 675, width 1280, height 125
"Import Media"                                                  left 508, top 683, width 263, height 33
```

The message band is the full window width and 125 px tall at that scale, and it
covers the empty timeline's only filled button for its whole display time. The band
is anchored to the bottom of the window, and in the editor the bottom of the window
IS the timeline, so no `bottomInset` moves it clear: raising it moves it onto the
hint block instead. `hitTestBehavior: HitTestBehavior.deferToChild` on the `SnackBar`
(`apps/or_app/lib/widgets/or_widgets.dart`) changed nothing, because the band's own
coloured surface claims the hit before the row is reached; that attempt was reverted.

**Measured again at 300 %, 2026-12-08** (`scripts/ui_scenarios/editor-journey.json` at
`text_scale: 3.0`, 1440x900, tree dump taken with the message up):

```
scrollable 'Imported 0 of 1 selected files. 1 could not be imported. …'  0,635  1280x165
button     'Import Media'                                              455,700   368x49
```

The band is 165 px tall and bottom-anchored, and the button sits inside it — 65 px from the band's
top edge, i.e. under its first line. Two facts make this a position problem rather than a size one:
a clamp to the 2.0 text scale the other panels now use would still leave the band covering
`700…800`, and the band cannot be raised because the hint block above is at `top 811` in a 900 px
window. The fix is the `guidance` slot the timeline toolbar already has
(`EditorTimelinePanel.guidance`, `apps/or_app/lib/screens/editor_timeline_panel.dart:1670`), which
today carries the guided step — so choosing it means deciding how two editor-scope messages share
one inline slot, which is a design decision and not a clamp.

It is not a dead end — the `+` menu also reaches import, and the message itself
explains the failure — so it is recorded rather than patched. A fix means presenting
editor-scope messages somewhere that is not the bottom band (the timeline toolbar
already has a `guidance` slot built for exactly that), which is a design decision
about where messages live, not a one-line change.

## 99. The spectrum named two frequencies and drew one of them off the panel

The meter's spectrum strip labels its two ends with the lowest and highest band
centre it measured. Both labels sat in a `Row` with
`mainAxisAlignment: MainAxisAlignment.spaceBetween`, which gives a `Text` its natural
width and never takes one back:

```
apps/or_app/lib/screens/spectrum_panel.dart:115  Row(spaceBetween)  spectrum-low / spectrum-high
```

Measured on the shipped panel at a 200 % text setting with 31 bands, one width at a
time:

```
304 px   A RenderFlex overflowed by 7.5 pixels on the right.
296 px   A RenderFlex overflowed by 16 pixels on the right.
254 px   A RenderFlex overflowed by 58 pixels on the right.
240 px   A RenderFlex overflowed by 49 pixels on the right.
```

At 100 % text the same panel is clean at 240 px, which is why five sweeps and every
existing lane had passed over it: the master strip only reaches a phone width in the
scopes/levels sheet at a large text setting, and no lane went there. The row is a
`Wrap` with `alignment: WrapAlignment.spaceBetween` now, so when the two ends cannot
share a line the number on the right takes the next one — both are facts, and eliding
either would state a range the measurement does not have.

`apps/or_app/test/spectrum_panel_test.dart::both ends of the range are still readable on a narrow panel`
mounts the panel at 240x700 with `TextScaler.linear(2)` and 31 bands, and asserts no
render exception plus both keys present. **Proven red** by restoring the `Row`:
`Expected: null / Actual: FlutterError:<A RenderFlex overflowed by 72 pixels on the right.>`

Two neighbouring shapes were probed and are NOT defects, recorded so the next reader
does not re-measure them: `ScopesPanel`'s `SCOPES` header carries a `const Spacer()`
between a heading and a button and stayed clean at 304 and 240 px at both text scales
(a heading is short; only a sentence overflows that shape), and the spectrum's own
peak sentence above the strip wraps because a `Text` alone in a `Column` is handed the
column's width.

## 100. Four overlays offered a dozen pixels for a hand to find

The viewer's geometry controls were drawn at the size they were clicked at. The
transform box, the mask, the corner pin and the caption each wrapped a
`GestureDetector` around a `SizedBox`/`DecoratedBox` of exactly the mark's size, and
that box WAS the hit area:

```
viewer_transform_overlay.dart   corner 12x12, rotate 16x16
viewer_mask_overlay.dart        corner 12x12, rotate 16x16
viewer_corner_pin_overlay.dart  corner 12x12
viewer_caption_overlay.dart     resize 12x12
```

Measured 2026-12-07 through `apps/or_app/test/viewer_handle_targets_test.dart`, which
reports `tester.getSize` of every handle at a 1280x800 and a 390x300 viewer: `12.0`
and `16.0` at both. `docs/design/design-language.md` asks for at least 24 px from a
pointer and 44 px from touch, `docs/design/ux-invariants.md` repeats it, and
`docs/reference/quality.md` lists it as the accessibility row; the timeline's trim
handles have honoured it since they were written (`OrTouchTargets`, capped at a third
of the clip), so the rule was already in the code and only these four files missed
it. On a touch screen a 12 px target is a drag that starts on the wrong control or
not at all, and the corner pin is the ONLY way to state where a corner goes.

The mark keeps its size and the target grows around it (`Center` + `SizedBox`, so
nothing about the drawing changed), to `OrTouchTargets.minimum` at a wide window and
`OrTouchTargets.comfortable` below `OrBreakpoints.compact`. A target may not grow
past a third of the shape's shorter side — half for the caption's single corner —
because a target that covers the shape swallows the interior drag that moves it,
which is the rule the trim handles already follow. Measured after the fix: 24x24 at
1280x800 for every handle, 44x44 at 390x300 for the transform, the pin and the
caption, and 40x40 for the mask's corners on a 40 % mask over a 300 px stage — the
cap doing its job — with a press in the middle still moving the mask.

`apps/or_app/test/viewer_handle_targets_test.dart` has five lanes: transform,
mask, pin and caption targets at the desktop floor; the transform target at the
touch floor on a phone-sized window; and the cap, which also asserts that a press in
the middle of the shape still MOVES it rather than resizing it. **Proven red** by
restoring the three overlays from HEAD:
`Expected: a value greater than or equal to <24.0> / Actual: <12.0>` three times,
and the caption lane separately at `17.07`.

## 101. Seven sentences named an identifier the reader cannot act on

`docs/design/ux-invariants.md` has said since it was written: "User-facing copy
never states an internal identifier (clip id, media id, job id, artifact key,
checkpoint path); it names the consequence instead." The rule was applied one
surface at a time — the Advanced clip actions dialog in `aed6e858` (2026-10-29),
the sequence contents panel (`apps/or_app/test/sequence_contents_panel_test.dart`),
the media library's clip name (`apps/or_app/test/widget_test.dart:4057`) — and
every time, something else still said it. Measured 2026-12-07 by reading the
shipped sources rather than by clicking: **seven** readable sentences
interpolated a `.clipId`, `.mediaId` or `.trackId`.

```
apps/or_app/lib/screens/editor_media_library.dart:785    Media ID: ${item.mediaId}
apps/or_app/lib/screens/editor_timeline_panel.dart:4429  Clip ID: ${clip.clipId}
apps/or_app/lib/shell/app_shell.dart:4604                ${difference.clipId} — it changed…
apps/or_app/lib/shell/app_shell.dart:3153                uses mediaId "<uuid>"
apps/or_app/lib/shell/app_shell.dart:3178                ${labels[mediaId] ?? mediaId}
apps/or_app/lib/screens/agent_plan_dialog.dart:212       ${labels[…] ?? shot.name ?? shot.mediaId}
apps/or_app/lib/screens/edit_style_plan_dialog.dart:86   ${labels[shot.mediaId] ?? shot.mediaId}
apps/or_app/lib/production/music_dialog.dart:513         track ${track.trackId.substring(0, 8)}
```

Which of them a person actually meets: the media row's tooltip is the one place
two files of the same name can be told apart, and it led with `Media ID:
88344e0e-…` instead of the file's name; the clip tooltip led with `Clip ID:`; the
delivery receipt — the dialog whose whole job is "what moved since I shipped
this" — answered `clip-moved — it changed since the delivery`; and the music
dialog asked which track to duck under by offering `track 3f9a1c02`. A prefix of
a uuid is worse than the uuid: it cannot be pasted anywhere and cannot be matched
to anything.

Each now names the thing the reader can find. The media tooltip is
`<file name>` then the whole source URI (that is what tells two same-named files
apart); the clip tooltip drops the id and keeps what the clip says and where it
sits, which is the shape the Advanced dialog took in October; the receipt row reads
`Shot 3 on track 1 — it changed since the delivery`, counting from one, with the
id still in the row's `ValueKey` where only a lane reads it; the plan refusals say
"uses a media id this project does not have" and, for an overrun, name the file
(`facts.labels[mediaId] ?? shot.name ?? 'its source'`); the two review dialogs fall
back to the shot's own name or its place in the cut instead of its id.

The music dialog needed one structural change to stop naming a uuid: the
`A1`/`V2` labels were computed by `timelineTrackLabels`, which lived in
`apps/or_app/lib/screens/editor_timeline_shared.dart`, and `production/` does not
import `screens/`. Rather than copy the rule, the function moved to
`apps/or_app/lib/support/timeline_labels.dart` and the music dialog now labels the
duck target with exactly what the timeline draws.

**A lane, not another sweep.** `apps/or_app/test/identifier_copy_test.dart` reads
every `lib/**/*.dart`, takes the literal argument of `Text(`, a `message:`, `label:`,
`hint:`, `helperText:`, `errorText:`, `title:` or one of the three refusal funnels,
and fails on `$x.clipId`/`mediaId`/`trackId`/`jobId`/`assetId`/`sceneId`/
`artifactId`/`checkpoint` or on the words `Clip ID`/`Media ID`/…. It skips
`ValueKey(` — a key exists so a lane can name a control instead of a person — skips
the two assistant-facing files where an id IS the contract
(`apps/or_app/lib/library/agent_edit_plan.dart`,
`apps/or_app/lib/assistant/assistant_models.dart`), and carries a two-entry
allowance list (the `mediaId` field name a person edits in the plan box; the style
planner's `Shot ` fallback) which is asserted in BOTH directions so an allowance
that stops describing a sentence has to be deleted. Two floors keep it honest:
`scanned > 800` readable literals (1 275 when written) so a broken window cannot
pass by seeing nothing, and `sources > 80`.

**Proven red** by restoring the clip tooltip from HEAD:
```
Expected: empty
  Actual: ['lib/screens/editor_timeline_panel.dart:4433 Clip ID: ${clip.clipId}\n$contentDetails…']
```
The first version of this lane passed with the bug live for a different reason
worth recording: it matched only `'…'` literals written on one line inside a
`RegExp(r'…')`, so it saw the pattern and not the copy; the scanner now walks the
literal with `_literalAt`, which also means a `Text(variable)` is skipped on
purpose (the variable is checked where it is built).

Verification: Dart `+1260 ~6: All tests passed!`, `flutter analyze --no-pub lib`
clean, `bash scripts/check-repo.sh` green.

## 102. Two workflows decided which take was theirs, in two copies

The music generator and the narrating workflow both synthesise a file, import it,
and then have to find it again before placing it on a track. Both did that with a
private copy of the same two functions:

```
apps/or_app/lib/production/music_dialog.dart       _findImportedMedia, _mediaDurationMs
apps/or_app/lib/production/voiceover_service.dart  _findImportedMedia, _mediaDurationMs
```

A normalised comparison of the two copies showed `_mediaDurationMs` identical to
the character and `_findImportedMedia` identical apart from the `widget.` prefix on
the gateway. Two copies of a rule that decides WHICH library item gets placed is
the shape that lets one workflow pick the take it just made and the other pick the
take before it — and nothing in the repo would notice, because each copy is only
exercised through its own dialog.

Both now call `apps/or_app/lib/support/findImportedMedia` (and `mediaPlacementMs`)
in the new `apps/or_app/lib/support/imported_media.dart`. The move is deliberately
behaviour-preserving, and the doc comment records the two decisions the copy had
made implicitly but never stated: the newest page is read last-first because the
import that just happened is the LAST row, and a row whose path merely ends in the
same file name is a match because a `content://` or percent-escaped URI cannot be
compared as a path.

`apps/or_app/test/imported_media_test.dart` (nine lanes) pins both: the newest
match wins even when an older row is the exact path, a same-named file elsewhere
is still found, only the last page is read when the library is longer than one
(`offsetsAsked == [0, 151]` for 251 items), a path that is not in the library
answers nothing, a file shorter than the measurement is placed at its own length
(a narrator reads past the end of the file that was written), a measured length
shorter than the file is kept, a file with no duration falls back to the
measurement, and a container duration is used when no audio stream was probed.
**Proven red** by walking the page forwards instead of backwards:
`Expected: 'newer' / Actual: 'exact-but-older'` in two lanes. The page size in the
second lane is asserted through the fake's record of the offsets it was asked for,
so a change from "last page" to "every page" fails rather than quietly costing a
loop.

Verification: Dart `+1269 ~6: All tests passed!`, `flutter analyze --no-pub lib`
clean, `bash scripts/check-repo.sh` green.

## 103. Three overlays converted a pointer three times

The transform box, the mask and the corner pin sit on the same drawn frame and
each needs the same four facts: how big the box is, where a global pointer lands
in it, how to keep a handle inside it, and how to turn a point around a centre.
Each had its own copy, identical to the character:

```
viewer_transform_overlay.dart  _displaySize, _clampTo, _rotatePoint
viewer_mask_overlay.dart       _displaySize, _localPosition, _clampTo, rotatePoint
viewer_corner_pin_overlay.dart _displaySize, _localPosition, _clampTo
```

A body-hash comparison over all of `apps/or_app/lib` reported twelve functions
whose bodies were byte-identical in two or more files; this was the largest
cluster and the only one where the copies decide where a POINTER lands. Three
overlays that convert a pointer three times can disagree by a pixel about where
the frame starts, and the symptom would be a drag that moves the handle next to
the one the person aimed at — with each file looking correct on its own.

They now share `apps/or_app/lib/screens/viewer_overlay_geometry.dart`:
`overlayDisplaySize(context)`, `overlayLocalPosition(context, global)`,
`clampToDisplay(display, point, handleRadius)` and `rotatePoint(point, centre,
rotation)`. The handle radius became a PARAMETER of `clampToDisplay` rather than
a constant inside it: the three overlays each have their own `_handleRadius`, and
folding them into one constant would have been a silent behaviour change in a
refactor whose whole claim is that it changes nothing. The two doc comments the
mask carried — why a mask needs the global-to-local conversion when the transform
box does not, and why a corner is clamped inside the stage — moved with the code,
so the reasons are where the rule is.

`apps/or_app/test/viewer_overlay_geometry_test.dart` (five lanes) pins the
behaviour that made the copies identical: a point turned a quarter around its
centre, four quarter turns returning the point, no rotation changing nothing, a
point outside the frame landing exactly one handle-width plus two inside it, a
point already inside left untouched, and a frame SMALLER than the handle still
answering a point instead of throwing (`clamp(low, high)` throws when `high <
low`, so the inset is bounded by the frame rather than the other way round — a
preview squeezed into a strip must not crash the overlay).
`apps/or_app/test/viewer_handle_targets_test.dart` still passes unchanged, which
is the point: the 24/44 px targets §100 added are measured through the same path.

Verification: Dart `+1274 ~6: All tests passed!`, `flutter analyze --no-pub lib`
clean, `bash scripts/check-repo.sh` green.

## 104. Four stores wrote one file through one temporary name

Every preference store in the app keeps one small JSON file in the support
directory and each replaced it the same way: create the parent, write
`'${file.path}.tmp'`, rename. That is correct for one writer and wrong the moment
there are two — and `editor-settings.json` alone is written by FOUR
`EditorSettingsStore` instances, each built where it is used rather than shared:

```
apps/or_app/lib/main.dart:41                                 EditorSettingsStore()  (reads the launch value)
apps/or_app/lib/shell/app_shell.dart:372                      EditorSettingsStore()  (the live one)
apps/or_app/lib/screens/settings_screen.dart:97               EditorSettingsStore()
apps/or_app/lib/screens/editor_shell_preview_screen.dart:764  EditorSettingsStore()
```

Two saves in the same instant share the one temporary name: the first rename takes
it and the second answers

```
PathNotFoundException: Cannot rename file to '/tmp/or-tmp-probeFSLAAM/editor-settings.json',
  path = '/tmp/or-tmp-probeFSLAAM/editor-settings.json.tmp' (OS Error: No such file or directory, errno = 2)
```

measured 2026-12-08 by a probe that saved from two stores at once. Every one of
those stores ends its write with `_pending = write.catchError((_) {})` — the
failure is swallowed so the NEXT write still works — which is what makes it
silent: the preference a person just changed is simply gone, and nothing on screen
mentions it. The same shape was in `narration-settings.json` (three writers:
`apps/or_app/lib/screens/settings_screen.dart:95`,
`apps/or_app/lib/production/voiceover_dialog.dart:61`,
`apps/or_app/lib/production/narration_settings_dialog.dart:63`),
`welcome.json`, `deliveries.json`, and — with no temporary at all — the assistant
settings file, whose `writeAsString` truncates in place, so a reader that arrives
mid-write sees a half file and falls back to defaults.

All five now call `apps/or_app/lib/support/atomic_file.dart`
(`writeJsonAtomically`, `writeStringAtomically`), whose temporary name carries the
process id, a counter and a timestamp and which deletes the temporary when the
rename fails. That is the shape `apps/or_app/lib/project/recent_projects.dart:205`
and `apps/or_app/lib/assistant/agent_workspace.dart:214` already used — the two
writers in the app that had already been given a unique name because they knew
about their own concurrency. Nothing about the file format changed.

`apps/or_app/test/atomic_file_test.dart` (five lanes): two stores saving at the
same instant, TWENTY stores saving at once with no `.tmp` left behind and the file
still parsing, a rename that cannot land leaving no debris, the other three
preference stores sharing the rule, and a reader always handed the whole file.
**Proven red** by putting the fixed name back: both concurrency lanes fail with the
`PathNotFoundException` above — the same message the probe recorded, now asserted
by a lane rather than by a note.

Verification: Dart `+1279 ~6: All tests passed!`, `flutter analyze --no-pub lib`
clean, `bash scripts/check-repo.sh` green (1 884 tracked files).

## 105. The effects library answered an older question than the one on screen

The Effects panel reads its catalogue on every keystroke behind a 180 ms debounce.
`_load` awaited whichever query was in the box when it STARTED and then wrote the
list unconditionally, so the reads were unordered: a slower earlier query landing
after a later one put the WRONG library on screen while the box still named what
the person had typed. Reproduced 2026-12-08 with a fake `loadEntries` that answered
`glow` first and `blur` second — the list drew Blur:

```
blur:  asked ……………………………… completes LAST   → wrote the list
glow:  asked after blur ……… completes FIRST  → then overwritten
```

The same file already knew the hazard elsewhere: `apps/or_app/lib/screens/editor_inspector_panel.dart` guards its loads with `int _loadGeneration = 0` (`:445`,
`++_loadGeneration` at `:1301`, five `if (!mounted || generation != _loadGeneration)
return;` checks) and `apps/or_app/lib/screens/clip_animation_panel.dart` with
`int _generation = 0` (`:53`, `:84`, `:89`). The effects panel had neither, and it
is the one where a stale answer is most visible, because the query box keeps
naming the newer text.

`apps/or_app/lib/screens/effect_browser_panel.dart` now increments
`_loadGeneration` at the start of every read, checks it beside `mounted` on BOTH
the success and the failure path, and increments it once more in `dispose` so a
read that lands after the panel is gone belongs to nothing.

`apps/or_app/test/effect_browser_search_test.dart` (two lanes): a slow earlier
search answering last must not win the list (`Glow` on screen, `Blur` absent), and
an older read FAILING must not put `effect-browser-error` over a newer list.
**Proven red** by dropping the generation check:
`Actual: _TextWidgetFinder:<Found 0 widgets with text "Glow": []>` — the later
answer had been overwritten by the earlier one, which is exactly the defect.

Verification: Dart `+1281 ~6: All tests passed!`, `flutter analyze --no-pub lib`
clean.

## 106. The assets catalogue answered an older question too

Section 105 fixed the Effects panel's out-of-order reads; the Assets catalogue one
screen away had the same shape and no guard. `apps/or_app/lib/screens/asset_catalog_panel.dart`
reads on EVERY keystroke with no debounce at all (`onChanged: (_) => _load()` at
`:153`), so two reads are in flight the moment a person types a second letter:

```
  Future<void> _load() async {
    setState(() { _entries = null; _failure = null; });
    final entries = await widget.search(_query.text, _kind);   // whichever text was there
    if (!mounted) return;
    setState(() => _entries = entries);                        // writes unconditionally
  }
```

The slower earlier query winning means the panel names one search and lists
another, and a stale FAILURE is worse than a stale list: it tells the person the
catalogue is broken when the read that failed was for a query they had already
moved past. Both reads now carry `_loadGeneration`, checked beside `mounted` on the
success and the failure path, with one more increment in `dispose` — the shape
`apps/or_app/lib/screens/effect_browser_panel.dart` took in §105 and
`apps/or_app/lib/screens/editor_inspector_panel.dart:445` had all along.

`apps/or_app/test/asset_catalog_search_test.dart` (two lanes) releases the answers
out of order through an injected `search`: the newer result must stay and the older
one must be absent, and an older read that FAILS must not draw
`asset-catalog-failure` over a newer answer. **Proven red** by dropping the check:
`Actual: _KeyWidgetFinder:<Found 0 widgets with key [<'asset-catalog-row-or-sfx-click'>]: []>`
in both lanes — the newer row had been replaced by the older answer.

Two measurement notes worth keeping, because both cost a failed run:

- The panel MUST be mounted inside a scroll view. `OrPanel`'s body is a plain
  `Column`, so a fixed-height `SizedBox` around the whole panel reports
  `A RenderFlex overflowed by 51 pixels on the bottom.` from
  `apps/or_app/lib/widgets/or_widgets.dart:235` — a probe artefact about the probe,
  not about the panel. The existing `apps/or_app/test/asset_catalog_panel_test.dart`
  mount (`SingleChildScrollView` around the panel) is the shape to copy.
- Assert rows by their KEY (`asset-catalog-row-<id>`), not by the label's text: the
  licence line repeats the label's word in a second `Text`, so `find.text('Click')`
  answers two widgets and the lane fails for the wrong reason.

Verification: Dart `+1283 ~6: All tests passed!`, `flutter analyze --no-pub lib`
clean.

## 107. Two workflows read the same WAV with two copies of one parser

The local narrator and the cloud voice providers both have to know how long the
line they just produced is, and both answered by walking the RIFF chunks
themselves. A body-hash scan over `apps/or_app/lib` found the walk twice, identical
to the character apart from which exception it threw:

```
apps/or_app/lib/production/voiceover_service.dart:471   int wavDurationMsFromBytes(List<int> bytes)
apps/or_app/lib/production/cloud_voice_service.dart:601 int wavDurationMs(List<int> bytes)
```

That is the shape where a fix to one workflow leaves the other reading a wrong
duration from the same file, and neither lane would notice because each copy is
only exercised through its own workflow's test. The duration is then used to place
a clip (`apps/or_app/lib/production/voiceover_service.dart:570`,
`apps/or_app/lib/production/music_dialog.dart:237`), so a wrong one is a clip that
does not match the sound.

Both now call `apps/or_app/lib/support/wav_duration.dart`:
`wavDurationMsOfPcm(bytes)`, which reports WHY it refused through
`WavFormatException(WavFormatProblem.notRiffWave | noPcmFormat | not16BitPcm)`
rather than throwing a workflow's own type. Each workflow keeps its own two-line
wrapper that turns that into the sentence its own reader needs — the narrator says
`say did not write a RIFF/WAVE file.`, the provider says
`The provider did not return a WAV file.` — so no user-facing sentence changed and
the existing lanes (`apps/or_app/test/voiceover_service_test.dart:66-72`,
`apps/or_app/test/cloud_voice_service_test.dart:70-84`) pass untouched.

`apps/or_app/test/wav_duration_test.dart` (nine lanes): one second of 44.1 kHz mono
s16 is a second; stereo halves the frames so the same bytes are half as long; a
`data` chunk that declares MORE than it holds uses what is there (a truncated
download: reading the declaration would place a clip longer than its file); a
chunk between `fmt ` and `data` is skipped with its pad byte; a non-RIFF file, a
WAVE with no `fmt ` chunk and a float WAV are refused as the three distinct
problems; each workflow's wrapper names its own reader's sentence with the right
exception type and code; and both workflows agree on one file. **Proven red** by
dropping the pad-byte skip (`offset = body + size;`): the odd-sized-chunk lane
answers `WavFormatException(noPcmFormat)` — the walk loses its place and never
finds `data`.

Verification: Dart `+1292 ~6: All tests passed!`, `flutter analyze --no-pub lib`
clean.

## 108. Six Settings panels drew three rows ten times

A body-hash scan over `apps/or_app/lib` (strip comments, normalise whitespace,
md5 each balanced brace block of 150 characters or more) reported three bodies
duplicated inside `apps/or_app/lib/updates/` — the one directory every Settings
panel lives in:

```
loading line   4 copies   export_capability_panel.dart, performance_panel.dart,
                          system_check_panel.dart, resource_center_panel.dart
fact row       2 copies   performance_panel.dart (132 px label, metadata type)
                          system_check_panel.dart (96 px label, body type)
icon row       4 copies   resource_center_panel.dart (_ResourceRow)
                          runtime_setup_panel.dart (_SetupRow)
```

Each copy had already drifted in the way copies do: `_ResourceRow` had the comment
explaining why the action belongs under the words and `_SetupRow` did not, and the
two fact rows disagreed about the label column (96 against 132) and the value's
type size. A spinner is the smallest thing in the app to get wrong four times over
— a stroke width that differs, a height that changes the panel's own layout, or a
missing key so no lane can wait for the state.

They are now `apps/or_app/lib/updates/or_panel_rows.dart`:
`OrLoadingLine`, `OrFactRow(labelWidth:, valueStyle:, valueKey:, verticalPadding:)`
and `OrIconRow(icon:, title:, detail:, action:)`. The two fact rows keep their
different widths and type sizes by naming them at the call site — the widths are a
real choice, and a single constant would have changed one panel's layout silently.
`OrIconRow` keeps the shape `_SetupRow` had learned: the action goes UNDER the
words through `OrWordsWithAction`, because at 320 wide with a 200 % text setting a
plain row drew `A RenderFlex overflowed by 540 pixels on the right.` (measured
2026-12-07, recorded in section 92's neighbourhood).

`apps/or_app/test/panel_rows_test.dart` (five lanes): the loading line is one
spinner, 16 px with a 2 px stroke, 20 px tall — the numbers all four copies used;
it takes a key so a lane can wait for the state; a fact row keeps the label width
its caller names (96 and 132 in one column, both filling the same width); a value
gets the key it is given; and an icon row at 320 wide with 200 % text keeps its
action inside the panel. **Proven red** twice, once per property that mattered:

```
dimension: 16 → 14            Expected: <16>   Actual: <14.0>
OrWordsWithAction → plain Row A RenderFlex overflowed by 134 pixels on the right.
                              Expected: a value less than or equal to <320>
                              Actual: <454.0>
```

Verification: Dart `+1297 ~6: All tests passed!`, `flutter analyze --no-pub lib`
clean, `bash scripts/check-repo.sh` green (1 890 tracked files).

## 109. The assistant read the protocol's shape with two copies of one conversion

ACP arrives as JSON-RPC, so every field the assistant reads comes out of
`jsonDecode` as `Object?` and may be a map, a list, a number, a string or absent.
Two files walk that shape — the client that speaks the protocol and the controller
that interprets what came back — and each had its own copy:

```
apps/or_app/lib/assistant/acp_client.dart:400       Map<String, Object?> _asMap(Object? value)
apps/or_app/lib/assistant/acp_client.dart:408       List<Map<String, Object?>> _asList(Object? value)
apps/or_app/lib/assistant/assistant_controller.dart:902  int _integer(Object? value)
apps/or_app/lib/assistant/assistant_controller.dart:908  Map<String, Object?> _asMap(Object? value)
```

The two `_asMap` bodies were identical to the character. This is the copy that
matters more than most: a harness that sends `{"used": 42.0}` where the protocol
says a count, or a map whose keys arrived as numbers, is the ordinary case rather
than an error, and every one of these conversions answers a default instead of
throwing — because a throw here lands inside a stream listener where nothing
catches it and the whole session stops. A second copy is a second place for that
decision to be made differently.

Both files now call `apps/or_app/lib/assistant/acp_json.dart`: `asObjectMap`,
`asObjectMapList`, `asInt`, `asText`. The defaults are the SAME defaults the two
copies already used (empty map, empty list, zero, empty string) — nothing about
behaviour changed, which is the point: the rule is now in one place where a change
to it is a change for both readers.

`apps/or_app/test/acp_json_test.dart` (eight lanes): a JSON object comes back
identical (the fast path), a map with non-string keys is re-keyed rather than
refused, anything that is not a map answers an empty one, a list of maps keeps the
maps and drops the rest, the list conversion is never null and never throws, a
fractional count is truncated the way a byte count is, anything that is not a
number counts as zero, and text is a string or nothing. **Proven red** by making
the two conversions fall back to defaults too early:
`Expected: {'1': 'one', 'two': 2} / Actual: {}` and `Expected: <42> / Actual: <0>`.

Verification: Dart `+1305 ~6: All tests passed!`, `flutter analyze --no-pub lib`
clean, `bash scripts/check-repo.sh` green (1 892 tracked files).

## 110. Five places divided by a mebibyte, and one of them rounded up

Section 90 gave the Library one byte-size rule and recorded, deliberately, that
other surfaces still round differently. This is the rest of that sentence: the
download rows.

```
apps/or_app/lib/updates/resource_center_panel.dart:331   (_received / (1024 * 1024)).toStringAsFixed(1)
apps/or_app/lib/updates/runtime_setup_panel.dart:266      (_total / (1024 * 1024)).toStringAsFixed(1)
apps/or_app/lib/shell/app_shell.dart:5500                 (received / (1024 * 1024)).floor() … .ceil()
apps/or_app/lib/shell/app_shell.dart:5397                 _speechModelBytes: mib >= 1024 ? GiB : MiB
apps/or_app/lib/shell/app_shell.dart:5043                 a sentence naming a model's whole MiB
```

Five spellings of one division, and two of them deliberately different: the
speech-model dialog rounds the TOTAL UP (a person waiting for a download must not
be told it finished while the last fraction is still arriving), while the resource
center and the runtime setup panel round to one decimal. That difference is real
and is kept — as two named rules rather than five inline expressions.

`apps/or_app/lib/support/byte_size.dart` gained, beside the existing
`byteSizeLabel`:

```
String mibLabel(num bytes, {int decimals = 1})           MiB, GiB past 1024, one decimal by default
int wholeMib(num bytes)                                   whole MiB, for a sentence
String transferProgressLabel({required num received, required num total})
String downloadProgressLabel({required int received, required BigInt total})
```

`transferProgressLabel` answers `Starting…` when the total is zero, which is what
both panels said before. `downloadProgressLabel` keeps the round-UP on purpose and
says so in its own doc comment.

`apps/or_app/test/byte_size_units_test.dart` (six lanes): a file on disk keeps the
catalogue's `kB`/`MB`/`GB` spelling; a transfer is mebibytes to one decimal; a
model past a gibibyte switches unit rather than counting to 4096, and whole units
can be asked for; a sentence naming a model's size says whole mebibytes; a
download that has not started says `Starting…` instead of `0.0 of 0.0`; and the
model download rounds its total UP — "one byte short of the total is not
finished". **Proven red** by changing that one `.ceil()` to `.floor()`:
`Expected: '74 of 75 MiB' / Actual: '74 of 74 MiB'`, which is the sentence that
would have told a person their download had completed.

Verification: Dart `+1311 ~6: All tests passed!`, `flutter analyze --no-pub lib`
clean, `bash scripts/check-repo.sh` green (1 894 tracked files).

## 111. The sound catalogue's own words were written down twice

Every bundled effect had a label, a summary and a set of tags in TWO places — the
renderer that produces its bytes and the catalogue that describes it:

```
crates/or_audio/src/sfx.rs:73   SFX_SOUNDS: label "Tick", summary "A very short high blip
                                for a cut or a countdown.", tags ["tick", "blip", …]
crates/or_core/src/asset_catalog.rs:336  id or-sfx-tick, the same three strings
```

All seven entries were identical in both files, which is exactly the shape that
survives review: two copies that agree today and are edited separately tomorrow.
The library panel reads the catalogue's copy, so an edit to the renderer's would
have changed nothing on screen — and an edit to the catalogue's would have left the
renderer describing a different sound than the one it renders.

`SfxSpec` now carries only what a renderer needs — `id`, `shape`,
`duration_milliseconds` — and the three text fields are gone. The lane that guarded
the old pair order still asserts a real fact: every rendered id is in the catalogue
with a non-empty label, summary and tags. A new lane asserts BOTH directions, which
nothing did before:

```
rendered:  ["or-sfx-tick", "or-sfx-click", "or-sfx-pop", "or-sfx-whoosh",
            "or-sfx-riser", "or-sfx-impact", "or-sfx-chime"]
catalogue: the same seven, in the same order
```

**Proven red** by renaming one rendered id: `assertion left == right failed: the
rendered sounds and the catalogue's sound effects must be one list, in one order /
left: [… "or-sfx-chime-extra"] / right: [… "or-sfx-chime"]`.

One lane had to change with it, and the reason is worth keeping. The Sound tab's
own list (`apps/or_app/lib/library/sound_library.dart`) names each effect too — it
is a view, and it stays one, because the tab draws before a project exists and a
catalogue read would make an empty project show an empty tab. Its lane,
`apps/or_app/test/library_catalog_test.dart`, used to parse the label and summary
out of `crates/or_audio/src/sfx.rs` with a regex keyed on the three fields that no
longer exist there; it parsed NOTHING and the failure was
`sound effects the tab and the renderer name the same seven sounds`. It now has two
lanes: the tab's words are compared with the CATALOGUE (the register), and the tab's
lengths are compared with the RENDERER (the only thing that can answer a duration,
because the catalogue records a digest and a byte count rather than a length).

Verification: `cargo test -p or_audio --lib` 134 passed, `cargo test --workspace`
97 `test result: ok` blocks, 0 failures.

## 112. One export mistake, three sentences waiting to disagree

A destination that is a folder is refused in three places, all reachable:

```
crates/or_media/src/audio_export.rs:72     WavPcmExportWriter::create
crates/or_media/src/encoder.rs:964         FfmpegExportWriter::create_with_profile
crates/or_media/src/encoder.rs:2451        check_export_destination   (what the app asks first)
```

The first two are the writers that would die at their first frame; the third is the
preflight `apps/or_app/lib` calls before queueing a job precisely so the answer
arrives while the export dialog is still open
(`crates/or_app_bridge/src/api/project.rs:2175`). All three carried the same
sentence typed out separately, in two different spellings of the same construction
(`&str` and `.to_owned()`), so a fourth door added later had nothing to copy but
the wrong instinct.

One constant now: `crates/or_media/src/encoder.rs:403`
`pub const EXPORT_DESTINATION_IS_A_FOLDER: &str = "Export destination is a folder.
Choose a file name and try again.";`. The three sites use it, and the existing
integration lane (`crates/or_media/tests/software_export.rs:438`) still passes
because no word changed.

A new lane in `crates/or_media/src/encoder.rs` `mod destination_tests` —
`a_destination_that_is_a_folder_answers_with_one_sentence` — asks all three doors
and requires the same answer, which is what makes the constant load-bearing rather
than decorative. **Proven red** by rewording the audio writer only:

```
assertion `left == right` failed: the early answer, the container writer and the
  audio writer must be one sentence
  left: "Export destination is a folder. Choose a file name."
 right: "Export destination is a folder. Choose a file name and try again."
```

Verification: `cargo test -p or_media` 9 `test result: ok` blocks, 0 failures;
`cargo test --workspace` 97 `test result: ok`, 0 failures; `cargo fmt --all` clean.

## 113. Three places numbered the tracks, and two named their kinds

A track is named `V1`, `A2`, `T1`, `C3` by its kind and its order, and the rule
existed three times:

```
apps/or_app/lib/screens/editor_shell_preview_screen.dart:4577   A${++audioIndex} / V… / T… / C…
apps/or_app/lib/support/timeline_labels.dart:13                 timelineTrackLabels (the right place)
```

and the KIND's word — `Video`, `Audio`, `Text`, `Caption` — twice:

```
apps/or_app/lib/screens/editor_timeline_panel.dart:3424   the track header
apps/or_app/lib/screens/sequence_contents_panel.dart:599  the sequence aspect line
```

Both pairs agreed, which is the whole problem: the meter panel's row could name a
track `A2` that the timeline had just called `A1` after one copy learned a track
kind the other did not, and a sequence's contents could say `Text` where the header
said `Titles`. These are the words a person uses to tell one row from another, so
two spellings is two answers to "which track will this change".

`apps/or_app/lib/support/timeline_labels.dart` now owns both: `timelineTrackLabels`
(the numbering, moved out of `screens/` in §101 so a `production/` dialog can call
it) and NEW `trackKindLabel(ProjectTimelineTrackKind)`. The meter panel's loop is
gone — one call, `timelineTrackLabels(timelineTracks?.items ?? const [])` — and both
kind switches call the shared function.

`apps/or_app/test/timeline_labels_test.dart` (five lanes): each kind is numbered
among its own kind in timeline order; the label follows the track placed beside it
rather than its row (an audio track before `V1` does not consume a video number);
an empty timeline names nothing; every kind has one word and it is not the id; and
a source scan fails if any file except `apps/or_app/lib/support/timeline_labels.dart`
draws three or more `ProjectTimelineTrackKind.<kind> => '…'` arms, which is the
shape a fourth copy takes. **Proven red** by restoring the meter panel's own loop:
`Actual: ['lib/screens/editor_shell_preview_screen.dart']` with the reason "a
screen drawing three or four kind words has its own copy of trackKindLabel".

`ProjectTimelineTrack` is `const ProjectTimelineTrack(trackId:, kind:, clipCount:)`
with `state` defaulting to `ProjectTimelineTrackState.defaults` — the lane builds
six tracks that way rather than filling the whole state class.

Verification: Dart `+1317 ~6: All tests passed!`, `flutter analyze --no-pub lib`
clean.

## 114. The tree in the app spelled a motion node's kind for itself, and one digest had two writers

Two copies found by the body-hash scan over `crates/`, both answering a question a
contract depends on.

**The node kind.** `crates/or_motion/src/lib.rs:1051` and
`crates/or_app_bridge/src/api/motion_library.rs:1127` each held the same seven-arm
`match` mapping `MotionNodeKind` to `"group"`, `"text"`, `"rectangle"`, `"ellipse"`,
`"arrow"`, `"image"`, `"path"`. The scene file's spelling comes from
`#[serde(rename_all = "snake_case")]`, so those strings are a contract: a kind added
to the renderer's copy would be drawn in the app's tree as whatever the bridge's
copy said, or fail to compile there and be noticed only on the day it mattered.
`node_kind_name` is now `pub` in `or_motion` and the bridge calls it.

**The digest.** `crates/or_audio/src/sfx.rs:157` carried `bytes_sha256` — its own
`Sha256` + manual lowercase-hex loop — identical to
`crates/or_core/src/digest.rs:15 sha256_hex`, which exists precisely because "a
digest that two writers spelled differently is a digest that can never match"
(its own module comment). The sound renderer now calls
`or_core::sha256_hex`, and `crates/or_audio/Cargo.toml` lost its `sha2` dependency
along with the comment explaining why it had one.

**A new lane closes the hole the copy was hiding.** The hand-written names and the
stored ones could disagree without anything noticing, because no lane compared
them. `crates/or_motion/src/lib.rs::tests::every_node_kind_is_reported_the_way_it_is_stored`
serialises every kind with `serde_json` and requires `node_kind_name` to answer the
same string, and requires the seven names to be distinct. **Proven red** by
shortening one arm: `assertion left == right failed: Rectangle is stored as
rectangle and reported as rect / left: "rect" / right: "rectangle"`.

Verification: `cargo test --workspace` 97 `test result: ok`, 0 failures (including
the doc-tests that caught the private-function mistake on the first attempt:
`error[E0603]: function node_kind_name is private`); `cargo fmt --all` clean;
`cargo test -p or_audio --lib` still reproduces all seven catalogue digests, which
is what proves the shared hasher produces the recorded bytes.

**The Debian gate for this commit was RED, and the reason is worth keeping.**
`== clippy FAILED` with `error: empty line after doc comment` at
`crates/or_audio/src/sfx.rs:154` — removing `bytes_sha256` left its doc comment
above the blank line, and a crate with no `-D warnings` run behind the local
`cargo test` never noticed. The gate's clippy leg is the only thing that did, which
is exactly why the byte-for-byte gates exist. Fixed by deleting the orphan comment
(and never by adding an `#[allow]`); the same commit also needed
`JobState` dropped from an import list in
`crates/or_app_bridge/src/api/project.rs:17` once §115 stopped using it — both
caught by `cargo clippy --workspace --all-targets -- -D warnings`, which is the
local form of the gate's clippy leg and now part of this session's pre-commit list.

## 115. Four surfaces spelled a job's state, and one of them was the wire format

`JobState` is stored with `#[serde(rename_all = "snake_case")]`, so `"queued"`,
`"running"`, `"succeeded"`, `"failed"`, `"cancelled"` are the wire format rather
than a description of it. The same five arms were written out four times:

```
crates/or_cli/src/commands.rs:1500        the `export status --json` reply
crates/or_cli/src/commands.rs:5168        job_state_label
crates/or_app_bridge/src/api/views.rs:220 job_state_name
crates/or_app_bridge/src/api/project.rs:3084  the transcription reply
```

A job is the one thing a person watches from two places at once — the CLI's
`or export status` and the app's job centre — so a state renamed in one of those
four would be a job that finished in one view and was still running in the other,
with nothing to compare.

`or_core::JobState::name()` now owns the five arms, and all four sites call it. The
bridge keeps `job_state_name` as a one-line forwarder rather than deleting it,
because two modules already import it.

A new lane closes the assumption the copies hid — that the hand-written words are
the stored ones. `crates/or_core/src/jobs.rs::tests::every_job_state_is_named_the_way_it_is_stored`
serialises every state and requires `name()` to answer the same string, and
requires the five names to be distinct. **Proven red** by renaming one arm:
`assertion left == right failed: Succeeded is stored as succeeded and named
success / left: "success" / right: "succeeded"`.

Verification: `cargo test --workspace` 97 `test result: ok`, 0 failures; `cargo fmt
--all` clean.

## 116. Two writers of one link decided for themselves what a source reads

A linked composition records the files its source reads, and two paths record one:
the CLI's `or composition record` and the app's render path. Each decided for itself
which files those are:

```
crates/or_cli/src/commands.rs:1903        composition_dependencies
crates/or_app_bridge/src/api/project.rs:340  source_dependencies
```

Both bodies were byte-identical: a scene names its `assets[].path` (and a scene that
does not parse names nothing rather than failing), a code file names itself. That
answer is what a refresh compares against, so two copies is a link that reports
`current` about a picture that has moved — a WRONG answer, not a missing one, which
is the same reasoning the ledger's own `read_transitively` doc gives for walking
imports at all.

`or_motion::source_dependency_roots(source, kind, bytes) -> Vec<String>` now owns the
rule, beside the parser that has to understand the document (`crates/or_motion/src/lib.rs`,
before `parse_motion_scene`). Both callers are two lines: the roots, then
`CompositionDependency::read_transitively` — which stays where it is, because it is
the ledger's rule and the refresh verb uses it too.

A new lane in `crates/or_motion/src/lib.rs` —
`tests::a_source_names_the_files_both_writers_watch` — pins all three branches: a code
file names itself whatever its bytes say; a scene names its assets in document order;
a scene that does not parse names nothing. **Proven red** by emptying the code branch:
`assertion left == right failed / left: [] / right: ["render.py"]`.

Verification: `cargo test --workspace` 97 `test result: ok`, 0 failures;
`cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo fmt --all`
clean.

## 117. The page that says where the fonts came from pointed at a folder that does not exist

`apps/or_app/lib/library/content_credits.dart` told a person, twice:

```
bundled at assets/fonts/inter, from rsms.me/inter
bundled at assets/fonts/bevietnampro, from bevietnampro.be
```

Neither directory exists. `apps/or_app/assets/` holds the agent bundle and the four
motion starters and nothing else; the two faces are embedded into the renderer from
`crates/or_render/assets/fonts/{inter,bevietnampro}/` by `include_bytes!`
(`crates/or_render/src/text.rs:16-21`), and the shipped bundle's
`apps/or_app/build/linux/x64/debug/bundle/data/flutter_assets/FontManifest.json`
lists only `MaterialIcons`. So the one page whose job is to say where a bundled font
came from named a path that holds no face, in the app and out of it, and nothing
compared the sentence with the tree — §72 recorded the two font rows as the deliberate
exception that stays hand-written, and stopped there.

The rows now name `crates/or_render/assets/fonts/inter` and
`…/bevietnampro`, which is where the four weights each actually sit.

`apps/or_app/test/font_credits_test.dart` (two lanes) closes the gap §72 left: every
font row's sentence must name a directory that exists, hold at least one `.ttf`, and
carry as many weights as the row's badge claims (`Font · 4 weights` against the four
files); and that directory must carry a licence file whose text says
`SIL Open Font License`, which is the licence both rows state. **Proven red** against
the committed rows:
`inter says "assets/fonts/inter", which is not a directory in this repository`.

What this still does NOT do: the rows are hand-written strings, so the *licence name*
is still a sentence a person wrote. What the lane adds is that the sentence's two
checkable claims — the folder and the file count — are now checked, and that a font
added to the renderer without a row (or a row without files) fails the build.

Verification: `flutter test --no-pub` `+1319 ~6: All tests passed!`.

## 118. Five surfaces asked for a file's name and answered it three ways

"Which file is this" is the name a person reads on a clip tooltip, an import
status line, a workspace row and the scene picker. The app answered it with three
different rules:

```
apps/or_app/lib/screens/workspace_panel.dart:36        split on [/\], take last
apps/or_app/lib/assistant/assistant_panel.dart:540     split on [\/], drop empty, take last
apps/or_app/lib/assistant/assistant_settings.dart:547  split on [\/], drop empty, .last
apps/or_app/lib/updates/update_installer.dart:236      lastIndexOf(Platform.pathSeparator) vs '/'
apps/or_app/lib/shell/motion_materialize_dialog.dart:433  replaceAll('\\','/').split('/').last
```

Measured against seven shapes (a POSIX path, a Windows path, a trailing
separator, a bare name, `/`, `''`, a doubled separator), the three rules disagreed
four times: `WorkspaceProjectItem.fileName('/')` answered `''`, the assistant's
`_basename` **threw** `StateError` on `/` and on `''`, and the update installer
returned `C:\a\b\c.mp4` whole for a Windows path because it looks for the
running platform's separator. The first two are drawn in a panel, so the failure is
a blank name or a thrown exception where a person is looking.

`apps/or_app/lib/support/file_name.dart::fileNameOf(String path)` is the one rule:
split on either separator, skip empty pieces (a trailing separator names the piece
before it), and answer the path itself when it holds no piece, so `/` and `''`
answer rather than throw. All five surfaces call it; the wrappers that had their own
contract (`WorkspaceProjectItem.fileName`) stay as one-line delegates so their
callers and lanes are unchanged.

`apps/or_app/test/file_name_test.dart` (five lanes): the same name from a POSIX and
a Windows path on any host; a trailing or doubled separator naming the piece before
it; `/`, `''` and `..` answering themselves instead of throwing; the workspace
wrapper agreeing with the rule; and a source scan that fails when
`split(RegExp(r'[\\/]')).last`, `replaceAll('\\','/').split('/').last` or
`lastIndexOf(Platform.pathSeparator)` appears anywhere but
`apps/or_app/lib/support/file_name.dart`. **Proven red** by restoring
`user_asset_panel.dart`'s own copy: `Actual: ['lib/screens/user_asset_panel.dart']`.

**A Windows gate caught the lane that caught the copies.** The Windows run at
`e81d7901` failed `apps/or_app/test/timeline_labels_test.dart` (§113's source scan)
with `Expected: empty / Actual: ['lib\\support\\timeline_labels.dart']` — the
scanner accused the very file it excludes, because `Directory.listSync` answers the
host's separator and the comparison only knew the POSIX spelling. Both scans (§113's
and this one) now normalise with `replaceAll(r'\', '/')`, and
`apps/or_app/test/file_name_test.dart` carries a lane for that in isolation
(`_isRuleFile(r'C:\repo\apps\or_app\lib\support\file_name.dart')` must be true)
so the next scan is written from a working example. This is the same class of defect
as `apps/or_app/test/gateway_contract_test.dart`'s `_isContractFile` (§75), which is
where the fix was copied from.

Verification: `flutter test --no-pub` `+1325 ~6: All tests passed!`;
`flutter analyze --no-pub lib` clean.

## 119. Two bridge types with the same ten fields, and only one of them ever crossed the water

The speech-model picker reads a LIST and the chosen model reads ONE, so the bridge
declared two types:

```
crates/or_app_bridge/src/api/views.rs:95   ProjectTranscriptionModelView      (model_id … active)
crates/or_app_bridge/src/api/views.rs:110  ProjectTranscriptionModelOptionView (model_id … active)
```

Ten fields each, the same ten, in the same order, each with its own
`pub(crate) fn transcription_model_view` / `transcription_model_option_view`
converting the same `TranscriptionModelInfo`. On the Dart side the two were folded
into one class (`apps/or_app/lib/project/project_gateway.dart:1306
ProjectTranscriptionModel`) by two private converters
(`apps/or_app/lib/project/rust_project_gateway.dart:3043` and `:3059`) that wrote the
same ten assignments — so the second Rust type existed only to reach a Dart type
that already treated both spellings as one, and the app could not tell them apart
even if it wanted to.

One type answers both questions: `transcription_models()` now returns
`Vec<ProjectTranscriptionModelView>` and maps through `transcription_model_view`.
The generator's own bookkeeping confirms the change is complete rather than
cosmetic: regenerating the bindings removed 83 lines from
`crates/or_app_bridge/src/frb_generated.rs`, 67 from
`packages/or_app_bridge/lib/src/rust/api/views.dart`, 106 from
`packages/or_app_bridge/lib/src/rust/frb_generated.dart` and 28 from
`frb_generated.io.dart`, and the only remaining mention of the old name anywhere is
the doc comment recording why it went.

The bindings were regenerated with `bash scripts/regenerate_bindings.sh`, never by
hand and never with the raw generator: the script re-inserts
`#![allow(clippy::undocumented_unsafe_blocks)]` after the
`mismatched_lifetime_syntaxes\n)]` anchor and formats the result, and the lane
`crates/or_app_bridge/tests/generated_bindings_header.rs` pins that header. A
regeneration whose ONLY change is member order in `api/project.dart` or
`frb_generated.dart` is not a change: that happened twice in this session and both
times it was reverted with `git show HEAD:<path> > /tmp/x.keep && cp /tmp/x.keep <path>`.

Verification: `cargo test -p or_app_bridge --lib` 363 passed / 16 ignored;
`flutter test --no-pub` `+1325 ~6: All tests passed!`; `flutter analyze --no-pub
lib` clean.

## 120. Sixteen functions the crates published and nothing called

The audit this mission asks for kept finding the same shape in the window — a control drawn
only when a handler arrives, a second mount that forgot an argument. So the same question was
asked of the Rust side: which functions does a crate PUBLISH that nothing in this repository
calls? A scan over `crates/*/src` (every `pub`/`pub const`/`pub async` `fn` outside a
`#[cfg(test)]` module and outside `frb_generated.rs`, then a whole-word count of that name
across every `.rs` in `crates/`) reported 975 declarations and sixteen names that appeared
exactly once — on their own declaration.

They were removed:

| door | what its doc claimed |
|---|---|
| `crates/or_core/src/application/types.rs` `ExportProfile::carries_audio` | that a profile knows whether it is sound |
| `crates/or_media/src/audio_export.rs` `StemFormat::format_description` | "48000 Hz stereo 16-bit PCM" — the same sentence survives as `STEM_FORMAT_DESCRIPTION`, which `crates/or_app_bridge/src/preview.rs` really reads |
| `crates/or_core/src/jobs/manager.rs` `Job::is_committed` | the reader half of `mark_committed`, which three places call |
| `crates/or_core/src/timeline.rs` `TimelineScope::is_root` | the sibling `sequence_id()` is used; this was not |
| `crates/or_core/src/external_tools.rs` `ToolEntry::output_labels` | the bridge inlines the same map |
| `crates/or_core/src/media.rs` `MediaItem::with_source` | a relink path `apply_media_relink` does not take |
| `crates/or_core/src/media.rs` `MediaItem::without_asset_id` | "how a credit is dropped" — citing a door is what this page did in section 73 |
| `crates/or_motion/src/edit.rs` `MotionBox::moved_by` | the editor divides by scale instead |
| `crates/or_motion/src/edit.rs` `scene_canvas` | a scene already carries its canvas |
| `crates/or_tools/src/lib.rs` `ToolRun::in_directory` | a builder step nobody took |
| `crates/or_track/src/lib.rs` `TrackEstimate::is_confident` | a threshold the callers apply themselves |
| `crates/or_track/src/lib.rs` `uses_grid` | "so the claim in the docs and the estimator cannot drift" |
| `crates/or_audio/src/lib.rs` `Mixer::reset_position` | a reset the engine performs by rebuilding |
| `crates/or_media/src/snapshot_queue.rs` `pop_current` | three call sites use `try_pop_current` |
| `crates/or_runtime/src/lib.rs` `Wakeup::is_backpressure`, `::into_item` | two readers of a three-arm enum every caller matches on |
| `crates/or_runtime/src/lib.rs` `FrameDescriptor::hardware_surface` | one constructor of a family whose callers all use `Self::new` |

Two of those matter more than the line count suggests. `uses_grid` existed *because* a
document made a claim about the estimator, and `without_asset_id` existed *because* a page of
this evidence said a credit could be dropped — a documented door that opens onto nothing is
worse than no door, because the reader plans around the capability. The section 73 paragraph
that named `without_asset_id` was rewritten to say the door is gone and that a verb which
drops a credit would restore it together with the caller that needs it.

Removing `scene_canvas` also removed the only in-file use of `MotionCanvas`, so the import
went and the test module needed `crate::MotionCanvas` spelled in full — caught by
`cargo test`, which is the point of deleting rather than commenting out.

### The lane

`crates/or_core/tests/public_doors.rs` reads every `.rs` under `crates/`, collects the
declarations outside `#[cfg(test)]`, drops any name declared twice (so a same-named method on
another type cannot mask a dead one), counts whole-word occurrences with comments and trailing
`//` prose stripped, and fails with the names that reach zero. Floors: more than 600
declarations must be found (797 when written), so a broken reader cannot pass by scanning
nothing.

Three things about that lane were learned the hard way, and each is recorded in its own words
because the next reader will hit them:

- **The first version passed with a dead door in it.** It tracked the test region with a flag
  ("everything after `#[cfg(test)]` is a test"), and `crates/or_runtime/src/lib.rs` ends inside
  its test module, so an appended `pub fn` was never looked at. Tracking the region by BRACE
  DEPTH fixed it, and the red proof is now an appended
  `pub fn a_door_no_one_opens() -> bool { true }` → `these public functions are declared and
  used nowhere; either a caller is missing or the door should go: ["a_door_no_one_opens in
  …/crates/or_runtime/src/lib.rs"]`.
- **Reading the tree once per name took 92.09 seconds** over 600 names. Splitting each line
  into identifier-shaped words into one `HashMap<String, usize>` costs a single pass and brings
  the lane to **0.55 s**.
- **Comments are stripped before counting, deliberately.** Prose that names a function is not
  a use; the evidence page's own sentence about `without_asset_id` is exactly what kept that
  door on the list for three days.

## 121. Four files spelled the same hash, and one of them could not reuse the obvious helper

A digest is sixty-four lowercase characters and the rule that turns bytes into them lived in
`crates/or_core/src/digest.rs::sha256_hex`, where the doc says why: "a digest that two
writers spelled differently is a digest that can never match." Four other places had written
the loop themselves:

| file | shape |
|---|---|
| `crates/or_motion/src/library.rs` | `Sha256::digest` + `write!("{byte:02x}")`, its own `sha2` dependency |
| `crates/or_app_bridge/src/api/motion_library.rs` | the same function, character for character |
| `crates/or_app_bridge/src/transcription.rs` | `to_hex(&hasher.finalize())` after a STREAMED hash |
| `crates/or_core/src/render_snapshot.rs` (two sites) and `render_plan.rs` | a `fold(String::new(), …)` with `std::fmt::Write` |

The first two could be deleted outright. The third could not: a streamed SHA-256 hands you
the finished digest, and passing that to `sha256_hex` would hash it a second time — which is
exactly the mistake the fourth shape hides, because a wrong digest still looks like a digest.
So the rule was split in two rather than one:

```
pub fn sha256_hex(bytes: &[u8]) -> String { … hex_lower(&hasher.finalize()) }
pub fn hex_lower(bytes: &[u8]) -> String
```

`hex_lower` takes finished bytes and never hashes anything. Every writer that already holds a
digest calls it (`crates/or_app_bridge/src/transcription.rs` twice, both `render_snapshot.rs`
sites and `render_plan.rs`), the two `sha256_hex` copies in `or_motion` and the bridge are
gone, and `crates/or_motion/Cargo.toml` lost its `sha2` dependency line (the lock file lost
one `sha2` edge under `or_motion`; `or_app_bridge` keeps its own because it hashes streams).

`or_ai` and `or_whisper_provider` keep their private loops. That is a boundary rather than an
omission: `or_ai` is the model boundary and deliberately does not link `or_core`, which
carries `rusqlite` and the whole project document, and the provider is a separate binary that
links `or_ai`. `hex_lower`'s doc comment says so, so the next reader does not "fix" it.

**Proof the two halves are pinned.** `crates/or_core/src/digest.rs` gained
`hex_is_lowercase_two_characters_a_byte` (empty, and `00 0f ff ab` → `000fffab`) and
`a_digest_is_the_hex_of_the_bytes_it_hashed`, which compares `sha256_hex(b"or")` against
`hex_lower(&Sha256::digest(b"or"))` — a `sha256_hex` that hashed its argument twice would
still answer lowercase hex of the right length, so length alone proves nothing. **Proven red**
by making `hex_lower`'s table uppercase: `assertion left == right failed: left: "000FFFAB"
right: "000fffab"`.

**The other duplicate this scan found and did not touch.** `crates/or_motion/src/asset.rs`
carried a private `kind_name` with the same seven arms as the now-public
`crates/or_motion/src/lib.rs::node_kind_name` (§115); it was deleted and its one call site
(`crates/or_motion/src/asset.rs`, the parameter writer) now calls `crate::node_kind_name`.
The scan also reported test helpers duplicated across `crates/or_render/tests/` (a thread
waker, a byte generator, a PSNR loop) and identical view structs between a bridge view and
an internal record (`TranscriptionModelInfo`, `CompanionRunView`); those were left alone on
purpose — a benchmark's own waker is not a product rule, and a view that mirrors an internal
struct is the bridge's boundary rather than a second copy of a decision.

## 122. The switch that promised the Inspector tab changed nothing

`docs/design/ux-invariants.md` states the rule: "The Inspector is hidden unless the user
enables **Show inspector panel** in Settings or opens it from the palette." Both halves of
that sentence were dead.

- `_RightPanelTabs` (`apps/or_app/lib/screens/editor_shell_preview_screen.dart`) took a
  `showInspector` argument, and the editor computed it from three conditions —
  `_showInspectorPreference || _inspectorRevealed || !_assistantReady`. The painter read
  `assistantBusy` and `selected` and never `showInspector`, so the tab was drawn on every
  editor window at every assistant state. Measured 2026-12-08 on a 1440x900 editor with a
  ready assistant and `show_inspector: false`: semantics node
  `Rect.fromLTRB(1128.0, 102.0, 1278.0, 132.0)` labelled `"Inspector panel / Inspector"`,
  present while the preference said hide it.
- `showInspectorPanel()` — the method that reveals the tab for the session without writing
  the preference, with a comment saying "the palette can always reach the advanced surface"
  — had NO caller anywhere in `apps/or_app` (grep over `lib`, `test` and `integration_test`),
  and the palette had no entry for it. The scan that found it is the same constructor/field
  scan used for §100: 137 classes with `on*` parameters, 3 dead (`onPreview` on the three
  viewer overlays, deliberate), and the method scan that reported 9 declarations with no
  use outside their own file.

So "Show inspector panel" in Settings (`apps/or_app/lib/screens/settings_screen.dart:594`,
key `settings-show-inspector`, subtitle "Advanced clip settings… so the tab starts hidden")
and its saved value `show_inspector` (`apps/or_app/lib/production/editor_settings.dart:22`,
`:108`, `:125`) changed a boolean that nothing read. A preference nobody can observe is
worse than no preference: it is a switch that answers a click and does nothing, and the
invariant it claims to implement was untrue in both directions.

**What changed.** `_RightPanelTabs.build` now computes
`final inspectorTab = showInspector || selected == _RightPanelTab.inspector;` and draws the
Inspector button only when it is true. A tab that is currently SELECTED is always drawn —
hiding the surface the person is looking at would leave the rail with no way back, and the
rail would have one button and a stretched `Expanded` gap. The palette gained
`CommandPaletteAction(label: 'Show Inspector Panel')` wired to
`_editorKey.currentState?.showInspectorPanel()`, so the second door the invariant names
exists.

**Lanes** (`apps/or_app/test/widget_test.dart`, `_mount` gained an
`AssistantController? assistantController` so a lane can end the conversation itself — a
real harness never starts inside a widget test):
- `the inspector tab waits for the palette, as the invariants say` — 1440x900; both tabs
  while the assistant is starting (the inspector is the pre-connection fallback), the
  Inspector tab gone once the assistant is ready, then the palette entry
  `command-show-inspector-panel` brings it back. **Proven red** against the old build:
  `Expected: no matching candidates / Actual: _KeyWidgetFinder:<Found 1 widget with key
  [<'editor-tab-inspector'>]: […]>`.
- `the inspector preference keeps the tab after the assistant is up` — a controller that is
  ALREADY ready when the editor is built (so `!ready` cannot be what keeps the tab), a
  `show_inspector: true` store; the rail is moved onto the assistant and the Inspector tab
  must still be drawn. **Proven red** by dropping the preference from the expression
  (`_inspectorRevealed || !_assistantReady`): `Expected: exactly one matching candidate /
  Actual: _KeyWidgetFinder:<Found 0 widgets with key [<'editor-tab-inspector'>]: []>`.

Two lane-construction facts this cost: `_createProject` needs a picker with a `savePath`
(`_FakeProjectPicker()..savePath = '/tmp/x.orproj'`), otherwise the create dialog never
confirms and every editor finder is empty; and the first version of the second lane proved
nothing, because a controller that becomes ready AFTER the editor was built leaves
`_inspectorRevealed`/`!ready` free to keep the tab — the lane passed even with the
preference ignored.

## 123. The routing gate could not read a receipt row with a curly quote on Windows

`scripts/check_doc_routing.py::audit_evidence_months` decides whether every dated receipt
folder is reachable from its month index, by reading the month `README.md` and matching
`` `docs/evidence/...` `` against the day folders. It read that page with
`index.read_text()` — no encoding — so it decoded with the HOST default.

The two other reads in the same file already carried one, and for a stated reason:
`doc.read_text(encoding="utf-8", errors="replace")` above it, with a comment saying an
explicit encoding "is not a style choice: this file is parsed for an em dash, and a host
whose default encoding is cp1252 (Windows) turns every one into mojibake". The month index
was simply missed, and nothing noticed because every receipt row was plain ASCII.

Then a row was added whose text contains a UTF-8 curly quote (`“Show inspector panel”`), and
the Windows gate died with a traceback instead of judging the tree:

```
Traceback (most recent call last):
  File "C:\Users\hp\or-verify\scripts\check_doc_routing.py", line 406, in <module>
    raise SystemExit(main(sys.argv[1:]))
  File "C:\Users\hp\or-verify\scripts\check_doc_routing.py", line 328, in audit_evidence_months
    listed = set(re.findall(r"`(docs/evidence/[^`]+)`", index.read_text()))
  File "...\pathlib.py", line 1028, in read_text
UnicodeDecodeError: 'charmap' codec can't decode byte 0x9d in position 548: character maps to <undefined>
```

Byte `0x9D` is the third byte of `U+201C` in UTF-8 (`e2 80 9c`) and cp1252 has no mapping
for it. Debian and macOS passed the identical revision, which is what makes this a platform
defect rather than a bad document: the SAME tree is readable on two hosts and unreadable on
the third.

**What changed.** The read names its encoding (`encoding="utf-8", errors="replace"`, the same
pair and the same reasoning as its neighbours), and
`scripts/test_check_doc_routing.py` pins it with
`test_a_month_index_skips_an_index_the_host_cannot_decode`, which simulates the Windows
default the way the bullet-index lane above it already did (`Path.read_text` patched to
answer cp1252 when no encoding is given) and puts a curly quote in a receipt row.
**Proven red** by restoring `index.read_text()`:
`UnicodeDecodeError: 'charmap' codec can't decode byte 0x9d in position 92: character maps to
<undefined>` and `Ran 13 tests … FAILED (errors=1)`.

The fixture writes in that test file were given `encoding="utf-8"` at the same time, so the
lanes themselves are host-independent rather than accidentally ASCII.

`grep` over `scripts/*.py` for `read_text()` without an encoding still finds the acceptance
helpers, the Android runners and `verify_pinned_assets.py`. They are left alone deliberately:
each parses JSON, `/proc/meminfo` or a generated log rather than a document a person writes
with punctuation, and the acceptance helpers only run on a Linux host. The gate scripts that
judge the repository tree — `check_doc_links.py`, `check_claims.py`,
`check_doc_routing.py` — all name their encoding now.

## 124. Five doors in the window nothing opened, and the lane that should have found them

Section 120 did the same audit on the Rust side by scanning `pub fn` declarations against
their uses, and found sixteen. The window had never had that scan. Run over
`apps/or_app/lib` — every two-space-indented, non-`_`, non-`@override` member declaration
matched against whole-word mentions anywhere in the window, its widget lanes, its
integration lanes and the UI scenarios — exactly six came back with no mention outside
their own declaration:

| member | declared at | why it was dead |
|---|---|---|
| `nudgeSelectedNodes(double, double)` | `apps/or_app/lib/motion/motion_library_controller.dart:1440` | the four on-screen nudge buttons (`apps/or_app/lib/motion/motion_scene_editor.dart:1355-1358`) each move ONE node through `moveNode`; dragging a multi-selection goes through `moveNodes` (`apps/or_app/lib/motion/motion_scene_editor.dart:385`) |
| `previewDraft({int atMilliseconds})` | `apps/or_app/lib/motion/motion_library_controller.dart:1525` | every edit already answers its own preview (`_applyScene`/`_applyEdits` set `_draftPreview` from the returned view), so nothing needed a second render pass |
| `toggleBladeMode()` | `apps/or_app/lib/screens/editor_shell_preview_screen.dart:2521` | the intent handler calls `setBladeMode(intent.enabled)` (`apps/or_app/lib/shell/app_shell.dart:1371`) and both panel mounts call `setBladeMode(!_bladeMode)` (`:3061`, `:3234`), because a toggle cannot express "turn it on" |
| `disconnect()` | `apps/or_app/lib/assistant/assistant_controller.dart:363` | `dispose()` already disposes the child (`:912`); no surface offers "stop the assistant but keep the panel", and the panel's own stop is `cancel()` for a turn |
| `labelFor(int, String)` | `apps/or_app/lib/production/media_import_flow.dart:29` | both real call sites reach the formatting rule directly (`:30`, `:88` → `importStatusLabel`), so the instance method was a second name for the function |
| `projectTransitionEasing(int)` | `apps/or_app/lib/project/rust_project_gateway.dart:3558` | a public forwarder to the private `_projectTransitionEasing` (`:3561`), which all four call sites use; the PUBLIC twin existed for a caller that was never written |

All six were deleted. `labelFor` and `projectTransitionEasing` are the interesting pair: both
were public aliases of a rule the file already used privately, which is how a dead door hides
— a reader sees a name that looks like an entry point and cannot tell nobody enters it.

**The lane, `apps/or_app/test/no_dead_doors_test.dart`.** It reads `lib/**/*.dart`, records
every declaration matching
`^  (?:static\s+)?(?:Future<…>|void|bool|int|double|String|Uint8List|List<…>|Map<…>|Set<…>|<Type>) +([a-z]\w*)\(`,
skips names the frameworks call (`build`, `createState`, `initState`, `dispose`,
`didUpdateWidget`, `didChangeDependencies`, `deactivate`, `activate`, `reassemble`, `paint`,
`shouldRepaint`, `shouldRebuild`, `shouldRelayout`, `performLayout`, `createRenderObject`,
`updateRenderObject`, `hitTest`, `handleEvent`, `updateShouldNotify`,
`didChangeAppLifecycleState`, `debugFillProperties`, `debugDescribeKeys`,
`debugDescribeChildren`, `noSuchMethod`, `toString`, `hashCode`, `main`), skips a
declaration preceded by `@override`, skips a leading `_` (file-private, so its own file is
the whole world it can reach), then counts whole-word mentions across the window, the widget
lanes, the integration lanes AND `../../scripts/ui_scenarios`, and fails when a name's
mention count does not exceed its declaration count. Floors: `sources.length > 100`
(174 files) and `declarations.length > 300` (496 members) so a broken reader cannot pass by
finding nothing. It must exclude its own source — its doc comment names the six it removed,
which would otherwise count as six callers — the same trap `gateway_contract_test.dart` hit
twice (section 75), so it normalises the path with `replaceAll(r'\', '/')` before comparing.

**Proven red** by re-adding `void toggleBladeMode() => setBladeMode(!_bladeMode);`:
`these doors open nothing: toggleBladeMode (lib/screens/editor_shell_preview_screen.dart:2516)`.

Counting the lanes matters and cost one wrong answer: the first version looked only at
`lib/` and reported eight names, four of which ARE opened by lanes —
`debugSeedConversation` (`apps/or_app/test/widget_test.dart` seeds a ready assistant with it),
`refreshPreview`, `nudgeSelectedNode`, `forProject`/`lastFileFor`, `addRuntimeTree`,
`groupFor`/`renameGroup`. A lane's call is a caller: dropping them would have deleted the
only way a widget test can put the assistant into a state the panel must draw.

**Verification.** `flutter test --no-pub --concurrency=8` → `+1328 ~6: All tests passed!`;
`flutter analyze --no-pub lib test` → `No issues found!`; `dart format --set-exit-if-changed lib test` → `Formatted 331 files (0 changed)`;
`bash scripts/check-repo.sh` → `Repository hygiene checks passed (1900 tracked files; …)`.

## 125. Forty-one catalog ids, and not one of them answered `--help`

`or commands --json` publishes forty-one command ids — `project.rename`,
`timeline.clip.insert`, `shader.add` — and every one of them answered

```
no help for `or timeline.clip.insert`

Run `or --help` for every verb.
```

with exit code 2, while `or timeline insert-clip --help` printed its line correctly. The
ids are what the app's planner, `or mcp`'s clients and the agent guides all quote; an
identifier the program gives away has to be usable one command later, which is the same
rule two earlier lanes already assert for a nested verb and for an alternation spelling
(`crates/or_cli/tests/commands.rs::a_nested_verb_answers_help_with_its_own_line`,
`::a_verb_advertised_with_an_alternation_answers_to_both_spellings`).

**Why it could not be derived.** The id and the verb disagree in spelling by construction:
the id is a dotted noun path, the verb a hyphenated action. Deriving the verb from the id's
own words was tried here twice, by script, and rejected twice:

- **Collisions.** `media.add` shares a word with eight add-verbs (`add`, `add-bus`,
  `add-sequence`, `add-shader`, `add-track`, `add-marker`, `add-keyframe`, and `media add`
  itself); `media.remove` and `shader.remove` with seven; `timeline.clip.delete` with
  `delete-clip` and `ripple-delete-clip`; `project.rename` with `rename`,
  `rename-sequence` and `rename-marker`; `media.relink` with two `relink` lines.
- **No shared word at all.** Fourteen ids share no suffix with the verb that answers them:
  `shader.add|update|remove` → `timeline add-shader|set-shader|remove-shader` (the noun
  group is not even the same), `timeline.clip.update` → `timeline set-text`,
  `timeline.captions.import` → `timeline import-captions`,
  `timeline.sequences.create|rename|remove` → `timeline add-sequence|rename-sequence|remove-sequence`,
  `timeline.sequences.command` → `timeline in-sequence`, `timeline.clips.link` →
  `timeline link`, `timeline.track.set_state` → `timeline set-track-state`,
  `history.undo`/`history.redo` (the usage block writes them as one alternation line),
  `timeline.buses.set` → `timeline set-bus`, `timeline.master.set` → `timeline set-master`,
  `timeline.clip.insert_content` → `timeline insert-clip`.
  A word-subset rule resolved twenty-three of forty-one; the last eighteen include every
  one of those.

**The fix.** `crates/or_cli/src/main.rs` gained a forty-one-row
`const CATALOG_VERBS: [(&str, &str); 41]`, `fn catalog_verb(path: &[String]) ->
Option<Vec<String>>`, and one line in the `--help` branch that translates an id to its verb
before the usage block is asked. The answer is still the usage line — the table is not a
second description of any verb, which is why the same argument that rejected a
CLI-side id→verb table twice before does not apply: what was rejected was a second set of
VERB SEMANTICS, and this is a spelling map beside the block it points into.

**The lane** `crates/or_cli/tests/commands.rs::every_catalog_id_answers_help_with_the_line_its_verb_prints`
reads the catalog through the binary, asserts it still has forty-one ids, and for each one
asserts exit 0, a line starting `  or `, no whole-block sentinel (`or media clean-audio`),
and that every `  or ` line it printed names the SAME verb — one verb, which may have more
than one line, because `media relink` legitimately prints its single-file form and its
`--all-from` form. Then it pins the five shapes a derivation cannot survive by name:
`media.add` → `or media add `, `shader.add` → `or timeline add-shader `,
`timeline.clip.delete` → `or timeline delete-clip `, `timeline.sequences.command` →
`or timeline in-sequence `, `timeline.clip.update` → `or timeline set-text `.

**Proven red** by deleting the single translation line: `project.rename was refused: no help
for `or project.rename``. Proven that the assertion is not vacuous by the first version of
the lane, which required exactly ONE `  or ` line and failed on `media.relink` — the count
was wrong, the rule it was standing in for (one verb) was right.

**Verification.** `cargo test -p or_cli --test commands` → `75 passed`; `cargo fmt --all
--check` clean; `cargo test --workspace` green.

## 126. The installed assistant's own manual was three releases behind, and no gate ran its suite

`tooling/or-agent-workspace/` is a second catalogue: `build.mjs` compiles its index, guides
and skills into `apps/or_app/assets/agent_workspace/bundle.json`, which the app installs for
the assistant. `package.json` defines its suite as
`node --test test/bundle.test.mjs test/tools.test.mjs`, and the first test there is

```js
test('the checked-in bundle matches the workspace source', async () => {
  const built = await buildBundle();
  const checkedIn = JSON.parse(await readFile(bundlePath, 'utf8'));
  assert.deepEqual(checkedIn, built);
});
```

Run on 2026-12-08 at `b80c785a`, that suite FAILED. The source and the shipped copy had
drifted by three lines, all one fact: `set-shutter` was documented in the source and absent
from the bundle.

| file | source has | shipped copy had |
|---|---|---|
| `.agents/skills/or-timeline-edit/SKILL.md` | 3 lines: `set-shutter` sets how long each frame is exposed, `--basis-points 0` closes it, 5000 is a 180° shutter, "do not set it on a delivery nobody asked to be smeared" | nothing |
| `docs/cli-first.md` | the capability row reads `… speed, canvas, shutter, group moves` | `… speed, canvas, group moves` |
| `docs/timeline-editing.md` | a `timeline set-shutter --basis-points N` row | nothing |

So a person's installed assistant was told the timeline surface had no shutter control while
`or timeline set-shutter --help` printed the line and the inspector's Sequence Output dialog
had been setting it since section 70. Nothing noticed, because **no gate ran that suite**:
`scripts/check-repo.sh` never named `node`, and `scripts/local_gate.sh` checks five legs and
none of them is the catalogue's tests. The failure was latent from `d5b91c6d` onward — the
commit that last touched either file.

**What was actually broken was the gate, not the bundle.** Rebuilding the bundle is one
command (`node build.mjs`) and it is now committed, but a rebuild heals today and forgets
tomorrow. `scripts/check-repo.sh` gained a block that runs each satellite catalogue's OWN
suite — `(cd tooling/or-agent-workspace && node --test test)` and the same for
`tooling/dsh-or-skills` — and fails with
`FAIL: <catalogue>: its own test suite failed (cd <catalogue> && node --test test)`. It runs
the directory rather than a hand-picked file list on purpose: `package.json` names two files
today, and a gate that repeats that list is how a third test file silently stops being run.
`node` absent is a loud warning, and a hard failure under `OR_REQUIRE_NODE` — the same
shape the shellcheck block beside it already uses, for the same reason.

**Proven red** by restoring the stale bundle
(`git show HEAD:apps/or_app/assets/agent_workspace/bundle.json`): `check-repo.sh` exits 1
with that FAIL line. With the rebuilt bundle it exits 0 and the suite reports
`pass 7 / fail 0` for the bundle file and `pass 7 / fail 0, skipped 1` (the macOS-only `say`
lane) for the tools file.

One shape did NOT work and it failed the Windows gate while Debian passed. The block
first ran `node --test test`, naming the directory. Node 24 answers
`Error: Cannot find module '<catalogue>/test'` / `code: 'MODULE_NOT_FOUND'` — it
resolves the argument as a module, not as a directory to search — while the older Node
on Debian tolerated it. The Windows gate said
`FAIL: tooling/dsh-or-skills: its own test suite failed (cd tooling/dsh-or-skills && node --test test)`
at `4eaee099`. The block now runs bare `node --test`, which auto-discovers every
`*.test.mjs` under the catalogue: 6 tests in `tooling/dsh-or-skills`, 15 in
`tooling/or-agent-workspace` (14 pass, 1 skipped — the macOS-only `say` lane). Discovery
rather than a named path is also the property that matters: a new test file is picked up
without editing the gate.

**Verification.** `bash scripts/check-repo.sh` → `Repository hygiene checks passed (1901
tracked files; …)`; `bash -n scripts/check-repo.sh` clean; bare `node --test` in
`tooling/or-agent-workspace` → 15 tests, 14 pass, 0 fail, 1 skipped, and in
`tooling/dsh-or-skills` → 6 tests, 6 pass.

## 127. The lane that finds dead doors only looked at half of them

Section 124 removed six unreachable members and added
`apps/or_app/test/no_dead_doors_test.dart` so the class of defect could not return.
It judged two-space-indented members — the shape a class body uses — and said
nothing about a TOP-LEVEL function, of which `apps/or_app/lib` declares 217. Running
the same rule over those found two more:

| function | declared | why nothing called it |
|---|---|---|
| `assetKindLabel(String wire)` | `apps/or_app/lib/library/asset_kinds.dart:28` | written in section 39 for a chip that reads its label out of `assetKindSections` directly; the fallback ("a kind a newer core added stays nameable") describes a case no caller ever had |
| `motionPresetByWire(String wire)` | `apps/or_app/lib/screens/clip_motion_presets.dart:39` | the stagger and animation panels compare `preset.wire` in place (`apps/or_app/lib/screens/clip_stagger.dart:156`) and read presets from the `motionPresets` list, never by wire name |

Both are deleted. A third name the widened lane reported, `confirmRecoveryDiscardDialog`
(`apps/or_app/lib/shell/project_recovery_dialogs.dart:101`), was NOT dead: both
`showConflictingRecoveryDiscardDialog` and `showInvalidRecoveryDiscardDialog` call it
in their own file, and nothing outside the library file can. It is a file-local
helper that was declared public, so it is now `_confirmRecoveryDiscardDialog` — the
door stops claiming to be open rather than the function disappearing.

**Two bugs in the lane itself, both caught by running it rather than by reading it.**
The first version keyed a top-level declaration under `top:<name>`, so the mention
count compared `top:assetKindLabel` against the text `assetKindLabel(` and every
top-level function looked dead — 191 false reports. The second counted a CALL as a
declaration, because `  return confirmRecoveryDiscardDialog(context);` matches the
member pattern with type `return` and name `confirmRecoveryDiscardDialog`; that made
a live function look like a declared-elsewhere door. Both are fixed: the key is the
bare name (a member and a top-level function may share one, and either being
reachable keeps it alive), and a line whose first word is a statement is skipped.

**Verification.** `flutter test test/no_dead_doors_test.dart` green; **proven red**
twice, once per half — restoring `assetKindLabel` answers
`these doors open nothing: assetKindLabel (lib/library/asset_kinds.dart:28)`, and
re-adding `toggleBladeMode` answers the §124 message. Full suite `+1328 ~6: All tests
passed!`; `flutter analyze --no-pub lib test` → `No issues found!`.

## 128. The dead-server sweep deleted a directory a live server had not finished using

`crates/or_ipc/src/server.rs` starts a project host in two steps:
`create_runtime_directory()` makes `<temp>/or-ipc-<uuid>/` with mode 0700, and only
then does `UnixListener::bind(&runtime_dir.join("s"))` create the socket inside it.
Between those two statements the directory exists and holds nothing. Every start
also calls `sweep_dead_runtime_directories()`, which removed any `or-ipc-<uuid>`
directory whose socket did not answer — and a directory with NO socket was, by that
rule, as dead as one whose socket refused.

So two servers starting at the same moment could destroy each other: A makes its
directory, B's sweep reads it as a corpse and deletes it, A's `bind` answers `ENOENT`.
The Debian gate caught it at `144901c6`, in a lane that has nothing to do with IPC:

```
---- attached_captions_cli_transcribes_reviews_and_imports_a_subtitle_file stdout ----
thread 'attached_captions_cli_transcribes_reviews_and_imports_a_subtitle_file' panicked
at crates/or_cli/tests/semantic_cli.rs:3854:6:
called `Result::unwrap()` on an `Err` value: Ipc(Io(Custom { kind: NotFound, error:
"binding local IPC socket (50 path bytes; TMPDIR 0; system temp 4): No such file or
directory (os error 2)" }))
```

`49 of 50 bytes` is the path length and `No such file or directory` is the missing
directory, not a missing socket — that message is what identified the race. The lane
passes when run alone, which is why nothing had noticed: it needs two cargo test
threads starting servers concurrently.

**The fix keeps the sweep and narrows what it may collect.** A directory whose socket
EXISTS but does not answer is unchanged — still collected immediately, because that is
a server that died without `Drop` and it is what the sweep is for. A directory with NO
socket is now given `SWEEP_EMPTY_DIRECTORY_GRACE` (60 s) before it may be collected:
within that window it is far more likely a server between `mkdir` and `bind` than a
corpse, and a corpse that has waited 60 s is still collected on the next start. The
Windows age rule is unchanged and now shares one helper, `younger_than(path, grace)`,
whose unreadable-`stat` answer is `true` — keeping a directory on a failed `stat` is
cheap, deleting a live session's runtime directory is not.

**Lanes.** `crates/or_ipc/src/server.rs::tests::an_empty_runtime_directory_that_may_be_starting_is_left_alone`
makes exactly the shape between `mkdir` and `bind` (the sweep's name prefix, no `s`
in it) and starts a real server, asserting the directory survives;
`::the_empty_directory_grace_is_long_enough_for_a_bind` refuses a zero grace so the
first lane cannot pass on a fluke. **Proven red** by setting the grace to
`Duration::ZERO`, which is the old behaviour:
`test server::tests::an_empty_runtime_directory_that_may_be_starting_is_left_alone ... FAILED`
at `crates/or_ipc/src/server.rs:1185`. The pre-existing lane
`a_runtime_directory_whose_server_is_gone_is_collected_at_the_next_start` (a socket
that exists and refuses) still passes, so the sweep still collects what it should.

**Verification.** `cargo test -p or_ipc --lib` → 13 passed. The full workspace run
that had failed once passed on re-run; the gate is the only place the race appeared,
which is why the lane asserts the mechanism rather than the symptom.

## 129. The skill provider published a Windows path its own contract rejects

Section 126 made `scripts/check-repo.sh` run the satellite catalogues' suites. The
next Windows gate failed `hygiene` on
`FAIL: tooling/dsh-or-skills: its own test suite failed (cd tooling/dsh-or-skills && node --test)`,
and the suite's own words were:

```
AssertionError [ERR_ASSERTION]: The expression evaluated to a falsy value:
  assert.ok(candidate.locator.path.endsWith('/SKILL.md'))
    at TestContext.<anonymous> (file:///C:/Users/hp/or-verify/tooling/dsh-or-skills/test/provider.test.mjs:56:12)
```

`tooling/dsh-or-skills/lib/provider.js` built the skill path with `node:path`'s
`join`, which answers `C:\Users\hp\or-verify\tooling\dsh-or-skills\skills\…\SKILL.md`
on Windows, and published that string as the candidate's `locator.path`,
`resourceBase.path` and `path`. Those three are the candidate CONTRACT the catalog
reads, and the contract says the path ends with `/SKILL.md`. So on Windows the
provider handed every consumer a path its own documentation rejects; Debian and macOS
passed because `join` produces forward slashes there.

**The fix** is one rule with a name: `publishedPath(path)`, exported from
`tooling/dsh-or-skills/lib/provider.js`, which answers `path.replaceAll('\\', '/')`
and is applied where the scan builds the path. Node reads a forward-slash path on
Windows without complaint, so one spelling serves both hosts, and nothing downstream
changed.

**Why the existing lane could not have caught it locally.** The lane asserted
`endsWith('/SKILL.md')` through a REAL scan of this repository, and on Linux `join`
never emits a backslash — so the assertion was green on the host where the bug was
written and red only on the host that runs it in anger. That is the same shape as the
earlier Windows-only failures (section 75's `path.endsWith('test/gateway_contract_test.dart')`,
section 118's `support/timeline_labels.dart`): a check whose subject is a platform,
written and proven on one. The rule is therefore a function a lane can call with a
Windows string on any host:
`publishedPath('a\\b\\SKILL.md') == 'a/b/SKILL.md'` and
`publishedPath('C:\\Users\\hp\\skills\\or-rust\\SKILL.md') == 'C:/Users/hp/skills/or-rust/SKILL.md'`,
plus a scan-wide assertion that no published path carries a backslash.

**Proven red on this host** by making `publishedPath` the identity: the rule lane
answers `Expected: "a/b/SKILL.md" / Actual: "a\\b\\SKILL.md"` and the suite reports
7 pass / 1 fail. With the rule restored: 8 tests, 8 pass.

## 130. The reading half of the catalog refused its own ids

Section 125 taught `or <catalog id> --help` to answer for the forty-one ids
`or commands --json` publishes. The catalog has a READING half too:
`or queries --json` publishes eleven ids that a planner and an MCP client are handed
exactly the same way, and all eleven answered

```
$ or project.summary --help
no help for `or project.summary`

Run `or --help` for every verb.
$ echo $?
2
```

while `or project summary --help` printed its line. Measured 2026-12-08, one session
after the writing half was fixed — the same defect on the other side of one file, and
the lane added in section 125 could not see it because it only read `commands --json`.

**The fix** is the same shape: `QUERY_VERBS`, eleven pairs beside `CATALOG_VERBS`, and
`catalog_verb` searches both. Six of the eleven needed a pairing no derivation can
reach (`project.sequences` and `project.sequence.timeline` read a `timeline` noun;
`timeline.sequence.settings` is spelled `timeline settings`), so the table is not a
formality.

**Two lanes, because there are two ways to drift.**
`every_query_id_answers_help_with_the_line_its_verb_prints` proves every published id
answers its own verb's line and names five shapes a derivation cannot survive.
`both_catalog_pairing_tables_describe_the_catalogs_they_serve` reads both tables out of
`crates/or_cli/src/main.rs` and compares each to its catalog through the binary IN BOTH
DIRECTIONS, so an id added to a catalog and an id removed from one both fail. Without
that second lane the pairing is a list nobody maintains, which is exactly how the
reading half was missed.

**Proven red** by renaming one pairing to `timeline.snapx`:
`query timeline.snap was refused: no help for `or timeline.snap`` and
`QUERY_VERBS must name exactly the ids its catalog publishes`.

**The lane caught its own parser first, which is worth recording.** The
both-directions lane failed with `CATALOG_VERBS must name exactly the ids its catalog
publishes` and left `timeline.sequence.set_frame_rate` out of its own reading — one
entry in `CATALOG_VERBS` is laid out over three lines, so matching the literal `("
`
skipped it. A lane that reads source text has to be proven against the text it reads;
the version that takes every quoted string and the even ones passes, and the mutation
above still fails it.

**Verification.** `cargo test -p or_cli --test commands` → 78 passed;
`cargo test --workspace` → 98 `test result: ok` blocks, 0 failures;
`cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo fmt --all`.

## 131. One documented verb answered "help" with a refusal

With both catalogs paired (sections 125 and 130), the next question was whether the
BLOCK itself is honest: is every verb `or --help` prints able to answer `--help`? A
lane now asks each of the 137 documented verbs in turn and checks exit 0, something on
stdout and nothing on stderr. One failed:

```
$ or mcp --help; echo $?
Usage:
  or mcp --descriptor PATH
  or mcp --pointer PATH

Serves Model Context Protocol tools over stdio for …
2
```

Exit 2 with the text on STDERR. That is the shape of a refusal — it is exactly what
`no help for `or timeline frobnicate`` looks like — so `or mcp --help` read as "this
verb does not have help" to any caller that checks an exit code, while the verb
obviously does: it had just printed it. The cause is one line in
`crates/or_cli/src/mcp.rs`: `"-h" | "--help" => return Err(usage())`. `mcp::run` is
dispatched before the general `--help` block in `crates/or_cli/src/main.rs:12`, so it
never reaches `help_lines_for` and answers in its own error channel.

**The fix** keeps the text and changes the channel: a new `print_help()` in
`crates/or_cli/src/mcp.rs` writes the block to stdout and the arm returns `Ok(())`.

**The lane** is `crates/or_cli/tests/commands.rs::every_documented_verb_answers_its_own_help_on_stdout`.
It parses the verbs out of the SHIPPED `or --help` block rather than a constant, so a
verb added to the block is covered the moment it ships; it expands `<undo|redo>`
spellings so both are asked; and it asserts only the CHANNEL — exit status, non-empty
stdout, empty stderr — not the shape of the line, because `or mcp --help` answers with
a `Usage:` heading and a paragraph explaining what it serves, which is help and not
the same shape as `or timeline tracks --help`.

**Proven red** by restoring `Err(usage())`:
`these documented verbs do not answer their own help on stdout: ["mcp (exit 2)"]`.

**Verification.** `cargo test -p or_cli --test commands` → 79 passed;
`cargo test --workspace` → 98 `test result: ok` blocks, 0 failures;
`cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo fmt --all`.

## 132. The fix for one platform's race broke the other platform's lint

Section 128 added `SWEEP_EMPTY_DIRECTORY_GRACE` to `crates/or_ipc/src/server.rs` for a
race that only the Unix sweep can have. The constant is read in exactly one place, and
that place is behind `#[cfg(any(target_os = "linux", target_os = "macos"))]`. So on
Windows it is a constant nothing reads, and this repository runs clippy with
`-D warnings`, which turns that into an error:

```
error: constant `SWEEP_EMPTY_DIRECTORY_GRACE` is never used
  --> crates\or_ipc\src\server.rs:62:7
   = note: `-D dead-code` implied by `-D warnings`
```

Debian and macOS passed the same revision, so the gate that caught it was the one that
compiles for the platform the code does not run on. The file already stated the rule
one screen above — `SWEEP_CONNECT_TIMEOUT` carries
`#[cfg(any(target_os = "linux", target_os = "macos"))]` with the comment "an unused
constant on Windows is a claim about code that is not compiled there, and clippy treats
it as an error in this repository" — and the new constant did not follow it.

**The fix is the cfg the neighbour already carries**, on the constant and on the lane
that reads it, with the reason stated where the next reader will look. The Windows
sweeper keeps its own hour inline, because there a named pipe leaves no file whose
absence could mean "about to bind", so the two hosts cannot share the number.

**What this cost.** A 1 365-second Windows gate, one full re-run, and the only
cross-platform signal in the session for two days. **What it teaches:** a constant read
under `cfg` must carry the same `cfg`, and a fix written for one platform's failure
mode has to be linted on the other. `cargo clippy --workspace --all-targets -D warnings`
on the host that RUNS the code says nothing about the host that merely compiles it.

## 133. The catalog handed out ids the CLI refused to run

Sections 125 and 130 taught both catalogs to answer `--help`. The next question is the
one that matters for an agent: can the id be RUN?

```
$ or timeline.clip.insert --project … --track … --media … --at 0/1 …
unknown command: timeline.clip.insert

did you mean `or timeline`?
$ echo $?
2
```

while `or timeline insert-clip …` did the edit. All fifty-two published ids behaved the
same way — forty-one commands and eleven queries — so the program published a vocabulary
and then refused every word of it, keeping the translation entirely in the caller's
head. `docs/…` guides told a planner to trust `or commands`; trusting it produced a
refusal.

**Why the help fix did not cover it.** `catalog_verb` was consulted only inside the
`--help` branch of `crates/or_cli/src/main.rs`. Dispatch happens earlier, through
`is_semantic_command`, which is a LIST OF NOUNS — `project`, `timeline`, `media` — and an
id's first word is a noun with a dot on it, so `timeline.clip.insert` never matched a
noun and fell through to `run_bootstrap`, which answers unknown commands. The two halves
of one contract were answered by two different code paths, and only one of them had
learned about ids.

**The fix is one function and one call site.** `dispatch_catalog_id(args)` rewrites the
FIRST argument when the whole of it is an id in either pairing table, and returns the
arguments untouched otherwise; `main` calls it before anything else. It reads the SAME
`CATALOG_VERBS`/`QUERY_VERBS` tables `--help` reads, so an id cannot be invocable and
undescribed, or described and inert. Verified behaviour: `or media.add` answers
`one of --project or --attach is required` (dispatch), `or version.1` still answers
`unknown command: version.1` (a word containing a dot is not an id), and `or media.get
--project … --id …` returns the media item.

**The lane** is `every_catalog_id_is_invocable_without_being_translated_by_hand`: it runs
all fifty-two ids and fails on `unknown command` OR on an empty success, then proves the
dotted non-id is still refused, then checks five ids dispatch to their real verb.
**Proven red** by removing the rewrite call — all fifty-two came back:
`these catalog ids are published but not invocable: ["project.rename", "history.undo", …]`.

**Verification.** `cargo test -p or_cli --test commands` → 79 passed;
`cargo test --workspace` → 98 `test result: ok` blocks, 0 failures;
`cargo clippy --workspace --all-targets -- -D warnings` clean; `check-repo.sh` green
after rebuilding the agent bundle (`node build.mjs`, 79 files).

## 134. The one preference file that was still written in place

Section 104 replaced every preference write with `writeJsonAtomically`
(`apps/or_app/lib/support/atomic_file.dart`) after measuring that
`editor-settings.json` had four writers sharing one `'${file.path}.tmp'`. Five stores
were converted: editor settings, narration settings, the welcome store, delivery memory
and the assistant settings. `apps/or_app/lib/library/creative_direction_store.dart` was
not, and it kept `await _file.writeAsString(...)` under a `JsonEncoder`.

That is not the same bug as §104 and it is the more dangerous half. This store's
`load()` catches `FormatException` and answers `const []`, which is right for a
hand-edited file and wrong for the app's own truncated one: the empty list is
indistinguishable from "this person has saved no directions". Measured 2026-12-08 with
a reader looping over `load()` while twelve saves of four hundred directions ran:

```
Expected: empty
  Actual: [1, 2, 3, 4, 6, 7, 8, 9]
a read landed on a half-written file
```

Seven of the reads answered "no directions at all" — while a person who had just saved
one direction was looking at the Library. Nothing was lost on disk; the file was
complete again microseconds later. The window where the app reports somebody's library
as EMPTY is the whole defect.

**How it was found, and why the earlier audit missed it.** §104's scan looked for the
`'${file.path}.tmp'` shape — a fixed temporary name — so a store that wrote with no
temporary at all was invisible to it, and the same was true of
`apps/or_app/lib/assistant/assistant_settings.dart`, which that section converted by
hand. The probe that finds it is a READER, not a writer: loop `load()` while saves run
and count the answers that come back empty. That is now the lane.

**The fix** is the call every other store makes:
`writeJsonAtomically(_file, {'version': 1, 'directions': [...]})`, which also gives it
the in-process serialisation on Windows that `atomic_file.dart` already carries.

**The lanes** are `a save is one step, so a reader never sees half a file` and `two
stores saving at once both survive` in `apps/or_app/test/creative_direction_store_test.dart`.
The first seeds the file BEFORE starting the reader, because "no file yet" and "half a
file" both answer the empty list and an unseeded run measures the empty case instead of
the torn one — that mistake cost one run. **Proven red** by restoring the in-place
write: `Actual: [1, 2, 3, 4, 6, 7, 8, 9]` with `a read landed on a half-written file`.

**Every other in-place write was checked, and each either repairs itself or reports.**
Measured by scanning every `lib/**/*.dart` that has a `load()` tolerant of a parse
failure, against whether it writes atomically:

| File | How a torn read behaves |
|---|---|
| `apps/or_app/lib/updates/resource_center.dart` `_recordInstall` | `removeSpeechRuntime` answers `The install record for the speech engine could not be read. Delete the folder yourself if you want it gone.` — reported, not silent |
| `apps/or_app/lib/assistant/agent_workspace.dart` (bundle files and manifest) | an unreadable manifest is "treated as an absent installation", so the next launch rewrites every file from the bundle |
| `apps/or_app/lib/assistant/assistant_controller.dart` (harness patch, `session-pointer.json`) | regenerated from state on the next launch; the pointer is what MCP reads and nothing else stores it |
| `apps/or_app/lib/production/voiceover_service.dart:274` (`textFile.writeAsString(text)`) | writes a transcript the caller just produced, then reports any `FileSystemException`; nothing reads it back |
| `apps/or_app/lib/updates/update_installer.dart:219` (`probe.writeAsStringSync('')`) | a writability probe; its whole point is to fail |

**The Windows gate then found the half of §104 that was still missing.** With the store
fixed, `e11e4c2c`'s Windows gate failed the NEW lanes:
```
PathAccessException: Cannot rename file to 'C:\Users\hp\AppData\Local\Temp\or-directions-…/creative-directions.v1.json',
  path = '…/creative-directions.v1.json.13756-9-1796714581365591.tmp' (OS Error: Access is denied, errno = 5)
```
Windows refuses `MoveFileEx` onto a destination another handle has open, and the lane's
own reader holds exactly that handle for the microseconds a small JSON file takes to
parse; POSIX lets the same rename through because the reader keeps the old inode. So
`writeJsonAtomically` — the helper §104 introduced and five stores already call — was
itself unreliable on the one platform where every store swallows a failed write. The
lone temporary name was fixed in §104; the REPLACE was not.

`replaceWithRetry` (`apps/or_app/lib/support/atomic_file.dart`) now retries a refused
rename eight times from 4 ms with a doubling wait, and reports when the budget is spent.
The seam is the `rename` argument, `@visibleForTesting`, because the failure cannot be
produced on Linux: a lane that only ran there would have called this impossible. The
lane `a replace a reader is holding is retried, not dropped` fails both refusals the way
Windows does and asserts the third lands, then asserts a permanent refusal is REPORTED
rather than swallowed. **Proven red** by setting the patience to nothing.

**A RETRY COUNT WAS THE WRONG SHAPE, and the next Windows gate said so.** With eight
attempts from 4 ms — about half a second of patience — the same two lanes failed again
on `4093d9d1`:
```
PathAccessException: Cannot rename file to '…creative-directions.v1.json',
  path = '…creative-directions.v1.json.3160-12-1796718796162129.tmp' (OS Error: Access is denied, errno = 5)
```
The lane's reader loops back to back, so it never leaves the half-second gap the count
assumed. A write has to outlast a reader that keeps REOPENING the file, which is a
duration, not a number of tries: `replaceBudget = Duration(seconds: 4)` (longer than any
parse a person waits through, still finite so a file another PROGRAM holds is reported
instead of hanging the save), the loop stops on `clock.elapsed >= replaceBudget`, and the
retry STAYS FREQUENT — `replaceBackoff = 4 ms` doubling only to
`replaceBackoffCap = 25 ms`. A growing backoff is the wrong shape for this failure: the
handle denying the rename is held for the microseconds a read takes, so a reader that
reopens the file as fast as it can close it is missed by almost every sparse retry. That
is what the third Windows attempt at `44900252` showed — with the cap at 250 ms the same
two lanes failed again — while a tight retry inside the same four-second budget has
hundreds of chances to land in the gap.

### The fourth round was the other half of the same door

With the retry frequent, the Windows gate at `57c28f28` failed ONE of the two lanes and the
message had changed shape:

```
Expected: empty
  Actual: [160, 163, 166, 174]
```

That is the store's own reader lane (§ this section's first paragraph): it counts reads that
answer "no directions" while twelve saves run. Four reads came back EMPTY. Not torn —
empty. Windows refuses a READ while another handle is replacing the file, and
`load()` caught `FileSystemException` and answered `const []`, which is right for a file a
person broke by hand and wrong for the app's own replace window. So the same defect had two
doors: a write that could not land (rounds 1–3) and a read that could not land (round 4),
and each store's "answer the defaults" habit made the second door silent.

`apps/or_app/lib/support/atomic_file.dart` gained `readStringRetrying(File file, {Future<String?> Function(File)? read})`
— same budget and the same frequent backoff as the rename, answering `null` for a file that
is not there (a first run is not a failure) and rethrowing a refusal that outlasts the
budget so a genuinely unreadable file is still reported. `CreativeDirectionStore.load` reads
through it: `final content = await readStringRetrying(_file); if (content == null) return const [];`.

The lane `apps/or_app/test/atomic_file_test.dart::a read the system refuses is retried, not
answered empty` uses the `read:` seam (a Linux host cannot produce the Windows refusal) and
asserts both refusals are retried, the content arrives, an absent file answers null, and a
refusal past the budget throws. The store's own lane still passes on Debian either way —
that is expected, and it is why the seam carries the proof rather than the lane that found
it.

**The rule, for the next store.** An atomic replace has two halves, and the read half is
the one that fails silently: a write that cannot land leaves a stale document, but a READ
that cannot land answers "you have nothing", and every store in this app is written to
answer defaults rather than throw. Four stores share `writeJsonAtomically`; only the one
whose reader answered empty has `readStringRetrying` so far, and the other three answer
defaults for the same reason and would lose the same way. That is a narrower claim than
"they all race" — it needs the same read lane before it counts. The lane `a reader that keeps coming back still gets
a write through` pins the shape rather than the number: the budget is at least 2 s, under
15 s, and the cap under a second.

**What this does not cover:** two PROCESSES writing one preference file still race
(there is one app per user, and closing that needs a lock file, not a temporary name).
The retry covers a reader that closes within ~1 s; a handle held longer than that is
still reported, which is the honest behaviour but does mean a save can fail on Windows
when another program has the file open.

## 135. The palette claimed a contrast floor nothing measured

`apps/or_app/lib/design/or_colors.dart` said, above `textMuted`:

```dart
// 4.5:1 or better on background, backgroundRaised and surface, so muted
// metadata stays readable rather than merely decorative.
static const textMuted = Color(0xFF828288);
```

`docs/reference/quality.md` repeats the claim in its attributes table ("4.5:1 contrast,
≥11 px type, 24/44 px hit areas") and names "headless guards in
design/ux-invariants.md" as its evidence. No guard existed. Computed for the first time
on 2026-12-08 with the WCAG formula:

| token | background | raised | recessed | surface | surfaceHover | surfaceSelected |
|---|---|---|---|---|---|---|
| `text` | 18.26 | 17.57 | 17.93 | 16.74 | 15.61 | 14.92 |
| `textSecondary` | 8.22 | 7.90 | 8.07 | 7.53 | 7.02 | 6.71 |
| `textMuted` 0xFF828288 | 5.21 | 5.02 | 5.12 | 4.78 | **4.45** | **4.26** |
| `danger` 0xFFE05A5A | 5.48 | 5.27 | 5.38 | 5.02 | 4.68 | **4.48** |

Everything clears on the three fills the comment named. Two tokens fail on the fills a
row takes exactly while a pointer is over it: the theme sets `hoverColor:
OrColors.surfaceHover` (`apps/or_app/lib/design/or_theme.dart:32`) and twelve surfaces
paint `OrColors.surfaceSelected`, including `apps/or_app/lib/screens/editor_shell_preview_screen.dart:5161`
(the rail's panel tabs), `apps/or_app/lib/motion/motion_library_panel.dart:599`/`:793`
and `apps/or_app/lib/screens/editor_timeline_panel.dart:515`. So the muted metadata and
the red error sentences were least readable in the state a person is most likely to be
reading them in.

**Two things were wrong, and only one is a colour.** The token was 0.24 short on
`surfaceSelected`; the CONTRACT was written for three fills while the app paints six.
Both were fixed: `textMuted` is `0xFF8A8A90` (worst 4.74 on `surfaceSelected`) and
`danger` is `0xFFE66060` (worst 4.81), and the invariant now names the six fills it is
measured against.

**The lane is `apps/or_app/test/color_contrast_test.dart`** — three tests: every text
token clears 4.5:1 on every fill; the arithmetic is anchored to two known answers
(white on black is 21:1, a colour against itself is 1:1) so a wrong implementation
cannot pass; and `motionSceneSwatches` is asserted to be a PALETTE rather than a copy of
the text tokens, because those colours paint artwork and "fixing" them would change a
person's scene instead of a label. **Proven red** against the old tokens:
`textMuted on surfaceHover is 4.45:1`, `textMuted on surfaceSelected is 4.26:1`,
`danger on surfaceSelected is 4.48:1`.

**The golden had to be re-recorded, and only on the host that draws it.** The change
moved two tokens, and `apps/or_app/test/goldens/workspace_panel.png` compares pixels, so
the macOS gate at `3d469743` failed on
`apps/or_app/test/goldens/workspace_panel.png: the workspace panel renders as a person
would read it` while Debian passed (that lane draws only on macOS — the file says why:
the same PNG differs by `2.29%, 8298px diff` between hosts because text hinting
differs). Re-recorded with `flutter test --no-pub --update-goldens
test/workspace_panel_golden_test.dart` ON the Mac and copied back; the image is 720x504
and the diff against the previous one is the muted-metadata glyphs. This is the cost a
palette change carries and the reason the token lane is cheap: it fails BEFORE a golden
run rather than after.

**What this does not cover.** The lane reads the token constants, not what each widget
draws: a widget that puts a `textMuted` glyph on an ad-hoc `Color(0x…)` still passes.
Composite cases (a translucent fill over a surface, an ink splash over a row) are not
modelled, and `apps/or_app/lib/motion/motion_scene_editor.dart` keeps its own
`0xFFE05A5A` swatch on purpose.

## 136. A lane reported the host's load as a broken contract

The macOS gate at `06887dea` failed `crates/or_cli/tests/commands.rs` on one lane:

```
---- the_json_flag_stops_being_ours_at_the_separator stdout ----
thread 'the_json_flag_stops_being_ours_at_the_separator' panicked at crates/or_cli/tests/commands.rs:2425:5:
or's own --json must still answer in JSON:
```

The message ends in an EMPTY string: the spawn printed nothing at all. Run by hand on
the same host, the identical command answered the envelope:

```
$ or tools run node --json -- /tmp/t.js --json
{ "id": "node", "stderr": "", "stdout": "[\"--json\"]\n", "success": true }
```

The lane already knew this shape. Its own text, twenty lines above, says `or tools run`
re-probes the tool before starting it (`node --version`), so a loaded host can answer
"ran but did not print a version" for ONE call and be fine on the next — "measured on
macOS under the gate's parallel load, after the probe above had already succeeded. That
is the environment, not the boundary this lane is about". The retry was written for the
tool-side spawn and NOT for the envelope spawn that follows it, so the half of the lane
that was already understood to be environment-sensitive stayed the half that failed.
The refusal's own words were dropped on the floor, which is why the assertion message
carried nothing.

**The fix is the same three-attempt loop, on the envelope call, with the same
`is_readiness_refusal` predicate and the same skip-with-the-door's-own-words exit.** A
skip is honest here in the way `docs/reference/quality.md` defines it: the lane is about
the separator between `or`'s flags and a tool's, and a host that cannot start the tool
has not answered that question. Anything other than a readiness refusal is still a
failure, and the assertion message now carries the stderr too, so the next reader does
not have to reproduce the empty string.

**Verification.** `cargo test -p or_cli --test commands` → 79 passed; `cargo clippy -p
or_cli --all-targets -- -D warnings` clean; `cargo fmt --all --check` clean.

**What this does not cover.** The retry is three attempts with no backoff, matching its
neighbour: a host whose `node` is genuinely absent for longer than three attempts still
skips rather than fails, and that is the trade the neighbour already made. The real
answer for this class is a lane that asserts the separator without starting a process at
all, which is what `every_tools_action_refuses_a_flag_it_does_not_take` does for the
other half.

## 137. One address a person was sent to, written down in four places

`harnessDownloadUrl` did not exist. The assistant settings dialog computed the address
to download from with its own `switch` over `AssistantHarnessKind`, and the two resource
panels each carried a copy of the DeepSeek address as a DEFAULT:

```dart
// apps/or_app/lib/updates/resource_center_panel.dart
this.assistantInstallUrl = 'https://github.com/deepseek-ai/deepseek-harness',
```

Neither field was ever supplied by a call site — the panels are mounted without it
(`apps/or_app/lib/screens/settings_screen.dart` builds both with no arguments) — so the
two literals were the only values that could ever reach a person, and the dialog's
`switch` was a third copy of one of them. A URL is not a rule the compiler checks, so
nothing would have noticed the day one of them changed: a person following the panel's
link would have installed a harness the app then did not start.

The measurement that found it was a scan for constructor parameters no call site ever
supplies. It reported eight; two of them (`AppShell.soundLibraryDirectory`,
`AppShell.welcomeStore`) are overrides a WIDGET LANE supplies and `soundLibraryDirectory`
has a fallback at `apps/or_app/lib/shell/app_shell.dart:3711`, one (`TransitionPreview.
period`) is a default a lane could set, three were the `onPreview` callbacks already
recorded as deliberate in the dead-field section, and the remaining two were these URL
literals. Only the URL pair was a defect rather than a supported override.

**The rule now lives in one place**: `harnessDownloadUrl(AssistantHarnessKind)` and
`const defaultAssistantInstallUrl` in `apps/or_app/lib/assistant/assistant_settings.dart`,
which is where the harness kinds are declared. The dialog calls it, and both panels take
`this.assistantInstallUrl = defaultAssistantInstallUrl` — the parameter stays, because a
lane may still want to name a different address, but the default can no longer drift
from the thing it means. Naming the constant `defaultAssistantInstallUrl` rather than
reusing the field's name was forced by the language: a default value cannot reference
the initializing parameter, and the first attempt failed with
`The instance member 'assistantInstallUrl' can't be accessed in an initializer`.

**The lane is `apps/or_app/test/assistant_harness_url_test.dart`** — every kind answers
an https address with a host; the three explicit harnesses are distinct; and `auto`,
`custom` and `dsh` all answer `defaultAssistantInstallUrl`, which is what makes a drift
between the panel's copy and the app's preference fail. **Proven red** by changing the
constant alone: `Expected: 'https://github.com/deepseek-ai/deepseek-harness-drifted' /
Actual: '…/deepseek-harness'` — the two agree today, and the lane is what keeps them
agreeing.

**A process mistake worth recording.** The first version of this lane was written into
`apps/or_app/test/assistant_settings_test.dart`, which already existed with 381 lines of
its own, and overwrote it. `git status` caught it immediately and `git show
HEAD:<path> > <path>` restored it; the new lanes went into their own file. Writing a
lane file without checking the name exists is the same class as the trap this repository
already records about probes.

## 138. One refusal, spelled in three places on the first two screens

`apps/or_app/lib/screens/home_screen.dart` and
`apps/or_app/lib/screens/projects_screen.dart` each opened `build` with their own copy:

```dart
const androidMessage = 'Project file access is unavailable in this build.';
```

and the Home welcome panel passed the same sentence a third time as a literal
(`reason: 'Project file access is unavailable in this build.'`, the disabled
`home-welcome-new` button). Two `const` declarations of one sentence plus one literal,
on the two screens a person sees before any project exists. Nothing compared them, so a
wording change would have reached one button and left the other. Same class as §137,
found the same way — the literal scan that reported 103 strings over 12 characters
appearing in more than one file.

**The reason now lives where the platform rules live**: `static const String
HostPlatform.projectFileAccessUnavailableReason` in
`apps/or_app/lib/support/host_platform.dart`, beside `revealLabel` (the other thing this
file already answers about what a host can do). Both screens read it, and the welcome
panel's literal is gone.

**The lane is `apps/or_app/test/project_file_access_reason_test.dart`**, and it took two
shapes. The first mounted both screens and looked for the sentence — that failed to
compile because `HomeScreen` takes fourteen required callbacks and `ProjectsScreen`
eleven, and writing thirteen no-op closures to assert one string is a lane that will
rot the next time either constructor changes. What it does now: asserts the constant's
exact wording, then reads the two files and fails when either spells the sentence itself
or fails to mention the shared name. **Proven red** by restoring the copy in
`projects_screen.dart`: `Actual: <true>` with the reason naming the file.

**What this does not cover.** A third screen may legitimately repeat a different
sentence, so the scan names two files rather than walking `lib`; and the lane checks that
the constant is READ, not that the value reaches a disabled button — the widget layer
would need the thirteen closures for that, and `home-welcome-new`'s disabled state is
already covered by `apps/or_app/test/widget_test.dart`.

## 139. Two sentences about the same event, written by the two halves of one conversation

The ACP harness exits; the client turns that into an exception and the controller turns
it into a transcript entry. Each built the sentence:

```dart
// apps/or_app/lib/assistant/acp_client.dart:378
code == 0 ? 'The harness stopped.' : 'The harness stopped with exit code $code.',
// apps/or_app/lib/assistant/assistant_controller.dart:666
exitCode == 0 ? 'The harness stopped.' : 'The harness stopped with exit code $exitCode.',
```

and the same shape sat on the motion side, where the tool panel and the editor's own
library each passed `'The motion clip could not be rendered.'` as a `fallback:`.

Neither pair was wrong today. Both were two spellings of ONE event with nothing
comparing them, which is the defect class §137 and §138 also belong to: a sentence is not
a rule the compiler checks, so the day one copy changes, the same exit is described two
ways in two places a person reads about it. The motion pair were also the only reason
that sentence appeared in a call site at all — `motionRenderFailure` already took a
`fallback`, and every caller passed the same one.

**The sentences now have owners.** `String harnessStoppedSentence(int exitCode)` lives in
NEW `apps/or_app/lib/assistant/assistant_stop_sentence.dart` and both halves call it;
`const String motionRenderFallback` lives in
`apps/or_app/lib/motion/motion_render_failure.dart` and is the DEFAULT of the parameter
the function already had, so the two call sites in
`apps/or_app/lib/screens/editor_shell_preview_screen.dart:1246` and
`apps/or_app/lib/motion/motion_library_panel.dart:214` pass `controller.error ??
motionRenderFallback` and nothing else. No wording changed.

**The lane is `apps/or_app/test/one_sentence_test.dart`** — the four shapes (exit zero,
a positive and a negative exit code, the fallback with no view, and a view message
still winning over the fallback). **Proven red** by changing the shared sentence to
`'The harness stopped unexpectedly.'`: `Expected: 'The harness stopped.' / Actual: 'The
harness stopped unexpectedly.'` in the callers' own test. That is the property that
matters: the lane reads the rule, so a change reaches every reader at once.

**What this does not cover.** The scan that found these pairs (38 sentences over 16
characters appearing in more than one file) mostly reports legitimate repetition — the
product name, `Developer Preview`, `Close tool panel`, and library CONTENT such as
`Cinematic documentary` and `Thanks for watching`, which are template text rather than
messages. A lane over that list would report a fixture as a defect, so it was not
committed; what was fixed is the subset where two copies describe the same event. The
remaining pairs were read and left alone deliberately.

## 140. Two floors sized for 200 % text, found at 300 %

Every text-scale lane in this repository ran at `2.0`. That is the scale the accessibility
guidance names most often, and it was also the scale the two shapes below were measured
at — so both passed, and both failed the moment the setting went to `3.0`, which macOS
and Windows both offer.

Probe: the compact editor journey at 320x440 with `"text_scale": 3.0`, run through
`python3 scripts/or_ui.py --target linux run`. It stopped on step 0:

```
step 0 (expect) exception: {'key': 'home-new-project', 'role': 'button'} -
Multiple exceptions (4) were detected during the running of the current test
A RenderFlex overflowed by 11 pixels on the bottom.
  Column Column:file:///…/apps/or_app/lib/shell/app_navigation.dart:307:18
```

`CompactNavigation` was a fixed-60 px bar (`SizedBox(height: 60)` around a `Row` of four
`Expanded` destinations) and `_CompactDestination` a fixed-60 px `Column` (a 20 px icon, a
3 px gap and an 11 px label). At 3.0 the label alone is 33 px, so every one of the four
destinations drew 11 px past its own row — the bottom bar of every compact screen, on the
platforms that offer the largest setting.

Fixed, both to a FLOOR rather than a height: the bar is
`ConstrainedBox(constraints: BoxConstraints(minHeight: 60))` around the `Row`, and the
destination is the same floor around a `Column(mainAxisSize: MainAxisSize.min)` with
`EdgeInsets.symmetric(vertical: OrSpacing.x1)`. The bar grows to what its labels need and
never shrinks below what it was; a lane asserts both halves (`height >= 44` for the touch
floor, `height >= 60` so growth is not hiding).

With the bar fixed, the same journey reached step 19 and stopped again:

```
step 19 (tap) exception: {'key': 'mobile-editor-tool-media'} -
A RenderFlex overflowed by 43 pixels on the bottom.
  Column Column:file:///…/apps/or_app/lib/screens/editor_media_library.dart:229:18
constraints: BoxConstraints(w=320.0, h=318.8)
```

That panel's `roomy` threshold — the one §71's work added, `>= 180` px, which decides
whether the search field, the count line and the wrapped action row are drawn — was a
constant chosen at 200 %. At 300 % the panel was given 318.8 px while its header, actions
and empty state needed 361.8. The threshold now scales with the text
(`constraints.maxHeight >= 180 * scale`, the scaler clamped to 1.0..2.0 because past 2.0
the actions are already one sideways-scrolling row and the furniture stops growing).

**The lane is `scripts/ui_scenarios/compact-300.json`** — the compact editor journey at
320x440 with `"text_scale": 3.0`, 35 steps. It fails on the old bar at
`step 0 (expect) … 4 exceptions … overflowed by 11 pixels` and, with only the bar fixed,
at `step 19 (tap) … overflowed by 43 pixels`; both reverted one at a time to prove each.
`apps/or_app/test/compact_navigation_scale_test.dart` pins the widget side: no overflow at
3.0, every destination at least 44 px and at least 60 px, and at 1.0 the bar is still
61 px (60 px of row plus the container's 1 px top border) — a floor that never tightens
would push the shell up on every ordinary window.

**The inspector followed, at the same scale.** `apps/or_app/test/inspector_scale_test.dart`
already scrolled the whole panel at 304 px, so it took one line to run it at 3.0 as well
— and the `COLOUR WHEELS` header (§92's fix turned the label into `Flexible`) failed:
```
A RenderFlex overflowed by 15 pixels on the right.
  Row Row:…/apps/or_app/lib/screens/editor_inspector_panel.dart:2633
```
`Flexible` gives the label permission to shrink; it does not give the BUTTON's own label
permission to wrap, and at 3.0 `COLOUR WHEELS` plus `Neutral` do not fit 304 px. The
header is a `Wrap(alignment: WrapAlignment.spaceBetween)` now, so the button drops to its
own line rather than the heading being ellipsised. **Proven red** by restoring the `Row`:
the 3.0 lane reports exactly that 15 px at that line, while the 2.0 lane passes on both
shapes — which is the whole reason the scale matters.

**What this does not cover.** Structures the two lanes do not reach: the dialogs, the wide
rail's other panels (`EffectBrowserPanel`, `MotionLibraryPanel`, `MeterPanel`) and the
assistant panel were probed only at 2.0, and §92–§100's clean results say nothing about
3.0. The next step is the same probe list at 3.0 over every wide lane, which is one line
of `text_scale` per copy and a few hours of wall clock, not a rewrite.

## 141. The wide window's three fixed widths, found at 300 % text

§140 fixed two shapes the compact journey walks and wrote down the gap: "the dialogs, the
wide rail's other panels and the assistant panel were probed only at 2.0". The first probe
of the wide editor at the largest setting found three more, all in chrome every editor
window draws:

```
A RenderFlex overflowed by 34 pixels on the right.
  Row Row:…/apps/or_app/lib/screens/editor_shell_preview_screen.dart:5166   (a panel tab)
A RenderFlex overflowed by 8.6 pixels on the right.                          (the other tab)
A RenderFlex overflowed by 7.4 pixels on the right.
  Row Row:…/apps/or_app/lib/shell/app_top_bar.dart:106                      (the wordmark)
A RenderFlex overflowed by 24 pixels on the right.
  Row Row:…/apps/or_app/lib/shell/app_top_bar.dart:181                      (the save-state word)
```

Each is the same mistake as §140's two, in a different shape: a box whose width was chosen
at 200 %.

* `_RightPanelTabButton` was a `Container(height: 28)` around a `Row` holding a label of
  any width — `BoxConstraints(w=144.0, h=24.0)` for a 144 px tab. It is
  `Container(constraints: BoxConstraints(minHeight: 28))` with vertical padding and the
  label in `Flexible(child: Text(…, maxLines: 1, overflow: TextOverflow.ellipsis))`. An
  ellipsis is the honest answer for a TAB: its semantics label and tooltip still carry the
  whole word, and growing the tab instead would take the rail's width from the content
  beside it.
* the top bar's `Opencut Reinforced` wordmark was a `Text` nothing could shrink. It is a
  `Flexible` now, so a window that needs the room gives it up in the wordmark — the brand
  box beside it already says OR — rather than in the project's own name, which sits in the
  `Expanded` beside it.
* the save-state word (`Unsaved` / `Saved`) beside the dot had the same problem one step
  later: with the wordmark fixed, the title shrank to its 161 px share and the fixed word
  beside it still drew 24 px past the bar. The block already follows "one save-state
  statement at a time: when the bar already carries a transient status the dot alone
  stands for the dirty state" — so the word is `Flexible` and ellipsises, and the dot at
  the same place keeps the state readable.

**The lane is `scripts/ui_scenarios/editor-wide-text-300.json`** — a project created at
1440x900 with `"text_scale": 3.0`, a pump and a shot, 8 steps. FAILS on the three old
shapes (`34`, `8.6` and `7.4 px`, each twice — once while the dialog is still up and once
after) and PASSES with the fixes. **Proven red** by restoring both files from HEAD, then
re-copying the fixed pair and re-running to green. `apps/or_app/test/wide_chrome_scale_test.dart`
pins the top bar in a widget lane: at 3.0 no overflow, and the project's own name is still
drawn (`workspace-project-name`), so a fix that hid the title instead of the wordmark would
fail.

**What this does not cover, and the probe list that would.** 86 of the 169 lanes are wide
(≥900 px) and still have no 3.0 variant; a campaign copying each one at `text_scale: 3.0`
was started (`/tmp/p300w`, `/tmp/run300w.sh`, `/tmp/scale300w.log`) and its first four runs
all stopped at `step 3 (tap) … confirm-new-project` for the same three chrome shapes fixed
here — which is why the list starts with the chrome rather than the panels. The campaign
must be re-run from the top now that its first blocker is gone.

## 142. A one-second bound that measured the host, not the timeout

The Windows gate at `2508600a` failed one test out of 839 in `or_core`:

```
---- media_probe::tests::timeout_kills_the_probe_process_and_returns_promptly stdout ----
thread '…timeout_kills_the_probe_process_and_returns_promptly' (19000) panicked at
  crates\or_core\src\media_probe.rs:1343:9:
assertion failed: started.elapsed() < Duration::from_secs(1)
```

Debian and macOS passed the same revision. The lane was not flaky in the sense of
"sometimes wrong": measured on that host it passed five times alone, 0.36–0.40 s of test
time and 760–820 ms of wall time each, and the same lane on Debian finishes in 0.17 s. The
gate runs 839 tests in parallel, and a machine doing that can take longer than a second to
spawn a process `rustc` had just written and to reap it.

What the test claims is NOT "this host is fast" — it is that the timeout path does not wait
for the stub's own two-second sleep. A one-second bound is three times tighter than the
property needs and twice as tight as the host can promise. The bound is now
`PROMPT = Duration::from_millis(1500)` — three quarters of the stub's sleep, so a probe
that waited the process out still cannot pass — declared beside the test with that reason,
and the assertion now prints how long it actually took
(`the probe waited {:?}, which is long enough that it may have waited for the stub's own
two-second sleep instead of its timeout`) so the next reader can tell a busy host from a
real regression without reproducing the gate.

**Nothing else changed, and that is the point.** The timeout itself is still 100 ms, the
stub still sleeps two seconds, and `MediaProbeErrorCode::ProbeTimeout` is still asserted
before the bound — the only thing narrowed was a guess about scheduling. Two other timing
assertions in the crate were read and left alone because they are already derived from the
code's own constants or from a protocol wait: `agreed_within` in
`crates/or_ipc/src/server.rs:1072` answers `elapsed < SWEEP_CONNECT_TIMEOUT * 10`, and
`crates/or_ipc/tests/live_host.rs:755` waits on a channel with a two-second
`recv_timeout` and then asserts the same two seconds.

**A bound that fails on a busy host is worse than no bound.** It teaches people to re-run
the gate, and the re-run passes, so the next real regression in that lane is dismissed as
the flake. The rule this repository already applies to performance claims — name the
workload, the host and the measured result — applies to a timing assertion too: state what
property the number is protecting, not how fast the machine happened to be.

## 143. The assistant panel's own furniture, at the largest text setting

§141 wrote down the gap and started the probe campaign that closes it: 86 of the 169 lanes
are at least 900 px wide and had no 3.0 variant. The second lane it reached was
`assistant-panel`, and it needed three fixes before it could finish — none of them in the
transcript the lane is about.

```
step 13 (tap) {'key': 'assistant-settings'}
  A RenderFlex overflowed by 162 pixels on the right.
  Row Row:…/apps/or_app/lib/assistant/assistant_settings_dialog.dart:374
```

The settings dialog's footer held a sentence in an `Expanded` and `Get a harness` plus
`Detect paths` as a plain `Row`; at 3.0 the two labels are wider than the dialog, so both
were drawn past its edge. It is `OrWordsWithAction` now — the shared shape whose whole
purpose is to stack the action under the words when they do not fit (§84, §85, §88).

```
step 17 (enter_text) {'key': 'assistant-composer'}
  A RenderFlex overflowed by 134 pixels on the bottom.
  Column Column:…/apps/or_app/lib/assistant/assistant_panel.dart:133
```

Two shapes behind that message. The panel's header was a `SizedBox(height: 38)` around a
label and three 32 px actions, and the right rail's tab strip had the same fixed 38 px — a
`Column` whose middle is the only flexible child draws a fixed header past its own bottom.
Both are `ConstrainedBox(minHeight: 38)` floors now. Then a six-line composer at 3.0
measured **291 px inside a 440 px panel** (measured directly: `TextField(minLines: 1,
maxLines: 6, fontSize 13)` at 3.0 answers `Size(290.0, 291.0)`), so the transcript had
nothing left. The composer's budget is in LINES and is now divided by the scale
(`_composerLinesOf`: six at 1.0, two at 3.0, never below one), because a budget written in
lines against a panel whose height is written in pixels has to move in the opposite
direction to the text.

Last, the waiting state — measured only once the lane could reach it:

```
A RenderFlex overflowed by 312 pixels on the bottom.
  Column Column:…/apps/or_app/lib/assistant/assistant_panel.dart:795
```

`_WaitingState` is a centred mark and a sentence naming the harness, inside a 24 px
padding, with no scroll: 312 px of a sentence nobody could read. It is a
`SingleChildScrollView` now, so a short rail scrolls the sentence rather than clipping it.
The sentence's length is not this file's to bound — it carries the harness's own name.

**The lane is `scripts/ui_scenarios/assistant-panel-text-300.json`** (23 steps, a
1440x900 window resized to the phone width by the journey itself, `text_scale: 3.0`):
FAILS at `step 13` on the dialog row and PASSES with the three shapes fixed.
`apps/or_app/test/assistant_panel_scale_test.dart` pins the panel at 320x440 and 3.0 and
asserts the property rather than the absence of a message: no overflow AND the composer is
less than half the panel, so a composer that grew to the whole rail would fail even though
it fits. **Proven red** by restoring the panel from HEAD: `A RenderFlex overflowed by 89
pixels on the bottom` at `assistant_panel.dart:133`. The 200 % lane
(`apps/or_app/scenarios assistant-panel.json`) still passes unchanged.

**The campaign's shape, so the next pass can continue it.** `/tmp/p300w/` holds one
`<stem>.json` per wide lane with `"text_scale": 3.0` — 86 files — and `/tmp/run300w.sh`
runs them one at a time into `/tmp/scale300w.log` with `name :: RESULT :: Ns :: step`
lines, skipping names already recorded PASS so an interrupted run resumes. It is
deliberately NOT a committed tool yet: the failure rate at 3.0 is unknown, and a sweep verb
that reports 40 red lanes is a report nobody actions. Once the list is down to the lanes
that genuinely need a different layout, the same pattern as `or_ui.py sweep` should carry
it.

## 144. A lane that asserted a sentence about the timeline from the Inspector

`scripts/ui_scenarios/auto-track.json` waited for `1 track` after confirming an insert.
At the largest text setting the lane stopped at `step 14 (wait_label) … no control labelled
/1 track/ appeared within 8000ms` — and raising the budget to 30 s did not help, while the
same lane passed at 1.0 and at 2.0.

It is not a product defect, and the tree dump is what says so. At 1280x800 with
`text_scale: 3.0` after the insert, the node IS present:

```
structure 'Timeline\n1 track · 1 clip'   left 972 top 594 width 296 height 104
button    'Video track V1, 1 clips, active, unlocked, not solo, position 1 of 1'
                                          left 0   top 631 width 368 height 58
```

The first of those is the INSPECTOR's summary row, and at 3.0 the inspector's own scroll
view puts it at y=594 while the viewport it scrolls inside ends at 518 — so the node is
offstage, and `find.bySemanticsLabel` (which the harness's `wait_label` uses) skips
offstage nodes while the tree dump keeps them. The timeline's real track row is at y=631
inside the timeline and is reachable.

**So the lane asked the wrong surface a question about the timeline.** It now waits for
`Video track V1, 1 clips` — the timeline's own row — with a 20 s budget, and passes at 1.0,
2.0 and 3.0. `scripts/ui_scenarios/auto-track.json` unchanged in every other step.

**The class this belongs to, and the rule it adds.** A `wait_label` is a question about what
the CURRENT viewport can reach, not about what exists; at a larger text setting a summary
that used to be on screen moves out of it, and the lane reports a missing control where the
product drew it one scroll away. Two things follow, and both are cheap:

* a lane that waits for a summary row should wait for the thing the row summarises, which
  is inside its own scroll view and does not move when another panel's furniture grows;
* when a 3.0 probe fails on a `wait_label`/`expect` that passes at 2.0, the tree dump — not
  a longer budget — is what separates "offstage" from "absent". `pump` plus `tree` costs one
  run; a budget of 30 s costs thirty seconds and answers nothing.

## 145. The commit bar's message had no height, and the panel paid for it

The third lane of the 300 % campaign, `cross-track-move`, stopped mid-drag:

```
step 17 (drag) {'key_regex': '^timeline-clip-[0-9a-f-]+$'}
  A RenderFlex overflowed by 14 pixels on the bottom.
  Column Column:…/apps/or_app/lib/screens/editor_inspector_panel.dart:4916
```

Fourteen pixels, twice in a measurement run and only after the drag began, which is what
made it hard to place: the drag puts a REFUSAL in the panel's commit bar, and that bar is
pinned under a scrollable list so every pixel it takes is the list's loss.

Measured directly with a widget probe at 320x350 and `text_scale: 3.0` plus the refusal
showing: header 52 px, divider 1 px, footer **143 px**, and the list it leaves 154 px — the
panel is 350. The sentence (`Enter values within the supported ranges. Percentages may use
decimals.`) had no `maxLines` and no `overflow`, so at 3.0 it wraps to as many lines as the
width needs and the `Column` draws past its own bottom.

The fix is the same call the shared snackbar already made (§87): `maxLines: 3` and
`overflow: TextOverflow.ellipsis` on the refusal. A message nobody can read because it is
clipped is worse than one that ellipsises, and the reason is in the code.

**The lane is `apps/or_app/test/inspector_footer_scale_test.dart`**, and it took four
attempts to make honest, which is worth recording because each attempt failed for a
different reason:

* tapping Apply with an empty string did nothing, because the panel's formatter rejects a
  value outside the field's range before Apply ever reads it — the reachable refusal is an
  EMPTY field, which the formatter allows as a partial entry and `_readSettings` cannot
  parse;
* `enterText` on a field that is off screen throws `Bad state: No element` from
  `WidgetTester.showKeyboard`, so the field has to be scrolled into view inside
  `inspector-scroll` first;
* the overflow only happens with the message present, so an assertion that merely pumps the
  panel passes against the unfixed code — that is why the lane types, applies, and only then
  asserts.
**Proven red** by removing the two lines from the refusal: `A RenderFlex overflowed by 334
pixels on the bottom` at `editor_inspector_panel.dart:4926` — 334, not 14, because the lane
holds a longer message than the journey's drag did, and the difference is the point: the bar
had no height at all, and the journey happened to catch it at 14.

**`scripts/ui_scenarios/cross-track-move.json`** now passes at 3.0 unchanged, and its 1.0 run
is unaffected.

**The message band shows up again at 3.0, and it is still the recorded open defect.** Four of
the 3.0 lanes that reach a project list trip on the same thing: `clip-speed`, `save-reopen`,
`reopen-twice` (all `step N (tap) not_hittable: {'key_regex': '^recent-project-'}` with the
witness chain ending in `RenderAnimatedOpacity -> RenderClipRect`) and `editor-journey`
(`timeline-empty-import-media` covered by `RenderParagraph -> RenderFlex -> RenderPadding`).
§98 measured the band at 1280x800 with 200 % text as 125 px tall across the whole window width,
sitting on a 33 px button; at 3.0 it is taller still, and on a 440-tall phone it covers nearly
half the screen. Nothing new is wrong here — this is the same defect — but the campaign is the
first thing to hit it four times, which is the argument for giving editor- and list-scope
messages a place in the layout rather than an overlay above it (`EditorTimelinePanel.guidance`
is the slot that already exists for the editor). Until that decision is taken, the three lanes
pass when the band has expired and fail when it has not, which is a race in the lane and a real
annoyance in the product.

**What this adds to the campaign.** Three lanes at 3.0 so far — `assistant-panel` (§143),
`auto-track` (§144, a lane defect), `cross-track-move` (this one) — and each found something
the 200 % passes could not: a six-line composer that took 291 px of a 440 px panel, a
sentence asserted from the wrong surface, and a pinned bar whose message had no bound. The
pattern behind all three is one sentence: **a height that a text setting can change must be
a minimum, a share, or a bound — never a constant.** Sixty-odd wide lanes have still not
been run at 3.0.

## 146. The command palette gave its list less than one row

Fourth lane of the 300 % campaign, and the first on a PHONE width (the other three were
wide windows). `library-compact` at 320x440 with `text_scale: 3.0` stopped before it reached
the library:

```
step 4 (tap) not_hittable: {'key': 'command-show-the-introduction'}
  the centre of {key: command-show-the-introduction} is covered by
  _ReusableRenderView -> IntegrationTestWidgetsFlutterBinding
```

`_ReusableRenderView` is the harness's own view, so the row's centre was OUTSIDE the dialog's
clip. Measured in a widget probe at the same size:

```
DIALOG Rect.fromLTRB(0.0, 0.0, 320.0, 440.0)
FIELD  Rect.fromLTRB(56.0, 104.0, 264.0, 152.0)
LIST   Rect.fromLTRB(56.0, 160.0, 264.0, 400.0)
PREVIEWROW Rect.fromLTRB(56.0, 344.0, 264.0, 460.0)
CENTRE Offset(160.0, 402.0)
```

The list had 240 px — enough for two rows — but the LAST row's box ran to 460 in a viewport
ending at 400, and its centre at 402 was below the clip. The harness's `tap` sends the pointer
at the centre and refuses it, correctly: the click would have landed on nothing.

Two defects were tangled here and only one was real:

* **A real one, at every scale:** the row drew the label and the trailing `Developer
  Preview` caption on ONE line inside a `Row` whose second child was not flexible. At 300 %
  that overflowed by **37 px** (`Row` in `apps/or_app/lib/shell/command_palette.dart`), with
  the caption's own word cut off at the dialog's edge. The caption is a fact a person needs
  BEFORE choosing that destination, so it now sits under the label in a `Column` — which is
  also what makes the row shorter instead of taller.
* **The one that stopped the lane:** the dialog's title was an unbounded `Text`, so at 300 %
  `Search commands` wrapped and took height the list needed, and the two gaps above the list
  were fixed. The title is now one line with an ellipsis, and the gaps tighten to `OrSpacing.x1`
  when the scaler is at or above 2.0.

**Proven separately, which is what the two commits record:** with only the caption stacked the
lane still failed at the same step (`PREVIEWROW` still ran past 400); with only the title and
gaps changed it PASSED, so the caption fix is a real overflow fix and the spacing fix is what
makes the palette usable at 3.0. Neither was kept on the strength of the other.

**The lane is `scripts/ui_scenarios/command-palette-phone-300.json`** — 320x440 at 3.0, the
palette opened with `cmd+k`, a search typed, the row tapped, and `Start here` (the Home panel
the Introduction lives in) asserted. Red against `HEAD`'s palette, green after. The widget
lane `apps/or_app/test/command_palette_scale_test.dart` holds the overflow half at the same
size, and its assertion names `command_palette.dart:283` in the failure so the next person
does not have to guess which row.

**What the campaign has now covered at 3.0:** four lanes, four defects, and a shape that has
held every time — `assistant-panel` (§143, a six-line composer in a fixed share), `auto-track`
(§144, a lane asking the wrong surface), `cross-track-move` (§145, a pinned bar with an
unbounded sentence), and this one (a dialog that measured its list against a title it never
bounded). Wide windows and phone widths fail for different reasons, so both halves of the
86-lane wide set and the 15-lane phone set still need a 3.0 pass.

## 147. A lane read an empty answer as a wrong one

Not a product defect: a lane that could not tell "the tool printed nothing" from "the tool got
the wrong argument". The macOS gate at `f3e33a78` failed one test of the whole workspace:

```
---- the_json_flag_stops_being_ours_at_the_separator stdout ----
thread '…' panicked at crates/or_cli/tests/commands.rs:2413:5:
the tool must receive its own argument, got:
 /
```

Both streams empty. The lane already knew this host could answer oddly — it retries
`is_readiness_refusal` three times for `is not ready`, `did not print a version` and `was not
found on PATH`, all three measured under the gate's parallel load — but an EMPTY answer
matches none of them, so it fell through to the assertion with nothing to assert on. The
preceding step in the same lane had already proved the boundary; the failure was the
environment, three retries short of a way to say so.

`answered_nothing(printed, stderr)` now joins the readiness retry at both call sites, and the
skip path reports it in the probe's own words like its neighbours. `cargo test -p or_cli
--test commands -- the_json_flag_stops_being_ours_at_the_separator` passes; the whole file's
79 tests pass on Debian.

**Why this is in the evidence page at all.** The gate caught a real inconsistency and the fix
is in the lane, not the product — which is the distinction that matters when the next reader
sees a green gate and assumes nothing was wrong. The rule it adds: a lane that shells out to
another program has three outcomes, not two — it answered, it refused, or it said nothing —
and the third one is the environment's, not the boundary's.

## 148. Three more lanes asked the Inspector for a fact about the timeline

The same mistake as §144, found three more times by the 3.0 campaign, which is why it is worth
its own section: `existing-project-import`, `image-import-timeline` and `illustration-video`
each waited for the INSPECTOR's summary row — `"1 track"`, `"1 track"`, `"1 track · 1 clip"` —
after inserting a clip, and at 3.0 that row scrolls out of the inspector's viewport while the
timeline's own track row is right there. Measured at 1440x900 / 3.0 after an insert:

```
structure 'Timeline
1 track · 1 clip'   left 1132  top 594  width 296  height 104   (offstage)
button    'Video track V1, 1 clips, …'   left 0     top 711  width 368  height 58    (reachable)
```

`find.bySemanticsLabel` — what `wait_label` uses — skips offstage nodes, so the first row is
invisible to the lane even though the tree dump keeps it; the tree dump is what proves the
product drew both.

The three lanes now wait for `Video track V1, 1 clips` (and `Video track V1, 1 clip` for the
single-clip regex) with a 20 s budget. All three pass at 1.0 and at 3.0, and the two that had
a 3.0 probe in the campaign (`existing-project-import`, `illustration-video`) went from FAIL to
PASS on the same run.

**Ask the surface that owns the fact.** A wait_label is a question about what the current
viewport can reach, not about what exists; the timeline owns "there is a track", the Inspector
summarises it, and a summary is the first thing a large text setting pushes off screen.

## 149. A file URI pasted together on Windows is not a file URI

Six lanes of `crates/or_web/tests/server.rs` failed on the Windows gate at `1f6bab98`, all at
the same line:

```
thread '…' panicked at crates\or_web\tests\server.rs:47:46:
called `Result::unwrap()` on an `Err` value: Invalid
```

Line 45 was `let uri = format!("file://{}", path.display());`. On Debian that is
`file:///tmp/…` — three slashes, an empty host, a path — and `MediaSourceUri::parse` accepts it.
On Windows the same expression is `file://C:\Users\hp\…`, where the part after `//` becomes
the URI's HOST, and `parse` refuses a non-empty host that is not `localhost`
(`crates/or_core/src/media.rs:87`). Every other shape in this project already builds the URI
from the PATH (`MediaSourceRef::from_file_path`); this fixture was the one place that pasted
one, so the defect only existed on the one host where pasting produces an invalid URI.

The fixture now calls `MediaSourceRef::from_file_path(path)`, and a lane beside it proves the
paste form is still refused on a Linux host — so the next person who reads the file cannot
reintroduce the shortcut without a red test. The conditional second half of that lane exists
because a POSIX host legitimately refuses to make `C:/…` absolute; what must never happen is a
URI whose host is a drive letter.

**The rule.** A path is not a string with a URI around it. `file://` plus a native path is
correct only where the path starts with a separator, which is one of the two hosts this project
supports.

## 150. A fixed drag is a distance the product has to keep

`reduce-noise` failed at 3.0 at `step 12 (expect) not_found: {'key':
'inspector-audio-gain_db'}` — the audit panel's own row, asked for by name, one tap after the
clip was selected. At 1.0 the same lane passed. The lane moved through the Inspector by FIXED
DISTANCES (`scroll dy: -420`), which is the shape §139 already refused for `effect-reset`: a
distance is a guess about how tall everything above the target is, and at 3.0 the rows above are
two to three times taller, so a -420 px drag lands somewhere the row is not.

Three fixed drags became three travels: `scroll_until` on `inspector-audio-gain_db`, on
`inspector-audio-noise_reduction_db` before the first assertion, and on the same field after the
`No reduction`/`18 dB` preset was tapped (an apply re-reads the settings and rebuilds the rows,
so the list is back at the top). `scroll_until` jumps the named list by position, stops at the
list's own end rather than a step count, and then calls `ensureVisible`
(`apps/or_app/integration_test/or_ui_scenario_test.dart`, `case 'scroll_until'`) — so a row that
moves because the panel above it grew is still reachable.

**Cost of getting this wrong twice in one file.** The first attempt replaced only the assertion
on `inspector-audio-gain_db`; the lane then failed at the same step, because the expect came
BEFORE the drag that was supposed to reveal the row and nothing travelled. The second attempt
replaced only the drag and left the expect, which passed at 1.0 and failed at 3.0. A lane needs
BOTH halves pointing at the row: the travel, and the assertion that follows it.

The lane now passes at 1.0 and at 3.0, and no product code changed — this is a lane defect, and
the rule is the one §139 wrote: travel to a row, never by a distance.

## 151. Two lanes waited for a heading that a large text setting pushes off stage

`viewer-transform` and `track-effects` failed at 3.0 for the same reason and neither named it:

```
viewer-transform  step 17 (wait) timeout: {'text': 'TRANSFORM'} — never appeared in 20000 ms
track-effects     step 18 (tap) not_found: {'key': 'effect-browser-entry-brightness'}
```

`TRANSFORM` is a section HEADING (`apps/or_app/lib/screens/editor_inspector_panel.dart:4977`),
the first thing above the fields it labels. At 3.0 the Inspector's own scroll view starts below
the playback-rate and layer-kind editors, so the heading is off stage — and `wait` uses
`find.text(skipOffstage: true)`, which cannot see it. The lane did not want the heading; it
wanted the x/y fields, so it now travels to `inspector-visual-x` with `scroll_until`.

`track-effects` tapped `effect-browser-entry-brightness` inside the effects dialog, whose
catalogue lives in a `ConstrainedBox(maxHeight: 260)` around a `ListView`. At 3.0 each tile is
roughly twice as tall, so `brightness` is below the 260 px viewport and the list — building
lazily — has never created it. The lane now travels to the tile through `effect-browser` first.

**Both are the §148 lesson in another costume: ask the surface that owns the fact, and travel
to it.** A heading above a list is not an anchor, and a `ListView` inside a fixed-height box is
not a list whose last row exists.

## 152. The Motion library's header cannot fit a 300 % text setting in a rail

Measured, not fixed, and recorded here because the number is what stops the next attempt being
a guess. `motion-library.json` and `motion-scene-edit.json` at 1440x900 / 3.0 failed at
`step 9 (wait) timeout: {'text': 'mountain'}`, and once the lane travelled to the asset
(`scroll_until` on `text: mountain`, the same step its 200 % twin
`motion-library-text-200.json` already had) the next wall appeared:

```
step 13 (tap) not_hittable: {'key': 'motion-add-to-scene'}
  the centre of {key: motion-add-to-scene} is covered by TextSpan …
```

Raising the panel's header from `SizedBox(height: 38)` to a floor (§145's shape) does expose the
real cause, and the exposure is worth the measurement: at 3.0 the header's row of five icon
buttons each take a full 48 px tap target, so the panel's pinned rows (header + render row +
actions) need more height than a 320x408 rail gives the whole panel —

```
320x408 rail, three scales, one controller:
  1.0  no exception      motion-library-scroll (0,76)-(320,348)   [272 px of list]
  2.0  no exception      motion-library-scroll (0,266)-(320,312)  [ 46 px of list]
  3.0  overflow 555 px   motion-library-scroll (0,741)-(320,741)  [  0 px of list]
```

The list collapses to zero before the panel even has a picture to show, and the pinned rows
draw past the bottom by 555 px. Two conclusions that are decisions rather than work:

* the five import actions must become one menu at large text (a tap target per icon cannot
  shrink), which is a design change rather than a spacing fix;
* a rail 320 px wide cannot hold a 300 % text setting for this panel at all, so the panel needs
  a minimum height it can refuse to shrink into — the shape `roomy` already uses for the header.

Neither is done here. The two lanes keep their new travel step (which is a real improvement: the
asset is reachable at 3.0 on a wide window) and remain red at 3.0 in the rail, which is the
honest state of a panel whose furniture does not fit.

## 153. A close the shell asked for was reported back as a session that ended on its own

`save-reopen`, `reopen-twice` and `clip-speed` all failed at 3.0 on `step N (tap) not_hittable:
{'key_regex': '^recent-project-'}` with the witness chain ending in
`RenderAnimatedOpacity -> RenderClipRect`, which §148/§98 recorded as the message band and left
open as a design decision. It is a product defect with a smaller cause than the band's size.

`_handleProjectEvent` (`apps/or_app/lib/shell/app_shell.dart`) treats `event.kind ==
'session_closing'` as news:

```dart
if (event.kind == 'session_closing') {
  _clearActiveProject(session);
  _showUnavailable('The attached local project session was closed.');
  return;
}
```

But closing a project emits that same event, so every ordinary Close — and every Close the shell
itself performs to switch projects — put `The attached local project session was closed.` over a
session nobody had ended but the person. On the Projects screen that band lands over the Recent
Projects rows, which is exactly the row these three lanes then had to tap.

The shell now knows which closes it asked for: a `_sessionBeingClosed` field, set by
`_closeSessionOnPurpose(session, {required bool discardUnsaved, bool discardRecoveryCheckpoint})`,
which the three deliberate closes (`_leaveCurrentProject`'s clean and discard paths, and the tab
close) call instead of `widget.projectGateway.close`. The handler reads it once and shows the
sentence **only when the shell did not ask**, which is the case the sentence describes: a runtime
that ended the session under the window.

All three lanes pass at 3.0 with **no pump past the band** — the earlier attempt added
`pump 4500` before the tap and passed, which is the wrong fix because it makes the lane wait out a
message a person would still have to dismiss.

`projects-screen` also gained `scrollKey: const ValueKey('projects-scroll')` in
`OrPageLayout` (`apps/or_app/lib/screens/projects_screen.dart`), like `home-scroll`,
`library-scroll` and `settings-scroll`: at 3.0 the Workspace panel above Recent Projects puts the
first recent row at `top 1069` in an 800 px window, so a lane had no way to travel to it. The
three lanes now `scroll_until` that key.

**What this leaves.** §98 stands: an *editor*-scope message still covers the timeline's own
controls (`editor-journey` still fails at `step 16 (tap) not_hittable: timeline-empty-import-media`),
and the fix there is the `guidance` slot the timeline toolbar already has. That is unchanged by
this section, which only stopped the shell from speaking when it had nothing to report.

## 154. A travel step with a step count is a budget nobody renewed

`echo-clip` failed at 3.0 with the least informative verdict the harness can print:

```
OR UI scenario "echo-clip-scale300" failed: null
```

`null` because the failure was not a step's: `scroll_until` ran out of TIME, the runner tore down
the binding mid-frame, and the report's reason became
`the linux runner exited 1 … binding.dart 3082:12 … '_pendingFrame == null': is not true`. The
progress log named the truth:

```
2026-12-09T03:02:49.873348 step 15/30 scroll_until
2026-12-09T03:03:37.884200 step 15 timed out          <- 48 s, the default 8 s budget plus settle
```

Four travels in this lane still carried `"steps": 24` / `12` / `16` — a count from before
`scroll_until` stopped treating a count as a budget (§ the note in
`apps/or_app/integration_test/or_ui_scenario_test.dart`: *"`steps` is no longer a budget"*). At
3.0 the inspector's rows are two to three times taller, so the target needs more travelling than
it did, and the step's real budget stayed at the default 8 000 ms. The step count was dead weight
the scenario believed was a limit.

The four travels now carry `budget_ms: 20000` and a stroke of `-800` px, with the dead `steps`
removed. Passes at 1.0 and at 3.0.

**It was not one lane.** The same dead count was in **eleven** travels across three more lanes —
`effect-bypass` (5), `glow-and-grain` (3), `spin-zoom-blur` (3) — all with the 8 000 ms default.
All eleven now name a `budget_ms: 20000` and double their stroke, and every one of the three lanes
passes at 3.0 unchanged otherwise. A grep for `scroll_until` with `steps` is the check;
`grep -c '"steps"' scripts/ui_scenarios/*.json` under a `scroll_until` line should be zero.

**The lesson for the harness, not just the lane:** a `scroll_until` that fails reports
`no widget matched` or `never appeared`, and a `scroll_until` that runs out of time reports nothing
at all — it takes the binding down with it and the report says `failed: null`. A campaign that
only reads verdicts will file those two the same way.

## 155. Three panels that could not be read at 300 %, and the one trade that fixed all three

The campaign's last five red lanes were all "a control reached by a tap that should not have
failed" — and all five were a panel spending its height on prose at the expense of the thing a
person opened it for. Each got a fix measured against the lane that named it, at 1.0 and at 3.0.

**`motion-scene-import` — `A RenderFlex overflowed by 6.5 pixels on the right` from
`apps/or_app/lib/motion/motion_scene_editor.dart:1336`.** The position row put four nudge
`IconButton`s beside the label and the numbers, and a tap target cannot shrink while text can. The
row now becomes a `Column` — facts on one line, the nudge cluster right-aligned on the next — when
`MediaQuery.textScalerOf(context).scale(1) >= 2.0`, and stays one `Row` below that, so the 1.0
layout is untouched.

**`motion-scene-edit` — `step 15 (tap) not_hittable: {'key': 'motion-add-text'}` with the witness
chain ending in `TextSpan -> RenderParagraph -> RenderPositionedBox`.** "Add text" and "Add asset"
are `OutlinedButton.icon`s in an `Expanded` pair; at 300 % their labels are wider than half of a
320 px rail, so each button's label painted over the other button and the tap landed on the
neighbour. Centring the label (`textAlign: TextAlign.center`) did NOT fix it — measured, the lane
still failed at the same step. A `_buttonPair(first, second)` helper now stacks the pair into two
full-width rows at ≥ 2.0 and keeps the `Row` below it; both call sites (`_sceneActions()` and
`_sceneEditor()`) use it.

The same lane then exposed the panel's own bottom block:
`A RenderFlex overflowed by 22 pixels on the right` (`motion_library_panel.dart:462`, the
`motion-scene-on-timeline` row) and `A RenderFlex overflowed by 18 pixels on the bottom` (the
panel's `Column` at `:366`, `constraints: 320.0x397.8`). Those two rows are pinned — one holds the
insert action — so they cannot buy room by scrolling. They are now wrapped in
`MediaQuery.withClampedTextScaling(maxScaleFactor: _pinnedRowMaxTextScale)`, with
`const double _pinnedRowMaxTextScale = 2.0;` carrying the reasoning, which is exactly the trade
the timeline's track header already makes (`_trackHeaderMaxTextScale` in
`apps/or_app/lib/screens/editor_timeline_panel.dart:2920`).

**`relink-credit` — `step 9 (tap) not_hittable: {'key': 'media-actions-0c05c256-…'}` covered by
`RenderParagraph -> RenderFlex -> RenderPadding`.** Not the message band this time: a tree dump of
the tool column at 1440x900 showed the three import actions at **98 px each** (`Import Media`
`8,148 304x98`, `Import Folder` `8,250 304x98`, `Relink 1 Missing…` `8,352 304x98`) and the media
`ListView` left with **14 px** (`0,564 320x14`) — so the row was a sliver and the timeline's own
track header was drawn over it. The actions are controls, not prose, and they are now wrapped in
`MediaQuery.withClampedTextScaling(maxScaleFactor: 2.0)` at
`apps/or_app/lib/screens/editor_media_library.dart` — the same trade, for the same reason.

All four lanes (`motion-library`, `motion-scene-edit`, `motion-scene-import`, `relink-credit`,
`motion-starter`) pass at 3.0 with no change to what they assert; `glow-and-grain`,
`spin-zoom-blur`, `effect-bypass`, `save-reopen`, `reopen-twice`, `clip-speed`, `echo-clip` pass at
3.0 too. `flutter test --no-pub` → `+1357 ~6`; `cargo test -p or_app_bridge` → `366 passed, 0
failed, 16 ignored` plus six smaller lanes all `ok`.

**What was left red here, and was closed in §156.** `editor-journey` at 3.0 failed at `step 16 (tap)
not_hittable: {'key': 'timeline-empty-import-media'}` — §98's message band over the timeline's only
button. This paragraph first read that as a decision about where editor-scope messages live and
pointed at the `guidance` slot; the actual answer was the editor's own inline `_ProjectNotice` row,
which already carried every other statement about the editor, and the import summary now goes there
when the editor is open. `editor-journey` passes at 3.0 and at 1.0. `wrong-selector` remains the
campaign's deliberate negative control.

## 156. The editor already had a row for a statement about the editor

§98 and §155 both left `editor-journey` red at 3.0 on `step 16 (tap) not_hittable: {'key':
'timeline-empty-import-media'}`, and both said the fix was the timeline toolbar's `guidance` slot.
That was the wrong slot, and the reason it looked like the only one is that the band looked like the
only place an import's closing statement could go.

It never was. `_ProjectNotice` (`apps/or_app/lib/screens/editor_shell_preview_screen.dart:3986`) is
a row INSIDE the editor's own `Column`, above the panes — the key is `project-notice` — and it
already carries every other statement about the editor: `'Caption file exported.'`,
`'Illustration added to the timeline.'`, a recovery notice with its own Discard action. It cannot
cover a control because the panes are laid out BELOW it, which is the property §98 was looking for
when it concluded a `bottomInset` could not help.

So `_importMedia`'s closing statement now goes where the other editor statements go:

```dart
if (_editorOpen) {
  setState(() => _projectNotice = message);
} else {
  _showUnavailable(message);
}
```

The Projects screen has no editor row, so an import started there still ends in the band, which is
what a person on that screen expects. The `guidance` slot stays what it is — the guided step — and
nothing about the timeline's layout changed.

**Measured.** `editor-journey` at `text_scale: 3.0` (1440x900) passes, step 16 included, with the
band no longer drawn over the button; at 1.0 it passes unchanged;
`scripts/ui_scenarios/editor-journey.json` at 1.0 and `media-decode-refused` (which waits for the
BAND's words on a refused decode, from the editor) both still pass, so the one caller that needs
the band in the editor — a decode refusal — is untouched because it does not come through
`_importMedia`'s summary. `flutter test --no-pub --concurrency=8` → `+1357 ~6`.

**What this changes about §98's conclusion.** §98 measured that the band was 125 px tall at 200 %
and would still cover the button at 3.0, and concluded the answer was a design decision about where
editor-scope messages live. The decision was already made — the editor has an inline row and had
had it all along; what was missing was that an import's summary, produced in the shell, was never
routed to it.

## 157. A step that ran out of time was the one failure the harness could not name

§154 found `echo-clip` at 3.0 reporting

```
OR UI scenario "echo-clip-scale300" failed: null
```

and blamed the lane's dead `steps` counts. The counts were real and were fixed. The `null` was a
separate defect in the harness, and it is worse than a wrong verdict because it names nothing to
look at: `_Runner.run` cleared `ok` and `break`ed on a `TimeoutException` without recording any
reason, so `fail('…failed: ${runner.firstFailure}')` printed the string `null`.

Three things had to change for the verdict to be readable, and each was found by re-breaking it.

1. **The step says so.** On a timeout the runner now writes
   `step N (<op>) timed out after <guard> ms (<selector> in <scroll>)`, where `N` is the same index
   every other verdict uses — `_executeStep` numbers from `results.length` — so a report and the
   runner's own line agree. The first attempt added one and printed `step 3 (pump)` in the log
   beside `step 2 (pump)` in the report, for the same step.
2. **The transcript says so.** `_executeStep` never returns for a step it ran out of time on, so
   that step's `_StepResult` stayed `status: ok` and landed in the JSON as a PASS-looking row —
   and `scripts/or_ui.py`'s `failure_reason()` builds the report's sentence from that transcript.
   The timeout branch now writes `status: timeout` and the detail into `results.last` before it
   breaks.
3. **The report stops printing `None`.** With the transcript honest, the sentence read
   `step 2 (pump) timeout: None - timed out after 48000 ms`: `failure_reason()` interpolated
   `step.get('selector')` unconditionally, and a `pump`, a `shot` or a `key` has no selector. The
   selector is now printed only when the step had one.

**The witness** is `pump 120000` against the 8 000 ms default: the guard is `budget + 40 000`, so the
step times out with no product failure involved at all. Before: `RESULT: OR_UI=FAIL
(timeout-witness)` and a report whose `reason` was `the linux runner exited 1: … '_pendingFrame ==
null': is not true`, which is the teardown talking. After: `step 2 (pump) timeout: timed out after
48000 ms`, identical in the report and in the runner's line.

`scripts/test_or_ui.py::test_a_step_that_ran_out_of_time_names_itself` holds all three: a
`status: timeout` row with no selector answers a sentence with no `None` and no `runner exited`, and
the same row with a selector still names the widget. The older lane beside it,
`test_every_runner_names_the_step_that_failed`, caught the first attempt at the format — inserting
the selector before the status broke `step 9 (expect_text) not_found`, the shape macOS has always
answered — so the sentence keeps that shape and only omits a selector it does not have.

It also explains §154's second symptom: the `binding.dart 3082:12 '_pendingFrame == null'` line is
what a torn-down binding says, and reading it as the failure is what sent the first investigation
after the frame pump rather than after the step.

## 158. The row §156 moved a message into had no height limit, and no lifetime

§156 routed an import's closing statement to the editor's inline `_ProjectNotice` row and measured
`editor-journey` at 3.0 passing. Two things that row had never needed were now load-bearing, and both
were wrong.

**Height.** The row sits above the panes in `EditorShellPreviewScreenState.build`'s `Column`, so
its height comes out of the workspace — and an import summary is a long sentence. At
`text_scale: 3.0` in a 320x440 window it was taller than the editor:

```
A RenderFlex overflowed by 586 pixels on the bottom.
Column:file:///home/huou07/Projects/OR/apps/or_app/lib/screens/editor_shell_preview_screen.dart:2636:18
constraints: BoxConstraints(w=320.0, h=262.0)
```

`compact-editor-200` said 88 px at the same size. The row now honours a text scale two lines can
carry (`MediaQuery.withClampedTextScaling(maxScaleFactor: 2.0)`) and never takes more than a third of
the workspace (`ConstrainedBox(maxHeight: (constraints.maxHeight * 0.33).clamp(0.0, 220.0))`), scrolling
inside that instead of clipping. A message is not worth the workspace it is about.

**Lifetime.** A `SnackBar` expires; a row does not. So the sentence stayed until something replaced it,
and `compact-editor-journey` step 10 — `wait_label_absent 'Imported .*selected files'`, the lane that
proves a refused picker leaves no news behind — waited 20 s and then said
`a control labelled /Imported .*selected files/ was still present after 20000ms`. The row now keeps
the band's own lifetime: `_showEditorNotice()` in
`apps/or_app/lib/shell/app_shell.dart` arms `_projectNoticeTimer` for `OrSnackBar.displayDuration`
(4 s, `apps/or_app/lib/widgets/or_widgets.dart:18`), cancels any previous one, clears only if the
message is still the one it armed for, and is cancelled in `dispose()`.

**The open limit this leaves, and the two trades that were REVERSED to keep it open.** At 320x440 the
compact split gives the timeline two sixths, the fixed 272 px track header leaves the lane viewport
48 px, and a five-second compound clip measures `272,261 48x48` — so a `secondary_tap` on it opens no
menu and the drill-in is reachable only through the Inspector sheet (the handoff's item 3, which its
own note called "lands under the dock"; the dock was never the cause). Two fixes were measured and
dropped:

- **Give the timeline two thirds whenever two sixths would be under 140 px.** It made
  `sequence-drill-in-remove` at 320x440 pass and broke
  `short compact viewer does not overflow once frames exist`
  (`apps/or_app/test/widget_test.dart:12704`), which mounts 320x440 with a 4 s preview range and
  asserts `preview-next-frame` exists: a viewer that loses its transport cannot step a frame at all.
  `Found 0 widgets with key [<'preview-next-frame'>]`. The viewer's transport is a control used every
  few seconds; a 48 px lane at least scrolls.
- **Narrow the track header so the lane gets the room.** Every step overflowed the header's own `Row`
  (`editor_timeline_panel.dart:3481`) at 200 % text: 160 px → `A RenderFlex overflowed by 54 pixels on
  the right`, 216 px → 14, 244 px → 18, across three widget lanes. The five 40 px targets do not
  shrink and the label that ellipsizes cannot buy back 60 px.

So the 4:2 split and the 272 px header both stay, with the measurements recorded where the next
reader will meet them (`_compactLayout`'s comment, and the note beside
`_timelineTrackHeaderWidthFor`), and the phone-width lane is written down as a limit rather than paid
for with a control.

**Verified**: `flutter test --no-pub --concurrency=8` → `+1357 ~6`, and `compact-300`,
`compact-editor-200`, `compact-editor-journey`, `compact-timeline-tools`, `sequence-drill-in-remove`
(1440x900) all PASS.

## 159. One rule at both funnels, instead of a special case at one of them

§156 fixed one caller. `_importMedia`'s closing statement went to the editor's row when the editor
was open, and every OTHER transient statement in the editor — 116 `_showUnavailable` call sites and
7 `_showNotice` ones — still drew a band over the bottom of the window, which in the editor is the
timeline. So the same defect §98 measured was still reachable from a hundred doors; the one that
happened to have a lane written against it was fixed.

The rule belongs at the funnel, not at the caller:

```dart
// apps/or_app/lib/shell/app_shell.dart, _showUnavailable
if (_editorOpen) {
  _showEditorNotice(message);
  return;
}
// ... and the same branch in _showNotice.
```

Three things stay as they were, deliberately:

- **The band is still the answer off the editor.** The Projects and Home screens have no such row.
- **A message with an ACTION is still the band's.** The export's completion carries the host's
  `revealLabel` and a callback (`OrSnackBar.show(..., actionLabel:, onAction:)`); the row has no
  button to put it on, and a reveal that silently loses its button is worse than a band.
- **The 58 px dock inset stays** in the band's path, for every screen that still reaches it.

**One widget lane changed, and its claim did not.** `stale recovery opens canonical project and can be
discarded` (`apps/or_app/test/widget_test.dart:13020`) asserted `project-notice` was ABSENT after the
discard, as a proxy for "the recovery notice went away". Discarding raises its own confirmation
through `_showUnavailable`, which now lands in that row — so the key is present and the row says
`Stale recovery checkpoint discarded.`. The lane now asserts what it is about: the recovery sentence
and the `discard-stale-recovery` button are gone, and the confirmation replaced them. A lane that
asserts a container is empty stops being about the thing it was written for the moment the container
gains a second tenant.

**Verified**: `flutter test --no-pub --concurrency=8` → `+1357 ~6`; `editor-journey`,
`compact-editor-journey`, `media-decode-refused` (which waits for a refusal's words from the editor
and now reads them in the row), `save-reopen` and `compact-300` all PASS at 1.0, and
`editor-journey` and `compact-300` at 3.0.

## 160. One motion-insert exchange was written out three times, with three copies of its words

A scan for long English sentences that appear in more than one file under `apps/or_app/lib` and
`crates/` found nine. Three of them are the same exchange —

```
'Open a project before adding a motion clip.'
'Motion clip added to the timeline.'
'The rendered clip could not be inserted.'
```

— and behind each sentence sat the same five-step flow: resolve an output path, materialise, refuse
or insert, record the insert, say what happened. It is written three times: the library panel's
**Add to timeline** (`_insert`), the same panel's **Render again** (`_renderAgain`), and a drag of a
library asset onto the timeline in `apps/or_app/lib/screens/editor_shell_preview_screen.dart`
(`_insertMotionAsset`). Two of the three also built the file name themselves — sanitise the label,
append epoch milliseconds, `.mkv` — so a path derived from a library entry's own name was assembled
in two places.

This is the shape `busySentence` (evidence §56) and `EXPORT_DESTINATION_IS_A_FOLDER` (§112) were each
extracted to stop, and the risk is the usual one: the copy nobody reads is the copy that rots.

`apps/or_app/lib/motion/motion_insert.dart` now holds the three sentences (`motionNeedsProject`,
`motionClipAdded`, `motionClipNotInserted`), `motionInsertSentence({required bool added})`, and
`motionOutputPath(String? directory, String label)`. The panel's private `_outputPath` delegates to
it, both of its notice sites call `motionInsertSentence`, and the screen's drag path calls both —
which removed that file's last use of `dart:io`.

**What was NOT folded, and why.** The control flow stays where it was: the panel's `_working` flag
and `setState`, the screen's `MotionAssetDragData` and `_dropTime`, and each site's `MotionInsertSource`
for the insert log are genuinely different facts about the same steps. And **Render again keeps its
own sentence pair** — `'Motion clip rendered again.'` / `'The re-rendered clip could not be
inserted.'` — because a second render is a different event from a first, and collapsing the two pairs
would delete the word that says so. The sharing stopped at the point where the sentences stop being
the same claim.

**Verified**: `flutter analyze --no-pub lib` → `No issues found!`; `flutter test --no-pub
--concurrency=8` → `+1357 ~6`.

## 161. The travel loop settled twenty frames per 320 px, so a deep row timed out instead of being reached

The 3.0 campaign found `audio-eq` failing at `step 14 (scroll_until) timeout: {'key':
'inspector-eq-toggle'} - timed out after 48000 ms (selector {key: inspector-eq-toggle} in
inspector-scroll)` — a sentence §157 made possible, which is why it could be diagnosed at all.

The row was there. The same step with `budget_ms: 120000` PASSED, and `audio-eq` at 1.0 passes with
the default budget, so this was neither a product defect nor an absent control: it was the harness
crawling. `scroll_until` jumped the list by 320 px and then called `_settle()` once per step, and
`_settle()` is twenty pumped frames each followed by a real 8 ms delay — 0.2–0.5 s per 320 px. At
3.0 the inspector's rows are several times taller, so the EQ toggle is several times further down,
and 256 steps of that cannot finish inside the guard (`budget + 40 000` = 48 s).

A lazy list builds the rows a jump reveals on the next LAYOUT, which is one pump away. The loop now
does that:

```dart
position.jumpTo(next);
await tester.pump();
await tester.runAsync(
  () => Future<void>.delayed(const Duration(milliseconds: 8)),
);
```

The expensive settle did not go away, it moved to where it belongs: it still runs once after the
loop, before "the row is absent" is concluded, so a row that arrives late is still found. And the
"not yet" paths keep their real waits — a scroll view that has not appeared and an extent that is
still zero both pump and sleep until the budget expires.

**Measured**: `audio-eq` at `text_scale: 3.0`, default 8 000 ms budget → PASS (was a 48 s timeout).
Both failure paths still fail, and with their own sentences:
`scroll_until: the scroll view inspector-scroll never appeared` (a witness whose scroll view is never
drawn) and `scroll_until: no widget matched {key: inspector-never-drawn}` (a witness with a real
inspector scroll view and a row that is never built).

## 162. A lane that assumed its control was on screen

The 3.0 campaign's next stop was `audio-levels`:

```
audio-levels :: FAIL :: 52s :: step 15 (tap) not_found: {'key': 'tool-add-audio-track'} - no widget matched
```

Measured rather than assumed: at `text_scale: 3.0` in the same 1440x900 window, the Audio tool panel's
list is `140..578` and its own **Add audio track** button is drawn at `top 738, height 90` — built,
below the viewport, so an ordinary finder skips it and `tap` answers `not_found`. A person reaches it
by scrolling the panel, which is what the panel is for.

The scroll view already carries the key this needs — `editor-tool-actions-scroll`
(`apps/or_app/lib/screens/editor_shell_preview_screen.dart:4758`) — and its own comment records the
same class of failure from `record-voice-permission` at 3.0. The lane simply never travelled:

```json
{"op": "scroll_until", "selector": {"key": "tool-add-audio-track"},
 "scroll": "editor-tool-actions-scroll", "dy": -320}
```

**Verified**: `audio-levels` PASSES at 1.0 and at 3.0 with that one step added, and the step is a
no-op at 1.0 because the button is already visible there.

**What this one is and is not.** It is a lane defect, not a product one: the control is reachable and
drawn. The lesson is the one `record-voice-permission` already taught and this lane had not learned —
a scripted journey may not assume a control is on screen at a text setting it was not written at, and
the fix is to travel rather than to widen a tolerance.

## What was NOT done, and why

- **The export dialog's 11 px report is CLOSED as not reproduced, not as fixed.** See
  section 96: the whole export question now runs at 320 wide with a 200 % text setting,
  `Continue` is reachable, the encode finishes, and the run log carries no overflow.
  The original report's cause was never identified — two attempts on the dialog's
  `actions:` changed nothing — so nothing in the product was changed on that account.

- **No new crate, manager, service or abstraction.** The sequence removal is a
  callback on the panel that already knows which sequence is open.
- **No project-format change.** Every verb used here already existed and already
  had its undo entry, validation and capacity checks.
- **The bottom message band still covers the control under it** (section 98). Two
  journeys stop on it at a 200 % text setting; the cause is known and the fix is a
  presentation decision, so no code changed.
- **Nothing about plugins or Rive.** Plugin System stays deferred; Rive stays an
  optional component behind its official C++ runtime.

## Gate

`bash scripts/local_gate.sh debian` at `949dd54c` + this tree: hygiene, rust,
clippy, format, flutter-static, flutter-analyze, flutter-tests → all `ok`, 155 s,
`"skipped": []`. The new lanes run inside the existing `flutter-tests` lane; the two
Rust lanes are untouched by the ceiling fix (`crates/or_app_bridge` compiles, its
4 lanes pass).

After the gate fixes in section 7, `53943a26` gives all seven lanes `ok` on all three
hosts, each with `"skipped": []`:

| host | verdict | wall clock | report |
|---|---|---|---|
| Debian 13 | `passed` | 156 s | `docs/evidence/.local-gate/debian.json` |
| macOS 27.2 arm64 | `passed` | 140 s | `docs/evidence/.local-gate/macos.json` |
| Windows 11 (MINGW64) | `passed` | 654 s | `docs/evidence/.local-gate/win11.json` |

Sections 8 and 9 were verified on Debian with `bash scripts/local_gate.sh debian`
at `af1df7de` + section 8 (157 s) and at `bf5aa514` + section 9: seven lanes `ok`,
`"skipped": []` in both, 1 132 Flutter lanes green.

The same host reported 1 282 s on `63e0ad39` with the same tree: that run built the
workspace from cold in a worktree that had never been compiled, and the second reused
the target directory. The cold number is the honest cost of a first run on Windows,
and it is the reason the report carries `seconds` at all.

Section 11 was verified on Debian at `3d072c9c`: `cargo test -p or_cli --test
commands` 66 passed, `cargo fmt --all -- --check` clean, `cargo clippy --workspace
--all-targets --locked -- -D warnings` clean, `bash scripts/check-repo.sh` passed,
`editor-journey` `OR_UI=PASS` (53 steps). The macOS host at the same commit:
`{"label": "macos", "status": "passed", "seconds": 226, "skipped": []}` — in the working
copy that already had `apps/or_app/.dart_tool` and a staged FFmpeg prefix.

Sections 12-14 were verified on Debian at `3faf69f8` + this tree: seven lanes `ok`,
162 s, `"skipped": []`; `python3 -m unittest scripts.test_or_ui` 12 tests OK;
`python3 -m unittest scripts.test_linux_ui_preflight` 26 tests OK;
`bash scripts/check-repo.sh` passed (1822 tracked files). The seven effect journeys
whose assertions section 12 corrected each re-ran to `OR_UI=PASS` on Debian/Xvfb.

Section 15 was verified by `cargo test -p or_app_bridge --test refusal_sentences`
(7 tests) with both mutants reverted cleanly, by the widget lane
`a failed illustration render says why in words, not in a wire code`, and by the whole
Dart suite (1 133 lanes). Sections 14-15 together left `python3 -m unittest
scripts.test_or_ui` at 12 tests OK.

Section 14 was verified by running it: the two glTF journeys refuse with the sentence
quoted above on this host (glTF 0.137.0 installed) and pass the precondition check with
`OR_COMPANION_ROOT=/tmp/empty-companions`, where `or tools list --json` answers
`gltf missing`; `companion-lottie-run` refuses because Lottie is not installed. The
`failure_reason` half is asserted by two hermetic lanes and was seen in the sweep log
itself.

The macOS failures recorded above and in section 13 were host and history defects, not
product regressions, and the pattern is the same both times: a precondition a fresh
worktree does not inherit. The lesson section 7 states in the other direction holds —
a host precondition belongs in the gate, not in a shell one-liner somebody retypes —
and section 13 is what it costs when the repair is documented but only fires on the
next run.

Sections 20-22 were verified on Debian (`bash scripts/local_gate.sh debian`: seven
lanes `ok`, 155 s and 194 s, `"skipped": []`), on macOS at `ce3c51dd`
(`{"status":"passed","seconds":144,"skipped":[]}` in `~/or-verify`) and on Windows at
`7b7767a2` (`{"status":"passed","seconds":1070,"skipped":[]}`) — the Windows figure is
a cold `target` directory plus a rebuilt `libsqlite3-sys` bindgen output, and the same
commit took 413 s when that build script had failed.

Section 23-24 were verified on Debian at `fc33cbb0`: seven lanes `ok`, 159 s,
`"skipped": []`; the Dart suite 1 137 lanes; `python3 -m unittest scripts.test_or_ui`
17 tests OK. `voiceover-local` re-ran to `OR_UI=PASS` with the committed stand-in
answering, and the three declared-state refusals were read off the harness itself
rather than assumed.

Sections 23-24 and the per-platform folder fix were verified at `1e3d77e4` on all three
hosts, each with `"skipped": []`:

| host | verdict | wall clock | command |
|---|---|---|---|
| Debian 13 | `passed` | 155 s | `bash scripts/local_gate.sh debian` |
| macOS 27.2 arm64 | `passed` | 138 s | `bash scripts/local_gate.sh macos` in `~/or-verify` |
| Windows 11 (MINGW64) | `passed` | 807 s | `bash scripts/local_gate.sh win11` in `C:\Users\hp\or-verify` |

A declaration is not a deletion, and it is worth saying so with a measurement:
the five journeys section 21 and 24 made host-specific were then RUN on the host they
name, in `~/or-verify` on macOS at `8eb31d73`:

| scenario | macOS | what it measures there |
|---|---|---|
| `performance-profiles` | `OR_UI=PASS` (10 steps) | the encoder list says `h264_videotoolbox (hardware)` |
| `performance-receipt` | `OR_UI=PASS` | `measured export-end-to-end: repeat=1 p50_ms=3818.5 p95_ms=3818.5` |
| `production-voice-music` | `OR_UI=PASS` (28 steps) | narration through the installed macOS voice, music ducked under it |
| `real-project-edit` | `OR_UI=PASS` (25 steps) | unchanged; it was already macOS-declared |
| `production-export`, `production-per-clip` | `OR_UI=BLOCKED` | `a declared fixture is missing: /tmp/or-real-prod/real317.orproj` — the 542-clip tree the 2026-11-15 workflow built, correctly reported rather than failed |

The one Linux-only counterpart re-ran on Debian: `performance-profiles-linux`
`OR_UI=PASS`, `h264_vaapi (hardware)` from this host's own encoder list.

Sections 56 and 57 were verified on three hosts at `95791006` and then at
`d8d302f6`: Debian `{"label":"debian","status":"passed","seconds":160-168,"skipped":[]}`,
macOS `{"label":"macos-d8d302f","status":"passed","commit":"d8d302f6","seconds":146,"skipped":[]}`
and Windows `{"label":"win11-d8d302f","status":"passed","commit":"d8d302f6","seconds":1518,"skipped":[]}`
— the Windows figure is a cold `target` directory plus a rebuilt `libsqlite3-sys`
bindgen output, and the same tree takes 760–900 s once it is warm.

## The sweep this page came from, in one line

141 shipped scenarios driven on Debian/Xvfb at `7b7767a2`: **123 PASS, 6 FAIL,
10 BLOCKED**. Each of the six was then re-run individually at `3d5dd94b`:

| scenario | at 7b7767a2 | at 3d5dd94b |
|---|---|---|
| `template-motion` | FAIL (runner crash) | `OR_UI=PASS` — transient |
| `speech-model-manager` | FAIL (`remove-whisper-small-…`) | `OR_UI=PASS` |
| `voiceover-local` | FAIL (`Connected`) | `OR_UI=PASS` — the product defect in section 23 |
| `speech-runtime-install` | FAIL (`tools-speech-install`) | `OR_UI=BLOCKED` — declared state |
| `assistant-edit` | FAIL (`Hello from AI`) | `OR_UI=BLOCKED` — live provider |
| `assistant-motion` | FAIL (`demo-motion…mkv`) | `OR_UI=BLOCKED` — live provider |

So **126 PASS, 0 FAIL, 15 BLOCKED** of 141, and every BLOCKED names a state the
machine does not have plus the command that would settle it. Only one of the six was a
product defect; the other five were the harness asserting things about a machine
without saying so.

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
