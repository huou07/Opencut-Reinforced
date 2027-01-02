# OS adapter layering — shared core vs the platform adapters

Last reviewed: 2027-01-04

Scope: who owns which OS rule, the contract an adapter must satisfy so that
plugging one in gives the full feature set on any machine, and the rules that
stop a fix from being a patch for the developer's own machine. Normative
decision: [ADR 0029](../adr/0029-static-os-adapter-seams.md); seam table and
host evidence: [reference/platform-capabilities.md](../reference/platform-capabilities.md).

## Deliberate stack differences between the three OSes (Do Not Harmonize)

These differences are **correct and intentional**. They exist because each OS
ships its own adapter, its own codec build and its own packager. A change that
makes one target look like another is a regression: it breaks the target it
touched. Read this table before \"fixing\" a difference.

| Area | Linux (`deb`) | macOS (`mac`) | Windows (`windows`) |
|---|---|---|---|
| Adapter crate | `or_os_adapter_deb_x86` (`deb-x86`) | `or_os_adapter_mac_arm` (`mac-arm`) | `or_os_adapter_winx86` (`win-x86`) |
| FFmpeg licence | **GPL-2.0-or-later** (links `libx264`/`libx265`) | **LGPL-2.1-or-later** (no `libx264`, no AV1 SW encoder) | **LGPL-2.1-or-later** (no `libx264`, no `libopenh264`) |
| H.264 encode | `h264_vaapi` → `h264_nvenc` → `libx264` | `h264_videotoolbox` only (no SW H.264 fallback) | `h264_qsv` → `h264_nvenc` → `h264_amf` → `h264_mf` |
| AV1 encode | `libsvtav1` + `av1_vaapi`/`av1_nvenc` | **none** by design (LGPL build; no AV1 encoder) | `libsvtav1` |
| ProRes | SW `prores` | `prores_videotoolbox` (422 profiles) + SW `prores` (4444/4444xq, alpha) | SW `prores` |
| Graphics backend | Vulkan + GLES (Mesa) | Metal (`wgpu`) | DX12 (`wgpu`), DirectML EP + CPU fallback |
| Whisper backend | CPU (`whisper-cli`) | Metal (`GGML_METAL_EMBED_LIBRARY=ON`) | Vulkan (`GGML_BACKEND_DL` + `GGML_CPU_ALL_VARIANTS`, `GGML_NATIVE=OFF`) |
| TTS | `espeak-ng` (bundled); VieNeu/`uv` on PATH | native `say` | Windows TTS / VieNeu |
| IPC / process model | Unix domain socket (`sun_path` < 104 B), `kill -0`/`pgrep -P` | Unix domain socket (`TMPDIR`), `kill` | Named pipe with owner-only DACL, Job-Object child tree kill |
| Build shell for the agent | bash (`command-code` POSIX-only) | zsh/bash (`command-code` POSIX-only) | `cmd.exe`/PowerShell 7 (`pwsh`); `command-code` harness is POSIX-only and has no Windows equivalent |
| Package | `.deb` (+ `.flatpak` self-distributed) | `.dmg` (ad-hoc inside-out codesign, not notarised) | Inno Setup per-user `setup.exe` |
| Verifier | `check_app_bundle.py --platform linux` | `check_app_bundle.py --platform macos` | `check_app_bundle.py --platform windows` |
| CLI path in package | `or` with `$ORIGIN/lib` RUNPATH | `or` (`@loader_path` / system frameworks only) | `or.exe` beside `or_app.exe` |

Rule: **do not harmonize these rows.** If a target's stack looks different from
another's, it is because the OS, the licence or the runtime demands it. To judge
a difference, ask which row above it belongs to, not whether the other two
models do it that way.

## Three layers

| Layer | Crates / paths | Owns | Never contains |
|---|---|---|---|
| **Shared core** | `or_core`, `or_platform` (contract only), `or_runtime`, `or_render`, `or_media`, `or_audio`, `or_motion`, `or_track`, `or_ipc`, `or_web`, `or_ai`, `or_tools`, `or_cli`, `or_app_bridge` (except `platform.rs`), `apps/or_app/lib` (+ `support/host_platform.dart`) | Project format, commands/queries, media pipeline, render spine, IPC protocol, web/assistant service, UI; every rule that is the same on every desktop | `#[cfg(target_os = …)]`, `/tmp`, `/usr/bin`, `LD_LIBRARY_PATH`, OS path literals, interface names, IP ranges, machine names; `check_os_boundary.py` fails on them outside the adapter crates and `or_app_bridge/src/platform.rs` |
| **`or_os_adapter_deb_x86`** | `crates/or_os_adapter_deb_x86` | Linux x86_64 bundle: XDG paths, `opencut-reinforced` data/cache roots, `io.github.huou07.or_app` app-support root, `$ORIGIN` rpath token, VAAPI/NVENC candidates, `/dev/dri` hints, `ip(8)` VPN discovery (`wg*`/`tun*`/`tailscale*`/`zt*`), `$XDG_RUNTIME_DIR`/`/tmp` socket base, `/proc`+`/sys` machine snapshot and pure planner, glibc `malloc_trim`, fonts `/usr/share/fonts` | Anything that differs per distribution or per machine instance |
| **`or_os_adapter_mac_arm`** | `crates/or_os_adapter_mac_arm` | macOS Apple Silicon (`aarch64-apple-darwin`) bundle: one data root `~/Library/Application Support/io.github.huou07.orApp` (+ `OR_DATA_ROOT`), cache `~/Library/Caches/Opencut-Reinforced` (+ `OR_CACHE_ROOT`), legacy `Opencut Reinforced` copy-only migration, `@loader_path` token, VideoToolbox encoder candidates, dyld image lookup, `ifconfig -a` VPN discovery (named VPN interfaces only — never system `utun*`), `TMPDIR` socket base, `sysctl`/`sw_vers` snapshot and pure planner, copy-only legacy migration, APFS case-collision/metadata guards, optional-tool directories incl. Homebrew | Anything per Mac model, RAM size, P/E core count or user name |
| **`or_os_adapter_winx86`** | `crates/or_os_adapter_winx86` | Windows x86_64 bundle: one data + app-support root `%LOCALAPPDATA%\io.github.huou07.orApp` (+ `OR_DATA_ROOT`), cache `%LOCALAPPDATA%\Opencut-Reinforced` (+ `OR_CACHE_ROOT`), copy-only legacy migration (`%LOCALAPPDATA%\Opencut Reinforced`, `%APPDATA%\io.github.huou07\Opencut Reinforced`), `WIN32` owner-only DACL private dirs, `MoveFileExW` atomic replace with ACCESS_DENIED/SHARING_VIOLATION retry, Job-Object child tree kill, named-pipe IPC transport, DXGI/wgpu + `GetLogicalProcessorInformationEx` snapshot and pure planner, QSV/NVENC/AMF/Media Foundation encoder candidates (static oneVPL, no hard-linked vendor DLLs), named VPN adapter discovery, `or.cmd` UTF-8 no-BOM launcher, NTFS case-collision/metadata guards, DirectML probe (`DirectML.dll` + non-software DXGI adapter) behind a CPU fallback | Anything per laptop model, iGPU/dGPU layout, RAM size, user profile path or drive letter |

The composition root is `crates/or_app_bridge/src/platform.rs`: one
`#[cfg(all(target_os, target_arch))]` alias per adapter (`DebX86Adapter`,
`MacArmAdapter`, `WinX86Adapter`) and `install_active_platform()` installs the
host adapter once (`or_platform::install_host`). No `dlopen`, no `Box<dyn>` on
frame paths; `or_platform` stays dependency-free.

## Contract invariants — what an adapter must satisfy

| Seam (in `or_platform::PlatformAdapter` unless noted) | Invariant | Shared-crate consumers |
|---|---|---|
| `identity()` / `capabilities()` | Static facts only; `adapter_id` (`deb-x86`/`mac-arm`/`win-x86`), `packaging` (`deb`/`dmg`/`exe`), `viewer_pixel_order`, `encoder_backends`, `runtime_dir_env`, `ffmpeg_library_rpath_token`, `case_sensitive_fs`, `secret_store`, `font_discovery` | identity reports, Settings "This machine", `or_media` viewer order |
| `paths()` + `app_data_root()` + `app_cache_root()` + `app_support_root()` | One rule per host; `OR_DATA_ROOT`/`OR_CACHE_ROOT` (non-empty, absolute) name the folder itself and override on **every** host (default contract methods; Windows and macOS adapters also honour them, Linux through the default); `app_support_root()` = the folder UI state & assistant workspace use (`macos`/`windows`: bundle-id data root; `linux`: `$XDG_DATA_HOME/io.github.huou07.or_app`), mirrored by Dart `HostPlatform.appSupportDirectory` (and `OR_DATA_ROOT`/`OR_CACHE_ROOT` on every Dart host branch) | `or_web::app_support_root`, `or_core` caches, `or_app_bridge::platform`, Dart `HostPlatform` / `defaultSupportDirectory()` |
| `is_host_metadata_name()` + `find_case_collisions()` | Every host skips the shared host-metadata set (`.DS_Store`, AppleDouble `._*`, `Thumbs.db`, `desktop.ini`, `$RECYCLE.BIN`, `System Volume Information`, …) in folder scans/import and migrations; macOS (APFS) and Windows (NTFS) also report letter-case collision pairs so a folder import refuses the ambiguous pair instead of silently overwriting. Wired into the web `POST /api/media/folder` listing and the Dart desktop folder picker | folder import (distro + web), migration |
| `socket_runtime_base()` + `or_ipc::short_runtime_directory` | Unix socket path always `< 104` bytes (`sun_path`), shortening the per-endpoint dir to `o<8hex>` when the base is long, failing with a clear message when it cannot fit; stale dirs swept at the next start | `or_ipc`, `or_session`, assistant-host IPC |
| `vpn_ipv4_addresses()` + `or_web::resolve_web_bind_addresses` | Only loopback (`127.0.0.0/8`, `::1`) or addresses of **named VPN interfaces on this host** may be bound. Wildcards (`0.0.0.0`, `::`), LAN, public, link-local and any other address are refused — including an explicit `OR_WEB_BIND=<addr>`. VPN discovery lists named interfaces only (`wg*`, `tun*`, `tailscale*`, `zt*`, `ipsec*`; macOS never `utun*` system tunnels); no hardcoded ranges or card names | embedded web surface, Assistant host API, shell API |
| `create_private_dir`, `open_private_file`, `restrict_private_file`, `replace_file`, `sync_parent`, `set_executable` | `0700`/`0600`/`0755`, atomic `rename(2)`, parent fsync; no symlink follow in project staging | project storage, IPC descriptor/socket, export staging |
| `process_is_alive`, `terminate_process`, `terminate_child_processes`, `kill_process_tree` | POSIX `kill -0`/`-TERM`, `pgrep -P`; no orphaned harness after `SIGTERM` | `or_tools`, assistant harness lifecycle |
| `encoder_candidates(family)` | Static candidate list only (e.g. `h264_videotoolbox`/`libx264`; `h264_vaapi`/`libx264`); whether an encoder opens is a runtime probe (`or_media::encoder_probe_table`); GPU limits/backends are probe facts, never adapter names; a hardware lane that fails falls back to the frozen software lane | `or_media` export planning/probe |
| `packaged_library_dir`, `dynamic_library_search_paths`, `loaded_library_path`, `loader_hints` | Bundle-only runtime links (`@loader_path`/`@rpath` or `$ORIGIN`); no builder/tool directory is a **link** dependency (`/opt/homebrew/lib` etc. never). Optional tools are found through `program_search_directories()` | `or_media` library resolution, licence reporting |
| `program_search_directories()` | Directories searched for an **optional tool** (`uv`, `say`, `espeak-ng`, `git`, a harness, a companion): standard OS dirs + per-user installer dirs (`~/.local/bin`, `~/.cargo/bin`; Homebrew on macOS). `or_web::assistant::harness_directories()` adds version managers and harness install roots | `or_tools`, `or_web::tts`, assistant harness discovery |
| `machine_profile` / `machine_encoder_selections` (+ adapter `machine.rs`) | Pure planner over a snapshot of OS facts (`/proc`+`/sys`; `sysctl`/`sw_vers`); no hardcoded model, core split or RAM; thread budgets and encode lanes derived from measured/probed facts; overrides (`OR_RENDER_GPU`, `OR_ENCODE_DEVICE`, `OR_DISABLE_HW_ENCODE`, `OR_PROFILE_DEBUG`) read once | `MachineProfile`, Settings report, export plan |
| `onnx_execution_provider()` | The ONNX Runtime execution provider preference (`Cpu` default; Windows answers `DirectMl` only when the system `DirectML.dll` loads and DXGI enumerates a non-software hardware adapter). `or_media::matting` and `or_audio::beats` build sessions with `[DirectML, CPU]` and fall back to CPU when the accelerator cannot register or a run fails (rebuilding the session once on CPU); every host keeps a working CPU path | `or_media::matting`, `or_audio::beats` |
| `workspace_cli_launcher()` | Per-host `tools/or` (POSIX sh) or `tools/or.cmd` (Windows, UTF-8 no BOM, `chcp 65001`, `%` doubled) written by the assistant connect and the `--headless-web` startup | `or_web::assistant`, Dart `agent_workspace.dart` |
| ACP adapter in-place install (`or_web::acp_install`) | Allowlisted npm packages (codex -> `@agentclientprotocol/codex-acp`, claude-code -> `@zed-industries/claude-code-acp`, pi -> `pi-acp`) installed atomically/idempotently into `<app_data_root>/assistant/adapters/<kind>` with a shared `bin/` launchers folder searched first by `harness_directories()`; no sudo/Admin, honours `OR_DATA_ROOT`; a missing `node`/`npm` or a failed `npm install` returns its code + real stderr tail; the Windows `.cmd` shim goes through the `append_shell_command_line` seam | `or_web::assistant::harnesses`, `POST /api/assistant/install-adapter`, `or assistant install-adapter`, Dart `AssistantSettingsDialog` "Install ACP & Connect" |
| `OR_HARNESS_SEARCH_DIRS` (PATH-like) | Replaces the ambient harness search roots with a clean explicit list so an isolated run (`or test`) searches only its own sandbox dirs; never a test-mode flag — a host that sets it gets exactly those folders | `or_web::assistant::harness_directories`, `or_cli::commands::test` sandbox env |
| `hardware_hints`, `system_font_directories` | Hints only; fonts are bundled-only for byte-identical layout; no DRM on macOS | render fonts, probes |

### Legitimate exceptions (shared core may name an OS only here)

1. `crates/or_os_adapter_*` and `crates/or_app_bridge/src/platform.rs`
   (composition root) — exempt in `scripts/check_os_boundary.py`.
2. Leaves recorded in `scripts/os-boundary-allowlist.txt` with a label
   (`legitimate-leaf`: Flutter bridge desktop/Android leaves such as the
   metal/impeller gating, `or_audio` device gating; `awaiting-mac-win-host`:
   legacy untested branches; `tool-script-linux`: benchmark/packaging scripts).
   The allowlist counts may only shrink; new `#[cfg(target_os)]`,
   `LD_LIBRARY_PATH`, production `/tmp` or `/usr/bin` literals are refused.
3. Dart `HostPlatform` (`apps/or_app/lib/support/host_platform.dart`) is the one
   Dart platform seam: UI code asks it for paths, suffixes, openers, program
   search; the Rust adapter is the authority the seam must agree with.
4. The bundle sanitiser (`scripts/sanitize_bundle_paths.py`) strips only a
   **builder home** (`/Users/<name>`, `/home/<name>`) from strings; load
   commands are bounded by `otool -L/-l`; optional-tool directory constants
   (`/opt/homebrew/bin`, `/usr/local/bin`, `Library/Caches`) are shipping code
   and must survive (a check in `package_local_macos_app.sh` asserts it).

## No machine-specific hacks

A fix must hold on **any** end-user machine — any Linux x86_64 (Debian 13+ /
Ubuntu 24.04+) or any Apple Silicon Mac (M1–M5, any RAM, P/E core count,
username, install folder, network interfaces, tool install path) — not on the
developer machine in front of you.

Forbidden (a review or test must refuse them):

- a username, home path, checkout path, or tool cache path of the developer
  (`/Users/<name>`, `/home/<name>`, `/opt/homebrew` *as a link dependency*,
  a specific `~/or-wt-*` / `~/or-build-*` path);
- a specific IP address or range (`10.8.0.x`, `192.168.x.x`) or interface name
  (`en0`, `utun4`, `wg0`) as a rule — classify by the OS's own interface/IP
  facts (loopback, named VPN interface, link-local, unspecified);
- a specific machine model, core split or RAM (`M5`, 4P+6E, 16 GB) as a decision
  — probe `sysctl`/`/proc` or the runtime encoder/wgpu probe;
- assuming a tool is installed (Homebrew, CLT, `git`, `python3`, `node`,
  `say`, a harness) — discover through the OS/user conventions and report the
  real gap with the reason (e.g. "`codex` CLI is installed but `codex-acp` is
  missing"), never a silent fallback for one tool on one machine;
- a per-OS `#[cfg]` in a shared crate — put it in the adapter crate and add the
  matching seam to `or_platform` (or, if a test needs target selection, a helper
  in the adapter crate: `install_host_on_macos()`);
- a test that depends on the developer's real HOME, real network or real tool
  install: use `OR_DATA_ROOT`/`OR_CACHE_ROOT` under `/tmp`, a fake `HOME`, and
  `PATH=/usr/bin:/bin:/usr/sbin:/sbin` (Finder's environment) on macOS.

### Clean-machine test recipe (runtime, macOS)

```sh
# The package comes from `or build mac` (see "One build command per target").
T=$(mktemp -d /tmp/or-test.XXXXXX)
# install the package `or build mac` produced
dmg_path=dist/Opencut-Reinforced-<v>-arm64.dmg
helper_mount() { hdiutil attach -nobrowse -readonly -mountpoint "$T/mnt" "$1"; }
helper_mount "$dmg_path"
ditto "$T/mnt/Opencut Reinforced.app" "$T/app/Opencut Reinforced.app"
env -i HOME="$T/home" PATH=/usr/bin:/bin:/usr/sbin:/sbin \
    OR_DATA_ROOT="$T/data" OR_CACHE_ROOT="$T/cache" OR_WEB_PORT=18790 \
    "$T/app/Opencut Reinforced.app/Contents/MacOS/or_app" --headless-web
lsof -nP -iTCP -sTCP:LISTEN -a -p $!   # must show only 127.0.0.1
```

On Linux the same recipe uses `OR_DATA_ROOT`/`OR_CACHE_ROOT` in `/tmp` and the
`.deb` shell with a minimal `PATH`. Migration tests use a **fake** `HOME` under
`/tmp` and never touch the real data root.

## Four-label diagnosis workflow

Every bug is labelled before any edit, so an architecture fault in the shared
core is not patched in an adapter (or vice versa):

| Label | Meaning | Evidence to collect | Where the fix lands |
|---|---|---|---|
| `[SHARED]` | Shared-core rule (paths contract override, bind policy, agent workspace install, harness status, IPC socket rule, project format) | Repro with a fake HOME/PATH on the current binary; existing shared tests | Shared crate / Dart `HostPlatform`, with a test that passes under **both** adapters' rules (or on both hosts: Linux + `ssh mac`) |
| `[ADAPTER:mac-arm]` / `[ADAPTER:deb-x86]` / `[ADAPTER:win-x86]` | Arch/OS bundle difference (VPN interface classification, encoder candidates, migration, TMPDIR socket base, `sysctl`/`/proc`/DXGI planner, WIN32 DACL/Job Object) | `otool`/`lsof`/`ifconfig`/`dumpbin`/adapter unit test with synthetic snapshots | `crates/or_os_adapter_*` (+ its tests); never a `#[cfg]` in a shared crate |
| `[PACKAGING]` | Bundle layout, rpath, ad-hoc signing, sanitiser, whisper/FFmpeg staging, manifest | Mounted `.app`/`.deb`: `codesign`, `otool -L/-l`, `check_app_bundle.py`, `strings` of code constants | `scripts/build_*`, `package_*`, `sanitize_bundle_paths.py`, `stage_*`; add an assert to the package verifier so a rewrite cannot recur |
| `[USER-ENV]` | End-user machine state: missing tool, missing adapter, corrupt third-party state, provider account, network | Reproduce the tool standalone outside OR (`pi-acp`, `opencode acp`, `dsh`), read the harness stderr the API carries | Report in UI/API with the real reason; add discovery only through documented OS/user conventions, never a hack for one machine |

Rules:

- A `[SHARED]` fix must ship a test that would pass on a clean Linux host and a
  clean Mac (`or_web` tests run on Linux; the same test runs on `ssh mac`); a
  change to a `PlatformAdapter` seam needs the matching `deb-x86` and
  `mac-arm` adapter tests (e.g. `vpn_ipv4_addresses_in` fixture, migration merge,
  `program_search_directories` include `~/.local/bin`).
- A `[PACKAGING]` fix must add the check that would have caught it (e.g. the
  `or_app_bridge` string-constant assertion after the sanitiser incident).
- A `[USER-ENV]` issue is never "fixed" by changing the core default for one
  tool; the core reports the gap (e.g. `missing_adapter` with the installer
  hint).
- Before closing an incident, rerun: `scripts/check-repo.sh` (OS boundary +
  allowlist may not grow), `cargo check --locked --workspace --all-targets`,
  `scripts/check-crate.sh` for the touched crates, `flutter analyze` /
  `flutter test`, and on a Mac `ssh mac` with the isolated recipe above.
- **No workaround in `[SHARED]` for a one-OS failure.** A fix for a
  `[ADAPTER:*]`, `[PACKAGING]` or `[USER-ENV]` incident must not add a branch,
  literal or default to a shared crate that changes another OS's behaviour. If a
  shared change is genuinely needed, it is labelled `[SHARED]` and proven on a
  second host (`or test <other-os>`, `ssh mac` / `ssh win11`) before it lands.

## One build command per target (and `or test` stays in step)

Packaging is **not** a hand-assembled sequence of `cargo`/`flutter`/`ffmpeg`/
packager commands. Each target has one profile in `or build` (`crates/or_cli/src/
commands/build.rs`), and the profile is the single source of truth for the
adapter, the codec matrix, the verifier and the packager:

```
or build deb      # Linux x86_64  → .deb (+ .flatpak)
or build mac      # macOS arm64   → .dmg
or build windows  # Windows x64   → setup.exe
```

- `--plan` / `--plan --json` prints the profile and stages without building.
- `--dry-run` runs the fail-fast preflight (mandatory tools + the encoders and
decoders the profile names). A thin FFmpeg prefix (the 2026-12 minimal Windows
build) or a missing tool stops with a clear error rather than writing a
featureless package.
- `--json` prints exactly one JSON document on stdout with `target`,
`adapter_id`, `commit`, `status`, `duration_ms`, `stages[]`,
`artifacts[{path, size_bytes, sha256}]` and `error`.
- `--ssh <host>` runs the same verb on the target machine (no hardcoded machine
name; the checkout is discovered from the host's own layout or `OR_REMOTE_ROOT`).
- `scripts/or_build_and_test.py <deb|mac|windows>` chains `or build` → stage the
fresh package → `or test <linux|macos|windows>` in one cross-OS Python 3 script
(the same file on bash, zsh and cmd.exe). `--install` installs the package over
the real machine only after the test passed; the user's canonical data is never
touched by the staging step.

**Rule: never hand-glue FFmpeg/Flutter/packager steps when packaging.** Run
`or build <target>` or `scripts/or_build_and_test.py <target>`. If a packaging
step is wrong, fix the profile or the per-OS script it drives — not the agent's
shell history.

**Rule: every feature or fixed defect updates `or test`.** A new capability or a
fixed bug adds or extends the matching check in `crates/or_cli/src/commands/
test.rs` in the same change, with real evidence (no `if test_mode` branch, no
skipped check; a host limitation is a labelled `not_applicable` with its reason).
`or test` is the truth of what the shipped app can do; keeping it 100 % in step
with the product is part of every change, not a later task.

## Gotchas

- `or_platform::host()` is the portable fallback until
  `install_active_platform()` runs; a test binary that probes encoders must
  first install the target adapter (`or_os_adapter_mac_arm::install_host_on_macos()`
  then the deb adapter) or it probes the fallback's software-only list.
- `OR_DATA_ROOT`/`OR_CACHE_ROOT` name the folder itself (no app-name suffix
  appended); the Dart `defaultSupportDirectory()` and Rust `app_support_root()`
  honour them on every host; `HostPlatform.appDataDirectory` on Linux remains
  the speech-runtime/models root (`opencut-reinforced`) for compatibility.
- A sanitiser that rewrites a string in a Mach-O binary rewrites a **code
  constant** too if the name matches; only builder homes are rewritten.
- The `or` CLI is read-only for data: migration and workspace install run from
  the application startup (`main.dart` → `runStartupMigration`,
  `_ensureAgentWorkspace`), never from `or version`/`or health`/`or --help`.
