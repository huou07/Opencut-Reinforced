# ADR 0025 — Rive arrives through the official runtime, as an optional companion

Status: accepted
Date: 2026-11-29
Supersedes: the Rive half of ADR 0023

## Context

`docs/reference/technology-review.md` decision 1 forbids an animation or 3D runtime in
the Rust or Flutter process, and its own table row said "Rive is still deferred: the C++
runtime would have to be owned". ADR 0023 turned that into a BLOCKED matrix row on the
grounds that owning the runtime was a decision nobody had taken.

The owner took it on 2026-11-29, with four conditions:

1. Rive support is **official runtime**, not a reimplementation: import `.riv`, preview,
   drive animations and state machines, place Rive content on the timeline and in a
   MotionScene, and render/export it as part of the project.
2. The runtime is an **optional** dependency with pinned version, a compatibility check
   and an install/management story. OR must start and edit video **without** Rive.
3. Licence, buildability and renderer support on macOS, Linux and Windows are checked
   **before** an integration is chosen.
4. The plugin system is **out of scope** for this mission and stays BLOCKED.

## What was checked

| Question | Answer |
|---|---|
| Licence | `rive-runtime` is **MIT** (`rive-app/rive-runtime/LICENSE`, "MIT License Copyright (c) 2020 Rive"), verified from the raw file rather than from a badge. |
| Newest release tag | `runtime-v0.1.830` (`git ls-remote --tags`). |
| Build on Debian 13 | **Built.** `build/build_rive.sh release` produced `librive.a`, `librive_pls_renderer.a` and the supporting decoders. One host defect: the archive step calls `llvm-ar`, which this toolchain has only as `ar`; a shim on `PATH` is what a real install would replace with the `llvm` package. |
| Build on macOS 27.2 | Toolchain present (Xcode 27.2, Apple clang 21). |
| Build on Windows 11 | Toolchain present (VS 2022 BuildTools, MSVC 14.44, Windows SDK 10). The runtime's own prerequisites ask for the *C++ Clang Compiler for Windows* component, which is the one thing to verify there first. |
| Which backends the built library carries | `nm` over `librive_pls_renderer.a` shows only `RenderContextGLImpl` on a default Linux build; Vulkan, Metal and D3D are opt-in build flags. |
| Headless rendering on a host with no display | **Proven**: a surfaceless EGL context (`EGL_PLATFORM_SURFACELESS_MESA`) initialises on this Debian host against Mesa and reports EGL 1.5. |
| Does the runtime have a wgpu backend? | Yes — `rive::ore::ContextWGPU::Make(wgpu::Device, wgpu::Queue, …)`, which would reuse OR's own device. It ships only under `renderer/src/webgpu/wagyu-port` (Dawn-derived headers) and is built only with `with-webgpu`/`with-dawn`. |

## Decision

**A companion, in the shape OR already uses five times.** The `.riv` is drawn by the
official runtime in a helper OR launches, discovered and version-checked through
`crates/or_core/src/external_tools.rs` exactly as `ffmpeg`, `node`, `lottie`, `gltf` and
`html` are. Nothing in `or_core`, `or_render` or the Flutter process links Rive.

Why not in-process, given the owner asked for official runtime support and the runtime is
MIT and does build:

- **Condition 2 decides it.** An optional dependency that OR must be able to start without
  cannot be a `cargo` dependency of the process that has to start. A linked `librive.a` is
  in the binary or it is not; there is no "optional at runtime" for it. The companion
  route is the only one that makes "OR works without Rive" true by construction rather
  than by a code path nobody exercises.
- **Condition 3's evidence points the same way.** The built library carries the backend
  its host was configured with, so an in-process route would mean either three build
  recipes inside the Rust build or shipping a GPU stack OR already has.
- **It is not a reimplementation.** The companion *is* `rive-runtime`; the helper adds a
  context, a frame clock and a PNG writer, which is the same division the HTML adapter
  has with puppeteer: the engine is the vendor's, the harness is ours.

## Consequences

- OR gains a sixth companion tool, `rive`, with a pinned version, a probe, an install
  step and a provenance record. A project that uses Rive content records which runtime
  version drew it, so a delivery can be explained later.
- The renderer is chosen at BUILD time by the runtime's own flags, and the companion
  reports which one it got. GPU backends stay an install concern, not an OR concern.
- `docs/reference/technology-review.md` decision 1 keeps its force for every other
  runtime: this ADR admits **Rive only**, through a companion, on the owner's decision.
- The plugin row stays BLOCKED with no further work, per condition 4.

## What this does NOT claim

- It does not admit a Rive runtime into the Rust or Flutter process, and it does not
  reopen the general rule for any other library.
- It does not claim the Windows build works yet: the toolchain is present and the runtime
  documents its prerequisites, and that is a fact about readiness, not about a build that
  has been made.
