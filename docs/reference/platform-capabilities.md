# Platform Capabilities

Last reviewed: 2026-12-26

Purpose: the OS adapter contract, what is verified on the Debian x86_64 host, and
what remains explicitly unverified. Normative decision:
[ADR 0029](../adr/0029-static-os-adapter-seams.md).
Adapter crates: `crates/or_platform` (contract), `crates/or_os_adapter_deb_x86`
(first implementation), composition root `crates/or_app_bridge/src/platform.rs`.

## Verification status

| Host id | Status | Meaning |
|---|---|---|
| `deb-x86` | **verified-on-host** | Debian x86_64, local `main`; tests/gates run here |
| `macos` | **unverified-on-host** | No macOS host in this session; do not claim as tested |
| `windows` | **unverified-on-host** | No Windows host in this session; do not claim as tested |

## Seam matrix

Values: `required` (shared contract), `optional-hw` (runtime probe, never
hardcoded to host name), `os-specific` (adapter implements), `unsupported-by-os`.

| Capability / seam | `deb-x86` | `macos` | `windows` | Verified on host | Owner / entrypoint |
|---|---|---|---|---|---|
| Runtime identity + arch | os-specific (`deb-x86`, Linux/x86_64) | os-specific (placeholder) | os-specific (placeholder) | deb-x86 | `or_os_adapter_deb_x86::identity`, `or_app_bridge::platform` |
| App paths (home/cache/config/data/runtime) | os-specific (XDG env + fallbacks; runtime `/tmp` baseline) | os-specific (`HOME/Library/...`) | os-specific (`APPDATA`/`LOCALAPPDATA`) | deb-x86 | `or_platform::PlatformAdapter::paths`; `media_artifact_config`, `transcription` |
| Atomic replace + parent durability | os-specific (`rename` + dir fsync) | os-specific (POSIX) | os-specific (`MoveFileExW` + busy retry) | deb-x86 | `or_core::project_storage` (allowlisted legacy), adapter `replace_file`/`sync_parent` |
| Private staging dir (`0700`) | os-specific | os-specific | os-specific (ACL) | deb-x86 | `or_media::export_destination` (allowlisted legacy), adapter `create_private_dir` |
| Private file / secret material (`0600`) | os-specific | os-specific (Keychain available via UI) | os-specific (DPAPI available via UI) | deb-x86 | `or_ipc` descriptor + workspace marker (allowlisted), adapter `create_private_file`/`write_private_file` |
| Local IPC transport | os-specific (Unix socket) | os-specific (Unix socket) | os-specific (named pipe) | deb-x86 | `or_ipc` (allowlisted legacy) |
| FFmpeg helper/libraries | os-specific (`$ORIGIN` rpath, `LD_LIBRARY_PATH` dev, `/proc/self/maps`) | os-specific (`@rpath`, dylib) | os-specific (DLL beside exe, PATH/LIB) | deb-x86 | `or_platform` locator methods; `or_cli/build.rs`, packaging scripts (allowlisted) |
| GPU backend | optional-hw (Vulkan/GLES via wgpu probe) | optional-hw (Metal) | optional-hw (DX12) | deb-x86 | `or_render::RenderDevice::compiled_backends` (runtime probe) |
| Hardware encoders | optional-hw (VAAPI/NVENC probe) | optional-hw (VideoToolbox) | optional-hw (Media Foundation/NVENC) | deb-x86 | `or_media::probe_h264_encoders`; candidate lists in adapter contract (allowlisted legacy) |
| DRM render node hint | optional-hw (`/dev/dri/renderD*`) | unsupported-by-os | unsupported-by-os | deb-x86 | adapter `hardware_hints`; actual VAAPI opens via FFmpeg probe |
| Font discovery | os-specific dirs (renderer currently bundled-only) | os-specific dirs | os-specific dirs | deb-x86 | adapter `system_font_directories`; `or_render::text::TextRasterizer` stays bundled for deterministic parity |
| Process spawn / signal cleanup | os-specific (`kill -0`, `pgrep`, `kill -TERM`) | os-specific (POSIX) | os-specific (`tasklist`, `taskkill`) | deb-x86 | adapter process methods; `or_tools::process` (allowlisted legacy) |
| Viewer pixel order | os-specific (RGBA) | os-specific (BGRA) | os-specific (BGRA) | deb-x86 | `or_platform::PixelOrder`; `or_app_bridge::platform::viewer_pixel_order` |
| Web bind/VPN discovery | os-specific (`ip`) | os-specific | os-specific | deb-x86 | `or_web::server` (allowlisted legacy) |
| File picker / menu / shortcuts | os-specific UI plugin | os-specific UI plugin | os-specific UI plugin | deb-x86 | Flutter plugins; host capabilities come from backend, no Dart adapter layer |
| Web capability fallback | required | required | required | deb-x86 | Rust backend answers (`or_web`, bridge); `kIsWeb` only hides unsupported host routes |

## Cross-OS traps (do not hardcode away)

| Trap | Rule |
|---|---|
| Windows locks open destinations | Atomic replace must retry/outlast busy sharing errors; never report as permission error |
| `.orproj` paths | Stored paths use `/` or URLs; never serialize OS separators |
| Windows names | Case-insensitive, reserved `CON/PRN/AUX/NUL/COM1-9/LPT1-9`, illegal `<>:"/\|?*`, trailing dot/space; validate early cross-OS |
| Font metrics | Preview/export parity requires bundled fonts; system font discovery is a future adapter seam, never silent fallback |
| GPU row pitch / backend | Metal/Vulkan/DX12 alignment differs; readback pools align per backend, never assume one pitch |
| Secrets | POSIX `0600`; macOS Keychain and Windows DPAPI need adapters, never copy POSIX mode bits as if cross-platform |
| Runtime dirs | macOS Unix socket path has a 104-byte bound; Linux baseline IPC uses `/tmp/or-ipc-*`; do not change paths silently |
| Web capabilities | Browser must ask the backend; `kIsWeb` is a UI guard, not a capability probe |
| Host-specific hardware | VAAPI/NVENC/Metal/MF/10-bit/max-res are **runtime probes**, never chosen by adapter id |

## Adapter contract (`or_platform`)

| Trait group | Methods | Notes |
|---|---|---|
| Identity | `identity()`, `capabilities()` | static metadata only (`RuntimeIdentity`, `PlatformCapabilities`) |
| Paths | `paths()` | env read at call time; `AppPaths` base dirs, caller appends app folder |
| Filesystem | `create_private_dir`, `create_private_file`, `write_private_file`, `replace_file`, `sync_parent`, `set_executable` | POSIX `0700/0600/0755`; Drop guards stay in owner modules |
| Process | `process_is_alive`, `terminate_process`, `kill_process_tree` | same commands as existing POSIX path; Windows adapter maps to tasklist/taskkill |
| FFmpeg | `encoder_candidates`, `helper_binary_name`, `dynamic_library_search_paths`, `packaged_library_dir`, `loaded_library_path` | Linux lists: VAAPI→NVENC→OpenH264→x264; HEVC/AV1 analog |
| Hardware / fonts | `hardware_hints`, `system_font_directories` | hints only; the real capability is opened by `or_media`/`or_render` |
| Portable helpers | `portable_file_name_is_safe`, `portable_relative_path` | cross-OS filename/path validation and `/` normalization |

No `dlopen`, no `Box<dyn ...>` on per-frame render/export paths; adapter is a ZST
selected statically at the composition root. Runtime capability differences are
probed, not encoded in the adapter type.

## Remaining allowlist debt

`scripts/os-boundary-allowlist.txt` records existing OS-conditional sites not yet
moved (per-file max counts). New `#[cfg(...target_os...)]` or `LD_LIBRARY_PATH`
sites outside `or_os_adapter_*` / the composition root fail
`scripts/check_os_boundary.py` (run by `scripts/check-repo.sh`). Debt may only
decrease; update the allowlist downward when a site moves.

## Commands

| Check | Command |
|---|---|
| Adapter/contract tests | `scripts/check-crate.sh or_platform` / `scripts/check-crate.sh or_os_adapter_deb_x86` |
| Boundary guard | `python3 scripts/check_os_boundary.py` |
| Repository gate | `bash scripts/check-repo.sh` |
| Cross-target compile (only if toolchain preinstalled) | `rustup target list --installed`; `cargo check --target <triple>`; record `not-installed` rather than installing |
