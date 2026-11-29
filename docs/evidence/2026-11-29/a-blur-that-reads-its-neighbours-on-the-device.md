# A blur that reads its neighbours on the device

Date: 2026-11-29
Matrix row: 182, GPU effect path

## Why this was the hard half

ADR 0021 shipped the pointwise grade on the device and said why the neighbourhood
effects stayed behind: they read pixels around the one they write, and a picture is a
texture only while it is being composited. A standalone "upload, blur, read back" helper
measured worse than doing it on the CPU — 13.95 ms of round trip against a 4.00 ms blur —
so moving the arithmetic alone would have been a slower product that merely looked
modern.

What changed the answer was not a better shader. It was noticing that the blur's
arithmetic is entirely INTEGER: `box_blur_axis` accumulates premultiplied bytes in `u32`
and divides by the clamped window width, rounding half away from zero. Integer addition
is associative, so gathering the window directly produces the SAME sum a running sum
produces — which makes a device implementation byte-identical by construction rather than
by luck. That is the same argument ADR 0021 made for pointwise, and it applies here
because the developer who wrote the blur seven months ago chose integers.

## What shipped

- `BLUR_SHADER` in `crates/or_render/src/lib.rs`: two legs, horizontal and vertical.
  The horizontal leg premultiplies as it gathers, because the average has to be over
  premultiplied colour or a transparent neighbour drags an opaque one towards black. The
  vertical leg is the last one, so it divides the premultiplied average back out at the
  end — exactly where `un_premultiply_in_place` does, and the same reason it is not a
  third pass.
- `RenderDevice::blur_texture` (one leg, folded into a caller's encoder) and
  `blur_target` / `render_blurred_rgba` (both legs, submitted).
- `RenderDevice::adjustment_is_blur` — a boundary qualifies when its whole effect is ONE
  live gaussian blur over an otherwise neutral grade, with no mask and full opacity.
- `composite_segmented_graded` accepts such a boundary and draws it on the device;
  anything else still refuses the WHOLE stack.
- `RenderDevice::blurred_adjustments()`, a thread-local count.

## The trap this lane had to avoid

A lane that compares the device picture against the CPU picture passes whether or not the
compositor ever asks the device. Both branches produce the same bytes; that is the whole
point of the design. So the compositor lane asserts the COUNT as well as the bytes, and it
was proven red by disabling the device route for every boundary:

```
the blur boundary was drawn on the host; a lane that only compared bytes would pass either way
```

A byte comparison would have stayed green. This is the third time in this project that an
optimisation needed a "did it actually run" assertion beside an "is it correct" one, and
it is now the default shape for a device lane.

## What the lanes prove

| Claim | Lane |
|---|---|
| a partial-alpha frame at radius 8 is byte-identical either side | `gpu_blur_identity::a_blurred_partial_alpha_frame_is_the_same_picture_on_both_paths` |
| a radius wider than half the frame (every window clamped) is byte-identical | `...::a_radius_wider_than_half_the_frame_is_the_same_picture_on_both_paths` |
| a one-pixel radius is byte-identical | `...::a_one_pixel_blur_is_the_same_picture_on_both_paths` |
| a neutral radius changes nothing on either path | `...::a_neutral_radius_changes_nothing_on_either_path` |
| a blur boundary in a real stack draws the same composite AND the device drew it | `gpu_blur_compositor::a_blur_boundary_draws_the_same_composite_and_the_device_draws_it` |
| a masked boundary takes the host route and is still correct | `...::a_masked_blur_boundary_takes_the_host_route_and_is_still_correct` |
| the boundary is cheaper on the device | `blur_cost::a_blur_boundary_is_cheaper_on_the_device_than_on_the_host` |

## Measured

```
OR_BLUR_BOUNDARY 1920x1080 device=25.544ms host=61.729ms device_passes=23 delta=36.185ms
```

**2.42x for one blur boundary at 1080p**, and the two pictures are byte-identical. The
host number is the masked case, which is the only way to force the host route now that a
plain blur boundary takes the device — so the comparison is a real blur boundary against a
real host composite, not a blur against itself.

The fixture is a structured 1920×1080 frame with hard steps, so nothing is
short-circuited, and both cases composite the same layer underneath.

## Proven red

- Rounding changed from `(sum + count / 2) / count` to `sum / count`:
  9 424 / 17 366 / 21 274 differing bytes, worst 23. This is the mutant that proves the
  half-away-from-zero agreement is tested and not assumed.
- Premultiply dropped from the horizontal leg: 17 751 differing bytes, worst 255 — a
  transparent neighbour dragging an opaque one, which is the exact defect the CPU comment
  records having fixed.
- Device route disabled for every boundary: the compositor lane's count assertion failed.
- WGSL `pass` is a reserved keyword; the shader refused to compile. Recorded because it
  cost a run and the error names the line.

## What this does NOT claim

- **One blur per boundary.** A stack of blur + contrast, or two blurs in a row, still
  takes the host route. Folding the pointwise pass around the blur needs two more targets
  and a second ping-pong; it is the next slice, not this one.
- **Clarity is still CPU.** Clarity is a blur plus a local-contrast pass whose constants
  are `f32`; moving it needs a defined f32-to-f32 rounding agreement, which is a different
  argument from "integers are associative".
- **Glow, VHS, grain, transitions and every other neighbourhood effect are still CPU.**
  They each need their own identity argument, and none of them is integer arithmetic.
- **No GPU path for a blur that is not an adjustment boundary.** A clip's own effect stack
  still runs through `process_visual_rgba` on the host, because a decoded frame arrives as
  host pixels and the upload is the cost that made this lose in the first place.

## The second slice: the runs around the blur, in order

A boundary whose whole effect is one blur is the narrow shape. A real grade is a lift,
a blur and a contrast, and the device could draw that too — because each pass
reproduces its host counterpart: a per-pixel run cannot see a neighbour, and the blur's
arithmetic is integer.

What that slice is really about is ORDER. The CPU applies a stack in order, so a blur
computed from the ungraded picture is a different effect from an ungraded blur that is
then graded. The first draft of `draw_boundary_plan` did exactly that — it blurred
`source` and then applied the before-run — and the lane caught it:

```
a brightness-blur-contrast boundary changed 1349 bytes, worst by 26
```

After fixing the order the boundary is 29.23 ms on the device against 69.62 ms on the
host at 1920×1080, **2.38x**, still byte-identical. Proven red again by swapping the two
runs in the code: 16 434 differing bytes.

Two shapes are deliberately NOT plans:

- **two blurs in one boundary** — it would need a third texture in the rotation, and no
  identity argument in this file covers it. The lane asserts the count is zero, so the
  refusal is tested rather than assumed.
- **a neutral blur radius between two runs** — the runs are folded into ONE pass,
  because drawing an empty blur between them would cost two targets for nothing. That is
  what `BoundaryPlan { before: Some(folded), radius: 0, after: None }` means.

`BoundaryPlan::passes()` exists so a lane can assert the count: it is the same reason
`blurred_adjustments()` exists, one level up.

## The third slice: clarity, and the honest margin

Clarity is a blur plus a per-pixel LUMINANCE difference against that blur. The blur half
was already proved; the question was whether the `f32` half could be byte-identical, and
the answer is yes, for three structural reasons:

1. The average arrives still PREMULTIPLIED. The blur's vertical leg is told to keep it
   that way (`flags & 2`), and the contrast fragment's first act is the same integer
   un-premultiply the host's `clarity_band` performs. A separate un-premultiply pass over
   the frame would be the traversal this project removed from the host months ago.
2. The rounding is `floor(x + 0.5)` followed by a `0..=255` clamp. In that range, "half
   up" and Rust's "half away from zero" coincide — they differ only in `(-0.5, 0)`, which
   clamps to zero either way.
3. Every constant is passed in. The strength is a uniform, never recomputed.

The one thing that is NOT structural is the luminance sum `0.2126r + 0.7152g + 0.0722b`:
a backend may contract it into fused multiply-adds, which changes the last bit. It is
measured rather than assumed, over an 83×57 frame with flat regions and real partial
alpha, at three strengths and three radii — and the identity lanes run on all three hosts
for that reason.

Measured at 1920×1080: 37.33 ms on the device against 51.66 ms on the host, **1.38×**.

### The margin worth recording

Three mutants, and the third is thin:

| Sabotage | Differing bytes | Worst |
|---|---|---|
| the un-premultiply of the average dropped | 13 485 / 13 437 / 13 560 | 60 |
| one luminance weight moved by 0.0001 | 15 / 25 / 3 | 1 |
| the rounding changed to WGSL's `round` | **2** | 1 |

Two bytes is a real failure and the lane catches it, but it is not a commanding margin:
half-to-even and half-away only differ at an exact `.5`, which `floor(x + 0.5)` reaches
rarely and a random fixture reaches almost never. It is recorded as thin rather than
presented as strong. The first row is the mutant that actually defends the design.

A fourth mutant was the decisive one for the compositor: drawing clarity as a plain blur —
dropping the contrast pass entirely — changed 7 809 bytes, worst 228. That is the mutant
that proves the third texture is the effect, not a decoration.

## A stale fixture this slice exposed

Three lanes in `gpu_grade_identity` used a `GaussianBlur` as their example of an effect
"the device cannot draw". Once a blur became a boundary plan, the premise was false — and
the lanes did not go red, they went *wrong*: `an_export_of_an_undrawable_grade_still_takes_the_host_route`
failed on its byte comparison, because the effect it called undrawable was now drawn.

That is a distinct failure mode from a lane catching a defect. A fixture whose premise
expires keeps passing until the day it does not, and then it accuses correct code. All
three were moved to `Glow`, which genuinely has no plan: it needs a threshold against the
frame's own midtone before its blur, and no plan here covers that.

## The fourth slice: glow, and a pre-existing defect it exposed

Glow is four passes — isolate the bright part against a threshold, two blur legs, add it
back at strength. Measured at 1920×1080: 31.28 ms device against 58.03 ms host, **1.86×**,
byte-identical across four identity lanes including one that proves a glow over a frame
entirely below the threshold adds nothing.

The interesting part is not the glow. It is that the lane
`a_glow_between_two_pointwise_runs_draws_the_hosts_picture` failed at **208 bytes, worst
1** — and chasing that found a defect that had been shipping since ADR 0021, hidden by a
route that never took the device.

### The defect

`Contrast` on the device was written `(c - 128.0) * gain + 128.0`. A driver is free to
contract that into a fused multiply-add, and this one does. The host computed the same
expression as two roundings. Usually identical; at an exact `.5` they are not:

```
v=13   plain=1.500000000  round=2  |  fused=1.499997258  floor+0.5=1
v=23   plain=12.500000000 round=13 |  fused=12.499997139 floor+0.5=12
v=33   plain=23.500000000 round=24 |  fused=23.499998093 floor+0.5=23
```

One code value, on every pixel whose contrast output lands on a half. The existing
identity lane for the nine pointwise kinds passed because its fixture happened not to hit
one at that gain — a cold reminder that "verified over the whole code-value domain" was
true of the ONE gain the lane used.

### The fix, and why it is the right shape

Not "forbid contraction" (no portable switch exists), and not "loosen the lane to a
tolerance" (the project's standard is byte identity). Instead both sides now name the
fused operation explicitly: the shader calls `fma(a, b, c)` and the host calls
`f32::mul_add`. IEEE-754 requires `fma` and `mul_add` to be correctly rounded, so both
sides perform the SAME exact operation — equal by construction rather than by hoping two
different expressions round alike.

This is the third time this project has moved an expression's evaluation from the
compiler's discretion onto the caller's: `2^stops` and the hue weights are derived in
Rust and passed in, and now the contrast curve is specified as fused on both sides.

## The four slices together

| Effect | Passes | Device | Host | Ratio |
|---|---|---|---|---|
| blur | 2 | 25.54 ms | 61.73 ms | 2.42× |
| blur stack (brightness, blur, contrast) | 4 | 29.23 ms | 69.62 ms | 2.38× |
| clarity | 3 | 37.33 ms | 51.66 ms | 1.38× |
| glow | 4 | 31.28 ms | 58.03 ms | 1.86× |

All four are byte-identical, all four assert a device-pass count beside the bytes, and all
four have at least one proven-red mutant that changes the picture.

## The fifth slice: grain, and a decision that is defensive rather than proven

Grain is not really a neighbourhood effect — it is one hash per cell and one addition per
channel — but it is the largest single win of the family: **18.35 ms device against
56.89 ms host, 3.10×** at 1920×1080. The host version pays a hash per pixel across a
banded walk, and the device evaluates the same hash in a fragment.

Its arithmetic is almost entirely integer: `cell_grain` is wrapping multiplications and
XOR shifts of `(row, column)`, every one of which is exact on a device. The identity lanes
confirm it over four fixtures, including full strength on one-pixel cells where the
addition most often lands on a half.

**One mutant stayed green, and that is recorded rather than smoothed over.** Replacing the
shader's `fma(sample, strength, pixel)` with `sample * strength + pixel` produced zero
differing bytes on this host, for all four fixtures. The explicit fused operation is
therefore DEFENSIVE for grain, not proven necessary — unlike the contrast curve, where the
same class of sabotage is a real 208-byte failure. The difference is that grain's addend
(two values in `0..255`) is small enough that a fusion error does not survive the rounding
here, whereas the contrast curve evaluates a value that can land exactly on `.5`.

That distinction matters for how the two are described: the contrast `fma` is a fix with a
failing lane behind it, and the grain `fma` is a precaution with a passing lane behind it.
The other grain mutant — changing one hash constant by one — is decisive: 17 493 bytes,
worst 127.

## The family now

| Effect | Passes | Device | Host | Ratio | Proven-red mutant |
|---|---|---|---|---|---|
| blur | 2 | 25.54 ms | 61.73 ms | 2.42× | rounding → truncation (21 274 bytes) |
| blur stack | 4 | 29.23 ms | 69.62 ms | 2.38× | runs applied out of order (16 434 bytes) |
| clarity | 3 | 37.33 ms | 51.66 ms | 1.38× | un-premultiply dropped (13 560 bytes) |
| glow | 4 | 31.28 ms | 58.03 ms | 1.86× | the contrast `fma` (208 bytes, and a real shipped defect) |
| grain | 1 | 18.35 ms | 56.89 ms | 3.10× | one hash constant changed (17 538 bytes) |
| sharpen | 4 | 28.34 ms | 83.60 ms | 2.95× | the mask's addend changed (13 324 bytes) |
| VHS | 1 | 16.49 ms | 41.38 ms | 2.51× | row parity inverted (10 093 bytes) |

Every one asserts a device-pass count beside the bytes, because a lane that only compares
pictures passes while every frame takes the host route.

## The sixth slice: sharpen, and the three things reading found that guessing did not

Sharpen is the largest host cost of the family (83.60 ms) and the device draws it in
28.34 ms — 2.95×. It is also the slice where guessing cost the most.

**Two speculative fixes, then I stopped.** The first two attempts both failed with 13 384
and 11 828 differing bytes, worst 113 and 94. At that point the rule is to stop and read
instead of trying a third variant, and reading found three things a guess could not:

1. **The addend.** An unsharp mask is `sharp + gain * (sharp - soft)`. I had written
   `soft + gain * (sharp - soft)`, which is a sharpened BLUR — a different picture.
2. **The blur's two flags.** The host premultiplies a copy and then blurs it, so the blur
   must be told the input is already premultiplied (`already_premultiplied`; otherwise
   alpha is squared and a soft edge darkens). And the host's sharpen never
   un-premultiplies between the blur and the mask, unlike clarity whose band divides it
   out — so the blur must also KEEP its average premultiplied.
3. **The closing un-premultiply.** The host's last statement is
   `un_premultiply_banded(&mut output, …)`. The device had no equivalent, so it returned a
   premultiplied picture where the host returns a straight-alpha one. It is now a third
   entry point in the same shader rather than a fourth shader.

**The compositor fixture cannot see (3), and the lane says so.** Dropping the closing
un-premultiply from the compositor path stayed GREEN. The compositor lane compares a
COMPOSITE against a plain GRADE, and those two agree only when every layer is opaque — so
its fixture is opaque, and on an opaque frame a premultiply pair is the identity. I tried a
partial-alpha fixture and all eleven compositor lanes failed for the unrelated reason, which
is itself the proof: that lane is structurally blind to this half, and the identity lanes
against `process_visual_rgba` are what prove it. Both facts are recorded on the fixture.

What that leaves, honestly: the compositor lane proves the PLAN draws sharpen on the device
and produces the same composite; the identity lanes prove the arithmetic matches the host
including its premultiply pair. Neither alone would be enough, and the split is stated
rather than papered over.

## The seventh slice: VHS, where the fixture had to be aimed

VHS is the first effect of the family that is not a blur at all: a horizontal chroma
displacement, clamped at the edges, plus per-row darkening that alternates by row parity.
Every address is an integer, so identity is exact and there is no rounding to argue about
— 16.49 ms device against 41.38 ms host, 2.51×.

Two fixture mistakes, both caught by the lanes rather than by reading:

- The first "wide shift" lane asked for `chroma_shift_milli: 120_000`, and the CPU refused
  it with `InvalidVideoSettings` before either path drew anything. The schema bounds the
  field at 100 000, so the widest LEGAL shift is what the lane may ask for. A lane whose
  fixture the product would refuse proves nothing about the product.
- The picture needed structure in rows AND columns. A fixture with flat rows cannot see a
  parity inversion, and one with flat columns cannot see a displacement in the wrong
  direction — the two mutants this slice has.

The shader receives both row factors from the host rather than deriving one, for the same
reason the contrast curve receives its gain: a second derivation of the same number is a
second place for it to drift.

## The eighth slice: transitions measured, and one hoist that was worth 2.4 per cent

Transitions were the last CPU half of row 191, so the first question was what they
actually cost. Measured at 1920×1080 on this host, median over twenty runs:

| Transition | ms |
|---|---|
| BarnDoor | 1.25 |
| Wipe | 1.29 |
| PushLeft | 2.11 |
| IrisCircle | 2.37 |
| WipeDiagonal | 2.92 |
| CrossDissolve | 4.04 |
| WipeRadial | 5.57 |
| FadeThroughBlack | 12.66 |

FadeThroughBlack is an order of magnitude above the rest for arithmetic that is one
multiply and one add per channel, which is why it was worth looking at. Two things were
tried and both are recorded because only one of them helped:

- **Hoisting `target * (1 - progress)` out of the pixel loop** — it is one number per frame
  and was being evaluated three times per pixel. 12.643 → 12.341 ms, a 2.4 % saving.
  Real, small, kept.
- **Writing the multiply-and-add as `mul_add`** — this made it 21.78 ms, 76 % SLOWER. The
  fused operation disables the auto-vectorisation of that loop, and on this loop the
  vector unit is worth far more than the rounding. Reverted, and the reason is written
  into the code so nobody "fixes" it back.

That is the inverse of the contrast-curve decision, and the two belong side by side: there,
naming the fused operation was the only way two implementations could agree; here, there is
only one implementation and nothing to agree with, so the vector unit wins. A fused rounding
is worth a lane when the device must match the host, not when the loop is the whole cost.

Transitions therefore stay on the CPU and are stated as such: they cost 1.25–12.66 ms, and
moving one needs the picture to already be a texture, which is the same structural
condition the rest of row 191 records.

## Ninth slice — a plan is a list, not a stage with two runs around it

The plan that drew a blur, a clarity, a glow, a sharpen or a VHS look was a
`BoundaryPlan { before, stage, after }`: exactly ONE neighbourhood effect, with the
pointwise runs on either side. That shape could not express the thing a person
actually grades with — a sharpen and then a clarity — so a boundary holding two
neighbourhood effects took the host route, and the matrix said so.

`BoundaryPlan` is now an ordered `Vec<PlanStep>` where a step is either a run of
per-pixel effects (one pass) or one `NeighbourhoodStage` (two to four passes). The
argument needs nothing new: each stage was already proven byte-identical to its host
counterpart, and a composition of exact functions is exact. What the rewrite had to
get right is the SAME two things the single-stage version did, in a longer shape:

- **Order.** The steps run in the host's order, because a stage computed from the
  ungraded picture is a different effect. Proven red by reversing the list at the
  end of `adjustment_device_plan`: six lanes failed, including all four single-stage
  ordering lanes and the new four-step one.
- **No empty pass.** A stage whose radius scaled to zero contributes NO step, so the
  runs on either side become one run — the same rule the single-stage plan had, now
  expressed as "do not push a step". Adjacent pointwise runs fold into one step.
  Proven red by dropping the trailing run: five lanes failed.

Two lanes carry the new claim, one of each shape:

| Lane | What it asserts |
|---|---|
| `a_boundary_with_two_blurs_is_drawn_on_the_device` | Two stages. Bytes are the host's AND `blurred_adjustments() >= 1`. This lane used to assert the opposite — that two blurs take the host route — and its premise expired when the plan became a list. A fixture whose premise expires keeps passing until the day it does not; this one failed the moment the capability landed, which is the good case. |
| `a_three_step_plan_draws_the_hosts_picture` | Four passes with runs folded around both stages: `Brightness`, `Sharpen`, `Clarity`, `Contrast`. A plan that ran the stages in the wrong order would still pass every single-stage lane, so this is the lane that tests composition rather than each stage. |

Measured at 1920×1080 over a standing layer, median of nine runs:

```
OR_TWO_NEIGHBOURHOODS device=38.434ms host=109.615ms device_passes=23 delta=71.181ms
```

**2.85×**, byte-identical. The device case costs two stages' passes over one picture;
the host case pays two full traversals of a banded frame plus the premultiply pairs
each stage wraps itself in.

### Bounds, stated rather than discovered

`MAX_PLAN_PASSES = 12`, `MAX_PLAN_STEPS = 8` and `MAX_GRADE_EFFECTS = 16` per run.
The pass bound is the one that matters, because passes are what the frame pays: two
four-pass stages with a run on each side is ten and is drawn, while four stages is
sixteen and is not. The step bound follows from memory rather than time — each step
but the last needs a pooled full-size target, so eight steps is eight 1080p pictures
at once (66 MB), the same order as the compositor's in-flight ceiling. A deeper
stack is not refused an EFFECT, only the device route, and it takes the host path
for the whole boundary rather than one pass of it on the device.

A unit lane pins the shape rather than the speed: `a_plan_counts_the_passes_its_steps_cost`
asserts that a run, a sharpen, an empty run and a clarity is four steps and **nine**
passes, that a `Nothing` stage costs zero, and that a blur costs two. The device
counters in the compositor lanes answer "did the device draw it"; this answers "was
the plan the right shape", and a plan that folded the two runs around a stage into
one step would still produce the host's bytes while drawing the stage in the wrong
place.

### What this does NOT claim

- No transition runs on the device. A transition blends two pictures and both would
  have to already be textures; measured at 1.25–12.66 ms per frame on the CPU
  (R3ac), which is not the spine of a frame.
- A clip's own effect stack is still host-side, because a decoded frame arrives as
  host pixels — the whole argument here starts from a picture that is already a
  texture.
- Two LAYERS are still never merged. That is structural: a render pass cannot sample
  its own attachment.
