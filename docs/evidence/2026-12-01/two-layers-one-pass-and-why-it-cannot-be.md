# Two layers, one pass, and why it cannot be

Date: 2026-12-01
Host: Debian 13, Intel UHD 770.

## What the matrix claimed, and what I tried

Row 234 ended with a sentence I wrote the same day: *merging two layers needs ONE pass that
composites them in order — both bind groups at once, a shader that knows the order — which is a
different design rather than a rearrangement.*

So I built that design. A `FUSED_BLEND_SHADER` with two source textures, two samplers, the backdrop,
and a `PairSettings` uniform holding both layers' `LayerSettings`. Its fragment stage calls
`composite(first, ...)` and then `composite(second, ...)` over the result — exactly the single-layer
arithmetic applied twice. The pipeline, the bind group layout, the union-scissor draw, and the loop
change that pairs two adjacent blended layers were all written.

It compiled. The shader did not.

## The blocker

```
error: no definition in scope for identifier: `settings`
   let pin_denominator = settings.pin_x.w * uv.x + settings.pin_y.w * uv.y + 1.0;
```

The **vertex** stage reads `settings`. It is how a layer gets its geometry: corner pin (a homography),
anchor, translation, scale, rotation — all applied per vertex to turn a unit quad into that layer's
place on the frame. The `uv` a layer is sampled at is not the fragment's position; it is the position
mapped back through that layer's own transform.

One pass has ONE vertex stage, and a vertex stage produces ONE quad. A fused fragment shader can
composite two layers, but it cannot PLACE two layers, because placement happens before the fragment
stage and there is only one of it.

The first fix I reached for — put `pair.first` in the vertex stage — places quad A correctly and
quad B at quad A's position, which is a different picture with no error to say so.

## What this means for the claim

The sentence in row 234 was wrong, and it was wrong in a way that only running it could show. Fusing
two blended layers into one pass is possible **only when they share a footprint**: both full-frame,
both identity transform, both the same crop and pin. That is a real case — two colour overlays across
the whole frame — and it is not the case the row was talking about, which was the general one.

A general merge therefore needs a different shape than "one shader with two sources":

- **bake the transform into the source**, so both layers arrive as textures already in frame space
  and the vertex stage has nothing per-layer to do. That moves the cost to wherever the transform is
  applied, and the measurement (a pass is ~3.9 ms, a copy ~3.0 ms) says the transform work would have
  to be cheaper than the 3.9 ms pass it saves;
- or **draw the second layer's geometry with a second pass anyway**, which is where this started.

## What was kept

Nothing in the shipped code: the attempt is reverted and the 12 blend lanes pass. The finding is the
result.

The matrix now says the general merge needs the transform baked into the source, and that the
obvious reading of "one pass, both bind groups" — the one I wrote down — cannot be built.

## The lesson

I wrote "both bind groups at once, a shader that knows the order" as though the only thing between
me and it was the bind layout. The bind layout was the easy part. What I had not looked at was the
**vertex** stage, because I had been thinking about compositing — a fragment-stage idea — while
placement lives a stage earlier.

The seven WGSL parse errors before this one were all text surgery on duplicated declarations; the
eighth was the design.
