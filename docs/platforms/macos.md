# macOS — platform notes

Last reviewed: 2027-01-04

Scope: what is specific to running and shipping Opencut Reinforced on macOS —
toolchain, bundle and DMG packaging, the Metal/VideoToolbox backend, the
microphone permission model and the host traps that have invalidated measurements
before. Commands are in [operations/local-lab.md](../operations/local-lab.md).

Target: Apple Silicon, macOS 13 or newer. Intel Macs are not a target; the
published image is arm64 only. Layering and the adapter contract are in
[architecture/os-adapter-layering.md](../architecture/os-adapter-layering.md);
the adapter crate is `crates/or_os_adapter_mac_arm` (`adapter_id = mac-arm`).

- **Host metadata + case guard.** `or_os_adapter_mac_arm` skips the shared host
  metadata set and reports APFS letter-case collision pairs through
  `find_case_collisions()`; the desktop folder picker and the web
  `POST /api/media/folder` listing refuse a folder whose names differ only by
  case instead of silently overwriting one file.
- **ONNX execution provider.** `onnx_execution_provider()` answers `Cpu` (the
  default); `or_media::matting` and `or_audio::beats` register the CPU
  provider only.
- **Legacy data migration.** `~/Library/Application Support/Opencut Reinforced`
  is copied once into the bundle-id root by the app startup (`main.dart` →
  `runStartupMigration`), never by `or version`/`or health`/`or --help`. An
  existing canonical `Models/` or `tts/` folder **merges** recursively (missing
  files copied, existing canonical files win, `.DS_Store`/`._*` skipped, legacy
  kept, marker `.or-macos-data-migration.v1` makes later launches a no-op).
  `OR_DATA_ROOT` skips the migration for an isolated run.
- **Agent workspace.** Host-backed Assistant installs `agent-workspace`
  (`AGENTS.md`, `docs/`, `.agents/`, `.or-workspace.json`) under
  `HostPlatform.appSupportDirectory` at startup and on `--headless-web`; Rust
  writes `tools/or`, `or-cli.json` and `project.json` on connect and runs the
  harness with it as cwd (no `$HOME` fallback on a fresh machine).
- **Current local release (2026-12-31, same commit as the Linux `.deb`).**
  `.dmg` arm64 `Opencut-Reinforced-0.1.33-arm64.dmg` (build commit in
  `COMMIT.txt`, SHA-256 in `SHA256SUMS.txt`), built with the FFmpeg prefix that now has `tiff`/`exr`
  decoders. Clean-env smoke (extracted to `/tmp`, `PATH=/usr/bin:/bin:/usr/sbin:/sbin`,
  empty `OR_DATA_ROOT`/`OR_CACHE_ROOT`): migration merge, startup workspace,
  `pi` connect + `tools/or` back-call, loopback-only + bind refusal, `say`
  48 kHz WAV, Whisper Metal, `u2netp` atomic install, VideoToolbox H.264/HEVC
  10-bit/ProRes HQ + VP9/FFV1, cross-OS `.orproj`. Receipt:
  [evidence/2026-12/31/clean-machine-release-parity.md](../evidence/2026-12-31/clean-machine-release-parity.md).
- **Known limits.** The `dsh` prompt can return the provider account state
  (e.g. HTTP 405 when the org is paused); `opencode acp` fails with its own
  "Database is not empty and has no session table" if the user's opencode state
  DB is incompatible (reproduced outside OR); `codex` CLI alone is reported as
  "`codex` CLI installed, `codex-acp` missing". The manual checklist (Gatekeeper
  first open from a browser download, TCC Microphone re-consent, Retina/Display
  P3, Bluetooth 44.1↔48 kHz device switch while playing) is not covered by CLI
  tests.

## What is macOS-specific

- **One build command: `or build mac`.** The macOS target's build profile
  (`crates/or_cli/src/commands/build.rs`) owns the adapter (`or_os_adapter_mac_arm`),
  the LGPL codec matrix (VideoToolbox H.264/HEVC 10-bit/ProRes HQ +
  software ProRes 4444/VP9/FFV1, `tiff`/`exr`, no `libx264`/AV1), the Metal
  Whisper backend, the `@loader_path` + Mach-O sanitiser + ad-hoc inside-out
  codesign rule, `check_app_bundle.py --platform macos` and the `.dmg` packaging.
  `or build mac --plan` prints that profile; `--dry-run` fails fast when a tool
  or the FFmpeg prefix is incomplete. `scripts/or_build_and_test.py mac` builds
  then runs `or test macos` on a fresh staged install. Do not glue
  FFmpeg/Flutter/DMG commands by hand — run the verb.
- **Backends.** Metal through `wgpu` for compositing; VideoToolbox for H.264,
  HEVC (8-bit NV12, 10-bit P010LE) and ProRes encoding (`h264_videotoolbox`,
  `hevc_videotoolbox`, `prores_videotoolbox`). ProRes 422 profiles (proxy, lt,
  standard, hq) choose `prores_videotoolbox` when a probe open with the profile
  option (`p210le`) succeeds and fall back to the LGPL software `prores` encoder
  otherwise; the 4:4:4 profiles (4444/4444xq) always use the software `prores`
  encoder because VideoToolbox ProRes does not carry the alpha channel 4444 is
  chosen for. The LGPL bundle carries no `libx264`: H.264 has no software
  fallback on macOS, so an export above the 4096 px H.264 ceiling or a failed
  VideoToolbox open points at WebM (VP9) or HEVC. The vendored FFmpeg build
  carries no `h264_videotoolbox` *decoder*, so decode is software.
- **Bundle.** The bundle carries the matching FFmpeg shared libraries, the pinned
  Whisper runtime (built with `GGML_METAL=ON`, `GGML_METAL_EMBED_LIBRARY=ON`; the
  build refuses a `whisper-cli` that links no MetalKit or embeds no Metal shader
  source), the `or` CLI, the `or-whisper-provider` adapter, the web editor under
  `Contents/Resources/web`, and the agent workspace. The Developer Preview is
  unsandboxed because the assistant starts a local harness process (ADR 0009); the
  IPC runtime directory and socket stay owner-only.
- **Signing.** Ad-hoc signed **inside-out** (helpers/dylibs → frameworks →
  PlugIns → `.app`), not notarised; `codesign --deep` is not used and
  `spctl -a` answers `rejected` for an ad-hoc bundle by design. Before signing,
  every Mach-O in the bundle gets its `LC_RPATH` normalised to the bundle layout
  with `install_name_tool` (no `/opt/homebrew`, `/usr/local`, `/Users/…`, no
  build-prefix path) and builder-path strings are rewritten to same-length
  `/build/…` markers by `sanitize_bundle_paths.py`. A quarantined copy needs one
  explicit Open; the build refuses to package a `whisper-cli` whose deployment
  target is newer than macOS 13.0. Building `GGML_METAL_EMBED_LIBRARY` needs the
  Xcode `MetalToolchain` component (`xcodebuild -downloadComponent MetalToolchain`).
- **Microphone.** The permission must be *requested*, not merely read: reading
  `authorizationStatus` alone creates no TCC entry, so the app never appears in
  Privacy & Security → Microphone. `NSMicrophoneUsageDescription` and
  `com.apple.security.device.audio-input` in both entitlement sets keep a return to
  the sandbox workable.
- **Storage.** A local `.orproj` file chosen by the user; bounded folder import
  follows no symlinks, skips `.DS_Store`/`._*` and refuses names that differ only
  by case (APFS is case-insensitive). One data root:
  `~/Library/Application Support/io.github.huou07.orApp` (TTS engines under
  `tts/<id>`, models under `Models`, assistant state); cache root
  `~/Library/Caches/Opencut-Reinforced` (separate from the FFmpeg build cache
  `~/Library/Caches/OpencutReinforced`). `OR_DATA_ROOT` / `OR_CACHE_ROOT` name
  the folder itself for an isolated test run. The old
  `~/Library/Application Support/Opencut Reinforced` folder is copied once into
  the canonical root (copy only, legacy kept) by the application startup entry
  (`main.dart` → `run_startup_migration`), never by the `or` CLI: a read-only
  verb such as `or version` or `or health` does not touch the data folder.
- **System voice.** The desktop shell uses `say` on macOS; the Web host
  (`or_web::tts`) also uses `say -o … --data-format=LEI16@48000` instead of
  `espeak-ng`, so no `sudo apt install` hint can appear on a Mac.
- **Web Remote / Assistant port.** The embedded surface, the Assistant host API
  and the shell API are loopback-only by default (`127.0.0.1`); `auto` adds only
  named VPN interfaces (`wg*`, `tun*`, `tailscale*`, `zt*`, `ipsec*`), never the
  LAN (`en*`, `wl*`, `eth*`) and never macOS's system `utun*` tunnels (a Mac has
  `utun0-3` for iCloud Private Relay/Handoff next to any user VPN). A wildcard
  bind (`0.0.0.0`, `::`) is always refused, with no opt-in. Remote access is
  either an explicit `OR_WEB_BIND` address the operator names, or the Linux
  `wg*`/`tun*` relay the user turns on; the Settings panel lists only named VPN
  interfaces as alternate addresses.
- **Assistant harness discovery.** A Finder-launched app inherits
  `/usr/bin:/bin:/usr/sbin:/sbin`; the host searches the adapter's optional-tool
  directories (`/opt/homebrew/bin`, `/usr/local/bin`, `~/.local/bin`, …) plus the
  usual package-manager roots, and spawns the harness with that PATH so
  `#!/usr/bin/env node` shims (pi-acp, codex-acp) find `node`. The bundle
  sanitiser rewrites only the builder HOME in Mach-O strings; `/opt/homebrew/bin`,
  `/usr/local/bin` and `Library/Caches` are shipping-code constants and must
  survive (rewriting them broke harness detection and moved the cache root to
  `Library/Cachxx`). Harness spawn failures report the harness's own stderr.
- **Adapter.** `crates/or_os_adapter_mac_arm` is the static host adapter for
  `aarch64-apple-darwin` (identity `mac-arm`, VideoToolbox candidates,
  `Bgra` viewer order, dyld image lookup, single data/cache root).

## Known macOS limits

- Preview and export share the `wgpu` device; concurrent render lanes serialise at
  `poll(PollType::Wait)` and measured slower than one lane.
- FFmpeg conversion for WebM ran at 4.63 ms/frame in the previously shipped
  `--disable-asm` build against 1.63 ms with asm. The flag is gone from every
  recipe as of 2026-11-12, and the first-party A/B on this host priced it at
  1.59× on the WebM writer row and 2.28× on decode; a prefix built before that
  change no longer verifies and is rebuilt on the next stage run. See
  [performance/2026-11-12-simd-build.md](../reference/performance/2026-11-12-simd-build.md).
- Whole-project FFV1 output is not byte-identical between runs because of container
  timing metadata; decoded pixels plus audio are the correctness gate.

## Profiling

Scope: how to measure preview and export on macOS, the host conditions that
invalidate a number, the measured stage ladder, and what the ceiling on this class
of machine is. Rows and their commands live in
[reference/export-performance.md](../reference/export-performance.md);
platform context is in [platforms/macos/README.md](README.md).

| Name and purpose | When to read | Filepath |
|---|---|---|
| Export performance — every measured row and the command that produced it | You need a row, a comparison or the exact benchmark command | `docs/reference/export-performance.md` |
| Compose stage cost — the offscreen stage timer | You need per-stage compose numbers without an export | `crates/or_render/tests/compose_stage_cost.rs` |
| Local macOS commands — build, run, bench, package | You need the command rather than the method | `docs/operations/local-macos.md` |

### Measure on an idle host, and say so

A loaded host understates throughput by more than 2×. During the 2026-11-11
session the same binary on the same project produced 66 fps WebM while a renderer
held 153 % CPU at load average 7.7–8.4, and 94–102 fps once the host was idle; a
libvpx ceiling that had been recorded as "12 s" was 5.17 s when re-taken idle. The
whole-project macOS pairs in `docs/reference/export-performance.md` were re-taken
idle for this reason.

Rules that follow:

- Record `uptime` (or the load average) next to any row you intend to compare.
- Quit other work before a measurement series; a single run on a laptop is not a
  baseline.
- Re-take both sides of a comparison on the same idle condition, back to back.
  Numbers captured in different conditions are not a before/after pair.

### Method

- **Export throughput**: `cargo test -q -p or_app_bridge --release --lib
  export_media_benchmark --no-run`, then run the binary with
  `OR_BENCH_SOURCE`/`OR_BENCH_FRAMES`. The same binary drives inline and pipelined
  WebM (`OR_EXPORT_PREP=inline` selects the serialized path) and cached and
  streaming export audio (`OR_EXPORT_AUDIO=streaming` forces the block mixer), which
  is what makes a paired comparison possible. Both switches are read once per
  process, so each side of a pair is a separate run of the same binary rather than
  two modes inside one run.
- **Stage ladders**: the writer records per-frame `render`, `compose`, `decode`,
  `encode`, `wait` and `frame` timings; medians plus p95 are the reporting shape.
  Take the ladder before optimizing — it names the stage, and guessing has been
  wrong here.
- **Compose only**: `cargo test -q -p or_render --release --test compose_stage_cost
  -- --ignored --nocapture --test-threads=1`.
- **Process sampling**: `sample` gives the real thread inventory. Instruments Time
  Profiler attached to the export bench produced only harness and poll-loop stacks
  and named nothing useful — an experiment recorded as rejected.

### Stage ladder at `d2338eba` (600 frames, 1080p Quality)

| Profile | fps | Dominant stages (median) |
|---|---|---|
| MP4 | 139.8 | `render` 5.34 ms (`decode` 4.81) → `wait` 2.46 → `encode` 0.26 |
| MKV | 156.3 | `render` 3.86 (`compose` 3.52), `encode` 3.60, `wait` 0.02 |
| WebM | 102.4 | `encode` 8.06 (p95 11.02), `render` 4.69 (`compose` 4.21), `wait` 0.002 |

The WebM writer reaches **88 % of libvpx on its own**: app 5.857 s against a
libvpx CLI 5.167 s at 10 threads on the same frames. There is no large win left in
the writer's own code; the remaining gap was RGBA→YUV420P conversion, and that gap
was the build: 4.63 ms/frame in the `--disable-asm` prefix against 1.63 ms with
asm. Those rows were taken at `d2338eba`, before the flag was removed on
2026-11-12, so treat them as pre-change numbers.

### Preview

At `d2338eba` the reader holds 30 fps: 29.98/29.99/30.00 across the three preview
rows, tick p95 8.2–10.6 ms, `composite` 4.45 ms with `rb_gpu_wait` 1.55,
`preview_render` p99 18.0 ms, seek p50 27.1 ms, scrub p50 11.3 ms. Readback here is
cheap (`rb_alloc` 0.013 ms, `rb_repack` 0.85 ms) — so on this host the preview tail
is composition, not copying.

### Known limits

- Preview and export share one `wgpu` device; concurrent render lanes serialise at
  `poll(PollType::Wait)` and measured slower than a single lane.
- Whole-project FFV1 is not byte-identical between runs (container timing
  metadata). Compare decoded video and audio hashes, not file bytes.
- FFmpeg shipped without SIMD until 2026-11-12 (`--disable-asm` forces `arch=c`).
  Conversion-heavy rows measured before that date are pre-change numbers and must
  be labelled as such; rows taken after it are 1.59×/2.28× faster on the writer
  and decode paths respectively, and the whole 9 142-frame project moved from
  170.2 to 243.4 fps in MP4 against a control prefix rebuilt with the flag
  ([2026-11-12-simd-build.md](../reference/performance/2026-11-12-simd-build.md)).
