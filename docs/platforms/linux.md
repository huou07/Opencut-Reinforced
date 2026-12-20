# Linux — platform notes

Last reviewed: 2026-12-20

Scope: what is specific to running and shipping Opencut Reinforced on Linux
(Debian/Ubuntu amd64 as the release target) — toolchain, `.deb` and Flatpak
packaging, the Vulkan/VAAPI backend, the headless GPU session model and the known
environment gaps. Commands are in [operations/local-lab.md](../operations/local-lab.md).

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
  [evidence](../evidence/2026-11-14/linux-viewer-texture-lifetime.md).
- **Remote web surface.** The embedded server (ADR 0027) serves the Flutter web
  build from `data/web` beside the executable when one is staged (see
  `scripts/stage_web_bundle.sh`); no fallback editor is served when none is staged.
  `flutter build linux` rewrites the whole bundle directory, so the web build must
  be staged *after* it and before `scripts/package_linux_deb.sh`; the packaging lane
  rebuilds `flutter build web --release --no-web-resources-cdn` and stages it, and
  `.deb` packaging copies the staged tree unchanged. It listens on
  `0.0.0.0:8737` when enabled, so a machine on the same tailnet or VPN reaches it
  without a proxy. The address the Settings row prints is the host's outbound
  address, found by opening a UDP socket toward `192.0.2.1:9` and reading the local
  endpoint; on a host with no route out it prints `127.0.0.1`. There is no auth and
  no firewall rule is added: if the port must be reachable from outside the VPN,
  that is the person's firewall change, not the app's.
- **Getting an app change onto the page.** The page is the `data/web` tree, not
  the running Dart code, so a change to the Flutter app only reaches a browser
  after `flutter build web --release --no-web-resources-cdn` in `apps/or_app` and
  `scripts/stage_web_bundle.sh apps/or_app/build/linux/x64/release/bundle
  apps/or_app/build/web`, then a host restart. The script's first argument is the
  native bundle (a bare `build/linux/...` path is not found — the bundle lives
  under `apps/or_app/build/`). Restarting from a shell with no `DISPLAY` fails
  with `Gtk-WARNING: cannot open display`; under Xvfb this host serves on `:99`.
  Verify the host serves the new tree by comparing `sha256sum main.dart.js` in
  `data/web` with `curl -s http://127.0.0.1:8737/main.dart.js | sha256sum`; the
  hashes matched after the 2026-12-14 stage.

- **What the window paints under Xvfb.** `X_GetImage` on the GTK window
  answers `BadMatch`, which makes the usual screenshot helpers look like a black
  or unreadable window; the window is drawing. `xwd -id <window> -silent` dumps
  it (1280×720×4 here) and its payload converts to a normal picture: the Demo
  project's viewer, inspector and timeline are all there (2026-12-14, display
  `:99`, bundle built from `219bd43d`). Capture with
  `DISPLAY=:99 xwd -id $(xwininfo -root -tree | grep -o '0x[0-9a-f]*' | head -1) -silent > win.xwd`
  and read the 32-bit BGRA payload after the header, colour map and window name.
  So the desktop surface *can* be verified by a screenshot lane; only the
  `X_GetImage` route is unusable.
- **Running the development bundle.** A `flutter build linux` tree does not ship
  the FFmpeg shared libraries: `libor_app_bridge.so` needs `libavutil.so.60` and
  friends from the FFmpeg install it was built against, so launching the bundle
  without them makes the bridge fail to load and the window shows "Opencut
  Reinforced could not start its Rust bridge" (on a display without a compositor
  it can instead stay black, because nothing paints before the first frame).
  Launch it with the install's `lib` on the loader path, e.g.
  `LD_LIBRARY_PATH=$HOME/or-build/ffmpeg-8.1.3-install/lib ./or_app`; a packaged
  install carries the libraries itself and needs nothing. Measured on
  2026-12-13 while restarting the host behind `http://127.0.0.1:8737/`.
- **Starting a host by hand.** `OR_OPEN_PROJECT=/path/to/project.orproj` opens that
  project at launch instead of whatever the window last had, which is what a
  headless test host, an agent run, or a scripted restart needs; the remembered
  session is deliberately not consulted when it is set. `OR_RECOVERY=apply` (or
  `discard`) settles a pending recovery checkpoint without the dialog — that
  dialog otherwise waits for a person, and a launch with nobody at the keyboard
  parks at "1 recovery available" with the browser surface never starting.
  Unset, both behave as before: restore the session, ask about recovery.
- **Staging a web bundle survives no rebuild.** `scripts/stage_web_bundle.sh`
  copies `build/web` beside the desktop binary at `data/web`; `flutter build
  linux` replaces that tree, and a running host resolves the bundle directory
  once, at startup. The order that works is build, stage, then launch — measured
  2026-12-14 when a host launched after a rebuild served the small fallback page
  at `/` (577 characters of text, no canvas, no `flt-semantics` nodes) while the
  API answered normally.
- **Lane lock.** The native UI lane holds `/tmp/aeh-native-ui-<uid>.lock`. A killed
  lane can leave a child holding it; find the holder with `fuser` and let it exit,
  never delete the lock.

## Known Linux limits

- **Flatpak runtime is BLOCKED, not merely unverified.** The package builds and
  installs, but the sandbox cannot start: `bwrap` fails to create the required
  namespaces in this environment (`CapEff: 0`). Recorded in
  [reference/quality.md](../reference/quality.md).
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

## Profiling

Scope: how to measure on the Debian host, how to attribute cost to CPU or GPU, the
measured stage ladder, and which conclusions this host cannot support. Rows and
commands live in
[reference/export-performance.md](../reference/export-performance.md).

| Name and purpose | When to read | Filepath |
|---|---|---|
| Export performance — measured rows and the benchmark command | You need a row or a cross-host comparison | `docs/reference/export-performance.md` |
| Media capability matrix — measured import/decode/encode rows | You need a codec claim for this host | `docs/reference/media-capability-matrix.md` |
| Hardware profiles — detected GPU, opened encoders, chosen plan | You are explaining a fallback on this host | `docs/reference/hardware-profiles.md` |

### Method

- **Run inside a real compositor.** Headless Weston on the UHD 770 for anything that
  claims GPU work; `xvfb-run` with `LIBGL_ALWAYS_SOFTWARE=1` is software and must be
  labelled as such.
- **Attribute before optimizing.** Export stages come from the writer's per-frame
  timings; whole-process cost comes from `perf stat` (5.86 CPUs of 20 used, IPC 4.40
  on P-cores and 3.68 on E-cores, 62.4 % cache-miss rate on the FFV1 workload).
- **GPU engine counters decide whether the GPU is the bottleneck.** On an FFV1
  export the single render engine is 89.9 % busy while the video engine is at 0 %:
  compositing saturates this GPU class, encoding does not.

### Stage ladder at `d2338eba` (600 frames, 1080p Quality)

| Profile | fps | Dominant stages (median) |
|---|---|---|
| MP4 | 85.9 | `decode` 10.03 (software H.264 in the then-shipped `--disable-asm` prefix) → `wait` 5.88 → `encode` 2.23 (VAAPI) |
| MKV | 63.3 | `render` 15.69 (`compose` 13.37), `encode` 10.75, `wait` 4.70 |
| WebM | 51.3 | `encode` 16.94 (p95 22.54), `render` 16.17 (`compose` 13.77) |

Preview holds the rate (29.87/29.98/29.90 fps) with a wider tail than macOS: tick
p95 16.6–21.4 ms, seek p50 60.5 ms, scrub p50 28.8 ms, the top stage being GPU
compositing followed by `decoder_frame`.

### What this host cannot establish

- **Real-device audio is UNVERIFIED.** There is no audio output device; every tick
  logs `could not inspect audio output device` (`errors=1200` across a run). Mixer
  block costs measured here come from a null sink and prove the CPU cost, not device
  continuity.
- **The Flatpak sandbox is BLOCKED, not unverified.** `bwrap` cannot create the
  required namespaces in this environment (`CapEff: 0`); see
  [reference/quality.md](../reference/quality.md).
- **NVIDIA and AMD are UNVERIFIED.** Only Intel VAAPI and software paths have
  measurements; do not generalise an Intel row to other vendors.
- The stage ladder above was taken in a `--disable-asm` prefix, which FFmpeg
  configure turns into `arch=c` (no SSE/AVX at all). The recipes stopped passing
  it on 2026-11-12, so a `decode`-heavy row from that table is a property of the
  old build, not of the codec. The canonical `~/or-build/ffmpeg-8.1.3-install`
  prefix on this host was rebuilt from the fixed recipe the same day
  (`ARCH_X86_64 1`, `HAVE_SSE2 1`, `HAVE_AVX2 1`, `HAVE_X86ASM 1`), and its
  whole-project MP4 row moved from 93.2 to 188.1 fps
  ([2026-11-12-simd-build.md](../reference/performance/2026-11-12-simd-build.md)).
  The ladder's stage shares have therefore shifted; treat the table as the
  pre-change shape, not as a description of the current build.

### Known limits

- The native UI lane lock `/tmp/aeh-native-ui-<uid>.lock` can be held by an orphaned
  child of a killed lane. Identify it with `fuser` and wait; deleting the lock
  corrupts concurrent runs.
- The i5-13500T is a 2P+8E part: thread-count sweeps move non-linearly (libvpx VP9
  went 19 745 ms at 1 thread to 10 140 ms at 12 threads, 1.95×), so a thread count is
  not a portable tuning.
