# Integrated loudness, and the peak that is not a true peak

Date: 2026-11-17
Revision: `44ef95b5` + this round

## Why a peak meter cannot answer a delivery spec

The Levels panel already reported per-track peak and RMS, a master sum, a limiter
and its ceiling. The matrix row `Loudness metering, spectrum | MISSING` was the
remaining audio gap, and it is a different question rather than a better number:

- a **peak** describes the loudest sample, so a programme that peaks at −6 dBFS can
  be ten decibels quieter than one that peaks at −10;
- **integrated loudness** follows gated energy over the whole programme, which is
  the number a delivery spec asks for and the number a platform normalises to.

## What was built

| surface | what it does |
|---|---|
| `crates/or_audio/src/meter.rs` | `LoudnessMeter` — BS.1770 K-weighting, 400 ms gating blocks, absolute gate at −70 LUFS, relative gate at −10 LU below the ungated mean |
| `Loudness { integrated_lufs, peak_dbfs, measured_blocks }` | one reading per programme, with `distance_from(target)` signed the way a mixer thinks |
| `crates/or_app_bridge/src/api/views.rs` | `LoudnessView` on the preview state beside `master_levels` |
| `apps/or_app/lib/screens/meter_panel.dart` | a readout above the master row: the LUFS value, both distances, and the sample peak |
| `scripts/ui_scenarios/loudness-readout.json` | plays a clip and reads the number off the real panel |

## The decisions

**Weighting is a frequency response, not a correction.** K-weighting is a high
shelf plus a high-pass; the shelf models the head's own gain and the high-pass
removes what a listener cannot hear but a meter would count. The coefficients are
the published 48 kHz set, and the engine's rate is 48 kHz — a different rate would
need its own, and pretending otherwise would make the number wrong with nothing on
screen to show it.

**Two gates, because one is not enough.** The absolute gate at −70 LUFS stops
silence being averaged in. The relative gate at 10 LU below the ungated mean stops
a loud scene being averaged away by nine quiet ones. **Proven able to fail**: with
the relative gate deleted, an 8 s quiet tail moved the integrated loudness by
**6.99 LU** (`an 8 s quiet tail moved the integrated loudness by 6.9879155 LU`).

**The 400 ms block is BS.1770's.** A shorter window follows speech too closely; a
longer one cannot see a transient. A partial block at the end of a programme is
**discarded**, not scaled up: a short block's mean square is a different
measurement.

**Measured before the clamp**, on the same samples the device is about to play — the
argument the master meter already makes. A limiter that worked is still a programme
as loud as it is.

## The field that was named for something it did not measure

The first draft called the peak reading `true_peak_dbtp` and the panel printed
`dBTP`. It measures the **sample** peak: the decoded samples as they arrive, with no
oversampling. Compared against `ffmpeg ebur128` on the same fixture:

| measurement | value |
|---|---|
| OR, integrated | **−21.8 LUFS** |
| `ffmpeg -af ebur128` integrated | **−21.8 LUFS** |
| OR, peak | **−20.6 dBFS** |
| `ffmpeg ebur128` true peak | **−17.57 dBTP** |

The loudness agrees exactly. The peak differs by **3.0 dB** — which is precisely the
margin where a delivery spec's true-peak limit lives, so a report that says `dBTP`
and measures the sample peak is a report that can clear a file that clips between
samples. The field is now `peak_dbfs`, the panel says `sample peak`, the doc comment
records the 3 dB measurement, and the lane asserts the sample reading rather than
claiming a true-peak one.

**A true-peak meter was not built by this round.** It needs the signal oversampled
roughly 4× with a polyphase filter; that was a named open item.

> **Corrected 2026-11-17.** The 3.0 dB in the table above is **not** an
> inter-sample peak. The fixture's audio track is mono and OR's decoder resamples
> it to stereo, where FFmpeg applies a 3.01 dB pan law; measured on its own mono
> track the fixture's inter-sample margin is **+0.03 dB**. The true-peak meter
> was built afterwards and agrees with `ffmpeg ebur128` to 0.01 dB; see
> `docs/evidence/2026-11-17/true-peak.md`.

## Verified against an independent implementation

The screenshot from the real panel reads
`−21.8 LUFS integrated`, `Broadcast +1.2 LU · Streaming −7.8 LU · sample peak`, and
`ffmpeg ebur128` on the same fixture reports `I: −21.8 LUFS`. The agreement is the
point: a meter that only agrees with itself proves nothing.

## A second defect the readout exposed

`MeterPanel.build` returned its "no audio has played yet" empty state whenever
`levels.isEmpty`, **before** anything else was drawn. A programme-level reading does
not depend on a per-track row existing, so the loudness readout would have vanished
exactly when a measured programme had no track row yet — the state a person is in
the moment they open Levels before pressing play. The early return now needs all
three inputs to be absent.

## Gates

| gate | result |
|---|---|
| `or_audio --lib` | **67 passed** (9 loudness lanes) |
| `meter_master_test.dart` | 5 passed (2 loudness readout lanes) |
| `flutter analyze --no-pub` | clean |
| `cargo fmt --all -- --check`, `clippy -D warnings` | clean |
| journey `loudness-readout` | **PASS** 20 steps on macOS |

## Limits

- **No spectrum analyser.** The matrix row bundles "loudness metering, spectrum";
  this round closes the loudness half. A spectrum needs an FFT and a different
  panel, and calling the row done would be a claim about the row rather than about
  the product.
- **No true peak.** Named above, with the measured size of the gap.
- **No loudness normalisation** — the meter reports the distance from a target and
  does not apply it. A "normalise to −14 LUFS" button is one gain write away and is
  deliberately not in this slice, because which target to choose is the person's
  decision and a default would be a guess.
- **48 kHz only.** The K-weighting coefficients are the published 48 kHz set.
- **Debian and Windows journeys were not run** for this slice before it was paused.
