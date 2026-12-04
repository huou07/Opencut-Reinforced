# Pitch shift — a transposition that keeps the clip's length

**Date:** 2026-11-19
**Revision:** the export-gate slice onward (`21c1e9d4` .. this commit)
**Host:** macOS M5 (10 cores), Debian i5-13500T, Windows Core 5 120U

## The gap

The capability matrix said, in as many words, "**Pitch shift is still not built**:
moving the dry signal's pitch is a phase vocoder or a resampler with time
alignment, not another delay line." That sentence was correct about the difficulty
and wrong about the need: a voice recorded slightly flat, a music bed that has to
sit a tone lower under a narration, or a comedic octave are all ordinary edits,
and every one of them was impossible without leaving OR.

A resampler is the tempting shortcut and it is a different edit: playing a clip
back faster raises pitch AND shortens it, so an octave up halves a three-second
line. What a person means by "shift the pitch" is that the clip keeps its place on
the timeline.

## The implementation

`PitchShiftSettings { semitones_hundredths: i16, mix_hundredths: u16 }` in
`crates/or_core/src/timeline.rs`, bounded to `MAX_SEMITONES_HUNDREDTHS = 2_400`
(two octaves each way). `DEFAULT` is a shift of ZERO at full mix, so opening the
inspector section changes nothing; `NONE` is a zero mixture. `is_silent()` is
`mix == 0 || semitones == 0`, which is the rule that keeps a stage that adds
nothing out of the project file.

`or_audio::PitchShift` is a granular shifter with two read heads:

- one grain is `PITCH_GRAIN_FRAMES = (40 * 48_000) / 1_000` (40 ms). A shorter
  grain buzzes at the grain rate; a longer one smears transients.
- the read heads advance at `ratio - 1.0` frames per frame, so the delay between a
  head and the writer closes by one grain over one grain — the pitch change — and
  the jump back to the start of the next grain is what keeps the length.
- reads are INTERPOLATED. A nearest-sample read quantises the sweep into steps.
- `process` is a REPLACEMENT (`dry * (1 - mix) + shifted * mix`), unlike the echo,
  the chorus and the room, which are sends: a person who asks for a shift wants
  the shifted copy, not the original with a transposed ghost.
- the chain runs gate → voice → EQ → compressor → echo → chorus → **pitch** →
  reverb. After the doubling, because shifting a shimmer is a different effect;
  before the room, so the room diffuses the pitch the clip actually has.

## The engine defect: interference that sounded like tremolo

The first version gave BOTH read heads a raised-cosine window over the WHOLE
grain and relied on the two windows summing to one. They do sum to one, so the
level is preserved at every instant — which is exactly why the mistake is
attractive. But it also means both heads are audible for the whole cycle, reading
the same tone at positions half a grain apart. Their relative phase sweeps through
nearly nine complete rotations per grain at 440 Hz, and two copies of a tone
whose phase difference rotates produce amplitude modulation at that rotation rate:
a 25 Hz pulse on every sustained note.

Measured, not guessed:

```
a shifted tone must keep a steady level; the quietest 5 ms window is 65% of the loudest
```

and the spectrum's loudest bin sat on a SIDEBAND — `peak 470.0` for a true 440 Hz
tone shifted an octave from 220 Hz.

The fix is a flat-topped window per head with short raised-cosine edges: between
fades exactly ONE head is non-zero, so the tone passes with no interference at
all, and the two heads crossfade only where one is leaving and the other has
arrived — a fifth of a grain. The same lane now reads well above 0.7, and raising
`PITCH_FADE_FRACTION` back to 1.0 (recovering the old design) fails it at 67 %.

## The measurement defect: three estimators that lied

Getting the frequency right took four attempts, and the three failures are worth
recording because each one looked reasonable:

1. **A per-sample-square "Goertzel"** returned the SAME energy at every candidate
   (16.8, 64.9, 473.3 …). It summed squares per sample instead of accumulating one
   complex sum, so it never measured a frequency at all. Two lanes were vacuous
   for as long as it lived.
2. **A corrected DFT projection** reported 470 Hz for a 440 Hz tone.
3. **Autocorrelation** over many grains reported 449 Hz.
4. **A baseband phase difference** — two half-window complex mix-downs, then
   `arg(S2 × conj(S1))` — reports the rotation rate, which IS the frequency error.
   The symmetric sidebands cancel in the difference, which is why this one is not
   pulled toward a sideband like the other three.

Residual: −1.73 Hz at 440 Hz, about 7 cents. That is two-head interference inside
the measured window, not a rate error, so the lanes assert `offset.abs() < 3.0` and
say so in the lane rather than hiding it behind a loose bound.

## Surfaces

- CLI: `or timeline set-clip-audio --pitch-semitones -24..24 [--pitch-mix N]
  [--clear-pitch]`. Semitones are whole numbers because that is the smallest step
  a musician asks for; out of range is a USAGE ERROR, not a silent clamp.
- Bridge: `pitch_present` / `pitch_semitones_hundredths` / `pitch_mix_hundredths` /
  `update_pitch` on `ProjectTimelineAudioSettingsView`, written by `audio_stages`
  under the same keep-what-was-not-named rule every other stage follows.
- Inspector: a `PITCH` section with a signed shift slider centred on zero, a mix
  slider, and a note that formants move with the pitch.
- File: `AudioSettings.pitch` with `skip_serializing_if`, so NO version bump — an
  older build opens such a project unchanged.

## What this is not

- Formant preservation was not here when this page was written. It is now, as an
  opt-in switch — see `docs/evidence/2026-11-25/a-voice-that-keeps-its-shape.md` —
  and the default still moves the whole spectrum, so this page's account of the
  DEFAULT behaviour stands.
- No phase vocoder, so no artefact-free transient handling: a hard consonant
  through a large shift smears by up to one grain.
- No per-band or per-note editing, no time-stretch independent of pitch, no
  automatic correction against a reference pitch.
- The engine runs on the CPU. There is no GPU path for it and none is claimed.
