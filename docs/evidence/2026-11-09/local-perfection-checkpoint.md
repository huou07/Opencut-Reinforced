# Local perfection pass — checkpoint

Last updated: 2026-11-09, 23:5x (Asia/Saigon). Base revision when the pass began:
`50d20202bf` on `main`, all three hosts synced. This increment is committed
locally as `1a452613` and is **not** pushed and **not** synced to Debian or
Windows yet; `main` and `origin/main` still point at `50d20202bf`. **Nothing in this pass has been
pushed, tagged or published.** The mission is local-only until the owner says
the result is complete.

Goal: `goal-cf6a8457-045c-4f3c-afa5-3250bf56f145` (aegis), six work items —
native SVG, honest companion catalog with a full in-app UI (one-click setup,
on/off, uninstall), per-platform native technology layers, another full UI/UX
bug pass on three hosts, benchmarks of every export format on the real project
`/Users/meomeo/Movies/13.orproj`, and no release while anything is open.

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
   carry `npm install puppeteer-lottie` / `npm install three`, which has to run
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

## Still open (the rest of the goal)

1. **Companion UI completeness.** Setup/Uninstall exist
   (`apps/or_app/lib/updates/companion_setup.dart`, keys
   `companion-tool-<id>-setup` / `-remove`); start/stop and background state do
   not exist yet, and the Lottie/glTF sidecars still ask the owner to install
   npm packages. Needs a real one-click path (bundled renderer or an in-app
   install with progress, start, stop and remove).
2. **Platform-native technology layers.** `crates/or_core/src/hardware.rs` and
   `crates/or_media/src/encoder.rs` describe every platform's encoders
   everywhere; gate the candidate and probe lists by `cfg!(target_os)` so macOS
   build = Metal/VideoToolbox, Linux = VAAPI/Vulkan/OpenGL, Windows = Media
   Foundation/DXVA/NVENC, and the messages stop naming technology the OS cannot
   have.
3. **Real-project benchmarks on three hosts.** `/Users/meomeo/Movies/13.orproj`
   (93 media, FFV1 video + caption + audio) through MP4 H.264/AAC, WebM
   VP9/Opus and FFV1/PCM, with stage splits, on macOS M5, Debian and Windows.
4. **Full UI/UX pass again** on the three hosts after the changes above.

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
