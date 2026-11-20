# A meter that said what was wrong and a fader that had to guess

The Levels panel has reported integrated loudness since `c822b3f1`'s neighbour
work: `−21.8 LUFS integrated`, `Broadcast −1.2 LU · Streaming +7.8 LU`, true
peak. Measured against `ffmpeg ebur128` at 0.01 dB. What it never did was say
**what to do about it**.

So a person read `Broadcast −4.2 LU`, worked out that the master fader is in
decibels and that LU over a whole programme is the gain to apply, dragged the
fader, measured again — and did it again after the limiter ate part of the move.
An agent had no way to ask at all.

## The arithmetic is one function

`crates/or_core/src/loudness_target.rs`:

- `LoudnessTarget { Broadcast, Streaming }` with the published numbers in ONE
  place (`lufs()` = `−23.0` / `−14.0`), so the meter's readout and the correction
  cannot disagree about what "broadcast" means. A closed set rather than a free
  number, for the same reason the effect set is closed: a target is a published
  specification, and a project storing `-14.0` with no name is a project whose
  delivery level nobody can look up.
- `correction_for(measured_lufs, target, current_gain_millidecibels, ceiling)`
  answers the **absolute** gain that lands on target, not a delta. A surface that
  sent a delta would have to read the current gain first, and a read between an
  edit and its write is how two surfaces come to disagree about what the mix is.
- `clamped` when the master's own range stopped the answer. A mix 60 LU below its
  target is a broken mix, not a fader move, and `+24.0 dB … The master cannot go
  further, so the mix needs its levels changed, not only its output.` is the
  difference between a control and a lie.
- `limiter_engaged` when a ceiling is set. The master is measured AFTER the gain
  and the limiter, so with a ceiling an increase is partly absorbed — the summary
  says `measure again after` instead of promising one press.
- `LOUDNESS_DEADBAND_LU = 0.05` and `is_actionable()`. Inside the deadband the
  measurement is within its own noise, and a button that writes the gain the mix
  already has reports work nobody did.
- `correction_summary` writes the sentence, in the domain rather than in a widget,
  so the panel, the CLI and an agent's report cannot describe the same arithmetic
  three ways.

`MIN_MASTER_GAIN_MILLIDECIBELS` / `MAX_MASTER_GAIN_MILLIDECIBELS` are now named
constants in `timeline.rs` and `MasterBus::is_valid` reads them: two copies of
`-96..=24` — one in validation and one in a correction — is how a control comes
to offer a number the model refuses.

## Surfaces

- **GUI**: the Levels panel's master section ("Apply" + target chips, keys
  `meter-loudness-correction`, `meter-loudness-target-broadcast|streaming`,
  `meter-loudness-apply`). The correction is asked of the ENGINE through
  `previewLoudnessCorrection`, never recomputed in Dart, and **applying asks
  again** — with a limiter the loudness moves by less than the fader, so one
  application is not a claim that the mix is now on target.
- **CLI**: `or timeline loudness-target --measured LUFS [--target broadcast|streaming]
  [--gain MD] [--ceiling MD] [--json]`. The measurement is an **argument**: a
  project's integrated loudness is the sum of its mix, which only the engine can
  produce, and a CLI that decoded the timeline itself would be a second mixer. An
  agent holding a number — from the app, or from `ffmpeg ebur128` on a delivered
  file — asks what to do about it without a running endpoint.

## Measured with the real verb

```
$ or timeline loudness-target --measured -27.2
Raise 4.2 LU to reach Broadcast (-23.0 LUFS): master +4.2 dB.

$ or timeline loudness-target --measured -12.5 --target streaming --ceiling -1000
Lower 1.5 LU to reach Streaming (-14.0 LUFS): master -1.5 dB. A limiter ceiling
is set, so the loudness will move by less than the fader; measure again after.

$ or timeline loudness-target --measured -83
Raise 60.0 LU to reach Broadcast (-23.0 LUFS): master +24.0 dB. The master cannot
go further, so the mix needs its levels changed, not only its output.

$ or timeline loudness-target --measured abc
--measured takes an integrated loudness in LUFS
```

## Lanes

Nine in `crates/or_core/src/loudness_target.rs`: a quiet mix raises and a loud one
lowers; the answer is absolute, not a delta; the two targets differ by their
published 9 LU; a master that cannot reach says so; a ceiling means the next
measurement is the truth; nothing measured has no distance; a mix already on
target is described as such; a mix inside the deadband is not worth moving; every
target parses back from its own wire name.

Three in the bridge, driving `correction_for` through `target_core`: a measured
programme gets the gain that reaches its target **with the sentence naming both**;
the two targets are not the same question; a programme below the gate has no
correction at all.

One CLI lane (`a_loudness_correction_names_the_move_and_says_when_a_fader_cannot_make_it`):
broadcast vs streaming, a clamped answer, a settled one, and a refusal that names
what it wanted. **Proven red**: with the correction computed from a gain of zero
instead of the master's own, `-6 dB` + 4 LU answered `+4200` instead of `-1800`
(`left: Number(4200) right: -1800`) — a relative answer stacks four presses into
+16 dB.

Three widget lanes: a correction says what it will do before it does it (the
sentence on screen, each chip naming its own target, Apply handing back the same
correction); a mix inside the deadband offers **no** Apply — its fixture OFFERS an
`onApplyLoudnessCorrection`, so `actionable` is the only thing that can hide the
button, which is what makes the lane able to fail; and no correction control at all
without a session, because a control that cannot write is absent rather than
inert.

## What this is not

- **Not normalisation of the mix.** The target moves the MASTER. A programme with
  one loud scene and one quiet one is still the mixer's job; making every scene
  land on target automatically is a different feature with its own listening test.
- **Not a measurement.** The GUI's number comes from the live meter (playback);
  the CLI's comes from the caller. Nothing here decodes a delivered file — that is
  what `ffmpeg ebur128` is for.
- **Not one press to finished** with a limiter engaged, and the sentence says so
  rather than implying otherwise.
- **No gain-per-scene, no silence-aware gating change, no per-bus target.**
