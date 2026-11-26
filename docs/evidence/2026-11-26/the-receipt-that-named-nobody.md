# The receipt that named nobody

Date: 2026-11-26
Host: Debian 13, `apps/or_app` at `8410e788` + this increment.

## The defect

`DeliveryReceipt.summary` was taught to say "every clip agrees, but the delivery
was exposed differently (shutter changed)" in the round that made plans digest
the sequence exposure. That sentence is correct and one widget lane proves it
appears.

The dialog that SHOWS a receipt then lists the differences:

```dart
if (closed.differences.isNotEmpty) ...[
  for (final difference in closed.differences.take(20))
    Text('${difference.clipId} — ${difference.sentence}'),
```

`differences` is the CLIP list. The exposure has its own list —
`sequenceDifferences` — and the dialog never read it. So a receipt whose only
difference was a shutter printed one sentence and then nothing, and the "and N
more" tail was computed from the clip list alone.

This is the third instance of one shape in three consecutive increments: a
capability added to one of the two places that must show it.

## Why the lane did not catch it

`a receipt that only moved its exposure says so` asserts the summary sentence.
The sentence was right. Nothing asserted that the dialog rendered the exposure as
a row, because there was no row to render.

## The fix

The dialog now lists the exposure before the clip differences, keyed per name:

```dart
for (final difference in closed.sequenceDifferences)
  Padding(
    child: Text(
      'Sequence $difference changed',
      key: ValueKey('delivery-receipt-sequence-$difference'),
```

The key is what lets a lane name it. Removing the block turns the extended lane
red:

```
Actual: _KeyWidgetFinder:<Found 0 widgets with key [<'delivery-receipt-sequence-shutter'>]: []>
```

## What this does NOT establish

- The dialog still caps the CLIP rows at twenty and says "and N more"; the
  exposure list is not capped because a project has at most two exposure
  settings. That asymmetry is deliberate and unmeasured.
- It does not add a way to see the previous exposure VALUE, only that it moved.
  The receipt records names (`shutter`, `canvas`), not both sides, so "180° → 90°"
  would need a schema change this increment does not make.
