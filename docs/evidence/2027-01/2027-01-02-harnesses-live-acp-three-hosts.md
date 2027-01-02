# Harness inventory + live ACP connect/chat on Linux, macOS and Windows (Đợt 2)

Last reviewed: 2027-01-02

Purpose: receipt for verifying the OR harness list end-to-end on the three
installed universal builds from `88286cffe498` (the Đợt 1 line,
[os-adapter-layering](../../architecture/os-adapter-layering.md)): every supported
harness detected under the end-user minimal PATH, connect through the real ACP
pipeline, a live prompt (or the provider's own auth/paused refusal), the live
"OR installs the ACP adapter & connects" flow on each OS, and the three `or test`
suites green with the harnesses installed.

## 1. Harness list (from `crates/or_web/src/assistant.rs` `HARNESSES`)

| Kind | Adapter command (args) | Base CLI | ACP installable in OR | OS scope |
|---|---|---|---|---|
| `dsh` | `dsh --profile acp` | `dsh` | no (CLI speaks ACP) | all three |
| `command-code` | `cmd acp` | `cmd` | no | POSIX only (`cmd` is the Windows shell) |
| `claude-code` | `claude-code-acp` | `claude` | `@zed-industries/claude-code-acp` | all three |
| `codex` | `codex-acp` | `codex` | `@agentclientprotocol/codex-acp` | all three |
| `opencode` | `opencode acp` | `opencode` | no | all three |
| `antigravity` | `agy acp` | `agy` | no | all three |
| `pi` | `pi-acp` | `pi` | `pi-acp` | all three |

Installed versions (2027-01-01/02): Linux dsh 0.2.2-rc.5, command-code 1.96.3,
claude 2.1.358 + claude-code-acp 0.16.2, codex CLI 0.162.1 + `@agentclientprotocol/codex-acp`
2.2.2, opencode 1.19.0, agy 1.6.7, pi-acp 0.0.36. macOS dsh 0.2.2-rc.5 (npm
`/opt/homebrew`), command-code, claude 2.1.358 + claude-code-acp 0.16.2, codex
0.180.0 + `@agentclientprotocol/codex-acp` 2.18.0 (OR-managed), opencode 1.19.6,
agy 1.6.7 (`~/.local/bin`), pi + pi-acp 0.0.36. Windows dsh 0.2.2-rc.5, claude
2.1.358 + claude-code-acp 0.16.2, codex + `@agentclientprotocol/codex-acp` 2.18.0
(OR-managed), opencode 1.19.6, agy 1.6.7 (`%LOCALAPPDATA%\agy\bin`), pi + pi-acp
(all in `%APPDATA%\npm` unless noted).

## 2. Matrix — detect / ACP connect / live chat (minimal end-user PATH, isolated OR_DATA_ROOT, real HOME)

| Harness | Linux | macOS | Windows |
|---|---|---|---|
| `dsh` | detect ✓ · connect ✓ (deepseek-harness-acp 0.0.1) · prompt: provider 400 "insufficient credits" — **provider-credits** | detect ✓ · connect ✓ · prompt 405 "Your Organization is currently paused" — **provider-paused** | detect ✓ · connect ✓ · prompt "no API key for provider route deepseek-official" — **auth-required** |
| `command-code` | detect ✓ · connect ✓ (Command Code 1.96.3) · prompt ✓ end_turn | detect ✓ · connect ✗ "Not authenticated. Run `cmd login`" — **auth-required** | skipped on Windows (by design) |
| `claude-code` | detect `missing_adapter` → OR install → connect ✓ 0.16.2 · prompt "Authentication required" — **auth-required** | detect ✓ · connect ✓ 0.16.2 · prompt "Authentication required" — **auth-required** | detect ✓ · connect ✓ 0.16.2 · prompt "Authentication required" — **auth-required** |
| `codex` | detect ✓ 2.2.2 · connect ✓ · prompt ✓ "PONG" + `./tools/or version` → "Opencut Reinforced 0.1.33" | detect `missing_adapter` → OR install (`@agentclientprotocol/codex-acp` 2.18.0) → connect ✓ · prompt ✓ "PONG" + `./tools/or version` ✓ | detect `missing_adapter` → OR install 2.18.0 → ACP initialize ✓ → session/new "Authentication required" — **auth-required** |
| `opencode` | detect ✓ 1.19.0 · connect ✓ · prompt ✓ end_turn + `./tools/or version` ✓ | detect ✓ · connect ✗ "Database is not empty and has no session table" (stale `opencode.db` from a newer schema; clean HOME: connect ✓ + prompt ✓) — **[USER-ENV]** | detect ✓ 1.19.6 · real HOME: same stale `opencode.db` **[USER-ENV]**; clean HOME: connect ✓ · prompt ✓ "PONG" + `tools\or.cmd version` → "Opencut Reinforced 0.1.33" |
| `antigravity` | detect ✓ agy 1.6.7 · connect ✗ "Authentication required" — **auth-required** | detect ✓ · connect ✗ "Authentication required" — **auth-required** | detect ✓ `%LOCALAPPDATA%\agy\bin\agy.exe` · connect ✗ "Authentication required" — **auth-required** |
| `pi` | detect ✓ pi-acp 0.0.36 · connect ✗ "Authentication required: configure an API key or log in" — **auth-required** | detect ✓ pi-acp 0.0.36 · connect ✓ · prompt ✓ end_turn | detect ✓ pi-acp · connect ✗ "Authentication required…" — **auth-required** |

Zero orphan harness processes after disconnect on every host (Linux `ps`,
macOS `ps`, Windows `tasklist`: no `node.exe`/`codex`/`opencode`/`agy` left).

## 3. Live "Install ACP & Connect" evidence (isolated OR_DATA_ROOT first, then real config)

| OS | Start state (status) | Call | Result |
|---|---|---|---|
| Linux | `claude-code` `available=false, missing_adapter=true` (claude 2.1.358 at `~/.local/bin/claude`) | `POST /api/assistant/install-adapter {"harness_kind":"claude-code","connect":true}` | `ok:true, connected:true`; installed `@zed-industries/claude-code-acp` 0.16.2 into `<OR_DATA_ROOT>/assistant/adapters/claude-code` + `adapters/bin/claude-code-acp`; status → `available=true, missing_adapter=false, path=…/adapters/bin/claude-code-acp`; session agent `@zed-industries/claude-code-acp` 0.16.2 |
| macOS | `codex` `available=false, missing_adapter=true` (`cli_path=/opt/homebrew/bin/codex`; the Homebrew `codex-acp` had been uninstalled to reach the state) | same route, `connect:true` | `ok:true, connected:true`; installed `@agentclientprotocol/codex-acp` 2.18.0 into `<OR_DATA_ROOT>/assistant/adapters/codex`; status → `available=true`; agent `@agentclientprotocol/codex-acp` 2.18.0; prompt ✓ "PONG" and `./tools/or version` ✓ with `mode: agent-full-access` selected by OR |
| Windows | `codex` `available=false, missing_adapter=true` (`cli_path=%APPDATA%\npm\codex.cmd`) | same route, `connect:true` | `ok:true`; installed `@agentclientprotocol/codex-acp` 2.18.0 into `<OR_DATA_ROOT>\assistant\adapters\codex` + `adapters\bin\codex-acp.cmd` (`.cmd` wrapper over the `.cmd` launcher); status → `available=true`; OR started the harness and ACP `initialize` answered, `session/new` → "Authentication required" (codex not logged in on win11) |
| Linux (real config) | running `or-web-remote` service on 8737: `claude-code` `missing_adapter=true` | same route on the real service | `ok:true, connected:true`; installed into `~/.local/share/opencut-reinforced/assistant/adapters/claude-code`; status `available=true`; disconnect → 0 harness processes; `/api/health` 200 on 127.0.0.1:8737 and 10.8.0.1:8737 |

## 4. OR bugs found and fixed (commit `88286cffe498`)

1. **macOS `env: node: No such file or directory`** when OR ran the npm child for
   an in-place install under the launcher PATH (`/usr/bin:/bin`): npm is found
   in `/opt/homebrew/bin` but its `#!/usr/bin/env node` resolves through PATH.
   Fixed: the npm child runs with the node/npm folders first on PATH
   (`acp_install.rs`). Test: `npm_runs_with_the_node_folder_on_path_under_a_minimal_launcher_path`.
2. **codex-acp started sandboxed under OR's full-access policy**: codex-acp's
   `mode` default `agent` runs commands through bwrap and the exec tool failed
   (`bwrap: execvp …/codex: No such file or directory`). OR advertises
   `danger-full-access`; fix: connect/new_session select the advertised
   full-access preset (`agent-full-access`) when present. Test:
   `a_harness_that_advertises_a_full_access_mode_is_put_on_it`.
3. **Windows picked the extensionless npm shell script** (`npm`, `codex-acp`,
   `claude`, …) before the runnable `.cmd`/`.exe`: harness discovery returned the
   POSIX script, so `CreateProcess` answered `%1 is not a valid Win32 application`
   (os error 193). Fixed in `or_platform::find_in_directories` (`.exe`, `.cmd`,
   `.bat`, `.com` first, bare name last) and in `acp_install::launcher_in_prefix`
   + a `.cmd` managed launcher (removing a stale bare one). Tests:
   `windows_executable_candidates_prefer_the_runnable_shims_over_the_bare_script`,
   `the_launcher_prefers_the_runnable_windows_shim_over_the_bare_script`.
4. **Windows search dirs**: the Antigravity CLI default `%LOCALAPPDATA%\agy\bin`
   and a per-user Node install `%LOCALAPPDATA%\node` (npm shims call `node`
   through PATH) are now in Rust `harness_directories()`, the winx86 adapter's
   `program_search_directories()` and Dart `harnessSearchDirectories()`. Tests
   updated in `or_os_adapter_winx86/src/probe.rs` and `assistant_settings_test.dart`.
5. **Stale codex adapter package**: the allowlist named `@zed-industries/codex-acp`
   (deprecated, "replaced by @agentclientprotocol/codex-acp", 0.16.0 fails on the
   current codex CLI with "Model metadata for gpt-6-luna not found"). The
   allowlist, the dialog hint and tests now name `@agentclientprotocol/codex-acp`.
6. **Windows FFmpeg prefix was the old minimal build** (no ProRes/HEVC/AV1
   encoders: `or test windows` failed `media.fixtures` prores, `export.mp4_h265`,
   `export.prores`, `export.mp4_av1` with "linked FFmpeg has no ProRes encoder").
   Rebuilt with `scripts/build_windows_gpu_codecs.sh` (oneVPL 2.17.0 static,
   SVT-AV1 4.3.1 static, AMF headers) + `scripts/build_windows_ffmpeg.sh`, then
   rebuilt the Windows bundle and setup.exe. Not an OR code change (host build
   state), recorded here because the suite now passes end to end.

## 5. Final packages (commit `88286cffe498`, `0.1.33+88286cffe498`)

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `Opencut-Reinforced-0.1.33+88286cffe498-linux-x64.deb` | 64,348,168 | `f5d247d30de3cb70cef0917e41e8019acdd0cc10bfe21d22abcfca1d64fec1a4` |
| `Opencut-Reinforced-0.1.33+88286cffe498-x86_64.flatpak` | 68,490,776 | `930160aec9867ee4d9b2e8e60a24cd57b5982d6d585fb1eb4454401a3720b428` |
| `Opencut-Reinforced-0.1.33-arm64.dmg` | 89,166,713 | `aa519f3d03d1608ef6201c1cd994722e048878fad8cfc7ecf437025abf0f13b3` |
| `Opencut-Reinforced-0.1.33-windows-x64-setup.exe` | 55,844,376 | `0f70074d39eae1639e9eb4dfa60f00cd2904cf24fdadec9c18f9ff0e91b71afa` |

Installed on all three hosts from these packages: Linux `dpkg -i` →
`0.1.33+88286cffe498` in `/opt/opencut-reinforced`, one `or_app --headless-web`
via `~/.local/bin/or-web-remote`, `/api/health` 200 on 127.0.0.1:8737 and
10.8.0.1:8737; macOS `/Applications/Opencut Reinforced.app` from the DMG,
`codesign --verify --deep --strict` PASS; Windows per-user silent setup exit 0.

## 6. Final `or test` results (installed builds, all harnesses installed)

| Suite | overall | total | passed | failed | not_applicable | stdout JSON / stderr |
|---|---|---:|---:|---:|---:|---|
| `or test linux` | pass | 43 | 41 | 0 | 2 (Windows-only checks) | clean JSON / empty |
| `or test macos` | pass | 43 | 40 | 0 | 3 (AV1, Windows-only checks) | clean JSON / empty |
| `or test windows` | pass | 45 | 45 | 0 | 0 | clean JSON / empty |

`assistant.missing_adapter` passes on all three with every harness installed:
the sandboxed Assistant searches only `OR_HARNESS_SEARCH_DIRS` (the sandbox's
own `~/.local/bin` and managed adapters `bin/`) and no host file is hidden or
renamed. Real data untouched: Linux `~/OR Projects`, `~/backups`,
`~/.local/share/opencut-reinforced/Models` mtimes unchanged; macOS
`~/Library/Application Support/io.github.huou07.orApp` untouched; Windows
`%LOCALAPPDATA%\io.github.huou07.orApp` untouched (only the harness-specific
`assistant/adapters/` folder was added by the feature).
