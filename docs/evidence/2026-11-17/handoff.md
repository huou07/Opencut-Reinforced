# Handoff — OR Unified Production Ecosystem, paused 2026-11-17

This page exists so a session that did not live through the mission can pick it up
without re-deriving anything. It records **state**, **what is verified**, **what is
claimed without verification**, and **the next slice**, in that order.

## Where the tree is

| fact | value |
|---|---|
| branch | `main`, nothing pushed — **local only** (no push, PR, tag or release is authorised) |
| revision | `9cbcd2be` on all three hosts |
| working tree | clean on macOS and Debian; Windows carries only its pre-existing untracked `.cargo/` |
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

From `docs/reference/capability-matrix.md` (21 rows still `MISSING`, 2 `PARTIAL`,
1 `BLOCKED`):

| # | Item | Class | The next concrete step |
|---|---|---|---|
| 1 | Typed effect graph with scope and versioning | MISSING | `TimelineClipV6.settings` is typed as the **live** `ClipSettings`, so a renamed field breaks every stored project with no migration path. Needs a pinned snapshot type per schema version. This is the largest structural debt in the tree. |
| 2 | Adjustment layers: per-pixel matte export | PARTIAL | the layer split and the grade work; a mask confining the grade and an alpha channel in the delivered file do not |
| 3 | Audio graph: buses, routing, reverb | PARTIAL | clip DSP, track gain/pan, ducking, metering, automation and echo are done; **named buses with their own effects**, routing, and reverb/chorus/pitch are not |
| 4 | Transition library families | PARTIAL | ten kinds ship; whip pan, light leak, film burn, morph and image-mask wipes do not |
| 5 | Code-to-video adapters + linked composition | PARTIAL | first pillar of the mission; only rendered-media import exists |
| 6 | Asset library with licences | MISSING | needed before shipping content |
| 7 | True-peak metering, spectrum analyser | MISSING | see above; the spectrum needs an FFT and a panel |
| 8 | BeautifulRust ten-domain review | — | a review pass over the ten audited module areas still has not happened at any revision |

Also named but unstarted: nested sequences, group/link A/V, corner pin/perspective,
motion tracking, temporal motion blur, stylize effects, user shader authoring, Rive,
plugin hosts, GPU effect path, dirty-region rendering.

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
