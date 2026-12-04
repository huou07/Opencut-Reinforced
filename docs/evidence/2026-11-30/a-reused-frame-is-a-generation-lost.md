# A reused frame is a generation lost

Date: 2026-12-01
Host: Debian 13, Intel UHD 770.

## What I set out to build, and why it looked worth building

Rows 233/234 say frame-level reuse needs an encoder that can append into a partly-written stream,
and the previous page proved the shipped FFmpeg has no `concat` demuxer. But there is a second
reading that needs no muxer: **decode the old delivery's frames and re-encode them**, skipping the
render. Priced first: render 1.893 ms + encode 5.102 ms against decode 0.722 ms + encode 5.102 ms,
so it saves 1.171 ms per frame (16.7 %).

I built it. It worked. Then a lane compared the output to a straight render.

## What the lane found

The feature was wired the whole way: the reuse decision, the decoder opened on the render thread,
`Presentation` built from a decoded `VideoFrame`, the counter `REUSED_FRAMES` proving it ran. A
project exported twice — once plainly, once reusing the first delivery's frames — produced files
whose first frames differed by:

| comparison | differing bytes | worst delta |
|---|---|---|
| first pass, decoded back | 96 of 400 sampled | **1** |
| second pass, decoded back | — | **9** |

The first row is the codec doing its job: VP9 is LOSSY, so a decoded frame is not the frame the
renderer made, and a difference of 1 code value is what an encoder spends bits to avoid.

The second row is the finding. **A reused frame is decoded from a lossy stream and encoded
again** — a second generation. The export that reuses frames is not the export a straight render
would produce; it is that file, one generation further from the original. The difference is small
(9 code values at worst here) and it is **cumulative**: run it three times and the picture drifts
again each time.

## Why this is a refusal rather than a tolerance

An export is the product's output. "The same project exported twice gives the same file" is
something a person is entitled to assume, and the whole-file reuse path (`DeliveryRecord`,
`DeliveryTarget`, R25d) exists precisely because this project treats that as a promise: it reuses a
delivery only when the target agrees on **every** part.

Frame-level reuse through decode-and-re-encode breaks that promise by construction. Making it safe
would need the reused frames to come back bit-exact, which a lossy codec cannot promise — and the
only way to get them bit-exact is to keep the frames lossless in the first place, which is a
different cache (a PNG sequence, which the product already has and already reuses).

## What was kept

Nothing in the shipped code. The attempt is reverted from `crates/or_app_bridge/src/preview.rs`,
the workspace is green at 2293 passed / 0 failed, and this page is the record.

Two facts the attempt produced that outlive it:

1. **The price, measured**: decode 0.722 ms against render 1.893 ms, with the encode (5.102 ms)
   paid either way — so the ceiling on any encode-side frame reuse is 16.7 % of a frame.
2. **The quality cost, measured**: one extra lossy generation, worst delta 9 on this fixture, and
   cumulative.

## The lesson

I priced the work before doing it, which was right, and then **shipped the wiring before writing
the lane that compared the result to the thing it replaces**. The price said the feature was worth
16.7 %; nothing in the price said what it would cost in correctness, because I had asked "how long
does decode take" and not "is a decoded frame the frame". The lane asked the second question and
answered it in one run.
