# A sequence nothing could delete — and a project that could not be saved

Date: 2026-11-29

## The defect

`timeline.sequences.remove` refused to delete a sequence while a compound clip still named
it. The scan that decided this looked at the ROOT timeline:

```rust
let named = self.project.timeline().tracks().iter().any(|track| {
    track.clips().iter()
        .any(|clip| clip.content().sequence_id() == Some(arguments.sequence_id))
});
```

A compound clip sitting on a **held sequence's own track** names its target just as plainly.
Such a clip was not scanned, so this was accepted:

1. create sequences `Outer` and `Inner`;
2. put a video track inside `Inner`, holding a compound clip that draws `Outer`;
3. remove `Outer`.

The command answered `changed: true`. The document it produced had a clip naming a sequence
the project no longer held — and `encode_project` refuses exactly that
(`validate_sequences` → `InvalidV17Data`). So the next **save** failed, with no edit between
the removal and the save to explain why.

That is the worst shape a defect can take here: an operation that succeeds, a document that
looks fine in every view, and a failure deferred to a moment that has nothing to do with the
cause.

## Why it was reachable at all

The root-only scan was correct when it was written. Sequences could be created, listed and
removed, but **nothing could put a clip inside one** — so a held sequence never had a track,
and a reference from inside the registry was not a state the product could produce. The
scoped edit verb (`timeline.sequences.command`) made it reachable, and the guard did not move
with it.

This is the second defect of exactly this shape in the same seam. The first was the layout
reading a sequence's tracks from the root timeline (R16l). Both were "the root is the only
timeline" assumptions that stopped being true the moment a sequence could be filled.

## The fix

Both scans now go through one predicate, `fn draws_sequence(track, sequence_id) -> bool`, and
the registry pass skips the sequence being removed — its own clips are leaving with it.

The lane proves both halves: the outer sequence is refused, and the inner one — which nothing
draws once the outer's claim is gone — is still removable. A guard that simply closed the verb
would pass the first half and fail the second.

## What this does NOT claim

- **Not that removal is now safe in every order.** The registry is still validated as a whole
  after every edit, so a state that became inconsistent another way is caught at the same
  door.
- **Not that a cycle was already impossible.** `validate_sequence_registry` walks every
  sequence from itself, so `A` inside `B` inside `A` is refused before this. This is about a
  DANGLING name, which that walk does not look for because it starts from what exists.
