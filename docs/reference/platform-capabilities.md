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
| App paths (home/cache/config/data/runtime) | os-specific (XDG env + fallbacks; IPC temp baseline `/tmp`) | os-specific (`HOME/Library/...`) | os-specific (`APPDATA`/`LOCALAPPDATA`) | deb-x86 | `or_platform::PlatformAdapter::paths` (`AppPaths.runtime_temp_dir`); `media_artifact_config`, `transcription`, `or_web`, `or_ipc` |
| Atomic replace + parent durability | os-specific (`rename` + dir fsync) | os-specific (POSIX) | os-specific (`MoveFileExW` + busy retry) | deb-x86 | `or_core::project_storage` calls `host().replace_file`/`sync_parent`; legacy Windows branch isolated as `awaiting-mac-win-host` |
| Private staging dir (`0700`) | os-specific | os-specific | os-specific (ACL) | deb-x86 | `or_media::export_destination` → `host().create_private_dir`; adapter `posix::create_private_dir` |
| Private file / secret material (`0600`) | os-specific | os-specific (Keychain available via UI) | os-specific (DPAPI available via UI) | deb-x86 | `or_ipc` descriptor/socket → `host().open_private_file`/`restrict_private_file`; adapter `posix` modes |
| Local IPC transport | os-specific (Unix socket, `/tmp/or-ipc-*` via `AppPaths.runtime_temp_dir`) | os-specific (Unix socket; legacy macOS branch `awaiting-mac-win-host`) | os-specific (named pipe) | deb-x86 | `or_ipc`; transport cfg uses `unix`/`windows` families; legacy macOS shortening branch allowlisted |
| FFmpeg helper/libraries | os-specific (`$ORIGIN` rpath, loader env, `/proc/self/maps`) | os-specific (`@rpath`, dylib) | os-specific (DLL beside exe, PATH/LIB) | deb-x86 | adapter `encoder_candidates`, `loader_hints`, `loaded_library_path`; `or_media` consumes values; packaging scripts allowlisted `tool-script-linux` |
| GPU backend | optional-hw (Vulkan/GLES via wgpu probe) | optional-hw (Metal) | optional-hw (DX12) | deb-x86 | `or_render::RenderDevice::compiled_backends` (runtime probe) |
| Hardware encoders | optional-hw (VAAPI/NVENC runtime probe; candidate list from adapter) | optional-hw (VideoToolbox) | optional-hw (Media Foundation/NVENC) | deb-x86 | `or_media::probe_h264_encoders` / `describe_export_capability`; candidates via `host().encoder_candidates`, opens remain runtime probes |
| DRM render node hint | optional-hw (`/dev/dri/renderD*`) | unsupported-by-os | unsupported-by-os | deb-x86 | adapter `hardware_hints`; actual VAAPI opens via FFmpeg probe |
| Font discovery | **decided bundled-only** (system discovery seam exists but is not wired) | **decided bundled-only** | **decided bundled-only** | deb-x86 | `or_render::text::TextRasterizer` loads only bundled Inter/BeVietnamPro for byte-identical layout/metrics across 3 OS; open system fallback only for missing glyphs as a future explicit feature |
| Process spawn / signal cleanup | os-specific (`kill -0`, `pgrep`, `kill -TERM`) | os-specific (POSIX) | os-specific (`tasklist`, `taskkill`) | deb-x86 | `or_tools::process` → `host().process_is_alive`/`terminate_child_processes`/`terminate_process`; adapter `posix` |
| Viewer pixel order | os-specific (RGBA) | os-specific (BGRA) | os-specific (BGRA) | deb-x86 | `or_platform::PixelOrder`; `or_app_bridge::platform::viewer_pixel_order` |
| Web bind/VPN discovery | os-specific (`ip`, VPN interfaces only; never opens LAN bind) | os-specific | os-specific | deb-x86 | `or_web::server::vpn_ipv4_addresses` → adapter `probe::vpn_ipv4_addresses` |
| File picker / menu / shortcuts | os-specific UI plugin | os-specific UI plugin | os-specific UI plugin | deb-x86 | Flutter plugins; host capabilities come from backend, no Dart adapter layer |
| Web capability fallback | required | required | required | deb-x86 | `GET /api/export/capabilities` returns `ExportCapabilityView` (same fields as desktop bridge, incl. `h264_10bit_hardware`/`h265_10bit_hardware`), auth/CORS/bind unchanged; Dart `ExportCapabilityCache` fetches once per session and falls back to `assumed()` **only on request/network failure**, malformed payloads are refused |

## Cross-OS traps (do not hardcode away)

| Trap | Rule |
|---|---|
| Windows locks open destinations | Atomic replace must retry/outlast busy sharing errors; never report as permission error |
| `.orproj` paths | Stored paths use `/` or URLs; never serialize OS separators |
| Windows names | Case-insensitive, reserved `CON/PRN/AUX/NUL/COM1-9/LPT1-9`, illegal `<>:"/\|?*`, trailing dot/space; validate early cross-OS |
| Font metrics | **Decision:** shared renderer is bundled-fonts-only so layout/metrics are identical on 3 OS; system font discovery is reserved for an explicit missing-glyph fallback, never silent |
| GPU row pitch / backend | Metal/Vulkan/DX12 alignment differs; readback pools align per backend, never assume one pitch |
| Secrets | POSIX `0600`; macOS Keychain and Windows DPAPI need adapters, never copy POSIX mode bits as if cross-platform |
| Runtime dirs | macOS Unix socket path has a 104-byte bound; Linux baseline IPC uses `/tmp/or-ipc-*` from `AppPaths.runtime_temp_dir`; do not change paths silently |
| Web capabilities | Browser must ask the backend via `GET /api/export/capabilities`; `kIsWeb` is a UI guard, not a capability probe; only network failure uses `ExportCapability.assumed()` |
| Host-specific hardware | VAAPI/NVENC/Metal/MF/10-bit/max-res are **runtime probes**, never chosen by adapter id |

## Adapter contract (`or_platform`)

| Trait group | Methods | Notes |
|---|---|---|
| Identity | `identity()`, `capabilities()` | static metadata only (`RuntimeIdentity`, `PlatformCapabilities`) |
| Paths | `paths()` | env read at call time; `AppPaths` base dirs + `runtime_temp_dir` (Debian `/tmp` baseline), caller appends app folder |
| Filesystem | `create_private_dir`, `open_private_file`, `write_private_file`, `restrict_private_file`, `replace_file`, `sync_parent`, `replace_failure_is_destination_busy`, `set_executable` | POSIX `0700/0600/0755`; Drop guards stay in owner modules; Windows busy codes isolated legacy until Windows adapter |
| Process | `process_is_alive`, `terminate_process`, `terminate_child_processes`, `kill_process_tree` | same commands as existing POSIX path; Windows adapter maps to tasklist/taskkill/Job Object |
| FFmpeg | `encoder_candidates`, `helper_binary_name`, `dynamic_library_search_paths`, `packaged_library_dir`, `loaded_library_path`, `loader_hints` | Linux lists: VAAPI→NVENC→OpenH264→x264; HEVC/AV1 analog; `LoaderHints` carries search paths/rpath/loaded map path as values |
| Hardware / fonts | `hardware_hints`, `system_font_directories` | hints/probe metadata only; the real capability is opened by `or_media`/`or_render`; font directories not wired (bundled-only decision) |
| Network/programs | `vpn_ipv4_addresses`, `program_search_directories`, `find_program` | VPN-only bind discovery; espeak/ffmpeg program search shared |
| Portable helpers | `portable_file_name_is_safe`, `portable_relative_path` | cross-OS filename/path validation and `/` normalization |

No `dlopen`, no `Box<dyn ...>` on per-frame render/export paths; adapter is a ZST
selected statically at the composition root, installed once via
`or_platform::install_host` (`or_app_bridge::platform::install_active_platform`,
also called from CLI startup / project host / export capability calls). Shared
crates read `or_platform::host()` only at initialization/boundary seams or pass
value hints (`HardwareHints`, `LoaderHints`); runtime capability differences are
probed, not encoded in the adapter type. Portability helpers
`portable_file_name_is_safe`/`portable_relative_path` guard `.orproj` media
paths (Windows-illegal chars, reserved names, trailing dot/space, `..`, `/`
normalization) while preserving valid Linux Unicode/NFD and case spellings.

## Remaining allowlist debt

`scripts/os-boundary-allowlist.txt` records the remaining legacy sites as
per-file maximum counts with one of three labels:

| Label | Meaning | Files (2026-12-26) |
|---|---|---|
| `legitimate-leaf` | Flutter bridge/desktop/Android platform-gating leaves (no Debian hardcode) | 9 |
| `awaiting-mac-win-host` | legacy macOS branches/tests kept untouched (`unverified-on-host`) | 3 |
| `tool-script-linux` | build/CI/packaging/benchmark scripts using Linux loader env | 20 |

Totals after the Debian cleanup: **32 files, 35 `cfg(target_os)` sites, 49
`LD_LIBRARY_PATH` sites** (down from 47 / 153 / 49 at `cd8230ea`; the remaining
`LD_LIBRARY_PATH` sites are scripts / tool harnesses). New `#[cfg(...target_os...)]`,
`LD_LIBRARY_PATH`, production `/tmp/` or `/usr/bin/` literals and Dart
`Process.run('open'|'chmod'|'xdg-open')` outside `or_os_adapter_*` / the
composition root fail `scripts/check_os_boundary.py` (run by
`scripts/check-repo.sh`). Debt may only decrease. Bundled fonts in
`or_render::text` are a deliberate shared-renderer decision, not debt; `or_audio`
device gating uses `cfg(any(unix, windows))` in its own leaf crate.

## Commands

| Check | Command |
|---|---|
| Adapter/contract tests | `scripts/check-crate.sh or_platform` / `scripts/check-crate.sh or_os_adapter_deb_x86` |
| Boundary guard | `python3 scripts/check_os_boundary.py` |
| Repository gate | `bash scripts/check-repo.sh` |
| Cross-target compile (only if toolchain preinstalled) | `rustup target list --installed`; `cargo check --target <triple>`; record `not-installed` rather than installing |
