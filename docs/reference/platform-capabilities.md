# Platform Capabilities

Last reviewed: 2027-01-01

Purpose: the OS adapter contract, what is verified on the Debian x86_64 host, and
what remains explicitly unverified. Normative decision:
[ADR 0029](../adr/0029-static-os-adapter-seams.md).
Adapter crates: `crates/or_platform` (contract), `crates/or_os_adapter_deb_x86`
(Linux x86_64), `crates/or_os_adapter_mac_arm` (macOS Apple Silicon),
`crates/or_os_adapter_winx86` (Windows x86_64),
composition root `crates/or_app_bridge/src/platform.rs`. Ownership, invariants
and the no-machine-specific-hacks / four-label rules live in
[architecture/os-adapter-layering.md](../architecture/os-adapter-layering.md).

## Verification status

| Host id | Status | Meaning |
|---|---|---|
| `deb-x86` | **verified-on-host** | Debian x86_64, local `main`; tests/gates run here |
| `mac-arm` | **verified-on-host (CLI + package) / manual UX left** | Apple Silicon (MacBook Air M5, macOS 27.2.1) via `ssh mac`: adapter tests (incl. migration merge, VPN filter, optional-tool dirs), `or_ipc` (`<104`-byte socket under a long `TMPDIR`), `or_web` (bind policy, harness adapter note, `say` 48 kHz WAV, `uv` lookup, ACP round trip under Finder PATH), `or_app_bridge --test web_surface` 14/14 with the rebuilt FFmpeg (tiff/exr decoders), `.dmg` clean-CLI audit (quarantine, ad-hoc inside-out `codesign`, Mach-O scan arm64/minos 13/bundle paths, runtime constants survive sanitiser, `check_app_bundle`), headless web API + `lsof` loopback-only + `OR_WEB_BIND` refusal, `agent-workspace` installed in host-backed and `--headless-web` modes + `tools/or` back-call over IPC, Whisper Metal (`MTL0 (Apple M5)`), AI model `u2netp` atomic install, VideoToolbox H.264/HEVC 10-bit/ProRes HQ + VP9/FFV1, cross-OS `.orproj` v21/v22; export 600 f: MP4 254/256, HEVC 10-bit 232, ProRes 312, WebM 97, FFV1 202 fps. Manual only: Gatekeeper first-open from a browser download, TCC Microphone re-consent, Retina colour/Bluetooth device switch; provider-account state of `dsh` (405) and the user's opencode DB are outside OR |
| `windows` | **verified-on-host (Step 1–3, builder host)** | Windows 11 26xxx x64 (Intel iGPU, SSH session 0) via `ssh win11`: `or_os_adapter_winx86` crate, `or_platform`, `or_core`, `or_ipc`, `or_media` all suites, `or_web --lib`, `or_app_bridge --test web_surface` 14/14 incl. tiff/exr; LGPL FFmpeg with QSV (static oneVPL)/NVENC/AMF headers/SVT-AV1/MF/D3D11VA; Whisper Vulkan CLI + CPU fallback; per-user Inno Setup `.exe` silent install into a separate folder, clean-env headless (loopback only, workspace, SAPI TTS 200, bind refusal), uninstall. **DirectML EP** wired into `or_media::matting` and `or_audio::beats` behind a guarded probe (`DirectML.dll` in System32 + non-software DXGI adapter) with CPU fallback when the accelerator cannot register or a run fails; CPU-fallback test passes on a host with no DirectML device. Hardware NVENC/AMF graceful-fail only (no such GPU); GUI/interactive desktop checks and the real `0.1.29` upgrade remain for Step 3 |

### Verified local release 2026-12-31

Both packages were rebuilt from the same commit and smoke-tested on a clean
environment: Linux `.deb` `0.1.33+<short>` (installed over
`0.1.33+490caa37ba5b`, `/opt/opencut-reinforced` backed up first) and macOS
`.dmg` arm64; the build commit is `COMMIT.txt` and the hashes are
`SHA256SUMS*.txt` beside the packages. Receipt:
[evidence/2026-12/31/clean-machine-release-parity.md](../evidence/2026-12-31/clean-machine-release-parity.md).
macOS FFmpeg prefix now carries the `tiff`/`exr` decoders (`web_surface`
`a_tiff_and_an_exr_upload_become_library_media` passes on both hosts);
`agent-workspace` is installed at startup in host-backed and `--headless-web`
modes; `OR_WEB_BIND` LAN/wildcard is refused on both; `or_app_bridge --test
web_surface` is isolated from real data; `or_core --test temp_paths` passes
with no whitelist addition.

### MachineProfile verification matrix (2026-12-26)

`MachineProfile` is built once at startup (`or_platform::machine_profile_or_init`), frozen for the process, and read by media/render/export plus the Settings **This machine** card (desktop FFI `machine_profile()`, Web `GET /api/machine/profile`, Dart `MachineProfileCache` one fetch per session). Pure planner: `crates/or_os_adapter_deb_x86/src/machine.rs`; live snapshots: same crate `probe::machine_snapshots`.

| Hardware/OS configuration | Status | Evidence |
|---|---|---|
| Intel i5-13500T + UHD 770 + Debian + X11 | **verified-on-host** | unit fixture + live Web Settings card; H.264 8-bit `h264_vaapi`, H.264 10-bit `libx264` fallback, HEVC 10-bit `hevc_vaapi` |
| AMD Ryzen + AMD Radeon (`amdgpu`/VAAPI) | **mock-tested / unverified-on-real-hw** | planner + encoder probe table fixtures only |
| Intel/AMD + NVIDIA dGPU (`nvenc`, Vulkan) | **mock-tested / unverified-on-real-hw** | planner fixture only |
| Multi-GPU (Intel iGPU + NVIDIA dGPU; AMD iGPU + dGPU) | **mock-tested / unverified-on-real-hw** | per-codec/node planner fixtures (dGPU render preference, iGPU 10-bit fallback) |
| No GPU / headless / no `/dev/dri` R/W | **mock-tested / unverified-on-real-hw** | llvmpipe + software encoder lanes + warning fixture |
| Wayland + KDE/Qt, X11 + GNOME/GTK | **mock-tested / unverified-on-real-hw** | session/DE/portal/toolkit snapshot fixtures |
| Flatpak sandbox (`/.flatpak-info`, no DRI, read-only `/app`) | **mock-tested / unverified-on-real-hw** | sandbox warning fixture; real Flatpak runtime remains blocked on this lab |
| Env overrides (`OR_RENDER_GPU`, `OR_ENCODE_DEVICE`, `OR_DISABLE_HW_ENCODE=1`, `OR_PROFILE_DEBUG=1`) | **mock-tested / unverified-on-real-hw** | pin/disable/missing-node warning fixtures; render override wired in `RenderDevice::new_with_backends` |

## Seam matrix

Values: `required` (shared contract), `optional-hw` (runtime probe, never
hardcoded to host name), `os-specific` (adapter implements), `unsupported-by-os`.

| Capability / seam | `deb-x86` | `macos` | `windows` | Verified on host | Owner / entrypoint |
|---|---|---|---|---|---|
| Runtime identity + arch | os-specific (`deb-x86`, Linux/x86_64, `deb`) | os-specific (`mac-arm`, macOS/aarch64, `dmg`) | os-specific (`win-x86`, Windows/x86_64, `exe`) | deb-x86, mac-arm, win-x86 | `or_os_adapter_deb_x86::identity`, `or_os_adapter_mac_arm::identity`, `or_os_adapter_winx86::identity`, `or_app_bridge::platform` |
| App paths (home/cache/config/data/runtime) | os-specific (XDG env + fallbacks; IPC temp baseline `/tmp`) | os-specific: one root `~/Library/Application Support/io.github.huou07.orApp`, cache `~/Library/Caches/Opencut-Reinforced`, `TMPDIR` runtime, `OR_DATA_ROOT`/`OR_CACHE_ROOT` overrides, legacy `Opencut Reinforced/*` copy-only migration, no XDG | os-specific: one root `%LOCALAPPDATA%\io.github.huou07.orApp` (data + app-support), cache `%LOCALAPPDATA%\Opencut-Reinforced`, `%TEMP%` runtime, `OR_DATA_ROOT`/`OR_CACHE_ROOT` overrides, copy-only legacy migration (`Opencut Reinforced/*`, Roaming vendor tree), ignores XDG | deb-x86, mac-arm, win-x86 | `or_platform::PlatformAdapter::paths` / `app_data_root` / `app_cache_root` / `socket_runtime_base`; `or_os_adapter_mac_arm::migrate`; `or_os_adapter_winx86::migrate`; `or_ipc` short runtime dir; Dart `HostPlatform` mirrors every host (incl. `OR_DATA_ROOT`/`OR_CACHE_ROOT`) |
| Atomic replace + parent durability | os-specific (`rename` + dir fsync) | os-specific (POSIX) | os-specific (`MoveFileExW` + busy retry on ERROR_ACCESS_DENIED/SHARING_VIOLATION) | deb-x86, win-x86 | `or_core::project_storage` calls `host().replace_file`/`sync_parent`; legacy Windows branch isolated as `awaiting-mac-win-host` |
| Private staging dir (`0700`) | os-specific | os-specific | os-specific (owner-only SDDL DACL) | deb-x86, win-x86 | `or_media::export_destination` → `host().create_private_dir`; adapter `posix::create_private_dir` |
| Private file / secret material (`0600`) | os-specific | os-specific (Keychain available via UI) | os-specific (DPAPI available via UI) | deb-x86 | `or_ipc` descriptor/socket → `host().open_private_file`/`restrict_private_file`; adapter `posix` modes |
| Local IPC transport | os-specific (Unix socket, `/tmp/or-ipc-*` via `AppPaths.runtime_temp_dir`) | os-specific (Unix socket; legacy macOS branch `awaiting-mac-win-host`) | os-specific (named pipe, owner-only DACL) | deb-x86, win-x86 | `or_ipc`; transport cfg uses `unix`/`windows` families; legacy macOS shortening branch allowlisted |
| FFmpeg helper/libraries | os-specific (`$ORIGIN` rpath, loader env, `/proc/self/maps`) | os-specific (`@rpath`, dylib) | os-specific (DLL beside exe, PATH/LIB) | deb-x86 | adapter `encoder_candidates`, `loader_hints`, `loaded_library_path`; `or_media` consumes values; packaging scripts allowlisted `tool-script-linux` |
| GPU backend | optional-hw (Vulkan/GLES via wgpu probe) | optional-hw (Metal) | optional-hw (DX12) | deb-x86 | `or_render::RenderDevice::compiled_backends` (runtime probe) |
| Hardware encoders | optional-hw (VAAPI/NVENC runtime probe; candidate list from adapter) | optional-hw (VideoToolbox) | optional-hw (QSV/NVENC/AMF/Media Foundation; static oneVPL, no hard-linked vendor DLLs; runtime probe) | deb-x86, mac-arm, win-x86 | `or_media::probe_h264_encoders` / `describe_export_capability`; candidates via `host().encoder_candidates`, opens remain runtime probes |
| DRM render node hint | optional-hw (`/dev/dri/renderD*`) | unsupported-by-os | unsupported-by-os | deb-x86 | adapter `hardware_hints`; actual VAAPI opens via FFmpeg probe |
| Machine profile (detect-once) | os-specific snapshots + pure planner | os-specific `sysctl`/`sw_vers` snapshot + pure planner | os-specific DXGI/wgpu + `GetLogicalProcessorInformationEx` snapshot + pure planner | deb-x86, mac-arm, win-x86 | `or_platform::MachineProfile`; adapter `machine::plan_machine_profile` / `probe::machine_snapshots`; `or_app_bridge::platform::ensure_machine_profile`; FFI `machine_profile()` + Web `GET /api/machine/profile` |
| Hardware encoder open probe | one frozen `EncoderProbeTable` per process | one-time probe | one-time probe | deb-x86 | `or_media::encoder_probe_table` / `describe_export_capability`; `MachineProfile.encoders` per codec/bit-depth; runtime failure falls back to the frozen software lane with one `OR_ENCODE_FALLBACK` line |
| Font discovery | **decided bundled-only** (system discovery seam exists but is not wired) | **decided bundled-only** | **decided bundled-only** | deb-x86 | `or_render::text::TextRasterizer` loads only bundled Inter/BeVietnamPro for byte-identical layout/metrics across 3 OS; open system fallback only for missing glyphs as a future explicit feature |
| Process spawn / signal cleanup | os-specific (`kill -0`, `pgrep`, `kill -TERM`) | os-specific (POSIX) | os-specific (`tasklist`, `taskkill`) | deb-x86 | `or_tools::process` → `host().process_is_alive`/`terminate_child_processes`/`terminate_process`; adapter `posix` |
| Viewer pixel order | os-specific (RGBA) | os-specific (BGRA) | os-specific (BGRA) | deb-x86 | `or_platform::PixelOrder`; `or_app_bridge::platform::viewer_pixel_order` |
| Web bind/VPN discovery | os-specific (`ip`, named VPN interfaces only; never opens LAN bind) | os-specific (`ifconfig`, named VPN only, never `utun*`) | os-specific (named VPN adapters only; never LAN/software tunnels) | deb-x86, mac-arm, win-x86 | `or_web::server::vpn_ipv4_addresses` → adapter `probe::vpn_ipv4_addresses` |
| File picker / menu / shortcuts | os-specific UI plugin | os-specific UI plugin | os-specific UI plugin | deb-x86 | Flutter plugins; host capabilities come from backend, no Dart adapter layer |
| Host metadata + case-collision guard | os-specific (`is_host_metadata_name` shared set; case-sensitive so no collision pairs) | os-specific (shared set + APFS collision pairs) | os-specific (shared set + NTFS collision pairs) | deb-x86, mac-arm, win-x86 | folder import (desktop picker + web `POST /api/media/folder`), migration |
| ONNX execution provider (`onnx_execution_provider`) | `Cpu` (default) | `Cpu` (default) | `DirectMl` when the probe finds `DirectML.dll` + a non-software DXGI adapter; `Cpu` otherwise; every session falls back to CPU on register/run failure | deb-x86, win-x86 (CPU-fallback path) | `or_media::matting`, `or_audio::beats`, `or_os_adapter_winx86::win32::directml_ready` |
| Web capability fallback | required | required | required | deb-x86 | `GET /api/export/capabilities` returns `ExportCapabilityView` (same fields as desktop bridge, incl. `h264_10bit_hardware`/`h265_10bit_hardware`), auth/CORS/bind unchanged; Dart `ExportCapabilityCache` fetches once per session and falls back to `assumed()` **only on request/network failure**, malformed payloads are refused |
| Web machine profile | required (`/api/machine/profile`, same JSON as FFI `MachineProfileView`) | same contract when adapter lands | same contract when adapter lands | deb-x86 | `or_web::server` read-only route; `or_app_bridge::api::web_surface::machine_profile`; Dart `MachineProfileCache` caches one result/error per session; `SystemCheckPanel` never touches `dart:io` |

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
| Hardware / fonts | `hardware_hints`, `system_font_directories`, `machine_profile(encoders, wgpu)` | profile parsed from CPU/sysfs/env snapshots and the frozen encoder/wgpu probe tables; overrides read once at startup and invalid values add clean warnings |
| Mutable probe lifecycle | `machine_profile_or_init`, `installed_machine_profile`, `machine_profile_probe_count` | frozen once per process; tests use pure planner inputs / local `OnceLock`, never mutate the global profile |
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

| Label | Meaning | Files (2027-01-01) |
|---|---|---|
| `legitimate-leaf` | Flutter bridge/desktop/Android platform-gating leaves (no Debian hardcode) | 15 |
| `awaiting-mac-win-host` | legacy macOS branches/tests kept untouched (`unverified-on-host`) | 0 |
| `tool-script-linux` | build/CI/packaging/benchmark scripts using Linux loader env | 20 |

Totals after the Windows adapter seams: **35 files, 94 `cfg(target_os)` sites, 49
`LD_LIBRARY_PATH` sites** (the remaining `LD_LIBRARY_PATH` sites are scripts /
tool harnesses; the `awaiting-mac-win-host` label has no rows left). New `#[cfg(...target_os...)]`,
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
