# A row that was a decision, not a gap

Date: 2026-11-30
Host: Debian 13.

## What row 232 said

It ended with *"STILL MISSING, and this list is now short: TRANSITIONS … and a CLIP'S OWN effect
stack"*. Both were written as though the work had not been done.

It had. Both were **measured and declined**, and the measurements were already in the row:

| Item | Host | Device | Floor (one upload + one readback) | Verdict |
|---|---|---|---|---|
| All eleven transitions (1920×1080) | 1.29–12.57 ms | not built | 4.914 ms | seven of eleven cost **less than the floor itself**, so no arrangement pays; the four that exceed it do so by less than the blur family's margin while needing **two** textures instead of one |
| A clip's own effect stack (8 px gaussian, the device's best case) | 7.06–10.51 ms | 21.53–29.00 ms | 6.32–14.08 ms | the device **loses by 11.6–20.5 ms** across four runs |

The second one is the interesting one, because it is the case a reader would most expect to work: a
clip's stack is the commonest place effects are applied. It loses for a structural reason — a decoded
frame arrives as **host pixels**, not as a texture, so grading it on the device means uploading and
reading back a picture that the host already had in its hands. The compositor's own boundary does not
pay that tax, which is why the same effects are drawn on the device *there* and not here.

## The distinction this row needed

*A feature not built because nobody got to it* and *a feature measured and declined because it is
slower* are both "not present" and are **not the same claim**. A matrix that records only presence
would send the next person to build the slower thing.

So the row's tail no longer says "STILL MISSING". It says **"MEASURED AND DELIBERATELY NOT DONE —
the two remaining items are a decision rather than a gap, and each was measured before it was
declined"**, followed by the numbers above.

## What changed in the code

Nothing. This is a documentation correction, and that is the point: the row was wrong about what it
had done, not about what the product does. Recording a decision as a gap is how a decision gets
re-litigated by everybody who reads the row afterwards.

## What is NOT claimed

- No transition was ever implemented on the device. The argument against it is the floor and the
  spread, which is *"it would not pay"*, not *"I built it and timed it"*. The evidence page says so
  where the numbers are.
- The one case worth revisiting is `FadeThroughBlack` (12.57 ms) **if both** pictures ever arrive as
  textures already — for instance if a chain of transitions were planned together rather than one
  at a time. That is a different design, not an unfinished one.

Rust 2287 passed / 0 failed. Tally **104 EXISTING_GOOD / 3 PARTIAL / 1 BLOCKED** of 108.
