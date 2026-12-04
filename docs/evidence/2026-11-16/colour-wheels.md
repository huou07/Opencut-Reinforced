# Three colour wheels, and the pointer that sets them

Last reviewed: 2026-11-16

A wheel is what a colourist reaches for before shaping anything: push the shadows
cool, warm the highlights, lift the midtones a little. Before this slice `or` had
no way to say that. Exposure scales the whole picture, a curve reshapes the
transfer function, and a lookup table *can* hold the values — but a table cannot be
dialled, and it cannot separate "how much shadow is in this pixel" from "how much
red". None of the twelve effects and none of the three grade controls could make
that statement, which is why the wheel is a control rather than a preset.

## The decisions, and why each one

**Three zones, weighted so they always sum to one.** Shadows fade out across the
bottom half of the luma range and highlights fade in across the top half, so a mid
grey belongs wholly to the midtones. Each pixel therefore receives exactly one
unit of wheel weight: a highlight push cannot move a black pixel, and a shadow
push cannot move a white one. Without that invariant the three controls would
fight each other and a person would find the pad "sticky" near the ends of the
ramp.

**Two axes, sharing channels.** Blue↔amber moves red and green up while blue goes
down; green↔magenta moves red and blue up while green goes down. Pushing both axes
halfway is a hue rotation, not a doubled brightness, which is what makes the pad
circular rather than square. The lane pins this: both axes at full travel never
exceed one full push on any channel.

**The matte runs before the effects, the offset after.** Wheels, then curves, then
the table, then the transitions. Wheels first because a cast is the coarsest
correction; the table last because a table is normally the finished look, and a
curve after it would be shaping somebody else's grade.

**Transparent pixels gain no colour.** A wheel adds an offset, and adding an
offset to premultiplied RGB would invent colour where the alpha says there is
none. The renderer skips a pixel whose alpha is zero, and clamps colour to alpha
afterwards — the same clamp the effects, curves and table already apply.

**A neutral wheel set is stored as absent.** `Option<ColourWheels>`, omitted from
JSON when every wheel is neutral, so a project that never opened the panel
reserialises byte-identically.

## The pointer problem the journey found

The first pad used `GestureDetector.onPanUpdate`. The journey failed with
`wheels.highlights.blue_amber` **null** while the pad visibly moved: inside a
scrolling inspector a vertical pan is contested by the scroll recogniser, and the
pad received no events at all. A `drag` op in the harness therefore proved nothing
about a real hand. The fix is a raw `Listener` with `onPointerDown`/`onPointerMove`
that places the handle at the pointer's position, so the pad follows the hand and
the scroll cannot swallow it. The pad's side is a constant 96 logical pixels for
the same reason: a pad that grew with its column would make one gesture write a
different grade in a wide panel than in a narrow one.

## Measured in a real export

A 320×240 flat `0xC8C8C8` clip, one video track, exported as FFV1+PCM Matroska
through the app's own exporter, then decoded and averaged:

| Setting | Measured RGB | Arithmetic |
|---|---|---|
| neutral wheel | `c8c8c8` (200,200,200) | the source frame, unchanged |
| `--wheel-highlights 18:0:0` | `c9cbc3` (201,203,195) | red +2.5, green +2.5, blue −4.9 at 56.9 % highlight weight |
| `--wheel-highlights 18:0:0` on a `0x808080` source | `808080` | a midtone belongs to the midtones, so the highlight wheel leaves it alone |

The last row is the invariant, not a limitation: the same command that visibly
warms a 200-level frame must do nothing at 128, or the wheel would be a brightness
control with a colour-shaped handle.

## Proven able to fail

- `crates/or_app_bridge/src/preview.rs::a_wheel_graded_layer_never_takes_the_direct_path`
  fails when the `clip_covers_output` clause is deleted:
  `a graded clip would skip the processor and draw the source`. This is the sixth
  time the class has appeared — a new per-layer decision must be asked about by
  every shortcut that skips the processor.
- `scripts/ui_scenarios/colour-wheels.json` fails at step 21 with
  `wheels.highlights.blue_amber to be 5000 but it is null` when the bridge write
  path is stashed.

## Limits

- The wheels are applied in the 8-bit RGBA path. A 16-bit or HDR pipeline is a
  different decision and is not pretended here.
- The pad is a control, not a graph: there is no curve editor for the zone
  weights, so a person cannot reshape where the shadows end. That is the next
  grading-workspace item, not a defect in this one.
- The journey ran on **all three hosts**: macOS PASS, Debian PASS, Windows PASS
  (`C:\Users\hp\ui-wheels.log`, task `OrWheels`). The Windows run first failed at
  step 21 with `Failed to decode data using encoding 'utf-8'`, a harness defect
  rather than a product one — `expect_file_json` with no pattern returned the
  first file in the staged directory, and the staged media sorted before the
  project. Fixed in `868e7368` by preferring the project file, and every journey
  that asserts persistence now names `\.orproj$` explicitly.
