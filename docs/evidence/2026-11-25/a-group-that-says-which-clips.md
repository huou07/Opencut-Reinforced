# A group that says which clips it holds

*2026-11-25. The capability matrix row `Group/link audio-video` ended with two
named gaps: "no join drawn BETWEEN the two clips, no per-kind link check beyond
the engine's own validation". The first was a real missing drawing. The second
turned out to be the wrong question — and the right question, asked instead,
found a defect that wrote projects nobody could open.*

## The join between the clips

The strip already drew a badge on every clip in a group
(`timeline-clip-linked-<clipId>`), so a person could see that a clip WOULD carry
something along. What it never said was *which* clip it would carry. The only way
to answer that was to drag one and watch, which is a change to the project spent
on a question a line can answer.

The obvious place to draw the line — inside the clip's own `Stack`, next to the
badge — cannot work for the ordinary case. A link is a picture and the sound that
came with it, and those two clips live on **two different tracks**. Nothing
inside one lane's stack can reach into another lane. So the join is drawn one
level up, in a `Stack` that wraps the whole lane column, by
`_linkedGroupJoins` in `apps/or_app/lib/screens/editor_timeline_panel.dart`.

It groups every loaded clip by its link id, takes the union rectangle of the
members' spans and lanes, and draws one bracket around it:

```
moveTo(0.5, 0) → lineTo(0.5, runY) → lineTo(width - 0.5, runY) → lineTo(width - 0.5, 0)
```

— two verticals joined by a horizontal run under the lowest member, capped at
both ends so it reads as a span with two ends. It is deliberately faint (55 %
alpha) because it is an annotation, not a selection.

Lane tops are computed in `build` from named constants (`_timelineRulerHeight`,
`_timelineLaneHeight`, and a new `_timelineLoadMoreHeight` that replaced a bare
`32` inside `_TimelineLoadMoreLane`) rather than read from render boxes: a
render-box callback runs after paint, and a connector that appears one frame late
is a connector that flickers on every drop.

### Two shapes it deliberately does not draw

- **A group with one loaded member.** A group of one is a project the engine
  refuses to read — but ONE LOADED MEMBER OF A TWO-MEMBER GROUP is ordinary
  paging (tracks page, at most 100 clips each). A bracket there would claim a
  pairing the strip cannot show.
- **A diagonal between clip centres**, which was the first idea. It would cross
  every clip lying between the two members and read as a relationship with those
  too.

## The per-kind check that should not exist

The row asked for "a per-kind link check beyond the engine's own validation".
Reading the command to add one showed there is nothing to add: a picture and its
sound is the common case, but two picture clips link just as well, and so do two
sound clips. Any rule in that space would refuse a pairing the model holds, for
no reason a person could state. **The row's clause is refused, not deferred.**

## The defect the reading found instead

`apply_timeline_clips_link` in `crates/or_core/src/application/timeline.rs`
touched only the clips it was NAMED. A clip holds one link id, so linking a clip
that is already in a group is a **move** from one group to another — and the
members it left behind kept naming a group that now had one member.

Nothing in the command noticed. The whole-timeline check that refuses a group of
one (`crates/or_core/src/timeline.rs`, the `link_counts` pass) runs when a
project is READ or freshly validated, while the command validates each touched
track on its own through `validate_track_states`, which knows nothing about
groups. So the command wrote a project that `decode_project` would refuse — the
file on disk could not be opened again.

Proven red first, with three clips:

```
assertion `left != right` failed: the clip left in the old group would name a
group of one, which the file reader refuses
  left: Some(LinkId(d639cebe-9fa2-4c54-aaf3-9a9d8f7fbfb7))
 right: Some(LinkId(d639cebe-9fa2-4c54-aaf3-9a9d8f7fbfb7))
test result: FAILED. 16 passed; 1 failed
```

The fix collects the groups the named clips are leaving (`vacated`) and reaches
them in the same change, clearing their surviving members rather than dragging
them into the new group:

```rust
state.link = if !arguments.unlink && !arguments.clip_ids.contains(&state.clip_id) {
    None
} else {
    link
};
```

One iteration was needed on the comparison itself: `held != link.unwrap_or(held)`
passed but reads as a puzzle, and became `Some(held) != link`.

## Proven red, three times

| Sabotage | What it measured |
|---|---|
| The engine's `vacated` pass removed | `left: Some(LinkId(d639cebe-…)) right: Some(LinkId(d639cebe-…))` — the abandoned member kept the old id and the file would not decode (16 passed / 1 failed) |
| The bracket walk skipping every named group (`if (link.isNotEmpty) continue;`) | `a group draws a bracket around the clips it holds` failed: no join at all |
| The `members.length < 2` guard removed | `Expected: no matching candidates / Actual: Found 1 widget with key [<'timeline-link-join-paged-group'>]` for a group with one member loaded |

Each was restored from a post-edit copy (`/tmp/tl_good.bak`, `/tmp/tl_good2.bak`)
rather than the pre-edit backup, because a sabotage is applied ON TOP of the
finished feature — restoring the pre-edit file would have deleted the feature and
made the red run meaningless.

## Verification

- `cargo test -p or_core --offline --lib linking` → **17 passed, 0 failed** (16
  before the new lane; the new one fails against the unfixed command).
- `apps/or_app`: `dart format lib test integration_test` → 262 files, 0 changed;
  `flutter analyze --no-pub` → "No issues found!"; `flutter test --no-pub` → see
  the commit.
- Three new widget lanes: the bracket across two tracks, no bracket for two
  unlinked neighbours, no bracket for a group with one member loaded.

## What is not claimed

- The bracket spans the union of the members' spans; it does not trace each
  member's own rectangle, so a group whose members have very different lengths
  draws a wide bracket rather than a staircase.
- The `CHECK` is not a new restriction on what may be linked. Two clips of any
  kinds still link; the fix only stops a re-link from stranding the old partner.
