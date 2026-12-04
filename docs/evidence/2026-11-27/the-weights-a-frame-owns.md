# The weights a frame owns

Occurred: 2026-11-27. Host: Debian, `x86_64`, 20 cores, Intel UHD 770 (Vulkan). All
timings are release builds of `crates/or_render`.

## The measurement that started it

A survey of every transition kind, taken to find out whether any of them was expensive
enough to matter. The floor was measured first — the same call at progress 0, which
copies the caller's picture and does nothing else — so each row below is a transition's
OWN cost at 1920×1080.

```
floor            4.29 ms
cross           -0.15
wipe            -2.77
diagonal        -1.60
iris            -2.10
barn            -2.77
radial          15.11      <- ...
push            -1.81
glitch           4.85
whip            64.86      <- ...
```

Two kinds stood out of nine. (Negative rows are measurement noise around a floor that
is itself host-dependent; they say "this transition is free", which is the answer for
the seven cheap ones.)

## What was in them

Both had the same shape, and it is the shape of the whole increment: **a value that is
a property of the frame was being recomputed for every pixel.**

`WhipPan` builds a smear by averaging eight samples of the picture behind each pixel,
weighted so the near samples dominate:

```rust
for sample in 0..8 {
    let offset = trail * (sample as f32 / 7.0);
    let source = basis + offset;
    if source < 0.0 || source >= width as f32 { continue; }
    let weight = (-(sample as f32) / 2.0).exp();   // <- constant for the whole frame
    ...
}
```

`offset` is `trail * (sample / 7)`: the trail is a fraction of the frame width and the
sample index is a constant, so all eight offsets are fixed once `width` and `progress`
are. `weight` does not even depend on those — it is `exp(-sample/2)` for eight values.
Both were computed inside the loop that walks 1920×1080 pixels: sixteen million `exp`
calls and sixteen million multiplies for one frame.

`WipeRadial` asked `atan2` for every pixel — two million of them — to compare the
answer with a threshold whose sine and cosine are the same for the whole frame.

## What shipped, and what did not

The whip pan's hoist shipped. The weights and offsets are built once per frame:

```rust
let mut weights = [0.0_f32; WHIP_SAMPLES];
let mut offsets = [0.0_f32; WHIP_SAMPLES];
for sample in 0..WHIP_SAMPLES {
    weights[sample] = whip_weight(sample);
    offsets[sample] = trail * (sample as f32 / (WHIP_SAMPLES - 1) as f32);
}
```

`whip_weight` is a named function so the contract lane can assert the exact sequence the
renderer multiplies by — eight values, strictly decreasing, the first above 0.99, the
last still positive, a finite sum above one — rather than a copy of the numbers.

**The radial wipe's replacement did NOT ship.** A sector test with precomputed
`sin`/`cos` is exact in principle and would have taken 19.23 ms to 1.29 ms, but the
shipped expression is `atan2` compared against a float threshold, and on a 2980万-pixel
sweep the two disagree at the boundary pixels: 1181 times over 513 progress values on a
321×181 frame, and 2738 times at 1920×1080. Those are pixels where the ray passes
exactly through a pixel centre, so `atan2` returns an angle a hair to one side of the
threshold. The rewrite would have changed, by a few pixels per frame, which pixels the
sweep reveals — a real difference in the picture produced by a change that existed to
make it faster. It was reverted rather than shipped with a tolerance, because "a blur
that is nearly the same" is not a category this renderer has.

That is the most useful thing this round produced: a 15 ms saving was available and the
honest answer was no. The radial wipe stays at 40.68 ms and is recorded here so the
next person does not redo the discovery.

## Numbers

Interleaved binaries, same host, nine runs each, medians:

| | before | after |
|---|---|---|
| whip pan 1920×1080 | **67.36 ms** | **37.19 ms** |

1.81×, with the frames identical to the last byte.

## The lanes, and why one of them is the one that counts

`a_hoisted_whip_pan_draws_the_frame_the_per_pixel_exp_drew` compares the shipped
renderer against `reference_whip_pan` — a written-out copy of the loop as it stood
before the hoist, with `exp` back inside the per-pixel sample loop — at 1 000, 5 000 and
9 000 basis points, on a 37×11 gradient whose trail reaches past both edges.

The reference is written out rather than shared on purpose. A lane that called the
renderer to verify the renderer would agree with any change to it.

**Proven red three ways**, each a falloff that looks plausible and renders a different
picture:

| mutant | result |
|---|---|
| `exp(-sample / 8.0)` — a slower falloff | `at 1000 basis points the hoisted whip pan drew a different frame` |
| `exp(-sample / 2.5)` — a stretched falloff | same |
| `1.0 - sample / 8.0` — linear, the obvious cheaper choice | same |

`a_whip_pans_weights_fall_off_and_sum_to_a_usable_divisor` pins the sequence itself, and
**all three of those mutants survive it**: each is still strictly decreasing, still
starts near one, still ends positive. A property that many wrong values share cannot
carry a claim about which value ships. The equality lane is the one that counts, and
the weaker lane is kept because it names the invariant a reader needs to understand the
divisor.

## What this does NOT establish

- **Not a general speed-up of transitions.** Seven of nine were already free within
  noise; the glitch's 4.85 ms is memory traffic and was not touched.
- **The whip pan is still 37.19 ms at 1080p**, which is not real-time for a full-frame
  layer. It is affordable in an export and in a preview at the sizes the preview
  actually draws; it is not affordable at 4K (142.15 ms after the hoist).
- **The radial wipe is unchanged and still costs its `atan2`.** The saving exists and is
  documented above; it is blocked on accepting a pixel-level difference the current
  contract does not allow.
- **Nothing was parallelised.** These loops are still serial per frame. The blur and the
  scopes are banded; transitions are not, and banding a mask pass that clears alpha is
  a different change (rows are disjoint, so it would work) that was not attempted here.
