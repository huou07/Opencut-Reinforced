# A frame that gathers light

Date: 2026-11-26

Capability matrix row 55 read `Motion blur (temporal accumulation) | MISSING | — |
Integrating several frames weighted by a shutter interval — needs a decoder
contract that survives cuts, freezes and speed ramps.` The row was right about
the difficulty and wrong about where it lives.

## What was there

Nothing: a frame was always the instant `frame_rate.frame_time(index)` named.
`crates/or_app_bridge/src/preview.rs::render_with_background` resolved that one
time — cuts, holds, reverse, freeze, non-unit `playback_rate` — built the layers
and composited once, and both the viewer (`PreviewRuntime::render_at`) and the
exporter's render thread called it.

The row's stated obstacle was a decoder contract. Blending already-decoded
pictures would indeed need one: a shutter window that crosses a cut has to know
which decoder each half belongs to, a freeze has to be weighted differently from
a moving shot, and reverse plays the source backwards. That is a second timeline
evaluation, and the place where preview and export would drift apart.

## The reframing that removed the obstacle

Do not blend pictures. Render the PROGRAM several times.

`render_with_background` already answers "what does this programme look like at
this exact rational time", and it does so for every time the caller names, not
only for frame boundaries. So the shutter is a loop over that function, and every
hard case the row listed is resolved by the code that already resolved it.
`shutter_sample_times` computes the times; `render_integrated` renders and
averages them; `PreviewRuntime::render_at` reaches it through `render_with_size`,
so the viewer and the file cannot disagree.

That also settled the model: the shutter is a SEQUENCE setting
(`ProjectTimeline::shutter`, `ShutterInterval` in ten-thousandths of one frame,
0..=30 000), because a shutter belongs to the camera a programme was shot on. A
per-clip shutter would make the cost of a frame depend on which clips overlap it,
and a crossfade would be integrated twice as widely as the shots it joins.

## The two decisions that are invisible in a still frame

Both answers had a defensible opposite, and no test of a static picture would
have caught either, so both are recorded in
[ADR 0018](../../adr/0018-integrating-a-frame-in-the-compositors-space.md) rather
than left in the loop.

**Premultiplied, not straight.** The sum is `sum(colour × alpha)` divided by
`sum(alpha)`, with coverage a plain mean of alpha. A straight mean of "absent"
(0,0,0 at alpha 0) and "white at full coverage" gives mid grey at full coverage;
the honest answer is white at half coverage. The lane states it exactly: a
100-grey pixel at full alpha integrated with a 255-red pixel at zero alpha
averages to `[100, 100, 100, 128]`.

**In the compositor's encoded space, not in linear light.** The layer shader
blends `Rgba8Unorm` values (`fs_main` in `crates/or_render/src/lib.rs`:
`return vec4<f32>(blended, 1.0) * layer.a + base * (1.0 - layer.a);`), so every
partially covered pixel this renderer draws is a blend of encoded values. A white
edge at 50 % coverage reads 128 under that rule; the same edge integrated in
linear light and converted back reads 188. A shutter that disagreed with the
compositor's own antialiasing would look like a halo, and the disagreement would
grow with the shutter width — the exact axis a person turning the control moves.
The arithmetic was checked before the ADR was written
(`encode(0.5) = 188`, `0.5 × 255 = 128`).

## Sample count and the window

`ShutterInterval::sample_count()` is `ceil(bp × 12 / 10 000)` floored at two, and
exactly one at a closed shutter: 2500 reads three, 5000 reads six, 10 000 reads
twelve, and the 30 000 bound reads thirty-six. Fixed, never adaptive — the same
rule as `CURVE_SUBDIVISIONS = 16` in the scene renderer, because preview and
export must agree on one scene by construction rather than by tolerance.

The samples are the MIDPOINTS of equal bins, so a 180° shutter at 30 fps asks for
±5/720, ±3/720 and ±1/720 seconds, which averages to the frame's own time to the
last rational. "Midpoint" rather than "endpoints" because a bin's midpoint is the
unbiased estimate of the light gathered across it, and because the endpoints of
the outermost bins would be a shutter edge that samples the same instant twice.
The window is intersected with the programme: sampling before zero or past the
content end would mean inventing black, which darkens the first and last frame of
every delivery.

`exact_fraction` reduces by the GCD before constructing a `RationalTime`,
because ten-thousandths of a 60 000 Hz frame interval overflows a `u32`
denominator in the intermediate — a silent `None` there would have made every
shutter silently closed at high rates.

## What was measured

Ten lanes in `crates/or_app_bridge/src/preview.rs::shutter_integration_tests`,
all on a 320×180 programme whose text clip travels twelve canvas widths a second:

| Lane | What it pins |
|---|---|
| `a_half_open_shutter_reads_six_bins_centred_on_the_frame` | exact offsets ±5/720, ±3/720, ±1/720; mean == the frame time |
| `the_widest_shutter_reads_thirty_six_instants` | the bound's count |
| `a_closed_shutter_reads_the_instant_itself` | one sample |
| `the_window_is_clipped_to_the_programme` | three samples at t=0 and at the content end |
| `a_shutter_without_a_frame_rate_is_refused` | `SHUTTER_FRAME_RATE_REQUIRED` by name |
| `the_average_weights_colour_by_coverage` | 100-grey full alpha + 255-red zero alpha → `[100, 100, 100, 128]` |
| `identical_samples_average_to_the_sample` | three identical samples average to themselves |
| `a_closed_shutter_renders_the_frame_unchanged` | byte-identical to `render_with_background` |
| `a_half_open_shutter_smears_a_moving_subject_in_both_directions` | ink 3 px → 22 px, reaching ≥ 4 px BOTH ways |
| `a_shutter_reaches_the_nv12_planes` | the delivery path converts the average |

The smear lane's numbers, which is what makes it a claim about pictures rather
than about a function returning something different: closed shutter
`(158, 75, 161, 103)` — three pixels wide — and 180° `(148, 75, 170, 103)` —
twenty-two pixels wide, reaching at least four pixels before and after the
clean frame's own ink.

## Proven red five ways

1. `let shutter = or_core::ShutterInterval::CLOSED;` (ignore the programme's
   value) → the smear lane and the NV12 lane red.
2. A straight unweighted mean in the render loop → the smear lane red.
3. `colour += pixel` without the `* alpha` → three lanes red (coverage,
   identical samples, smear).
4. `offset = index*2 + 1` (window starts at the frame instead of centred on it) →
   three lanes red (six bins, clipped window, smear).
5. Removing the per-sample cancellation check → **stayed green**. That is not a
   missing test: `render_with_background` performs the identical check at its
   head (`PREVIEW_CANCELLED`), so the loop's copy could never fire. The check was
   deleted rather than kept beside a comment claiming it mattered.

## One trap worth recording

The first smear lane measured 319 px for both shutters. The ink detector compared
ALPHA, and `render_with_background` composites over `SyntheticColor::BLACK`,
which writes alpha 255 everywhere — so "ink" was the whole frame and both
pictures were equally inked. The lane detects ink by RGB luma now. A test that
passes for the wrong reason is not evidence, and this one passed twice.

## The same claim, measured through a delivered file

The lanes above exercise the bridge in process. This is the same board through
the real surfaces on Debian, `target/debug/or` at `c53238c2`: a 320×180 project at
30 fps whose text clip sweeps twelve canvas widths a second, exported twice as a
PNG sequence (`--profile png`, 60 frames) with only the shutter changed, and once
as an MP4 so the NV12 path is the one that produces the file.

```
$ or timeline set-shutter --project a.orproj --basis-points 5000
Sequence frame rate: 30/1 fps (revision 7), 180° shutter (6 samples per frame)

frame   closed span    open span   closed px   open px
   25         3..10          0..14         376       705
   26        28..34         23..40         329       846
   30       130..137       124..142         376       893   (2.4x wider)
   37       310..317       304..319         376       752
```

Three things that the in-process lanes could only assert, and this run shows:

- The smear reaches BOTH ways from the clean frame's own ink, and it is
  asymmetric at the edges for the right reason — frame 25 is clipped at x=0 by
  the programme, and frame 37 is clipped at x=319 by the canvas, so a shutter
  that read outside either would have manufactured black there.
- Delivering again with the shutter CLOSED reproduces the first delivery
  byte-for-byte (`diff -r` over 60 PNGs and their plan sidecar: identical). The
  feature costs nothing until it is asked for, which is a claim about bytes and
  not about intent.
- The MP4 (NV12) frame 30 measures x 125..140 — 16 px of ink between the packed
  path's 19 px (open) and 8 px (closed). Chroma subsampling plus one H.264
  quantiser pass costs a couple of edge pixels, exactly as it does for every
  other frame; the INTEGRATION did not disappear on the delivery path.

The durable side, read back from the saved file rather than from memory: schema
version 13, `"shutter": {"fraction_basis_points": 2500}` present, and after
`--basis-points 0` the key is ABSENT — a closed shutter is the default and is not
written, so a project that never sets one keeps the file it had.

One session, one history: `set-shutter 2500` → revision 10, `history undo` →
revision 11 and the read shows 180° again, `history redo` → revision 12 and 90°.
The three refusals end to end: `30001` and `abc` and a missing flag all exit 2
with `INVALID_ARGUMENTS` and leave the revision where it was.

## Cost, stated rather than discovered

Integration is linear in the sample count and each sample is a whole render, so a
180° shutter at 30 fps costs six renders per delivered frame. That is why the
width is bounded at three frame intervals and why the count is derived from the
width instead of being chosen separately. A closed shutter — the default, and the
state of every project that never asks — takes one sample and is byte-identical
to the frame this build always rendered, so the feature costs nothing until it is
turned on.

## Gates at this revision

Debian, all green: `cargo test --workspace` **1935 passed / 0 failed / 40
ignored**; `cargo clippy --workspace --all-targets --locked -- -D warnings`
clean; `cargo fmt --all -- --check` clean; `scripts/check-repo.sh` 1516 tracked
files; `scripts/acceptance.sh` `PROJECT_ACCEPTANCE=PASS` with 8 UNVERIFIED lanes,
`failed: []`; `flutter test` **996 passed / 6 skipped**, `flutter analyze` clean,
`dart format` 257 files 0 changed.

macOS at `c53238c2`: workspace **1936 passed / 0 failed / 40 ignored**,
`check-repo.sh` 1516 files, `flutter test` **1002 passed**, analyze clean, format
clean. Windows: workspace **1914 passed / 0 failed / 40 ignored** on the affected
crates plus the full gate, `check-repo.sh` 1516 files, clippy clean on the five
touched crates, `flutter test` **995 passed / 7 skipped** (`FTEST_EXIT=0`).

The per-host totals differ and that is expected — a crate compiles a different
test set on each platform (see `docs/reference/testing.md`), so only a
per-crate, per-host comparison means anything.
