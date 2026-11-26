# A fader that did not move its number

Date: 2026-11-26
Host: Debian 13, `apps/or_app` at `9ace3dad` + this increment.

## The defect

The master gain is a slider from -24 to +12 dB over 72 divisions; the engine
stores millidecibels. The label under the slider read the widget's FIELD:

```dart
final gainDecibels = masterGainMillidecibels / 1000.0;
...
Text('${gainDecibels.toStringAsFixed(1)} dB'),
Slider(value: gainDecibels.clamp(-24.0, 12.0),
       onChanged: (value) => _write(gain: (value * 1000).round())),
```

`onChanged` fires on every step of a drag and the write is asynchronous, so the
field only changes when the engine answers and the panel is rebuilt. Between
those two moments the thumb is at the new position and the number under it is
the old one.

Nothing drove this control. The lane beside it taps a ceiling CHIP and asserts
the gain it did *not* touch, so the slider's own write path — including the
millidecibel conversion, where a factor of a thousand is one keystroke away —
was unproven from the UI.

## How it was found

Auditing controls whose value goes to the engine. The question that generalises:
*does the widget show the value it is writing, or the value it was told?* Every
async write has this window; most are small enough not to see, and a slider is
where it is visible because the thumb moves under the label.

## The fix

The label and the slider became one stateful `_MasterGainRow` that owns the
in-flight value:

- `onChanged` sets `_dragging` and calls the write;
- the label and the thumb both read `_dragging ?? widget.gainMillidecibels`;
- `didUpdateWidget` clears `_dragging` when the value arriving from the engine
  differs, so the control can never drift from the project — an undo, a loudness
  correction or a reopened panel takes over immediately.

A first attempt put the drag value in a `ValueNotifier` on the slider class so
the parent's label could follow it. That would have been global mutable state
shared by every panel instance, which is a worse defect than the one being fixed;
one widget owning both halves is the smaller answer.

## The lane

`dragging the gain writes decibels, not slider units` renders the panel at -3 dB
with a -1 dB ceiling, drags the slider 400 px right, and asserts three things:

```
written gain     12 000       (millidecibels, not 12)
written ceiling  -1 000       (unchanged by a gain move)
label            "12.0 dB"    (the number that was written)
```

Making the label read the field again turns the third assertion red:

```
Expected: at least one matching candidate
  Actual: _TextWidgetFinder:<Found 0 widgets with text "12.0 dB": []>
```

## The audit of every other slider

Six sliders in the app, and the question for each is where its `value:` comes
from:

| control | value reads | same defect? |
|---|---|---|
| `meter-master-gain` | the engine's answered field | **yes** — fixed here |
| `inspector-wheel-*-luma` | `_wheelLuma`, local draft | no |
| `inspector-visual-lut-strength` | `_lutPercent`, local draft | no |
| `inspector-de_ess` / `-de_reverb` | `_voiceEnhance`, local draft | no |
| `inspector-*-reverb-*` | `_reverb`, local draft | no |
| `stagger-delay` | `_delay`, local draft | no |

Every other slider writes to `setState`-backed draft state and is submitted
later, so its thumb and its number move together by construction. The master
fader was the only one whose value came back from an asynchronous write, which is
why it was the only one with the window.

## What this does NOT establish

- It does not prove the engine accepted the write; the fake collector only shows
  what the control SENT.
- Other async controls were not audited. The ceiling chips are discrete taps and
  a tap that lands is its own confirmation; text fields that write on submit have
  the same window and are not covered here.
- Dragging 400 px is a pixel distance, not a semantic step. The assertion is on
  the END of the track, which is where the conversion is unambiguous.
