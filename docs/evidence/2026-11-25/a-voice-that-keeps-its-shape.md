# A voice that keeps its shape when the pitch moves

Date: 2026-11-25
Commits: this round (`feat(audio): a transposed voice keeps its formant`)
Matrix row: `docs/reference/capability-matrix.md` — `Reverb, chorus, pitch shift`
(`PARTIAL` → `EXISTING_GOOD`)
Spec: `R3an`, `AC42` in `docs/specs/features/effects-audio/spec.md`

## The gap this closed

The row's gap text said the pitch shift "does not separate formants, so a large
shift changes how a voice sounds as well as how high". The engine said the same in
its own doc comment: *"What this does NOT do: preserve formants."* Both were
honest, and both were describing the technique rather than a fixed limit: a
granular shifter moves the entire spectrum because reading the signal faster moves
every frequency in it, and a separate correction can put the envelope back.

## What the correction is

Two linear-prediction models and one filter between them:

```
H(z) = A_shifted(z) / A_source(z)
```

`A_source` is fitted to the recording, so its poles sit on the true formants.
`A_shifted` is fitted to what the shifter produced, so its poles sit where the
shift moved them. The filter divides one by the other, which cancels the movement
of the envelope and leaves the harmonics where the shifter put them.

It is a causal all-pole filter, so it adds **no delay** — which matters here more
than it would elsewhere, because the mix control blends the shifted signal with the
dry one and a wet path that lagged would comb against the dry.

## The five things that were wrong first

Each of these was measured before it was fixed, and each is a lane now.

**1. The derived model corrected nothing.** The obvious way to get `A_shifted` is
to scale `A_source`'s poles by the shift ratio: a pole at `e^{jω}` moved by `r`
lands at `r·e^{jω}`, so the formant should move to `r·ω`. It does not. Scaling a
pole radially changes its BANDWIDTH, not its frequency. Measured on a 120 Hz vowel
whose first formant sits at 721 Hz, the derived model left an octave-shifted
formant at 1 444 Hz — `0.00×` of the correction it existed to make. Estimating the
second model from the shifted signal instead brings it back to 721 Hz.

**2. The two models were filled in separate passes.** The first design had
`observe_block` feed the source and `correct_block` feed the shifted signal, so one
of the two was always fitted to a buffer that had just been reset. The measurement
read `2.00×` — identical to no correction. Both models are now built from the SAME
frame, which means the corrector has to see the signal before and after the shift
at once; the clip chain copies the source block to give it that.

**3. The coefficient interpolation never stopped.** Coefficients are interpolated
over a hop rather than replaced, because a step change in filter coefficients is a
click. The counter was incremented and never bounded, so the coefficients walked
linearly off to infinity and the filter produced `NaN`. Measured RMS:
`7.5 × 10¹¹`, then `NaN`. The counter is now a countdown and the filter falls back
to the dry sample on a non-finite output.

**4. The Levinson recursion had the wrong sign.** The reflection numerator is the
autocorrelation PLUS the model's own prediction over the same lags. Written with a
minus, the coefficients came out at ±1.995 instead of near zero and the recursion
never settled. With the sign fixed, a highly periodic input still drove the
reflection coefficient to the unit circle, so it is now CLAMPED rather than
abandoned: stopping there left a one-pole model — `-0.9932` and nothing after it —
which describes no resonance at all.

**5. The correction made the clip 2.8× louder.** Correcting the formant exactly
raised the level, which is a worse defect than the one being fixed: a transposed
line that jumps in the mix. Two mechanisms were tried. The model gain
(`G_source/G_shifted`, the square root of the two prediction errors) turned out to
make no measurable difference, because a model's prediction error is the energy the
model could NOT explain rather than the frame's energy — so it is documented and
NOT applied, rather than left in as a second place for the level to be wrong. The
level is matched from the signals instead, one-pole smoothed over ~100 ms so the
correction cannot pump with the programme.

## The measurement

A synthesised vowel: harmonics of 120 Hz shaped by two resonances, the first at
700 Hz. The loudest bin between 100 Hz and 5 kHz is the envelope's peak, which is
what a formant IS.

| | Formant position | Ratio against the source | Level |
|---|---|---|---|
| Source | 721 Hz | — | 0.1574 RMS |
| Octave up, no correction | 1 444 Hz | 2.00× | 0.1539 |
| Octave up, corrected | 721 Hz | 1.00× | 0.1439 |

The uncorrected answer is the CONTROL, asserted in the same lane as the corrected
one. A lane that only demanded "the formant stayed put" would pass for a corrector
that did nothing to a signal whose formant never moved.

## The sabotage table

Every row was applied to working code, run, and restored.

| Sabotage | Result |
|---|---|
| Both models fitted from the source | `the correction must put the formant back … moved it 2.00x instead of 1.00x` |
| The interpolation left unbounded | `a correction produced N non-finite samples` (four lanes red) |
| The level match dropped | `it moved it to 4.09x (0.1539 -> 0.6296)` |
| The readiness gate always open | `an unready corrector must not touch a sample` |
| The bridge view does not carry the flag | `left: Some(false) / right: Some(true)` |
| The CLI drops the flag | `left: Null / right: Bool(true)` |
| The window writer drops the flag | `the correction must reach the engine view` |
| The window reader drops the flag | `and it must come back from the engine view` |
| The inspector's switch made a no-op | `Found 0 widgets with text containing sounds like the same person` |
| The note under the switch made fixed | same assertion, from the other side |

**Two sabotages stayed GREEN and are recorded as information about the code
rather than as gaps.** Dropping the model gain changed nothing a lane could see,
because the level match absorbs it — which is why the gain is not applied at all
and the reason lives in a comment. Making the inspector's switch a no-op was green
against the CLIP assertion alone; it went red only once the lane also required the
note's text to change, because a switch that records a flag the note ignores is a
switch a person cannot trust.

## Where it lives

- `crates/or_audio/src/formant.rs` — `FormantCorrector`, `FORMANT_ORDER` (20),
  `FORMANT_ANALYSIS_FRAMES` (1 536), `FORMANT_UPDATE_FRAMES` (256).
- `crates/or_core/src/timeline.rs` — `PitchShiftSettings::preserve_formants`,
  omitted from the file when false; `summary()` says `voice kept` only when it is.
- `crates/or_audio/src/lib.rs` — `ClipDsp` runs the corrector around the shifter
  and keeps the source block it needs.
- `crates/or_app_bridge/src/api/views.rs` +
  `crates/or_app_bridge/src/api/project_clip_settings.rs` —
  `pitch_preserve_formants` on the settings view, read only under `update_pitch`.
- `crates/or_cli/src/commands.rs` — `--pitch-keep-voice true|false`.
- `apps/or_app/lib/screens/editor_inspector_panel.dart` — the `Keep voice` switch
  and the sentence beneath it; `apps/or_app/lib/project/rust_project_gateway.dart`
  maps the flag in both directions.

## What is still not claimed

The correction is a model of a voice, and a model is an approximation. A shift
large enough to move a formant off a harmonic still beats differently, a whisper
has no pitch to move so there is nothing to correct, and the first 32 ms of a
corrected clip are the shifter's own output because the model has not heard a whole
frame. It corrects the envelope, not the fine structure. There is still no phase
vocoder, so a hard consonant through a large shift smears by up to one grain, and
the engine still runs on the CPU with no GPU path claimed.
