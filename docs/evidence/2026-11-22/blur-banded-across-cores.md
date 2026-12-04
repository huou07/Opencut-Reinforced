# The blur used one core, and the acceptance run was reading a tree that no longer existed

Two findings share this page because the second is how the first was tested: a frame-wide
effect cost whatever one thread could do, and the acceptance script that would catch a
coordinate mistake was measuring a binary built before the mistake was fixed.

## Part one: a 4.0 ms pass and an 8-thread budget

`docs/evidence/2026-11-22/blur-passes-fused.md` ended with a 9.6 ms gaussian blur and a
16 px clarity at 14.0 ms, both entirely on one thread. The rest of the renderer already
bands its work — `crates/or_render/src/motion.rs` rasters with
`cores.saturating_sub(1).clamp(1, MAX_RASTER_WORKERS)` — so a banded blur is finishing a
job the codebase had already started, not introducing concurrency to it.

| stack | one band | banded |
|---|---|---|
| no effects | 0.210 | 0.209 |
| gaussian blur, 8 000 milli radius | 9.986 | **3.999** |
| gaussian blur, 20 000 milli radius | 9.977 | **3.935** |
| clarity, 8 000 milli radius | 14.623 | **5.273** |
| clarity, 20 000 milli radius | 15.120 | **5.296** |
| allocate and zero one 8.3 MB buffer | 0.037 | 0.041 |

−60 % on the gaussian, −64 % on clarity, measured at 1920x1080 in release mode over twenty
runs on the M5. Against the pre-fusion figures (12.87 and 18.04) the two changes together
are −69 % and −71 %.

A second host keeps the win and shrinks it, which is the expected shape: an i5-13500T on
Debian 13 has a slower core and a slower memory path, so the same frame costs more either
way. Measured with the band count forced to 1 (a one-line mutant of `blur_band_count`,
reverted) against the shipped build:

| stack | one band | banded | |
|---|---|---|---|
| no effects | 0.467 | 0.467 | 0 |
| gaussian blur, 8 000 | 23.749 | 12.020 | −49 % |
| gaussian blur, 20 000 | 23.851 | 11.520 | −52 % |
| clarity, 8 000 | 41.105 | 18.696 | −55 % |
| clarity, 20 000 | 53.625 | 18.190 | −66 % |

So the arrangement is not an M5-specific trick: it is a smaller win on a host whose cores
are worth less, and still a win of half.

### Why 8, not `cores - 1`

`blur_band_count` clamps to `MAX_BLUR_WORKERS = 8` rather than to the core count, and
returns 1 below `MIN_BANDED_PIXELS = 262_144`. Both numbers are statements about a frame
rather than about a machine: a 320x180 thumbnail is faster inline than handed to threads
(the handoff is the whole budget), and the export path already runs one raster worker per
core, so an unbounded fan-out here would oversubscribe the host that is also encoding.
Ten cores on the M5 means eight workers with two left for the encoder.

`band_widths` gives the extra column to the first `remainder` bands, so the last band is
never a one-column remainder that costs a thread to almost nothing.

### The vertical pass cannot take row slices

A horizontal pass writes contiguous runs, so `destination.chunks_mut(rows_per_band * stride)`
is all the splitting it needs. A column pass writes scattered bytes, and its bands overlap
on every row, so each row is cut with `split_at_mut` at the same boundaries and a band
collects one slice per row. Thread panics map to `RenderError::AllocationFailed` — a
banded pass that panicked on a worker must not look like a pass that ran.

The first attempt failed to compile with
`error[E0499]: cannot borrow *destination as mutable more than once at a time`, because it
reached for `&mut destination[row * stride..]` inside a loop; iterating
`destination.chunks_mut(stride)` is the same code with one borrow.

### Proven red

| mutant | result |
|---|---|
| the column band ignores its own column origin (`let first_column = 0;`) | `radius 1 with 2 column bands disagreed with one band` |
| the row band starts one row late (`index * rows_per_band + usize::from(index > 0)`) | red on radius 1 with 2 bands |
| `rows_per_band = height.div_ceil(bands + 1)` | **not caught** — see below |

The third row is worth keeping: the row lane is sensitive to a band's ORIGIN, not to a
uniform change in band size, because a smaller `rows_per_band` still covers every row
exactly once (the last band is simply short). A defect that drops or duplicates a row is
caught; a defect that moves the boundary without dropping anything is not, and is also not
a defect.

## Part two: the acceptance run that passed against last week's binary

`scripts/acceptance_compositing.sh` claims "picture-in-picture at 35 % in the upper right",
placed its clip at `--x 300 --y 250`, and sampled the point `(1248, 300)` describing it as
"250/1000 of half the canvas up". Three separate things were wrong and each hid the next.

1. **The binary was stale.** `benchmark_binary()` picked the newest
   `target/release/deps/or_app_bridge-*` and asked nothing about its age. That binary was
   from before schema 13 landed, so the first symptom was
   `project document is invalid: project schema version 13 is not supported` — and once
   that was rebuilt away, the run still had no way to notice it was measuring an older
   tree than the one on disk.
2. **`y` is positive DOWN.** `crates/or_render/src/lib.rs` negates it into clip space
   (`-(transform.y_milli_canvas as f32) / 500.0`), `clip_layout_presets.dart` says
   `cornerTopRight: yMilliCanvas: -250`, and `docs/specs/features/effects-audio/spec.md`
   states it in words. So `--y 250` is BELOW centre: the layer landed at the bottom of the
   frame while the script's comment claimed the top.
3. **`x` is a fraction of HALF the canvas, not of the width.** The shader divides by 500,
   so `--x 300` is 576 px right of centre, not the 288 the sample's own comment claimed.
   Even with the sign fixed, `(1248, 300)` was on the layer's EDGE, where an MP4 and a
   Matroska round a boundary differently: `mp4 (176, 128, 174) vs mkv (204, 121, 192)`.

A probe settled the convention rather than the comments: one 640x360 clip on a 1920x1080
canvas, exported through `session serve` + `export start`, then the non-background bounding
box read back — `--y 250` → y 620–1000, `--y -250` → y 80–460, `--x 300` →
x 1200–1870. The layer's centre at `(300, -250)` is `(1536, 270)`.

Both scripts now say so, and the sample is `(1536, 270)`, well inside the layer:
`mp4 (25, 75, 48)` against `mkv (26, 76, 48)`, both outside samples `(25, 38, 144)` /
`(26, 38, 144)`. Restoring `--y 250` fails the run with
`the picture-in-picture layer is not visible (both read (25, 38, 144))`, so the sign is
checked rather than documented.

### The freshness guard, in three scripts

The stale binary was not one script's mistake. All three builders of a release measurement
picked the newest `or_app_bridge-*` by mtime and asked no further question:
`scripts/acceptance_compositing.py`, `scripts/acceptance_adjustment.py`, and
`scripts/bench_quality.py`. Each now compares the binary's mtime against the newest `*.rs`
under `crates/` and refuses to measure when the binary is older:

```
the release or_app_bridge test binary is 0.4 min older than the newest source, so it
would measure a tree that no longer exists. Rebuild it:
cargo build --release -p or_app_bridge --tests
```

That message fired on the first run after an edit, which is the point. A benchmark is
exactly where a stale number reads as a real one, and cargo will not rebuild a `--tests`
binary nobody asked for.

## What this is not

- No GPU path, no SIMD, no `f32`. The matrix's `GPU effect path` row stays **MISSING**; a
  3.9 ms gaussian is still the largest line in a realistic stack, and the claim that a
  second backend is what it needs is narrower, not withdrawn.
- No work on the premultiply pair. It is 1.2 ms of the remaining 3.9.
- Not a universal multiple. A two-host check (M5 and an i5-13500T) shows −60 %/−64 % and
  −49 %/−55 %, and `blur_band_count` already refuses to fan out on a small frame at all. A
  host with two cores would gain little, and the cap does not try to make it gain.
- The freshness guard is a heuristic: it compares mtimes, so a binary rebuilt from an
  unchanged tree passes, and a source touched without a rebuild refuses. Both are the
  direction that matters.
- The `--keep` artefacts are not usable for the pixel comparison: the animation export in
  the same run writes `export-<profile>` too, so a kept `export-mkv.mkv` is the animation,
  not the composite.

## Lanes

| lane | what it holds |
|---|---|
| `crates/or_render/src/lib.rs::tests::a_banded_blur_pass_is_the_same_picture_as_a_single_band` | 257x61, radii 1/3/8, band counts 2..=8, byte-identical to one band on both passes |
| `crates/or_render/src/lib.rs::tests::a_small_frame_blurs_on_one_band` | a 320x180 frame stays on one band; 1920x1080 fans out to the cap |
| `crates/or_render/tests/blur_cost.rs::where_a_blur_spends_its_time` | the measurement above, `#[ignore]`d, release only |
| `scripts/acceptance_compositing.py` | samples `(1536, 270)` and refuses a stale release binary |
| `scripts/acceptance_adjustment.py`, `scripts/bench_quality.py` | the same freshness rule before any release measurement |
