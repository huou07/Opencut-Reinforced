# Linux — platform notes

Last reviewed: 2026-11-14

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
- **Plugin state lifetime.** The generated registrant holds each plugin's
  `FlPluginRegistrar` in a `g_autoptr` and drops it when `fl_register_plugins`
  returns, so a plugin that anchors long-lived state to the registrar is torn
  down before the first frame. `packages/or_viewer_texture` anchors to the
  engine's binary messenger for this reason; anything else that registers a
  texture or a channel must do the same. See
  [evidence](../../evidence/2026-11-14/linux-viewer-texture-lifetime.md).
- **Lane lock.** The native UI lane holds `/tmp/aeh-native-ui-<uid>.lock`. A killed
  lane can leave a child holding it; find the holder with `fuser` and let it exit,
  never delete the lock.

## Known Linux limits

- **Flatpak runtime is BLOCKED, not merely unverified.** The package builds and
  installs, but the sandbox cannot start: `bwrap` fails to create the required
  namespaces in this environment (`CapEff: 0`). Recorded in
  [reference/quality.md](../../reference/quality.md).
- **Audio output on Debian is now verified at the device, not at a speaker.**
  The earlier state was worse than it looked: every tick reported
  `could not inspect audio output device` (`errors=1200` over a run), which was a
  host configuration fault rather than an OR one, and mixer numbers came from a
  null sink. On 2026-11-13 the host's `card 0: PCH [HDA Intel PCH]` / `ALC3246
  Analog` was available again and the path was re-checked end to end. cpal host
  `Alsa` selects `alsa:default` (F32, 2 channels, 48 kHz); `open` and `start` both
  succeed; ALSA opens through `plug` as `S32_LE`, 48 kHz, 2 channels, period 1024,
  buffer 16384, state `RUNNING`. Over 120 s the device-frame clock advanced
  5 766 145 frames in 120.085 s and its post-warmup drift was **−14.1 ppm**
  (hardware pointer −13.9 ppm), with a stable 52.6 ms clock-to-pointer offset and
  no cumulative drift. Callback cost over 5 631 callbacks: mean 22.3–23.6 µs,
  p99 40 µs, max 111.1 µs against a 21.33 ms period, zero overruns and zero
  callback errors; underrun accounting was proven to work by starving the feeder
  on purpose (276 769–290 817 frames lost), so the zero is a real zero rather
  than an unwired counter. Through `snd-aloop`, OR's own output captured
  **440.000 Hz and 1000.000 Hz at exactly −18.00 dBFS**, bit-identical channels,
  an ideal-sine fit of 2.5e-09 and **153.9 dB SNR**, with 2.999979 s of tone and
  1.000021 s of exact digital silence — samples reach a PCM sink unaltered through
  the real `AudioDeviceOutput`.
  **Physical audibility remains UNVERIFIED and cannot be closed on this box.**
  The codec routes output to the front headphone jack (`Pin-ctls: 0xc0: OUT HP`)
  and this Micro has no internal speaker; with the mixer unmuted and auto-mute
  disabled, a microphone in the room recorded no 440 Hz component (every 2 s
  window ≤ −90.74 dBFS) because nothing is plugged into that jack. So the claim
  this host supports is "the device is opened, its clock is sound, and OR's samples
  reach the digital output bit-exactly", not "a person heard it". The mixer's own
  block cost was measurable on the real device and is unchanged from the null-sink
  rows.
- NVIDIA and AMD GPUs are **UNVERIFIED**; only Intel VAAPI and software paths have
  measurements.
- Single render engine: the UHD 770 is 89.9 % busy on an FFV1 export with the video
  engine idle — compositing, not encoding, saturates this class of GPU.
