# Handoff — OR Unified Production Ecosystem, paused 2026-11-17

This page exists so a session that did not live through the mission can pick it up
without re-deriving anything. It records **state**, **what is verified**, **what is
claimed without verification**, and **the next slice**, in that order.

## Where the tree is

| fact | value |
|---|---|
| branch | `main`, nothing pushed — **local only** (no push, PR, tag or release is authorised) |
| revision | `9cbcd2be` at the pause; **`b7510cfb` on all three hosts now**, synced and re-gated — see "Since the pause" below |
| working tree | clean on all three hosts at `b7510cfb` (Windows still carries its pre-existing untracked `.cargo/`) |
| commits since `bd5fd2c2` | 283 |
| version | `0.1.31` (`Cargo.toml` + `apps/or_app/pubspec.yaml`) |
| last DMG | `dist/Opencut-Reinforced-0.1.31-arm64.dmg`, sha256 `f78c34ab998dc3c50e27615dd7d4c5ba5942ed681a0ad974db4d1695f622fa15` — **built before the loudness, glow/grain and blur rounds, so it does not contain them** |
| stashes | **18 stale entries.** They are abandoned drafts of work later done properly. Do not `git stash pop` blind: a bare pop once restored the wrong entry and left conflict markers. `git stash drop` is blocked by the CC Safety Net. Leave them alone or drop them deliberately by ref. |

## Gates: measured, not remembered

Taken at `02840f67` on all three hosts, each by reading that host's own `test
result:` lines:

| lane | macOS | Debian | Windows |
|---|---|---|---|
| `cargo test --workspace` | **1 310 discovered / 1 275 passed / 0 failed / 35 ignored** | 1 309 / 1 274 / 0 / 35 | 1 289 / 1 254 / 0 / 35 |
| `flutter test --no-pub` | **685 passed, 0 skipped** | 680 passed, 5 skipped | 679 passed, 6 skipped |
| `flutter analyze --no-pub` | clean | clean | clean |
| `cargo fmt --all -- --check` | clean | — | — |
| `clippy --workspace --all-targets --locked -D warnings` | 0 errors | — | — |
| `scripts/check-repo.sh` | PASS (1 291 tracked files) | PASS | PASS |

The per-host differences are `#[cfg]` and platform skips, not lost tests; the exact
sets are in `docs/reference/testing.md`.

## Since the pause: forty-seven commits, three hosts

A later session continued the mission. Every commit below is local, on `main`, and
all three hosts are now synced to `b7510cfb` and re-gated there.

**Re-measured at `b7510cfb`, from each host's own `test result:` lines:**

| lane | macOS | Debian | Windows |
|---|---|---|---|
| `cargo test --workspace` | 61 binaries, 0 failed | 61 binaries, 0 failed | 61 binaries, 0 failed (`RESULT exit=0`) |
| `flutter test --no-pub` | **739 passed, 0 skipped** | **734 passed, 5 skipped** | **733 passed, 6 skipped** |
| `flutter analyze --no-pub` | clean | clean | clean |
| `cargo clippy --workspace --all-targets --locked -D warnings` | 0 errors | 0 errors | not run |
| `cargo fmt --all -- --check` | clean | — | — |
| `scripts/check-repo.sh` | PASS (1 342 files) | PASS | — |
| `check_doc_links.py` / `check_doc_routing.py` | PASS 344 / 293 | PASS 344 / 293 | — |

The per-host Flutter differences are platform-skipped lanes, not lost tests.
`cargo` and `flutter` both need the host's own path prefix — on Debian
`$HOME/or-build/flutter/bin`, on Windows `C:\orb\flutter\bin` — and the repo
gate needs `cargo` on `PATH` or its licence audit reports a bogus licence failure.

| commit | what it changed | evidence |
|---|---|---|
| `3077facf` | MotionScene rasteriser: 7.2x per frame (209 ms → 29 ms), the ink path no longer walks every pixel | `motion-render-profile.md` |
| `1341cd2f` | an effect's bounds declared once as data instead of four tables that could disagree | `one-bounds-table.md` |
| `b99cc241` | `workspace.json`: groups, projects, branches, four validated rules, `inspect`/`scan` | `workspace-manifest.md` |
| `3f732ea5` | MCP went 39 tools → 3, because the CLI already covered the rest | `mcp-dedup.md` |
| `52d2d33e` | the file format stopped sharing a type with the renderer (`DurableClipSettings`) | `durable-clip-settings.md` |
| `2beb8b69` | a job says whose work it is; the queue is owned, prioritised and fair | `job-scheduler-fairness.md` |
| `11967fb9` | four creative transitions, and a kind now declares how it arrives | `creative-transitions.md` |
| `6af048cc` | a real dBTP meter; the "3 dB gap" on record was an upmix | `true-peak.md` |
| `a52f63df` | `workspace group`/`add`/`fork`, and a fork takes a fresh identity | `workspace-branches.md` |
| `076cc6e0` | hum/de-ess/de-reverb as one voice stage | `voice-enhance.md` |
| `2df3c8b2` | `or export formats` asks the shipped FFmpeg what it can write | `export-runtime-audit.md` |
| `557729e4` | the voice stage reaches the inspector | `voice-enhance.md` |
| `528373b6` | shadow lift as a gamma and highlight recovery as a soft knee | `shadow-highlight.md` |
| `7b1e75cb` | the inspector read two fields it never registered (28 widget lanes were failing) | `shadow-highlight.md` |
| `b0123ff6` | an audio-only WAV stem: 1.035 s where MP4 takes 66.2 s | `wav-stem-export.md` |
| `d1a56ab5` | an "Audio only" choice in the dialog, which drops the rows a stem cannot use | `wav-stem-export.md` |
| `ab465e24` | a dialog about to write a WAV says "Export audio" | `wav-stem-export.md` |
| `2aecb8a4` | a PNG image sequence: 18 000 numbered RGBA frames, folder publication | `png-sequence-export.md` |
| `a7fc1b00` | a nested verb answers `--help`, which it answered with "unknown option" | `verb-help.md` |
| `e4ce09c9` | what a workspace has open, kept apart from what it contains | `workspace-session.md` |
| `b2bf60c4` | a masked adjustment layer graded the whole frame: the bridge dropped the mask | `adjustment-layer-mask.md` |
| `f66a67e6` | the SAFETY-comment rule became a clippy gate, not a convention (12 of 85 sites had lost it) | `unsafe-and-panics-audit.md` |
| `a8dcf063` | a per-stage trace buffer that grew with the render, and why the obvious bound is wrong | `render-trace-bound.md` |
| `d349df26` | a Schroeder–Moorer room, and `is_valid` refusing its own defaults — found by running the verb | `reverb.md` |
| `ebe621dd` | the room reaches the inspector, and a header codegen kept wiping (137 clippy errors) | `reverb.md` |
| `c822b3f1` | a spectrum analyser: an FFT, and a leakage lane that first measured its own leak | `spectrum-analyser.md` |
| `fd3dc2df` | the tab row survives the window closing, and the save that would erase it | `tab-restore.md` |
| `a7adab7e` | doubled voices, and a CLI flag list nothing read (value flags tested with `flag`) | `chorus.md` |
| `b0bebc24` | the handoff points at the revision a session can start from, with the gates re-measured | this page |
| `18ba1b57` | a restored tab comes back where it was left, and the lane that proved it was testing the wrong thing | `tab-restore.md` |
| `b7510cfb` | a lane about ordering was failing on a timing budget (Windows only) | `ordering-lane-deadline.md` |

Two rows are worth reading before anything else, because each is a gate that was
green while a defect existed:

- `7b1e75cb` — `flutter analyze` reported "No issues found!" while the inspector
  threw a null-check error on every build. The lasting fix is
  `apps/or_app/test/inspector_field_registry_test.dart`.
- `2aecb8a4` — a lane asserted a directory was absent, which was true for a reason
  unrelated to what it claimed. It stayed green with its own cleanup deleted.

Priority rows 1, 4, 7 and the "true peak" gap from the table below have all moved;
the table is annotated where that happened.

## What the round that was paused had just finished

**Integrated loudness** — committed as `02840f67`, and this is the part worth
reading first because it corrected a claim:

- `crates/or_audio/src/meter.rs` gained `LoudnessMeter`: BS.1770 K-weighting, 400 ms
  gating blocks, the absolute gate at −70 LUFS **and** the relative gate at 10 LU
  below the ungated mean.
- **Verified against an independent implementation:** `ffmpeg -af ebur128` on the
  test fixture reports `I: -21.8 LUFS`, and the OR panel read `-21.8 LUFS
  integrated` off a real screenshot.
- **The relative gate was proven able to fail**: deleting it moved the integrated
  loudness by **6.99 LU** on an 8 s quiet tail.
- **A field was renamed because it lied.** The first draft called the peak reading
  `true_peak_dbtp` and the panel printed `dBTP`. It measures the **sample** peak.
  Measured on the same fixture: OR read **−20.6 dBFS** sample peak while `ffmpeg
  ebur128` read **−17.57 dBTP** — a **3.0 dB** gap, exactly where a delivery
  true-peak limit lives. The field is now `peak_dbfs` and the panel says
  `sample peak`.
  **That gap was misdiagnosed (corrected 2026-11-17).** The fixture's audio track
  is mono and OR's decoder resamples every source to stereo, where FFmpeg applies
  a 3.01 dB pan law; on its own mono track the fixture's inter-sample margin is
  **+0.03 dB**. The rename was right — a sample peak must not be called dBTP — but
  the size of the gap was an upmix, not a true peak. A real dBTP meter now exists
  and agrees with `ffmpeg ebur128` to 0.01 dB: `docs/evidence/2026-11-17/true-peak.md`.

## What is claimed without a journey

These work and have unit or widget lanes, but **no GUI journey ran for them** on
all three hosts. Treat them as "reachable and unit-tested", not "verified through
the product":

- `loudness-readout.json` **passed on macOS only** before the pause. Debian and
  Windows were not run.
- `spin-zoom-blur.json`, `glow-and-grain.json`, `echo-clip.json`,
  `master-bus.json` all have three-host results recorded in their evidence pages.

## The defect the pause interrupted

A probe was in flight for a **suspected true-peak gap**, and the sample-peak rename
resolved what it was actually measuring. The open question left behind is different
and larger:

> An **inter-sample** peak is not measured anywhere. A file can pass the panel's
> sample peak and still clip between samples. Closing it needs ~4× oversampling
> with a polyphase filter in `LoudnessMeter::observe`, plus a lane comparing it
> against `ffmpeg ebur128`'s `True peak` line. This is a named gap in the matrix,
> not a hidden one.

## Priorities the matrix still puts first

Refreshed 2026-11-20 at `071aad2b`. The matrix is the live list; this table is the
reading order, and every row below says what a session should do NEXT rather than
what the product was missing when this page was written. Seven of the eleven rows
have moved since 2026-11-17 and their old text would have sent a reader to rebuild
something that already ships.

| # | Item | Class | The next concrete step |
|---|---|---|---|
| 1 | Typed effect graph with scope and versioning | **PARTIAL** (`1341cd2f`, `52d2d33e`) | the file format has its own mirror type (`DurableClipSettings`) that the compiler holds against the live one, effect bounds are declared once as data, and a render writes a settings snapshot (`.snapshot.json`) that `or project receipt` can read back. **Still missing:** effect parameters are per-variant struct fields rather than one keyed parameter map, and there is no authored migration STEP TYPE — a schema bump still means a hand-written `from_vN`. |
| 2 | Adjustment layers: per-pixel matte export | **EXISTING_GOOD** (`b2bf60c4`, `705ff191`) | a mask confines the grade (`mask_coverage_cpu` mirrors the WGSL), and an alpha channel reaches the delivered file: the lossless Matroska profile keeps the fourth byte (`ffv1/bgra`, verified by decoding), a transparent request against H.264/VP9 is REFUSED rather than delivered black, and a PNG sequence starts from transparency. **Its placement animates** (closed 2026-11-24): centre X/Y, width, height and rotation are five `KeyframeTrack` channels on `ClipAnimation`, so the shape opens over time while the SHAPE and the inversion stay static — a keyframe holds one `i32` and a shape is not a number (`docs/evidence/2026-11-24/the-mask-opens-over-time.md`). **Still missing:** a matte tracked from the picture, a polygon or bezier path, and per-vertex feathering. |
| 3 | Audio graph: buses, routing, reverb | **PARTIAL** (buses `269a006d`/`d1afd96c`, DSP `d349df26`/`a7adab7e`/`2b265d48`, sends 2026-11-20) | named buses with their own gate/EQ/compressor/echo/chorus/reverb ship, a track joins one, the mixer runs the room once on the SUM, each bus metered after its own fader (`486ac5e1`), and a track now SENDS a SHARE of itself into its group (`send_basis_points`, taken from the clip chain's output because that chain is not linear; `--send`, a dialog slider, three lanes, `docs/evidence/2026-11-20/bus-sends.md`). **Still missing:** a pre-fader send, a send level in dB, a SECOND destination on one track, bus-to-bus routing and a sidechain. |
| 4 | Transition library families | **PARTIAL** (`11967fb9`) | fourteen kinds ship, each with a selectable curve (`bea9c176`), and the picker draws the chosen join (`071aad2b`). **Still missing:** an image-mask wipe — it needs an authored matte, and nothing stores one. |
| 5 | Code-to-video adapters + linked composition | **PARTIAL** (`7f5027bb`, `5ee0a9a6`) | the ledger records which source and parameters produced a render, reports stale/missing after an edit, and the panel shows it where the picture is. `or motion from-code` draws a scene from source, but it is a TEXT RENDERER: it does not RUN Motion Canvas, Revideo, Manim, PixiJS, p5.js, D3/Vega-Lite, Three.js, Blender, Bevy, GLSL/WGSL or Rive, and no adapter for any of them exists. |
| 6 | Asset library with licences | **PARTIAL** (`252c3525`, `a58f5a70`) | a five-entry catalogue with decomposed licence facts, CLI `assets list/get/credits`, and a browser in the Library tab with kind filters and a licence answer. **Still missing:** bytes (every entry has `sha256: ""`, `bytes: 0`), download, persistence, and dragging an asset into a project. |
| 7 | True-peak metering, spectrum analyser | **EXISTING_GOOD** (`6af048cc`, `c822b3f1`) | dBTP by 4x BS.1770-4 oversampling, verified against `ffmpeg ebur128` at 0.01 dB; integrated LUFS on the same meter; a 32-band spectrum from a dependency-free FFT with a panel under the loudness readout. **Still missing:** a loudness TARGET control (the meter reports the distance; nothing normalises to it) and a vectorscope. |
| 8 | BeautifulRust ten-domain review | **COMPLETE** (2026-11-20) | measured, not read, with clippy as the authority rather than a script: **135** live panic-shaped calls (123 `expect`/`unwrap`, 9 `unreachable!`, **0 `panic!`**), each classified by what it unwraps — 27 JSON serialisations, 19 narrowing conversions, 5 `NonZero` rebuilds, 5 constant rationals, 5 `Option::take()`, 7 scratch-buffer refills, 4 poisoned-lock recoveries, 5 `write!` into a `String`, 2 DB calls, 56 whose receiver spans lines (8 spot-read, all the same shapes). **58 %** of `or_core`'s 949 public items are documented and **no `missing_docs` gate exists**; **6.9 `.clone()` per 1 000 live lines**, concentrated in `application/timeline.rs` because a history entry must own its before/after; **78** `unsafe` sites live, all documented, the lint a gate; **3** `await`s, **0** locks across them; **37** `OnceLock`, all init-once. Crate graph verified acyclic and layered, `or_core` at **7** direct deps with none GPU/media/audio. **No refactor was performed**: `preview.rs` (11 863 lines) and `commands.rs` (10 436) are 16 % of live code with a stated split plan, and 50 of 62 `#[allow]` are `too_many_arguments` — recorded as design signals, not fixed. Evidence: `docs/evidence/2026-11-20/beautifulrust-second-pass.md` |
| 9 | Multi-project workspace: tabs, groups, branches, scheduler | **PARTIAL** (`b99cc241`, `e4ce09c9`, `e3d042a4`, `21c1e9d4`) | the manifest, the verbs, per-project runtime isolation, a fair owned scheduler, the session model, tab groups, per-project export flows, a job centre and an ENCODER budget all ship. the **memory** half of that budget landed too (`587ecf85`): `RuntimeBudgets::machine()` is one process-wide allowance over `OnceLock`, so three open projects no longer each claim the whole ceiling, while a one-shot probe may still keep its own counters. A **headless host** now carries the app's own export and motion runtimes (`2471b8ed`), so an agent over IPC can deliver what it edits instead of reading `EXPORT_RUNTIME_UNAVAILABLE`. **Still missing:** a GPU budget — WGPU exposes no figure to bound, so nothing is claimed there — and drag-to-reorder across GROUPS is a keyboard/menu action rather than a drag. |
| 10 | Export: audio-only and image sequence | **EXISTING_GOOD** (`b0123ff6`, `2aecb8a4`, `bcc7e480`, `05cb3367`) | a stem renders no frame (1.0 s vs 66 s); a PNG sequence writes 18 000 transparent RGBA frames in 72 s; the dialog names the profile and picks a FOLDER; the sequence keeps its alpha. **Still missing:** TIFF and EXR (absent from the pinned build) and an HDR delivery profile. |
| 11 | Typed voice enhancement | **done** (`076cc6e0`, `557729e4`, `f0291cd0`) | hum/de-ess/de-reverb as one stage, plus `enhance-audio` mapping one strength and one preset onto gate, hum, EQ and compressor. **No learned model**: DeepFilterNet/RNNoise remain candidates and the tree has no inference runtime, so there is no A-B preview and no measured improvement. |

Also named but unstarted: nested sequences, temporal motion blur, user shader
authoring, Rive, plugin hosts and a GPU effect path. Corner pin/perspective and
motion tracking/stabilization have since shipped (`docs/evidence/2026-11-24/`).

**The render-plan compiler and the dirty-frame answer now exist** (`152668f7`,
and `dirty-frames` on 2026-11-21): `or timeline plan` names what a frame draws,
why a clip draws nothing, and — with `--save` and `--since` — the FRAMES a
re-render must redo (measured: 317 of 18 000 for one grade, 0 when nothing
changed). What is still missing is the consumer: the exporters loop
`0..frame_count`, so a partial re-render is not yet a shorter export, and no
rendered frames are cached between runs.

## Mechanics a new session will need on the first tool call

**Sync.** `git bundle create /tmp/or-mNN.bundle <host-base>..HEAD` → `scp` → on the
host `git fetch <bundle> HEAD && git merge --ff-only FETCH_HEAD`. Bundle from **the
host's real HEAD**, not from a remembered base: a wrong base fails with `Repository
lacks these prerequisite commits`, and a silent redirect once hid that for several
rounds.

**Debian.** Rust needs `export PATH=$HOME/.cargo/bin:$PATH
LD_LIBRARY_PATH=$HOME/or-build/ffmpeg-8.1.3-install/lib
FFMPEG_INSTALL_PREFIX=$HOME/or-build/ffmpeg-8.1.3-install` or the gate exits 127.
A GUI journey additionally needs `XDG_RUNTIME_DIR=/tmp/xdg-or-$(id -u)` and
`OR_UI_WAYLAND_DISPLAY=or-wayland` (headless Weston on the real GPU).

**Windows.** The shell over ssh is `cmd.exe`. The Rust gate is
`schtasks /run /tn OrTests4` → `C:\Users\hp\win-tests.log` (UTF-16LE; first line is
the commit, last is `RESULT exit=N`). Flutter is
`powershell -NoProfile -ExecutionPolicy Bypass -File C:\Users\hp\win_flutter.ps1`.
**A GUI journey must run through `schtasks` in the interactive desktop session** —
over SSH it throws `Exception: No Impeller context is available` because that is
session 0, and the mission forbids substituting for the desktop. A stale
`or_app.exe` or `%TEMP%\frb_native_assets_*` directory makes the MSBuild INSTALL
step fail before any scenario runs.

**macOS.** The FFmpeg prefix is
`$HOME/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install`;
after it is rebuilt the test binaries lose their `LC_RPATH`, so the working command
is `RUSTFLAGS="-C link-arg=-Wl,-rpath,$P/lib" cargo test ...`. Read a screenshot with
`/tmp/ocr <png>` (Apple Vision; prints `[x,y] text` in per-mille) — it may not have
survived, in which case compile `/tmp/ocr.swift` again.

**Traps that cost real time, in one list:**

- `target/release/deps/or_app_bridge-<hash>` is **prebuilt**. Rebuild with
  `cargo build --release -p or_core -p or_audio -p or_app_bridge --tests` before any
  export measurement, and `cargo build --release -p or_audio` first if only the audio
  crate changed. Three stale-binary false negatives are recorded in the evidence.
- `git checkout -- <path>` and `git restore` are blocked by the CC Safety Net; use
  `git stash push -- <paths>`.
- Never run two `cargo` commands at once: a concurrent run plus a `kill -9` corrupted
  `target/debug/incremental` and then produced a stale fingerprint whose rlib was
  gone. `cargo clean` fixed it.
- A `python` heredoc writes `\$` literally into Dart; grep for `\\\${` after edits.
  Use `assert s.count(anchor) == 1` before every `str.replace` — two patches reported
  success while matching nothing.
- Adding a row to the inspector can break an unrelated widget test by pushing a
  widget past a fixed scroll offset. The helper is `_scrollInspectorTo`, and it
  deliberately does **not** call `ensureVisible` (that broke a different assertion by
  scrolling a heading off screen).
- Adding an effect kind touches **four** tables; the lane
  `every_kind_the_writer_knows_is_appended_by_the_loop` catches a missed one and did
  so twice in one round.

## Definition of done for the mission (unchanged)

A user can open OR, build a multi-track video with compositing, effects, masks,
transitions and grading, do sound design, create visuals with several code engines,
import them and keep editing, save and reopen without loss, preview and export
consistently, and change one component without redoing everything — on macOS,
Debian and Windows at one revision. The five acceptance projects (compositing,
cinematic, audio production, code-to-video, full production) exist under
`scripts/acceptance_*` with measured claims. **The mission is not complete**: the
table above is the remaining work, and the largest item is priority #1.
