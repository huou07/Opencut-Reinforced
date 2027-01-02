# Windows Step 2 — `or_os_adapter_winx86` fixes, multi-vendor LGPL FFmpeg, Whisper Vulkan and the per-user Inno Setup installer

Last reviewed: 2026-12-31

Purpose: receipt for Step 2 on `x86_64-pc-windows-msvc` (Windows 10 22H2+ /
Windows 11 64-bit), built on `112854a0`: the two Step 1 leftovers (`.cmd`
launcher BOM and `h264_mf`), the multi-GPU LGPL FFmpeg rebuild, Whisper
Vulkan, the DirectML measurement and the per-user `.exe` installer. The real
`0.1.29` install and its two data roots on the test host were not touched.

## 1. Two Step 1 leftovers

- **`workspace_cli_launcher` UTF-8 BOM.** Reproduced on `win11` with
  `cmd.exe`: a `.cmd` written as UTF-8 **with** a BOM fails with
  `'ï»¿@echo' is not recognized as an internal or external command`. The
  launcher is now BOM-less UTF-8 whose first two lines are ASCII (`@echo off`,
  `chcp 65001>nul`); a path with Vietnamese diacritics, a space, `&` and
  parentheses plus arguments `arg two & (x)` runs and forwards intact (covered
  by the Windows-only regression test
  `workspace_cli_launcher_runs_under_cmd_exe_with_a_unicode_hostile_path`).
- **`h264_mf` crash.** With the Step 1 FFmpeg prefix (`ffasm-install`, built
  before the media-foundation rebuild) the `or_media` H.264 writer crashed with
  `0xC0000005` after the MFT opened (`H264 Encoder MFT`). The CLI on the same
  prefix encoded fine; the crash was inside the old prefix's MF MFT path once
  the writer pushed frames. With the rebuilt prefix (section 2) the full
  `or_media` suite passes on `win11` with **no** skips — `writer_publishes_mp4…
  and_aac_streams`, `audio_settings_reach…` and `gif::converts_to_mp4…` all
  `ok` — so the "MF-only" skips added in Step 1 were removed from
  `extended_export`/`software_export` (the `gif` canvas-floor guard stays).
  On a host whose only H.264 lane is `h264_mf` the encoder probe still opens
  it and export works; on this host `h264_qsv`/`hevc_qsv` also open through
  the static oneVPL dispatcher.

## 2. Build machine (`ssh win11`, build-only toolchain)

Installed on the builder only (not required on a user machine): Flutter 3.47.5
(zip, `C:\flutter`, framework `6a19cca…`), CMake 4.5.2 + Ninja 1.13.2,
Vulkan SDK 1.4.370.0 (`C:\VulkanSDK\1.4.370.0`, `glslc.exe`), MSYS2 package
`mingw-w64-clang-x86_64-amf-headers` (AMF 1.5.3 headers). Built from pinned
sources by `scripts/build_windows_gpu_codecs.sh`: Intel oneVPL 2.17.0 **static**
(`vpl.lib`, linked `/MT`; `vpl.pc` carries `-lvpl -ladvapi32 -lole32`) and
SVT-AV1 4.3.1 **static** (`SvtAv1Enc.lib`). The Windows FFmpeg job and the
release job in the workflows now run that script and build whisper-cli Vulkan.

## 3. Multi-vendor LGPL FFmpeg (one prefix)

`scripts/build_windows_ffmpeg.sh` (with `scripts/build_windows_gpu_codecs.sh`)
builds LGPL-only FFmpeg 8.1.3 with:

- **Intel QSV** via static oneVPL: `h264_qsv`, `hevc_qsv`, `av1_qsv`
  (`--enable-libvpl`). No `libvpl.dll` is needed at start (static dispatcher);
  on a non-Intel machine QSV probe opens fail cleanly.
- **NVIDIA NVENC** (headers only): `h264_nvenc`, `hevc_nvenc`, `av1_nvenc`.
- **AMD AMF** (headers only, `amfrt64.dll` runtime): `h264_amf`, `hevc_amf`,
  `av1_amf`.
- **Media Foundation**: `h264_mf`, `hevc_mf`; **D3D11VA** decode.
- **Software**: `libsvtav1`, `libvpx-vp9`, `prores`, `ffv1`, `aac`, `libopus`,
  `png`, `mpeg4`; decoders include `h264,hevc,vp9,av1,tiff,exr,png,mjpeg,webp`.
  No `libx264`, no `libopenh264` (LGPL posture kept).

Verified on the new prefix (clean PATH `ffasm-install\bin;C:\Windows\System32;C:\Windows`):

| Encoder / decoder | Result on `win11` (Intel iGPU, SSH session 0) |
|---|---|
| `h264_qsv`, `hevc_qsv` | encode OK (av1_qsv fails gracefully: not supported by this iGPU) |
| `h264_mf`, `hevc_mf` | h264_mf OK; hevc_mf fails gracefully (-40, MFT unavailable here) |
| `h264_nvenc` (no NVIDIA), `h264_amf` (no AMD) | fail cleanly with an encoder error; no crash |
| `libsvtav1`, `libvpx-vp9`, `prores`, `ffv1` | encode OK |
| `tiff`, `exr` decoders | present (with `png`, `mjpeg`, `webp`) |

`dumpbin /dependents` on every DLL/exe: only Windows system DLLs
(`KERNEL32/ADVAPI32/ole32/WS2_32/bcrypt/PSAPI/SHELL32`) and app-local DLLs —
**no** `libvpl.dll`, `nvEncodeAPI64.dll`, `amfrt64.dll`, `d3dcompiler_47.dll`
or DXC.

`or_media` suite on `win11` with the new prefix: all suites pass (66 lib +
7 + 3 + 5 + 3 + 2 + 5 + 5 + 6 + 27 + 8 + 4 …), including MP4 H.264 via
`h264_qsv` and `h264_mf`, HEVC, AV1, VP9, ProRes, FFV1. `or_app_bridge --test
web_surface` 14/14 on Windows, including
`a_tiff_and_an_exr_upload_become_library_media`. Two Windows-hostile test
assertions were made host-neutral (adapter id list includes `win-x86`; the
upload-folder check accepts `\media\`).

## 4. Whisper Vulkan (`whisper-cli.exe`)

`scripts/build_windows_whisper_cli.sh` builds whisper.cpp v1.9.4 (MSVC) with
`BUILD_SHARED_LIBS=ON`, `GGML_BACKEND_DL=ON`, `GGML_CPU_ALL_VARIANTS=ON`,
`GGML_VULKAN=ON`, `GGML_NATIVE=OFF`, `/MT`. Result: `whisper-cli.exe` +
`whisper.dll`, `ggml.dll`, `ggml-base.dll`, `ggml-vulkan.dll` (55.9 MB) and 10
`ggml-cpu-*.dll` variants. `dumpbin /dependents whisper-cli.exe` = `whisper.dll`,
`ggml.dll`, `KERNEL32.dll` only — **not** `vulkan-1.dll`; `ggml-vulkan.dll` is
the one that links `vulkan-1.dll` and is loaded at run time by the backend
loader.

On `win11`: `ggml_vulkan: Found 1 Vulkan devices: 0 = Intel(R) Graphics …`;
`load_backend: loaded Vulkan backend … ggml-vulkan.dll` and `loaded CPU backend
… ggml-cpu-alderlake.dll`; transcription ran. With `ggml-vulkan.dll` removed
from the folder (simulated missing backend), `whisper-cli.exe` exits 0 and loads
only the CPU backend — clean CPU fallback without `STATUS_DLL_NOT_FOUND`.

`stage_desktop_runtime.py` already stages `whisper-cli.exe` plus every `*.dll`
in its folder when `OR_WHISPER_CLI_PATH` is set; the workflows set it to the
Vulkan build and the installer carries the whole folder.

## 5. DirectML measurement (AI models)

`ort` 2.0.0-rc.13 on Windows x64 downloads only the **directml** prebuilt
distribution (`x86_64-pc-windows-msvc+directml`, `onnxruntime.lib` 325 MB static
+ `DirectML.dll` 17.7 MB linked dynamically). The binary already imports
`DirectML.dll` (system `DirectML.dll` ships with Windows 10 1903+, i.e. all
supported Windows 10 22H2+ / 11 installs).

A standalone benchmark (same session config as `or_media::matting`: Level3
optimization, 4 intra threads, 1×3×320×320 float input) for `u2netp`:

| EP | First run | Warm avg (7 runs) | Min |
|---|---:|---:|---:|
| CPU | 209.4 ms | 190.5 ms | 187.5 ms |
| DirectML | 106.6 ms | 89.6 ms | 88.5 ms |

≈2.1× faster on `u2netp` (320²). DirectML.dll size 17.7 MB; `onnxruntime.lib`
is link-time only (the CPU-only and DirectML builds are the same single
Windows x64 prebuilt). Caveat: `isnet-general` (1024²) not measured; the
DirectML EP is safe to enable in Step 3 behind a CPU fallback
(`with_execution_providers([DirectML])` try → fallback), with an app-local
`DirectML.dll` copy only if targeting pre-1903 Windows. **Step 2 ships CPU EP as
before; recommendation for Step 3: enable DirectML EP (guarded) and ship
DirectML.dll app-local only if the minimum OS is lowered below 1903.**

## 6. Packaging (app-local imports, PE sanitiser, bundle checker, installer)

- **`stage_windows_bundle.ps1`: import gate + VC++ runtime.** Every import of
  every staged PE (exe/dll, uninstaller and probe excluded) is either a Windows
  system DLL or present in the app folder, else the build throws. Any DLL that
  the Visual Studio redistributable provides (discovered via `vswhere` →
  `VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT`, never a hardcoded list) is always
  copied app-local. On `win11` it copied `vcruntime140.dll`,
  `vcruntime140_1.dll`, `msvcp140.dll`, `msvcp140_1.dll` and printed
  `APP_LOCAL_VC_RUNTIME=msvcp140_1.dll,msvcp140.dll,vcruntime140_1.dll,vcruntime140.dll`.
- **PE sanitiser.** `sanitize_bundle_paths.py` now strips Windows builder homes
  (`C:\Users\<name>`, `C:/Users/<name>`, `\\?\C:\Users\<name>`, UTF-8 and
  UTF-16LE, same byte length, replaced by `C:\build\…`) from every file,
  leaving runtime constants (`C:\Program Files`, `C:\Windows`,
  `%LOCALAPPDATA%`) untouched; unit tests cover both encodings and PE header
  recognition. On the staged bundle 31 files were sanitised; **0** `C:\Users\`
  occurrences remain in any PE.
- **`check_app_bundle.py --platform windows`** now requires: `or_app.exe`,
  `or.exe`, `ffmpeg.exe`, `ffprobe.exe`, `whisper-cli.exe`,
  `or-whisper-provider.exe`, `flutter_windows.dll`, `or_app_bridge.dll`,
  `vcruntime140.dll`, `msvcp140.dll`, `data/app.so`, `data/icudtl.dat`,
  `data/web/index.html`, `data/web/main.dart.js`; refuses a debug
  `kernel_blob.bin`, `.pdb`, `libjvm.dll`/`jvm.dll`/`libdartjni.dll`,
  `libx264.dll`/`libopenh264.dll` and any `C:\Users\` builder path (UTF-8 or
  UTF-16LE). Result on the staged bundle: `APP BUNDLE OK: windows … (app.so
  12370824 bytes)`.
- **Manifest.** `runner.exe.manifest` gains `longPathAware` beside the existing
  `PerMonitorV2` DPI awareness (the `\\?\` helper from Step 1 still covers the
  default `LongPathsEnabled=0` registry case).
- **Installer (`scripts/windows_installer.iss`).** `StopRunningApp` now queries
  `Win32_Process` through WMI and only terminates processes whose
  `ExecutablePath` is inside `{app}\` (never a global `taskkill /IM ffmpeg.exe`
  or another install's `or.exe`); the uninstaller's own `unins*.exe` is
  skipped. Per-user (`PrivilegesRequired=lowest`), `AppId` unchanged
  (`{{6E2B7C0C-2F6B-4E2E-9A2D-2F1E7B7C1234}`), no EV certificate. The
  self-updater hands the installer to the OS from Dart `ProcessStartMode.detached`
  (never through the Rust job object `KILL_ON_JOB_CLOSE` used for harnesses).
- **Installer built on `win11`** from the staged release bundle:

  | File | Bytes | SHA-256 |
  |---|---:|---|
  | `Opencut-Reinforced-0.1.33-windows-x64-setup.exe` | 62 861 261 | `F8656142F527B656C4389096EE1BA5A56FD3E79CC94905B3579CE93B29C46061` |

- **Silent per-user install into a separate folder** (`/VERYSILENT
  /SUPPRESSMSGBOXES /NORESTART /DIR=%TEMP%\or-install-test /NOICONS`): exit 0,
  `or.exe version` → `Opencut Reinforced 0.1.33`, `0.1.29` install untouched;
  clean-env headless (`PATH=C:\Windows\System32;C:\Windows`, `OR_DATA_ROOT`/
  `OR_CACHE_ROOT` in `%TEMP%`): `/api/health` 200, only `127.0.0.1` listening,
  `agent-workspace` installed, `/api/tts/engines` 200, LAN bind refused,
  process exits cleanly on stop; `unins000.exe /VERYSILENT` removed the
  install; `0.1.29` still present and its two data roots intact.

## 7. Gates

- Linux: `scripts/check-repo.sh` PASS (2892 tracked files; allowlist 34 ≤
  35 lines; OS boundary PASS); `cargo check --locked --offline --workspace
  --all-targets` OK; `scripts/check-crate.sh` PASS for touched crates; `flutter
  analyze` clean, `flutter test` 1803 pass; new unit tests
  `scripts/test_sanitize_bundle_paths.py` (8) and `test_check_app_bundle.py`
  (14) pass.
- `ssh win11`: `or_os_adapter_winx86` (40, incl. the `cmd.exe` launcher
  regression), `or_platform`, `or_core`, `or_ipc`, `or_media` (all suites, no
  skips), `or_web --lib` 60, `or_app_bridge --test web_surface` 14/14 with the
  new FFmpeg prefix.
- macOS (`ssh mac`): `or_platform` 5, `or_os_adapter_mac_arm` 33, `or_media
  --lib` 74, `or_web --lib` 61, `or_web` tests, `or_app_bridge --test
  web_surface` 14.
