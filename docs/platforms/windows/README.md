# Windows — platform notes

Last reviewed: 2026-11-11

Scope: what is specific to running and shipping Opencut Reinforced on Windows
(x64, Windows 10 or newer) — toolchain order, installer and portable packaging, the
DX12/Media Foundation backend, the interactive-session model and the measurement
traps. Commands are in [operations/local-lab.md](../../operations/local-lab.md).

| Name and purpose | When to read | Filepath |
|---|---|---|
| Windows profiling — session throttling, priority evidence, Media Foundation behaviour, DEFERRED zero-copy | You are measuring or explaining Windows performance | `docs/platforms/windows/performance/profiling.md` |
| Local lab — the three-host runbook, including the `cmd.exe` over SSH rules | You need the exact build, benchmark, packaging or install command | `docs/operations/local-lab.md` |
| Install — installer, portable zip, SmartScreen, uninstall | You are installing a build or explaining an unsigned-publisher warning | `docs/reference/install.md` |
| Hardware profiles — what this host detects and which plan an export takes | You are explaining an encoder choice or a fallback | `docs/reference/hardware-profiles.md` |

## What is Windows-specific

- **Backends.** DX12 through `wgpu` on Intel Graphics; H.264 encoding prefers
  NVENC, then Media Foundation, then software. The IPC transport uses named pipes
  with protected owner-only DACLs that reject remote clients.
- **Packaging.** Inno Setup 6 installs per user into
  `{localappdata}\Programs\Opencut Reinforced` with no admin prompt and closes a
  running copy before an in-place update. A portable zip carries the same FFmpeg,
  speech runtime and `or` CLI side by side.
- **Toolchain order.** The CPython interpreter and MSVC tools must precede
  `msys64` on `PATH`, or a lane picks the msys `python` and the runtime stager fails
  with `dumpbin.exe is not recognized`. `dumpbin.exe` must be reachable for
  `stage_windows_bundle.ps1`.
- **Shell.** The SSH shell is `cmd.exe`: use `&&`, `findstr`, `type`; `head`, `;`
  and Unix paths do not exist.
- **GUI work.** GUI and hardware-backed work needs an interactive desktop session,
  started through `schtasks /IT`; a plain SSH process is session 0 and has no window
  station.

## Known Windows limits

- **Media Foundation H.264 is the software MFT on the measured host.** Forcing
  `hw_encoding=1` produced 22 668 163 B against 2 602 736 B and a CLI encode that
  wrote 0 bytes, so hardware Media Foundation is rejected, not merely unverified.
- **No hardware encode engine is used for MP4** on this host: GPU engine counters
  show `engtype_3d` at 4.9–5.1 % with no `engtype_video_encode`.
- **Zero-copy preview texture path is DEFERRED.** The measured bottleneck is decode
  after a seek (p99 69–110 ms), not the 2.17 ms publish plus readback, and the
  Impeller DXGI path needs a stability demonstration this host cannot run.
- **FFmpeg asm.** The `--disable-asm` flag was removed from the shared recipe on
  2026-11-12, so a packaged build from this revision onward keeps its SIMD paths.
  Measured on this host at `366fbe6a` in the interactive desktop session: WebM
  encode-online 1.88x, whole-project MP4 2.2–2.6x, FFV1 unchanged — the split a
  conversion-only win predicts. The 2026-11-07 `0xC0000005` abort did not
  reproduce in that session (all three profiles plus 30 encode rows ran clean on
  an asm-enabled prefix), so the item narrows to that one artifact. A strictly
  flag-only A/B here is still UNVERIFIED: the SIMD prefix available on this host
  is an ad-hoc build with extra components, and rebuilding the control through
  `scripts/build_windows_ffmpeg.sh` failed its `opus` link probe under MSYS2.
- Import and project-create rows carry higher budgets here (120 ms import, 12 ms
  create) because process creation, flush-and-rename and Defender scans dominate
  them; these are measured overrides, not loosened gates.
