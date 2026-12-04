# A sequence that draws

Date: 2026-11-29

Host: `debian` (i5-13500T, Debian 13).

Increment: capability-matrix row 37, the render half. `0720641c` gave a sequence a
command surface; this one makes a compound clip show what it names.

## Why the picture, not just the programme

Everything before this increment could be right — the sequence resolved, the
programme built, the layer composited — and the frame still be blank, because
"a programme was built" and "a programme was drawn" are different facts. The lane
that carries this increment asserts the second one, and it is worth saying exactly
what it asserts:

```
assert_eq!(frame.pixels, direct.pixels,
    "a compound clip must draw the sequence's own frame, byte for byte");
```

Not "there is ink in the frame", not "the ink is roughly where it was". The SAME
BYTES. Three separate building blocks could be individually plausible and jointly
wrong — the nested frame could be drawn at the wrong size, the composite could start
from an opaque backdrop where the sequence was transparent, the inner programme could
render at a different scale — and only a byte comparison rules out all of them at once.

The lane is proven able to fail. With the nested branch disabled
(`if false && let Some(nested) = ...`), it reports:

```
a compound clip must draw the sequence it names, not a blank frame
```

## Where the recursion lives

`lay_out_tracks` became a two-part function:

- `lay_out_tracks` reads the ROOT timeline's clips through the paged queries, then
  calls
- `lay_out`, which holds the rules and takes the clips already in hand.

That split exists because a held sequence's whole timeline arrives in ONE query
answer (`project.sequence.timeline`, added here) and cannot be paged: it would be a
pagination loop in the middle of a render, for a timeline the ceiling already bounds
at `MAX_TIMELINE_CLIPS_PER_TRACK`. Two readers, one set of rules — so a nested
sequence obeys exactly the rules it was authored under: the same solo handling, the
same visibility/audibility split, the same track effects, the same compound
recursion.

`resolve_sequence_program` builds each sequence's programme from the same media
maps and LUT tables as the root, and checks `MAX_COMPOUND_DEPTH` itself rather than
trusting the document: the document was validated when it was READ, and another
window could have saved since.

## The frame path

`DecodedVideoFrame` gained a third variant, `Drawn`, beside `Rgba` and `Nv12`: a
picture this process produced rather than one a decoder handed over. It carries its
own size and pixels, so every stage after decoding — effects, transitions, the
compositor — treats it exactly like a decoded packed frame. The alternative was a
second pipeline for nested layers, which would have been two implementations of one
frame and a place for them to disagree.

A compound clip is rendered by `render_with_background`, at the sequence's own
canvas reduced to the caller's bound, with `SyntheticColor::TRANSPARENT` behind it.
That is the same call the root preview makes, so a sequence that draws a sequence
draws exactly what it would draw on its own.

A decode error inside a nested programme is reported as an error rather than as a
silently blank layer: `Presentation.error_code` is checked and turned into a real
`PreviewError`.

## One bug this increment caused, and the check that caught it

Extracting `lay_out_tracks` with a text-based edit also deleted **662 lines** of
render-plan tests that happened to sit between two markers. The workspace went from
2087 tests to 2078 and still said `failed: 0`.

That is the whole argument for counting tests, not just failures: a suite that
loses tests reports success. The block was restored from the committed file byte for
byte, and the count came back to **2087 passed, 0 failed, 42 ignored**.

## What a person can do now

`or timeline insert-compound --track TRACK_ID --sequence SEQUENCE_ID --at NUM/DEN
--duration NUM/DEN` places one, and the viewer draws it.

Two refusals a person will meet:
- a sequence that is still drawn cannot be removed (`TIMELINE_SEQUENCE_IN_USE`);
- a compound clip naming a sequence the project does not hold is refused at insert,
  not at save.

## What this does NOT claim

- **No sequencer UI.** There is no drill-in, no thumbnail and no picker; the query
  and the verb exist so one can be built.
- **A nested sequence's sound is not mixed.** `clip_carries_sound` answers false for
  a compound clip, which is honest: the mixer would otherwise move a row it does not
  feed.
- **Row 37 stays PARTIAL** for exactly those two reasons.
