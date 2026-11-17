# MotionScene renders on the CPU, and the reason it took eight minutes was one lookup per pixel

Date: 2026-11-17
Revision: `ba34dc36` + this round

## The report this page answers

> A ten-minute video took about eight minutes to render, with the CPU pinned at
> nearly 100 %.

That number is real, and it is worth saying first what it is **not**: it is not the
export path. The same ten-minute project — 541 clips, 32 MotionScene beats, 306 text
clips, 234 audio clips, 18 000 frames at 1920×1080, 30 fps — exports through
MP4/H.264/AAC on this MacBook Air M5 in **66.2 s at 271.8 fps** when the compositor
and encoder are the whole job. If the eight minutes had been export, the export
would have been the thing to fix, and it is not.

The eight minutes were spent *before* the project existed, producing the 32 beat
videos that the timeline imports. That is the MotionScene materialisation path, it
runs at ~100 % CPU on all cores by design, and this page is the measurement of it.

## What actually renders a MotionScene, and on what

The mission asked for the renderer to be identified before it was optimised, and
for no assumption that a GPU path had ever existed. The answers, from the tree
rather than from memory:

| Question | Answer | Where |
|---|---|---|
| Which renderer? | `crates/or_render/src/motion.rs`, the vector-to-pixel step between `or_motion::evaluate_scene` and the shared compositor | ADR 0007's canonical path |
| Rasterise on CPU or GPU? | **CPU only** | no `wgpu`, `gpu` or adapter reference appears anywhere in `motion.rs`, `motion_image.rs` or the `or_motion` crate |
| Which adapter/backend is opened? | **None.** The materialiser opens no render device | `crates/or_app_bridge/src/api/motion.rs` builds an `FfmpegSoftwareExportWriter` and nothing else |
| Is there GPU command execution? | **No.** There is no upload, no compute pass and no readback in this path | as above |
| Was there a regression between revisions? | **No GPU path was ever removed.** `git log --follow crates/or_render/src/motion.rs` shows the file arriving as a CPU rasteriser (`27399f7d`) and gaining a worker pool (`d32e64fb`); no commit introduces or deletes a device | `git log` |
| What is the CPU doing? | Geometry/layout evaluation, then per-pixel shape coverage and blending, then the FFV1 encode | measured below |

So the honest classification is: **MotionScene is a CPU vector rasteriser with a
bounded thread pool, and it always has been.** The mission's own instruction — do
not conclude that "the CPU is at 100 %" means nothing can be improved — is exactly
right, and the improvement turned out to be in the rasteriser's inner loop rather
than in which processor runs it.

An optimisation of this path therefore cannot be "move it to the GPU" without first
knowing what it spends its time on. That is what the next section measures.

## Where the frame time went

A new lane, `crates/or_render/tests/motion_scene_profile.rs`, loads the authored
scenes from disk and times the two halves a frame is made of, then splits the
rasteriser's cost by instruction kind by re-drawing one frame at a time with only
one kind kept. It samples 24 frames per scene; on the owner's 32-beat explainer that
is 805 frames.

Before, on this host (`--release`, one job, host otherwise idle):

| quantity | value |
|---|---|
| scenes / sampled frames | 32 / 805 |
| `evaluate` p50 | **0.054 ms** per frame |
| `rasterize` p50 | **208.96 ms** per frame |
| — rectangles | 94.08 ms |
| — ellipses | 75.12 ms |
| — text | 0.49 ms |

The arithmetic that reproduces the report: 18 000 frames ÷ 9 workers × 209 ms ≈
**7 minutes**. The report said eight. Evaluation, text shaping, fonts, layout,
camera and keyframe maths together are 0.05 ms — a thousandth of the frame — so
none of them was the problem, and a glyph cache would have bought 0.5 %.

## The defect

`rasterize_with`, the **ordinary** path, delegated to `rasterize_with_ink`:

```rust
fn rasterize_with(...) -> Result<RasterizedMotionFrame, MotionRasterError> {
    let (frame, _ink) = rasterize_with_ink(frame, images, text)?;
    Ok(frame)
}
```

`rasterize_with_ink` is the mode a scene *audit* asks for: it reports the box each
node's ink covered. It was written to be free when unused — the `Canvas` keeps
`ink: Option<BTreeMap<String, InkExtent>>` and the comment says "`None` for a plain
render, so the ordinary path pays nothing for the question". It never was `None`,
because the ordinary path asked for the granular answer and threw it away.

`Canvas::blend` then did this for **every blended pixel**:

```rust
if let (Some(ink), Some(node)) = (self.ink.as_mut(), self.drawing.as_ref()) {
    ink.entry(node.clone()).or_default().grow(x, y, inside);
}
```

A `String` clone and a `BTreeMap` lookup per pixel. On a frame made mostly of
full-bleed cards — which is what an explainer beat looks like — that is millions of
allocations per frame. It was not a rasterisation cost at all; it was bookkeeping
for a question nobody asked.

Two smaller costs sat behind it, and both only became visible once the first was
gone:

- `unrotate` was called once per pixel and computed `to_radians` and `sin_cos`
  inside it, so a shape paid a transcendental per pixel to apply a rotation that
  is constant for the whole shape.
- The scan covered the shape's **circumscribed circle** (a square of side
  `2·√(w²+h²)`), not the shape. For an unrotated 1920×1080 background that is
  wasted work on every frame of every scene.

## The change

Three changes in `crates/or_render/src/motion.rs`, each one behaviour-preserving by
construction and checked against real pixels:

**1. The ordinary path asks for no ink.** `rasterize_with` calls
`rasterize_impl(…, wants_ink: false)`, so no map is allocated and `Canvas::blend`
takes a branch that is statically absent for the whole frame. When ink *is*
wanted, the box accumulates in `Canvas::drawing: Option<InkExtent>` — one plain
value — and is written into the map **once** per instruction, and only when the
node actually drew something, which is what the per-pixel path produced (it only
ever created an entry on a draw).

**2. The rotation is hoisted, and the scan is the footprint.** `sin`/`cos` are
computed once per shape (`0.0`/`1.0` when the rotation is zero), and a pixel applies
them as `dx·cos + dy·sin` / `−dx·sin + dy·cos`. The scan bounds are the rotated
footprint, `|w/2·cos| + |h/2·sin|` by `|w/2·sin| + |h/2·cos|`, clamped inside the
old circumscribed square — which is exactly the box itself when the rotation is
zero, so the common case shrinks and no case widens.

**3. An opaque source is a store.** `Canvas::blend_inside(offset, color)` takes an
offset the scan has already proved inside the canvas, and when `source_alpha >= 1`
it writes the four channels directly: source-over with `source_alpha = 1` is
`out = source` for every channel *and* for alpha, so the division and the rounding
both disappear. This cannot move a pixel — `round(x / 255 * 255) == x` for every
`u8`, verified over all 256 values rather than asserted.

## The proof that the pixels did not move

Nine stills were rendered from real authored scenes **before** any edit, and their
PNG sha256 hashes recorded (`/tmp/or-prof/golden-before.txt`):

scenes `01-b01-hook` at 1/2 s, `06-b06-triangle` at 13/4 s, `11-b11-count83` at
77/10 s, `14-b14-div2` at 3/1 s, `17-b17-eq` at 41/2 s, `18-b18-14pts` at 22/5 s,
`23-b23-9pts` at 7/1 s, `26-b26-probdef` at 99/10 s, and the in-tree
`motion-scenes/nuclear-plant` at 15/1 s — deliberately chosen for rotated shapes,
gradients, rounded corners, arrows, images and heavy text.

After **each** of the three changes the nine hashes were identical
(`PIXELS IDENTICAL`). The 31 unit tests in `or_render`'s `motion` module pass,
including `a_parallel_sweep_produces_the_same_pixels_as_one_thread` and
`rasterising_the_same_frame_twice_produces_identical_pixels`.

## After

| quantity | before | after | |
|---|---|---|---|
| `rasterize` p50 (32 scenes, 805 frames) | 208.96 ms | **29.13 ms** | **7.2×** |
| — rectangles | 94.08 ms | 9.60 ms | 9.8× |
| — ellipses | 75.12 ms | 15.77 ms | 4.8× |
| — text | 0.49 ms | 0.49 ms | unchanged |
| `evaluate` p50 | 0.054 ms | 0.054 ms | unchanged |

Per scene, `rasterize` p50 after (ms): 01 31.4, 02 34.9, 03 31.1, 06 31.4, 11 35.8,
17 40.8, 18 48.6, 26 42.1, 32 42.0. The slowest scene is now within 2.2× of the
fastest instead of showing a 2.4× spread driven by how much full-bleed card area it
happened to have.

## End to end, through the path the product uses

A rasteriser microbenchmark is not the product. The materialiser also runs a worker
pool, an FFV1 encoder and a Matroska writer, and the wall time a person waits for
includes all of it. A second lane,
`measures_authored_scene_materialisation` in
`crates/or_app_bridge/src/api/motion.rs`, drives the real
`materialize_motion_scene` on a real authored scene at 1920×1080 and 30 fps, so the
pool, the encoder and the writer are all inside the number
(`OR_MOTION_MATERIALISE_SCENE=<path>`).

Measured on this host, host otherwise idle, same scene and encoder in both rows:

| | frames | seconds | ms/frame | fps | projected 10-min film |
|---|---|---|---|---|---|
| before (`06-b06-triangle`) | 566 | 28.903 | **51.07** | 19.6 | **919 s** (15.3 min) |
| after (`06-b06-triangle`) | 566 | 5.908 | **10.44** | 95.8 | **188 s** (3.1 min) |
| after (`11-b11-count83`) | 527 | 6.455 | 12.25 | 81.6 | 220 s (3.7 min) |

The eight-minute report sits between these two rows and is explained by them: the
beat videos are rendered concurrently (the workspace driver runs three workers), so
a per-scene wall time of ~29 s with three scenes in flight on ten cores lands at
the seven-to-eight-minute figure for 32 beats. The same 32 beats now cost roughly a
third of that.

**One methodological note, recorded because it cost a wrong number first:** this is
a 10-core laptop, and an overlapping measurement inflated the "after" row from
10.44 to 17.71 ms/frame. Every row above was taken with no other job running. A
concurrent figure is not a slower product, it is a busier host.

## The bug the ninth golden still could not have caught

The three changes above were verified against nine golden stills, all taken at
1920×1080 with shapes comfortably inside the canvas. Then the full workspace gate
failed on one lane: `a_materialized_scene_is_not_black`, a 64×64 scene holding one
full-bleed red rectangle.

```
thread '<unnamed>' panicked at crates/or_render/src/motion.rs:513:34:
attempt to multiply with overflow
```

The new scan formed the row's byte offset before asking whether the row exists:

```rust
let row_offset = (y as usize * canvas.width as usize) * 4;   // y can be negative
```

A shape that reaches past an edge makes the scan start at a negative `y`, and
`y as usize` turns `-1` into `18 446 744 073 709 551 615`; in a debug build that
multiplication is a checked overflow and panics. The value was never *used* for a
row outside the canvas — the branch that consumes it tested the bounds — but it was
*computed* unconditionally, and computing it was the defect.

Two things are worth keeping from this:

- **Release builds did not see it.** The debug-profile lane did, which is the whole
  argument for the ordinary gate being a debug build: the nine release-mode golden
  stills were identical and the release CLI rendered every one of them, because
  release `usize` multiplication wraps instead of panicking. A measurement lane in
  `--release` proves pixels, not safety.
- **The fix is to not form the value at all**, not to clamp it: `row_offset` is now
  `Option<usize>`, `Some` only for a row and a column range that are wholly inside
  the canvas, and the blend takes the fast path only when it is `Some`. The golden
  hashes stayed identical after the change.

This is the second time in this repository's records that a hot-loop optimisation
was caught by a small-canvas correctness lane rather than by its own benchmarks
(the first is in `docs/evidence/2026-11-16/adjustment-layers.md`, where a
release-vs-debug measurement reversed a shape decision). It is recorded here so the
next optimisation starts with a debug-profile run rather than after one.

## Four lanes that hold the new shape down

The optimisation bought 7.2× by making three assumptions, so each assumption got a
lane rather than a comment. They live in `crates/or_render/src/motion.rs`
(`motion::ink_extent_tests` and `motion::tests`):

| lane | the assumption it defends |
|---|---|
| `a_full_bleed_shape_inks_every_pixel_and_clips_none` | writing ink for a pixel the scan proved inside is the *same* answer `blend` gave: a 200×100 rectangle reports exactly `(0,0,200,100)`, 20 000 pixels, none clipped |
| `a_shape_that_overhangs_an_edge_counts_what_it_lost` | the out-of-canvas path still counts clipped ink and never forms a pixel offset from a negative row: 100×60 at `(-20,-10)` reports 4 000 inked and 2 000 clipped |
| `a_rotated_shape_paints_past_its_unrotated_band` | the narrowed scan is not a clip: a 400×6 bar at 45° spans more than 250 rows and has real pixels on its topmost row |
| `the_ordinary_path_and_the_ink_path_produce_the_same_pixels` | asking for ink cannot change a pixel: the same frame rendered both ways compares **bytes**, not a sample |

**The third lane was proven able to fail**, because a lane that has never gone red
is not evidence. Replacing the projection with the unrotated half-extents — the
classic "narrow to the box, clip the rotation" bug — turned it red with its own
measurement:

```
the rotated tips were cut: 196..205
```

Nine rows instead of 283. It also turned `a_rotated_rectangle_paints_where_the_rotation_puts_it`
red, an older lane that had been watching the same property from a different
angle; two independent lanes converging on one defect is the outcome to want.

## The gate that should have caught this, and did not

`scripts/bench_quality.py` has a row for exactly this work:
`motion-rasterize-frame`, "evaluate and rasterise a forty-node 1920×1080 MotionScene
frame, then encode it as a PNG". Its recorded baseline was **59.4 ms p50 / 60.1 ms
p95**, dated 2026-10-20, under a **250 ms** p95 ceiling.

Measured in a debug build on this host, on either side of this round:

| | p50 | p95 | against its own baseline |
|---|---|---|---|
| before (`ba34dc36`) | **204.40 ms** | 205.50 ms | **3.4× slower**, and PASSING |
| after | **52.56 ms** | 53.14 ms | 0.89× — back under it |

Both rows are the same lane, same binary recipe, measured back to back on this
host with nothing else running.

The row's comment explains the 250 ms: on the Windows host the same work measures
258–270 ms p50 because that chassis reports a 1400 MHz clock with no sustained
boost, so the ceiling is set by the slowest host rather than by the fastest. That is
a defensible choice for a *shared* ceiling and it is precisely why the row stopped
noticing a regression on this host: a ceiling sized for a 4.5× slower machine cannot
see a 3.4× regression on a fast one. The lane passed, day after day, while the code
it measures got 3.4× worse.

Two consequences are recorded rather than silently fixed:

- **The baseline is re-recorded, not loosened.** It now reads 2026-11-17 /
  52.6 ms, which is what the code does after this round. A baseline that is edited
  to accommodate a regression is a number that has stopped meaning anything.
- **The ceiling is left at 250 ms for now, and the reason is written at the row.**
  It has 4.7× headroom over today's number, which is a gate that cannot see a
  regression of the size this one had. Tightening it needs a measurement on Debian
  and Windows, and this round only ran the macOS host; a per-host budget invented
  from one host's number is how a gate starts failing on a machine nobody is
  watching. The tighter signal is now a row of its own,
  `motion-scene-profile`, which runs **in release mode** over authored scenes and
  reports `rasterize` p50 (27.6 ms on the in-tree scene, 29.1 ms averaged over the
  owner's 32) against a 60 ms p50 budget — a ceiling at 2.2× today's number
  rather than 4.7×, and measuring the product path instead of a synthetic
  forty-node frame.

The general lesson is in the row's own history: the regression entered with
`ce5de262` ("a scene audit can ask where the ink is"), a *feature* commit whose
description was about auditing, and whose five-word summary — "and what cannot be
drawn" — gives no hint that it doubled the cost of every ordinary render. A
perf-sensitive default that is threaded through a shared inner loop needs a red
lane at the time it is written, not a ceiling with four times the headroom.

## Why not the GPU

The mission asked this directly and the answer is a measurement, not a preference:

- The path spends **0.05 ms evaluating and 29 ms filling pixels**. The 29 ms is
  millions of independent coverage tests and alpha blends over a 2-megapixel
  canvas. That shape — uniform, branch-light, massively parallel, no data
  dependencies between pixels — is the shape a GPU is good at, and WGSL would very
  plausibly beat 29 ms.
- It would also be a second renderer for the same scene, and every scene feature
  added later would have to be implemented twice or would silently differ between
  the two. This path's job is to produce frames an export can be *proved* byte-
  identical against; the tree's golden-frame lanes depend on there being one
  deterministic implementation.
- The 7.2× available in the CPU path was sitting in a defect, not in the choice of
  processor. Spending the same effort on a GPU path first would have left that
  defect in place for every host with no usable adapter, and the mission's own
  rules require the CPU fallback to be "the same quality and behaviour" anyway.

So the CPU path is optimised and measured, the GPU path is **not** claimed, and the
matrix says so. A GPU rasteriser remains a real option; it is a project, not a
patch, and the number to beat is now 29 ms rather than 209 ms.

## What this round did not do

- No GPU/CPU execution-backend selection was added, because no GPU path exists to
  select between. This is recorded, not implemented.
- `evaluate` is 0.054 ms and was left alone. A faster evaluator would change 0.2 %
  of a frame.
- The 8-minute figure was not re-taken with the whole 32-beat workspace render,
  which needs the running app over IPC (`or motion materialize --attach`). The two
  end-to-end rows above bracket it, and the per-scene rows are the honest unit.
