# 2026-11-13 — Debian audio: device, clock, callback and loopback signal

Last reviewed: 2026-11-13

Scope: the Debian host (`ssh debian`, Intel i5-13500T, Debian 13, kernel
7.2.6+deb13-amd64, Dell OptiPlex Micro 7010), repo `/home/huou07/or-mission` at
`1bfd72e4` with a clean tree. This page replaces the `UNVERIFIED` state that the
mission checkpoint carried for real-device audio on that host. It also records one
defect the exercise found, because a verification pass that finds nothing when
something is broken is not a verification pass.

## Why it was unverified, and what changed

The checkpoint's reason was mechanical: every tick reported
`could not inspect audio output device` (`errors=1200` over a run), so the only
mixer numbers available came from a null sink. That was a host configuration
fault, not a product one. On this pass `card 0: PCH [HDA Intel PCH]` with codec
`ALC3246 Analog` was present and usable, so the path was exercised end to end.

## What was measured

**Device and configuration.** cpal host `Alsa`, device `alsa:default`
("Default Audio Device"), `default_output_config` = F32, 2 channels, 48 kHz. The
`default` PCM is dmix/plug, which advertises 640 nonsensical ranges (1–64 channels,
4 kHz–4.29 GHz); OR's ranking in `crates/or_audio/src/device.rs:143` still lands on
`("F32", 2, 48000, score 0)`, so a pathological range list does not mislead it.
What ALSA actually opened (`/proc/asound/card0/pcm0p/sub0/hw_params`):
`MMAP_INTERLEAVED`, `S32_LE`, 2 channels, 48 kHz, `period_size 1024`,
`buffer_size 16384` — `plug` converts OR's F32 to S32_LE.

**Open and start.** `AudioDeviceOutput::open` → ok, `start` → ok, then
`state: RUNNING` with the probe as `owner_pid` and 21 505 device frames already
advanced. No `NoOutputDevice`, `NoSupportedConfiguration`, `Device(..)` or
`Stream(..)`. Two concurrent opens both succeed through dmix.

**Deadline.** Over 5 631 callbacks in 120 s: mean **22.3–23.6 µs**, p50 30 µs,
p99 40 µs, p999 50 µs, max **48.9 / 65.7 / 111.1 µs** across three runs, zero
callbacks over 10 ms, zero callback errors. The period is 1024 frames = 21.33 ms,
so the headroom is about three orders of magnitude.

**Underruns.** Zero frames lost with a fed producer at any run length. The
accounting itself was shown to work by starving the feeder deliberately:
290 817 frames lost at prefill 0, 276 769 at prefill 12 000, 277 505 at 48 000. So
the zero is a real zero and not an unwired counter. OR exposes no underrun counter
through `AudioDeviceOutput`, which is why this needed an instrumented copy.

**Clock and drift.** 60 s: 2 883 585 clock frames in 60.035 s (48 031.96 fps);
120 s: 5 766 145 frames. Post-warmup least-squares drift on card 0: clock
**47999.325 fps (−14.1 ppm)**, hardware pointer 47 999.332 (−13.9 ppm); on the
loopback card clock 48 000.119 (+2.5 ppm) and pointer 48 000.008 (+0.2 ppm). Per
30 s windows after 30 s: −18.9 / −11.0 / −16.9 ppm. Whole-run fits are inflated
(+155 ppm card 0, +367 ppm in one loopback run) purely by the dmix launch
transient, which is why the post-warmup figure is the one quoted. The
`clock − hw_ptr` offset settles at a **constant 2 523 frames (52.6 ms)** from 40 s
to 120 s (per-20 s means 31.2 → 48.6 → 52.5 → 52.5 → 52.6 → 52.6 ms) and 1 360
frames (28.4 ms) throughout on loopback. It sawtooths in 252-frame steps because
the dmix pointer moves in those increments against 1024-frame callbacks: a polling
artefact, not sample loss. `clock_seconds − wall` stays within
+0.0000..+0.0786 s and is not monotone.

**Lifetime.** `reopen 3` → 48 591 / 48 601 / 49 100 fps, device released on Drop,
no busy error. `restart 3` (seek-style reopen at 0/1/2 s) → no cross-restart
contamination. `stall` (300 ms feeder starvation mid-run) → 11.95 s of playback
survived, final state `RUNNING`, no crash.

## The defect found: a recovered xrun reported as a dead device

`output.failed()` latched true within **0.13–0.6 s of every card-0 run**, with a
healthy feeder and OR's own prefill order. The instrumented copy recovered the
payload that the shipped code discards:

```
stream_error=A buffer underrun or overrun occurred. debug=Error { kind: Xrun, message: None }
```

`crates/or_audio/src/device.rs:266` did
`move |_| error_failed.store(true, Ordering::Relaxed)` — the payload dropped, the
flag never cleared — and `crates/or_app_bridge/src/preview.rs:795` and `:804` turn
that into "The audio output device stopped." So **any OR preview on this host
would show a false audio-device-stopped error while audio played correctly**.
Raw cpal reproduced the same xruns independently of OR (7 of 8 runs, 14 events,
first at 0.045 s); OR's data callback never failed (`callback_errors=0`) and
1 ms status polling saw zero non-`RUNNING` samples in every run. Loopback (hw)
runs of OR had `stream_errors=0` in 3 of 3, which pins the source to the dmix
startup path rather than to the mixer. The fix classifies the error kind: an xrun
counts, everything else latches, and the count is folded into the message a real
stop eventually shows. See
[linux README](../../platforms/linux/README.md#known-linux-limits) for the durable
statement and `crates/or_audio/src/device.rs::only_an_xrun_counts_as_recoverable`
for the test.

## Loopback: the signal really is OR's

`snd-aloop` was loaded, OR's own stream was sent to it with `ALSA_CARD=Loopback`
(which redirects the ALSA `default` PCM, so no repo change), and the output was
captured with `arecord -D hw:1,1 -f S32_LE -r48000 -c2`. An 8 s known-content
fixture came back as:

- tone starting at frame 41 410 (0.862708 s), **143 999 frames = 2.999979 s** of
  440 Hz at peak **−18.000 dBFS**;
- **48 001 frames = 1.000021 s of exact digital silence** (peak 0.000000000);
- then 1 kHz at −18.00 dBFS.

Measured frequencies **440.000 Hz** and **1000.000 Hz**; `max|L−R| = 0.000e+00`
(bit-identical channels); ideal-sine fit `max_abs_err = 2.5e-09`, **SNR 153.9 dB**.
A 60 s capture stayed flat at 440.00 Hz / −18.00 dBFS with a level step to
−30.00 dBFS in the pattern's 20–25 s window and no wander over the minute.

## What this does not prove

**Physical audibility is UNVERIFIED and cannot be closed on this machine.** A
microphone capture works (`arecord -D plughw:0,0`, capture at 63/100 %), but a
440 Hz playback through the speakers left **no 440 Hz component** in it (all 2 s
windows ≤ −90.74 dBFS at 440 Hz against a −43.7 dBFS noise floor). Root cause:
`Master` was `0 [0%] [-65.25dB]` and `Auto-Mute Mode` Enabled; raising Master to
87 and disabling auto-mute changed nothing, because the codec routes output to
`Pin-ctls: 0xc0: OUT HP` on a front headphone jack with nothing plugged in and
this Micro has no internal speaker. Both mixer controls were restored afterwards.

So the correct claim for this host is: **the OS recognises the device, OR opens it
and really drives it, the clock is sound to −14 ppm over two minutes, the callback
holds a 21.33 ms deadline with three orders of magnitude to spare, and OR's
samples reach a PCM sink bit-exactly.** "A person heard it" is not claimed.

## Commands

```
# scratch probe: path-deps on crates/{or_audio,or_core,or_runtime} + cpal =0.18.1
cargo build --release      # in /tmp/or-audio-probe
/tmp/or-audio-probe/target/release/or-audio-probe report|open|long 120|phase 120|reopen 3|restart 3|stall 12|instr 60 12000 feed
# loopback
sudo modprobe snd-aloop
ALSA_CARD=Loopback /tmp/or-audio-probe/target/release/or-audio-probe fixture 8 &
arecord -D hw:1,1 -f S32_LE -r48000 -c2 -d 9 cap_or.wav
sudo modprobe -r snd-aloop
# raw cpal comparison
/tmp/or-audio-probe/target/release/cpalerr 6 default
```
Environment for every command: `PATH=$HOME/.cargo/bin:$HOME/or-build/flutter/bin:$PATH`,
`LD_LIBRARY_PATH=$HOME/or-build/ffmpeg-8.1.3-install/lib`, `FFMPEG_INSTALL_PREFIX`
set, `cd ~/or-mission`. rustc/cargo 1.98.0, alsa-lib 1.2.14. The probe lives only in
`/tmp`; the repo tree was left clean.
