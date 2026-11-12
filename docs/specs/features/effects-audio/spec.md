# Specification — Visual settings, effects, colour and audio controls

Status: READY
Last reviewed: 2026-11-12

Scope: per-clip visual parameters (transform, crop, opacity, animation), the
closed effect and transition set, the colour assumptions shared by preview and
export, and per-clip audio parameters (gain, pan, fades, mute, ducking, noise
reduction). It does not govern the audio engine's block scheduling or device
handling ([audio-mixer spec](../../components/audio-mixer/spec.md)) or the
compositor's output paths ([renderer spec](../../components/renderer/spec.md)).

Owning documents: [effects-audio.md](../../../features/effects-audio.md) explains
the inspector surface and the measured behaviour.
Implementation: `crates/or_core/src/timeline.rs` (settings, animation, bounds),
`crates/or_core/src/application/timeline.rs` (duck and clip update),
`crates/or_render/src/lib.rs` (effect and transition application),
`crates/or_audio/src/lib.rs` (`NoiseGate`, gain and pan),
`crates/or_app_bridge/src/preview.rs` (streaming mixer gates).

## Purpose

A clip's look and sound are project state, not view state. A transform, a fade, a
duck level or a noise reduction must survive save and reopen, produce the same
result in the preview and in an export, and be reachable by an agent through the
CLI without a second code path.

## User-visible behaviour

- The inspector edits transform, crop, opacity, effects, transitions and audio in
  human units (%, °, px, dB, s) while the project keeps exact fixed-point values.
- A keyframed channel animates the clip; a channel without keyframes keeps its
  static value, so adding one keyframe never disturbs the others.
- Four motion presets and Stagger write ordinary keyframes; Copy/Paste animation
  moves keyframes between clips without touching the destination's static fields.
- A clip with any keyframe shows a diamond badge on its timeline block and reads
  as "animated" to assistive technology.
- Ducking lowers a music clip under a voice clip and leaves the result as
  ordinary, editable clip gain.
- The noise-reduction field changes how the mixer attenuates steady background
  noise, in both preview and export.

## Requirements

- **R1** Every visual and audio setting is canonical project state, validated at
  the command edge; a UI-only setting that changes appearance without a command
  is a defect.
- **R2** Values are exact and bounded:
  transform position ±100 000 milli-canvas (`MAX_TRANSFORM_POSITION_MILLI_CANVAS`),
  scale 1–100 000 milli (`MAX_TRANSFORM_SCALE_MILLI`), opacity 0–10 000 basis
  points, rotation −360 000–360 000 milli-degrees, gain −96 000–24 000
  millidecibels (`MIN_AUDIO_GAIN_MILLIDECIBELS`, `MAX_AUDIO_GAIN_MILLIDECIBELS`),
  pan −10 000–10 000 basis points, noise reduction 0–24 dB
  (`MAX_NOISE_REDUCTION_DECIBELS`). An out-of-bound value is rejected, not
  clamped by a widget.
- **R3** The effect and transition set is closed and typed: `Brightness`
  (−1000–1000 milli), `Contrast` and `Saturation` (≤4000 milli), `GaussianBlur`
  (≤128 000 milli radius), `CrossDissolve`, `FadeThroughBlack` and `Wipe`. At most
  16 effects per clip (`MAX_CLIP_EFFECTS`). An effect reference is never an
  arbitrary shader or script.
- **R4** A transition duration is positive and no longer than the clip; a
  transition that cannot fit is rejected by validation.
- **R5** Animation is per channel: opacity, x, y, scale x, scale y, rotation.
  Each channel holds at most 64 keyframes (`MAX_KEYFRAMES_PER_CHANNEL`), strictly
  increasing in time, inside `0..=clip duration`, with values inside the channel's
  bound.
- **R6** Keyframe time is an offset from the clip start, so trimming the head
  keeps keyframes attached to the picture they animate, and a seek samples the
  same value in preview and export.
- **R7** The six easings are a closed set with stable wire names: `linear`,
  `ease_in`, `ease_out`, `ease_in_out`, `ease_out_back`, `ease_out_bounce`.
  Interpolation may overshoot the target on `ease_out_back`; opacity and scale are
  clamped at render time.
- **R8** Before the first and after the last keyframe a channel holds the nearest
  value; an empty channel falls back to the clip's static value.
- **R9** A project with no animation serialises without the animation field, and a
  project written before keyframes existed opens unchanged.
- **R10** Applying a preset, Stagger on one clip, or a manual keyframe edit is one
  ordinary command and one undo step; Stagger writes each clip as its own
  animation command so one undo removes that clip's keyframes.
- **R11** Stagger refuses to truncate an entrance: a clip too short for its delay
  plus a 50 ms minimum entrance is left unchanged, and the confirmation states how
  many clips were skipped.
- **R12** The animation clipboard lives in the process only and is never written
  to the project; Paste replaces only the channels the copied animation has.
- **R13** Ducking splits the music clip at every overlapping voice boundary, sets
  the overlapping segments to the chosen level (default −12 dB, accepted range
  −96 000…−1000 millidecibels), and produces one revision, one history entry and
  one undo step however many segments it creates. A voice track may be an audio or
  a video track.
- **R14** Ducking refuses a voice clip that does not overlap the target, and
  leaves project state untouched.
- **R15** Noise reduction is canonical clip state that survives save, reopen,
  export and one undo step per change. The DSP is a peak-keyed expander with one
  gate per clip, applied at decode before gain, pan and fades, and the streaming
  mixer keeps gate state across blocks so a hiss tail is not re-opened per block.
  The gate map belongs to the export, not to a block: a mixer call that rebuilds
  it starts every clip at unity gain on a peak learned from its own first samples,
  which re-opens exactly the tail this rule protects.
- **R16** Preview and export apply the same settings through the same evaluation
  path: a difference between them is a defect, not a tolerance.
- **R17** Colour assumptions are fixed: SDR delivery is Rec.709 / sRGB with
  linear-light working space and premultiplied-alpha compositing; VP9 export
  converts bounded BGRA to YUV420P tagged BT.709 limited range. HDR is out of
  scope until a spec states otherwise.
- **R18** Audio DSP belongs to `or_audio`, never to a Flutter widget; a widget
  that shapes samples is a defect.

## Data model and invariants

- `VisualSettings { transform, crop, opacity, animation, effects,
  transition_in, transition_out, audio }`; `AudioSettings { gain_millidecibels,
  pan_basis_points, fade_in, fade_out, noise_reduction_decibels }`.
- A visual clip carries the audio of its own media; text and caption clips never
  contribute audio and keep the default settings.
- Fade times are non-negative and fit inside the clip.
- An empty animation is omitted from the file; a present animation is entirely
  inside its bounds.
- Effect references are ordered and typed; neutral values clear an effect rather
  than storing a no-op.

## Component responsibilities and contracts

- `or_core` owns the values, bounds and validation, and the duck command. It must
  not depend on the renderer or on FFmpeg.
- `or_render` applies transform, crop, opacity, effects and transitions at
  composition time and samples animation through `ClipAnimation::sample`.
- `or_audio` owns gain, pan, fades and `NoiseGate`; `or_app_bridge` owns the
  streaming mixer that keeps gate state per clip across blocks.
- `or_cli` exposes `timeline set-clip-visual`, `set-clip-audio`,
  `set-clip-playback`, `add-keyframe`, `clear-animation` and `duck-clip`, all
  writing through `timeline.clip.update` so a CLI edit cannot produce state the UI
  rejects.

## Errors, cancellation and recovery

- Any rejected command leaves the clip, revision and history untouched.
- Ducking on a non-overlapping voice clip is refused with the reason and no
  partial split.
- A clip update that carries both picture and sound is one revision and one undo
  step; a view that omits the audio half leaves the clip's sound untouched.
- Keyframe validation failures name the channel and the violated bound rather
  than failing generically.

## Performance and resources

- Keyframe sampling is per frame per animated channel and must stay inside the
  compositor's frame budget; the frame loop samples from clip-relative time with
  no allocation per frame.
- Keyframe count per channel is capped (R5), so animation cost per clip is
  bounded.
- The noise gate runs per block in the mixer; on the cached export path it runs
  once over a decoded clip. Either way one gate instance covers the whole clip, so
  the per-block cost is a multiply per sample and not a re-learning of the peak.
  The mixer requirement is the audio deadline in
  [audio-mixer spec](../../components/audio-mixer/spec.md) R1, not a second budget
  invented here.
- No measured end-to-end animation cost is claimed: the recorded numbers cover the
  noise gate's audible effect, not its CPU cost under load. That gap is listed in
  the test mapping.

## Cross-platform behaviour

- The same settings and the same evaluation path apply on macOS, Linux and
  Windows; there is no per-platform effect or audio branch.
- Noise-gate behaviour was verified end to end on the local macOS host only;
  identical audibility on Debian and Windows is **UNVERIFIED**.
- Hardware effects are out of scope; a software fallback must produce the same
  result as any accelerated path, and none is claimed today.

## Acceptance criteria

- **AC1** A clip with transform, crop, opacity, an effect, a transition and audio
  settings round trips through save and reopen unchanged.
- **AC2** An out-of-bound value in any field is rejected by the command with no
  state change.
- **AC3** A keyframed channel samples identically in preview and export at the
  same clip-relative time, including after a head trim.
- **AC4** Every easing round trips its wire name, and a project without animation
  serialises without the animation field.
- **AC5** Validation rejects unsorted, out-of-range, past-the-end and
  over-64-keyframe tracks.
- **AC6** Applying a preset writes ordinary keyframes in one undoable command, and
  one undo removes them.
- **AC7** Stagger skips a clip too short for its entrance and reports the count.
- **AC8** Ducking a music clip under a voice clip yields one revision and one undo
  entry, and the result is ordinary clip gain.
- **AC9** Ducking under a video clip's own soundtrack behaves like an audio voice
  track.
- **AC10** A 3 s tone followed by 7 s of hiss with 18 dB reduction keeps the tone
  level and lowers the hiss by ≥15 dB in the exported file.
- **AC11** On the streaming (no audio cache) export path, the hiss after a burst
  stays gated across a block boundary: the tail through one gate map is at most a
  tenth of its open energy, and a map rebuilt per block is more than four times
  louder — the two runs in the same test differ only in the map's lifetime.
- **AC12** The cached and streaming export paths produce the same audio for the
  same project. `OR_EXPORT_AUDIO=streaming` exists so both are reachable from one
  binary: without it the streaming mixer could only be exercised by a project
  whose decoded audio exceeds the cache budget, which is why the gate defect above
  survived a release. Measured at `101d1f15` on a gated three-second project, the
  decoded audio hashes are identical.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1 | `crates/or_core/src/project_document.rs` visual/audio settings round-trip tests | unit |
| AC2 | `crates/or_core/src/timeline.rs::noise_reduction_is_optional_in_old_settings_and_bounded_when_present`, `::animation_validation_rejects_unsorted_out_of_range_and_oversized_tracks` | unit |
| AC3 | `crates/or_core/src/timeline.rs::linear_keyframes_interpolate_between_control_points`, `::keyframes_hold_the_nearest_value_outside_their_range`; `crates/or_render/tests/preview_export_parity.rs` | unit + integration |
| AC4 | `crates/or_core/src/timeline.rs::every_easing_round_trips_its_wire_name`, `::a_project_without_animation_serializes_without_the_field` | unit |
| AC5 | `crates/or_core/src/timeline.rs::animation_validation_rejects_unsorted_out_of_range_and_oversized_tracks` | unit |
| AC6 | `scripts/ui_scenarios/keyframes.json` (presets verified 2026-11-07 at `37f39a67`); `crates/or_core/src/application/tests` animation command tests | journey + unit |
| AC7 | `scripts/ui_scenarios/keyframes.json` stagger path | journey |
| AC8 | `crates/or_core/src/application/tests/ducking.rs::ducking_splits_and_lowers_overlapping_segments_in_one_undo_entry`, `::ducking_refuses_a_voice_track_that_does_not_overlap` | unit |
| AC9 | `crates/or_core/src/application/tests/ducking.rs::a_video_track_voice_ducks_the_music_under_its_own_soundtrack` | unit |
| AC10 | `crates/or_audio/src/lib.rs::a_gate_keeps_a_sustained_tone_and_quiets_hiss_under_a_burst`, `::a_gate_holds_a_hiss_tail_down_for_seconds_after_a_burst`, `::a_gate_leaves_a_steady_tone_alone`; recorded export measurement in [effects-audio.md](../../../features/effects-audio.md) (−24.09 → −24.09 dBFS tone, −51.4 → −66.3 dBFS hiss) | unit + measured |
| AC11 | `crates/or_app_bridge/src/preview.rs::the_streaming_export_keeps_one_noise_gate_across_audio_blocks` (one map across 30 mixer calls against a fresh map per call, real decoded WAV) | unit |
| AC12 | `crates/or_app_bridge/src/preview.rs::the_export_pre_decodes_its_audio_unless_asked_otherwise`; `OR_EXPORT_AUDIO=streaming` with `export_project_benchmark` on a gated project, decoded audio hashes compared | unit + measurement |

Recorded test gaps: no automated check asserts that an effect or a transition
renders identically in preview and export (only the composition parity test
covers the base path); no CPU-cost measurement of keyframe sampling or gate
processing under load; no Debian or Windows noise-gate run.

## Non-goals and rejected alternatives

- Effect-parameter keyframes, effect stacks beyond the closed set, masks,
  adjustment layers, HDR, hardware-accelerated effects, spectral denoising and
  per-stream selection are out of scope.
- A graph editor for effect parameters was deferred; the closed set has no
  continuous parameter surface to graph yet.
- Storing a preset name instead of keyframes was rejected: the project stores
  what it renders, so a preset is only a way to write keyframes.
- Making noise reduction a waveform edit (a "clean audio" rendered file) was
  rejected for timeline clips: it is clip state, so it stays reversible and
  export and preview agree. The media-library clean-audio action still writes a
  new WAV for library-level use.

## Open decisions

- **Effect and transition parity check.** Preview and export share the evaluation
  path (R16), but no check compares an effect or transition between the two
  outputs the way the compositor parity test does for plain composition. Adding
  one requires a tolerance decision for blur and gradient rendering; until then
  the requirement stands and the gap is recorded, not lowered.
- **Cost under load.** Measured 2026-11-12 for the noise gate, on macOS, a
  one-clip 3 s gated project through the mixer: mix mean 0.004 ms with the gate
  at 18 dB against 0.003 ms with it at 0 dB, p99 0.006 against 0.005, zero
  overruns either way. The gate is therefore a rounding error against the 10 ms
  deadline on this material, not a stage worth budgeting separately. Blur and the
  other spatial effects are still unmeasured; that part of the item stays open.
- **Non-macOS audio runs.** Noise-gate behaviour is measured on one host; Debian
  and Windows runs are UNVERIFIED.
- **Effect stack semantics.** More than one instance of the same effect is
  permitted up to the bound, but the ordering rule between instances of different
  effects is fixed by the stored vector, not by an explicit product decision.
- **Reversed clips and audio.** `timeline set-clip-playback --reversed true` is
  described to the model and to the user as flipping "direction for video and
  audio", and the video path does mirror its source mapping inside the clip span.
  The audio path does not: `AudioClip` carries no `reversed` field, so a reversed
  clip with audio plays its audio forward under a backwards picture. This is a
  behaviour question with two defensible answers — reverse the sample walk (the
  literal reading of the current copy) or declare reversed clips silent the way
  non-1x speeds already are, because reversing audio as a sample walk is not what
  a reversed clip usually means and a reversed music bed is rarely wanted. Which
  one ships is a product decision, so this is recorded rather than changed: the
  requirement that both paths agree is what makes it a defect today, and the fix
  is whichever answer the product picks. The same untested surface includes
  `frozen`, which the CLI documents as video-only; the audio path already ignores
  it, which is consistent.
