# ACP adapter in-place install + `or test` hygiene and Windows GPU/CPU fallback checks

Last reviewed: 2027-01-01

Purpose: receipt for "Đợt 1" on top of `13a1d32b` (architecture:
[os-adapter-layering](../../architecture/os-adapter-layering.md)): the
shared in-place ACP adapter installer ("Install ACP & Connect"), the four
`or test` hygiene items (universal `missing_adapter`, isolated sandbox model
acquisition, `or test windows` DirectML/Whisper Vulkan fallback checks,
Linux `or-web-remote` service restore), one clean commit and the four
universal packages built from it.

## 1. `[SHARED]` ACP adapter in-place install

| Piece | Where | Contract |
|---|---|---|
| Allowlist | `crates/or_web/src/acp_install.rs` `ACP_ADAPTER_PACKAGES` | codex → `@zed-industries/codex-acp`, claude-code → `@zed-industries/claude-code-acp`, pi → `pi-acp`; harness kinds that speak their own protocol (dsh, opencode, command-code) have no entry and are refused with `ASSISTANT_ADAPTER_UNKNOWN` |
| Managed folder | `<app_data_root>/assistant/adapters/<kind>/` + shared `bin/` | `app_data_root()` honours `OR_DATA_ROOT` on Linux/macOS/Windows; no sudo/Admin; the `bin/` launchers are the FIRST entry of `harness_directories()` so an OR-installed adapter wins over a stale global copy |
| Atomic install | `install_acp_adapter` | npm runs into `.staging-<kind>-<pid>-<stamp>` beside the target; an existing broken folder is moved aside and restored on failure; only a folder whose `node_modules/.bin/<command>` exists is renamed into place; a failed `npm install` removes staging and returns `NpmFailed { status, stderr_tail }` |
| Missing tools | `MissingTool { tool: "node"["npm"], hint }` | a clear message naming the missing runtime and how to install it (`ASSISTANT_ADAPTER_NODE_MISSING` / `ASSISTANT_ADAPTER_NPM_MISSING`) |
| Status | `/api/assistant/status` harness rows | `acp_installable: true` and `acp_install: {package, command, cli, installed, directory, bin}` for allowlisted kinds (also when no CLI is installed yet) |
| Route | `POST /api/assistant/install-adapter` `{"harness_kind": ..., "connect": true}` | installs then, with `connect: true`, answers the same session payload as `/api/assistant/connect` (`connected: true`) or `connect_error`; failures carry the code + the real npm stderr tail with 503/502/500/400 |
| Desktop bridge | `crates/or_app_bridge/src/api/assistant_host.rs` `assistant_host_post` | the same route path, so the desktop window uses the same service as the Web Remote |
| CLI | `or assistant adapters [--json]`, `or assistant install-adapter [<kind>] [--kind KIND] [--connect] [--json]` | `crates/or_cli/src/commands/assistant.rs`, usage lines in `main.rs` |
| UI | `AssistantSettingsDialog` (`hostBacked`) | when the host reports `missing_adapter` (or an installable kind that is not available) the dialog shows **Install ACP & Connect** (`assistant-settings-install-acp`), calls `AssistantController.installAcpAdapterAndConnect(kind)`, refreshes the status and connects; a failed install shows the real message |
| Web Remote | the same dialog over `WebSurfaceTransport` (`POST /api/assistant/install-adapter`) | `RemoteAssistantClient.installAcpAdapter`; `AssistantClient.installAcpAdapter` default no-op for test-injected local clients |

Tests:

- `crates/or_web/tests/acp_adapter_install.rs` (7 tests, temp `OR_DATA_ROOT` +
  fake `node`/`npm` in a fake `HOME` under `/tmp`, no network):
  install into `OR_DATA_ROOT` + idempotent; failed npm reports real stderr
  (`ENOTFOUND`) and leaves no folder/staging; package without launcher fails
  cleanly; missing npm names the tool + hint; unknown kind refused; status
  row goes `available: true` from the managed `bin/` after install; the
  one-step `install_adapter(connect: true)` reports the install beside a
  connect failure.
- `crates/or_web/src/assistant.rs` `harness_search_override_tests`:
  `OR_HARNESS_SEARCH_DIRS` replaces the ambient search roots.
- `apps/or_app/test/assistant_settings_dialog_test.dart`: the dialog shows
  **Install ACP & Connect** for a CLI without its adapter, calls the host with
  the harness kind, refreshes the status and removes the action.
- Real install smoke on this host: `or assistant install-adapter codex` into a
  temp `OR_DATA_ROOT` installed `@zed-industries/codex-acp` and created
  `assistant/adapters/bin/codex-acp` (symlink to the package launcher).

## 2. Four `or test` hygiene items

1. **`assistant.missing_adapter` is universal** — the sandboxed headless app
   gets `OR_HARNESS_SEARCH_DIRS=<sandbox home>/.local/bin:<sandbox data>/assistant/adapters/bin`,
   so the Assistant searches ONLY sandbox directories (never
   `/opt/homebrew/bin` or the real `~/.local/bin`/PATH). The check writes the
   sandbox `codex` CLI shim, expects `missing_adapter: true, available: false`
   and never renames/hides a host file. Unit test
   `the_sandbox_isolates_data_cache_temp_and_path` asserts the env var and the
   absence of `/opt/homebrew` in the sandbox search set.
2. **`or test` model acquisition** — `seed_models` copies the host canonical
   `Models/` into the sandbox (read-only on the host, never writes the host
   `Models/`, never restores from the Trash) and returns the copied file count.
   A new `ai.model_acquisition` check reports `seeded_files`; when the sandbox
   has no `u2netp` or whisper model it downloads through the web host into the
   sandbox `Models/` (`/api/ai-models/download`, `/api/transcription/model/download/host`)
   and, if that fails (no network/model), fails with a message naming the
   missing model and network.
3. **`or test windows` GPU + CPU fallback**
   - `ai.windows_directml_cpu_fallback`: `/api/runtime` now reports
     `onnx_execution_provider` (`directml` when the probe found `DirectML.dll` +
     a non-software DXGI adapter, `cpu` otherwise) and `onnx_cpu_fallback: true`;
     the check runs `or matte render` (u2netp) and `or beats analyze`
     (beat-this when the beat model is in the sandbox; its absence is named in
     evidence because the catalog has no direct URL for it). `not_applicable`
     on non-Windows targets.
   - `ai.windows_whisper_vulkan_cpu_fallback`: the bundled `whisper-cli.exe`
     transcribes the TTS WAV and the stderr must show the Vulkan backend; a
     sandbox copy of the runtime WITHOUT `ggml-vulkan.dll` transcribes again
     with `--no-gpu` (clean CPU fallback). `not_applicable` on non-Windows.
4. **Linux service restore** — see section 4.

## 3. Build + commit

The release packages were built from one commit; `dist/release-0.1.33/COMMIT.txt`
and `dist/release-0.1.33/SHA256SUMS.txt` name it
(`1671c4accaec326cbbc87c02e2809663ff68b16e`, `0.1.33+1671c4accaec`). This
receipt's numbers were recorded against that build:

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `Opencut-Reinforced-0.1.33+1671c4accaec-linux-x64.deb` | 64,323,536 | `831c46dfabe061608ed76921608ed36dc4cb2d28c6ae8ed94c310665b210dd0f` |
| `Opencut-Reinforced-0.1.33+1671c4accaec-x86_64.flatpak` | 67,385,592 | `d9c095d24d26a5b06534ee996db96f309b628abbd0179a282ef6a6394add679e` |
| `Opencut-Reinforced-0.1.33-arm64.dmg` | 89,156,596 | `5a672c908a8031615577ee63e8813b627a1ba78fdfdfbd9b1341a390606dbc63` |
| `Opencut-Reinforced-0.1.33-windows-x64-setup.exe` | 53,131,353 | `210ca4a771b316d30ee42111da046daea313ba5d87381de100231b1bedea913c` |

- **Linux**: built from the same staged bundle (`flutter build linux --release`,
  `stage_web_bundle.sh`, pinned FFmpeg 8.1.3 `lib/` + `ffmpeg`/`ffprobe`
  `$ORIGIN/lib`, `or` CLI, `stage_codec_licences.sh`, `stage_desktop_runtime.py
  --require whisper,provider,or`), `OR_REQUIRE_RELEASE_PAYLOAD=1
  package_linux_deb.sh` then `package_linux_flatpak.sh` (Flatpak OSTree ref
  `app/io.github.huou07.or_app/x86_64/master`).
- **macOS**: `build_macos_dmg.sh` (whisper-cli Metal + minos 13.0,
  `package_local_macos_app.sh`, `check_app_bundle.py` "APP BUNDLE OK",
  `hdiutil verify` VALID), copied from the built `dist/` to `~/Downloads` then
  installed cleanly into `/Applications/Opencut Reinforced.app` with `ditto`
  (no individual binary overwrite) and **`codesign --verify --deep --strict`
  PASS**; canonical data root untouched.
- **Windows**: `run_windows_lane.ps1 -Mode release` (`probe`, `build`, `stage`,
  `installer` under PowerShell 7 — `stage_windows_bundle.ps1` needs
  `System.Runtime.InteropServices.NativeLibrary`, absent from Windows
  PowerShell 5.1), per-user silent install `/VERYSILENT /SUPPRESSMSGBOXES
  /NORESTART /CURRENTUSER` into `%LOCALAPPDATA%\Programs\Opencut Reinforced`
  exit 0; `or.exe assistant adapters` lists the allowlist from the new build;
  `stage_windows_bundle.ps1`'s import gate passed and a standalone
  `dumpbin /IMPORTS` sweep over all 33 installed PE files found only Windows
  system DLLs or app-local DLLs (the ggml-* DLLs import the VC++ OpenMP
  `vcomp140.dll`, present in System32 on this host; pre-existing whisper
  build, not changed here).

## 4. Linux `or-web-remote` restore and three-host gates

- **Linux service**: the previous headless pair (`xvfb-run --auto-servernum
  --server-num=97 … or_app --headless-web`, PID 869717) was stopped before the
  `.deb` upgrade (backup `/home/huou07/backups/opencut-reinforced-20270101-213735`).
  Upgraded with `dpkg -i` to `0.1.33+1671c4accaec` and started **one**
  `or_app --headless-web` through `~/.local/bin/or-web-remote` (new PID
  1096437 after the final upgrade); `/api/health` **200** on `127.0.0.1:8737`
  (or_app) and `10.8.0.1:8737` (`ts-server` relay).
- **`or test linux`** (installed `.deb`): **pass** 41/43 (2
  `not_applicable` = the Windows-only checks); `assistant.missing_adapter`
  produced by the sandbox CLI shim; `ai.model_acquisition` seeded 5 files from
  the host `Models/`; an empty `HOME` run (`--only ai`) seeded 0 and downloaded
  both models into the sandbox (`"u2netp": "sandbox download (network)"`,
  `"whisper": "sandbox download (network)"`) — host `Models/` mtimes unchanged.
- **`or test macos`** (installed DMG): **pass** 40/43 (3 `not_applicable`);
  `assistant.missing_adapter` passed with no host file hidden while
  `/opt/homebrew/bin/{codex-acp,claude-code-acp,pi-acp}` stayed intact.
- **`or test windows`** (installed setup): 37/41; the new
  `ai.windows_directml_cpu_fallback` (`onnx_execution_provider: directml`,
  `onnx_cpu_fallback: true`, u2netp matte rendered) and
  `ai.windows_whisper_vulkan_cpu_fallback` (Vulkan backend loaded, then the
  sandbox copy without `ggml-vulkan.dll` transcribed on CPU) pass, as does
  `assistant.missing_adapter`. The 4 failures (`media.fixtures` prores,
  `export.mp4_h265`, `export.prores`, `export.mp4_av1`) are the host's FFmpeg
  prefix lacking those encoders ("linked FFmpeg has no ProRes encoder") — host
  build state, unchanged by this commit.
- **Crate / Flutter gates**: `scripts/check-repo.sh` PASS (OS boundary 35
  allowlist rows, unchanged); `cargo check --locked --offline --workspace
  --all-targets` OK; `check-crate.sh or_web` (64 lib + 7 acp_adapter_install + 3
  roundtrip + 79 server) and `or_cli` PASS; `flutter analyze` clean;
  `flutter test` 1805 pass (Linux), 1810 pass / 1 pre-existing mac-only
  `widget_test` failure (`the export dialog passes a resolution short side`,
  identical file at `13a1d32b`), on `ssh win11`: `or_web` 63 + 79 + 1, `or_cli
  --bin or` 25, `or_platform` 10, `or_os_adapter_winx86` 54 all pass, `or test
  windows` `--only ai` 7/7.
