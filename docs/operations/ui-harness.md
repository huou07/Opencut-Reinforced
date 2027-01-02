# Agent-Facing UI Harness

Last reviewed: 2026-12-05

Scope: how to drive the real application by semantics instead of coordinates, and
how to read the result. Prefer this over screenshots, MCP or vision.

## Entry point

`python3 scripts/or_ui.py` drives the real app by widget key, semantics label
(exact or regex), visible text, role or dialog-scoped control, and writes a
step-by-step transcript with action, selector, result, elapsed ms, screenshot and
semantics snapshot.

```sh
python3 scripts/or_ui.py screens                       # inventory screens
python3 scripts/or_ui.py tree --name editor            # semantics tree + dump
python3 scripts/or_ui.py shot --name editor            # screenshot at viewport
python3 scripts/or_ui.py act --label "Import Media" --role button
python3 scripts/or_ui.py run scripts/ui_scenarios/editor-journey.json
python3 scripts/or_ui.py --viewport 390x844 run scripts/ui_scenarios/compact-editor-journey.json
```

On this Mac the default target is `macos`: it builds and launches the real
desktop app through the Flutter integration test and reads artifacts from the
host filesystem. A 1440x900 window launches in about twenty seconds.

The run also names the CLI the assistant edits through (`OR_CLI_PATH`, the
checkout's `target/debug/or`), because a debug build has no packaged CLI beside
it and its working directory is not the checkout.

`--target linux` runs the same scenario on Debian under Xvfb, and `--target
windows` runs it on the Windows host through `flutter test -d windows`, from the
SDK at `C:\orb\flutter\bin` — it is installed there and NOT on the default
`PATH`, so a harness run on that host needs that directory added first, or
`windows_flutter()` finds nothing and the target reports BLOCKED. The Windows run
needs three things the Mac does not: the Flutter entry point is
`flutter.bat` (a bare `flutter` never resolves through `subprocess`), the
FFmpeg shared libraries the bridge links must be reachable (`FFMPEG_INSTALL_PREFIX`
or `OR_FFMPEG_PREFIX`, whose `bin` the harness prepends to `PATH`), and a
screenshot step records `shot-*.png.unavailable.txt` instead of an image,
because the Windows test binding has no raster surface for `RepaintBoundary`
to read back. Everything the transcript reports — keys tapped, labels seen,
timing — still comes from the real app, so behavioural evidence is complete and
only the pixels are missing.

On Debian, `FFMPEG_INSTALL_PREFIX` is not enough for a Linux run: the harness
prepends the prefix's `bin` to `PATH` for Windows, and a Linux build links the
FFmpeg shared objects, so `LD_LIBRARY_PATH` must name the prefix's `lib` in the
environment that starts `or_ui.py`. Without it the app dies in `setUpAll` with
`Failed to load dynamic library 'libor_app_bridge.so': libavutil.so.60: cannot
open shared object file`, which reads as a broken scenario rather than a missing
library. Measured on Debian 2026-12-13:

```sh
export PATH="$HOME/.cargo/bin:$HOME/or-build/flutter/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/or-build/ffmpeg-8.1.3-install/lib"
export FFMPEG_INSTALL_PREFIX="$HOME/or-build/ffmpeg-8.1.3-install"
python3 scripts/or_ui.py run scripts/ui_scenarios/editor-journey.json
```

Before any Windows run, clear the native-asset temp target the Flutter build
leaves behind: a stale `%LOCALAPPDATA%\Temp\frb_native_assets_*` makes the run
stop at `Building native assets failed` with no test line, which reads as a code
defect and is not one (the real cargo error names a missing `bindgen.rs` under
`libsqlite3-sys`). `docs/reference/testing.md` carries the full text.

Run one scenario at a time: every run rewrites `apps/or_app/build/ui-harness/`,
so two concurrent runs (or a run started while another is finishing) corrupt each
other's transcript and report. `scripts/or_ui.py sweep` exists to make that
mechanical instead of remembered — it starts each lane and waits before starting the
next — and it is the only supported way to run a whole pass; see "Running every lane"
below. When the tooling fails to foreground the app
before the first step (`Failed to foreground app; open returned 1`), the harness
retries the launch once with a clean artifact directory; a second failure is
reported, never folded into a pass.

A run is reproducible: each one points the app at its own look store and effect
usage store (`OR_PRESET_ROOT` and `OR_USAGE_ROOT` under the report directory) and
`reset_run_stores` deletes both before the app launches. Without that, a second
run of the same scenario began with the first run's state — `effect-favourites`
found the FAVOURITES group it was about to create and `effect-preset` found the
look it was about to save, both reading as product defects.

`python3 scripts/or_tree_outline.py <tree-*.json>` prints one line per node with
its global rect and actions — the fast way to read a screen.

## Scenario format

A step is one JSON object. Notable ops: `tap`, `secondary_tap` (opens clip
context menus), `drag` (selector + `dx`/`dy` + optional `steps`), `resize`
(`width`, `height`), `scroll_until` (selector + optional `scroll` key, `dy` and
`steps`), and `fixtures` (including `copy:<path>`, which imports a real file
through the real picker and resolves it from the repository root). Use
`scroll_until` rather than one large `scroll` for a section below the fold: long
inspectors build rows lazily, so a single drag parks the list at the bottom and
`ensureVisible` cannot find a row that was never built. `scroll_until` looks for
the row whether or not the viewport currently has it on screen (`skipOffstage:
false`) and then reveals it, because a long list builds a row and scrolls it back
out: `video-clip-audio` failed `no widget matched {key: inspector-audio-gain_db}`
on every host while the row existed at 8 500 px of a 9 451 px list. A `copy:` fixture ending in `.orproj` becomes the
project the scenario opens (copied to `scenario.orproj` in the scenario
directory, so a save never writes into the repository fixture); other `copy:`
fixtures are media.

**Assertions about the saved file.** `expect_file` / `expect_no_file` only say a
file exists. `expect_file_json` takes a dot path into the staged project
(`project.timeline.tracks.0.clips.0.settings.value.effects.0.kind`, numeric
segments indexing lists) and compares the value; adding `"absent": true` asserts
the address does **not** exist, which is the only way to say "that effect is
gone" — a missing value and a missing entry both read as null, so a value
comparison cannot tell them apart. Use these whenever a journey's claim is that
the *project* changed rather than that a panel showed a number: the track-mixer
defect of 2026-11-15 passed a UI journey while the file stayed at unity.

**One file per picker answer.** The harness picker stub returns exactly one staged
file from `openMediaSources()`, so a scenario can import one file per gesture even
though the real picker is multi-select. A journey that needs a video and an audio
clip on two tracks therefore cannot be written against this stub; it is a limit of
the stand-in, not of the product, and the multi-select path itself is covered by
`apps/or_app/test/widget_test.dart` ("Import Media adds each selected source through
the gateway").

`assistant-panel` covers the assistant the harness can actually judge: the panel
connects, the empty state and composer appear, a turn is sent. `assistant-edit`
adds what only a live provider can answer — the reply and the edit it makes — so
run it where a model is configured, not as a regression check. Both it and
`assistant-motion` now declare `"requires": {"provider": "live"}` and are refused
unless `OR_UI_LIVE_PROVIDER=1`: a sweep that ran them anyway spent 120 s and
240 s waiting for text only a model could produce, and reported two failures
beside the journeys that are verdicts.

Right-click a clip by its own label rather than a key regex with
`allow_multiple`: the first clip in the lane is rarely the one under test.

`viewport`, `text_scale` and `device_pixel_ratio` describe the window a person
has. The last two exist because a layout that only holds at 100 % and 1.0 holds
on almost no real machine: `text_scale` is the system text-size preference and
`device_pixel_ratio` is the display density, and both are echoed into the run
transcript so a report states the geometry it measured.

A `tap` is hit-tested before it is sent: if the widget's centre is covered — a
modal barrier above it, or a lane that clipped it — the step fails with
`not_hittable` instead of reporting a success that did nothing. `WidgetTester.tap`
does not check this itself, so without the guard a scenario can pass a step that
never reached the app and then fail later naming the wrong control.

`real-project-edit` is the one journey that runs against a person's own project
(`13.orproj` at `/Users/meomeo/Movies/13.orproj`, five tracks, 288 clips, 94
media files). It declares `hosts: ["macos"]` because the fixture is that host's
file, and its assertions are the ones a gate cannot make: the viewer reaches a
real texture (`wait_key ^or-viewer-texture-[0-9]+$`), a split raises the video
track's clip count from 34 to 35, and `cmd+z` brings it back to 34. It is the
journey that found the timeline Scrollbar assertion and the `Media 86c49dd7`
clip names.

A scenario may also declare `hosts` (the targets it is honest on) and
`precondition` (host state it needs, printed before the run). A `hosts` list is
enforced: a run on any other target is BLOCKED with the settling command rather
than FAIL, because a scenario that describes itself as macOS-excluded and then
fails on macOS is a false defect report. `precondition` is reported, not
enforced: the harness cannot know whether `~/.or/companions` holds the tool a
journey expects to install, so it prints the requirement before the run and
writes it into `report.json`. The sweep reads that field through the same
`require_*` guards a single run uses, which is what makes the preconditioned ones
BLOCKED rather than FAIL on a host that does not meet them —
`companion-install-uninstall` needs the glTF row to be *missing*, so it fails on
a host where a previous run installed it.

## Running every lane

`python3 scripts/or_ui.py --target linux sweep` runs every scenario under `scripts/ui_scenarios`
once, one at a time, and prints one `name :: RESULT :: Ns` line per lane plus a
tally. Use it instead of a hand-written loop: the loop gets four things wrong that
this verb has lanes for.

- **A sweep is sequential.** `scripts/run_linux_ui_preflight.py` holds one
  exclusive native lock, so two lanes started together answer `BLOCKED :: another
  OR lane or process holds the shared native UI lock` — the queue, not the
  product. `fuser -v /tmp/aeh-native-ui-1000.lock` names a holder if one exists.
- **A provenance sidecar is not a scenario.** `scripts/ui_scenarios/` holds
  `<media>.orprovenance.json` beside the media it describes, so a `*.json` glob
  reports `has no steps` as a product failure. Both the sweep and
  `scripts/test_or_ui.py` skip them by name.
- **BLOCKED is never folded into PASS.** It is counted in its own column and the
  sweep still exits 0; only a FAIL makes it exit 1.
- **An interrupted pass resumes.** A lane already recorded as PASS is skipped; a
  recorded FAIL or BLOCKED is re-measured, because FAIL may be yesterday's defect
  and BLOCKED was never a verdict at all.

`wrong-selector` is the negative control: it names a control the app does not
have, so it FAILS when the harness is healthy. It declares `"negative_control":
true`, and the sweep reports that as `expected-fail` — the other way round would
make a healthy sweep always show one failure and a broken harness none.

`--target`, `--report-dir` and `--viewport` are the parser's GLOBAL options, so they
go before `sweep` — after it they answer `unrecognized arguments`.

Flags: `--only TEXT` (repeatable, matches the file stem), `--timeout SECONDS`
(default 300, and a lane that overruns counts as FAIL), `--log PATH` (default
`apps/or_app/build/ui-harness/sweep.log`, appended and re-read to resume). A full
pass is about three hours on the Debian host — 168 lanes at 60-130 s each — so run
it backgrounded and read the log.

## Artifacts

`apps/or_app/build/ui-harness/<scenario>/` holds `scenario.json`, `run.log`,
`report.json`, and `artifacts/` with the transcript, screenshots and semantics
JSON. These are gitignored runtime state, not evidence records.

## Precondition: the local speech server

`voiceover-local` narrates through the local (keyless) speech server, so the
scenario needs one listening at `http://127.0.0.1:8000` before it starts. The
repository carries a stand-in for exactly that: run
`python3 scripts/fake_local_tts.py --port 8000 --log /tmp/fake-tts.log` in
another terminal. It answers `GET /health`, `GET /v1/voices`,
`POST /v1/voices` and `POST /v1/audio/speech` with a real 24 kHz mono WAV, and
it answers `404 Voice not found` for a voice it was not seeded with — the way
a server that restarted would.

Without it the run fails at step 19 waiting for `Connected`, which reads as a
dialog defect but is a missing precondition. The stand-in is committed rather
than left as a local scratch file: a journey the gate counts as evidence must
not depend on a file that is not in the repository. The scenario declares the
need (`"requires": {"local_tts": true}`) and the harness probes the port before
launching, so a host without the server now answers
`this scenario needs a local speech server answering on 127.0.0.1:8000, and
nothing is listening there` with that exact command in the settle line.

## Trap: injected keys do not drive text editing

`tester.sendKeyEvent` reaches the shell's `Shortcuts`/`Focus` layer, but in the
integration binding it does not run `EditableText`'s text-editing actions:
Backspace and paste appear to do nothing even when the app is correct. Assert
typing, Backspace, IME composition and clipboard behaviour in a widget test
against the real shell instead (see `test/assistant_input_test.dart` and the
"Backspace edits a dialog text field" test in `test/widget_test.dart`).

## Trap: the harness overwrites the Debug app bundle

`or_ui.py` builds through `flutter test -d macos`, so
`apps/or_app/build/macos/Build/Products/Debug/or_app.app` afterwards contains the
**integration-test entrypoint**, not `lib/main.dart`. Launching that bundle by
hand shows a black window because it waits for `OR_UI_SCENARIO_FILE`. Rebuild the
normal app before handing the path to a person:

```sh
# the harness debug bundle, not a package
harness_bundle=build/macos/Build/Products/Debug/or_app.app
cd apps/or_app && flutter build macos --debug
```

## Exit codes

`2` bad invocation/scenario, `3` BLOCKED (no guest, no Xvfb, another lane holding
the lock — the message names the settling command), `1` a step failed.

## Related

- [local-macos.md](local-macos.md)
- [verification.md](verification.md)
- [design/ux-invariants.md](../design/ux-invariants.md)
