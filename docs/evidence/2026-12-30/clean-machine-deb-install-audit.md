# Clean-machine `.deb` install audit — builder paths, RUNPATHs and full flows

**Date:** 2026-12-30
**Host:** Debian 13 (trixie) amd64, Intel UHD 770 (Vulkan/Mesa), i5-13500T
**Source:** `cc1312162d38` + the uncommitted 2026-12-30 working tree (assistant
composer, export fps, web-surface round)
**Package:** `apps/or_app/build/local-lanes/opencut-reinforced-linux-x64-release.deb`
(0.1.33+cc1312162d38, 61.3 MB, built with `scripts/run_local_lane.sh linux
--steps deb`, `OR_REQUIRE_RUNTIME=1`, whisper bin `b5454` + `or-whisper-provider`
staged like the release lane)

## Question

Can the `.deb` built on this dev host install and run on a clean machine, with
no `/home/huou07` path, no dev build-tree or JDK RUNPATH, no hidden dev-package
dependency — and do the main user flows (desktop/headless Web Remote, v21/v22
projects, media, preview, 3D, export, upload/download, assistant, model
catalogue) work from that clean install?

## Findings and fixes

| # | Finding | Fix |
|---|---|---|
| 1 | `scripts/package_linux_deb.sh` passed `$HOME` to `sanitize_bundle_paths.py`. The local lane runs the deb step under `--local-home .../local-lanes/deb-home`, so `$HOME` was the sandbox: the real `/home/huou07` stayed in 11 payload files (`libav*.so`, `ffmpeg`/`ffprobe`, `libapp.so`, both plugin `.so`s, `or`/`libor_app_bridge.so` metadata). | `sanitize_bundle_paths.py` now always reads builder homes out of the payload itself (plus any explicit ones) and `package_linux_deb.sh` passes `OR_BUILDER_HOME` (the real home, exported by `run_local_lane.sh`) in addition to `$HOME`. It refuses to build if `/(home\|Users)/<name>/` still matches the staged tree. |
| 2 | Three ELFs carried RUNPATHs outside the payload: `libor_viewer_texture_plugin.so` and `libfile_selector_linux_plugin.so` → `.../apps/or_app/linux/flutter/ephemeral` (the build tree), `libdartjni.so` → `/usr/lib/jvm/java-21-openjdk-amd64/lib/server` (a dev JDK). `ldd` of a plugin resolved `libflutter_linux_gtk.so` from the dev tree. | The sanitiser now normalises every payload ELF RUNPATH to `$ORIGIN` (in `lib/`) or `$ORIGIN/lib` (top level) via `patchelf`; `package_linux_deb.sh` fails if any non-`$ORIGIN` RUNPATH remains. `libdartjni.so` is the transitive Android-only `jni` package asset; nothing on Linux loads it, and its `NEEDED libjvm.so` resolves nowhere on a clean machine either way. |
| 3 | `/opt/opencut-reinforced` on this host had been overwritten by hand with a debug bundle (sha matched `build/linux/x64/release/bundle`, md5 differed from dpkg's `md5sums`, mtime after install). | Rebuilt from the fixed pipeline, `apt remove --purge` the old package, moved the manual overlay out, `apt install ./<deb>`. |
| 4 | `scripts/check-repo.sh` failed on the dirty schema-22 `showcase/crystal-expedition/crystal-expedition.orproj`: `git diff --check` read the binary blob store after the first newline as trailing whitespace. | The gate now detects a `.orproj` with a binary store, leaves it out of `git diff --check`, and checks its JSON header line under the same rules. |
| 5 | No hermetic check for the sanitiser/runner. | Added `scripts/test_sanitize_bundle_paths.py` (5 checks: payload-derived homes, byte-length preservation, macOS `/Users/`, absolute→`$ORIGIN`, relative left alone) and wired it into `check-repo.sh`. |

Not dev-only: `/api/runtime` `bundle_path=/opt/opencut-reinforced`;
`store_root=/home/huou07/.local/share/opencut-reinforced/Models`;
`/api/assistant/status` harness paths under `~/.local/bin` (the user's own
installs); companion tool `ffmpeg 7.1.6` and `node 20.19.2` from `/usr/bin`.
`/api/transcription/models` answers 503 at Home (no project surface) — the UI
only calls it through a project session, and with the bundled whisper it reports
`provider_available: true` and 5 models once a project is open.

## Package metadata (the rebuilt `.deb`)

- `Depends`: `libasound2t64 (>= 1.1.0), libatk1.0-0t64 (>= 2.7.91), libc6 (>= 2.39), libcairo-gobject2 (>= 1.10.0), libcairo2 (>= 1.14.0), libepoxy0 (>= 1.0), libfontconfig1 (>= 2.12.6), libgcc-s1 (>= 4.2), libgdk-pixbuf-2.0-0 (>= 2.22.0), libglib2.0-0t64 (>= 2.80.0), libgtk-3-0t64 (>= 3.21.4), libharfbuzz0b (>= 0.6.0), libpango-1.0-0 (>= 1.29.4), libpangocairo-1.0-0 (>= 1.14.0), libstdc++6 (>= 13), libva-drm2 (>= 1.1.0), libva2 (>= 2.21.0), zlib1g (>= 1:1.2.0), libegl1, libgles2`
- Payload: `or_app`, `or`, `ffmpeg`, `ffprobe`, `whisper-cli`, `or-whisper-provider`,
  `lib/` (FFmpeg 8.1.3 sonames, `libflutter_linux_gtk.so`, `libapp.so`,
  `libor_app_bridge.so`, plugins, whisper/ggml libs), `data/web` (Flutter web
  build), `data/flutter_assets`, `licenses/` (incl. `x264/COPYING`),
  `.desktop`, metainfo, 7 icons, `copyright`, `SOURCE.txt`.
- `ldd` over every payload ELF: no `not found` except `libdartjni.so` →
  `libjvm.so` (unused on Linux, see #2).
- Every payload ELF RUNPATH is `$ORIGIN/lib` (top) or `$ORIGIN` (`lib/`);
  `libapp.so` has none (loaded by absolute path). No `/(home|Users)/` string in
  the extracted tree.

## Clean install and flows (installed from the `.deb`, `PATH=/usr/bin:/bin`)

Old user state (`~/.local/share/io.github.huou07.or_app`, `…or.app`,
`…opencut-reinforced`, `~/.cache/opencut-reinforced`, `~/.or`) was moved to
`~/backups/opencut-reinforced-pre-clean-install-20261230-173158/` (with
`RESTORE.sh`), the old package purged, then `apt install ./<deb>`.

| Flow | Result |
|---|---|
| `or_app --headless-web` under Xvfb, clean HOME | `/api/health` 200 on `127.0.0.1:8737` in ~1 s; `10.8.0.1:8737` (ts-server relay) 200 too |
| Desktop GUI under Xvfb, clean HOME | window "Opencut Reinforced" 1280×720 painted (xwd, 1287 colours); auto-serves `127.0.0.1:8737` at Home (no project); reached in ~50 s on this bare Xvfb with no `org.a11y.Bus`/portal (`--headless-web` avoids the portal: ~1 s) |
| Home panels (no project): runtime, ai-models, companion, performance, machine profile, assistant status, export capabilities/queue | all HTTP 200, no crash; runtime `whisper_engine/provider: true`, packaged true; ai-models 3 × `installed:false`; no dev paths |
| Web page `/` boots in headless Chromium (`ci_web_probe.py`) | `{errors: [], mounted: true}`; Flutter web build with `or-web-cache-v1`, low-data code, PWA manifest/sw, Brotli `main.dart.js` (1.37 MB) |
| Create project (`/api/projects/create`), save | 200, rev 0 |
| Open v21 (`fixtures/ci-smoke-1s`, 10 tracks, 11 clips), rename, undo, redo, save | 200; rev 60→61→…; saved as v22, readable by `orproj_document.project_json` |
| Open v22 (`showcase/crystal-expedition.orproj`, rev 9), snapshot, rename, save, close | 200; stays schema 22, header parses |
| Timeline clip split (`timeline.clip.split`), undo, redo, save | clips 11→12→11→12, rev 66 saved, dirty false |
| Autosave checkpoint (`/api/checkpoint`) → sidecar `.or-recovery`; `/api/recovery` candidate; `/api/recovery/apply`; `/api/recovery/discard` | all pass (11/11); recovered name live after apply; discard removes sidecar |
| Close project × 5 open/preview/close cycles + 3 export cycles | threads 221→222→221, fds flat 47, RSS 422→453 MB (decoder/encoder buffers, no thread/fd leak) |
| Media import from host path, thumbnail + waveform artifacts (`/api/media/artifact`), PNG bytes served | 200; PNG 33 KB; waveform ready |
| Preview: `/api/preview/state`, `/api/preview/frame` (0.33 s, 320 px, PNG), `/api/preview/audio` (WAV RIFF 192 044 B) | 200, valid bytes |
| 3D: Scene3D fixture preview, native glTF (`moon_rock_01_1k.gltf` + `.bin` in project folder) scene preview | valid 640×360 PNGs, Vulkan Intel driver, no shader/Vulkan errors; `/api/3d/render` (external `gltf` companion) answers a clear "glTF renderer is not ready… setup installs it" 409 |
| Export MP4 h264/aac, WebM vp9/opus, MKV FFV1/PCM; progress + fps | all succeeded; `ffprobe` sees 30 fps, 1.0 s, 640×360 (+aac/opus/pcm); `fps` reported on long-enough jobs (FFV1 193 fps, VP9 145 fps); `/api/export/queue` history carries `fps_now`; MP4 fast jobs report progress but `fps` is absent (< the 0.15 s window) — as designed |
| CLI: `or version`, `or health --json`, `or session serve` + `or export start` (MP4, speed) + `or session shutdown` | 200; `fps: 132.1`; `ffprobe` valid |
| Upload: `/api/uploads/start` → `PUT chunk` → `finish` (sha256 verified, in-place `media/`) | pass (`size`/`sha256`/`path`) |
| Download: `GET /api/export/download` | 200, 188 666 B |
| Low-data: gzip/br JSON compression, ETag/304 | `br` 3 133→… bytes, `If-None-Match` → 304; page includes low-data code |
| v22 >2 MiB media: import 3 MB WAV → saved in `media/<id>_big-tone.wav`, copy only `.orproj` → `source_available:false`, `POST /api/media/relink-missing` from the folder → relinked, available | pass (8/8 after file-name fix) |
| Assistant: clean HOME + `PATH=/usr/bin:/bin` | all 7 harnesses `available:false`; `POST /api/assistant/connect` → 503 `ASSISTANT_HARNESS_NOT_FOUND` "No ACP harness was found on this host. Install …" |
| Assistant with harness (`~/.local/bin/pi-acp`) | connect 200, session established (`pi-acp 0.0.36`, model config options), disconnect 200, `running:false` |
| Model/runtime metadata (HEAD only, nothing downloaded) | whisper base/small HF URLs: size + LFS etag match the manifest; u2netp 4 574 861 B, isnet-general-use 178 648 008 B match; beat_this source page 200; whisper.cpp b5454 ubuntu x64/arm64 sizes 10 364 195 / 4 608 377 match — the x64 archive was downloaded to build the package and its sha256 matched `a72becf1…` |

## Limits

- Desktop GUI under bare Xvfb took ~50 s to answer `/api/health` (the
  `GtkApplication` portal start; documented in `docs/platforms/linux.md`); no
  real GNOME/Wayland session was exercised here.
- `--headless-web` and GUI were not run simultaneously; the GUI's Settings row
  toggle was covered by the existing widget tests (`widget_test.dart`,
  `settings_screen_test.dart`), not clicked in the live window.
- The low-data mode's IndexedDB size cap was not measured in a browser; only
  the server-side compression/ETag/304 and the served build's presence of the
  low-data code were checked.
- `libdartjni.so` (Android `jni` dependency) ships unused on Linux with
  `NEEDED libjvm.so` unresolved; nothing links or loads it.
- The transcript/model URLs were verified by metadata (HTTP HEAD) only; no
  ~1 GB model was downloaded in this audit (the whisper engine archive was
  downloaded, checksum-verified and staged).
- Host Chrome for the page boot probe was `/usr/bin/chromium`; the `.deb`'s own
  GUI rendering was checked with `xwd` on Xvfb, not a GPU compositor.
