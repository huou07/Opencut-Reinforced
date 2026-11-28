# A sequence a clip can name

Date: 2026-11-29

Host: `debian` (i5-13500T, Debian 13, `cargo test --offline`).

Increment: capability-matrix row 37, nested/compound sequences. This ships the
model and the format; the row moves MISSING → PARTIAL and says why.

## The shape chosen, and the two shapes rejected

A compound clip is `ClipContent::Compound { sequence_id }`. The sequence itself
lives once, on the document, in `ProjectDocument::sequences`.

**Embedding the timeline in the clip was rejected for two reasons, and size is the
weaker one.**

1. A clip value is moved, cloned, split, trimmed and copied into an undo entry many
   times per second of editing. An embedded sequence costs the inner timeline on
   every one of those.
2. **The stronger reason:** a sequence can be drawn by more than one compound clip —
   that is what makes nesting worth having. Two clips each embedding a copy of the
   same inner timeline would be indistinguishable from two clips embedding two
   different timelines that happen to be identical today. An edit inside one would
   then silently not reach the other, and no comparison could tell which case it was.

Naming costs one thing, and it is representable: a reference that resolves to
nothing. That is why validation resolves every reference and refuses a cycle before
anything renders.

**A flat `sequence_id` on `TimelineClip` was rejected** because it puts the reference
beside the content rather than in it, so every match on content would need a second
look at the clip to know whether it draws a sequence.

## Nesting is bounded, and the bound is a walk

`MAX_COMPOUND_DEPTH = 3`. `ProjectTimeline::validate_compound_references` walks from
the ROOT timeline carrying the ids it is currently inside, so:

- a reference that resolves to nothing is refused;
- a reference that reaches itself is refused, at the id where the cycle closes;
- a chain deeper than the ceiling is refused without depending on a render running
  out of memory first.

The walk starts at the root rather than at every sequence, so a cycle among
sequences nothing names is not refused. That is deliberate: such a row is unreachable
by any render, and refusing it would make an inert entry un-editable for no gain.

## The format boundary

Schema 15. The payload is version 14 plus an optional `sequences: []`, omitted when
empty — so a project that never nests a sequence encodes exactly as a version 14 file
did. The version still moved, because a **new clip kind** is not a compatible
addition the way the effect row's spelling change was: a build without the variant
cannot read it as anything, and its `deny_unknown_fields` would report the file as
damaged. That is the defect `e9a6b285` closed one commit earlier, and it is why this
increment could exist at all.

## The lanes

| Claim | Lane |
|---|---|
| A compound clip resolves to the SAME inner clips after a round trip | `a_compound_clip_keeps_its_sequence_across_a_save_and_a_load` |
| An empty registry writes no `sequences` key | same lane, on the plain fixture |
| A clip naming a missing sequence is refused on read | `a_compound_clip_naming_a_missing_sequence_is_refused` |
| A sequence reaching itself is refused where it is written, and where a hand-patched file is read | `a_sequence_that_contains_itself_cannot_be_written` |
| A compound clip may not sit on an audio track | `crates/or_core/src/timeline.rs::validate_clip_content` (added arm) |

The cycle lane was originally written to build the cycle in the domain and expect
the ENCODER to accept it — it does not, and that is the stronger gate: no command
can produce a cycle, so no file this build writes contains one. The lane now proves
both halves: the encoder refuses it, and a hand-patched VALID file (the inner text
clip retyped as a compound naming its own sequence) is refused by the reader through
the same walk.

## What this does NOT claim

- **No command creates a compound clip.** There is no `or` verb, no bridge call and
  no UI action that inserts one, so nothing a person can do today produces a nested
  sequence. Row 37 stays PARTIAL for exactly this reason.
- **The preview does not draw one.** `add_clip` in
  `crates/or_app_bridge/src/preview.rs` has no arm for it, and
  `clip_carries_sound` answers `false` with a comment saying why: a row that cannot
  move is a defect, but a row that moves for a reason the mixer does not share is a
  worse one.
- No sequencer UI, no drill-in editing, no thumbnails of a sequence.

## Cost

Nothing on any render path. The model adds one variant arm to five exhaustive
matches and one `u8`-free field; the format adds one optional array. The walk runs
once per load and once per encode, over the clips already being visited.
