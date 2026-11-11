# Linux — platform notes

Last reviewed: 2026-11-11

Scope: what is specific to running and shipping Opencut Reinforced on Linux
(Debian/Ubuntu amd64 as the release target) — toolchain, `.deb` and Flatpak
packaging, the Vulkan/VAAPI backend, the headless GPU session model and the known
environment gaps. Commands are in
[operations/local-lab.md](../../operations/local-lab.md).

| Name and purpose | When to read | Filepath |
|---|---|---|
| Linux profiling — `perf` method, GPU engine attribution, VAAPI ladder, missing audio device | You are measuring or explaining Linux performance | `docs/platforms/linux/performance/profiling.md` |
| Local lab — the three-host runbook, including the Debian lane | You need the exact build, benchmark, package or install command | `docs/operations/local-lab.md` |
| Install — `.deb` and Flatpak install, dependencies, uninstall | You are installing a package or explaining a dependency | `docs/reference/install.md` |
| Media capability matrix — measured import/decode/encode rows | You are claiming a codec capability on this host | `docs/reference/media-capability-matrix.md` |

## What is Linux-specific

- **Backends.** Vulkan through `wgpu` on the Intel UHD 770 (Mesa). H.264 encoding
  prefers VAAPI, then NVENC, then `libx264`.
- **Packaging.** The `.deb` installs to `/opt/opencut-reinforced` and links
  `libva` against the system library rather than a bundled driver generation. The
  Linux build links x264 (GPL-2.0-or-later), which is why GPL text ships only with
  that package.
- **GPU session.** Evidence that claims GPU behaviour needs a real compositor:
  headless Weston on the UHD 770. `xvfb-run` with `LIBGL_ALWAYS_SOFTWARE=1` is a
  software path and must never be presented as GPU evidence.
- **Lane lock.** The native UI lane holds `/tmp/aeh-native-ui-<uid>.lock`. A killed
  lane can leave a child holding it; find the holder with `fuser` and let it exit,
  never delete the lock.

## Known Linux limits

- **Flatpak runtime is BLOCKED, not merely unverified.** The package builds and
  installs, but the sandbox cannot start: `bwrap` fails to create the required
  namespaces in this environment (`CapEff: 0`). Recorded in
  [reference/quality.md](../../reference/quality.md).
- **No audio output device on the measurement host.** Every tick reports
  `could not inspect audio output device` (`errors=1200` over a run), so real-device
  audio on Debian is **UNVERIFIED**; mixer block-cost numbers come from a null sink.
- NVIDIA and AMD GPUs are **UNVERIFIED**; only Intel VAAPI and software paths have
  measurements.
- Single render engine: the UHD 770 is 89.9 % busy on an FFV1 export with the video
  engine idle — compositing, not encoding, saturates this class of GPU.
