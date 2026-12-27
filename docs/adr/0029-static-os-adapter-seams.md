# ADR 0029 — Static OS adapter seams: `or_platform` + `or_os_adapter_deb_x86`

- Status: Accepted — first adapter (`deb-x86`) implemented; macOS/Windows adapters deferred
- Date: 2026-12-26

## Context

One codebase serves Linux, macOS and Windows, but OS-specific assumptions were
spread across `or_core`, `or_media`, `or_render`, `or_ipc`, `or_web`, `or_tools`
and `or_app_bridge` as `#[cfg(target_os = ...)]`, path/env literals and process
commands. That makes cross-platform claims easy to overstate: a Linux change can
silently alter a macOS/Windows path or leave an unverified branch looking tested.

Hardware/OS facts also differ inside one OS (VAAPI/NVENC availability, GPU backend,
10-bit support, maximum canvas). Those are runtime probe facts and must not be
hardcoded by adapter name.

## Options

1. **Dynamic plugin (`dlopen` / `libloading` / trait object boundary).** Adds a
   runtime-selected ABI, a plugin lifecycle and per-call indirection on paths that
   include render/export frame-adjacent seams. Rejected: no need for shipping a
   single adapter per target, and it trades compile-time checks for runtime risk.
2. **Keep `#[cfg]` inline in every crate.** No new crate, but the boundary stays
   invisible, leaks into new features and cannot be tested with a mock adapter.
3. **Contract crate + static adapter bundle selected at the composition root.**
   `or_platform` owns the trait/types/portable helpers; `or_os_adapter_deb_x86`
   implements the Debian x86_64 host using the existing proven logic; the
   composition root holds one concrete type alias/ZST (`DebX86Adapter`) with no
   dynamic dispatch. Rejected alternatives: one generic adapter trait per
   function call site (noise), or one adapter crate per OS with duplicate Linux
   packaging code (split POSIX base vs Debian/x86 bundle inside the adapter).

## Decision

- `crates/or_platform` is OS-dependency-free: contract types (`RuntimeIdentity`,
  `PlatformCapabilities`, `AppPaths`, `HardwareHints`, `LoaderHints`), the
  `PlatformAdapter` trait, portable path/filename helpers, a test
  `MockPlatformAdapter` and a process-wide `install_host`/`host()` slot that is
  installed once with the ZST adapter at the composition root (portable fallback
  only for isolated crate tests).
- `crates/or_os_adapter_deb_x86` implements the contract for Debian x86_64 with
  the current baseline behaviour: XDG env + fallbacks, POSIX `0700/0600/0755`,
  `rename` + parent fsync, existing FFmpeg loader/helper conventions, POSIX
  process signals, `/dev/dri/renderD*` hint, `/proc/self/maps` library lookup,
  Linux encoder candidate order, bundled-font baseline metadata.
- Selection is static at the single composition root
  (`crates/or_app_bridge/src/platform.rs` via Cargo target dependency on
  `or_os_adapter_deb_x86`). No `dlopen`, no dynamic plugin, no `Box<dyn>` on
  per-frame render/export paths. macOS and Windows remain explicitly
  `unverified-on-host` until their adapters land.
- **Leak rule:** new `#[cfg(...target_os...)]` or `LD_LIBRARY_PATH` occurrences
  are forbidden outside `or_os_adapter_*` and the composition root. Existing
  sites are recorded in `scripts/os-boundary-allowlist.txt` as per-file max
  counts; `scripts/check_os_boundary.py` (run by `scripts/check-repo.sh`) fails
  when a count increases or a new file appears. Debt can only shrink.
- **Capability rule:** GPU backend, VAAPI/NVENC/Metal/MF availability, 10-bit
  support and max dimensions are runtime probes (`or_media`/`or_render`), never
  adapter-id constants. Flutter/Web does not get a second Dart adapter layer:
  capabilities come from the Rust backend; `kIsWeb` only guards UI/routes.
- Post-`cd8230ea` completion moved the Debian/shared seams onto the contract:
  `or_core::project_storage` atomic replace/sync and external-tool identity,
  `or_media` private staging/encoder candidates/loader hints, `or_ipc`
  runtime temp dir/descriptor/socket modes, `or_tools` process signals, and
  `or_web` VPN discovery/espeak/ffmpeg program discovery/paths. Legacy
  macOS/Windows branches stay isolated and labelled `awaiting-mac-win-host`
  (never claimed tested). Dart UI open/chmod/temp go through `HostPlatform` or
  the Rust bridge; Web export capabilities come from the read-only
  `GET /api/export/capabilities` route with network-only `assumed()` fallback.
- `or_render::text` remains bundled-fonts-only by decision (identical metrics on
  3 hosts); system font directories are discovery hints only and not wired.
- **Detect-once machine profile (post-`eff4d7ec`):** `or_platform::MachineProfile`
  (CPU/GPU/render selection/per-codec encode lane/thread budgets/session/sandbox/
  overrides/warnings) is built once from raw snapshots by the adapter's pure
  planner and frozen via `machine_profile_or_init`; the composition root seeds
  it with the single encoder open-probe table (`or_media::encoder_probe_table`)
  and wgpu adapter snapshot (`or_render::RenderDevice::probe_adapter_snapshot`).
  Media/export reads the frozen thread budgets and encoder lanes instead of
  re-probing per job; only one runtime safety net remains (a failed frozen
  hardware lane goes directly to its software lane with one `OR_ENCODE_FALLBACK`
  line). Desktop FFI `machine_profile()` and Web `GET /api/machine/profile`
  carry the same `MachineProfileView` JSON; Dart `MachineProfileCache` fetches
  once per session and `SystemCheckPanel` reads it instead of `dart:io`.
  Overrides (`OR_RENDER_GPU`, `OR_ENCODE_DEVICE`, `OR_DISABLE_HW_ENCODE=1`,
  `OR_PROFILE_DEBUG=1`) are read once at startup; unknown targets warn cleanly.
- New boundary guard patterns: production `/tmp/`/`/usr/bin/` literals in shared
  crates, Dart `Process.run('open'|'chmod'|'xdg-open')` in `apps/or_app/lib`, in
  addition to `cfg(target_os)`/`LD_LIBRARY_PATH`. Allowlist rows carry one of
  `legitimate-leaf`, `awaiting-mac-win-host`, `tool-script-linux`.

## Consequences

- Debian x86_64 behaviour, paths, receipts and performance remain unchanged; the
  adapter is zero-cost (ZST/static dispatch) and testable with the mock contract.
- `or_platform` cannot depend on `or_core`/`or_media`/`or_render`; the adapter
  depends only on `or_platform` (plus std).
- A future macOS/Windows adapter adds one crate, one composition-root alias and
  the matching capability-matrix rows with host evidence; no core rewrite.
- Rollback is one local revert per adapter commit; no data or project format
  changes are involved.
