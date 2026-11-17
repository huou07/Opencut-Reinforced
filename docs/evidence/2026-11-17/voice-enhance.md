# Three voice stages, and the lane that could not fail

Part D of the mission asks for background noise reduction, hum removal, hiss
reduction, de-reverb, de-click, speech clarity, de-essing and loudness
normalisation. The tree already had a gate, a three-band EQ, a compressor, an echo
and an integrated-loudness meter. What it had **no** form of was hum removal,
de-essing and de-reverb — the three problems that are a decision about the signal
rather than a curve on it, which is why they are not three more EQ bands.

## What each stage does, and why it is not a band

**Hum** (`HumNotch`). Four notches from the Audio EQ Cookbook, Q 30, at a stated
mains frequency and its first three harmonics. A ground loop is a comb: 60 Hz on
its own is inaudible through most playback systems while 120, 180 and 240 Hz sit
exactly in the voice. A single notch at the fundamental would remove the one
component nobody can hear. The Q is narrow because a wide notch at 120 Hz takes a
male voice's fundamental with the hum. 50 or 60 Hz is a choice the recordist makes
because only they know which country the recording was made in.

**Sibilance** (`DeEsser`). A compressor whose detector listens to a high band
(one-pole split at 4 kHz) but which attenuates the **whole** sample. Attenuating
only the band is the tempting version and it is wrong: the voice's own high
harmonics sit in the same band as the "s", so a band-only gain leaves them pumping
audibly with each consonant.

**Room** (`DeReverb`). A downward expander whose reference is the level one
syllable ago — a peak falling six decibels in 60 ms — rather than a long-decayed
peak. This is what separates it from the gate: the gate compares a level to the
loudest thing heard recently and pulls down anything far below it, so a naturally
quiet word after a loud one is mistaken for noise. Comparing to *one syllable ago*
instead means a quiet word that follows its own onset closely is treated as a word.

Order is fixed and is the signal's order: hum first (every later stage would
otherwise react to a steady tone underneath everything), sibilance before room (a
de-esser keyed on a reverb tail would duck the tail rather than the "s"), room last
(it changes the level of what follows the words, which is what the de-esser was
measuring).

## The bug the lane caught before this shipped

The de-esser's first version passed a reciprocal frequency to `one_pole`, which
takes a **time constant in seconds**. The corner landed at 637 Hz instead of
4 kHz, so the "high band" the detector listened to contained the voice. The lane
that asserts a 200 Hz tone passes within 1 dB failed with
`0.35355344 -> 0.18203887`: half the voice's level, from a stage that claims to
leave it alone. The fix is a separate `one_pole_corner` with the correct
`1 - exp(-2π f / fs)` form, and the helper's doc now says which unit is which.

## The lane that could not fail

Strengthening the de-ess lane exposed a bigger problem. The durable-settings
mirror from `52d2d33e` has two lanes, and neither could see a renamed optional
field:

- `the_durable_settings_mirror_still_matches_the_live_type` built its fixture with
  `..VisualSettings::default()` and `AudioSettings::DEFAULT`.
- `the_durable_settings_mirror_declares_every_live_key` did the same.

Every optional field was therefore `None` on both sides, both serialisations
omitted the same keys, and the comparison was structurally incapable of noticing a
rename. Proven on this tree: adding
`#[serde(rename = "voice_enhance_v2")]` to the mirror left **both lanes green**.

Both lanes now run on `every_visual_field_set()` and `every_audio_field_set()`,
which populate every optional field, and the same rename now fails loudly:

```text
left:  {... "voice_enhance_v2": {"de_ess_hundredths": 40, ...}}
right: {... "voice_enhance":    {"de_ess_hundredths": 40, ...}}
assertion `left == right` failed: the durable mirror drifted from the live type
```

This is the more valuable half of the round: a lane that cannot fail is worse than
no lane, because it is read as coverage.

## Surfaces

| surface | state |
|---|---|
| Domain | `VoiceEnhanceSettings { hum_hz, de_ess_hundredths, de_reverb_hundredths }`, `Option` on `AudioSettings`, omitted when absent |
| File | `voice_enhance` in the durable mirror, no schema bump (an older build omits an unknown optional field rather than refusing the file) |
| CLI | `or timeline set-clip-audio --hum-hz 50 --de-ess 60 --de-reverb 40`, `--clear-voice-enhance` |
| Preview vs export | both drive the same `ClipDsp`; `settings_need_priming` gained the stage so a seek re-warms it rather than starting a closed de-esser |
| Inspector UI | a `VOICE ENHANCE` section above the EQ in the clip audio panel, `inspector-voice-enhance-toggle` / `inspector-hum-hz` / `inspector-de-ess` / `inspector-de-reverb`. Switching it on sets 50 Hz + 40% de-ess and no de-reverb, because a first tap should sound like an improvement rather than a robot |

## Proven by hand

In `/tmp/ve-test`, on a real project: `--hum-hz 50 --de-ess 60 --de-reverb 40`
wrote `{"hum_hz": 50, "de_ess_hundredths": 60, "de_reverb_hundredths": 40}` into
the `.orproj`; `--clear-voice-enhance` removed the key entirely; a partial reapply
(`--hum-hz 60 --de-ess 100`) kept all three fields with the untouched one at 0.

## Gates

| gate | result |
|---|---|
| `or_audio --lib` | **78 passed** (6 voice lanes) |
| `or_core --lib` | 541 passed (2 mirror lanes, now on an exhaustive fixture) |
| `or_app_bridge --lib` | 131 passed (the view lane asserts engaged-or-absent and that a read never claims a write), 13 ignored |
| `flutter test` | 691 passed (4 new voice lanes) |
| `flutter analyze` | No issues found |
| doc links | PASS (327 files) |

## Limits

- **This is shipped Rust DSP, not a model.** Part D names DeepFilterNet, RNNoise
  and WebRTC APM as candidates. None is integrated: each is a bundled model with
  its own weights licence to verify, and the matrix already says `MISSING` for the
  model-download path. What exists is deterministic, offline, and needs no download.
- **De-click, speech clarity and loudness normalisation are not built.** The
  integrated-loudness meter exists; a normalise *action* that applies a gain from
  it does not.
- **No A/B panel.** The three controls are in the inspector, but a before/after
  listener switch, an offline-render comparison and a batch-across-clips action are
  not built. Enhancement is per clip.
