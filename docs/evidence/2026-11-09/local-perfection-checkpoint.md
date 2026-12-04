# Local perfection pass — checkpoint

Last updated: 2026-11-10, 14:40 (Asia/Saigon). Base revision when the pass began:
`50d20202bf` on `main`. This increment is forty-nine local commits from
`3131a8f5` to the tip (`0abd2b86`). The six-lane gate ran at `c3f7f85d` on all
three hosts and passed; the two commits after it edit only this checkpoint and
`docs/reference/export-performance.md`, and `check-repo.sh` was re-run at
`0abd2b86` on macOS and Debian (and on Windows, see the gate section). Nothing is
pushed and nothing is synced as a release; `main` and `origin/main` still point
at `50d20202bf`. macOS, Debian and Windows
working copies are at the same revision. **Nothing in this pass has been
pushed, tagged or published.** The mission is local-only until the owner says
the result is complete.

Goal: `goal-e4b3df2e-bec5-4850-b2ca-33a325276947` (aegis; re-created this session
after `goal-cf6a8457-045c-4f3c-afa5-3250bf56f145` could not be resumed), six work
items — native SVG, honest companion catalog with a full in-app UI (one-click
setup, on/off, uninstall), per-platform native technology layers, another full
UI/UX bug pass on three hosts, benchmarks of every export format on the real
project `/Users/meomeo/Movies/13.orproj`, and no release while anything is open.

## 2026-11-10 increment: a companion you can start, and the three-host rows

### A companion now runs in the background, from the panel or the CLI

The catalog could only describe a tool; nothing in it owned a process, so
"start / stop / leave it running" had no meaning. `b7cb9b89` adds one:

- `crates/or_core/src/external_tools.rs` — `ToolDescriptor.run` (the tool's own
  command line, distinct from `probe`) and `ToolDescriptor.job`
  (`ToolJob { program, args, label, extension, seconds_hint }`) for a tool that
  can do something with no input file. At `b7cb9b89` FFmpeg's preset was a
  synthesised 20-second test pattern (`testsrc2`); `1954af08` replaced it with a
  job that encodes a file the person picks, because the test pattern needed an
  FFmpeg input the build OR links does not have — see "The FFmpeg job every
  supported build can run" below. `gltf` has neither `run` nor `job` (the
  `three` package has no CLI); `node` has `run` but no `job`.
- `crates/or_tools/src/process.rs` (new) — `<root>/<id>/process.json` holds
  `{id, pid, command, log, output, started_at_ms, ended_at_ms, stopped}`; the
  child runs through a generated wrapper (`run.sh` / `run.cmd`) that `cd`s into
  the companion folder, appends to `run.log`, and writes `OR_EXIT=<code>`, so an
  exit code survives the process that wrote it. A reaper thread records the end;
  `stop` TERMs the children (`pgrep -P`) and then the wrapper. Root is
  `$OR_COMPANION_ROOT` else `~/.or/companions` on every platform, chosen so the
  app, the CLI and an agent agree without knowing a bundle identifier.
- `crates/or_tools/src/lib.rs` — `run_tool` uses `descriptor.run` and keeps its
  prefix arguments. Before this, `or tools run lottie a.json b.mp4` executed the
  *probe* command with the caller's arguments, i.e. `npx a.json`, silently.
- `or tools start <id> [-- args…]`, `or tools status [<id>]`, `or tools stop
  <id>` (`crates/or_cli/src/main.rs`, all `--json`) let the assistant drive the
  same process the panel drives.
- Bridge + panel: `CompanionRunView`, `companion_runs`, `start_companion_job`,
  `stop_companion_job`; the details pane gained a "Background run" block
  (`companion-tool-<id>-job-label`, `-job-start`, `-job-stop`, `-job-state`,
  `-job-last-line`, `-job-output`) polling once a second while a run is live.

The result sentences are the evidence of intent: `Running for 3s as process 42.`
· `Stopped after 3s.` · `Finished successfully after 12s.` · `Failed with exit
code 2 after 1s.` · `Ended after 5s without reporting an exit code; the process
was killed.` ffmpeg exits 255 on SIGTERM, so an arrested run first read as
"Stopped with exit code 255" — a failure the tool did not choose. `mark_end`
now stores *why* the run ended and `describe` reports a stop as a stop.

Proved through the real UI: `scripts/ui_scenarios/companion-background-run.json`
(Settings → Resources → FFmpeg → start → stop) reports `RESULT: OR_UI=PASS`
(`/tmp/or-companion-run{,2,3}`), the semantics tree shows `Stopped after 3s.`,
`Last line: Exiting normally, received signal 15.`,
`Writes: /Users/meomeo/.or/companions/ffmpeg/out/ffmpeg-<ms>.mp4`, and
`./target/debug/or tools status` reads the same record the panel wrote — a
cross-surface check, not two independent claims.

### A renderer that needs a source file runs from the panel too

`b7cb9b89` gave a tool a `job`, but only a job with no input: Lottie and glTF
declared a `run` line and nothing to press, which left "type the command in a
terminal" as the only way to render an animation — exactly what the owner ruled
out. The last increment closes that gap.

- `crates/or_core/src/external_tools.rs` — `ToolJob` gained `input`
  (`JobInput { label, extensions }`: the one file the person must pick) and
  `script` (`ToolScript { file, contents }`, the renderer OR stages into the
  companion folder, compiled in with `include_str!` so there is no second copy
  to drift). Arguments may hold `{input}`, `{output}` and `{script}`, filled at
  start. Lottie's job is `node {script} {input} {output}` — "Render a Lottie
  animation to MP4".
- `crates/or_tools/src/process.rs` — `start_job(id, input)`: stages the script
  only when its bytes differ, refuses a job whose input is missing with "…
  needs a Lottie animation file before it can start. Choose one, then start it
  again.", writes the wrapper with `export OR_COMPANION_DIR='<folder>'` so the
  renderer finds the packages the panel installed, and appends the output path
  for a job that names no `{output}` token.
- The panel's start button reads **Choose a file and run…** when a dialog
  follows, and the label says the dialog asks for the animation and uses the
  file where it lies. The dialog is the app's own picker
  (`ProjectFilePicker.openCompanionInput`), so the macOS bookmark and sandbox
  grant are the ones media import already uses. Cancelling is not an error.
- The CLI has the same job: `or tools start lottie --input PATH`.
- **Bug found by re-running the older journey, not by a test:** the refactor
  that introduced `start_job` dropped the output path for a job without a
  `{output}` token, so FFmpeg's preset ran, printed "At least one output file
  must be specified" and exited 1 — the row said "Failed with exit code 1" and
  the `companion-background-run` journey could not find Stop, because the run
  had already ended. `job_arguments` now appends the output path when the job
  does not place it, with `a_job_that_names_no_output_token_takes_its_output_as_the_last_argument`
  covering both shapes.
- Evidence (macOS, real binaries): `npm install --prefix ~/.or/companions/lottie
  puppeteer-lottie`; `or tools check lottie` → "ready 1.1.2 — Lottie renderer is
  installed in OR's companion folder"; `or tools start lottie --input
  scripts/lottie-render/or-badge.json` → `Finished successfully after 8s`, log
  ends `rendered …/lottie-1794257056850.mp4`, `OR_EXIT=0`, 17,868 B / 90 frames;
  journey `scripts/ui_scenarios/companion-lottie-run.json` PASS (`/tmp/or-lottie-run`,
  tree shows `Installed · 1.1.2`, `Finished successfully after 5s.`,
  `Writes: …/lottie-<ms>.mp4`); `companion-background-run` PASS again after the
  output fix (`/tmp/or5-background-run`).

### The FFmpeg job every supported build can run

`1954af08`. The panel offered "Encode a 20-second test pattern" on every host,
and on Windows the run died in a second:

```
[in#0 @ 000001CCD5985BB0] Unknown input format: 'lavfi'
Error opening input file testsrc2=size=1280x720:rate=30.
Error opening input files: Invalid argument
OR_EXIT=-22
```

The wrapper was right; the FFmpeg was not. The build OR declares
(`scripts/ffmpeg_configure_args.py` reads the workflow's configure groups) is
deliberately minimal: `--disable-everything` with a whitelist of demuxers,
decoders, encoders, muxers and filters, `--disable-avdevice`,
`--disable-avfilter`. `lavfi` is an avdevice input, so it is absent. The preset
worked on this Mac only because Homebrew's full ffmpeg was first on `PATH` —
the panel promised a run and produced a one-second failure wherever the app's
own runtime was the one that answered.

- The job now encodes the clip the person picks:
  `ffmpeg -y -hide_banner -i {input} -c:v libvpx-vp9 -crf 32 -b:v 0 -deadline
  best -cpu-used 0 -c:a libopus -b:a 96k {output}`, output `<root>/<id>/out/
  <id>-<ms>.webm`. Every part of that line is in the whitelist the WebM export
  already uses, so it means the same thing on all three hosts and on a person's
  own minimal build.
- VP9 at `-deadline best -cpu-used 0` rather than a fast encode, because the run
  has to outlive the instant the panel draws Stop: a lossless FFV1 copy of OR's
  six-second 720p fixture finished in 0.2 s on this Mac, while the same clip at
  this preset took 22.5 s. The job label says "(slow)".
- The journey `companion-background-run.json` now picks
  `crates/or_media/tests/fixtures/long720_h264_aac.mp4` through the app's
  dialog, checks `Choose a file and run…`, starts, watches `Running for …` and
  `Writes: …`, stops, and reads `Stopped after 5s.` — a stop observed on a live
  run on every host, not a race against a fast one.
- The harness learned one fixture kind, `input:`: a companion job's dialog
  answers with a video, while `copy:` fixtures are media an import picks. Both
  are staged into the report directory for the same TCC reason.
- The unit test that stopped a job by name now stops a stand-in process: a job's
  length is the length of the work it was given, and a test that races the host's
  encoder speed fails on the fastest machine. The real path (panel button →
  process → `process.json` → stopped sentence) is the journey.
- Evidence at `1954af08`: macOS `/tmp/or7-background-run` (tree: `Stopped after
  5s.`, `Writes: /Users/meomeo/.or/companions/ffmpeg/out/ffmpeg-<ms>.webm`), plus
  `companion-tools-catalog`, `companion-install-uninstall`, `companion-lottie-run`
  at `/tmp/or7-*`; Debian `/tmp/deb-companion2.log` (both journeys PASS); Windows
  `C:\Users\hp\ui-c548-companion-*` (both journeys PASS, with the bundled
  ffmpeg — the minimal build — so the whitelist claim is measured, not read).

### "Installed" is now a fact about the folder, and Uninstall empties it

`d107fe71`. Root cause, found by reading `probe_tool`: a `project_scoped`
descriptor answered `ProjectScoped` **without running any probe**, so a
one-click install into the panel's own folder could never read as installed —
the row kept asking the owner to run the command in a project folder.

- `CommandRunner::run_in(program, args, directory)` (defaulted), new
  `probe_tool_in(descriptor, platform, runner, directory)`; `or_tools::probe`
  passes `~/.or/companions/<id>` for folder-scoped tools and probes there.
  No folder → `ProjectScoped` (the honest "nothing set up yet"), stated but
  absent folder → `Missing` naming that folder, existing folder → a real probe.
- `removalFor` gained `projectScoped`/`directory`: a folder install is removed
  with `npm uninstall --prefix "<dir>"`, and the folder npm leaves behind (a
  `{}` package.json) is deleted, because the row promises the install goes.
- Row actions are exclusive (Setup only while not installed, Uninstall only
  while installed), the label for a folder install reads `Installed · <version>`
  rather than `Ready`, and the row keeps printing the tool's own summary line —
  so an installed row still says what the tool is for.
- Journey `scripts/ui_scenarios/companion-install-uninstall.json` (glTF, ~0.8 s
  install) PASS twice: `/tmp/or-install-uninstall` (first run exposed the
  leftover folder) and `/tmp/or-install-uninstall2` (tree: `Installed · 0.187.0`
  → after Uninstall, "not set up for this app yet"; `~/.or/companions/` left
  holding only `ffmpeg`).

### A Windows-only test race, found by the Windows gate

The first Windows gate run failed one `or_tools` test —
`a_real_run_writes_its_exit_code_into_the_log` asserted `run.running`
immediately after starting `ffmpeg -version`. On macOS liveness is `kill -0`,
faster than the command; on Windows it is a `tasklist` spawn, slower than the
command, so the run had already finished and the assertion failed while the
behaviour under test was correct. `eaf64eb0` asserts a process was recorded and
keeps every later check (the run ends, exit code 0, "Finished successfully", the
tool's own last line rather than the `OR_EXIT=` marker, and the version banner in
the log), so the change narrows timing rather than coverage.

### The owner's project, three hosts, three formats

`d85b55fe` writes the column into `docs/reference/export-performance.md`, with a
traced row per format per host. 9000 frames, 1920×1080, Quality:

| Host | MP4 H.264/AAC | WebM VP9/Opus (Quality) | FFV1/PCM |
|---|---|---|---|
| macOS | 89.9–121.4 fps | 13.1 (Speed 14.4) | 13.2 |
| Debian | 77.3 | 13.7 | 14.6 |
| Windows | 33.3 | 6.3 | 5.9 |

Stage medians (same rows, `OR_EXPORT_TRACE=1`) attribute them: MP4 is
decode-bound on all three (decode 5.6 / 11.0 / 27.3 ms; the hardware encoder is
0.3 / 2.3 / 3.2 ms, so the Windows row at 30 ms per frame is 90% of its decode
ceiling — the earlier "software MFT" explanation was wrong and is corrected in
the page). VP9 and FFV1 are encoder-bound on Debian and Windows; on macOS the
four stage clocks cover only 58–60% of the frame, i.e. ~30 ms per frame happens
where the clocks do not look, which is why a 3× faster encoder still lands at
13.1 fps. Non-MP4 rows also pay 3–13 ms of compose per frame against 0.7–1.3 ms
on MP4 — the largest unexplained cost found. Each host's improvement list names
the measurement that would settle it; nothing from that list is implemented.

### Walking the app as a user, on the hosts that have a session

macOS: eleven journeys PASS (`/tmp/or-walk/…`): `ui-audit-chrome` 27/27,
`ui-audit-editor` 36/36, `ui-audit-inspector` 28/28, `editor-journey` 54/54,
`compact-editor-journey` 35/35 at 320×440, `export-formats` 32/32,
`export-encode`, `library-tour`, `workspace-layout`, `shortcut-sheet`,
`companion-tools-catalog`. A tree scan over those reports found no overflow
text and no desktop tap target under 44 — except in the compact layout, where
the guided row offered the beginner a 68×18 action and a 26×26 dismiss. Fixed
in `b5251e85`: `EditorGuidedBar` takes `compact` from the editor width and uses
`OrTouchTargets.comfortable` (44) there, 26 on the desktop toolbar where the
pointer density is intended; two widget tests pin both, and
`compact-editor-journey`, `guided-beginner` and `editor-journey` re-pass
(`/tmp/or-guided-compact`, `/tmp/or-guided-desktop`, `/tmp/or-editor-regress`).

Debian: four journeys PASS through a headless weston session
(`OR_UI_WAYLAND_DISPLAY=or-wayland`, `--target linux`): `editor-journey`,
`companion-tools-catalog`, `export-formats`, `compact-editor-journey`
(`/tmp/or-debwalk/<name>/`).

Windows: three journeys PASS in the session-0 desktop through
`schtasks /IT` + `win_ui_run.ps1` (`--target windows`): `editor-journey` (54
steps), `companion-tools-catalog` (21), `export-formats`. Reports under
`C:\Users\hp\ui-ev-<tag>\report.json`, logs `C:\Users\hp\ui-<tag>.log`.
The first attempt failed on every scenario because the wrapper passed
`editor-journey` without `.json` and `win_ui_run.ps1` appends nothing — the
harness answered "no such scenario file" in 0.3 s, which is the shape a silent
walk failure takes; the second run passed all three.

## Performance pass on real hardware: what each encoder was paying for

Commit `7231f259`. Every number below is from the owner's three machines as they
are: macOS `Mac17,3` (Apple M5, 16 GB), Debian bare metal
(`systemd-detect-virt` answers `none`) on an i5-13500T with an Intel iGPU, and
Windows on the HP Pavilion x360 14-ek2xxx (Core 5 120U). The Windows host is not
a VM — `HYPERVISOR_PRESENT` is true there because VBS is on, which an earlier
sentence in this checkpoint got wrong.

The work was to stop paying for copies and to let each encoder use the cores it
was asking for: swscale now reads the renderer's RGBA instead of a per-pixel
BGRA swap, FFV1 gets its slice threads, VP9 gets tiles for the row threads it
already had, and the frame buffer is moved instead of copied. Full rows are in
`docs/reference/export-performance.md`.

| Row | Before | After | Ratio |
| --- | --- | --- | --- |
| Encoder stage, FFV1 600 frames (macOS / Debian / Windows) | 30.2 s / 23.3 s / 63.4 s | 20.0 s / 12.4 s / 33.4 s | 1.51× / 1.88× / 1.90× |
| Encoder stage, VP9 600 frames (macOS / Debian / Windows) | 24.1 s / 21.6 s / 52.5 s | 7.7 s / 10.0 s / 22.4 s | 3.12× / 2.15× / 2.35× |
| Whole project, Debian WebM | 656.9 s (13.7 fps) | 520.7 s (17.3 fps) | 1.26× |
| Whole project, Debian FFV1 | 618.4 s (14.6 fps) | 485.1 s (18.6 fps) | 1.27× |
| Whole project, Windows WebM | 1423.8 s (6.3 fps) | 1289.7 s (7.0 fps) | 1.10× |
| Whole project, Windows FFV1 | 1528.9 s (5.9 fps) | 1344.3 s (6.7 fps) | 1.14× |
| Whole project, Windows MP4 (idle host) | 270.1 s (33.3 fps) | 270.4 s (33.3 fps) | unchanged |
| Whole project, macOS FFV1 (same machine load) | 1048.2 s (8.6 fps) | 918.8 s (9.8 fps) | 1.14× |

Every pair writes the same bytes (`528705520`/`528607450` FFV1, `15361141`/
`15363822`/`15363818` WebM, `40775201` MP4), so the time came out of copies and
threading, not out of what the encoder decided to write.

Two rows were read twice because the first reading could not be the code's
fault. The Windows MP4 row measured `313.2 s (28.7 fps)` immediately after the
22-minute FFV1 row and `270.4 s (33.3 fps)` on a host left idle for five
minutes, against `270.1 s` before this pass — that is a laptop's thermal state,
and the MP4 export never enters the changed code. The Windows FFV1 row looked
stuck at zero bytes for twenty minutes; `WriteTransferCount` showed 368 → 464 MB
written, so the file was being written and NTFS was only reporting the old size
until the handle flushed.

One candidate was tried and rejected on its measurement: queueing the packed
RGBA readback the way the NV12 path queues its own readback. It recorded
`879.8 s (10.2 fps)` and a 97.6 ms frame mean against the shipped 832.9 s and
92.4 ms, with the writer's wait unchanged (61.2 against 59.3 ms), so the readback
is not what the writer waits for. It was reverted; the reason is written down in
`docs/reference/export-performance.md` so the next session does not re-try it.

The trace also grew the stages it was missing, and that is what closed the older
"where do the missing 30 ms go" question: on the same rows, `frame = wait +
encode + audio`, and the writer's wait is the render call, whose mean is many
times its median (macOS: 78.2 ms mean against 13.9 ms median). The export is
bounded by that tail now, not by the encoders. What is still unexplained is
25.3 ms per frame inside `render_with_size` on Debian that neither the `decode`
nor the `compose` timer covers; the next step is a timer inside the renderer's
readback, not another guess.

## Done in this increment

**Vector import is now an app feature, not a companion.** The shipped FFmpeg
profile has no SVG decoder (`ffmpeg -i t.svg` answers `no decoder found for:
svg`), so an SVG was refused at import. The app now rasterises it in-process:

- `crates/or_media/src/svg.rs` — `rasterize(bytes, max_edge)` on `resvg`
  0.49 (`default-features = false, features = ["text"]`), `MAX_SVG_EDGE = 4096`,
  shrink-only scaling so a 64 px icon stays a 64 px image, `is_svg_path`.
  Four unit tests: aspect ratio kept, huge document clamped, truncated SVG
  refused with a message, only `.svg`/`.SVG` claimed.
- `crates/or_core/src/media_import.rs` — `MediaImportError::Vector { reason }`
  (`VECTOR_IMPORT_FAILED`) with a Display that tells the owner to export a PNG
  from the app that made the file.
- `crates/or_app_bridge/src/api/project.rs` — `rasterize_if_vector` runs before
  probing, writes the PNG under
  `~/Library/Caches/Opencut-Reinforced/vector-artifacts/<stem>.png`
  (`%LOCALAPPDATA%\Opencut Reinforced\Cache\vector-artifacts`,
  `$XDG_CACHE_HOME/opencut-reinforced/vector-artifacts`), reuses identical bytes,
  and hands the pipeline an ordinary image.
- `apps/or_app/lib/project/project_file_picker.dart` — folder import accepts
  `svg`; the macOS open panel already allows any type.
- `scripts/ui_scenarios/vector-import.json` + `companion-or-logo.svg` — real
  journey: new project → import the SVG → library lists `companion-or-logo.png`
  → screenshot. `RESULT: OR_UI=PASS` (macOS, `/tmp/or-vector3`).

Observed artefacts: `companion-or-logo.png` 10,325 B in the vector cache.

Known wart, deliberately left visible: the library shows the rasterised name
(`logo.png`), not the chosen file name (`logo.svg`). Keeping the original name
needs a display name on `MediaItem` that is independent of its path; that is a
follow-up, not a silent difference.

**Catalog honesty, done.** The six rows no product code ran (`svgo`,
`inkscape`, `blender`, `audacity`, `remotion`, `motion-canvas`) are gone from
`crates/or_core/src/external_tools.rs`; `or tools list` now prints exactly
`ffmpeg`, `node`, `lottie`, `gltf`. The MCP `tools_list` description, the
provenance test fixture and the catalog journey were updated with it —
`companion-tools-catalog` reports `RESULT: OR_UI=PASS` (21 steps, /tmp/or-cat7).
SVGO needed no replacement: the vector rasteriser made its only job redundant.

## Platform-native encoder list, done

`crates/or_media/src/encoder.rs` had ONE candidate list for every package, so a
failed macOS export answered "looked for h264_videotoolbox, h264_nvenc,
h264_mf, h264_vaapi, h264_open, libx264" - naming Media Foundation and VAAPI a
macOS build cannot contain - and probed four encoders that can never be
present. The list is now per operating system (VideoToolbox on macOS; Media
Foundation + NVENC on Windows; VAAPI + NVENC on Linux; bundled `libx264` on all
three as the software floor), and
`the_candidate_list_names_only_this_platforms_technology` pins each set.

Proof: `export-encode` still reports `RESULT: OR_UI=PASS` on macOS, and the
Performance panel on this host reads `h264_videotoolbox (hardware)` and
`Pinned: the encoder is measured, graphics metal.`

Journey honesty fix found while proving it: `performance-profiles` asserted
"Nothing is pinned", which is only true on a machine with no pin - this host
has Metal pinned, so a correct screen failed the journey. The step now accepts
either state.

## Companion UI: what landed this round

`03abc1d3` — a project-scoped rendering tool now installs where the app lives:
`companions/<id>` under the app support directory, reached by rewriting the
catalog's plain `npm install <package>` into `npm install --prefix "<folder>"
<package>`. One button, no terminal, no project folder to find. Global installs
and vendor installers pass through untouched, `Uninstall` still reverses what it
installed, and two unit tests pin the rewrite (`flutter test` now +630).

## Round 3: the renderer follows the folder

`6cd919e7` — `scripts/lottie-render/render.js` resolves `puppeteer-lottie` from
`OR_COMPANION_DIR` first and falls back to its own `node_modules`, so the
one-click install into `companions/lottie` yields a renderer that runs, not just
a folder of packages. Proved by rendering the catalog badge again:
`node scripts/lottie-render/render.js scripts/lottie-render/or-badge.json
/tmp/lotcheck/out.mp4 640 360` → exit 0, 17,868 B, the same size as the
committed fixture.

Regression after the companion install/render changes: `companion-tools-catalog`
reports `RESULT: OR_UI=PASS` (`/tmp/or-cat8`) and `vector-import` reports
`RESULT: OR_UI=PASS` (`/tmp/or-vec-help`), so the panel rewrite and the SVG path
still work through the real UI.

`469734b1` — the setup button reads `Setting up…` while it runs instead of
sitting disabled with an unchanged label for the length of an npm download.

### Real-project benchmark: blocked on a silent run, not on the project

`export_project_benchmark` (`crates/or_app_bridge/src/preview.rs:5345`, `#[ignore]`)
was run three times with `OR_PROJECT_BENCH=/Users/meomeo/Movies/13.orproj` and
`OR_PROJECT_BENCH_PROFILE=mp4|webm|mkv`, `--ignored --nocapture`, with
`DYLD_FALLBACK_LIBRARY_PATH` pointing at the packaged FFmpeg. Each run exits 0
and writes **no output at all** — not even the harness's own `running N tests`
line — so no `OR_PROJECT_BENCH` row exists yet and no number from this attempt
may be quoted. Scripts kept: `/tmp/projbench.sh` (three profiles),
`/tmp/projbench_one.sh <profile>`. Confirmed 2026-11-10: run through cargo with an explicit filter
(`cargo test -p or_app_bridge --lib -- --ignored --nocapture export_project_benchmark`,
`OR_PROJECT_BENCH_PROFILE=mp4`) the test genuinely runs and passes —
`test result: ok. 1 passed; 0 failed; … finished in 100.14s`, and the harness
even logs "has been running for over 60 seconds" — yet it still prints no
`OR_PROJECT_BENCH` line, so this test reports nothing at all through stdout.
The export itself takes ~100 s for the 300 s project, which is consistent with
the 95 s UI export. The remaining work is a one-line reporter in
`export_project_benchmark` (frames, seconds, fps, profile, output bytes) so the
numbers exist; the earlier step was to run the filter explicitly
(`cargo test -p or_app_bridge --lib -- --ignored --nocapture export_project_benchmark`)
and read `/tmp/projbench-<profile>.log`, or to add a one-line `println!` at the
top of the test to prove it is entered.

## Next increment: companion UI, start to finish

What exists today: `Set up here` / `Run setup again` and `Uninstall` in
`apps/or_app/lib/updates/external_tools_panel.dart`, backed by
`CompanionSetup.run` (streams output, 10 min timeout) and
`or tools setup|remove` in the CLI. What is still missing, in the owner's
words "one click, no terminal, no docs":

0. **Done:** see "Companion UI: what landed this round" above.
1. **Project-scoped tools need app-side setup.** (install side done; the render
   script still has to resolve `require('puppeteer-lottie')` from that folder) The Lottie and glTF rows only
   carry `npm install puppeteer-lottie` / `npm install three` (the glTF command
   is `npm install three@0.137.0 puppeteer@13.7.0` since `a6fde07a` — see the
   frame-job section), which has to run
   in a project folder the owner has to find first. Target: a managed folder
   under the app's own support directory
   (`~/Library/Application Support/io.github.huou07.orApp/companions/<id>`,
   `%LOCALAPPDATA%\Opencut Reinforced\companions\<id>`,
   `$XDG_DATA_HOME/opencut-reinforced/companions/<id>`), where `Set up here`
   runs `npm init -y` + the install with `--prefix` so nothing depends on the
   project, and `scripts/lottie-render/render.js` resolves
   `require('puppeteer-lottie')` from that folder first.
2. **Start/stop for anything long-running.** Today every catalog entry is a
   one-shot command, so there is no process to start or stop; the honest fix is
   a `CompanionProcess` record (id, pid, started_at, last line) owned by the
   Rust side, with `companion-tool-<id>-start` / `-stop` controls that disable
   each other and show the last output line, so a render or a future local
   service can be started and stopped from the panel and left running in the
   background.
3. **A visible state for "setup ready"**, so the row reads
   `Installed · ready` / `Set up here` / `Setting up… 12s` instead of only
   changing after a re-check.

Acceptance: a fresh macOS/Debian/Windows host with no Node renderer installed
can go from an empty project to a Lottie clip inserted in the timeline without
typing a command, and the panel shows start/stop plus the last output line.

### Two journeys that could only pass once

Widening the walk exposed a journey that had never run twice on one machine.
`library-first-run` assumed the first-run panel was on screen; the panel is
dismissed once and remembered in `<app support>/welcome.json`, so a second run
on the same profile failed at step 2 (`no widget matched {key: home-welcome}`) —
on Debian, where an earlier journey had dismissed it. `library-tour` already
handled this by bringing the panel back through the command palette ("Show the
Introduction"), so the first-run journey now does the same. Its last step also
waited for the text "Untitled" after typing a project name, which the template
flow never shows; it waits for the name it typed.

This is a test defect, not a product defect: nothing in the app was wrong, and
the panel is still dismissed once by design (with the palette as the way back).
The fix is recorded because "a journey that only passes on a machine that has
never run it" is exactly the kind of green that hides a broken state.



The native-layer item had one open question — whether the copy still claimed
something the build does not do. It does not, and this pass proved it on each
host rather than by reading the string:

- `apps/or_app/lib/project/export_capability.dart` `_h264Label()` maps the
  encoder the export actually picked: `h264_videotoolbox` → "VideoToolbox",
  `h264_mf` → "Media Foundation", `h264_vaapi` → "VAAPI", `h264_nvenc` →
  "NVENC", `libx264` → "x264", else the raw name. `h264_hardware`
  (`crates/or_media/src/encoder.rs:456`) is true only for those four, so the
  ", hardware" / ", software" half of the sentence is a fact about the build,
  not a guess.
- The journeys `performance-profiles.json` (macOS, asserts
  `h264_videotoolbox (hardware)`), `performance-profiles-linux.json`
  (`h264_vaapi (hardware)`) and `performance-profiles-windows.json`
  (`h264_mf (hardware)`) all PASS at `0afea35b`:
  `/tmp/or-perf-macos`, `/tmp/or-perf-debian`,
  `C:\Users\hp\ui-ev-1954-performance-profiles`.
- The benchmark traces corroborate the word "hardware" with a number: encode
  medians of 0.33 ms (VideoToolbox), 2.33 ms (VAAPI) and 3.20 ms (Media
  Foundation MFT) per 1080p frame — a software x264 encode of the same frame is
  an order of magnitude slower, so the label and the measurement agree.

### A second batch of real-user journeys, and one honest block

After the audit set, a second batch ran on all three hosts at `ce3cad98`:
`text-journey`, `save-reopen`, `blade-cut`, `ripple-trim`,
`multi-select-move`, `vector-import` (the SVG path from item 1),
`library-first-run` and `local-captions`.

| Journey | macOS | Debian | Windows |
| --- | --- | --- | --- |
| text-journey, save-reopen, blade-cut, ripple-trim, multi-select-move, vector-import | PASS (`/tmp/or-mac2`) | PASS | PASS |
| library-first-run | PASS (`/tmp/or-mac2`) | PASS (`/tmp/or-deb-firstrun`) | PASS (`ui-ce3c-library-first-run.log`) |
| local-captions | PASS (`/tmp/or-mac2`) | **BLOCKED** | PASS |

`local-captions` on Debian is blocked by host assets, not by the interface,
and the investigation narrowed it to two missing files plus a model:

- The message comes from `apps/or_app/lib/shell/app_shell.dart:3388` when
  `transcriptionModel.providerAvailable` is false, and that flag is
  `provider_binary.is_file() && whisper_cli.is_file()`
  (`crates/or_app_bridge/src/transcription.rs:149`). `helper_path`
  (`transcription.rs:968`) looks at an environment override, next to the
  executable, `../Resources`, `<app data>/speech-runtime/` and then `PATH`.
- The engine and its libraries install from the app itself: the trimmed
  journey `/tmp/speech-install-only.json` (the install half of
  `speech-runtime-install.json`, which installs and then removes) passed at
  `/tmp/or-deb-speech2` and left 38 files in
  `~/.local/share/opencut-reinforced/speech-runtime`, `whisper-cli` included.
- `or-whisper-provider` is the other half, and a checkout never builds it:
  `cargo build -p or_whisper_provider` produces it, and
  `scripts/stage_desktop_runtime.py` (called by the desktop release workflow
  with `--require whisper,provider,or`) stages it into shipped Linux bundles,
  so packaging was never the gap. A Flutter `test -d linux` run has no bundle
  beside it, so the copy has to exist somewhere `helper_path` searches —
  placing it in `speech-runtime/` was enough.
- With both files the app stops saying "not included" and offers the model
  chooser instead: "No model is installed yet", Base 141 MiB · Download
  needed · MIT, Small 465 MiB, Medium 1.4 GiB, Large v3 Turbo q5 547 MiB
  (`/tmp/or-capdbg2/artifacts/tree-after-generate-12.txt`). Downloading a
  model is the last precondition and was not done here, so the journey stays
  BLOCKED on this host with the reason "no model downloaded" rather than
  "feature missing".

The first debug run that established the original message is at
`/tmp/or-capdbg`; the run after installing the runtime is `/tmp/or-capdbg2` and
the model-chooser attempt `/tmp/or-deb-model`.

### A job that writes frames, and two buttons that told the opposite of the truth

The last companion without a job was the glTF renderer, and the reason was
honest: it writes a PNG sequence, while a job promised one output file. A job
now states `output: folder` and a `stitch` command, so one click renders the
frames and binds them into a VP9/WebM clip (`a6fde07a`). `{frames}` names the
folder, `{output}` the clip; the steps are joined with `&&`, so a failed render
skips the stitch and the exit code that survives is the first failure's; the
frames are removed only when the chain succeeded. Three Windows-wrapper bugs fell
out of the tests: a `#` comment line cmd.exe would try to run, a step join that
put `&&` on its own line, and a `%` that needed to be written `%%` for FFmpeg's
`frame-%04d.png`.

Two buttons were lying about what they did, and both were found by replaying the
journeys rather than by reading the code:

- **Install left the renderer unable to start.** The install command was
  `npm install three`, but `render.js` also drives a browser through `puppeteer`;
  the first real run failed "Cannot find module 'puppeteer'" while the row read
  ready. The command is now `npm install three@0.137.0 puppeteer@13.7.0`.
- **Uninstall removed nothing and said it worked.** With the pinned command,
  Uninstall passed the pins to `npm uninstall --prefix <folder> three@0.137.0
  puppeteer@13.7.0`; npm exits 0 and removes nothing, because a pin names a
  package it does not see installed, and the row kept reading Installed.
  `removalFor` now drops the version from each package (`16d6b960`).

Evidence, through the panel:

| Journey | macOS | Debian | Windows |
| --- | --- | --- | --- |
| `companion-gltf-run` | PASS `/tmp/or-gltf-run3` | PASS `/tmp/or-deb-companion-gltf-run` | PASS `C:\Users\hp\win-gltf.log` |
| `companion-install-uninstall` | PASS `/tmp/or4-companion-install-uninstall` | PASS `/tmp/or-deb-companion-install-uninstall` (after `16d6b960`) | PASS (earlier revision) |

On macOS the run writes `out/gltf-<ms>.webm` and `ffprobe` reports
`codec_name=vp9 nb_read_frames=90 duration=3.000000`; the frames folder is gone,
which is the cleanup rule working. On Debian the same journey passed after the
renderer was installed from the panel, so install, run and uninstall are each
evidenced on a second host.

### The Debian caption block was a runtime bug, fixed at `049cf733`

Downloading the model did not make the journey pass, and the next run named the
real fault: `whisper-cli` exited 127 with "error while loading shared
libraries: libwhisper.so.1". The archive ships that name as a symbolic link to
`libwhisper.so.1.9.5` (`tar -tzvf
whisper-bin-ubuntu-x64.tar.gz` shows `libwhisper.so -> libwhisper.so.1 ->
libwhisper.so.1.9.5` and the same chain for `libggml`), and `_copyDirectory`
copied only regular files. Every install through the app therefore produced a
runtime whose libraries could not be loaded, and the app reported the missing
model or the media as the cause.

The fix is `049cf733`: links are recreated, or copied under the link's own name
where the host cannot make one, and the provider quotes the engine's last stderr
line instead of guessing. Evidence, all on Debian through the app:

- `speech-runtime` cleared, then reinstalled from the panel journey → PASS
  (`/tmp/or-deb-speech3`); the folder now has 46 entries and
  `libwhisper.so.1 -> libwhisper.so.1.9.5` is a real link.
- `local-captions` → PASS (`/tmp/or-deb-cap6`), tree "Review Local VI transcript
  captions", `shot-reviewed-captions-12.png`.
- The dev tree needs one thing a packaged bundle ships: `or-whisper-provider`
  next to the engine (`scripts/stage_desktop_runtime.py --require
  whisper,provider,or`). Copying it into `speech-runtime/` was the only host
  step; without it the app honestly says the engine is not part of this
  installation.

So the row that read BLOCKED at `ce3cad98` is PASS at `049cf733`, and the block
was a product defect — "installs a runtime it cannot load" — not a missing
feature on Linux.

### The walk widened to the same set on all three hosts

The first walk was 11 journeys on macOS but 4 on Debian and 3 on Windows, so
"same app on three hosts" was a claim about the code, not about what was driven.
This increment drove the same eight scenarios everywhere — `ui-audit-chrome`,
`ui-audit-editor`, `ui-audit-inspector`, `library-tour`, `workspace-layout`,
`shortcut-sheet`, `compact-editor-journey`, `export-formats` — plus the four
companion journeys where they apply:

| Host | Revisions | Journeys PASS | Reports |
| --- | --- | --- | --- |
| macOS | `3131a8f5` … `62ef84da` | 11 walk + 4 companion | `/tmp/or-walk2`, `/tmp/or7-*` |
| Debian | `62ef84dae` | 8 walk + 2 companion | `/tmp/or-debwalk2`, `/tmp/deb-companion2.log` |
| Windows | `62ef84da` | 8 walk + 2 companion | `C:\Users\hp\ui-1954-*`, `ui-summary-1954.log` |

Each Windows result was read from its own `ui-1954-<scenario>.log`
(`RESULT: OR_UI=PASS`), because the wrapper log only records `DONE_<tag>`.

What the widened walk changed: one real defect, the FFmpeg job above, found on
Windows and fixed at `1954af08` with the journey now passing on all three hosts
(Windows with the minimal bundled ffmpeg). What it confirmed, rather than
assumed:

- No `overflowed` or `RenderFlex` text in any walk report on any host.
- No labelled target under 44 logical pixels in the compact trees on any host —
  the `b5251e85` guided-bar fix holds on Debian and Windows too, not just on the
  Mac where it was found.
- The same screen names and step counts appear in the trees of all three hosts;
  the differences are the native-layer lines the app prints about itself
  (VideoToolbox vs VAAPI vs the Media Foundation MFT), which is the intended
  divergence.

## Still open (the rest of the goal)

Status as of `31b1e698` (the gate revision), stated as what was actually checked:

1. **Companion UI — PASS for setup, install, start, stop, background, uninstall
   and the CLI on all three hosts, with one remaining gap, and one honesty fix
   landed on top.** `or tools run <id>` used to fall back to the tool's *probe*
   when the descriptor named no command line, so `or tools run gltf model.gltf
   out/` ran `npx model.gltf`; it now answers "glTF renderer has no command line
   to run: … Its setup and removal are in Settings, under Resources."
   (`crates/or_tools/src/lib.rs`, test
   `a_tool_with_no_command_line_refuses_instead_of_running_its_probe`).
   Otherwise: Four journeys prove
   the surfaces: `companion-tools-catalog`, `companion-install-uninstall`,
   `companion-background-run` (both jobs take a file the person picks, run in the
   background, and stop on request) and `companion-lottie-run` (the dialog asks
   for the animation, the render runs, the row names the file it wrote). At
   `1954af08`: macOS `/tmp/or7-*`, Debian `/tmp/deb-companion2.log`, Windows
   `C:\Users\hp\ui-c548-companion-*` — every one `RESULT: OR_UI=PASS`, and the
   Windows FFmpeg is the minimal bundled build. **No gap left**: the glTF renderer gained a folder job with a
   stitch step (`a6fde07a`), so every catalog entry with a command line now has a
   start button, and the install/uninstall pair stopped lying (`16d6b960`,
   section above).
2. **Platform-native technology layers — PASS, copy review closed.** The three
   `performance-profiles*` journeys pass on their own host at `0afea35b` and
   assert the encoder name plus "hardware"; the encode medians behind that word
   are 0.33 / 2.33 / 3.20 ms per 1080p frame.
3. **Real-project benchmarks — PASS, all nine cells and all traces.** The
   Windows FFV1 trace landed last (`decode 23.20 / compose 7.58 / encode 112.28`,
   `fps=5.7`), so every host × format row has a stage attribution.
4. **Full UI/UX pass — all three hosts walked.** Eleven audit journeys on
   every host (macOS `/tmp/or-walk2`, Debian `/tmp/or-debwalk2`, Windows
   `win-walk4/5.log`), the four companion journeys, and the eight-journey second
   batch on every host (macOS `/tmp/or-mac2`, Debian `/tmp/or-debwalk3`, Windows
   `ui-summary2.log`). One real defect was found and fixed (the compact guided
   row's 18-pixel touch targets); two journeys were repaired so they no longer
   only pass once; `local-captions` now PASSes on Debian (`/tmp/or-deb-cap6`)
   after `049cf733` fixed the runtime install that dropped the library names the
   engine loads, and after the provider was placed where `helper_path` looks —
   the step a packaged bundle already ships. The story is written down above. No overflow was found in any journey on any host.
5. **Gate at one revision — PASS, all three hosts at `31b1e698`.** macOS
   (`/tmp/gate-final6.log`, Flutter lanes inside `apps/or_app`): `FMT=0
   CLIPPY=0 CTEST=0 ANALYZE=0 FTEST=0 REPO=0`, 637 tests passed, "Repository
   hygiene checks passed (1039 tracked files…)". Debian
   (`/tmp/deb-gate-final4.log`, first line `rev=31b1e69826`): the same six lanes
   at 0. Windows (`C:\Users\hp\win-gate5.log`, first line
   `rev=31b1e698`): `FMT=0 CLIPPY=0 CTEST=0 ANALYZE=0 FTEST=0 REPO=0` in one
   run, 629 tests passed and 8 skipped, "1039 tracked files". The first Windows
   attempt (`C:\Users\hp\win-gate4.log`) had `REPO=-1` because its repo lane
   was still walking tracked files (`git cat-file` per file, ~10 minutes on this
   host) when it was killed; the same lane run alone at the same revision
   (`C:\Users\hp\win-repo3.log`) printed `REPO_STATUS=0`, and the clean rerun
   above is what closed it.

6. **Release** — none. Local only, as instructed.

### What is measured, what is decided, and what is not done

- **Not done, by choice:** no performance optimisation has been implemented.
  `docs/reference/export-performance.md` names, per host and format, the
  measurement that would settle each candidate (macOS: the ~30 ms per frame
  outside the four stage clocks; every host: the 3.4–13.7 ms compose on
  non-MP4 formats; Windows: decode threading and D3D11VA reachability;
  Debian: encoder threads, then the compose term). Implementing any of them
  without that measurement would be a guess, and hardware decode on this
  project measured 5–18% slower in the 2026-11-06/07 probes.
- **Host state, not repository state:** the caption journey on Debian needs a
  downloaded whisper model (the app offers the chooser and downloads it), the
  Windows `shellcheck` 0.10.0 in `C:\Users\hp\bin` was installed by hand, and
  the glTF/Lottie renderers need a Chrome or Chromium the host already has.
- **Windows numbers come from a laptop, not a VM (HP Pavilion x360 14-ek2xxx, Core 5 120U; `HYPERVISOR_PRESENT` is only true because VBS is on)** (`ssh win11`), so they describe that
  guest, not a physical machine; the bottleneck conclusion (decode-bound MP4)
  is measured there, and the same trace instrument would need a physical host to
  confirm the absolute numbers.

The earlier gate at `7d44ec60` (and `1dda2d45` before it) was green on all three
hosts as well, so the difference between those revisions and this one is only
the commits this section describes.

## Next commands

```bash
cd "/Users/meomeo/Documents/vibecode projects/Opencut Reinforced"
cargo test -q -p or_media --lib svg          # vector rasteriser
cargo clippy -q --workspace --all-targets -- -D warnings
python3 scripts/or_ui.py --target macos --report-dir /tmp/or-vector run scripts/ui_scenarios/vector-import.json
```

## Platform technology layer: what each build can actually open

Item 3 of the local-perfection goal is answered in code, not only in copy.

- **Encoding.** `crates/or_media/src/encoder.rs:58-64` gates the candidate list
  with `#[cfg(target_os = …)]`: macOS `["h264_videotoolbox", "libx264"]`,
  Windows `["h264_nvenc", "h264_mf", "h264_open", "libx264"]`, Linux
  `["h264_vaapi", "h264_nvenc", "h264_open", "libx264"]`. `libx264` is the
  bundled software floor everywhere, so a machine with no working hardware
  encoder still exports. `the_candidate_list_names_only_this_platforms_technology`
  pins each set. The failure copy therefore names only encoders the build could
  contain: a macOS host no longer reads "looked for h264_nvenc, h264_mf,
  h264_vaapi".
- **VAAPI is unreachable off Linux.** `HardwareFrames::vaapi` returns
  `ExportEncodeError("VAAPI is only available in the Linux package")` when
  `!cfg!(target_os = "linux")`, and `h264_vaapi` is absent from the macOS and
  Windows candidate lists, so no macOS path can request a VAAPI surface.
- **Graphics.** `crates/or_app_bridge/src/api/performance.rs` reports
  `gpu_compiled_backends` from `or_render::RenderDevice::compiled_backend_names()`
  — the backends this build compiled, i.e. `["metal"]` on macOS and Vulkan/GL
  builds elsewhere — and the active name comes from the adapter itself
  (`wgpu::Backend::Metal => "metal"`, `crates/or_render/src/lib.rs:289`).
  `set_graphics_preference` rejects a backend the build did not compile
  (`unknown_graphics_backends_are_rejected`), so Settings cannot put the app on
  technology the platform lacks.
- **Decoding has no hardware path at all.** `grep -rn "hwaccel|hw_device"` over
  `crates/or_media/src` and `crates/or_app_bridge/src` finds nothing: every
  decode is software through `FFmpeg`'s CPU path. That is why portrait of 4K
  decode is identical across hosts and why the 4K→1080p cost measured on
  2026-11-09 sits in `swscale`, not in a GPU engine. Nothing platform-specific
  leaks here, and there is no vendor decoder to negotiate — the honest statement
  is "software decode on every platform", recorded rather than implied.

What remains for item 3 is to state the same three facts where a reader looks
for them (`docs/reference/hardware-profiles.md` already lists the encoder
candidates) and to keep the UI copy free of engine names that are not measured.
