# macOS — platform notes

Last reviewed: 2026-11-11

Scope: what is specific to running and shipping Opencut Reinforced on macOS —
toolchain, bundle and DMG packaging, the Metal/VideoToolbox backend, the
microphone permission model and the host traps that have invalidated measurements
before. Commands are in [operations/local-lab.md](../../operations/local-lab.md).

Target: Apple Silicon, macOS 13 or newer. Intel Macs are not a target; the
published image is arm64 only.

| Name and purpose | When to read | Filepath |
|---|---|---|
| macOS profiling — host-load trap, sampling method, readback costs, encoder ceiling | You are measuring or explaining macOS preview/export performance | `docs/platforms/macos/performance/profiling.md` |
| Local macOS commands — build, run, check, measure on this machine | You need the exact command for a build, run or measurement | `docs/operations/local-macos.md` |
| Local lab — the three-host runbook | You are switching between hosts or repeating a recorded workflow | `docs/operations/local-lab.md` |
| Install — installing, Gatekeeper, uninstall | You are installing a build or explaining a launch refusal | `docs/reference/install.md` |

## What is macOS-specific

- **Backends.** Metal through `wgpu` for compositing; VideoToolbox for H.264
  encoding. The vendored FFmpeg build carries no `h264_videotoolbox` *decoder*, so
  decode is software.
- **Bundle.** The bundle carries the matching FFmpeg shared libraries, the pinned
  Whisper runtime, the `or` CLI and the agent workspace. The Developer Preview is
  unsandboxed because the assistant starts a local harness process (ADR 0009); the
  IPC runtime directory and socket stay owner-only.
- **Signing.** Ad-hoc signed, not notarised. A quarantined copy needs one explicit
  Open; the build refuses to package a `whisper-cli` whose deployment target is
  newer than macOS 13.0.
- **Microphone.** The permission must be *requested*, not merely read: reading
  `authorizationStatus` alone creates no TCC entry, so the app never appears in
  Privacy & Security → Microphone. `NSMicrophoneUsageDescription` and
  `com.apple.security.device.audio-input` in both entitlement sets keep a return to
  the sandbox workable.
- **Storage.** A local `.orproj` file chosen by the user; bounded folder import
  follows no symlinks.

## Known macOS limits

- Preview and export share the `wgpu` device; concurrent render lanes serialise at
  `poll(PollType::Wait)` and measured slower than one lane.
- FFmpeg conversion for WebM ran at 4.63 ms/frame in the previously shipped
  `--disable-asm` build against 1.63 ms with asm. The flag is gone from every
  recipe as of 2026-11-12, and the first-party A/B on this host priced it at
  1.59× on the WebM writer row and 2.28× on decode; a prefix built before that
  change no longer verifies and is rebuilt on the next stage run. See
  [performance/2026-11-12-simd-build.md](../../reference/performance/2026-11-12-simd-build.md).
- Whole-project FFV1 output is not byte-identical between runs because of container
  timing metadata; decoded pixels plus audio are the correctness gate.
