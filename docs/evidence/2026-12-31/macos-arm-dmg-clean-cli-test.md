# macOS Apple Silicon (`or_os_adapter_mac_arm`) — `.dmg` clean-CLI test, export rows and cross-OS `.orproj`

**Date:** 2026-12-31
**Host:** MacBook Air, Apple M5 (4 P + 6 E, 8 GPU cores), 16 GB, macOS 27.2.1 (Darwin 27.2.0), APFS;
reachable over SSH (console session `meomeo`, GUI `gui/501`). Linux side: Debian x86_64, local checkout.

This receipt covers the three Bước of the macOS Apple Silicon adapter: Bước 1
(crate + paths + media/Metal core), Bước 2 (`.app`/`.dmg` packaging, Whisper
Metal, inside-out ad-hoc signing) and Bước 3 (CLI-only clean test of the `.dmg`,
cross-OS `.orproj` round trip, export and preview measurements).

## 1. Adapter and shared code

- `crates/or_os_adapter_mac_arm` (identity `mac-arm`, `MacOs`, `Aarch64`,
  `dmg`): `paths` (one data root `~/Library/Application Support/io.github.huou07.orApp`,
  cache `~/Library/Caches/Opencut-Reinforced`, `TMPDIR` runtime,
  `OR_DATA_ROOT`/`OR_CACHE_ROOT` overrides, no XDG), `probe` (VideoToolbox
  encoder candidates, dyld image lookup for `libavutil`, `ifconfig -a` VPN
  addresses, optional-tool search directories), `machine` (`sysctl` snapshot
  and pure planner, Metal render selection), `migrate` (copy-only one-time
  migration from the legacy `Opencut Reinforced` folder, marker
  `.or-macos-data-migration.v1`), `fs_guard` (APFS case-collision detection,
  `.DS_Store`/`._*` metadata names).
- Composition root `or_app_bridge::platform` selects `MacArmAdapter` for
  `cfg(all(target_os = "macos", target_arch = "aarch64"))`; helpers
  (`media_artifact_cache_root`, `transcription_data_root`, `create_private_dir`,
  `helper_binary_name`, `viewer_pixel_order`) ask `or_platform::host()`.
- The migration runs only from the **application** startup
  (`main.dart` → `runStartupMigration` → `or_app_bridge::platform::run_startup_migration`),
  never from `install_active_platform()`: `or version`, `or --help` and
  `or health` do not touch the data folder (tested below).
- `or_ipc` lost its 7 `#[cfg(target_os = "macos")]` sites: one
  `short_runtime_directory` shortens a long `TMPDIR` per-endpoint name to fit
  Darwin's 104-byte `sun_path`; the sweep no longer removes a live directory
  whose socket refused a connection inside the grace window, and a connection
  whose socket options fail with `EINVAL` (peer already closed) is dropped
  instead of ending the accept loop.
- `or_media`: `hevc_videotoolbox` max dimension 8192, `hardware_source_format`
  gives `NV12`/`P010LE` to VideoToolbox, `loaded_avutil_path` asks for
  `libavutil` (not `libavutil.so`), H.264 VideoToolbox failures point at WebM
  (VP9) or HEVC (no `libx264` in the LGPL bundle). VideoToolbox ProRes
  (`prores_videotoolbox`) is preferred for the 4:2:2 profiles after a probe
  open with the profile option (`p210le`), soft fallback `prores`; 4444/4444xq
  stay on software `prores` because VideoToolbox ProRes carries no alpha.
- `or_web`: the Web host's system voice is `say` on macOS (`-o … --data-format=LEI16@48000`,
  `say -v ?` voices, no `apt install espeak-ng` hint); `up` and `tts` directories
  resolve to the one bundle-id root.
- FFmpeg prefix rebuilt (LGPL) with `h264_videotoolbox`, `hevc_videotoolbox`,
  `prores_videotoolbox`, `prores`, `aac`, `libvpx-vp9`, `libopus`; `verify_prefix`
  requires all seven so a stale prefix cannot verify.

## 2. `.dmg`

- `dist/Opencut-Reinforced-0.1.33-arm64.dmg` — **88,567,589 bytes**, SHA-256
  `3e411a33ac132ec9419f4b0775288eb13d2bd8e904b2baba9359c29e3b35b723`,
  rebuilt from the committed tree of code commit `0cd08b28` (the earlier Bước 2
  build was 88,581,970 B / `f424c6fa…`, and the pre-commit Bước 3 build
  89,174,768 B / `051e81e6…`; UDZO output is not byte-deterministic across
  rebuilds). `hdiutil verify` VALID.
- Bundle: `CFBundleIdentifier io.github.huou07.orApp` (asserted), helpers
  `or_app`, `or`, `ffmpeg`, `ffprobe`, `whisper-cli` (Metal embedded, `minos 13.0`,
  links MetalKit, 1541 `ggml_metal_kargs_` strings), `or-whisper-provider`;
  web editor at `Contents/Resources/web`; FFmpeg dylibs in `Contents/Frameworks`
  and beside the bridge (`@rpath`, `@loader_path` only).
- `codesign --verify --deep --strict`: valid on disk, satisfies its Designated
  Requirement; `Identifier=io.github.huou07.orApp`, `Signature=adhoc`,
  `TeamIdentifier=not set`; `app-sandbox` absent; audio-input/network
  entitlements kept; `spctl -a -vv` → `rejected` (ad-hoc by design).
- 22 Mach-O files: arm64 only, `minos <= 13.0`, `otool -L`/`otool -l` no
  `/opt/homebrew`, `/usr/local`, `/Users/`, `Library/Caches`; no
  `/Users/meomeo` string in any binary (`sanitize_bundle_paths.py` Mach-O pass,
  same-length `/build/…` markers; a length-mismatch bug in its
  `Library/Caches` replacement was found and fixed in this round).
- `check_app_bundle.py --platform macos`: release bundles are classified by the
  AOT snapshot (`App.framework/Versions/A/App`) when no kernel blob exists;
  PASS. `stage_web_bundle.sh` puts assets in `Contents/Resources/web` (not
  `Contents/MacOS`, which made codesign treat `index.html` as an unsigned
  subcomponent).

## 3. CLI-only clean test of the `.dmg` (SSH, isolated env)

Setup: mount read-only, `ditto` the `.app` to `/tmp/or-mac-clean-test/app`,
`xattr -w com.apple.quarantine` → `xattr -dr com.apple.quarantine` →
`codesign --verify --deep --strict`. All runtime tests ran with
`env -i HOME=<tmp> PATH=/usr/bin:/bin:/usr/sbin:/sbin OR_DATA_ROOT=<tmp>/data OR_CACHE_ROOT=<tmp>/cache`
(no Homebrew on PATH); the real `~/Library/Application Support/**` was never
written and still has no migration marker.

| Check | Result |
|---|---|
| `or version` (minimal PATH, isolated roots) | `Opencut Reinforced 0.1.33`, fake HOME stays empty, no marker in real data root |
| `or health --json` | `{"status": "ok"}` |
| `or --help` contains no `/opt/homebrew` | PASS |
| `or` CLI never runs the migration (fake HOME with a legacy folder) | PASS (legacy folder not copied, no marker) |
| `or_app --headless-web`: `/api/health` | 200 |
| `/api/runtime` | 200 |
| `/api/ai-models` | 200, downloadable metadata |
| `/api/tts/engines` | 200; with default root: `…/Library/Application Support/io.github.huou07.orApp/tts/vieneu`; with `OR_DATA_ROOT` override: `<override>/tts/vieneu` |
| `/api/transcription/models` at Home | 409 `WEB_NO_PROJECT` (not a missing-runtime 503) |
| `/` and `/main.dart.js` | 200 from `Contents/Resources/web` |
| Web Remote `say` TTS (`POST /api/tts/preview`) | 200, RIFF/WAVE, 48 kHz, 154,382 B; voices response has no `apt install espeak-ng` |
| `whisper-cli` on `say` WAV with `ggml-tiny.en.bin` in `/tmp` | `ggml_metal_device_init: GPU name: MTL0 (Apple M5)`, `ggml_metal_library_init: using embedded metal library`, 91 ms total (encode 33 ms); model deleted after the test |
| Migration with fake `HOME` (no `OR_DATA_ROOT`): legacy `Models`, `tts/vieneu`, bookmarks + pre-existing canonical file | copied missing files, canonical `Models/ggml-small.bin` (pre-existing) kept, unrelated canonical file untouched, legacy intact, marker written; a second start with marker present copied nothing new |
| GUI session launch (`open --env HOME=… --env OR_DATA_ROOT=… --env OR_CACHE_ROOT=… -n <app>`) | PID alive after 8 s (RSS ~163 MB), `lsappinfo` front app `bundleID="io.github.huou07.orApp"`; env isolated; terminated cleanly. `launchctl asuser 501` was refused (`Operation not permitted`, no root) — `open --env` was used; a direct binary launch from SSH also stayed alive and logged `Impeller rendering backend (MetalSDF)`. |
| Real `~/Library/Application Support/io.github.huou07.orApp` and legacy folder | 14 entries before and after, no `.or-macos-data-migration.v1` marker |

## 4. Export and preview measurements (Air M5 base, fanless)

Fixture: shared `bench1080.mp4` (`~/Movies/bench1080.mp4`, 11,341,971 B,
SHA-256 `877f78da…`, 1920×1080 30 fps 360 frames), 600 frames, 1080p, Quality,
release test binary `export_media_benchmark` (full decode+compose+encode+write
path), `OR_EXPORT_BENCH_ADAPTER Apple M5 (, Metal)`, load average 2.1–3.3
(SSH session + desktop session), `pmset -g therm` "No thermal warning level
has been recorded", `ProcessInfo.thermalState = nominal` before and after.

| Profile (600 f, 1080p Quality) | Round 1 | Round 2 (back-to-back) | Output verified by ffprobe |
|---|---:|---:|---|
| MP4 H.264 VT + AAC | 254.3 fps | 256.4 fps | h264 High, yuv420p, 30 fps, 600 f, aac LC 48 kHz stereo, 20.0 s |
| MP4 HEVC VT 10-bit (`P010LE`) + AAC | 232.2 fps | — | hevc Main 10, yuv420p10le, 30 fps, 600 f, aac LC 48 kHz, 20.0 s |
| ProRes (`prores_videotoolbox` HQ) + PCM | 311.5 fps | — | prores HQ, yuv422p10le, 30 fps, 600 f, pcm_s16le 48 kHz, 20.0 s |
| WebM VP9 + Opus | 97.1 fps | 96.7 fps | vp9 Profile 0, yuv420p, 30 fps, opus 48 kHz stereo |
| MKV FFV1 + PCM | 202.4 fps | 200.3 fps | ffv1 bgra, 30 fps, pcm_s16le 48 kHz |

Reference rows in `docs/reference/export-performance.md` (whole project 9 142
frames, macOS M5): MP4 266–267 fps, WebM 94–125 fps, FFV1 164–223 fps.
The 600-frame synthetic MP4 row here is 254–256 fps (not below the ≥240
threshold); WebM/FFV1 are within the recorded ranges. No thermal drift across
two back-to-back rounds (second round equal to the first). An earlier 300-frame
WebM sample read 76–77 fps while the host load was 2.2–4.1 and a leftover
`live_host` test process from Bước 1 was still running; after it was killed the
600-frame rows settled at the figures above.

A second fixture (a 600-frame 1080p H.264 VT re-encode of the 720p test clip)
was used only for the first H.264/VT sanity runs: 250.6/252.9 fps — not
comparable rows (different bytes).

Preview (`preview_playback_benchmark`, headless, project `ci-smoke-1s.orproj`,
3 s): 29/30 frames presented, 0 dropped, 0 errors, tick p50 3.3–6.9 ms,
seek p50 8.4 ms, scrub p50 5.2 ms. Not measured with a visible window/Retina
surface (manual UX).

## 5. Cross-OS `.orproj` (CLI, `/tmp` copies only)

- **Linux → macOS (v21):** `fixtures/ci-smoke-1s` (schema 21, media
  `project_file` relative) copied to `/tmp` and to the Mac; `or project
  validate` no errors; `or session serve` + `or export start --attach
  --profile mp4` succeeded (`Encoding with h264_videotoolbox (hardware)`),
  ffprobe h264 High yuv420p 640×360 30 fps 30 f + AAC 48 kHz 1.0 s. The project
  file on disk was byte-identical after the open/export (sha256 unchanged).
- **macOS → Linux (v22):** the same project was renamed and saved on macOS
  (`project rename` + `project save` → schema 22, revision 61, name
  "Cross OS Edited On Mac"), media sources still `project_file` relative
  (`media/video_a.mp4`), no `/Users/` or `/home/` string in the file; copied
  back to Linux: `or project validate` no errors, `or media missing` empty,
  `or export start --attach --profile mp4` succeeded (`h264_vaapi (hardware)`),
  ffprobe h264 High yuv420p 640×360 30 fps 30 f.

## 6. What is still manual UX (not verifiable over SSH/CLI)

1. First open of the `.dmg` downloaded through a browser (Gatekeeper
   right-click → Open → Open again; "Open Anyway" in Privacy & Security).
2. TCC Microphone permission prompt and re-ask after an ad-hoc-signed update
   (and Desktop/Documents/Downloads re-consent).
3. Visual/audio checks: Retina HiDPI scaling on the Liquid Retina display,
   Display P3 vs sRGB colour, Bluetooth 44.1 kHz ↔ speaker 48 kHz device switch
   while playing (audio currently reports the device stopped and reopens on the
   next Play, not re-opened mid-play).

## 7. Gates

- Linux: `scripts/check-repo.sh` PASS (OS boundary 28 `cfg(target_os)` sites);
  `cargo check --locked --workspace --all-targets` OK; `scripts/check-crate.sh`
  PASS for `or_platform`, `or_os_adapter_mac_arm`, `or_os_adapter_deb_x86`,
  `or_ipc`, `or_media`, `or_web`, `or_tools`; `flutter analyze` no issues;
  `flutter test` for the touched Dart tests (host_platform, project_file_picker,
  update_installer) PASS.
- macOS (SSH): `cargo test` for `or_os_adapter_mac_arm` (33), `or_platform` (4),
  `or_ipc` (15+11+4), `or_tools` (30+4), `or_os_adapter_deb_x86` (18),
  `or_media` (73 lib + 8 software_export + 5 extended_export), `or_web --lib`
  (55), `or_app_bridge platform::mac_tests` (3) — all PASS. Three
  `extended_export` tests requiring encoders absent from the LGPL macOS bundle
  (`libx264`, `pcm_s24le`, `flac`) skip with a printed reason.
- CI workflows: `platform-verification.yml` and `desktop-release.yml` were
  edited for the FFmpeg encoder set and the whisper Metal build script; YAML
  checked statically only (no CI run was triggered from this host).
