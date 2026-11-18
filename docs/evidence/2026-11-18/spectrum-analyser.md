# A spectrum analyser, and a lane that measured the leak it was hunting

Revision: `d349df26` plus this slice, macOS (Apple M5), 2026-11-18.

## What was missing

`docs/reference/capability-matrix.md` carried "Spectrum analyser — **MISSING** — Needs
an
FFT and a panel; the loudness half of the old row is done". The loudness meter
answers *how loud*; nothing in the tree answered *loud where*, which is the question
behind a rumble under a voice, a hiss under dialogue, or a bus that is bright because
nothing tames it. Every one of those decisions was being made by ear and checked by
exporting.

## The transform

`crates/or_audio/src/spectrum.rs` is new. `fft_in_place` is an iterative radix-2
Cooley–Tukey transform, written here rather than taken as a dependency: 2048 points is
a small, fully testable amount of arithmetic, and a spectrum that decides what a
person hears is worth being able to read line by line. A dependency would also have
had to pass `scripts/licence_audit.py` for a feature this size.

Constants: `SPECTRUM_FFT_SIZE = 2048` (23.4 Hz per bin at 48 kHz, 43 ms of programme),
`SPECTRUM_BANDS = 32` log-spaced from `SPECTRUM_LOW_HZ = 40` to `SPECTRUM_HIGH_HZ =
16_000`. The top is deliberately below Nyquist: the top 8 kHz carries almost nothing a
person mixing dialogue acts on, and stretching the display there would spend half its
width on it.

Three decisions worth recording:

- **A band reports its loudest bin, not its total energy.** A total makes every low band
  dwarf every high one — there are far more hertz down there — and what a person looks
  for in a spectrum is the spike, not the integral.
- **A Hann window, because a rectangular one leaks.** An unwindowed transform shows a
  tone in every band, falling off so slowly that a loud bass note hazes the whole
  display.
- **The window is unfilled until it is full.** The buffer starts zeroed, so analysing
  half a window reports a tone at a level it does not have plus a step in the time
  domain — the same class of mistake the true-peak filter made before it was primed.

## The lane that first measured the leak it was hunting

The leakage lane asserted that a 300 Hz tone sits at least 40 dB above the band two
octaves up. It passed — and it **also passed with the window deleted**, which is the
failure mode that matters. Measuring both readings was what explained it:

```
with the Hann window:  gap = 108.5 dB   (tone -1.1 dB, 1.2 kHz -109.7 dB)
window deleted:        gap =  43.2 dB   (tone  4.5 dB, 1.2 kHz  -38.6 dB)
```

Forty dB is simply what an unwindowed transform measures at that distance, so the
probe sat inside the leak it was supposed to be outside. The threshold is now 60 dB,
which is between the two readings, and the lane fails the moment the window is
dropped. The evidence page for the true-peak round made the same point about its own
first draft: a threshold is only a test if the mutant lands on the wrong side of it.

## The surface

- **Analyser state.** `SpectrumAnalyser` is a rolling window, one per preview runtime,
  fed from the same block the master meter and the loudness meter read — after the
  master bus, before the clamp, because a limiter that worked is still a programme.
- **The snapshot carries it.** `ProjectPreviewStateView` gained `spectrum_db` and
  `spectrum_edges_hz`. The edges travel with the data rather than being hard-coded in
  the panel: the analyser owns the band layout, and a display that assumed its own
  would draw axis labels over someone else's numbers.
- **Panel.** `apps/or_app/lib/screens/spectrum_panel.dart`, drawn under the loudness
  readout in the Levels panel. Every bar scales against the same −120 dBFS floor the
  meters use, so a quiet mix and a loud one are comparable by eye instead of each
  being normalised to its own maximum — which would draw silence as a shape.
- **States.** An unmeasured spectrum says "waiting for a full window" rather than
  drawing thirty-two empty bars, and the loudest band is named in words
  (`Spectrum: loudest band 1.2 kHz at -20.0 dB`) because "which band is that" is the
  first question the picture raises.

## Lanes

`crates/or_audio/src/spectrum.rs`, module `spectrum_tests`, eight tests:

| Lane | What it holds down |
|---|---|
| `the_transform_of_a_known_pair_is_known` | the butterfly's direction: DC is the sum, Nyquist the difference |
| `a_tone_lands_in_the_band_that_contains_it` | the transform, the window and the band mapping together |
| `two_tones_are_two_peaks` | the display is not one bar in disguise |
| `a_loud_tone_does_not_haze_the_neighbouring_bands` | the window (proven red by deleting it) |
| `the_level_tracks_the_amplitude` | a tenfold amplitude reads 20 dB |
| `silence_reads_as_the_floor` | the floor is the meter's own, not zero |
| `a_partial_window_says_how_much_it_has` | a window is not analysed before it is full |
| `the_bands_tile_the_analysed_range` | no gaps and no overlaps between bands |

Proven red two ways: swapping the butterfly's difference and sum failed
`a half-scale tone must read near its own level, got -17.24543 dB`; deleting the window
failed the leakage lane once its threshold was placed between the two measured gaps.

`apps/or_app/test/spectrum_panel_test.dart` adds nine Dart lanes over the scale
arithmetic, the label formatting and the two widget states, and was proven red by
replacing the scale with a constant.

## What this does not do

- **No EQ from the display.** A person can see the spike and still has to reach for the
  EQ; clicking a band to cut it is not built.
- **No per-track spectrum.** Only the summed output is analysed. A per-track spectrum
  would need one analyser per track and a panel that shows one at a time.
- **No spectrogram.** This is a moment, not a timeline.
- **The FFT is not the fastest possible.** It is O(n log n) with precomputed twiddles by
  rotation and no SIMD. At 2048 points on one block per buffer it was measured nowhere
  near the audio deadline, and optimising it now would be optimising the part that is
  not the cost.
