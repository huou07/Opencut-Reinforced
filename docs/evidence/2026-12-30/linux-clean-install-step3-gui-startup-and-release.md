# Linux clean install, step 3 — GUI startup without D-Bus, docs sync, release rebuild and clean-install smoke

**Date:** 2026-12-30
**Host:** Debian 13 amd64 (bwrap blocked: `CapEff: 0`)

## 1. Desktop GUI startup without a D-Bus session

`apps/or_app/linux/runner/my_application.cc` gained `session_bus_usable()`:
true only when `DBUS_SESSION_BUS_ADDRESS` is set and `g_bus_get_sync` actually
connects (fails at once for a missing socket, a non-socket path such as
`/dev/null`, or a refused socket). When it is false the GUI (not only
`--headless-web`) takes the no-D-Bus path: `NO_AT_BRIDGE=1`, bus at
`unix:path=/dev/null`, `gtk_init`, a plain `GtkWindow` (`bypass_registration`
replaces `gtk_application_window_new`), own `GMainLoop`. A reachable bus always
keeps `GtkApplication` / `g_application_register` — this is a connection check,
not a short timeout probe, so a GNOME/KDE/Wayland desktop whose portal activates
late does not lose single-instance / D-Bus registration.

Measured on bare Xvfb (1440x900, fresh isolated `HOME`, installed `.deb`):

| Case | Window up | `/api/health` 200 |
|---|---|---|
| before (old build), GUI, `DBUS_SESSION_BUS_ADDRESS` unset | 25.2 s | 50.7 s |
| after (step-3 build), GUI, `DBUS_SESSION_BUS_ADDRESS` unset | **0.13 s** | **0.39 s** |
| after, GUI, `DBUS_SESSION_BUS_ADDRESS` = nonexistent socket | 0.14 s | 0.39 s |
| after, GUI, `DBUS_SESSION_BUS_ADDRESS` = `unix:path=/dev/null` | 0.14 s | 0.38 s |
| after, GUI, real session bus present (`/run/user/1000/bus`, no portal on this host) | 25.14 s | 50.49 s (normal GtkApplication path unchanged) |
| `--headless-web` (no bus) | n/a | 0.44 s |

This host has a session bus at `/run/user/1000/bus` but no `xdg-desktop-portal` /
`org.a11y.Bus`, so with a reachable bus the normal GtkApplication path still
waits on their D-Bus activation — the fallback only fires for the
missing/unreachable-bus case.

## 2. Docs

`docs/reference/install.md` (unified TTS root, atomic speech-runtime install,
git-free VieNeu, one-click AI matting download, `libdartjni.so` removal, where
the app writes), `docs/platforms/linux.md` (GUI startup D-Bus rule + measured
numbers, Flatpak payload parity, espeak-ng module, sandbox companion refusal,
what was run where), `docs/reference/quality.md` (Flatpak runtime gap vs `.deb`
clean-install row).

## 3. Rebuild, payload checks, install and smoke

- **Gates:** `scripts/check-repo.sh` PASS; `flutter analyze` no issues; `flutter
  test` 1793 pass; `cargo check --workspace --all-targets` ok;
  `scripts/check-crate.sh` PASS for `or_platform`, `or_tools`,
  `or_os_adapter_deb_x86`, `or_web`, `or_app_bridge`.
- **`.deb`**: `dist/release-0.1.33/Opencut-Reinforced-0.1.33+cc1312162d38-linux-x64.deb`
  (61,228,204 B, sha256 `2ccceeb7…7f14720`), built from the lane release bundle
  (`OR_REQUIRE_RUNTIME=1`, `OR_REQUIRE_RELEASE_PAYLOAD=1`). Payload: no
  `/(home|Users)/…` strings, no `libdartjni.so`/`libjvm.so` NEEDED, every ELF
  RUNPATH `$ORIGIN`/`$ORIGIN/lib`, `ldd` no `not found` across or_app/or/ffmpeg/
  ffprobe/whisper-cli/or-whisper-provider/libs; contains `whisper-cli`,
  `or-whisper-provider`, `data/web`, `or`, espeak-ng work is Flatpak-only.
- **Flatpak**: `dist/release-0.1.33/Opencut-Reinforced-0.1.33+cc1312162d38-x86_64.flatpak`
  (64,461,144 B, sha256 `4dacf9ad…de6bda7`), built from the same bundle; OSTree
  tree has `bin/espeak-ng`, `share/espeak-ng-data/en_dict`, the Whisper runtime,
  `data/web`, `or`; metadata `filesystems=home;/media;/run/media;`; no
  `libdartjni`/`libjvm`.
- **Install**: `apt-get install --reinstall ./<deb>` succeeded; `/opt/opencut-reinforced/or_app`
  contains the new `session D-Bus is not usable` branch.
- **Backup + symbols**: `/home/huou07/backups/opencut-reinforced-step3-20261230-202715/`
  (`opt/` copy of the previous `/opt/opencut-reinforced`, `symbols/*.debug` via
  `objcopy --only-keep-debug` for all 44 ELFs, `MANIFEST.txt` with build-ids).
- **Smoke on the installed `.deb`** (isolated `HOME=/tmp/or-step3-home`, project
  copy under `/tmp/or-step3-proj`): `/api/transcription/models` and
  `/api/transcription/model` at Home → 409 `WEB_NO_PROJECT`; with the fixture
  v21 project open → `provider_available: true`; AI model catalog
  `downloadable` = true/true/false and `POST /api/ai-models/download`
  `beat-this-small0` → 503 `MODEL_NOT_DOWNLOADABLE`, `u2netp` → 200 installed
  in 0.77 s (4,574,861 B verified model written); `POST /api/runtime/speech/install`
  → 200 and `speech-runtime/` populated (atomic install, `removable: true`);
  `/api/tts/engines` `vieneu` directory = `…/io.github.huou07.or_app/tts/vieneu`
  (unified root); export MP4 h264/aac 1.002 s succeeded with `fps` reported;
  `or version` / `or health --json` ok.
- **Review instance**: exactly one `or_app --headless-web` (pid 2927240, via
  `~/.local/bin/or-web-remote`, real HOME), `/api/health` 200 on
  `127.0.0.1:8737` and `10.8.0.1:8737` (ts-server relay); `or-web.service`
  disabled; `~/OR Projects`, `~/backups`, WireGuard untouched.
- **Not run here:** `flatpak run` (bwrap blocked) — Flatpak in-sandbox flows are
  unit/static-tested only; need a host/CI with `bwrap` namespaces.
- **Working tree**: changes left uncommitted on top of `cc131216`.

## 4. Step 4 — one-click setup leftovers, beat-this fallback, clean commit

- **Beat This! small0** was re-checked against upstream: CPJKU/beat_this
  publishes PyTorch Lightning checkpoints only (`small0.ckpt` ~8.1 MB, cloud
  space); no Hugging Face / GitHub release asset (jenila 10,401,066 B, nilsbc
  10,555,642 B, vttts/zerocase 9,428,388 B, poysama 10,470,700 B) matches OR's
  pinned ONNX (10,318,025 B, sha256 `399dd34f…`). No URL is invented: catalog
  keeps `downloadable: false`, the AI Models panel now says why and offers
  **Open source page** + **Install from file…** (and the install dialog names the
  source URL). Matting models stay one-click downloads.
- **VieNeu tarball without git** now extracts into a staging folder, checks
  `pyproject.toml`, then moves the tree into the engine folder; a failed unpack
  leaves the engine folder untouched and removes staging (Rust
  `or_web::tts::archive_tests`, Dart `local_tts_tarball_install_test.dart` with a
  PATH that has no `git`). The upstream archive was confirmed to have
  `VieNeu-TTS-main/pyproject.toml`.
- **`.deb` voiceover parity**: `Recommends: espeak-ng` (the Flatpak bundles it).
- **Tree hygiene**: regenerated flutter_rust_bridge bindings with
  `scripts/regenerate_bindings.sh` (new `downloadAiModel` bridge + updated
  ignored-function comments in `packages/or_app_bridge/lib/src/rust/...`), and
  reverted the accidental schema-22 re-save of
  `showcase/crystal-expedition/crystal-expedition.orproj` back to HEAD (schema
  21, rev 7; content was equivalent).
