# A plan that could not see inside a shot

Date: 2026-11-29

## The defect

`RenderPlan` decides which frames a change can affect, and `reuse_plan` copies the frames the
plan says are unchanged. The plan walked the ROOT timeline:

```rust
for (track_index, track) in timeline.tracks().iter().enumerate() {
    for (clip_index, clip) in track.clips().iter().enumerate() {
        clips.push(plan_clip(…, clip, defaults)?);
    }
}
```

A clip inside a held sequence is not on the root timeline. Retyping a title inside a shot
therefore changed **no** planned clip, `dirty_frames` answered `[]`, and a sequence export with
`--reuse-from` copied the old frames over the edit and reported success.

That is the worst failure shape for this feature: not a slow render, a **wrong file that looks
finished**.

## Why the snapshot fix did not cover it

`RenderSnapshot` was fixed earlier the same day to walk `document.sequences()`. Its digest and
the plan's digest are separate values answering separate questions ("is this delivery already
made" against "which frames must be drawn again"), so fixing one did nothing for the other.

That is the point worth keeping: two consumers of *did this change* that disagree is worse than
either being blind, because the one that is wrong is the one nobody is looking at.

## The fix

A compound clip's digest folds in a digest over the sequence it names:

```rust
if let Some(sequence_id) = clip.content().sequence_id()
    && let Some(inner) = sequence_digests.get(&sequence_id)
{
    planned.digest = fold_sequence_digest(&planned.digest, inner);
}
```

`held_sequence_digests` computes one value per held sequence over its frame rate, its canvas,
and each inner clip's own `clip_settings_digest` (the same function the plan already uses) plus
its id. Folding into the CLIP's digest rather than a separate field is deliberate: this *is*
part of what the clip draws.

Nesting is covered transitively — an inner compound clip's digest already folds its own
sequence in, so folding this sequence's clips in reaches the whole tree. There is no depth
walk, and adding one would be a second traversal that could disagree with the first.

## The lane

A sequence holding one title, a compound clip drawing it for four seconds on an otherwise EMPTY
root timeline (empty so nothing else can overlap the compound), then the title is retyped
through the scoped verb, which touches nothing on the root.

Requires `dirty_frames` to equal exactly the frames `frames_touched_by` reports for the compound
clip — 120 of them, four seconds at 30 fps.

**Proven red** by removing the fold: `left: []` against the 120-frame list. Empty is exactly what
a reuse would act on.

## What this does NOT claim

- **Not that a sequence's own plan is compiled.** The plan is the ROOT render's plan; a nested
  programme is not planned separately, and its frames are the frames of the clips that draw it.
- **Not that the inner digest is stable across builds.** It uses the same effective-settings
  function the plan already uses, so it inherits the same versioning caveat.
