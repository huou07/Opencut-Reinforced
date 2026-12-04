# A join drawn over the clip, and a frame a person can hold

*2026-11-25. The capability matrix row `Transition preview in a picker` named two
remaining gaps in its own "What this is not": there was no scrubbing, no preview
of a saved preset before applying it, and the frame was a 16:9 reference picture
rather than the clip's own footage. All three now ship, and the row is
EXISTING_GOOD. This page records what each gap actually cost, because two of the
three looked finished before they were.*

## What was missing, and why each gap was real

| Gap | What the picker did | Why that was not enough |
|---|---|---|
| No scrubbing | Ran one 16-frame pass with a replay button | The frame that matters is the one where two shapes cross, and a 1.8 s animation cannot be stopped on it |
| Saved preset applied blind | A chip per preset that loaded it into the form | Comparing two saved cuts meant applying one, then the other, and undoing the first |
| Reference swatch | Every join over a built-in hue sweep and grid | A dissolve between two near-identical frames is invisible in a swatch — the one case a person most needs to check |

## Scrubbing STOPS the pass, and says so

`apps/or_app/lib/screens/transition_preview.dart` gained a `_held` flag beside
`_step`, and a `scrubTo`:

```dart
void scrubTo(int step) {
  final target = step.clamp(0, widget.steps - 1);
  _controller.stop();
  setState(() { _step = target; _held = true; });
  unawaited(_request(target));
}
```

The `_controller.stop()` is the whole feature. A controller left running ticks,
recomputes `_step` from its own progress, and moves the frame out from under the
pointer that is examining it. That is not a hypothetical: deleting that one line
made both scrub lanes fail with

```
Expected: '100% through the join, held'
  Actual: '33% through the join, held'
```

The readout carries the word `held` for the same reason in the other direction: a
still frame and a played frame are the same picture, so a readout that said
"through the join" while nothing moved would send a person looking for a broken
animation.

Fixture note: the lane drags 600 px past the end of the track on purpose, so the
assertion does not depend on how wide the slider happens to be.

## Looking at a saved preset is not choosing it

`apps/or_app/lib/screens/editor_inspector_panel.dart` keeps `_previewingTransitionSlug`
beside the form. The chip still applies; a small eye beside it only draws:

```dart
InkResponse(
  key: ValueKey('transition-preview-saved-${preset.slug}'),
  onTap: () => setState(() => _previewingTransitionSlug =
      _previewingTransitionSlug == preset.slug ? null : preset.slug),
  child: Icon(_previewingTransitionSlug == preset.slug
      ? Icons.visibility_off : Icons.visibility, size: 14),
)
```

Keyed by SLUG and not by kind: two presets can share a kind and differ only in
length and curve, so a cache keyed by kind would draw the first one's frames
under the second one's name.

The lane had to grow an assertion before it could fail. Tapping the eye and
finding the tile proves the tile exists; it does not prove the tile is drawing the
PRESET rather than the form. The assertion that discriminates reads the tile's own
status:

```dart
expect(savedStatus.data, isNot('Choose a join to see how it arrives.'),
    reason: 'the saved kind must be the one being drawn');
```

Only then did the sabotage (`kind: preset.kind` → `kind: _transitionInWireName`)
produce red.

## The frame is the clip's own picture

Three pieces, in the order the call travels:

- `or_render::transition_preview_from(width, height, pixels, kind, progress)`
  runs the renderer's own transition pass over the CALLER's picture, refusing a
  wrong-size buffer (`RenderError::InvalidSourceFrame`) and a progress past the
  end.
- `ProjectHostHandle::preview_clip_transition` resolves the clip
  (`find_visual_clip`), decodes ONE frame at the clip's own source instant through
  `clip_picture_source` — a narrow door onto the tracker's private `track_target`,
  returning the source, the instant and the picture size rather than the target
  itself, "because a caller that could reach its `Picture` would be a caller free
  to redo the tracker's own conversion" — fits it, and runs the join.
- Two renderer helpers exist because the decode does not always arrive one way:
  `nv12_to_rgba` (BT.709 limited range) and `resample_rgba` (box average).

**The decode choice.** Ask for NV12 at the swatch size when the size is even, so
the decoder's own swscale pass does the fitting for free. Rotated media cannot
take that path — `crates/or_media/src/decoder.rs` applies rotation while packing
rows and says so: "Rotated media cannot be turned by swscale, so it always takes
the RGBA path where the rotation is applied while packing rows" — so it arrives
packed at full size and is box-averaged down. Both layouts are handled in one
function because a caller that had to know which one it got would be a caller free
to forget.

**Aspect, not fill.** `fit_inside(1080, 1920, 192, 108) == (60, 108)`: a portrait
clip is fitted inside the box, not stretched across it, because stretching would
show the join arriving over a frame the export never draws. A 96×64 source in a
192×108 box is `(162, 108)` — 3:2 is wider than 16:9, so the box's HEIGHT binds
and the width comes out odd. That odd width was the first thing the lane caught,
asserting `(144, 108)`.

**The refusal.** Media that cannot be read reports `MEDIA_UNREADABLE` with an
empty `png`; an unknown join reports `TRANSITION_NOT_FOUND`. The swatch survives
only for clips with no picture at all. The reason is not tidiness: a confident
picture of footage the export cannot produce is worse than no picture.

## Proof that the lanes discriminate

| Sabotage | What the lane said |
|---|---|
| The panel never asks for the clip's footage (`if (false && …)`) | `Expected: non-empty / Actual: []`, "a media clip must be previewed over its own footage" |
| The bridge draws the swatch at the clip's shape | The PNG byte comparison failed, and the unreadable-media lane reported `a clip with no picture cannot be previewed` |
| NV12 converted full-range (dropping `- 16.0`) | `luma 16 converted to [19, 19, 19, 255], which is not 0 in every channel` |
| `resample_rgba` samples one pixel instead of averaging | `a one-pixel checkerboard averaged to 0, which is a sample rather than an average` |
| `scrubTo` no longer stops the controller | `Expected: '100% through the join, held' / Actual: '33% through the join, held'` |
| The saved-preview tile drawn from the form's kind | `the saved kind must be the one being drawn` |

Two of these needed a second attempt. The resampler sabotage's anchor string did
not match (`AssertionError: 0`), so the run was GREEN and proved nothing — a green
run under a "sabotage" has to be read as "the sabotage never reached the code".
And the saved-preview sabotage could not be seen until the status assertion above
existed, because tile-presence and caption are both satisfied by a tile drawing
the wrong kind.

## Verification

- `cargo test -p or_app_bridge --offline --lib clip_transition_preview` → 4 passed
  (footage drawn over the clip; portrait fitted; unreadable media refused; unknown
  join refused).
- `cargo test -p or_render --offline --test transition_preview_footage` → 7 passed.
- `flutter test --no-pub test/transition_preview_test.dart` → 8 passed.
- `flutter test --no-pub` → 951 passed, 6 skipped.
- `flutter analyze --no-pub` → "No issues found!".

## What is not claimed

The OUTGOING clip's frame beside the incoming one. OR's transitions are a
per-layer visibility pass with no second input to blend, so the join is drawn on
the incoming picture alone — the same limit the row named before this work and the
one it still names.
