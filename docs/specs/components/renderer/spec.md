# Specification — Renderer and compositor

Status: READY
Last reviewed: 2026-11-13

Scope: turning an evaluated snapshot plus layers into pixels — the compositing
contract, the two readback layouts, preview/export agreement, and the job-priority
guarantee. Frame production for export is in
[components/encoder](../encoder/spec.md); frame lifetime for the viewer is in
[architecture/spec.md](../../architecture/spec.md) R13–R14.

Owning documents: [architecture/realtime-plane.md](../../../architecture/realtime-plane.md),
[architecture/media-pipeline.md](../../../architecture/media-pipeline.md).
Implementation: `crates/or_render/`, `crates/or_motion/`.

## Purpose

Preview and export must produce the same picture from the same edit. If they
diverge, a user sees one thing and ships another. The renderer is therefore one
implementation with two output layouts, and the layouts are held to a stated
tolerance rather than assumed equal.

## Requirements

- **R1** There MUST be exactly one compositor implementation. Preview (RGBA
  readback) and export (NV12 planes for hardware H.264) are two output paths of the
  same composition, not two renderers.
- **R2** Layers are ordered, composited with premultiplied alpha, in a defined
  colour space (BT.709 / MPEG range for video output). A limited/full range mix-up
  is a defect, not a tolerance.
- **R3** The two layouts MUST agree: PSNR ≥30 dB between the RGBA and NV12 results
  of the same composition, ink centroid within 0.5 px, and pure black staying
  black. The floor is a per-composition metric measured by
  `crates/or_render/tests/preview_export_parity.rs` on the composition that test
  builds, on a real GPU backend (Metal and Mesa are the recorded ones; the
  observed value is 62.60 dB on both). A backend that cannot reach the floor does
  not get a parity claim; the floor itself is not lowered for it.
- **R4** An empty composition MUST produce a defined frame (black at the requested
  size), not a failure.
- **R5** Text layers MUST be cacheable by key so an unchanged title costs no
  re-rasterisation; an uncached text layer MUST still render correctly. The cache
  key MUST include the layer scale (R11), because one title drawn into a preview
  canvas and into a full-size export canvas is a different picture.
- **R6** A frame MUST be produced for the requested exact size; a size mismatch is
  an error, never a silent scale.
- **R11** A composition is resolution-independent: an element authored in
  composition-relative or typographic units MUST cover the same fraction of the
  frame at every render size. A point of type is `4/3` pixels only when the canvas
  being rendered is the composition's own size; a render into a smaller or larger
  canvas MUST scale every point-derived quantity (type size, tracking, background
  padding) by `render_width / canvas_width`, so a downscaled preview and a
  full-size export describe one picture. Drawing type at an absolute pixel size
  regardless of the canvas is a defect: it made a title twice its exported size in
  a 4K project's preview and 1.5× in a 1080p export delivered at a 720 short side.
  This is the same invariant the viewer overlay already holds when it scales type
  by `display.width / canvasWidth`; the renderer is not free to disagree with it.
  MotionScene is exempt only in the narrow sense that it authors and rasterises at
  one canvas size, so its scale is unity and its pixels are unchanged.
- **R7** Playback-critical render work MUST outrank opportunistic background work
  (waveforms, previews, analysis) on the same job pool.
- **R8** A GPU-less host MUST fall back to a software path and report that it is
  software; it MUST NOT silently claim GPU performance.
- **R9** Compositing MUST NOT mutate project state or bump the revision (see
  [architecture/spec.md](../../architecture/spec.md) R6/R8).
- **R10** MotionScene rasterisation feeds the same compositor; it MUST NOT have a
  private compositing path.
- **R10a** A rasterisation pass MUST be able to report, per node, the canvas box
  its ink actually covered, in signed pixels, together with how many of its pixels
  fell outside the canvas. The measurement MUST come from the pass that draws the
  frame, not from a second estimator: a text node's declared box is a
  character-count estimate and cannot answer whether text leaves the frame or
  collides with another block. A render that does not ask pays nothing for it.
- **R10b** Text a scene asks to draw that the bundled faces cannot render MUST be
  reported as a validation error naming the node and the code point. Shaping
  substitutes `.notdef` silently, so an unsupported character removes itself from
  the picture with no other symptom; the answer MUST come from the shaper that
  draws the glyphs, not from a coverage table maintained beside it. Every verb
  that accepts a scene for use MUST apply the same check, and MUST refuse the
  scene; a verb that draws a still MAY still draw it, because refusing would hide
  the defect instead of showing it.

## Data model and invariants

- A composition is `(snapshot at revision N, exact time, size, ordered layers)`.
- A layer is a software RGBA surface or an NV12 video surface plus a transform and
  opacity; effects are applied in layer order.
- Output is either RGBA8888 (preview, packed RGBA profiles) or NV12 planes
  (hardware H.264). Both are produced by the same shader path.
- The renderer holds no project reference after the snapshot is adopted.

## Component responsibilities and contracts

| Component | Owns |
|---|---|
| `or_render` device | adapter selection, software fallback, capability report |
| `or_render` compositor | layer ordering, blending, colour conversion, readback |
| `or_motion` | rasterising scenes into layers the compositor accepts |
| job manager | priority classes and queue bounds |

## Errors, cancellation and recovery

- No usable adapter is reported as `UNVERIFIED` with the reason, not as a product
  failure.
- A cancelled frame is dropped silently; it is not an error (see architecture
  R15).
- A failed text rasterisation fails that layer's composite with the reason and
  does not corrupt cached layers.

## Performance and resources

- Offscreen frame cost is measured by the `render-frame-time` row (640×360
  submission plus readback) on the host's real GPU, and MUST stay inside its
  documented budget.
- Playback-critical frames under a saturated job pool are measured by
  `crates/or_render/tests/queue_priority.rs` and MUST keep their documented bound;
  "playback outranks analysis" is measured, not asserted.
- Stage costs (empty scene, one video layer, video plus cached text, video plus
  uncached text, composited NV12) are reported by
  `crates/or_render/tests/compose_stage_cost.rs` so a regression in one stage is
  visible instead of averaged away.
- Memory: the compositor holds at most the layers of one frame plus cached text
  surfaces; it MUST NOT retain per-frame pixel copies beyond the bounded mailbox.

## Cross-platform behaviour

- macOS uses Metal through wgpu; Linux uses Vulkan (measured 62.60 dB parity on
  Intel UHD 770/Mesa); Windows uses DX12. Parity is required on each, and the
  measured PSNR is reported per adapter rather than as one global number.
- A software rasteriser (lavapipe/llvmpipe) is reported as software and is never a
  GPU claim.
- Android preview does not use this path.

## Acceptance criteria

- **AC1** One composition rendered as RGBA and as NV12 reaches PSNR ≥30 dB, ink
  centroid within 0.5 px, and black stays black, on a real adapter.
- **AC2** An empty composition renders a defined black frame at the requested size.
- **AC3** Cached and uncached text layers produce the same picture.
- **AC4** A requested size that cannot be created is an error, and no frame is
  published.
- **AC5** A playback-critical frame keeps its bound while the job pool is
  saturated with opportunistic work.
- **AC6** With no usable GPU adapter, the render row reports `UNVERIFIED` with the
  reason and the software fallback still produces correct frames.
- **AC7** A composite leaves the project revision unchanged.
- **AC8** Stage costs are reported separately for the five stage scenarios.
- **AC9** One title composited into a canvas at half the composition's width covers
  the same fraction of the frame as the same title at full width, and the scaled
  render is smaller in absolute pixels — so the equality is a scaled picture, not
  two identical rasters. A render at the composition's own size uses unity, and a
  malformed zero-width composition falls back to unity rather than dividing by
  zero.
- **AC10** A blur conserves a white glyph's luminance over black to within 2 % and
  keeps the glyph white, and a transparent hole between opaque neighbours fills
  with the neighbours' colour rather than black — the two ways averaging
  straight-alpha colour went wrong.
- **AC11** Every effect and every transition has one exact expected result for a
  fixed source, stated as bytes in the test rather than copied from a run:
  brightness offsets each channel by its milli share of 255 and clamps; contrast
  pivots on 128; saturation at 0 leaves each channel at the pixel's luma;
  cross-dissolve scales alpha and leaves colour; fade-through-black scales colour
  and leaves alpha; an entering wipe keeps the left, an exiting wipe the right.
  Those frames are bit-exact, so no tolerance applies to them, and rendering one
  twice gives the same bytes.
- **AC12a** Keyframed animation MUST be sampled in **clip time**: the sample the
  renderer draws at a given timeline time is the value at that time minus the
  clip's own start, so moving a clip moves its animation instead of restarting
  it, and two clips carrying the same keyframes animate identically wherever they
  sit. Two samples taken inside one clip's span MUST NOT be the same transform.
- **AC12** The one tolerance that does apply is stated once and measured: an
  effected frame composited to RGBA and to NV12 agrees at PSNR ≥30 dB. That floor
  belongs to 4:2:0 chroma subsampling, not to the effect — an effect may not
  become approximate and borrow the floor.

### What each tolerance covers

Three different comparisons happen in this component and they do not share a
number. Reading them as one "pixel difference allowance" is how a real defect gets
waved through.

| Comparison | Requirement | Why | Where |
|---|---|---|---|
| Same effect run twice, or preview vs export of the effect's own arithmetic | **bit-exact** | integer 8-bit maths on one thread at a time; any drift is nondeterminism | `effect_golden_frames.rs`, `or_render` unit tests |
| RGBA readback vs NV12 readback of one composition | **PSNR ≥30 dB**, ink centroid ≤0.5 px, black stays black | 4:2:0 carries a quarter of the chroma samples, so a coloured edge is lossy by construction | `preview_export_parity.rs` |
| A composition rendered at two sizes | **equal share of the frame** within 0.02 for ink height and 0.006 for a blur ramp, plus genuinely different absolute pixels | resampling a picture changes pixels; the picture's shape must not change | `preview_export_parity.rs::a_half_size_canvas…`, `or_render` unit `a_blur_covers_the_same_share…` |

Observed values: plain composition **62.60 dB**, effected composition **55.40 dB**
— the same 55.40 dB on Apple M5 / Metal and on Intel UHD 770 / Mesa, so the floor
is met by two independent backends and is not being consumed by slack. Both are far
above 30 dB; the floor exists for weaker hardware that has not been measured, not
for the hardware that has. No adapter-relative tolerance is granted: an adapter that cannot
reach 30 dB fails and loses its parity claim rather than getting a lower number.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1 | `crates/or_render/tests/preview_export_parity.rs::preview_rgba_and_export_nv12_agree_on_one_composition` | integration (needs a real GPU) |
| AC2, AC3, AC8 | `crates/or_render/tests/compose_stage_cost.rs` | integration |
| AC4 | `crates/or_render/tests/render_frame_time.rs`; `crates/or_app_bridge/src/preview.rs::a_canvas_exports_at_its_exact_size` | integration |
| AC5 | `crates/or_render/tests/queue_priority.rs::playback_critical_frame_time_survives_a_saturated_job_pool` | integration |
| AC6 | `crates/or_render/tests/queue_priority.rs` (UNVERIFIED report path), `scripts/bench_quality.py` (`render-frame-time`) | integration + gate |
| AC7 | `crates/or_ipc/tests/live_host.rs::export_job_requests_share_the_live_application_and_ipc_route_without_mutation` | integration |
| AC9 | `crates/or_render/src/text.rs::a_title_covers_the_same_share_of_the_frame_at_two_render_sizes`, `::the_default_scale_draws_one_point_as_four_thirds_of_a_pixel`, `::a_malformed_composition_width_falls_back_to_unity_instead_of_dividing_by_zero`; `crates/or_app_bridge/src/preview.rs::the_text_scale_follows_the_composition_not_the_render_canvas`, `::a_short_side_export_scales_type_with_the_canvas` | unit |
| AC10 | `crates/or_render/src/lib.rs::a_blur_conserves_a_white_glyphs_energy_instead_of_dimming_it`, `::a_blur_leaves_a_transparent_hole_transparent` | unit |
| AC11 | `crates/or_render/tests/effect_golden_frames.rs::a_brightness_offset_moves_every_channel_by_its_stated_share_of_255`, `::contrast_pivots_around_mid_grey_and_saturation_leaves_grey_alone`, `::a_cross_dissolve_scales_alpha_and_a_fade_through_black_scales_colour`, `::a_wipe_reveals_from_the_left_when_entering_and_conceals_from_the_left_when_leaving`, `::the_effect_and_transition_frames_are_the_same_bytes_every_time` | integration (no GPU needed) |
| R10a | `crates/or_render/src/motion.rs::ink_reports_where_the_pixels_are_not_where_the_box_is`, `::ink_outside_the_frame_is_reported_instead_of_clamped`, `::a_node_that_draws_nothing_has_no_bounds`; `crates/or_cli/tests/semantic_cli.rs::motion_layout_measures_ink_beside_the_declared_box` | unit + integration |
| R10b | `crates/or_render/src/text.rs::a_character_the_bundled_faces_lack_is_reported`, `::covered_text_and_repeats_report_nothing_and_once`; `crates/or_cli/tests/semantic_cli.rs::motion_validate_names_text_the_bundled_faces_cannot_draw` | unit + integration |
| AC12a | `crates/or_app_bridge/src/preview.rs::a_keyframed_clip_draws_a_different_transform_at_each_keyframe` (0 / 250 / 500 milli-canvas across a 2 s ramp, on a clip starting at 10 s) and `::a_keyframe_is_an_offset_from_the_clip_start_not_a_timeline_time` (a 2 s opacity ramp on a clip starting at 120 s reads 0 at its start and 5 000 one second in); both proven red by sampling timeline time against the offsets | unit |
| AC12 | `crates/or_render/tests/effect_golden_frames.rs::an_effected_frame_survives_both_output_layouts_within_the_layout_floor` (55.40 dB measured on Metal); `crates/or_render/tests/preview_export_parity.rs::a_transitioned_layer_is_the_same_picture_in_both_output_layouts` (all three kinds, both directions, at 0/50/100 % progress) | integration (needs a real GPU) |

## Non-goals and rejected alternatives

- No second compositor, no Metal-specific or VAAPI-specific adapter layer: one
  wgpu spine (ADR 0002).
- Sharing a GPU surface directly with the encoder is refused while wgpu external
  texture support is absent (ADR 0015); the export path reads back planes instead.
- Concurrent independent render lanes were rejected: one shared `wgpu` device
  serialises at `poll(PollType::Wait)`, so apparent parallelism measured slower.

## Open decisions

- Whether the 30 dB parity floor should be raised per adapter is undecided; 62.60
  dB measured means the current floor is loose for the measured adapters but has
  not been tested on weaker hardware.
- Software-fallback quality is unmeasured beyond correctness; there is no
  performance requirement for a GPU-less host.
