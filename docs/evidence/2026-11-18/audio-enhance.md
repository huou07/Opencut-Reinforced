# Enhance Audio: one control over the DSP that already existed

Date: 2026-11-18. Host: macOS (Apple M5).

## What was there, and what was missing

The DSP exists: a noise gate, hum/de-ess/de-reverb, a three-band EQ and a compressor,
all reachable through `or timeline set-clip-audio` and the inspector. Reaching a usable
result for a voice recording means setting eight interacting numbers, and there is no
way for a person who is not an audio engineer to know that 9 dB of gate with 44 % de-
reverb and a +2 dB lift at 3 kHz is "an interview recorded in a kitchen".

`crates/or_core/src/audio_enhance.rs` is that knowledge written down once: a recipe
mapping ONE strength and ONE intent onto the four stages the engine already runs. It
adds no DSP. What it adds is a control a person can use and a recipe a lane can hold
down.

## The recipe

`enhance_recipe(preset, strength_hundredths, mains_hz) -> EnhanceRecipe`, with
`VoicePreset::{Focused, Natural}`.

Everything scales from strength by INTEGER arithmetic, because these are settings, not
samples: a float here would make the recipe unreproducible across builds. Zero strength
is the identity for every stage.

| Stage | Focused at 100 % | Natural at 100 % |
|---|---|---|
| gate | 12 dB, capped at min(engine limit, 16) | 7 dB |
| de-ess | 45 | 28 |
| de-reverb | 55 | 35 |
| presence at 3 kHz | +2.5 dB | +1.2 dB |
| low shelf at 120 Hz | −2.0 dB | −2.0 dB |
| compressor | −18 dB threshold, 3:1, 12 ms attack, 180 ms release | −15 dB |

The low end is CUT rather than boosted because a close microphone's proximity effect is
what makes a voice sound boomy; cutting it is what makes room for the presence band.
The compressor is a gentle 3:1 because a compressor on speech is there to hold the
level steady rather than to be heard.

The two presets differ in a DIRECTION rather than in magnitude — Focused removes more
room and lifts presence further — because otherwise the choice would be a strength
slider with two names. A lane asserts that direction, and it is proven red by making
both presets produce the same numbers (`a focused preset takes more room out: 35
against 35`).

## The rule that shaped it: never ruin speech

Over-denoising is the failure mode that destroys a voice: a gate that closes between
words eats the consonants, and a de-esser past 60 % starts turning "s" into "th". So the
gate is capped BELOW the engine's own limit — `MAX_NOISE_REDUCTION_DECIBELS.min(16)` —
and a lane asserts that even full strength leaves headroom
(`even_full_strength_leaves_the_gate_headroom`). "100 %" is therefore a strong setting,
not a destructive one.

A mains frequency the engine cannot notch (anything but 50 or 60) leaves hum removal OFF
rather than placing a filter at an arbitrary frequency, where it would remove a band of
the VOICE instead of the hum.

## Non-destructive, and what that means precisely

`apply_recipe` writes exactly four fields of `AudioSettings`:
`noise_reduction_decibels`, `voice_enhance`, `eq`, `compressor`. It never touches gain,
pan, fades or automation. Proven red by adding `settings.gain_millidecibels = 0` to the
apply step: `and it must not touch the clip's level, pan or fades: left: (0, 2500, …)
right: (-640, 2500, …)`.

**Zero strength CLEARS those four stages.** This is the reset a person needs: a clip that
has been enhanced must get its sound back without undoing an edit they do not remember
making. The first draft of the lane asserted the settings were UNCHANGED and failed with
`noise_reduction_decibels: 0` against the fixture's `9` — the lane was asking for the
wrong thing, and the doc comment on `changes_anything` now says that `false` means "adds
no stage", never "writes nothing".

## The verb, and the defect only it found

`or timeline enhance-audio --clip CLIP_ID [--strength 0..100] [--preset voice|natural]
[--mains-hz 0|50|60]`. Defaults: strength 60, preset voice, mains 0.

`timeline.clip.update` carries the WHOLE clip — `clip_id`, `timeline_duration`,
`content`, `settings` — and `deny_unknown_fields` on its arguments means a payload with
only `settings` is refused as `INVALID_ARGUMENTS`. That is what the first run answered
("operation arguments are invalid"), and the lane is proven red by restoring the short
payload. The duration and content are the clip's own, read immediately above, so passing
them through is a copy rather than a decision.

A real run on a scratch project with a hand-written 1 s stereo WAV:

- `--strength 80 --preset voice --mains-hz 60` → gate 9 dB,
  `voice_enhance { hum_hz: 60, de_ess: 36, de_reverb: 44 }`, mid +2 000 millidecibels,
  low −160, compressor threshold −18 000.
- `--strength 50 --preset natural` → gate 3 dB, de_ess 14, de_reverb 17, presence +600.
- `--strength 0` → gate 0, `eq: null`, `compressor: null`, `voice_enhance: null`, and
  `changed: true` because stages were removed.

Nine model lanes plus one through the verb; two mutants proven red.

## What this is not, and the honest answer to Part D

The mission asked for a learned speech enhancer, naming DeepFilterNet, RNNoise and WebRTC
Audio Processing, with metrics (SNR, SI-SDR, intelligibility) and a license audit. **None
of that exists here.** The tree has no inference runtime — no ONNX Runtime, no `ort`, no
`tract`, no model loader — so shipping a learned model would mean adding a runtime, a
model downloader, a weight-license audit and three platforms' providers, none of which is
in this slice.

What is NOT built, stated plainly:

- No learned model, no denoiser weights, no inference runtime.
- No A/B preview: the sound cannot be auditioned before applying, because the preview
  pipeline has no per-clip "alternate settings" lane. A person applies, listens, undoes.
- No batch: one clip per call. The recipe is a pure function, so a batch verb is cheap to
  add, but nothing loops over a selection today.
- No measurement. There is no SNR, no SI-SDR, no intelligibility score and no listening
  test — the numbers above are settings, not outcomes, and this page does not claim the
  result is better, only that it is a usable starting point.
- No GUI control. `enhance-audio` is a CLI verb; the inspector still exposes the eight
  individual stages and has no "Enhance" affordance.
- Loudness normalisation is not in the recipe, because the master limiter and the
  integrated loudness meter already exist and a preset that also moved the level would
  fight them.
