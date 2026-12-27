# Active Product Roadmap

Last reviewed: 2026-12-26

Purpose: what is being built now, what acceptance means, what is deferred.
Requirements: [product.md](product.md); capability contracts: [features/](../features/).
Historical delivery prose moved to [archive/roadmap-delivery-log.md](../archive/roadmap-delivery-log.md).

## Current focus (2026-12-26)

- Architecture/docs/tools cleanup on local `main`: ownership-based splits of the
  largest Rust files, schema-first docs, targeted check tool, sleep-free waits.
  No runtime behaviour/API change; live app `/opt/opencut-reinforced` untouched.
- Delivery baseline: local-first editor, version `0.1.32`, one Rust core shared by
  Flutter UI, `or` CLI and agents; three desktop targets (macOS, Linux, Windows).
- Owner mission restated 2026-11-09: a feature ships only when reachable through
  the real interface, produces the right artifact, and keeps provenance. Details
  and delivery receipts: archive delivery log + [docs/evidence/](../evidence/README.md).

## Delivered focus (summary; receipts in evidence)

| Area | Delivered | Evidence |
|---|---|---|
| Product surfaces | companion tools, provenance, templates, MotionScene/Lottie/glTF/HTML sidecars, remote web view | `docs/evidence/YYYY-MM/README.md` |
| Quality | 1080p real-footage export, 2000-clip open, preview snapshot cost, mount-drift lane, three-host budget | [quality.md](quality.md) |
| Architecture | control/realtime planes, wgpu spine, project format migrations, export handoff ADR 0028 | [docs/adr/README.md](../adr/README.md) |
| On-device work | GPU grade/adjustments, vector paths, per-keyframe easing, Rive companion | ADRs 0016–0028 |

## Acceptance target

A beginner can install the built application on macOS, Windows or Linux, find
their way in without a manual, and complete the core journeys through real pointer
and keyboard interaction, with Rust-owned project state, save/reopen, actual
preview and independently validated playable exports. A widget test, hidden
command, screenshot or successful build alone is not a completed journey.

## Cross-platform adapter status (2026-12-26)

| Item | Status |
|---|---|
| `deb-x86` adapter (`or_os_adapter_deb_x86`) | implemented + verified-on-host; wired at `or_app_bridge/src/platform.rs` and installed into `or_platform::host()` by composition root/CLI; generic Linux x86_64 pure planner in `machine.rs` (Intel/AMD/NVIDIA/multi-GPU/headless/Wayland-KDE/X11-GNOME/Flatpak/overrides unit fixtures; only Intel+UHD770 Debian X11 is verified-on-host) |
| `macos` / `windows` adapters | not implemented; both hosts **unverified-on-host**; legacy branches isolated in allowlist |
| Capability matrix + traps | [platform-capabilities.md](platform-capabilities.md), ADR 0029 |
| OS-leak guard | `scripts/check_os_boundary.py` (cfg target_os, loader env, production `/tmp/`/`/usr/bin/`, Dart `Process.run` OS hardcodes) + labelled 3-category `scripts/os-boundary-allowlist.txt` |
| Debian seam cleanup (post-`cd8230ea`) | moved project storage atomic replace/sync, encoder candidates/loader hints, staging/private dirs, IPC temp/descriptor/socket modes, process signals, Web VPN discovery/espeak/ffmpeg discovery, Dart open/chmod/temp; Web `GET /api/export/capabilities` + `ExportCapabilityCache` network-only fallback verified |
| MachineProfile detect-once + This machine | `or_platform::MachineProfile` frozen once at startup; `or_media::encoder_probe_table` + `describe_export_capability` cached; thread budgets read from profile; FFI `machine_profile()` and Web `GET /api/machine/profile`; Settings **This machine** no longer calls `dart:io` on Web (`_Namespace` fixed); env overrides `OR_RENDER_GPU`/`OR_ENCODE_DEVICE`/`OR_DISABLE_HW_ENCODE=1`/`OR_PROFILE_DEBUG=1`; runtime fallback line `OR_ENCODE_FALLBACK` |
| Allowlisted legacy (32 files: 9 leaf / 3 mac-win / 20 tool-script) | Flutter bridge platform gating, legacy macOS IPC/test branches, build/CI/packaging scripts (`LD_LIBRARY_PATH`); see platform-capabilities.md |

## Open architecture items

| Item | Status / trigger |
|---|---|
| `crates/or_app_bridge/src/preview.rs` (>23k lines) | matte cache extracted to `preview/desktop/matte.rs`; next seams: export trace/publishing, audio cache, session caches |
| `crates/or_render/src/lib.rs` (>14k lines) | shaders extracted to `shaders.rs`, readback pools to `readback.rs`; render graph / compositor helpers next |
| `crates/or_media/src/encoder.rs` (>4k lines) | destination/staging is `export_destination.rs`; encoder probes now freeze once in `encoder_probe_table`; next seams: SWS scaler, Opus preview |
| `crates/or_app_bridge/src/api/project.rs`, `crates/or_web/src/server.rs`, `crates/or_core/src/timeline.rs` | roadmap: split only when a task must edit them |
| `apps/or_app/lib/shell/app_shell.dart` | roadmap: extract only along ownership seams with tests |
| Android packaging | paused; hermetic gates remain behind `OR_SKIP_ANDROID` switch |
| DMA-BUF zero-copy | deferred (ADR 0028); host-mapped GPU handoff stays |

## Deferred by the owner

Cloud/generative AI providers (neural voices/music), translation/dubbing,
advanced effects, animation-heavy showcase surfaces, Android packaging work,
hosted CI claims, and cross-platform parity as a separate workstream (one shared
product, not three). In-app template/text/sound library shipped as first-run
surface (2026-11-05).

## Longer-term inventory (not the active queue)

| Stream | Capabilities | Gate |
|---|---|---|
| A Install/open/protect | safe create/open, guidance, recent, dirty guard, autosave, recovery, schema compatibility, install/upgrade/uninstall | Rust ownership, exact-base save, migrations, packaged journeys |
| B Media in | multi-file/folder import, metadata/errors, thumbnails/waveforms, offline/relink, removal, SAF, bounded cache | permissions before ingest; missing/revoked media tested |
| C Edit | selection, tracks/clips, insert/move/trim/split/ripple, undo/redo, keyboard/pointer/touch, zoom/scroll, snapping, properties, markers | one exact-time command/history source; persistence verified |
| D Preview/audio/effects/text | seek/play/scrub/frame-step, audio sync, transforms, text/caption, effects/transitions, parity | bounded queues, immutable snapshots, deterministic fonts, measured baseline |
| E Export | presets/destinations, explicit capabilities, progress/cancel/errors, valid output, repeatable packaged export | independent probe/playback |
| F Assistance | transcripts, translation, analysis, generative assets, voice, provenance, review-before-apply | human paths first; provider-independent, no secrets to clients |
| G Extensibility | stable command/API, captions/interchange, declarative templates/motion, reproducible builds | prefer formats/upstream over marketplace |
| H Release quality | consistent design, parity, accessibility, signing, install/upgrade, performance | explicit platform matrix; unverified cells honest |
| I Code-to-video | ingestion, tokenisation, `.ormotion.json`, materialisation, callouts, captions, templates | ADR 0007 contract, shared text path, zero provider calls |

Dependency order: project open/recovery + packaged runtime → import/permissions →
edit → preview/audio/effects/text → export; reviewable AI proposals only after
human paths work.

## Architecture direction

Keep OR as a human-first, shared desktop product: versioned project format,
exact-time editing model, Rust command/session/recovery authority, semantic CLI,
Flutter UI, wgpu preview/export. Do not adopt a candidate on roadmap promises; no
media-engine replacement without a concrete measured gap. Decisions live in
[docs/adr/README.md](../adr/README.md).
