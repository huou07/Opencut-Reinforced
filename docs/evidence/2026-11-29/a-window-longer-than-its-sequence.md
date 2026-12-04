# A window longer than its sequence

Date: 2026-11-29

## The question

A compound clip's duration is its WINDOW and the sequence it names is its CONTENT, and the
two can disagree — a person trims the clip outwards, or shortens the sequence afterwards.
What does the picture show at a time past the sequence's end but inside the clip's window?

## What the code does

Nothing clamps it. The nested branch asks the sequence's programme for the offset:

```rust
if let Some(nested) = clip.nested.as_deref() {
    let nested_time = offset;
    let presentation = self.render_with_background(nested, nested_time, …)
```

and every inner clip's own `clip_end` test then fails, so no layer is drawn and the frame is
the background the caller asked for. For an export that is `SyntheticColor::TRANSPARENT`;
for the preview it is black.

That is the SAME answer every other clip gives past its own end, which is the reason to keep
it rather than invent a hold: a hold would make a compound clip the only kind that keeps
painting after its content stops.

## The lane

`a_compound_clip_longer_than_its_sequence_draws_the_background` builds a three-second compound
clip naming a one-second sequence and asks for the frame at two seconds through
`render_integrated` — the export's door, because that is where transparency matters:

- no ink (`ink_bounds` is `None`), and
- every pixel's alpha is zero.

The second assertion is the one that would otherwise rot: an export over transparency that
painted an opaque surface where the sequence ran out would look correct in a video player
and be wrong the moment it is composited over anything.

## Why pin a behaviour rather than change it

Holding the last frame is a defensible design — some editors do it — so this is a decision,
not an oversight, and the difference matters when somebody next touches the nested branch.
The lane makes the change deliberate: whoever adds a hold gets a red lane and has to say why.

## What this does NOT claim

- **Not that a compound clip may be shorter than its sequence.** That is the other direction
  and is already covered: the clip's window truncates the sound
  (`a_compound_clip_truncates_the_sound_it_windows`) and the picture, because `clip_end` is
  the clip's own duration.
- **Not that a frozen sequence frame is impossible.** `ClipContent::Media` has a `frozen`
  flag; a compound clip has no equivalent, and this lane does not add one.
