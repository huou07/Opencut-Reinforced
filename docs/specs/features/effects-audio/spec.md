# Specification — Visual settings, effects, colour and audio controls

Status: READY
Last reviewed: 2026-11-13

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
- **R6a** Every edit that re-cuts a clip — split, trim, roll, slide, overwrite
  insert, speed change, a shorter title, and ducking's segmentation — **rebases**
  the animation, the transitions and the audio fades onto each piece it produces
  instead of copying them verbatim, and the edit is never refused because they no
  longer fit. A piece paints, at every instant it covers, the value the original
  clip painted at that same timeline instant; a cut through an eased ramp keeps
  ramping, and a piece that holds one value of a curve keeps that value as a
  single keyframe rather than falling back to the clip's static field. The two
  links that touch a piece edge can be partial segments, and an easing is
  anchored to its own segment's endpoints, so re-anchoring one over a shorter
  span bends it: such a link is subdivided into straight pieces, within the
  channel's 64-keyframe bound, until it tracks the original curve to within one
  thousandth of the channel's own travel — the same thousandth the sampler
  already quantizes time to. A pin sampled from an overshooting easing
  (`ease_out_back`, `ease_out_bounce`) is clamped into the channel's legal range,
  because a keyframe outside it makes the clip its own validator rejects; and a
  channel at the bound drops interior points rather than its closing pin, so the
  last frame a piece shows is never silently changed. A piece
  owns a transition or a fade only for the clip edge it still has: a cut invented
  inside a clip moves that edge to the neighbouring piece, and a transition or
  fade longer than the piece is shortened to it. Effects are static grades and
  stay on every piece. A caller that sends a *different* settings payload is
  making a deliberate settings edit and keeps the strict bounds of R2, R4 and R5;
  only a payload identical to the clip's own means "this is a timing edit".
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
  path: a difference between them is a defect, not a tolerance. Agreement is
  measured, not assumed: the effects that preview and export share are checked by
  unit tests that pin the exact pixels of a typed effect and by the compositor
  parity lane that compares the two output layouts. Two defects were found and
  fixed under this rule on 2026-11-13 — a blur that averaged straight-alpha colour
  and so dimmed a white glyph to 56 % of its luminance, and a type scale that
  ignored the render canvas and made a 4K project's preview draw titles at twice
  their exported size. Both are now pinned by tests that fail without the fix.
  An effect whose cost is measured separately from its correctness is a
  measurement gap, not a tolerance.
- **R16a** Every authored quantity that is a length is expressed in the
  composition's pixels, so it scales with the canvas: a blur radius of 4 px
  covers the same share of the frame at 320 wide as at 160 wide, because it is
  the same distance across the same picture. Applying a length unscaled to a
  canvas of another size is the type-scale defect of R16 in a second costume and
  is measured the same way — a 4 px radius left an 8 px ramp in both canvases
  before the fix, 2.5 % of the frame at 320 wide and 5.0 % at 160. A length that
  scales below one pixel still applies at one pixel, so a small canvas cannot
  silently drop an effect the project asked for. Colour grades are unitless
  multipliers and do not scale.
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
  identical audibility on Debian and Windows is **UNVERIFIED**. Debian's audio
  device path itself is now verified (device, clock, callback deadline, bit-exact
  loopback signal) and a recovered-xrun false alarm was fixed as a result — see
  [linux README](../../../platforms/linux/README.md) — but that host has no
  transducer on its selected output route, so audibility stays unproven there for
  a reason unrelated to this component.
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
- **AC14** A blur covers the same share of the frame at any render size: a 4 px
  radius on a 320-wide canvas and on a 160-wide canvas leaves ramps of the same
  length *relative to the frame*, and the half-size render uses the smaller
  kernel. At unity scale the radius is unchanged.
- **AC13** A reversed or non-1× clip's audio obeys the behaviour the owner picks
  from the three options recorded under Open decisions, and preview and export
  agree in every case. This criterion is intentionally without a test until that
  decision is made: writing one now would encode a guess as a contract. What is
  asserted today is only that the two paths cannot disagree silently once the
  choice lands, which the existing R16 rule already requires.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1 | `crates/or_core/src/project_document.rs` visual/audio settings round-trip tests | unit |
| AC2 | `crates/or_core/src/timeline.rs::noise_reduction_is_optional_in_old_settings_and_bounded_when_present`, `::animation_validation_rejects_unsorted_out_of_range_and_oversized_tracks` | unit |
| AC3 | `crates/or_core/src/timeline.rs::linear_keyframes_interpolate_between_control_points`, `::keyframes_hold_the_nearest_value_outside_their_range`; `crates/or_render/tests/preview_export_parity.rs::a_keyframed_layer_changes_the_picture_over_time_and_both_layouts_follow_it` | unit + integration |
| R6a | `crates/or_app_bridge/src/preview.rs::an_exported_file_follows_its_opacity_animation` (decodes the written MP4 at three timestamps: mean luma 3.43 → 19.80 → 34.84); `crates/or_core/src/application/tests/recut.rs` (18 tests, including `::a_trim_through_an_eased_segment_keeps_the_curve_it_was_painting`, `::a_split_through_an_overshooting_easing_is_still_accepted`, `::a_full_channel_follows_its_own_rule_instead_of_dropping_its_last_value`,  `::a_split_does_not_change_the_picture_at_any_instant`, `::a_head_trim_does_not_change_the_picture_it_keeps`, `::a_tail_trim_does_not_change_the_picture_it_keeps`, `::a_slide_does_not_change_the_picture_of_the_neighbour_it_shortens`, `::a_speed_change_rereads_the_curve_over_the_span_the_clip_now_has`); `scripts/ui_scenarios/animated-split.json` | unit + journey |
| AC4 | `crates/or_core/src/timeline.rs::every_easing_round_trips_its_wire_name`, `::a_project_without_animation_serializes_without_the_field` | unit |
| AC5 | `crates/or_core/src/timeline.rs::animation_validation_rejects_unsorted_out_of_range_and_oversized_tracks` | unit |
| AC6 | `scripts/ui_scenarios/keyframes.json` (presets verified 2026-11-07 at `37f39a67`); `crates/or_core/src/application/tests` animation command tests | journey + unit |
| AC7 | `scripts/ui_scenarios/keyframes.json` stagger path | journey |
| AC8 | `crates/or_core/src/application/tests/ducking.rs::ducking_splits_and_lowers_overlapping_segments_in_one_undo_entry`, `::ducking_refuses_a_voice_track_that_does_not_overlap` | unit |
| AC14 | `crates/or_render/src/lib.rs::tests::a_blur_covers_the_same_share_of_the_frame_at_two_render_sizes`, `::a_blur_at_unity_scale_is_the_unscaled_blur`, `::the_scaled_radius_rounds_up_so_a_blur_never_disappears` | unit |
| AC9 | `crates/or_core/src/application/tests/ducking.rs::a_video_track_voice_ducks_the_music_under_its_own_soundtrack` | unit |
| AC10 | `crates/or_audio/src/lib.rs::a_gate_keeps_a_sustained_tone_and_quiets_hiss_under_a_burst`, `::a_gate_holds_a_hiss_tail_down_for_seconds_after_a_burst`, `::a_gate_leaves_a_steady_tone_alone`; recorded export measurement in [effects-audio.md](../../../features/effects-audio.md) (−24.09 → −24.09 dBFS tone, −51.4 → −66.3 dBFS hiss) | unit + measured |
| AC11 | `crates/or_app_bridge/src/preview.rs::the_streaming_export_keeps_one_noise_gate_across_audio_blocks` (one map across 30 mixer calls against a fresh map per call, real decoded WAV) | unit |
| AC12 | `crates/or_app_bridge/src/preview.rs::the_export_pre_decodes_its_audio_unless_asked_otherwise`; `OR_EXPORT_AUDIO=streaming` with `export_project_benchmark` on a gated project, decoded audio hashes compared | unit + measurement |

Recorded test gaps: no automated check yet compares a *transition* between
preview and export (a typed effect and a size-scaled caption composition are
covered); no CPU-cost measurement of keyframe sampling under load; no Debian or
Windows noise-gate run; AC13 has no test by design until the reversed-audio
decision is made.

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

- **Effect and transition parity check — partly closed 2026-11-13.** Preview and
  export share one evaluation path (R16), and that path is now pinned where the
  defects were: a typed-effect unit test fixes the exact pixels of brightness,
  contrast, saturation and blur; two more fix the two ways the blur went wrong
  (light conservation over transparent neighbours, and a transparent hole taking
  its neighbours' colour); and the compositor parity lane gained a size-scaled
  caption row so the two output layouts are compared at a non-unity render scale,
  not only at 1:1. What remains open is narrower than before: no test yet compares
  a *transition* (cross dissolve, fade through black, wipe) between the two
  outputs, and the per-effect tolerance table for a future effect whose preview and
  export legitimately differ is still a product decision rather than a recorded
  number. The 30 dB / 0.5 px floor from the renderer spec applies until one is
  written, and it is not lowered for a new effect. **Animation parity is closed
  (2026-11-13)**: `crates/or_render/tests/preview_export_parity.rs::a_keyframed_layer_changes_the_picture_over_time_and_both_layouts_follow_it`
  samples a keyframed layer at three times and asserts both that the two layouts
  agree within the 30 dB floor at each instant and that the picture follows the
  curve. Before it every parity lane compared two layouts of ONE still
  composition, so a path that ignored the animation and painted the rest pose
  would have passed all of them. **Transition parity is closed (2026-11-14)** by
  `crates/or_render/tests/preview_export_parity.rs::a_transitioned_layer_is_the_same_picture_in_both_output_layouts`,
  which runs all three kinds, entering and leaving, at 0 / 50 / 100 % progress
  through the same `process_visual_rgba` the app calls, and asserts the two output
  layouts agree at the 30 dB floor with the ink in the same place — plus that an
  entering wipe and an entering cross dissolve actually reveal more of the frame as
  they progress, which is the half a two-layout comparison cannot see. What remains
  open here is only the per-effect tolerance table.
- **Cost under load — partly closed 2026-11-13.** The noise gate was measured
  2026-11-12 on macOS, one-clip 3 s gated project through the mixer: mix mean
  0.004 ms at 18 dB against 0.003 ms at 0 dB, p99 0.006 against 0.005, zero
  overruns. The gate is a rounding error against the 10 ms deadline on this
  material. The spatial effects were measured on the same host through
  `crates/or_render/tests/compose_stage_cost.rs::visual_effect_stage_cost`, one
  1080p RGBA frame whose source is a real rasterised title: copy 0.4 ms,
  brightness 3.1, contrast 3.5, saturation 3.8, blur 27.6 ms (8 px, and flat to
  128 px because the pass count is radius-independent), full four-effect stack
  36.7 ms. So a blur is ~70x a colour grade and is the only effect that needs a
  budget of its own; the others sit inside the frame's decode cost. The blur was
  50.2 ms before its sliding-window rewrite in the same change. Debian and Windows
  stage rows are still unmeasured, so no cross-host claim is made.
- **Non-macOS audio runs.** Noise-gate behaviour is measured on one host; Windows
  is UNVERIFIED. Debian now has its device path verified and the loopback signal
  measured, but not the gate's audible effect, because that host cannot be
  listened to.
- **Effect stack semantics.** More than one instance of the same effect is
  permitted up to the bound, but the ordering rule between instances of different
  effects is fixed by the stored vector, not by an explicit product decision.
- **Reversed clips and audio — DECISION REQUIRED, with a recommendation.**
  This is the one item on this page that is a product choice rather than an
  engineering gap, so it is written out in full and left un-implemented. The
  states below are what the tree does **today** at `1bfd72e4`; the recommendation
  is what this document proposes should happen instead.

  **The defect.** `timeline set-clip-playback --reversed true` is documented to
  the model and to the user as flipping "direction for video and audio"
  (`crates/or_cli/src/mcp.rs:1686`), and the capability is offered in the UI as
  "Reverse Selected Clip" for any media clip. The video path honours it: the
  mapping mirrors inside the clip span (`crates/or_app_bridge/src/preview.rs:2103`,
  `mapped_source_time`). The audio path does not: `AudioClip`
  (`crates/or_app_bridge/src/preview.rs:2629`) has no `reversed` field, and both
  construction sites that drop it are the ones that build a *video track's own
  soundtrack* (`reversed,` at `:2891` and `reversed,` at `:2907`) and the audio
  track's clip (`reversed: _,` at `:2961`). So a reversed clip with sound plays
  its picture backwards over audio that still runs forwards. The two paths
  disagree, which R16 makes a defect whichever answer is chosen.

  **Three behaviours a user could plausibly mean**, each with what it would
  require:

  1. **Reverse picture and sound together (synchronous reversal).** What the
     current capability text literally promises. The export and preview mixers
     would walk the decoded audio window backwards and resample it in the reverse
     direction; the noise gate, fades and gain apply to the reversed signal in the
     same positions. Cost: the mixer's position arithmetic
     (`mix_audio_samples`, which advances `position_numerator` forward) gains a
     direction, the streaming path gains a reversed block walk, and the cached
     path's chunk order reverses. Audibly this makes a reversed clip's ambience
     run backwards — which is correct for the "reverse a moment" effect and wrong
     for anything with speech or music, because reversed speech is unintelligible
     and reversed music is not a thing users ask for.
  2. **Reverse picture, keep sound forward (today's actual behaviour).** Cheap,
     already shipped, and defensible only if it is *stated*: the reverse flag
     becomes a picture-only operation and the capability text says so. The
     problem is that it is currently indistinguishable from a bug for the user who
     noticed the mismatch, and the CLI copy promises otherwise.
  3. **Reverse picture, silence the clip.** Treat reverse like a non-1× preview
     speed, which already turns audio off
     (`crates/or_app_bridge/src/preview.rs:659`, with the reasoning at `:737`:
     "the mixer renders at 1x; a speed other than 1x is therefore silent"). One
     rule — "the mixer only ever plays a media clip's audio forward at 1×" —
     covers reverse, freeze and the rate cases together, and no user is misled by
     a soundtrack that silently disagrees with the picture.

  **A decision request for the owner is at
  [evidence/2026-11-13/reversed-audio-decision-request.md](../../../evidence/2026-11-13/reversed-audio-decision-request.md)**,
  which states the impact of each answer on preview, export, timeline and
  undo/redo in one table and separates what is blocked on the answer from what is
  not. Nothing below has been implemented while the question is open.

  **Recommendation: option 3 for this product, with option 1 recorded as the
  roadmap answer if reversed-audio ever becomes a requested feature.** Reasons:
  (a) it is the only option that makes the existing non-1× audio rule apply
  uniformly instead of carving a second exception; (b) the capability text and the
  CLI description then change in one place from "direction for video and audio" to
  "direction for picture; reversed and slowed clips play silent", which is a
  sentence a user can act on; (c) it needs no new mixer arithmetic on the real-time
  path, so it cannot regress the 10 ms deadline the audio-mixer spec sets; and
  (d) the "reverse a moment" effect that option 1 serves is rare compared with the
  mis-click that would silently reverse a music bed. The trade-off is explicit and
  should be shown in the UI: **a user who reverses a clip with sound gets a silent
  clip, and the reverse action must say so before it is applied** rather than after
  playback surprises them.

  **Illustrated behaviour**, for one 4 s clip whose audio is
  `A B C D` (one letter per second) and whose picture frames are `1 2 3 4`:

  | state | picture (today, all options) | audio option 1 | audio option 2 (today) | audio option 3 (recommended) |
  |---|---|---|---|---|
  | forward | `1 2 3 4` | `A B C D` | `A B C D` | `A B C D` |
  | reversed | `4 3 2 1` | `D C B A` | `A B C D` (mismatched) | silence |
  | reversed, then split at 2 s | `4 3` + `2 1` | `D C` + `B A` | `A B` + `C D` | silence + silence |
  | frozen (video only) | `1 1 1 1` | — | — | audio untouched, as today |

  **Coverage the decision must carry.** Whichever option is chosen, it has to hold
  in all five places a reversed clip can be observed, and the choice must be
  recorded in each: preview playback, streaming export (`OR_EXPORT_AUDIO` unset),
  cached export, save/reopen (the flag round-trips and is asserted by
  `a_reversed_media_clip_round_trips_and_stays_forward_by_default`), and undo/redo
  — which today already works for the flag itself because it is ordinary clip
  content. Option 1 additionally needs a decoder-level reverse read: a backward
  `frame_at`/`samples_at` walk, because seeking a compressed audio stream backwards
  once per block is not viable. That is the engineering cost that separates option
  1 from the other two, and it is why this page does not implement it speculatively.

  **What the split/trim work in this pass already changed for reverse.** The
  source-range arithmetic for a reversed clip is now correct in
  `split_content`, `trim_content_start` and `slip_content`
  ([editing spec](../editing/spec.md) AC2): splitting a reversed clip gives the
  later half the earlier source, and trimming a reversed head does not move the
  source start. So if option 1 is chosen later, the timeline state it would have to
  render backwards is already consistent; only the audio walk is missing.
  `frozen` is documented as video-only and the audio path already ignores it, which
  stays consistent under all three options.
