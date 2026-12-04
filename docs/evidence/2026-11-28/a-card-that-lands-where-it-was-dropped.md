# A card that lands where it was dropped

Date: 2026-11-28
Owner request: finish every remaining feature and optimise the product.

## The limitation

`docs/features/motion-assets.md` had declared it for months:

> A dragged card appends at the track end; it does not place at the drop time or
> the playhead.

The timeline accepted a motion card through one `DragTarget`:

```dart
    return DragTarget<MotionAssetDragData>(
      key: const ValueKey('timeline-motion-drop'),
      onAcceptWithDetails: (details) => unawaited(drop(details.data)),
```

`details` carries `offset` — the global position the gesture ended on — and the
handler received only `details.data`. The media drop three files away did the
opposite:

```dart
      onAcceptWithDetails: (details) =>
          dropHandler(details.data, details.offset),
```

and `_dropMediaOnTrack` turned that offset into a time by finding the lane's
`RenderBox`, converting to local coordinates and dividing by the pixel scale.

So the difference was not a missing capability. It was a parameter that one
gesture passed and the other discarded, and the code documented the discard as a
decision:

> Placement is deliberately the track end, not the drop pixel: a drop cannot
> silently rewrite existing clip boundaries.

That sentence is true about `insert` — the default mode refuses an overlap
outright — and it was used to justify never looking at the mode the engine
already has. `TimelineEditMode::Overwrite` splits the clip it lands inside, which
is exactly "the drop rewrote a boundary", done on purpose, by the person, at the
moment they pointed at.

## The shape of the fix

Three things had to be true, and each had a place it could only be true in.

**The release pixel becomes a time in the panel.** Nothing downstream of the
timeline panel can measure a gesture that has already ended: the panel holds
`_laneKeys`, the scroll controllers and `_pixelsPerSecond`. So the measurement
happens in `onAcceptWithDetails` and travels onward on the payload:

```dart
      onAcceptWithDetails: (details) => unawaited(
        drop(_motionDropAt(details.data, details.offset) ?? details.data),
      ),
```

`MotionAssetDragData` gained `dropSeconds` and `atSeconds(...)`, so the handler
that renders the clip and the handler that inserts it cannot disagree about the
moment.

**A landing is `overwrite`.** The engine refuses an overlap in `insert` mode and
splits in `overwrite`. A card released on top of a clip named that clip's middle;
appending it instead would be the timeline overriding the hand that placed it.

**No landing appends.** A release on the ribbon above the lanes, or on the
toolbar, names no lane, so there is no moment; the clip goes to the content end,
which is what every previous drop did. A position that is not a time (`null`,
NaN, infinite, negative) is the same case, and must not silently become zero.

Both rules are one function each in `apps/or_app/lib/project/timeline_drop.dart`,
so the widget, the shell and the lanes share one implementation rather than
three copies that agree today.

## The lane that could not fail, and what it found

The first lane asked the panel where a drop landed, at two positions a quarter
and a half of the way along one lane, and required the second to read twice the
first.

A mutant that replaced the pixel arithmetic with a constant **passed**.

The reason matters more than the bug: `motionDropSecondsAt` (the accessor the
lane called) and `_motionDropAt` (the method the gesture called) each implemented
the same four lines. The mutant edited one; the lane measured the other. This is
the third time this project has shipped a lane that proves a copy — the ring
buffer lane drove a copied push, and the transition lane compared against a
shared helper. The fix is always the same: make the second copy call the first.

```dart
  MotionAssetDragData? _motionDropAt(
    MotionAssetDragData data,
    Offset globalPosition,
  ) {
    final seconds = motionDropSecondsAt(globalPosition);
    if (seconds == null) return null;
    return data.atSeconds(seconds);
  }
```

With one implementation the mutant went red immediately: `Expected: a numeric
value within <0.05> of <2.0> / Actual: <NaN>`, because a constant zero divides
to NaN and a NaN cannot hide inside a ratio.

## Proven red

| Mutant | Result |
|---|---|
| `motionDropSecondsAt` returns a constant instead of the pixel | `a dropped motion card lands where it was released` RED (`Actual: <NaN>`) |
| `insertModeForDrop` returns null for a landing | `a landing is placed in overwrite, an append is not` RED |
| `droppedTimelineStart` drops the finite/negative guards | `a position that is not a time does not become one` RED |
| the landing dropped at the call site (`at: null`) | compiles, and the widget lane above is the one that catches it |

The two-position design is what makes the first mutant catchable at all: at a
single position a constant returns a plausible number, and only a ratio between
two positions on the same lane exposes it.

## Measured

- `flutter test` → **1025 passed / 6 skipped** (was 1021/6; +1 widget lane, +3
  unit lanes on the extracted rules).
- `cargo test --workspace` → 2015 passed / 41 ignored, unchanged: no Rust moved.
- `flutter analyze` → no issues.

## What this does NOT establish

- No lane drives a real `Draggable` through the platform drag protocol: the
  widget lane asks the panel where a position lands, and the unit lanes pin the
  two rules. Wiring a fake motion gateway into the shell so a card can be dragged
  end to end is worth doing when someone next touches the library panel.
- A landing uses `overwrite` unconditionally. Dropping on empty space inside a
  gap therefore writes in a mode whose split logic is never exercised, and a drop
  that lands exactly on a boundary relies on the engine treating a touching span
  as no overlap. Neither is measured here.
- The drop time is rounded to milliseconds because a drag reports pixels. At the
  default 64 px per second that is 16 ms per pixel — coarser than one frame of a
  60 fps sequence, so a drop is placed to the nearest 16 ms and not to a frame.
  Snapping to the sequence grid would be a different feature and is not built.
- Dropping a card still renders the clip first and inserts it second, so a slow
  render leaves the timeline unchanged until it finishes; the landing time was
  captured at the gesture and does not drift, but the clip does not appear where
  the card was released until the render completes.
