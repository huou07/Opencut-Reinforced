# The span of a control that only looks like the control

*2026-11-23. `canvas-export-transport` had been failing at step 31 —
`not_hittable: {'key': 'export-resolution-720'}` — while the harness reported the tap
as covered. It was not covered. It was aimed at a different widget with the same key.*

## What the refusal said, and what was actually there

The guard `_requireHitTestable` refuses a tap whose centre does not reach the widget's
box, and its message was:

```
the centre of {key: export-resolution-720} is covered: tap would land on another
widget and report success without acting
```

which is true and useless: it names a consequence, not a witness. Adding what the
pointer DID reach turned the sentence into evidence:

```
the centre of {'key': 'export-resolution-720'} is covered by
RenderPointerListener -> RenderSemanticsAnnotations -> RenderMouseRegion
-> RenderSemanticsAnnotations -> RenderAnimatedOpacity -> RenderSemanticsAnnotations
```

Those are the routes and the material of an **open popup route** — the menu's own
`ModalRoute` on top of the dialog.

The semantics tree captured immediately after the field was tapped shows why:

| node | rect | label |
|---|---|---|
| popup menu | `494,375 → 954,679` | `Popup menu` |
| item 0 | `0,8 → 460,56` | `Match project` |
| … | | |
| item 3 | `0,200 → 460,248` | `720p` |

So the popup is drawn correctly and `720p` is a row inside it. And there is exactly
ONE widget matching `export-resolution-720` — the `DropdownMenuItem` as the CLOSED
field builds it, which the dialog lays out underneath the popup. `finder.first` picks
that copy; its centre is behind the menu, and the menu is between the pointer and it.
The scenario was asking the harness to tap a control that is not the control the
person taps.

## Why the key looked right

`key: ValueKey('export-resolution-${option.$1 ?? 'project'}')` is attached to the
`DropdownMenuItem`, and Flutter builds that item TWICE: once in the closed field and
once in the open route. Both carry the key, and the second is a different element in a
different overlay. A `find.byKey` cannot tell them apart, and the harness's
`allow_multiple` guard did not fire because only one of them is reachable as a widget
in the dialog's own subtree.

## The fix

The step taps the row by the text it draws:

```json
{"op": "tap", "selector": {"text": "720p"}, "_why": "…the `export-resolution-<n>` key
 names the copy the CLOSED field renders, which sits under the open popup…"}
```

`canvas-export-transport` now completes all 34 steps and reaches its export
(`RESULT: OR_UI=PASS`), including its own check that the exported file carries the
resolution the tap chose — so the tap acted, which the keyed version never could have.

## What I tried first, and why it was wrong

The refusal looked like a `RenderProxyBox` problem: `RenderProxyBox.hitTest` overrides
`RenderBox.hitTest` without adding itself to the path, and every `DropdownMenuItem` is a
proxy box, so an identity test would refuse a well-aimed tap forever. I wrote
`apps/or_app/lib/production/hit_test_reach.dart` to ask instead whether the path
reached the box OR anything inside it, with two lanes.

Then the first lane asserted its own premiss — that a proxy box is absent from its own
hit-test path — and **it failed: a `Padding` IS in the path.** The premiss was wrong,
the containment rule changed nothing about this defect, and the scenario passed with
the identity test restored. The helper and its lanes were deleted rather than shipped
as an unused abstraction justified by a theory a lane had already refuted.

That is the lesson worth keeping: the guard's message named a symptom, and the
diagnosis that followed the *symptom* was wrong; the diagnosis that followed the
*witness* was right. The change that survives is the one that makes the witness reach
the log, plus the selector fix it pointed at.

## What this is not

- Not a change to the export dialog's layout. The popup was drawn correctly all along;
  the scenario named the wrong copy.
- Not a claim that every menu-popup scenario is fixed. `production-export` still fails
  at step 3 waiting for `542 clips` — a different subject, unexamined here.
- Not a new rule about `find.byKey` in general. A key is unique per WIDGET BUILD, and a
  widget built into two overlays is two widgets; selecting the one a person sees means
  naming what they see.
