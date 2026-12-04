# Clips that move together

Matrix row 36 said `Group/link audio-video | MISSING`. A link is not a convenience:
every editor separates the picture and its sound so they can be graded and mixed
apart, and then has to put them back into one gesture so a drag does not slide
the sound off the mouth it belongs to. Without it a person fixes sync by hand,
one track at a time, and one undo press per track.

## What a group is here

The group id is recorded on each clip (`link: Option<LinkId>`, omitted when
absent, no schema bump). Three consequences, each of which decided a rule:

- **A clip is in at most one group**, because it holds one id. A table of groups
  would allow a clip to be listed twice and would need a rule for what that
  means.
- **A copy of a clip is in no group.** `fork`/duplicate builds from the content,
  and a duplicate that inherited a link would drag its new self along with the
  original's partner.
- **A group of ONE is refused when the file is read.** A single member has
  nothing to move with, and it is exactly the state a half-finished delete
  leaves; refusing it means no command has to decide what it would mean. The
  lane builds that state by writing the link by hand into an otherwise real
  file, because no command can produce it.

`LinkId` is the same `timeline_id!` newtype every other timeline identity uses.

## One move, one change

`timeline.clip.move` on a member computes the delta and applies it to every
member. The dragged clip lands exactly where the caller asked, and the rest move
by the same delta, so a rounding difference cannot leave the dragged clip a frame
off from its own group.

That has to travel as ONE history entry. `ChangeSet::stage_history_change`
refuses a set of two, and a linked move touches one track per member, so a new
`StagedHistoryChange::ReplaceTimelineTracks { tracks: Vec<(usize, Vec<TimelineClip>)> }`
replaces several tracks under a single `after_revision`. Two revision stamps
would let a reader observe a project whose picture moved and whose sound has not
— exactly the state the link exists to prevent — and undo would need two presses.

`apply_linked_clip_move` checks the whole group BEFORE writing any of it: every
member's track must be unlocked and its new list must validate, or nothing lands.
A group reaching a locked track is refused outright rather than carrying the
unlocked members.

## Unlink clears the whole group

`timeline.clips.link --clip ... --unlink` clears every member, not only the named
ones. The first version cleared the named clips, which the lane caught: the clip
left behind kept a group of one, which validation then refuses to load — so an
unlink would produce a file the app could not reopen. Unlinking a clip nobody
linked is a no-op rather than an error, because the caller asked for a state the
project is already in.

## Surfaces

- **CLI** `or timeline link --clip CLIP_ID [--clip CLIP_ID ...] [--id LINK_ID] [--unlink]`.
  `--clip` repeats, which needed `Options::parse_with`/`Options::all` — the
  option parser stored one value per flag, so `--clip a --clip b` answered
  "duplicate option" to the only spelling a group has.
- **Bridge** `link_timeline_clips(...)` refuses an unparseable clip id before the
  host is asked anything (`INVALID_CLIP_ID`), and `ProjectTimelineClipView.link`
  carries the group so a strip can draw the join.
- **GUI** the multi-selection bar gained **Link** and **Unlink**.

## Measured on a real project

Two audio clips, one group: `timeline.clip.move` on the first, then
`timeline clips` on both tracks —

```
[('aaaaaaaa', 1, 'fdfe1e03-3023-47cd-a084-c2e11a716b1f')]
[('bbbbbbbb', 1, 'fdfe1e03-3023-47cd-a084-c2e11a716b1f')]
```

Both at `1`, one group. `timeline link --unlink` on one of them afterwards left
neither clip naming a group; a third id that does not exist answered
`TIMELINE_CLIP_NOT_FOUND`.

## Proven red

| Mutant | Lane that failed |
|---|---|
| the linked-move branch deleted | `the sound must have travelled with the picture` (left `0/1`, right `1/1`) |
| unlinking only the named clips | `the clip left behind must not keep a group of one` |
| the app naming one selected clip | `Expected: ['link-a','link-b']` |
| `--unlink` parsed but never sent to the command | `linking_two_clips_writes_one_group_across_both_tracks` |
| `link: None` on the clip view | `a clip in a group says which group it is in` |

## What this is not

- **No join is drawn on the strip.** The model carries the group; the timeline
  does not yet paint a bracket between the members.
- **A trim does not propagate.** Only a move carries the group. A trim edits one
  clip's own edges, and propagating it is a different gesture with its own
  decisions (does the partner's start move, or its length?).
- **No cross-track-kind rule beyond the engine's own validation.** A video clip
  may share a group with an audio clip, which is the ordinary case; nothing stops
  a caption joining a picture, because the engine has no argument against it.
- **No merge or conflict reporting** — a group is a move relationship, not a
  branch.

## Deleting one member of a group (found by the real verb, after the slice shipped)

`or timeline delete-clip` on a clip that was in a group answered:

```
{"error": {"category": "project_file", "code": "STORAGE_FAILURE",
 "message": "STORAGE_FAILURE: project document is invalid: project schema version 11 data is invalid"}}
```

Nothing about a link, a clip or a group. The cause is the rule this slice added
one layer down: a group of ONE is refused when the project is read, and deleting
one half of a pair leaves the other half naming exactly that. The delete wrote a
document the encoder will not produce, and the session reported it as a storage
failure because that is the only code the save path has for "the document it was
handed is not valid".

Two deletions had the defect — the plain one and the ripple one:

- `or timeline delete-clip` and `or timeline ripple-delete-clip` both route through
  `apply_grouped_clip_delete` when the named clip holds a link. It removes the
  clip and clears the group id on every other member in ONE change
  (`TimelineClipDeletedFromGroup` / `TimelineClipRippleDeletedFromGroup`), which
  is also what makes one undo put the clip back and re-form the group.
- The ripple variant closes the gap on the deleted clip's OWN track only. A
  ripple that pulled the other members earlier would desync the picture from the
  sound the link exists to keep together.
- Every affected track must be unlocked, because the change writes all of them.

Measured after the fix on a scratch project: delete of one of a pair answers
`timeline_clip_deleted_from_group`, the survivor's `link` is `null`, the file
reopens, and the ripple case moved a later clip from `6 s` to `2 s` while the
sound stayed at `0`.

Three lanes, proven red twice: removing the routing (`the change must say a group
lost a member`) and keeping the survivor's group (`the clip left behind must not
keep a group of one`, `left: Some(LinkId(4cc4426a-…)) right: None`).

## The badge on the strip

The model knew a clip was in a group and the only place a person could see it was
a tooltip, so the way to find out whether a drag would carry a sound along was to
drag it. A clip in a group now carries a link badge (`timeline-clip-linked-<id>`)
in its bottom-left corner, and its semantics label says "moves with its group".
The lane asserts the badge is on the linked clip AND ABSENT from the unlinked one
— a badge drawn on every clip says nothing — and is proven red by hiding it.
