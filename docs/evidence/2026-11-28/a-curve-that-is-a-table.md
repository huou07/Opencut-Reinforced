# A curve is a table, and a hash is not a map

Date: 2026-11-28
Host: Debian, i5-13500T, Intel UHD 770 (Vulkan, Mesa 25.0.7)
Crate: `or_render`

## What was slow, and why it was not what it looked like

A survey of every frame-wide pass in `process_visual_rgba`, one binary, medians of
nine, 1920×1080 with the floor taken from the same entry point and no effects:

```
SERIAL none    median_ms=1.271
SERIAL glow    median_ms=38.628
SERIAL grain   median_ms=62.824
SERIAL vhs     median_ms=15.702
SERIAL sh      median_ms=52.240
SERIAL clarity median_ms=12.610
```

Two of those numbers are one order of magnitude past their neighbours, and both
have the same shape: a value that does not vary per pixel was computed per pixel.

**Shadows/highlights** runs a gamma (`powf`) and a soft-knee roll over each
channel code. A frame has 256 possible codes and asks the curve 6.2 million
times. The curve is also a pure function of the code, so the whole domain fits in
a table.

**Grain** hashes the cell a pixel sits in and used to remember the answer in a
`HashMap` keyed by `(row / step, column / step)`. At step 2 a 1080p frame has
about a million cells and 2.07 million lookups: a hash table where an arithmetic
expression belongs.

## The prototypes that decided it

Throwaway `/tmp` programs, one binary, medians of nine, byte-compared against the
original loop:

```
SH lift2000_rec2000  serial=52.958 tabled=1.137
SH lift10000_rec10000 serial=52.819 tabled=1.241
SH lift0_rec5000      serial=19.043 tabled=1.255
GRAIN step=1 map=152.677 inline=21.150
GRAIN step=2 map= 59.200 inline=21.119
GRAIN step=4 map= 42.684 inline=21.140
```

Each row asserts the two outputs are equal before it prints, so the table is the
curve and the inline hash is the map — not merely close to them. The step-1 row is
the one that makes the point about the map: with one cell per pixel the map holds
2.07 million entries and costs 152.68 ms, while the identical arithmetic costs
21.15.

## What shipped

`crates/or_render/src/lib.rs`:

- `fn shadow_highlight_table(lift: f32, recover: f32) -> [u8; 256]` — the curve,
  evaluated once per code value. `shadow_highlight_pixels` fills it and then walks
  the frame through it, banded across rows.
- `fn cell_grain(row: usize, column: usize) -> f32` — the cell's hash, evaluated
  where it is used. `grain_pixels` walks row bands, each band told its own first
  row, and computes the grain for each cell of its own lines.
- `fn band_override(bands: usize) -> usize` — a lane's way to force one band, so a
  lane can drive the SHIPPED pass at two band counts. Zero except under `cfg(test)`.

Measured through the same binary afterwards:

```
SERIAL grain median_ms=4.800
SERIAL sh    median_ms=1.420
```

Grain 62.82 → 4.80 ms (13.1×), shadows/highlights 52.24 → 1.42 ms (36.8×).

## The lanes, and the two that lied first

Five lanes, and the story of the first two is the useful part.

1. **`the_shadow_highlight_table_is_the_curve_it_replaced`** — the table against a
   written-out copy of the curve, at eight settings, over all 256 codes. Red when
   the table's knee moves to 0.61: `lift 0 recover 2000 code 156 / left: 156
   right: 155`.
2. **`the_shadow_highlight_pass_reads_the_table_at_the_code_it_was_given`** — the
   pass is given a frame holding every code value and must return `table[code]` at
   its own index. This lane exists because of what the first attempts missed; see
   below.
3. **`a_banded_shadow_highlight_pass_is_the_serial_pass`** — the shipped function at
   1, 2, 3, 5 and 8 bands plus the real band count.
4. **`a_grain_cell_is_the_hash_it_has_always_been`** — seven bit patterns captured
   from the shipped mixer, plus a decorrelation check and idempotence.
5. **`a_banded_grain_writes_the_frame_the_serial_walk_wrote`** — the shipped grain at
   the same band counts.

### The first lie: a lane that reimplemented the walk

The first version of lane 3 built its own banded loop and compared that against a
serial loop. Mutating the SHIPPED read to `table[(code + 1) % 256]` left it
**green**, because the lane never called the shipped pass. This is the third time
in this project a lane has proved a copy rather than the code: the motion-drop
lane, the ring-buffer lane, and now this. The fix is always the same — make the
lane call the code — and here it needed `band_override`, because a lane otherwise
has no way to ask the shipped pass for a serial answer.

### The second lie: a lane that compared the pass with itself

With the override in place, lane 3 called the shipped pass at 1 band and at many.
Mutating the shipped read to the wrong table index left it **green** again — both
calls run the same read, so they agree about a wrong answer. A lane can only catch
a defect that makes two things DISAGREE, and this defect makes nothing disagree
with itself.

That is what lane 2 is for: an oracle over the input domain. It gives the pass all
256 codes and asks for each code's own entry, which is a claim about the
arithmetic rather than about the split. It goes red immediately on the same mutant:
`code 0 channel 0 must read its own table entry`.

The same reasoning applies to the grain: lane 4 pins the mixer to captured values
rather than recomputing it from the constants, because a lane that recomputed it
would agree with whatever the constants became. Red on `0x9E37_79B9` →
`0x9E37_79B1`: `the grain at (3, 0) is the value every delivery was made with`.

## Mutants

| mutant | lane | result |
|---|---|---|
| table knee 0.6 → 0.61 | `the_shadow_highlight_table_is_the_curve_it_replaced` | RED, `code 156 / left: 156 right: 155` |
| shipped read at `(code + 1) % 256` | `the_shadow_highlight_pass_reads_the_table_at_the_code_it_was_given` | RED, `code 0 channel 0 must read its own table entry` |
| shipped read at `(code + 1) % 256` | `a_banded_shadow_highlight_pass_is_the_serial_pass` | **SURVIVED** — both calls run the same read |
| grain band's first row forced to 0 | `a_banded_grain_writes_the_frame_the_serial_walk_wrote` | RED, `2 bands must draw the same frame` |
| mixer constant `0x9E37_79B9` → `…B1` | `a_grain_cell_is_the_hash_it_has_always_been` | RED, `the grain at (3, 0) is the value every delivery was made with` |

## What this does NOT establish

- Not a GPU path: every effect is still a CPU RGBA rewrite, and the round's cost
  is now dominated by the ones that genuinely read many pixels — a glow's two box
  passes (38.63 ms) and the VHS displacement (15.70 ms) are untouched here.
- A curve can only be a table because its input is a byte. A per-channel float
  curve, or a LUT at higher than 8-bit precision, would not fit this shape.
- The grain hash is pinned by seven values, not by an exhaustive proof that the
  mixer has no collisions that matter; a collision between two cells in one frame
  would be invisible to these lanes and visible in a picture only as a repeated
  grain.
- The band counts were measured on this host's 20 cores. `MAX_TRANSITION_WORKERS`
  and the blur's cap are the two constants that were measured elsewhere; these
  passes reuse the blur's, and nobody has measured whether a different pass wants
  a different number.
