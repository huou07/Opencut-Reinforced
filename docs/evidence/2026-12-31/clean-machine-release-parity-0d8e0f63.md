# Clean-machine release parity — Linux `.deb` and macOS `.dmg` from `0d8e0f63`

Last reviewed: 2026-12-31

Purpose: receipt for the release built from commit
`0d8e0f639a398602547c36b99cb8349c9808fa55` on both hosts, the clean-machine
checks run against those packages, and the `/opt/opencut-reinforced` backup
taken before the upgrade.

## 1. Cleanup closed in `019e1ac1` + `0d8e0f63`

| Item | Change (label) | Evidence |
|---|---|---|
| `or_app_bridge --test web_surface` touched real `recent-projects.v1.json` | `[SHARED]` `web_surface_test_guard()` now sets `OR_DATA_ROOT`/`OR_CACHE_ROOT` to `<tmp>/or-web-surface-test-<pid>-<nanos>` for the process and removes it when the last guard drops | real `recent-projects.v1.json` mtime unchanged before/after; no `/tmp/or-web-surface-test-*` left; 14/14 both hosts |
| `or_core --test temp_paths` failed (2 un-`REVIEWED` `temp_dir` sites) | `[SHARED]` VieNeu engine archive + unpack staging live beside the engine folder (same volume as `move_engine_tree`'s `rename`, no EXDEV, not tmpfs `/tmp`); AI-model download stages beside managed `Models` (`Models/.or-ai-model-<id>-<pid>-<stamp>.download`); both removed on every return path. **No `REVIEWED` row added** | `cargo test -p or_core --test temp_paths` PASS |
| Host-backed Assistant could connect before `agent-workspace` was installed | `[SHARED]` `_ensureAgentWorkspace()` single-flight; `_connectRemote()` awaits it; `agent-workspace.dart` gains `installAgentWorkspaceInAppSupport()` | Dart test "a connect that arrives while the startup workspace install is in flight waits for it" |
| `or_app --headless-web` had no workspace without the Dart UI | `[SHARED]` `_startHeadlessWeb` runs `runStartupMigration()` then `installAgentWorkspaceInAppSupport()` (try/catch) | clean headless run: `<data>/agent-workspace/{AGENTS.md,docs,scenes,templates,tools,work}`; after Assistant connect Rust writes `tools/or` + `or-cli.json` pointing at the bundle's `or` |
| `web_surface` desktop-close test left empty `/tmp/or-web-surface-sync-<pid>-/tmp` ancestors | `[SHARED]` the sync support dir is now a flat name (`or-web-surface-sync-<pid>-<scratch basename>`), so `remove_dir_all` removes it whole | `ls -d <tmp>/or-web-surface-sync-*` 0 after a run on both hosts |
| mac FFmpeg lacked `tiff`/`exr` decoders | `[PACKAGING]` `stage_macos_ffmpeg.sh` adds `tiff,exr`; prefix rebuilt; `package_local_macos_app.sh` verifies `png mjpeg webp tiff exr` | mac `or_app_bridge --test web_surface` 14/14 including `a_tiff_and_an_exr_upload_become_library_media` |
| Docs | `[DOCS]` `platform-capabilities.md`, `platforms/linux.md`, `platforms/macos.md` | — |

## 2. Release packages (same commit `0d8e0f639a398602547c36b99cb8349c9808fa55`)

| Artifact | Path | Bytes | SHA-256 |
|---|---|---:|---|
| Linux `.deb` | `dist/release-0.1.33/Opencut-Reinforced-0.1.33+0d8e0f639a39-linux-x64.deb` | 61,213,684 | `c9d16bbdb9a98413f774b977175c634c55f8457b2a1710437bca5d6523dad181` |
| Linux `.flatpak` | `dist/release-0.1.33/Opencut-Reinforced-0.1.33+0d8e0f639a39-x86_64.flatpak` | 64,982,064 | `c09b0c24c3c841876cd5eb34d2d8c4f6538eeccd4ab8ddb13afb179db8a91965` |
| macOS `.dmg` | `dist/Opencut-Reinforced-0.1.33-arm64.dmg` (on the Mac) | 88,692,050 | `fbe075ee7f45dddcce5c4f67d67877977c6ebf21b288c911a22719e5e57f9bab` |

- Linux payload (`dpkg-deb -x`): `or_app or ffmpeg ffprobe whisper-cli
  or-whisper-provider data/web/{index.html,main.dart.js} lib/ licenses/`; no
  `/(home|Users)/` string in any ELF, no `libdartjni*`/`libjvm*`, RUNPATH only
  `$ORIGIN`/`$ORIGIN/lib`, `ldd` no `not found`; `dpkg-deb -f` → `0.1.33+0d8e0f639a39 amd64`.
- Flatpak OSTree ref `app/io.github.huou07.or_app/x86_64/master` carries
  `espeak-ng`, `or` wrapper, `or-whisper-provider`, `whisper-cli`,
  `data/web/index.html`, runtime `org.gnome.Platform/x86_64/49`.
- macOS: `hdiutil verify` VALID, `codesign --verify --deep --strict` valid ad-hoc
  `Identifier=io.github.huou07.orApp`, 22 Mach-O arm64 only `minos 13.0`,
  `check_app_bundle.py --platform macos` OK, whisper-cli links MetalKit (2
  `Metal`/`MetalKit` refs), `/opt/homebrew/bin`, `/usr/local/bin`,
  `Library/Caches` constants survive the sanitiser.

## 3. mac clean smoke (`.dmg` extracted to `/tmp/or-dmg-smoke.*`, `env -i`, `PATH=/usr/bin:/bin:/usr/sbin:/sbin`)

| Check | Result |
|---|---|
| `or version` from clean env / bundle `codesign` / `check_app_bundle` | `Opencut Reinforced 0.1.33`; satisfies Designated Requirement; OK |
| Fake HOME migration merge (no `OR_DATA_ROOT`) | canonical `Models/a.bin` kept, legacy `b.bin` and `tts/vieneu/cfg.json` copied, legacy intact, marker `.or-macos-data-migration.v1` written, second start copied nothing |
| `--headless-web` startup workspace | `<root>/agent-workspace/{AGENTS.md,docs,scenes,templates,tools,work}` created before any connect |
| Harnesses (clean PATH) | `dsh` False (not in `/usr/bin:/bin`), `codex` available with `missing_adapter=true`, `opencode` True, `pi` True |
| Connect + prompt `pi` (real HOME, empty `OR_DATA_ROOT`) | pi-acp 0.0.36 connected; its tool call to `tools/or` answered by `Contents/MacOS/or` ("Opencut Reinforced 0.1.33"); `or-cli.json` → `/tmp/.../App.app/Contents/MacOS/or` |
| `lsof` listeners | `127.0.0.1:<port>` only |
| `OR_WEB_BIND=0.0.0.0`, `::`, `192.168.1.8` | exit 1, no listener |
| `say` TTS `/api/tts/preview` | 200, RIFF/WAVE `pcm_s16le` 48000 Hz mono |
| Whisper on `say` WAV with `ggml-tiny.en.bin` in `/tmp` | `ggml_metal_device_init: GPU name: MTL0 (Apple M5)`, `using embedded metal library`, 83 ms, " Hello from Clean Machine Test." (model deleted after) |
| `u2netp` download | 200 installed to `<root>/Models/6-u2netp-3-1.0.model`, no `.download`/`.or-ai-*` leftovers |
| Exports, 600 f 1080p, DMG's FFmpeg dylibs | MP4 H.264 High yuv420p **252.0 fps**; HEVC Main 10 yuv420p10le **236.5**; ProRes HQ yuv422p10le **314.5**; WebM VP9+Opus **95.8**; MKV FFV1 bgra **194.5**; all `OR_EXPORT_BENCH_ADAPTER Apple M5 (, Metal)` |
| Cross-OS `.orproj` | Linux v21 → mac: validate + media missing empty + export `h264_videotoolbox (hardware)` 640×360 30 f AAC, file byte-identical, no host path; mac-edited v22 (rename+save, schema 22, revision 61, no `/Users/`/`/home/` in header or decompressed payload) → Linux: validate + media missing empty + export `h264_vaapi (hardware)` |
| SIGTERM | headless exits cleanly |

## 4. Linux upgrade and smoke

- Backup before upgrade: `/home/huou07/backups/opencut-reinforced-20261231-144350`
  (`opt/` full copy of the previous `0.1.33+490caa37ba5b`, `symbols/` 43
  `objcopy --only-keep-debug` `.debug` files, `MANIFEST.txt`).
- `apt-get install --reinstall --allow-downgrades` (the new `+0d8e…` hash sorts
  before `+490…` under dpkg ordering) → `0.1.33+0d8e0f639a39 install ok installed`.
- One `or_app --headless-web` restarted via `~/.local/bin/or-web-remote`
  (PID 3800345, `127.0.0.1:8737`; `ts-server` relays `10.8.0.1:8737`);
  `/api/health` 200 on both; `or version` `Opencut Reinforced 0.1.33`;
  `or health --json` `{"status":"ok"}`.
- Isolated empty `OR_DATA_ROOT` headless run: health 200, `agent-workspace`
  installed, after Assistant connect `or-cli.json` →
  `/opt/opencut-reinforced/or` and `tools/or` executes it.
- `OR_WEB_BIND=192.168.1.8`, `0.0.0.0`, `::` → exit 1.
- Real install untouched: TTS engine `vieneu` installed, `u2netp`/`isnet-general`/
  `beat-this-small0` installed, `agent-workspace`/`assistant`/`tts`/`motion-library`
  and `~/Projects`/`~/backups` present.

## 5. Gates run on `0d8e0f63`

- Linux: `scripts/check-repo.sh` PASS (2880 tracked files, 28 `cfg(target_os)`
  sites); `cargo check --locked --offline --workspace --all-targets` OK;
  `scripts/check-crate.sh` PASS for `or_platform`, `or_os_adapter_mac_arm`,
  `or_os_adapter_deb_x86`, `or_web`, `or_ipc`, `or_tools`;
  `or_core --test temp_paths` PASS; `or_app_bridge --test web_surface` 14/14
  PASS; `flutter analyze` no issues; `flutter test` 1802 pass (some skipped).
- macOS (SSH, `~/.cargo/bin` before `/opt/homebrew/bin`,
  `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer`,
  `MACOSX_DEPLOYMENT_TARGET=13.0`,
  `DYLD_FALLBACK_LIBRARY_PATH` = rebuilt FFmpeg prefix):
  `or_os_adapter_mac_arm` 15, `or_platform` 11, `or_ipc` 4, `or_web`
  33+5+56+3+79, `or_media` all suites pass (1 ignored), `or_app_bridge --test
  web_surface` **14/14** (incl. `a_tiff_and_an_exr_upload_become_library_media`),
  `flutter analyze` clean, Dart tests 27 pass.
- Manual UX / external-account items unchanged: Gatekeeper first open of a
  downloaded `.dmg`, TCC Microphone re-consent, Retina/Display P3, Bluetooth
  44.1↔48 kHz mid-play switch; `dsh` 405 provider state, `opencode` DB outside
  OR; CI `macos-latest` not triggered from this host.
