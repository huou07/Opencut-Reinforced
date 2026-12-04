# A true peak, and a recorded gap that was never one

The Levels panel reported a **sample** peak and said so, because a meter that
claims dBTP while reading decoded samples can clear a file that clips between its
samples. The Matrix carried "true-peak metering (dBTP)" as **MISSING** with one
sentence of justification: it needs ~4× oversampling with a polyphase filter, and
the two readings differ by **3.0 dB** on the fixture.

That last number was wrong, and it was wrong in a way that mattered. This page
records the meter, the correction, and how the correction was found.

## What was built

`TruePeakMeter` in `crates/or_audio/src/meter.rs` oversamples 4× with
**BS.1770-4 Annex 2's own interpolation filter** — twelve taps per phase, the
published coefficients, not a filter designed here. That choice is the point: a
dBTP number exists to be comparable to a delivery spec's meter and to
`ffmpeg ebur128`, and both are this filter. A better filter would report a
different number and be wrong about what a spec means.

The meter keeps eleven samples of history across blocks. A twelve-tap filter that
reset per block would miss every peak straddling a boundary, which at a few
thousand frames per block is a specific place a transient lands rather than a
rare event. A lane proves chunking does not change the number.

`Loudness` gained `true_peak_dbtp: Option<f32>`. `None` rather than `-120 dBTP`
before anything is heard: a programme nobody has played has not been measured,
and a floored reading is a claim about a measurement that did not happen. The
sample peak keeps its floor because a panel draws a bar for it.

The panel now states both, the spec's number first:

```text
true peak -17.6 dBTP · sample peak -20.6 dBFS
```

## The defect the lanes caught first: a filter started on zeros

The meter's own lane failed on the case that looks easiest. A 1 kHz tone at 0.5
amplitude sampled at its own crest has **no** inter-sample peak — the samples
already reach the crest — yet the meter read **−5.03 dBTP** against a sample peak
of **−6.02 dBFS**: 1 dB of peak that does not exist.

The cause was the filter's startup, not its coefficients. A twelve-tap window
initialised to zeros is a step function, and the interpolator's response to a step
overshoots. Priming the whole window with the **first sample it sees** turns that
step into the constant signal the filter was designed to pass at unity.

This is the reason the lane is written as a pair. A "quarter-rate tone reports its
crest" lane alone would have passed with a constant +3 dB offset on every
frequency, which measures nothing. The crest lane and the no-excursion lane
together pin both ends.

## The recorded "3.0 dB gap" was an upmix, not a true peak

The previous evidence page compared OR's sample peak with `ffmpeg ebur128`'s true
peak on `crates/or_media/tests/fixtures/long720_h264_aac.mp4` and read a 3.0 dB
difference. Measured here, on the same file:

| measurement | value |
|---|---|
| `ffmpeg ebur128` true peak, audio taken as the **mono** track it is | **−17.6 dBTP** |
| `ffmpeg astats` sample peak of that same mono signal | −17.57 dBFS |
| **inter-sample margin** | **+0.03 dB** |
| OR's sample peak on its own decode path | −20.58 dBFS |
| `ffmpeg` sample peak after `-ac 2` (the same path) | −20.58 dBFS |
| difference from the mono source | **−3.01 dB** |

The fixture's audio track is **mono** (`ffmpeg -i …` reports `channels=1`), while
OR's decoder resamples every source into stereo
(`resampling::Context::get2(… ChannelLayout::STEREO …)` in
`crates/or_media/src/decoder.rs:656`), and FFmpeg's mono→stereo conversion applies
a **3.01 dB** pan law. The 3.0 dB that was recorded as an inter-sample peak was
that attenuation.

A hand-written 8× windowed-sinc interpolation of the raw mono samples, run over
the loudest 8 000-sample region, found a peak of **−17.571 dBFS** against a sample
peak of **−17.571 dBFS**: the fixture has essentially no inter-sample excursion at
all. The three measurements agree.

**The two are now reported apart**, which is the durable fix: a sample peak says
what the converter writes, a true peak says what a delivery spec rejects, and
neither can be inferred from the other by adding a constant.

## Verified against an independent implementation

| fixture | OR true peak | `ffmpeg ebur128` |
|---|---|---|
| `long720_h264_aac.mp4` decoded to stereo 48 kHz | **−17.56 dBTP** | **−17.6 dBTP** |
| its integrated loudness, same file | −18.76 LUFS | −18.8 LUFS |
| a quarter-rate tone at 45°, analytic crest −20.00 dBTP | **−19.65 dBTP** | −19.4 dBTP |

The tone row is where the two can differ, and the difference is informative: the
analytic crest of that synthetic signal is exactly −20.00 dBTP, `ffmpeg` reads
−19.4 and OR reads −19.65. Both meters overshoot slightly near Nyquist because a
twelve-tap interpolator is not perfect there; OR is 0.35 dB from the analytic
value and FFmpeg 0.6 dB. On real programme material the two agree to 0.04 dB.

## Gates

| gate | result |
|---|---|
| `or_audio --lib` | **71 passed** (4 true-peak lanes) |
| `cargo test -p or_app_bridge --lib` | 130 passed, 13 ignored |
| `meter_master_test.dart` | 7 passed (2 peak-statement lanes) |
| `flutter analyze --no-pub` | No issues found |
| `flutter_rust_bridge_codegen generate` | clean, 6 files, only the expected additions |

## Limits

- **The oversampling is 4×, as the standard specifies.** A "true peak" is by
  definition the peak of a reconstruction, and a reconstruction is approximate;
  4× with this filter is what makes the number comparable, not what makes it
  exact.
- **The channel count still changes the number**, and correctly: a mono source
  mixed to stereo at −3 dB is a quieter signal. What this round fixed is that the
  change no longer hides inside a peak that claimed to measure something else.
- **The spectrum analyser is still not built.** It shares a row with loudness in
  the matrix and needs an FFT and a panel of its own.
