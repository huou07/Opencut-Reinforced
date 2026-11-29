# Eleven transitions, not eight

Occurred: 2026-11-30

## The claim that was wrong

Row 213 said: "all eight kinds at 1920×1080 run 1.25–12.66 ms". Reading
`or_core::TransitionKind` shows **eleven** variants:

```rust
CrossDissolve, FadeThroughBlack, Wipe, FadeThroughWhite, WipeDiagonal,
IrisCircle, BarnDoor, WipeRadial, PushLeft, Glitch, WhipPan, LightLeak
```

The cost lane listed eight: it stopped at `PushLeft`. So the sentence about
"transitions" described eight of them, and the three it missed were not the cheap
ones — `WhipPan` is the second most expensive kind there is.

The habit this is: a hand-written list beside an enum is a second definition of the
enum, and it goes stale the moment a variant is added. Nothing failed, because
nothing compared the two.

## The measurement, all eleven

1920×1080, Debian host, median / min ms:

| kind | median | min |
|---|---|---|
| BarnDoor | 1.293 | 1.265 |
| Wipe | 1.326 | 1.289 |
| IrisCircle | 2.445 | 2.417 |
| Glitch | 2.455 | 2.177 |
| PushLeft | 2.536 | 2.355 |
| WipeDiagonal | 2.980 | 2.945 |
| CrossDissolve | 4.130 | 3.922 |
| WipeRadial | 5.533 | 3.786 |
| LightLeak | 7.091 | 6.728 |
| WhipPan | 9.964 | 8.712 |
| FadeThroughBlack | 12.570 | 12.467 |

`FadeThroughWhite` is measured through the same arm as `FadeThroughBlack` (they share
one `match` arm), so it is not listed twice.

## What the numbers decide

The round-trip floor on this host, from `clip_stack_cost`, is **4.914 ms** for one
upload plus one readback — before a single pixel of arithmetic.

So:

* **seven of the eleven are cheaper than the floor itself.** Moving them to the device
  cannot pay even if the arithmetic were free.
* four exceed it — fade 12.57, whip pan 9.96, light leak 7.09, radial wipe 5.53 — but
  a transition needs TWO textures (the outgoing and incoming pictures), and the blur
  family's wins needed one. The margin left after the floor is 0.6–7.7 ms, against
  effects already proven at 1.4×–3.1×.

That is why transitions stay on the host, and now it is an argument with a spread in
it rather than a sentence with a number.

## What this does NOT claim

* **No device transition was implemented and rejected on measurement.** The floor and
  the spread argue against it; they are not the same as having built one and timed it.
  Building it would cost a second texture binding in every transition shader, and the
  decision above is the reason not to.
* **`FadeThroughBlack` is the one worth revisiting** if a future pass ever has both
  pictures on the device already — it is the only kind whose own cost (12.57 ms)
  dwarfs the floor by enough to matter. That case does not exist today: a transition
  is applied to a decoded frame, which arrives as host pixels.
