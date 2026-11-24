# The mask could be typed but not placed

Date: 2026-11-24
Status: CONFIRMED, implemented and covered by widget lanes
Owner surface: `apps/or_app/lib/screens/viewer_mask_overlay.dart`,
`apps/or_app/lib/screens/editor_viewer_panel.dart`,
`apps/or_app/lib/screens/editor_shell_preview_screen.dart`,
`apps/or_app/lib/shell/or_shortcuts.dart`,
`apps/or_app/lib/shell/app_shell.dart`,
`apps/or_app/lib/shell/shortcut_sheet.dart`

## What was wrong

`docs/reference/capability-matrix.md` priorities row 2 named its own remaining
gap in one sentence: *"What remains is dragging a mask on the preview instead of
typing percentages, and animated masks."* The mask itself was complete and good —
`Mask` is a closed typed shape in layer space, `mask_coverage` in the shader and
`mask_coverage_cpu` in the compositor agree, and six GPU lanes hold the geometry
down. The only way to AUTHOR one was the inspector's six percentage fields.

Six percentages is a bad way to place a shape you can see. You want to drag the
edge to the thing you are cutting out, and read the number afterwards, not the
other way round.

## The part that is not obvious

A mask is geometry in the **layer's** space: its centre and size are basis points
of the clip, and its own rotation is applied there, after which the layer scales
and rotates the whole space. So the obvious implementation — compute the clip's
box on screen, then draw a rotated rectangle inside it — is wrong. A non-uniform
layer scale (`scaleX: 700, scaleY: 400`) turns a rotated mask into a
**parallelogram**, and a rectangle cannot say that. The drawn edge would sit
somewhere the compositor does not cut.

The overlay therefore carries an explicit affine, `MaskMap`, with three fields:

```dart
final Offset origin; // screen point of layer coordinate (0, 0)
final Offset axisX;  // screen vector from (0, 0) to (1, 0)
final Offset axisY;  // screen vector from (0, 0) to (0, 1): down the clip
```

`point(u, v)` goes layer space to screen; `unmap(screen)` solves the 2×2 system
back. The shape is drawn from the ONE `Mask` value by `maskShapeUv`, which builds
the same `centre ± axisX ± axisY` the shader builds, so the drawn corners and the
cut region are the same four points rather than two implementations that agree
until someone rotates something.

## Two defects the tests found in my own first drafts

**The pointer is in the wrong space.** A gesture reports GLOBAL positions; the
mask map is in the frame's LOCAL space. The transform overlay next door never
noticed, because it only ever uses the *difference* between two pointer samples,
where the offset cancels. A mask places an absolute point, so the first resize
lane read `11000` where a shrink was expected — every drag was displaced by
wherever the viewer sits on the page. Fixed with `_localPosition` calling
`renderBox.globalToLocal(global)` at both `_begin` and `_update`.

**A click committed a command.** `DragStartBehavior.down` opens the pan at
pointer-down so a drag loses no travel, which also means a plain click reaches
`_begin` and `_finish` with zero updates — and `_finish` was committing an
unchanged value. Selecting a clip would have pushed a command that changed
nothing and left an undo entry behind. Both overlays now track `_edited` and
commit only when the pointer actually changed something; the transform overlay
had the same defect and gets the same lane.

A third defect was mine and cosmetic: `rotationMilliDegrees: (degrees *
1000).clamp(...)` passes a `double` to an `int?` parameter, which `flutter
analyze` reports as an error rather than an info.

## One regression this round had to repair

`cb1c5a3e` ran `dart format .` over `apps/or_app` and the formatter split four
single-line `if (mounted) setState(...)` statements onto a second line, which
`flutter analyze` then rejects with `curly_braces_in_flow_control_structures`
(`effect_browser_panel.dart:183:9`, `:320:9`, `:764:17`, `widget_test.dart`). A
formatter pass can create a lint the formatter will not fix, so `flutter analyze`
has to follow `dart format`; neither lane alone proves the other. All four
wrapped in braces.

## What ships

- `ViewerMaskOverlay` draws the shape where the compositor will cut it and drags
  it: interior moves the centre, a corner resizes about the centre (matching the
  transform box), a handle above the top edge turns it, with a 15° snap under
  Shift.
- `withMask` writes through `copyWith` and states `updateMask: true`. The flag is
  mandatory, not defensive: the viewer never displayed a mask, so a value that
  left it false is a command the bridge correctly refuses.
- The mask is a MODE, not a preference. `preview-mask` in the viewer header and
  `Shift M` arm it (plain `M` belongs to the marker, and the mask is the rarer
  verb); the mode is cleared whenever the selection changes, and it is refused
  rather than armed and inert when the clip has no mask. A viewer that reopened
  in mask mode would refuse to move the clip and say nothing about why.
- One gesture is one command, and a gesture that never moved is no command.

## Proof

- `apps/or_app/test/viewer_mask_overlay_test.dart` — 13 lanes: the `maskMap`
  group (identity onto the whole frame; a 500/1000 clip maps (0,0) to (160,90);
  v runs down, so a mask near the top stays near the top; `unmap` inverts `point`
  under `scaleX: 700, scaleY: 400, x: 120, y: -80, rotation: 22000`; a zero-axis
  map is not usable), the `maskShapeUv` group, the `withMask` group (states
  `updateMask`; keeps blend, key, exposure, vibrance, curve, LUT and adjustment),
  and five gestures (one commit per drag; a mask drag leaves the transform at
  x 300 / scale 800; a corner resizes instead of moving; a click commits
  nothing; a disabled overlay ignores the pointer).
- `apps/or_app/test/viewer_transform_overlay_test.dart` — 11 lanes including the
  new `a click with no movement commits nothing`.
- `flutter analyze --no-pub` → "No issues found!"; `dart format
  --output=none --set-exit-if-changed .` → 261 files, 0 changed;
  `flutter test --no-pub` → **922 passed, 6 skipped** (baseline before this round
  was 905 passed, 6 skipped).
- Not claimed: the GPU side is unchanged (`crates/or_render/tests/masks.rs`
  still covers the pixels), no golden of the overlay exists, and nothing here was
  driven through a real pointer on macOS or Windows — the lanes run the widget
  tree, which is why this is VERIFIED_BEHAVIORAL and not VERIFIED_VISUAL.

## The transferable part

When a gesture has to place an ABSOLUTE point, converting between the widget's
local space and the gesture's global space is not optional bookkeeping — and a
neighbouring overlay that only uses deltas is not evidence that the conversion is
unnecessary. Both bugs above were invisible to every existing lane: one because
the transform overlay's tests compare *differences*, the other because no test
had ever clicked without dragging.

Animated masks remain missing, and are still named as missing.
