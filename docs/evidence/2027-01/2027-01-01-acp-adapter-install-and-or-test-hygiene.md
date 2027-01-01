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

Release packages are built from the one commit named in
`dist/release-0.1.33/COMMIT.txt`; sizes/SHA-256 in
`dist/release-0.1.33/SHA256SUMS.txt` (table filled after the build).

## 4. Linux `or-web-remote` restore

(stop the temporary xvfb PID, restart via `~/.local/bin/or-web-remote`,
health 200 on `127.0.0.1:8737` and `10.8.0.1:8737`, recorded after the
upgrade.)
