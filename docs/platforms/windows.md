# Windows — platform notes

Last reviewed: 2027-01-04

Scope: what is specific to running and shipping Opencut Reinforced on Windows
(x64, Windows 10 or newer) — toolchain order, installer and portable packaging, the
DX12/Media Foundation backend, the interactive-session model and the measurement
traps. Commands are in [operations/local-lab.md](../operations/local-lab.md).

## What is Windows-specific

- **One build command: `or build windows`.** The Windows target's build profile
  (`crates/or_cli/src/commands/build.rs`) owns the adapter (`or_os_adapter_winx86`),
  the LGPL codec matrix (oneVPL static QSV, NVENC, AMF, Media Foundation,
  D3D11VA, `libsvtav1`, VP9, ProRes, FFV1, `tiff`/`exr`, no `libx264`/`libopenh264`),
  the Vulkan Whisper backend (`GGML_BACKEND_DL` + `GGML_CPU_ALL_VARIANTS`),
  `dumpbin /IMPORTS` (VC++ runtime collection, no hard-linked vendor DLLs), the
  PE sanitiser (0 builder paths), `check_app_bundle.py --platform windows` and
  the Inno Setup per-user `setup.exe`. `or build windows --plan` prints that
  profile; `--dry-run` fails fast: a "minimal" FFmpeg prefix must never ship. Run
  `scripts/or_build_and_test.py windows` to build then test. Do not glue
  FFmpeg/Flutter/Inno commands by hand — run the verb.
- **Backends.** DX12 through `wgpu`; H.264 encoding order is QSV → NVENC →
  AMF → Media Foundation → the LGPL software formats (VP9/AV1/ProRes/FFV1).
  One LGPL FFmpeg 8.1.3 build carries Intel QSV (static oneVPL `vpl.lib`,
  no `libvpl.dll` at start), NVIDIA NVENC (headers only), AMD AMF (headers
  only, `amfrt64.dll` at run time), `h264_mf`/`hevc_mf`, D3D11VA decode,
  `libsvtav1`, `libvpx-vp9`, `prores`, `ffv1`, `aac`, `libopus`, and the
  `tiff`/`exr` decoders; no `libx264` and no `libopenh264`. The IPC transport
  uses named pipes with protected owner-only DACLs that reject remote clients.
- **Whisper.** `whisper-cli.exe` is built from source (whisper.cpp v1.9.4)
  with `GGML_VULKAN=ON`, `GGML_BACKEND_DL=ON`, `GGML_CPU_ALL_VARIANTS=ON`,
  `GGML_NATIVE=OFF` (see `scripts/build_windows_whisper_cli.sh`): the Vulkan
  backend is a runtime-loaded `ggml-vulkan.dll` (one binary for Intel/AMD/NVIDIA),
  `whisper-cli.exe` never links `vulkan-1.dll`; without it or without a Vulkan
  device the CPU backend DLL still loads and transcribes.
- **App-local imports.** `stage_windows_bundle.ps1` refuses a staged PE whose
  import is neither a Windows system DLL nor in the app folder, and copies
  every Visual C++ runtime DLL actually imported (`vcruntime140*.dll`,
  `msvcp140*.dll`) from the VS redistributable folder — a clean machine needs no
  VC++ Redistributable. `sanitize_bundle_paths.py` rewrites a builder home
  (`C:\Users\<name>`, UTF-8/UTF-16LE) and — via `--tree` — an explicit build root
  (`C:\orb\rel-build`, `/c/orb/rel-build`, the FFmpeg `__FILE__` source tree)
  in PE strings without touching runtime constants; `stage_windows_bundle.ps1`
  runs it over the staged bundle and asserts no builder home remains.
  `check_app_bundle.py --platform windows` verifies the AOT `data/app.so`,
  helpers, DLLs, `data/web/{index.html,main.dart.js}` (the Flutter web editor,
  staged by `run_windows_lane.ps1` like the Linux/macOS packages) and the
  absence of builder paths / debug `kernel_blob.bin` / `libjvm` / `libx264` /
  `libopenh264`. `runner.exe.manifest` sets `longPathAware` (the `\\?\` helper
  covers `LongPathsEnabled=0`).
- **Installer stop scope.** `StopRunningApp` in `windows_installer.iss` stops
  only processes whose executable is inside `{app}\` (WMI `Win32_Process`
  `ExecutablePath`), never every `ffmpeg.exe`/`or.exe` on the machine.
- **DirectML EP (Step 3, guarded).** `ort` 2.0.0-rc.13's Windows x64 prebuilt
  is the `directml` build (links the system `DirectML.dll`; Windows 10 1903+,
  minimum OS 22H2). `or_os_adapter_winx86::onnx_execution_provider()` answers
  `DirectMl` only when its probe finds the system `DirectML.dll` (loaded via
  `LoadLibraryExW` with `LOAD_LIBRARY_SEARCH_SYSTEM32` from
  `GetSystemDirectoryW`) and DXGI `CreateDXGIFactory1` enumerates a non-software
  hardware adapter; otherwise it answers `Cpu`. `or_media::matting` and
  `or_audio::beats` build the session with `[DirectML, CPU]` (CPU always
  appended, so a session opens even when the EP cannot register) and fall back
  to CPU when a run fails, rebuilding the session once on CPU. Measured
  `u2netp` 320×320: CPU 190.5 ms vs DirectML 89.6 ms warm average;
  `DirectML.dll` 17.7 MB (system, not bundled) and the installer does not
  grow abnormally. The CPU-fallback test passes on a host with no D3D12 device
  and on Linux/macOS.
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
  an asm-enabled prefix), so the item narrows to that one artifact.
  **A strictly flag-only A/B is now VERIFIED on this host** (2026-11-13). The
  shipped prefix's configure line was recovered from its own `ffbuild/config.log`
  rather than reconstructed, and a control was built from the same
  `ffmpeg-8.1.3.tar.xz` (same SHA-512), the same zlib/opus/vpx/ffnvcodec, the same
  MSVC 19.44.35229 and the same `--enable-*` component list, differing only in
  `--prefix` and `--enable-asm` → `--disable-asm`; the two lines are token-identical
  after normalising those two tokens and `config_components.h` is byte-identical.
  Assembly really was present/absent, not merely flagged: the asm tree logs 87
  NASM invocations and 145 `.o` files under `libav*/x86/`, the control logs 0 and
  0, and its configure summary reads `ARCH c (generic)` with no assembler line.
  Interleaved runs in the interactive desktop session (session 1, `schtasks /IT`)
  with one binary and only `PATH`/`FFMPEG_INSTALL_PREFIX` switched:
  H.264 decode→RGBA **203.2 → 163.9 fps (1.240x)**, VP9 WebM **1.063x**,
  FFV1 MKV **1.054x**, and H.264 MP4 **1.008x — no effect**, because that row is
  bound by the Media Foundation encoder rather than by decode. The gain localises
  to libswscale (RGBA↔YUV) and libavcodec H.264 decode; `h264_mf` encode-only is
  0.993x and FFV1 encode-only 1.004x, while encode-only VP9 is 2.029x because the
  writer hands it RGBA and swscale converts first. The MP4 row must therefore not
  be cited as "SIMD gives nothing" — only as "SIMD is not on that row's critical
  path". Fidelity note: YUV420P and NV12 decode of a frame are bit-identical
  across arms, but RGBA is not (28.64 % of bytes differ, max |Δ| 3) because
  swscale's SIMD and C paths round differently, so the RGBA row compares
  throughput, not bits. Method and full tables:
  [windows.md#profiling](windows.md#profiling).
- Import and project-create rows carry higher budgets here (120 ms import, 12 ms
  create) because process creation, flush-and-rename and Defender scans dominate
  them; these are measured overrides, not loosened gates.

## Profiling

Scope: how to measure on the Windows host, the session policy that invalidates
benchmarks, the measured stage ladders, and which hardware paths this host has
rejected with evidence. Rows and commands live in
[reference/export-performance.md](../reference/export-performance.md).

| Name and purpose | When to read | Filepath |
|---|---|---|
| Export performance — measured rows and the benchmark command | You need a row or a cross-host comparison | `docs/reference/export-performance.md` |
| Hardware profiles — detected GPU, opened encoders, chosen plan | You are explaining an encoder fallback here | `docs/reference/hardware-profiles.md` |
| Local lab — `cmd.exe` rules, `schtasks /IT`, toolchain order | You need the command shape for this host | `docs/operations/local-lab.md` |

### Never benchmark from an SSH session

A process started over SSH runs in session 0 and Windows Power Throttling demotes
it. The same binary, project and FFmpeg prefix gave **43.0–44.9 fps over SSH against
74.5–76.9 fps from the interactive desktop** on a 600-frame MP4 export. P-cores ran
at 18.3 % mean over SSH against 23.8 % interactive while the E-cores carried 47.7 %
against 13.0 % — the reversed split is what made it look like a code defect.
`\Processor Information(_Total)\% Processor Performance` was 114 over SSH against
134.9 interactive on the same 1066 MHz nominal counter, and raising the process
priority to High recovered 76.1–76.9 fps.

Consequences:

- Every throughput row must be produced through `schtasks /IT` in the logged-on
  desktop session.
- Reserve plain SSH for build, file transfer and counter collection.
- A row whose session is not recorded is not a comparison. This is why the handover
  baseline (22.7/15.2/42.6 fps for the three profiles) reads as a regression: it was
  a session-0 measurement.

### Method

- Trace stages from the writer's per-frame timings; use `sample`-equivalent process
  sampling rather than a graphical profiler attached to the bench harness.
- GPU engine counters (`engtype_3d`, `engtype_video_encode`) decide whether a
  hardware path is actually in use. On the measured host MP4 shows `engtype_3d` at
  4.9–5.1 % with no `engtype_video_encode`: encoding is on the CPU.
- Keep the FFmpeg prefix `bin` on `PATH`, or the export lane dies with
  `STATUS_DLL_NOT_FOUND`; `command.*` budget rows stay unverified without an lavfi
  helper.

### Re-measured at `366fbe6a` with a SIMD prefix

The rows below this section were taken on the asm-less prefix. At `366fbe6a` the
same host, project and session produced MP4 85.9 fps (against 40.5 on `arch=c`),
WebM 31.2 (24.6) and MKV/FFV1 42.5 (41.6) over the whole 9 142-frame project, and
the encode-only rows show 1.88x on WebM with MP4 and FFV1 unchanged. The stage
ladder below is therefore the *pre-change* shape — it still describes where a row
spends its time, but its absolute fps are the floor, not the current number.

### Stage ladder at `d2338eba` (600 frames, 1080p Quality)

| Profile | fps | Dominant stages (median) |
|---|---|---|
| MP4 | 64.5 (traced) / 86.9 (whole project) | `decode` 12.09 (p95 29.58) → `render` 12.70 → `encode` 3.23 |
| MKV | 41.8 / 44.1 | `encode` 20.43, `frame` 20.66, `decode` 6.10 (`compose` 6.08) |
| WebM | 21.0 / 30.8 | `encode` 42.88 (p95 60.78), `frame` 43.68, `render` 14.72 |

Preview holds 29.44/29.88/29.90 fps but with the widest tail of the three hosts:
tick p95 21.8–28.0 ms, seek p50 129.1 ms, scrub p50 73.4 ms.

Re-measured at `85b387be` with a SIMD prefix in the interactive session: 29.59 /
29.95 / 29.90 fps, seek p50 155.8 ms, scrub p50 75.1 ms (p99 129.1), zero errors
and at most two dropped frames per 20 s pass. Seek did not improve and is not
expected to: it pays decoder open plus cold decode, and opening a container is not
a colour conversion. The `cold-start` pass reads a 171 ms mean drift that the warm
passes do not (11.8 / 12.3 ms) — the first pass spends its opening frames filling
the device buffer — so the number to compare across hosts is the warm one. The traced breakdown
(n=1858) puts `decoder_frame` at mean 10.43 ms with p99 69.13 and max 109.76, ahead
of `composite` 6.80, `rb_repack` 2.71 and `preview_publish` 2.17 — **the seek cost is
cold decode, not the copy path.**

### Rejected with evidence

- **Media Foundation hardware encode**: `hw_encoding=1` produced 22 668 163 B
  against 2 602 736 B in-app, and the CLI encoder wrote 0 bytes in 352 ms. The
  encoder being logged as `H264 Encoder MFT` means the software MFT. Rejected, not
  merely unverified.
- **VP9 thread/tile tuning**: `tile-columns` 3/4 with `threads` 8 gave 15.3–16.3 fps
  and byte-identical output. libvpx on this 2P+8E part scales poorly (19 745 ms at 1
  thread → 10 140 ms at 12), so encoder ceiling work here is not portable.
- **FFV1 slices**: 4/8/16; s16 gained 3.4 % but changed 28 603 524 → 28 151 141 B —
  the layout change is not free and was not taken.
- **Zero-copy preview texture (D3D11/DXGI shared handle into Flutter)**: DEFERRED.
  It would optimize the 2.17 ms publish plus readback while the measured cost is
  decode after a seek; the Impeller DXGI path also needs a stability demonstration
  this host cannot run.

### Shipped-build gap — closed 2026-11-13 with a strictly flag-only A/B

The shared recipe no longer configures `--disable-asm` (removed 2026-11-12), so a
Windows build from that revision onward keeps its SIMD paths. What was missing was
a control that differed in nothing else; that gap is now closed.

**The prefixes.** The shipped asm prefix's configure line was *recovered*, not
reconstructed: it is line 1 of its own `ffbuild/config.log`, written by
`C:\orb	mpsm-rebuild.sh`, and `ffmpeg -version` echoes it. Two other scripts on
that host (`asm-configure.sh`, `asm-build.sh`) are stale earlier attempts and do
not match the installed prefix — using them is what produced the earlier
`opus not found using pkg-config` blocker, because they omit the zlib include.
The control was configured in a fresh extract of the same `ffmpeg-8.1.3.tar.xz`
(SHA-512 `acc7dbac…f0c1`, `configure` SHA-256 `90a34b12…9f47` identical to the asm
tree) with the same zlib 1.3.2, opus 1.6.1, vpx 1.17.0, ffnvcodec 12.2.72.0, the
same MSVC 19.44.35229, and the same component list. Normalising `--prefix` and
`--enable-asm`→`--disable-asm`, the two lines are **token-identical** (90 tokens
each) and `config_components.h` is byte-identical at 90 enabled components; both
report LGPL 2.1-or-later. The only remaining differences are the ones the flag
itself causes: no `config.asm`, `ARCH_X86_64 1→0`, `HAVE_X86ASM 1→0`,
`AV_HAVE_FAST_UNALIGNED 1→0`, and one dropped internal symbol.

**Assembly present vs absent, not merely flagged.**

| evidence | asm prefix | control |
|---|---|---|
| configure summary | `standalone assembly yes`, `x86 assembler nasm`, MMX…AVX-512ICL yes | `ARCH c (generic)`, no assembler line |
| `config.h` | `ARCH_X86_64 1`, `HAVE_X86ASM 1` | `ARCH_X86_64 0`, `HAVE_X86ASM 0` |
| NASM invocations in build log | 87 | 0 |
| `.o` under `libav*/x86/` | 145 | 0 |
| `avcodec-62.dll` | 9 727 488 B | 7 944 192 B |

**Conditions.** Interactive Console session 1 (`schtasks /IT`, `explorer.exe`
running), never SSH/session 0. One benchmark binary for both arms — only `PATH`
and `FFMPEG_INSTALL_PREFIX` switched — with `Get-Process … .Modules` confirming
which `avcodec-62.dll` each arm loaded. Fixture `bench1080.mp4`, SHA-256
`877f78da…5ea52`. Six interleaved iterations, asm→noasm→asm→noasm, and no build
ran concurrently (control build 10:37, binary 10:47, A/B 10:49–10:52).

| Row | frames | asm p50 | noasm p50 | ratio | paired ratios | verdict |
|---|---|---|---|---|---|---|
| decode→RGBA | 300 | 203.2 | 163.9 | **1.240x** | 1.225–1.250 | VERIFIED |
| H.264 MP4 | 300 | 167.4 | 166.1 | 1.008x | 0.980–1.038 | VERIFIED, no effect |
| VP9 WebM | 120 | 20.2 | 19.0 | 1.063x | 1.047–1.069 | VERIFIED (small) |
| FFV1 MKV | 300 | 46.7 | 44.3 | 1.054x | 1.020–1.093 | VERIFIED (small) |

**Where the gain is.** Decode→NV12 1.246x, render-only scaled 1.156x, encode-only
`h264_mf` 0.993x, encode-only VP9 2.029x, encode-only FFV1 1.004x, and raw
`ffmpeg -benchmark -f null` decode 1032 → 706 fps (1.46x). So the flag's effect is
FFmpeg's own x86 SIMD in **libswscale** (RGBA↔YUV) and **libavcodec H.264
decode**. The MP4 export row is bound by the Media Foundation encoder, which is
why it shows nothing; it must not be cited as "SIMD gives nothing".

**Fidelity caveat.** YUV420P and NV12 decode of frame 1 are bit-identical across
arms (`5f6b7c16…` / `9bccacab…`), but RGBA is not: 28.64 % of bytes differ with
max |Δ| 3, because swscale's SIMD and C paths round differently. The RGBA row
therefore compares throughput, not bits, and no bit-exactness claim is made for it.

**The 2026-11-07 `0xC0000005` abort** did not reproduce in this session either —
all four rows ran clean on the asm prefix — so it remains an unexplained
historical artifact of that ad-hoc build rather than a property of asm-enabled
fixes.
