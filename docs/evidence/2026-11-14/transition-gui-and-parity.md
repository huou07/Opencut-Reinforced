# A transition from the inspector, and the parity lane that was missing

Date: 2026-11-14
Hosts: macOS M5, Debian (headless Weston, real GPU), Windows (interactive desktop session)

## What was driven

`scripts/ui_scenarios/transition-gui.json` (23 steps) is the first journey that puts
a transition on a clip through the product's own controls rather than the CLI:

1. New project, import `long720_h264_aac.mp4`, insert it (6 s).
2. Select the clip, scroll the inspector to `TRANSITIONS`.
3. Tap the `Cross dissolve` preset chip, which writes `transition_in_kind` and a
   0.5 s duration into the form through `_applyTransitionPreset`.
4. Scroll back to the footer and press Apply.
5. Read the field back: `Transition in` shows `Cross dissolve`, `Duration in (s)`
   shows `0.5`, and `Transition out` still shows `None`.

PASS on **all three hosts** — macOS (`/tmp/or-trans2`), Debian
(`/tmp/ui-ev-trans`), and Windows in the interactive desktop session
(`C:\Users\hp\ui-ev-trans`, task `OrTrans`). The inspector before and after is in
`shot-before-15.png` / `shot-after-22.png`.

Two harness facts this journey had to learn, both now obvious:

- The inspector's list is built lazily inside `inspector-scroll`, so `scroll_until`
  with a −600 step can jump past the section it is looking for. A −300 step with
  `steps: 12` finds `transition-preset-cross` reliably; the `scroll` op needs a
  `selector`, not a bare `scroll:` name.
- The Apply button lives in `inspector-commit-bar`, which is pinned below the
  scrolling body, so it is reachable from any scroll position with a short
  `scroll_until`.

## The gap this exposed

There was no test comparing a *transition* between the two output layouts. Every
parity lane in the tree compared two layouts of a still composition, and the one
animation lane covered a keyframed opacity — nothing covered the rewrite that
`process_visual_rgba` performs before the compositor draws the layer. A path that
applied a transition only on the RGBA readback, or that handed the NV12 conversion
the untransitioned source, would have passed every lane in the tree.

`crates/or_render/tests/preview_export_parity.rs::a_transitioned_layer_is_the_same_picture_in_both_output_layouts`
closes it. It runs all three kinds, entering and leaving, at 0 / 50 / 100 % progress
through the same `process_visual_rgba` the app calls:

- **Layouts agree** at the 30 dB floor for all twelve frames, and the ink centroid
  agrees within 0.5 px wherever the transition is revealing the picture (at 0 %
  nothing is drawn, so there is no ink to locate — that case is asserted for PSNR
  only, and the comment says why).
- **The transition does something**: an entering wipe and an entering cross dissolve
  both raise the frame's mean luma monotonically across the three progress values.

**Proven red** by passing an empty transition slice instead of the transition:
`an entering wipe did not reveal more of the frame: [(0, 15.21), (5000, 15.21),
(10000, 15.21)]` — three identical means, which is exactly the shape of a
transition that never reached the layer.

## Spec

`docs/specs/features/effects-audio/spec.md` Open decisions now records transition
parity as **closed 2026-11-14** and names the lane; the only parity question left
there is the per-effect tolerance table for a future effect. The renderer spec's
AC12 row lists the new lane beside the effected-frame one.

## Limits

- The journey proves the inspector writes and reads back a transition; it does not
  measure the preview's brightness change over the transition window frame by
  frame. The renderer lane covers the arithmetic, and the preview path passes the
  same `VisualTransition` values into it (`clip_transitions` → `process_visual_rgba`).
- Nested transitions on adjacent clips are not exercised: this project has one clip
  with an entrance only.
