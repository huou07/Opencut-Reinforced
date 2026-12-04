# A trim reaches the group

The clip-linking slice gave a group a move: dragging one member carried the
others by the same delta, in one history change. It did not give the group a
*trim*, and the matrix row said so — "no trim propagation to the group (a trim
is not a move)".

That gap is a desync with a friendly face. Picture and sound are linked because
they are one take; trimming the picture to two seconds left the sound running to
four, which is exactly the misalignment the link exists to prevent, arriving
through the one gesture that never consulted it.

## The rule: an absolute edge, not a delta

A move propagates as a delta because a move has no other meaning — dragging one
member by a second moves its partners by a second. A trim names an edge TIME:
"this clip now ends at two seconds". So the group rule is absolute: every member
that ends is trimmed so its edge lands on that same time.

The alternative — propagate the delta — is subtly wrong and a lane measures it.
A link does not require members to START together (the engine allows a group
whose members begin a frame apart), so a delta rule would carry that offset
forever: the picture would end at `2:00` and the sound at `2:00 + 1/30`. The
lane `a_linked_trim_lands_on_the_edge_whatever_the_members_started_at` builds
that fixture on purpose and the assertion is on the END (`start + duration`),
not on the duration.

## Where the arithmetic lives

`apply_timeline_clip_trim` already computed a clip's new state in two arms — a
start edge through `recut(..., trim_content_start(...))`, an end edge through
`reflowed(..., trim_content_end(...))`. A linked trim needs the same arithmetic
for each member, and a second copy is how two trims of the same kind come to
disagree.

So the two arms moved into one free function,
`trimmed_to_edge(state, edge, edge_time) -> Result<TimelineClipState, OperationError>`
in `crates/or_core/src/application/timeline.rs`, and both callers go through it.
It refuses exactly what the plain trim refused: a start at or past the end, an
end at or before the start, and a source too short to reach the requested time.

## The gesture

`apply_timeline_clip_trim` gains, right after the no-op check:

```rust
if let Some(link) = before.link {
    return self.apply_linked_clip_trim(
        link, track_index, index, &after, arguments.edge, arguments.ripple,
    );
}
```

`apply_linked_clip_trim` walks every track holding a member, refuses a locked
member track (the same all-or-nothing rule the move follows), replaces the
dragged member with the caller's own state and each other member with
`trimmed_to_edge(member, edge, edge_time)`, validates every track, and stages
ONE `ProjectChange::TimelineClipsLinkedTrimmed { tracks }`.

That variant joins the existing whole-track staging arm (with the link move, the
group delete and the ripple group delete), so it emits
`StagedHistoryChange::ReplaceTimelineTracks` and every track is replaced under
the same revision: a reader cannot observe a picture trimmed and its sound not.

## The gesture that is refused

A RIPPLE trim of a linked clip is refused, with a new
`OperationErrorCode::TimelineLinkedRippleUnsupported` (bridge code
`TIMELINE_LINKED_RIPPLE_UNSUPPORTED`, message "a linked clip cannot be ripple
trimmed").

Ripple closes the gap by shifting every later clip on the trimmed clip's track.
Each member of a group sits on its own track with its own neighbours, so
rippling "for the group" would move clips the person never selected — a worse
outcome than refusing. Refusing is honest: the error names what was asked for and
why it is not one gesture. A separate flag on the change kind was rejected for
the same reason: `TimelineClipsLinkedTrimmed` and `TimelineClipsRippleTrimmed`
are different edits to a person reading the history, so they are different kinds.

## Proof

Six lanes in `crates/or_core/src/application/tests/linking.rs`:

| lane | what it pins |
|---|---|
| `trimming_one_member_shortens_the_other_to_the_same_edge` | the sound ends where the picture ends |
| `undoing_a_linked_trim_restores_every_member_in_one_press` | one undo, both members back at four seconds |
| `a_linked_trim_lands_on_the_edge_whatever_the_members_started_at` | absolute, not delta: a member a frame late still ends on the edge |
| `a_linked_trim_reaching_a_locked_track_is_refused_rather_than_half_applied` | `TimelineTrackLocked`, and the picture is untouched |
| `a_ripple_trim_of_a_linked_clip_is_refused_rather_than_moving_other_peoples_clips` | `TimelineLinkedRippleUnsupported` |
| `an_unlinked_clip_still_trims_alone` | trimming a clip with no group does not move its neighbour |

Proven red by routing nothing (the added `before.link` guard made to never fire):

```
assertion `left == right` failed: the sound must be trimmed to the same end, not left running past it
assertion `left == right` failed: a trim names an edge time, so every member must reach it, even one that started late
test result: FAILED. 11 passed; 5 failed; 0 ignored; 0 measured; 638 filtered out
```

Two lane expectations were wrong first and were corrected rather than made to
pass:

1. The absolute-edge lane asserted the DURATIONS were equal. They are not — a
   member that starts a frame late needs a shorter duration to reach the same
   end. The assertion is now on `start + duration`.
2. `timeline.track.set_state` takes a WHOLE `TrackState`; `{"locked": true}`
   alone answers `InvalidArguments`, so the locked-track lane was testing the
   command's parser rather than the group rule.

## What this is not

- **Not a slip.** A trim moves an edge; a slip moves the source inside a clip of
  constant length. A slip of a group is a different gesture and is not
  implemented.
- **Not a ripple.** Named above: refused, with a code, rather than approximated.
- **Not a trim across a track kind.** The group may hold a video and an audio
  track; both are trimmed by the same rule, and the engine's own validation still
  refuses a clip whose content cannot reach the requested end.
- **No visual join.** Nothing is drawn BETWEEN the two clips; the badge says a
  clip is in a group, not which clip it is in a group with.
